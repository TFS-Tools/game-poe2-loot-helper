//! Which picture file belongs to an item or gem.
use crate::bundle::GameFiles;
use crate::table::GameTable;
use crate::{PictureRequest, Result};
use std::collections::HashMap;

/// Picture paths in the game files; several for one name if the game has variants.
#[derive(Default)]
pub struct ArtTables {
    bases: HashMap<String, Vec<String>>,
    uniques: HashMap<String, Vec<String>>,
    /// Support gem id → icon.
    supports: HashMap<String, String>,
    /// Granted effect id → icon of its active skill.
    effects: HashMap<String, String>,
    /// Item id → picture of the item.
    items: HashMap<String, String>,
}

impl ArtTables {
    /// Rare and magic items look like their base; uniques only ever get their own picture.
    pub fn choose(&self, want: &PictureRequest, mut exists: impl FnMut(&str) -> bool) -> Option<&str> {
        if want.gem_id.is_some() || want.effect_id.is_some() {
            // Some support gems have no icon of their own: show the gem itself.
            let places = [(&self.supports, &want.gem_id), (&self.effects, &want.effect_id), (&self.items, &want.gem_id)];
            return places.into_iter().filter_map(|(map, id)| map.get(id.as_ref()?)).map(String::as_str).find(|p| exists(p));
        }
        let (map, name) = if want.unique { (&self.uniques, &want.title) } else { (&self.bases, &want.base) };
        map.get(name.as_ref()?)?.iter().map(String::as_str).find(|p| exists(p))
    }

    /// Reads the game's tables. The column offsets follow the community schema (poe-tool-dev/dat-schema); if a
    /// game patch moves them, the check in the middle gives an error instead of wrong pictures.
    pub fn read(game: &mut GameFiles, mut check: impl FnMut() -> Result<()>) -> Result<ArtTables> {
        let mut table = |name: &str| {
            check()?;
            GameTable::new(game.read(&format!("data/balance/{name}.datc64"))?).map_err(|e| format!("{name}: {e}"))
        };
        let visuals = table("itemvisualidentity")?.text(8)?;
        let base_items = table("baseitemtypes")?;
        let stash = table("uniquestashlayout")?;
        let words = table("words")?.text(48)?;

        let item_paths = column(&visuals, base_items.rows(124)?);
        let bases = collect(base_items.text(32)?, &item_paths);
        let uniques = collect(column(&words, stash.rows(0)?).into_iter().map(|w| w.unwrap_or_default().to_string()), &column(&visuals, stash.rows(16)?));
        let is_art = |map: &HashMap<String, Vec<String>>, name| map.get(name).is_some_and(|l| l.iter().any(|p| p.starts_with("Art/2DItems/")));
        if !is_art(&bases, "Heavy Belt") || !is_art(&uniques, "Headhunter") {
            return Err("the item tables of this game version have an unknown layout".into());
        }

        let ids = base_items.text(0)?;
        let gem_items = table("skillgems")?.rows(0)?;
        let support_gems = table("supportgems")?;
        let skill_icons = table("activeskills")?.text(40)?;
        let granted = table("grantedeffects")?;
        let support_ids = column(&ids, support_gems.rows(0)?.into_iter().map(|gem| *gem_items.get(gem?)?).collect());
        let support_icons = support_gems.text(20)?;
        Ok(ArtTables {
            bases,
            uniques,
            supports: by_id(support_ids, support_icons.iter().map(|i| Some(i.as_str()))),
            effects: by_id(granted.text(0)?.iter().map(|id| Some(id.as_str())), column(&skill_icons, granted.rows(80)?)),
            items: by_id(ids.iter().map(|id| Some(id.as_str())), item_paths),
        })
    }
}

/// The text each row refers to.
fn column(texts: &[String], rows: Vec<Option<usize>>) -> Vec<Option<&str>> {
    rows.into_iter().map(|row| texts.get(row?).map(String::as_str)).collect()
}

fn collect(names: impl IntoIterator<Item = String>, paths: &[Option<&str>]) -> HashMap<String, Vec<String>> {
    let mut map: HashMap<String, Vec<String>> = HashMap::new();
    for (name, path) in names.into_iter().zip(paths) {
        if let Some(path) = path.filter(|p| !name.is_empty() && !p.is_empty()) {
            map.entry(name).or_default().push(path.to_string());
        }
    }
    map
}

fn by_id<'a>(ids: impl IntoIterator<Item = Option<&'a str>>, icons: impl IntoIterator<Item = Option<&'a str>>) -> HashMap<String, String> {
    let text = |t: Option<&str>| t.filter(|t| !t.is_empty()).map(String::from);
    ids.into_iter().zip(icons).filter_map(|(id, icon)| Some((text(id)?, text(icon)?))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map<T: Clone>(entries: &[(&str, T)]) -> HashMap<String, T> {
        entries.iter().map(|(k, v)| (k.to_string(), v.clone())).collect()
    }
    fn some(text: &str) -> Option<String> {
        Some(text.to_string())
    }

    #[test]
    fn chooses_by_unique_name_otherwise_by_base() {
        let art = ArtTables {
            uniques: map(&[("Headhunter", vec!["u/gone.dds".to_string(), "u/hh.dds".to_string()])]),
            bases: map(&[("Heavy Belt", vec!["b/belt.dds".to_string()])]),
            ..Default::default()
        };
        let pick = |title: &str, unique| {
            let want = PictureRequest { title: some(title), base: some("Heavy Belt"), unique, ..Default::default() };
            art.choose(&want, |p| p != "u/gone.dds").map(String::from)
        };
        assert_eq!(pick("Headhunter", true), some("u/hh.dds"));
        assert_eq!(pick("Grim Knot", false), some("b/belt.dds"));
        // A unique never gets the picture of its base.
        assert_eq!(pick("Unknown", true), None);
    }

    #[test]
    fn chooses_gem_icons_support_skill_otherwise_the_gem_itself() {
        let text = |t: &str| t.to_string();
        let art = ArtTables {
            supports: map(&[("G/Sup", text("sup.dds"))]),
            effects: map(&[("NovaPlayer", text("nova.dds"))]),
            items: map(&[("G/Sup", text("gem1.dds")), ("G/Rare", text("gem2.dds")), ("G/Nova", text("gem3.dds"))]),
            ..Default::default()
        };
        let pick = |gem_id: Option<&str>, effect_id: Option<&str>| {
            let want = PictureRequest { gem_id: gem_id.map(String::from), effect_id: effect_id.map(String::from), ..Default::default() };
            art.choose(&want, |_| true).map(String::from)
        };
        assert_eq!(pick(Some("G/Sup"), Some("SupPlayer")), some("sup.dds"));
        assert_eq!(pick(Some("G/Nova"), Some("NovaPlayer")), some("nova.dds"));
        assert_eq!(pick(None, Some("NovaPlayer")), some("nova.dds")); // granted by an item
        assert_eq!(pick(Some("G/Rare"), Some("RarePlayer")), some("gem2.dds"));
        assert_eq!(pick(Some("G/None"), None), None);
    }
}
