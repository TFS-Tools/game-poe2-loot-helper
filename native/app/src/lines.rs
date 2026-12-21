//! The lines of an item's text that the game shows as rows on its item card.
use pictures::without_ranges;

/// Everything below the item level: modifiers, and other text that does no harm. In the order of the card.
pub fn card_lines(text: &str) -> Vec<String> {
    let parts = text.split("--------");
    let below: Vec<&str> = if text.contains("Item Level:") { parts.skip_while(|p| !p.contains("Item Level:")).skip(1).collect() } else { parts.skip(1).collect() };
    let mut lines = Vec::new();
    let mut reminder = false;
    for line in below.into_iter().flat_map(|p| std::iter::once("{").chain(p.lines())).map(str::trim) {
        // "(Reminder text in brackets, on several lines)"; at the latest it ends with the next modifier or part.
        reminder = line.starts_with('(') || reminder && !line.starts_with('{');
        if !(reminder || line.is_empty() || line.starts_with('{')) {
            lines.push(clean(line).to_string());
        }
        reminder &= !line.ends_with(')');
    }
    lines
}

/// Above its name the game writes that the character cannot use the item; it is not a part of the name.
pub fn without_notice(text: &str) -> String {
    let mut notice = false;
    let keep = text.lines().filter(|l| {
        let line_below = std::mem::replace(&mut notice, l.starts_with("You cannot use this item"));
        !notice && !(line_below && l.starts_with("---"))
    });
    keep.collect::<Vec<_>>().join("\n")
}

/// The properties above the requirements: "Armour: 241", "Attacks per Second: 1.55".
pub fn property_lines(text: &str) -> Vec<String> {
    let parts = text.split("--------").skip(1).take_while(|p| !p.contains("Item Level:"));
    let lines = parts.flat_map(str::lines).map(str::trim).filter(|l| l.contains(": ") && !l.starts_with("Requires"));
    // The game does not show the notes: "20-38 (augmented)", "7-11 (fire), 1-8 (lightning)".
    lines.map(|l| l.split(" (").enumerate().map(|(i, p)| if i > 0 { p.split_once(')').map_or("", |p| p.1) } else { p }).collect()).collect()
}

/// Without the notes that are only in the copied text: "+10 to Strength (implicit)", "… — Unscalable Value".
fn clean(line: &str) -> &str {
    let line = line.split(" — ").next().unwrap_or(line).trim_end();
    let note = line.rfind(" (").filter(|&at| line.ends_with(')') && line[at + 2..line.len() - 1].chars().all(|c| c.is_ascii_lowercase() || c == ' '));
    note.map_or(line, |at| &line[..at])
}

fn key(text: &str) -> String {
    without_ranges(clean(text)).to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

fn without_numbers(text: &str) -> String {
    text.chars().filter(|c| !(c.is_ascii_digit() || "+-.".contains(*c))).collect()
}

/// The same modifier, perhaps with other numbers. The game adds such modifiers together on its card.
pub fn same_kind(a: &str, b: &str) -> bool {
    without_numbers(&key(a)) == without_numbers(&key(b))
}

/// For each modifier the number of its line; each line belongs to one modifier only.
pub fn lines_of<'a>(modifiers: impl Iterator<Item = &'a str>, lines: &[String]) -> Vec<Option<usize>> {
    let lines: Vec<String> = lines.iter().map(|l| key(l)).collect();
    let wanted: Vec<String> = modifiers.map(key).collect();
    let mut used = vec![false; lines.len()];
    let mut found = vec![None; wanted.len()];
    for exact in [true, false] {
        for (want, found) in wanted.iter().zip(&mut found).filter(|f| f.1.is_none()) {
            let same = |l: &String| if exact { l == want } else { without_numbers(l) == without_numbers(want) };
            if let Some(i) = (0..lines.len()).find(|&i| !used[i] && same(&lines[i])) {
                used[i] = true;
                *found = Some(i);
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    const HELMET: &str = "Item Class: Helmets\nRarity: Rare\nDread Horn\nLavish Crown\n--------\nArmour: 241 (augmented)\nEnergy Shield: 69 (augmented)\n--------\nRequires: Level 54, 42 Str, 42 Int\n--------\nItem Level: 59\n--------\n+10 to Strength (implicit)\n--------\n{ Prefix Modifier \"Blessed\" (Tier: 1) — Defences }\n+90(86-102) to Armour\n+26(26-29) to maximum Energy Shield\n(Reminder about\nenergy shield)\n{ Suffix Modifier \"of Plunder\" (Tier: 2) }\n12(11-14)% increased Rarity of Items found — Unscalable Value\n--------\nCorrupted";

    #[test]
    fn takes_the_rows_of_the_card_in_order() {
        assert_eq!(card_lines(HELMET), ["+10 to Strength", "+90(86-102) to Armour", "+26(26-29) to maximum Energy Shield", "12(11-14)% increased Rarity of Items found", "Corrupted"]);
        assert_eq!(card_lines("Rarity: Rare\nA\nB\n--------\n+5 to Armour"), ["+5 to Armour"]);
    }

    #[test]
    fn a_reminder_without_an_end_hides_only_its_modifier() {
        let text = "Item Level: 9\n--------\n{ Implicit Modifier }\nHas 1(1-3) Charm Slot\n(Charms are used\nby themselves.\n{ Prefix Modifier }\n+5 to Armour\n(Open\n--------\nCorrupted";
        assert_eq!(card_lines(text), ["Has 1(1-3) Charm Slot", "+5 to Armour", "Corrupted"]);
    }

    #[test]
    fn removes_the_notice_above_the_name() {
        let text = "Rarity: Rare\r\nYou cannot use this item. Its stats will be ignored\r\n--------\r\nBramble Bite\r\nLongsword\r\n--------\r\nX: 1";
        assert_eq!(without_notice(text), "Rarity: Rare\nBramble Bite\nLongsword\n--------\nX: 1");
        assert_eq!(without_notice(HELMET), HELMET.trim_end());
    }

    #[test]
    fn takes_the_properties_of_the_item() {
        assert_eq!(property_lines(HELMET), ["Armour: 241", "Energy Shield: 69"]);
        assert_eq!(property_lines("A\n--------\nElemental Damage: 7-11 (fire), 1-8 (lightning)\nQuality: +5% (augmented)"), ["Elemental Damage: 7-11, 1-8", "Quality: +5%"]);
        assert!(property_lines("Rarity: Rare\nA\nB\n--------\nItem Level: 9\n--------\nNote: 1").is_empty());
    }

    #[test]
    fn finds_the_line_of_each_modifier() {
        let lines = card_lines(HELMET);
        let mods = ["12% increased Rarity of Items found", "+26 to maximum Energy Shield", "+91 to Armour", "Something else"];
        assert_eq!(lines_of(mods.into_iter(), &lines), [Some(3), Some(2), Some(1), None]);
        let twice = ["+5 to Armour".to_string(), "+5 to Armour".to_string()];
        assert_eq!(lines_of(["+5 to Armour"; 3].into_iter(), &twice), [Some(0), Some(1), None]);
    }
}
