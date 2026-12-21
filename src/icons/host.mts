import type { PictureRequest } from '../shared/pictures';
import { choosePicture } from './art';
import { ddsToPng } from './dds';
import { GameFiles, readArtTables } from './gamefiles';

/**
 * Item and gem pictures from the installed game – a short-lived process of its own, because the game's file
 * index needs several hundred MB while it is open. Argument: game folder. stdin: PictureRequest[] as
 * JSON. stdout: { pictures: { key: data URL }, failed: keys, errors: string[] } as JSON. Only reads game files.
 */
async function main() {
  const chunks: Buffer[] = [];
  for await (const c of process.stdin) chunks.push(c as Buffer);
  const items = JSON.parse(Buffer.concat(chunks).toString('utf8')) as PictureRequest[];
  const game = await GameFiles.open(process.argv[2]);
  const art = await readArtTables(game);
  const pictures: Record<string, string> = {};
  const failed: string[] = [];
  const errors: string[] = [];
  for (const item of items) {
    const path = choosePicture(item, art, game.exists);
    if (!path) continue;
    try {
      pictures[item.key] = `data:image/png;base64,${ddsToPng(await game.read(path), path).toString('base64')}`;
    } catch (err) {
      failed.push(item.key);
      errors.push(err instanceof Error ? err.message : String(err));
    }
  }
  await game.close();
  process.stdout.write(JSON.stringify({ pictures, failed, errors }));
}

main().catch((err) => {
  process.stderr.write(err instanceof Error ? err.message : String(err));
  process.exitCode = 1;
});
