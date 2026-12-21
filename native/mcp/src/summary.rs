//! What the AI sees: the build and the calculations as short JSON. Pure functions.
use base::types::*;
use serde::Serialize;
use serde_json::{json, Map, Value};

/// Stats an AI needs to judge a build – PoB's names, values rounded.
const KEY_STATS: [&str; 32] = [
    "Life", "EnergyShield", "Mana", "Spirit", "SpiritUnreserved", "Evasion", "EvadeChance", "Armour", "PhysicalDamageReduction",
    "DeflectChance", "BlockChance", "FireResist", "ColdResist", "LightningResist", "ChaosResist", "TotalEHP",
    "PhysicalMaximumHitTaken", "FireMaximumHitTaken", "ColdMaximumHitTaken", "LightningMaximumHitTaken", "ChaosMaximumHitTaken",
    "Str", "ReqStr", "Dex", "ReqDex", "Int", "ReqInt", "CombinedDPS", "TotalDPS", "EffectiveMovementSpeedMod", "LifeRegenRecovery", "ManaRegenRecovery",
];

/// Skills in the stats answer.
const SHOWN_SKILLS: usize = 8;

// ---------- Numbers ----------

/// Rounds like JavaScript (.5 goes up) and writes whole numbers without ".0".
pub fn num(x: f64, digits: i32) -> Value {
    let f = 10f64.powi(digits);
    let low = (x * f).floor();
    let r = (if x * f - low >= 0.5 { low + 1.0 } else { low }) / f;
    if r.fract() == 0.0 && r.abs() < 9e15 {
        json!(r as i64)
    } else {
        json!(r)
    }
}

/// Large values without digits after the point, small ones with two.
fn stat(v: f64) -> Value {
    num(v, if v.abs() >= 100.0 { 0 } else { 2 })
}

fn pct(before: Option<f64>, after: Option<f64>) -> Value {
    match (before, after) {
        (Some(a), Some(b)) if a != 0.0 => num((b - a) / a.abs() * 100.0, 1),
        _ => Value::Null,
    }
}

fn dps(s: &Stats) -> Option<f64> {
    s.opt("CombinedDPS").or(s.opt("TotalDPS"))
}

/// Adds a value that is only shown when there is one.
pub fn put<T: Serialize>(to: &mut Value, key: &str, value: Option<T>) {
    if let Some(v) = value {
        to[key] = json!(v);
    }
}

fn pick(stats: &Stats, wanted: impl Fn(&str) -> bool) -> Map<String, Value> {
    stats.0.iter().filter(|(k, _)| wanted(k)).map(|(k, v)| (k.clone(), stat(*v))).collect()
}

fn key_stat(key: &str) -> bool {
    KEY_STATS.contains(&key)
}

// ---------- Character ----------

/// Title of a rare or unique, otherwise the full name.
pub fn title(item: &ItemInfo) -> &str {
    item.title.as_deref().unwrap_or(&item.name)
}

fn mod_texts(item: &ItemInfo) -> Vec<&str> {
    item.mods.iter().map(|m| m.text.as_str()).collect()
}

fn gem_text(g: &Gem) -> String {
    let mut text = g.name.clone();
    if let Some(l) = g.level.filter(|l| *l != 0.0) {
        text += &format!(" {l}");
    }
    if let Some(q) = g.quality.filter(|q| *q != 0.0) {
        text += &format!("/{q}%");
    }
    if g.support {
        text += " (support)";
    }
    if !g.enabled {
        text += " (off)";
    }
    text
}

fn gems(g: &GemGroup) -> Vec<String> {
    g.gems.iter().map(gem_text).collect()
}

fn skill_name(s: &SkillDps) -> String {
    s.part.as_ref().map_or_else(|| s.name.clone(), |p| format!("{} ({p})", s.name))
}

pub fn character(o: &Overview, source: &str) -> Value {
    let gear = |g: &GearSlot| {
        let item = g.item.as_ref()?;
        let mods: Vec<_> = item
            .mods
            .iter()
            .map(|m| match json!(m.kind).as_str() {
                Some(kind) if m.kind != ModKind::Explicit => format!("{} ({kind})", m.text),
                _ => m.text.clone(),
            })
            .collect();
        let mut v = json!({"slot": g.slot, "name": title(item), "base": item.base, "rarity": item.rarity, "mods": mods});
        put(&mut v, "weaponSet", g.set.filter(|s| *s != 0));
        put(&mut v, "corrupted", item.corrupted.then_some(true));
        Some(v)
    };
    let group = |g: &GemGroup| {
        let mut v = json!({"gems": gems(g)});
        put(&mut v, "label", g.label.as_ref().filter(|l| !l.is_empty()));
        put(&mut v, "slot", g.slot.as_ref().filter(|s| !s.is_empty()));
        put(&mut v, "fromItem", g.from_item.then_some(true));
        put(&mut v, "disabled", (!g.enabled).then_some(true));
        v
    };
    json!({
        "source": source,
        "class": o.class_name,
        "ascendancy": o.ascendancy,
        "level": o.level.map(|l| num(l, 0)),
        "mainSkill": o.main_skill,
        "weaponSet": o.weapon_set,
        "gear": o.gear.iter().filter_map(gear).collect::<Vec<_>>(),
        "jewels": o.jewels.iter().map(|j| json!({"socket": j.slot, "name": title(&j.item), "base": j.item.base, "mods": mod_texts(&j.item)})).collect::<Vec<_>>(),
        "skills": o.gem_groups.iter().filter(|g| !g.gems.is_empty()).map(group).collect::<Vec<_>>(),
        "passives": {
            "points": num(o.passives.points, 0),
            "weaponSetPoints": num(o.passives.weapon_set_points, 0),
            "ascendancyPoints": num(o.passives.ascendancy_points, 0),
            "ascendancyAndKeystones": o.passives.nodes.iter().map(|n| &n.name).collect::<Vec<_>>(),
        },
    })
}

pub fn stats(o: &Overview) -> Value {
    let mut skills: Vec<_> = o.skills.iter().collect();
    skills.sort_by(|a, b| b.dps.total_cmp(&a.dps));
    let skill = |s: &&SkillDps| {
        let mut v = json!({"name": skill_name(s), "dps": num(s.dps, 0), "stats": pick(&s.stats, |_| true)});
        put(&mut v, "main", s.main.then_some(true));
        put(&mut v, "basicDamage", s.damage.as_ref().map(|d| num(d.basic, 0)));
        put(&mut v, "advancedDamage", s.damage.as_ref().map(|d| num(d.advanced, 0)));
        v
    };
    let mut v = json!({
        "mainSkill": o.main_skill,
        "stats": pick(&o.stats, key_stat),
        "skills": skills.iter().take(SHOWN_SKILLS).map(skill).collect::<Vec<_>>(),
    });
    put(&mut v, "note", o.main_skill_auto.then_some("PoB's selected main skill does no damage or is only the default attack – the skill with the highest DPS is used."));
    v
}

/// All defensive and recovery numbers PoB calculated.
pub fn defence(o: &Overview) -> Value {
    const START: [&str; 2] = ["Life", "Mana"];
    const PARTS: [&str; 16] = [
        "Resist", "EnergyShield", "Evasion", "Evade", "Deflect", "Armour", "Block", "Ward", "MaximumHitTaken", "EHP", "Regen", "Leech", "Recharge",
        "DamageReduction", "Spirit", "MovementSpeed",
    ];
    let stats = pick(&o.stats, |k| START.iter().any(|s| k.starts_with(s)) || PARTS.iter().any(|p| k.contains(p)));
    let row = |e| json!({"element": e, "resist": stats.get(&format!("{e}Resist")), "maxHit": stats.get(&format!("{e}MaximumHitTaken"))});
    let resistances = ["Fire", "Cold", "Lightning", "Chaos"].map(row);
    json!({"resistances": resistances, "stats": stats})
}

/// One skill: all of PoB's numbers for it and the gems in its group. Without a name: the main skill.
pub fn skill_details(o: &Overview, name: Option<&str>) -> Result<Value, String> {
    let name = name.unwrap_or_default();
    let q = name.trim().to_lowercase();
    let find = |f: &dyn Fn(&SkillDps) -> bool| o.skills.iter().find(|s| f(s));
    let skill = if q.is_empty() {
        find(&|s| s.main).or(o.skills.first()).ok_or("No damaging skills in this build.")?
    } else {
        find(&|s| s.name.to_lowercase() == q).or_else(|| find(&|s| s.name.to_lowercase().contains(&q))).ok_or_else(|| {
            let all: Vec<_> = o.skills.iter().map(|s| s.name.as_str()).collect();
            format!("No damaging skill called \"{name}\" in this build. Skills: {}.", all.join(", "))
        })?
    };
    Ok(json!({
        "name": skill_name(skill),
        "main": skill.main,
        "dps": num(skill.dps, 0),
        "stats": pick(&skill.stats, |_| true),
        "gems": o.gem_groups.iter().find(|g| g.index == skill.group).map(gems).unwrap_or_default(),
        "otherSkills": o.skills.iter().filter(|s| !std::ptr::eq(*s, skill)).map(|s| &s.name).collect::<Vec<_>>(),
    }))
}

// ---------- Changes ----------

/// PoB's comparison of an item against what the build wears: changes per slot it fits.
pub fn comparison(c: &Comparison) -> Value {
    let reading = |s: &SlotComparison, get: fn(&Damage) -> f64| {
        let (a, b) = (get(c.damage.as_ref()?), get(s.damage.as_ref()?));
        Some(json!({"before": num(a, 0), "after": num(b, 0), "changePct": pct(Some(a), Some(b))}))
    };
    let slot = |s: &SlotComparison| {
        let changes: Map<_, _> = pick(&s.delta, |k| key_stat(k) && s.delta.get(k) != 0.0);
        let mut v = json!({
            "slot": s.slot,
            "replaces": s.replaces,
            "dpsChangePct": pct(dps(&c.before), dps(&s.after)),
            "ehpChangePct": pct(c.before.opt("TotalEHP"), s.after.opt("TotalEHP")),
            "changes": changes,
        });
        put(&mut v, "basicDamage", reading(s, |d| d.basic));
        put(&mut v, "advancedDamage", reading(s, |d| d.advanced));
        v
    };
    json!({
        "item": {"name": title(&c.item), "base": c.item.base, "rarity": c.item.rarity, "mods": mod_texts(&c.item)},
        "slots": c.slots.iter().map(slot).collect::<Vec<_>>(),
    })
}

/// Before and after a what-if or an equip: changes in % for damage and EHP, plus the stats that moved.
pub fn change(before: &Stats, after: &Stats) -> Value {
    let moved = |(k, b): (&String, &f64)| {
        let a = before.opt(k).filter(|a| (b - a).abs() > 1e-9)?;
        Some((k.clone(), json!({"before": stat(a), "after": stat(*b)})))
    };
    json!({
        "dpsChangePct": pct(dps(before), dps(after)),
        "ehpChangePct": pct(before.opt("TotalEHP"), after.opt("TotalEHP")),
        "changes": after.0.iter().filter_map(moved).collect::<Map<_, _>>(),
    })
}

/// A listing on the trade site.
pub fn candidate(c: &UpgradeCandidate) -> Value {
    let mut v = json!({
        "name": title(&c.item),
        "base": c.item.base,
        "price": c.price.as_ref().map(|p| format!("{} {}", p.amount, p.currency)),
        "dpsChangePct": num(c.dps_pct, 1),
        "ehpChangePct": num(c.ehp_pct, 1),
        "overallPct": num(c.gain, 1),
        "upgrade": c.upgrade,
    });
    put(&mut v, "problems", Some(&c.blocking).filter(|b| !b.is_empty()));
    put(&mut v, "warnings", Some(&c.warnings).filter(|w| !w.is_empty()));
    put(&mut v, "listed", c.listed_at.as_ref());
    put(&mut v, "tradeLink", c.trade_url.as_ref());
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(title: &str, base: &str, line: &str) -> ItemInfo {
        let mods = vec![ModLine { text: line.into(), ..Default::default() }];
        ItemInfo { name: format!("{title}, {base}"), title: Some(title.into()), base: base.into(), rarity: Rarity::Rare, mods, ..Default::default() }
    }

    fn overview() -> Overview {
        serde_json::from_value(json!({
            "className": "Ranger", "ascendancy": "Deadeye", "level": 94, "mainSkill": "Ice Shot", "weaponSet": 1,
            "stats": {"Life": 1457, "EnergyShield": 2150.4, "ColdResist": 79, "CombinedDPS": 1234567.89, "SomethingElse": 5},
            "skills": [
                {"group": 1, "name": "Ice Shot", "dps": 1234567.89, "stats": {"Speed": 2.345}, "main": true, "damage": {"basic": 500000.4, "advanced": 2000000.6}},
                {"group": 2, "name": "Tornado Shot", "dps": 222222, "stats": []},
            ],
            "gemGroups": [{"index": 1, "label": null, "slot": "Weapon 1", "enabled": true, "main": true, "gems": [
                {"name": "Ice Shot", "level": 20, "quality": 20, "support": false, "enabled": true},
                {"name": "Fork", "support": true, "enabled": false},
            ]}],
            "passives": {"points": 123, "weaponSetPoints": 24, "ascendancyPoints": 8, "nodes": [{"name": "Endless Munitions", "kind": "ascendancy", "lines": []}]},
            "gear": [
                {"slot": "Helmet", "set": null, "item": item("Corpse Cowl", "Ancestral Tiara", "+67 to maximum Energy Shield")},
                {"slot": "Gloves", "set": null, "item": null},
            ],
            "jewels": [],
        }))
        .unwrap()
    }

    #[test]
    fn numbers_are_written_as_in_javascript() {
        assert_eq!([num(2.5, 0), num(-2.5, 0), num(2.345, 2), num(12.0, 1), num(-0.01, 1)].map(|v| v.to_string()), ["3", "-2", "2.35", "12", "0"]);
    }

    #[test]
    fn summarises_the_character_with_gear_gems_and_keystones() {
        let c = character(&overview(), "Path of Building file \"MyRanger\"");
        assert_eq!([&c["class"], &c["ascendancy"], &c["level"], &c["mainSkill"]], [&json!("Ranger"), &json!("Deadeye"), &json!(94), &json!("Ice Shot")]);
        assert_eq!(c["gear"], json!([{"slot": "Helmet", "name": "Corpse Cowl", "base": "Ancestral Tiara", "rarity": "RARE", "mods": ["+67 to maximum Energy Shield"]}]));
        assert_eq!(c["skills"], json!([{"slot": "Weapon 1", "gems": ["Ice Shot 20/20%", "Fork (support) (off)"]}]));
        assert_eq!(c["passives"]["ascendancyAndKeystones"], json!(["Endless Munitions"]));
    }

    #[test]
    fn keeps_the_stats_that_matter_rounded_and_the_strongest_skills() {
        let s = stats(&overview());
        assert_eq!(s["stats"], json!({"Life": 1457, "EnergyShield": 2150, "ColdResist": 79, "CombinedDPS": 1234568}));
        let first = json!({"name": "Ice Shot", "dps": 1234568, "main": true, "stats": {"Speed": 2.35}, "basicDamage": 500000, "advancedDamage": 2000001});
        assert_eq!(s["skills"], json!([first, {"name": "Tornado Shot", "dps": 222222, "stats": {}}]));
    }

    #[test]
    fn turns_a_pob_comparison_into_changes_in_percent_per_slot() {
        let mut c = Comparison { main_skill: None,
            item: item("Hate Spiral", "Topaz Ring", "+30% to Lightning Resistance"),
            before: [("CombinedDPS", 1000.0), ("TotalEHP", 20000.0)].into(),
            slots: vec![SlotComparison {
                slot: "Ring 2".into(),
                replaces: Some("Armageddon Hold".into()),
                worn: Default::default(),
                after: [("CombinedDPS", 1040.0), ("TotalEHP", 20900.0)].into(),
                delta: [("CombinedDPS", 40.0), ("TotalEHP", 900.0), ("LightningResist", 3.0), ("Unrelated", 1.0)].into(),
                damage: None,
            }],
            damage: None,
        };
        let changes = json!({"CombinedDPS": 40, "TotalEHP": 900, "LightningResist": 3});
        let mut slot = json!({"slot": "Ring 2", "replaces": "Armageddon Hold", "dpsChangePct": 4, "ehpChangePct": 4.5, "changes": changes});
        assert_eq!(comparison(&c)["slots"], json!([slot]));

        let damage = |basic, advanced| Some(Damage { basic, advanced, ..Default::default() });
        c.damage = damage(800.0, 0.0);
        c.slots[0].damage = damage(900.0, 1500.0);
        slot["basicDamage"] = json!({"before": 800, "after": 900, "changePct": 12.5});
        slot["advancedDamage"] = json!({"before": 0, "after": 1500, "changePct": null});
        assert_eq!(comparison(&c)["slots"], json!([slot]));
    }

    #[test]
    fn lists_defences_per_element_and_keeps_only_defensive_stats() {
        let mut o = overview();
        o.stats.0.extend([("ChaosResist".to_string(), 0.0), ("ChaosMaximumHitTaken".into(), 2532.0)]);
        let d = defence(&o);
        assert_eq!(d["resistances"][3], json!({"element": "Chaos", "resist": 0, "maxHit": 2532}));
        assert_eq!((d["stats"].get("CombinedDPS"), &d["stats"]["Life"]), (None, &json!(1457)));
    }

    #[test]
    fn finds_a_skill_by_name_or_falls_back_to_the_main_skill() {
        let o = overview();
        let main = skill_details(&o, None).unwrap();
        assert_eq!((&main["name"], &main["gems"]), (&json!("Ice Shot"), &json!(["Ice Shot 20/20%", "Fork (support) (off)"])));
        let other = skill_details(&o, Some("tornado")).unwrap();
        assert_eq!(other, json!({"name": "Tornado Shot", "dps": 222222, "main": false, "stats": {}, "gems": [], "otherSkills": ["Ice Shot"]}));
        assert_eq!(skill_details(&o, Some("Spark")).unwrap_err(), "No damaging skill called \"Spark\" in this build. Skills: Ice Shot, Tornado Shot.");
        assert!(skill_details(&Overview::default(), None).unwrap_err().contains("No damaging skills"));
    }

    #[test]
    fn turns_before_and_after_into_changes_in_percent() {
        let before = [("CombinedDPS", 1000.0), ("TotalEHP", 20000.0), ("ChaosResist", 0.0), ("Life", 1457.0)].into();
        let after = [("CombinedDPS", 1000.0), ("TotalEHP", 23000.0), ("ChaosResist", 30.0), ("Life", 1457.0)].into();
        let changes = json!({"TotalEHP": {"before": 20000, "after": 23000}, "ChaosResist": {"before": 0, "after": 30}});
        assert_eq!(change(&before, &after), json!({"dpsChangePct": 0, "ehpChangePct": 15, "changes": changes}));
    }

    #[test]
    fn shapes_a_trade_listing_with_price_gain_and_link() {
        let c = UpgradeCandidate {
            item: item("Glyph Torc", "Lapis Amulet", "x"),
            price: Some(Price { amount: 40.0, currency: "divine".into() }),
            dps_pct: 16.2,
            ehp_pct: 9.4,
            gain: 12.84,
            upgrade: true,
            warnings: vec!["x".into()],
            listed_at: Some("2026-09-01".into()),
            trade_url: Some("https://www.pathofexile.com/trade2/search/poe2/x".into()),
            ..Default::default()
        };
        assert_eq!(
            candidate(&c),
            json!({
                "name": "Glyph Torc", "base": "Lapis Amulet", "price": "40 divine", "dpsChangePct": 16.2, "ehpChangePct": 9.4, "overallPct": 12.8,
                "upgrade": true, "warnings": ["x"], "listed": "2026-09-01", "tradeLink": "https://www.pathofexile.com/trade2/search/poe2/x",
            })
        );
    }
}
