//! Upgrade search: which items within a budget are better than what the build wears?
//!
//! 1. Path of Building weighs every mod that can roll on the slot (TradeQueryGenerator, see bridge.lua).
//! 2. Those weights become a short list of stats that matter (searchstats.rs: variants merged into the trade
//!    site's pseudo totals, defence mods only for the base's defences, minor stats left out).
//! 3. A weighted-sum trade search is too complex for anonymous requests, so they become a "count" search:
//!    items within the budget that have at least N of the stats with a decent roll, cheapest first.
//!    (No login, no POESESSID, no PoB OAuth token.)
//! 4. PoB calculates every candidate exactly; the ranking below uses those numbers only.
//!
//! Queries are the trade site's JSON: { query: { status, filters, stats: [groups] }, sort }.
use crate::{json_number, round, searchstats::SearchStat};
use base::{types::UpgradeCandidate, util::url_encode};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::collections::HashSet;

/// One mod as weighed by PoB for this slot (most valuable first).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PobModWeight {
    /// Trade stat id, e.g. "explicit.stat_3299347043".
    pub id: String,
    /// Trade stat text, e.g. "#% to Cold Resistance" (none if PoB had none).
    pub text: Option<String>,
    /// Effect per point of the mod.
    pub weight: f64,
    /// Effect of the tested roll (PoB's weighted DPS/EHP gain ×1000).
    pub effect: f64,
    /// The roll PoB tested: middle of the mod's range on this item category.
    pub tested_value: Option<f64>,
}

#[derive(Clone, Debug, Default)]
pub struct AnonymousQueryOptions {
    /// Budget per item as Exalted equivalent (the trade site's default price unit for PoE2).
    pub max_exalted: f64,
    /// Lower price limit as Exalted equivalent (for the price levels of a big market).
    pub min_exalted: Option<f64>,
    /// How many of the stats an item must have.
    pub min_count: usize,
    /// A mod only counts with at least this share of PoB's tested (middle) roll.
    pub roll_share: f64,
    /// Stat filters every candidate must have (e.g. movement speed on boots).
    pub required: Vec<Value>,
    /// Trade site equipment filters, e.g. { ev: { min: 1 } } to stay on bases with the same defences.
    pub equipment: Option<Value>,
}

pub struct QueryStep {
    pub min_count: usize,
    pub roll_share: f64,
}

/// Searches tried one after another until enough listings match: first strict (4 of the stats with a good
/// roll), then looser (one stat less, 70 % of the roll). Strict first because the cheapest listings of a loose
/// search are mostly junk; at most two searches per slot keep the trade site's search limit in reach.
pub const QUERY_STEPS: [QueryStep; 2] = [QueryStep { min_count: 4, roll_share: 1.0 }, QueryStep { min_count: 3, roll_share: 0.7 }];

/// How many of n stats a step asks for: never all of few stats in the loose step.
pub fn count_for(min_count: usize, n: usize, loose: bool) -> usize {
    min_count.min(n.saturating_sub(usize::from(loose))).max(1)
}

/// A step with at least this many results is used as it is.
pub const ENOUGH_RESULTS: u64 = 20;
/// Listings fetched and calculated per slot (10 per fetch).
pub const CANDIDATES_PER_SLOT: usize = 30;
/// Of those, the cheapest ones; the rest is spread over the pricier listings up to the budget.
pub const CHEAPEST_CANDIDATES: usize = 10;

/// Which listings to calculate. The search returns up to 100 ids sorted by price; the cheapest barely meet
/// the minimum rolls, the better items cost more. So: the cheapest few plus an even spread over the rest.
pub fn pick_candidates(ids: &[String], count: usize, cheapest: usize) -> Vec<String> {
    if ids.len() <= count {
        return ids.to_vec();
    }
    let (head, rest) = ids.split_at(cheapest);
    let n = count - head.len();
    let spread = (1..=n).map(|i| rest[round((i * rest.len()) as f64 / n as f64) as usize - 1].clone());
    head.iter().cloned().chain(spread).collect()
}

/// A big market (more matches than the one page of ids the trade site returns) is searched again from these
/// shares of the budget upwards: the cheapest page of 10 000 helmets only holds 1-Chaos items, the items worth
/// buying for the budget would never be calculated. Each level adds one search per slot.
pub const PRICE_LEVELS: [f64; 2] = [0.1, 0.33];
/// The trade site returns at most this many ids per search.
pub const IDS_PER_SEARCH: u64 = 100;

/// Listings to calculate from several price levels (no list is empty, each is sorted by price, cheapest first):
/// the same number from each level, the cheapest few of it plus an even spread over the rest; duplicates only once.
pub fn pick_from_levels(lists: &[&[String]], count: usize) -> Vec<Vec<String>> {
    if let [only] = lists {
        return vec![pick_candidates(only, count, CHEAPEST_CANDIDATES)];
    }
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (i, list) in lists.iter().enumerate() {
        let per = count / lists.len();
        let want = if i == lists.len() - 1 { count - per * i } else { per };
        let fresh: Vec<_> = list.iter().filter(|id| !seen.contains(*id)).cloned().collect();
        let picked = pick_candidates(&fresh, want, want.div_ceil(3));
        seen.extend(picked.iter().cloned());
        out.push(picked);
    }
    out
}

/// Slots the upgrade search covers (the equipment slots PoB's trade search supports).
pub const UPGRADE_SLOTS: [&str; 10] = ["Weapon 1", "Weapon 2", "Helmet", "Body Armour", "Gloves", "Boots", "Amulet", "Ring 1", "Ring 2", "Belt"];

/// Copy of a JSON object; empty for anything else (Lua's empty table arrives as `[]`).
fn object(v: &Value) -> Map<String, Value> {
    v.as_object().cloned().unwrap_or_default()
}

/// Adds one entry to the query's trade filters.
fn set_trade_filter(q: &mut Value, key: &str, value: Value) {
    let mut filters = object(&q["query"]["filters"]);
    let mut trade = filters.get("trade_filters").map(|t| object(&t["filters"])).unwrap_or_default();
    trade.insert(key.into(), value);
    filters.insert("trade_filters".into(), json!({ "filters": trade }));
    q["query"]["filters"] = filters.into();
}

const SEARCH_PAGE: &str = "https://www.pathofexile.com/trade2/search/poe2";

fn query_url(league: &str, q: &Value) -> String {
    format!("{SEARCH_PAGE}/{}?q={}", url_encode(league), url_encode(&q.to_string()))
}

/// The trade site's page with one listing on top: the same search, limited to the seller and the item's base type.
/// The page runs the search itself from ?q=… – that costs no request from this app.
pub fn listing_url(league: &str, query: &Value, seller: &str, base_type: Option<&str>) -> String {
    let mut q = query.clone();
    if let Some(base) = base_type.filter(|b| !b.is_empty()) {
        q["query"]["type"] = base.into();
    }
    set_trade_filter(&mut q, "account", json!({ "input": seller }));
    query_url(league, &q)
}

fn price_limit(exalted: f64) -> f64 {
    exalted.floor().max(1.0)
}

/// Path of Building's own weighted search (every mod weighted for this build, at least the score of the worn
/// item, best first), limited to the budget – opened in the user's browser. Too complex for anonymous
/// requests, but the trade site runs it for a signed-in user; the app itself sends nothing.
/// `pob` is the query of the engine command "upgradeQuery": { query: { … }, sort }.
pub fn weighted_search_url(league: &str, pob: &Value, max_exalted: Option<f64>) -> String {
    let mut q = pob.clone();
    if let Some(max) = max_exalted {
        set_trade_filter(&mut q, "price", json!({ "max": json_number(price_limit(max)) }));
    }
    // Leave out empty groups ("and"/"not" without filters) – they only make the link longer.
    if let Some(groups) = q.pointer_mut("/query/stats").and_then(Value::as_array_mut) {
        groups.retain(|g| g["filters"].as_array().is_some_and(|f| !f.is_empty()));
    }
    query_url(league, &q)
}

/// The trade site's page for a search, to look at and buy by hand.
pub fn trade_search_url(league: &str, query_id: &str) -> String {
    format!("{SEARCH_PAGE}/{}/{}", url_encode(league), url_encode(query_id))
}

/// Movement speed from all sources – the trade site's own pseudo stat.
pub const MOVEMENT_SPEED_STAT: &str = "pseudo.pseudo_increased_movement_speed";

/// "x% increased Movement Speed" on an item's mod lines (0 if none).
pub fn movement_speed_of(lines: &[&str]) -> f64 {
    let re = re!(r"(?i)^([0-9]+(?:\.[0-9]+)?)% increased Movement Speed$");
    lines.iter().filter_map(|t| re.captures(t)?[1].parse::<f64>().ok()).sum()
}

/// Builds a search the trade site accepts without login: a "count" group with the stats that matter (each with
/// a minimum roll), required stats in an "and" group, the base's defences, the budget as Exalted-equivalent
/// price limit (no currency option – otherwise only listings priced in that very currency would match),
/// cheapest first.
pub fn anonymous_upgrade_query(pob: &Value, stats: &[SearchStat], opts: &AnonymousQueryOptions) -> Result<Value, String> {
    if stats.is_empty() {
        return Err("Path of Building found no mods that improve this slot".into());
    }
    let count_filter = |m: &SearchStat| {
        let min = m.value.map_or(0.0, |v| (v * opts.roll_share).floor()).max(m.at_least.unwrap_or(0.0));
        if min >= 1.0 {
            json!({ "id": m.id, "value": { "min": json_number(min) } })
        } else {
            json!({ "id": m.id })
        }
    };
    let count_filters: Vec<_> = stats.iter().map(count_filter).collect();

    let mut filters = Map::new();
    if let Some(t) = pob["query"]["filters"].get("type_filters") {
        filters.insert("type_filters".into(), json!({ "filters": object(&t["filters"]) }));
    }
    if let Some(e) = &opts.equipment {
        filters.insert("equipment_filters".into(), json!({ "filters": e }));
    }
    let max = price_limit(opts.max_exalted);
    let mut price = json!({ "max": json_number(max) });
    if let Some(min) = opts.min_exalted.filter(|m| *m >= 1.0 && *m < max) {
        price["min"] = json_number(min.floor());
    }
    filters.insert("trade_filters".into(), json!({ "filters": { "price": price } }));

    let mut groups = vec![json!({ "type": "count", "value": { "min": opts.min_count.min(stats.len()) }, "filters": count_filters })];
    if !opts.required.is_empty() {
        groups.push(json!({ "type": "and", "filters": opts.required }));
    }
    let status = pob["query"].get("status").cloned().unwrap_or_else(|| json!({ "option": "securable" }));
    Ok(json!({ "query": { "status": status, "filters": filters, "stats": groups }, "sort": { "price": "asc" } }))
}

/// Gains below this (in %) count as "about the same".
pub const MIN_GAIN_PCT: f64 = 1.0;

/// Weighted gain in % (dps_weight 0…1, the rest is for effective HP), and whether the item is an upgrade.
pub fn score(dps_pct: f64, ehp_pct: f64, dps_weight: f64, blocked: bool) -> (f64, bool) {
    let gain = dps_weight * dps_pct + (1.0 - dps_weight) * ehp_pct;
    (gain, !blocked && gain >= MIN_GAIN_PCT)
}

/// Real upgrades first (best weighted gain first, cheaper on ties), then the rest; blocked items last.
pub fn rank_candidates(list: &mut [UpgradeCandidate]) {
    let bucket = |c: &UpgradeCandidate| if c.upgrade { 0 } else { 1 + usize::from(!c.blocking.is_empty()) };
    let price = |c: &UpgradeCandidate| c.price_divine.unwrap_or(f64::INFINITY);
    list.sort_by(|a, b| bucket(a).cmp(&bucket(b)).then(b.gain.total_cmp(&a.gain)).then(price(a).total_cmp(&price(b))));
}

#[cfg(test)]
mod tests {
    use super::*;
    use base::{types::ItemInfo, util::url_decode};

    fn pob_query() -> Value {
        json!({
            "query": {
                "status": { "option": "securable" },
                "filters": { "type_filters": { "filters": { "category": { "option": "armour.boots" } } } },
                "stats": [{ "type": "weight", "filters": [] }],
            },
            "sort": { "statgroup.0": "desc" },
        })
    }

    fn stats() -> Vec<SearchStat> {
        let stat = |id: &str, value, at_least| SearchStat { id: id.into(), value: Some(value), at_least, ..Default::default() };
        vec![
            stat("pseudo.pseudo_total_life", 80.0, None),
            stat("pseudo.pseudo_total_cold_resistance", 30.0, Some(25.0)),
            stat("explicit.stat_small", 0.6, None),
        ]
    }

    fn opts(max_exalted: f64) -> AnonymousQueryOptions {
        AnonymousQueryOptions { max_exalted, min_count: 3, roll_share: 0.7, ..Default::default() }
    }

    fn query(o: AnonymousQueryOptions) -> Value {
        anonymous_upgrade_query(&pob_query(), &stats(), &o).unwrap()
    }

    fn query_in(url: &str) -> Value {
        serde_json::from_str(&url_decode(url.split_once("?q=").unwrap().1).unwrap()).unwrap()
    }

    fn ids(prefix: &str, n: usize) -> Vec<String> {
        (0..n).map(|i| format!("{prefix}{i}")).collect()
    }

    #[test]
    fn builds_a_count_search_with_minimum_rolls_the_price_limit_in_exalted_and_cheapest_first() {
        let speed = json!({ "id": MOVEMENT_SPEED_STAT, "value": { "min": 30 } });
        let q = query(AnonymousQueryOptions { required: vec![speed.clone()], equipment: Some(json!({ "ev": { "min": 1 } })), ..opts(1098.4) });
        assert_eq!(
            q,
            json!({
                "query": {
                    "status": { "option": "securable" },
                    "filters": {
                        "type_filters": { "filters": { "category": { "option": "armour.boots" } } },
                        "equipment_filters": { "filters": { "ev": { "min": 1 } } },
                        // No currency option – otherwise only listings priced in that currency would match.
                        "trade_filters": { "filters": { "price": { "max": 1098 } } },
                    },
                    "stats": [
                        {
                            "type": "count",
                            "value": { "min": 3 },
                            "filters": [
                                { "id": "pseudo.pseudo_total_life", "value": { "min": 56 } },
                                // The worn item's value wins over the looser roll minimum.
                                { "id": "pseudo.pseudo_total_cold_resistance", "value": { "min": 25 } },
                                // Tiny rolls have no minimum.
                                { "id": "explicit.stat_small" },
                            ],
                        },
                        { "type": "and", "filters": [speed] },
                    ],
                },
                "sort": { "price": "asc" },
            })
        );
    }

    #[test]
    fn never_asks_for_more_stats_than_it_searches_for_loose_steps_ask_for_one_less() {
        assert_eq!(query(AnonymousQueryOptions { min_count: 4, ..opts(100.0) })["query"]["stats"][0]["value"], json!({ "min": 3 }));
        assert_eq!([count_for(4, 8, false), count_for(3, 8, true), count_for(4, 2, false), count_for(3, 2, true)], [4, 3, 2, 1]);
    }

    #[test]
    fn fails_clearly_when_pob_finds_nothing_worth_searching() {
        assert!(anonymous_upgrade_query(&pob_query(), &[], &opts(100.0)).unwrap_err().contains("no mods"));
    }

    #[test]
    fn reads_movement_speed_from_mod_lines() {
        assert_eq!(movement_speed_of(&["30% increased Movement Speed", "+84 to maximum Life", "5% increased Movement Speed"]), 35.0);
        assert_eq!(movement_speed_of(&["+84 to maximum Life"]), 0.0);
    }

    #[test]
    fn calculates_the_cheapest_listings_plus_a_spread_up_to_the_budget() {
        let ids = ids("id", 100);
        let picked = pick_candidates(&ids, 30, 10);
        assert_eq!((picked.len(), picked.iter().collect::<HashSet<_>>().len()), (30, 30));
        assert_eq!(picked[..10], ids[..10]);
        assert_eq!(picked[29], "id99");
        assert_eq!(pick_candidates(&ids[..7], 30, 10), ids[..7]);
    }

    #[test]
    fn spreads_the_calculated_listings_over_the_price_levels_of_a_big_market() {
        let picks = pick_from_levels(&[&ids("cheap", 100), &ids("mid", 100), &ids("top", 100)], 30);
        assert_eq!(picks.iter().map(Vec::len).collect::<Vec<_>>(), [10, 10, 10]);
        assert_eq!((picks[1][0].as_str(), picks[2][9].as_str()), ("mid0", "top99"));
        // Listings found on two levels are calculated once.
        let list = |s: &str| s.split(' ').map(String::from).collect::<Vec<_>>();
        assert_eq!(pick_from_levels(&[&list("a b c"), &list("b c d")], 4), [list("a c"), list("b d")]);
        // One level: as before.
        assert_eq!(pick_from_levels(&[&ids("x", 100)], 30), [pick_candidates(&ids("x", 100), 30, 10)]);
    }

    #[test]
    fn sets_a_lower_price_limit_for_a_price_level() {
        let price = |min| query(AnonymousQueryOptions { min_exalted: Some(min), ..opts(1000.0) })["query"]["filters"]["trade_filters"].clone();
        assert_eq!(price(330.0), json!({ "filters": { "price": { "min": 330, "max": 1000 } } }));
        assert_eq!(price(0.5), json!({ "filters": { "price": { "max": 1000 } } }));
    }

    #[test]
    fn links_one_listing_same_search_limited_to_the_seller_and_base_type() {
        let q = query(opts(500.0));
        let url = listing_url("Forbidden Rites", &q, "Seller#1234", Some("Wanderer Shoes"));
        assert!(url.starts_with("https://www.pathofexile.com/trade2/search/poe2/Forbidden%20Rites?q="));
        let back = query_in(&url);
        assert_eq!(back["query"]["type"], "Wanderer Shoes");
        assert_eq!(
            back["query"]["filters"]["trade_filters"],
            json!({ "filters": { "price": { "max": 500 }, "account": { "input": "Seller#1234" } } })
        );
        assert_eq!(back["query"]["stats"], q["query"]["stats"]);
    }

    #[test]
    fn links_pobs_weighted_search_within_the_budget_for_the_browser() {
        let mut pob = pob_query();
        pob["query"]["stats"] = json!([
            { "type": "weight", "value": { "min": 22.09 }, "filters": [{ "id": "explicit.stat_a", "value": { "weight": 31.5 } }] },
            { "type": "and", "filters": [] },
        ]);
        let back = query_in(&weighted_search_url("Forbidden Rites", &pob, Some(5440.7)));
        assert_eq!(back["sort"], json!({ "statgroup.0": "desc" }));
        assert_eq!(back["query"]["stats"], json!([pob["query"]["stats"][0]]));
        assert_eq!(back["query"]["filters"]["trade_filters"], json!({ "filters": { "price": { "max": 5440 } } }));
        assert_eq!(back["query"]["filters"]["type_filters"], pob["query"]["filters"]["type_filters"]);
        // Lua's empty table where a map is expected; no price limit without a budget.
        pob["query"]["filters"] = json!([]);
        let filters = |max| query_in(&weighted_search_url("X", &pob, max))["query"]["filters"].clone();
        assert_eq!(filters(Some(1.0)), json!({ "trade_filters": { "filters": { "price": { "max": 1 } } } }));
        assert_eq!(filters(None), json!([]));
    }

    #[test]
    fn links_the_search_on_the_trade_site() {
        assert_eq!(trade_search_url("Forbidden Rites", "Ab12Cd"), "https://www.pathofexile.com/trade2/search/poe2/Forbidden%20Rites/Ab12Cd");
    }

    #[test]
    fn weights_dps_and_ehp_and_needs_at_least_1_percent_gain() {
        assert_eq!(score(4.0, -2.0, 0.5, false), (1.0, true));
        assert!(!score(4.0, -2.0, 0.0, false).1);
        assert!(!score(10.0, 10.0, 0.5, true).1);
    }

    #[test]
    fn lists_upgrades_first_blocked_items_last_cheaper_first_on_ties() {
        let c = |name: &str, dps, ehp, price, blocked: bool| {
            let (gain, upgrade) = score(dps, ehp, 0.5, blocked);
            let item = ItemInfo { name: name.into(), ..Default::default() };
            UpgradeCandidate { item, gain, upgrade, price_divine: Some(price), blocking: vec!["x".into(); usize::from(blocked)], ..Default::default() }
        };
        let mut list = [
            c("blocked", 20.0, 20.0, 1.0, true),
            c("worse", -1.0, 0.0, 1.0, false),
            c("good-expensive", 4.0, 4.0, 2.0, false),
            c("good-cheap", 4.0, 4.0, 0.5, false),
            c("best", 10.0, 0.0, 3.0, false),
        ];
        rank_candidates(&mut list);
        assert_eq!(list.each_ref().map(|c| c.item.name.as_str()), ["best", "good-cheap", "good-expensive", "worse", "blocked"]);
    }
}
