//! The look of the game's item cards: the frames for each rarity and the font, from the installed game.
//! They stay only in memory; nothing of them is in the app itself.
use crate::{bundle::GameFiles, dds, find_game_dir, Picture, Result};
use base::types::Rarity;

/// The title bar of an item card. The middle part repeats.
pub struct Head {
    pub left: Picture,
    pub middle: Picture,
    pub right: Picture,
}

pub struct Frame {
    /// For two lines of text (name and base).
    pub double: Head,
    pub single: Head,
    /// The line between two parts of the card.
    pub line: Picture,
}

pub struct Look {
    normal: Frame,
    magic: Frame,
    rare: Frame,
    unique: Frame,
    pub font: Vec<u8>,
}

const FOLDER: &str = "Art/Textures/Interface/2D/2DArt/UIImages/InGame/4K/Items";
const FONT: &str = "Art/2DArt/Fonts/Fontin-SmallCaps.ttf";
/// Middle and right pictures begin after an empty strip.
const EMPTY: u32 = 8;
/// Width and height of the parts, for a screen 2160 pixels high.
const DOUBLE: (u32, u32) = (95, 118);
const SINGLE: (u32, u32) = (62, 73);
const LINE: (u32, u32) = (489, 17);

fn cut(p: &Picture, x: u32, (w, h): (u32, u32)) -> Result<Picture> {
    if x + w > p.width || h > p.height {
        return Err("a picture of the item frame has another size".into());
    }
    let row = |y: u32| &p.rgba[((y * p.width + x) * 4) as usize..][..(w * 4) as usize];
    Ok(Picture { width: w, height: h, rgba: (0..h).flat_map(row).copied().collect() })
}

impl Look {
    pub fn load() -> Result<Look> {
        let dir = find_game_dir().ok_or("no Path of Exile 2 installation was found")?;
        let mut files = GameFiles::open(&dir)?;
        let mut read = |name: &str| {
            let path = format!("{FOLDER}{name}.dds");
            dds::decode(&files.read(&path)?, &path)
        };
        let mut head = |name: &str, size| -> Result<Head> {
            let mut part = |side: &str, x| cut(&read(&format!("Header{name}{side}"))?, x, size);
            Ok(Head { left: part("Left", 0)?, middle: part("Middle", EMPTY)?, right: part("Right", EMPTY)? })
        };
        let mut heads = |double: &str, single: &str| -> Result<(Head, Head)> { Ok((head(double, DOUBLE)?, head(single, SINGLE)?)) };
        let all = [heads("DoubleNormal", "White")?, heads("DoubleMagic", "Magic")?, heads("Rare", "RareSingleLine")?, heads("Unique", "UniqueSingleLine")?];
        let mut lines = ["White", "Magic", "Rare", "Unique"].into_iter().map(|n| cut(&read(&format!("Separator{n}"))?, 0, LINE));
        let mut frames = Vec::new();
        for (double, single) in all {
            frames.push(Frame { double, single, line: lines.next().ok_or("no line")?? });
        }
        drop(lines);
        let font = files.read(FONT)?;
        let [normal, magic, rare, unique] = <[Frame; 4]>::try_from(frames).map_err(|_| "not all frames")?;
        Ok(Look { normal, magic, rare, unique, font })
    }

    pub fn frame(&self, rarity: Rarity) -> &Frame {
        match rarity {
            Rarity::Normal => &self.normal,
            Rarity::Magic => &self.magic,
            Rarity::Rare => &self.rare,
            Rarity::Unique | Rarity::Relic => &self.unique,
        }
    }
}
