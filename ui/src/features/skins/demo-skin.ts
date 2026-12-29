/**
 * Procedural demo skins and capes for mock mode (and as a default texture).
 * Generates standard 64x64 RGBA layouts with correct base + overlay UVs.
 */
import { encodePng } from '../../lib/png';

export class Canvas {
  readonly data: Uint8Array;
  constructor(
    readonly w: number,
    readonly h: number,
  ) {
    this.data = new Uint8Array(w * h * 4);
  }
  px(x: number, y: number, r: number, g: number, b: number, a = 255) {
    if (x < 0 || y < 0 || x >= this.w || y >= this.h) return;
    const i = (y * this.w + x) * 4;
    this.data[i] = clamp(r);
    this.data[i + 1] = clamp(g);
    this.data[i + 2] = clamp(b);
    this.data[i + 3] = clamp(a);
  }
  rect(x: number, y: number, w: number, h: number, r: number, g: number, b: number, a = 255) {
    for (let yy = y; yy < y + h; yy++) for (let xx = x; xx < x + w; xx++) this.px(xx, yy, r, g, b, a);
  }
  clearRect(x: number, y: number, w: number, h: number) {
    this.rect(x, y, w, h, 0, 0, 0, 0);
  }
  /** Fill every pixel of a UV box with a base colour plus subtle per-pixel noise. */
  fill(x: number, y: number, w: number, h: number, rgb: RGB, noise = 6) {
    for (let yy = 0; yy < h; yy++) {
      for (let xx = 0; xx < w; xx++) {
        const n = (((xx * 7 + yy * 13) % 5) - 2) * noise * 0.5;
        this.px(x + xx, y + yy, rgb[0] + n, rgb[1] + n, rgb[2] + n, 255);
      }
    }
  }
  overlay(x: number, y: number, w: number, h: number, rgb: RGB) {
    for (let yy = 0; yy < h; yy++) {
      for (let xx = 0; xx < w; xx++) {
        const n = (((xx * 5 + yy * 11) % 3) - 1) * 5;
        this.px(x + xx, y + yy, rgb[0] + n, rgb[1] + n, rgb[2] + n, 255);
      }
    }
  }
  /** Copy from another canvas, optionally mirrored horizontally (for left limbs). */
  copyFrom(src: Canvas, sx: number, sy: number, w: number, h: number, dx: number, dy: number, mirror = false, sw = src.w) {
    for (let yy = 0; yy < h; yy++) {
      for (let xx = 0; xx < w; xx++) {
        const srcX = mirror ? w - 1 - xx : xx;
        const si = ((sy + yy) * sw + (sx + srcX)) * 4;
        const di = ((dy + yy) * this.w + (dx + xx)) * 4;
        this.data.set(src.data.subarray(si, si + 4), di);
      }
    }
  }
}

export type RGB = [number, number, number];

function clamp(v: number) {
  return Math.max(0, Math.min(255, Math.round(v)));
}

/** Standard 64x32 skin → 64x64: mirror the right leg and arm into the left-side slots. */
export function upgradeLegacySkin(src: Canvas): Canvas {
  const out = new Canvas(64, 64);
  // Copy the legacy 64x32 sheets pixel-for-pixel (source stride is 64, same as the destination).
  out.copyFrom(src, 0, 0, 64, 32, 0, 0);
  // Left leg base slot (16, 48) ← mirrored right leg base (0, 16)
  out.copyFrom(src, 0, 16, 16, 16, 16, 48, true);
  // Left arm base slot (32, 48) ← mirrored right arm base (40, 16)
  out.copyFrom(src, 40, 16, 16, 16, 32, 48, true);
  return out;
}

// ── UV layout (standard 64x64) ─────────────────────────────────────────
// Head: base (0,0,32,16); overlay (32,0,32,16)
// Body: base (16,16,24,16); overlay (16,32,24,16)
// Right arm: base (40,16,16,16); overlay (40,32,16,16)
// Right leg: base (0,16,16,16); overlay (0,32,16,16)
// Left arm: base (32,48,16,16); overlay (48,48,16,16)
// Left leg: base (16,48,16,16); overlay (0,48,16,16)

function face(c: Canvas, ox: number, oy: number, skin: RGB, eye: RGB, blush = true) {
  // front face is at (ox+8, oy+8) 8x8
  const fx = ox + 8;
  const fy = oy + 8;
  // eyes at rows 4-5
  for (const ex of [1, 5]) {
    c.px(fx + ex, fy + 4, 250, 250, 250);
    c.px(fx + ex + 1, fy + 4, eye[0], eye[1], eye[2]);
    c.px(fx + ex, fy + 5, eye[0], eye[1], eye[2]);
    const dark = darken(eye, 0.6);
    c.px(fx + ex + 1, fy + 5, dark[0], dark[1], dark[2]);
  }
  if (blush) {
    c.px(fx + 1, fy + 6, skin[0] + 30, skin[1] - 10, skin[2] - 10);
    c.px(fx + 6, fy + 6, skin[0] + 30, skin[1] - 10, skin[2] - 10);
  }
  // mouth
  c.px(fx + 3, fy + 6, 120, 70, 70);
  c.px(fx + 4, fy + 6, 120, 70, 70);
}

function darken(c: RGB, f: number): RGB {
  return [c[0] * f, c[1] * f, c[2] * f];
}

/** Head overlay: hair on top/sides/back + a fringe on the front. */
function hairOverlay(c: Canvas, color: RGB) {
  const ox = 32;
  const oy = 0;
  // top (8..15, 0..7)
  c.rect(ox + 8, oy, 8, 8, color[0], color[1], color[2]);
  // bottom of head (16..23, 0..7) - skip
  c.clearRect(ox + 16, oy, 8, 8);
  // right side (0..7, 8..15) and left side (16..23, 8..15)
  c.rect(ox, oy + 8, 8, 4, color[0], color[1], color[2]);
  c.rect(ox + 16, oy + 8, 8, 4, color[0], color[1], color[2]);
  // back (24..31, 8..15)
  c.rect(ox + 24, oy + 8, 8, 7, color[0], color[1], color[2]);
  // front fringe (8..15, 8..15) rows 0-2 with uneven edge
  c.rect(ox + 8, oy + 8, 8, 2, color[0], color[1], color[2]);
  c.rect(ox + 8, oy + 10, 3, 1, color[0], color[1], color[2]);
  c.rect(ox + 12, oy + 10, 2, 1, color[0], color[1], color[2]);
}

function bodyOverlay(c: Canvas, rgb: RGB, mask?: (x: number, y: number) => boolean) {
  // jacket overlay: (16,32,24,16) — front face is at (20, 52) 8x12
  for (let yy = 0; yy < 16; yy++) {
    for (let xx = 0; xx < 24; xx++) {
      if (!mask || mask(xx, yy)) c.px(16 + xx, 32 + yy, rgb[0], rgb[1], rgb[2], 255);
      else c.clearRect(16 + xx, 32 + yy, 1, 1);
    }
  }
}

function armOverlay(c: Canvas, ox: number, oy: number, rgb: RGB, mask?: (x: number, y: number) => boolean) {
  for (let yy = 0; yy < 16; yy++) {
    for (let xx = 0; xx < 16; xx++) {
      if (!mask || mask(xx, yy)) c.px(ox + xx, oy + yy, rgb[0], rgb[1], rgb[2], 255);
      else c.clearRect(ox + xx, oy + yy, 1, 1);
    }
  }
}

function legOverlay(c: Canvas, ox: number, oy: number, rgb: RGB) {
  for (let yy = 0; yy < 16; yy++) {
    for (let xx = 0; xx < 16; xx++) c.px(ox + xx, oy + yy, rgb[0], rgb[1], rgb[2], 255);
  }
}

export interface SkinPalette {
  skin: RGB;
  hair: RGB;
  eye: RGB;
  shirt: RGB;
  shirtAlt: RGB;
  pants: RGB;
  shoes: RGB;
  accent: RGB;
}

export const SKIN_PALETTES: Record<string, SkinPalette> = {
  verdant: {
    skin: [236, 190, 150],
    hair: [64, 44, 30],
    eye: [58, 158, 92],
    shirt: [34, 122, 74],
    shirtAlt: [232, 234, 226],
    pants: [46, 52, 62],
    shoes: [28, 30, 36],
    accent: [27, 217, 106],
  },
  ember: {
    skin: [238, 196, 160],
    hair: [190, 84, 44],
    eye: [220, 130, 50],
    shirt: [120, 46, 38],
    shirtAlt: [242, 196, 110],
    pants: [56, 42, 40],
    shoes: [30, 24, 24],
    accent: [250, 170, 80],
  },
  azure: {
    skin: [228, 188, 152],
    hair: [40, 70, 120],
    eye: [80, 150, 230],
    shirt: [34, 84, 150],
    shirtAlt: [220, 236, 250],
    pants: [40, 46, 70],
    shoes: [26, 28, 40],
    accent: [110, 190, 250],
  },
  dusk: {
    skin: [206, 168, 150],
    hair: [40, 34, 52],
    eye: [170, 110, 230],
    shirt: [70, 50, 108],
    shirtAlt: [236, 224, 250],
    pants: [36, 34, 48],
    shoes: [22, 20, 28],
    accent: [190, 130, 250],
  },
  sand: {
    skin: [214, 170, 130],
    hair: [230, 210, 150],
    eye: [90, 140, 80],
    shirt: [190, 160, 100],
    shirtAlt: [250, 246, 232],
    pants: [90, 74, 60],
    shoes: [52, 40, 32],
    accent: [240, 210, 120],
  },
};

function drawSkinBase(c: Canvas, p: SkinPalette) {
  // head base
  c.fill(0, 0, 32, 16, p.skin);
  // hair on top of the head + back/side
  c.fill(8, 0, 8, 8, p.hair, 4);
  c.fill(0, 8, 8, 3, p.hair, 4);
  c.fill(16, 8, 8, 3, p.hair, 4);
  c.fill(24, 8, 8, 8, p.hair, 4);
  c.fill(8, 8, 8, 1, p.hair, 4);
  face(c, 0, 0, p.skin, p.eye);

  // body base
  c.fill(16, 16, 24, 16, p.shirt);
  // shirt details: front is (20,20) 8x12 and back (32,20)
  c.rect(31, 20, 2, 12, p.shirtAlt[0], p.shirtAlt[1], p.shirtAlt[2]);
  c.rect(24, 21, 1, 9, p.shirtAlt[0], p.shirtAlt[1], p.shirtAlt[2]);
  c.rect(20, 28, 8, 1, darken(p.shirt, 0.7)[0], darken(p.shirt, 0.7)[1], darken(p.shirt, 0.7)[2]);
  // stripe on back
  c.rect(32, 23, 8, 2, p.accent[0], p.accent[1], p.accent[2]);

  // arms base — right arm (40,16) and left arm (32,48)
  for (const [ox, oy] of [
    [40, 16],
    [32, 48],
  ] as const) {
    c.fill(ox, oy, 16, 16, p.shirt);
    // sleeve cuff + hand
    const fy = oy + 4;
    c.rect(ox + 4, fy + 4, 4, 3, p.skin[0], p.skin[1], p.skin[2]);
    c.rect(ox + 8, fy + 4, 4, 3, p.skin[0], p.skin[1], p.skin[2]);
    c.rect(ox + 12, fy + 3, 4, 4, p.skin[0], p.skin[1], p.skin[2]);
    c.rect(ox, fy + 3, 4, 4, p.skin[0], p.skin[1], p.skin[2]);
    c.rect(ox + 4, fy + 3, 8, 1, p.shirtAlt[0], p.shirtAlt[1], p.shirtAlt[2]);
  }

  // legs base — right (0,16) and left (16,48)
  for (const [ox, oy] of [
    [0, 16],
    [16, 48],
  ] as const) {
    c.fill(ox, oy, 16, 16, p.pants);
    // shoes (bottom 3 rows of the 12-high faces)
    c.rect(ox + 4, oy + 4 + 9, 8, 3, p.shoes[0], p.shoes[1], p.shoes[2]);
    c.rect(ox + 0, oy + 4 + 9, 4, 3, p.shoes[0], p.shoes[1], p.shoes[2]);
    c.rect(ox + 12, oy + 4 + 9, 4, 3, p.shoes[0], p.shoes[1], p.shoes[2]);
  }
}

function drawSkinOverlays(c: Canvas, p: SkinPalette, opts?: { hat?: boolean; jacket?: boolean; sleeves?: boolean; pants?: boolean; hoodie?: boolean }) {
  const hat = opts?.hat ?? true;
  const jacket = opts?.jacket ?? true;
  const sleeves = opts?.sleeves ?? true;
  const pants = opts?.pants ?? true;
  if (hat) hairOverlay(c, opts?.hoodie ? p.shirt : p.hair);
  if (jacket) {
    bodyOverlay(c, p.shirtAlt, (x, y) => {
      // leave the centre front open like an open jacket
      if (x >= 9 && x <= 11 && y >= 4 && y < 14) return false;
      return y >= 2;
    });
  }
  if (sleeves) {
    armOverlay(c, 40, 32, p.accent, (_x, y) => y < 6);
    armOverlay(c, 48, 48, p.accent, (_x, y) => y < 6);
  }
  if (pants) {
    legOverlay(c, 0, 32, darken(p.pants, 0.82));
    legOverlay(c, 0, 48, darken(p.pants, 0.82));
  }
}

export function drawSkinRgba(palette: SkinPalette | string = 'verdant', opts?: Parameters<typeof drawSkinOverlays>[2]): Uint8Array {
  const p = typeof palette === 'string' ? (SKIN_PALETTES[palette] ?? SKIN_PALETTES.verdant) : palette;
  const c = new Canvas(64, 64);
  drawSkinBase(c, p);
  drawSkinOverlays(c, p, opts);
  return c.data;
}

export async function generateSkinPng(palette: SkinPalette | string = 'verdant', opts?: Parameters<typeof drawSkinOverlays>[2]): Promise<Uint8Array> {
  return encodePng(64, 64, drawSkinRgba(palette, opts));
}

export function makeDemoSkin(palette: string, opts?: Parameters<typeof drawSkinOverlays>[2]): Uint8Array {
  const p = SKIN_PALETTES[palette] ?? SKIN_PALETTES.verdant;
  const c = new Canvas(64, 64);
  drawSkinBase(c, p);
  drawSkinOverlays(c, p, opts);
  return c.data;
}

// ── Capes: 64x32 standard layout, elytra-like, front (1..10, 1..16) and back (12..21, 1..16) ──
import { CAPE_STYLES, bytesToDataUrl, capeRgba, rgbaToPngBytes } from './cape';

export { CAPE_STYLES };

export async function generateCapePng(style: string = 'verdant'): Promise<Uint8Array> {
  return encodePng(64, 32, capeRgba(style));
}

/** Synchronous small PNG bytes for mock previews/icons. */
export function capePngBytes(style: string = 'verdant'): Uint8Array {
  return rgbaToPngBytes(64, 32, capeRgba(style));
}

export { bytesToDataUrl };
