/**
 * Pure-PNG encoder/decoder (RGBA8, non-interlaced) used to generate procedural
 * demo skins / capes and to validate PNG headers. Works in browsers and Node
 * (for unit tests) without any DOM dependency.
 */

const CRC_TABLE = (() => {
  const table = new Uint32Array(256);
  for (let n = 0; n < 256; n++) {
    let c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    table[n] = c >>> 0;
  }
  return table;
})();

export function crc32(bytes: Uint8Array, start = 0, end = bytes.length): number {
  let c = 0xffffffff;
  for (let i = start; i < end; i++) c = CRC_TABLE[(c ^ bytes[i]) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}

const PNG_SIG = [137, 80, 78, 71, 13, 10, 26, 10];

function u32be(n: number): Uint8Array {
  return new Uint8Array([(n >>> 24) & 0xff, (n >>> 16) & 0xff, (n >>> 8) & 0xff, n & 0xff]);
}

function readU32(bytes: Uint8Array, at: number): number {
  return ((bytes[at] << 24) | (bytes[at + 1] << 16) | (bytes[at + 2] << 8) | bytes[at + 3]) >>> 0;
}

/** Inflate a zlib stream using the platform's DecompressionStream. */
async function inflateZlib(data: Uint8Array): Promise<Uint8Array> {
  if (typeof DecompressionStream === 'undefined') throw new Error('PNG decoding is not supported in this environment');
  const stream = new Blob([data as BlobPart]).stream().pipeThrough(new DecompressionStream('deflate'));
  const buf = await new Response(stream).arrayBuffer();
  return new Uint8Array(buf);
}

async function deflateZlib(data: Uint8Array): Promise<Uint8Array> {
  if (typeof CompressionStream === 'undefined') {
    // Stored (uncompressed) deflate blocks as a fallback.
    const blocks: number[] = [0x78, 0x01];
    for (let i = 0; i < data.length; i += 65535) {
      const chunk = data.subarray(i, Math.min(i + 65535, data.length));
      const last = i + 65535 >= data.length ? 1 : 0;
      const len = chunk.length;
      blocks.push(last, len & 0xff, len >>> 8, ~len & 0xff, (~len >>> 8) & 0xff);
      for (let j = 0; j < chunk.length; j++) blocks.push(chunk[j]);
    }
    let a = 1;
    let b = 0;
    for (let i = 0; i < data.length; i++) {
      a = (a + data[i]) % 65521;
      b = (b + a) % 65521;
    }
    blocks.push((b >>> 8) & 0xff, b & 0xff, (a >>> 8) & 0xff, a & 0xff);
    return new Uint8Array(blocks);
  }
  const stream = new Blob([data as BlobPart]).stream().pipeThrough(new CompressionStream('deflate'));
  const buf = await new Response(stream).arrayBuffer();
  return new Uint8Array(buf);
}

function paeth(a: number, b: number, c: number): number {
  const p = a + b - c;
  const pa = Math.abs(p - a);
  const pb = Math.abs(p - b);
  const pc = Math.abs(p - c);
  if (pa <= pb && pa <= pc) return a;
  if (pb <= pc) return b;
  return c;
}

/** Encode raw RGBA pixels (width*height*4) into a PNG byte array. */
export async function encodePng(width: number, height: number, rgba: Uint8Array): Promise<Uint8Array> {
  const stride = width * 4;
  const raw = new Uint8Array((stride + 1) * height);
  for (let y = 0; y < height; y++) {
    raw[y * (stride + 1)] = 0;
    raw.set(rgba.subarray(y * stride, y * stride + stride), y * (stride + 1) + 1);
  }
  const compressed = await deflateZlib(raw);

  const chunks: Uint8Array[] = [new Uint8Array(PNG_SIG)];
  const chunk = (type: string, data: Uint8Array) => {
    const out = new Uint8Array(12 + data.length);
    out.set(u32be(data.length), 0);
    for (let i = 0; i < 4; i++) out[4 + i] = type.charCodeAt(i);
    out.set(data, 8);
    out.set(u32be(crc32(out, 4, 8 + data.length)), 8 + data.length);
    chunks.push(out);
  };
  const ihdr = new Uint8Array(13);
  ihdr.set(u32be(width), 0);
  ihdr.set(u32be(height), 4);
  ihdr[8] = 8; // bit depth
  ihdr[9] = 6; // RGBA
  ihdr[10] = 0;
  ihdr[11] = 0;
  ihdr[12] = 0;
  chunk('IHDR', ihdr);
  chunk('IDAT', compressed);
  chunk('IEND', new Uint8Array(0));

  const total = chunks.reduce((n, c) => n + c.length, 0);
  const out = new Uint8Array(total);
  let off = 0;
  for (const c of chunks) {
    out.set(c, off);
    off += c.length;
  }
  return out;
}

export interface DecodedPng {
  width: number;
  height: number;
  /** RGBA pixels, width*height*4. */
  rgba: Uint8Array;
}

/** Quick header check for a PNG (signature + IHDR). */
export function pngSize(bytes: Uint8Array): { width: number; height: number } | null {
  if (bytes.length < 24) return null;
  for (let i = 0; i < 8; i++) if (bytes[i] !== PNG_SIG[i]) return null;
  return { width: readU32(bytes, 16), height: readU32(bytes, 20) };
}

/** Decode a PNG (8-bit, non-interlaced, colour types 2/6/0/4/3) into RGBA. */
export async function decodePng(bytes: Uint8Array): Promise<DecodedPng> {
  if (bytes.length < 33) throw new Error('Not a PNG file');
  for (let i = 0; i < 8; i++) if (bytes[i] !== PNG_SIG[i]) throw new Error('Not a PNG file');
  let off = 8;
  let width = 0;
  let height = 0;
  let bitDepth = 0;
  let colorType = 0;
  let interlace = 0;
  let palette: Uint8Array | null = null;
  let trns: Uint8Array | null = null;
  const idat: Uint8Array[] = [];
  while (off + 8 <= bytes.length) {
    const len = readU32(bytes, off);
    const type = String.fromCharCode(bytes[off + 4], bytes[off + 5], bytes[off + 6], bytes[off + 7]);
    const data = bytes.subarray(off + 8, off + 8 + len);
    if (type === 'IHDR') {
      width = readU32(data, 0);
      height = readU32(data, 4);
      bitDepth = data[8];
      colorType = data[9];
      interlace = data[12];
    } else if (type === 'PLTE') palette = data;
    else if (type === 'tRNS') trns = data;
    else if (type === 'IDAT') idat.push(data);
    else if (type === 'IEND') break;
    off += 12 + len;
  }
  if (!width || !height) throw new Error('PNG has no IHDR chunk');
  if (bitDepth !== 8 || interlace !== 0) throw new Error('Unsupported PNG format (expected 8-bit non-interlaced)');
  const channels = colorType === 6 ? 4 : colorType === 2 ? 3 : colorType === 4 ? 2 : colorType === 0 ? 1 : 1;
  const total = idat.reduce((n, c) => n + c.length, 0);
  const joined = new Uint8Array(total);
  let j = 0;
  for (const c of idat) {
    joined.set(c, j);
    j += c.length;
  }
  const raw = await inflateZlib(joined);
  const bpp = channels;
  const stride = width * bpp;
  const pixels = new Uint8Array(stride * height);
  for (let y = 0; y < height; y++) {
    const filter = raw[y * (stride + 1)];
    const rowStart = y * stride;
    const rawStart = y * (stride + 1) + 1;
    for (let x = 0; x < stride; x++) {
      const value = raw[rawStart + x];
      const a = x >= bpp ? pixels[rowStart + x - bpp] : 0;
      const b = y > 0 ? pixels[rowStart - stride + x] : 0;
      const c = x >= bpp && y > 0 ? pixels[rowStart - stride + x - bpp] : 0;
      let recon = value;
      if (filter === 1) recon = value + a;
      else if (filter === 2) recon = value + b;
      else if (filter === 3) recon = value + ((a + b) >> 1);
      else if (filter === 4) recon = value + paeth(a, b, c);
      pixels[rowStart + x] = recon & 0xff;
    }
  }
  const rgba = new Uint8Array(width * height * 4);
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const si = (y * width + x) * channels;
      const di = (y * width + x) * 4;
      if (colorType === 6) {
        rgba[di] = pixels[si];
        rgba[di + 1] = pixels[si + 1];
        rgba[di + 2] = pixels[si + 2];
        rgba[di + 3] = pixels[si + 3];
      } else if (colorType === 2) {
        rgba[di] = pixels[si];
        rgba[di + 1] = pixels[si + 1];
        rgba[di + 2] = pixels[si + 2];
        rgba[di + 3] = 255;
      } else if (colorType === 4) {
        rgba[di] = rgba[di + 1] = rgba[di + 2] = pixels[si];
        rgba[di + 3] = pixels[si + 1];
      } else if (colorType === 0) {
        rgba[di] = rgba[di + 1] = rgba[di + 2] = pixels[si];
        rgba[di + 3] = 255;
      } else if (colorType === 3 && palette) {
        const idx = pixels[si];
        rgba[di] = palette[idx * 3] ?? 0;
        rgba[di + 1] = palette[idx * 3 + 1] ?? 0;
        rgba[di + 2] = palette[idx * 3 + 2] ?? 0;
        rgba[di + 3] = trns && idx < trns.length ? trns[idx] : 255;
      }
    }
  }
  return { width, height, rgba };
}

/** Convert bytes to base64 (browser + Node). */
export function bytesToBase64(bytes: Uint8Array): string {
  let binary = '';
  const chunk = 0x8000;
  for (let i = 0; i < bytes.length; i += chunk) {
    binary += String.fromCharCode(...bytes.subarray(i, i + chunk));
  }
  return typeof btoa === 'function' ? btoa(binary) : Buffer.from(bytes).toString('base64');
}

export function base64ToBytes(b64: string): Uint8Array {
  const clean = b64.includes(',') ? b64.slice(b64.indexOf(',') + 1) : b64;
  if (typeof atob === 'function') {
    const bin = atob(clean);
    const out = new Uint8Array(bin.length);
    for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
    return out;
  }
  return new Uint8Array(Buffer.from(clean, 'base64'));
}
