//! Creating a target build from PoB XML, and the progress of the player's gear towards it.
use crate::targets::{fit_count, fit_for_slot, parse_target_build};
use base::{
    buildcode::{encode_build_code, normalize_build_code},
    types::{GearSlot, StoredTarget, TargetBuild, TargetSlot, TargetSource},
    util::{clip, now_iso},
};
use serde_json::{json, Value};

pub fn target_name(b: &TargetBuild) -> String {
    let class = b.ascendancy.clone().or(b.class_name.clone());
    let parts: Vec<_> = [class, b.level.map(|l| format!("level {l}"))].into_iter().flatten().collect();
    if parts.is_empty() {
        "Target build".into()
    } else {
        parts.join(" ")
    }
}

/// Checks the build and makes the stored form. Errors are texts for the user.
pub fn make_target(xml: &str, name: Option<&str>, source: TargetSource, link: Option<&str>) -> Result<(StoredTarget, TargetBuild), String> {
    let build = parse_target_build(xml)?;
    if build.slots.is_empty() {
        return Err("This build has no equipment to compare with. Use a build that has items, e.g. from a guide.".into());
    }
    let code = normalize_build_code(&encode_build_code(xml)).ok_or("This build is too large.")?;
    let target = StoredTarget {
        code,
        name: clip(&name.map_or_else(|| target_name(&build), String::from), 200),
        source,
        link: link.filter(|l| !l.is_empty()).map(|l| clip(l, 500)),
        imported_at: now_iso(),
    };
    Ok((target, build))
}

/// The player's gear against the target, slot by slot (what the AI and the progress card show).
pub fn target_progress(build: &TargetBuild, gear: &[GearSlot]) -> Value {
    let row = |t: &TargetSlot| {
        let worn = gear.iter().filter(|g| g.slot == t.slot).find_map(|g| g.item.as_ref());
        let fit = worn.and_then(|w| fit_for_slot(build, &t.slot, w));
        let missing: Vec<_> = fit.as_ref().map_or(&t.wanted, |f| &f.missing).iter().filter(|w| !w.minor).map(|w| &w.label).collect();
        let (have, total) = fit.as_ref().map_or((0, missing.len()), fit_count);
        let wanted: Vec<_> = t
            .wanted
            .iter()
            .map(|w| {
                let value = w.value.map(|v| format!(" (guide: {v})")).unwrap_or_default();
                format!("{}{value}{}", w.label, if w.minor { " – minor" } else { "" })
            })
            .collect();
        json!({
            "slot": t.slot,
            "target": if t.unique { format!("{} (unique)", t.name) } else { format!("{}, {}", t.name, t.base) },
            "wanted": wanted,
            "worn": worn.map(|w| w.title.as_ref().unwrap_or(&w.name)),
            "matches": format!("{have} of {total}"),
            "missing": missing,
        })
    };
    build.slots.iter().filter(|t| !t.wanted.is_empty()).map(row).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use base::{buildcode::decode_build_code, types::ItemInfo};

    #[test]
    fn makes_the_stored_target_and_shows_what_the_worn_gear_misses() {
        let xml = decode_build_code(include_str!("../../../test/fixtures/deadeye.code")).unwrap();
        let (target, build) = make_target(&xml, None, TargetSource::Link, Some("https://pobb.in/AbC123")).unwrap();
        assert_eq!((target.source, target.link.as_deref()), (TargetSource::Link, Some("https://pobb.in/AbC123")));
        assert!(target.name.starts_with("Deadeye level "));
        let slot = build.slots.iter().find(|s| !s.unique && s.wanted.len() > 1).unwrap();
        let worn = ItemInfo { name: "Bare, Thing".into(), title: Some("Bare".into()), base: "Thing".into(), ..Default::default() };
        let rows = target_progress(&build, &[GearSlot { slot: slot.slot.clone(), set: None, item: Some(worn) }]);
        let rows = rows.as_array().unwrap();
        let row = rows.iter().find(|r| r["slot"] == slot.slot.as_str()).unwrap();
        assert_eq!(row["worn"], "Bare");
        assert!(row["matches"].as_str().unwrap().starts_with("0 of "));
        assert!(!row["missing"].as_array().unwrap().is_empty());
        // Slots without worn item still list what the target wants.
        assert!(rows.iter().filter(|r| r["worn"].is_null()).all(|r| r["missing"].is_array() && !r["wanted"].as_array().unwrap().is_empty()));
    }

    #[test]
    fn refuses_a_build_without_items() {
        assert!(make_target("<PathOfBuilding2/>", None, TargetSource::Paste, None).unwrap_err().contains("no equipment"));
        assert_eq!(target_name(&TargetBuild::default()), "Target build");
    }
}
