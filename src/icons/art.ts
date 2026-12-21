/** An item whose picture is wanted. */
export interface PictureRequest {
  /** Key of the answer. */
  key: string;
  title?: string;
  base: string;
  unique?: boolean;
}

/** Picture paths in the game files by item name; several if the game has variants. */
export interface ArtTables {
  bases: Map<string, string[]>;
  uniques: Map<string, string[]>;
}

/** Rare and magic items look like their base; uniques only ever get their own picture. */
export function choosePicture(item: PictureRequest, art: ArtTables, exists: (path: string) => boolean): string | undefined {
  const paths = item.unique ? art.uniques.get(item.title ?? '') : art.bases.get(item.base);
  return paths?.find(exists);
}
