//! A new version: found on the releases page, and after the user's click downloaded, checked, put in the place of the
//! running one and started.
use crate::win;
use base::{http::Http, util::compare_versions};
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

/// Only files of this address are ever installed.
const FILES: &str = "https://github.com/TFS-Tools/game-poe2-loot-helper/releases/download/";
const MAX_BYTES: u64 = 200_000_000;
/// The new version gets this word: it waits for the end of the old one.
pub const AFTER_UPDATE: &str = "--after-update";

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    /// Its page on GitHub.
    pub page: String,
    /// The file for this kind of installation. None: only the page can be opened.
    pub file: Option<Asset>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Asset {
    url: String,
    size: u64,
    /// SHA-256 as GitHub calculated it at the upload.
    sha256: String,
}

/// The newest release, if it is newer than this program.
pub fn newer(v: &Value, own: &str, portable: bool) -> Option<Release> {
    let page = v["html_url"].as_str().filter(|u| u.starts_with("https://github.com/"))?;
    let assets = || v["assets"].as_array().into_iter().flatten();
    // The version is in the names of the files; the tag can be any word.
    let named = |suffix: &str| {
        assets().find_map(|a| {
            let version = a["name"].as_str()?.strip_prefix("PoE2-Loot-Helper-")?.strip_suffix(suffix)?;
            version.bytes().all(|b| b.is_ascii_digit() || b == b'.').then_some((version, a))
        })
    };
    let found = named(if portable { ".exe" } else { ".zip" });
    let version = found.map_or_else(|| v["tag_name"].as_str().unwrap_or("").trim_start_matches('v'), |f| f.0);
    if compare_versions(version, own) <= 0 {
        return None;
    }
    let file = found.and_then(|(_, a)| {
        let url = a["browser_download_url"].as_str().filter(|u| u.starts_with(FILES))?;
        let sha256 = a["digest"].as_str()?.strip_prefix("sha256:").filter(|h| h.len() == 64)?;
        Some(Asset { url: url.into(), size: a["size"].as_u64().filter(|s| (1..=MAX_BYTES).contains(s))?, sha256: sha256.to_lowercase() })
    });
    Some(Release { version: version.into(), page: page.into(), file })
}

/// The downloaded file, if it is the one that was published. `progress`: 0 to 100.
pub fn download(web: &dyn Http, file: &Asset, progress: &dyn Fn(u8)) -> Result<Vec<u8>, String> {
    let data = web.download(&file.url, file.size, &|n| progress((n * 100 / file.size).min(100) as u8))?;
    if data.len() as u64 != file.size || win::sha256(&data).as_deref() != Some(file.sha256.as_str()) {
        return Err("The downloaded file is damaged. Nothing was changed.".into());
    }
    Ok(data)
}

fn beside(path: &Path, end: &str) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(end);
    path.with_file_name(name)
}

fn remove(path: &Path) -> std::io::Result<()> {
    if path.is_dir() {
        fs::remove_dir_all(path)
    } else if path.exists() {
        fs::remove_file(path)
    } else {
        Ok(())
    }
}

/// Puts the new files in the place of the old ones. The exe keeps its name, so that shortcuts and the AI connection
/// still work. Windows can rename a running program, but not delete it: the old files stay as "….old" until the next start.
/// If something fails, all old files go back.
pub fn install(exe: &Path, data: &[u8], portable: bool) -> Result<(), String> {
    let write = |e: std::io::Error| format!("The new version could not be written: {e}. Nothing was changed.");
    let dir = exe.parent().ok_or("The folder of the program was not found.")?;
    let work = beside(exe, ".new");
    remove(&work).map_err(write)?;
    let result = (|| {
        let mut files = Vec::new(); // new, place
        if portable {
            if !data.starts_with(b"MZ") {
                return Err("The downloaded file is not a program. Nothing was changed.".to_string());
            }
            fs::write(&work, data).map_err(write)?;
            files.push((work.clone(), exe.to_path_buf()));
        } else {
            if !dir.join("pob").is_dir() {
                return Err("The folder \"pob\" is not beside the program. Download the new version from the page.".into());
            }
            fs::create_dir(&work).map_err(write)?;
            let zip = work.join("new.zip");
            fs::write(&zip, data).map_err(write)?;
            win::unpack(&zip, &work)?;
            // The zip has one folder with everything.
            let inside = fs::read_dir(&work).map_err(write)?.flatten().map(|e| e.path()).find(|p| p.is_dir()).ok_or("The downloaded folder is empty.")?;
            for path in fs::read_dir(&inside).map_err(write)?.flatten().map(|e| e.path()) {
                let program = path.extension().is_some_and(|e| e == "exe");
                let place = if program { exe.to_path_buf() } else { dir.join(path.file_name().unwrap_or_default()) };
                files.push((path, place));
            }
            if !inside.join("pob/src/HeadlessWrapper.lua").is_file() || files.iter().filter(|f| f.1 == exe).count() != 1 {
                return Err("The downloaded folder is not complete. Nothing was changed.".into());
            }
        }
        exchange(&files)
    })();
    let _ = remove(&work);
    result
}

fn exchange(files: &[(PathBuf, PathBuf)]) -> Result<(), String> {
    let mut done: Vec<&PathBuf> = Vec::new();
    for (new, place) in files {
        let old = beside(place, ".old");
        let step = (|| {
            remove(&old)?;
            let had = place.exists();
            if had {
                fs::rename(place, &old)?;
            }
            fs::rename(new, place).inspect_err(|_| {
                if had {
                    let _ = fs::rename(&old, place);
                }
            })
        })();
        if let Err(e) = step {
            for place in done.into_iter().rev() {
                let _ = remove(place);
                let _ = fs::rename(beside(place, ".old"), place);
            }
            return Err(format!("The new version could not be installed: {e}. The old version is still there."));
        }
        done.push(place);
    }
    Ok(())
}

/// Deletes the old files of the last update. A file that is still in use goes at a later start.
pub fn clean_up(exe: &Path) {
    let Some(dir) = exe.parent() else { return };
    for place in [exe.to_path_buf(), dir.join("pob"), dir.join("LICENSE.txt"), dir.join("licenses.txt")] {
        let _ = remove(&beside(&place, ".old"));
    }
}

pub fn start(exe: &Path) -> Result<(), String> {
    Command::new(exe).arg(AFTER_UPDATE).current_dir(exe.parent().unwrap_or(exe)).spawn().map(drop).map_err(|e| format!("The new version could not be started: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use base::http::{Request, Response};
    use serde_json::json;

    fn release(tag: &str, version: &str, data: &[u8]) -> Value {
        let asset = |end: &str| {
            let name = format!("PoE2-Loot-Helper-{version}{end}");
            json!({"name": name, "size": data.len(), "digest": format!("sha256:{}", win::sha256(data).unwrap()), "browser_download_url": format!("{FILES}{tag}/{name}")})
        };
        json!({"tag_name": tag, "html_url": "https://github.com/TFS-Tools/game-poe2-loot-helper/releases/tag/x", "assets": [asset("-source.zip"), asset(".exe"), asset(".zip")]})
    }

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("loot-helper-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn finds_the_file_for_this_installation() {
        assert_eq!(win::sha256(b"abc").unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        let r = newer(&release("Release", "0.3.0", b"MZ"), "0.2.9", true).unwrap();
        assert!(r.version == "0.3.0" && r.file.unwrap().url.ends_with("/PoE2-Loot-Helper-0.3.0.exe"));
        assert!(newer(&release("v0.3.0", "0.3.0", b"MZ"), "0.2.9", false).unwrap().file.unwrap().url.ends_with("/PoE2-Loot-Helper-0.3.0.zip"));
        assert_eq!(newer(&release("v0.2.9", "0.2.9", b"MZ"), "0.2.9", true), None);
        // Without a check sum, or from another address: only the page.
        for (key, value) in [("digest", Value::Null), ("browser_download_url", json!("https://example.com/PoE2-Loot-Helper-0.3.0.exe"))] {
            let mut v = release("v0.3.0", "0.3.0", b"MZ");
            v["assets"][1][key] = value;
            assert_eq!(newer(&v, "0.2.9", true).unwrap().file, None);
        }
    }

    #[test]
    fn replaces_the_program_only_with_the_published_file() {
        let new = b"MZ new".to_vec();
        let file = newer(&release("v0.3.0", "0.3.0", &new), "0.2.9", true).unwrap().file.unwrap();
        let server = |body: Vec<u8>| move |_: &Request| Ok(Response { status: 200, body: body.clone(), ..Default::default() });
        assert!(download(&server(b"MZ bad".to_vec()), &file, &|_| ()).unwrap_err().contains("damaged"));
        let data = download(&server(new.clone()), &file, &|_| ()).unwrap();

        let dir = folder("update");
        let exe = dir.join("My name.exe");
        fs::write(&exe, "old").unwrap();
        assert!(install(&exe, b"<html>", true).is_err());
        assert_eq!(fs::read(&exe).unwrap(), b"old");
        install(&exe, &data, true).unwrap();
        assert_eq!(fs::read(&exe).unwrap(), new);
        assert_eq!(fs::read(dir.join("My name.exe.old")).unwrap(), b"old");
        clean_up(&exe);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);

        // The second file cannot be put in place: the first one goes back.
        let (a, b) = (dir.join("a.new"), dir.join("a"));
        fs::write(&a, "2").unwrap();
        fs::write(&b, "1").unwrap();
        assert!(exchange(&[(a, b.clone()), (dir.join("missing"), exe.clone())]).is_err());
        assert!(fs::read(&b).unwrap() == b"1" && fs::read(&exe).unwrap() == new);
        fs::remove_dir_all(&dir).unwrap();
    }

    /// LOOT_HELPER_UPDATE = folder with "old.exe" (portable) and "folder" (the other version): both get the newest
    /// published version from GitHub while the old program runs.
    #[test]
    #[ignore = "uses the network and starts the program"]
    fn live_update() {
        let dir = PathBuf::from(std::env::var_os("LOOT_HELPER_UPDATE").expect("LOOT_HELPER_UPDATE"));
        let web = base::http::Web::default();
        let latest = web.send(&base::http::Request::get(crate::core::RELEASES)).unwrap().json().unwrap();
        for (exe, portable) in [(dir.join("old.exe"), true), (dir.join("folder/PoE2 Loot Helper.exe"), false)] {
            let before = fs::read(&exe).unwrap();
            let mut old = Command::new(&exe).env("LOOT_HELPER_TEST", "1").env("LOOT_HELPER_DATA", dir.join("data")).spawn().unwrap();
            std::thread::sleep(std::time::Duration::from_secs(4));
            let r = newer(&latest, "0.0.1", portable).unwrap();
            let last = std::cell::Cell::new(0);
            let data = download(&web, &r.file.unwrap(), &|p| last.set(p)).unwrap();
            let done = install(&exe, &data, portable);
            let running = old.try_wait().unwrap().is_none();
            old.kill().unwrap();
            old.wait().unwrap();
            done.unwrap();
            assert!(running && last.get() == 100 && fs::read(&exe).unwrap() != before);
            clean_up(&exe);
            assert!(!beside(&exe, ".old").exists() && !beside(&exe, ".new").exists());
            let mut new = Command::new(&exe).arg(AFTER_UPDATE).env("LOOT_HELPER_TEST", "1").env("LOOT_HELPER_DATA", dir.join("data")).spawn().unwrap();
            std::thread::sleep(std::time::Duration::from_secs(6));
            let running = new.try_wait().unwrap().is_none();
            let _ = new.kill();
            new.wait().unwrap();
            assert!(running, "version {} does not run", r.version);
            println!("{} -> {}", exe.display(), r.version);
        }
    }
}
