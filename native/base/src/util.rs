//! Numbers and times as the app shows them.
use std::time::{SystemTime, UNIX_EPOCH};

/// Milliseconds since 1970 (UTC).
pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

pub fn now_iso() -> String {
    iso(now_ms())
}

/// "2026-12-21T10:20:30.123Z"
pub fn iso(ms: i64) -> String {
    let (days, rest) = (ms.div_euclid(86_400_000), ms.rem_euclid(86_400_000));
    // Civil date from a day number (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z", rest / 3_600_000, rest / 60_000 % 60, rest / 1000 % 60, rest % 1000)
}

/// Reads an ISO time ("2026-12-21T10:20:30Z", with fractions, with "+01:00", without zone = UTC).
pub fn parse_iso(text: &str) -> Option<i64> {
    let t = text.trim();
    let num = |a: usize, b: usize| t.get(a..b).filter(|s| s.bytes().all(|c| c.is_ascii_digit())).and_then(|s| s.parse::<i64>().ok());
    if t.get(4..5)? != "-" || t.get(7..8)? != "-" {
        return None;
    }
    let (y, m, d) = (num(0, 4)?, num(5, 7)?, num(8, 10)?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let (yy, mm) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
    let era = yy.div_euclid(400);
    let yoe = yy.rem_euclid(400);
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + (153 * mm + 2) / 5 + d - 1;
    let mut ms = (era * 146_097 + doe - 719_468) * 86_400_000;
    if t.len() == 10 {
        return Some(ms);
    }
    ms += num(11, 13)? * 3_600_000 + num(14, 16)? * 60_000 + num(17, 19).unwrap_or(0) * 1000;
    let mut rest = t.get(if num(17, 19).is_some() { 19 } else { 16 }..)?;
    if let Some(f) = rest.strip_prefix('.') {
        let n = f.bytes().take_while(u8::is_ascii_digit).count();
        ms += format!("{:0<3}", &f[..n.min(3)]).parse::<i64>().ok()?;
        rest = &f[n..];
    }
    let sign = match rest.chars().next() {
        Some('+') => 1,
        Some('-') => -1,
        _ => return Some(ms),
    };
    let z = &rest[1..];
    let h: i64 = z.get(0..2)?.parse().ok()?;
    let min: i64 = z.get(z.len().checked_sub(2).filter(|&i| i >= 2)?..)?.parse().ok()?;
    Some(ms - sign * (h * 60 + min) * 60_000)
}

/// 1,708 · 64 · 12.5
pub fn fmt(n: f64) -> String {
    if !n.is_finite() {
        return "–".into();
    }
    let digits = usize::from(n.abs() < 100.0);
    let f = 10f64.powi(digits as i32);
    let r = (n.abs() * f + 1e-9).round() / f;
    let text = format!("{r:.digits$}");
    let (whole, frac) = text.split_once('.').unwrap_or((&text, ""));
    let mut out = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    if !frac.is_empty() && frac != "0" {
        out.push('.');
        out.push_str(frac);
    }
    if n < 0.0 && r != 0.0 {
        out.insert(0, '-');
    }
    out
}

/// Large numbers short: 471.8k · 1.25M
pub fn compact(n: f64) -> String {
    match n.abs() {
        _ if !n.is_finite() => "–".into(),
        a if a >= 1e9 => format!("{:.2}B", n / 1e9),
        a if a >= 1e6 => format!("{:.2}M", n / 1e6),
        a if a >= 1e4 => format!("{:.1}k", n / 1e3),
        _ => fmt(n),
    }
}

/// Very short, for tight rows: 950 · 3.7k · 13k · 1.3M
pub fn short(n: f64) -> String {
    match n.abs() {
        _ if !n.is_finite() => "–".into(),
        a if a >= 1e7 => format!("{:.0}M", n / 1e6),
        a if a >= 1e6 => format!("{:.1}M", n / 1e6),
        a if a >= 1e4 => format!("{:.0}k", n / 1e3),
        a if a >= 1e3 => format!("{:.1}k", n / 1e3),
        _ => fmt(n.round()),
    }
}

/// +12.3% · -4.0%
pub fn signed_pct(n: f64) -> String {
    format!("{}{n:.1}%", if n > 0.0 { "+" } else { "" })
}

/// "just now", "5 min ago", "3 h ago", "2 days ago"
pub fn age_text(iso: &str, now: i64) -> String {
    let Some(t) = parse_iso(iso) else { return "at an unknown time".into() };
    let min = ((now - t) as f64 / 60_000.0).round().max(0.0);
    let h = (min / 60.0).round();
    let d = (h / 24.0).round();
    if min < 1.0 {
        "just now".into()
    } else if min < 60.0 {
        format!("{min} min ago")
    } else if h < 36.0 {
        format!("{h} h ago")
    } else {
        format!("{d} day{} ago", if d == 1.0 { "" } else { "s" })
    }
}

/// A build state older than three days is marked as possibly outdated.
pub fn is_stale(iso: &str, now: i64) -> bool {
    parse_iso(iso).is_none_or(|t| now - t > 3 * 24 * 3_600_000)
}

/// Negative: a is older; 0: same; positive: a is newer. "v0.10.1" and "0.10.1" are the same.
pub fn compare_versions(a: &str, b: &str) -> i32 {
    let parts = |v: &str| {
        let mut p = v.trim().trim_start_matches(['v', 'V']).split(['.', '+', '-']).map(|x| x.parse::<i64>().unwrap_or(0));
        [p.next().unwrap_or(0), p.next().unwrap_or(0), p.next().unwrap_or(0)]
    };
    parts(a).cmp(&parts(b)) as i32
}

/// One path or query part of an address, as JavaScript's encodeURIComponent.
pub fn url_encode(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// None if the text has a broken "%" sequence.
pub fn url_decode(text: &str) -> Option<String> {
    let mut out = Vec::new();
    let b = text.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            out.push(u8::from_str_radix(text.get(i + 1..i + 3)?, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// Shortens a text to at most n characters.
pub fn clip(text: &str, n: usize) -> String {
    text.chars().take(n).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers() {
        assert_eq!([fmt(1708.0), fmt(64.0), fmt(12.5), fmt(-0.01), fmt(1234567.4), fmt(-12.34), fmt(99.96)], ["1,708", "64", "12.5", "0", "1,234,567", "-12.3", "100"]);
        assert_eq!([compact(471_800.0), compact(1_250_000.0), compact(9999.0)], ["471.8k", "1.25M", "9,999"]);
        assert_eq!([short(950.0), short(3700.0), short(13_000.0), short(1_300_000.0)], ["950", "3.7k", "13k", "1.3M"]);
        assert_eq!([signed_pct(2.04), signed_pct(-3.0)], ["+2.0%", "-3.0%"]);
    }

    #[test]
    fn times() {
        let t = parse_iso("2026-12-21T10:20:30.123Z").unwrap();
        assert_eq!(iso(t), "2026-12-21T10:20:30.123Z");
        assert_eq!(iso(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(parse_iso("2024-02-29T00:00:00Z"), Some(1_709_164_800_000));
        assert_eq!(parse_iso("2026-12-21T11:20:30.1234567+01:00"), Some(t));
        assert_eq!(parse_iso("nonsense"), None);
        assert_eq!(parse_iso("2026-ab-21"), None);
        assert_eq!(age_text("2026-12-21T10:15:30Z", t), "5 min ago");
        assert_eq!(age_text("2026-12-19T10:20:30Z", t), "2 days ago");
        assert!(is_stale("2026-12-17T10:20:30Z", t) && !is_stale("2026-12-20T10:20:30Z", t));
    }

    #[test]
    fn versions_and_addresses() {
        assert!(compare_versions("v0.10.1", "0.9.9") > 0 && compare_versions("0.2.0", "v0.2.0") == 0 && compare_versions("1", "1.0.1") < 0);
        assert_eq!(url_encode("Näme 1#"), "N%C3%A4me%201%23");
        assert_eq!(url_decode("N%C3%A4me%201%23").as_deref(), Some("Näme 1#"));
        assert_eq!(url_decode("%zz"), None);
    }
}
