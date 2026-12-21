/** Decodes a BC1 (DXT1) texture – the format of the gem icons – to RGBA. */
export function decodeBc1(src: Buffer, width: number, height: number): Uint8Array {
  const out = new Uint8Array(width * height * 4);
  const rgb = (c: number) => {
    const r = c >> 11;
    const g = (c >> 5) & 63;
    const b = c & 31;
    return [(r << 3) | (r >> 2), (g << 2) | (g >> 4), (b << 3) | (b >> 2), 255];
  };
  let at = 0;
  for (let by = 0; by < height; by += 4) {
    for (let bx = 0; bx < width; bx += 4, at += 8) {
      const c0 = src.readUInt16LE(at);
      const c1 = src.readUInt16LE(at + 2);
      const [a, b] = [rgb(c0), rgb(c1)];
      const mix = (wa: number, wb: number) => a.map((v, i) => Math.round((v * wa + b[i] * wb) / (wa + wb)));
      // c0 <= c1: one middle colour, and index 3 is transparent.
      const colors = c0 > c1 ? [a, b, mix(2, 1), mix(1, 2)] : [a, b, mix(1, 1), [0, 0, 0, 0]];
      const bits = src.readUInt32LE(at + 4);
      for (let i = 0; i < 16; i++) {
        const x = bx + (i & 3);
        const y = by + (i >> 2);
        if (x < width && y < height) out.set(colors[(bits >>> (i * 2)) & 3], (y * width + x) * 4);
      }
    }
  }
  return out;
}
