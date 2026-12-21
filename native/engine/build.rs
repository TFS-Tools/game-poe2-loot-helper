//! Feature "portable": packs the Path of Building files into one archive that goes into the exe.
use std::{env, fs, path::Path};

/// Files the calculation needs: PoB's Lua code and data, without pictures and developer tools.
/// scripts/dist.ps1 copies the same files for the folder version.
fn wanted(path: &str) -> bool {
    let lower = path.to_lowercase();
    (lower.starts_with("src/") || lower.starts_with("runtime/lua/"))
        && !lower.starts_with("src/assets/")
        && !lower.starts_with("src/export/")
        && ![".png", ".jpg", ".zst", ".md"].iter().any(|e| lower.ends_with(e))
        && !lower.contains("/.git")
}

fn collect(root: &Path, dir: &Path, out: &mut Vec<(String, Vec<u8>)>) {
    let mut entries: Vec<_> = fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())).flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let path = e.path();
        if path.is_dir() {
            collect(root, &path, out);
        } else {
            let name = path.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
            if wanted(&name) {
                out.push((name.to_lowercase(), fs::read(&path).unwrap()));
            }
        }
    }
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if env::var_os("CARGO_FEATURE_PORTABLE").is_none() {
        return;
    }
    let pob = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../vendor/PathOfBuilding-PoE2");
    println!("cargo:rerun-if-changed={}", pob.join("src").display());
    let mut files = Vec::new();
    for dir in ["src", "runtime/lua"] {
        collect(&pob, &pob.join(dir), &mut files);
    }
    let mut data = Vec::new();
    for (name, content) in files {
        data.extend((name.len() as u32).to_le_bytes());
        data.extend((content.len() as u32).to_le_bytes());
        data.extend(name.as_bytes());
        data.extend(content);
    }
    let packed = zstd::encode_all(&data[..], 19).unwrap();
    fs::write(Path::new(&env::var("OUT_DIR").unwrap()).join("pob.zst"), packed).unwrap();
}
