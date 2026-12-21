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
    // The slot counts, not the charm that is in it by chance.
    let charms = after.get("CharmLimit") - before.get("CharmLimit");
    if charms != 0.0 {
        let label = if charms.abs() == 1.0 { "Charm slot" } else { "Charm slots" };
        return vec![Change { key: "CharmLimit".into(), label: label.into(), delta: charms, unit: "", good: charms > 0.0 }];
    }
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
    // Life and mana regenerate faster with more of them: only if nothing else changes.
    for (key, label) in [("LifeRegenRecovery", "Life regen"), ("ManaRegenRecovery", "Mana regen")] {
        let delta = diff(key, 1.0);
        if out.is_empty() && delta != 0.0 {
            out.push(Change { key: key.into(), label: label.into(), delta, unit: "/s", good: delta > 0.0 });
        }
    }
    let ehp = diff("TotalEHP", 1.0);
    if out.is_empty() && ehp.abs() >= 1.0 {
        let delta = round(ehp);
        out.push(Change { key: "TotalEHP".into(), label: "EHP".into(), delta, unit: "", good: delta > 0.0 });
    }
    out.truncate(MAX_CHANGES);
    // Only one of the two DPS stays, see `net_effects`.
    let weapon = diff("WeaponDPS", 1.0);
    if weapon != 0.0 {
        out.push(Change { key: "WeaponDPS".into(), label: "Weapon DPS".into(), delta: weapon, unit: "", good: weapon > 0.0 });
    }
    out
}

/// The resistance charm for the lowest resistance, if one is below the cap. Values of the charms without quality.
fn charm_hint(stats: &Stats) -> Option<String> {
    let all = [("Fire", 25), ("Cold", 25), ("Lightning", 25), ("Chaos", 18)];
    let open = all.iter().filter(|(e, _)| stats.get(&format!("Missing{e}Resist")) > 0.0);
    let (name, value) = open.min_by(|a, b| stats.get(&format!("{}Resist", a.0)).total_cmp(&stats.get(&format!("{}Resist", b.0))))?;
    Some(format!("+{value}% {name} res"))
}

pub fn mod_effects(part: &EffectsPart, side: Side, profile: &Profile) -> Vec<ModEffect> {
    part.mods
        .iter()
        .map(|m| {
            let mut changes = match side {
                Side::Gained => effect_changes(&m.without, &part.full),
                Side::Lost => effect_changes(&part.full, &m.without),
            };
            let other = m.other.as_ref().and_then(|o| {
                let delta = round1(if side == Side::Gained { o.full - o.without } else { o.without - o.full });
                let counts = delta.abs() >= (o.full.max(o.without) * 0.0005).max(1.0);
                counts.then(|| Change { key: format!("DPS of {}", o.name), label: format!("{} DPS", o.name), delta, unit: "", good: delta > 0.0 })
            });
            // It helps a skill the character really uses, so it is not dimmed.
            let helps_other = other.is_some();
            changes.extend(other);
            let hint = changes.iter().any(|c| c.key == "CharmLimit" && c.good).then(|| charm_hint(&part.full)).flatten();
            ModEffect { text: m.text.clone(), dim: m.inactive || !(helps_other || fits_profile(&m.text, !changes.is_empty(), profile)), changes, hint }
        })
        .collect()
}

/// Key of the change of a lost modifier without a value.
pub const LOST: &str = "Lost";

/// The checked item against the worn one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Net {
    /// For each modifier of the checked item: what changes, less what the same modifier of the worn item gives.
    pub rows: Vec<ModEffect>,
    /// Modifiers that only the worn item has.
    pub lost: Vec<ModEffect>,
}

/// Adds the changes of another modifier.
pub fn add_changes(changes: &mut Vec<Change>, more: Vec<Change>) {
    for m in more {
        match changes.iter_mut().find(|c| c.key == m.key) {
            Some(c) => c.delta = round1(c.delta + m.delta),
            None => changes.push(m),
        }
    }
    for c in changes {
        c.good = c.delta > 0.0;
        if c.key == "CharmLimit" {
            c.label = if c.delta.abs() == 1.0 { "Charm slot" } else { "Charm slots" }.into();
        }
    }
}

/// `by_weapon`: the main skill does no damage with the checked weapon, so the DPS of the weapon itself counts.
pub fn net_effects(gained: &[ModEffect], lost: &[ModEffect], by_weapon: bool) -> Net {
    let one_dps = |list: &[ModEffect]| -> Vec<ModEffect> {
        let mut list = list.to_vec();
        for m in &mut list {
            let weapon = by_weapon && m.changes.iter().any(|c| c.key == "WeaponDPS");
            m.changes.retain(|c| c.key != if weapon { "CombinedDPS" } else { "WeaponDPS" });
        }
        list
    };
    let (gained, mut lost) = (one_dps(gained), one_dps(lost));
    let kind = |m: &ModEffect| m.text.chars().filter(|c| !(c.is_ascii_digit() || "+-.".contains(*c))).collect::<String>().to_lowercase().replace("charm slots", "charm slot");
    let rows = gained.iter().map(|g| {
        let Some(i) = lost.iter().position(|l| kind(l) == kind(g)) else { return g.clone() };
        let mut changes = g.changes.clone();
        add_changes(&mut changes, lost.remove(i).changes);
        changes.retain(|c| c.delta.abs() >= if c.key == "CombinedDPS" { 1.0 } else { 0.1 });
        let hint = g.hint.clone().filter(|_| changes.iter().any(|c| c.good));
        ModEffect { changes, hint, ..g.clone() }
    });
    let rows = rows.collect();
    // These work for some classes only.
    lost.retain(|m| !(m.changes.is_empty() && m.text.starts_with("Bonded:")));
    // The others do nothing for the main skill now, but the user should know what goes away.
    for m in lost.iter_mut().filter(|m| m.changes.is_empty()) {
        m.changes.push(Change { key: LOST.into(), label: "lost".into(), delta: 0.0, unit: "", good: false });
    }
    Net { rows, lost }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base::types::{ModWithout, OtherSkill};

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
    fn a_charm_slot_counts_as_a_slot_with_a_hint_for_the_lowest_resistance() {
        let stats = |slots: f64, lightning: f64| {
            Stats::from([("CharmLimit", slots), ("FireResist", 75.0), ("ColdResist", 40.0), ("MissingColdResist", 35.0), ("LightningResist", lightning), ("LightningResistTotal", lightning), ("MissingLightningResist", 75.0 - lightning)])
        };
        let part = |text: &str, slots, lightning| EffectsPart {
            full: stats(slots, lightning),
            mods: vec![ModWithout { text: text.into(), without: stats(0.0, 5.0), ..Default::default() }],
            ..Default::default()
        };
        let two = mod_effects(&part("Has 2 Charm Slots", 2.0, 30.0), Side::Gained, &melee());
        let one = mod_effects(&part("Has 1 Charm Slot", 1.0, 30.0), Side::Lost, &melee());
        let net = net_effects(&two, &one, false);
        assert!(net.lost.is_empty());
        let row = &net.rows[0];
        assert_eq!((row.changes.len(), row.changes[0].label.as_str(), row.changes[0].delta), (1, "Charm slot", 1.0));
        assert_eq!(row.hint.as_deref(), Some("+25% Lightning res"));
        // The same number of slots: no change.
        let same = net_effects(&two, &mod_effects(&part("Has 2 Charm Slots", 2.0, 30.0), Side::Lost, &melee()), false);
        assert!(same.rows[0].changes.is_empty() && same.rows[0].hint.is_none());
    }

    #[test]
    fn counts_the_weapon_itself_if_the_main_skill_cannot_use_it() {
        let effect = |text: &str, dps: f64, weapon: f64, side| {
            let full = Stats::from([("CombinedDPS", dps), ("WeaponDPS", weapon)]);
            let without = Stats::from([("CombinedDPS", dps * 0.5), ("WeaponDPS", weapon - 20.0)]);
            mod_effects(&EffectsPart { full, mods: vec![ModWithout { text: text.into(), without, ..Default::default() }], ..Default::default() }, side, &melee())
        };
        let new = effect("Adds 1 to 25 Lightning Damage", 0.0, 56.0, Side::Gained);
        let old = effect("63% increased Physical Damage", 190.0, 90.0, Side::Lost);
        let shown = |m: &ModEffect| m.changes.iter().map(|c| (c.key.clone(), c.delta)).collect::<Vec<_>>();
        let net = net_effects(&new, &old, true);
        assert_eq!((shown(&net.rows[0]), shown(&net.lost[0])), (vec![("WeaponDPS".into(), 20.0)], vec![("WeaponDPS".into(), -20.0)]));
        let net = net_effects(&new, &old, false);
        assert_eq!((shown(&net.rows[0]), shown(&net.lost[0])), (vec![], vec![("CombinedDPS".into(), -95.0)]));
    }

    #[test]
    fn shows_lost_modifiers_without_a_value_too() {
        let m = |text: &str| ModEffect { text: text.into(), ..Default::default() };
        let net = net_effects(&[m("27% increased Cold Damage")], &[m("27% increased Fire Damage"), m("Bonded: 5% increased Life")], false);
        assert!(net.rows[0].changes.is_empty() && net.lost.len() == 1 && net.lost[0].changes[0].key == LOST);
        let regen = |v| Stats::from([("ManaRegenRecovery", v), ("TotalEHP", 100.0)]);
        assert_eq!(effect_changes(&regen(10.0), &regen(7.5)).iter().map(|c| (c.label.as_str(), c.delta)).collect::<Vec<_>>(), [("Mana regen", -2.5)]);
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
    fn a_mod_for_another_skill_of_the_character_counts() {
        let mods = |full, without| {
            let other = Some(OtherSkill { name: "Arc".into(), full, without });
            vec![ModWithout { text: "12% increased Spell Damage".into(), other, ..Default::default() }]
        };
        let lost = &mod_effects(&EffectsPart { mods: mods(1000.0, 950.0), ..Default::default() }, Side::Lost, &melee())[0];
        assert_eq!((lost.dim, lost.changes[0].label.as_str(), lost.changes[0].delta), (false, "Arc DPS", -50.0));
        let nothing = &mod_effects(&EffectsPart { mods: mods(1000.0, 999.5), ..Default::default() }, Side::Lost, &melee())[0];
        assert!(nothing.dim && nothing.changes.is_empty());
    }

    #[test]
    fn sets_the_same_modifiers_of_both_items_against_each_other() {
        let m = |text: &str, changes: &[(&str, f64)]| ModEffect {
            hint: None,
            text: text.into(),
            changes: changes.iter().map(|(k, d)| Change { key: k.to_string(), label: k.to_string(), delta: *d, unit: "", good: *d > 0.0 }).collect(),
            dim: false,
        };
        let new = [m("+73 to maximum Life", &[("Life", 73.0)]), m("+9% to Cold Resistance", &[("ColdResistTotal", 9.0)])];
        let old = [m("+35 to maximum Life", &[("Life", -35.0)]), m("4% increased Attack Speed", &[("CombinedDPS", -7.7)])];
        let net = net_effects(&new, &old, false);
        assert_eq!(net.rows, [m("+73 to maximum Life", &[("Life", 38.0)]), new[1].clone()]);
        assert_eq!(net.lost, [old[1].clone()]);
        // A better modifier of the worn item, and one that does nothing on the new item.
        assert_eq!(net_effects(&[m("+5 to maximum Life", &[])], &old, false).rows[0], m("+5 to maximum Life", &[("Life", -35.0)]));
        // The same item: nothing changes.
        let worn = [m("+73 to maximum Life", &[("Life", -73.0)]), m("+9% to Cold Resistance", &[("ColdResistTotal", -9.0)])];
        let same = net_effects(&new, &worn, false);
        assert!(same.lost.is_empty() && same.rows.iter().all(|r| r.changes.is_empty()));
    }

    #[test]
    fn dims_lines_path_of_building_does_not_know() {
        let m = ModWithout { text: "+50 to maximum Life".into(), inactive: true, ..Default::default() };
        let part = EffectsPart { mods: vec![m], ..Default::default() };
        assert!(mod_effects(&part, Side::Gained, &melee())[0].dim);
    }
}
