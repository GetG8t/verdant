/**
 * Procedural demo capes (64x32 RGBA) for mock mode and the mock catalog.
 * Layout follows the standard cape atlas: outside face at (1..11, 1..17),
 * inside face at (12..22, 1..17).
 */
import { Canvas, type RGB } from './demo-skin';

export const CAPE_STYLES: Record<string, { a: RGB; b: RGB; c: RGB }> = {
  verdant: { a: [18, 62, 42], b: [27, 217, 106], c: [228, 240, 226] },
  migrator: { a: [36, 44, 58], b: [102, 168, 255], c: [238, 240, 244] },
  ember: { a: [92, 28, 30], b: [250, 170, 80], c: [252, 232, 200] },
  azure: { a: [20, 50, 92], b: [120, 190, 250], c: [236, 244, 252] },
  royal: { a: [58, 28, 92], b: [190, 130, 250], c: [244, 236, 252] },
};

export function capeRgba(style: string = 'verdant'): Uint8Array {
  const s = CAPE_STYLES[style] ?? CAPE_STYLES.verdant;
  const c = new Canvas(64, 32);
  const draw = (ox: number, oy: number) => {
    c.rect(ox, oy, 10, 16, s.a[0], s.a[1], s.a[2]);
    for (let y = 0; y < 16; y++) {
      for (let x = 0; x < 10; x++) {
        const dx = Math.abs(x - 4.5);
        const leaf = y > 2 && y < 14 && Math.abs(dx - (1 - Math.abs(y - 8) / 6) * 3.2) < 1.1;
        if (leaf) c.px(ox + x, oy + y, s.b[0], s.b[1], s.b[2]);
        if (x === 4 || x === 5) c.px(ox + x, oy + y, s.c[0], s.c[1], s.c[2]);
        if (y <= 1) c.px(ox + x, oy + y, s.c[0], s.c[1], s.c[2]);
      }
    }
    c.rect(ox, oy, 10, 1, s.b[0], s.b[1], s.b[2]);
    c.rect(ox, oy + 15, 10, 1, s.b[0], s.b[1], s.b[2]);
  };
  draw(1, 1);
  draw(12, 1);
  return c.data;
}

/** Minimal PNG encoder used only for tiny preview images (capes, icons) where sync output is convenient. */
export function rgbaToPngBytes(w: number, h: number, rgba: Uint8Array): Uint8Array {
  const raw = new Uint8Array((w * 4 + 1) * h);
  for (let y = 0; y < h; y++) {
    raw[y * (w * 4 + 1)] = 0;
    raw.set(rgba.subarray(y * w * 4, y * w * 4 + w * 4), y * (w * 4 + 1) + 1);
  }
  const z: number[] = [0x78, 0x01];
  for (let i = 0; i < raw.length; i += 65535) {
    const chunk = raw.subarray(i, Math.min(i + 65535, raw.length));
    const last = i + 65535 >= raw.length ? 1 : 0;
    const len = chunk.length;
    z.push(last, len & 0xff, len >>> 8, ~len & 0xff, (~len >>> 8) & 0xff);
    for (let j = 0; j < chunk.length; j++) z.push(chunk[j]);
  }
  let a = 1;
  let b = 0;
  for (let i = 0; i < raw.length; i++) {
    a = (a + raw[i]) % 65521;
    b = (b + a) % 65521;
  }
  z.push((b >>> 8) & 0xff, b & 0xff, (a >>> 8) & 0xff, a & 0xff);

  const table = new Uint32Array(256);
  for (let n = 0; n < 256; n++) {
    let c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    table[n] = c >>> 0;
  }
  const crc = (bytes: number[], start: number, end: number) => {
    let c = 0xffffffff;
    for (let i = start; i < end; i++) c = table[(c ^ bytes[i]) & 0xff] ^ (c >>> 8);
    return (c ^ 0xffffffff) >>> 0;
  };
  const u32 = (n: number) => [(n >>> 24) & 0xff, (n >>> 16) & 0xff, (n >>> 8) & 0xff, n & 0xff];
  const out: number[] = [137, 80, 78, 71, 13, 10, 26, 10];
  const chunk = (type: string, data: number[]) => {
    out.push(...u32(data.length));
    const start = out.length;
    for (let i = 0; i < 4; i++) out.push(type.charCodeAt(i));
    out.push(...data);
    out.push(...u32(crc(out, start, start + 4 + data.length)));
  };
  chunk('IHDR', [...u32(w), ...u32(h), 8, 6, 0, 0, 0]);
  chunk('IDAT', z);
  chunk('IEND', []);
  return new Uint8Array(out);
}

export function bytesToDataUrl(bytes: Uint8Array): string {
  let binary = '';
  for (let i = 0; i < bytes.length; i += 0x8000) binary += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  const b64 = typeof btoa === 'function' ? btoa(binary) : Buffer.from(bytes).toString('base64');
  return `data:image/png;base64,${b64}`;
}

/** Data URL for a 64x32 cape (for <img> previews in the wardrobe). */
export function capeDataUrl(style: string = 'verdant'): string {
  return bytesToDataUrl(rgbaToPngBytes(64, 32, capeRgba(style)));
}

/**
 * Crops the back face of a Minecraft cape atlas so the wardrobe list shows a
 * proper cape icon instead of the whole 64x32 texture sheet.
 */
export async function capeIconDataUrl(bytes: Uint8Array): Promise<string | null> {
  if (typeof document === 'undefined' || typeof createImageBitmap !== 'function') return null;
  const blob = new Blob([bytes as unknown as BlobPart], { type: 'image/png' });
  const bitmap = await createImageBitmap(blob);
  try {
    const canvas = document.createElement('canvas');
    canvas.width = 50;
    canvas.height = 80;
    const ctx = canvas.getContext('2d');
    if (!ctx) return null;
    ctx.imageSmoothingEnabled = false;
    if (bitmap.width >= 64 && bitmap.height >= 32) {
      ctx.drawImage(bitmap, 1, 1, 10, 16, 0, 0, canvas.width, canvas.height);
    } else {
      ctx.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
    }
    return canvas.toDataURL('image/png');
  } finally {
    bitmap.close?.();
  }
}
