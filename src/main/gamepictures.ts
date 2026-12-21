import { spawn } from 'node:child_process';
import type { PictureRequest } from '../icons/art';
import type { ItemInfo } from '../shared/types';
import { findGameDir } from './gamedir';

type ReadPictures = (items: PictureRequest[]) => Promise<Record<string, string>>;

const RETRY_MS = 60_000;
const TIMEOUT_MS = 30_000;

/** Item pictures from the installed game, kept in memory. Unknown items are read in the background. */
export class GamePictures {
  /** Item name → data URL; null = the game has no picture for it. */
  private known = new Map<string, string | null>();
  private reading = false;
  private retryAt = 0;

  constructor(
    private read: ReadPictures,
    private changed: () => void,
    private log: (line: string) => void,
  ) {}

  /** The pictures known so far; `changed` is called when more arrive. */
  get(items: ItemInfo[]): Record<string, string> {
    const missing = items.filter((i) => !this.known.has(i.name));
    if (missing.length && !this.reading && Date.now() >= this.retryAt) void this.load(missing);
    const out: Record<string, string> = {};
    for (const i of items) {
      const url = this.known.get(i.name);
      if (url) out[i.name] = url;
    }
    return out;
  }

  private async load(items: ItemInfo[]) {
    this.reading = true;
    try {
      const pictures = await this.read(items.map((i) => ({ key: i.name, title: i.title, base: i.base, unique: i.rarity === 'UNIQUE' || i.rarity === 'RELIC' })));
      for (const i of items) this.known.set(i.name, pictures[i.name] ?? null);
    } catch (err) {
      this.retryAt = Date.now() + RETRY_MS;
      this.log(`item pictures not available: ${err instanceof Error ? err.message : String(err)}`);
      return;
    } finally {
      this.reading = false;
    }
    this.changed();
  }
}

/** Reads pictures with dist/icons.mjs in a process of its own (the app exe in Node mode). */
export function pictureReader(script: string, log: (line: string) => void): ReadPictures {
  return async (items) => {
    const dir = await findGameDir();
    if (!dir) throw new Error('Path of Exile 2 was not found (only the Steam version is supported)');
    const started = Date.now();
    const out = await new Promise<string>((resolve, reject) => {
      const child = spawn(process.execPath, [script, dir], { env: { ...process.env, ELECTRON_RUN_AS_NODE: '1' }, windowsHide: true, timeout: TIMEOUT_MS });
      let stdout = '';
      let stderr = '';
      child.stdout.setEncoding('utf8').on('data', (d: string) => (stdout += d));
      child.stderr.setEncoding('utf8').on('data', (d: string) => (stderr += d));
      child.on('error', reject);
      child.on('close', (code) => (code === 0 ? resolve(stdout) : reject(new Error(stderr.trim().slice(-500) || `the reader stopped with ${code}`))));
      child.stdin.on('error', () => {}); // reported by 'close'
      child.stdin.end(JSON.stringify(items));
    });
    const res = JSON.parse(out) as { pictures: Record<string, string>; errors: string[] };
    log(`item pictures: ${Object.keys(res.pictures).length} of ${items.length} read from the game in ${Date.now() - started} ms`);
    for (const e of res.errors) log(`item picture: ${e}`);
    return res.pictures;
  };
}
