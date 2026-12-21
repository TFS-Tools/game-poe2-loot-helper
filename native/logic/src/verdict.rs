//! "Is it better?" – turns PoB's before/after numbers for one slot into a verdict, the changes worth
//! showing and hard warnings. Hard warnings come first: an item with +10 % DPS that drops a resistance
//! below the cap is usually worse in game.
use crate::{round, round1};
use base::types::{Change, Comparison, Damage, DamageChange, SlotComparison, SlotVerdict, Stats, VerdictKind};

/// Changes below this are treated as no change (rounding, tiny rolls).
const NOISE_PCT: f64 = 0.5;

const ELEMENTS: [&str; 4] = ["Fire", "Cold", "Lightning", "Chaos"];
const ATTRS: [(&str, &str); 3] = [("Str", "Strength"), ("Dex", "Dexterity"), ("Int", "Intelligence")];

/// Rows shown in the overlay, in this order: key, label, unit (DPS and EHP are shown separately).
pub const ROWS: [(&str, &str, &str); 15] = [
    ("Life", "Life", ""),
    ("EnergyShield", "Energy shield", ""),
    ("Mana", "Mana", ""),
    ("FireResist", "Fire res", "%"),
    ("ColdResist", "Cold res", "%"),
    ("LightningResist", "Lightning res", "%"),
    ("ChaosResist", "Chaos res", "%"),
    ("PhysicalMaximumHitTaken", "Max phys hit", ""),
    ("Evasion", "Evasion", ""),
    ("Armour", "Armour", ""),
    ("DeflectionRating", "Deflection", ""),
    ("SpiritUnreserved", "Free spirit", ""),
    ("Str", "Strength", ""),
    ("Dex", "Dexterity", ""),
    ("Int", "Intelligence", ""),
];

fn pct(after: f64, before: f64) -> f64 {
    if before > 0.0 {
        (after - before) / before * 100.0
    } else if after > 0.0 {
        100.0
    } else {
        0.0
    }
}

/// Resistances that get worse and are below the cap; `further`: also those that were below it before.
fn resistance_warnings(before: &Stats, after: &Stats, further: bool) -> Vec<String> {
    let mut out = Vec::new();
    for e in ELEMENTS {
        let missing = format!("Missing{e}Resist");
        let (mb, ma) = (before.get(&missing), after.get(&missing));
        let res = after.get(&format!("{e}Resist"));
        if mb == 0.0 && ma > 0.0 {
            out.push(format!("{e} resistance falls below the cap ({res}% of {}%)", res + ma));
        } else if further && ma > mb && ma > 0.0 {
            out.push(format!("{e} resistance drops further below the cap ({res}% of {}%)", res + ma));
        }
    }
    out
}

fn requirement_warnings(before: &Stats, after: &Stats) -> Vec<String> {
    let mut out = Vec::new();
    for (k, name) in ATTRS {
        let required = format!("Req{k}");
        let missing = |s: &Stats| (s.get(&required) - s.get(k)).max(0.0);
        if missing(after) > missing(before) {
            out.push(format!("Not enough {name}: {} of {} needed", after.get(k), after.get(&required)));
        }
    }
    let spirit = after.get("SpiritUnreserved");
    if spirit < 0.0 && spirit < before.get("SpiritUnreserved") {
        out.push(format!("Spirit no longer covers your reservations ({spirit} free)"));
    }
    out
}

pub fn hard_warnings(before: &Stats, after: &Stats) -> Vec<String> {
    let mut out = resistance_warnings(before, after, true);
    out.extend(requirement_warnings(before, after));
    out
}

/// Only problems an item would NEWLY cause – used by the upgrade search to rule candidates out:
/// a capped resistance falls below the cap, an attribute requirement is no longer met, spirit no longer
/// covers reservations, movement speed drops. (A resistance that is already below the cap and drops
/// further is shown as a warning but not ruled out – PoB's effective HP already accounts for it.)
pub fn blocking_warnings(before: &Stats, after: &Stats) -> Vec<String> {
    let mut out = resistance_warnings(before, after, false);
    out.extend(requirement_warnings(before, after));
    let (b, a) = (before.get("EffectiveMovementSpeedMod"), after.get("EffectiveMovementSpeedMod"));
    if b > 0.0 && a < b - 0.005 {
        out.push(format!("Movement speed drops ({}% → {}%)", round((b - 1.0) * 100.0), round((a - 1.0) * 100.0)));
    }
    out
}

pub fn judge_slot(before: &Stats, before_damage: Option<&Damage>, cmp: &SlotComparison) -> SlotVerdict {
    let after = &cmp.after;
    let change = |key: &str| (pct(after.get(key), before.get(key)), after.get(key) - before.get(key));
    let (dps_pct, dps_delta) = change("CombinedDPS");
    let (ehp_pct, ehp_delta) = change("TotalEHP");
    let warnings = hard_warnings(before, after);

    let damage = |read: fn(&Damage) -> f64| {
        let (before, after) = (read(before_damage?), read(cmp.damage.as_ref()?));
        Some(DamageChange { before, after, pct: pct(after, before) })
    };
    let (basic, advanced) = (damage(|d| d.basic), damage(|d| d.advanced));

    let changes = ROWS
        .iter()
        .filter_map(|&(key, label, unit)| {
            let delta = round1(after.get(key) - before.get(key));
            (delta != 0.0).then(|| Change { key: key.into(), label: label.into(), delta, unit, good: delta > 0.0 })
        })
        .collect();

    let pcts = || [Some(dps_pct), Some(ehp_pct), basic.map(|d| d.pct), advanced.map(|d| d.pct)].into_iter().flatten();
    let up = pcts().any(|p| p >= NOISE_PCT);
    let down = pcts().any(|p| p <= -NOISE_PCT);
    let kind = match (up, down) {
        _ if !warnings.is_empty() => VerdictKind::Warning,
        (true, false) => VerdictKind::Better,
        (false, true) => VerdictKind::Worse,
        (true, true) => VerdictKind::Mixed,
        (false, false) => VerdictKind::Same,
    };

    SlotVerdict {
        slot: cmp.slot.clone(),
        replaces: cmp.replaces.clone(),
        kind,
        dps_pct,
        ehp_pct,
        dps_delta,
        ehp_delta,
        basic,
        advanced,
        score: dps_pct + ehp_pct - warnings.len() as f64 * 1000.0,
        warnings,
        changes,
        properties: Vec::new(),
    }
}

/// Name on the item card, short name, unit.
const PROPERTIES: [(&str, &str, &str); 14] = [
    ("Physical Damage", "avg phys", ""),
    ("Fire Damage", "avg fire", ""),
    ("Cold Damage", "avg cold", ""),
    ("Lightning Damage", "avg lightning", ""),
    ("Chaos Damage", "avg chaos", ""),
    ("Critical Hit Chance", "Crit chance", "%"),
    ("Attacks per Second", "Attacks per second", ""),
    ("Reload Time", "Reload time", "s"),
    ("Armour", "Armour", ""),
    ("Evasion Rating", "Evasion", ""),
    ("Energy Shield", "Energy shield", ""),
    ("Runic Ward", "Runic ward", ""),
    ("Block Chance", "Block chance", "%"),
    ("Spirit", "Spirit", ""),
];

/// The values on the item itself against those of the worn item.
fn compare_properties(item: &Stats, worn: &Stats) -> Vec<Change> {
    let change = |&(key, label, unit): &(&str, &str, &'static str)| {
        let delta = ((item.get(key) - worn.get(key)) * 100.0).round() / 100.0;
        let good = (delta > 0.0) != (key == "Reload Time");
        (delta != 0.0).then(|| Change { key: key.into(), label: label.into(), delta, unit, good })
    };
    PROPERTIES.iter().filter_map(change).collect()
}

/// What the advanced damage adds to the basic damage.
pub fn added_damage(basic: &DamageChange, advanced: &DamageChange) -> DamageChange {
    let (before, after) = (advanced.before - basic.before, advanced.after - basic.after);
    DamageChange { before, after, pct: pct(after, before) }
}

/// All slots the item fits, best first; an empty slot before an equal one.
pub fn judge_item(c: &Comparison) -> Vec<SlotVerdict> {
    let mut out: Vec<_> = c.slots.iter().map(|s| SlotVerdict { properties: compare_properties(&c.item.properties, &s.worn), ..judge_slot(&c.before, c.damage.as_ref(), s) }).collect();
    out.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| (a.replaces.is_some(), &a.slot).cmp(&(b.replaces.is_some(), &b.slot))));
    out
}

/// One empty slot is enough: the others would show the same again.
pub fn one_empty_slot(verdicts: &mut Vec<SlotVerdict>) {
    let mut seen = false;
    verdicts.retain(|v| v.replaces.is_some() || !std::mem::replace(&mut seen, true));
}

pub fn verdict_text(kind: VerdictKind) -> &'static str {
    match kind {
        VerdictKind::Better => "Better for your build",
        VerdictKind::Worse => "Worse than what you wear",
        VerdictKind::Mixed => "Trade-off",
        VerdictKind::Same => "About the same",
        VerdictKind::Warning => "Careful",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_slots_come_first_and_only_once() {
        let slot = |slot: &str, replaces: Option<&str>| SlotComparison { slot: slot.into(), replaces: replaces.map(Into::into), after: before(), ..Default::default() };
        let item = base::types::ItemInfo { properties: Stats::from([("Armour", 50.0)]), ..Default::default() };
        let c = Comparison { item, before: before(), slots: vec![slot("C", Some("x")), slot("B", None), slot("A", None)], ..Default::default() };
        let mut out = judge_item(&c);
        one_empty_slot(&mut out);
        assert_eq!(out.iter().map(|v| v.slot.as_str()).collect::<Vec<_>>(), ["A", "C"]);
        // All of the item is new.
        assert_eq!(out[0].properties[0].delta, 50.0);
    }

    fn before() -> Stats {
        Stats::from([
            ("CombinedDPS", 100_000.0),
            ("TotalEHP", 10_000.0),
            ("Life", 1500.0),
            ("FireResist", 75.0),
            ("MissingFireResist", 0.0),
            ("ColdResist", 70.0),
            ("MissingColdResist", 5.0),
            ("LightningResist", 75.0),
            ("MissingLightningResist", 0.0),
            ("ChaosResist", 0.0),
            ("MissingChaosResist", 75.0),
            ("Str", 100.0),
            ("ReqStr", 90.0),
            ("Dex", 200.0),
            ("ReqDex", 150.0),
            ("Int", 50.0),
            ("ReqInt", 0.0),
            ("SpiritUnreserved", 20.0),
            ("EffectiveMovementSpeedMod", 1.3),
        ])
    }

    fn with<const N: usize>(list: [(&str, f64); N]) -> Stats {
        let mut s = before();
        s.0.extend(Stats::from(list).0);
        s
    }

    fn slot<const N: usize>(list: [(&str, f64); N]) -> SlotComparison {
        SlotComparison { slot: "Gloves".into(), replaces: Some("Old Gloves".into()), after: with(list), ..Default::default() }
    }

    fn judge<const N: usize>(list: [(&str, f64); N]) -> SlotVerdict {
        judge_slot(&before(), None, &slot(list))
    }

    #[test]
    fn calls_more_dps_and_ehp_better() {
        let v = judge([("CombinedDPS", 108_000.0), ("TotalEHP", 10_210.0), ("Life", 1560.0)]);
        assert_eq!(v.kind, VerdictKind::Better);
        assert!((v.dps_pct - 8.0).abs() < 1e-6 && (v.ehp_pct - 2.1).abs() < 1e-6);
        assert_eq!(v.changes, [Change { key: "Life".into(), label: "Life".into(), delta: 60.0, unit: "", good: true }]);
    }

    #[test]
    fn calls_less_of_both_worse_one_up_one_down_a_trade_off_tiny_changes_the_same() {
        assert_eq!(judge([("CombinedDPS", 90_000.0), ("TotalEHP", 9_900.0)]).kind, VerdictKind::Worse);
        assert_eq!(judge([("CombinedDPS", 120_000.0), ("TotalEHP", 9_000.0)]).kind, VerdictKind::Mixed);
        assert_eq!(judge([("CombinedDPS", 100_200.0)]).kind, VerdictKind::Same);
    }

    #[test]
    fn puts_hard_warnings_above_better_numbers() {
        let v = judge([("CombinedDPS", 110_000.0), ("FireResist", 60.0), ("MissingFireResist", 15.0)]);
        assert_eq!(v.kind, VerdictKind::Warning);
        assert_eq!(v.warnings, ["Fire resistance falls below the cap (60% of 75%)"]);
    }

    #[test]
    fn counts_both_damage_readings_if_they_are_known() {
        let damage = |basic, advanced| Damage { basic, advanced, ..Default::default() };
        let kind = |dps: f64, basic, advanced| {
            let cmp = SlotComparison { damage: Some(damage(basic, advanced)), ..slot([("CombinedDPS", dps)]) };
            judge_slot(&before(), Some(&damage(100.0, 200.0)), &cmp)
        };
        let v = kind(100_000.0, 110.0, 200.0);
        assert_eq!(v.kind, VerdictKind::Better);
        assert_eq!(v.basic, Some(DamageChange { before: 100.0, after: 110.0, pct: 10.0 }));
        assert_eq!(v.score, 0.0);
        assert_eq!(kind(100_000.0, 100.0, 190.0).kind, VerdictKind::Worse);
        assert_eq!(kind(110_000.0, 90.0, 200.0).kind, VerdictKind::Mixed);
        assert_eq!(kind(100_000.0, 100.1, 200.0).kind, VerdictKind::Same);
        // One side unknown: nothing to compare.
        let cmp = SlotComparison { damage: Some(damage(1.0, 1.0)), ..slot([]) };
        assert_eq!(judge_slot(&before(), None, &cmp).basic, None);
    }

    #[test]
    fn only_warns_about_what_gets_worse() {
        // Cold already 5 below cap: only warn if it gets further below; chaos unchanged.
        assert!(hard_warnings(&before(), &with([("ColdResist", 70.0)])).is_empty());
        assert_eq!(
            hard_warnings(&before(), &with([("ColdResist", 60.0), ("MissingColdResist", 15.0)])),
            ["Cold resistance drops further below the cap (60% of 75%)"]
        );
    }

    #[test]
    fn warns_about_attribute_requirements_and_spirit() {
        assert_eq!(hard_warnings(&before(), &with([("Str", 80.0)])), ["Not enough Strength: 80 of 90 needed"]);
        assert_eq!(
            hard_warnings(&before(), &with([("SpiritUnreserved", -10.0)])),
            ["Spirit no longer covers your reservations (-10 free)"]
        );
    }

    #[test]
    fn orders_ring_slots_best_first_and_slots_with_warnings_last() {
        let ring = |name: &str, cmp: SlotComparison| SlotComparison { slot: name.into(), ..cmp };
        let res = judge_item(&Comparison {
            before: before(),
            slots: vec![
                ring("Ring 1", slot([("CombinedDPS", 130_000.0), ("FireResist", 50.0), ("MissingFireResist", 25.0)])),
                ring("Ring 2", slot([("CombinedDPS", 104_000.0)])),
            ],
            ..Default::default()
        });
        assert_eq!(res.iter().map(|r| r.slot.as_str()).collect::<Vec<_>>(), ["Ring 2", "Ring 1"]);
    }

    #[test]
    fn rules_out_items_that_newly_drop_a_resistance_below_the_cap_or_miss_attributes() {
        let w = blocking_warnings(&before(), &with([("FireResist", 60.0), ("MissingFireResist", 15.0), ("Str", 80.0)]));
        assert_eq!(w, ["Fire resistance falls below the cap (60% of 75%)", "Not enough Strength: 80 of 90 needed"]);
    }

    #[test]
    fn does_not_rule_out_a_resistance_that_was_already_below_the_cap() {
        assert!(blocking_warnings(&before(), &with([("ColdResist", 60.0), ("MissingColdResist", 15.0)])).is_empty());
    }

    #[test]
    fn rules_out_losing_movement_speed() {
        let w = blocking_warnings(&before(), &with([("EffectiveMovementSpeedMod", 1.25)]));
        assert_eq!(w, ["Movement speed drops (30% → 25%)"]);
    }
}
