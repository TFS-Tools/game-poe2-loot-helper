//! Reads a test set of pictures from the installed game and prints how many were found, the time and the memory use.
//! Usage: cargo run --release -p pictures --example check [folder for the PNG files] [number of gems]
use pictures::{find_game_dir, GamePictures, Picture, PictureRequest};
use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};
use windows_sys::Win32::System::{ProcessStatus::*, Threading::GetCurrentProcess};

const UNIQUES: [&str; 11] = [
    "Headhunter", "Belmund's Bandolier", "Atziri's Splendour", "Bitterbloom", "Blood of the Warrior", "Arakaali's Gift", "The Adorned", "Heroic Tragedy", "Death's Harp",
    "Andvarius", "Bonemeld",
];
const BASES: [&str; 13] = [
    "Heavy Belt", "Rawhide Belt", "Ultimate Life Flask", "Lesser Mana Flask", "Ruby Charm", "Thawing Charm", "Ruby", "Emerald", "Crude Bow", "Sapphire Ring", "Withered Wand",
    "Makeshift Crossbow", "Broadhead Quiver",
];

/// Evenly spread gems from Path of Building's list; each entry has the lines `gameId = "..."` and `grantedEffectId = "..."`.
fn gems(count: usize) -> Vec<PictureRequest> {
    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/../../vendor/PathOfBuilding-PoE2/src/Data/Gems.lua");
    let text = std::fs::read_to_string(file).expect(file);
    let values = |name: &str| -> Vec<String> {
        let start = format!("{name} = \"");
        text.lines().filter_map(|l| Some(l.trim().strip_prefix(&start)?.split('"').next()?.to_string())).collect()
    };
    let (ids, effects) = (values("gameId"), values("grantedEffectId"));
    assert_eq!(ids.len(), effects.len());
    let gem = |(id, effect): (String, String)| PictureRequest { key: format!("gem:{id}"), gem_id: Some(id), effect_id: Some(effect), ..Default::default() };
    let step = (ids.len() / count.max(1)).max(1);
    ids.into_iter().zip(effects).step_by(step).take(count).map(gem).collect()
}

fn memory() -> (usize, usize) {
    // SAFETY: a plain structure of numbers, filled by Windows; `cb` is its size.
    unsafe {
        let mut m: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        K32GetProcessMemoryInfo(GetCurrentProcess(), &mut m, size_of_val(&m) as u32);
        (m.WorkingSetSize >> 20, m.PeakWorkingSetSize >> 20)
    }
}

/// Uncompressed PNG file.
fn write_png(path: &Path, picture: &Picture) -> std::io::Result<()> {
    let mut raw = Vec::new();
    for row in picture.rgba.chunks_exact(picture.width as usize * 4) {
        raw.push(0);
        raw.extend_from_slice(row);
    }
    let (a, b) = raw.iter().fold((1u32, 0u32), |(a, b), &x| ((a + u32::from(x)) % 65521, (a + u32::from(x) + b) % 65521));
    let mut data = vec![0x78, 1];
    let blocks = raw.chunks(0xffff);
    let last = blocks.len() - 1;
    for (i, block) in blocks.enumerate() {
        let len = block.len() as u16;
        data.push(u8::from(i == last));
        data.extend([len.to_le_bytes(), (!len).to_le_bytes()].concat());
        data.extend_from_slice(block);
    }
    data.extend((b << 16 | a).to_be_bytes());
    let head = [&picture.width.to_be_bytes()[..], &picture.height.to_be_bytes(), &[8, 6, 0, 0, 0]].concat();
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    for (tag, body) in [(b"IHDR", head), (b"IDAT", data), (b"IEND", Vec::new())] {
        let part = [&tag[..], &body].concat();
        let crc = !part.iter().fold(!0u32, |c, &x| (0..8).fold(c ^ u32::from(x), |c, _| (c >> 1) ^ (0xedb8_8320 & (c & 1).wrapping_neg())));
        png.extend((body.len() as u32).to_be_bytes());
        png.extend(part);
        png.extend(crc.to_be_bytes());
    }
    std::fs::write(path, png)
}

fn main() {
    let folder = std::env::args().nth(1).map(PathBuf::from);
    let count = std::env::args().nth(2).map_or(72, |n| n.parse().expect("number of gems"));
    let unique = |name: &str| PictureRequest { key: name.into(), title: Some(name.into()), unique: true, ..Default::default() };
    let base = |name: &str| PictureRequest { key: name.into(), base: Some(name.into()), ..Default::default() };
    let items: Vec<_> = UNIQUES.into_iter().map(unique).chain(BASES.into_iter().map(base)).collect();
    let gems = gems(count);

    println!("game: {:?}, memory at the start: {} MB", find_game_dir(), memory().0);
    let (tx, changes) = channel();
    let pictures = GamePictures::new(|line| println!("{line}"), move || {
        let _ = tx.send(());
    });
    let started = Instant::now();
    pictures.show([items.clone(), gems.clone()].concat());
    changes.recv_timeout(Duration::from_secs(120)).expect("no pictures");
    println!("first load: {} ms", started.elapsed().as_millis());
    for (name, list) in [("item pictures", &items), ("gem icons", &gems)] {
        let missing: Vec<_> = list.iter().filter(|w| pictures.get(&w.key).is_none()).map(|w| &w.key).collect();
        println!("{name}: {} of {}, missing: {missing:?}", list.len() - missing.len(), list.len());
    }
    let (now, peak) = memory();
    println!("memory: {now} MB, peak {peak} MB");
    if let Some(folder) = folder {
        std::fs::create_dir_all(&folder).expect("folder");
        for want in items.iter().chain(&gems) {
            if let Some(picture) = pictures.get(&want.key) {
                let name = want.key.rsplit('/').next().unwrap_or_default();
                write_png(&folder.join(format!("{name}.png")), &picture).expect("PNG file");
            }
        }
    }
}
