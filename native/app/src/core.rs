//! Everything the app does, without the windows: builds, item check, target build, upgrade search, updates.
//! Slow work runs on its own threads; the windows read a snapshot of `State`.
use crate::{hotkey, overlay, theme::Theme, update, win};
use base::{
    buildcode::{decode_build_code, encode_build_code, normalize_build_code},
    http::{Http, Request, Web},
    types::*,
    util::{iso, now_iso, now_ms, parse_iso},
};
use eframe::egui;
use engine::{
    pobfile::{self, PobBuildFile},
    store::{self, Position, Stored, MAX_EQUIPS, MAX_ITEM_TEXT},
    Engine,
};
use logic::{economy::CurrencyRates, trade::TradeClient};
use pictures::{GamePictures, Look};
use serde_json::json;
use std::{
    io::Write,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering::SeqCst},
        Arc, LazyLock, Mutex, MutexGuard, OnceLock,
    },
    thread,
    time::{Duration, Instant},
};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// One exe with everything inside, or a folder with normal files.
const PORTABLE: bool = cfg!(feature = "portable");
pub const RELEASES: &str = "https://api.github.com/repos/TFS-Tools/game-poe2-loot-helper/releases/latest";
const NINJA_LOOK_EVERY: Duration = Duration::from_secs(15);
const NINJA_WAIT: Duration = Duration::from_secs(4 * 60);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Good,
    Bad,
}

#[derive(Clone, Debug)]
pub struct Notice {
    pub text: String,
    pub tone: Tone,
    pub at: Instant,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Update {
    #[default]
    Unknown,
    Checking,
    Newest,
    Failed,
    /// Download (up to 100 %), then the exchange of the files.
    Installing {
        version: String,
        percent: u8,
    },
    Available {
        release: update::Release,
        /// Why the last try did not work.
        problem: Option<String>,
    },
}

/// One item check, as the overlay shows it.
#[derive(Clone, Debug, Default)]
pub struct Check {
    pub item: ItemInfo,
    /// The item's text from the game.
    pub text: String,
    pub verdicts: Vec<SlotVerdict>,
    pub main_skill: Option<String>,
    /// Per verdict: how the item fits the target build.
    pub fits: Vec<Option<Fit>>,
    pub effects: ItemEffects,
    pub equipped: Option<String>,
    pub equipping: bool,
    /// Text of the trade search link after a click.
    pub search_note: Option<String>,
    /// The worn item of the first verdict.
    pub worn: Option<ItemInfo>,
    /// The user has picked the slot with the mouse, so the game does not show its card any more.
    pub picked: bool,
}

/// The item fits more than one filled slot: which one does the user mean?
#[derive(Clone, Debug)]
pub struct Choice {
    pub item: ItemInfo,
    pub text: String,
    pub slots: Vec<Jewel>,
    /// Slots without an item that it can go into too.
    pub empty: Vec<String>,
}

#[derive(Clone, Debug)]
pub enum Content {
    Choose(Box<Choice>),
    /// A message, perhaps about an item: its text and rarity.
    Error(String, Option<(String, Rarity)>),
    Check(Box<Check>),
}

impl Content {
    /// Text and rarity of the item whose card is on the screen.
    pub fn item(&self) -> Option<(&str, Rarity)> {
        match self {
            Content::Error(_, item) => item.as_ref().map(|(t, r)| (t.as_str(), *r)),
            Content::Check(c) => Some((&c.text, c.item.rarity)),
            Content::Choose(c) => Some((&c.text, c.item.rarity)),
        }
    }

    /// The mouse had to leave the item for the boxes, and with it the game's card is gone.
    pub fn needs_mouse(&self) -> bool {
        match self {
            Content::Error(..) => false,
            Content::Check(c) => c.picked,
            Content::Choose(_) => true,
        }
    }
}

/// Waiting until poe.ninja has refreshed the character.
#[derive(Clone, Debug)]
pub struct NinjaWait {
    pub until: Instant,
}

#[derive(Clone, Default)]
pub struct State {
    pub stored: Stored,
    pub theme: Theme,
    pub overview: Option<Arc<Overview>>,
    pub target: Option<Arc<TargetBuild>>,
    pub hotkey_active: bool,
    /// Text of the work the user waits for.
    pub busy: Option<String>,
    pub notice: Option<Notice>,
    pub ninja_wait: Option<NinjaWait>,
    pub run: Arc<UpgradeRun>,
    pub update: Update,
    pub pob_dir: PathBuf,
    pub pob_files: Arc<Vec<PobBuildFile>>,
    /// Page the window must show next.
    pub go_to: Option<crate::ui::Page>,
}

pub struct Core {
    state: Mutex<Arc<State>>,
    pub engine: Engine,
    pub pictures: OnceLock<GamePictures>,
    /// Frames and font of the game's item cards; None: they could not be read.
    pub look: OnceLock<Option<Look>>,
    pub ctx: OnceLock<egui::Context>,
    pub overlay: OnceLock<overlay::Handle>,
    web: Arc<dyn Http>,
    /// The new version is installed: start it when this one ends.
    pub restart: AtomicBool,
    trade: Mutex<TradeClient>,
    rates: Mutex<Option<CurrencyRates>>,
    watch: Mutex<pobfile::Watch>,
    /// What the app itself wrote last, to tell its own saves from changes by the AI connection.
    written: Mutex<String>,
    pub content: Mutex<Option<Content>>,
    item_text: Mutex<Option<String>>,
    checking: AtomicBool,
    /// Counts item checks and changes to the build: effects calculated for an older state are dropped.
    check_run: AtomicU64,
    cancel_search: AtomicBool,
    skip_ninja_wait: AtomicBool,
    cancel_ninja_wait: AtomicBool,
}

type Outcome = Result<Option<String>, String>;

/// Writes to loot-helper.log beside the settings; the file starts new with the program.
pub fn log(text: &str) {
    static FILE: LazyLock<Mutex<Option<std::fs::File>>> = LazyLock::new(|| {
        let file = store::data_dir().join("loot-helper.log");
        let _ = std::fs::create_dir_all(store::data_dir());
        Mutex::new(std::fs::File::create(file).ok())
    });
    if cfg!(debug_assertions) {
        eprintln!("[loot-helper] {text}");
    }
    if let Some(f) = FILE.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        let _ = writeln!(f, "{} {text}", now_iso());
    }
}

/// Why an item check shows no result.
enum Stop {
    /// Currency, a map, or no item: nothing appears on the screen.
    NothingToCheck(String),
    /// The user has to know it.
    Problem(String),
    /// The same, attached to the card of the item.
    AboutItem(String, Rarity),
}

pub fn looks_like_item(text: &str) -> bool {
    text.len() <= MAX_ITEM_TEXT && text.lines().any(|l| l.starts_with("Item Class:") || l.starts_with("Rarity:"))
}

/// Pictures of the character's items and gems, and of the items the upgrade search found.
fn picture_requests(ov: Option<&Overview>, run: &UpgradeRun) -> Vec<pictures::PictureRequest> {
    let mut all = ov.map(pictures::requests).unwrap_or_default();
    // Items for sale have the same pictures in the game files.
    for item in run.results.iter().flat_map(|r| &r.candidates).map(|c| &c.item) {
        let key = pictures::item_key(item);
        if !all.iter().any(|r| r.key == key) {
            all.push(pictures::PictureRequest { key, title: item.title.clone(), base: Some(item.base.clone()), unique: item.is_unique(), ..Default::default() });
        }
    }
    all
}

impl Core {
    pub fn new() -> Arc<Self> {
        let web: Arc<dyn Http> = Arc::new(Web::default());
        let text = std::fs::read_to_string(store::store_file()).unwrap_or_default();
        let stored = Stored::parse(&text, |h| hotkey::problem(h).is_none()).unwrap_or_default();
        let (theme, problem) = match Theme::load() {
            Ok(t) => (t, None),
            Err(e) => (Theme::default(), Some(Notice { text: format!("{e} – the normal look is used."), tone: Tone::Bad, at: Instant::now() })),
        };
        let mut state = State { stored, theme, notice: problem, pob_dir: Self::builds_dir(), ..Default::default() };
        state.target = Self::read_target(&state.stored);
        log(&format!("version {VERSION}"));
        let core = Arc::new(Core {
            state: Mutex::new(Arc::new(state)),
            engine: Engine::start(Arc::new(log)),
            pictures: OnceLock::new(),
            ctx: OnceLock::new(),
            overlay: OnceLock::new(),
            look: OnceLock::new(),
            trade: Mutex::new(TradeClient::new(web.clone())),
            web,
            restart: AtomicBool::new(false),
            rates: Mutex::default(),
            watch: Mutex::default(),
            written: Mutex::new(text),
            content: Mutex::default(),
            item_text: Mutex::default(),
            checking: AtomicBool::new(false),
            check_run: AtomicU64::new(0),
            cancel_search: AtomicBool::new(false),
            skip_ninja_wait: AtomicBool::new(false),
            cancel_ninja_wait: AtomicBool::new(false),
        });
        let weak = Arc::downgrade(&core);
        let _ = core.pictures.set(GamePictures::new(log, move || {
            if let Some(c) = weak.upgrade() {
                c.repaint();
            }
        }));
        core
    }

    // ---------- State ----------

    pub fn state(&self) -> Arc<State> {
        self.lock().clone()
    }

    fn lock(&self) -> MutexGuard<'_, Arc<State>> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn change<T>(&self, f: impl FnOnce(&mut State) -> T) -> T {
        let res = f(Arc::make_mut(&mut self.lock()));
        self.repaint();
        res
    }

    fn repaint(&self) {
        if let Some(ctx) = self.ctx.get() {
            ctx.request_repaint();
        }
    }

    /// Changes the saved state and writes it.
    pub fn change_stored(&self, f: impl FnOnce(&mut Stored)) {
        let stored = self.change(|s| {
            f(&mut s.stored);
            s.stored.clone()
        });
        // Held while writing: two saves never overlap, and the watcher never sees its own app as a stranger.
        let mut written = self.written.lock().unwrap();
        match stored.save() {
            Ok(text) => *written = text,
            Err(e) => {
                log(&e);
                drop(written);
                self.notify(&e, Tone::Bad);
            }
        }
    }

    pub fn notify(&self, text: &str, tone: Tone) {
        self.change(|s| s.notice = Some(Notice { text: text.into(), tone, at: Instant::now() }));
    }

    /// Runs work the user waits for, one at a time, and shows its result.
    pub fn work(self: &Arc<Self>, label: &str, f: impl FnOnce(&Arc<Core>) -> Outcome + Send + 'static) {
        let free = self.change(|s| {
            let free = s.busy.is_none();
            if free {
                s.busy = Some(label.into());
                s.notice = None;
            }
            free
        });
        if !free {
            return;
        }
        let core = self.clone();
        thread::spawn(move || {
            let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&core)));
            core.change(|s| s.busy = None);
            match res {
                Ok(Ok(Some(text))) => core.notify(&text, Tone::Good),
                Ok(Ok(None)) => {}
                Ok(Err(e)) => {
                    log(&e);
                    core.notify(&e, Tone::Bad);
                }
                Err(_) => core.notify("Something went wrong. Try it again.", Tone::Bad),
            }
        });
    }

    // ---------- Start and background work ----------

    pub fn start(self: &Arc<Self>) {
        let core = self.clone();
        thread::spawn(move || core.first_load());
        let core = self.clone();
        thread::spawn(move || {
            let look = Look::load();
            if let Err(e) = &look {
                log(&format!("frames of the item cards: {e}"));
            }
            let _ = core.look.set(look.ok());
        });
        let core = self.clone();
        thread::spawn(move || loop {
            thread::sleep(Duration::from_secs(1));
            core.look_at_files();
        });
        if std::env::var_os("LOOT_HELPER_TEST").is_none() {
            let core = self.clone();
            thread::spawn(move || {
                thread::sleep(Duration::from_secs(3));
                loop {
                    core.check_update();
                    thread::sleep(Duration::from_secs(6 * 3600));
                }
            });
        }
    }

    fn first_load(self: &Arc<Self>) {
        if self.engine.wait().is_err() {
            return self.repaint(); // the window shows the reason
        }
        self.repaint();
        let Some(build) = self.state().stored.build.clone() else { return };
        self.work("Loading your build…", move |core| {
            if let BuildSource::File { path, .. } = &build.source {
                // Saved in PoB while the app was closed? Then load the file, otherwise the stored state.
                let saved = build.snapshot_at.as_deref().and_then(parse_iso).unwrap_or(0);
                match pobfile::read_build_file(Path::new(path)) {
                    Ok((_, time)) if time > saved => return core.load_file(Path::new(path)).map(|_| None),
                    _ => core.watch.lock().unwrap().start(Path::new(path), saved),
                }
            }
            let xml = decode_build_code(&build.code)?;
            let (ov, _) = core.engine.load(&xml, &build.equips).map_err(|e| format!("Your saved build could not be calculated: {e}"))?;
            core.set_overview(ov);
            Ok(None)
        });
    }

    /// Once a second: did PoB save the build again, or did the AI connection change something?
    fn look_at_files(self: &Arc<Self>) {
        let changed = self.watch.lock().unwrap().changed();
        if let Some(path) = changed {
            let name = pobfile::stem(&path);
            self.work("Reloading the build…", move |core| {
                let res = core.load_file(&path).or_else(|_| {
                    // PoB writes in place: try once more if the file was only half written.
                    thread::sleep(Duration::from_secs(1));
                    core.load_file(&path)
                });
                res.map(|_| Some(format!("Reloaded – {name} was saved in Path of Building.")))
            });
        }
        let disk = {
            let mut written = self.written.lock().unwrap();
            match std::fs::read_to_string(store::store_file()) {
                Ok(text) if text != *written => match Stored::parse(&text, |h| hotkey::problem(h).is_none()) {
                    Some(d) => {
                        *written = text;
                        d
                    }
                    None => return, // half written: next time
                },
                _ => return,
            }
        };
        self.take_over(disk);
    }

    /// The AI connection changed the target build, switched the build or equipped an item.
    fn take_over(self: &Arc<Self>, disk: Stored) {
        let state = self.state();
        if disk.target != state.stored.target {
            let target = Self::read_target(&disk);
            let name = disk.target.as_ref().map(|t| t.name.clone());
            self.change(|s| {
                s.stored.target = disk.target.clone();
                s.target = target;
            });
            if let Some(n) = name {
                self.notify(&format!("Your AI assistant set the target build: {n}"), Tone::Good);
            }
        }
        let (Some(new), Some(old)) = (disk.build, state.stored.build.clone()) else { return };
        if new.source != old.source || new.code != old.code {
            if let BuildSource::File { path, name } = new.source {
                self.work("Loading the build…", move |core| {
                    core.load_file(Path::new(&path))?;
                    Ok(Some(format!("Your AI assistant switched to the build \"{name}\".")))
                });
            }
        } else if new.equips != old.equips {
            self.work("Loading the build…", move |core| {
                let (ov, _) = core.engine.load(&decode_build_code(&new.code)?, &new.equips)?;
                core.change(|s| {
                    if let Some(b) = &mut s.stored.build {
                        b.equips = new.equips.clone();
                    }
                });
                core.set_overview(ov);
                Ok(new.equips.last().map(|e| format!("Your AI assistant equipped {} in {}.", e.name, e.slot)))
            });
        }
    }

    // ---------- Build ----------

    fn set_overview(&self, ov: Overview) {
        self.check_run.fetch_add(1, SeqCst);
        self.change(|s| s.overview = Some(Arc::new(ov)));
        self.show_pictures();
    }

    fn show_pictures(&self) {
        let s = self.state();
        if let Some(p) = self.pictures.get() {
            p.show(picture_requests(s.overview.as_deref(), &s.run));
        }
    }

    fn set_build(&self, build: StoredBuild) -> Result<(), String> {
        let (ov, _) = self.engine.load(&decode_build_code(&build.code)?, &build.equips)?;
        if !matches!(build.source, BuildSource::File { .. }) {
            self.watch.lock().unwrap().stop();
        }
        self.change_stored(|s| s.build = Some(build));
        self.set_overview(ov);
        Ok(())
    }

    pub fn paste_build(self: &Arc<Self>) {
        self.work("Loading the build…", |core| {
            let code = clipboard_code()?;
            core.set_build(StoredBuild { code, source: BuildSource::Paste, imported_at: now_iso(), snapshot_at: None, league_name: None, equips: Vec::new() })?;
            core.change(|s| s.go_to = Some(crate::ui::Page::Character));
            Ok(Some("Build code loaded.".into()))
        });
    }

    pub fn copy_build(&self) {
        let ok = self.state().stored.build.as_ref().is_some_and(|b| win::set_clipboard_text(&b.code));
        if ok {
            self.notify("Build code copied – paste it into Path of Building (Import/Export Build).", Tone::Good);
        } else {
            self.notify("The build code could not be copied.", Tone::Bad);
        }
    }

    /// Undoes all "Equip in my build" changes.
    pub fn reset_equips(self: &Arc<Self>) {
        self.work("Undoing the changes…", |core| {
            let Some(mut b) = core.state().stored.build.clone() else { return Ok(None) };
            b.equips.clear();
            let (ov, _) = core.engine.load(&decode_build_code(&b.code)?, &[])?;
            core.change_stored(|s| s.build = Some(b));
            core.set_overview(ov);
            Ok(Some("Local item changes were undone.".into()))
        });
    }

    fn builds_dir() -> PathBuf {
        std::env::var_os("LOOT_HELPER_POB_BUILDS").map(PathBuf::from).unwrap_or_else(|| pobfile::builds_dir(&win::documents()))
    }

    pub fn list_files(self: &Arc<Self>) {
        let core = self.clone();
        thread::spawn(move || {
            let dir = Self::builds_dir();
            let files = Arc::new(pobfile::list_build_files(&dir));
            core.change(|s| (s.pob_dir, s.pob_files) = (dir, files));
        });
    }

    fn load_file(&self, path: &Path) -> Result<(), String> {
        let (xml, time) = pobfile::read_build_file(path)?;
        let code = normalize_build_code(&encode_build_code(&xml)).ok_or("This build file is too large.")?;
        let source = BuildSource::File { path: path.to_string_lossy().into_owned(), name: pobfile::stem(path) };
        // Items equipped here after PoB last saved the file are not in it: they stay on top.
        let equips = self.newer_equips(&source, Some(time));
        self.set_build(StoredBuild { code, source, imported_at: now_iso(), snapshot_at: Some(iso(time)), league_name: None, equips })?;
        self.watch.lock().unwrap().start(path, time);
        Ok(())
    }

    /// Local items that are newer than this state of the same build.
    fn newer_equips(&self, source: &BuildSource, time: Option<i64>) -> Vec<EquipRecord> {
        let s = self.state();
        let (Some(b), Some(time)) = (&s.stored.build, time) else { return Vec::new() };
        if b.source != *source {
            return Vec::new();
        }
        b.equips.iter().filter(|e| parse_iso(&e.at).is_some_and(|t| t > time)).cloned().collect()
    }

    pub fn use_file(self: &Arc<Self>, path: PathBuf) {
        self.work("Loading the build…", move |core| {
            core.load_file(&path)?;
            core.change(|s| s.go_to = Some(crate::ui::Page::Character));
            Ok(Some(format!("Loaded {} – it reloads whenever you save it in Path of Building.", pobfile::stem(&path))))
        });
    }

    pub fn choose_file(self: &Arc<Self>) {
        let core = self.clone();
        thread::spawn(move || {
            let dialog = rfd::FileDialog::new().set_title("Choose a Path of Building 2 build").set_directory(Self::builds_dir()).add_filter("Path of Building build", &["xml"]);
            if let Some(path) = dialog.pick_file() {
                core.use_file(path);
            }
        });
    }

    // ---------- poe.ninja ----------

    pub fn connect_ninja(self: &Arc<Self>, link: &str) {
        let Some(c) = logic::ninja::parse_character_link(link) else {
            return self.notify("That is not a poe.ninja character link. Open your character on poe.ninja and copy the address from the browser.", Tone::Bad);
        };
        self.change_stored(|s| s.settings.ninja = Some(c));
        self.work("Asking poe.ninja…", |core| {
            let Some(c) = core.state().stored.settings.ninja.clone() else { return Ok(None) };
            let code = logic::ninja::fetch_ninja_code(&c, core.web.as_ref())?;
            core.load_ninja(c, &code)?;
            Ok(Some("Loaded the state that poe.ninja has. If it is old, click Refresh.".into()))
        });
    }

    pub fn open_ninja(&self) {
        if let Some(c) = &self.state().stored.settings.ninja {
            win::open(&logic::ninja::character_link(c));
        }
    }

    /// The user refreshes the character on poe.ninja first (only a logged-in owner can do that, and this app has no
    /// login); then the build loads by itself.
    pub fn refresh_ninja(self: &Arc<Self>) {
        self.skip_ninja_wait.store(false, SeqCst);
        self.cancel_ninja_wait.store(false, SeqCst);
        self.work("Asking poe.ninja…", |core| {
            let Some(c) = core.state().stored.settings.ninja.clone() else { return Err("Add your poe.ninja character link first.".into()) };
            let before = logic::ninja::fetch_ninja_code(&c, core.web.as_ref())?;
            let until = Instant::now() + NINJA_WAIT;
            core.change(|s| s.ninja_wait = Some(NinjaWait { until }));
            win::open(&logic::ninja::character_link(&c));
            let new = core.wait_for_ninja(&c, &before, until);
            core.change(|s| s.ninja_wait = None);
            if core.cancel_ninja_wait.load(SeqCst) {
                return Ok(None);
            }
            core.load_ninja(c, new.as_ref().unwrap_or(&before))?;
            Ok(Some(if new.is_some() { "Loaded the latest state from poe.ninja." } else { "Loaded the state that poe.ninja has. It did not change." }.into()))
        });
    }

    fn load_ninja(&self, c: NinjaCharacter, code: &str) -> Result<(), String> {
        let code = normalize_build_code(code).ok_or("poe.ninja returned an invalid build code.")?;
        // The name is for the prices; without it the app uses the challenge league.
        let league_name = logic::economy::fetch_leagues(self.web.as_ref()).ok().and_then(|names| logic::ninja::league_name(&c.league, names));
        let source = BuildSource::Ninja { account: c.account, character: c.character, league: c.league };
        // Items equipped here stay on top until poe.ninja has another state of the character.
        let equips = self.state().stored.build.as_ref().filter(|b| b.source == source && b.code == code).map(|b| b.equips.clone()).unwrap_or_default();
        self.set_build(StoredBuild { code, source, imported_at: now_iso(), snapshot_at: None, league_name, equips })?;
        self.change(|s| s.go_to = Some(crate::ui::Page::Character));
        Ok(())
    }

    /// The new code, when poe.ninja has read the character again and something is different.
    fn wait_for_ninja(&self, c: &NinjaCharacter, before: &str, until: Instant) -> Option<String> {
        let mut next = Instant::now() + NINJA_LOOK_EVERY;
        while Instant::now() < until {
            if self.skip_ninja_wait.load(SeqCst) || self.cancel_ninja_wait.load(SeqCst) {
                return None;
            }
            thread::sleep(Duration::from_millis(200));
            if Instant::now() < next {
                continue;
            }
            next = Instant::now() + NINJA_LOOK_EVERY;
            match logic::ninja::fetch_ninja_code(c, self.web.as_ref()) {
                Ok(code) if code != before => return Some(code),
                Ok(_) => {}
                Err(e) => log(&format!("poe.ninja: {e}")),
            }
        }
        None
    }

    pub fn end_ninja_wait(&self, load: bool) {
        if load { &self.skip_ninja_wait } else { &self.cancel_ninja_wait }.store(true, SeqCst);
    }

    // ---------- Target build ----------

    fn read_target(stored: &Stored) -> Option<Arc<TargetBuild>> {
        let xml = decode_build_code(&stored.target.as_ref()?.code).ok()?;
        logic::targets::parse_target_build(&xml).map(Arc::new).map_err(|e| log(&format!("target build could not be read: {e}"))).ok()
    }

    fn set_target(&self, xml: &str, name: Option<&str>, source: TargetSource, link: Option<&str>) -> Result<(), String> {
        let (target, build) = logic::targetstore::make_target(xml, name, source, link)?;
        self.change_stored(|s| s.target = Some(target));
        self.change(|s| s.target = Some(Arc::new(build)));
        Ok(())
    }

    pub fn paste_target(self: &Arc<Self>) {
        self.work("Reading the target build…", |core| {
            core.set_target(&decode_build_code(&clipboard_code()?)?, None, TargetSource::Paste, None)?;
            Ok(Some("Target build set – the item check now also shows whether an item fits it.".into()))
        });
    }

    pub fn link_target(self: &Arc<Self>, link: &str) {
        let link = link.trim().to_string();
        self.work("Reading the link…", move |core| {
            if link.is_empty() {
                return Err("Paste a link first.".into());
            }
            let found = logic::targetlink::build_from_link(&base::util::clip(&link, 2000), core.web.as_ref())?;
            let xml = decode_build_code(&found.code)?;
            let name = format!("{} · {}", logic::targetstore::target_name(&logic::targets::parse_target_build(&xml)?), found.origin);
            core.set_target(&xml, Some(&name), TargetSource::Link, Some(&link))?;
            Ok(Some("Target build set from the link – the item check now also shows whether an item fits it.".into()))
        });
    }

    pub fn file_target(self: &Arc<Self>, path: PathBuf) {
        self.work("Reading the target build…", move |core| {
            let name = pobfile::stem(&path);
            core.set_target(&pobfile::read_build_file(&path)?.0, Some(&name), TargetSource::File, None)?;
            Ok(Some(format!("{name} is now your target build.")))
        });
    }

    pub fn clear_target(&self) {
        self.change_stored(|s| s.target = None);
        self.change(|s| s.target = None);
        self.notify("Target build removed.", Tone::Good);
    }

    // ---------- Item check ----------

    fn show(&self, content: Content) {
        // With the keys still down, the game shows its card in another size and can keep it open.
        win::wait_for_release(&self.state().stored.settings.hotkey);
        *self.content.lock().unwrap() = Some(content.clone());
        if let Some(o) = self.overlay.get() {
            o.show(content);
        }
    }

    /// Changes the check on screen; false if it is not open any more.
    fn change_check(&self, f: impl FnOnce(&mut Check)) -> bool {
        let mut content = self.content.lock().unwrap();
        let Some(Content::Check(c)) = content.as_mut() else { return false };
        f(c);
        self.overlay.get().is_none_or(|o| o.update(Content::Check(c.clone())))
    }

    /// The hotkey: one press = one check.
    pub fn item_check(self: &Arc<Self>, text: Option<String>) {
        self.check(text, None);
    }

    /// The answer to `Content::Choose`.
    pub fn pick_slot(self: &Arc<Self>, slot: &str) {
        let Some(Content::Choose(c)) = self.content.lock().unwrap().clone() else { return };
        self.check(Some(c.text), Some(slot.into()));
    }

    fn check(self: &Arc<Self>, text: Option<String>, slot: Option<String>) {
        if self.checking.swap(true, SeqCst) {
            return;
        }
        let core = self.clone();
        thread::spawn(move || {
            let run = core.check_run.fetch_add(1, SeqCst) + 1;
            let text = crate::lines::without_notice(&text.unwrap_or_else(|| win::read_item_text(&log)));
            let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| core.judge(&text, slot.as_deref())));
            // The next press may come while the effects of single modifiers are still being calculated.
            core.checking.store(false, SeqCst);
            match res.unwrap_or_else(|_| Err(Stop::Problem("Something went wrong. Try it again.".into()))) {
                Ok(Some(slot)) => core.add_effects(run, &text, &slot),
                Ok(None) => {}
                Err(Stop::Problem(e)) => {
                    log(&format!("item check: {e}"));
                    core.show(Content::Error(e, None));
                }
                Err(Stop::AboutItem(e, rarity)) => {
                    log(&format!("item check: {e}"));
                    core.show(Content::Error(e, Some((text, rarity))));
                }
                Err(Stop::NothingToCheck(e)) => {
                    log(&format!("item check: {e}"));
                    // The boxes of the item before do not belong to this one.
                    *core.content.lock().unwrap() = None;
                    if let Some(o) = core.overlay.get() {
                        o.hide();
                    }
                }
            }
        });
    }

    /// Shows the verdict; returns the slot it is mainly about. None: the user must pick one first.
    fn judge(&self, text: &str, picked: Option<&str>) -> Result<Option<String>, Stop> {
        if !looks_like_item(text) {
            return Err(Stop::NothingToCheck("no item at the mouse".into()));
        }
        let state = self.state();
        let Some(ov) = &state.overview else {
            return Err(Stop::Problem("No build loaded yet. Open the Loot Helper and load your character first.".into()));
        };
        let problem = |e: String| {
            // Currency, gems, maps …: PoB has no item base for them.
            if !e.contains("does not know this item base") {
                return Stop::Problem(e);
            }
            let class = text.lines().find_map(|l| l.strip_prefix("Item Class: ")).unwrap_or("unknown").trim();
            Stop::NothingToCheck(format!("not equipment ({class})"))
        };
        if picked.is_none() {
            let filled = self.engine.filled_slots(text).map_err(problem)?;
            if filled.slots.len() > 1 {
                log(&format!("item check: {} fits {} filled slots", filled.item.name, filled.slots.len()));
                self.show(Content::Choose(Box::new(Choice { item: filled.item, text: text.into(), slots: filled.slots, empty: filled.empty })));
                return Ok(None);
            }
        }
        let (cmp, ms) = match picked {
            Some(slot) => self.engine.compare_in(text, slot),
            None => self.engine.compare(text),
        }
        .map_err(problem)?;
        if cmp.slots.is_empty() && text.lines().any(|l| l.trim() == "Item Class: Jewels") {
            return Err(Stop::AboutItem("Your passive tree has no jewel socket for it.".into(), cmp.item.rarity));
        }
        if cmp.slots.is_empty() {
            return Err(Stop::NothingToCheck(format!("{} does not go into any equipment slot", cmp.item.short_name())));
        }
        *self.item_text.lock().unwrap() = Some(text.into());
        if state.stored.settings.mcp {
            // For the AI connection (get_last_item_check): only the item text and the time, only on this computer.
            let _ = store::write_file(&store::last_item_file(), &json!({"text": text, "at": now_iso()}).to_string());
        }
        let mut verdicts = logic::verdict::judge_item(&cmp);
        logic::verdict::one_empty_slot(&mut verdicts);
        let fits = verdicts.iter().map(|v| logic::targets::fit_for_slot(state.target.as_deref()?, &v.slot, &cmp.item)).collect();
        let slot = verdicts[0].slot.clone();
        log(&format!("item check: {} in {ms} ms", cmp.item.name));
        let content = Content::Check(Box::new(Check {
            worn: ov.worn(&slot).cloned(),
            picked: picked.is_some(),
            item: cmp.item,
            text: text.into(),
            verdicts,
            main_skill: cmp.main_skill.or(ov.main_skill.clone()),
            fits,
            effects: ItemEffects { slot: slot.clone(), pending: true, ..Default::default() },
            ..Default::default()
        }));
        if picked.is_none() {
            self.show(content);
        } else {
            // The boxes stay where they are: the game's card is not there any more.
            *self.content.lock().unwrap() = Some(content.clone());
            if let Some(o) = self.overlay.get() {
                o.update(content);
            }
        }
        Ok(Some(slot))
    }

    /// Adds what each modifier and skill changes, step by step; the verdict is already on screen.
    fn add_effects(&self, run: u64, text: &str, slot: &str) {
        use logic::effects::{mod_effects, profile_of, Side};
        let started = Instant::now();
        let current = || self.check_run.load(SeqCst) == run;
        let steps = || -> Result<(), String> {
            for (name, side) in [("gained", Side::Gained), ("lost", Side::Lost)] {
                let part = self.engine.effects(slot, name, text)?;
                let Some(ov) = self.state().overview.clone() else { return Ok(()) };
                let mods = mod_effects(&part, side, &profile_of(&ov.stats, part.skill));
                let open = current()
                    && self.change_check(|c| match side {
                        Side::Gained => {
                            c.effects.by_weapon = part.full.get("WeaponDPS") > 0.0 && part.full.get("CombinedDPS") < 0.5;
                            c.effects.gained = Some(mods);
                        }
                        Side::Lost => c.effects.lost = Some(mods),
                    });
                if !open {
                    return Ok(());
                }
            }
            let skills = self.engine.skill_effects(slot, text)?;
            if current() {
                self.change_check(|c| c.effects.skills = Some(skills));
            }
            Ok(())
        };
        if let Err(e) = steps() {
            log(&format!("effects of single modifiers not available: {e}"));
        }
        if current() {
            self.change_check(|c| c.effects.pending = false);
            log(&format!("effects of single modifiers in {} ms", started.elapsed().as_millis()));
        }
    }

    /// "Equip in my build": puts the checked item into the slot of the local copy of the build.
    pub fn equip(self: &Arc<Self>, slot: &str) {
        let (core, slot) = (self.clone(), slot.to_string());
        if !self.change_check(|c| c.equipping = true) {
            return;
        }
        thread::spawn(move || {
            let res = core.equip_now(&slot);
            core.change_check(|c| {
                c.equipping = false;
                if res.is_ok() {
                    c.equipped = Some(slot.clone());
                    c.effects.pending = false;
                }
            });
            if let Err(e) = res {
                core.notify(&format!("The item could not be equipped: {e}"), Tone::Bad);
            }
        });
    }

    fn equip_now(&self, slot: &str) -> Result<(), String> {
        let text = self.item_text.lock().unwrap().clone().ok_or("There is no item.")?;
        if self.state().stored.build.is_none() {
            return Err("There is no build.".into());
        }
        let ov = self.engine.equip(slot, &text)?;
        let name = ov.worn(slot).map_or(slot, |i| &i.name).to_string();
        self.change_stored(|s| {
            if let Some(b) = &mut s.build {
                b.equips.retain(|e| e.slot != slot);
                b.equips.push(EquipRecord { slot: slot.into(), item_text: text, name, at: now_iso() });
                let extra = b.equips.len().saturating_sub(MAX_EQUIPS);
                b.equips.drain(..extra);
            }
        });
        self.set_overview(ov);
        Ok(())
    }

    // ---------- Upgrade search: only on the user's click, without a login ----------

    fn trade_league(&self) -> Result<String, String> {
        if let Some(l) = self.state().stored.build.as_ref().and_then(|b| b.league_name.clone()) {
            return Ok(l);
        }
        logic::economy::fetch_leagues(self.web.as_ref())?.into_iter().next().ok_or_else(|| "poe.ninja lists no league.".into())
    }

    /// poe.ninja's exchange rates, at most one request in 30 minutes.
    fn current_rates(&self, league: &str) -> Result<CurrencyRates, String> {
        let mut rates = self.rates.lock().unwrap();
        if let Some(r) = rates.as_ref().filter(|r| r.league == league && now_ms() - r.fetched_at < 30 * 60_000) {
            return Ok(r.clone());
        }
        let r = logic::economy::fetch_currency_rates(league, self.web.as_ref())?;
        *rates = Some(r.clone());
        Ok(r)
    }

    /// The overlay's "Find better …": PoB's weighted search, opened in the browser. The app sends no trade request.
    pub fn weighted_search(self: &Arc<Self>, slot: &str) {
        let (core, slot) = (self.clone(), slot.to_string());
        self.change_check(|c| c.search_note = Some("Opening…".into()));
        thread::spawn(move || {
            let res = (|| -> Result<(), String> {
                let form = core.state().stored.settings.upgrades.clone();
                let args = json!({"slot": slot, "dpsWeight": form.dps_weight, "ehpWeight": 1.0 - form.dps_weight, "instantOnly": form.instant_only});
                let (answer, _) = core.engine.request::<serde_json::Value>("upgradeQuery", args)?;
                let league = core.trade_league()?;
                let budget = if form.currency == "exalted" { form.budget } else { form.budget * core.current_rates(&league)?.exalted_per_divine };
                win::open(&logic::upgrades::weighted_search_url(&league, &answer["query"], Some(budget)));
                Ok(())
            })();
            core.change_check(|c| c.search_note = Some(res.err().unwrap_or("Opened in your browser".into())));
        });
    }

    pub fn cancel_search(&self) {
        self.cancel_search.store(true, SeqCst);
    }

    fn change_run(&self, f: impl FnOnce(&mut UpgradeRun)) {
        self.change(|s| f(Arc::make_mut(&mut s.run)));
    }

    pub fn start_search(self: &Arc<Self>, slots: Vec<String>) {
        let state = self.state();
        let Some(ov) = state.overview.clone() else { return };
        if state.run.running || slots.is_empty() {
            return;
        }
        let form = state.stored.settings.upgrades.clone();
        let req = UpgradeRequest { budget: form.budget, currency: form.currency, slots, dps_weight: form.dps_weight, instant_only: form.instant_only, worn_minimum: form.worn_minimum };
        self.cancel_search.store(false, SeqCst);
        self.change_run(|r| *r = UpgradeRun { running: true, ..Default::default() });
        let core = self.clone();
        thread::spawn(move || {
            let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| core.search(&req, &ov))).unwrap_or(Err("Something went wrong. Try it again.".into()));
            core.change_run(|r| {
                r.running = false;
                r.progress = None;
                r.error = res.as_ref().err().cloned();
            });
            if let Err(e) = res {
                log(&format!("upgrade search stopped: {e}"));
                core.notify(&e, Tone::Bad);
            }
        });
    }

    fn search(&self, req: &UpgradeRequest, ov: &Arc<Overview>) -> Result<(), String> {
        use logic::upgradesearch::{run_upgrade_search, SearchError, UpgradeDeps};
        let league = self.trade_league()?;
        let rates = self.current_rates(&league)?;
        self.change_run(|r| {
            r.league = Some(league.clone());
            r.exalted_per_divine = Some(rates.exalted_per_divine);
            r.budget_exalted = Some(logic::economy::budget_in_exalted(&rates, req.budget, &req.currency));
        });
        // The numbers would be wrong for a different build.
        let other_build = || !self.state().overview.as_ref().is_some_and(|o| Arc::ptr_eq(o, ov));
        let res = run_upgrade_search(
            req,
            &ov.gear,
            &mut UpgradeDeps {
                engine: &mut |cmd, args| self.engine.request::<serde_json::Value>(cmd, args).map(|r| r.0),
                trade: &mut self.trade.lock().unwrap_or_else(|e| e.into_inner()),
                rates: &rates,
                league: &league,
                cancelled: &|| self.cancel_search.load(SeqCst) || other_build(),
                on_progress: &mut |p| self.change_run(|r| r.progress = Some(p)),
                on_slot_done: &mut |done| {
                    self.change_run(|r| r.results.push(done));
                    self.show_pictures();
                },
            },
        );
        match res {
            Ok(_) => Ok(()),
            Err(SearchError::Cancelled) => Err(if other_build() { "Stopped: a different build was loaded." } else { "Search cancelled." }.into()),
            Err(SearchError::RateLimit { wait_ms, from_server }) => {
                let min = wait_ms.div_ceil(60_000);
                Err(if from_server {
                    format!("The trade site paused searches for about {min} min – the search stopped here. Try again later.")
                } else {
                    format!("The trade site's search limit is used up for about {min} min – the search stopped here so it is not exceeded. Try again later.")
                })
            }
            Err(SearchError::Other(e)) => Err(e),
        }
    }

    // ---------- Settings ----------

    pub fn set_hotkey(self: &Arc<Self>, keys: &str) -> Result<(), String> {
        if let Some(p) = hotkey::problem(keys) {
            return Err(p);
        }
        let old = self.state().stored.settings.hotkey.clone();
        let Some(overlay) = self.overlay.get() else { return Err("The hotkey cannot be set now.".into()) };
        if !overlay.register(keys) {
            let back = overlay.register(&old);
            self.change(|s| s.hotkey_active = back);
            return Err(format!("{keys} is already used by another program."));
        }
        self.change_stored(|s| s.settings.hotkey = keys.into());
        self.change(|s| s.hotkey_active = true);
        Ok(())
    }

    pub fn save_overlay_position(&self, p: Position) {
        self.change_stored(|s| s.settings.overlay_position = Some(p));
    }

    pub fn set_theme(&self, mut theme: Theme, save: bool) {
        theme.limit();
        if save {
            if let Err(e) = theme.save() {
                self.notify(&e, Tone::Bad);
            }
        }
        self.change(|s| s.theme = theme);
    }

    // ---------- Updates: installed only after a click ----------

    pub fn check_update(&self) {
        // Not during an update.
        let mut free = true;
        self.change(|s| {
            free = !matches!(s.update, Update::Installing { .. } | Update::Checking);
            if free {
                s.update = Update::Checking;
            }
        });
        if !free {
            return;
        }
        let update = match self.web.send(&Request::get(RELEASES)) {
            Ok(r) if r.status == 404 => Update::Newest, // nothing published yet
            Ok(r) if r.ok() => match r.json() {
                Ok(v) => update::newer(&v, VERSION, PORTABLE).map_or(Update::Newest, |release| Update::Available { release, problem: None }),
                Err(_) => Update::Failed,
            },
            _ => Update::Failed,
        };
        self.change(|s| s.update = update);
    }

    /// The user's click on "Update and restart".
    pub fn install_update(self: &Arc<Self>) {
        let Update::Available { release, .. } = self.state().update.clone() else { return };
        let Some(file) = release.file.clone() else { return };
        let step = |percent| Update::Installing { version: release.version.clone(), percent };
        self.change(|s| s.update = step(0));
        let (core, release) = (self.clone(), release.clone());
        thread::spawn(move || {
            let version = release.version.clone();
            let last = std::cell::Cell::new(0);
            let progress = |percent| {
                if last.replace(percent) != percent {
                    core.change(|s| s.update = Update::Installing { version: version.clone(), percent });
                }
            };
            let res = std::env::current_exe()
                .map_err(|e| e.to_string())
                .and_then(|exe| update::install(&exe, &update::download(&*core.web, &file, &progress)?, PORTABLE));
            match res {
                Ok(()) => {
                    log(&format!("version {version} installed, restart"));
                    core.restart.store(true, SeqCst);
                    if let Some(ctx) = core.ctx.get() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        ctx.request_repaint();
                    }
                }
                Err(e) => {
                    log(&format!("update to {version}: {e}"));
                    core.change(|s| s.update = Update::Available { release, problem: Some(e) });
                }
            }
        });
    }
}

/// A build code from the clipboard, read once on the user's click.
fn clipboard_code() -> Result<String, String> {
    normalize_build_code(&win::clipboard_text()).ok_or_else(|| "The clipboard does not contain a Path of Building code.".into())
}

/// The entry for the settings of an AI program, and the command for Claude Code.
pub fn mcp_setup() -> (String, String) {
    let exe = std::env::current_exe().unwrap_or_default().to_string_lossy().into_owned();
    let entry = json!({"mcpServers": {"poe2-loot-helper": {"command": exe, "args": ["--mcp"]}}});
    (serde_json::to_string_pretty(&entry).unwrap_or_default(), format!("claude mcp add poe2-loot-helper -- \"{exe}\" --mcp"))
}
