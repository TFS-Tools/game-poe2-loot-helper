import { spawn } from 'node:child_process';
import type { PictureRequest } from '../shared/pictures';
import { findGameDir } from './gamedir';

type ReadPictures = (items: PictureRequest[]) => Promise<Record<string, string>>;

const RETRY_MS = 60_000;
const TIMEOUT_MS = 30_000;

/** Item and gem pictures from the installed game, kept in memory. Unknown ones are read in the background. */
export class GamePictures {
  /** Key → data URL; null = the game has no picture for it. */
  private known = new Map<string, string | null>();
  private reading = false;
  private retryAt = 0;

  constructor(
    private read: ReadPictures,
    private changed: () => void,
    private log: (line: string) => void,
  ) {}

  /** The pictures known so far; `changed` is called when more arrive. */
  get(items: PictureRequest[]): Record<string, string> {
    const missing = items.filter((i) => !this.known.has(i.key));
    if (missing.length && !this.reading && Date.now() >= this.retryAt) void this.load(missing);
    const out: Record<string, string> = {};
    for (const i of items) {
      const url = this.known.get(i.key);
      if (url) out[i.key] = url;
    }
    return out;
  }

  private async load(items: PictureRequest[]) {
    this.reading = true;
    try {
      const pictures = await this.read(items);
      for (const i of items) this.known.set(i.key, pictures[i.key] ?? null);
    } catch (err) {
      this.retryAt = Date.now() + RETRY_MS;
      this.log(`pictures not available: ${err instanceof Error ? err.message : String(err)}`);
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
    if (!dir) throw new Error('no Path of Exile 2 installation was found');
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
    log(`pictures: ${Object.keys(res.pictures).length} of ${items.length} read from the game in ${Date.now() - started} ms`);
    for (const e of res.errors) log(`picture: ${e}`);
    return res.pictures;
  };
}
