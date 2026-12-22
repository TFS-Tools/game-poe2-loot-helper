//! The main window: frame, side bar and the smaller pages.
use crate::{
    core::{mcp_setup, Core, State, Tone, Update, VERSION},
    hotkey,
    theme::{self, bold, fade, Colors, Hex, Theme},
    widgets::*,
    win,
};
use base::{
    types::{BuildSource, TargetSource},
    util::{age_text, fmt, now_ms},
};
use eframe::egui::{
    self, pos2, vec2, Align, Color32, CursorIcon, FontId, Frame, Key, Layout, Margin, Rect, ResizeDirection, RichText, ScrollArea, Sense, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, UiBuilder, ViewportCommand,
};
use std::{collections::HashMap, sync::Arc, time::Duration};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Page {
    #[default]
    Character,
    Check,
    Upgrades,
    Target,
    Source,
    Ai,
    Look,
    Guide,
    /// Opened from the small print, not in the side bar.
    Licences,
}

static LICENCES: &str = include_str!("../licenses.txt");

impl Page {
    pub const ALL: [Page; 8] = [Page::Character, Page::Check, Page::Upgrades, Page::Target, Page::Source, Page::Ai, Page::Look, Page::Guide];

    fn texts(self) -> (&'static str, &'static str, Icon) {
        match self {
            Page::Character => ("Character", "Your gear, defences and damage at a glance", Icon::Person),
            Page::Check => ("Item check", "Is the item you just found better than what you wear?", Icon::Keyboard),
            Page::Upgrades => ("Upgrades", "Items on the trade site that beat your gear, within a budget per item", Icon::Up),
            Page::Target => ("Target build", "The build you follow – which stats each slot should have", Icon::Target),
            Page::Source => ("Build source", "Where your character comes from", Icon::Reload),
            Page::Ai => ("AI connection", "Optional: let an AI assistant read your build (MCP)", Icon::Chip),
            Page::Look => ("Look", "Colours, text size and transparency", Icon::Look),
            Page::Guide => ("How to use", "From your character to the next upgrade", Icon::Book),
            Page::Licences => ("Licences", "Projects this program is made of", Icon::Book),
        }
    }
}

const SIDE: f32 = 212.0;
const TOP: f32 = 38.0;

pub struct App {
    pub core: Arc<Core>,
    pub page: Page,
    pub(crate) textures: HashMap<String, TextureHandle>,
    seen: (usize, usize),
    pub(crate) shown_set: Option<i64>,
    ninja_link: String,
    target_link: String,
    recording: bool,
    hotkey_error: String,
    applied: Option<Theme>,
    unsaved_look: bool,
}

/// The menu of a text box for the right mouse button.
fn text_menu(field: &egui::Response) {
    use egui::ViewportCommand::{RequestCopy, RequestCut, RequestPaste};
    field.context_menu(|ui| {
        for (name, command) in [("Cut", RequestCut), ("Copy", RequestCopy), ("Paste", RequestPaste)] {
            if ui.button(name).clicked() {
                field.request_focus();
                ui.ctx().send_viewport_cmd(command);
                ui.close();
            }
        }
    });
}

impl App {
    pub fn new(core: Arc<Core>) -> Self {
        App {
            core,
            page: Page::Character,
            textures: HashMap::new(),
            seen: (0, 0),
            shown_set: None,
            ninja_link: String::new(),
            target_link: String::new(),
            recording: false,
            hotkey_error: String::new(),
            applied: None,
            unsaved_look: false,
        }
    }

    /// Picture from the installed game, ready for the screen.
    pub(crate) fn picture(&mut self, ctx: &egui::Context, key: &str) -> Option<TextureHandle> {
        if let Some(t) = self.textures.get(key) {
            return Some(t.clone());
        }
        let p = self.core.pictures.get()?.get(key)?;
        let image = egui::ColorImage::from_rgba_unmultiplied([p.width as usize, p.height as usize], &p.rgba);
        let options = TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..TextureOptions::LINEAR };
        let t = ctx.load_texture(key, image, options);
        self.textures.insert(key.into(), t.clone());
        Some(t)
    }

    pub(crate) fn go(&mut self, page: Page) {
        self.page = page;
        self.recording = false;
        if matches!(page, Page::Source | Page::Target) {
            self.core.list_files();
        }
    }

    pub fn draw(&mut self, ui: &mut Ui) {
        let s = self.core.state();
        let ctx = ui.ctx().clone();
        if self.applied.as_ref() != Some(&s.theme) {
            s.theme.apply(&ctx);
            if self.applied.as_ref().map(|t| &t.font) != Some(&s.theme.font) {
                ctx.set_fonts(s.theme.fonts(None));
            }
            ctx.set_zoom_factor(s.theme.text_size);
            self.applied = Some(s.theme.clone());
        }
        // Another build: its own weapon set, and no pictures of the old one.
        let now = (s.overview.as_ref().map_or(0, |o| Arc::as_ptr(o) as usize), s.run.results.len());
        if now != self.seen {
            if now.0 != self.seen.0 {
                self.shown_set = None;
            }
            self.seen = now;
            if let Some(p) = self.core.pictures.get() {
                self.textures.retain(|k, _| p.get(k).is_some());
            }
        }
        if let Some(p) = s.go_to {
            self.core.change(|s| s.go_to = None);
            self.go(p);
        }
        let t = &s.theme;
        let all = ui.max_rect();
        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        let radius = if maximized { egui::CornerRadius::ZERO } else { t.radius() };
        ui.painter().rect_filled(all, radius, fade(t.background(), t.window_opacity));

        let side = Rect::from_min_max(all.min, pos2(all.left() + SIDE, all.bottom()));
        let main = Rect::from_min_max(pos2(side.right(), all.top()), all.max);
        ui.painter().vline(side.right(), all.y_range(), Stroke::new(1.0, t.line()));
        title_bar(ui, t, all, maximized);
        self.side_bar(&mut ui.new_child(UiBuilder::new().id_salt("side").max_rect(side.shrink2(vec2(12.0, 14.0)))), &s);

        let inner = Rect::from_min_max(main.min + vec2(24.0, 18.0), main.max - vec2(6.0, 6.0));
        let mut content = ui.new_child(UiBuilder::new().id_salt("content").max_rect(inner));
        self.content(&mut content, &s);
        if !maximized {
            ui.painter().rect_stroke(all, radius, Stroke::new(1.0, t.border()), StrokeKind::Inside);
            resize_edges(ui, all);
        }
    }

    fn side_bar(&mut self, ui: &mut Ui, s: &State) {
        let t = &s.theme;
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
            icon(ui.painter(), r, Icon::Logo, t.accent());
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(RichText::new("Loot Helper").font(bold(14.0)).color(t.text()));
                ui.label(RichText::new("for Path of Exile 2").size(11.0).color(t.faint()));
            });
        });
        ui.add_space(12.0);
        ui.spacing_mut().item_spacing.y = 3.0;
        for page in Page::ALL {
            match page {
                Page::Source => side_label(ui, t, "Setup"),
                Page::Guide => side_label(ui, t, "Help"),
                _ => {}
            }
            let (name, _, sign) = page.texts();
            let (r, res) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
            let active = self.page == page;
            if active || res.hovered() {
                ui.painter().rect_filled(r, t.small_radius(), if active { fade(t.accent(), 0.13) } else { t.hover() });
            }
            if active {
                ui.painter().rect_filled(Rect::from_min_size(r.min + vec2(0.0, 8.0), vec2(3.0, 18.0)), 2, t.accent());
            }
            let color = if active { t.accent_bright() } else { t.muted() };
            icon(ui.painter(), Rect::from_center_size(pos2(r.left() + 21.0, r.center().y), vec2(18.0, 18.0)), sign, color);
            let font = if active { bold(13.5) } else { FontId::proportional(13.5) };
            ui.painter().text(pos2(r.left() + 40.0, r.center().y), egui::Align2::LEFT_CENTER, name, font, if active || res.hovered() { t.text() } else { t.muted() });
            if res.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                self.go(page);
            }
        }
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| self.side_foot(ui, s));
    }

    fn side_foot(&mut self, ui: &mut Ui, s: &State) {
        let t = &s.theme;
        ui.spacing_mut().item_spacing.y = 6.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.label(RichText::new(format!("Version {VERSION} ·")).size(11.0).color(t.faint()));
            let label = match &s.update {
                Update::Checking => "Checking …",
                Update::Newest => "Up to date",
                Update::Failed => "Check failed – retry",
                _ => "Check for updates",
            };
            if link(ui, label, 11.0, t.muted()).clicked() && !matches!(s.update, Update::Checking | Update::Installing { .. }) {
                let core = self.core.clone();
                std::thread::spawn(move || core.check_update());
            }
        });
        if link(ui, "Licences", 10.5, t.muted()).clicked() {
            self.go(Page::Licences);
        }
        text(ui, "Calculations by Path of Building (MIT). Not affiliated with or endorsed by Grinding Gear Games.", 10.5, t.faint());
        let (color, state) = match self.core.engine.state() {
            engine::State::Ready => (t.good(), "Path of Building ready"),
            engine::State::Failed(_) => (t.bad(), "Path of Building failed to start"),
            engine::State::Starting => (t.accent(), "Starting Path of Building…"),
        };
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(8.0, 14.0), Sense::hover());
            ui.painter().circle_filled(r.center(), 3.5, color);
            ui.label(RichText::new(state).size(12.0).color(t.muted()));
        });
        // The sidebar's foot grows upwards, so the last row comes first.
        let frame = Frame::new().fill(fade(t.accent(), 0.10)).stroke(Stroke::new(1.0, t.accent_deep())).corner_radius(t.small_radius()).inner_margin(10);
        let head = |ui: &mut Ui, text: String| ui.label(RichText::new(text).font(bold(12.5)).color(t.accent_bright()));
        match &s.update {
            Update::Installing { version, percent } => {
                frame.show(ui, |ui| {
                    let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 4.0), Sense::hover());
                    ui.painter().rect_filled(bar, 2.0, t.raised());
                    ui.painter().rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * f32::from(*percent) / 100.0, 4.0)), 2.0, t.accent());
                    let step = if *percent < 100 { format!("Downloading … {percent} %") } else { "Installing …".into() };
                    ui.label(RichText::new(step).size(11.5).color(t.muted()));
                    head(ui, format!("Updating to {version}"));
                });
            }
            Update::Available { release, problem } => {
                frame.show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    if release.file.is_some() {
                        if link(ui, "What is new?", 11.0, t.muted()).clicked() {
                            win::open(&release.page);
                        }
                        let r = btn(ui, t, "Update and restart", Kind::Primary, 11.5);
                        if r.on_hover_text("Downloads the new version, puts it in the place of this one and starts it").clicked() {
                            self.core.install_update();
                        }
                    } else if btn(ui, t, "Open download page", Kind::Normal, 11.5).clicked() {
                        win::open(&release.page);
                    }
                    if let Some(problem) = problem {
                        text(ui, problem, 11.0, t.bad());
                    }
                    head(ui, format!("Version {} available", release.version));
                });
            }
            _ => {}
        }
    }

    fn content(&mut self, ui: &mut Ui, s: &State) {
        let t = &s.theme;
        let (name, sub, _) = self.page.texts();
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.label(RichText::new(name).font(bold(21.0)).color(t.text()));
        ui.label(RichText::new(sub).size(13.0).color(t.muted()));
        ui.add_space(10.0);
        ui.spacing_mut().item_spacing.y = 8.0;
        self.banners(ui, s);
        let page = self.page;
        if page == Page::Licences {
            // Thousands of lines: only the visible ones are laid out.
            let lines: Vec<&str> = LICENCES.lines().collect();
            let font = FontId::monospace(11.0);
            let height = ui.fonts_mut(|f| f.row_height(&font));
            ui.spacing_mut().item_spacing.y = 0.0;
            ScrollArea::both().auto_shrink(false).show_rows(ui, height, lines.len(), |ui, rows| {
                for l in &lines[rows] {
                    ui.add(egui::Label::new(RichText::new(*l).font(font.clone()).color(t.muted())).extend());
                }
            });
            return;
        }
        ScrollArea::vertical().id_salt(format!("{page:?}")).auto_shrink(false).show(ui, |ui| {
            Frame::new().inner_margin(Margin { right: 18, bottom: 18, ..Margin::ZERO }).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 10.0;
                match page {
                    Page::Character => self.character(ui, s),
                    Page::Check => self.check_page(ui, s),
                    Page::Upgrades => self.upgrades(ui, s),
                    Page::Target => self.target_page(ui, s),
                    Page::Source => self.source_page(ui, s),
                    Page::Ai => self.ai_page(ui, s),
                    Page::Look => self.look_page(ui, s),
                    Page::Guide => self.guide_page(ui, s),
                    Page::Licences => {}
                }
            });
        });
    }

    /// Messages, running work, and the wait for poe.ninja.
    fn banners(&mut self, ui: &mut Ui, s: &State) {
        let t = &s.theme;
        let banner = |ui: &mut Ui, color: Color32, add: &mut dyn FnMut(&mut Ui)| {
            Frame::new().fill(fade(color, 0.10)).stroke(Stroke::new(1.0, fade(color, 0.45))).corner_radius(t.small_radius()).inner_margin(Margin::symmetric(12, 8)).show(ui, |ui| {
                ui.set_width(ui.available_width() - 18.0);
                add(ui);
            });
        };
        if let engine::State::Failed(e) = self.core.engine.state() {
            banner(ui, t.bad(), &mut |ui| {
                text(ui, &e, 13.0, t.text());
            });
        }
        if let Some(w) = &s.ninja_wait {
            let left = w.until.saturating_duration_since(std::time::Instant::now()).as_secs();
            banner(ui, t.accent(), &mut |ui| {
                rich(ui, t, &format!("Your poe.ninja page is now open in your browser: click **Refresh character** there. If something changed, your build then loads here by itself ({}:{:02} left).", left / 60, left % 60));
                text(ui, "poe.ninja shows this button only while you are logged in there. This app never sees your login.", 12.0, t.faint());
                ui.horizontal(|ui| {
                    if btn(ui, t, "Load now", Kind::Primary, 12.0).clicked() {
                        self.core.end_ninja_wait(true);
                    }
                    if btn(ui, t, "Open the page again", Kind::Normal, 12.0).clicked() {
                        self.core.open_ninja();
                    }
                    if btn(ui, t, "Cancel", Kind::Ghost, 12.0).clicked() {
                        self.core.end_ninja_wait(false);
                    }
                });
            });
            ui.ctx().request_repaint_after(Duration::from_secs(1));
        } else if let Some(b) = &s.busy {
            banner(ui, t.accent(), &mut |ui| {
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().size(14.0).color(t.accent()));
                    ui.label(RichText::new(b).size(13.0).color(t.text()));
                });
            });
        }
        if let Some(n) = &s.notice {
            let age = n.at.elapsed();
            let long = Duration::from_secs(6);
            if n.tone == Tone::Good && age > long {
                self.core.change(|s| s.notice = None);
                return;
            }
            ui.ctx().request_repaint_after(long.saturating_sub(age));
            let mut close = false;
            banner(ui, if n.tone == Tone::Good { t.good() } else { t.bad() }, &mut |ui| {
                ui.horizontal_top(|ui| {
                    let w = ui.available_width() - 28.0;
                    ui.vertical(|ui| {
                        ui.set_width(w);
                        text(ui, &n.text, 13.0, t.text());
                    });
                    close = icon_btn(ui, "✕", t.muted(), "Close").clicked();
                });
            });
            if close {
                self.core.change(|s| s.notice = None);
            }
        }
    }

    // ---------- Item check ----------

    fn check_page(&mut self, ui: &mut Ui, s: &State) {
        let t = &s.theme;
        card(ui, t, |ui| {
            head(ui, t, "Hotkey", if s.hotkey_active { "active" } else { "not active – used by another program" });
            ui.horizontal(|ui| {
                if self.recording {
                    ui.label(RichText::new("Press the new keys… (Esc to cancel)").size(15.0).color(t.accent_bright()));
                } else {
                    keys(ui, t, &hotkey::labels(&s.stored.settings.hotkey), 16.0);
                }
                ui.add_space(10.0);
                if btn(ui, t, if self.recording { "Cancel" } else { "Change" }, Kind::Normal, 13.0).clicked() {
                    self.recording = !self.recording;
                    self.hotkey_error.clear();
                }
            });
            if self.recording {
                self.record(ui.ctx());
            }
            if !self.hotkey_error.is_empty() {
                text(ui, &self.hotkey_error, 12.5, t.bad());
            }
            text(ui, "Combine with Ctrl or Alt, or use an F-key. Each press sends exactly one copy command to the game.", 12.0, t.faint());
        });
        card(ui, t, |ui| {
            head(ui, t, "In game", "");
            rich(ui, t, "Hover over an item and press the hotkey. The overlay says whether it is **better, worse or a trade-off** for your build, with warnings first.");
            rich(ui, t, "**Basic damage** is what the hits of one projectile do, without charges, Rage and ailments. **Advanced damage** is what maximum charges, Rage, ignite, poison, bleeding and other damage add to it.");
            rich(ui, t, "The overlay attaches to the item card of the game: **beside** it all changed values, what each modifier changes compared with the item you wear (in the same row), and the modifiers you lose; **above or below** it the verdict, warnings and the damage of each skill. It opens when you release the keys.");
            let stays = s.stored.settings.overlay_stays;
            if switch(ui, t, !stays, "Show beside the item and close when the mouse moves away").clicked() {
                if let Some(o) = self.core.overlay.get() {
                    o.hide();
                }
                self.core.change_stored(|s| s.settings.overlay_stays = !stays);
            }
            if stays {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("The overlay stays open until you close it. You can drag it anywhere.").size(12.0).color(t.faint()));
                    if link(ui, "Reset place", 12.0, t.muted()).clicked() {
                        self.core.change_stored(|s| s.settings.overlay_position = None);
                        self.core.notify("The overlay appears next to the mouse again.", Tone::Good);
                    }
                });
            }
        });
    }

    fn record(&mut self, ctx: &egui::Context) {
        let pressed = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::Key { key, pressed: true, modifiers, .. } => Some((*key, *modifiers)),
                _ => None,
            })
        });
        let Some((key, modifiers)) = pressed else { return };
        if key == Key::Escape {
            self.recording = false;
            return;
        }
        let Some(name) = hotkey::from_key(key, modifiers) else {
            self.hotkey_error = "This key cannot be used.".into();
            return;
        };
        match self.core.set_hotkey(&name) {
            Ok(()) => {
                self.recording = false;
                self.hotkey_error.clear();
                self.core.notify(&format!("The item check hotkey is now {name}."), Tone::Good);
            }
            Err(e) => self.hotkey_error = e,
        }
    }

    // ---------- Build source ----------

    fn source_page(&mut self, ui: &mut Ui, s: &State) {
        let t = &s.theme;
        let free = s.busy.is_none();
        let source = s.stored.build.as_ref().map(|b| &b.source);
        let in_use = |on: bool| if on { "● in use" } else { "" };
        card(ui, t, |ui| {
            head(ui, t, "Path of Building 2 file", if matches!(source, Some(BuildSource::File { .. })) { "● in use" } else { "recommended · always up to date" });
            rich(ui, t, "In Path of Building 2 import your character, then save with **Ctrl+S**. Choose the build here once: every save in PoB reloads it. The file is only read on this computer.");
            self.file_list(ui, s, 8, "Use", |core, p| core.use_file(p), |f| matches!(source, Some(BuildSource::File { path, .. }) if *path == f.path.to_string_lossy()).then_some("● Watching"));
            ui.horizontal(|ui| {
                if ui.add_enabled_ui(free, |ui| btn(ui, t, "Choose file…", Kind::Normal, 12.0)).inner.clicked() {
                    self.core.choose_file();
                }
                if btn(ui, t, "Refresh list", Kind::Ghost, 12.0).clicked() {
                    self.core.list_files();
                }
                if btn(ui, t, "Open folder", Kind::Ghost, 12.0).clicked() {
                    win::open(&s.pob_dir.to_string_lossy());
                }
                short(ui, s.pob_dir.to_string_lossy(), FontId::proportional(12.0), t.faint());
            });
        });
        card(ui, t, |ui| {
            head(ui, t, "poe.ninja", in_use(matches!(source, Some(BuildSource::Ninja { .. }))));
            rich(ui, t, "Open your character on **poe.ninja → Builds**, copy the address from the browser and paste it here. Your profile must be public.");
            ui.horizontal(|ui| {
                let field = egui::TextEdit::singleline(&mut self.ninja_link).hint_text("https://poe.ninja/poe2/profile/Account-1234/league/character/Name").margin(vec2(10.0, 7.0));
                let r = ui.add_sized(vec2(ui.available_width() - 92.0, 30.0), field);
                text_menu(&r);
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if (ui.add_enabled_ui(free, |ui| btn(ui, t, "Connect", Kind::Primary, 13.0)).inner.clicked() || enter) && free {
                    self.core.connect_ninja(&self.ninja_link);
                }
            });
            if let Some(n) = &s.stored.settings.ninja {
                boxed(ui, t, false, |ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.label(RichText::new(format!("{} · {}", n.character, n.account)).font(bold(13.0)).color(t.text()));
                        let loaded = s.stored.build.as_ref().filter(|b| matches!(b.source, BuildSource::Ninja { .. }));
                        let loaded = loaded.map_or("not loaded".into(), |b| format!("loaded {}", age_text(&b.imported_at, now_ms())));
                        ui.label(RichText::new(format!("League {} · {loaded}", n.league)).size(12.0).color(t.faint()));
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if btn(ui, t, "Disconnect", Kind::Ghost, 12.0).clicked() {
                            self.core.change_stored(|s| s.settings.ninja = None);
                        }
                        if ui.add_enabled_ui(free, |ui| btn(ui, t, "Refresh", Kind::Primary, 12.0)).inner.clicked() {
                            self.core.refresh_ninja();
                        }
                        if btn(ui, t, "Open on poe.ninja", Kind::Normal, 12.0).clicked() {
                            self.core.open_ninja();
                        }
                    });
                });
            }
            text(ui, "Refresh opens your page: click \"Refresh character\" there, and the new state loads here by itself.", 12.0, t.faint());
        });
        card(ui, t, |ui| {
            head(ui, t, "Path of Building code", in_use(matches!(source, Some(BuildSource::Paste))));
            rich(ui, t, "Also works with a private profile: in Path of Building 2 import your character, then **Export → Generate → Copy**, and click here. The clipboard is read once, only when you click.");
            if ui.add_enabled_ui(free, |ui| btn(ui, t, "Paste build code", Kind::Normal, 13.0)).inner.clicked() {
                self.core.paste_build();
            }
        });
    }

    fn file_list(&self, ui: &mut Ui, s: &State, max: usize, action: &str, run: impl Fn(&Arc<Core>, std::path::PathBuf), current: impl Fn(&engine::pobfile::PobBuildFile) -> Option<&'static str>) {
        let t = &s.theme;
        if s.pob_files.is_empty() {
            text(ui, "No Path of Building 2 builds found in this folder yet. Save your build in PoB (Ctrl+S) and click \"Refresh list\".", 12.5, t.faint());
        }
        for f in s.pob_files.iter().take(max) {
            let now = current(f);
            boxed(ui, t, now.is_some(), |ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    match now {
                        Some(n) => {
                            ui.label(RichText::new(n).font(bold(12.0)).color(t.good()));
                        }
                        None => {
                            if ui.add_enabled_ui(s.busy.is_none(), |ui| btn(ui, t, action, Kind::Normal, 12.0)).inner.clicked() {
                                run(&self.core, f.path.clone());
                            }
                        }
                    }
                    ui.with_layout(Layout::top_down(Align::Min), |ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        short(ui, &f.name, bold(13.0), t.text());
                        let level = f.level.map(|l| format!("Level {}", fmt(l)));
                        let info: Vec<String> = level.into_iter().chain(f.class_name.clone()).chain([format!("saved {}", age_text(&base::util::iso(f.mtime), now_ms()))]).collect();
                        short(ui, info.join(" · "), FontId::proportional(12.0), t.faint());
                    });
                });
            });
        }
    }

    // ---------- Target build ----------

    fn target_page(&mut self, ui: &mut Ui, s: &State) {
        let t = &s.theme;
        let free = s.busy.is_none();
        let target = s.stored.target.as_ref().zip(s.target.as_ref());
        card(ui, t, |ui| {
            head(ui, t, "Target", &target.map(|(_, b)| format!("{} slots with target items", b.slots.len())).unwrap_or_default());
            if let Some((st, b)) = target {
                boxed(ui, t, true, |ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if btn(ui, t, "Remove", Kind::Ghost, 12.0).clicked() {
                            self.core.clear_target();
                        }
                        ui.with_layout(Layout::top_down(Align::Min), |ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            short(ui, &st.name, bold(14.0), t.text());
                            let who = b.ascendancy.clone().or(b.class_name.clone());
                            let level = b.level.map(|l| format!("level {}", fmt(l)));
                            let from = match st.source {
                                TargetSource::File => "from a PoB 2 file",
                                TargetSource::Link => "from a link",
                                TargetSource::Paste => "from a pasted code",
                            };
                            let info: Vec<String> = who.into_iter().chain(level).chain([from.into(), format!("set {}", age_text(&st.imported_at, now_ms()))]).collect();
                            short(ui, info.join(" · "), FontId::proportional(12.0), t.faint());
                        });
                    });
                });
            } else {
                rich(ui, t, "Use the Path of Building code of the build you follow, e.g. from a guide, or a build you saved in Path of Building 2. The item check then shows whether a found item has the stats of that build.");
            }
            if ui.add_enabled_ui(free, |ui| btn(ui, t, if target.is_some() { "Replace with code from clipboard" } else { "Paste target code" }, Kind::Primary, 13.0)).inner.clicked() {
                self.core.paste_target();
            }
            ui.horizontal(|ui| {
                let field = egui::TextEdit::singleline(&mut self.target_link).hint_text("Or a link: pobb.in, pastebin, poe.ninja character, or a guide page with a PoB code").margin(vec2(10.0, 7.0));
                let r = ui.add_sized(vec2(ui.available_width() - 92.0, 30.0), field);
                text_menu(&r);
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if (ui.add_enabled_ui(free, |ui| btn(ui, t, "Use link", Kind::Normal, 13.0)).inner.clicked() || enter) && free {
                    self.core.link_target(&self.target_link);
                }
            });
            if !s.pob_files.is_empty() {
                text(ui, "Or use a build saved in Path of Building 2:", 12.0, t.faint());
                let used = s.stored.target.as_ref().filter(|x| x.source == TargetSource::File).map(|x| x.name.clone());
                self.file_list(ui, s, 6, "Use as target", |core, p| core.file_target(p), |f| (used.as_deref() == Some(&f.name)).then_some("● Target"));
            }
        });
        if let (Some((_, b)), Some(ov)) = (target, &s.overview) {
            self.target_progress(ui, t, b, ov);
        }
    }

    // ---------- AI connection ----------

    fn ai_page(&mut self, ui: &mut Ui, s: &State) {
        let t = &s.theme;
        let on = s.stored.settings.mcp;
        card(ui, t, |ui| {
            head(ui, t, "AI connection (MCP)", if on { "on" } else { "off" });
            rich(ui, t, "Lets an AI assistant on this computer – Claude Desktop, Claude Code, Codex CLI, Gemini CLI, VS Code and others with **MCP** – read your character and ask Path of Building how an item would change it.");
            if switch(ui, t, on, "Allow AI assistants to read my build").clicked() {
                self.core.change_stored(|s| s.settings.mcp = !on);
            }
            text(ui, "Only on this computer, no network port. The assistant can change only things in this app: your target build, an item equipped here to try it, or which saved PoB build is used. It does nothing in the game and buys nothing.", 12.0, t.faint());
        });
        card(ui, t, |ui| {
            if !on {
                ui.set_opacity(0.5);
            }
            head(ui, t, "Set it up in your AI program", "");
            rich(ui, t, "**Claude Desktop:** Settings → Developer → Edit config, paste this into claude_desktop_config.json and restart Claude. Other programs use the same entry in their MCP settings.");
            let (json, command) = mcp_setup();
            for (code, before) in [(&json, ""), (&command, "**Claude Code:** run this once in a terminal:")] {
                if !before.is_empty() {
                    rich(ui, t, before);
                }
                Frame::new().fill(t.background()).stroke(Stroke::new(1.0, t.line())).corner_radius(t.small_radius()).inner_margin(12).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    text(ui, code, 12.0, t.text());
                });
                if btn(ui, t, "Copy", Kind::Normal, 12.0).clicked() && win::set_clipboard_text(code) {
                    self.core.notify("Copied – paste it into your AI program.", Tone::Good);
                }
            }
            text(ui, "The path points to this copy of the app. After you move it, copy the entry again.", 12.0, t.faint());
        });
        card(ui, t, |ui| {
            head(ui, t, "What the assistant can ask", "");
            for (name, what) in [
                ("get_character", "Class, level, main skill, every item with its modifiers, jewels, gems, keystones."),
                ("get_stats", "Life, energy shield, resistances, maximum hits, attributes, DPS."),
                ("evaluate_item", "How much damage and defence an item text would add or cost in each slot."),
                ("get_target / set_target_build", "Your target build and what your gear still misses; sets it from a code or a link."),
                ("get_skill_details / get_defence_details", "All numbers of one skill, or of your defences."),
                ("get_last_item_check", "The item you last checked in game – just ask \"is this item good?\"."),
                ("what_if", "What a modifier would give you, without a change to your build."),
                ("price_item", "poe.ninja's price of currency, runes, omens or a unique."),
                ("equip_item", "Equips an item in this app's copy of your build. \"Reset\" undoes it."),
                ("list_builds / use_build", "Your builds saved in Path of Building 2, and switching to another one."),
                ("search_upgrades", "The upgrade search, up to 3 slots per question."),
            ] {
                ui.horizontal_top(|ui| {
                    let w = 260.0;
                    ui.allocate_ui(vec2(w, 16.0), |ui| {
                        ui.set_width(w);
                        text(ui, name, 12.5, t.accent());
                    });
                    text(ui, what, 12.5, t.muted());
                });
            }
        });
    }

    // ---------- Look ----------

    fn look_page(&mut self, ui: &mut Ui, s: &State) {
        let t = &s.theme;
        let mut new = t.clone();
        card(ui, t, |ui| {
            head(ui, t, "Colours", "");
            ui.horizontal(|ui| {
                let now = theme::PRESETS.iter().position(|p| Colors::preset(p) == t.colors).unwrap_or(usize::MAX);
                if let Some(i) = choice(ui, t, &theme::PRESETS, now) {
                    new.colors = Colors::preset(theme::PRESETS[i]);
                }
            });
            ui.add_space(4.0);
            let mut colors = new.colors.all();
            grid(ui, "colors", colors.len(), 200.0, |ui, i, _| {
                let (name, hex) = &mut colors[i];
                ui.horizontal(|ui| {
                    if ui.color_edit_button_srgb(&mut hex.0).changed() {
                        **hex = Hex(hex.0);
                    }
                    ui.label(RichText::new(*name).size(12.5).color(t.muted()));
                });
            });
        });
        card(ui, t, |ui| {
            head(ui, t, "Size and transparency", "");
            let slider = |ui: &mut Ui, name: &str, v: &mut f32, min: f32, max: f32, percent: bool| {
                ui.horizontal(|ui| {
                    ui.allocate_ui(vec2(190.0, 20.0), |ui| {
                        ui.set_width(190.0);
                        ui.label(RichText::new(name).color(t.muted()));
                    });
                    ui.spacing_mut().slider_width = 240.0;
                    let s = egui::Slider::new(v, min..=max).show_value(false);
                    // The text size changes when the mouse is released: the slider must not move under it.
                    ui.add(s.step_by(if percent { 0.01 } else { 1.0 }));
                    ui.label(RichText::new(if percent { format!("{:.0}%", *v * 100.0) } else { format!("{v:.0}") }).color(t.text()));
                });
            };
            slider(ui, "Text size", &mut new.text_size, 0.7, 1.8, true);
            slider(ui, "Overlay size", &mut new.overlay_size, 0.7, 1.8, true);
            slider(ui, "Window opacity", &mut new.window_opacity, 0.4, 1.0, true);
            slider(ui, "Overlay opacity", &mut new.overlay_opacity, 0.4, 1.0, true);
            slider(ui, "Round corners", &mut new.corner_radius, 0.0, 24.0, false);
            ui.horizontal(|ui| {
                ui.allocate_ui(vec2(190.0, 20.0), |ui| {
                    ui.set_width(190.0);
                    ui.label(RichText::new("Font file").color(t.muted()));
                });
                text_menu(&ui.add(egui::TextEdit::singleline(&mut new.font).hint_text("e.g. georgia.ttf (empty = Segoe UI)").desired_width(240.0)));
            });
        });
        ui.horizontal(|ui| {
            if btn(ui, t, "Back to the normal look", Kind::Normal, 12.0).clicked() {
                new = Theme::default();
            }
            short(ui, format!("Saved in {}", theme::file().display()), FontId::proportional(12.0), t.faint());
        });
        if new != *t {
            self.unsaved_look = true;
            self.core.set_theme(new, false);
        } else if self.unsaved_look && !ui.input(|i| i.pointer.any_down()) {
            self.unsaved_look = false;
            self.core.set_theme(new, true);
        }
    }

    // ---------- How to use ----------

    fn guide_page(&mut self, ui: &mut Ui, s: &State) {
        let t = &s.theme;
        let hot = hotkey::labels(&s.stored.settings.hotkey).join("+");
        let steps: [(&str, String, Option<Page>); 6] = [
            ("Load your character", "In Path of Building 2 import your character and save it (**Ctrl+S**), then pick that build once: every save in PoB reloads it here. Or use your public poe.ninja profile, or a pasted PoB code.".into(), Some(Page::Source)),
            ("See where your build stands", "Your gear, skills, defences and damage as Path of Building calculates them. Red boxes are things to fix first, e.g. **resistances below the cap**.".into(), Some(Page::Character)),
            ("Check items you find", format!("In game, hover over an item and press **{hot}**. The overlay answers **better, worse or trade-off** with the change in basic damage, advanced damage and effective HP. **Equip in my build** keeps the item in your build here until the next import."), Some(Page::Check)),
            ("Find upgrades for your budget", "Set a budget per item, how much damage and defence count, and the slots, then **Find upgrades**. Every listing is calculated in your build. Click a listing to open it on the trade site; **buying stays with you**.".into(), Some(Page::Upgrades)),
            ("Follow a guide (optional)", "Paste the guide's PoB code or a link. The item check then also says \"Fits your build: 3 of 4\", and the page shows what your gear still misses.".into(), Some(Page::Target)),
            ("Ask an AI assistant (optional)", "Let Claude, OpenAI Codex, Gemini CLI and others read your build and ask Path of Building about items. Off by default.".into(), Some(Page::Ai)),
        ];
        for (i, (title, what, page)) in steps.into_iter().enumerate() {
            card(ui, t, |ui| {
                ui.horizontal_top(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
                    ui.painter().circle(r.center(), 14.0, fade(t.accent(), 0.12), Stroke::new(1.0, t.accent_deep()));
                    ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, i + 1, bold(13.0), t.accent_bright());
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 4.0;
                        ui.label(RichText::new(title).font(bold(14.0)).color(t.text()));
                        rich(ui, t, &what);
                        if let Some(p) = page {
                            if link(ui, &format!("Open {} →", p.texts().0), 12.5, t.accent()).clicked() {
                                self.go(p);
                            }
                        }
                    });
                });
            });
        }
        card(ui, t, |ui| {
            head(ui, t, "Good to know", "");
            rich(ui, t, "• All numbers are **Path of Building calculations**, not measurements in game.");
            rich(ui, t, "• Play PoE2 in **windowed** or **windowed fullscreen** mode, otherwise the overlay is behind the game.");
            rich(ui, t, "• No game memory is read, nothing is injected. The trade site is only searched when you click.");
        });
    }
}

fn side_label(ui: &mut Ui, t: &Theme, name: &str) {
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        ui.add_space(10.0);
        caps(ui, name, t.faint());
    });
}

/// One line in a list.
pub(crate) fn boxed(ui: &mut Ui, t: &Theme, on: bool, add: impl FnOnce(&mut Ui)) {
    let (fill, line) = if on { (fade(t.accent(), 0.07), t.accent_deep()) } else { (t.background(), t.line()) };
    Frame::new().fill(fill).stroke(Stroke::new(1.0, line)).corner_radius(t.small_radius()).inner_margin(Margin::symmetric(12, 7)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.allocate_ui_with_layout(vec2(ui.available_width(), 34.0), Layout::left_to_right(Align::Center), add);
    });
}

/// The app's own title bar: drag, double click, and the three buttons.
fn title_bar(ui: &mut Ui, t: &Theme, all: Rect, maximized: bool) {
    let ctx = ui.ctx().clone();
    let bar = Rect::from_min_size(all.min, vec2(all.width(), TOP));
    let r = ui.interact(bar, ui.scope_id().with("bar"), Sense::click_and_drag());
    if r.double_clicked() {
        ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
    } else if r.drag_started_by(egui::PointerButton::Primary) {
        ctx.send_viewport_cmd(ViewportCommand::StartDrag);
    }
    for i in 0..3 {
        let b = Rect::from_min_size(pos2(all.right() - 42.0 * (i + 1) as f32 - 4.0, all.top() + 4.0), vec2(40.0, 28.0));
        let r = ui.interact(b, ui.scope_id().with(("window", i)), Sense::click());
        if r.hovered() {
            ui.painter().rect_filled(b, t.small_radius(), if i == 0 { t.bad() } else { t.hover() });
        }
        let s = Stroke::new(1.2, if r.hovered() { Color32::WHITE } else { t.muted() });
        let c = b.center();
        match i {
            0 => {
                ui.painter().line_segment([c + vec2(-4.5, -4.5), c + vec2(4.5, 4.5)], s);
                ui.painter().line_segment([c + vec2(4.5, -4.5), c + vec2(-4.5, 4.5)], s);
            }
            1 => {
                ui.painter().rect_stroke(Rect::from_center_size(c, vec2(9.0, 9.0)), 1, s, StrokeKind::Middle);
            }
            _ => {
                ui.painter().line_segment([c + vec2(-5.0, 0.0), c + vec2(5.0, 0.0)], s);
            }
        }
        if r.clicked() {
            ctx.send_viewport_cmd(match i {
                0 => ViewportCommand::Close,
                1 => ViewportCommand::Maximized(!maximized),
                _ => ViewportCommand::Minimized(true),
            });
        }
    }
}

/// A window without a Windows frame needs its own edges for a change of size.
fn resize_edges(ui: &mut Ui, all: Rect) {
    use ResizeDirection::*;
    const W: f32 = 5.0;
    const CORNER: f32 = 14.0;
    let (l, r, t, b) = (all.left(), all.right(), all.top(), all.bottom());
    let edges = [
        (North, pos2(l, t), pos2(r, t + W), CursorIcon::ResizeVertical),
        (South, pos2(l, b - W), pos2(r, b), CursorIcon::ResizeVertical),
        (West, pos2(l, t), pos2(l + W, b), CursorIcon::ResizeHorizontal),
        (East, pos2(r - W, t), pos2(r, b), CursorIcon::ResizeHorizontal),
        (NorthWest, pos2(l, t), pos2(l + CORNER, t + CORNER / 2.0), CursorIcon::ResizeNwSe),
        (NorthEast, pos2(r - CORNER / 2.0, t), pos2(r, t + CORNER / 2.0), CursorIcon::ResizeNeSw),
        (SouthWest, pos2(l, b - CORNER), pos2(l + CORNER, b), CursorIcon::ResizeNeSw),
        (SouthEast, pos2(r - CORNER, b - CORNER), pos2(r, b), CursorIcon::ResizeNwSe),
    ];
    for (i, (direction, a, c, cursor)) in edges.into_iter().enumerate() {
        let r = ui.interact(Rect::from_min_max(a, c), ui.scope_id().with(("edge", i)), Sense::drag()).on_hover_cursor(cursor);
        if r.drag_started() {
            ui.ctx().send_viewport_cmd(ViewportCommand::BeginResize(direction));
        }
    }
}
