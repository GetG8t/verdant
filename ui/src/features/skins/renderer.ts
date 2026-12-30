/**
 * Compact custom WebGL2 Minecraft skin renderer — no Three.js or other 3D
 * libraries. Builds a cuboid character (head, body, arms, legs) with base and
 * overlay UV layers from the standard 64x64 / legacy 64x32 skin layouts, plus
 * an optional cape. Handles dragging, idle breathing, walk animation, context
 * loss/restore, and fully releases GPU resources on dispose.
 *
 * Coordinate system: 1 voxel = 1 model unit, +y is up, the character faces +z
 * and +x is the character's left (the viewer's right when looking at the
 * front). Overlay geometry is inflated by 0.5 voxel on the head and 0.25 voxel
 * on the body and limbs, but always samples the base-size UV rectangles — the
 * same rule the vanilla client and skinview3d use.
 */
import { Canvas, upgradeLegacySkin } from './demo-skin';
import { decodePng } from '../../lib/png';
import {
  DEFAULT_ORBIT,
  clampOrbit,
  mat4Identity,
  mat4Multiply,
  mat4Perspective,
  mat4RotateX,
  mat4RotateY,
  mat4OrbitView,
  mat4RotateZ,
  mat4Scale,
  mat4Translate,
  type Mat4,
  type OrbitState,
} from './math';

export type BodyPartKey = 'head' | 'body' | 'armR' | 'armL' | 'legR' | 'legL';
export type SkinVariantKey = 'classic' | 'slim';

export interface OverlayVisibility {
  hat: boolean;
  jacket: boolean;
  sleeves: boolean;
  pants: boolean;
  cape: boolean;
}

export interface RendererOptions {
  antialias?: boolean;
  fov?: number;
  orbit?: OrbitState;
}

export class WebGLUnavailableError extends Error {
  constructor(message = 'WebGL2 is not available in this browser. Enable hardware acceleration or try another browser to preview skins in 3D.') {
    super(message);
    this.name = 'WebGLUnavailableError';
  }
}

export function isWebGL2Available(): boolean {
  try {
    const c = document.createElement('canvas');
    const gl = c.getContext('webgl2');
    if (!gl) return false;
    gl.getExtension('WEBGL_lose_context')?.loseContext();
    return true;
  } catch {
    return false;
  }
}

// ── Geometry ───────────────────────────────────────────────────────────────

export type FaceName = '+z' | '-z' | '+x' | '-x' | '+y' | '-y';

/** Unit cube faces in voxel units. Winding is CCW when seen from outside. */
const UNIT_FACES: { name: FaceName; normal: [number, number, number]; corners: [number, number, number][] }[] = [
  { name: '+z', normal: [0, 0, 1], corners: [[-1, -1, 1], [1, -1, 1], [1, 1, 1], [-1, 1, 1]] },
  { name: '-z', normal: [0, 0, -1], corners: [[1, -1, -1], [-1, -1, -1], [-1, 1, -1], [1, 1, -1]] },
  { name: '+x', normal: [1, 0, 0], corners: [[1, -1, 1], [1, -1, -1], [1, 1, -1], [1, 1, 1]] },
  { name: '-x', normal: [-1, 0, 0], corners: [[-1, -1, -1], [-1, -1, 1], [-1, 1, 1], [-1, 1, -1]] },
  { name: '+y', normal: [0, 1, 0], corners: [[-1, 1, 1], [1, 1, 1], [1, 1, -1], [-1, 1, -1]] },
  { name: '-y', normal: [0, -1, 0], corners: [[-1, -1, -1], [1, -1, -1], [1, -1, 1], [-1, -1, 1]] },
];

export type Box = { x0: number; y0: number; z0: number; x1: number; y1: number; z1: number };

/** A face corner as unit signs: -1 or +1 for each axis. */
export type Corner = [number, number, number];

/**
 * Generate interleaved positions/UVs/normals for one cuboid.
 * Model space: 1 unit = 1 skin pixel, feet at y = 0.
 * `uvFor(face, corner)` returns atlas UV coordinates in texels (top-left origin).
 */
export function cuboidVertices(
  box: Box,
  uvFor: (face: FaceName, corner: Corner) => [number, number],
  atlasW = 64,
  atlasH = 64,
): number[] {
  const xs = [box.x0, box.x1];
  const ys = [box.y0, box.y1];
  const zs = [box.z0, box.z1];
  const out: number[] = [];
  for (const face of UNIT_FACES) {
    for (const idx of [0, 1, 2, 0, 2, 3]) {
      const c = face.corners[idx];
      const [tx, ty] = uvFor(face.name, c);
      out.push(
        xs[c[0] > 0 ? 1 : 0],
        ys[c[1] > 0 ? 1 : 0],
        zs[c[2] > 0 ? 1 : 0],
        tx / atlasW,
        // The decoded PNG's top row is uploaded first, so texel row 0 is v=0.
        ty / atlasH,
        face.normal[0],
        face.normal[1],
        face.normal[2],
      );
    }
  }
  return out;
}

/**
 * UV mapping for a Minecraft cuboid net at atlas origin (u, v), where the
 * texture-space dimensions are `w` × `h` × `d` (width along X, height along Y,
 * depth along Z). The layout (all in texels, y down):
 *
 *   top:    [u+d,       u+d+w]       × [v,     v+d]
 *   bottom: [u+d+w,     u+2w+d]      × [v,     v+d]
 *   +x:     [u+d+w,     u+2d+w]      × [v+d,   v+d+h]   (viewer's right side)
 *   front:  [u+d,       u+d+w]       × [v+d,   v+d+h]
 *   -x:     [u,         u+d]         × [v+d,   v+d+h]   (viewer's left side)
 *   back:   [u+2d+w,    u+2d+2w]     × [v+d,   v+d+h]
 *
 * Orientations match skinview3d's setUVs oracle (see renderer.test.ts).
 */
export function netUv(u: number, v: number, w: number, h: number, d: number) {
  return (face: FaceName, c: Corner): [number, number] => {
    switch (face) {
      case '+z':
        // Front: +x to the right, +y up.
        return [u + d + (c[0] > 0 ? w : 0), v + d + (c[1] > 0 ? 0 : h)];
      case '-z':
        // Back: viewed from behind, +x is on the left.
        return [u + 2 * d + w + (c[0] > 0 ? 0 : w), v + d + (c[1] > 0 ? 0 : h)];
      case '+x':
        // Viewer's right side: +z (front edge) is on the left of the rect.
        return [u + d + w + (c[2] > 0 ? 0 : d), v + d + (c[1] > 0 ? 0 : h)];
      case '-x':
        // Viewer's left side: +z (front edge) is on the right of the rect.
        return [u + (c[2] > 0 ? d : 0), v + d + (c[1] > 0 ? 0 : h)];
      case '+y':
        // Top: +x to the right, +z towards the bottom of the rect.
        return [u + d + (c[0] > 0 ? w : 0), v + (c[2] > 0 ? d : 0)];
      case '-y':
        // Bottom: +x to the right, +z towards the bottom of the rect.
        return [u + d + w + (c[0] > 0 ? w : 0), v + (c[2] > 0 ? d : 0)];
    }
  };
}

export interface PartDef {
  key: BodyPartKey;
  /** Base box (voxel units) and its UV origin in the 64x64 atlas. */
  base: Box & { u: number; v: number };
  /** Overlay box (base inflated) and its UV origin in the 64x64 atlas. */
  overlay: Box & { u: number; v: number };
  /** Rotation pivot in absolute voxel coordinates. */
  pivot: [number, number, number];
  /** Full base dimensions [width, height, depth] in voxels (UV polygon size). */
  size: [number, number, number];
}

export function characterParts(variant: SkinVariantKey): PartDef[] {
  const aw = variant === 'slim' ? 3 : 4;
  return [
    {
      key: 'head',
      base: { x0: -4, y0: 24, z0: -4, x1: 4, y1: 32, z1: 4, u: 0, v: 0 },
      // Hat layer: 8.5x8.5x8.5 box, UVs still use the 8x8x8 base dimensions.
      overlay: { x0: -4.5, y0: 23.5, z0: -4.5, x1: 4.5, y1: 32.5, z1: 4.5, u: 32, v: 0 },
      pivot: [0, 24, 0],
      size: [8, 8, 8],
    },
    {
      key: 'body',
      base: { x0: -4, y0: 12, z0: -2, x1: 4, y1: 24, z1: 2, u: 16, v: 16 },
      // Jacket layer: 8.5x12.5x4.5 box, UVs use 8x12x4.
      overlay: { x0: -4.25, y0: 11.75, z0: -2.25, x1: 4.25, y1: 24.25, z1: 2.25, u: 16, v: 32 },
      pivot: [0, 24, 0],
      size: [8, 12, 4],
    },
    {
      key: 'armR',
      base: { x0: -4 - aw, y0: 12, z0: -2, x1: -4, y1: 24, z1: 2, u: 40, v: 16 },
      overlay: {
        x0: -4 - aw - 0.25,
        y0: 11.75,
        z0: -2.25,
        x1: -4 + 0.25,
        y1: 24.25,
        z1: 2.25,
        u: 40,
        v: 32,
      },
      pivot: [-4 - aw / 2, 24, 0],
      size: [aw, 12, 4],
    },
    {
      key: 'armL',
      base: { x0: 4, y0: 12, z0: -2, x1: 4 + aw, y1: 24, z1: 2, u: 32, v: 48 },
      overlay: {
        x0: 3.75,
        y0: 11.75,
        z0: -2.25,
        x1: 4 + aw + 0.25,
        y1: 24.25,
        z1: 2.25,
        u: 48,
        v: 48,
      },
      pivot: [4 + aw / 2, 24, 0],
      size: [aw, 12, 4],
    },
    {
      key: 'legR',
      base: { x0: -4, y0: 0, z0: -2, x1: 0, y1: 12, z1: 2, u: 0, v: 16 },
      overlay: { x0: -4.25, y0: -0.25, z0: -2.25, x1: 0.25, y1: 12.25, z1: 2.25, u: 0, v: 32 },
      pivot: [-2, 12, 0],
      size: [4, 12, 4],
    },
    {
      key: 'legL',
      base: { x0: 0, y0: 0, z0: -2, x1: 4, y1: 12, z1: 2, u: 16, v: 48 },
      // Left-leg overlay starts at (0, 48) in the 64x64 skin layout.
      overlay: { x0: -0.25, y0: -0.25, z0: -2.25, x1: 4.25, y1: 12.25, z1: 2.25, u: 0, v: 48 },
      pivot: [2, 12, 0],
      size: [4, 12, 4],
    },
  ];
}

export interface PartGeometry {
  key: BodyPartKey;
  base: number[];
  overlay: number[];
  pivot: [number, number, number];
}

/**
 * Builds the actual vertex arrays for every body part. Base layers use the
 * base box + base UV origin; overlay layers use the inflated box but the UV
 * polygon dimensions of the *base* part. Exported so tests can inspect the
 * exact texels each face samples.
 */
export function buildPartGeometry(variant: SkinVariantKey): PartGeometry[] {
  const defs = characterParts(variant);
  return defs.map((def) => {
    const [w, h, d] = def.size;
    return {
      key: def.key,
      base: cuboidVertices(def.base, netUv(def.base.u, def.base.v, w, h, d)),
      overlay: cuboidVertices(def.overlay, netUv(def.overlay.u, def.overlay.v, w, h, d)),
      pivot: def.pivot,
    };
  });
}

// ── Cape geometry ──────────────────────────────────────────────────────────

export const CAPE_UV_W = 10;
export const CAPE_UV_H = 16;
export const CAPE_UV_D = 1;

/**
 * Cape box in absolute voxel coordinates: 10 wide, 16 tall, 1 thick, hanging
 * behind the torso (back of the body is at z = -2). The hinge is the top edge.
 */
export const CAPE_BOX: Box = { x0: -5, y0: 7.5, z0: -3.3, x1: 5, y1: 23.5, z1: -2.3 };
export const CAPE_HINGE: [number, number, number] = [0, 23.5, -2.3];

/**
 * Cape mesh. Two layouts exist in the wild:
 *
 *  - the raw cape image (22x17 texels, the net occupying the whole image;
 *    larger raw images such as 44x34 scale it uniformly), and
 *  - the 64x32 template, which also covers HD capes (64s x 32s) where the same
 *    22x17 net sits in the top-left corner scaled by s = width / 64.
 *
 * Minecraft's cape net has the outside face on the left (x 1..11) and the
 * inside face on the right (x 12..22), unlike the generic cuboid net in
 * `netUv` where the back face sits on the right. The outside image is read
 * from behind the player, so its left edge is the player's left shoulder.
 *
 * Net layout at origin (0, 0):
 *   outside (-z): x 1..11,    inside (+z): x 12..22,  y 1..17
 *   left edge (+x): 0..1,     right edge (-x): 11..12
 *   top (+y): x 1..11 y 0..1, bottom (-y): x 11..21 y 0..1
 */
export function capeVertices(atlasW = 64, atlasH = 32): number[] {
  const isRaw = atlasW * 17 === atlasH * 22;
  const sx = isRaw ? atlasW / 22 : atlasW / 64;
  const sy = isRaw ? atlasH / 17 : atlasH / 32;
  const y = (corner: Corner) => 1 + (corner[1] > 0 ? 0 : CAPE_UV_H);
  const capeUv = (face: FaceName, corner: Corner): [number, number] => {
    switch (face) {
      case '-z':
        return [1 + (corner[0] > 0 ? 0 : CAPE_UV_W), y(corner)];
      case '+z':
        return [12 + (corner[0] > 0 ? CAPE_UV_W : 0), y(corner)];
      case '+x':
        return [corner[2] > 0 ? 0 : 1, y(corner)];
      case '-x':
        return [corner[2] > 0 ? 11 : 12, y(corner)];
      case '+y':
        return [corner[0] > 0 ? 1 : 11, corner[2] > 0 ? 1 : 0];
      case '-y':
        return [corner[0] > 0 ? 11 : 21, corner[2] > 0 ? 1 : 0];
    }
  };
  return cuboidVertices(
    CAPE_BOX,
    (face, corner) => {
      const [tx, ty] = capeUv(face, corner);
      return [tx * sx, ty * sy];
    },
    atlasW,
    atlasH,
  );
}

// ── Shaders ────────────────────────────────────────────────────────────────

export const SKIN_VS = `#version 300 es
precision highp float;
layout(location = 0) in vec3 a_pos;
layout(location = 1) in vec2 a_uv;
layout(location = 2) in vec3 a_normal;
uniform mat4 u_model;
uniform mat4 u_viewProj;
out vec2 v_uv;
out vec3 v_normal;
void main() {
  v_uv = a_uv;
  // The model matrix only contains rigid transforms and uniform scale.
  v_normal = mat3(u_model) * a_normal;
  gl_Position = u_viewProj * u_model * vec4(a_pos, 1.0);
}`;

export const SKIN_FS = `#version 300 es
precision highp float;
uniform sampler2D u_tex;
uniform float u_alphaCutoff;
in vec2 v_uv;
in vec3 v_normal;
out vec4 outColor;
const vec3 KEY_DIR = normalize(vec3(0.45, 0.72, 0.85));
const vec3 RIM_DIR = normalize(vec3(-0.65, 0.25, -0.6));
void main() {
  vec4 tex = texture(u_tex, v_uv);
  // Alpha cutout only. Black (and every other RGB value) is a normal skin
  // colour: the old "near-black = transparent" heuristic erased black hair,
  // suits, eyes and outlines from real skins.
  if (tex.a < u_alphaCutoff) discard;
  vec3 n = normalize(v_normal);
  float key = max(dot(n, KEY_DIR), 0.0);
  float rim = max(dot(n, RIM_DIR), 0.0);
  vec3 light = vec3(0.84) + vec3(0.22) * key + vec3(0.05, 0.07, 0.06) * rim;
  vec3 col = clamp(tex.rgb * light, 0.0, 1.0);
  outColor = vec4(col, tex.a);
}`;

const SIMPLE_VS = `#version 300 es
precision highp float;
layout(location = 0) in vec3 a_pos;
layout(location = 1) in vec2 a_uv;
uniform mat4 u_mvp;
out vec2 v_uv;
void main() {
  v_uv = a_uv;
  gl_Position = u_mvp * vec4(a_pos, 1.0);
}`;

const SIMPLE_FS = `#version 300 es
precision highp float;
in vec2 v_uv;
out vec4 outColor;
void main() {
  // Soft elliptical contact shadow under the character.
  float d = distance(v_uv, vec2(0.5));
  float alpha = smoothstep(0.5, 0.04, d) * 0.5;
  outColor = vec4(0.0, 0.0, 0.0, alpha);
}`;

const BG_VS = `#version 300 es
precision highp float;
layout(location = 0) in vec3 a_pos;
layout(location = 1) in vec4 a_color;
out vec4 v_color;
void main() {
  v_color = a_color;
  gl_Position = vec4(a_pos, 1.0);
}`;

const BG_FS = `#version 300 es
precision highp float;
in vec4 v_color;
out vec4 outColor;
void main() { outColor = v_color; }`;

// ── Texture helpers ────────────────────────────────────────────────────────

/** Fill fully transparent texels with neighbouring colours to avoid dark mip bleeding. */
export function padTransparent(rgba: Uint8Array, w: number, h: number, passes = 4): Uint8Array {
  const out = new Uint8Array(rgba);
  let filled = new Uint8Array(w * h);
  for (let i = 0; i < w * h; i++) filled[i] = rgba[i * 4 + 3] > 8 ? 1 : 0;
  const neighbours = [
    [1, 0],
    [-1, 0],
    [0, 1],
    [0, -1],
  ] as const;
  for (let pass = 0; pass < passes; pass++) {
    const next = new Uint8Array(filled);
    let changed = false;
    for (let y = 0; y < h; y++) {
      for (let x = 0; x < w; x++) {
        const i = y * w + x;
        if (filled[i]) continue;
        let r = 0;
        let g = 0;
        let b = 0;
        let n = 0;
        for (const [dx, dy] of neighbours) {
          const nx = x + dx;
          const ny = y + dy;
          if (nx < 0 || ny < 0 || nx >= w || ny >= h) continue;
          const j = ny * w + nx;
          if (!filled[j]) continue;
          r += out[j * 4];
          g += out[j * 4 + 1];
          b += out[j * 4 + 2];
          n++;
        }
        if (n > 0) {
          out[i * 4] = Math.round(r / n);
          out[i * 4 + 1] = Math.round(g / n);
          out[i * 4 + 2] = Math.round(b / n);
          out[i * 4 + 3] = 0;
          next[i] = 1;
          changed = true;
        }
      }
    }
    filled = next;
    if (!changed) break;
  }
  return out;
}

// ── GPU resource records ───────────────────────────────────────────────────

interface GpuMesh {
  buffer: WebGLBuffer;
  vao: WebGLVertexArrayObject;
  count: number;
}

interface PartMesh {
  key: BodyPartKey;
  base: GpuMesh;
  overlay: GpuMesh;
  pivot: [number, number, number];
}

const BG_GRADIENT = [
  // clip-space quad; vertical dark gradient with a lighter top
  -1, -1, 0, 0.035, 0.045, 0.04, 1,
  1, -1, 0, 0.035, 0.045, 0.04, 1,
  1, 1, 0, 0.08, 0.12, 0.095, 1,
  -1, -1, 0, 0.035, 0.045, 0.04, 1,
  1, 1, 0, 0.08, 0.12, 0.095, 1,
  -1, 1, 0, 0.08, 0.12, 0.095, 1,
];

const SHADOW_QUAD = [
  -1, -1, 0, 0, 1,
  1, -1, 0, 1, 1,
  1, 1, 0, 1, 0,
  -1, -1, 0, 0, 1,
  1, 1, 0, 1, 0,
  -1, 1, 0, 0, 0,
];

const BASE_ALPHA_CUTOFF = 0.5;
const OVERLAY_ALPHA_CUTOFF = 0.02;

export class SkinRenderer {
  readonly canvas: HTMLCanvasElement;
  private gl: WebGL2RenderingContext;

  private skinProg: WebGLProgram | null = null;
  private simpleProg: WebGLProgram | null = null;
  private bgProg: WebGLProgram | null = null;
  private skinU: Record<'u_model' | 'u_viewProj' | 'u_tex' | 'u_alphaCutoff', WebGLUniformLocation | null> = {
    u_model: null,
    u_viewProj: null,
    u_tex: null,
    u_alphaCutoff: null,
  };
  private simpleU: Record<'u_mvp', WebGLUniformLocation | null> = { u_mvp: null };

  private bgMesh: GpuMesh | null = null;
  private shadowMesh: GpuMesh | null = null;
  private capeMesh: GpuMesh | null = null;
  private skinTex: WebGLTexture | null = null;
  private capeTex: WebGLTexture | null = null;
  private placeholderTex: WebGLTexture | null = null;

  /** Decoded, legacy-upgraded and padded 64x64 skin pixels (kept for context restore). */
  private skinPixels: Uint8Array | null = null;
  private hasSkin = false;
  /** Monotonic selection counter; see `setSkinPng`. */
  private skinToken = 0;
  private capeToken = 0;
  private capePixels: { w: number; h: number; rgba: Uint8Array } | null = null;
  private capeVisible = false;
  private capeVerts: number[] = capeVertices(64, 32);

  private parts: PartMesh[] = [];
  private variant: SkinVariantKey = 'classic';
  private gpuReady = false;

  private overlay: OverlayVisibility = { hat: true, jacket: true, sleeves: true, pants: true, cape: true };
  private orbit: OrbitState;
  private dragging = false;
  private dragYawVelocity = 0;
  private lastPointer: { x: number; y: number; t: number } | null = null;
  private autoRotate = false;
  private idleTime = 0;
  private walkWeight = 0;
  private walkTarget = 0;
  private breathing = true;
  private spin = DEFAULT_ORBIT.yaw;

  private raf = 0;
  private lastTick = 0;
  private disposed = false;
  private contextLost = false;
  private inView = true;
  private paused = false;
  private width = 1;
  private height = 1;
  private dpr = 1;
  private fov: number;
  private resizeObserver: ResizeObserver | null = null;
  private pointerAbort: AbortController | null = null;

  onContextLost?: () => void;
  onContextRestored?: () => void;
  onAutoRotateChange?: (auto: boolean) => void;

  private visibilityHandler = () => this.updatePaused();
  private contextLostHandler = (e: Event) => {
    e.preventDefault();
    this.contextLost = true;
    this.gpuReady = false;
    // The old objects are invalid once the context is lost; drop the handles
    // without calling gl.delete* (which is a no-op on a lost context).
    this.parts = [];
    this.bgMesh = null;
    this.shadowMesh = null;
    this.capeMesh = null;
    this.skinProg = null;
    this.simpleProg = null;
    this.bgProg = null;
    this.skinTex = null;
    this.capeTex = null;
    this.placeholderTex = null;
    if (this.raf) cancelAnimationFrame(this.raf);
    this.raf = 0;
    this.onContextLost?.();
  };
  private contextRestoredHandler = () => {
    if (this.disposed) return;
    this.contextLost = false;
    try {
      this.initGpu();
      this.renderOnce();
      this.lastTick = 0;
      if (!this.paused) this.schedule();
      this.onContextRestored?.();
    } catch (err) {
      console.warn('[skins] failed to restore WebGL context:', err);
    }
  };

  constructor(canvas: HTMLCanvasElement, options: RendererOptions = {}) {
    this.canvas = canvas;
    this.fov = ((options.fov ?? 34) * Math.PI) / 180;
    const gl = canvas.getContext('webgl2', {
      antialias: options.antialias ?? true,
      alpha: false,
      depth: true,
      premultipliedAlpha: false,
      preserveDrawingBuffer: false,
      powerPreference: 'default',
    });
    if (!gl) throw new WebGLUnavailableError();
    this.gl = gl;

    this.orbit = { ...(options.orbit ?? DEFAULT_ORBIT) };
    this.spin = this.orbit.yaw;
    this.initGpu();

    this.pointerAbort = new AbortController();
    this.attachPointer(this.pointerAbort.signal);
    if (typeof ResizeObserver !== 'undefined') {
      this.resizeObserver = new ResizeObserver(() => this.handleResize());
      this.resizeObserver.observe(canvas);
    }
    document.addEventListener('visibilitychange', this.visibilityHandler);
    canvas.addEventListener('webglcontextlost', this.contextLostHandler);
    canvas.addEventListener('webglcontextrestored', this.contextRestoredHandler);
    this.handleResize();
    this.updatePaused();
    if (!this.paused) this.schedule();
    this.renderOnce();
  }

  // ── Setup / teardown of GPU objects ──────────────────────────────────────

  private initGpu() {
    const gl = this.gl;
    this.skinProg = this.createProgram(SKIN_VS, SKIN_FS);
    this.simpleProg = this.createProgram(SIMPLE_VS, SIMPLE_FS);
    this.bgProg = this.createProgram(BG_VS, BG_FS);
    this.skinU = {
      u_model: gl.getUniformLocation(this.skinProg, 'u_model'),
      u_viewProj: gl.getUniformLocation(this.skinProg, 'u_viewProj'),
      u_tex: gl.getUniformLocation(this.skinProg, 'u_tex'),
      u_alphaCutoff: gl.getUniformLocation(this.skinProg, 'u_alphaCutoff'),
    };
    this.simpleU = { u_mvp: gl.getUniformLocation(this.simpleProg, 'u_mvp') };

    gl.bindVertexArray(null);
    this.bgMesh = this.createIndexedMesh(BG_GRADIENT, [[0, 3, 0], [1, 4, 3]], 7);
    this.shadowMesh = this.createIndexedMesh(SHADOW_QUAD, [[0, 3, 0], [1, 2, 3]], 5);
    // Cape vertices are refreshed from `this.capeVerts` on upload.
    this.capeMesh = this.createIndexedMesh([], [[0, 3, 0], [1, 2, 3], [2, 3, 5]], 8);

    this.skinTex = this.createTexture();
    this.capeTex = this.createTexture();
    this.placeholderTex = this.createTexture();
    gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);

    const placeholder = new Uint8Array(64 * 64 * 4);
    for (let i = 0; i < placeholder.length; i += 4) {
      placeholder[i] = 84;
      placeholder[i + 1] = 92;
      placeholder[i + 2] = 88;
      placeholder[i + 3] = 255;
    }
    this.uploadImage(this.placeholderTex, 64, 64, placeholder);

    gl.bindVertexArray(null);
    this.gpuReady = true;
    this.parts = [];
    this.buildParts(this.variant);

    if (this.skinPixels) this.uploadImage(this.skinTex, 64, 64, this.skinPixels);
    if (this.capePixels) {
      this.uploadImage(this.capeTex, this.capePixels.w, this.capePixels.h, this.capePixels.rgba);
      this.capeVerts = capeVertices(this.capePixels.w, this.capePixels.h);
    }
    this.uploadCapeBuffer();
  }

  private createProgram(vsSrc: string, fsSrc: string): WebGLProgram {
    const gl = this.gl;
    const compile = (type: number, src: string) => {
      const sh = gl.createShader(type)!;
      gl.shaderSource(sh, src);
      gl.compileShader(sh);
      if (!gl.getShaderParameter(sh, gl.COMPILE_STATUS)) {
        const log = gl.getShaderInfoLog(sh);
        gl.deleteShader(sh);
        throw new Error(`Skin shader compile failed: ${log}`);
      }
      return sh;
    };
    const vs = compile(gl.VERTEX_SHADER, vsSrc);
    const fs = compile(gl.FRAGMENT_SHADER, fsSrc);
    const prog = gl.createProgram()!;
    gl.attachShader(prog, vs);
    gl.attachShader(prog, fs);
    gl.linkProgram(prog);
    gl.deleteShader(vs);
    gl.deleteShader(fs);
    if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) {
      const log = gl.getProgramInfoLog(prog);
      gl.deleteProgram(prog);
      throw new Error(`Skin shader link failed: ${log}`);
    }
    return prog;
  }

  private setAttribs(loc: number, size: number, strideFloats: number, offsetFloats: number) {
    const gl = this.gl;
    const bytes = strideFloats * 4;
    gl.enableVertexAttribArray(loc);
    gl.vertexAttribPointer(loc, size, gl.FLOAT, false, bytes, offsetFloats * 4);
  }

  private createIndexedMesh(data: number[], attribs: [loc: number, size: number, offset: number][], strideFloats: number): GpuMesh {
    const gl = this.gl;
    const vao = gl.createVertexArray()!;
    const buffer = gl.createBuffer()!;
    gl.bindVertexArray(vao);
    gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(data), data.length ? gl.STATIC_DRAW : gl.DYNAMIC_DRAW);
    for (const [loc, size, offset] of attribs) this.setAttribs(loc, size, strideFloats, offset);
    gl.bindVertexArray(null);
    return { buffer, vao, count: data.length / strideFloats };
  }

  private createTexture(): WebGLTexture {
    const gl = this.gl;
    const tex = gl.createTexture()!;
    gl.bindTexture(gl.TEXTURE_2D, tex);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST_MIPMAP_LINEAR);
    return tex;
  }

  private buildParts(variant: SkinVariantKey) {
    if (!this.gpuReady) {
      this.variant = variant;
      return;
    }
    const gl = this.gl;
    for (const p of this.parts) {
      gl.deleteVertexArray(p.base.vao);
      gl.deleteBuffer(p.base.buffer);
      gl.deleteVertexArray(p.overlay.vao);
      gl.deleteBuffer(p.overlay.buffer);
    }
    this.parts = [];
    for (const geo of buildPartGeometry(variant)) {
      const attrs: [number, number, number][] = [[0, 3, 0], [1, 2, 3], [2, 3, 5]];
      this.parts.push({
        key: geo.key,
        base: this.createIndexedMesh(geo.base, attrs, 8),
        overlay: this.createIndexedMesh(geo.overlay, attrs, 8),
        pivot: geo.pivot,
      });
    }
    gl.bindVertexArray(null);
    this.variant = variant;
  }

  private uploadCapeBuffer() {
    if (!this.gpuReady || !this.capeMesh) return;
    const gl = this.gl;
    gl.bindVertexArray(this.capeMesh.vao);
    gl.bindBuffer(gl.ARRAY_BUFFER, this.capeMesh.buffer);
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(this.capeVerts), gl.DYNAMIC_DRAW);
    this.capeMesh.count = this.capeVerts.length / 8;
    gl.bindVertexArray(null);
  }

  // ── Public API ────────────────────────────────────────────────────────────

  /** Upload a skin PNG (64x64 or legacy 64x32). Falls back to a neutral placeholder on failure. */
  async setSkinPng(bytes: Uint8Array | ArrayBuffer): Promise<void> {
    if (this.disposed) return;
    const data = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes);
    // Selection tokens: a slow decode must never overwrite a newer selection.
    const token = ++this.skinToken;
    try {
      const decoded = await decodePng(data);
      if (this.disposed || token !== this.skinToken) return;
      if (decoded.width !== 64 || (decoded.height !== 64 && decoded.height !== 32)) {
        throw new Error('Skin must be a 64×64 or 64×32 PNG');
      }
      let pixels = decoded.rgba;
      if (decoded.height === 32) {
        const legacy = new Canvas(64, 32);
        legacy.data.set(pixels);
        pixels = upgradeLegacySkin(legacy).data;
        if (this.disposed || token !== this.skinToken) return;
      }
      const padded = padTransparent(pixels, 64, 64);
      this.skinPixels = padded;
      this.hasSkin = true;
      if (this.gpuReady && this.skinTex) this.uploadImage(this.skinTex, 64, 64, padded);
    } catch (err) {
      if (this.disposed || token !== this.skinToken) return;
      console.warn('[skins] failed to decode skin:', err);
      this.skinPixels = null;
      this.hasSkin = false;
    }
    this.renderOnce();
  }

  /** Upload a cape PNG (64x32 recommended). Pass null to clear. */
  async setCapePng(bytes: Uint8Array | ArrayBuffer | null): Promise<void> {
    if (this.disposed) return;
    const token = ++this.capeToken;
    if (!bytes) {
      this.capePixels = null;
      this.capeVisible = false;
      this.renderOnce();
      return;
    }
    try {
      const data = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes);
      const decoded = await decodePng(data);
      if (this.disposed || token !== this.capeToken) return;
      if (decoded.width < 22 || decoded.height < 17) {
        throw new Error('Cape PNG is too small');
      }
      const padded = padTransparent(decoded.rgba, decoded.width, decoded.height);
      this.capePixels = { w: decoded.width, h: decoded.height, rgba: padded };
      this.capeVerts = capeVertices(decoded.width, decoded.height);
      this.capeVisible = true;
      if (this.gpuReady && this.capeTex) {
        this.uploadImage(this.capeTex, decoded.width, decoded.height, padded);
        this.uploadCapeBuffer();
      }
    } catch (err) {
      if (this.disposed || token !== this.capeToken) return;
      console.warn('[skins] failed to decode cape:', err);
      this.capePixels = null;
      this.capeVisible = false;
    }
    this.renderOnce();
  }

  setVariant(variant: SkinVariantKey) {
    if (variant === this.variant) return;
    this.buildParts(variant);
    this.renderOnce();
  }

  setOverlay(overlay: Partial<OverlayVisibility>) {
    this.overlay = { ...this.overlay, ...overlay };
    this.renderOnce();
  }

  setBreathing(enabled: boolean) {
    this.breathing = enabled;
    this.renderOnce();
  }

  setWalking(enabled: boolean) {
    this.walkTarget = enabled ? 1 : 0;
    if (!enabled) this.walkWeight = 0;
    this.renderOnce();
    if (enabled) this.schedule();
  }

  setAutoRotate(enabled: boolean) {
    this.autoRotate = enabled;
    if (!enabled) this.dragYawVelocity = 0;
    this.onAutoRotateChange?.(enabled);
    this.renderOnce();
    if (enabled) this.schedule();
  }

  isAutoRotating(): boolean {
    return this.autoRotate;
  }

  /** Viewport/visibility gate: when false the render loop pauses. */
  setInView(visible: boolean) {
    this.inView = visible;
    this.updatePaused();
  }

  resetView() {
    this.orbit = { ...DEFAULT_ORBIT };
    this.spin = DEFAULT_ORBIT.yaw;
    this.dragYawVelocity = 0;
    this.renderOnce();
  }

  getOrbit(): OrbitState {
    return { ...this.orbit, yaw: this.spin };
  }

  get isPaused(): boolean {
    return this.paused || this.disposed;
  }

  private active(): boolean {
    const gl = this.gl;
    return !this.disposed && !this.contextLost && this.gpuReady && !gl.isContextLost();
  }

  private updatePaused() {
    const hidden = typeof document !== 'undefined' && document.hidden;
    const shouldPause = this.disposed || hidden || !this.inView || this.contextLost;
    if (shouldPause === this.paused) return;
    this.paused = shouldPause;
    if (shouldPause) {
      if (this.raf) cancelAnimationFrame(this.raf);
      this.raf = 0;
    } else {
      this.lastTick = 0;
      this.renderOnce();
      this.schedule();
    }
  }

  /** Idle previews stay completely still: the loop only runs for motion that
   * actually changes between frames (walk cycle, drag inertia, auto-rotate).
   * Breathing alone is frozen, which keeps the Skins tab at zero GPU/CPU. */
  private shouldAnimate(): boolean {
    return (
      this.autoRotate ||
      this.walkTarget > 0 ||
      this.walkWeight > 0.001 ||
      Math.abs(this.dragYawVelocity) > 0.001
    );
  }

  private schedule() {
    if (this.raf || this.paused || this.disposed || this.contextLost) return;
    if (!this.shouldAnimate()) {
      this.lastTick = 0;
      return;
    }
    this.raf = requestAnimationFrame(this.frame);
  }

  private frame = (now: number) => {
    this.raf = 0;
    if (this.paused || !this.active()) return;
    const dt = this.lastTick ? Math.min(0.05, (now - this.lastTick) / 1000) : 0;
    this.lastTick = now;
    this.advance(dt);
    this.renderOnce();
    if (this.shouldAnimate()) this.schedule();
    else this.lastTick = 0;
  };

  private advance(dt: number) {
    const diff = this.walkTarget - this.walkWeight;
    if (Math.abs(diff) > 0.001) this.walkWeight += Math.sign(diff) * Math.min(Math.abs(diff), dt * 7);
    else this.walkWeight = this.walkTarget;
    this.idleTime += dt;

    // Rotation: drag inertia decays into a slow auto-rotation.
    if (!this.dragging) {
      this.spin += this.dragYawVelocity * dt;
      const targetVel = this.autoRotate ? 0.35 : 0;
      this.dragYawVelocity += (targetVel - this.dragYawVelocity) * Math.min(1, dt * 2.2);
    }
    this.orbit = clampOrbit(this.orbit, 2, 9, 0.95);
  }

  private modelFor(pivotVoxel: [number, number, number], rot: Mat4, root: Mat4, voxelToWorld: Mat4): Mat4 {
    const px = pivotVoxel[0] / 16;
    const py = pivotVoxel[1] / 16;
    const pz = pivotVoxel[2] / 16;
    const pivotM = mat4Translate(px, py, pz);
    const invPivot = mat4Translate(-px, -py, -pz);
    const model = new Float32Array(16);
    mat4Multiply(root, pivotM, model);
    mat4Multiply(model, rot, model);
    mat4Multiply(model, invPivot, model);
    mat4Multiply(model, voxelToWorld, model);
    return model;
  }

  /** Render a single frame (also used while paused to refresh on change). */
  renderOnce() {
    if (!this.active()) return;
    const gl = this.gl;
    const skinProg = this.skinProg!;
    const simpleProg = this.simpleProg!;
    const bgProg = this.bgProg!;
    const bgMesh = this.bgMesh!;
    const shadowMesh = this.shadowMesh!;
    const w = this.width;
    const h = this.height;
    gl.viewport(0, 0, w, h);
    gl.clearColor(0.035, 0.045, 0.04, 1);
    gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
    gl.disable(gl.DEPTH_TEST);
    gl.disable(gl.CULL_FACE);
    gl.disable(gl.BLEND);

    // 1. Background gradient
    gl.useProgram(bgProg);
    gl.bindVertexArray(bgMesh.vao);
    gl.drawArrays(gl.TRIANGLES, 0, bgMesh.count);

    // 2. Camera matrices: orbit around the upper torso.
    const aspect = w / Math.max(1, h);
    const proj = mat4Perspective(this.fov, aspect, 0.1, 60);
    const view = mat4OrbitView(this.spin, this.orbit.pitch, this.orbit.distance, 1.03);
    const viewProj = mat4Multiply(proj, view);

    // 3. Soft ground shadow (textured quad slightly above y = 0)
    gl.enable(gl.DEPTH_TEST);
    gl.depthFunc(gl.LEQUAL);
    gl.enable(gl.BLEND);
    gl.blendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA);
    gl.depthMask(false);
    gl.disable(gl.CULL_FACE);
    const shadowModel = new Float32Array(16);
    const shadowRot = mat4RotateX(-Math.PI / 2);
    const shadowScale = mat4Scale(12, 12, 12);
    mat4Multiply(mat4Translate(0, 0.02, 0), shadowRot, shadowModel);
    mat4Multiply(shadowModel, shadowScale, shadowModel);
    const shadowMvp = mat4Multiply(viewProj, shadowModel);
    gl.useProgram(simpleProg);
    gl.uniformMatrix4fv(this.simpleU.u_mvp, false, shadowMvp);
    gl.bindVertexArray(shadowMesh.vao);
    gl.drawArrays(gl.TRIANGLES, 0, shadowMesh.count);
    gl.depthMask(true);
    gl.enable(gl.CULL_FACE);
    gl.cullFace(gl.BACK);
    gl.disable(gl.BLEND);

    // 4. Character transforms
    gl.useProgram(skinProg);
    gl.uniformMatrix4fv(this.skinU.u_viewProj, false, viewProj);
    gl.uniform1i(this.skinU.u_tex, 0);
    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D, this.hasSkin && this.skinTex ? this.skinTex : this.placeholderTex);

    const tSec = this.idleTime;
    const breath = this.breathing ? Math.sin(tSec * 1.9) : 0;
    const walk = this.walkWeight;
    const stride = Math.sin(tSec * 8.4);
    const breathSway = this.breathing ? Math.sin(tSec * 1.9 + 0.4) * 0.02 : 0;

    // Small world-unit vertical bob (0.05 ≈ 0.8 voxel at full run).
    const bob = (this.breathing ? Math.abs(Math.sin(tSec * 1.9)) * 0.02 : 0) + Math.abs(stride) * walk * 0.05;
    const root = mat4Translate(0, bob, 0);
    const voxelToWorld = mat4Scale(1 / 16, 1 / 16, 1 / 16);

    const rotations = new Map<BodyPartKey, Mat4>();
    for (const part of this.parts as PartMesh[]) {
      const rot = mat4Identity(new Float32Array(16));
      switch (part.key) {
        case 'head': {
          const nod = breath * 0.02 + (this.breathing ? Math.sin(tSec * 0.85) * 0.025 : 0);
          mat4RotateX(nod, rot);
          const turn = breathSway + stride * walk * 0.05;
          mat4Multiply(rot, mat4RotateY(turn, new Float32Array(16)), rot);
          break;
        }
        case 'body':
          mat4RotateY(stride * walk * 0.05, rot);
          break;
        case 'armR': {
          mat4RotateX(-stride * 1.0 * walk - breathSway, rot);
          mat4Multiply(rot, mat4RotateZ(-0.055 - (this.breathing ? 0.02 * (0.5 + 0.5 * breath) : 0), new Float32Array(16)), rot);
          break;
        }
        case 'armL': {
          mat4RotateX(stride * 1.0 * walk + breathSway, rot);
          mat4Multiply(rot, mat4RotateZ(0.055 + (this.breathing ? 0.02 * (0.5 + 0.5 * breath) : 0), new Float32Array(16)), rot);
          break;
        }
        case 'legR':
          mat4RotateX(stride * 0.95 * walk, rot);
          break;
        case 'legL':
          mat4RotateX(-stride * 0.95 * walk, rot);
          break;
      }
      rotations.set(part.key, rot);
    }

    // 4a. Base layers: opaque cutout, back-face culled.
    gl.uniform1f(this.skinU.u_alphaCutoff, BASE_ALPHA_CUTOFF);
    for (const part of this.parts as PartMesh[]) {
      const rot = rotations.get(part.key)!;
      const model = this.modelFor(part.pivot, rot, root, voxelToWorld);
      gl.uniformMatrix4fv(this.skinU.u_model, false, model);
      gl.bindVertexArray(part.base.vao);
      gl.drawArrays(gl.TRIANGLES, 0, part.base.count);
    }

    // 4b. Overlay layers: alpha cutout + blending, double-sided (like vanilla
    // and skinview3d). Inflated geometry is in front of the base layer, so the
    // depth test resolves the overlap without z-fighting, while the inside of
    // an overlay shell stays visible through gaps in the outer faces.
    gl.enable(gl.BLEND);
    gl.blendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA);
    gl.disable(gl.CULL_FACE);
    gl.uniform1f(this.skinU.u_alphaCutoff, OVERLAY_ALPHA_CUTOFF);
    for (const part of this.parts as PartMesh[]) {
      if (!this.overlayFor(part.key)) continue;
      const rot = rotations.get(part.key)!;
      const model = this.modelFor(part.pivot, rot, root, voxelToWorld);
      gl.uniformMatrix4fv(this.skinU.u_model, false, model);
      gl.bindVertexArray(part.overlay.vao);
      gl.drawArrays(gl.TRIANGLES, 0, part.overlay.count);
    }

    // 5. Cape, hinged at the top edge behind the shoulders.
    if (this.capeVisible && this.overlay.cape && this.capeMesh && this.capeTex) {
      const leanBase = 0.16;
      const flutter = walk * (0.26 + Math.sin(tSec * 8.4) * 0.09) + (this.breathing ? Math.sin(tSec * 1.9 + 0.9) * 0.02 : 0);
      const swing = walk * Math.sin(tSec * 8.4 + 1.1) * 0.06;
      // Positive X rotation moves points below the hinge towards -z (away
      // from the back); the old negative angle pushed the cape into the body.
      const capeRot = mat4Multiply(
        mat4RotateX(leanBase + flutter, new Float32Array(16)),
        mat4RotateZ(swing, new Float32Array(16)),
        new Float32Array(16),
      );
      const capeModel = this.modelFor(CAPE_HINGE, capeRot, root, voxelToWorld);
      gl.uniformMatrix4fv(this.skinU.u_model, false, capeModel);
      gl.uniform1f(this.skinU.u_alphaCutoff, OVERLAY_ALPHA_CUTOFF);
      gl.bindTexture(gl.TEXTURE_2D, this.capeTex);
      gl.bindVertexArray(this.capeMesh.vao);
      gl.drawArrays(gl.TRIANGLES, 0, this.capeMesh.count);
    }

    gl.disable(gl.BLEND);
    gl.bindVertexArray(null);
  }

  private overlayFor(key: BodyPartKey): boolean {
    switch (key) {
      case 'head':
        return this.overlay.hat;
      case 'body':
        return this.overlay.jacket;
      case 'armR':
      case 'armL':
        return this.overlay.sleeves;
      case 'legR':
      case 'legL':
        return this.overlay.pants;
    }
  }

  private uploadImage(tex: WebGLTexture, w: number, h: number, rgba: Uint8Array) {
    const gl = this.gl;
    gl.bindTexture(gl.TEXTURE_2D, tex);
    gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, w, h, 0, gl.RGBA, gl.UNSIGNED_BYTE, rgba);
    gl.generateMipmap(gl.TEXTURE_2D);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST_MIPMAP_LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
    // No anisotropy: nearest-neighbour magnification keeps the classic pixel look.
  }

  // ── Pointer interaction ────────────────────────────────────────────────────

  private attachPointer(signal: AbortSignal) {
    const el = this.canvas;
    const down = (e: PointerEvent) => {
      if (e.pointerType === 'mouse' && e.button !== 0) return;
      this.dragging = true;
      this.dragYawVelocity = 0;
      this.lastPointer = { x: e.clientX, y: e.clientY, t: performance.now() };
      try {
        el.setPointerCapture(e.pointerId);
      } catch {
        /* ignore */
      }
      el.classList.add('grabbing');
      e.preventDefault();
    };
    const move = (e: PointerEvent) => {
      if (!this.dragging || !this.lastPointer) return;
      const now = performance.now();
      const dx = e.clientX - this.lastPointer.x;
      const dy = e.clientY - this.lastPointer.y;
      const dt = Math.max(1, now - this.lastPointer.t) / 1000;
      this.lastPointer = { x: e.clientX, y: e.clientY, t: now };
      this.spin += dx * 0.012;
      this.dragYawVelocity = Math.max(-6, Math.min(6, (dx * 0.012) / dt));
      this.orbit = clampOrbit({ ...this.orbit, pitch: this.orbit.pitch + dy * 0.007 }, 2, 9, 0.95);
      this.renderOnce();
    };
    const up = (e: PointerEvent) => {
      if (!this.dragging) return;
      this.dragging = false;
      this.lastPointer = null;
      try {
        el.releasePointerCapture(e.pointerId);
      } catch {
        /* ignore */
      }
      el.classList.remove('grabbing');
      if (Math.abs(this.dragYawVelocity) > 0.001) this.schedule();
    };
    const wheel = (e: WheelEvent) => {
      e.preventDefault();
      this.orbit.distance = clampOrbit({ ...this.orbit, distance: this.orbit.distance + e.deltaY * 0.0025 }, 3.4, 9).distance;
      this.renderOnce();
    };
    const key = (e: KeyboardEvent) => {
      if (e.key === 'ArrowLeft') this.spin -= 0.2;
      else if (e.key === 'ArrowRight') this.spin += 0.2;
      else if (e.key === 'ArrowUp') this.orbit.pitch = clampOrbit({ ...this.orbit, pitch: this.orbit.pitch - 0.1 }, 2, 9, 0.95).pitch;
      else if (e.key === 'ArrowDown') this.orbit.pitch = clampOrbit({ ...this.orbit, pitch: this.orbit.pitch + 0.1 }, 2, 9, 0.95).pitch;
      else if (e.key === '+' || e.key === '=') this.orbit.distance = clampOrbit({ ...this.orbit, distance: this.orbit.distance - 0.45 }, 3.4, 9).distance;
      else if (e.key === '-') this.orbit.distance = clampOrbit({ ...this.orbit, distance: this.orbit.distance + 0.45 }, 3.4, 9).distance;
      else return;
      e.preventDefault();
      this.dragYawVelocity = 0;
      this.renderOnce();
    };
    el.addEventListener('pointerdown', down, { signal });
    el.addEventListener('pointermove', move, { signal });
    el.addEventListener('pointerup', up, { signal });
    el.addEventListener('pointercancel', up, { signal });
    el.addEventListener('wheel', wheel, { signal, passive: false });
    el.addEventListener('keydown', key, { signal });
  }

  private handleResize() {
    const rect = this.canvas.getBoundingClientRect();
    if (rect.width < 1 || rect.height < 1) return;
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const w = Math.max(1, Math.round(rect.width * dpr));
    const h = Math.max(1, Math.round(rect.height * dpr));
    if (w !== this.width || h !== this.height || dpr !== this.dpr) {
      this.width = w;
      this.height = h;
      this.dpr = dpr;
      this.canvas.width = w;
      this.canvas.height = h;
      this.renderOnce();
    }
  }

  // ── Teardown ──────────────────────────────────────────────────────────────

  dispose() {
    if (this.disposed) return;
    this.disposed = true;
    this.paused = true;
    if (this.raf) cancelAnimationFrame(this.raf);
    this.raf = 0;
    this.resizeObserver?.disconnect();
    this.resizeObserver = null;
    document.removeEventListener('visibilitychange', this.visibilityHandler);
    this.canvas.removeEventListener('webglcontextlost', this.contextLostHandler);
    this.canvas.removeEventListener('webglcontextrestored', this.contextRestoredHandler);
    this.pointerAbort?.abort();
    this.pointerAbort = null;
    this.canvas.classList.remove('grabbing');

    const gl = this.gl;
    try {
      if (this.gpuReady && !gl.isContextLost()) {
        const meshes: (GpuMesh | null)[] = [this.bgMesh, this.shadowMesh, this.capeMesh];
        for (const p of this.parts) meshes.push(p.base, p.overlay);
        for (const m of meshes) {
          if (!m) continue;
          gl.deleteVertexArray(m.vao);
          gl.deleteBuffer(m.buffer);
        }
        for (const t of [this.skinTex, this.capeTex, this.placeholderTex]) if (t) gl.deleteTexture(t);
        for (const p of [this.skinProg, this.simpleProg, this.bgProg]) if (p) gl.deleteProgram(p);
      }
    } catch {
      /* context may already be lost */
    }
    this.gpuReady = false;
    this.parts = [];
    this.bgMesh = this.shadowMesh = this.capeMesh = null;
    this.skinTex = this.capeTex = this.placeholderTex = null;
    this.skinProg = this.simpleProg = this.bgProg = null;
    this.skinPixels = null;
    this.capePixels = null;
    // Deterministically lose the context so repeated mount/unmount cycles never
    // accumulate GL contexts, and release the backing store.
    try {
      gl.getExtension('WEBGL_lose_context')?.loseContext();
    } catch {
      /* ignore */
    }
    this.canvas.width = 1;
    this.canvas.height = 1;
  }
}

/** Re-export helpers used by tests and the viewer. */
export { mat4Perspective, mat4Multiply };
export type { Mat4 };
