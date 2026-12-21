//! Finds the installed game.
use crate::registry::{Registry, WindowsRegistry};
use std::fs;
use std::path::{Path, PathBuf};

const GAME: &str = "Path of Exile 2";

/// The installed game, from the places the launchers register it: Steam (all libraries), GGG's own
/// launcher, Epic, and the Windows list of installed programs. LOOT_HELPER_GAME_DIR overrides the search.
pub fn find_game_dir() -> Option<PathBuf> {
    if let Some(own) = std::env::var_os("LOOT_HELPER_GAME_DIR").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(own)).filter(|d| is_game(d));
    }
    let data = std::env::var_os("ProgramData").unwrap_or_else(|| "C:\\ProgramData".into());
    search(&WindowsRegistry, &Path::new(&data).join("Epic\\EpicGamesLauncher\\Data\\Manifests"))
}

fn search(registry: &impl Registry, epic_manifests: &Path) -> Option<PathBuf> {
    let steam = [("HKCU\\Software\\Valve\\Steam", "SteamPath"), ("HKLM\\SOFTWARE\\WOW6432Node\\Valve\\Steam", "InstallPath"), ("HKLM\\SOFTWARE\\Valve\\Steam", "InstallPath")];
    let steam = steam.into_iter().filter_map(|(key, name)| registry.text(key, name)).flat_map(|dir| steam_folders(Path::new(&dir)));

    let own = ["HKCU\\Software", "HKLM\\SOFTWARE\\WOW6432Node", "HKLM\\SOFTWARE"];
    let own = own.into_iter().filter_map(|root| registry.text(&format!("{root}\\GrindingGearGames\\{GAME}"), "InstallLocation"));

    let programs = ["HKCU\\Software", "HKLM\\SOFTWARE", "HKLM\\SOFTWARE\\WOW6432Node"].into_iter().flat_map(|root| {
        let list = format!("{root}\\Microsoft\\Windows\\CurrentVersion\\Uninstall");
        let entries = registry.subkeys(&list).into_iter().map(move |id| format!("{list}\\{id}"));
        entries.filter(|e| registry.text(e, "DisplayName").as_deref() == Some(GAME)).filter_map(|e| registry.text(&e, "InstallLocation"))
    });

    let launchers = steam.chain(own.map(PathBuf::from)).find(|d| is_game(d));
    launchers.or_else(|| epic_folders(epic_manifests).into_iter().chain(programs.map(PathBuf::from)).find(|d| is_game(d)))
}

/// Steam, Epic: Bundles2 folder. GGG's own launcher: one Content.ggpk file.
fn is_game(dir: &Path) -> bool {
    !dir.as_os_str().is_empty() && (dir.join("Bundles2\\_.index.bin").exists() || dir.join("Content.ggpk").exists())
}

fn steam_folders(steam: &Path) -> Vec<PathBuf> {
    // Without a library list: only the main folder.
    let list = fs::read(steam.join("steamapps\\libraryfolders.vdf")).unwrap_or_default();
    let libraries = steam_libraries(&String::from_utf8_lossy(&list));
    [steam.to_path_buf()].into_iter().chain(libraries).map(|l| l.join("steamapps\\common").join(GAME)).collect()
}

/// Library folders from Steam's libraryfolders.vdf: lines like `"path"  "D:\\Games"`.
fn steam_libraries(vdf: &str) -> Vec<PathBuf> {
    let values = vdf.split("\"path\"").skip(1).filter_map(|rest| rest.trim_start().strip_prefix('"')?.split_once('"'));
    values.map(|(path, _)| PathBuf::from(path.replace("\\\\", "\\"))).collect()
}

fn epic_folders(manifests: &Path) -> Vec<PathBuf> {
    let files = fs::read_dir(manifests).into_iter().flatten().flatten().map(|f| f.path());
    let folder = |file: PathBuf| {
        let manifest: serde_json::Value = serde_json::from_slice(&fs::read(file).ok()?).ok()?;
        (manifest["DisplayName"] == GAME).then(|| manifest["InstallLocation"].as_str().map(PathBuf::from))?
    };
    files.filter(|f| f.extension().is_some_and(|e| e == "item")).filter_map(folder).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::TempDir;
    use std::collections::BTreeMap;

    const UNINSTALL: &str = "HKLM\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall";
    const OWN: &str = "HKCU\\Software\\GrindingGearGames\\Path of Exile 2";

    /// (Key, name) → text; everything else does not exist.
    #[derive(Default)]
    struct Fake(BTreeMap<(String, String), String>);

    impl Fake {
        fn with(mut self, key: &str, name: &str, dir: impl AsRef<Path>) -> Self {
            self.0.insert((key.into(), name.into()), dir.as_ref().to_str().unwrap().into());
            self
        }
        fn program(self, id: &str, name: &str, dir: &Path) -> Self {
            let key = format!("{UNINSTALL}\\{id}");
            self.with(&key, "DisplayName", name).with(&key, "InstallLocation", dir)
        }
    }

    impl Registry for Fake {
        fn text(&self, key: &str, name: &str) -> Option<String> {
            self.0.get(&(key.into(), name.into())).cloned()
        }
        fn subkeys(&self, key: &str) -> Vec<String> {
            let mut names: Vec<_> = self.0.keys().filter_map(|(k, _)| Some(k.strip_prefix(key)?.strip_prefix('\\')?.split('\\').next()?.to_string())).collect();
            names.dedup();
            names
        }
    }

    /// Makes a folder look like the game.
    fn bundles(root: &TempDir, dir: &str) -> PathBuf {
        root.write(&format!("{dir}/Bundles2/_.index.bin"), "index");
        root.path().join(dir)
    }

    #[test]
    fn asks_the_real_registry() {
        let key = "HKLM\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion";
        assert!(Path::new(&WindowsRegistry.text(key, "SystemRoot").unwrap()).is_dir());
        assert!(WindowsRegistry.subkeys("HKLM\\SOFTWARE\\Microsoft\\Windows NT").iter().any(|k| k == "CurrentVersion"));
        assert_eq!(WindowsRegistry.text(key, "does not exist 4711"), None);
        assert_eq!(WindowsRegistry.text("HKCU\\Software\\does not exist 4711", "x"), None);
        assert!(WindowsRegistry.subkeys("HKCU\\Software\\does not exist 4711").is_empty());
    }

    #[test]
    fn reads_steam_library_folders() {
        assert_eq!(steam_libraries("\"path\"\t\t\"C:\\\\Steam\"\n\"path\"\t\t\"D:\\\\Games\""), [Path::new("C:\\Steam"), Path::new("D:\\Games")]);
    }

    #[test]
    fn finds_a_second_steam_library_also_if_only_the_machine_wide_key_exists() {
        let root = TempDir::new("steam");
        let game = bundles(&root, "lib 2\\steamapps\\common\\Path of Exile 2");
        let library = root.path().join("lib 2").to_str().unwrap().replace('\\', "\\\\");
        root.write("Steam/steamapps/libraryfolders.vdf", format!("\"path\" \"{library}\""));
        let registry = Fake::default().with("HKLM\\SOFTWARE\\WOW6432Node\\Valve\\Steam", "InstallPath", root.path().join("Steam"));
        assert_eq!(search(&registry, &root.path().join("none")), Some(game));
    }

    #[test]
    fn finds_the_folder_named_by_an_uninstall_entry_but_not_path_of_exile_1() {
        let root = TempDir::new("uninstall");
        let none = root.path().join("none");
        let one = bundles(&root, "one");
        root.write("two/Content.ggpk", "");
        let two = root.path().join("two");
        assert_eq!(search(&Fake::default().program("1", "Path of Exile", &one), &none), None);
        assert_eq!(search(&Fake::default().program("1", "Path of Exile", &one).program("2", GAME, &two), &none), Some(two));
    }

    #[test]
    fn finds_the_folder_of_gggs_own_launcher_and_of_epic() {
        let root = TempDir::new("launchers");
        let own = bundles(&root, "own");
        assert_eq!(search(&Fake::default().with(OWN, "InstallLocation", &own), &root.path().join("none")), Some(own));
        let epic = bundles(&root, "epic");
        root.write("Manifests/broken.item", "{");
        root.write("Manifests/a.item", serde_json::json!({ "DisplayName": GAME, "InstallLocation": epic }).to_string());
        assert_eq!(search(&Fake::default(), &root.path().join("Manifests")), Some(epic));
    }

    #[test]
    fn ignores_an_entry_whose_folder_has_no_game_files() {
        let root = TempDir::new("empty");
        assert_eq!(search(&Fake::default().with(OWN, "InstallLocation", root.path()), &root.path().join("none")), None);
    }
}
