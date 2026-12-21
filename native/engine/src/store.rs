//! Saved state: loot-helper.json in %APPDATA%\PoE2 Loot Helper.
//! The AI connection (a second process) writes the same file; the app takes such changes over.
use base::{
    buildcode::normalize_build_code,
    types::{is_false, BuildSource, EquipRecord, NinjaCharacter, StoredBuild, StoredTarget, TargetSource},
    util::clip,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::{fs, path::{Path, PathBuf}};

pub const MAX_ITEM_TEXT: usize = 20_000;
pub const MAX_EQUIPS: usize = 30;
pub const DEFAULT_HOTKEY: &str = "Alt+D";

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Position {
    pub x: f64,
    pub y: f64,
}

/// What the user chose on the Upgrades page.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UpgradeForm {
    pub budget: f64,
    pub currency: String,
    pub dps_weight: f64,
    pub instant_only: bool,
    pub worn_minimum: bool,
    /// None: all slots without a unique item.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slots: Option<Vec<String>>,
}

impl Default for UpgradeForm {
    fn default() -> Self {
        UpgradeForm { budget: 2.0, currency: "divine".into(), dps_weight: 0.5, instant_only: true, worn_minimum: false, slots: None }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ninja: Option<NinjaCharacter>,
    /// Item check hotkey, e.g. "Alt+D".
    pub hotkey: String,
    /// Where the user left the overlay.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub overlay_position: Option<Position>,
    /// true: the overlay stays open at its saved place; otherwise it appears beside the item and closes
    /// when the mouse leaves.
    #[serde(skip_serializing_if = "is_false")]
    pub overlay_stays: bool,
    /// Optional AI connection: the MCP server answers only while this is on.
    #[serde(skip_serializing_if = "is_false")]
    pub mcp: bool,
    pub upgrades: UpgradeForm,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { ninja: None, hotkey: DEFAULT_HOTKEY.into(), overlay_position: None, overlay_stays: false, mcp: false, upgrades: UpgradeForm::default() }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Stored {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub build: Option<StoredBuild>,
    /// The build the player follows (e.g. from a guide).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<StoredTarget>,
    pub settings: Settings,
}

/// %APPDATA%\PoE2 Loot Helper; tests use LOOT_HELPER_DATA.
pub fn data_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("LOOT_HELPER_DATA") {
        return d.into();
    }
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("PoE2 Loot Helper")
}

pub fn store_file() -> PathBuf {
    data_dir().join("loot-helper.json")
}

/// The app had another name up to version 0.2.6: takes over the data from its folder, which stays as it is.
pub fn take_over_old_data() {
    if let Some(data) = std::env::var_os("APPDATA").filter(|_| std::env::var_os("LOOT_HELPER_DATA").is_none()) {
        copy_old_data(&Path::new(&data).join("PoE2 Build Companion"), &data_dir());
    }
}

fn copy_old_data(old: &Path, new: &Path) {
    if new.join("loot-helper.json").exists() || !old.join("companion.json").is_file() || std::fs::create_dir_all(new).is_err() {
        return;
    }
    // The settings come last: if something stops the copy, the next start tries it again.
    for (from, to) in [("theme.json", "theme.json"), ("last-item.json", "last-item.json"), ("companion.json", "loot-helper.json")] {
        // An unfinished copy must not look like the settings.
        let part = new.join(format!("{to}.part"));
        if old.join(from).is_file() && std::fs::copy(old.join(from), &part).is_ok() {
            let _ = std::fs::rename(&part, new.join(to));
        }
    }
}

/// The item of the last check, for the AI connection.
pub fn last_item_file() -> PathBuf {
    data_dir().join("last-item.json")
}

fn valid_league(league: &str) -> bool {
    !league.is_empty() && league.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn read<T: serde::de::DeserializeOwned>(v: Option<&Value>) -> Option<T> {
    serde_json::from_value(v?.clone()).ok()
}

fn clean_build(v: Option<&Value>) -> Option<StoredBuild> {
    let mut v = v?.clone();
    // One damaged entry must not lose the whole build.
    if let Some(list) = v.get_mut("equips") {
        let fine = |e: &Value| read::<EquipRecord>(Some(e)).is_some_and(|e| e.item_text.len() <= MAX_ITEM_TEXT);
        *list = Value::Array(list.as_array().into_iter().flatten().filter(|e| fine(e)).cloned().collect());
    }
    if read::<BuildSource>(v.get("source")).is_none() {
        v["source"] = serde_json::json!({"kind": "paste"});
    }
    let mut b: StoredBuild = read(Some(&v))?;
    b.code = normalize_build_code(&b.code)?;
    let bad = match &b.source {
        BuildSource::Ninja { league, account, character } => !valid_league(league) || account.is_empty() || character.is_empty(),
        BuildSource::File { path, .. } => !path.to_lowercase().ends_with(".xml"),
        BuildSource::Paste => false,
    };
    if bad {
        b.source = BuildSource::Paste;
    }
    let extra = b.equips.len().saturating_sub(MAX_EQUIPS);
    b.equips.drain(..extra);
    Some(b)
}

fn clean_target(v: Option<&Value>) -> Option<StoredTarget> {
    let mut t: StoredTarget = read(v)?;
    t.code = normalize_build_code(&t.code)?;
    t.name = clip(&t.name, 200);
    if t.source != TargetSource::Link {
        t.link = None;
    }
    Some(t)
}

fn clean_settings(v: Option<&Value>, valid_hotkey: impl Fn(&str) -> bool) -> Settings {
    let empty = Map::new();
    let m = v.and_then(Value::as_object).unwrap_or(&empty);
    let d = Settings::default();
    let mut s = Settings {
        ninja: read::<NinjaCharacter>(m.get("ninja")).filter(|n| valid_league(&n.league) && !n.account.is_empty() && !n.character.is_empty()),
        hotkey: read::<String>(m.get("hotkey")).filter(|h| valid_hotkey(h)).unwrap_or(d.hotkey),
        overlay_position: read(m.get("overlayPosition")),
        overlay_stays: read(m.get("overlayStays")).unwrap_or(false),
        mcp: read(m.get("mcp")).unwrap_or(false),
        upgrades: read(m.get("upgrades")).unwrap_or(d.upgrades),
    };
    let u = &mut s.upgrades;
    if !(u.budget > 0.0 && u.budget <= 100_000.0) {
        u.budget = 2.0;
    }
    if u.currency != "exalted" {
        u.currency = "divine".into();
    }
    u.dps_weight = if u.dps_weight.is_finite() { u.dps_weight.clamp(0.0, 1.0) } else { 0.5 };
    s
}

impl Stored {
    /// Reads the text of loot-helper.json; damaged parts are left out.
    pub fn parse(text: &str, valid_hotkey: impl Fn(&str) -> bool) -> Option<Self> {
        let v: Value = serde_json::from_str(text).ok()?;
        Some(Stored { build: clean_build(v.get("build")), target: clean_target(v.get("target")), settings: clean_settings(v.get("settings"), valid_hotkey) })
    }

    /// Writes to a temporary file first, so a crash never leaves a half-written file. Returns the text.
    pub fn save(&self) -> Result<String, String> {
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        write_file(&store_file(), &text)?;
        Ok(text)
    }
}

pub fn write_file(file: &std::path::Path, text: &str) -> Result<(), String> {
    let write = || {
        fs::create_dir_all(file.parent().unwrap_or(file))?;
        // The app and the AI connection may save at the same time.
        let tmp = file.with_extension(format!("{}.tmp", std::process::id()));
        fs::write(&tmp, text)?;
        fs::rename(&tmp, file)
    };
    write().map_err(|e: std::io::Error| format!("{} could not be saved: {e}", file.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(build: &str, settings: &str) -> String {
        format!(r#"{{"build":{build},"settings":{settings}}}"#)
    }
    fn code() -> String {
        "A".repeat(120)
    }

    #[test]
    fn takes_over_the_data_of_the_app_with_its_old_name_once() {
        let dir = std::env::temp_dir().join(format!("loot-helper-test-old-{}", std::process::id()));
        let (old, new) = (dir.join("old"), dir.join("new"));
        std::fs::create_dir_all(&old).unwrap();
        copy_old_data(&old, &new);
        assert!(!new.exists());
        std::fs::write(old.join("companion.json"), "1").unwrap();
        std::fs::write(old.join("theme.json"), "look").unwrap();
        copy_old_data(&old, &new);
        let read = |p: PathBuf| std::fs::read_to_string(p).unwrap();
        assert_eq!((read(new.join("loot-helper.json")), read(new.join("theme.json"))), ("1".into(), "look".into()));
        // The new data stays, and so does the old folder.
        std::fs::write(new.join("loot-helper.json"), "2").unwrap();
        copy_old_data(&old, &new);
        assert_eq!((read(new.join("loot-helper.json")), read(old.join("companion.json"))), ("2".into(), "1".into()));
        assert_eq!(std::fs::read_dir(&new).unwrap().count(), 2);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn reads_the_file_of_the_older_version() {
        let b = format!(r#"{{"code":"{}","source":{{"kind":"ninja","account":"A-1","character":"C","league":"forbiddenrites"}},"importedAt":"2026-12-01T00:00:00Z","snapshotAt":"x","leagueName":"Forbidden Rites","equips":[{{"slot":"Belt","itemText":"t","name":"n","at":"y"}},{{"slot":1}}]}}"#, code());
        let s = Stored::parse(&text(&b, r#"{"hotkey":"Alt+D","overlayPosition":{"x":10,"y":20},"mcp":true}"#), |_| true).unwrap();
        let build = s.build.clone().unwrap();
        assert_eq!((build.equips.len(), build.league_name.as_deref()), (1, Some("Forbidden Rites")));
        assert!(s.settings.mcp && s.settings.overlay_position == Some(Position { x: 10.0, y: 20.0 }) && s.settings.upgrades == UpgradeForm::default());
        let again = Stored::parse(&serde_json::to_string(&s).unwrap(), |_| true).unwrap();
        assert_eq!(again, s);
    }

    #[test]
    fn damaged_parts_do_not_lose_the_rest() {
        let b = format!(r#"{{"code":"{}","source":{{"kind":"file","path":"C:\\evil.exe","name":"x"}},"importedAt":"t"}}"#, code());
        let s = Stored::parse(&text(&b, r#"{"hotkey":"C","ninja":{"account":"a","character":"b","league":"../x"},"upgrades":{"budget":-1,"dpsWeight":7}}"#), |h| h != "C").unwrap();
        assert_eq!(s.build.unwrap().source, BuildSource::Paste);
        assert_eq!((s.settings.hotkey.as_str(), s.settings.ninja, s.settings.upgrades.budget, s.settings.upgrades.dps_weight), (DEFAULT_HOTKEY, None, 2.0, 1.0));
        assert_eq!(Stored::parse(&text(r#"{"code":"short"}"#, "5"), |_| true).unwrap(), Stored::default());
        assert_eq!(Stored::parse("{", |_| true), None);
    }
}
