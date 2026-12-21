//! Turns an item from the trade site's fetch response (/api/trade2/fetch) into Path of Building item text,
//! so PoB can calculate it like an item copied in game.
//!
//! Ported from Path of Building PoE2 (src/Classes/TradeQueryRequests.lua, fetch callback; MIT, © David Gowor)
//! – same lines and order. One addition: fractured, crafted and desecrated mods are kept (with PoB's own
//! {fractured}/{crafted} tags) instead of being dropped, so such items are not undervalued.
use serde_json::Value;

/// Removes the trade site's markup: "[EnergyShield|Energy Shield]" → "Energy Shield", "[Life]" → "Life".
pub fn escape_ggg(text: &str) -> String {
    let t = re!(r"<[^>]+>\{([^}]+)\}").replace_all(text, "$1");
    let t = re!(r"\[([^|\]]+)\]").replace_all(&t, "$1");
    re!(r"\[[^|\]]+\|([^|\]]+)\]").replace_all(&t, "$1").into_owned()
}

fn list<'a>(item: &'a Value, key: &str) -> &'a [Value] {
    item[key].as_array().map_or(&[], |a| a)
}

/// First value of a property or requirement; none if empty.
fn value_of<'a>(item: &'a Value, key: &str, name: &str) -> Option<&'a str> {
    let p = list(item, key).iter().find(|p| p["name"].as_str().is_some_and(|n| escape_ggg(n) == name))?;
    p["values"][0][0].as_str().filter(|v| !v.is_empty())
}

/// A mod is a text, or an object with description and flags.
fn mod_line(m: &Value, tags: &str) -> String {
    let mut line = tags.to_string();
    for (flag, on) in m["flags"].as_object().into_iter().flatten() {
        if on == &Value::Bool(true) {
            line += &format!("{{{flag}}}");
        }
    }
    line + &escape_ggg(m.as_str().or(m["description"].as_str()).unwrap_or_default())
}

/// None if the listing has no readable item.
pub fn trade_item_to_pob(item: &Value) -> Option<String> {
    let mut lines = vec![format!("Rarity: {}", item["rarity"].as_str().unwrap_or("Rare"))];
    // Rares: name + base; magic items: the full magic name is in typeLine and name is empty.
    lines.extend(item["name"].as_str().filter(|n| !n.is_empty()).map(String::from));
    lines.push(item["typeLine"].as_str()?.into());

    let prop = |name| value_of(item, "properties", name);
    let mut add = |label: &str, value: Option<&str>| lines.extend(value.map(|v| format!("{label}: {v}")));
    add("Charm Slots", prop("Charm Slots"));
    add("Spirit", prop("Spirit"));
    add("Armour", prop("Armour"));
    add("Evasion", prop("Evasion Rating"));
    add("Energy Shield", prop("Energy Shield"));
    add("Item Level", item["ilvl"].as_i64().filter(|l| *l != 0).map(|l| l.to_string()).as_deref());
    add("Quality", prop("Quality").map(|q| q.strip_prefix('+').unwrap_or(q)).map(|q| q.strip_suffix('%').unwrap_or(q)));
    let sockets = vec!["S"; list(item, "sockets").len()].join(" ");
    add("Sockets", Some(sockets.as_str()).filter(|s| !s.is_empty()));
    add("LevelReq", value_of(item, "requirements", "Level"));
    add("Radius", prop("Radius"));
    add("Limited to", prop("Limited to"));

    let implicits: usize = ["enchantMods", "runeMods", "implicitMods"].iter().map(|k| list(item, k).len()).sum();
    lines.push(format!("Implicits: {implicits}"));
    for (key, tags) in [
        ("enchantMods", "{enchant}"),
        ("runeMods", "{enchant}{rune}"),
        ("implicitMods", ""),
        ("fracturedMods", "{fractured}"),
        ("explicitMods", ""),
        ("desecratedMods", ""),
        ("craftedMods", "{crafted}"),
    ] {
        lines.extend(list(item, key).iter().map(|m| mod_line(m, tags)));
    }

    let is = |key: &str| item[key] == Value::Bool(true);
    let twice = is("doubleCorrupted");
    for (on, mark) in [
        (is("mirrored"), "Mirrored"),
        (twice, "Twice Corrupted"),
        (is("corrupted") && !twice, "Corrupted"),
        (is("sanctified"), "Sanctified"),
    ] {
        if on {
            lines.push(mark.into());
        }
    }
    Some(lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Three real boots listings from the trade site (account data removed).
    fn text(i: usize) -> String {
        let listings: Value = serde_json::from_str(include_str!("../../../test/fixtures/trade-boots.json")).unwrap();
        trade_item_to_pob(&listings[i]["item"]).unwrap()
    }

    #[test]
    fn writes_rarity_name_base_properties_and_mods() {
        let text = text(0);
        assert!(text.starts_with("Rarity: Rare\nBeast Span\nWanderer Shoes\n"));
        for part in
            ["Evasion: 122", "Energy Shield: 37", "Item Level: 79", "LevelReq: 65", "Implicits: 0", "30% increased Movement Speed", "+84 to maximum Life"]
        {
            assert!(text.lines().any(|l| l == part), "{part}\n{text}");
        }
    }

    #[test]
    fn marks_socketed_runes_as_enchant_rune_lines_and_keeps_the_corruption() {
        let runes = text(1);
        for part in ["Sockets: S", "Implicits: 2", "{enchant}{rune}5% increased Movement Speed"] {
            assert!(runes.contains(part), "{part}\n{runes}");
        }
        let corrupted = text(2);
        assert!(corrupted.contains("Quality: 20\n") && corrupted.ends_with("Corrupted"));
    }

    #[test]
    fn removes_the_trade_site_markup_from_mod_texts() {
        assert_eq!(escape_ggg("[Evasion|Evasion Rating]"), "Evasion Rating");
        assert_eq!(escape_ggg("+10 to [Strength]"), "+10 to Strength");
    }

    #[test]
    fn reads_mods_as_texts_or_objects_and_skips_listings_without_item() {
        let mods = json!(["+1 to [Life]", { "description": "x", "flags": { "desecrated": true, "other": false } }]);
        let item = json!({ "typeLine": "Ring", "craftedMods": mods });
        assert_eq!(trade_item_to_pob(&item).unwrap(), "Rarity: Rare\nRing\nImplicits: 0\n{crafted}+1 to Life\n{crafted}{desecrated}x");
        assert_eq!(trade_item_to_pob(&Value::Null), None);
    }
}
