import { decompressedBundleSize, decompressSliceInBundle, getFileInfo, readIndexBundle } from 'pathofexile-dat/bundles.js';
import type { ArtTables } from './art';
import { openGameSource, type GameSource } from './source';
import { GameTable } from './table';

/** Read-only access to the installed game's bundle files. */
export class GameFiles {
  private constructor(
    private source: GameSource,
    private index: ReturnType<typeof readIndexBundle>,
  ) {}

  static async open(gameDir: string): Promise<GameFiles> {
    const source = await openGameSource(gameDir);
    const packed = await source.read('_.index.bin');
    const raw = new Uint8Array(decompressedBundleSize(packed));
    decompressSliceInBundle(packed, 0, raw);
    return new GameFiles(source, readIndexBundle(raw));
  }

  close = () => this.source.close();

  /** The search in the index is slow (about 10 ms), so each result is kept. */
  private found = new Map<string, ReturnType<typeof getFileInfo>>();

  private info(path: string) {
    const key = path.toLowerCase();
    let info = this.found.get(key);
    if (info === undefined) this.found.set(key, (info = getFileInfo(key, this.index.bundlesInfo, this.index.filesInfo)));
    return info;
  }

  exists = (path: string) => !!path && this.info(path) !== null;

  async read(path: string): Promise<Uint8Array> {
    const info = this.info(path);
    if (!info) throw new Error(`${path} is not in the game files`);
    const out = new Uint8Array(info.size);
    decompressSliceInBundle(await this.source.read(info.bundle), info.offset, out);
    return out;
  }
}

/**
 * Item names and gem ids → picture path. The column offsets follow the community schema (poe-tool-dev/dat-schema);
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

  const ids = baseItems.text(0);
  const byId = (keys: (string | undefined)[], icons: (string | undefined)[]) => {
    const map = new Map<string, string>();
    keys.forEach((key, i) => {
      const icon = icons[i];
      if (key && icon) map.set(key, icon);
    });
    return map;
  };
  const at = <T>(list: T[], row: number | null) => (row === null ? undefined : list[row]);
  const gemItems = (await table('skillgems')).ref(0);
  const supportGems = await table('supportgems');
  const skillIcons = (await table('activeskills')).text(40);
  const granted = await table('grantedeffects');
  const supports = byId(supportGems.ref(0).map((gem) => at(ids, at(gemItems, gem) ?? null)), supportGems.text(20));
  const effects = byId(granted.text(0), granted.ref(80).map((skill) => at(skillIcons, skill)));
  const items = byId(ids, baseItems.ref(124).map((v) => at(paths, v)));
  return { bases, uniques, supports, effects, items };
}
