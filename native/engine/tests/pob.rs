//! The real Path of Building with a real build. One test, because loading PoB takes a few seconds.
use base::{buildcode::decode_build_code, types::*};
use engine::Engine;
use serde_json::json;
use std::sync::Arc;

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= b.abs() * 1e-6 + 0.01
}

#[test]
fn calculates_like_path_of_building() {
    let engine = Engine::start(Arc::new(|l| println!("{l}")));
    let xml = decode_build_code(include_str!("../../fixtures/deadeye.code")).unwrap();
    let (ov, _) = engine.load(&xml, &[]).unwrap();
    // The numbers Path of Building gives for this build.
    assert!(near(ov.stats.get("Life"), 1607.0) && near(ov.stats.get("TotalEHP"), 5071.266) && near(ov.stats.get("CombinedDPS"), 84827.644), "{:?}", ov.stats);

    let skill = ov.skills.iter().find(|s| s.main).unwrap();
    let d = skill.damage.clone().unwrap();
    println!("{} {d:?} (as set in the build: {})", skill.name, skill.dps);
    assert!(d.basic > 0.0 && d.basic <= skill.dps + 1.0 && d.advanced >= skill.dps - 1.0);
    assert!(near(d.parts.iter().map(|p| p.dps).sum::<f64>(), d.advanced));

    // The worn ring against itself: no change, in no reading.
    let ring = ov.worn("Ring 1").unwrap().raw.clone();
    let (cmp, ms) = engine.compare(&ring).unwrap();
    println!("compare {ms} ms");
    let same = cmp.slots.iter().find(|s| s.slot == "Ring 1").unwrap();
    let (before, after) = (cmp.damage.clone().unwrap(), same.damage.clone().unwrap());
    assert!(near(same.after.get("CombinedDPS"), cmp.before.get("CombinedDPS")) && near(before.basic, after.basic) && near(before.advanced, after.advanced));
    assert!(near(before.advanced, d.advanced) && near(before.basic, d.basic));

    // The options of the build are as before.
    let again = engine.request::<Overview>("overview", json!({})).unwrap().0;
    assert_eq!(again, ov);

    let part = engine.effects("Ring 1", "gained", &ring).unwrap();
    assert_eq!(part.mods.len(), ov.worn("Ring 1").unwrap().mods.len());
    assert!(!engine.skill_effects("Ring 1", &ring).unwrap().is_empty());
    // The worn item itself changes nothing, also if it has less than 20 % quality.
    for slot in ["Helmet", "Body Armour", "Gloves", "Boots"] {
        let worn = ov.worn(slot).unwrap();
        let (same, _) = engine.compare(&worn.raw).unwrap();
        assert_eq!(same.slots[0].delta, Default::default(), "{slot} {:?}", worn.quality);
        assert_eq!(same.item.quality, worn.quality);
    }
    let plain = "Item Class: Gloves\nRarity: Rare\nTest Fist\nSuede Bracers\n--------\nItem Level: 60\n--------\n+60 to maximum Life\n";
    assert_eq!(engine.compare(plain).unwrap().0.item.quality.unwrap_or(0.0), 0.0);

    // A jewel: only the sockets of the passive tree that have a jewel.
    let jewel = "Item Class: Jewels\nRarity: Rare\nTest Heart\nRuby\n--------\nItem Level: 60\n--------\n12% increased Armour\n";
    let sockets = engine.compare(jewel).unwrap().0.slots;
    println!("jewels: {:?}, compared: {:?}", ov.jewels.iter().map(|j| &j.slot).collect::<Vec<_>>(), sockets.iter().map(|s| &s.slot).collect::<Vec<_>>());
    assert!(sockets.iter().all(|s| s.replaces.is_some() && ov.jewels.iter().any(|j| j.slot == s.slot)));
    assert!(!ov.jewels.is_empty() && !sockets.is_empty());
    // Charm slots are counted.
    let belt = "Item Class: Belts\nRarity: Rare\nTest Girdle\nLinen Belt\n--------\nItem Level: 57\n--------\n{ Implicit Modifier }\n38(30-40)% increased Mana Recovery from Flasks\n{ Implicit Modifier }\nHas 2(1-2) Charm Slots\n--------\n+67(60-79) to maximum Life\n";
    let part = engine.effects("Belt", "gained", belt).unwrap();
    let charm = part.mods.iter().find(|m| m.text.contains("Charm Slots")).unwrap();
    assert_eq!(part.full.get("CharmLimit") - charm.without.get("CharmLimit"), 2.0);

    // Copied with the possible range: shown with the value of the item.
    let rolled = "Item Class: Rings\nRarity: Rare\nTest Loop\nSapphire Ring\n--------\nItem Level: 60\n--------\n{ Prefix Modifier \"Virile\" (Tier: 3) }\n+80(70-84) to maximum Life\n";
    let part = engine.effects("Ring 1", "gained", rolled).unwrap();
    assert!(part.mods.iter().any(|m| m.text == "+80 to maximum Life"), "{:?}", part.mods.iter().map(|m| &m.text).collect::<Vec<_>>());
    assert!(engine.compare("Item Class: X\nRarity: Currency\nDivine Orb").unwrap_err().contains("does not know this item base"));

    let equips = [EquipRecord { slot: "Ring 2".into(), item_text: ring, name: "r".into(), at: String::new() }];
    let (with, _) = engine.load(&xml, &equips).unwrap();
    assert_eq!(with.worn("Ring 2").unwrap().title, ov.worn("Ring 1").unwrap().title);

    // A lightning caster as poe.ninja sends it: the default attack is selected, but the spell counts.
    let gem = |name: &str| format!("<Skill enabled=\"true\" mainActiveSkill=\"1\"><Gem nameSpec=\"{name}\" level=\"25\" quality=\"0\" enabled=\"true\"/></Skill>");
    let build = |skills: String, main: i64| {
        let (a, b) = (xml.find("<Skills").unwrap(), xml.find("</Skills>").unwrap());
        let mut x = format!("{}<Skills activeSkillSet=\"1\"><SkillSet id=\"1\">{skills}</SkillSet>{}", &xml[..a], &xml[b..]);
        let i = x.find("mainSocketGroup=\"").unwrap() + 17;
        let end = x[i..].find('"').unwrap() + i;
        x.replace_range(i..end, &main.to_string());
        x
    };
    // With a weak weapon: only the spells do much damage.
    let spear = "Item Class: Spears\nRarity: Normal\nHardwood Spear\n--------\nItem Level: 1\n";
    let weak = ["Weapon 1", "Weapon 1 Swap"].map(|slot| EquipRecord { slot: slot.into(), item_text: spear.into(), name: "s".into(), at: String::new() });
    let ring = "Item Class: Rings\nRarity: Rare\nTest Loop\nSapphire Ring\n--------\nItem Level: 60\n--------\n12% increased Lightning Damage\n12% increased Cold Damage\n10% increased Cast Speed\n";
    let attack = "<Skill enabled=\"true\" mainActiveSkill=\"1\" set1=\"true\" set2=\"true\" set3=\"true\" slot=\"Weapon 1\" source=\"Default Attack\"><Gem skillId=\"MeleeSpearPlayer\" nameSpec=\"Spear Stab\" level=\"1\" quality=\"0\" enabled=\"true\"/></Skill>";
    let (ov, _) = engine.load(&build(attack.to_string() + &gem("Arc"), 1), &weak).unwrap();
    println!("caster: {:?} {} {:?}", ov.main_skill, ov.main_skill_auto, ov.skills.iter().map(|s| (&s.name, s.dps)).collect::<Vec<_>>());
    assert!(ov.main_skill.as_deref() == Some("Arc") && ov.main_skill_auto);
    let part = engine.effects("Ring 1", "gained", ring).unwrap();
    assert!(part.skill.spell && [0, 2].iter().all(|i| part.full.get("CombinedDPS") > part.mods[part.mods.len() - 3 + i].without.get("CombinedDPS") + 10.0), "{part:?}");
    // A modifier only for the second spell counts for that one.
    let (ov, _) = engine.load(&build(gem("Contagion") + &gem("Arc"), 1), &weak).unwrap();
    println!("two spells: {:?} {:?}", ov.main_skill, ov.skills.iter().map(|s| (&s.name, s.dps)).collect::<Vec<_>>());
    let part = engine.effects("Ring 1", "gained", ring).unwrap();
    let other = part.mods[part.mods.len() - 3].other.clone().unwrap();
    assert!(other.name == "Arc" && other.full > other.without + 10.0, "{other:?}");

    // Slots to choose from: both rings, and the weapons of both sets; one helmet only.
    let (ov, _) = engine.load(&xml, &[]).unwrap();
    let slots = |text: &str| engine.filled_slots(text).unwrap().slots.into_iter().map(|s| s.slot).collect::<Vec<_>>();
    assert_eq!(slots(ring), ["Ring 1", "Ring 2"]);
    assert_eq!(slots(&ov.worn("Helmet").unwrap().raw), ["Helmet"]);
    assert!(slots(spear).contains(&"Weapon 1".into()) && slots(spear).contains(&"Weapon 1 Swap".into()), "{:?}", slots(spear));
    // The worn weapon of each set against itself: no change. Only the asked slot is in the answer.
    for slot in ["Weapon 1", "Weapon 1 Swap", "Ring 2"] {
        let worn = ov.worn(slot).unwrap();
        let (cmp, _) = engine.compare_in(&worn.raw, slot).unwrap();
        assert!(cmp.slots.len() == 1 && cmp.slots[0].slot == slot && cmp.slots[0].delta == Default::default(), "{slot}: {:?}", cmp.slots[0].delta);
        assert!(cmp.main_skill.is_some());
        // Another weapon changes something, also in the set that is not active.
        if slot != "Ring 2" {
            assert_ne!(engine.compare_in(spear, slot).unwrap().0.slots[0].delta, Default::default(), "{slot}");
            assert!(worn.property_rows.iter().any(|r| r.starts_with("Attacks per Second: ")), "{:?}", worn.property_rows);
        }
    }

    let (query, ms) = engine.request::<serde_json::Value>("upgradeQuery", json!({"slot": "Boots", "dpsWeight": 0.5, "ehpWeight": 0.5})).unwrap();
    println!("upgrade query {ms} ms");
    assert!(query["mods"].as_array().unwrap().len() > 5);
}

/// The build without the items in these slots, in every item set, and without its jewels.
fn without_items(xml: &str, slots: &[&str]) -> String {
    let mut out = String::new();
    let mut rest = xml;
    while let Some(i) = rest.find('<') {
        let end = i + rest[i..].find('>').unwrap() + 1;
        let tag = &rest[i..end];
        let gone = tag.starts_with("<Socket ") || tag.starts_with("<Slot ") && slots.iter().any(|s| tag.contains(&format!("name=\"{s}\"")));
        out += &rest[..if gone { i } else { end }];
        rest = &rest[end..];
        if gone && !tag.ends_with("/>") {
            rest = &rest[rest.find("</").unwrap()..];
            rest = &rest[rest.find('>').unwrap() + 1..];
        }
    }
    out + rest
}

#[test]
fn shows_what_an_item_adds_in_an_empty_slot() {
    let engine = Engine::start(Arc::new(|l| println!("{l}")));
    let xml = decode_build_code(include_str!("../../fixtures/deadeye.code")).unwrap();
    let (ov, _) = engine.load(&xml, &[]).unwrap();
    let raw = |slot: &str| ov.worn(slot).unwrap().raw.clone();
    let jewel = "Item Class: Jewels\nRarity: Rare\nTest Heart\nEmerald\n--------\nItem Level: 60\n--------\n12% increased Attack Speed\n15% increased Evasion Rating\n";
    // With jewels in the tree, the free sockets do not count.
    assert!(engine.compare(jewel).unwrap().0.slots.iter().all(|s| s.replaces.is_some()));

    let empty = without_items(&xml, &["Helmet", "Ring 1", "Ring 2", "Charm 1", "Weapon 1", "Weapon 2", "Weapon 1 Swap", "Weapon 2 Swap"]);
    if let Ok(file) = std::env::var("LOOT_HELPER_CODE_OUT") {
        std::fs::write(file, base::buildcode::encode_build_code(&empty)).unwrap();
    }
    engine.load(&empty, &[]).unwrap();
    for (text, slot) in [(raw("Helmet"), "Helmet"), (raw("Ring 1"), "Ring 1"), (raw("Weapon 1 Swap"), "Weapon 1"), (jewel.into(), "Jewel")] {
        assert!(engine.filled_slots(&text).unwrap().slots.is_empty(), "{slot}");
        let (cmp, _) = engine.compare(&text).unwrap();
        let first = cmp.slots.iter().find(|s| s.slot.starts_with(slot)).unwrap_or_else(|| panic!("{slot}: {:?}", cmp.slots));
        assert!(cmp.slots.iter().all(|s| s.replaces.is_none()) && first.delta != Default::default(), "{slot}");
        let gained = engine.effects(&first.slot, "gained", &text).unwrap();
        assert!(!gained.mods.is_empty() && engine.effects(&first.slot, "lost", &text).unwrap().mods.is_empty(), "{slot}");
    }
    // Two charms are worn, and one place is free: all three are in the question.
    let slots = engine.filled_slots(&raw("Charm 1")).unwrap();
    assert!(slots.slots.len() == 2 && slots.empty == ["Charm 1"], "{:?}", slots.empty);
}
