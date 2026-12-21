//! Currency exchange rates from poe.ninja (PoE2 economy API, "exchange/current/overview?type=Currency").
//! Used to turn a budget in Divine into the Exalted equivalent the trade site filters on, and listing
//! prices into a common unit. poe.ninja updates PoE2 data about hourly – callers should cache.
use base::{
    http::{Http, Request},
    util::{now_ms, url_encode},
};
use serde_json::Value;
use std::collections::HashMap;

const BASE: &str = "https://poe.ninja/poe2/api/economy";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CurrencyRates {
    pub league: String,
    /// Exalted Orbs per Divine Orb.
    pub exalted_per_divine: f64,
    /// Trade currency id (e.g. "exalted", "chaos") → value in Divine Orbs.
    pub divine_value: HashMap<String, f64>,
    /// Milliseconds since 1970.
    pub fetched_at: i64,
}

fn get(http: &dyn Http, url: String) -> Result<Value, String> {
    let res = http.send(&Request::get(url).header("Accept", "application/json")).map_err(|e| format!("poe.ninja could not be reached: {e}"))?;
    if !res.ok() {
        return Err(format!("poe.ninja responded with HTTP {}", res.status));
    }
    res.json()
}

pub fn fetch_currency_rates(league: &str, http: &dyn Http) -> Result<CurrencyRates, String> {
    let data = get(http, format!("{BASE}/exchange/current/overview?league={}&type=Currency", url_encode(league)))?;
    let rate = data["core"]["rates"]["exalted"].as_f64().filter(|r| *r > 0.0);
    let exalted_per_divine = rate.ok_or("poe.ninja returned no Divine → Exalted rate")?;
    let mut divine_value = HashMap::from([("divine".to_string(), 1.0), ("exalted".to_string(), 1.0 / exalted_per_divine)]);
    for line in data["lines"].as_array().into_iter().flatten() {
        if let (Some(id), Some(value)) = (line["id"].as_str(), line["primaryValue"].as_f64().filter(|v| *v > 0.0)) {
            divine_value.insert(id.into(), value);
        }
    }
    Ok(CurrencyRates { league: league.into(), exalted_per_divine, divine_value, fetched_at: now_ms() })
}

/// Price of a listing in Divine Orbs, or none if the currency is unknown.
pub fn to_divine(rates: &CurrencyRates, amount: f64, currency: &str) -> Option<f64> {
    rates.divine_value.get(currency).map(|v| amount * v)
}

/// A budget in "divine" or "exalted" as the Exalted equivalent (what the trade price filter compares against).
pub fn budget_in_exalted(rates: &CurrencyRates, amount: f64, currency: &str) -> f64 {
    if currency == "exalted" {
        amount
    } else {
        (amount * rates.exalted_per_divine).floor()
    }
}

/// Current PoE2 leagues as poe.ninja lists them (challenge league first) – the names the trade site uses.
pub fn fetch_leagues(http: &dyn Http) -> Result<Vec<String>, String> {
    let data = get(http, format!("{BASE}/leagues"))?;
    let ids: Vec<_> =
        data.as_array().into_iter().flatten().filter_map(|l| l["id"].as_str()).filter(|id| !id.is_empty()).map(String::from).collect();
    if ids.is_empty() {
        return Err("poe.ninja returned no leagues".into());
    }
    Ok(ids)
}

#[cfg(test)]
mod tests {
    use super::*;
    use base::http::Response;

    fn server(body: &'static str) -> impl Http {
        move |_: &Request| Ok(Response { status: 200, body: body.into(), ..Default::default() })
    }

    fn rates() -> CurrencyRates {
        let http = |r: &Request| {
            assert!(r.url.contains("league=Forbidden%20Rites") && r.url.contains("type=Currency"));
            server(
                r#"{"core":{"rates":{"exalted":600,"chaos":10}},"lines":[{"id":"divine","primaryValue":1},{"id":"chaos","primaryValue":0.1},{"id":"exalted","primaryValue":0.0016666666666666668}]}"#,
            )
            .send(r)
        };
        fetch_currency_rates("Forbidden Rites", &http).unwrap()
    }

    #[test]
    fn reads_the_divine_to_exalted_rate_and_currency_values() {
        let r = rates();
        assert_eq!(r.exalted_per_divine, 600.0);
        assert!((to_divine(&r, 3.0, "chaos").unwrap() - 0.3).abs() < 1e-9);
        assert!((to_divine(&r, 300.0, "exalted").unwrap() - 0.5).abs() < 1e-9);
        assert_eq!(to_divine(&r, 1.0, "mirror"), None);
    }

    #[test]
    fn turns_a_budget_into_the_exalted_equivalent() {
        let r = rates();
        let budgets = [(2.0, "divine"), (1.5, "divine"), (250.0, "exalted")].map(|(n, c)| budget_in_exalted(&r, n, c));
        assert_eq!(budgets, [1200.0, 900.0, 250.0]);
    }

    #[test]
    fn fails_clearly_without_a_rate() {
        assert!(fetch_currency_rates("X", &server("{}")).unwrap_err().contains("no Divine"));
    }

    #[test]
    fn lists_the_league_names_challenge_league_first() {
        let leagues = fetch_leagues(&server(r#"[{"id":"Forbidden Rites","name":"Forbidden Rites"},{"id":"Standard","name":"Standard"}]"#));
        assert_eq!(leagues.unwrap(), ["Forbidden Rites", "Standard"]);
        assert!(fetch_leagues(&server("[]")).unwrap_err().contains("no leagues"));
    }
}
