import { describe, expect, it } from 'vitest';
import { effectChanges, fitsProfile, modEffects, profileOf } from '../src/shared/effects';

const melee = profileOf({ Str: 200, Dex: 60, Int: 40 }, { attack: true, spell: false, minion: false });
const caster = profileOf({ Str: 40, Dex: 150, Int: 200 }, { attack: false, spell: true, minion: false });

describe('fitsProfile', () => {
  it('dims speed, damage and defences of other characters, also if they have an effect', () => {
    expect(fitsProfile('25% increased Cast Speed', true, melee)).toBe(false);
    expect(fitsProfile('10% increased Spell Damage', true, melee)).toBe(false);
    expect(fitsProfile('12% increased Attack Speed', true, melee)).toBe(true);
    expect(fitsProfile('12% increased Attack Speed', true, caster)).toBe(false);
    expect(fitsProfile('+80 to maximum Energy Shield', true, melee)).toBe(false);
    expect(fitsProfile('+80 to Armour', true, melee)).toBe(true);
    expect(fitsProfile('+80 to Evasion Rating', true, caster)).toBe(true);
    expect(fitsProfile('Minions deal 20% increased Damage', true, melee)).toBe(false);
  });

  it('keeps mods every character can use', () => {
    for (const t of ['+30% to Fire Resistance', '+90 to maximum Life', '+20 to Intelligence', '30% increased Movement Speed', '+30 to Spirit', '15% increased Rarity of Items found'])
      expect(fitsProfile(t, false, melee)).toBe(true);
  });

  it('lets the calculated effect decide the rest', () => {
    expect(fitsProfile('20% increased Fire Damage', true, melee)).toBe(true);
    expect(fitsProfile('15% increased Light Radius', false, melee)).toBe(false);
    expect(fitsProfile('Bonded: +20 to maximum Life', false, melee)).toBe(false);
  });

  it('dims nothing by skill type if the type is unknown', () => {
    const p = profileOf({ Str: 100 }, { attack: false, spell: false, minion: false });
    expect(fitsProfile('25% increased Cast Speed', true, p)).toBe(true);
  });
});

describe('effectChanges', () => {
  it('shows amounts, resistances above the cap, and EHP only without a direct stat', () => {
    expect(effectChanges({ Life: 1000, TotalEHP: 5000 }, { Life: 1230, TotalEHP: 6000 })).toEqual([{ key: 'Life', label: 'Life', delta: 230, unit: '', good: true }]);
    expect(effectChanges({ FireResist: 75, FireResistTotal: 80 }, { FireResist: 75, FireResistTotal: 95 })).toEqual([
      { key: 'FireResistTotal', label: 'Fire res', delta: 15, unit: '%', good: true },
    ]);
    expect(effectChanges({ TotalEHP: 5000 }, { TotalEHP: 4900.4 }).map((c) => [c.label, c.delta])).toEqual([['EHP', -100]]);
    expect(effectChanges({ CombinedDPS: 100_000 }, { CombinedDPS: 100_010 })).toEqual([]);
  });
});

describe('modEffects', () => {
  const skill = { attack: true, spell: false, minion: false };
  const mod = { text: '+50 to maximum Life', kind: 'explicit' as const, without: { Life: 950 } };
  it('counts a mod of the new item as a gain and one of the old item as a loss', () => {
    const part = { full: { Life: 1000 }, mods: [mod], skill };
    expect(modEffects(part, 'gained', melee)[0].changes[0].delta).toBe(50);
    expect(modEffects(part, 'lost', melee)[0].changes[0]).toMatchObject({ delta: -50, good: false });
  });
  it('dims lines Path of Building does not know', () => {
    expect(modEffects({ full: {}, mods: [{ ...mod, inactive: true, without: {} }], skill }, 'gained', melee)[0].dim).toBe(true);
  });
});
