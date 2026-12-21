import { spawn } from 'node:child_process';
import type { PictureRequest } from '../shared/pictures';
import { findGameDir } from './gamedir';

export interface PictureResult {
  /** Key → data URL. */
  pictures: Record<string, string>;
  /** Keys that could not be read this time (unlike those the game has no picture for). */
  failed: string[];
}
type ReadPictures = (items: PictureRequest[], signal: AbortSignal) => Promise<PictureResult>;

const RETRY_MS = 60_000;
const MAX_RETRY_MS = 30 * 60_000;
const TIMEOUT_MS = 30_000;

/**
 * Item and gem pictures from the installed game. Only those on the character page are kept, only in
 * memory; nothing is written to disk.
 */
export class GamePictures {
  private wanted: PictureRequest[] = [];
  /** Key → data URL; null = the game has no picture for it. */
  private known = new Map<string, string | null>();
  private running: AbortController | null = null;
  private retry: NodeJS.Timeout | null = null;
  private failures = 0;
  private stopped = false;

  constructor(
    private read: ReadPictures,
    private changed: (pictures: Record<string, string>) => void,
    private log: (line: string) => void,
  ) {}

  /** Sets what is on the page: drops all other pictures and reads the missing ones in the background. */
  show(items: PictureRequest[]) {
    if (this.stopped) return;
    this.wanted = items;
    const keys = new Set(items.map((i) => i.key));
    for (const key of this.known.keys()) if (!keys.has(key)) this.known.delete(key);
    if (!this.running && !this.retry) void this.load();
  }

  /** The pictures read so far. */
  all(): Record<string, string> {
    return Object.fromEntries([...this.known].filter((e): e is [string, string] => e[1] !== null));
  }

  /** At exit: ends a running read and forgets everything. */
  stop() {
    this.stopped = true;
    this.running?.abort();
    if (this.retry) clearTimeout(this.retry);
    this.retry = null;
    this.wanted = [];
    this.known.clear();
  }

  private missing = () => this.wanted.filter((i) => !this.known.has(i.key));

  private async load() {
    // The page can change during a read, so look again after each one.
    for (let items = this.missing(); items.length; items = this.missing()) {
      const run = (this.running = new AbortController());
      let failed = true;
      try {
        const res = await this.read(items, run.signal);
        if (this.stopped) return;
        const bad = new Set(res.failed);
        const wanted = new Set(this.wanted.map((i) => i.key));
        for (const { key } of items) if (!bad.has(key) && wanted.has(key)) this.known.set(key, res.pictures[key] ?? null);
        failed = bad.size > 0;
        if (Object.keys(res.pictures).length) this.changed(this.all());
      } catch (err) {
        if (this.stopped) return;
        this.log(`pictures not available: ${err instanceof Error ? err.message : String(err)}`);
      } finally {
        this.running = null;
      }
      if (failed) {
        this.retry = setTimeout(() => {
          this.retry = null;
          void this.load();
        }, Math.min(RETRY_MS * 2 ** this.failures++, MAX_RETRY_MS));
        this.retry.unref?.();
        return;
      }
      this.failures = 0;
    }
  }
}

/** Reads pictures with dist/icons.mjs in a process of its own (the app exe in Node mode). */
export function pictureReader(script: string, log: (line: string) => void): ReadPictures {
  return async (items, signal) => {
    const dir = await findGameDir();
    if (!dir) throw new Error('no Path of Exile 2 installation was found');
    const started = Date.now();
    const out = await new Promise<string>((resolve, reject) => {
      const child = spawn(process.execPath, [script, dir], { env: { ...process.env, ELECTRON_RUN_AS_NODE: '1' }, windowsHide: true, timeout: TIMEOUT_MS, signal });
      let stdout = '';
      let stderr = '';
      child.stdout.setEncoding('utf8').on('data', (d: string) => (stdout += d));
      child.stderr.setEncoding('utf8').on('data', (d: string) => (stderr += d));
      child.on('error', reject);
      child.on('close', (code) => (code === 0 ? resolve(stdout) : reject(new Error(stderr.trim().slice(-500) || `the reader stopped with ${code}`))));
      child.stdin.on('error', () => {}); // reported by 'close'
      child.stdin.end(JSON.stringify(items));
    });
    const res = JSON.parse(out) as PictureResult & { errors: string[] };
    log(`pictures: ${Object.keys(res.pictures).length} of ${items.length} read from the game in ${Date.now() - started} ms`);
    for (const e of res.errors) log(`picture: ${e}`);
    return res;
  };
}
