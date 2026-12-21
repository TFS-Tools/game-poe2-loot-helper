import { existsSync } from 'node:fs';
import { open, readFile, type FileHandle } from 'node:fs/promises';
import { join } from 'node:path';

/** The game's Bundles2 folder: real files (Steam, Epic) or inside Content.ggpk (GGG's own launcher). */
export interface GameSource {
  /** Path relative to Bundles2. */
  read(path: string): Promise<Uint8Array>;
  close(): Promise<void>;
}

export async function openGameSource(gameDir: string): Promise<GameSource> {
  const dir = join(gameDir, 'Bundles2');
  if (existsSync(join(dir, '_.index.bin'))) return { read: (path) => readFile(join(dir, path)), close: async () => {} };
  return GgpkSource.open(join(gameDir, 'Content.ggpk'));
}

interface Entry {
  name: string;
  /** Folders: offsets of the entries in it. */
  children?: number[];
  /** Files: where the content is. */
  start: number;
  size: number;
}

/**
 * Content.ggpk is a list of records (u32 length, 4-letter tag, ...). PDIR = folder, FILE = file; both have
 * a UTF-16 name with its length in characters (including the end mark) and a 32-byte hash before it.
 */
class GgpkSource implements GameSource {
  private folders = new Map<string, Map<string, Entry>>();
  private constructor(
    private file: FileHandle,
    private root: Entry,
  ) {}

  static async open(path: string): Promise<GgpkSource> {
    const file = await open(path, 'r');
    try {
      const head = await bytes(file, 0, 20);
      if (head.toString('latin1', 4, 8) !== 'GGPK') throw new Error('Content.ggpk has an unknown format');
      return new GgpkSource(file, await entry(file, Number(head.readBigUInt64LE(12))));
    } catch (err) {
      await file.close();
      throw err;
    }
  }

  private async list(key: string, folder: Entry): Promise<Map<string, Entry>> {
    let map = this.folders.get(key);
    if (!map) {
      map = new Map();
      for (const at of folder.children ?? []) {
        const e = await entry(this.file, at);
        map.set(e.name.toLowerCase(), e);
      }
      this.folders.set(key, map);
    }
    return map;
  }

  async read(path: string): Promise<Uint8Array> {
    let at = this.root;
    let key = '';
    for (const part of `bundles2/${path}`.toLowerCase().split('/')) {
      const next = (await this.list(key, at)).get(part);
      if (!next) throw new Error(`${path} is not in Content.ggpk`);
      at = next;
      key += `/${part}`;
    }
    return bytes(this.file, at.start, at.size);
  }

  close = () => this.file.close();
}

async function bytes(file: FileHandle, at: number, size: number): Promise<Buffer> {
  const b = Buffer.alloc(size);
  const { bytesRead } = await file.read(b, 0, size, at);
  if (bytesRead !== size) throw new Error('Content.ggpk is cut off');
  return b;
}

async function entry(file: FileHandle, at: number): Promise<Entry> {
  const head = await bytes(file, at, 16);
  const length = head.readUInt32LE(0);
  const tag = head.toString('latin1', 4, 8);
  const nameSize = head.readUInt32LE(8) * 2;
  if ((tag !== 'PDIR' && tag !== 'FILE') || nameSize < 2 || nameSize > 2048) throw new Error('Content.ggpk has an unknown format');
  const nameAt = at + (tag === 'PDIR' ? 16 : 12) + 32;
  const name = (await bytes(file, nameAt, nameSize)).toString('utf16le', 0, nameSize - 2);
  const start = nameAt + nameSize;
  if (tag === 'FILE') return { name, start, size: at + length - start };
  const count = head.readUInt32LE(12);
  const list = await bytes(file, start, count * 12);
  return { name, start, size: 0, children: Array.from({ length: count }, (_, i) => Number(list.readBigUInt64LE(i * 12 + 4))) };
}
