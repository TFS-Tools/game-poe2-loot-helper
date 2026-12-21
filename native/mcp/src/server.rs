//! The tools: they read the app's saved state, load the build into Path of Building and answer with short JSON.
//! Changes go into companion.json; a running app takes them over.
use crate::{
    log,
    prices::{self, PriceIndex, PriceMatch},
    protocol::Tool,
    summary::{self, num, put, title},
};
use base::{
    buildcode::{decode_build_code, encode_build_code, normalize_build_code},
    http::Http,
    types::*,
    util::{clip, iso, now_iso, now_ms},
};
use engine::{
    pobfile::{builds_dir, list_build_files, read_build_file},
    store::{last_item_file, store_file, Stored, MAX_EQUIPS},
    Engine, State,
};
use logic::{
    economy::{fetch_currency_rates, fetch_leagues},
    targetlink::{build_from_link, looks_like_link},
    targets::parse_target_build,
    targetstore::{make_target, target_progress},
    trade::TradeClient,
    upgrades::UPGRADE_SLOTS,
    upgradesearch::{run_upgrade_search, SearchError, UpgradeDeps},
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    cell::RefCell,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

/// Path of Building; replaced in unit tests.
pub trait Calculator: Send {
    fn load(&self, xml: &str, equips: &[EquipRecord]) -> Result<Overview, String>;
    fn ask(&self, cmd: &str, args: Value) -> Result<Value, String>;
}

/// Starts the engine at the first question. If it could not start, the next question tries again.
#[derive(Default)]
pub struct Lazy(RefCell<Option<Engine>>);

impl Lazy {
    fn engine(&self) -> Engine {
        let mut engine = self.0.borrow_mut();
        if engine.as_ref().is_some_and(|e| matches!(e.state(), State::Failed(_))) {
            *engine = None;
        }
        engine.get_or_insert_with(|| Engine::start(Arc::new(log))).clone()
    }
}

impl Calculator for Lazy {
    fn load(&self, xml: &str, equips: &[EquipRecord]) -> Result<Overview, String> {
        Ok(self.engine().load(xml, equips)?.0)
    }
    fn ask(&self, cmd: &str, args: Value) -> Result<Value, String> {
        Ok(self.engine().request(cmd, args)?.0)
    }
}

/// The build that is in the engine now.
struct Loaded {
    /// Changes whenever the build or its equipped items change.
    key: String,
    overview: Overview,
    source: String,
}

pub struct Server {
    calc: Box<dyn Calculator>,
    http: Arc<dyn Http>,
    trade: TradeClient,
    loaded: Option<Loaded>,
    /// Price index and when it was loaded.
    prices: Option<(i64, PriceIndex)>,
}

// ---------- Saved state ----------

fn read_store() -> Option<Stored> {
    // The hotkey is not used here and must stay as the user set it.
    Stored::parse(&fs::read_to_string(store_file()).ok()?, |_| true)
}

/// The saved state, only while the AI connection is on.
fn enabled_store() -> Result<Stored, String> {
    read_store().filter(|s| s.settings.mcp).ok_or_else(|| {
        "The AI connection is turned off. The player can turn it on in PoE2 Build Companion → AI connection (\"Allow AI assistants to read my build\").".into()
    })
}

/// Changes the newest state of the file; a running app takes the change over by itself.
fn change_store(change: impl FnOnce(&mut Stored) -> Result<(), String>) -> Result<(), String> {
    let mut stored = enabled_store()?;
    change(&mut stored)?;
    stored.save().map(drop)
}

/// The folder of the build in use, otherwise PoB's own folder.
fn builds_folder(stored: &Stored) -> PathBuf {
    match stored.build.as_ref().map(|b| &b.source) {
        Some(BuildSource::File { path, .. }) => Path::new(path).parent().unwrap_or(Path::new("")).into(),
        _ => builds_dir(crate::DOCUMENTS.get().map_or(Path::new(""), |d| d)),
    }
}

// ---------- Arguments ----------

/// A text argument; numbers are accepted as text, too.
fn text(v: &Value) -> String {
    v.as_str().map_or_else(|| v.to_string(), String::from)
}

/// A list argument; a single value counts as a list of one.
fn texts(v: &Value) -> Vec<String> {
    v.as_array().map_or_else(|| vec![text(v)], |list| list.iter().map(text).collect())
}

/// An optional text argument.
fn some_text(v: &Value) -> Option<&str> {
    v.as_str().map(str::trim).filter(|t| !t.is_empty())
}

fn item_text(args: &Value) -> Result<String, String> {
    let text = text(&args["item_text"]);
    let has = |start| text.lines().any(|l| l.starts_with(start));
    if has("Item Class:") && has("Rarity:") {
        Ok(text)
    } else {
        Err("This is not an item text. It must contain the \"Item Class:\" and \"Rarity:\" lines.".into())
    }
}

fn unreadable(e: serde_json::Error) -> String {
    format!("Path of Building sent an unreadable answer: {e}")
}

// ---------- Tools ----------

impl Server {
    pub fn new(calc: Box<dyn Calculator>, http: Arc<dyn Http>) -> Self {
        Server { calc, trade: TradeClient::new(http.clone()), http, loaded: None, prices: None }
    }

    /// The build as the app has it: the PoB file when there is one (always fresh), otherwise the stored code.
    fn current_build(&mut self) -> Result<&Loaded, String> {
        let b = enabled_store()?.build.ok_or("No build loaded in PoE2 Build Companion yet. Open the app and load your character first.")?;
        let (xml, mut key, source) = match &b.source {
            BuildSource::File { path, name } if Path::new(path).exists() => {
                let (xml, saved) = read_build_file(Path::new(path))?;
                (xml, format!("{path}|{saved}"), format!("Path of Building file \"{name}\""))
            }
            BuildSource::Ninja { character, .. } => (decode_build_code(&b.code)?, b.code, format!("poe.ninja character {character}")),
            _ => (decode_build_code(&b.code)?, b.code, "pasted build code".into()),
        };
        for e in &b.equips {
            key += &format!("|{}|{}", e.slot, e.item_text);
        }
        if self.loaded.as_ref().is_none_or(|l| l.key != key) {
            // If loading fails, the engine no longer has the old build.
            self.loaded = None;
            let overview = self.calc.load(&xml, &b.equips)?;
            self.loaded = Some(Loaded { key, overview, source });
        }
        self.loaded.as_ref().ok_or_else(|| "No build loaded.".into())
    }

    fn compare(&self, item_text: &str) -> Result<Comparison, String> {
        serde_json::from_value(self.calc.ask("compare", json!({"itemText": item_text}))?).map_err(unreadable)
    }

    fn evaluate_item(&mut self, args: &Value) -> Result<Value, String> {
        self.current_build()?;
        Ok(summary::comparison(&self.compare(&item_text(args)?)?))
    }

    fn get_target(&mut self) -> Result<Value, String> {
        let stored = enabled_store()?;
        let Some(t) = stored.target else {
            return Ok(json!({"target": null, "note": "No target build set. Use set_target_build with a Path of Building code or a link (pobb.in, pastebin, poe.ninja, a page with a PoB code)."}));
        };
        let build = parse_target_build(&decode_build_code(&t.code)?)?;
        let gear = if stored.build.is_some() { &self.current_build()?.overview.gear[..] } else { &[] };
        let mut target = json!({
            "name": t.name,
            "source": t.source,
            "setAt": t.imported_at,
            "class": build.class_name,
            "ascendancy": build.ascendancy,
            "level": build.level.map(|l| num(l, 0)),
        });
        put(&mut target, "link", t.link);
        Ok(json!({"target": target, "slots": target_progress(&build, gear)}))
    }

    fn set_target_build(&mut self, args: &Value) -> Result<Value, String> {
        let input = text(&args["code_or_link"]);
        let input = input.trim();
        let name = some_text(&args["name"]);
        let (target, build) = if looks_like_link(input) {
            let found = build_from_link(&clip(input, 2000), &*self.http)?;
            let (mut target, build) = make_target(&decode_build_code(&found.code)?, name, TargetSource::Link, Some(input))?;
            if name.is_none() {
                target.name = format!("{} · {}", target.name, found.origin);
            }
            (target, build)
        } else {
            let code = normalize_build_code(input).ok_or("This is neither a Path of Building code nor a link.")?;
            make_target(&decode_build_code(&code)?, name, TargetSource::Paste, None)?
        };
        let answer = json!({
            "set": true,
            "name": target.name,
            "class": build.class_name,
            "ascendancy": build.ascendancy,
            "level": build.level.map(|l| num(l, 0)),
            "slots": build.slots.iter().map(|s| &s.slot).collect::<Vec<_>>(),
        });
        change_store(|s| {
            s.target = Some(target);
            Ok(())
        })?;
        Ok(answer)
    }

    fn last_item_check(&mut self) -> Result<Value, String> {
        #[derive(Deserialize)]
        struct Last {
            text: String,
            at: String,
        }
        self.current_build()?;
        let last = fs::read_to_string(last_item_file()).ok().and_then(|t| serde_json::from_str::<Last>(&t).ok());
        let last = last.ok_or("No item checked yet. In game, hover over an item and press the item check hotkey of PoE2 Build Companion.")?;
        let mut answer = summary::comparison(&self.compare(&last.text)?);
        answer["checkedAt"] = last.at.into();
        Ok(answer)
    }

    fn what_if(&mut self, args: &Value) -> Result<Value, String> {
        #[derive(Deserialize)]
        struct Answer {
            applied: Vec<String>,
            unknown: Vec<String>,
            before: Stats,
            after: Stats,
        }
        self.current_build()?;
        let mods: Vec<_> = texts(&args["mods"]).into_iter().filter(|m| !m.trim().is_empty()).take(20).collect();
        if mods.is_empty() {
            return Err("Give at least one modifier line.".into());
        }
        let res: Answer = serde_json::from_value(self.calc.ask("whatIf", json!({"mods": mods}))?).map_err(unreadable)?;
        let mut answer = summary::change(&res.before, &res.after);
        answer["applied"] = json!(res.applied);
        put(&mut answer, "notUnderstood", Some(res.unknown).filter(|u| !u.is_empty()));
        Ok(answer)
    }

    /// The league of the build, otherwise the current challenge league.
    fn league(&self) -> Result<String, String> {
        match enabled_store()?.build.and_then(|b| b.league_name).filter(|l| !l.is_empty()) {
            Some(league) => Ok(league),
            None => Ok(fetch_leagues(&*self.http)?.swap_remove(0)),
        }
    }

    fn price_item(&mut self, args: &Value) -> Result<Value, String> {
        let league = self.league()?;
        let kept = self.prices.take().filter(|(at, p)| p.league == league && now_ms() - at <= prices::CACHE_MS);
        let (_, index) = self.prices.insert(match kept {
            Some(p) => p,
            None => (now_ms(), prices::price_index(&*self.http, &league)?),
        });
        let name = text(&args["name"]);
        let describe = |m: &PriceMatch, kind: &str| {
            let mut v = json!({"name": m.name, "kind": kind, "divine": num(m.divine, 3), "exalted": num(m.exalted, 1)});
            put(&mut v, "base", m.base_type.as_ref());
            put(&mut v, "change7dPct", m.change_7d.map(|c| num(c, 1)));
            put(&mut v, "listings", m.listing_count.map(|c| num(c, 0)));
            put(&mut v, "tradedVolumeDivine", m.volume_divine.map(|c| num(c, 1)));
            put(&mut v, "warning", m.warning.as_ref());
            v
        };
        let mut answer = if let Some(item) = index.exchange_item(&name) {
            // Without the check of the trade pairs, poe.ninja's price stays.
            let pairs = item.ninja_ref.as_ref().filter(|r| r.1 != "divine").and_then(|r| prices::fetch_pairs(&*self.http, &league, r).ok());
            match pairs {
                Some(p) => describe(&prices::check_pairs(item, &p, index.exalted_per_divine), "exchange item"),
                None => describe(item, "exchange item"),
            }
        } else {
            let variants: Vec<_> = index.unique(&name).into_iter().take(5).map(|m| describe(m, "unique")).collect();
            if variants.is_empty() {
                return Err(format!("poe.ninja has no price for \"{name}\" in {league}. Rare items have no fixed price – use search_upgrades or the trade site."));
            }
            json!({"variants": variants})
        };
        answer["exaltedPerDivine"] = num(index.exalted_per_divine, 2);
        answer["league"] = league.into();
        Ok(answer)
    }

    fn equip_item(&mut self, args: &Value) -> Result<Value, String> {
        self.current_build()?;
        let text = item_text(args)?;
        let res = self.compare(&text)?;
        let slots: Vec<_> = res.slots.iter().map(|s| s.slot.as_str()).collect();
        let slot = match (some_text(&args["slot"]), &slots[..]) {
            (_, []) => return Err("This item does not go into any of the equipment slots.".into()),
            (Some(slot), _) => slot,
            (None, [only]) => only,
            _ => return Err(format!("This item fits {} – say which slot.", slots.join(" and "))),
        };
        let there = res.slots.iter().find(|s| s.slot == slot).ok_or_else(|| format!("This item does not fit {slot}. It fits: {}.", slots.join(", ")))?;
        let record = EquipRecord { slot: slot.into(), item_text: text, name: title(&res.item).into(), at: now_iso() };
        change_store(|s| {
            let equips = &mut s.build.as_mut().ok_or("No build loaded.")?.equips;
            equips.retain(|e| e.slot != slot);
            equips.push(record);
            equips.drain(..equips.len().saturating_sub(MAX_EQUIPS));
            Ok(())
        })?;
        let mut answer = summary::change(&res.before, &there.after);
        answer["equipped"] = title(&res.item).into();
        answer["slot"] = slot.into();
        answer["replaced"] = json!(there.replaces);
        Ok(answer)
    }

    fn use_build(&mut self, args: &Value) -> Result<Value, String> {
        let name = text(&args["name"]);
        let want = name.trim().to_lowercase();
        let files = list_build_files(&builds_folder(&enabled_store()?));
        let found = files.iter().find(|f| f.name.to_lowercase() == want).or_else(|| files.iter().find(|f| f.name.to_lowercase().contains(&want)));
        let file = found.ok_or_else(|| {
            let all: Vec<_> = files.iter().map(|f| f.name.as_str()).collect();
            format!("No saved build called \"{name}\". Saved builds: {}.", if all.is_empty() { "none".into() } else { all.join(", ") })
        })?;
        let (xml, saved) = read_build_file(&file.path)?;
        let code = normalize_build_code(&encode_build_code(&xml)).ok_or("This build file is too large.")?;
        change_store(|s| {
            s.build = Some(StoredBuild {
                code,
                source: BuildSource::File { path: file.path.to_string_lossy().into_owned(), name: file.name.clone() },
                imported_at: now_iso(),
                snapshot_at: Some(iso(saved)),
                league_name: None,
                equips: Vec::new(),
            });
            Ok(())
        })?;
        let o = &self.current_build()?.overview;
        Ok(json!({
            "using": file.name,
            "class": o.ascendancy.as_ref().or(o.class_name.as_ref()),
            "level": o.level.map(|l| num(l, 0)),
            "mainSkill": o.main_skill,
        }))
    }

    fn search_upgrades(&mut self, args: &Value) -> Result<Value, String> {
        self.current_build()?;
        let slots: Vec<_> = texts(&args["slots"]).into_iter().filter(|s| UPGRADE_SLOTS.contains(&s.as_str())).collect();
        if slots.is_empty() {
            return Err(format!("Pick slots from: {}.", UPGRADE_SLOTS.join(", ")));
        }
        if slots.len() > 3 {
            return Err("At most 3 slots per call – the trade site allows only a few searches per minute.".into());
        }
        let budget = text(&args["budget"]).trim().parse().ok().filter(|b: &f64| *b > 0.0 && b.is_finite()).ok_or("The budget must be more than 0.")?;
        let req = UpgradeRequest {
            budget,
            currency: if args["currency"] == "exalted" { "exalted" } else { "divine" }.into(),
            slots,
            dps_weight: args["damage_weight"].as_f64().map_or(0.5, |w| w.clamp(0.0, 1.0)),
            instant_only: args["instant_buyout_only"] != false,
            worn_minimum: false,
        };
        let league = self.league()?;
        let rates = fetch_currency_rates(&league, &*self.http)?;
        let gear = self.loaded.as_ref().map(|l| &l.overview.gear[..]).unwrap_or_default();
        let mut deps = UpgradeDeps {
            engine: &|cmd, args| self.calc.ask(cmd, args),
            trade: &mut self.trade,
            rates: &rates,
            league: &league,
            cancelled: &|| false,
            on_progress: &|_| (),
            on_slot_done: &|_| (),
        };
        let results = run_upgrade_search(&req, gear, &mut deps).map_err(|e| match e {
            SearchError::RateLimit { wait_ms, .. } => {
                format!("The trade site's search limit is reached – try again in about {} min.", wait_ms.div_ceil(60_000))
            }
            other => other.to_string(),
        })?;
        let slot = |r: &UpgradeSlotResult| {
            let mut v = json!({
                "slot": r.slot,
                "current": r.current,
                "listingsFound": r.total,
                "calculated": r.evaluated,
                "best": r.candidates.iter().map(summary::candidate).collect::<Vec<_>>(),
            });
            put(&mut v, "error", r.error.as_ref());
            put(&mut v, "tradeSearch", r.trade_url.as_ref());
            v
        };
        Ok(json!({
            "league": league,
            "budget": format!("{} {}", req.budget, req.currency),
            "exaltedPerDivine": num(rates.exalted_per_divine, 2),
            "slots": results.iter().map(slot).collect::<Vec<_>>(),
        }))
    }
}

fn list_builds() -> Result<Value, String> {
    let stored = enabled_store()?;
    let folder = builds_folder(&stored);
    let in_use = |path: &Path| matches!(stored.build.as_ref().map(|b| &b.source), Some(BuildSource::File { path: p, .. }) if Path::new(p) == path);
    let build = |f: &engine::pobfile::PobBuildFile| {
        let mut v = json!({"name": f.name, "class": f.class_name, "level": f.level.map(|l| num(l, 0)), "saved": iso(f.mtime)});
        put(&mut v, "inUse", in_use(&f.path).then_some(true));
        v
    };
    Ok(json!({"folder": folder, "builds": list_build_files(&folder).iter().map(build).collect::<Vec<_>>()}))
}

pub fn tools() -> Vec<Tool<Server>> {
    type Run = fn(&mut Server, &Value) -> Result<Value, String>;
    let tool = |name, title, description, properties: Value, required: &[&str], run: Run| {
        let mut input_schema = json!({"type": "object", "properties": properties, "additionalProperties": false});
        put(&mut input_schema, "required", Some(required).filter(|r| !r.is_empty()));
        Tool { name, title, description, input_schema, writes: false, run }
    };
    let writes = |t: Tool<Server>| Tool { writes: true, ..t };
    let item = json!({"type": "string", "description": "The item text, starting with \"Item Class:\" and \"Rarity:\"."});
    vec![
        tool(
            "get_character",
            "Character and gear",
            "The player's Path of Exile 2 character as loaded in PoE2 Build Companion: class, ascendancy, level, main skill, every equipped item with its mods, jewels, skill gems and supports, ascendancy and keystone passives.",
            json!({}),
            &[],
            |s, _| s.current_build().map(|b| summary::character(&b.overview, &b.source)),
        ),
        tool(
            "get_stats",
            "Calculated stats",
            "Stats Path of Building calculates for the character: life, energy shield, mana, spirit, evasion, resistances, maximum hits taken, effective health pool, attributes and requirements, DPS of the main skill and the strongest other skills. \
             The strongest skills also have basicDamage (hits of one projectile, without ailments, charges and Rage) and advancedDamage (hits, ailments and all other damage, with maximum charges and Rage).",
            json!({}),
            &[],
            |s, _| s.current_build().map(|b| summary::stats(&b.overview)),
        ),
        tool(
            "evaluate_item",
            "Evaluate an item",
            "Lets Path of Building compare an item with what the character wears: DPS and effective health change in % for each slot it fits, plus the changed stats (resistances, attributes, life …). Pass the item text as copied in game (Ctrl+C or Ctrl+Alt+C) or from the trade site. \
             Each slot also has basicDamage (hits of one projectile, without ailments, charges and Rage) and advancedDamage (hits, ailments and all other damage, with maximum charges and Rage), before and after.",
            json!({"item_text": item}),
            &["item_text"],
            Server::evaluate_item,
        ),
        tool(
            "get_target",
            "Target build and progress",
            "The build the player follows (set in PoE2 Build Companion, e.g. from a guide) and, slot by slot, which of the target item's stats the player's worn item already has and which are missing. Returns null fields if no target is set.",
            json!({}),
            &[],
            |s, _| s.get_target(),
        ),
        writes(tool(
            "set_target_build",
            "Set the target build",
            "Sets the build the player follows in PoE2 Build Companion – replaces the current target. Pass a Path of Building code, or a link: pobb.in, pastebin, a poe.ninja character, or a guide page that contains a PoB code. \
             Pages behind bot checks (e.g. some guide sites) cannot be read – then ask the player for the PoB code. Ask the player before replacing an existing target.",
            json!({
                "code_or_link": {"type": "string", "description": "A Path of Building (PoE2) code, or a link to one."},
                "name": {"type": "string", "description": "Optional name to show, e.g. the guide title."},
            }),
            &["code_or_link"],
            Server::set_target_build,
        )),
        tool(
            "get_skill_details",
            "Skill details",
            "All numbers Path of Building calculates for one damaging skill (hit, crit, speed, projectiles, area …) and its support gems. Without a name: the main skill.",
            json!({"skill": {"type": "string", "description": "Skill name, e.g. \"Ice Shot\". Optional."}}),
            &[],
            |s, args| summary::skill_details(&s.current_build()?.overview, args["skill"].as_str()),
        ),
        tool(
            "get_defence_details",
            "Defence details",
            "Every defensive and recovery number Path of Building calculates: resistances and maximum hit per element, life, energy shield, evasion, deflection, armour, block, regeneration, leech, recharge, movement speed.",
            json!({}),
            &[],
            |s, _| s.current_build().map(|b| summary::defence(&b.overview)),
        ),
        tool(
            "get_last_item_check",
            "Last checked item",
            "The item the player last checked in game with the item check hotkey, compared with the worn gear by Path of Building (DPS and EHP change per slot). Use it when the player asks about \"this item\" or \"the item I just found\".",
            json!({}),
            &[],
            |s, _| s.last_item_check(),
        ),
        tool(
            "what_if",
            "What if …",
            "Lets Path of Building calculate the build with extra modifiers, without changing it – e.g. \"+30% to Chaos Resistance\", \"+1 to Level of all Projectile Skills\", \"+50 to Spirit\", \"20% increased Attack Speed\". \
             Returns the change in DPS and EHP and every stat that moved. Lines PoB does not understand are listed and not applied.",
            json!({"mods": {"type": "array", "items": {"type": "string"}, "description": "Modifier lines as they appear on items."}}),
            &["mods"],
            Server::what_if,
        ),
        tool(
            "price_item",
            "Price on poe.ninja",
            "poe.ninja price of currency, runes, omens, essences, other exchange items or a unique, in the player's league – with the check of all trade pairs (thin markets get a warning or the lower price).",
            json!({"name": {"type": "string", "description": "Item name, e.g. \"Divine Orb\", \"Omen of Whittling\", \"Headhunter\"."}}),
            &["name"],
            Server::price_item,
        ),
        writes(tool(
            "equip_item",
            "Equip an item in the build",
            "Puts an item into the build in PoE2 Build Companion (like its \"Equip in my build\"), so further questions use it – e.g. to try several upgrades one after another. Only the app's copy changes, not the game or the PoB file; the next import or \"Reset\" in the app undoes it. Ask the player first.",
            json!({"item_text": item, "slot": {"type": "string", "description": "Slot, e.g. \"Ring 2\". Needed when the item fits more than one slot."}}),
            &["item_text"],
            Server::equip_item,
        )),
        tool(
            "list_builds",
            "Saved PoB builds",
            "The builds saved in Path of Building 2 on this computer (name, class, level, last saved) and which one PoE2 Build Companion uses.",
            json!({}),
            &[],
            |_, _| list_builds(),
        ),
        writes(tool(
            "use_build",
            "Switch to another saved build",
            "Makes PoE2 Build Companion use another build saved in Path of Building 2 (see list_builds) – e.g. a bossing setup. Every save in PoB then reloads it. Ask the player first.",
            json!({"name": {"type": "string", "description": "Build name as list_builds shows it."}}),
            &["name"],
            Server::use_build,
        )),
        tool(
            "search_upgrades",
            "Search the trade site for upgrades",
            "Searches the official trade site (anonymously) for items within a budget that beat the worn gear, and lets Path of Building calculate every listing. Returns the best listings per slot with price, DPS/EHP change and a link – buying stays with the player. \
             Takes about 10–30 s per slot; the trade site allows only a few searches per minute, so search at most 3 slots per call and wait a few minutes between big runs.",
            json!({
                "slots": {"type": "array", "items": {"type": "string", "enum": UPGRADE_SLOTS}, "description": "Slots to search, at most 3."},
                "budget": {"type": "number", "description": "Budget per item."},
                "currency": {"type": "string", "enum": ["divine", "exalted"], "description": "Currency of the budget (default divine)."},
                "damage_weight": {"type": "number", "description": "How much damage counts vs. defence, 0–1 (default 0.5)."},
                "instant_buyout_only": {"type": "boolean", "description": "Only listings with instant buyout (default true)."},
            }),
            &["slots", "budget"],
            Server::search_upgrades,
        ),
    ]
}

#[cfg(test)]
mod tests;
