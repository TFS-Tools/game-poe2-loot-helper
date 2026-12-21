import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { openGameSource } from '../src/icons/source';
import { findGameDir, parseRegistry, parseSteamLibraries, queryRegistry } from '../src/main/gamedir';

let root: string;
beforeEach(() => { root = mkdtempSync(join(tmpdir(), 'poe2-dir-')); });
afterEach(() => rmSync(root, { recursive: true, force: true }));

const bundles = (dir: string) => {
  mkdirSync(join(dir, 'Bundles2'), { recursive: true });
  writeFileSync(join(dir, 'Bundles2', '_.index.bin'), 'index');
  return dir;
};
/** Registry with the given keys; everything else does not exist. */
const registry = (keys: Record<string, string>) => async (key: string) => keys[key] ?? '';
const value = (key: string, name: string, data: string) => `\r\n${key.replace(/^HKLM/, 'HKEY_LOCAL_MACHINE').replace(/^HKCU/, 'HKEY_CURRENT_USER')}\r\n    ${name}    REG_SZ    ${data}\r\n\r\n`;
const UNINSTALL = 'HKLM\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall';

describe('findGameDir', () => {
  it('parses reg.exe output, also with spaces in the data', () => {
    expect(parseRegistry(value('HKEY_X\\A', 'DisplayName', 'Path of Exile 2') + value('HKEY_X\\B', 'InstallLocation', 'C:\\My Games\\PoE2'))).toEqual([
      { DisplayName: 'Path of Exile 2' },
      { InstallLocation: 'C:\\My Games\\PoE2' },
    ]);
  });

  it.runIf(process.platform === 'win32')('asks the real registry', async () => {
    const key = 'HKLM\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion';
    expect(parseRegistry(await queryRegistry(key, '/v', 'SystemRoot'))[0]?.SystemRoot).toMatch(/^[A-Z]:\\/i);
    expect(await queryRegistry('HKCU\\Software\\does not exist 4711')).toBe('');
  });

  it('reads Steam library folders', () => {
    expect(parseSteamLibraries('"path"\t\t"C:\\\\Steam"\n"path"\t\t"D:\\\\Games"')).toEqual(['C:\\Steam', 'D:\\Games']);
  });

  it('finds a second Steam library, also if only the machine-wide key exists', async () => {
    const steam = join(root, 'Steam');
    const game = bundles(join(root, 'lib 2', 'steamapps', 'common', 'Path of Exile 2'));
    mkdirSync(join(steam, 'steamapps'), { recursive: true });
    writeFileSync(join(steam, 'steamapps', 'libraryfolders.vdf'), `"path" "${join(root, 'lib 2').replace(/\\/g, '\\\\')}"`);
    const key = 'HKLM\\SOFTWARE\\WOW6432Node\\Valve\\Steam';
    expect(await findGameDir(registry({ [key]: value(key, 'InstallPath', steam) }), join(root, 'none'))).toBe(game);
  });

  it('finds the folder named by an uninstall entry, but not Path of Exile 1', async () => {
    const one = bundles(join(root, 'one'));
    const two = join(root, 'two');
    mkdirSync(two);
    writeFileSync(join(two, 'Content.ggpk'), '');
    const entry = (id: string, name: string, dir: string) => `\r\n${id}\r\n    DisplayName    REG_SZ    ${name}\r\n    InstallLocation    REG_SZ    ${dir}\r\n`;
    expect(await findGameDir(registry({ [UNINSTALL]: entry('HKEY_X\\1', 'Path of Exile', one) }), join(root, 'none'))).toBeUndefined();
    expect(await findGameDir(registry({ [UNINSTALL]: entry('HKEY_X\\1', 'Path of Exile', one) + entry('HKEY_X\\2', 'Path of Exile 2', two) }), join(root, 'none'))).toBe(two);
  });

  it("finds the folder of GGG's own launcher and of Epic", async () => {
    const own = bundles(join(root, 'own'));
    const key = 'HKCU\\Software\\GrindingGearGames\\Path of Exile 2';
    expect(await findGameDir(registry({ [key]: value(key, 'InstallLocation', own) }), join(root, 'none'))).toBe(own);
    const epic = bundles(join(root, 'epic'));
    const manifests = join(root, 'Manifests');
    mkdirSync(manifests);
    writeFileSync(join(manifests, 'broken.item'), '{');
    writeFileSync(join(manifests, 'a.item'), JSON.stringify({ DisplayName: 'Path of Exile 2', InstallLocation: epic }));
    expect(await findGameDir(registry({}), manifests)).toBe(epic);
  });

  it('ignores an entry whose folder has no game files', async () => {
    const key = 'HKCU\\Software\\GrindingGearGames\\Path of Exile 2';
    expect(await findGameDir(registry({ [key]: value(key, 'InstallLocation', root) }), join(root, 'none'))).toBeUndefined();
  });
});

/** Small Content.ggpk: GGPK → root folder → Bundles2 → (Folders → a.bin, _.index.bin). */
function ggpk(): Buffer {
  const parts: Buffer[] = [];
  let at = 28;
  const add = (tag: string, name: string, count: number | null, body: Buffer) => {
    const text = Buffer.from(`${name}\0`, 'utf16le');
    const head = Buffer.alloc(count === null ? 12 : 16);
    head.write(tag, 4, 'latin1');
    head.writeUInt32LE(name.length + 1, 8);
    if (count !== null) head.writeUInt32LE(count, 12);
    const rec = Buffer.concat([head, Buffer.alloc(32), text, body]);
    rec.writeUInt32LE(rec.length, 0);
    parts.push(rec);
    at += rec.length;
    return at - rec.length;
  };
  const folder = (name: string, children: number[]) => {
    const body = Buffer.alloc(children.length * 12);
    children.forEach((c, i) => body.writeBigUInt64LE(BigInt(c), i * 12 + 4));
    return add('PDIR', name, children.length, body);
  };
  const a = add('FILE', 'a.bin', null, Buffer.from('inner'));
  const index = add('FILE', '_.index.bin', null, Buffer.from('index'));
  const top = folder('', [folder('Bundles2', [folder('Folders', [a]), index])]);
  const head = Buffer.alloc(28);
  head.writeUInt32LE(28, 0);
  head.write('GGPK', 4, 'latin1');
  head.writeUInt32LE(3, 8);
  head.writeBigUInt64LE(BigInt(top), 12);
  return Buffer.concat([head, ...parts]);
}

describe('openGameSource', () => {
  it('reads bundle files from a folder', async () => {
    const s = await openGameSource(bundles(root));
    expect(Buffer.from(await s.read('_.index.bin')).toString()).toBe('index');
    await s.close();
  });

  it('reads bundle files from Content.ggpk', async () => {
    writeFileSync(join(root, 'Content.ggpk'), ggpk());
    const s = await openGameSource(root);
    expect(Buffer.from(await s.read('_.index.bin')).toString()).toBe('index');
    expect(Buffer.from(await s.read('folders/a.bin')).toString()).toBe('inner');
    await expect(s.read('Folders/missing.bin')).rejects.toThrow(/missing\.bin/);
    await s.close();
  });
});
