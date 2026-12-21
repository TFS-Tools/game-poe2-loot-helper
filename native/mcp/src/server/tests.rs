//! The tools with a fake engine, a fake network and their own data folder.
use super::*;
use base::http::{Request, Response};
use std::sync::{
    atomic::{AtomicUsize, Ordering::Relaxed},
    Mutex, MutexGuard,
};

const CODE: &str = include_str!("../../../../test/fixtures/deadeye.code");
const RING: &str = "Item Class: Rings\nRarity: Rare\nHate Spiral\nTopaz Ring";

/// An empty data folder. All tests use the same one (it is set for the whole process), so one at a time.
struct Data {
    dir: PathBuf,
    _alone: MutexGuard<'static, ()>,
}

impl Data {
    fn new() -> Self {
        static ONE: Mutex<()> = Mutex::new(());
        let alone = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("companion-test-mcp-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        std::env::set_var("COMPANION_DATA", &dir);
        Data { dir, _alone: alone }
    }

    /// Writes companion.json: AI connection on, with the build of the fixture.
    fn with_build() -> Self {
        let d = Data::new();
        let source = json!({"kind": "ninja", "account": "A-1", "character": "Me", "league": "standard"});
        d.write(json!({
            "build": {"code": CODE.trim(), "source": source, "importedAt": "t", "leagueName": "Forbidden Rites"},
            "settings": {"mcp": true, "hotkey": "Ctrl+Shift+F7"},
        }));
        d
    }

    fn write(&self, v: Value) {
        fs::write(store_file(), v.to_string()).unwrap();
    }
}

impl Drop for Data {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

/// An engine that knows one ring, and counts how often a build is loaded.
#[derive(Default)]
struct Fake {
    loads: Arc<AtomicUsize>,
}

impl Calculator for Fake {
    fn load(&self, _: &str, _: &[EquipRecord]) -> Result<Overview, String> {
        self.loads.fetch_add(1, Relaxed);
        Ok(Overview { ascendancy: Some("Deadeye".into()), level: Some(92.0), main_skill: Some("Ice Shot".into()), ..Default::default() })
    }

    fn ask(&self, cmd: &str, args: Value) -> Result<Value, String> {
        let slot = |name: &str| json!({"slot": name, "replaces": "Old", "after": {"TotalDPS": 110, "TotalEHP": 90}, "delta": {}});
        match cmd {
            "compare" => {
                let one = args["itemText"].as_str().unwrap().contains("Amulets");
                let slots = if one { vec![slot("Amulet")] } else { vec![slot("Ring 1"), slot("Ring 2")] };
                Ok(json!({
                    "item": {"name": "Hate Spiral, Topaz Ring", "title": "Hate Spiral", "base": "Topaz Ring", "rarity": "RARE"},
                    "before": {"TotalDPS": 100, "TotalEHP": 100},
                    "slots": slots,
                }))
            }
            "whatIf" => Ok(json!({"applied": [args["mods"][0]], "unknown": ["nonsense"], "before": {"Life": 100}, "after": {"Life": 150}})),
            _ => Err(format!("unknown command {cmd}")),
        }
    }
}

fn server(http: impl Http + 'static) -> Server {
    Server::new(Box::new(Fake::default()), Arc::new(http))
}

fn offline() -> Server {
    server(|r: &Request| Err::<Response, _>(format!("no network in tests: {}", r.url)))
}

fn run(s: &mut Server, name: &str, args: Value) -> Result<Value, String> {
    let all = tools();
    (all.iter().find(|t| t.name == name).unwrap().run)(s, &args)
}

fn answer(v: Value) -> Result<Response, String> {
    Ok(Response { status: 200, body: v.to_string().into(), ..Default::default() })
}

#[test]
fn has_the_tools_of_the_older_version() {
    let all = tools();
    let names: Vec<_> = all.iter().map(|t| t.name).collect();
    assert_eq!(
        names,
        [
            "get_character", "get_stats", "evaluate_item", "get_target", "set_target_build", "get_skill_details", "get_defence_details",
            "get_last_item_check", "what_if", "price_item", "equip_item", "list_builds", "use_build", "search_upgrades",
        ]
    );
    let writes: Vec<_> = all.iter().filter(|t| t.writes).map(|t| t.name).collect();
    assert_eq!(writes, ["set_target_build", "equip_item", "use_build"]);
    assert_eq!(all[0].input_schema, json!({"type": "object", "properties": {}, "additionalProperties": false}));
    assert_eq!(all[13].input_schema["required"], json!(["slots", "budget"]));
}

#[test]
fn answers_nothing_while_the_ai_connection_is_off() {
    let d = Data::with_build();
    let args = json!({"item_text": RING, "code_or_link": CODE, "name": "Divine Orb", "mods": ["x"], "slots": ["Belt"], "budget": 1});
    for settings in [Some(json!({"settings": {"mcp": false}})), Some(json!({"settings": {}})), None] {
        match settings {
            Some(s) => d.write(s),
            None => fs::remove_file(store_file()).unwrap(),
        }
        for t in tools() {
            let e = (t.run)(&mut offline(), &args).unwrap_err();
            assert!(e.starts_with("The AI connection is turned off."), "{}: {e}", t.name);
        }
    }
    assert!(!store_file().exists());
    d.write(json!({"settings": {"mcp": true}}));
    assert!(run(&mut offline(), "get_stats", json!({})).unwrap_err().starts_with("No build loaded in PoE2 Build Companion yet."));
}

#[test]
fn loads_the_build_again_only_when_it_changed() {
    let _d = Data::with_build();
    let loads = Arc::new(AtomicUsize::new(0));
    let mut s = Server::new(Box::new(Fake { loads: loads.clone() }), Arc::new(|_: &Request| Err::<Response, _>("offline".to_string())));
    assert_eq!(run(&mut s, "get_character", json!({})).unwrap()["source"], "poe.ninja character Me");
    run(&mut s, "get_stats", json!({})).unwrap();
    assert_eq!(loads.load(Relaxed), 1);
    run(&mut s, "equip_item", json!({"item_text": RING, "slot": "Ring 2"})).unwrap();
    run(&mut s, "get_stats", json!({})).unwrap();
    assert_eq!(loads.load(Relaxed), 2);
}

#[test]
fn equips_an_item_and_keeps_the_rest_of_the_file() {
    let _d = Data::with_build();
    let mut s = offline();
    assert!(run(&mut s, "equip_item", json!({"item_text": "a ring"})).unwrap_err().starts_with("This is not an item text."));
    assert_eq!(run(&mut s, "equip_item", json!({"item_text": RING})).unwrap_err(), "This item fits Ring 1 and Ring 2 – say which slot.");
    let e = run(&mut s, "equip_item", json!({"item_text": RING, "slot": "Belt"})).unwrap_err();
    assert_eq!(e, "This item does not fit Belt. It fits: Ring 1, Ring 2.");

    for _ in 0..2 {
        let r = run(&mut s, "equip_item", json!({"item_text": RING, "slot": "Ring 2"})).unwrap();
        assert_eq!(r, json!({"equipped": "Hate Spiral", "slot": "Ring 2", "replaced": "Old", "dpsChangePct": 10, "ehpChangePct": -10,
            "changes": {"TotalDPS": {"before": 100, "after": 110}, "TotalEHP": {"before": 100, "after": 90}}}));
    }
    // Only one slot fits: no slot needed.
    let amulet = RING.replace("Rings", "Amulets");
    assert_eq!(run(&mut s, "equip_item", json!({"item_text": amulet})).unwrap()["slot"], "Amulet");

    let saved = read_store().unwrap();
    let equips: Vec<_> = saved.build.unwrap().equips.into_iter().map(|e| (e.slot, e.item_text, e.name)).collect();
    assert_eq!(equips, [("Ring 2".into(), RING.into(), "Hate Spiral".into()), ("Amulet".into(), amulet, "Hate Spiral".to_string())]);
    assert_eq!((saved.settings.hotkey.as_str(), saved.settings.mcp), ("Ctrl+Shift+F7", true));
}

#[test]
fn sets_the_target_from_a_code_or_a_link() {
    let _d = Data::with_build();
    assert_eq!(run(&mut offline(), "get_target", json!({})).unwrap()["target"], Value::Null);
    assert_eq!(run(&mut offline(), "set_target_build", json!({"code_or_link": "hello"})).unwrap_err(), "This is neither a Path of Building code nor a link.");

    let r = run(&mut offline(), "set_target_build", json!({"code_or_link": CODE, "name": " My guide "})).unwrap();
    assert_eq!((&r["set"], &r["name"], &r["ascendancy"]), (&json!(true), &json!("My guide"), &json!("Deadeye")));

    let mut s = server(|r: &Request| {
        assert_eq!(r.url, "https://pobb.in/AbC123/raw");
        Ok(Response { status: 200, body: CODE.into(), ..Default::default() })
    });
    let r = run(&mut s, "set_target_build", json!({"code_or_link": "https://pobb.in/AbC123"})).unwrap();
    assert!(r["name"].as_str().unwrap().ends_with(" · pobb.in/AbC123"));
    let t = run(&mut s, "get_target", json!({})).unwrap();
    assert_eq!((&t["target"]["source"], &t["target"]["link"], &t["target"]["name"]), (&json!("link"), &json!("https://pobb.in/AbC123"), &r["name"]));
    assert!(!t["slots"].as_array().unwrap().is_empty());
}

#[test]
fn lists_saved_builds_and_switches_to_another() {
    let d = Data::with_build();
    let xml = decode_build_code(CODE).unwrap();
    let file = |name: &str| d.dir.join(format!("{name}.xml"));
    fs::write(file("Mapping"), &xml).unwrap();
    fs::write(file("Boss setup"), &xml).unwrap();
    let source = json!({"kind": "file", "path": file("Mapping"), "name": "Mapping"});
    d.write(json!({"build": {"code": CODE.trim(), "source": source, "importedAt": "t"}, "settings": {"mcp": true}}));

    let mut s = offline();
    assert_eq!(run(&mut s, "get_character", json!({})).unwrap()["source"], "Path of Building file \"Mapping\"");
    let list = run(&mut s, "list_builds", json!({})).unwrap();
    let builds = list["builds"].as_array().unwrap();
    assert_eq!((builds.len(), builds.iter().find(|b| b["inUse"] == true).unwrap()["name"].as_str()), (2, Some("Mapping")));

    assert!(run(&mut s, "use_build", json!({"name": "Leveling"})).unwrap_err().starts_with("No saved build called \"Leveling\". Saved builds: "));
    let r = run(&mut s, "use_build", json!({"name": "boss"})).unwrap();
    assert_eq!(r, json!({"using": "Boss setup", "class": "Deadeye", "level": 92, "mainSkill": "Ice Shot"}));
    let source = BuildSource::File { path: file("Boss setup").to_string_lossy().into(), name: "Boss setup".into() };
    assert_eq!(read_store().unwrap().build.unwrap().source, source);
}

#[test]
fn checks_the_last_item_and_calculates_what_if() {
    let _d = Data::with_build();
    let mut s = offline();
    assert!(run(&mut s, "get_last_item_check", json!({})).unwrap_err().starts_with("No item checked yet."));
    fs::write(last_item_file(), json!({"text": RING, "at": "2026-12-21T10:00:00Z"}).to_string()).unwrap();
    let r = run(&mut s, "get_last_item_check", json!({})).unwrap();
    assert_eq!((&r["checkedAt"], &r["slots"][0]["dpsChangePct"]), (&json!("2026-12-21T10:00:00Z"), &json!(10)));

    assert_eq!(run(&mut s, "what_if", json!({"mods": [" "]})).unwrap_err(), "Give at least one modifier line.");
    let r = run(&mut s, "what_if", json!({"mods": "+50 to maximum Life"})).unwrap();
    let changes = json!({"Life": {"before": 100, "after": 150}});
    let want = json!({"applied": ["+50 to maximum Life"], "notUnderstood": ["nonsense"], "dpsChangePct": null, "ehpChangePct": null, "changes": changes});
    assert_eq!(r, want);
}

#[test]
fn gives_prices_with_the_check_of_the_trade_pairs() {
    let _d = Data::with_build();
    let requests = Arc::new(AtomicUsize::new(0));
    let count = requests.clone();
    let mut s = server(move |r: &Request| {
        count.fetch_add(1, Relaxed);
        assert!(r.url.contains("league=Forbidden%20Rites"), "{}", r.url);
        answer(if r.url.contains("/details?") {
            json!({"core": {"rates": {"exalted": 500}}, "pairs": [
                {"id": "divine", "rate": 15, "volumePrimaryValue": 100}, {"id": "exalted", "rate": 1000, "volumePrimaryValue": 90},
            ]})
        } else if r.url.ends_with("type=Currency") {
            json!({"core": {"rates": {"exalted": 500}}, "lines": [{"id": "w", "primaryValue": 15, "volumePrimaryValue": 190}], "items": [{"id": "w", "name": "Omen of Whittling"}]})
        } else if r.url.ends_with("type=UniqueArmours") {
            json!({"lines": [{"name": "Headhunter", "baseType": "Heavy Belt", "primaryValue": 80.1234, "listingCount": 5}]})
        } else {
            json!({})
        })
    });
    let r = run(&mut s, "price_item", json!({"name": "whittling"})).unwrap();
    assert_eq!((&r["league"], &r["exaltedPerDivine"], &r["kind"]), (&json!("Forbidden Rites"), &json!(500), &json!("exchange item")));
    assert_eq!((&r["name"], &r["divine"], &r["exalted"]), (&json!("Omen of Whittling"), &json!(2), &json!(1000)));
    assert!(r["warning"].as_str().unwrap().contains("1000 Exalted vs 15 Divine"));
    let r = run(&mut s, "price_item", json!({"name": "Headhunter"})).unwrap();
    assert_eq!(r["variants"], json!([{"name": "Headhunter", "base": "Heavy Belt", "kind": "unique", "divine": 80.123, "exalted": 40061.7, "listings": 5}]));
    let e = run(&mut s, "price_item", json!({"name": "Hate Spiral"})).unwrap_err();
    assert!(e.starts_with("poe.ninja has no price for \"Hate Spiral\" in Forbidden Rites."));
    // The index is loaded only once.
    assert_eq!(requests.load(Relaxed), 24);
}

#[test]
fn checks_the_search_request_and_explains_the_search_limit() {
    let _d = Data::with_build();
    let mut s = offline();
    let mut search = |args| run(&mut s, "search_upgrades", args).unwrap_err();
    assert!(search(json!({"slots": ["Flask"], "budget": 1})).starts_with("Pick slots from: Weapon 1, "));
    assert!(search(json!({"slots": ["Belt", "Boots", "Gloves", "Helmet"], "budget": 1})).starts_with("At most 3 slots"));
    assert_eq!(search(json!({"slots": "Belt", "budget": 0})), "The budget must be more than 0.");

    struct Weights;
    impl Calculator for Weights {
        fn load(&self, xml: &str, equips: &[EquipRecord]) -> Result<Overview, String> {
            Fake::default().load(xml, equips)
        }
        fn ask(&self, _: &str, _: Value) -> Result<Value, String> {
            let mods = json!([{"id": "explicit.stat_life", "text": "+# to maximum Life", "weight": 2, "effect": 160, "testedValue": 80}]);
            Ok(json!({"query": {"query": {"status": {"option": "securable"}, "stats": []}}, "mods": mods, "defences": null}))
        }
    }
    let http = |r: &Request| {
        if r.url.contains("/trade2/") {
            return Ok(Response { status: 429, headers: vec![("retry-after".into(), "121".into())], ..Default::default() });
        }
        answer(json!({"core": {"rates": {"exalted": 500}}, "lines": []}))
    };
    let mut s = Server::new(Box::new(Weights), Arc::new(http));
    let e = run(&mut s, "search_upgrades", json!({"slots": ["Belt"], "budget": 2})).unwrap_err();
    assert_eq!(e, "The trade site's search limit is reached – try again in about 3 min.");
}
