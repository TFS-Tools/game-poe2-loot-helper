import { readFile } from 'node:fs/promises';
import { join } from 'node:path';
import { decompressedBundleSize, decompressSliceInBundle, getFileInfo, readIndexBundle } from 'pathofexile-dat/bundles.js';
import type { ArtTables } from './art';
import { GameTable } from './table';

/** Read-only access to the installed game's bundle files. */
export class GameFiles {
  private constructor(
    private dir: string,
    private index: ReturnType<typeof readIndexBundle>,
  ) {}

  static async open(gameDir: string): Promise<GameFiles> {
    const dir = join(gameDir, 'Bundles2');
    const packed = await readFile(join(dir, '_.index.bin'));
    const raw = new Uint8Array(decompressedBundleSize(packed));
    decompressSliceInBundle(packed, 0, raw);
    return new GameFiles(dir, readIndexBundle(raw));
  }

  private info(path: string) {
    return getFileInfo(path.toLowerCase(), this.index.bundlesInfo, this.index.filesInfo);
  }

  exists = (path: string) => !!path && this.info(path) !== null;

  async read(path: string): Promise<Uint8Array> {
    const info = this.info(path);
    if (!info) throw new Error(`${path} is not in the game files`);
    const out = new Uint8Array(info.size);
    decompressSliceInBundle(await readFile(join(this.dir, info.bundle)), info.offset, out);
    return out;
  }
}

/**
 * Item name → picture path. The column offsets follow the community schema (poe-tool-dev/dat-schema);
 * if a game patch moves them, the check at the end stops with an error instead of showing wrong pictures.
 */
export async function readArtTables(game: GameFiles): Promise<ArtTables> {
  const table = async (name: string) => new GameTable(await game.read(`data/balance/${name}.datc64`));
  const visuals = await table('itemvisualidentity');
  const baseItems = await table('baseitemtypes');
  const stash = await table('uniquestashlayout');
  const words = await table('words');

  const paths = visuals.text(8);
  const collect = (names: (string | undefined)[], visual: (number | null)[]) => {
    const map = new Map<string, string[]>();
    names.forEach((name, i) => {
      const path = visual[i] === null ? undefined : paths[visual[i]];
      if (!name || !path) return;
      const list = map.get(name);
      if (list) list.push(path);
      else map.set(name, [path]);
    });
    return map;
  };
  const wordTexts = words.text(48);
  const bases = collect(baseItems.text(32), baseItems.ref(124));
  const uniques = collect(
    stash.ref(0).map((w) => (w === null ? undefined : wordTexts[w])),
    stash.ref(16),
  );
  const isArt = (map: Map<string, string[]>, name: string) => map.get(name)?.some((p) => p.startsWith('Art/2DItems/')) ?? false;
  if (!isArt(bases, 'Heavy Belt') || !isArt(uniques, 'Headhunter')) throw new Error('the item tables of this game version have an unknown layout');
  return { bases, uniques };
}
