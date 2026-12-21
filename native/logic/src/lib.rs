//! The rules of the app without window, engine or network: verdicts, target builds, upgrade search.
//! Everything here blocks; it runs on a worker thread.

/// A pattern that is compiled once. The regex crate is Unicode-aware, so patterns that must behave as in
/// JavaScript use `[0-9]` for `\d` and `(?-u:\b)` for `\b`.
macro_rules! re {
    ($pattern:expr) => {{
        static RE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new($pattern).expect("valid pattern"));
        &*RE
    }};
}

pub mod economy;
pub mod effects;
pub mod ninja;
pub mod searchstats;
pub mod targetlink;
pub mod targets;
pub mod targetstore;
pub mod trade;
pub mod tradeitem;
pub mod upgrades;
pub mod upgradesearch;
pub mod verdict;

/// JavaScript's Math.round: .5 goes towards +infinity.
pub(crate) fn round(x: f64) -> f64 {
    let low = x.floor();
    if x - low >= 0.5 {
        low + 1.0
    } else {
        low
    }
}

/// One digit after the point.
pub(crate) fn round1(x: f64) -> f64 {
    round(x * 10.0) / 10.0
}

/// A number for a trade query: whole numbers without ".0", as JavaScript writes them.
pub(crate) fn json_number(x: f64) -> serde_json::Value {
    if x.fract() == 0.0 && x.abs() < 9e15 {
        (x as i64).into()
    } else {
        x.into()
    }
}

/// First letter in upper case.
pub(crate) fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|first| first.to_uppercase().chain(c).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_as_in_javascript() {
        assert_eq!([round(2.5), round(-2.5), round(-2.6), round(0.49999999999999994)], [3.0, -2.0, -3.0, 0.0]);
        assert_eq!([json_number(1098.0).to_string(), json_number(22.09).to_string()], ["1098", "22.09"]);
    }
}
