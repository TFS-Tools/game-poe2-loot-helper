//! What each mod of an item does for this character (item with the mod minus item without it, calculated
//! by Path of Building), and whether the mod fits the character – mods that do not fit are dimmed.
use crate::{round, round1, verdict::ROWS};
use base::types::{Change, EffectsPart, ModEffect, SkillKind, Stats};
use regex::Regex;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Profile {
    pub attack: bool,
    pub spell: bool,
    pub minion: bool,
    pub armour: bool,
    pub evasion: bool,
    pub energy_shield: bool,
}

/// Which item the mods belong to: the checked one or the worn one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Gained,
    Lost,
}

/// Strength → armour, Dexterity → evasion, Intelligence → energy shield; close attributes count together.
pub fn profile_of(stats: &Stats, skill: SkillKind) -> Profile {
    let [str, dex, int] = ["Str", "Dex", "Int"].map(|k| stats.get(k));
    let enough = str.max(dex).max(int) * 0.6;
    let unknown = !(skill.attack || skill.spell || skill.minion);
    Profile {
        attack: skill.attack || unknown,
        spell: skill.spell || unknown,
        minion: skill.minion || unknown,
        armour: str >= enough,
        evasion: dex >= enough,
        energy_shield: int >= enough,
    }
}

/// None if no rule is about this text, otherwise whether one of the matching rules says yes.
fn any_of(text: &str, rules: &[(&Regex, bool)]) -> Option<bool> {
    rules.iter().filter(|(re, _)| re.is_match(text)).map(|r| r.1).reduce(|a, b| a || b)
}

/// Does this mod fit the character? Without a rule for it, the calculated effect decides.
pub fn fits_profile(text: &str, has_effect: bool, p: &Profile) -> bool {
    if text.starts_with("Bonded:") {
        return has_effect; // works for some classes only
    }
    any_of(text, &[(re!(r"(?i)(?-u:\b)(minions?|companions?)(?-u:\b)"), p.minion)])
        .or_else(|| {
            any_of(
                text,
                &[
                    (re!(r"(?i)(?-u:\b)(attacks?|accuracy|melee)(?-u:\b)"), p.attack),
                    (re!(r"(?i)(?-u:\b)(spells?|cast)(?-u:\b)"), p.spell),
                ],
            )
        })
        .or_else(|| {
            // Useful for every character.
            let all = re!(r"(?i)(?-u:\b)(resistances?|life|mana|spirit|movement speed|strength|dexterity|intelligence|attributes?|rarity of items)(?-u:\b)");
            any_of(text, &[(all, true)])
        })
        .or_else(|| {
            any_of(
                text,
                &[
                    (re!(r"(?i)(?-u:\b)armour(?-u:\b)"), p.armour),
                    (re!(r"(?i)(?-u:\b)(evasion|deflection)(?-u:\b)"), p.evasion),
                    (re!(r"(?i)(?-u:\b)energy shield(?-u:\b)"), p.energy_shield),
                ],
            )
        })
        .unwrap_or(has_effect)
}

const MAX_CHANGES: usize = 3;

/// Total amounts, main skill DPS first. Effective HP only where nothing more direct changes.
pub fn effect_changes(before: &Stats, after: &Stats) -> Vec<Change> {
    let diff = |key: &str, factor: f64| round1((after.get(key) - before.get(key)) * factor);
    let mut out = Vec::new();
    let mut add = |key: &str, label: &str, delta: f64, unit| {
        if delta != 0.0 {
            out.push(Change { key: key.into(), label: label.into(), delta, unit, good: delta > 0.0 });
        }
    };
    let dps = diff("CombinedDPS", 1.0);
    if dps.abs() >= (before.get("CombinedDPS") * 0.0005).max(1.0) {
        add("CombinedDPS", "DPS", dps, "");
    }
    add("EffectiveMovementSpeedMod", "Move speed", diff("EffectiveMovementSpeedMod", 100.0), "%");
    for (key, label, unit) in ROWS.into_iter().filter(|r| r.0 != "PhysicalMaximumHitTaken") {
        // Resistances above the cap still count as an effect of the mod.
        let key = if key.ends_with("Resist") { format!("{key}Total") } else { key.into() };
        add(&key, label, diff(&key, 1.0), unit);
    }
    let ehp = diff("TotalEHP", 1.0);
    if out.is_empty() && ehp.abs() >= 1.0 {
        let delta = round(ehp);
        out.push(Change { key: "TotalEHP".into(), label: "EHP".into(), delta, unit: "", good: delta > 0.0 });
    }
    out.truncate(MAX_CHANGES);
    out
}

pub fn mod_effects(part: &EffectsPart, side: Side, profile: &Profile) -> Vec<ModEffect> {
    part.mods
        .iter()
        .map(|m| {
            let changes = match side {
                Side::Gained => effect_changes(&m.without, &part.full),
                Side::Lost => effect_changes(&part.full, &m.without),
            };
            ModEffect { text: m.text.clone(), dim: m.inactive || !fits_profile(&m.text, !changes.is_empty(), profile), changes }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use base::types::ModWithout;

    const ATTACK: SkillKind = SkillKind { attack: true, spell: false, minion: false };

    fn melee() -> Profile {
        profile_of(&Stats::from([("Str", 200.0), ("Dex", 60.0), ("Int", 40.0)]), ATTACK)
    }

    #[test]
    fn dims_speed_damage_and_defences_of_other_characters_also_if_they_have_an_effect() {
        let melee = melee();
        let caster = profile_of(&Stats::from([("Str", 40.0), ("Dex", 150.0), ("Int", 200.0)]), SkillKind { spell: true, ..Default::default() });
        for (text, p, want) in [
            ("25% increased Cast Speed", melee, false),
            ("10% increased Spell Damage", melee, false),
            ("12% increased Attack Speed", melee, true),
            ("12% increased Attack Speed", caster, false),
            ("+80 to maximum Energy Shield", melee, false),
            ("+80 to Armour", melee, true),
            ("+80 to Evasion Rating", caster, true),
            ("Minions deal 20% increased Damage", melee, false),
        ] {
            assert_eq!(fits_profile(text, true, &p), want, "{text}");
        }
    }

    #[test]
    fn keeps_mods_every_character_can_use() {
        for t in [
            "+30% to Fire Resistance",
            "+90 to maximum Life",
            "+20 to Intelligence",
            "30% increased Movement Speed",
            "+30 to Spirit",
            "15% increased Rarity of Items found",
        ] {
            assert!(fits_profile(t, false, &melee()), "{t}");
        }
    }

    #[test]
    fn lets_the_calculated_effect_decide_the_rest() {
        assert!(fits_profile("20% increased Fire Damage", true, &melee()));
        assert!(!fits_profile("15% increased Light Radius", false, &melee()));
        assert!(!fits_profile("Bonded: +20 to maximum Life", false, &melee()));
    }

    #[test]
    fn dims_nothing_by_skill_type_if_the_type_is_unknown() {
        let p = profile_of(&Stats::from([("Str", 100.0)]), SkillKind::default());
        assert!(fits_profile("25% increased Cast Speed", true, &p));
    }

    #[test]
    fn shows_amounts_resistances_above_the_cap_and_ehp_only_without_a_direct_stat() {
        let change = |key: &str, label: &str, delta, unit| Change { key: key.into(), label: label.into(), delta, unit, good: delta > 0.0 };
        assert_eq!(
            effect_changes(&Stats::from([("Life", 1000.0), ("TotalEHP", 5000.0)]), &Stats::from([("Life", 1230.0), ("TotalEHP", 6000.0)])),
            [change("Life", "Life", 230.0, "")]
        );
        assert_eq!(
            effect_changes(
                &Stats::from([("FireResist", 75.0), ("FireResistTotal", 80.0)]),
                &Stats::from([("FireResist", 75.0), ("FireResistTotal", 95.0)])
            ),
            [change("FireResistTotal", "Fire res", 15.0, "%")]
        );
        assert_eq!(
            effect_changes(&Stats::from([("TotalEHP", 5000.0)]), &Stats::from([("TotalEHP", 4900.4)])),
            [change("TotalEHP", "EHP", -100.0, "")]
        );
        assert!(effect_changes(&Stats::from([("CombinedDPS", 100_000.0)]), &Stats::from([("CombinedDPS", 100_010.0)])).is_empty());
    }

    #[test]
    fn counts_a_mod_of_the_new_item_as_a_gain_and_one_of_the_old_item_as_a_loss() {
        let life = ModWithout { text: "+50 to maximum Life".into(), without: Stats::from([("Life", 950.0)]), ..Default::default() };
        let part = EffectsPart { full: Stats::from([("Life", 1000.0)]), mods: vec![life], skill: ATTACK };
        assert_eq!(mod_effects(&part, Side::Gained, &melee())[0].changes[0].delta, 50.0);
        let lost = &mod_effects(&part, Side::Lost, &melee())[0].changes[0];
        assert!(lost.delta == -50.0 && !lost.good);
    }

    #[test]
    fn dims_lines_path_of_building_does_not_know() {
        let m = ModWithout { text: "+50 to maximum Life".into(), inactive: true, ..Default::default() };
        let part = EffectsPart { mods: vec![m], ..Default::default() };
        assert!(mod_effects(&part, Side::Gained, &melee())[0].dim);
    }
}
