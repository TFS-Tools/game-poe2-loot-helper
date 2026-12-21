//! Target build from a link: pobb.in, pastebin, poe.ninja characters, or any page that contains a Path of
//! Building code or a pobb.in link. Only on the user's (or their AI assistant's) request; pages that block
//! automatic access (bot checks, sign-in) are reported, never worked around.
use crate::ninja::{fetch_ninja_build, parse_character_link};
use base::{
    buildcode::{decode_build_code, normalize_build_code, MAX_CODE_LENGTH},
    http::{Http, Request},
};

#[derive(Clone, Debug, PartialEq)]
pub struct LinkedBuild {
    pub code: String,
    /// Short origin for the page, e.g. "pobb.in/AbC123" or "poe.ninja: MyCharacter".
    pub origin: String,
}

/// Is this text a link the app can try (http/https)?
pub fn looks_like_link(text: &str) -> bool {
    re!(r"(?i)^(?:https?://|www\.|pobb\.in/|pastebin\.com/|poe\.ninja/)").is_match(text.trim())
}

/// A code that really is a PoE2 build (otherwise an error text for the user, also for PoE1 codes).
fn checked_code(raw: &str) -> Result<String, String> {
    let code = normalize_build_code(raw).ok_or("The link did not return a Path of Building code.")?;
    decode_build_code(&code)?;
    Ok(code)
}

/// A web address in the form the network code accepts, and its host.
fn parse_url(text: &str) -> Option<(String, String)> {
    let (scheme, rest) = match text.split_once("://") {
        Some((s, rest)) if s.eq_ignore_ascii_case("http") || s.eq_ignore_ascii_case("https") => (s.to_lowercase(), rest),
        _ => ("https".into(), text),
    };
    let rest = rest.split('#').next().unwrap_or_default();
    let (host, path) = rest.split_at(rest.find(['/', '?']).unwrap_or(rest.len()));
    let host = host.to_lowercase();
    let (name, port) = host.split_once(':').unwrap_or((&host, "443"));
    let fine = !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"-._".contains(&b)) && port.parse::<u16>().is_ok();
    if !fine {
        return None;
    }
    let mut url = format!("{scheme}://{host}{}", if path.starts_with('/') { "" } else { "/" });
    for b in path.bytes() {
        if b.is_ascii_graphic() && !b"\"<>`".contains(&b) {
            url.push(b as char);
        } else {
            url.push_str(&format!("%{b:02X}"));
        }
    }
    Some((url, host))
}

fn blocked(host: &str) -> String {
    format!("{host} does not allow automatic access to this page. Open it in your browser and copy the Path of Building code instead.")
}

fn get_text(http: &dyn Http, url: &str, host: &str) -> Result<String, String> {
    let res = http.send(&Request::get(url)).map_err(|_| format!("{host} could not be reached. Check your internet connection."))?;
    match res.status {
        404 => Err("This link was not found. Check that it is complete.".into()),
        403 | 503 => Err(blocked(host)),
        _ if res.ok() => Ok(String::from_utf8_lossy(&res.body[..res.body.len().min(MAX_CODE_LENGTH * 10)]).into_owned()),
        status => Err(format!("{host} answered with error {status}. Try again later or paste a build code.")),
    }
}

/// Loads the build behind a link. pobb.in and pastebin have a raw version of the code; poe.ninja characters
/// go through poe.ninja's PoB export; any other page is searched for a code or a pobb.in link (one level deep).
pub fn build_from_link(link: &str, http: &dyn Http) -> Result<LinkedBuild, String> {
    let t = link.trim();
    if let Some(m) = re!(r"(?i)^(?:https?://)?(?:www\.)?pobb\.in/(?:u/[^/]+/)?([A-Za-z0-9_-]{4,40})/?(?:[?#].*)?$").captures(t) {
        let code = checked_code(&get_text(http, &format!("https://pobb.in/{}/raw", &m[1]), "pobb.in")?)?;
        return Ok(LinkedBuild { code, origin: format!("pobb.in/{}", &m[1]) });
    }
    if let Some(m) = re!(r"(?i)^(?:https?://)?(?:www\.)?pastebin\.com/(?:raw/)?([A-Za-z0-9]{4,20})/?(?:[?#].*)?$").captures(t) {
        let code = checked_code(&get_text(http, &format!("https://pastebin.com/raw/{}", &m[1]), "pastebin.com")?)?;
        return Ok(LinkedBuild { code, origin: format!("pastebin.com/{}", &m[1]) });
    }
    if let Some(c) = parse_character_link(t) {
        return Ok(LinkedBuild { code: checked_code(&fetch_ninja_build(&c, http)?.code)?, origin: format!("poe.ninja: {}", c.character) });
    }

    let (url, host) = parse_url(t).ok_or("This is not a valid link.")?;
    let page = get_text(http, &url, &host)?;
    if re!(r"(?i)<title>\s*Just a moment|cf-chl|challenge-platform").is_match(&page) {
        return Err(blocked(&host));
    }
    // A PoB code in a page: long base64 that starts like zlib data ("eN…").
    for m in re!(r"eN[A-Za-z0-9+/=_-]{200,}").find_iter(&page) {
        if let Ok(code) = checked_code(m.as_str()) {
            return Ok(LinkedBuild { code, origin: host });
        }
    }
    let mut tried = Vec::new();
    for m in re!(r"(?i)https?://(?:www\.)?pobb\.in/[A-Za-z0-9_-]{4,40}").find_iter(&page).map(|m| m.as_str()) {
        if tried.contains(&m) {
            continue;
        }
        tried.push(m);
        if let Ok(found) = build_from_link(m, http) {
            return Ok(LinkedBuild { origin: format!("{host} → {}", found.origin), ..found });
        }
    }
    Err(format!(
        "No Path of Building code found on {host}. Links from pobb.in, pastebin or poe.ninja work, or paste the code from the guide's \"Path of Building\" button."
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use base::{buildcode::encode_build_code, http::Response};

    fn code() -> &'static str {
        include_str!("../../../test/fixtures/deadeye.code").trim()
    }

    /// A server that knows only these pages: address, status, body.
    fn server(pages: Vec<(&'static str, u16, String)>) -> impl Http {
        move |r: &Request| {
            let page = pages.iter().find(|p| p.0 == r.url);
            Ok(Response { status: page.map_or(404, |p| p.1), body: page.map_or(vec![], |p| p.2.clone().into()), ..Default::default() })
        }
    }

    fn build(origin: &str) -> Result<LinkedBuild, String> {
        Ok(LinkedBuild { code: code().into(), origin: origin.into() })
    }

    #[test]
    fn recognises_links() {
        assert!(looks_like_link("https://pobb.in/AbC123") && looks_like_link("pobb.in/AbC123") && !looks_like_link(code()));
    }

    #[test]
    fn makes_addresses_the_network_code_accepts() {
        let url = |t| parse_url(t).map(|u| u.0);
        assert_eq!(url("Guide.example?a=b c#top").as_deref(), Some("https://guide.example/?a=b%20c"));
        assert_eq!(url("HTTP://a.example:8080/ü").as_deref(), Some("http://a.example:8080/%C3%BC"));
        assert_eq!([url("https://"), url("not a link"), url("a.example:x")], [None, None, None]);
    }

    #[test]
    fn reads_pobb_in_and_pastebin_through_their_raw_pages() {
        let http =
            server(vec![("https://pobb.in/AbC123/raw", 200, code().into()), ("https://pastebin.com/raw/xYz789", 200, format!("  {}\n", code()))]);
        assert_eq!(build_from_link("https://pobb.in/AbC123", &http), build("pobb.in/AbC123"));
        assert_eq!(build_from_link("pastebin.com/xYz789", &http), build("pastebin.com/xYz789"));
    }

    #[test]
    fn reads_a_poe_ninja_character() {
        let http = server(vec![("https://poe.ninja/poe2/pob/raw/profile/code/A-1/standard/Me", 200, code().into())]);
        assert_eq!(build_from_link("https://poe.ninja/poe2/profile/A-1/standard/character/Me", &http), build("poe.ninja: Me"));
    }

    #[test]
    fn finds_a_code_or_a_pobb_in_link_inside_a_guide_page() {
        let http = server(vec![
            ("https://guide.example/ice-shot", 200, format!("<html><textarea>{}</textarea></html>", code())),
            ("https://guide.example/other", 200, r#"<a href="https://pobb.in/Guide42">PoB</a>"#.into()),
            ("https://pobb.in/Guide42/raw", 200, code().into()),
        ]);
        assert_eq!(build_from_link("https://guide.example/ice-shot", &http), build("guide.example"));
        assert_eq!(build_from_link("https://guide.example/other", &http), build("guide.example → pobb.in/Guide42"));
    }

    #[test]
    fn says_clearly_when_a_page_blocks_automatic_access_or_has_no_code() {
        let http = server(vec![
            ("https://mobalytics.gg/poe-2/builds/x", 403, "<title>Just a moment...</title>".into()),
            ("https://cf.example/x", 200, "<html><head><title>Just a moment...</title></head></html>".into()),
            ("https://empty.example/", 200, "<html>nothing here</html>".into()),
        ]);
        let err = |link| build_from_link(link, &http).unwrap_err();
        assert!(err("https://mobalytics.gg/poe-2/builds/x").contains("mobalytics.gg does not allow automatic access"));
        assert!(err("https://cf.example/x").contains("does not allow automatic access"));
        assert!(err("https://empty.example").contains("No Path of Building code found on empty.example"));
        assert!(err("https://pobb.in/Missing1").contains("not found"));
        let offline = |_: &Request| Err::<Response, _>("offline".to_string());
        assert!(build_from_link("pobb.in/AbC123", &offline).unwrap_err().starts_with("pobb.in could not be reached"));
    }

    #[test]
    fn rejects_codes_that_are_not_poe2_builds() {
        // Mixed content, so the code is long enough for a real build code.
        let noise: String = (0..300).map(|i| char::from(b'0' + (i * 7919 % 97 % 75) as u8)).filter(char::is_ascii_alphanumeric).collect();
        let poe1 = encode_build_code(&format!("<PathOfBuilding><Build note=\"{noise}\"/></PathOfBuilding>"));
        let http = server(vec![("https://pobb.in/Poe1Build/raw", 200, poe1)]);
        assert!(build_from_link("https://pobb.in/Poe1Build", &http).unwrap_err().contains("Path of Exile 1"));
    }
}
