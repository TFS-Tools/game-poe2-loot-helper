//! The game's Bundles2 folder: real files (Steam, Epic) or inside Content.ggpk (GGG's own launcher).
use crate::{u32_at, u64_at, Result};
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub enum GameSource {
    Folder(PathBuf),
    Ggpk(Ggpk),
}

impl GameSource {
    pub fn open(game_dir: &Path) -> Result<GameSource> {
        let dir = game_dir.join("Bundles2");
        if dir.join("_.index.bin").exists() {
            return Ok(GameSource::Folder(dir));
        }
        Ok(GameSource::Ggpk(Ggpk::open(&game_dir.join("Content.ggpk"))?))
    }

    /// A file; the path is relative to Bundles2.
    pub fn file(&mut self, path: &str) -> Result<Part> {
        match self {
            GameSource::Folder(dir) => Part::open(&dir.join(path)),
            GameSource::Ggpk(ggpk) => ggpk.file(path),
        }
    }
}

/// A whole file or a part of one. Other programs can still write, move and delete the file: Rust opens files so on Windows.
#[derive(Clone)]
pub struct Part {
    file: Arc<File>,
    start: u64,
    size: u64,
}

impl Part {
    fn open(path: &Path) -> Result<Part> {
        let file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let size = file.metadata().map_err(|e| format!("{}: {e}", path.display()))?.len();
        Ok(Part { file: Arc::new(file), start: 0, size })
    }

    pub fn read(&self, at: u64, size: usize) -> Result<Vec<u8>> {
        if at.checked_add(size as u64).is_none_or(|end| end > self.size) {
            return Err("a game file is cut off".into());
        }
        let mut data = vec![0; size];
        let mut file = &*self.file;
        file.seek(SeekFrom::Start(self.start + at)).and_then(|_| file.read_exact(&mut data)).map_err(|e| format!("a game file could not be read: {e}"))?;
        Ok(data)
    }
}

enum Entry {
    /// Offsets of the entries in the folder.
    Folder(Vec<u64>),
    File { start: u64, size: u64 },
}

/// Content.ggpk is a list of records (u32 length, 4-letter tag, ...). PDIR = folder, FILE = file; both have
/// a UTF-16 name with its length in characters (including the end mark) and a 32-byte hash before it.
pub struct Ggpk {
    file: Part,
    root: Entry,
    /// Path of a folder → what is in it, by name in lower case.
    folders: HashMap<String, HashMap<String, Entry>>,
}

const UNKNOWN: &str = "Content.ggpk has an unknown format";

impl Ggpk {
    fn open(path: &Path) -> Result<Ggpk> {
        let file = Part::open(path)?;
        let head = file.read(0, 20)?;
        if &head[4..8] != b"GGPK" {
            return Err(UNKNOWN.into());
        }
        let (_, root) = entry(&file, u64_at(&head, 12).ok_or(UNKNOWN)?)?;
        Ok(Ggpk { file, root, folders: HashMap::new() })
    }

    fn file(&mut self, path: &str) -> Result<Part> {
        let missing = || format!("{path} is not in Content.ggpk");
        let full = format!("bundles2/{path}").to_lowercase();
        let mut key = String::new();
        let mut parts = full.split('/').peekable();
        while let Some(part) = parts.next() {
            if !self.folders.contains_key(&key) {
                let children = match key.rsplit_once('/') {
                    None => &self.root,
                    Some((above, name)) => self.folders.get(above).and_then(|f| f.get(name)).ok_or_else(missing)?,
                };
                let Entry::Folder(children) = children else { return Err(missing()) };
                let list = children.iter().map(|&at| entry(&self.file, at)).collect::<Result<_>>()?;
                self.folders.insert(key.clone(), list);
            }
            match self.folders[&key].get(part) {
                Some(&Entry::File { start, size }) if parts.peek().is_none() => return Ok(Part { file: self.file.file.clone(), start, size }),
                Some(Entry::Folder(_)) => key = format!("{key}/{part}"),
                _ => return Err(missing()),
            }
        }
        Err(missing())
    }
}

/// Name in lower case and content of the record at a position.
fn entry(file: &Part, at: u64) -> Result<(String, Entry)> {
    let head = file.read(at, 16)?;
    let number = |i| u32_at(&head, i).ok_or(UNKNOWN);
    let folder = match &head[4..8] {
        b"PDIR" => true,
        b"FILE" => false,
        _ => return Err(UNKNOWN.into()),
    };
    let name_size = u64::from(number(8)?) * 2;
    if !(2..=2048).contains(&name_size) {
        return Err(UNKNOWN.into());
    }
    let name_at = at + if folder { 16 } else { 12 } + 32;
    let name = utf16(&file.read(name_at, name_size as usize - 2)?).to_lowercase();
    let start = name_at + name_size;
    let size = (at + u64::from(number(0)?)).checked_sub(start).filter(|size| start + size <= file.size).ok_or(UNKNOWN)?;
    if !folder {
        return Ok((name, Entry::File { start, size }));
    }
    let list_size = u64::from(number(12)?) * 12;
    if list_size > size {
        return Err(UNKNOWN.into());
    }
    let list = file.read(start, list_size as usize)?;
    Ok((name, Entry::Folder(list.as_chunks::<12>().0.iter().filter_map(|c| u64_at(c, 4)).collect())))
}

pub fn utf16(data: &[u8]) -> String {
    char::decode_utf16(data.as_chunks().0.iter().map(|c| u16::from_le_bytes(*c))).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::TempDir;

    /// Small Content.ggpk: GGPK → root folder → Bundles2 → (Folders → a.bin, _.index.bin).
    fn ggpk() -> Vec<u8> {
        fn add(out: &mut Vec<u8>, tag: &[u8], name: &str, count: Option<usize>, body: &[u8]) -> u64 {
            let at = out.len();
            out.extend([0; 4]);
            out.extend(tag);
            out.extend((name.len() as u32 + 1).to_le_bytes());
            out.extend(count.iter().flat_map(|&c| (c as u32).to_le_bytes()));
            out.extend([0; 32]);
            out.extend(name.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
            out.extend(body);
            let length = (out.len() - at) as u32;
            out[at..at + 4].copy_from_slice(&length.to_le_bytes());
            at as u64
        }
        fn folder(out: &mut Vec<u8>, name: &str, children: &[u64]) -> u64 {
            let body: Vec<u8> = children.iter().flat_map(|c| [&[0; 4][..], &c.to_le_bytes()].concat()).collect();
            add(out, b"PDIR", name, Some(children.len()), &body)
        }
        let mut out = [&28u32.to_le_bytes()[..], b"GGPK", &3u32.to_le_bytes(), &[0; 16]].concat();
        let a = add(&mut out, b"FILE", "a.bin", None, b"inner");
        let index = add(&mut out, b"FILE", "_.index.bin", None, b"index");
        let folders = folder(&mut out, "Folders", &[a]);
        let bundles = folder(&mut out, "Bundles2", &[folders, index]);
        let top = folder(&mut out, "", &[bundles]);
        out[12..20].copy_from_slice(&top.to_le_bytes());
        out
    }

    fn read(source: &mut GameSource, path: &str) -> Result<Vec<u8>> {
        let part = source.file(path)?;
        part.read(0, part.size as usize)
    }

    #[test]
    fn reads_bundle_files_from_a_folder() {
        let root = TempDir::new("folder");
        root.write("Bundles2/_.index.bin", "index");
        let mut source = GameSource::open(root.path()).unwrap();
        assert_eq!(read(&mut source, "_.index.bin").unwrap(), b"index");
        assert!(source.file("_.index.bin").unwrap().read(1, 5).unwrap_err().contains("cut off"));
    }

    #[test]
    fn reads_bundle_files_from_content_ggpk() {
        let root = TempDir::new("ggpk");
        root.write("Content.ggpk", ggpk());
        let mut source = GameSource::open(root.path()).unwrap();
        assert_eq!(read(&mut source, "_.index.bin").unwrap(), b"index");
        assert_eq!(read(&mut source, "folders/a.bin").unwrap(), b"inner");
        assert!(read(&mut source, "Folders/missing.bin").unwrap_err().contains("missing.bin"));
        assert!(read(&mut source, "Folders").is_err());
        assert!(read(&mut source, "_.index.bin/x").is_err());
    }

    #[test]
    fn a_damaged_content_ggpk_gives_an_error_or_the_right_length() {
        let root = TempDir::new("damaged");
        let good = ggpk();
        for i in 0..good.len() {
            let mut bad = good.clone();
            bad[i] ^= 0xff;
            root.write("Content.ggpk", &bad);
            if let Ok(mut source) = GameSource::open(root.path()) {
                assert!(read(&mut source, "folders/a.bin").is_ok_and(|d| d.len() < good.len()) || read(&mut source, "folders/a.bin").is_err());
            }
        }
        root.write("Content.ggpk", &good[..good.len() - 1]);
        assert!(GameSource::open(root.path()).is_err());
    }
}
