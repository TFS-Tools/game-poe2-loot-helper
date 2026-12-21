//! Runs the upgrade search slot by slot (see upgrades.rs for the idea):
//! PoB weighs the mods → anonymous count search on the trade site → fetch the cheapest listings →
//! PoB calculates each one in the build → ranking. Buying stays with the user (trade site link).
pub use crate::trade::SearchError;
use crate::{
    economy::{budget_in_exalted, to_divine, CurrencyRates},
    json_number,
    searchstats::{defence_filters, search_stats, with_worn_minimums, Defences},
    trade::TradeClient,
    tradeitem::trade_item_to_pob,
    upgrades::*,
    verdict::{blocking_warnings, judge_slot},
};
use base::types::*;
use serde::{de::DeserializeOwned, Deserialize};
use serde_json::{json, Value};

/// Candidates shown per slot.
pub const SHOWN_PER_SLOT: usize = 6;
/// Longest wait for the trade site's rate limit before giving up (the limit then lasts minutes).
pub const MAX_RATE_WAIT_MS: u64 = 90_000;
/// How often one request waits for the rate limit.
const MAX_RATE_WAITS: usize = 3;

pub struct UpgradeDeps<'a> {
    /// A request to the PoB engine with the current build loaded: command and arguments.
    pub engine: &'a dyn Fn(&str, Value) -> Result<Value, String>,
    pub trade: &'a mut TradeClient,
    pub rates: &'a CurrencyRates,
    pub league: &'a str,
    /// true once the user cancelled or the build changed.
    pub cancelled: &'a dyn Fn() -> bool,
    pub on_progress: &'a dyn Fn(UpgradeProgress),
    pub on_slot_done: &'a dyn Fn(UpgradeSlotResult),
}

impl UpgradeDeps<'_> {
    fn check(&self) -> Result<(), SearchError> {
        if (self.cancelled)() {
            Err(SearchError::Cancelled)
        } else {
            Ok(())
        }
    }

    fn ask_engine<T: DeserializeOwned>(&self, cmd: &str, args: Value) -> Result<T, SearchError> {
        let answer = (self.engine)(cmd, args);
        self.check()?;
        serde_json::from_value(answer?).map_err(unreadable)
    }

    /// Waits out the trade site's rate limit (with progress) instead of failing; gives up on long blocks.
    fn ask_trade<T>(
        &mut self,
        progress: UpgradeProgress,
        call: impl Fn(&mut TradeClient, &dyn Fn() -> bool) -> Result<T, SearchError>,
    ) -> Result<T, SearchError> {
        let mut waits = 0;
        loop {
            (self.on_progress)(progress.clone());
            let answer = call(self.trade, self.cancelled);
            let mut left = match answer {
                Err(SearchError::RateLimit { wait_ms, .. }) if wait_ms <= MAX_RATE_WAIT_MS && waits < MAX_RATE_WAITS => wait_ms + 250,
                _ => {
                    self.check()?;
                    return answer;
                }
            };
            waits += 1;
            // Wait in steps of one second, so that the progress counts down.
            while left > 0 {
                (self.on_progress)(UpgradeProgress { step: UpgradeStep::Wait, wait_s: Some(left.div_ceil(1000)), ..progress.clone() });
                let step = left.min(1000);
                self.trade.wait(step, self.cancelled)?;
                left -= step;
            }
        }
    }
}

fn unreadable(e: serde_json::Error) -> SearchError {
    SearchError::Other(format!("Path of Building sent an unreadable answer: {e}"))
}

/// Answer of the engine command "upgradeQuery".
#[derive(Deserialize)]
struct Weighed {
    query: Value,
    #[serde(default)]
    mods: Value,
    defences: Option<Defences>,
}

/// Answer of the engine command "evaluate".
#[derive(Deserialize)]
struct Evaluated {
    replaces: Option<String>,
    before: Stats,
    results: Vec<Value>,
}

/// One calculated listing; those that PoB could not use have an "error" instead.
#[derive(Deserialize)]
struct Calculated {
    key: String,
    item: ItemInfo,
    after: Stats,
}

fn full_name(item: &ItemInfo) -> String {
    item.title.as_ref().unwrap_or(&item.name).clone()
}

fn search_slot(slot: &str, current: Option<&ItemInfo>, req: &UpgradeRequest, deps: &mut UpgradeDeps, index: usize) -> Result<UpgradeSlotResult, SearchError> {
    let step = |step| UpgradeProgress { slot: slot.into(), index, count: req.slots.len(), step, wait_s: None };
    let mut result = UpgradeSlotResult { slot: slot.into(), current: current.map(full_name), ..Default::default() };
    let league = deps.league;
    let dps_weight = req.dps_weight.clamp(0.0, 1.0);

    (deps.on_progress)(step(UpgradeStep::Weights));
    let args = json!({ "slot": slot, "dpsWeight": dps_weight, "ehpWeight": 1.0 - dps_weight, "instantOnly": req.instant_only });
    let pob: Weighed = deps.ask_engine("upgradeQuery", args)?;
    if !pob.query["query"].is_object() {
        return Err(SearchError::Other("Path of Building made no search for this slot".into()));
    }
    // Mods without a usable number (null) are left out.
    let mods: Vec<_> = pob.mods.as_array().into_iter().flatten().filter_map(|m| PobModWeight::deserialize(m).ok()).collect();

    let worn: Vec<&str> = current.map(|c| c.mods.iter().map(|m| m.text.as_str()).collect()).unwrap_or_default();
    // Boots without movement speed are almost never an upgrade – ask for at least as much as now.
    let speed = if slot == "Boots" { movement_speed_of(&worn) } else { 0.0 };
    let speed_filter = (speed > 0.0).then(|| json!({ "id": MOVEMENT_SPEED_STAT, "value": { "min": json_number(speed) } }));
    let max_exalted = budget_in_exalted(deps.rates, req.budget, &req.currency);
    // PoB's weighted search as a link for the browser – costs no request of the app.
    result.weighted_url = Some(weighted_search_url(league, &pob.query, Some(max_exalted)));

    // Only the stats that count: variants merged, defences that fit the base, no minor ones.
    let mut stats = search_stats(&mods, slot, pob.defences);
    if req.worn_minimum {
        stats = with_worn_minimums(stats, &worn);
    }
    result.searched = stats.iter().map(|s| s.at_least.map_or(s.label.clone(), |v| format!("{} ≥ {v}", s.label))).collect();

    let mut opts = AnonymousQueryOptions {
        max_exalted,
        required: speed_filter.into_iter().collect(),
        equipment: defence_filters(slot, pob.defences),
        ..Default::default()
    };
    let search = |deps: &mut UpgradeDeps, query: &Value| deps.ask_trade(step(UpgradeStep::Search), |trade, cancelled| trade.search(league, query, cancelled));
    let mut best = None;
    for (i, s) in QUERY_STEPS.iter().enumerate() {
        opts.min_count = count_for(s.min_count, stats.len(), i > 0);
        opts.roll_share = s.roll_share;
        let query = anonymous_upgrade_query(&pob.query, &stats, &opts)?;
        let found = search(deps, &query)?;
        let enough = found.total >= ENOUGH_RESULTS;
        best = Some((found, query));
        if enough {
            break;
        }
    }
    let Some((found, used)) = best else { return Ok(result) };
    result.total = found.total;
    result.trade_url = Some(trade_search_url(league, &found.id));
    if found.result.is_empty() {
        return Ok(result);
    }

    // Big market: the one page of ids only has the cheapest listings. Then also search from 10 % and 33 % of
    // the budget, so that the items the budget can buy are calculated as well.
    let mut searches = vec![found];
    if result.total > IDS_PER_SEARCH && max_exalted > 0.0 {
        for share in PRICE_LEVELS {
            opts.min_exalted = Some(max_exalted * share);
            let level = search(deps, &anonymous_upgrade_query(&pob.query, &stats, &opts)?)?;
            if !level.result.is_empty() {
                searches.push(level);
            }
        }
    }
    result.price_levels = searches.len();

    let lists: Vec<&[String]> = searches.iter().map(|s| s.result.as_slice()).collect();
    let mut listings = Vec::new();
    for (s, ids) in searches.iter().zip(pick_from_levels(&lists, CANDIDATES_PER_SLOT)) {
        for ids in ids.chunks(10) {
            listings.extend(deps.ask_trade(step(UpgradeStep::Fetch), |trade, cancelled| trade.fetch_listings(&s.id, ids, cancelled))?);
        }
    }

    // The trade site converts prices with its own Divine rate, which can differ a lot from poe.ninja – so the
    // price is checked against the budget here again.
    let rates = deps.rates;
    let price_divine = |p: &Option<Price>| p.as_ref().and_then(|p| to_divine(rates, p.amount, &p.currency));
    let budget_divine = if req.currency == "divine" { req.budget } else { req.budget / rates.exalted_per_divine };
    let fetched = listings.len();
    listings.retain(|l| price_divine(&l.listing.price).is_none_or(|d| d <= budget_divine * 1.001));
    result.over_budget = fetched - listings.len();

    // Listings without a readable item are skipped.
    let items: Vec<_> = listings.iter().filter_map(|l| Some(json!({ "key": l.id, "itemText": trade_item_to_pob(&l.item)? }))).collect();
    (deps.on_progress)(step(UpgradeStep::Evaluate));
    let ev: Evaluated = deps.ask_engine("evaluate", json!({ "slot": slot, "items": items }))?;

    for r in ev.results.into_iter().filter(|r| r.get("error").is_none()) {
        let r: Calculated = serde_json::from_value(r).map_err(unreadable)?;
        let Some(l) = listings.iter().find(|l| l.id == r.key) else { continue };
        let blocking = blocking_warnings(&ev.before, &r.after);
        let cmp = SlotComparison { slot: slot.into(), replaces: ev.replaces.clone(), after: r.after, ..Default::default() };
        let verdict = judge_slot(&ev.before, None, &cmp);
        let (gain, upgrade) = score(verdict.dps_pct, verdict.ehp_pct, dps_weight, !blocking.is_empty());
        let seller = l.listing.account.as_ref().and_then(|a| a.name.as_deref()).filter(|n| !n.is_empty());
        result.candidates.push(UpgradeCandidate {
            item: r.item,
            price: l.listing.price.clone(),
            price_divine: price_divine(&l.listing.price),
            dps_pct: verdict.dps_pct,
            ehp_pct: verdict.ehp_pct,
            gain,
            upgrade,
            warnings: verdict.warnings.into_iter().filter(|w| !blocking.contains(w)).collect(),
            blocking,
            changes: verdict.changes,
            listed_at: l.listing.indexed.clone(),
            trade_url: seller.map(|s| listing_url(league, &used, s, l.item["baseType"].as_str())),
            icon: l.item["icon"].as_str().filter(|i| i.starts_with("https://web.poecdn.com/")).map(String::from),
        });
    }
    result.evaluated = result.candidates.len();
    rank_candidates(&mut result.candidates);
    result.candidates.truncate(SHOWN_PER_SLOT);
    Ok(result)
}

/// Searches all requested slots one after another. A slot that fails is reported and the search goes on;
/// a long rate-limit block or cancelling stops everything (no further requests).
pub fn run_upgrade_search(req: &UpgradeRequest, gear: &[GearSlot], deps: &mut UpgradeDeps) -> Result<Vec<UpgradeSlotResult>, SearchError> {
    let mut results = Vec::new();
    for (index, slot) in req.slots.iter().enumerate() {
        let current = gear.iter().find(|g| g.slot == *slot).and_then(|g| g.item.as_ref());
        let r = match search_slot(slot, current, req, deps, index) {
            Err(SearchError::Other(error)) => {
                UpgradeSlotResult { slot: slot.clone(), current: current.map(full_name), error: Some(error), ..Default::default() }
            }
            r => r?,
        };
        results.push(r.clone());
        (deps.on_slot_done)(r);
    }
    Ok(results)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trade::tests::FakeClock;
    use base::{
        http::{Http, Request, Response},
        util::url_encode,
    };
    use std::{
        cell::{Cell, RefCell},
        sync::{Arc, Mutex},
    };

    fn boots() -> ItemInfo {
        ItemInfo {
            name: "Old Boots".into(),
            base: "Wanderer Shoes".into(),
            rarity: Rarity::Rare,
            mods: ["25% increased Movement Speed", "+90 to maximum Life"].map(|t| ModLine { text: t.into(), ..Default::default() }).into(),
            ..Default::default()
        }
    }

    fn req() -> UpgradeRequest {
        UpgradeRequest { budget: 2.0, currency: "divine".into(), slots: vec!["Boots".into()], dps_weight: 0.5, instant_only: true, worn_minimum: false }
    }

    fn engine(cmd: &str, args: Value) -> Result<Value, String> {
        if cmd == "upgradeQuery" {
            return Ok(json!({
                "query": {
                    "query": {
                        "status": { "option": "securable" },
                        "filters": { "type_filters": { "filters": { "category": { "option": "armour.boots" } } } },
                        "stats": [{ "type": "weight", "filters": [] }],
                    },
                    "sort": { "statgroup.0": "desc" },
                },
                "mods": [
                    { "id": "explicit.stat_life", "text": "+# to maximum Life", "weight": 2, "effect": 160, "testedValue": 80 },
                    { "id": "explicit.stat_cold", "text": "+#% to Cold Resistance", "weight": 2, "effect": 60, "testedValue": 30 },
                    { "id": "explicit.stat_small", "text": "#% increased Stun Threshold", "weight": 0.5, "effect": 0.3, "testedValue": 0.6 },
                    { "id": "explicit.stat_useless", "text": "#% increased Light Radius", "weight": 0, "effect": 0, "testedValue": 10 },
                    { "id": "explicit.stat_broken", "text": null, "weight": null, "effect": 0, "testedValue": null },
                ],
                "defences": null,
            }));
        }
        // The second listing is the real upgrade (+6 % EHP); the first loses DPS.
        let result = |(i, it): (usize, &Value)| {
            json!({
                "key": it["key"],
                "item": { "name": format!("Candidate {i}"), "base": "Wanderer Shoes", "rarity": "RARE", "mods": [], "raw": "" },
                "after": { "CombinedDPS": if i == 0 { 950 } else { 1000 }, "TotalEHP": if i == 1 { 10600 } else { 10000 } },
            })
        };
        let results: Vec<_> = args["items"].as_array().unwrap().iter().enumerate().map(result).collect();
        Ok(json!({ "slot": "Boots", "replaces": "Old Boots", "before": { "CombinedDPS": 1000, "TotalEHP": 10000 }, "results": results }))
    }

    /// Three real boots listings from the trade site (account data removed).
    fn listings() -> Value {
        serde_json::from_str(include_str!("../../../test/fixtures/trade-boots.json")).unwrap()
    }

    /// The trade site: each search answers with the next total and the same three listings.
    struct Site {
        totals: Vec<u64>,
        listings: Value,
        /// Answers for the first requests instead of the normal ones.
        first: Mutex<Vec<Response>>,
        searches: Mutex<Vec<Value>>,
        fetched: Mutex<Vec<String>>,
    }

    impl Site {
        fn new(totals: &[u64]) -> Self {
            Site { totals: totals.to_vec(), listings: listings(), first: Default::default(), searches: Default::default(), fetched: Default::default() }
        }
        /// Refuses the first request with a rate limit.
        fn limited(seconds: &str) -> Self {
            let res = Response { status: 429, headers: vec![("retry-after".into(), seconds.into())], ..Default::default() };
            Site { first: Mutex::new(vec![res]), ..Site::new(&[25]) }
        }
        fn searches(&self) -> Vec<Value> {
            self.searches.lock().unwrap().clone()
        }
        fn price(&self, i: usize) -> Value {
            self.searches()[i]["query"]["filters"]["trade_filters"]["filters"]["price"].clone()
        }
        fn stats(&self, i: usize) -> Value {
            self.searches()[i]["query"]["stats"].clone()
        }
    }

    impl Http for Site {
        fn send(&self, r: &Request) -> Result<Response, String> {
            if let Some(res) = self.first.lock().unwrap().pop() {
                return Ok(res);
            }
            let listings = self.listings.as_array().unwrap();
            let body = if let Some(query) = &r.json {
                let mut searches = self.searches.lock().unwrap();
                searches.push(serde_json::from_str(query).unwrap());
                let total = self.totals.get(searches.len() - 1).copied().unwrap_or(0);
                let ids: Vec<_> = listings.iter().take(total as usize).map(|l| &l["id"]).collect();
                json!({ "id": format!("q{}", searches.len()), "total": total, "result": ids })
            } else {
                self.fetched.lock().unwrap().push(r.url.split_once("?query=").unwrap().1.into());
                let mut found: Vec<_> = listings.iter().filter(|l| r.url.contains(l["id"].as_str().unwrap())).cloned().collect();
                for l in &mut found {
                    l["listing"]["account"] = json!({ "name": "Seller#1" });
                }
                json!({ "result": found })
            };
            Ok(Response { status: 200, body: body.to_string().into(), ..Default::default() })
        }
    }

    struct Run {
        site: Arc<Site>,
        clock: Arc<FakeClock>,
        progress: Vec<UpgradeProgress>,
        done: usize,
        results: Result<Vec<UpgradeSlotResult>, SearchError>,
    }

    impl Run {
        fn first(&self) -> &UpgradeSlotResult {
            &self.results.as_ref().unwrap()[0]
        }
    }

    fn run_with(site: Site, req: &UpgradeRequest, cancelled: impl Fn(&FakeClock) -> bool) -> Run {
        let (site, clock) = (Arc::new(site), FakeClock::start());
        let mut trade = TradeClient::with_clock(site.clone(), clock.clone());
        let rates = CurrencyRates {
            exalted_per_divine: 500.0,
            divine_value: [("divine", 1.0), ("exalted", 1.0 / 500.0), ("chaos", 0.02)].map(|(k, v)| (k.to_string(), v)).into(),
            ..Default::default()
        };
        let (progress, done) = (RefCell::new(Vec::new()), Cell::new(0));
        let mut deps = UpgradeDeps {
            engine: &engine,
            trade: &mut trade,
            rates: &rates,
            league: "Forbidden Rites",
            cancelled: &|| cancelled(&clock),
            on_progress: &|p| progress.borrow_mut().push(p),
            on_slot_done: &|_| done.set(done.get() + 1),
        };
        let results = run_upgrade_search(req, &[GearSlot { slot: "Boots".into(), set: None, item: Some(boots()) }], &mut deps);
        Run { site, clock, progress: progress.into_inner(), done: done.get(), results }
    }

    fn run(site: Site) -> Run {
        run_with(site, &req(), |_| false)
    }

    #[test]
    fn finds_the_upgrade_and_links_the_search() {
        let run = run(Site::new(&[25]));
        let r = run.first();
        assert_eq!(run.site.searches().len(), 1);
        assert_eq!((r.total, r.evaluated, r.price_levels, r.current.as_deref()), (25, 3, 1, Some("Old Boots")));
        assert_eq!(r.trade_url.as_deref(), Some("https://www.pathofexile.com/trade2/search/poe2/Forbidden%20Rites/q1"));
        assert!(r.weighted_url.as_ref().unwrap().starts_with("https://www.pathofexile.com/trade2/search/poe2/Forbidden%20Rites?q="));
        let best = &r.candidates[0];
        assert_eq!((best.item.name.as_str(), best.upgrade), ("Candidate 1", true));
        assert!((best.ehp_pct - 6.0).abs() < 1e-6);
        assert!(best.trade_url.as_ref().unwrap().contains(&url_encode(r#""account":{"input":"Seller#1"}"#)));
        assert_eq!(best.price, serde_json::from_value(listings()[1]["listing"]["price"].clone()).unwrap());
        // Boots must keep the current movement speed; the budget is the Exalted equivalent.
        assert_eq!(run.site.stats(0)[1], json!({ "type": "and", "filters": [{ "id": MOVEMENT_SPEED_STAT, "value": { "min": 25 } }] }));
        assert_eq!(run.site.price(0), json!({ "max": 1000 }));
        assert_eq!(
            run.progress.iter().map(|p| p.step).collect::<Vec<_>>(),
            [UpgradeStep::Weights, UpgradeStep::Search, UpgradeStep::Fetch, UpgradeStep::Evaluate]
        );
        assert_eq!(run.done, 1);
    }

    #[test]
    fn searches_higher_price_levels_when_the_cheapest_page_cannot_cover_a_big_market() {
        let run = run(Site::new(&[500, 300, 120]));
        let r = run.first();
        assert_eq!(run.site.searches().len(), 1 + PRICE_LEVELS.len());
        // Budget 2 div = 1000 ex: levels from 10 % and 33 % of it, same stats as the first search.
        assert_eq!(run.site.price(1), json!({ "min": 100, "max": 1000 }));
        assert_eq!(run.site.price(2), json!({ "min": 330, "max": 1000 }));
        assert_eq!(run.site.stats(2), run.site.stats(0));
        assert_eq!((r.price_levels, r.total), (3, 500));
        assert!(r.trade_url.as_ref().unwrap().ends_with("/q1"));
        // The fake returns the same three listings on every level – each is fetched and calculated once.
        assert_eq!(*run.site.fetched.lock().unwrap(), ["q1"]);
        assert_eq!(r.evaluated, 3);
    }

    #[test]
    fn leaves_out_listings_above_the_budget_even_if_the_trade_site_let_them_through() {
        let mut site = Site::new(&[25]);
        // Listing 0 costs 3 div – over the 2 div budget.
        site.listings[0]["listing"]["price"] = json!({ "type": "~b/o", "amount": 3, "currency": "divine" });
        let run = run(site);
        let r = run.first();
        assert_eq!((r.over_budget, r.evaluated), (1, 2));
        assert!(r.candidates.iter().all(|c| c.price_divine.unwrap_or(0.0) <= 2.0));
    }

    #[test]
    fn loosens_the_search_when_the_strict_one_finds_too_little() {
        let run = run(Site::new(&[2, ENOUGH_RESULTS + 5]));
        assert_eq!(run.site.searches().len(), 2);
        // Two stats matter (life, cold resistance): strict asks for both, loose for one.
        assert_eq!(run.first().searched, ["Life", "Cold resistance"]);
        assert_eq!([0, 1].map(|i| run.site.stats(i)[0]["value"]["min"].clone()), [json!(2), json!(1)]);
        assert!(run.first().trade_url.as_ref().unwrap().ends_with("/q2"));
    }

    #[test]
    fn asks_for_at_least_the_worn_value_if_wanted() {
        let run = run_with(Site::new(&[25]), &UpgradeRequest { worn_minimum: true, ..req() }, |_| false);
        assert_eq!(run.first().searched, ["Life ≥ 90", "Cold resistance"]);
        assert_eq!(run.site.stats(0)[0]["filters"][0]["value"], json!({ "min": 90 }));
    }

    #[test]
    fn waits_out_a_short_rate_limit_instead_of_failing() {
        let run = run(Site::limited("2"));
        assert!(!run.first().candidates.is_empty());
        assert!(run.clock.passed() >= 2000);
        assert_eq!(run.progress.iter().filter_map(|p| p.wait_s).collect::<Vec<_>>(), [3, 2, 1]);
    }

    #[test]
    fn stops_on_a_long_rate_limit_block_and_on_cancel() {
        assert_eq!(run(Site::limited("600")).results, Err(SearchError::RateLimit { wait_ms: 600_000, from_server: true }));
        let cancelled = run_with(Site::new(&[25]), &req(), |_| true);
        assert_eq!((cancelled.results, cancelled.done), (Err(SearchError::Cancelled), 0));
        // Cancelled during a wait: stops within the wait.
        let waiting = run_with(Site::limited("60"), &req(), |clock| clock.passed() >= 1500);
        assert_eq!((waiting.results, waiting.clock.passed()), (Err(SearchError::Cancelled), 1500));
    }

    #[test]
    fn reports_other_errors_per_slot() {
        let res = Response { status: 400, body: r#"{"error":{"message":"Query is too complex"}}"#.into(), ..Default::default() };
        let site = Site { first: Mutex::new(vec![res; 2]), ..Site::new(&[]) };
        let run = run_with(site, &UpgradeRequest { slots: vec!["Boots".into(), "Helmet".into()], ..req() }, |_| false);
        let res = run.results.unwrap();
        assert!(res.len() == 2 && res.iter().all(|r| r.error.as_deref() == Some("Trade API: Query is too complex")));
        assert_eq!((res[1].current.as_deref(), run.done), (None, 2));
    }
}
