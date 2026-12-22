//! Draws the pages in memory, with the real Path of Building, and clicks on them. No window, no network.
//! With LOOT_HELPER_SHOTS=<folder> each picture is also saved there as a BMP file.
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
    commands: Vec<egui::ViewportCommand>,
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
        Screen { ctx, app: App::new(core), raster: Raster::default(), time: 0.0, texts: Vec::new(), shapes: Vec::new(), commands: Vec::new() }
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
        self.commands.extend(out.viewport_output.into_values().flat_map(|v| v.commands));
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
        self.click_with(PointerButton::Primary, pos);
    }

    fn click_with(&mut self, button: PointerButton, pos: Pos2) {
        let button = |pressed| Event::PointerButton { pos, button, pressed, modifiers: Modifiers::NONE };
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
        let Some(dir) = std::env::var_os("LOOT_HELPER_SHOTS") else { return };
        let scale = 1.0;
        let (w, h) = (SIZE.x as usize, SIZE.y as usize);
        let shapes = self.ctx.tessellate(self.shapes.clone(), scale);
        let pixels = self.raster.draw(&shapes, scale, (0.0, 0.0), w, h);
        std::fs::write(PathBuf::from(dir).join(format!("{name}.bmp")), bmp(&pixels, w, h)).unwrap();
    }
}

fn bmp(bgra: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut file = Vec::from(*b"BM");
    for n in [54 + bgra.len() as u32, 0, 54, 40, w as u32, (h as i32).wrapping_neg() as u32, 1 | 32 << 16, 0, 0, 0, 0, 0, 0] {
        file.extend(n.to_le_bytes());
    }
    file.extend(bgra);
    file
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
    let dir = std::env::temp_dir().join(format!("loot-helper-app-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("builds")).unwrap();
    std::env::set_var("LOOT_HELPER_TEST", "1");
    std::env::set_var("LOOT_HELPER_DATA", &dir);
    std::env::set_var("LOOT_HELPER_POB_BUILDS", dir.join("builds"));
    // Another build for the pictures: a file with its code.
    let own = std::env::var("LOOT_HELPER_CODE").ok().map(|f| std::fs::read_to_string(f).unwrap());
    let code = own.as_deref().unwrap_or(include_str!("../../fixtures/deadeye.code")).trim();
    let source = serde_json::json!({"kind": "ninja", "account": "Tester-1234", "league": "league", "character": "Tester"});
    let saved = serde_json::json!({"build": {"code": code, "source": source, "importedAt": base::util::now_iso()}, "settings": {"hotkey": "Alt+D"}});
    std::fs::write(dir.join("loot-helper.json"), saved.to_string()).unwrap();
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

    // A new version: with a checked file it can be installed, without one only the page opens.
    let name = "PoE2-Loot-Helper-99.0.0.exe";
    let mut release = serde_json::json!({"html_url": "https://github.com/x", "assets": [{"name": name, "size": 5, "digest": format!("sha256:{}", "0".repeat(64)),
        "browser_download_url": format!("https://github.com/TFS-Tools/game-poe2-loot-helper/releases/download/v99.0.0/{name}")}]});
    let offer = |v: &serde_json::Value, problem: Option<&str>| {
        let update = crate::core::Update::Available { release: crate::update::newer(v, "1.0.0", true).unwrap(), problem: problem.map(Into::into) };
        core.change(|s| s.update = update);
    };
    offer(&release, Some("The download failed: no connection"));
    screen.settle();
    assert!(screen.has("Version 99.0.0 available") && screen.has("Update and restart") && screen.has("The download failed") && !screen.has("Open download page"));
    screen.save("update");
    release["assets"][0]["digest"] = serde_json::Value::Null;
    offer(&release, None);
    screen.settle();
    assert!(screen.has("Open download page") && !screen.has("Update and restart"));
    core.change(|s| s.update = crate::core::Update::Installing { version: "99.0.0".into(), percent: 40 });
    screen.settle();
    assert!(screen.has("Downloading … 40 %") && screen.has("Check for updates"));
    screen.save("updating");
    core.change(|s| s.update = crate::core::Update::Newest);
    screen.settle();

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
    let text = std::fs::read_to_string(dir.join("loot-helper.json")).unwrap();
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
    // The text boxes take a pasted text, and have a menu for the right mouse button.
    for (page, hint) in [(Page::Source, "https://poe.ninja/poe2/profile/"), (Page::Target, "Or a link: pobb.in"), (Page::Look, "e.g. georgia.ttf")] {
        screen.app.go(page);
        screen.settle();
        let at = screen.texts.iter().find(|t| t.0.starts_with(hint)).unwrap_or_else(|| panic!("no text box \"{hint}\"")).1.center();
        screen.commands.clear();
        screen.click_with(PointerButton::Secondary, at);
        screen.click("Paste");
        assert!(screen.commands.contains(&egui::ViewportCommand::RequestPaste), "{hint}");
        // The answer of the window to this command, and to Ctrl+V.
        screen.frame(vec![Event::Paste("pasted-text".into())]);
        screen.settle();
        assert!(screen.has("pasted-text"), "{hint}");
    }
    screen.app.go(Page::Check);
    screen.settle();
    screen.click("Change");
    assert!(screen.has("Press the new keys… (Esc to cancel)"));
    screen.frame(vec![Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }]);
    screen.settle();
    assert!(screen.has("Change"));
    assert!(!screen.has("Something went wrong"));
    bottom_row_fits(&core);
    let _ = std::fs::remove_dir_all(dir);
}

/// The links and the button below an item never overlap, also below a narrow item.
fn bottom_row_fits(core: &Arc<Core>) {
    use crate::{card, core::Content};
    let item = "Item Class: Helmets\nRarity: Rare\nDread Horn\nLavish Crown\n--------\nArmour: 241\n--------\nItem Level: 59\n--------\n+90 to Armour\n+60 to maximum Life";
    core.item_check(Some(item.into()));
    until("the item check", || matches!(&*core.content.lock().unwrap(), Some(Content::Check(c)) if c.text == item && !c.effects.pending));
    let content = core.content.lock().unwrap().clone().unwrap();
    let theme = core.state().theme.clone();
    let ctx = egui::Context::default();
    theme.apply(&ctx);
    ctx.set_fonts(theme.fonts(None));
    let mut raster = Raster::default();
    for width in [200.0, 300.0, 340.0, 380.0, 420.0, 520.0] {
        let rect = Rect::from_min_size(egui::pos2(500.0, 100.0), vec2(width, 200.0));
        let spot = card::Spot::Card(card::Card { rect, rows: vec![None; 2], properties: vec![None], bars: vec![], row: 20.0, head: 50.0, gone: false });
        let mut height = 300.0;
        let picture = crate::overlay::render(&ctx, &mut raster, &content, &theme, None, &spot, 1.0, (1280.0, 1000.0), &mut height, vec![]);
        if let Some(dir) = std::env::var_os("LOOT_HELPER_SHOTS") {
            std::fs::write(PathBuf::from(dir).join(format!("row-{width}.bmp")), bmp(&picture.bgra, picture.width, picture.height)).unwrap();
        }
        let input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 1000.0))), ..Default::default() };
        let mut parts = Vec::new();
        let out = ctx.run_ui(input, |ui| parts = card::show(ui, &content, &theme, None, &spot, &mut height).parts);
        let mut texts = Vec::new();
        out.shapes.iter().for_each(|s| collect(&s.shape, s.clip_rect, &mut texts));
        let row: Vec<_> = ["Find better", "Open character", "Equip in my build"].map(|t| texts.iter().find(|(text, _)| text.starts_with(t)).unwrap_or_else(|| panic!("{t}, {width}")).1).to_vec();
        let whole = parts.last().unwrap();
        for (i, a) in row.iter().enumerate() {
            assert!(whole.contains_rect(*a), "{width}: {a:?} is outside of {whole:?}");
            assert!(row[i + 1..].iter().all(|b| !a.expand(3.0).intersects(*b)), "{width}: {row:?}");
        }
    }
}

/// One real upgrade search on the trade site, for one slot: cargo test -p loot-helper live -- --ignored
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

/// Draws the overlay into pictures of the game, without a window. Needs the installed game.
/// LOOT_HELPER_GAME=<folder> with <name>.ppm (binary, a whole screen), <name>.txt (the item) and <name>.mouse ("x,y").
#[test]
#[ignore = "needs the installed game and pictures of it"]
fn overlay_in_game_pictures() {
    let dir = PathBuf::from(std::env::var_os("LOOT_HELPER_GAME").expect("LOOT_HELPER_GAME"));
    test_data();
    let core = Core::new();
    core.start();
    until("build", || core.state().overview.is_some() && core.state().busy.is_none());
    until("frames", || core.look.get().is_some());
    let look = core.look.get().and_then(Option::as_ref).expect("frames of the game");
    let finder = pictures::Finder::new(look);
    let theme = core.state().theme.clone();
    let ctx = egui::Context::default();
    theme.apply(&ctx);
    ctx.set_fonts(theme.fonts(Some(&look.font)));
    let art = crate::card::Art::new(&ctx, look);
    let mut raster = Raster::default();
    for file in std::fs::read_dir(&dir).unwrap().flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "ppm")) {
        let data = std::fs::read(&file).unwrap();
        let head: Vec<&[u8]> = data.splitn(4, |b| *b == b'\n').collect();
        let size: Vec<usize> = std::str::from_utf8(head[1]).unwrap().split(' ').map(|n| n.parse().unwrap()).collect();
        let (w, h, pixels) = (size[0], size[1], head[3]);
        let text = crate::lines::without_notice(&std::fs::read_to_string(file.with_extension("txt")).unwrap());
        let mouse = std::fs::read_to_string(file.with_extension("mouse")).unwrap();
        let mouse: Vec<f32> = mouse.trim().split(',').map(|n| n.parse().unwrap()).collect();
        core.item_check(Some(text.clone()));
        let done = || matches!(&*core.content.lock().unwrap(), Some(crate::core::Content::Check(c)) if c.text == text && !c.effects.pending) || matches!(&*core.content.lock().unwrap(), Some(crate::core::Content::Error(_, Some(i))) if i.0 == text);
        let choice = || match &*core.content.lock().unwrap() {
            Some(crate::core::Content::Choose(c)) if c.text == text => Some(c.slots.iter().map(|s| s.slot.clone()).collect::<Vec<_>>()),
            _ => None,
        };
        until("effects", || done() || choice().is_some());
        let mut contents = Vec::new();
        for slot in choice().unwrap_or_default() {
            contents.push(core.content.lock().unwrap().clone().unwrap());
            core.pick_slot(&slot);
            until("effects of the picked slot", done);
            contents.push(core.content.lock().unwrap().clone().unwrap());
            if contents.len() == 4 {
                break;
            }
            core.item_check(Some(text.clone()));
            until("the question again", || choice().is_some());
        }
        if contents.is_empty() {
            contents.push(core.content.lock().unwrap().clone().unwrap());
        }
        for (number, content) in contents.into_iter().enumerate() {

        let unit = h as f32 / pictures::SMALL_HEIGHT as f32;
        let small = pictures::Small {
            width: (w as f32 / unit) as usize,
            height: pictures::SMALL_HEIGHT,
            pixels: (0..pictures::SMALL_HEIGHT * (w as f32 / unit) as usize)
                .map(|i| {
                    let sw = (w as f32 / unit) as usize;
                    let (x, y) = ((i % sw) as f32 * unit, (i / sw) as f32 * unit);
                    let n = unit.ceil() as usize;
                    let light = |k: usize| pixels[((y as usize + k / n).min(h - 1) * w + (x as usize + k % n).min(w - 1)) * 3..][..3].iter().max().copied().unwrap() as usize;
                    ((0..n * n).map(light).sum::<usize>() / (n * n)) as u8
                })
                .collect(),
        };
        let lines = crate::lines::card_lines(&text);
        let started = Instant::now();
        let found = finder.find(&small, content.item().unwrap().1, (mouse[0] / unit, mouse[1] / unit), &lines, &crate::lines::property_lines(&text)).expect("the card in the picture");
        println!("{:?}: {found:?}, {} ms", file.file_stem(), started.elapsed().as_millis());
        let scale = h as f32 / 1080.0;
        let at = |v: f32| v / 2.0;
        let spot = crate::card::Spot::Card(crate::card::Card {
            rect: Rect::from_min_max(egui::pos2(at(found.left), at(found.top)), egui::pos2(at(found.right), at(found.bottom))),
            rows: found.rows.iter().map(|y| y.map(at)).collect(),
            properties: found.properties.iter().map(|y| y.map(at)).collect(),
            bars: found.bars.iter().map(|y| at(*y)).collect(),
            row: at(found.row),
            head: at(found.head),
            gone: content.needs_mouse(),
        });
        let started = Instant::now();
        let p = crate::overlay::render(&ctx, &mut raster, &content, &theme, Some(&art), &spot, scale, (w as f32, h as f32), &mut 300.0, vec![]);
        println!("drawn in {} ms: {:?}", started.elapsed().as_millis(), p.parts);
        let mut all: Vec<u8> = pixels.as_chunks::<3>().0.iter().flat_map(|c| [c[2], c[1], c[0], 255]).collect();
        for y in 0..p.height {
            for x in 0..p.width {
                let (sx, sy) = (x + p.x as usize, y + p.y as usize);
                if sx < w && sy < h {
                    let (from, to) = ((y * p.width + x) * 4, (sy * w + sx) * 4);
                    let a = u32::from(p.bgra[from + 3]);
                    for c in 0..3 {
                        all[to + c] = (u32::from(p.bgra[from + c]) + u32::from(all[to + c]) * (255 - a) / 255).min(255) as u8;
                    }
                }
            }
        }
        std::fs::write(file.with_extension(if number == 0 { "bmp".to_string() } else { format!("{number}.bmp") }), bmp(&all, w, h)).unwrap();
        let crate::core::Content::Check(check) = &content else { continue };
        if check.item.two_handed {
            // The character page shows it faintly in the off hand too.
            core.equip(&check.verdicts[0].slot);
            until("equipped", || core.state().overview.as_ref().is_some_and(|o| o.gear.iter().filter_map(|g| g.item.as_ref()).any(|i| i.two_handed)) && core.state().busy.is_none());
            std::thread::sleep(Duration::from_secs(1));
            let mut screen = Screen::new(core.clone());
            screen.settle();
            screen.app.shown_set = Some(if check.verdicts[0].slot.ends_with("Swap") { 2 } else { 1 });
            screen.settle();
            screen.save("two-handed");
        }
        }
    }
}
