//! The hotkey the user can choose, written as "Alt+D", "Ctrl+Shift+F5" (the format of the older version).
use eframe::egui::{Key, Modifiers};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

/// Combinations the game or Windows needs.
const BLOCKED: &[&str] = &["Ctrl+C", "Ctrl+V", "Ctrl+X", "Ctrl+A", "Ctrl+Alt+C", "Alt+F4", "Alt+Tab", "Ctrl+Alt+Delete"];

/// Name in the settings, key on the page, key code of Windows, text on the key.
const NAMED: &[(&str, Key, u16, &str)] = &[
    ("Space", Key::Space, VK_SPACE, "Space"),
    ("Insert", Key::Insert, VK_INSERT, "Ins"),
    ("Delete", Key::Delete, VK_DELETE, "Del"),
    ("Home", Key::Home, VK_HOME, "Home"),
    ("End", Key::End, VK_END, "End"),
    ("PageUp", Key::PageUp, VK_PRIOR, "PgUp"),
    ("PageDown", Key::PageDown, VK_NEXT, "PgDn"),
    ("Up", Key::ArrowUp, VK_UP, "↑"),
    ("Down", Key::ArrowDown, VK_DOWN, "↓"),
    ("Left", Key::ArrowLeft, VK_LEFT, "←"),
    ("Right", Key::ArrowRight, VK_RIGHT, "→"),
];

/// Keys that carry a character: which key makes it depends on the keyboard layout.
const SIGNS: &[(char, Key)] = &[
    ('`', Key::Backtick),
    ('-', Key::Minus),
    ('=', Key::Equals),
    ('[', Key::OpenBracket),
    (']', Key::CloseBracket),
    ('\\', Key::Backslash),
    (';', Key::Semicolon),
    ('\'', Key::Quote),
    (',', Key::Comma),
    ('.', Key::Period),
    ('/', Key::Slash),
];

/// Names only the older version could make.
const NUMPAD: &[(&str, u16, &str)] = &[
    ("numadd", VK_ADD, "Num +"),
    ("numsub", VK_SUBTRACT, "Num -"),
    ("nummult", VK_MULTIPLY, "Num *"),
    ("numdiv", VK_DIVIDE, "Num /"),
    ("numdec", VK_DECIMAL, "Num ."),
];

fn split(hotkey: &str) -> (Vec<&str>, &str) {
    let mut parts: Vec<&str> = hotkey
        .split('+')
        .map(|p| match p {
            "Control" | "CommandOrControl" | "CmdOrCtrl" => "Ctrl",
            p => p,
        })
        .collect();
    let key = parts.pop().unwrap_or("");
    (parts, key)
}

fn f_number(key: &str) -> Option<u16> {
    let n: u16 = key.strip_prefix('F')?.parse().ok()?;
    (1..=24).contains(&n).then_some(n)
}

/// Key code of Windows.
fn key_code(key: &str) -> Option<u16> {
    if let Some(n) = f_number(key) {
        return Some(VK_F1 + n - 1);
    }
    if let Some(k) = NAMED.iter().find(|k| k.0 == key) {
        return Some(k.2);
    }
    if let Some(k) = NUMPAD.iter().find(|k| k.0 == key) {
        return Some(k.1);
    }
    if let Some(n) = key.strip_prefix("num").and_then(|d| d.parse::<u16>().ok()).filter(|d| *d <= 9) {
        return Some(VK_NUMPAD0 + n);
    }
    let mut chars = key.chars();
    let (c, None) = (chars.next()?, chars.next()) else { return None };
    if c.is_ascii_uppercase() || c.is_ascii_digit() {
        return Some(c as u16);
    }
    SIGNS.iter().find(|s| s.0 == c)?;
    let code = unsafe { VkKeyScanW(c as u16) };
    (code != -1).then_some(code as u16 & 0xff)
}

/// Modifiers and key code for RegisterHotKey.
pub fn codes(hotkey: &str) -> Option<(HOT_KEY_MODIFIERS, u32)> {
    let (mods, key) = split(hotkey);
    let mut m = MOD_NOREPEAT;
    for p in mods {
        m |= match p {
            "Ctrl" => MOD_CONTROL,
            "Alt" => MOD_ALT,
            "Shift" => MOD_SHIFT,
            _ => return None,
        };
    }
    Some((m, key_code(key)? as u32))
}

/// What is wrong with the hotkey, as a text for the user.
pub fn problem(hotkey: &str) -> Option<String> {
    let (mods, key) = split(hotkey);
    if key.is_empty() || ["Ctrl", "Alt", "Shift", "Super", "Meta"].contains(&key) {
        return Some("Press a key in addition to Ctrl/Alt/Shift.".into());
    }
    if mods.contains(&"Super") {
        return Some("The Windows key is reserved by Windows.".into());
    }
    let full = mods.iter().copied().chain([key]).collect::<Vec<_>>().join("+");
    if BLOCKED.contains(&full.as_str()) {
        return Some(format!("{full} is needed by the game or by Windows."));
    }
    if f_number(key).is_none() && !mods.iter().any(|m| *m == "Ctrl" || *m == "Alt") {
        return Some("Combine with Ctrl or Alt (otherwise the hotkey blocks typing in chat). F-keys also work on their own.".into());
    }
    codes(hotkey).is_none().then(|| "This key cannot be used.".into())
}

/// Texts for the key caps, e.g. ["Alt", "D"].
pub fn labels(hotkey: &str) -> Vec<String> {
    let (mods, key) = split(hotkey);
    let name = NAMED.iter().find(|k| k.0 == key).map(|k| k.3.to_string());
    let pad = NUMPAD.iter().find(|k| k.0 == key).map(|k| k.2.to_string());
    let digit = key.strip_prefix("num").filter(|d| d.len() == 1).map(|d| format!("Num {d}"));
    mods.iter().map(|m| m.to_string()).chain([name.or(pad).or(digit).unwrap_or(key.to_string())]).collect()
}

/// A key pressed on the settings page → hotkey text; None for keys that cannot be used.
pub fn from_key(key: Key, m: Modifiers) -> Option<String> {
    let name = if let Some(k) = NAMED.iter().find(|k| k.1 == key) {
        k.0.to_string()
    } else if let Some(s) = SIGNS.iter().find(|s| s.1 == key) {
        s.0.to_string()
    } else {
        // Letters, digits and F-keys have the same name here and in egui.
        let n = key.name();
        (f_number(n).is_some() || (n.len() == 1 && n.as_bytes()[0].is_ascii_alphanumeric())).then(|| n.to_string())?
    };
    let mods = [(m.ctrl, "Ctrl"), (m.alt, "Alt"), (m.shift, "Shift")];
    Some(mods.iter().filter(|x| x.0).map(|x| x.1).chain([name.as_str()]).collect::<Vec<_>>().join("+"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_and_refuses_like_the_older_version() {
        for ok in ["Alt+D", "F4", "Ctrl+Shift+F5", "Ctrl+Space", "Alt+num5", "CommandOrControl+E"] {
            assert_eq!(problem(ok), None, "{ok}");
        }
        for (bad, text) in [("D", "Combine"), ("Shift+D", "Combine"), ("Ctrl", "in addition"), ("Ctrl+C", "needed by"), ("Ctrl+Alt+C", "needed by"), ("Alt+F4", "needed by"), ("Super+D", "Windows key"), ("Ctrl+Bogus", "cannot be used"), ("", "in addition")] {
            assert!(problem(bad).unwrap_or_default().contains(text), "{bad}: {:?}", problem(bad));
        }
    }

    #[test]
    fn names_and_codes() {
        assert_eq!(codes("Alt+D"), Some((MOD_NOREPEAT | MOD_ALT, b'D' as u32)));
        assert_eq!(codes("F4"), Some((MOD_NOREPEAT, VK_F4 as u32)));
        assert_eq!(labels("Ctrl+PageUp"), ["Ctrl", "PgUp"]);
        assert_eq!(labels("Alt+num5"), ["Alt", "Num 5"]);
        assert_eq!(from_key(Key::D, Modifiers::ALT).as_deref(), Some("Alt+D"));
        assert_eq!(from_key(Key::F7, Modifiers::NONE).as_deref(), Some("F7"));
        assert_eq!(from_key(Key::Num3, Modifiers::CTRL).as_deref(), Some("Ctrl+3"));
        assert_eq!(from_key(Key::Escape, Modifiers::CTRL), None);
    }
}
