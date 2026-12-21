//! poe.ninja character lookup. poe.ninja publishes characters with public profiles, including the
//! Path of Building code its own PoB calculated – the same data PoB uses for its poe.ninja import.
//! These endpoints are poe.ninja's (not GGG's) and not an official API, so failures are expected
//! and the app always offers pasting a code as the fallback.
use base::{
    http::{Http, Request},
    types::NinjaCharacter,
    util::{url_decode, url_encode},
};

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

fn get(http: &dyn Http, url: String) -> Result<String, String> {
    let res = http.send(&Request::get(url)).map_err(|_| "poe.ninja could not be reached. Check your internet connection.")?;
    match res.status {
        404 => Err("poe.ninja does not know this character. Check the link, and that your profile is public.".into()),
        403 => Err("poe.ninja refused the request (error 403). Copy the Path of Building code on your poe.ninja page and use \"Paste build code\".".into()),
        _ if res.ok() => Ok(res.text()),
        status => Err(format!("poe.ninja answered with error {status}. Try again later or paste a build code.")),
    }
}

/// Character path as poe.ninja's profile pages use it: account/league/character
fn profile_path(c: &NinjaCharacter) -> String {
    format!("{}/{}/{}", url_encode(&c.account), url_encode(&c.league), url_encode(&c.character))
}

/// Loads a character's Path of Building code from its poe.ninja profile – the same address PoB uses when
/// importing from a poe.ninja profile page. The profile is kept fresher than the build snapshots and also
/// works for characters outside them. When poe.ninja read the character is only in its protected data, which
/// is not for programs (error 403): the app never asks for it. A new state shows as another code.
pub fn fetch_ninja_code(c: &NinjaCharacter, http: &dyn Http) -> Result<String, String> {
    let code = get(http, format!("{BASE}/pob/raw/profile/code/{}", profile_path(c)))?.trim().to_string();
    if code.is_empty() {
        return Err("poe.ninja has no Path of Building code for this character.".into());
    }
    Ok(code)
}

/// The name of the league in a link: "forbiddenrites" → "Forbidden Rites".
pub fn league_name(league: &str, names: Vec<String>) -> Option<String> {
    let short = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    names.into_iter().find(|n| short(n) == short(league))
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

    fn me() -> NinjaCharacter {
        c("forbiddenrites", "A-1", "My Char")
    }

    /// A server with one answer (status, body); status 0 = offline.
    fn server(status: u16, body: &'static str) -> impl Http {
        move |_: &Request| {
            if status == 0 {
                return Err("offline".to_string());
            }
            Ok(Response { status, body: body.into(), ..Default::default() })
        }
    }

    #[test]
    fn asks_only_the_public_address_of_the_code() {
        let urls = Mutex::new(Vec::new());
        let http = |r: &Request| {
            urls.lock().unwrap().push(r.url.clone());
            server(200, "eNrtCODE\n").send(r)
        };
        assert_eq!(fetch_ninja_code(&me(), &http), Ok("eNrtCODE".into()));
        assert_eq!(*urls.lock().unwrap(), ["https://poe.ninja/poe2/pob/raw/profile/code/A-1/forbiddenrites/My%20Char"]);
    }

    #[test]
    fn finds_the_name_of_the_league() {
        let names = || vec!["Forbidden Rites".to_string(), "Standard".to_string()];
        assert_eq!(league_name("forbiddenrites", names()).as_deref(), Some("Forbidden Rites"));
        assert_eq!(league_name("standard", names()).as_deref(), Some("Standard"));
        assert_eq!(league_name("other", names()), None);
    }

    #[test]
    fn explains_an_unknown_character_an_empty_code_and_network_errors() {
        let err = |(status, body)| fetch_ninja_code(&me(), &server(status, body)).unwrap_err();
        assert!(err((404, "")).contains("does not know this character"));
        assert!(err((200, " ")).contains("no Path of Building code"));
        assert!(err((0, "")).contains("could not be reached"));
        assert!(err((403, "")).contains("Paste build code"));
        assert!(err((500, "")).contains("error 500"));
    }
}
