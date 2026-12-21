//! Target build ("does it fit my build?"): reads the items of a guide's Path of Building build and turns
//! each slot's item into a short list of wanted stats, e.g. boots: movement speed, life, fire resistance.
//! An item is then checked against that list. Values do not matter for the check – a guide's item is an
//! example, not a minimum – but they are shown for orientation.
use crate::{capital, upgrades::UPGRADE_SLOTS};
use base::types::{Fit, FitStat, ItemInfo, ModKind, TargetBuild, TargetSlot, WantedStat};
use std::collections::{HashMap, HashSet};

fn unescape_xml(s: &str) -> String {
    let s = s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'");
    let s = re!(r"&#([0-9]+);").replace_all(&s, |c: &regex::Captures| c[1].parse().ok().and_then(char::from_u32).unwrap_or('\u{fffd}').to_string());
    s.replace("&amp;", "&")
}

const ELEMENTS: [&str; 4] = ["fire", "cold", "lightning", "chaos"];

/// Stats a guide's item happens to have but that rarely decide whether an item fits the build.
const MINOR: [&str; 10] = [
    "rarity of items",
    "light radius",
    "stun threshold",
    "per enemy killed",
    "on kill",
    "reduced attribute requirements",
    "thorns",
    "item quantity",
    "flask charges",
    "charm charges",
];

/// Mod line → comparable stats. One line can give several (e.g. "+#% to Fire and Cold Resistances").
pub fn stats_of_line(raw: &str) -> Vec<WantedStat> {
    let line = re!(r"\{[^}]*\}").replace_all(raw, ""); // PoB markers like {crafted}, {range:0.5}
    let line = re!(r"\([0-9]+(?:\.[0-9]+)?-[0-9]+(?:\.[0-9]+)?\)").replace_all(&line, ""); // advanced copy: 89(80-91)%
    let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.is_empty() {
        return Vec::new();
    }
    let number = re!(r"-?[0-9]+(?:\.[0-9]+)?");
    let value = number.find(&line).and_then(|m| m.as_str().parse().ok());
    let stat = |key: String, label: String| WantedStat { key, label, value, minor: false };

    if let Some(res) = re!(r"^[+-]?[0-9.]+% to (.+?) resistances?$").captures(&line.to_lowercase()) {
        let what = &res[1];
        if what.contains("all elemental") {
            return vec![stat("res:all".into(), "All Elemental Resistances".into())];
        }
        if what.contains("maximum") {
            return vec![stat(format!("max-res:{what}"), re!(r"[0-9.]+").replace_all(&line, "#").into_owned())];
        }
        let found: Vec<_> =
            ELEMENTS.iter().filter(|e| what.contains(**e)).map(|e| stat(format!("res:{e}"), format!("{} Resistance", capital(e)))).collect();
        if !found.is_empty() {
            return found;
        }
    }
    let template = number.replace_all(&line, "#").into_owned();
    let key = template.to_lowercase();
    vec![WantedStat { minor: MINOR.iter().any(|m| key.contains(m)), ..stat(key, template) }]
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PobItem {
    pub name: String,
    pub base: String,
    pub rarity: String,
    pub explicits: Vec<String>,
}

impl PobItem {
    fn unique(&self) -> bool {
        self.rarity == "UNIQUE" || self.rarity == "RELIC"
    }
}

/// Item text as stored in a PoB build (Rarity, name, base, meta lines, "Implicits: N", mods).
pub fn parse_pob_item(text: &str) -> Option<PobItem> {
    let text = unescape_xml(&re!(r"<ModRange[^>]*/>").replace_all(text, ""));
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    let rarity = lines.find_map(|l| l.get(..8).filter(|p| p.eq_ignore_ascii_case("Rarity: ")).map(|_| l[8..].trim().to_uppercase()))?;
    let name = lines.next().unwrap_or_default().to_string();
    let mut item = PobItem { base: name.clone(), name, rarity, explicits: Vec::new() };
    if item.unique() || item.rarity == "RARE" {
        item.base = lines.next().unwrap_or_default().into();
    }
    if let Some(implicits) = lines.find_map(|l| l.strip_prefix("Implicits: ")?.parse().ok()) {
        let explicits = lines
            .skip(implicits)
            .filter(|l| !re!(r"(?i)^\{(rune|enchant)").is_match(l)) // socketed runes and enchants are not part of the item
            .filter(|l| !re!(r"(?i)^(Corrupted|Mirrored|Unidentified|Sanctified)$").is_match(l));
        item.explicits = explicits.map(String::from).collect();
    }
    Some(item)
}

/// Value of an attribute in one XML tag; none if it is missing or empty.
fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let open = format!("{name}=\"");
    let (at, _) = tag.match_indices(&open).find(|(i, _)| tag[..*i].ends_with(char::is_whitespace))?;
    tag[at + open.len()..].split('"').next().filter(|v| !v.is_empty())
}

/// The guide's equipment, one entry per filled slot of its active item set.
pub fn parse_target_build(xml: &str) -> Result<TargetBuild, String> {
    let mut items = HashMap::new();
    for m in re!(r"(?s)<Item(?-u:\b)([^>]*)>(.*?)</Item>").captures_iter(xml) {
        let (_, [tag, text]) = m.extract();
        if let Some(id) = attr(tag, "id") {
            items.insert(id, text);
        }
    }
    let items_tag = re!(r"<Items(?-u:\b)[^>]*>").find(xml).map_or("", |m| m.as_str());
    let active_set = attr(items_tag, "activeItemSet").unwrap_or("1");
    let sets: Vec<_> = re!(r"(?s)<ItemSet(?-u:\b)([^>]*)>(.*?)</ItemSet>").captures_iter(xml).map(|m| m.extract::<2>().1).collect();
    let set_body = sets.iter().find(|s| attr(s[0], "id") == Some(active_set)).or(sets.first()).map_or("", |s| s[1]);
    let use_swap = attr(items_tag, "useSecondWeaponSet") == Some("true");

    let mut slot_item = HashMap::new();
    for m in re!(r"<Slot(?-u:\b)[^>]*>").find_iter(set_body) {
        if let (Some(name), Some(id)) = (attr(m.as_str(), "name"), attr(m.as_str(), "itemId").filter(|id| *id != "0")) {
            slot_item.insert(name, id);
        }
    }

    let mut slots = Vec::new();
    for slot in UPGRADE_SLOTS {
        // The guide's weapons: the set it fights with.
        let swap = format!("{slot} Swap");
        let id = slot_item.get(swap.as_str()).filter(|_| use_swap && slot.starts_with("Weapon")).or(slot_item.get(slot));
        let Some(item) = id.and_then(|id| items.get(id)).and_then(|text| parse_pob_item(text)) else { continue };
        let unique = item.unique();
        let mut seen = HashSet::new();
        let wanted = if unique {
            vec![WantedStat { key: format!("unique:{}", item.name.to_lowercase()), label: item.name.clone(), ..Default::default() }]
        } else {
            item.explicits.iter().flat_map(|l| stats_of_line(l)).filter(|w| seen.insert(w.key.clone())).collect()
        };
        slots.push(TargetSlot { slot: slot.into(), name: item.name, base: item.base, rarity: item.rarity, unique, wanted });
    }

    let build = re!(r"<Build(?-u:\b)[^>]*>").find(xml).map_or("", |m| m.as_str());
    Ok(TargetBuild {
        class_name: attr(build, "className").map(String::from),
        ascendancy: attr(build, "ascendClassName").filter(|a| *a != "None").map(String::from),
        level: attr(build, "level").and_then(|l| l.parse().ok()).filter(|l: &f64| l.is_finite() && *l > 0.0),
        slots,
    })
}

/// Explicit stats of an item (as the engine describes it).
fn item_stats(item: &ItemInfo) -> HashMap<String, Option<f64>> {
    let mut stats = HashMap::new();
    for m in item.mods.iter().filter(|m| matches!(m.kind, ModKind::Explicit | ModKind::Unique)) {
        for s in stats_of_line(&m.text) {
            stats.entry(s.key).or_insert(s.value);
        }
    }
    stats
}

/// Fit of an item with one specific slot of the target build.
pub fn fit_against(target: &TargetSlot, item: &ItemInfo) -> Fit {
    let mut fit = Fit { target_slot: target.slot.clone(), target_name: target.name.clone(), unique: target.unique, ..Default::default() };
    let name = target.name.to_lowercase();
    let same_name = item.title.as_ref().is_some_and(|t| t.to_lowercase() == name) || item.name.to_lowercase().starts_with(&format!("{name},"));
    let stats = item_stats(item);
    for w in &target.wanted {
        let found = if target.unique {
            same_name.then_some(None)
        } else {
            // "+#% to all Elemental Resistances" also covers a wanted single elemental resistance.
            let single = matches!(w.key.as_str(), "res:fire" | "res:cold" | "res:lightning");
            stats.get(&w.key).or_else(|| stats.get("res:all").filter(|_| single)).copied()
        };
        match found {
            Some(item_value) => fit.have.push(FitStat { stat: w.clone(), item_value }),
            None => fit.missing.push(w.clone()),
        }
    }
    fit
}

/// (have, total) – counted stats only (minor ones are shown but do not count).
pub fn fit_count(f: &Fit) -> (usize, usize) {
    let have = f.have.iter().filter(|w| !w.stat.minor).count();
    (have, have + f.missing.iter().filter(|w| !w.minor).count())
}

fn share(f: &Fit) -> f64 {
    let (have, total) = fit_count(f);
    have as f64 / total.max(1) as f64
}

/// How well an item in one of the player's slots matches the target build. Rings are compared with both
/// target rings (the better one counts); weapon swap slots use the guide's weapons.
pub fn fit_for_slot(target: &TargetBuild, slot: &str, item: &ItemInfo) -> Option<Fit> {
    let base = slot.strip_suffix(" Swap").unwrap_or(slot);
    let candidates = if base.starts_with("Ring") { vec!["Ring 1", "Ring 2"] } else { vec![base] };
    let mut fits: Vec<_> = candidates
        .iter()
        .filter_map(|s| target.slots.iter().find(|t| t.slot == *s))
        .filter(|t| !t.wanted.is_empty())
        .map(|t| fit_against(t, item))
        .collect();
    fits.sort_by(|a, b| share(b).total_cmp(&share(a)).then((b.target_slot == base).cmp(&(a.target_slot == base))));
    fits.into_iter().next()
}

#[cfg(test)]
mod tests {
    use super::*;
    use base::{
        buildcode::decode_build_code,
        types::{ModLine, Rarity},
    };

    fn target() -> TargetBuild {
        parse_target_build(&decode_build_code(include_str!("../../../test/fixtures/deadeye.code")).unwrap()).unwrap()
    }

    fn item(mods: &[&str]) -> ItemInfo {
        ItemInfo {
            name: "Test, Base".into(),
            title: Some("Test".into()),
            base: "Base".into(),
            rarity: Rarity::Rare,
            mods: mods.iter().map(|t| ModLine { text: t.to_string(), ..Default::default() }).collect(),
            ..Default::default()
        }
    }

    fn keys(line: &str) -> Vec<String> {
        stats_of_line(line).into_iter().map(|s| s.key).collect()
    }

    fn count(t: &TargetBuild, slot: &str, item: &ItemInfo) -> (usize, usize) {
        fit_count(&fit_for_slot(t, slot, item).unwrap())
    }

    #[test]
    fn turns_numbers_into_a_sign_and_ignores_pob_markers_and_roll_ranges() {
        assert_eq!(
            stats_of_line("{crafted}+112(100-119) to maximum Life"),
            [WantedStat { key: "+# to maximum life".into(), label: "+# to maximum Life".into(), value: Some(112.0), minor: false }]
        );
        assert_eq!(stats_of_line("Adds 15 to 22 Fire damage to Attacks")[0].label, "Adds # to # Fire damage to Attacks");
    }

    #[test]
    fn understands_resistances_including_hybrid_and_all_elemental() {
        assert_eq!(keys("+28% to Fire Resistance"), ["res:fire"]);
        assert_eq!(keys("+15% to Fire and Cold Resistances"), ["res:fire", "res:cold"]);
        assert_eq!(keys("+16% to all Elemental Resistances"), ["res:all"]);
        assert_eq!(keys("+1% to Maximum Cold Resistance"), ["max-res:maximum cold"]);
        assert_eq!(stats_of_line("+28% to Fire Resistance")[0].label, "Fire Resistance");
    }

    #[test]
    fn marks_filler_stats_as_minor() {
        assert!(stats_of_line("14% increased Rarity of Items found")[0].minor);
        assert!(!stats_of_line("30% increased Movement Speed")[0].minor);
    }

    #[test]
    fn skips_meta_lines_implicits_runes_and_enchants() {
        let it = parse_pob_item(
            r#"
      Rarity: RARE
      Doom Shell
      Wayfarer Jacket
      Unique ID: abc
      Item Level: 81
      Quality: 20
      Implicits: 1
      +10% to Cold Resistance
      {rune}+18% to Fire Resistance
      +112 to maximum Life
      <ModRange id="1" range="0.5"/>
      Corrupted"#,
        );
        let want = PobItem { name: "Doom Shell".into(), base: "Wayfarer Jacket".into(), rarity: "RARE".into(), explicits: vec!["+112 to maximum Life".into()] };
        assert_eq!(it, Some(want));
        assert_eq!(parse_pob_item("no item"), None);
        assert_eq!(parse_pob_item("Rarity: RARE\nA &amp; B&#39;s\nCap").unwrap().name, "A & B's");
    }

    #[test]
    fn reads_the_slots_of_the_active_item_set_and_the_weapon_set_the_build_uses() {
        let t = target();
        assert_eq!(t.ascendancy.as_deref(), Some("Deadeye"));
        assert_eq!(t.slots.iter().map(|s| s.slot.as_str()).collect::<Vec<_>>(), UPGRADE_SLOTS);
        // This build fights with weapon set II.
        assert_eq!(t.slots[0].name, "Tangletongue");
        let boots = t.slots.iter().find(|s| s.slot == "Boots").unwrap();
        assert!(!boots.unique && boots.wanted.iter().any(|w| w.label == "#% increased Movement Speed"));
        let belt = t.slots.iter().find(|s| s.slot == "Belt").unwrap();
        assert!(belt.unique && belt.wanted.len() == 1 && belt.wanted[0].label == "Headhunter");
    }

    #[test]
    fn lists_which_target_stats_an_item_has_and_which_are_missing() {
        let boots = item(&["35% increased Movement Speed", "+26% to Chaos Resistance", "+40 to Intelligence", "15% increased Rarity of Items found"]);
        let fit = fit_for_slot(&target(), "Boots", &boots).unwrap();
        assert_eq!(
            fit.have.iter().map(|w| w.stat.label.as_str()).collect::<Vec<_>>(),
            ["Chaos Resistance", "+# to Intelligence", "#% increased Movement Speed"]
        );
        assert_eq!((fit.have[2].stat.value, fit.have[2].item_value), (Some(30.0), Some(35.0)));
        assert_eq!(
            fit.missing.iter().map(|w| w.label.as_str()).collect::<Vec<_>>(),
            ["+# to maximum Energy Shield", "#% increased Energy Shield", "#% increased effect of Socketed Augment Items"]
        );
        assert_eq!(fit_count(&fit), (3, 6));
    }

    #[test]
    fn lets_all_elemental_resistances_cover_a_single_one() {
        let t = parse_target_build(
            r#"<PathOfBuilding2><Build level="1"/><Items activeItemSet="1"><Item id="1">Rarity: RARE
X
Cap
Implicits: 0
+30% to Fire Resistance</Item><ItemSet id="1"><Slot name="Helmet" itemId="1"/></ItemSet></Items></PathOfBuilding2>"#,
        )
        .unwrap();
        assert_eq!(count(&t, "Helmet", &item(&["+10% to all Elemental Resistances"])), (1, 1));
    }

    #[test]
    fn checks_a_unique_target_by_name_and_compares_rings_with_both_target_rings() {
        let t = target();
        let headhunter = ItemInfo { name: "Headhunter, Heavy Belt".into(), title: Some("Headhunter".into()), rarity: Rarity::Unique, ..item(&[]) };
        assert_eq!(count(&t, "Belt", &headhunter), (1, 1));
        assert_eq!(count(&t, "Belt", &item(&["+80 to maximum Life"])), (0, 1));
        // Ring 1 of the guide is The Taming (unique), Ring 2 a rare: a rare ring is compared with Ring 2.
        let ring = item(&["Adds 10 to 20 Fire damage to Attacks", "+12% to all Elemental Resistances"]);
        assert_eq!(fit_for_slot(&t, "Ring 1", &ring).unwrap().target_slot, "Ring 2");
    }

    #[test]
    fn returns_nothing_for_slots_the_guide_leaves_empty() {
        assert_eq!(fit_for_slot(&TargetBuild::default(), "Boots", &item(&["+1 to Strength"])), None);
    }
}
