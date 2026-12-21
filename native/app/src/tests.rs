//! Draws the pages in memory, with the real Path of Building, and clicks on them. No window, no network.
//! With COMPANION_SHOTS=<folder> each picture is also saved there as a BMP file.
use crate::{
    core::Core,
    raster::Raster,
    ui::{App, Page},
};
use eframe::egui::{self, epaint::Shape, vec2, Event, Modifiers, PointerButton, Pos2, RawInput, Rect};
use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

const SIZE: egui::Vec2 = vec2(1240.0, 820.0);

struct Screen {
    ctx: egui::Context,
    app: App,
    raster: Raster,
    time: f64,
    texts: Vec<(String, Rect)>,
    shapes: Vec<egui::epaint::ClippedShape>,
}

fn collect(shape: &Shape, clip: Rect, all: &mut Vec<(String, Rect)>) {
    match shape {
        Shape::Text(t) if clip.intersects(t.visual_bounding_rect()) => all.push((t.galley.text().into(), t.visual_bounding_rect())),
        Shape::Vec(v) => v.iter().for_each(|s| collect(s, clip, all)),
        _ => {}
    }
}

impl Screen {
    fn new(core: Arc<Core>) -> Self {
        let ctx = egui::Context::default();
        Screen { ctx, app: App::new(core), raster: Raster::default(), time: 0.0, texts: Vec::new(), shapes: Vec::new() }
    }

    fn frame(&mut self, events: Vec<Event>) {
        self.time += 0.2;
        let input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, SIZE)), time: Some(self.time), events, focused: true, ..Default::default() };
        let mut out = self.ctx.run_ui(input, |ui| self.app.draw(ui));
        self.raster.update(std::mem::take(&mut out.textures_delta));
        self.texts.clear();
        for s in &out.shapes {
            collect(&s.shape, s.clip_rect, &mut self.texts);
        }
        self.shapes = out.shapes;
    }

    /// Draws until nothing moves any more.
    fn settle(&mut self) {
        for _ in 0..8 {
            self.frame(vec![]);
        }
    }

    fn has(&self, text: &str) -> bool {
        self.texts.iter().any(|t| t.0.contains(text))
    }

    fn click_at(&mut self, pos: Pos2) {
        let button = |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        self.frame(vec![Event::PointerMoved(pos)]);
        self.frame(vec![button(true)]);
        self.frame(vec![button(false)]);
        self.frame(vec![Event::PointerGone]);
        self.settle();
    }

    fn click(&mut self, text: &str) {
        let at = self.texts.iter().rev().find(|t| t.0 == text).unwrap_or_else(|| panic!("\"{text}\" is not on the page")).1.center();
        self.click_at(at);
    }

    fn save(&mut self, name: &str) {
        let Some(dir) = std::env::var_os("COMPANION_SHOTS") else { return };
        let scale = 1.0;
        let (w, h) = (SIZE.x as usize, SIZE.y as usize);
        let shapes = self.ctx.tessellate(self.shapes.clone(), scale);
        let pixels = self.raster.draw(&shapes, scale, w, h);
        let mut file = Vec::from(*b"BM");
        for n in [54 + pixels.len() as u32, 0, 54, 40, w as u32, (h as i32).wrapping_neg() as u32, 1 | 32 << 16, 0, 0, 0, 0, 0, 0] {
            file.extend(n.to_le_bytes());
        }
        file.extend(pixels);
        std::fs::write(PathBuf::from(dir).join(format!("{name}.bmp")), file).unwrap();
    }
}

fn until(what: &str, mut ok: impl FnMut() -> bool) {
    let start = Instant::now();
    while !ok() {
        assert!(start.elapsed() < Duration::from_secs(60), "waited too long: {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// A data folder of its own with the test build; never the user's.
fn test_data() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("companion-app-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("builds")).unwrap();
    std::env::set_var("COMPANION_TEST", "1");
    std::env::set_var("COMPANION_DATA", &dir);
    std::env::set_var("COMPANION_POB_BUILDS", dir.join("builds"));
    let code = include_str!("../../../test/fixtures/deadeye.code").trim();
    let source = serde_json::json!({"kind": "ninja", "account": "Tester-1234", "league": "league", "character": "Tester"});
    let saved = serde_json::json!({"build": {"code": code, "source": source, "importedAt": base::util::now_iso()}, "settings": {"hotkey": "Alt+D"}});
    std::fs::write(dir.join("companion.json"), saved.to_string()).unwrap();
    std::fs::write(dir.join("builds/Guide.xml"), base::buildcode::decode_build_code(code).unwrap()).unwrap();
    dir
}

#[test]
fn pages_and_buttons() {
    let dir = test_data();
    let core = Core::new();
    let mut screen = Screen::new(core.clone());
    screen.settle();
    assert!(screen.has("Starting Path of Building…"));
    screen.save("start");
    core.start();
    until("the build", || core.state().overview.is_some() && core.state().busy.is_none());
    std::thread::sleep(Duration::from_secs(2)); // pictures, if the game is installed
    screen.settle();
    for text in ["Tester", "Twister", "Basic", "Advanced", "1,607", "Weapon set"] {
        assert!(screen.has(text), "{text}");
    }
    screen.save("character");

    // The other weapon set.
    screen.click("I");
    screen.save("character-set-1");
    assert_eq!(screen.app.shown_set, Some(1));

    // Target build from a saved file: every slot has what the target asks for.
    screen.click("Target build");
    until("the list of builds", || !core.state().pob_files.is_empty());
    screen.settle();
    screen.click("Use as target");
    until("the target", || core.state().target.is_some() && core.state().busy.is_none());
    screen.settle();
    assert!(screen.has("(100%)"));
    screen.save("target");
    screen.click("Remove");
    assert!(core.state().target.is_none());

    // The form of the upgrade search is saved.
    screen.click("Upgrades");
    screen.click("None");
    assert!(screen.has("Pick at least one slot."));
    screen.click("Boots");
    screen.click("Exalted");
    screen.save("upgrades");
    let text = std::fs::read_to_string(dir.join("companion.json")).unwrap();
    let form = &serde_json::from_str::<serde_json::Value>(&text).unwrap()["settings"]["upgrades"];
    assert_eq!((form["slots"].clone(), form["currency"].clone()), (serde_json::json!(["Boots"]), serde_json::json!("exalted")));

    // Another look, and back.
    screen.click("Look");
    screen.click("Blood");
    assert_eq!(core.state().theme.colors, crate::theme::Colors::preset("Blood"));
    screen.save("look");
    screen.settle();
    assert!(dir.join("theme.json").exists());
    screen.click("Back to the normal look");
    assert_eq!(core.state().theme, crate::theme::Theme::default());

    for (name, page) in [("check", Page::Check), ("source", Page::Source), ("ai", Page::Ai), ("guide", Page::Guide), ("licences", Page::Licences)] {
        screen.app.go(page);
        screen.settle();
        screen.save(name);
    }
    screen.app.go(Page::Check);
    screen.settle();
    screen.click("Change");
    assert!(screen.has("Press the new keys… (Esc to cancel)"));
    screen.frame(vec![Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }]);
    screen.settle();
    assert!(screen.has("Change"));


    assert!(!screen.has("Something went wrong"));
    let _ = std::fs::remove_dir_all(dir);
}

/// One real upgrade search on the trade site, for one slot: cargo test -p companion live -- --ignored
#[test]
#[ignore = "uses the network"]
fn live_upgrade_search() {
    let dir = test_data();
    let core = Core::new();
    let mut screen = Screen::new(core.clone());
    core.start();
    until("the build", || core.state().overview.is_some() && core.state().busy.is_none());
    core.start_search(vec!["Boots".into()]);
    until("the search", || !core.state().run.running);
    std::thread::sleep(Duration::from_secs(1));
    let run = core.state().run.clone();
    screen.app.go(Page::Upgrades);
    screen.settle();
    screen.save("live");
    assert_eq!((run.error.clone(), run.results.len()), (None, 1));
    assert_eq!(run.results[0].error, None);
    println!("{} listings, {} calculated, {} shown", run.results[0].total, run.results[0].evaluated, run.results[0].candidates.len());
    let _ = std::fs::remove_dir_all(dir);
}
