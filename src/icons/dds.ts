import { crc32, deflateSync } from 'node:zlib';
import { decodeBc1 } from './bc1';

const HEADER = 148; // DDS header with DX10 part
const DXGI_RGBA8 = 28;
const DXGI_BC1 = 71;

/** One picture from the game files as a PNG file: items are uncompressed, gem icons BC1. */
export function ddsToPng(dds: Uint8Array, path: string): Buffer {
  const b = Buffer.from(dds.buffer, dds.byteOffset, dds.byteLength);
  if (b.length < HEADER || b.toString('latin1', 0, 4) !== 'DDS ' || b.toString('latin1', 84, 88) !== 'DX10') {
    throw new Error(`${path}: unknown picture format`);
  }
  const height = b.readUInt32LE(12);
  const width = b.readUInt32LE(16);
  const format = b.readUInt32LE(128);
  if (format !== DXGI_RGBA8 && format !== DXGI_BC1) throw new Error(`${path}: unknown picture format`);
  const size = format === DXGI_BC1 ? Math.ceil(width / 4) * Math.ceil(height / 4) * 8 : width * height * 4;
  if (!width || !height || b.length < HEADER + size) throw new Error(`${path}: wrong picture size`);
  const data = b.subarray(HEADER, HEADER + size);
  const pixels = format === DXGI_BC1 ? decodeBc1(data, width, height) : data;
  // Flasks: front, back and liquid lie next to each other.
  if (/\/flasks\//i.test(path) && width > height) return encodePng(stackFlask(pixels, width, height), Math.floor(width / 3), height);
  return encodePng(pixels, width, height);
}

function stackFlask(src: Uint8Array, width: number, height: number): Uint8Array {
  const w = Math.floor(width / 3);
  const out = new Uint8Array(w * height * 4);
  for (const layer of [1, 2, 0]) {
    for (let y = 0; y < height; y++) {
      for (let x = 0; x < w; x++) {
        const s = (y * width + layer * w + x) * 4;
        const d = (y * w + x) * 4;
        const a = src[s + 3] / 255;
        const below = (out[d + 3] / 255) * (1 - a);
        const total = a + below;
        if (!total) continue;
        for (let c = 0; c < 3; c++) out[d + c] = Math.round((src[s + c] * a + out[d + c] * below) / total);
        out[d + 3] = Math.round(total * 255);
      }
    }
  }
  return out;
}

/** RGBA pixels as a PNG file. */
export function encodePng(rgba: Uint8Array, width: number, height: number): Buffer {
  const chunk = (type: string, data: Buffer) => {
    const body = Buffer.concat([Buffer.from(type, 'latin1'), data]);
    const out = Buffer.alloc(body.length + 8);
    out.writeUInt32BE(data.length, 0);
    body.copy(out, 4);
    out.writeUInt32BE(crc32(body), body.length + 4);
    return out;
  };
  const head = Buffer.alloc(13);
  head.writeUInt32BE(width, 0);
  head.writeUInt32BE(height, 4);
  head.set([8, 6, 0, 0, 0], 8); // 8 bits, RGBA
  const rows = Buffer.alloc(height * (width * 4 + 1));
  for (let y = 0; y < height; y++) rows.set(rgba.subarray(y * width * 4, (y + 1) * width * 4), y * (width * 4 + 1) + 1);
  return Buffer.concat([Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]), chunk('IHDR', head), chunk('IDAT', deflateSync(rows)), chunk('IEND', Buffer.alloc(0))]);
}
