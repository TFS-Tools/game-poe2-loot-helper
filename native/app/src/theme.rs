//! The look of the app: colours, sizes and transparency from theme.json, editable by hand or on the page "Look".
use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke};
use serde::{Deserialize, Serialize};
use std::{path::PathBuf, sync::Arc};

/// A colour as "#rrggbb" in the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hex(pub [u8; 3]);

impl Hex {
    const fn new(rgb: u32) -> Self {
        Hex([(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8])
    }
}
impl From<Hex> for Color32 {
    fn from(h: Hex) -> Self {
        Color32::from_rgb(h.0[0], h.0[1], h.0[2])
    }
}
impl Serialize for Hex {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&format!("#{:02x}{:02x}{:02x}", self.0[0], self.0[1], self.0[2]))
    }
}
impl<'de> Deserialize<'de> for Hex {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let t = String::deserialize(d)?;
        let n = t.strip_prefix('#').filter(|h| h.len() == 6).and_then(|h| u32::from_str_radix(h, 16).ok());
        n.map(Hex::new).ok_or_else(|| serde::de::Error::custom(format!("\"{t}\" is not a colour like #c9a85c")))
    }
}

macro_rules! theme {
    ($($name:ident: $default:literal, $label:literal;)*) => {
        #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
        #[serde(default)]
        pub struct Colors { $(pub $name: Hex,)* }
        impl Default for Colors {
            fn default() -> Self { Colors { $($name: Hex::new($default),)* } }
        }
        impl Colors {
            /// Every colour with its name on the page "Look".
            pub fn all(&mut self) -> Vec<(&'static str, &mut Hex)> { vec![$(($label, &mut self.$name),)*] }
        }
        impl Theme { $(pub fn $name(&self) -> Color32 { self.colors.$name.into() })* }
    };
}

theme! {
    background: 0x100e0c, "Background";
    surface: 0x17140f, "Cards";
    raised: 0x1e1a14, "Buttons and fields";
    hover: 0x262119, "Under the mouse";
    line: 0x2f291f, "Lines";
    border: 0x453b2b, "Borders";
    text: 0xece4d4, "Text";
    muted: 0x9a8f7c, "Quiet text";
    faint: 0x6c6354, "Small notes";
    accent: 0xc9a85c, "Accent";
    accent_bright: 0xe8c97a, "Accent, bright";
    accent_deep: 0x8a6d33, "Accent, dark";
    good: 0x7fb069, "Better";
    bad: 0xd9705f, "Worse and warnings";
    unique: 0xd0803f, "Unique items";
    rare: 0xe3cf62, "Rare items";
    magic: 0x8c96ff, "Magic items and modifiers";
    gem: 0x3fc6b3, "Gems";
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Theme {
    pub colors: Colors,
    /// Font file from the Windows font folder, e.g. "segoeui.ttf"; empty = Segoe UI.
    pub font: String,
    /// 1.0 = normal.
    pub text_size: f32,
    pub corner_radius: f32,
    /// 1.0 = not transparent.
    pub window_opacity: f32,
    pub overlay_opacity: f32,
    pub overlay_size: f32,
}

impl Default for Theme {
    fn default() -> Self {
        Theme { colors: Colors::default(), font: String::new(), text_size: 1.0, corner_radius: 12.0, window_opacity: 1.0, overlay_opacity: 0.96, overlay_size: 1.0 }
    }
}

pub const PRESETS: [&str; 4] = ["Gold", "Steel", "Blood", "Abyss"];

impl Colors {
    pub fn preset(name: &str) -> Self {
        // background, surface, raised, hover, line, border, muted, faint, accent, bright, dark
        let c: [u32; 11] = match name {
            "Steel" => [0x0d1014, 0x141920, 0x1b222b, 0x232c37, 0x262f3a, 0x3a4757, 0x8d9aab, 0x5e6b7b, 0x6aa3d5, 0x9cc8ee, 0x3b6d9a],
            "Blood" => [0x110c0c, 0x191111, 0x211616, 0x2b1c1c, 0x331f1f, 0x4d2c2c, 0xa28c89, 0x705a57, 0xc4574e, 0xec8a7d, 0x84332d],
            "Abyss" => [0x0b100f, 0x111917, 0x17221f, 0x1e2c28, 0x20302b, 0x31493f, 0x88a097, 0x586f66, 0x4fb58f, 0x86dcba, 0x2f7a5e],
            _ => return Self::default(),
        };
        let [background, surface, raised, hover, line, border, muted, faint, accent, accent_bright, accent_deep] = c.map(Hex::new);
        Colors { background, surface, raised, hover, line, border, muted, faint, accent, accent_bright, accent_deep, ..Self::default() }
    }
}

/// theme.json beside the exe (folder version) or in the data folder.
pub fn file() -> PathBuf {
    let beside = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join("theme.json")));
    beside.filter(|p| p.is_file()).unwrap_or_else(|| engine::store::data_dir().join("theme.json"))
}

impl Theme {
    /// Err: the file has a mistake (the text says where).
    pub fn load() -> Result<Self, String> {
        let Ok(text) = std::fs::read_to_string(file()) else { return Ok(Self::default()) };
        let mut t: Theme = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| format!("theme.json has a mistake: {e}"))?;
        t.limit();
        Ok(t)
    }

    pub fn save(&self) -> Result<(), String> {
        engine::store::write_file(&file(), &serde_json::to_string_pretty(self).map_err(|e| e.to_string())?)
    }

    /// Values that would make the app unusable.
    pub fn limit(&mut self) {
        let fix = |v: &mut f32, min: f32, max: f32, normal: f32| *v = if v.is_finite() { v.clamp(min, max) } else { normal };
        fix(&mut self.text_size, 0.7, 1.8, 1.0);
        fix(&mut self.overlay_size, 0.7, 1.8, 1.0);
        fix(&mut self.corner_radius, 0.0, 24.0, 12.0);
        fix(&mut self.window_opacity, 0.4, 1.0, 1.0);
        fix(&mut self.overlay_opacity, 0.4, 1.0, 0.96);
    }

    pub fn rarity(&self, r: base::types::Rarity) -> Color32 {
        use base::types::Rarity::*;
        match r {
            Normal => self.text(),
            Magic => self.magic(),
            Rare => self.rare(),
            Unique | Relic => self.unique(),
        }
    }

    pub fn radius(&self) -> CornerRadius {
        CornerRadius::same(self.corner_radius as u8)
    }
    /// Smaller radius for buttons and fields.
    pub fn small_radius(&self) -> CornerRadius {
        CornerRadius::same((self.corner_radius * 0.65) as u8)
    }

    /// Colours and shapes for egui's own widgets (fields, sliders, scroll bars, tooltips).
    pub fn apply(&self, ctx: &egui::Context) {
        ctx.set_theme(egui::Theme::Dark);
        ctx.all_styles_mut(|s| {
            let v = &mut s.visuals;
            *v = egui::Visuals::dark();
            v.override_text_color = Some(self.text());
            v.panel_fill = Color32::TRANSPARENT;
            v.window_fill = self.surface();
            v.window_stroke = Stroke::new(1.0, self.border());
            v.window_corner_radius = self.radius();
            v.menu_corner_radius = self.small_radius();
            v.extreme_bg_color = self.background();
            v.text_edit_bg_color = Some(self.raised());
            v.selection.bg_fill = self.accent_deep();
            v.selection.stroke = Stroke::new(1.0, self.accent_bright());
            v.hyperlink_color = self.accent();
            v.slider_trailing_fill = true;
            for (w, fill, line) in [
                (&mut v.widgets.noninteractive, self.surface(), self.line()),
                (&mut v.widgets.inactive, self.raised(), self.border()),
                (&mut v.widgets.hovered, self.hover(), self.accent_deep()),
                (&mut v.widgets.active, self.hover(), self.accent()),
                (&mut v.widgets.open, self.hover(), self.accent_deep()),
            ] {
                w.bg_fill = fill;
                w.weak_bg_fill = fill;
                w.bg_stroke = Stroke::new(1.0, line);
                w.corner_radius = self.small_radius();
                w.expansion = 0.0;
            }
            s.spacing.item_spacing = egui::vec2(8.0, 8.0);
            s.spacing.button_padding = egui::vec2(12.0, 6.0);
            s.spacing.scroll = egui::style::ScrollStyle::thin();
            s.interaction.selectable_labels = false;
            for (style, size) in [(egui::TextStyle::Body, 13.0), (egui::TextStyle::Button, 13.0), (egui::TextStyle::Small, 11.5), (egui::TextStyle::Heading, 19.0), (egui::TextStyle::Monospace, 12.0)] {
                s.text_styles.insert(style, FontId::proportional(size));
            }
        });
    }

    /// The fonts of Windows: nothing to ship, and the text looks as in other programs.
    /// `game`: the font of the game's item cards, used for the overlay unless the user chose a font.
    pub fn fonts(&self, game: Option<&[u8]>) -> FontDefinitions {
        let dir = PathBuf::from(std::env::var_os("WINDIR").unwrap_or("C:\\Windows".into())).join("Fonts");
        let own = self.font.trim();
        let regular: Vec<&str> = [own, "segoeui.ttf", "arial.ttf"].into_iter().filter(|f| !f.is_empty() && !f.contains(['/', '\\'])).collect();
        let bold: Vec<&str> = if own.is_empty() { vec!["seguisb.ttf", "arialbd.ttf"] } else { vec![own] };
        let mut defs = FontDefinitions::empty();
        let mut add = |names: &[&str]| -> Option<String> {
            for n in names {
                if defs.font_data.contains_key(*n) {
                    return Some(n.to_string());
                }
                if let Ok(data) = std::fs::read(dir.join(n)) {
                    defs.font_data.insert(n.to_string(), Arc::new(FontData::from_owned(data)));
                    return Some(n.to_string());
                }
            }
            None
        };
        let (regular, bold) = (add(&regular), add(&bold));
        let symbols = add(&["seguisym.ttf"]);
        let list = |first: Option<String>| first.into_iter().chain(regular.clone()).chain(symbols.clone()).collect::<Vec<_>>();
        defs.families.insert(FontFamily::Proportional, list(None));
        defs.families.insert(FontFamily::Monospace, list(None));
        defs.families.insert(FontFamily::Name("bold".into()), list(bold.clone()));
        let game = game.filter(|_| own.is_empty()).map(|data| {
            defs.font_data.insert("game".into(), Arc::new(FontData::from_owned(data.to_vec())));
            "game".to_string()
        });
        defs.families.insert(FontFamily::Name("game".into()), list(game.or(bold)));
        defs
    }
}

/// Semibold text.
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

/// Text as on the game's item cards.
pub fn game(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("game".into()))
}

/// The colour with this share of its strength (0…1).
pub fn fade(c: Color32, share: f32) -> Color32 {
    c.gamma_multiply(share)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_theme_file_may_have_only_some_values() {
        let mut t: Theme = serde_json::from_str(r##"{"colors":{"accent":"#112233"},"text_size":9}"##).unwrap();
        t.limit();
        assert_eq!((t.accent(), t.text(), t.text_size), (Color32::from_rgb(0x11, 0x22, 0x33), Theme::default().text(), 1.8));
        let text = serde_json::to_string(&t).unwrap();
        assert!(text.contains("#112233"));
        assert_eq!(serde_json::from_str::<Theme>(&text).unwrap(), t);
        assert!(serde_json::from_str::<Theme>(r#"{"colors":{"accent":"red"}}"#).unwrap_err().to_string().contains("not a colour"));
    }
}
