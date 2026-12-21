import type { PictureRequest } from '../shared/pictures';

/** Picture paths in the game files; several for one name if the game has variants. */
export interface ArtTables {
  bases: Map<string, string[]>;
  uniques: Map<string, string[]>;
  /** Support gem id → icon. */
  supports: Map<string, string>;
  /** Granted effect id → icon of its active skill. */
  effects: Map<string, string>;
  /** Item id → picture of the item. */
  items: Map<string, string>;
}

/** Rare and magic items look like their base; uniques only ever get their own picture. */
export function choosePicture(want: PictureRequest, art: ArtTables, exists: (path: string) => boolean): string | undefined {
  if (want.gemId || want.effectId) {
    // Some support gems have no icon of their own: show the gem itself.
    return [art.supports.get(want.gemId ?? ''), art.effects.get(want.effectId ?? ''), art.items.get(want.gemId ?? '')].find((p) => p && exists(p));
  }
  const paths = want.unique ? art.uniques.get(want.title ?? '') : art.bases.get(want.base ?? '');
  return paths?.find(exists);
}
