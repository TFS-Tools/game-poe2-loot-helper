//! Item and gem pictures from the installed game. The game files are only read, the pictures stay only in memory.
mod art;
mod bundle;
mod dds;
mod find;
mod gamedir;
mod loader;
mod look;
mod registry;
mod source;
mod table;

use base::types::{Gem, ItemInfo, Overview};

pub use find::{without_ranges, Finder, Found, Small, HEIGHT as SMALL_HEIGHT};
pub use gamedir::find_game_dir;
pub use loader::GamePictures;
pub use look::{Frame, Head, Look};

/// Errors are texts for the log.
type Result<T> = std::result::Result<T, String>;

/// Decoded pixels: 4 bytes each, row by row from the top.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// An item or gem whose picture is wanted.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PictureRequest {
    /// Name of the picture for `GamePictures::get`.
    pub key: String,
    /// Items: title and base name.
    pub title: Option<String>,
    pub base: Option<String>,
    pub unique: bool,
    /// Gems: ids from the game's tables.
    pub gem_id: Option<String>,
    pub effect_id: Option<String>,
}

pub fn item_key(item: &ItemInfo) -> String {
    item.name.clone()
}

pub fn gem_key(gem: &Gem) -> String {
    format!("gem:{}", gem.gem_id.as_ref().or(gem.effect_id.as_ref()).unwrap_or(&gem.name))
}

/// Everything on the character page that has a picture, each once.
pub fn requests(ov: &Overview) -> Vec<PictureRequest> {
    let items = ov.gear.iter().filter_map(|g| g.item.as_ref()).chain(ov.jewels.iter().map(|j| &j.item));
    let items = items.map(|i| PictureRequest { key: item_key(i), title: i.title.clone(), base: Some(i.base.clone()), unique: i.is_unique(), ..Default::default() });
    let gems = ov.gem_groups.iter().flat_map(|g| &g.gems).filter(|g| g.gem_id.is_some() || g.effect_id.is_some());
    let gems = gems.map(|g| PictureRequest { key: gem_key(g), gem_id: g.gem_id.clone(), effect_id: g.effect_id.clone(), ..Default::default() });
    let mut all: Vec<PictureRequest> = Vec::new();
    for want in items.chain(gems) {
        match all.iter_mut().find(|w| w.key == want.key) {
            Some(same) => *same = want,
            None => all.push(want),
        }
    }
    all
}

/// Little-endian number at a position; None behind the end.
fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(at..)?.first_chunk().copied()?))
}

fn u64_at(data: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(data.get(at..)?.first_chunk().copied()?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use base::types::{GearSlot, GemGroup, Rarity};
    use std::path::{Path, PathBuf};

    /// Empty folder, deleted at the end of the test.
    pub struct TempDir(PathBuf);

    impl TempDir {
        pub fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("poe2-pictures-{}-{name}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }
        pub fn path(&self) -> &Path {
            &self.0
        }
        /// Writes a file and the folders above it.
        pub fn write(&self, path: &str, data: impl AsRef<[u8]>) {
            let path = self.0.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, data).unwrap();
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn asks_for_each_item_and_gem_once() {
        let gem = Gem { name: "Ice Nova".into(), enabled: true, gem_id: Some("G/Nova".into()), effect_id: Some("NovaPlayer".into()), ..Default::default() };
        let item = ItemInfo { name: "X, Heavy Belt".into(), title: Some("X".into()), base: "Heavy Belt".into(), rarity: Rarity::Rare, ..Default::default() };
        let ov = Overview {
            gear: vec![GearSlot { slot: "Belt".into(), item: Some(item), ..Default::default() }, GearSlot { slot: "Helmet".into(), ..Default::default() }],
            gem_groups: vec![GemGroup { gems: vec![gem.clone(), gem, Gem { name: "Old".into(), ..Default::default() }], ..Default::default() }],
            ..Default::default()
        };
        let belt = PictureRequest { key: "X, Heavy Belt".into(), title: Some("X".into()), base: Some("Heavy Belt".into()), ..Default::default() };
        let nova = PictureRequest { key: "gem:G/Nova".into(), gem_id: Some("G/Nova".into()), effect_id: Some("NovaPlayer".into()), ..Default::default() };
        assert_eq!(requests(&ov), [belt, nova]);
        assert_eq!(requests(&Overview::default()), []);
    }
}
