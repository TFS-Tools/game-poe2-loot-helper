import type { ModLine, Overview, Stats } from './types';
import { ROWS, type Change } from './verdict';

/**
 * What each mod of an item does for this character (item with the mod minus item without it, calculated
 * by Path of Building), and whether the mod fits the character – mods that do not fit are dimmed.
 */

/** One mod as the engine returns it: the character's numbers with the item but without this mod. */
export interface ModWithout extends ModLine {
  without: Stats;
}

/** Answer of the engine command "effects" for one side: the checked item or the worn one. */
export interface EffectsPart {
  /** The character's numbers with the whole item. */
  full: Stats;
  mods: ModWithout[];
  skill: SkillKind;
}

export interface SkillKind {
  attack: boolean;
  spell: boolean;
  minion: boolean;
}

export interface ModEffect {
  text: string;
  /** What equipping the item changes because of this mod (for a lost mod: what goes missing). */
  changes: Change[];
  dim: boolean;
}

export interface SkillChange {
  name: string;
  before: number;
  after: number;
}

/** Filled step by step after the verdict. */
export interface ItemEffects {
  slot: string;
  gained?: ModEffect[];
  lost?: ModEffect[];
  skills?: SkillChange[];
  /** More is being calculated. */
  pending?: boolean;
}

export interface Profile extends SkillKind {
  armour: boolean;
  evasion: boolean;
  energyShield: boolean;
}

/** Strength → armour, Dexterity → evasion, Intelligence → energy shield; close attributes count together. */
export function profileOf(stats: Overview['stats'], skill: SkillKind): Profile {
  const { Str = 0, Dex = 0, Int = 0 } = stats;
  const enough = Math.max(Str, Dex, Int) * 0.6;
  const known = skill.attack || skill.spell || skill.minion;
  return {
    attack: skill.attack || !known,
    spell: skill.spell || !known,
    minion: skill.minion || !known,
    armour: Str >= enough,
    evasion: Dex >= enough,
    energyShield: Int >= enough,
  };
}

const anyOf = (text: string, rules: [RegExp, boolean][]): boolean | undefined => {
  const hits = rules.filter(([re]) => re.test(text));
  return hits.length ? hits.some(([, ok]) => ok) : undefined;
};

/** Does this mod fit the character? Without a rule for it, the calculated effect decides. */
export function fitsProfile(text: string, hasEffect: boolean, p: Profile): boolean {
  if (/^Bonded:/.test(text)) return hasEffect; // works for some classes only
  return (
    anyOf(text, [[/\b(minions?|companions?)\b/i, p.minion]]) ??
    anyOf(text, [
      [/\b(attacks?|accuracy|melee)\b/i, p.attack],
      [/\b(spells?|cast)\b/i, p.spell],
    ]) ??
    // Useful for every character.
    anyOf(text, [[/\b(resistances?|life|mana|spirit|movement speed|strength|dexterity|intelligence|attributes?|rarity of items)\b/i, true]]) ??
    anyOf(text, [
      [/\barmour\b/i, p.armour],
      [/\b(evasion|deflection)\b/i, p.evasion],
      [/\benergy shield\b/i, p.energyShield],
    ]) ??
    hasEffect
  );
}

/** Resistances above the cap still count as an effect of the mod. */
const KEYS = ROWS.filter(([key]) => key !== 'PhysicalMaximumHitTaken').map(([key, label, unit]) => [key.replace(/Resist$/, 'ResistTotal'), label, unit ?? ''] as const);
const MAX_CHANGES = 3;

/** Total amounts, main skill DPS first. Effective HP only where nothing more direct changes. */
export function effectChanges(before: Stats, after: Stats): Change[] {
  const diff = (key: string, factor = 1) => Math.round(((after[key] ?? 0) - (before[key] ?? 0)) * factor * 10) / 10;
  const out: Change[] = [];
  const add = (key: string, label: string, delta: number, unit: '' | '%' = '') => {
    if (delta) out.push({ key, label, delta, unit, good: delta > 0 });
  };
  const dps = diff('CombinedDPS');
  if (Math.abs(dps) >= Math.max(1, (before.CombinedDPS ?? 0) * 0.0005)) add('CombinedDPS', 'DPS', dps);
  add('EffectiveMovementSpeedMod', 'Move speed', diff('EffectiveMovementSpeedMod', 100), '%');
  for (const [key, label, unit] of KEYS) add(key, label, diff(key), unit);
  if (!out.length && Math.abs(diff('TotalEHP')) >= 1) add('TotalEHP', 'EHP', Math.round(diff('TotalEHP')));
  return out.slice(0, MAX_CHANGES);
}

export function modEffects(part: EffectsPart, side: 'gained' | 'lost', profile: Profile): ModEffect[] {
  return part.mods.map((m) => {
    const changes = side === 'gained' ? effectChanges(m.without, part.full) : effectChanges(part.full, m.without);
    return { text: m.text, changes, dim: !!m.inactive || !fitsProfile(m.text, changes.length > 0, profile) };
  });
}
