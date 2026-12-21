//! Build files that Path of Building 2 saves on this computer (Ctrl+S in PoB). They are only read.
use base::buildcode::has_root;
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

pub const MAX_BUILD_FILE: u64 = 20_000_000;

#[derive(Clone, Debug, PartialEq)]
pub struct PobBuildFile {
    pub path: PathBuf,
    /// File name without .xml, as PoB lists it.
    pub name: String,
    /// Last saved (ms since 1970).
    pub mtime: i64,
    pub level: Option<f64>,
    pub class_name: Option<String>,
}

fn modified(path: &Path) -> Option<i64> {
    let t = fs::metadata(path).ok()?.modified().ok()?;
    Some(t.duration_since(UNIX_EPOCH).ok()?.as_millis() as i64)
}

fn attr<'a>(element: &'a str, name: &str) -> Option<&'a str> {
    let start = element.find(&format!(" {name}=\""))? + name.len() + 3;
    element[start..].split('"').next()
}

/// PoB 2's build folder: "<Documents>/Path of Building (PoE2)/Builds", unless a different folder is set in
/// PoB's options (Settings.xml, attribute buildPath).
pub fn builds_dir(documents: &Path) -> PathBuf {
    let user = documents.join("Path of Building (PoE2)");
    let custom = fs::read_to_string(user.join("Settings.xml")).ok().and_then(|s| Some(attr(&s.replace(['\n', '\t'], " "), "buildPath")?.trim_end_matches(['\\', '/']).to_string()));
    match custom {
        Some(p) if !p.is_empty() && Path::new(&p).is_dir() => p.into(),
        _ => user.join("Builds"),
    }
}

/// Level and class from the beginning of a build file; None if it is not a PoE2 build.
pub fn describe_head(head: &str) -> Option<(Option<f64>, Option<String>)> {
    if !has_root(head, "PathOfBuilding2") {
        return None;
    }
    let build = head.find("<Build ").map(|i| head[i..].split('>').next().unwrap_or("").replace(['\n', '\t'], " ")).unwrap_or_default();
    let level = attr(&build, "level").and_then(|l| l.parse().ok()).filter(|l| *l > 0.0);
    let class = attr(&build, "ascendClassName").filter(|a| *a != "None" && !a.is_empty()).or(attr(&build, "className"));
    Some((level, class.filter(|c| !c.is_empty()).map(str::to_string)))
}

fn read_head(path: &Path) -> Option<String> {
    let mut buf = Vec::new();
    fs::File::open(path).ok()?.take(4096).read_to_end(&mut buf).ok()?;
    Some(String::from_utf8_lossy(&buf).into_owned())
}

fn is_xml(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("xml"))
}

/// PoE2 builds in the folder and its sub-folders (PoB allows folders), newest first.
pub fn list_build_files(dir: &Path) -> Vec<PobBuildFile> {
    fn walk(dir: &Path, depth: usize, out: &mut Vec<PobBuildFile>) {
        for e in fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = e.path();
            let Ok(meta) = e.metadata() else { continue };
            if meta.is_dir() {
                if depth > 0 {
                    walk(&path, depth - 1, out);
                }
            } else if is_xml(&path) && meta.len() <= MAX_BUILD_FILE {
                if let Some((level, class_name)) = read_head(&path).and_then(|h| describe_head(&h)) {
                    out.push(PobBuildFile { name: stem(&path), mtime: modified(&path).unwrap_or(0), path, level, class_name });
                }
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, 2, &mut out);
    out.sort_by_key(|f| std::cmp::Reverse(f.mtime));
    out
}

/// File name without .xml.
pub fn stem(path: &Path) -> String {
    path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Reads a saved build: XML and the time it was saved. The error is a text for the user.
pub fn read_build_file(path: &Path) -> Result<(String, i64), String> {
    if !is_xml(path) {
        return Err("Choose a Path of Building build file (.xml).".into());
    }
    let size = fs::metadata(path).map_err(|_| "The build file no longer exists. Choose it again on the Build source page.")?.len();
    if size > MAX_BUILD_FILE {
        return Err("This file is too large for a build file.".into());
    }
    let raw = fs::read(path).map_err(|e| format!("The build file could not be read: {e}"))?;
    let xml = String::from_utf8_lossy(&raw).into_owned();
    if !has_root(&xml, "PathOfBuilding2") {
        return Err(if has_root(&xml, "PathOfBuilding") {
            "This is a Path of Exile 1 build. Choose a build from Path of Building for PoE2.".into()
        } else {
            "This file is not a Path of Building 2 build.".into()
        });
    }
    // PoB writes the file in place: right after a save it can still be incomplete.
    if !xml.trim_end().ends_with("</PathOfBuilding2>") {
        return Err("The build file is incomplete (still being saved?).".into());
    }
    Ok((xml, modified(path).unwrap_or(0)))
}

/// Tells when PoB saved the file again. Called about once a second; one look at the file's time is cheap.
#[derive(Default)]
pub struct Watch {
    path: Option<PathBuf>,
    /// Time of the state that is loaded, and of a newer one that must stay the same for one more look.
    loaded: i64,
    seen: i64,
}

impl Watch {
    pub fn start(&mut self, path: &Path, loaded: i64) {
        *self = Watch { path: Some(path.into()), loaded, seen: loaded };
    }
    pub fn stop(&mut self) {
        self.path = None;
    }
    /// The file, if it was saved again and the save is over.
    pub fn changed(&mut self) -> Option<PathBuf> {
        let path = self.path.as_ref()?;
        let now = modified(path)?;
        if now == self.loaded {
            return None;
        }
        if now != self.seen {
            self.seen = now;
            return None;
        }
        self.loaded = now;
        Some(path.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BUILD: &str = "<?xml version=\"1.0\"?>\n<PathOfBuilding2>\n\t<Build level=\"92\" className=\"Ranger\" ascendClassName=\"Deadeye\">\n\t</Build>\n</PathOfBuilding2>\n";

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("loot-helper-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn describes_a_build_by_its_first_lines() {
        assert_eq!(describe_head(BUILD), Some((Some(92.0), Some("Deadeye".into()))));
        assert_eq!(describe_head(&BUILD.replace("Deadeye", "None")).unwrap().1.as_deref(), Some("Ranger"));
        assert_eq!(describe_head("<PathOfBuilding><Build level=\"1\"/></PathOfBuilding>"), None);
        assert_eq!(describe_head("<PathOfBuilding2>"), Some((None, None)));
    }

    #[test]
    fn lists_builds_and_refuses_other_files() {
        let d = folder("list");
        fs::create_dir_all(d.join("sub")).unwrap();
        fs::write(d.join("a.xml"), BUILD).unwrap();
        fs::write(d.join("sub/b.XML"), BUILD).unwrap();
        fs::write(d.join("poe1.xml"), "<PathOfBuilding>\n</PathOfBuilding>").unwrap();
        fs::write(d.join("half.xml"), &BUILD[..80]).unwrap();
        fs::write(d.join("note.txt"), BUILD).unwrap();
        let mut names: Vec<_> = list_build_files(&d).into_iter().map(|f| f.name).collect();
        names.sort();
        assert_eq!(names, ["a", "b", "half"]);
        assert!(read_build_file(&d.join("a.xml")).unwrap().0.contains("Deadeye"));
        for (file, text) in [("poe1.xml", "Path of Exile 1"), ("half.xml", "incomplete"), ("note.txt", "Choose a Path"), ("gone.xml", "no longer exists")] {
            assert!(read_build_file(&d.join(file)).unwrap_err().contains(text), "{file}");
        }
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn finds_the_folder_set_in_pob() {
        let d = folder("dir");
        assert_eq!(builds_dir(&d), d.join("Path of Building (PoE2)").join("Builds"));
        let mine = d.join("mine");
        fs::create_dir_all(&mine).unwrap();
        fs::create_dir_all(d.join("Path of Building (PoE2)")).unwrap();
        fs::write(d.join("Path of Building (PoE2)/Settings.xml"), format!("<PathOfBuilding2><Misc theme=\"x\" buildPath=\"{}\\\"/></PathOfBuilding2>", mine.display())).unwrap();
        assert_eq!(builds_dir(&d), mine);
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn reports_a_finished_save_once() {
        let d = folder("watch");
        let f = d.join("a.xml");
        fs::write(&f, BUILD).unwrap();
        let mut w = Watch::default();
        assert_eq!(w.changed(), None);
        w.start(&f, 5);
        assert_eq!((w.changed(), w.changed(), w.changed()), (None, Some(f.clone()), None));
        w.stop();
        assert_eq!(w.changed(), None);
        fs::remove_dir_all(d).unwrap();
    }
}
