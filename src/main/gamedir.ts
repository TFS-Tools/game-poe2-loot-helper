import { execFile } from 'node:child_process';
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { promisify } from 'node:util';

/** Library folders from Steam's libraryfolders.vdf. */
export function parseSteamLibraries(vdf: string): string[] {
  return [...vdf.matchAll(/"path"\s+"([^"]+)"/g)].map((m) => m[1].replace(/\\\\/g, '\\'));
}

/** The Steam installation of Path of Exile 2 (tests can point it elsewhere). */
export async function findGameDir(): Promise<string | undefined> {
  const isGame = (dir: string) => existsSync(join(dir, 'Bundles2', '_.index.bin'));
  const own = process.env.COMPANION_GAME_DIR;
  if (own !== undefined) return isGame(own) ? own : undefined;
  let steam: string | undefined;
  try {
    const { stdout } = await promisify(execFile)('reg.exe', ['query', 'HKCU\\Software\\Valve\\Steam', '/v', 'SteamPath'], { windowsHide: true });
    steam = /SteamPath\s+REG_SZ\s+(.+)/.exec(stdout)?.[1].trim();
  } catch {
    return undefined; // Steam is not installed
  }
  if (!steam) return undefined;
  let libraries: string[] = [];
  try {
    libraries = parseSteamLibraries(readFileSync(join(steam, 'steamapps', 'libraryfolders.vdf'), 'utf8'));
  } catch {
    // no library list: only the main folder
  }
  return [steam, ...libraries].map((l) => join(l, 'steamapps', 'common', 'Path of Exile 2')).find(isGame);
}
