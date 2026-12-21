//! Prices from poe.ninja: exchange items (currency, runes, omens, ...) and uniques of one league, and the
//! rates of each trade pair, which show a wrong price when few items are traded.
//! poe.ninja calculates about once an hour, so callers keep the index that long.
use base::{
    http::{Http, Request},
    util::url_encode,
};
use serde_json::Value;
use std::{
    sync::atomic::{AtomicUsize, Ordering::Relaxed},
    thread,
};

const BASE: &str = "https://poe.ninja/poe2/api/economy";
pub const CACHE_MS: i64 = 60 * 60 * 1000;

const EXCHANGE_TYPES: [&str; 14] = [
    "Currency", "Fragments", "Abyss", "UncutGems", "LineageSupportGems", "Essences", "SoulCores", "Idols", "Runes", "Ritual", "Expedition", "Delirium",
    "Breach", "Verisium",
];
const UNIQUE_TYPES: [&str; 9] = [
    "UniqueWeapons", "UniqueArmours", "UniqueAccessories", "UniqueFlasks", "UniqueCharms", "UniqueJewels", "UniqueSanctumRelics", "UniqueTablets",
    "PrecursorTablets",
];

/// Requests at the same time: fast enough, and little load for poe.ninja.
const CONCURRENCY: usize = 4;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PriceMatch {
    pub name: String,
    /// Only uniques.
    pub base_type: Option<String>,
    /// Price of one piece.
    pub divine: f64,
    pub exalted: f64,
    pub listing_count: Option<f64>,
    /// Change of the last 7 days in %.
    pub change_7d: Option<f64>,
    /// Exchange items: category and id on poe.ninja, for the trade pairs.
    pub ninja_ref: Option<(String, String)>,
    /// Exchange items: traded volume in Divine Orbs.
    pub volume_divine: Option<f64>,
    /// Why the price is not certain.
    pub warning: Option<String>,
}

#[derive(Debug, Default)]
pub struct PriceIndex {
    pub league: String,
    pub exalted_per_divine: f64,
    pub exchange: Vec<PriceMatch>,
    pub uniques: Vec<PriceMatch>,
}

impl PriceIndex {
    /// The exchange item with this name, or the first one whose name contains the text.
    pub fn exchange_item(&self, name: &str) -> Option<&PriceMatch> {
        find(&self.exchange, name)
    }

    /// All variants of the unique (different bases), most listings first.
    pub fn unique(&self, name: &str) -> Vec<&PriceMatch> {
        let Some(first) = find(&self.uniques, name) else { return Vec::new() };
        let mut all: Vec<_> = self.uniques.iter().filter(|u| u.name == first.name).collect();
        all.sort_by(|a, b| b.listing_count.unwrap_or(0.0).total_cmp(&a.listing_count.unwrap_or(0.0)));
        all
    }
}

fn find<'a>(list: &'a [PriceMatch], name: &str) -> Option<&'a PriceMatch> {
    let q = name.trim().to_lowercase();
    list.iter().find(|m| m.name.to_lowercase() == q).or_else(|| list.iter().find(|m| m.name.to_lowercase().contains(&q)))
}

fn get(http: &dyn Http, url: &str) -> Result<Value, String> {
    let res = http.send(&Request::get(url).header("Accept", "application/json")).map_err(|e| format!("poe.ninja could not be reached: {e}"))?;
    if !res.ok() {
        return Err(format!("poe.ninja responded with HTTP {} for {url}", res.status));
    }
    res.json()
}

/// Loads all addresses, a few at the same time; the answers have the order of the addresses.
fn get_all(http: &dyn Http, urls: &[String]) -> Result<Vec<Value>, String> {
    let next = AtomicUsize::new(0);
    let worker = || {
        let mut done = Vec::new();
        while let Some((i, url)) = Some(next.fetch_add(1, Relaxed)).and_then(|i| Some((i, urls.get(i)?))) {
            let answer = get(http, url);
            if answer.is_err() {
                next.store(urls.len(), Relaxed); // one failed: the others need not start
            }
            done.push((i, answer));
        }
        done
    };
    let mut all: Vec<_> = thread::scope(|s| {
        let workers: Vec<_> = (0..CONCURRENCY.min(urls.len())).map(|_| s.spawn(worker)).collect();
        workers.into_iter().flat_map(|w| w.join().unwrap_or_default()).collect()
    });
    all.sort_by_key(|(i, _)| *i);
    all.into_iter().map(|(_, answer)| answer).collect()
}

fn list(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}

/// Loads all prices of a league (23 requests).
pub fn price_index(http: &dyn Http, league: &str) -> Result<PriceIndex, String> {
    let q = |t: &str| format!("league={}&type={t}", url_encode(league));
    let exchange = EXCHANGE_TYPES.iter().map(|t| format!("{BASE}/exchange/current/overview?{}", q(t)));
    let uniques = UNIQUE_TYPES.iter().map(|t| format!("{BASE}/stash/current/item/overview?{}", q(t)));
    let answers = get_all(http, &exchange.chain(uniques).collect::<Vec<_>>())?;
    let (exchange, uniques) = answers.split_at(EXCHANGE_TYPES.len());
    let rate = |data: &Value| data["core"]["rates"]["exalted"].as_f64().filter(|r| *r > 0.0);
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();

    // "Currency" is the first type: its rate is used where an answer has none.
    let exalted_per_divine = rate(&exchange[0]).unwrap_or(0.0);
    let mut index = PriceIndex { league: league.into(), exalted_per_divine, ..Default::default() };
    for (kind, data) in EXCHANGE_TYPES.iter().zip(exchange) {
        for line in list(&data["lines"]) {
            let (Some(divine), Some(item)) = (line["primaryValue"].as_f64(), list(&data["items"]).find(|i| i["id"] == line["id"])) else { continue };
            index.exchange.push(PriceMatch {
                name: text(&item["name"]),
                divine,
                exalted: divine * rate(data).unwrap_or(exalted_per_divine),
                change_7d: line["sparkline"]["totalChange"].as_f64(),
                ninja_ref: Some((kind.to_string(), text(&line["id"]))),
                volume_divine: line["volumePrimaryValue"].as_f64(),
                ..Default::default()
            });
        }
    }
    for data in uniques {
        for line in list(&data["lines"]) {
            let Some(divine) = line["primaryValue"].as_f64() else { continue };
            index.uniques.push(PriceMatch {
                name: text(&line["name"]),
                base_type: Some(text(&line["baseType"])),
                divine,
                exalted: divine * rate(data).unwrap_or(exalted_per_divine),
                listing_count: line["listingCount"].as_f64(),
                change_7d: line["sparkLine"]["totalChange"].as_f64(),
                ..Default::default()
            });
        }
    }
    Ok(index)
}

// ---------- Trade pairs ----------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PairQuote {
    /// Currency of the pair, e.g. "exalted".
    pub currency: String,
    /// Price of one piece in this currency, and in Divine Orbs.
    pub rate: f64,
    pub divine: f64,
    /// Traded volume of this pair in Divine Orbs.
    pub volume_divine: Option<f64>,
}

/// Rates of an exchange item for each pair. poe.ninja's price is the pair with the most volume; with few
/// trades it can be far from the real price.
pub fn fetch_pairs(http: &dyn Http, league: &str, (kind, id): &(String, String)) -> Result<Vec<PairQuote>, String> {
    let data = get(http, &format!("{BASE}/exchange/current/details?league={}&type={}&id={}", url_encode(league), url_encode(kind), url_encode(id)))?;
    let quote = |p: &Value| {
        let currency = p["id"].as_str()?;
        let rate = p["rate"].as_f64().filter(|r| *r > 0.0)?;
        let per_divine = if currency == "divine" { 1.0 } else { data["core"]["rates"][currency].as_f64().filter(|r| *r > 0.0)? };
        Some(PairQuote { currency: currency.into(), rate, divine: rate / per_divine, volume_divine: p["volumePrimaryValue"].as_f64() })
    };
    Ok(list(&data["pairs"]).filter_map(quote).collect())
}

/// Pairs disagree if the highest price is more than this many times the lowest.
const PAIR_SPREAD: f64 = 3.0;
/// Pairs with a smaller share of the strongest pair's volume do not count: a few trades or single orders
/// (e.g. Omen of Whittling: 14.9 Divine at a volume of 9220, but "1751 Exalted" at a volume of 0.5).
const PAIR_MIN_SHARE: f64 = 0.1;
/// Fewer traded pieces in all pairs together: the price is not certain.
const PAIR_MIN_UNITS: f64 = 3.0;

/// "10.5 Chaos", with three significant digits.
fn amount_text(q: &PairQuote) -> String {
    let rate: f64 = format!("{:.2e}", q.rate).parse().unwrap_or(q.rate);
    let currency = match q.currency.as_str() {
        "divine" => "Divine",
        "exalted" => "Exalted",
        "chaos" => "Chaos",
        other => other,
    };
    format!("{rate} {currency}")
}

/// Checks a price against all trade pairs, by volume: if the pairs that count disagree, the lowest price is
/// used; if the item is hardly traded, the price stays. Both get a warning.
pub fn check_pairs(m: &PriceMatch, quotes: &[PairQuote], exalted_per_divine: f64) -> PriceMatch {
    let volumes: Vec<f64> = quotes.iter().filter_map(|q| q.volume_divine).collect();
    let max = volumes.iter().copied().fold(0.0, f64::max);
    let all_known = volumes.len() == quotes.len() && max > 0.0;
    let mut relevant: Vec<_> = quotes.iter().filter(|q| !all_known || q.volume_divine.unwrap_or(0.0) >= PAIR_MIN_SHARE * max).collect();
    relevant.sort_by(|a, b| a.divine.total_cmp(&b.divine));
    if let [low, .., high] = relevant[..] {
        if high.divine / low.divine > PAIR_SPREAD {
            return PriceMatch {
                divine: low.divine,
                exalted: low.divine * exalted_per_divine,
                warning: Some(format!(
                    "poe.ninja's trades disagree: {} vs {} – few trades, check the in-game exchange. Showing the lower price.",
                    amount_text(low),
                    amount_text(high)
                )),
                ..m.clone()
            };
        }
    }
    let units = volumes.iter().sum::<f64>() / m.divine;
    let mut checked = m.clone();
    if !volumes.is_empty() && m.divine > 0.0 && units < PAIR_MIN_UNITS {
        let how = if units < 1.0 { "Hardly traded".into() } else { format!("Only ≈ {} traded", format!("{units:.1}").trim_end_matches(".0")) };
        checked.warning = Some(format!("{how} on poe.ninja – the price may be off, check the in-game exchange."));
    }
    checked
}

#[cfg(test)]
mod tests {
    use super::*;
    use base::http::Response;
    use serde_json::json;
    use std::sync::Mutex;

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 0.005
    }

    fn rune() -> PriceMatch {
        let ninja_ref = Some(("Runes".to_string(), "rune-of-acrobatics".to_string()));
        PriceMatch { name: "Rune of Acrobatics".into(), divine: 1.05, exalted: 548.0, change_7d: Some(12.0), ninja_ref, ..Default::default() }
    }

    fn quote(currency: &str, rate: f64, divine: f64, volume: impl Into<Option<f64>>) -> PairQuote {
        PairQuote { currency: currency.into(), rate, divine, volume_divine: volume.into() }
    }

    fn answer(v: Value) -> Result<Response, String> {
        Ok(Response { status: 200, body: v.to_string().into(), ..Default::default() })
    }

    #[test]
    fn reads_every_pair_and_converts_it_to_divine() {
        let http = |r: &Request| {
            assert!(r.url.contains("/exchange/current/details?league=Forbidden%20Rites&type=Runes&id=rune-of-acrobatics"));
            answer(json!({
                "core": {"rates": {"exalted": 520, "chaos": 10}},
                "pairs": [
                    {"id": "chaos", "rate": 10.5, "volumePrimaryValue": 0.63},
                    {"id": "exalted", "rate": 10},
                    {"id": "divine", "rate": 0.02},
                    {"id": "mirror", "rate": 1},
                    {"id": "exalted", "rate": 0},
                ],
            }))
        };
        let quotes = fetch_pairs(&http, "Forbidden Rites", &rune().ninja_ref.unwrap()).unwrap();
        assert_eq!(quotes, [quote("chaos", 10.5, 1.05, 0.63), quote("exalted", 10.0, 10.0 / 520.0, None), quote("divine", 0.02, 0.02, None)]);
    }

    #[test]
    fn shows_the_lower_price_with_a_warning_when_well_traded_pairs_disagree() {
        let checked = check_pairs(&rune(), &[quote("chaos", 10.5, 1.05, 40.0), quote("exalted", 10.0, 10.0 / 520.0, 30.0)], 520.0);
        assert!(near(checked.divine, 10.0 / 520.0) && near(checked.exalted, 10.0));
        assert!(checked.warning.unwrap().contains("10 Exalted vs 10.5 Chaos"));
    }

    #[test]
    fn ignores_pairs_with_hardly_any_volume() {
        // Real data: 14.87 Divine at a volume of 9220, "1751 Exalted" at 0.54.
        let whittling = PriceMatch { name: "Omen of Whittling".into(), divine: 15.04, exalted: 15.04 * 538.1, volume_divine: Some(10737.0), ..Default::default() };
        let quotes = [quote("divine", 14.87, 14.87, 9220.0), quote("exalted", 1751.0, 1751.0 / 538.1, 0.5423), quote("chaos", 161.3, 161.3 / 11.44, 926.1)];
        assert_eq!(check_pairs(&whittling, &quotes, 538.1), whittling);
    }

    #[test]
    fn keeps_the_price_but_warns_when_the_item_is_hardly_traded_at_all() {
        let acrobatics = PriceMatch { divine: 1.0, exalted: 538.1, ..rune() };
        let quotes = [quote("divine", 1.0, 1.0, 0.5), quote("exalted", 1.0, 1.0 / 538.1, 0.0003097), quote("chaos", 14.33, 14.33 / 11.44, 0.6266)];
        let checked = check_pairs(&acrobatics, &quotes, 538.1);
        assert_eq!((checked.divine, checked.exalted), (1.0, 538.1));
        assert_eq!(checked.warning.unwrap(), "Only ≈ 1.1 traded on poe.ninja – the price may be off, check the in-game exchange.");
        assert!(check_pairs(&acrobatics, &quotes[..1], 538.1).warning.unwrap().starts_with("Hardly traded on"));
    }

    #[test]
    fn keeps_the_price_when_the_pairs_roughly_agree_or_only_one_exists() {
        let close = [quote("exalted", 540.0, 540.0 / 520.0, 50.0), quote("divine", 1.05, 1.05, 80.0)];
        assert_eq!(check_pairs(&rune(), &close, 520.0), rune());
        assert_eq!(check_pairs(&rune(), &close[..1], 520.0), rune());
    }

    #[test]
    fn without_volumes_all_pairs_count() {
        let quotes = [quote("chaos", 10.5, 1.05, None), quote("exalted", 10.0, 10.0 / 520.0, None)];
        assert!(near(check_pairs(&rune(), &quotes, 520.0).exalted, 10.0));
    }

    #[test]
    fn loads_all_categories_and_finds_items_by_name() {
        let http = |r: &Request| {
            let line = |id: &str, value: f64| json!({"id": id, "primaryValue": value, "sparkline": {"totalChange": 3.21}});
            answer(match r.url.rsplit('=').next().unwrap() {
                "Currency" => json!({
                    "core": {"rates": {"exalted": 500}},
                    "lines": [line("divine", 1.0), line("exalted", 0.002), line("unknown", 9.0)],
                    "items": [{"id": "exalted", "name": "Exalted Orb"}, {"id": "divine", "name": "Divine Orb"}],
                }),
                "Ritual" => json!({"lines": [line("w", 15.0)], "items": [{"id": "w", "name": "Omen of Whittling"}]}),
                "UniqueArmours" => json!({"core": {"rates": {"exalted": 400}}, "lines": [
                    {"name": "Twin", "baseType": "A", "primaryValue": 1, "listingCount": 2},
                    {"name": "Twin", "baseType": "B", "primaryValue": 2, "listingCount": 7},
                ]}),
                _ => json!({"lines": [], "items": []}),
            })
        };
        let index = price_index(&http, "Forbidden Rites").unwrap();
        assert_eq!((index.exalted_per_divine, index.exchange.len()), (500.0, 3));
        let omen = index.exchange_item(" whittling ").unwrap();
        assert_eq!((omen.exalted, omen.change_7d, omen.ninja_ref.clone().unwrap().0.as_str()), (7500.0, Some(3.21), "Ritual"));
        let bases: Vec<_> = index.unique("TWIN").iter().map(|u| (u.base_type.as_deref().unwrap(), u.exalted)).collect();
        assert_eq!(bases, [("B", 800.0), ("A", 400.0)]);
        assert!(index.exchange_item("nothing").is_none() && index.unique("nothing").is_empty());
    }

    #[test]
    fn keeps_the_order_and_never_asks_more_than_the_limit_at_once() {
        let running = Mutex::new((0usize, 0usize));
        let http = |r: &Request| {
            {
                let mut n = running.lock().unwrap();
                n.0 += 1;
                n.1 = n.1.max(n.0);
            }
            thread::yield_now();
            running.lock().unwrap().0 -= 1;
            answer(json!(r.url))
        };
        let urls: Vec<_> = (0..23).map(|i| format!("u{i}")).collect();
        assert_eq!(get_all(&http, &urls).unwrap(), urls);
        assert!((1..=CONCURRENCY).contains(&running.lock().unwrap().1));
        let failing = |_: &Request| Ok(Response { status: 503, ..Default::default() });
        assert!(get_all(&failing, &urls).unwrap_err().contains("HTTP 503"));
    }
}
