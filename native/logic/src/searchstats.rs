//! Which stats the upgrade search looks for – from PoB's mod weights to a short list of stats that matter.
//!
//! PoB weighs every mod that can roll on the slot one by one. Taken as they are, the top mods are mostly
//! variants of the same thing that never come together on one item:
//!  - "+26% to Cold Resistance", "+15% to Cold and Chaos Resistances", "+12% to all Elemental Resistances"
//!    → the trade site's pseudo stat "total Cold Resistance" covers all of them (also implicits);
//!  - "% increased Energy Shield", "% increased Evasion and Energy Shield", "% increased Armour and Energy
//!    Shield" → only the one that fits the base's defences works (and the search stays on such bases);
//!  - life, mana and attributes → their pseudo totals.
//!
//! Stats worth much less than the best one are left out: an item does not get better by having them.
use crate::{capital, upgrades::PobModWeight};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::collections::HashSet;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SearchStat {
    /// Trade stat id (explicit/implicit or pseudo).
    pub id: String,
    /// Short text for the page, e.g. "Cold resistance".
    pub label: String,
    /// PoB's effect of a typical roll (for ordering and the relevance cut).
    pub effect: f64,
    /// A good roll: the minimum at full strictness (none = no minimum).
    pub value: Option<f64>,
    /// How to read this stat from an item's mod lines (for "at least what you wear"): "res:cold",
    /// "total:life", or the mod text with # for numbers.
    pub pattern: String,
    /// Hard minimum, independent of strictness (e.g. the worn item's value).
    pub at_least: Option<f64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Defences {
    pub armour: bool,
    pub evasion: bool,
    pub energy_shield: bool,
}

/// At most this many stats in the search.
pub const MAX_SEARCH_STATS: usize = 8;
/// Stats worth less than this share of the best one are left out.
pub const RELEVANT_SHARE: f64 = 0.3;
/// Pseudo resistance minimum as a share of a single-resistance roll: hybrid and all-res mods roll lower.
const RES_SHARE: f64 = 0.6;

const ARMOUR_SLOTS: [&str; 4] = ["Helmet", "Body Armour", "Gloves", "Boots"];
const ELEMENTS: [&str; 4] = ["fire", "cold", "lightning", "chaos"];

/// Mod text without PoB's "(Local)" mark.
fn norm(text: &str) -> String {
    re!(r"(?i)\s*\(Local\)\s*$").replace(text, "").trim().into()
}

/// Elements a resistance mod gives (indexes in ELEMENTS); empty if it is no resistance mod.
fn resistance_elements(t: &str) -> Vec<usize> {
    if t.strip_prefix('+').unwrap_or(t) == "#% to all elemental resistances" {
        return vec![0, 1, 2];
    }
    let re = re!(r"^\+?#% to (fire|cold|lightning|chaos)(?: and (fire|cold|lightning|chaos))? resistances?$");
    let Some(m) = re.captures(t) else { return Vec::new() };
    m.iter().skip(1).flatten().filter_map(|e| ELEMENTS.iter().position(|x| *x == e.as_str())).collect()
}

/// Does a local defence mod work on this base? % increased only in the exact variant of the base, flat only
/// for a defence the base has. True for all other mods.
fn works_on(t: &str, base: Defences) -> bool {
    let set = |what: &str| Defences {
        armour: what.contains("armour"),
        evasion: what.contains("evasion"),
        energy_shield: what.contains("energy shield"),
    };
    let percent = re!(r"^#% increased (armour|evasion rating|energy shield|armour and evasion|armour and energy shield|evasion and energy shield|armour, evasion and energy shield)$");
    if let Some(m) = percent.captures(t) {
        return set(&m[1]) == base;
    }
    let Some(m) = re!(r"^\+?# to (armour|evasion rating|maximum energy shield)$").captures(t) else { return true };
    let mine = set(&m[1]);
    (!mine.armour || base.armour) && (!mine.evasion || base.evasion) && (!mine.energy_shield || base.energy_shield)
}

pub fn search_stats(mods: &[PobModWeight], slot: &str, defences: Option<Defences>) -> Vec<SearchStat> {
    struct Res {
        effect: f64,
        value: Option<f64>,
        single: bool,
    }
    let base = defences.filter(|_| ARMOUR_SLOTS.contains(&slot));
    let mut res: [Option<Res>; 4] = Default::default();
    let mut totals: Vec<SearchStat> = Vec::new();
    let mut out: Vec<SearchStat> = Vec::new();

    for m in mods.iter().filter(|m| m.weight > 0.0) {
        let Some(text) = m.text.as_deref().filter(|t| !t.is_empty()).map(norm) else { continue };
        let t = text.to_lowercase();

        let elements = resistance_elements(&t);
        if !elements.is_empty() {
            // Effect per element: a single-element mod counts fully, a hybrid's effect is split over its elements.
            let single = elements.len() == 1;
            let effect = m.effect / elements.len() as f64;
            for e in elements {
                if res[e].as_ref().is_none_or(|prev| (single && !prev.single) || (single == prev.single && effect > prev.effect)) {
                    res[e] = Some(Res { effect, value: m.tested_value, single });
                }
            }
            continue;
        }

        if let Some(what) = re!(r"^\+?# to (?:maximum (life|mana)|(strength|dexterity|intelligence))$").captures(&t) {
            let (_, [what]) = what.extract();
            let stat = SearchStat {
                id: format!("pseudo.pseudo_total_{what}"),
                label: capital(what),
                effect: m.effect,
                value: m.tested_value,
                pattern: format!("total:{what}"),
                at_least: None,
            };
            match totals.iter_mut().find(|s| s.id == stat.id) {
                None => totals.push(stat),
                Some(prev) if m.effect > prev.effect => *prev = stat,
                _ => {}
            }
            continue;
        }
        // "+# to all Attributes", "+# to Strength and Dexterity": covered by the single attribute totals.
        if re!(r"^\+?# to (all attributes|(strength|dexterity|intelligence) and (strength|dexterity|intelligence))$").is_match(&t) {
            continue;
        }
        if base.is_some_and(|b| !works_on(&t, b)) {
            continue;
        }
        // "#% increased Attack Speed" → "x% increased Attack Speed"
        out.push(SearchStat { id: m.id.clone(), label: text.replace('#', "x"), effect: m.effect, value: m.tested_value, pattern: text, at_least: None });
    }

    for (e, r) in ELEMENTS.iter().zip(res) {
        out.extend(r.map(|r| SearchStat {
            id: format!("pseudo.pseudo_total_{e}_resistance"),
            label: format!("{} resistance", capital(e)),
            effect: r.effect,
            value: r.value.map(|v| (v * RES_SHARE).floor()),
            pattern: format!("res:{e}"),
            at_least: None,
        }));
    }
    out.extend(totals);

    out.sort_by(|a, b| b.effect.total_cmp(&a.effect));
    // The same stat as implicit and explicit (e.g. "% of Damage is taken from Mana before Life"): keep the
    // more valuable one – an item needs it once, not twice.
    let mut seen = HashSet::new();
    out.retain(|s| seen.insert(s.label.clone()));
    // A base type's own implicit (e.g. Runic Ward on some body armours) does not set the bar – otherwise
    // it would push out every stat that can actually roll.
    let top = out.iter().find(|s| !s.id.starts_with("implicit.")).or(out.first()).map_or(0.0, |s| s.effect);
    out.retain(|s| s.effect >= top * RELEVANT_SHARE);
    out.truncate(MAX_SEARCH_STATS);
    out
}

/// Trade site equipment filter keeping the search on bases with the same defences (armour slots only).
pub fn defence_filters(slot: &str, defences: Option<Defences>) -> Option<Value> {
    let d = defences.filter(|_| ARMOUR_SLOTS.contains(&slot))?;
    let known = [("ar", d.armour), ("ev", d.evasion), ("es", d.energy_shield)];
    let f: Map<String, Value> = known.into_iter().filter(|x| x.1).map(|x| (x.0.into(), json!({ "min": 1 }))).collect();
    (!f.is_empty()).then(|| f.into())
}

// ---------- Values of the worn item ----------

/// Sum of a pattern ("+#% to Cold Resistance"; "Adds # to # Fire Damage" counts the average) over mod lines.
fn sum_pattern(pattern: &str, lines: &[&str]) -> f64 {
    let body = pattern.strip_prefix('+').filter(|p| p.starts_with('#')).unwrap_or(pattern);
    let body = body.split('#').map(regex::escape).collect::<Vec<_>>().join(r"([+-]?[0-9]+(?:\.[0-9]+)?)");
    let Ok(re) = regex::Regex::new(&format!(r"(?i)^\+?{body}$")) else { return 0.0 };
    let mut total = 0.0;
    for line in lines {
        let line = norm(line);
        let Some(m) = re.captures(&line) else { continue };
        let nums: Vec<f64> = m.iter().skip(1).flatten().filter_map(|n| n.as_str().parse().ok()).collect();
        if !nums.is_empty() {
            total += nums.iter().sum::<f64>() / nums.len() as f64;
        }
    }
    total
}

/// What the worn item has of a search stat (0 if nothing), read from its mod lines.
pub fn current_value_of(pattern: &str, lines: &[&str]) -> f64 {
    match pattern.split_once(':') {
        Some(("res", what)) => {
            let re = re!(r"^\+?(-?[0-9]+)% to (?:(all elemental)|(fire|cold|lightning|chaos)(?: and (fire|cold|lightning|chaos))?) resistances?$");
            let value = |line: &&str| {
                let line = norm(line).to_lowercase();
                let m = re.captures(&line)?;
                let is = |i| m.get(i).is_some_and(|x| x.as_str() == what);
                let covers = if m.get(2).is_some() { what != "chaos" } else { is(3) || is(4) };
                m[1].parse::<f64>().ok().filter(|_| covers)
            };
            lines.iter().filter_map(value).sum()
        }
        Some(("total", what @ ("life" | "mana"))) => sum_pattern(&format!("+# to maximum {what}"), lines),
        Some(("total", attr)) => {
            let mut total = sum_pattern(&format!("+# to {attr}"), lines) + sum_pattern("+# to all Attributes", lines);
            for other in ["strength", "dexterity", "intelligence"].into_iter().filter(|o| *o != attr) {
                total += sum_pattern(&format!("+# to {attr} and {other}"), lines) + sum_pattern(&format!("+# to {other} and {attr}"), lines);
            }
            total
        }
        _ => sum_pattern(pattern, lines),
    }
}

/// "At least what you wear": each stat's minimum becomes the worn item's value (where it has the stat).
pub fn with_worn_minimums(mut stats: Vec<SearchStat>, lines: &[&str]) -> Vec<SearchStat> {
    for s in &mut stats {
        let worn = current_value_of(&s.pattern, lines).floor();
        if worn >= 1.0 {
            s.at_least = Some(worn);
        }
    }
    stats
}

#[cfg(test)]
mod tests {
    use super::*;

    fn weight(id: &str, text: &str, weight: f64, effect: f64, tested: f64) -> PobModWeight {
        PobModWeight { id: id.into(), text: Some(text.into()), weight, effect, tested_value: Some(tested) }
    }

    const EES: Option<Defences> = Some(Defences { armour: false, evasion: true, energy_shield: true });

    /// PoB's weights for evasion/energy shield boots (shape as the bridge returns them, shortened).
    fn boots() -> Vec<SearchStat> {
        let mods = [
            weight("explicit.stat_ltr", "+#% to Lightning Resistance", 1.48, 38.6, 26.0),
            weight("explicit.stat_cr", "+#% to Cold Resistance", 1.48, 38.6, 26.0),
            weight("explicit.stat_ccr", "+#% to Cold and Chaos Resistances", 2.45, 36.8, 15.0),
            weight("implicit.stat_all", "+#% to all Elemental Resistances", 2.9, 35.3, 12.0),
            weight("explicit.stat_aees", "#% increased Armour, Evasion and Energy Shield", 0.32, 20.0, 63.0),
            weight("explicit.stat_ees", "#% increased Evasion and Energy Shield", 0.35, 18.7, 53.0),
            weight("explicit.stat_es", "#% increased Energy Shield", 0.35, 18.7, 53.0),
            weight("explicit.stat_ar", "+# to Armour (Local)", 0.1, 15.0, 150.0),
            weight("explicit.stat_ev", "+# to Evasion Rating (Local)", 0.13, 11.5, 91.0),
            weight("explicit.stat_life", "+# to maximum Life", 0.13, 10.6, 80.0),
            weight("explicit.stat_str", "+# to Strength", 0.2, 4.0, 20.0),
            weight("explicit.stat_dmg", "Enemies you Mark take #% increased Damage", 5.0, 30.0, 6.0),
        ];
        search_stats(&mods, "Boots", EES)
    }

    fn ids(s: &[SearchStat]) -> Vec<&str> {
        s.iter().map(|x| x.id.as_str()).collect()
    }

    #[test]
    fn merges_resistance_variants_into_the_pseudo_totals() {
        let s = boots();
        let ids = ids(&s);
        assert!(ids.contains(&"pseudo.pseudo_total_lightning_resistance"));
        assert!(!["explicit.stat_cr", "explicit.stat_ccr", "implicit.stat_all"].iter().any(|id| ids.contains(id)));
        // A single-resistance roll sets the bar; the minimum leaves room for hybrid and all-res mods.
        let cold = s.iter().find(|x| x.id == "pseudo.pseudo_total_cold_resistance").unwrap();
        assert_eq!((cold.label.as_str(), cold.effect, cold.value), ("Cold resistance", 38.6, Some(15.0)));
    }

    #[test]
    fn keeps_only_the_defence_mods_that_work_on_the_base() {
        let s = boots();
        let ids = ids(&s);
        assert!(ids.contains(&"explicit.stat_ees"));
        assert!(!["explicit.stat_aees", "explicit.stat_es", "explicit.stat_ar"].iter().any(|id| ids.contains(id)));
        assert_eq!(defence_filters("Boots", EES), Some(json!({ "ev": { "min": 1 }, "es": { "min": 1 } })));
        assert_eq!(defence_filters("Amulet", EES), None);
    }

    #[test]
    fn leaves_out_stats_worth_much_less_than_the_best_one_most_valuable_first() {
        let s = boots();
        assert_eq!(s[0].effect, 38.6);
        assert!(s.iter().any(|x| x.label == "Enemies you Mark take x% increased Damage"));
        // Strength (4) and life (10.6) are below 30 % of the best (38.6).
        assert!(!ids(&s).contains(&"pseudo.pseudo_total_strength") && !ids(&s).contains(&"pseudo.pseudo_total_life"));
        assert!(s.len() <= 8);
    }

    #[test]
    fn does_not_let_a_base_implicit_set_the_bar() {
        let body = [
            weight("implicit.stat_ward", "+# to maximum Runic Ward", 0.07, 64.0, 875.0),
            weight("explicit.stat_ltr", "+#% to Lightning Resistance", 0.8, 20.2, 26.0),
            weight("explicit.stat_mom", "#% of Damage is taken from Mana before Life", 1.3, 19.7, 15.0),
            weight("implicit.stat_mom", "#% of Damage is taken from Mana before Life", 1.2, 9.7, 8.0),
        ];
        let s = search_stats(&body, "Body Armour", Some(Defences { evasion: true, ..Default::default() }));
        assert_eq!(ids(&s), ["implicit.stat_ward", "pseudo.pseudo_total_lightning_resistance", "explicit.stat_mom"]);
    }

    const WORN: [&str; 9] = [
        "+12% to all Elemental Resistances",
        "+26% to Cold Resistance",
        "+15% to Cold and Chaos Resistances",
        "+84 to maximum Life",
        "+10 to Strength and Dexterity",
        "+20 to Strength",
        "Adds 10 to 20 Fire Damage to Attacks",
        "18% increased Attack Speed",
        "+120 to Evasion Rating (Local)",
    ];

    #[test]
    fn reads_the_worn_values_of_pseudo_totals_and_plain_mods() {
        for (pattern, want) in [
            ("res:cold", 53.0),
            ("res:chaos", 15.0),
            ("res:fire", 12.0),
            ("total:life", 84.0),
            ("total:strength", 30.0),
            ("total:intelligence", 0.0),
            ("#% increased Attack Speed", 18.0),
            ("Adds # to # Fire Damage to Attacks", 15.0),
            ("+# to Evasion Rating", 120.0),
        ] {
            assert_eq!(current_value_of(pattern, &WORN), want, "{pattern}");
        }
    }

    #[test]
    fn sets_a_hard_minimum_only_where_the_worn_item_has_the_stat() {
        let stat = |pattern: &str| SearchStat { pattern: pattern.into(), ..Default::default() };
        let s = with_worn_minimums(vec![stat("res:cold"), stat("#% increased Critical Hit Chance")], &WORN);
        assert_eq!([s[0].at_least, s[1].at_least], [Some(53.0), None]);
    }
}
