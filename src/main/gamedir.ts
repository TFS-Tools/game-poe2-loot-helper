import { execFile } from 'node:child_process';
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { promisify } from 'node:util';

const GAME = 'Path of Exile 2';
const UNINSTALL = 'Microsoft\\Windows\\CurrentVersion\\Uninstall';

/** Output of `reg query <key>` with the given extra arguments (fixed texts only); '' if the key does not exist. */
type QueryRegistry = (key: string, ...args: string[]) => Promise<string>;

export const queryRegistry: QueryRegistry = async (key, ...args) => {
  try {
    // reg.exe answers in the console's code page; 65001 = UTF-8 keeps folders like "Müller" intact.
    const command = `"chcp 65001>nul & reg.exe query "${key}" ${args.join(' ')}"`;
    return (await promisify(execFile)('cmd.exe', ['/d', '/s', '/c', command], { windowsHide: true, windowsVerbatimArguments: true, maxBuffer: 32 * 1024 * 1024, timeout: 10_000 })).stdout;
  } catch {
    return '';
  }
};

/** Text values per registry key from reg.exe's output. */
export function parseRegistry(out: string): Record<string, string>[] {
  const keys: Record<string, string>[] = [];
  for (const line of out.split(/\r?\n/)) {
    if (/^HKEY_/.test(line)) keys.push({});
    const m = /^ {4}(.+?) {4}REG_(?:EXPAND_)?SZ {4}(.*)$/.exec(line);
    if (m && keys.length) keys[keys.length - 1][m[1]] = m[2].trim();
  }
  return keys;
}

/** Library folders from Steam's libraryfolders.vdf. */
export function parseSteamLibraries(vdf: string): string[] {
  return [...vdf.matchAll(/"path"\s+"([^"]+)"/g)].map((m) => m[1].replace(/\\\\/g, '\\'));
}

/** Steam, Epic: Bundles2 folder. GGG's own launcher: one Content.ggpk file. */
const isGame = (dir: string) => existsSync(join(dir, 'Bundles2', '_.index.bin')) || existsSync(join(dir, 'Content.ggpk'));

function steamFolders(steam: string): string[] {
  let libraries: string[] = [];
  try {
    libraries = parseSteamLibraries(readFileSync(join(steam, 'steamapps', 'libraryfolders.vdf'), 'utf8'));
  } catch {
    // no library list: only the main folder
  }
  return [steam, ...libraries].map((l) => join(l, 'steamapps', 'common', GAME));
}

function epicFolders(manifests: string): string[] {
  let files: string[] = [];
  try {
    files = readdirSync(manifests).filter((f) => f.endsWith('.item'));
  } catch {
    // Epic is not installed
  }
  return files.flatMap((f) => {
    try {
      const m = JSON.parse(readFileSync(join(manifests, f), 'utf8')) as Record<string, unknown>;
      return m.DisplayName === GAME && typeof m.InstallLocation === 'string' ? [m.InstallLocation] : [];
    } catch {
      return [];
    }
  });
}

/**
 * The installed game, from the places the launchers register it: Steam (all libraries), GGG's own
 * launcher, Epic, and the Windows list of installed programs. COMPANION_GAME_DIR overrides the search.
 */
export async function findGameDir(
  query: QueryRegistry = queryRegistry,
  epicManifests = join(process.env.ProgramData ?? 'C:\\ProgramData', 'Epic', 'EpicGamesLauncher', 'Data', 'Manifests'),
): Promise<string | undefined> {
  const own = process.env.COMPANION_GAME_DIR;
  if (own) return isGame(own) ? own : undefined;

  const steam = [['HKCU\\Software\\Valve\\Steam', 'SteamPath'], ['HKLM\\SOFTWARE\\WOW6432Node\\Valve\\Steam', 'InstallPath'], ['HKLM\\SOFTWARE\\Valve\\Steam', 'InstallPath']];
  for (const [key, name] of steam) {
    const dir = parseRegistry(await query(key, '/v', name))[0]?.[name];
    const found = dir && steamFolders(dir).find(isGame);
    if (found) return found;
  }
  for (const root of ['HKCU\\Software', 'HKLM\\SOFTWARE\\WOW6432Node', 'HKLM\\SOFTWARE']) {
    const dir = parseRegistry(await query(`${root}\\GrindingGearGames\\${GAME}`, '/v', 'InstallLocation'))[0]?.InstallLocation;
    if (dir && isGame(dir)) return dir;
  }
  const epic = epicFolders(epicManifests).find(isGame);
  if (epic) return epic;
  for (const root of ['HKCU\\Software', 'HKLM\\SOFTWARE', 'HKLM\\SOFTWARE\\WOW6432Node']) {
    const entry = parseRegistry(await query(`${root}\\${UNINSTALL}`, '/s')).find((e) => e.DisplayName === GAME && e.InstallLocation && isGame(e.InstallLocation));
    if (entry) return entry.InstallLocation;
  }
  return undefined;
}
