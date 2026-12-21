//! Data shapes shared by the engine bridge, the logic and the window. JSON names are camelCase, as in
//! bridge.lua and in loot-helper.json.
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeMap;

/// PoB output values, keyed by PoB's names (Life, FireResist, CombinedDPS, ...).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Stats(pub BTreeMap<String, f64>);

impl Stats {
    /// The value, or 0 if PoB gave none.
    pub fn get(&self, key: &str) -> f64 {
        self.0.get(key).copied().unwrap_or(0.0)
    }
    pub fn opt(&self, key: &str) -> Option<f64> {
        self.0.get(key).copied()
    }
}

impl<const N: usize> From<[(&str, f64); N]> for Stats {
    fn from(list: [(&str, f64); N]) -> Self {
        Stats(list.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
    }
}

/// Lua has one kind of table: an empty one arrives as `[]`.
impl<'de> Deserialize<'de> for Stats {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Table {
            Map(BTreeMap<String, Option<f64>>),
            Empty([(); 0]),
        }
        Ok(match Table::deserialize(d)? {
            Table::Map(m) => Stats(m.into_iter().filter_map(|(k, v)| Some((k, v?))).collect()),
            Table::Empty(_) => Stats::default(),
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Rarity {
    #[default]
    Normal,
    Magic,
    Rare,
    Unique,
    Relic,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ModKind {
    Enchant,
    Rune,
    Implicit,
    #[default]
    Explicit,
    Unique,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ModLine {
    pub text: String,
    pub kind: ModKind,
    /// PoB could not read this line (it has no effect in the calculation).
    #[serde(default, skip_serializing_if = "is_false")]
    pub inactive: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemInfo {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub base: String,
    pub rarity: Rarity,
    #[serde(default)]
    pub corrupted: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub two_handed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quality: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item_level: Option<f64>,
    #[serde(default)]
    pub mods: Vec<ModLine>,
    /// The values on the item itself, with the names on the item card.
    #[serde(default, skip_serializing)]
    pub properties: Stats,
    /// The same as rows of the item card: "Armour: 241".
    #[serde(default, skip_serializing)]
    pub property_rows: Vec<String>,
    /// Item text in PoB's format.
    #[serde(default)]
    pub raw: String,
}

impl ItemInfo {
    /// Title of a rare or unique, otherwise the base.
    pub fn short_name(&self) -> &str {
        self.title.as_deref().unwrap_or(&self.base)
    }
    pub fn is_unique(&self) -> bool {
        matches!(self.rarity, Rarity::Unique | Rarity::Relic)
    }
}

/// Damage of one skill in two readings (see README): basic = hits of one projectile, no ailments, charges
/// or Rage; advanced = PoB's separate parts together, with maximum charges and Rage.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Damage {
    pub basic: f64,
    pub advanced: f64,
    /// Parts of the advanced number, largest first: "Hit", "Ignite", "Bleed", ...
    #[serde(default)]
    pub parts: Vec<DamagePart>,
    /// Number of projectiles, if more than one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projectiles: Option<f64>,
    /// Advanced number if all projectiles hit the same target.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub all_projectiles: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DamagePart {
    pub name: String,
    pub dps: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SkillDps {
    /// Index of the skill group in PoB's Skills tab.
    pub group: i64,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<String>,
    pub dps: f64,
    #[serde(default)]
    pub stats: Stats,
    /// The build's selected main skill.
    #[serde(default, skip_serializing_if = "is_false")]
    pub main: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub damage: Option<Damage>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Gem {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quality: Option<f64>,
    #[serde(default)]
    pub support: bool,
    #[serde(default)]
    pub enabled: bool,
    /// Ids in the game's tables, for the picture: gem item and granted effect.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gem_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effect_id: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GemGroup {
    pub index: i64,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub slot: Option<String>,
    /// Granted by an item, not socketed by the player.
    #[serde(default, skip_serializing_if = "is_false")]
    pub from_item: bool,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub main: bool,
    #[serde(default)]
    pub gems: Vec<Gem>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PassiveNode {
    pub name: String,
    /// "ascendancy" or "keystone"
    pub kind: String,
    #[serde(default)]
    pub lines: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Passives {
    pub points: f64,
    pub weapon_set_points: f64,
    pub ascendancy_points: f64,
    #[serde(default)]
    pub nodes: Vec<PassiveNode>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GearSlot {
    pub slot: String,
    /// Weapon set (1 or 2) for weapon slots, none for all others.
    #[serde(default)]
    pub set: Option<i64>,
    #[serde(default)]
    pub item: Option<ItemInfo>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Jewel {
    pub slot: String,
    pub item: ItemInfo,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Overview {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub class_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ascendancy: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub main_skill: Option<String>,
    /// The main skill selected in PoB does no damage, so the skill with the highest DPS is used instead.
    #[serde(skip_serializing_if = "is_false")]
    pub main_skill_auto: bool,
    pub weapon_set: i64,
    pub stats: Stats,
    pub skills: Vec<SkillDps>,
    pub gem_groups: Vec<GemGroup>,
    pub passives: Passives,
    pub gear: Vec<GearSlot>,
    pub jewels: Vec<Jewel>,
}

impl Overview {
    pub fn worn(&self, slot: &str) -> Option<&ItemInfo> {
        let jewel = || self.jewels.iter().find(|j| j.slot == slot).map(|j| &j.item);
        self.gear.iter().find(|g| g.slot == slot).map_or_else(jewel, |g| g.item.as_ref())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SlotComparison {
    pub slot: String,
    #[serde(default)]
    pub replaces: Option<String>,
    /// `ItemInfo::properties` of the worn item.
    #[serde(default, skip_serializing)]
    pub worn: Stats,
    pub after: Stats,
    #[serde(default)]
    pub delta: Stats,
    /// Basic and advanced damage with the item in this slot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub damage: Option<Damage>,
}

/// Answer of the engine command "slots": the slots that an item fits.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct FilledSlots {
    pub item: ItemInfo,
    #[serde(default)]
    pub slots: Vec<Jewel>,
    #[serde(default)]
    pub empty: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Comparison {
    /// The skill of the numbers, if it was asked for one slot: the other weapon set can have another one.
    #[serde(default, rename = "mainSkill", skip_serializing)]
    pub main_skill: Option<String>,
    pub item: ItemInfo,
    pub before: Stats,
    #[serde(default)]
    pub slots: Vec<SlotComparison>,
    /// Basic and advanced damage of the build as it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub damage: Option<Damage>,
}

// ---------- Verdict ----------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VerdictKind {
    Better,
    Worse,
    Mixed,
    #[default]
    Same,
    Warning,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Change {
    pub key: String,
    pub label: String,
    /// Difference after − before.
    pub delta: f64,
    /// "%" or empty.
    pub unit: &'static str,
    pub good: bool,
}

/// Change of one damage reading.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct DamageChange {
    pub before: f64,
    pub after: f64,
    pub pct: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SlotVerdict {
    pub slot: String,
    pub replaces: Option<String>,
    pub kind: VerdictKind,
    /// Main skill DPS change in %, with the options set in the build.
    pub dps_pct: f64,
    /// Effective health pool change in %.
    pub ehp_pct: f64,
    pub dps_delta: f64,
    pub ehp_delta: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub basic: Option<DamageChange>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub advanced: Option<DamageChange>,
    pub warnings: Vec<String>,
    pub changes: Vec<Change>,
    /// The item itself against the worn one; the key is the name on the item card.
    #[serde(skip_serializing)]
    pub properties: Vec<Change>,
    /// For ordering slots (rings): higher is better.
    pub score: f64,
}

// ---------- Effects of single mods ----------

/// One mod as the engine returns it: the character's numbers with the item but without this mod.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct ModWithout {
    pub text: String,
    pub kind: ModKind,
    #[serde(default)]
    pub inactive: bool,
    pub without: Stats,
    /// Only if the mod does nothing for the main skill: the other skill that it changes most.
    #[serde(default)]
    pub other: Option<OtherSkill>,
}

/// DPS of a skill that is not the main skill, with the item, and without one of its mods.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct OtherSkill {
    pub name: String,
    pub full: f64,
    pub without: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
pub struct SkillKind {
    pub attack: bool,
    pub spell: bool,
    pub minion: bool,
}

/// Answer of the engine command "effects" for one side: the checked item or the worn one.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct EffectsPart {
    pub full: Stats,
    #[serde(default)]
    pub mods: Vec<ModWithout>,
    pub skill: SkillKind,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModEffect {
    pub text: String,
    /// What equipping the item changes because of this mod (for a lost mod: what goes missing).
    pub changes: Vec<Change>,
    pub dim: bool,
    /// What the player can do with it: "+25% Fire res" with a charm in a new charm slot.
    pub hint: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct SkillChange {
    pub name: String,
    pub before: f64,
    pub after: f64,
}

/// Filled step by step after the verdict.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ItemEffects {
    pub slot: String,
    pub gained: Option<Vec<ModEffect>>,
    pub lost: Option<Vec<ModEffect>>,
    pub skills: Option<Vec<SkillChange>>,
    /// The main skill does no damage with this weapon: modifiers count for the weapon itself.
    pub by_weapon: bool,
    /// More is being calculated.
    pub pending: bool,
}

// ---------- Target build ----------

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct WantedStat {
    /// Comparable key, e.g. "res:fire" or "+# to maximum life".
    pub key: String,
    /// Short label for the checklist, e.g. "Fire Resistance".
    pub label: String,
    /// First number of the mod line (the guide item's roll).
    pub value: Option<f64>,
    /// Nice to have (rarity, light radius, …): shown, but not counted for the fit.
    pub minor: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct TargetSlot {
    pub slot: String,
    pub name: String,
    pub base: String,
    /// "RARE", "UNIQUE", ... as PoB writes it.
    pub rarity: String,
    pub unique: bool,
    pub wanted: Vec<WantedStat>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetBuild {
    pub class_name: Option<String>,
    pub ascendancy: Option<String>,
    pub level: Option<f64>,
    pub slots: Vec<TargetSlot>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FitStat {
    pub stat: WantedStat,
    pub item_value: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fit {
    /// Slot of the target build that was used (rings: the better of both).
    pub target_slot: String,
    pub target_name: String,
    pub unique: bool,
    pub have: Vec<FitStat>,
    pub missing: Vec<WantedStat>,
}

// ---------- Saved state (loot-helper.json) ----------

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum BuildSource {
    Ninja { account: String, character: String, league: String },
    /// A build file Path of Building 2 saved on this computer; reloaded whenever PoB saves it.
    File { path: String, name: String },
    Paste,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredBuild {
    pub code: String,
    pub source: BuildSource,
    /// ISO time the code was taken.
    pub imported_at: String,
    /// ISO time poe.ninja last checked the character, or when PoB saved the build file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot_at: Option<String>,
    /// League display name from poe.ninja, e.g. "Forbidden Rites".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub league_name: Option<String>,
    /// Items equipped via "Equip in my build" since the code was taken; applied on every load.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub equips: Vec<EquipRecord>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EquipRecord {
    pub slot: String,
    /// Item text as copied in game.
    pub item_text: String,
    pub name: String,
    /// ISO time it was equipped.
    pub at: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct NinjaCharacter {
    pub account: String,
    pub character: String,
    /// League as used in poe.ninja addresses, e.g. "forbiddenrites".
    pub league: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TargetSource {
    Paste,
    File,
    Link,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredTarget {
    pub code: String,
    /// For source "link": the link it came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    pub name: String,
    pub source: TargetSource,
    pub imported_at: String,
}

// ---------- Upgrade search ----------

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpgradeRequest {
    /// Budget per item.
    pub budget: f64,
    /// "divine" or "exalted"
    pub currency: String,
    pub slots: Vec<String>,
    /// Share of DPS in the weighting (0…1); the rest goes to effective HP.
    pub dps_weight: f64,
    /// Only listings with instant buyout.
    pub instant_only: bool,
    /// Each searched stat at least as high as on the worn item.
    #[serde(default)]
    pub worn_minimum: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Price {
    pub amount: f64,
    pub currency: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpgradeCandidate {
    pub item: ItemInfo,
    /// Listing price as the seller set it.
    pub price: Option<Price>,
    pub price_divine: Option<f64>,
    pub dps_pct: f64,
    pub ehp_pct: f64,
    /// Weighted gain in %.
    pub gain: f64,
    pub upgrade: bool,
    /// Why the item is ruled out (resistance below cap, attributes, spirit, movement speed).
    pub blocking: Vec<String>,
    pub warnings: Vec<String>,
    pub changes: Vec<Change>,
    /// When the listing was put up (ISO).
    pub listed_at: Option<String>,
    /// The trade site with this listing on top (same search, this seller).
    pub trade_url: Option<String>,
    /// Item picture on GGG's CDN.
    pub icon: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpgradeSlotResult {
    pub slot: String,
    /// What the build wears there now.
    pub current: Option<String>,
    /// Matching listings on the trade site.
    pub total: u64,
    /// How many of them Path of Building calculated.
    pub evaluated: usize,
    /// Fetched listings left out because they cost more than the budget.
    pub over_budget: usize,
    /// Price levels searched (1 = cheapest page only).
    pub price_levels: usize,
    /// The search on the trade site (to buy by hand).
    pub trade_url: Option<String>,
    /// Path of Building's weighted search within the budget, for the browser.
    pub weighted_url: Option<String>,
    /// What was searched for, most valuable first.
    pub searched: Vec<String>,
    /// Best first; at most a handful.
    pub candidates: Vec<UpgradeCandidate>,
    pub error: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpgradeStep {
    Weights,
    Search,
    Fetch,
    Evaluate,
    Wait,
}

#[derive(Clone, Debug, PartialEq)]
pub struct UpgradeProgress {
    pub slot: String,
    /// 0-based index of the slot and number of slots.
    pub index: usize,
    pub count: usize,
    pub step: UpgradeStep,
    /// Seconds left while waiting for the trade site's rate limit.
    pub wait_s: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct UpgradeRun {
    pub running: bool,
    pub league: Option<String>,
    /// Exalted per Divine used for prices.
    pub exalted_per_divine: Option<f64>,
    pub budget_exalted: Option<f64>,
    pub progress: Option<UpgradeProgress>,
    pub results: Vec<UpgradeSlotResult>,
    pub error: Option<String>,
}

pub fn is_false(b: &bool) -> bool {
    !*b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_lua_tables_and_null_values_are_accepted() {
        assert_eq!(serde_json::from_str::<Stats>("[]").unwrap(), Stats::default());
        assert_eq!(serde_json::from_str::<Stats>(r#"{"Life":10,"Mana":null}"#).unwrap(), Stats::from([("Life", 10.0)]));
    }

    #[test]
    fn saved_sources_keep_the_format_of_the_older_version() {
        let s = BuildSource::Ninja { account: "A-1".into(), character: "C".into(), league: "l".into() };
        let text = serde_json::to_string(&s).unwrap();
        assert_eq!(text, r#"{"kind":"ninja","account":"A-1","character":"C","league":"l"}"#);
        assert_eq!(serde_json::from_str::<BuildSource>(r#"{"kind":"paste"}"#).unwrap(), BuildSource::Paste);
    }
}
