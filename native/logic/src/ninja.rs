//! poe.ninja character lookup. poe.ninja publishes characters with public profiles, including the
//! Path of Building code its own PoB calculated – the same data PoB uses for its poe.ninja import.
//! These endpoints are poe.ninja's (not GGG's) and not an official API, so failures are expected
//! and the app always offers pasting a code as the fallback.
use base::{
    http::{Http, Request},
    types::NinjaCharacter,
    util::{url_decode, url_encode},
};
use serde_json::Value;

const BASE: &str = "https://poe.ninja/poe2";

/// Accepts a poe.ninja character link from the builds page or from the profile page, e.g.
/// https://poe.ninja/poe2/builds/forbiddenrites/character/Name-1234/MyCharacter
/// https://poe.ninja/poe2/profile/Name-1234/forbiddenrites/character/MyCharacter
/// (query string, hash and trailing slash are ignored).
pub fn parse_character_link(text: &str) -> Option<NinjaCharacter> {
    let builds = re!(r"(?i)^(?:https?://)?(?:www\.)?poe\.ninja/poe2/builds/([a-z0-9-]+)/character/([^/?#\s]+)/([^/?#\s]+)/?(?:[?#].*)?$");
    let profile = re!(r"(?i)^(?:https?://)?(?:www\.)?poe\.ninja/poe2/profile/([^/?#\s]+)/([a-z0-9-]+)/character/([^/?#\s]+)/?(?:[?#].*)?$");
    let t = text.trim();
    let (league, account, character) = if let Some(m) = builds.captures(t) {
        let (_, [league, account, character]) = m.extract();
        (league, account, character)
    } else {
        let (_, [account, league, character]) = profile.captures(t)?.extract();
        (league, account, character)
    };
    Some(NinjaCharacter { league: league.to_lowercase(), account: url_decode(account)?, character: url_decode(character)? })
}

pub fn character_link(c: &NinjaCharacter) -> String {
    format!("{BASE}/profile/{}/{}/character/{}", url_encode(&c.account), c.league, url_encode(&c.character))
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NinjaBuild {
    pub code: String,
    /// When poe.ninja last checked the character (ISO).
    pub checked_at: Option<String>,
    /// When the character last changed according to poe.ninja (ISO).
    pub updated_at: Option<String>,
    pub level: Option<f64>,
    pub class_name: Option<String>,
    /// League display name, e.g. "Forbidden Rites".
    pub league_name: Option<String>,
}

fn get(http: &dyn Http, url: String) -> Result<String, String> {
    let res = http.send(&Request::get(url)).map_err(|_| "poe.ninja could not be reached. Check your internet connection.")?;
    match res.status {
        404 => Err("poe.ninja does not know this character. Check the link, and that your profile is public.".into()),
        _ if res.ok() => Ok(res.text()),
        status => Err(format!("poe.ninja answered with error {status}. Try again later or paste a build code.")),
    }
}

/// Character path as poe.ninja's profile pages use it: account/league/character
fn profile_path(c: &NinjaCharacter) -> String {
    format!("{}/{}/{}", url_encode(&c.account), url_encode(&c.league), url_encode(&c.character))
}

/// Profile data (last check, level, league), at the address poe.ninja's own profile page uses. The last part
/// is poe.ninja's data version; 0 ("not known") always returns the newest data, as on poe.ninja's page.
fn fetch_profile(c: &NinjaCharacter, http: &dyn Http) -> Result<Value, String> {
    let url = format!("https://poe.ninja/api/protected/characters/poe2/profile/characters/{}/model/0", profile_path(c));
    let model: Value = serde_json::from_str(&get(http, url)?).map_err(|e| format!("poe.ninja sent an unreadable answer: {e}"))?;
    Ok(model["charModel"].clone())
}

fn text(v: &Value) -> Option<String> {
    v.as_str().filter(|s| !s.is_empty()).map(String::from)
}

/// When poe.ninja last checked the character – one small request to see whether there is anything new.
pub fn fetch_checked_at(c: &NinjaCharacter, http: &dyn Http) -> Result<Option<String>, String> {
    Ok(text(&fetch_profile(c, http)?["lastCheckedUtc"]))
}

/// Loads a character's Path of Building code from its poe.ninja profile – the same address PoB uses when
/// importing from a poe.ninja profile page. The profile is kept fresher than the build snapshots and also
/// works for characters outside them. The other values come from the profile data and are optional: if that
/// request fails, the app shows when the code was loaded.
pub fn fetch_ninja_build(c: &NinjaCharacter, http: &dyn Http) -> Result<NinjaBuild, String> {
    let code = get(http, format!("{BASE}/pob/raw/profile/code/{}", profile_path(c)))?.trim().to_string();
    if code.is_empty() {
        return Err("poe.ninja has no Path of Building code for this character.".into());
    }
    let meta = fetch_profile(c, http).unwrap_or_default();
    Ok(NinjaBuild {
        code,
        checked_at: text(&meta["lastCheckedUtc"]),
        updated_at: text(&meta["updatedUtc"]),
        level: meta["level"].as_f64(),
        class_name: text(&meta["class"]),
        league_name: text(&meta["league"]),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use base::http::Response;
    use std::sync::Mutex;

    fn c(league: &str, account: &str, character: &str) -> NinjaCharacter {
        NinjaCharacter { league: league.into(), account: account.into(), character: character.into() }
    }

    #[test]
    fn reads_league_account_and_character() {
        let link = "https://poe.ninja/poe2/builds/forbiddenrites/character/Some-1234/MyChar?i=0&search=class%3DDeadeye";
        assert_eq!(parse_character_link(link), Some(c("forbiddenrites", "Some-1234", "MyChar")));
    }

    #[test]
    fn reads_a_profile_page_link() {
        let link = "https://poe.ninja/poe2/profile/Some-1234/forbiddenrites/character/MyChar";
        assert_eq!(parse_character_link(link), Some(c("forbiddenrites", "Some-1234", "MyChar")));
    }

    #[test]
    fn decodes_escaped_names_and_accepts_links_without_protocol() {
        assert_eq!(parse_character_link(" poe.ninja/poe2/builds/standard/character/A-1/Bowber%C3%A0/ "), Some(c("standard", "A-1", "Bowberà")));
    }

    #[test]
    fn rejects_other_links() {
        for link in [
            "https://poe.ninja/poe2/builds/forbiddenrites",
            "https://poe.ninja/builds/settlers/character/A-1/B",
            "https://example.com/poe2/builds/x/character/A-1/B",
        ] {
            assert_eq!(parse_character_link(link), None, "{link}");
        }
    }

    #[test]
    fn round_trips_through_character_link() {
        let me = c("forbiddenrites", "A-1", "Bowberà");
        assert_eq!(parse_character_link(&character_link(&me)), Some(me));
    }

    const MODEL: &str = r#"{"type":"found","charModel":{"lastCheckedUtc":"2026-11-15T21:35:10Z","updatedUtc":"2026-11-15T20:43:14Z","level":94,"class":"Deadeye","league":"Forbidden Rites"}}"#;

    fn me() -> NinjaCharacter {
        c("forbiddenrites", "A-1", "My Char")
    }

    /// A server with one answer (status, body) for the code and one for the profile data; status 0 = offline.
    fn server(code: (u16, &'static str), model: (u16, &'static str)) -> impl Http {
        move |r: &Request| {
            let (status, body) = if r.url.contains("/pob/raw/") { code } else { model };
            if status == 0 {
                return Err("offline".to_string());
            }
            Ok(Response { status, body: body.into(), ..Default::default() })
        }
    }

    #[test]
    fn loads_the_code_from_the_profile_and_adds_the_timestamps() {
        let urls = Mutex::new(Vec::new());
        let inner = server((200, "eNrtCODE\n"), (200, MODEL));
        let http = |r: &Request| {
            urls.lock().unwrap().push(r.url.clone());
            inner.send(r)
        };
        assert_eq!(
            fetch_ninja_build(&me(), &http).unwrap(),
            NinjaBuild {
                code: "eNrtCODE".into(),
                checked_at: Some("2026-11-15T21:35:10Z".into()),
                updated_at: Some("2026-11-15T20:43:14Z".into()),
                level: Some(94.0),
                class_name: Some("Deadeye".into()),
                league_name: Some("Forbidden Rites".into()),
            }
        );
        let model_url = "https://poe.ninja/api/protected/characters/poe2/profile/characters/A-1/forbiddenrites/My%20Char/model/0";
        assert_eq!(*urls.lock().unwrap(), ["https://poe.ninja/poe2/pob/raw/profile/code/A-1/forbiddenrites/My%20Char", model_url]);

        urls.lock().unwrap().clear();
        assert_eq!(fetch_checked_at(&me(), &http), Ok(Some("2026-11-15T21:35:10Z".into())));
        assert_eq!(*urls.lock().unwrap(), [model_url]);
    }

    #[test]
    fn still_returns_the_code_when_the_profile_data_fails() {
        let only_code = Ok(NinjaBuild { code: "eNrtCODE".into(), ..Default::default() });
        assert_eq!(fetch_ninja_build(&me(), &server((200, "eNrtCODE"), (500, ""))), only_code);
        assert_eq!(fetch_ninja_build(&me(), &server((200, "eNrtCODE"), (200, "not json"))), only_code);
        assert!(fetch_checked_at(&me(), &server((200, ""), (500, ""))).unwrap_err().contains("error 500"));
    }

    #[test]
    fn explains_an_unknown_character_an_empty_code_and_network_errors() {
        let err = |code| fetch_ninja_build(&me(), &server(code, (200, MODEL))).unwrap_err();
        assert!(err((404, "")).contains("does not know this character"));
        assert!(err((200, " ")).contains("no Path of Building code"));
        assert!(err((0, "")).contains("could not be reached"));
    }
}
