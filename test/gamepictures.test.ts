import { existsSync } from 'node:fs';
import { inflateSync } from 'node:zlib';
import { describe, expect, it, vi } from 'vitest';
import { ddsToPng } from '../src/icons/dds';
import { choosePicture, type ArtTables } from '../src/icons/art';
import { GameTable } from '../src/icons/table';
import { pictureRequests } from '../src/shared/pictures';
import type { Overview } from '../src/shared/types';
import { GamePictures } from '../src/main/gamepictures';

/** Uncompressed DDS as the game stores item pictures (RGBA, 148-byte header). */
function dds(width: number, height: number, pixels: number[][], format = 28): Uint8Array {
  const b = Buffer.alloc(148 + width * height * 4);
  b.write('DDS ', 0, 'latin1');
  b.writeUInt32LE(124, 4);
  b.writeUInt32LE(height, 12);
  b.writeUInt32LE(width, 16);
  b.write('DX10', 84, 'latin1');
  b.writeUInt32LE(format, 128);
  pixels.forEach((p, i) => b.set(p, 148 + i * 4));
  return b;
}

function readPng(png: Buffer) {
  const width = png.readUInt32BE(16);
  const height = png.readUInt32BE(20);
  const at = png.indexOf('IDAT');
  const raw = inflateSync(png.subarray(at + 4, at + 4 + png.readUInt32BE(at - 4)));
  const pixels: number[][] = [];
  for (let y = 0; y < height; y++) for (let x = 0; x < width; x++) pixels.push([...raw.subarray(y * (width * 4 + 1) + 1 + x * 4, y * (width * 4 + 1) + 5 + x * 4)]);
  return { width, height, pixels };
}

describe('game pictures', () => {
  it('converts a picture to PNG', () => {
    const px = [[255, 0, 0, 255], [0, 255, 0, 128], [0, 0, 255, 0], [9, 8, 7, 6]];
    expect(readPng(ddsToPng(dds(2, 2, px), 'Art/2DItems/Belts/B.dds'))).toEqual({ width: 2, height: 2, pixels: px });
  });

  it('puts the three flask layers on top of each other: back, liquid, front', () => {
    const front = [[10, 20, 30, 255], [0, 0, 0, 0]];
    const back = [[1, 1, 1, 255], [100, 100, 100, 255]];
    const liquid = [[200, 0, 0, 255], [200, 0, 0, 0]];
    const row = [...front, ...back, ...liquid];
    expect(readPng(ddsToPng(dds(6, 1, row), 'Art/2DItems/Flasks/F.dds'))).toEqual({ width: 2, height: 1, pixels: [front[0], back[1]] });
  });

  it('refuses unknown formats and cut-off files', () => {
    expect(() => ddsToPng(dds(1, 1, [[0, 0, 0, 0]], 98), 'x')).toThrow(/format/);
    expect(() => ddsToPng(dds(4, 4, []).subarray(0, 160), 'x')).toThrow(/size/);
  });

  it('chooses by unique name, otherwise by base', () => {
    const t: ArtTables = { uniques: new Map([['Headhunter', ['u/gone.dds', 'u/hh.dds']]]), bases: new Map([['Heavy Belt', ['b/belt.dds']]]), supports: new Map(), effects: new Map(), items: new Map() };
    const exists = (p: string) => p !== 'u/gone.dds';
    expect(choosePicture({ key: 'a', title: 'Headhunter', base: 'Heavy Belt', unique: true }, t, exists)).toBe('u/hh.dds');
    expect(choosePicture({ key: 'b', title: 'Grim Knot', base: 'Heavy Belt' }, t, exists)).toBe('b/belt.dds');
    // A unique never gets the picture of its base.
    expect(choosePicture({ key: 'c', title: 'Unknown', base: 'Heavy Belt', unique: true }, t, exists)).toBeUndefined();
  });

  it('chooses gem icons: support, skill, otherwise the gem itself', () => {
    const t: ArtTables = { uniques: new Map(), bases: new Map(), supports: new Map([['G/Sup', 'sup.dds']]), effects: new Map([['NovaPlayer', 'nova.dds']]), items: new Map([['G/Sup', 'gem1.dds'], ['G/Rare', 'gem2.dds'], ['G/Nova', 'gem3.dds']]) };
    const pick = (gemId?: string, effectId?: string) => choosePicture({ key: 'g', gemId, effectId }, t, () => true);
    expect(pick('G/Sup', 'SupPlayer')).toBe('sup.dds');
    expect(pick('G/Nova', 'NovaPlayer')).toBe('nova.dds');
    expect(pick(undefined, 'NovaPlayer')).toBe('nova.dds'); // granted by an item
    expect(pick('G/Rare', 'RarePlayer')).toBe('gem2.dds');
    expect(pick('G/None')).toBeUndefined();
  });

  it('decodes BC1 icons, with and without transparency', () => {
    const block = (c0: number, c1: number, bits: number) => {
      const b = Buffer.alloc(8);
      b.writeUInt16LE(c0, 0);
      b.writeUInt16LE(c1, 2);
      b.writeUInt32LE(bits, 4);
      return b;
    };
    // First four pixels use the colours 0, 1, 2, 3.
    const icon = (b: Buffer) => { const d = Buffer.concat([dds(4, 4, [], 71).subarray(0, 148), b]); return readPng(ddsToPng(d, 'icon.dds')).pixels.slice(0, 4); };
    expect(icon(block(0xf800, 0x001f, 0b11100100))).toEqual([[255, 0, 0, 255], [0, 0, 255, 255], [170, 0, 85, 255], [85, 0, 170, 255]]);
    expect(icon(block(0x001f, 0xf800, 0b11100100))).toEqual([[0, 0, 255, 255], [255, 0, 0, 255], [128, 0, 128, 255], [0, 0, 0, 0]]);
  });

  it('asks for each item and gem once', () => {
    const gem = { name: 'Ice Nova', support: false, enabled: true, gemId: 'G/Nova', effectId: 'NovaPlayer' };
    const ov = { gear: [{ slot: 'Belt', item: { name: 'X, Heavy Belt', title: 'X', base: 'Heavy Belt', rarity: 'RARE' } }, { slot: 'Helmet', item: null }], jewels: [], gemGroups: [{ gems: [gem, gem, { name: 'Old', support: false, enabled: true }] }] };
    expect(pictureRequests(ov as unknown as Overview)).toEqual([
      { key: 'X, Heavy Belt', title: 'X', base: 'Heavy Belt', unique: false },
      { key: 'gem:G/Nova', gemId: 'G/Nova', effectId: 'NovaPlayer' },
    ]);
    expect(pictureRequests(undefined)).toEqual([]);
  });

  it('reads texts and references from a game table', () => {
    const text = Buffer.concat([Buffer.alloc(8, 0xbb), Buffer.from('Heavy Belt', 'utf16le'), Buffer.alloc(4), Buffer.from('Ring', 'utf16le'), Buffer.alloc(4)]);
    const rows = Buffer.alloc(4 + 2 * 24);
    rows.writeUInt32LE(2, 0);
    rows.writeUInt32LE(8, 4);
    rows.writeUInt32LE(7, 12);
    rows.writeUInt32LE(8 + 20 + 4, 28);
    rows.fill(0xfe, 36, 52);
    const t = new GameTable(Buffer.concat([rows, text]));
    expect(t.text(0)).toEqual(['Heavy Belt', 'Ring']);
    expect(t.ref(8)).toEqual([7, null]);
    expect(() => t.text(20)).toThrow(/layout/);
    expect(() => new GameTable(rows)).toThrow(/format/);
  });
});

describe('GamePictures', () => {
  const item = (name: string) => ({ key: name, base: 'Heavy Belt' });

  it('asks once per item, also for items without a picture', async () => {
    const read = vi.fn(async () => ({ A: 'data:image/png;base64,AA' }));
    const changed = vi.fn();
    const p = new GamePictures(read, changed, () => {});
    expect(p.get([item('A'), item('B')])).toEqual({});
    await vi.waitFor(() => expect(changed).toHaveBeenCalledTimes(1));
    expect(p.get([item('A'), item('B')])).toEqual({ A: 'data:image/png;base64,AA' });
    expect(read).toHaveBeenCalledTimes(1);
  });

  it('does not repeat a failed read at once', async () => {
    const read = vi.fn(async () => { throw new Error('no game'); });
    const log = vi.fn();
    const p = new GamePictures(read, () => {}, log);
    p.get([item('A')]);
    await vi.waitFor(() => expect(log).toHaveBeenCalledTimes(1));
    p.get([item('A')]);
    expect(read).toHaveBeenCalledTimes(1);
  });
});
