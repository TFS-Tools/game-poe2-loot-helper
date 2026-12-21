//! Client for the trade search of pathofexile.com (/api/trade2), and its rate limits.
//!
//! These endpoints are not part of GGG's documented API. All known price check tools use them; this app
//! strictly keeps to the reported rate limits, only asks when the user starts a search, and sends no login
//! cookies.
use base::{
    http::{Http, Request},
    types::Price,
    util::{now_ms, url_encode},
};
use serde::Deserialize;
use serde_json::Value;
use std::{fmt, sync::Arc, time::Duration};

const BASE: &str = "https://www.pathofexile.com/api/trade2";
/// Only waits up to this long are silent; longer ones are reported to the caller.
const MAX_SILENT_WAIT_MS: u64 = 4000;

/// Time and sleeping, replaced in tests.
pub trait Clock: Send + Sync {
    fn now_ms(&self) -> i64;
    fn sleep(&self, ms: u64);
}

struct SystemClock;

impl Clock for SystemClock {
    fn now_ms(&self) -> i64 {
        now_ms()
    }
    fn sleep(&self, ms: u64) {
        std::thread::sleep(Duration::from_millis(ms));
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum SearchError {
    Cancelled,
    /// from_server: the trade site answered 429 (a real restriction); otherwise our own limiter held the
    /// request back before sending it.
    RateLimit { wait_ms: u64, from_server: bool },
    Other(String),
}

impl fmt::Display for SearchError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            SearchError::Cancelled => f.write_str("Search cancelled."),
            SearchError::RateLimit { wait_ms, .. } => write!(f, "Trade API: rate limit reached – please wait {} s.", wait_ms.div_ceil(1000)),
            SearchError::Other(text) => f.write_str(text),
        }
    }
}

impl From<String> for SearchError {
    fn from(text: String) -> Self {
        SearchError::Other(text)
    }
}

// ---------- Rate limits ----------
//
// Each answer of GGG has the rules (X-Rate-Limit-Ip: "max:period:restriction,…") and the current state
// (X-Rate-Limit-Ip-State: "hits:period:active restriction,…"). Who goes over the limit is blocked for
// "restriction" seconds – up to 30 minutes for searches. So the app counts for itself first and leaves one
// request of room (the trade site in a browser counts for the same IP address).

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rule {
    pub max: usize,
    /// Seconds.
    pub period: i64,
}

/// "a:b:c,a:b:c" → numbers (0 for what cannot be read).
fn parse_header(header: Option<&str>) -> Vec<[i64; 3]> {
    let parse = |part: &str| {
        let mut n = part.split(':').map(|x| x.trim().parse::<u32>().unwrap_or(0));
        std::array::from_fn(|_| n.next().unwrap_or(0).into())
    };
    header.unwrap_or_default().split(',').map(parse).collect()
}

fn parse_rules(header: Option<&str>) -> Vec<Rule> {
    parse_header(header).into_iter().filter(|r| r[0] > 0 && r[1] > 0).map(|r| Rule { max: r[0] as usize, period: r[1] }).collect()
}

/// All times are in milliseconds and come from the caller.
pub struct RateLimiter {
    rules: Vec<Rule>,
    /// Times of the last requests, oldest first.
    history: Vec<i64>,
    blocked_until: i64,
}

impl RateLimiter {
    pub fn new(rules: Vec<Rule>) -> Self {
        RateLimiter { rules, history: Vec::new(), blocked_until: 0 }
    }

    /// Milliseconds until the next request is allowed.
    pub fn wait_time(&self, now: i64) -> u64 {
        let mut wait = (self.blocked_until - now).max(0);
        for rule in &self.rules {
            let window = rule.period * 1000;
            let hits: Vec<_> = self.history.iter().filter(|t| **t > now - window).collect();
            // One request of room, unless the limit is tiny.
            let max = if rule.max > 3 { rule.max - 1 } else { rule.max };
            if hits.len() >= max {
                // The oldest request that is "too many" must leave the window first.
                wait = wait.max(hits[hits.len() - max] + window - now + 50);
            }
        }
        wait as u64
    }

    pub fn record(&mut self, now: i64) {
        self.history.push(now);
        let longest = self.rules.iter().map(|r| r.period).max().unwrap_or(0) * 1000;
        self.history.retain(|t| *t > now - longest);
    }

    /// Takes over rules and state from the headers of an answer.
    pub fn update(&mut self, rules: Option<&str>, state: Option<&str>, now: i64) {
        let rules = parse_rules(rules);
        if !rules.is_empty() {
            self.rules = rules;
        }
        for [hits, period, restricted] in parse_header(state) {
            if restricted > 0 {
                self.block_for(restricted, now);
            }
            if !self.rules.iter().any(|r| r.period == period) {
                continue;
            }
            // The server counts more than we do (e.g. the trade site is open) → add the missing hits. They go
            // shortly after the start of the window, so that they do not fill shorter windows (10 s) by mistake.
            let start = now - period * 1000;
            let ours = self.history.iter().filter(|t| **t > start).count() as i64;
            self.history.extend((ours..hits).map(|_| start + 1000));
        }
        self.history.sort_unstable();
    }

    pub fn block_for(&mut self, seconds: i64, now: i64) {
        self.blocked_until = self.blocked_until.max(now + seconds * 1000);
    }
}

// ---------- Client ----------

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct SearchResponse {
    pub id: String,
    #[serde(default)]
    pub total: u64,
    #[serde(default)]
    pub result: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct FetchedListing {
    pub id: String,
    pub listing: Listing,
    /// The whole item of the listing (mods, properties, …) – see tradeitem.rs.
    #[serde(default)]
    pub item: Value,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Listing {
    pub indexed: Option<String>,
    pub price: Option<Price>,
    pub account: Option<Account>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Account {
    pub name: Option<String>,
}

pub struct TradeClient {
    http: Arc<dyn Http>,
    clock: Arc<dyn Clock>,
    search_limiter: RateLimiter,
    fetch_limiter: RateLimiter,
}

impl TradeClient {
    pub fn new(http: Arc<dyn Http>) -> Self {
        Self::with_clock(http, Arc::new(SystemClock))
    }

    pub fn with_clock(http: Arc<dyn Http>, clock: Arc<dyn Clock>) -> Self {
        // First values = observed limits; every answer updates them.
        let limiter = |rules: &[(usize, i64)]| RateLimiter::new(rules.iter().map(|&(max, period)| Rule { max, period }).collect());
        TradeClient { http, clock, search_limiter: limiter(&[(5, 10), (15, 60), (30, 300)]), fetch_limiter: limiter(&[(12, 4), (16, 12)]) }
    }

    /// Sleeps in short steps, so that a cancelled search stops at once.
    pub fn wait(&self, mut ms: u64, cancelled: &dyn Fn() -> bool) -> Result<(), SearchError> {
        while ms > 0 {
            if cancelled() {
                return Err(SearchError::Cancelled);
            }
            let step = ms.min(250);
            self.clock.sleep(step);
            ms -= step;
        }
        Ok(())
    }

    fn request(&mut self, limiter: fn(&mut Self) -> &mut RateLimiter, req: Request, cancelled: &dyn Fn() -> bool) -> Result<Value, SearchError> {
        let now = self.clock.now_ms();
        let wait_ms = limiter(self).wait_time(now);
        if wait_ms > MAX_SILENT_WAIT_MS {
            return Err(SearchError::RateLimit { wait_ms, from_server: false });
        }
        self.wait(wait_ms, cancelled)?;

        let now = self.clock.now_ms();
        limiter(self).record(now);
        let res = self.http.send(&req.header("Accept", "application/json")).map_err(|e| format!("Trade API: {e}"))?;
        let now = self.clock.now_ms();
        limiter(self).update(res.header("x-rate-limit-ip"), res.header("x-rate-limit-ip-state"), now);

        if res.status == 429 {
            let retry = res.header("retry-after").and_then(|r| r.trim().parse::<u32>().ok()).unwrap_or(60);
            limiter(self).block_for(retry.into(), now);
            return Err(SearchError::RateLimit { wait_ms: u64::from(retry) * 1000, from_server: true });
        }
        if !res.ok() {
            let body = res.json().unwrap_or_default();
            let message = body["error"]["message"].as_str().filter(|m| !m.is_empty());
            return Err(format!("Trade API: {}", message.map_or_else(|| format!("HTTP {}", res.status), String::from)).into());
        }
        res.json().map_err(|e| format!("Trade API: {e}").into())
    }

    pub fn search(&mut self, league: &str, query: &Value, cancelled: &dyn Fn() -> bool) -> Result<SearchResponse, SearchError> {
        let req = Request::post(format!("{BASE}/search/poe2/{}", url_encode(league)), query.to_string());
        let found = self.request(|c| &mut c.search_limiter, req, cancelled)?;
        serde_json::from_value(found).map_err(|e| format!("Trade API: unreadable answer: {e}").into())
    }

    /// Fetches at most 10 listings (the limit of the API per request).
    pub fn fetch_listings(&mut self, query_id: &str, ids: &[String], cancelled: &dyn Fn() -> bool) -> Result<Vec<FetchedListing>, SearchError> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let req = Request::get(format!("{BASE}/fetch/{}?query={}", ids[..ids.len().min(10)].join(","), url_encode(query_id)));
        let found = self.request(|c| &mut c.fetch_limiter, req, cancelled)?;
        // Listings that are gone are null.
        Ok(found["result"].as_array().into_iter().flatten().filter_map(|l| FetchedListing::deserialize(l).ok()).collect())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use base::http::Response;
    use std::sync::{
        atomic::{AtomicI64, Ordering::Relaxed},
        Mutex,
    };

    const NOW: i64 = 1_000_000;

    /// Sleeping only moves the time forward.
    pub struct FakeClock(AtomicI64);

    impl FakeClock {
        pub fn start() -> Arc<Self> {
            Arc::new(FakeClock(AtomicI64::new(NOW)))
        }
        /// Milliseconds since the start.
        pub fn passed(&self) -> i64 {
            self.now_ms() - NOW
        }
    }

    impl Clock for FakeClock {
        fn now_ms(&self) -> i64 {
            self.0.load(Relaxed)
        }
        fn sleep(&self, ms: u64) {
            assert!(ms <= 250, "cancelling must be possible every 250 ms");
            self.0.fetch_add(ms as i64, Relaxed);
        }
    }

    fn five_in_ten() -> RateLimiter {
        RateLimiter::new(vec![Rule { max: 5, period: 10 }])
    }

    #[test]
    fn reads_the_header_format_of_ggg() {
        assert_eq!(parse_rules(Some("5:10:60,15:60:300")), [Rule { max: 5, period: 10 }, Rule { max: 15, period: 60 }]);
        assert_eq!(parse_rules(None), []);
        assert_eq!(parse_rules(Some("nonsense")), []);
    }

    #[test]
    fn leaves_one_request_of_room_and_waits_until_the_window_is_free() {
        let mut rl = five_in_ten();
        let mut now = NOW;
        for _ in 0..4 {
            assert_eq!(rl.wait_time(now), 0);
            rl.record(now);
            now += 1000;
        }
        // 4 of 5 used → the fifth is held back until the first one leaves the 10 s window.
        assert_eq!(rl.wait_time(now), 6000 + 50);
        assert_eq!(rl.wait_time(now + 6100), 0);
    }

    #[test]
    fn takes_over_active_restrictions_from_the_state_header() {
        let mut rl = five_in_ten();
        rl.update(Some("5:10:60"), Some("6:10:60"), NOW);
        assert_eq!(rl.wait_time(NOW), 60_000);
    }

    #[test]
    fn adds_hits_that_only_the_server_knows() {
        let mut rl = five_in_ten();
        rl.update(Some("5:10:60"), Some("4:10:0"), NOW);
        assert!(rl.wait_time(NOW) > 0);
    }

    #[test]
    fn added_hits_of_a_long_window_do_not_block_a_short_one() {
        let mut rl = RateLimiter::new(vec![]);
        // 1 search in the last 10 s, but 6 in the last 5 minutes (a real answer of GGG).
        rl.update(Some("5:10:60,15:60:300,30:300:1800"), Some("1:10:0,4:60:0,6:300:0"), NOW);
        assert_eq!(rl.wait_time(NOW), 0);
    }

    #[test]
    fn block_for_sets_a_restriction() {
        let mut rl = RateLimiter::new(vec![]);
        rl.block_for(30, NOW);
        assert_eq!(rl.wait_time(NOW), 30_000);
    }

    fn client(status: u16, headers: &[(&str, &str)], body: &'static str) -> (TradeClient, Arc<FakeClock>) {
        let headers: Vec<_> = headers.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        let http = move |_: &Request| Ok(Response { status, headers: headers.clone(), body: body.into(), ..Default::default() });
        let clock = FakeClock::start();
        (TradeClient::with_clock(Arc::new(http), clock.clone()), clock)
    }

    #[test]
    fn sends_the_query_and_reads_listings() {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let log = sent.clone();
        let http = move |r: &Request| {
            log.lock().unwrap().push((r.url.clone(), r.json.clone()));
            let body = if r.json.is_some() {
                r#"{"id":"q","total":2,"result":["a","b"]}"#
            } else {
                r#"{"result":[null,{"id":"b","listing":{"price":null},"item":{}}]}"#
            };
            Ok(Response { status: 200, body: body.into(), ..Default::default() })
        };
        let mut c = TradeClient::with_clock(Arc::new(http), FakeClock::start());
        let found = c.search("Forbidden Rites", &serde_json::json!({ "a": 1 }), &|| false).unwrap();
        assert_eq!(found, SearchResponse { id: "q".into(), total: 2, result: vec!["a".into(), "b".into()] });
        let listings = c.fetch_listings("q", &found.result, &|| false).unwrap();
        assert_eq!(listings.iter().map(|l| l.id.as_str()).collect::<Vec<_>>(), ["b"]);
        assert_eq!(
            *sent.lock().unwrap(),
            [(format!("{BASE}/search/poe2/Forbidden%20Rites"), Some(r#"{"a":1}"#.to_string())), (format!("{BASE}/fetch/a,b?query=q"), None)]
        );
    }

    #[test]
    fn waits_silently_for_a_short_time_and_reports_longer_waits() {
        let (mut c, clock) = client(200, &[], r#"{"id":"q"}"#);
        let mut search = || c.search("X", &Value::Null, &|| false);
        for _ in 0..4 {
            search().unwrap();
        }
        assert_eq!(search(), Err(SearchError::RateLimit { wait_ms: 10_050, from_server: false }));
        clock.0.fetch_add(8000, Relaxed);
        search().unwrap();
        assert_eq!(clock.passed(), 10_050);
    }

    #[test]
    fn stops_a_silent_wait_when_the_search_is_cancelled() {
        let (mut c, clock) = client(200, &[], r#"{"id":"q"}"#);
        c.search_limiter.block_for(3, NOW);
        assert_eq!(c.search("X", &Value::Null, &|| clock.passed() >= 500), Err(SearchError::Cancelled));
        assert_eq!(clock.passed(), 500);
    }

    #[test]
    fn reports_restrictions_and_errors_of_the_trade_site() {
        let err = |status, headers: &[(&str, &str)], body| client(status, headers, body).0.search("X", &Value::Null, &|| false).unwrap_err();
        let limit = err(429, &[("retry-after", "120")], "");
        assert_eq!(limit, SearchError::RateLimit { wait_ms: 120_000, from_server: true });
        assert_eq!(limit.to_string(), "Trade API: rate limit reached – please wait 120 s.");
        assert_eq!(err(400, &[], r#"{"error":{"message":"Query is too complex"}}"#).to_string(), "Trade API: Query is too complex");
        assert_eq!(err(502, &[], "<html>").to_string(), "Trade API: HTTP 502");
    }
}
