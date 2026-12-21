//! The game's packed files: bundles (Oodle, in chunks of 256 KiB) and the index of all files in them.
use crate::source::{GameSource, Part};
use crate::{u32_at, Result};
use oozextract::Extractor;
use std::collections::HashMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;

const CHUNK_SIZES: usize = 60;
const MAX_CHUNK: usize = 1 << 24;
/// The largest single read is the file list of the index (some 100 MB); more is a damaged file.
const MAX_READ: usize = 1 << 28;

/// Read access to one bundle; only the chunks that are needed are read and unpacked.
struct Bundle {
    file: Part,
    size: usize,
    chunk_size: usize,
    /// Position and packed size of each chunk.
    chunks: Vec<(u64, usize)>,
    /// Number and content of the chunk unpacked last.
    last: Option<(usize, Vec<u8>)>,
    extractor: Extractor,
}

impl Bundle {
    fn open(file: Part) -> Result<Bundle> {
        let unknown = || "a bundle has an unknown format".to_string();
        let head = file.read(0, CHUNK_SIZES)?;
        let number = |at| u32_at(&head, at).map(|n| n as usize).ok_or_else(unknown);
        let (size, count, chunk_size) = (number(0)?, number(36)?, number(40)?);
        if !(1..=MAX_CHUNK).contains(&chunk_size) || count != size.div_ceil(chunk_size) {
            return Err(unknown());
        }
        let sizes = file.read(CHUNK_SIZES as u64, count * 4)?;
        let mut at = (CHUNK_SIZES + sizes.len()) as u64;
        let chunk = |s: &[u8; 4]| {
            let packed = u32::from_le_bytes(*s);
            at += u64::from(packed);
            (at - u64::from(packed), packed as usize)
        };
        let chunks = sizes.as_chunks().0.iter().map(chunk).collect();
        Ok(Bundle { file, size, chunk_size, chunks, last: None, extractor: Extractor::new() })
    }

    fn read(&mut self, at: usize, size: usize) -> Result<Vec<u8>> {
        let end = at.checked_add(size).filter(|&end| end <= self.size && size <= MAX_READ).ok_or("a bundle is smaller than its index says")?;
        let mut out = Vec::with_capacity(size);
        while at + out.len() < end {
            let next = at + out.len();
            let first = next / self.chunk_size * self.chunk_size;
            let chunk = self.chunk(next / self.chunk_size)?;
            out.extend_from_slice(&chunk[next - first..chunk.len().min(end - first)]);
        }
        Ok(out)
    }

    fn chunk(&mut self, i: usize) -> Result<&[u8]> {
        if self.last.as_ref().is_none_or(|(n, _)| *n != i) {
            let (at, packed) = self.chunks[i];
            let packed = self.file.read(at, packed)?;
            let mut raw = vec![0; self.chunk_size.min(self.size - i * self.chunk_size)];
            // The unpacker is made for good data: a panic in it must only cost this picture.
            let done = catch_unwind(AssertUnwindSafe(|| self.extractor.read_from_slice(&packed, &mut raw)));
            if !matches!(done, Ok(Ok(n)) if n == raw.len()) {
                self.extractor = Extractor::new();
                return Err("a bundle could not be unpacked".into());
            }
            self.last = Some((i, raw));
        }
        Ok(self.last.as_ref().map_or(&[], |(_, raw)| raw))
    }
}

/// Where a file is: number of the bundle, position and size in it.
type Place = (usize, usize, usize);

const FILE_RECORD: usize = 20;

/// Read-only access to the installed game's files.
pub struct GameFiles {
    source: GameSource,
    bundles: Vec<String>,
    /// Hash of the path (u64), bundle, position, size (u32 each) of every file.
    files: Vec<u8>,
    /// Results of the search in `files`, which takes some milliseconds.
    found: HashMap<String, Option<Place>>,
}

impl GameFiles {
    pub fn open(game_dir: &Path) -> Result<GameFiles> {
        let mut source = GameSource::open(game_dir)?;
        let mut index = Bundle::open(source.file("_.index.bin")?)?;
        let mut at = 0;
        let mut take = |size: usize| {
            at += size;
            index.read(at - size, size)
        };
        let number = |data: Vec<u8>| u32_at(&data, 0).unwrap_or(0) as usize;
        let mut bundles = Vec::new();
        for _ in 0..number(take(4)?) {
            let length = number(take(4)?);
            bundles.push(String::from_utf8_lossy(&take(length)?).into_owned());
            take(4)?; // unpacked size
        }
        let count = number(take(4)?);
        let files = take(count * FILE_RECORD)?;
        // The rest of the index, the names of all files, is not needed.
        Ok(GameFiles { source, bundles, files, found: HashMap::new() })
    }

    fn place(&mut self, path: &str) -> Option<Place> {
        let path = path.to_lowercase();
        if let Some(place) = self.found.get(&path) {
            return *place;
        }
        let hash = murmur64a(path.as_bytes()).to_le_bytes();
        let record = self.files.as_chunks::<FILE_RECORD>().0.iter().find(|r| r[..8] == hash);
        let number = |r: &[u8], at| u32_at(r, at).map(|n| n as usize);
        let place = record.and_then(|r| Some((number(r, 8)?, number(r, 12)?, number(r, 16)?)));
        self.found.insert(path, place);
        place
    }

    pub fn exists(&mut self, path: &str) -> bool {
        !path.is_empty() && self.place(path).is_some()
    }

    pub fn read(&mut self, path: &str) -> Result<Vec<u8>> {
        let (bundle, at, size) = self.place(path).ok_or_else(|| format!("{path} is not in the game files"))?;
        let bundle = self.bundles.get(bundle).ok_or_else(|| format!("{path} is in an unknown bundle"))?;
        let part = self.source.file(&format!("{bundle}.bundle.bin"))?;
        Bundle::open(part).and_then(|mut b| b.read(at, size)).map_err(|e| format!("{path}: {e}"))
    }
}

/// MurmurHash64A with the game's seed.
fn murmur64a(data: &[u8]) -> u64 {
    const M: u64 = 0xc6a4_a793_5bd1_e995;
    let mut h = 0x1337_b33f ^ (data.len() as u64).wrapping_mul(M);
    let (words, rest) = data.as_chunks();
    for word in words {
        let k = u64::from_le_bytes(*word).wrapping_mul(M);
        h = (h ^ (k ^ (k >> 47)).wrapping_mul(M)).wrapping_mul(M);
    }
    if !rest.is_empty() {
        h = rest.iter().enumerate().fold(h, |h, (i, &b)| h ^ (u64::from(b) << (8 * i))).wrapping_mul(M);
    }
    h = (h ^ (h >> 47)).wrapping_mul(M);
    h ^ (h >> 47)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::tests::TempDir;

    /// A bundle with stored (not packed) chunks.
    pub fn bundle(data: &[u8]) -> Vec<u8> {
        let chunks: Vec<_> = data.chunks(0x40000).map(|c| [&[0xcc, 6][..], c].concat()).collect();
        let mut out = vec![0; CHUNK_SIZES];
        out[..4].copy_from_slice(&(data.len() as u32).to_le_bytes());
        out[36..40].copy_from_slice(&(chunks.len() as u32).to_le_bytes());
        out[40..44].copy_from_slice(&0x40000u32.to_le_bytes());
        out.extend(chunks.iter().flat_map(|c| (c.len() as u32).to_le_bytes()));
        out.extend(chunks.concat());
        out
    }

    /// Writes a small game: one bundle "A" with the given files.
    pub fn game(root: &TempDir, files: &[(&str, &[u8])]) {
        let number = |n: usize| (n as u32).to_le_bytes();
        let mut index = [&number(1)[..], &number(1), b"A", &number(0), &number(files.len())].concat();
        let mut data = Vec::new();
        for (path, content) in files {
            index.extend(murmur64a(path.to_lowercase().as_bytes()).to_le_bytes());
            index.extend([number(0), number(data.len()), number(content.len())].concat());
            data.extend_from_slice(content);
        }
        root.write("Bundles2/_.index.bin", bundle(&index));
        root.write("Bundles2/A.bundle.bin", bundle(&data));
    }

    #[test]
    fn hashes_like_the_typescript_version() {
        // Results of murmur64a in the npm package pathofexile-dat.
        assert_eq!(murmur64a(b""), 0xf42a_94e6_9cff_42fe);
        assert_eq!(murmur64a(b"data/balance/words.datc64"), 0xd090_3f2f_5f99_837a);
        assert_eq!(murmur64a(b"art/2ditems/belts/x.dds"), 0xf4a7_2815_36e6_d169);
    }

    #[test]
    fn reads_files_also_across_chunks() {
        let root = TempDir::new("bundle");
        let big: Vec<u8> = (0..0x80000u32).map(|i| (i / 7) as u8).collect();
        game(&root, &[("a.txt", b"first"), ("Dir/Big.bin", &big[5..]), ("empty", b"")]);
        let mut files = GameFiles::open(root.path()).unwrap();
        assert_eq!(files.read("A.TXT").unwrap(), b"first");
        assert!(files.read("dir/big.bin").unwrap() == big[5..]);
        assert_eq!(files.read("empty").unwrap(), b"");
        assert!(files.exists("a.txt") && !files.exists("") && !files.exists("b.txt"));
        assert!(files.read("b.txt").unwrap_err().contains("not in the game files"));
    }

    #[test]
    fn damaged_files_give_an_error() {
        let root = TempDir::new("broken");
        game(&root, &[("a.txt", b"first")]);
        let index = std::fs::read(root.path().join("Bundles2/_.index.bin")).unwrap();
        for i in 0..index.len() {
            let mut bad = index.clone();
            bad[i] ^= 0xff;
            root.write("Bundles2/_.index.bin", &bad);
            if let Ok(mut files) = GameFiles::open(root.path()) {
                assert!(files.read("a.txt").is_ok_and(|d| d.len() <= 5) || files.read("a.txt").is_err());
            }
        }
        for length in 0..index.len() {
            root.write("Bundles2/_.index.bin", &index[..length]);
            assert!(GameFiles::open(root.path()).is_err());
        }
    }
}
