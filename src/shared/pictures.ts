import type { Gem, ItemInfo, Overview } from './types';

/** An item or gem whose picture is wanted. */
export interface PictureRequest {
  /** Key of the answer. */
  key: string;
  /** Items: title and base name. */
  title?: string;
  base?: string;
  unique?: boolean;
  /** Gems: ids from the game's tables. */
  gemId?: string;
  effectId?: string;
}

export const itemPictureKey = (item: ItemInfo) => item.name;
export const gemPictureKey = (gem: Gem) => `gem:${gem.gemId ?? gem.effectId ?? gem.name}`;

/** Everything on the character page that has a picture, each once. */
export function pictureRequests(ov: Overview | undefined): PictureRequest[] {
  const all = new Map<string, PictureRequest>();
  for (const { item } of [...(ov?.gear ?? []), ...(ov?.jewels ?? [])]) {
    if (item) all.set(itemPictureKey(item), { key: itemPictureKey(item), title: item.title, base: item.base, unique: item.rarity === 'UNIQUE' || item.rarity === 'RELIC' });
  }
  for (const gem of (ov?.gemGroups ?? []).flatMap((g) => g.gems)) {
    if (gem.gemId || gem.effectId) all.set(gemPictureKey(gem), { key: gemPictureKey(gem), gemId: gem.gemId, effectId: gem.effectId });
  }
  return [...all.values()];
}
