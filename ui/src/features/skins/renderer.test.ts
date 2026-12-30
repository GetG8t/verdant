import { describe, expect, it } from 'vitest';
import {
  CAPE_BOX,
  CAPE_HINGE,
  buildPartGeometry,
  capeVertices,
  characterParts,
  cuboidVertices,
  padTransparent,
  type FaceName,
} from './renderer';
import { mat4OrbitView, mat4RotateX, mat4Scale } from './math';
import { Canvas, upgradeLegacySkin } from './demo-skin';

const ATLAS = 64;
const STRIDE = 8;

interface Vertex {
  x: number;
  y: number;
  z: number;
  u: number;
  v: number;
  nx: number;
  ny: number;
  nz: number;
}

function decode(verts: number[], atlasW = ATLAS, atlasH = ATLAS): Vertex[] {
  const out: Vertex[] = [];
  for (let i = 0; i < verts.length; i += STRIDE) {
    out.push({
      x: verts[i],
      y: verts[i + 1],
      z: verts[i + 2],
      u: verts[i + 3] * atlasW,
      v: verts[i + 4] * atlasH,
      nx: verts[i + 5],
      ny: verts[i + 6],
      nz: verts[i + 7],
    });
  }
  return out;
}

function faceOf(v: Vertex): FaceName {
  if (v.nz === 1) return '+z';
  if (v.nz === -1) return '-z';
  if (v.nx === 1) return '+x';
  if (v.nx === -1) return '-x';
  if (v.ny === 1) return '+y';
  return '-y';
}

/** Independent oracle for the skinview3d `setUVs` net (texels, y down). */
function netRect(face: FaceName, u: number, v: number, w: number, h: number, d: number) {
  switch (face) {
    case '+z':
      return { x0: u + d, y0: v + d, x1: u + d + w, y1: v + d + h };
    case '-z':
      return { x0: u + 2 * d + w, y0: v + d, x1: u + 2 * d + 2 * w, y1: v + d + h };
    case '+x':
      return { x0: u + d + w, y0: v + d, x1: u + w + 2 * d, y1: v + d + h };
    case '-x':
      return { x0: u, y0: v + d, x1: u + d, y1: v + d + h };
    case '+y':
      return { x0: u + d, y0: v, x1: u + d + w, y1: v + d };
    case '-y':
      return { x0: u + d + w, y0: v, x1: u + 2 * w + d, y1: v + d };
  }
}

type Box = { x0: number; y0: number; z0: number; x1: number; y1: number; z1: number };

/** Oracle for where each corner of a cuboid samples its net. */
function oracleUv(face: FaceName, box: Box, v: Vertex, atlas: { u: number; v: number; w: number; h: number; d: number }) {
  const rect = netRect(face, atlas.u, atlas.v, atlas.w, atlas.h, atlas.d);
  const cx = (box.x0 + box.x1) / 2;
  const cy = (box.y0 + box.y1) / 2;
  const cz = (box.z0 + box.z1) / 2;
  const xRight = v.x > cx;
  const yTop = v.y > cy;
  const zFront = v.z > cz;
  switch (face) {
    case '+z':
      return [rect.x0 + (xRight ? atlas.w : 0), rect.y0 + (yTop ? 0 : atlas.h)];
    case '-z':
      // Seen from behind, +x is on the left of the back rectangle.
      return [rect.x0 + (xRight ? 0 : atlas.w), rect.y0 + (yTop ? 0 : atlas.h)];
    case '+x':
      // +x face: the front edge (z+) is on the left of the side rectangle.
      return [rect.x0 + (zFront ? 0 : atlas.d), rect.y0 + (yTop ? 0 : atlas.h)];
    case '-x':
      // -x face: the front edge (z+) is on the right of the side rectangle.
      return [rect.x0 + (zFront ? atlas.d : 0), rect.y0 + (yTop ? 0 : atlas.h)];
    case '+y':
      return [rect.x0 + (xRight ? atlas.w : 0), rect.y0 + (zFront ? atlas.d : 0)];
    case '-y':
      return [rect.x0 + (xRight ? atlas.w : 0), rect.y0 + (zFront ? atlas.d : 0)];
  }
}

function expectNetMapping(verts: number[], box: Box, atlas: { u: number; v: number; w: number; h: number; d: number }) {
  const decoded = decode(verts);
  expect(decoded.length).toBe(36);
  for (const v of decoded) {
    const face = faceOf(v);
    const [eu, ev] = oracleUv(face, box, v, atlas);
    expect(v.u, `${face} u at (${v.x},${v.y},${v.z})`).toBeCloseTo(eu, 5);
    expect(v.v, `${face} v at (${v.x},${v.y},${v.z})`).toBeCloseTo(ev, 5);
    // Each vertex actually lies on the box and on the face its normal names.
    expect(v.x === box.x0 || v.x === box.x1).toBe(true);
    expect(v.y === box.y0 || v.y === box.y1).toBe(true);
    expect(v.z === box.z0 || v.z === box.z1).toBe(true);
    if (face === '+z') expect(v.z).toBe(box.z1);
    if (face === '-z') expect(v.z).toBe(box.z0);
    if (face === '+x') expect(v.x).toBe(box.x1);
    if (face === '-x') expect(v.x).toBe(box.x0);
    if (face === '+y') expect(v.y).toBe(box.y1);
    if (face === '-y') expect(v.y).toBe(box.y0);
  }
}

function expectOutwardWinding(verts: number[]) {
  const d = decode(verts);
  for (let i = 0; i < d.length; i += 3) {
    const [a, b, c] = [d[i], d[i + 1], d[i + 2]];
    const ux = b.x - a.x;
    const uy = b.y - a.y;
    const uz = b.z - a.z;
    const vx = c.x - a.x;
    const vy = c.y - a.y;
    const vz = c.z - a.z;
    const nx = uy * vz - uz * vy;
    const ny = uz * vx - ux * vz;
    const nz = ux * vy - uy * vx;
    // Triangle normal must agree with the declared face normal (CCW from outside).
    expect(nx * a.nx + ny * a.ny + nz * a.nz).toBeGreaterThan(0);
  }
}

describe('skin renderer geometry helpers', () => {
  it('mat4Scale uses the column-major diagonal (x at 0, y at 5, z at 10)', () => {
    const m = mat4Scale(2, 3, 4);
    expect(Array.from(m.slice(0, 16))).toEqual([2, 0, 0, 0, 0, 3, 0, 0, 0, 0, 4, 0, 0, 0, 0, 1]);
  });

  it('orbit view keeps its target centred in front of the camera', () => {
    const view = mat4OrbitView(-0.55, -0.12, 5.4, 1.03);
    // Column-major transform of the target point (0, 1.03, 0, 1).
    const x = view[4] * 1.03 + view[12];
    const y = view[5] * 1.03 + view[13];
    const z = view[6] * 1.03 + view[14];
    expect(x).toBeCloseTo(0, 5);
    expect(y).toBeCloseTo(0, 5);
    expect(z).toBeCloseTo(-5.4, 5);
  });

  it('builds slimmer arms for the Alex model', () => {
    const classic = characterParts('classic');
    const slim = characterParts('slim');
    const width = (parts: typeof classic, key: string) => {
      const part = parts.find((p) => p.key === key)!;
      return part.base.x1 - part.base.x0;
    };
    expect(width(classic, 'armR')).toBe(4);
    expect(width(slim, 'armR')).toBe(3);
    expect(width(classic, 'armL')).toBe(4);
    expect(width(slim, 'armL')).toBe(3);
    expect(width(classic, 'legR')).toBe(4);
    expect(width(slim, 'legR')).toBe(4);
  });

  it('emits 6 faces (36 vertices) with positions, uv and normals per cuboid', () => {
    const part = characterParts('classic')[0];
    const verts = cuboidVertices(part.base, () => [0, 0]);
    // 36 vertices * 8 floats (3 pos + 2 uv + 3 normal)
    expect(verts.length).toBe(36 * 8);
    expect(verts.every((n) => Number.isFinite(n))).toBe(true);
    // Top-left UV (0,0) maps to v=0: the decoded PNG is uploaded top row first.
    expect(verts[3]).toBe(0);
    expect(verts[4]).toBe(0);
  });

  for (const variant of ['classic', 'slim'] as const) {
    it(`maps every base and overlay face of the ${variant} model onto the skinview3d net`, () => {
      const defs = characterParts(variant);
      const geos = buildPartGeometry(variant);
      expect(geos.map((g) => g.key)).toEqual(['head', 'body', 'armR', 'armL', 'legR', 'legL']);
      for (const def of defs) {
        const geo = geos.find((g) => g.key === def.key)!;
        const [w, h, d] = def.size;
        // Base layer: base box + base UV origin.
        expectNetMapping(geo.base, def.base, { u: def.base.u, v: def.base.v, w, h, d });
        // Overlay layer: inflated box, but the UV polygon of the *base* size.
        expectNetMapping(geo.overlay, def.overlay, { u: def.overlay.u, v: def.overlay.v, w, h, d });
        expect(geo.pivot).toEqual(def.pivot);
      }
    });
  }

  it('uses the standard 64x64 atlas origins for every base and overlay part', () => {
    const classic = characterParts('classic');
    const origins = Object.fromEntries(classic.map((p) => [p.key, [p.base.u, p.base.v, p.overlay.u, p.overlay.v]]));
    expect(origins).toEqual({
      head: [0, 0, 32, 0],
      body: [16, 16, 16, 32],
      armR: [40, 16, 40, 32],
      armL: [32, 48, 48, 48],
      legR: [0, 16, 0, 32],
      legL: [16, 48, 0, 48],
    });
  });

  it('inflates overlay boxes by 0.5 voxel on the head and 0.25 on body and limbs', () => {
    for (const variant of ['classic', 'slim'] as const) {
      for (const part of characterParts(variant)) {
        const grow = part.key === 'head' ? 0.5 : 0.25;
        expect(part.overlay.x0).toBeCloseTo(part.base.x0 - grow, 6);
        expect(part.overlay.y0).toBeCloseTo(part.base.y0 - grow, 6);
        expect(part.overlay.z0).toBeCloseTo(part.base.z0 - grow, 6);
        expect(part.overlay.x1).toBeCloseTo(part.base.x1 + grow, 6);
        expect(part.overlay.y1).toBeCloseTo(part.base.y1 + grow, 6);
        expect(part.overlay.z1).toBeCloseTo(part.base.z1 + grow, 6);
      }
    }
    const slim = characterParts('slim');
    const arm = slim.find((p) => p.key === 'armR')!;
    expect(arm.overlay.x1 - arm.overlay.x0).toBeCloseTo(3.5, 6);
    // Overlay UVs must still describe a 3-wide slim arm, not the inflated 3.5 box.
    const geo = buildPartGeometry('slim').find((g) => g.key === 'armR')!;
    const verts = decode(geo.overlay);
    const front = verts.filter((v) => faceOf(v) === '+z');
    const us = front.map((v) => v.u);
    const vs = front.map((v) => v.v);
    expect(Math.min(...us)).toBe(44); // u + d = 40 + 4
    expect(Math.max(...us)).toBe(47); // u + d + 3
    expect(Math.min(...vs)).toBe(36); // v + d = 32 + 4
    expect(Math.max(...vs)).toBe(48); // v + d + h
  });

  it('places limbs and pivots symmetrically around the torso', () => {
    for (const variant of ['classic', 'slim'] as const) {
      const aw = variant === 'slim' ? 3 : 4;
      const byKey = Object.fromEntries(characterParts(variant).map((p) => [p.key, p]));
      expect(byKey.head.base).toMatchObject({ x0: -4, y0: 24, z0: -4, x1: 4, y1: 32, z1: 4 });
      expect(byKey.body.base).toMatchObject({ x0: -4, y0: 12, z0: -2, x1: 4, y1: 24, z1: 2 });
      expect(byKey.armR.base).toMatchObject({ x0: -4 - aw, y0: 12, x1: -4, y1: 24 });
      expect(byKey.armL.base).toMatchObject({ x0: 4, y0: 12, x1: 4 + aw, y1: 24 });
      expect(byKey.legR.base).toMatchObject({ x0: -4, y0: 0, x1: 0, y1: 12 });
      expect(byKey.legL.base).toMatchObject({ x0: 0, y0: 0, x1: 4, y1: 12 });
      expect(byKey.armR.pivot).toEqual([-4 - aw / 2, 24, 0]);
      expect(byKey.armL.pivot).toEqual([4 + aw / 2, 24, 0]);
      expect(byKey.legR.pivot).toEqual([-2, 12, 0]);
      expect(byKey.legL.pivot).toEqual([2, 12, 0]);
      expect(byKey.head.pivot).toEqual([0, 24, 0]);
      // Arms and legs hang down from shoulder/hip pivots; the head sits on y=24.
      expect(byKey.armR.base.y1).toBe(24);
      expect(byKey.legR.base.y1).toBe(12);
    }
  });

  it('winds every face counter-clockwise when viewed from outside', () => {
    for (const variant of ['classic', 'slim'] as const) {
      for (const geo of buildPartGeometry(variant)) {
        expectOutwardWinding(geo.base);
        expectOutwardWinding(geo.overlay);
      }
    }
    expectOutwardWinding(capeVertices(64, 32));
  });

  it('maps the cape net for standard 64x32, raw 22x17 and HD images', () => {
    const cases: [number, number, number][] = [
      [64, 32, 1],
      [22, 17, 1],
      [44, 34, 2],
      [1024, 512, 16],
    ];
    for (const [w, h, s] of cases) {
      const verts = decode(capeVertices(w, h), w, h);
      expect(verts.length).toBe(36);
      const extents = (face: FaceName) => {
        const pts = verts.filter((v) => faceOf(v) === face);
        expect(pts.length).toBe(6);
        return {
          x0: Math.min(...pts.map((p) => p.u)) / s,
          x1: Math.max(...pts.map((p) => p.u)) / s,
          y0: Math.min(...pts.map((p) => p.v)) / s,
          y1: Math.max(...pts.map((p) => p.v)) / s,
        };
      };
      // Minecraft's cape net puts the outside face on the left (x 1..11) and
      // the inside face on the right (x 12..22). x is in cape-net texels at
      // 1x scale.
      const expectExtents = (face: FaceName, x0: number, x1: number, y0: number, y1: number) => {
        const r = extents(face);
        expect(r.x0, `${w}x${h} ${face} x0`).toBeCloseTo(x0, 4);
        expect(r.x1, `${w}x${h} ${face} x1`).toBeCloseTo(x1, 4);
        expect(r.y0, `${w}x${h} ${face} y0`).toBeCloseTo(y0, 4);
        expect(r.y1, `${w}x${h} ${face} y1`).toBeCloseTo(y1, 4);
      };
      expectExtents('-z', 1, 11, 1, 17);
      expectExtents('+z', 12, 22, 1, 17);
      expectExtents('+x', 0, 1, 1, 17);
      expectExtents('-x', 11, 12, 1, 17);
      expectExtents('+y', 1, 11, 0, 1);
      expectExtents('-y', 11, 21, 0, 1);
      // Seen from behind, the image's left edge (u=1) is the player's +x side.
      const outsideLeft = verts.filter((v) => faceOf(v) === '-z' && v.x > 0).map((v) => v.u / s);
      expect(Math.min(...outsideLeft)).toBeCloseTo(1, 4);
      // The +x side is the player's left edge, which samples the left strip
      // (x=0..1) of the cape net.
      const left = verts.filter((v) => faceOf(v) === '+x');
      const frontEdge = left.find((v) => v.z === CAPE_BOX.z1)!;
      const backEdge = left.find((v) => v.z === CAPE_BOX.z0)!;
      expect(frontEdge.u / s).toBeCloseTo(0, 4); // inside face edge (+z)
      expect(backEdge.u / s).toBeCloseTo(1, 4); // outside face edge (-z)
    }
  });

  it('hangs the cape behind the torso and swings it away from the back', () => {
    // Body back plane is at z = -2; the cape sits further back and is 10x16x1.
    expect(CAPE_BOX.x1 - CAPE_BOX.x0).toBe(10);
    expect(CAPE_BOX.y1 - CAPE_BOX.y0).toBe(16);
    expect(CAPE_BOX.z1 - CAPE_BOX.z0).toBe(1);
    expect(CAPE_BOX.z1).toBeLessThan(-2);
    expect(CAPE_HINGE[1]).toBe(CAPE_BOX.y1);
    // A positive X rotation must move points below the hinge towards -z.
    const rot = mat4RotateX(0.3);
    const y = CAPE_BOX.y0 - CAPE_HINGE[1]; // negative: below the hinge
    // Column-major: z' = m[6] * y + m[10] * z, with z = 0 relative to the hinge.
    const zAfter = rot[6] * y;
    expect(zAfter).toBeLessThan(0);
  });

  it('upgrades legacy 64x32 skins by mirroring the right limbs into the left slots', () => {
    const src = new Canvas(64, 32);
    // Unique RGBA per pixel in the right arm (40..56, 16..32) and right leg (0..16, 16..32) regions.
    for (let y = 16; y < 32; y++) {
      for (let x = 0; x < 16; x++) {
        src.px(x, y, 10 + x, 20 + y, 30, 255); // right leg
        src.px(40 + x, y, 100 + x, 120 + y, 140, 255); // right arm
      }
    }
    // Hat layer pixel that must survive the copy.
    src.px(32, 0, 1, 2, 3, 255);
    const out = upgradeLegacySkin(src);
    expect(out.w).toBe(64);
    expect(out.h).toBe(64);
    const px = (x: number, y: number) => Array.from(out.data.slice((y * 64 + x) * 4, (y * 64 + x) * 4 + 4));
    for (let y = 0; y < 16; y++) {
      for (let x = 0; x < 16; x++) {
        // Left leg base slot (16,48) is the mirrored right leg base (0,16).
        expect(px(16 + x, 48 + y), `leg ${x},${y}`).toEqual(px(15 - x, 16 + y));
        // Left arm base slot (32,48) is the mirrored right arm base (40,16).
        expect(px(32 + x, 48 + y), `arm ${x},${y}`).toEqual(px(55 - x, 16 + y));
      }
    }
    expect(px(32, 0)).toEqual([1, 2, 3, 255]);
  });

  it('pads transparent RGB under zero-alpha texels without touching alpha', () => {
    const rgba = new Uint8Array(2 * 2 * 4);
    // One opaque green pixel surrounded by transparent black pixels.
    rgba.set([27, 217, 106, 255], 0);
    const padded = padTransparent(rgba, 2, 2, 2);
    expect(padded.length).toBe(rgba.length);
    expect(padded[3]).toBe(255);
    // Transparent neighbours inherit a non-zero colour so mipmaps do not bleed black.
    expect(padded[4] + padded[5] + padded[6]).toBeGreaterThan(0);
    expect(padded[7]).toBe(0);
  });
});
