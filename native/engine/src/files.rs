//! Path of Building's files: packed in the portable exe, or a normal folder "pob" beside the exe.
use std::{cell::RefCell, path::PathBuf};
#[cfg(feature = "portable")]
use std::{collections::HashMap, ops::Range};

#[cfg(feature = "portable")]
static PACKED: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/pob.zst"));

pub enum Files {
    #[cfg(feature = "portable")]
    Packed { index: HashMap<String, Range<usize>>, data: RefCell<Option<Vec<u8>>> },
    Folder { root: PathBuf, last: RefCell<Vec<u8>> },
}

impl Files {
    pub fn open() -> Result<Self, String> {
        #[cfg(feature = "portable")]
        {
            let data = unpack()?;
            let mut index = HashMap::new();
            let number = |i: usize| u32::from_le_bytes(data[i..i + 4].try_into().unwrap()) as usize;
            let mut i = 0;
            while i < data.len() {
                let (name, len) = (number(i), number(i + 4));
                let start = i + 8 + name;
                index.insert(String::from_utf8_lossy(&data[i + 8..start]).into_owned(), start..start + len);
                i = start + len;
            }
            Ok(Files::Packed { index, data: RefCell::new(Some(data)) })
        }
        #[cfg(not(feature = "portable"))]
        {
            let beside = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join("pob")));
            let source = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../vendor/PathOfBuilding-PoE2"));
            let root = beside
                .into_iter()
                .chain(cfg!(debug_assertions).then_some(source))
                .find(|p| p.join("src/HeadlessWrapper.lua").is_file())
                .ok_or("The folder \"pob\" with Path of Building is missing beside the program. Unpack the whole folder again.")?;
            Ok(Files::Folder { root, last: RefCell::default() })
        }
    }

    /// The content of a file (name in lower case, with "/"), or None.
    pub fn with<T>(&self, name: &str, f: impl FnOnce(Option<&[u8]>) -> T) -> T {
        match self {
            #[cfg(feature = "portable")]
            Files::Packed { index, data } => {
                let Some(range) = index.get(name) else { return f(None) };
                let mut data = data.borrow_mut();
                if data.is_none() {
                    *data = unpack().ok();
                }
                f(data.as_ref().map(|d| &d[range.clone()]))
            }
            Files::Folder { root, last } => {
                let inside = !name.split('/').any(|p| p == ".." || p.contains(':'));
                match inside.then(|| std::fs::read(root.join(name))) {
                    Some(Ok(content)) => {
                        *last.borrow_mut() = content;
                        f(Some(&last.borrow()))
                    }
                    _ => f(None),
                }
            }
        }
    }

    /// Frees the unpacked files (58 MB). PoB reads almost all of them once, at its start.
    pub fn release(&self) {
        match self {
            #[cfg(feature = "portable")]
            Files::Packed { data, .. } => *data.borrow_mut() = None,
            Files::Folder { last, .. } => *last.borrow_mut() = Vec::new(),
        }
    }
}

#[cfg(feature = "portable")]
fn unpack() -> Result<Vec<u8>, String> {
    zstd::decode_all(PACKED).map_err(|e| format!("Path of Building could not be unpacked: {e}"))
}
