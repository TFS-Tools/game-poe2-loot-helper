//! The large pages: character, upgrades, and the progress towards the target build.
use crate::{
    core::State,
    theme::{bold, fade, Theme},
    ui::{App, Page},
    widgets::*,
    win,
};
use base::{
    types::*,
    util::{age_text, compact, fmt, is_stale, now_ms, short as tiny, signed_pct},
};
use eframe::egui::{
    self, pos2, text::LayoutJob, vec2, Align, Align2, Color32, CursorIcon, FontId, Frame, Layout, Margin, Rect, Response, RichText, Sense, Stroke, StrokeKind, TextFormat, TextWrapMode, TextureHandle, Ui,
};
use logic::upgrades::UPGRADE_SLOTS;

const LIFE: Color32 = Color32::from_rgb(0xe8, 0x8f, 0x8f);
const SHIELD: Color32 = Color32::from_rgb(0x9f, 0xd3, 0xe6);
const MANA: Color32 = Color32::from_rgb(0x8c, 0x96, 0xff);
const SPIRIT: Color32 = Color32::from_rgb(0xd7, 0xc2, 0x7a);
const DEX: Color32 = Color32::from_rgb(0x9f, 0xd5, 0x9a);
const PHYS: Color32 = Color32::from_rgb(0xd8, 0xcf, 0xbf);
const ELEMENTS: [(&str, Color32); 4] =
    [("Fire", Color32::from_rgb(0xf0, 0x90, 0x7e)), ("Cold", Color32::from_rgb(0x8f, 0xc3, 0xf0)), ("Lightning", Color32::from_rgb(0xf0, 0xd7, 0x7e)), ("Chaos", Color32::from_rgb(0xc7, 0x9a, 0xe8))];
const ATTRIBUTES: [(&str, Color32); 3] = [("Str", LIFE), ("Dex", DEX), ("Int", MANA)];

/// Slot, name of an empty slot, and place in the grid: column, row, width, height.
const DOLL: [(&str, &str, [f32; 4]); 10] = [
    ("Weapon 1", "Main hand", [0.0, 0.0, 2.0, 4.0]),
    ("Weapon 2", "Off hand", [6.0, 0.0, 2.0, 4.0]),
    ("Helmet", "Helmet", [3.0, 0.0, 2.0, 2.0]),
    ("Body Armour", "Body", [3.0, 2.0, 2.0, 3.0]),
    ("Amulet", "Amulet", [5.0, 1.0, 1.0, 1.0]),
    ("Ring 1", "Ring", [2.0, 3.0, 1.0, 1.0]),
    ("Ring 2", "Ring", [5.0, 3.0, 1.0, 1.0]),
    ("Gloves", "Gloves", [0.0, 4.0, 2.0, 2.0]),
    ("Boots", "Boots", [6.0, 4.0, 2.0, 2.0]),
    ("Belt", "Belt", [3.0, 5.0, 2.0, 1.0]),
];
const CELL: f32 = 52.0;
const GAP: f32 = 6.0;

/// "a / b / c", each part in its colour.
fn parts(t: &Theme, list: &[(String, Color32)]) -> LayoutJob {
    let mut job = LayoutJob::default();
    for (i, (text, color)) in list.iter().enumerate() {
        if i > 0 {
            job.append(" / ", 0.0, TextFormat::simple(FontId::proportional(13.0), t.faint()));
        }
        job.append(text, 0.0, TextFormat::simple(bold(13.0), *color));
    }
    job
}

fn stat(ui: &mut Ui, t: &Theme, name: &str, value: LayoutJob) -> Response {
    let galley = ui.painter().layout_job(value);
    let (r, res) = ui.allocate_exact_size(vec2(ui.available_width(), 19.0), Sense::hover());
    let left = ui.painter().layout_job({
        let mut j = LayoutJob::simple_singleline(name.into(), FontId::proportional(13.0), t.muted());
        j.wrap = egui::text::TextWrapping::truncate_at_width((r.width() - galley.size().x - 10.0).max(20.0));
        j
    });
    ui.painter().galley(pos2(r.left(), r.center().y - left.size().y / 2.0), left, t.muted());
    ui.painter().galley(pos2(r.right() - galley.size().x, r.center().y - galley.size().y / 2.0), galley, t.text());
    res
}

fn warning(ui: &mut Ui, t: &Theme, s: String) {
    Frame::new().fill(fade(t.bad(), 0.10)).stroke(Stroke::new(1.0, fade(t.bad(), 0.35))).corner_radius(t.small_radius()).inner_margin(Margin::symmetric(9, 5)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        text(ui, s, 12.0, t.bad().lerp_to_gamma(Color32::WHITE, 0.35));
    });
}

/// The item as the game shows it.
pub fn item_tip(ui: &mut Ui, t: &Theme, item: &ItemInfo) {
    ui.set_max_width(380.0);
    ui.spacing_mut().item_spacing.y = 2.0;
    let color = t.rarity(item.rarity);
    ui.vertical_centered(|ui| {
        ui.style_mut().wrap_mode = Some(TextWrapMode::Extend);
        ui.label(RichText::new(item.short_name()).font(bold(14.0)).color(color));
        if item.title.as_deref().is_some_and(|n| n != item.base) {
            ui.label(RichText::new(&item.base).size(12.5).color(color));
        }
        let quality = item.quality.filter(|q| *q > 0.0).map(|q| format!("Quality +{}%", fmt(q)));
        let level = item.item_level.filter(|l| *l > 0.0).map(|l| format!("Item level {}", fmt(l)));
        let meta: Vec<_> = quality.into_iter().chain(level).collect();
        if !meta.is_empty() {
            ui.label(RichText::new(meta.join(" · ")).size(12.0).color(t.faint()));
        }
    });
    let group = |k: ModKind| if k == ModKind::Unique { ModKind::Explicit } else { k };
    let mut last = None;
    for m in &item.mods {
        if last != Some(group(m.kind)) {
            ui.separator();
            last = Some(group(m.kind));
        }
        let color = match m.kind {
            ModKind::Enchant | ModKind::Rune => SHIELD,
            ModKind::Unique => t.unique().lerp_to_gamma(Color32::WHITE, 0.25),
            _ => t.magic(),
        };
        text(ui, &m.text, 12.5, fade(color, if m.inactive { 0.45 } else { 1.0 }));
    }
    if item.corrupted {
        ui.label(RichText::new("Corrupted").size(12.5).color(t.bad()));
    }
}

fn draw_picture(p: &egui::Painter, rect: Rect, tex: &TextureHandle, strength: f32) {
    let size = tex.resolution_vec2();
    let k = (rect.width() * 0.92 / size.x).min(rect.height() * 0.92 / size.y);
    p.image(tex.id(), Rect::from_center_size(rect.center(), size * k), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE.gamma_multiply(strength));
}

impl App {
    /// One place for an item: its picture, or its name if the game has no picture. `ghost`: shown faintly if it is empty.
    #[allow(clippy::too_many_arguments)]
    fn cell(&mut self, ui: &mut Ui, s: &State, rect: Rect, item: Option<&ItemInfo>, ghost: Option<&ItemInfo>, slot: &str, label: &str) {
        let t = &s.theme;
        let p = ui.painter().clone();
        let Some(item) = item else {
            p.rect(rect, 6, fade(t.background(), 0.6), Stroke::new(1.0, t.line()), StrokeKind::Inside);
            // A two-handed weapon also fills the off hand, as in the game.
            if let Some(tex) = ghost.and_then(|g| self.picture(ui.ctx(), &pictures::item_key(g))) {
                draw_picture(&p, rect, &tex, 0.4);
                return;
            }
            p.text(rect.center(), Align2::CENTER_CENTER, label, FontId::proportional(10.5), fade(t.faint(), 0.8));
            return;
        };
        let r = ui.interact(rect, ui.scope_id().with(("cell", slot)), Sense::hover());
        let color = t.rarity(item.rarity);
        let line = if r.hovered() { t.accent() } else if item.rarity == Rarity::Normal { t.border() } else { fade(color, 0.35) };
        p.rect_filled(rect, 6, t.background());
        p.rect(rect, 6, if item.rarity == Rarity::Normal { fade(t.raised(), 0.5) } else { fade(color, 0.09) }, Stroke::new(1.0, line), StrokeKind::Inside);
        match self.picture(ui.ctx(), &pictures::item_key(item)) {
            Some(tex) => {
                draw_picture(&p, rect, &tex, 1.0);
            }
            None => {
                let mut job = LayoutJob::simple(item.short_name().into(), bold(11.0), color, rect.width() - 6.0);
                job.halign = Align::Center;
                job.wrap.max_rows = (rect.height() / 15.0).max(1.0) as usize;
                let g = p.layout_job(job);
                p.galley(pos2(rect.center().x, rect.center().y - g.size().y / 2.0), g, color);
            }
        }
        if item.corrupted {
            p.circle_filled(rect.right_top() + vec2(-7.0, 7.0), 3.5, t.bad());
        }
        if s.stored.build.as_ref().is_some_and(|b| b.equips.iter().any(|e| e.slot == slot)) {
            p.circle_filled(rect.left_top() + vec2(7.0, 7.0), 3.5, t.accent_bright());
        }
        r.on_hover_ui_at_pointer(|ui| item_tip(ui, t, item));
    }

    // ---------- Character ----------

    pub(crate) fn character(&mut self, ui: &mut Ui, s: &State) {
        let t = &s.theme;
        let Some(ov) = s.overview.clone() else {
            let starting = self.core.engine.state() == engine::State::Starting || s.busy.is_some();
            card(ui, t, |ui| {
                ui.add_space(20.0);
                if starting {
                    head(ui, t, "Starting Path of Building…", "");
                    rich(ui, t, "The calculations run in Path of Building, which takes about two seconds to start. Your build appears here right after.");
                } else {
                    head(ui, t, "No build loaded yet", "");
                    rich(ui, t, "Choose the build you save in **Path of Building 2**: it reloads on every save. Or link your character on poe.ninja, or paste a Path of Building code.");
                    ui.horizontal(|ui| {
                        if btn(ui, t, "Set up build source", Kind::Primary, 13.0).clicked() {
                            self.go(Page::Source);
                        }
                        if btn(ui, t, "Paste build code", Kind::Normal, 13.0).clicked() {
                            self.core.paste_build();
                        }
                        if link(ui, "How to use →", 13.0, t.muted()).clicked() {
                            self.go(Page::Guide);
                        }
                    });
                }
                ui.add_space(20.0);
            });
            return;
        };
        self.profile(ui, s, &ov);
        if ui.available_width() >= 840.0 {
            split(ui, 330.0, 12.0, |left, right| {
                self.left_column(left, s, &ov);
                card(right, t, |ui| stats(ui, t, &ov));
            });
        } else {
            self.left_column(ui, s, &ov);
            card(ui, t, |ui| stats(ui, t, &ov));
        }
    }

    fn profile(&mut self, ui: &mut Ui, s: &State, ov: &Overview) {
        let t = &s.theme;
        let Some(b) = s.stored.build.clone() else { return };
        let class = ov.ascendancy.clone().filter(|a| a != "None" && !a.is_empty()).or(ov.class_name.clone()).unwrap_or_default();
        let now = now_ms();
        let time = b.snapshot_at.as_ref().unwrap_or(&b.imported_at);
        let (from, name, facts) = match &b.source {
            BuildSource::Ninja { account, character, league } => {
                let league = b.league_name.clone().unwrap_or_else(|| league[..1].to_uppercase() + &league[1..]);
                let account = account.rsplit_once('-').map_or(account.clone(), |(a, n)| format!("{a}#{n}"));
                (format!("{league} league"), character.clone(), vec![("Account", account, false), ("Loaded", age_text(&b.imported_at, now), is_stale(&b.imported_at, now))])
            }
            BuildSource::File { name, .. } => ("Path of Building 2 file".into(), name.clone(), vec![("Saved in PoB", age_text(time, now), is_stale(time, now)), ("Updates", "on every save".into(), false)]),
            BuildSource::Paste => ("From a Path of Building code".into(), class.clone(), vec![("Pasted", age_text(&b.imported_at, now), is_stale(&b.imported_at, now))]),
        };
        card(ui, t, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    caps(ui, &from, t.accent());
                    ui.label(RichText::new(name).font(bold(23.0)).color(t.text()));
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        ui.label(RichText::new(format!("Level {}", ov.level.map_or("?".into(), fmt))).font(bold(13.5)).color(t.text()));
                        ui.label(RichText::new(class).size(13.5).color(t.muted()));
                    });
                });
                ui.add_space(20.0);
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 24.0;
                        for (name, value, old) in facts {
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                caps(ui, name, t.faint());
                                ui.label(RichText::new(value).size(13.0).color(if old { t.accent_bright() } else { t.text() }));
                            });
                        }
                    });
                    if !b.equips.is_empty() {
                        ui.horizontal(|ui| {
                            let n = b.equips.len();
                            let list: Vec<_> = b.equips.iter().map(|e| format!("{}: {} ({})", e.slot, e.name, age_text(&e.at, now))).collect();
                            ui.label(RichText::new(format!("● {n} item{} changed here", if n == 1 { "" } else { "s" })).size(12.0).color(t.accent_bright())).on_hover_text(list.join("\n"));
                            if link(ui, "Reset", 12.0, t.muted()).on_hover_text("Undo the items equipped in this app").clicked() {
                                self.core.reset_equips();
                            }
                        });
                    }
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let free = s.busy.is_none();
                    if matches!(b.source, BuildSource::Ninja { .. }) && s.stored.settings.ninja.is_some() && ui.add_enabled_ui(free, |ui| btn(ui, t, "Refresh", Kind::Primary, 12.0)).inner.clicked() {
                        self.core.refresh_ninja();
                    }
                    if ui.add_enabled_ui(free, |ui| btn(ui, t, "Paste code", Kind::Normal, 12.0)).inner.on_hover_text("Reads a Path of Building code from the clipboard").clicked() {
                        self.core.paste_build();
                    }
                    if btn(ui, t, "Copy PoB code", Kind::Normal, 12.0).on_hover_text("Copies the build code for Path of Building").clicked() {
                        self.core.copy_build();
                    }
                });
            });
        });
    }

    fn left_column(&mut self, ui: &mut Ui, s: &State, ov: &Overview) {
        let t = &s.theme;
        ui.spacing_mut().item_spacing.y = 10.0;
        card(ui, t, |ui| self.equipment(ui, s, ov));
        card(ui, t, |ui| self.gems(ui, s, ov));
        card(ui, t, |ui| {
            let p = &ov.passives;
            let sets = if p.weapon_set_points > 0.0 { format!(" (incl. {} weapon set)", fmt(p.weapon_set_points)) } else { String::new() };
            head(ui, t, "Ascendancy and keystones", &format!("{} passives{sets} · {} ascendancy", fmt(p.points), fmt(p.ascendancy_points)));
            if p.nodes.is_empty() {
                text(ui, "No ascendancy or keystones allocated.", 12.5, t.faint());
            }
            grid(ui, "nodes", p.nodes.len(), 230.0, |ui, i, h| {
                let n = &p.nodes[i];
                grid_box(ui, t, h, t.line(), t.background(), |ui| {
                    text(ui, &n.name, 13.0, t.accent_bright());
                    caps(ui, if n.kind == "ascendancy" { "Ascendancy" } else { "Keystone" }, t.faint());
                    for l in &n.lines {
                        text(ui, l, 12.0, t.magic());
                    }
                });
            });
        });
    }

    fn equipment(&mut self, ui: &mut Ui, s: &State, ov: &Overview) {
        let t = &s.theme;
        let set = self.shown_set.unwrap_or(ov.weapon_set);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Equipment").font(bold(15.0)).color(t.text()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let names = [1, 2].map(|n| format!("{}{}", if n == 1 { "I" } else { "II" }, if n == ov.weapon_set { " ●" } else { "" }));
                if let Some(i) = choice(ui, t, &[&names[0], &names[1]], (set - 1).max(0) as usize) {
                    self.shown_set = Some(i as i64 + 1);
                }
                ui.label(RichText::new("Weapon set").size(12.0).color(t.faint()));
            });
        });
        let size = |n: f32| n * CELL + (n - 1.0) * GAP;
        let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), size(6.0) + 6.0), Sense::hover());
        let start = pos2(area.center().x - size(8.0) / 2.0, area.top() + 4.0);
        for (slot, label, [x, y, w, h]) in DOLL {
            let name = if slot.starts_with("Weapon") && set == 2 { format!("{slot} Swap") } else { slot.to_string() };
            let rect = Rect::from_min_size(start + vec2(x, y) * (CELL + GAP), vec2(size(w), size(h)));
            let ghost = slot.starts_with("Weapon 2").then(|| ov.worn(&name.replace('2', "1"))).flatten().filter(|w| w.two_handed);
            self.cell(ui, s, rect, ov.worn(&name), ghost, &name, label);
        }
        // Flasks are two cells high, charms one.
        let belt: Vec<_> = ["Flask", "Charm"].iter().flat_map(|k| ov.gear.iter().filter(move |g| g.slot.starts_with(k))).filter_map(|g| Some((g, g.item.as_ref()?))).collect();
        if !belt.is_empty() {
            let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), CELL * 2.0), Sense::hover());
            let gap = if belt.iter().any(|b| b.0.slot.starts_with("Flask")) && belt.iter().any(|b| b.0.slot.starts_with("Charm")) { 14.0 } else { 0.0 };
            let mut x = area.center().x - (size(belt.len() as f32) + gap) / 2.0;
            let mut charm = false;
            for (g, item) in belt {
                if g.slot.starts_with("Charm") && !std::mem::replace(&mut charm, true) {
                    x += gap;
                }
                let h = if charm { CELL } else { CELL * 2.0 };
                self.cell(ui, s, Rect::from_min_size(pos2(x, area.top()), vec2(CELL, h)), Some(item), None, &g.slot, "");
                x += CELL + GAP;
            }
        }
        if !ov.jewels.is_empty() {
            ui.add_space(4.0);
            caps(ui, "Jewels", t.faint());
            grid(ui, "jewels", ov.jewels.len(), 210.0, |ui, i, h| {
                let j = &ov.jewels[i];
                let r = grid_box(ui, t, h, t.line(), t.background(), |ui| {
                    ui.horizontal(|ui| {
                        if self.picture(ui.ctx(), &pictures::item_key(&j.item)).is_some() {
                            let (r, _) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::hover());
                            self.cell(ui, s, r, Some(&j.item), None, &j.slot, "");
                        }
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            short(ui, j.item.short_name(), bold(12.5), t.rarity(j.item.rarity));
                            if j.item.title.is_some() {
                                short(ui, &j.item.base, FontId::proportional(11.5), t.muted());
                            }
                        });
                    });
                });
                r.on_hover_ui_at_pointer(|ui| item_tip(ui, t, &j.item));
            });
        }
    }

    fn gems(&mut self, ui: &mut Ui, s: &State, ov: &Overview) {
        let t = &s.theme;
        let groups: Vec<_> = ov.gem_groups.iter().filter(|g| g.gems.iter().any(|x| !x.support)).collect();
        head(ui, t, "Skills", &format!("{} active groups", groups.iter().filter(|g| g.enabled).count()));
        if groups.is_empty() {
            text(ui, "No skills in this build.", 12.5, t.faint());
        }
        grid(ui, "gems", groups.len(), 220.0, |ui, i, h| {
            let g = groups[i];
            let (line, fill) = if g.main { (t.accent_deep(), fade(t.accent(), 0.07)) } else { (t.line(), t.background()) };
            if !g.enabled {
                ui.set_opacity(0.5);
            }
            grid_box(ui, t, h, line, fill, |ui| {
                let mut gem = |ui: &mut Ui, x: &Gem, size: f32, font: FontId, color: Color32| {
                    ui.horizontal(|ui| {
                        if let Some(tex) = self.picture(ui.ctx(), &pictures::gem_key(x)) {
                            ui.add(egui::Image::new((tex.id(), vec2(size, size))));
                        }
                        let level = x.level.filter(|_| !x.support).map(fmt);
                        let quality = x.quality.filter(|q| !x.support && *q > 0.0).map(|q| format!("{}%", fmt(q)));
                        let info: Vec<_> = level.into_iter().chain(quality).collect();
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(RichText::new(info.join(" / ")).size(11.5).color(t.faint()));
                            ui.with_layout(Layout::left_to_right(Align::Center), |ui| short(ui, &x.name, font, fade(color, if x.enabled { 1.0 } else { 0.45 })));
                        });
                    });
                };
                for x in g.gems.iter().filter(|x| !x.support) {
                    gem(ui, x, 28.0, bold(13.0), t.gem());
                }
                let tags = [g.main.then(|| "Main skill".to_string()), g.from_item.then(|| "from item".into()), (!g.enabled).then(|| "disabled".into()), g.label.clone().filter(|l| !l.is_empty())];
                let tags: Vec<_> = tags.into_iter().flatten().collect();
                if !tags.is_empty() {
                    short(ui, tags.join(" · "), FontId::proportional(11.0), if g.main { t.accent() } else { t.faint() });
                }
                for x in g.gems.iter().filter(|x| x.support) {
                    gem(ui, x, 20.0, FontId::proportional(12.0), Color32::from_rgb(0x9f, 0xb7, 0xc9));
                }
            });
        });
    }

    // ---------- Target build ----------

    pub(crate) fn target_progress(&mut self, ui: &mut Ui, t: &Theme, target: &TargetBuild, ov: &Overview) {
        let rows: Vec<_> = target
            .slots
            .iter()
            .map(|ts| {
                let swap = format!("{} Swap", ts.slot);
                let mine = if ts.slot.starts_with("Weapon") && ov.weapon_set == 2 { ov.worn(&swap) } else { ov.worn(&ts.slot) };
                (ts, mine, mine.map(|m| logic::targets::fit_against(ts, m)))
            })
            .collect();
        let has = |fit: &Option<Fit>, w: &WantedStat| fit.as_ref().and_then(|f| f.have.iter().find(|h| h.stat.key == w.key)).cloned();
        let counted = |(ts, _, fit): &(&TargetSlot, Option<&ItemInfo>, Option<Fit>)| {
            let list: Vec<_> = ts.wanted.iter().filter(|w| !w.minor).collect();
            (list.iter().filter(|w| has(fit, w).is_some()).count(), list.len())
        };
        let (have, total) = rows.iter().map(counted).fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
        let share = have as f32 / total.max(1) as f32;
        card(ui, t, |ui| {
            head(ui, t, "Your gear and the target", &format!("{have} of {total} target stats ({:.0}%)", share * 100.0));
            meter(ui, t, share);
            for row in &rows {
                let (ts, mine, fit) = row;
                ui.separator();
                let (h, n) = counted(row);
                ui.horizontal_top(|ui| {
                    ui.allocate_ui(vec2(96.0, 18.0), |ui| {
                        ui.set_width(96.0);
                        ui.label(RichText::new(&ts.slot).font(bold(13.0)).color(t.text()));
                    });
                    let w = ui.available_width() - 50.0;
                    ui.vertical(|ui| {
                        ui.set_width(w);
                        ui.spacing_mut().item_spacing.y = 5.0;
                        let mut job = LayoutJob::default();
                        let quiet = TextFormat::simple(FontId::proportional(12.5), t.muted());
                        let rarity = if ts.unique { t.unique() } else { t.rare() };
                        job.append("Target ", 0.0, quiet.clone());
                        job.append(&ts.name, 0.0, TextFormat::simple(bold(12.5), rarity));
                        if !ts.unique {
                            job.append(&format!(" ({})", ts.base), 0.0, quiet.clone());
                        }
                        job.append(" · yours ", 0.0, quiet);
                        job.append(mine.map_or("empty", |m| m.short_name()), 0.0, TextFormat::simple(bold(12.5), mine.map_or(t.faint(), |m| t.rarity(m.rarity))));
                        ui.add(egui::Label::new(job).wrap());
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
                            for x in &ts.wanted {
                                let hit = has(fit, x);
                                let value = match (hit.as_ref().and_then(|h| h.item_value), x.value) {
                                    (Some(a), Some(b)) => format!("  {} / {}", fmt(a), fmt(b)),
                                    (None, Some(b)) if hit.is_none() => format!("  {}", fmt(b)),
                                    _ => String::new(),
                                };
                                let color = if x.minor { t.faint() } else if hit.is_some() { t.good() } else { t.bad() };
                                let tip = if hit.is_some() { "Your item has it (yours / target)" } else { "Missing on your item" };
                                badge(ui, &format!("{} {}{value}", if hit.is_some() { "✔" } else { "✘" }, x.label), color).on_hover_text(tip);
                            }
                        });
                    });
                    let share = h as f32 / n.max(1) as f32;
                    let color = if share >= 0.67 { t.good() } else if share >= 0.34 { t.accent_bright() } else { t.muted() };
                    ui.label(RichText::new(if n == 0 { "–".into() } else { format!("{h}/{n}") }).font(bold(14.0)).color(color));
                });
            }
            text(ui, "The values are the guide's rolls for orientation: an item counts as soon as it has the stat. Grey stats do not count.", 12.0, t.faint());
        });
    }

    // ---------- Upgrades ----------

    pub(crate) fn upgrades(&mut self, ui: &mut Ui, s: &State) {
        let t = &s.theme;
        let mut form = s.stored.settings.upgrades.clone();
        let running = s.run.running;
        let Some(ov) = s.overview.clone() else {
            card(ui, t, |ui| text(ui, "Load your build first.", 13.0, t.muted()));
            return;
        };
        // Uniques are often what the build is made of: not chosen at first.
        let chosen: Vec<String> = form.slots.clone().unwrap_or_else(|| UPGRADE_SLOTS.iter().filter(|x| !ov.worn(x).is_some_and(|i| i.is_unique())).map(|x| x.to_string()).collect());
        card(ui, t, |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 36.0;
                ui.vertical(|ui| {
                    caps(ui, "Budget per item", t.faint());
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        ui.add_sized(vec2(80.0, 26.0), egui::DragValue::new(&mut form.budget).range(0.01..=100_000.0).speed(0.1).max_decimals(2));
                        if let Some(i) = choice(ui, t, &["Divine", "Exalted"], usize::from(form.currency == "exalted")) {
                            form.currency = ["divine", "exalted"][i].into();
                        }
                    });
                });
                ui.vertical(|ui| {
                    caps(ui, "What counts", t.faint());
                    ui.spacing_mut().slider_width = 220.0;
                    ui.add(egui::Slider::new(&mut form.dps_weight, 0.0..=1.0).step_by(0.1).show_value(false));
                    ui.horizontal(|ui| {
                        ui.set_width(220.0);
                        let d = (form.dps_weight * 100.0).round();
                        ui.label(RichText::new(format!("Defence {:.0}%", 100.0 - d)).size(12.0).color(t.muted()));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(RichText::new(format!("{d:.0}% Damage")).size(12.0).color(t.muted())));
                    });
                });
                ui.vertical(|ui| {
                    caps(ui, "Listings", t.faint());
                    if switch(ui, t, form.instant_only, "Instant buyout only").clicked() {
                        form.instant_only = !form.instant_only;
                    }
                    let tip = "Each searched stat at least as high as on the item you wear";
                    if switch(ui, t, form.worn_minimum, "At least what you wear").on_hover_text(tip).clicked() {
                        form.worn_minimum = !form.worn_minimum;
                    }
                });
            });
            if let Some(main) = ov.skills.iter().find(|k| k.main).or(ov.skills.first()) {
                let why = if ov.main_skill_auto { "picked automatically, highest DPS: the main skill selected in Path of Building does no damage or is only the default attack" } else { "your main skill in Path of Building" };
                rich(ui, t, &format!("Damage counts for **{}** ({why}).", main.name));
            }
            ui.horizontal(|ui| {
                caps(ui, "Slots", t.faint());
                ui.add_space(8.0);
                if link(ui, "All", 12.0, t.muted()).clicked() {
                    form.slots = Some(UPGRADE_SLOTS.iter().map(|x| x.to_string()).collect());
                }
                if link(ui, "None", 12.0, t.muted()).clicked() {
                    form.slots = Some(Vec::new());
                }
            });
            grid(ui, "slots", UPGRADE_SLOTS.len(), 170.0, |ui, i, h| {
                let slot = UPGRADE_SLOTS[i];
                let on = chosen.iter().any(|c| c == slot);
                let (line, fill) = if on { (t.accent_deep(), fade(t.accent(), 0.10)) } else { (t.line(), t.background()) };
                let item = ov.worn(slot);
                let r = grid_box(ui, t, h, line, fill, |ui| {
                    ui.horizontal(|ui| {
                        self.thumb(ui, item, 34.0);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            short(ui, slot, bold(12.5), if on { t.text() } else { t.muted() });
                            short(ui, item.map_or("empty", |i| i.short_name()), FontId::proportional(11.5), item.map_or(t.faint(), |i| t.rarity(i.rarity)));
                        });
                    });
                });
                if r.interact(Sense::click()).on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    form.slots = Some(UPGRADE_SLOTS.iter().filter(|x| (**x == slot) != chosen.iter().any(|c| c == *x)).map(|x| x.to_string()).collect());
                }
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if running {
                    if btn(ui, t, "Cancel", Kind::Normal, 13.5).clicked() {
                        self.core.cancel_search();
                    }
                } else if ui.add_enabled_ui(!chosen.is_empty(), |ui| btn(ui, t, "Find upgrades", Kind::Primary, 13.5)).inner.clicked() {
                    self.core.start_search(chosen.clone());
                }
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 5.0;
                    let n = chosen.len();
                    text(ui, run_text(&s.run, n), 12.5, t.muted());
                    if let Some(share) = run_share(&s.run) {
                        meter(ui, t, share);
                    }
                });
            });
        });
        if form != s.stored.settings.upgrades {
            // While a value is dragged it is only shown; it is saved when the mouse is released.
            if ui.input(|i| i.pointer.any_down()) {
                self.core.change(|s| s.stored.settings.upgrades = form);
            } else {
                self.core.change_stored(|s| s.settings.upgrades = form);
            }
        } else if ui.input(|i| i.pointer.any_released()) {
            self.core.change_stored(|_| ());
        }
        self.results(ui, s, &ov);
        text(ui, "Path of Building picks the modifiers worth most to your build, the trade site is searched without a login, and every listing is calculated in your build – only when you click. Click a listing to open it on the trade site.", 12.0, t.faint());
    }

    /// Small picture of an item.
    fn thumb(&mut self, ui: &mut Ui, item: Option<&ItemInfo>, size: f32) {
        let (r, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
        if let Some(tex) = item.and_then(|i| self.picture(ui.ctx(), &pictures::item_key(i))) {
            let k = (size / tex.resolution_vec2().x).min(size / tex.resolution_vec2().y);
            ui.painter().image(tex.id(), Rect::from_center_size(r.center(), tex.resolution_vec2() * k), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        } else {
            let color = item.map_or(ui.visuals().weak_text_color(), |_| ui.visuals().widgets.inactive.bg_stroke.color);
            ui.painter().rect_stroke(r.shrink(4.0), 4, Stroke::new(1.0, fade(color, 0.6)), StrokeKind::Inside);
        }
    }

    fn results(&mut self, ui: &mut Ui, s: &State, ov: &Overview) {
        let t = &s.theme;
        let run = &s.run;
        if !run.running && !run.results.is_empty() {
            let found: Vec<_> = run.results.iter().flat_map(|r| r.candidates.iter().filter(|c| c.upgrade).map(move |c| (r, c))).collect();
            let best = found.iter().max_by(|a, b| a.1.gain.total_cmp(&b.1.gain));
            let line = match best {
                Some((r, c)) => {
                    let slots = run.results.iter().filter(|r| r.candidates.iter().any(|c| c.upgrade)).count();
                    let price = c.price.as_ref().map(|p| format!(" for {}", price_text(p))).unwrap_or_default();
                    format!("**{} upgrade{}** in {slots} of {} slots · best: {} {}{price}", found.len(), if found.len() == 1 { "" } else { "s" }, run.results.len(), r.slot, signed_pct(c.gain))
                }
                None => "**No upgrades** within this budget. Try a higher budget or other slots.".into(),
            };
            card(ui, t, |ui| rich(ui, t, &line));
        }
        let gain = |r: &UpgradeSlotResult| r.candidates.iter().find(|c| c.upgrade).map_or(f64::NEG_INFINITY, |c| c.gain);
        let mut sorted: Vec<_> = run.results.iter().collect();
        sorted.sort_by(|a, b| gain(b).total_cmp(&gain(a)));
        for r in sorted {
            ui.push_id(&r.slot, |ui| card(ui, t, |ui| self.slot_result(ui, s, ov, r)));
        }
    }

    fn slot_result(&mut self, ui: &mut Ui, s: &State, ov: &Overview, r: &UpgradeSlotResult) {
        let t = &s.theme;
        let (ups, others): (Vec<_>, Vec<_>) = r.candidates.iter().partition(|c| c.upgrade);
        ui.horizontal(|ui| {
            self.thumb(ui, ov.worn(&r.slot), 38.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.label(RichText::new(&r.slot).font(bold(14.5)).color(t.text()));
                let mut info = Vec::from_iter(r.current.clone());
                if r.error.is_some() {
                    info.push("search failed".into());
                } else {
                    info.push(format!("{} listing{}", fmt(r.total as f64), if r.total == 1 { "" } else { "s" }));
                    let levels = if r.price_levels > 1 { format!(" from {} price levels", r.price_levels) } else { String::new() };
                    info.push(format!("{} calculated{levels}", r.evaluated));
                    if r.over_budget > 0 {
                        info.push(format!("{} over budget left out", r.over_budget));
                    }
                }
                ui.label(RichText::new(info.join(" · ")).size(12.0).color(t.faint()));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if let Some(u) = &r.trade_url {
                    if btn(ui, t, "Our search ↗", Kind::Ghost, 12.0).on_hover_text("The search these listings come from").clicked() {
                        win::open(u);
                    }
                }
                if let Some(u) = &r.weighted_url {
                    let tip = "Path of Building's weighted search: only items that score higher than yours, within the budget, best first. Sign in on the trade site there.";
                    if btn(ui, t, "Weighted search ↗", Kind::Normal, 12.0).on_hover_text(tip).clicked() {
                        win::open(u);
                    }
                }
                if r.error.is_none() {
                    match ups.first() {
                        Some(b) => {
                            badge(ui, &format!("Best {}", signed_pct(b.gain)), t.good());
                        }
                        None => {
                            badge(ui, "No upgrade in budget", t.faint());
                        }
                    }
                }
            });
        });
        if !r.searched.is_empty() {
            text(ui, format!("Searched for: {}", r.searched.join(" · ")), 12.0, t.faint());
        }
        if let Some(e) = &r.error {
            text(ui, e, 12.5, t.bad());
            return;
        }
        if r.candidates.is_empty() {
            let why = if r.total > 0 { "None of the listings within the budget could be calculated." } else { "Nothing within the budget has enough of the modifiers your build needs." };
            text(ui, why, 12.5, t.muted());
            return;
        }
        ui.spacing_mut().item_spacing.y = 5.0;
        let (r0, _) = ui.allocate_exact_size(vec2(ui.available_width(), 14.0), Sense::hover());
        for (name, x) in [("Price", 270.0), ("DPS", 192.0), ("Eff. HP", 116.0), ("Overall", 34.0)] {
            ui.painter().text(pos2(r0.right() - x, r0.center().y), Align2::RIGHT_CENTER, name.to_uppercase(), bold(10.0), t.faint());
        }
        for c in &ups {
            self.candidate(ui, t, c);
        }
        if !ups.is_empty() && !others.is_empty() {
            caps(ui, "Closest others", t.faint());
        }
        for c in others.iter().take(if ups.is_empty() { usize::MAX } else { 2 }) {
            self.candidate(ui, t, c);
        }
    }

    fn candidate(&mut self, ui: &mut Ui, t: &Theme, c: &UpgradeCandidate) {
        let (r, res) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::click());
        let hot = res.hovered() && c.trade_url.is_some();
        let (fill, line) = if c.upgrade { (fade(t.good(), 0.08), fade(t.good(), 0.4)) } else { (t.background(), t.line()) };
        ui.painter().rect(r, t.small_radius(), if hot { t.hover() } else { fill }, Stroke::new(1.0, if hot { t.accent_deep() } else { line }), StrokeKind::Inside);
        let tone = |v: f64| if v >= 0.5 { t.good() } else if v <= -0.5 { t.bad() } else { t.faint() };
        let right = |x: f32, s: String, font: FontId, color: Color32| ui.painter().text(pos2(r.right() - x, r.center().y), Align2::RIGHT_CENTER, s, font, color);
        right(270.0, c.price.as_ref().map_or("–".into(), price_text), bold(13.0), t.text());
        right(192.0, signed_pct(c.dps_pct), FontId::proportional(12.5), tone(c.dps_pct));
        right(116.0, signed_pct(c.ehp_pct), FontId::proportional(12.5), tone(c.ehp_pct));
        right(34.0, signed_pct(c.gain), bold(13.5), tone(c.gain));
        if c.trade_url.is_some() {
            right(12.0, "↗".into(), FontId::proportional(13.0), if hot { t.accent_bright() } else { t.faint() });
        }
        let left = Rect::from_min_max(r.min + vec2(8.0, 5.0), pos2(r.right() - 340.0, r.bottom() - 5.0));
        let mut area = ui.new_child(egui::UiBuilder::new().max_rect(left).layout(Layout::left_to_right(Align::Center)));
        self.thumb(&mut area, Some(&c.item), 34.0);
        area.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            short(ui, c.item.short_name(), bold(13.0), t.rarity(c.item.rarity));
            let (info, color) = if !c.blocking.is_empty() {
                (format!("✘ {}", c.blocking.join(" · ")), t.bad())
            } else if !c.warnings.is_empty() {
                (format!("⚠ {}", c.warnings.join(" · ")), t.accent())
            } else {
                let base = c.item.title.as_ref().map(|_| c.item.base.clone());
                (base.into_iter().chain(c.listed_at.as_ref().map(|l| format!("listed {}", age_text(l, now_ms())))).collect::<Vec<_>>().join(" · "), t.faint())
            };
            short(ui, info, FontId::proportional(11.5), color);
        });
        let res = if c.trade_url.is_some() { res.on_hover_cursor(CursorIcon::PointingHand) } else { res };
        if let (true, Some(u)) = (res.clicked(), &c.trade_url) {
            win::open(u);
        }
        res.on_hover_ui_at_pointer(|ui| item_tip(ui, t, &c.item));
    }
}

fn price_text(p: &Price) -> String {
    let short = match p.currency.as_str() {
        "divine" => "div",
        "exalted" => "ex",
        c => c,
    };
    format!("{} {short}", fmt(p.amount))
}

fn run_text(run: &UpgradeRun, slots: usize) -> String {
    let budget = match (run.budget_exalted, run.exalted_per_divine) {
        (Some(b), Some(d)) => format!(" · budget {} ex (1 div = {} ex)", fmt(b), fmt(d)),
        _ => String::new(),
    };
    if run.running {
        let Some(p) = &run.progress else { return format!("Starting…{budget}") };
        let step = match p.step {
            UpgradeStep::Weights => "Path of Building weighs the modifiers".into(),
            UpgradeStep::Search => "searching the trade site".into(),
            UpgradeStep::Fetch => "loading listings".into(),
            UpgradeStep::Evaluate => "calculating in your build".into(),
            UpgradeStep::Wait => format!("waiting for the trade site{}", p.wait_s.map(|w| format!(", {w} s")).unwrap_or_default()),
        };
        return format!("{} ({} of {}) – {step}…{budget}", p.slot, p.index + 1, p.count);
    }
    if slots == 0 {
        return "Pick at least one slot.".into();
    }
    let before = run.league.as_ref().map(|l| format!("Searched {} slot{} in {l}{budget}\n", run.results.len(), if run.results.len() == 1 { "" } else { "s" })).unwrap_or_default();
    let limit = if slots > 6 { " – a second full run right after may hit the trade site's limit" } else { "" };
    format!("{before}{slots} slot{} · up to {} trade searches{limit}", if slots == 1 { "" } else { "s" }, slots * 2)
}

fn run_share(run: &UpgradeRun) -> Option<f32> {
    let p = match &run.progress {
        Some(p) if run.running => p,
        _ => return run.running.then_some(0.03),
    };
    let step = match p.step {
        UpgradeStep::Weights => 0.1,
        UpgradeStep::Search | UpgradeStep::Wait => 0.3,
        UpgradeStep::Fetch => 0.6,
        UpgradeStep::Evaluate => 0.9,
    };
    Some((p.index as f32 + step) / p.count.max(1) as f32)
}

// ---------- Numbers of the character ----------

fn stats(ui: &mut Ui, t: &Theme, ov: &Overview) {
    let s = &ov.stats;
    let n = |k: &str| s.get(k);
    let one = |v: String, c: Color32| parts(t, &[(v, c)]);
    let plain = |v: String| one(v, t.text());
    ui.spacing_mut().item_spacing.y = 4.0;

    caps(ui, "Damage", t.faint());
    if ov.skills.is_empty() {
        text(ui, "No damaging skills found.", 12.5, t.faint());
    }
    for k in ov.skills.iter().take(5) {
        skill(ui, t, k);
    }

    ui.separator();
    caps(ui, "Character", t.faint());
    stat(ui, t, "Attributes", parts(t, &ATTRIBUTES.map(|(k, c)| (fmt(n(k)), c)))).on_hover_text("Strength / Dexterity / Intelligence");
    // PoB gives both as multipliers: 1.45 = 145 % movement speed, 2.15 = 115 % increased rarity.
    stat(ui, t, "Movement speed", plain(format!("{}%", fmt((n("EffectiveMovementSpeedMod") * 100.0).round()))));
    stat(ui, t, "Item rarity", plain(format!("{}%", fmt(((n("EffectiveLootRarityMod") - 1.0) * 100.0).round()))));
    stat(ui, t, "Maximum charges", parts(t, &[(fmt(n("EnduranceChargesMax")), LIFE), (fmt(n("FrenzyChargesMax")), DEX), (fmt(n("PowerChargesMax")), MANA)])).on_hover_text("Endurance / Frenzy / Power");
    let unmet: Vec<_> = ATTRIBUTES.iter().filter(|(k, _)| n(&format!("Req{k}")) > n(k)).map(|(k, _)| format!("{k} {} of {}", fmt(n(k)), fmt(n(&format!("Req{k}"))))).collect();
    if !unmet.is_empty() {
        warning(ui, t, format!("Requirement not met: {}", unmet.join(", ")));
    }

    ui.separator();
    caps(ui, "Defence", t.faint());
    stat(ui, t, "Life", one(fmt(n("Life")), LIFE));
    stat(ui, t, "Energy shield", one(fmt(n("EnergyShield")), SHIELD));
    stat(ui, t, "Mana", one(fmt(n("Mana")), MANA));
    let free = n("SpiritUnreserved");
    let mut spirit = one(fmt(n("Spirit")), SPIRIT);
    spirit.append(&format!("  {} free", fmt(free)), 0.0, TextFormat::simple(FontId::proportional(12.0), if free < 0.0 { t.bad() } else { t.faint() }));
    stat(ui, t, "Spirit", spirit);
    let rating = |k: &str| if n(k) != 0.0 { fmt(n(k)) } else { "–".into() };
    stat(ui, t, "Armour", plain(rating("Armour")));
    stat(ui, t, "Evasion rating", plain(rating("Evasion")));
    stat(ui, t, "Evade chance", plain(format!("{}%", fmt(n("EvadeChance")))));
    if n("DeflectionRating") > 0.0 {
        stat(ui, t, "Deflection rating", plain(fmt(n("DeflectionRating"))));
        stat(ui, t, "Deflect chance", plain(format!("{}%", fmt(n("DeflectChance")))));
    }
    for (k, name) in [("EffectiveBlockChance", "Block chance"), ("PhysicalDamageReduction", "Phys. damage reduction")] {
        if n(k) > 0.0 {
            stat(ui, t, name, plain(format!("{}%", fmt(n(k)))));
        }
    }
    let details: Vec<_> = ELEMENTS
        .iter()
        .map(|(e, _)| {
            let (v, missing, over) = (n(&format!("{e}Resist")), n(&format!("Missing{e}Resist")), n(&format!("{e}ResistOverCap")));
            if missing > 0.0 {
                format!("{e}: {}% below the cap of {}%", fmt(missing), fmt(v + missing))
            } else {
                format!("{e}: capped{}", if over > 0.0 { format!(", +{}% over", fmt(over)) } else { String::new() })
            }
        })
        .collect();
    stat(ui, t, "Resistances", parts(t, &ELEMENTS.map(|(e, c)| (format!("{}%", fmt(n(&format!("{e}Resist")))), c)))).on_hover_text(details.join("\n"));
    let under: Vec<_> = ELEMENTS.iter().map(|(e, _)| (e, n(&format!("Missing{e}Resist")))).filter(|x| x.1 > 0.0).map(|(e, m)| format!("{e} {}%", fmt(m))).collect();
    if !under.is_empty() {
        warning(ui, t, format!("Below the cap: {}", under.join(", ")));
    }
    if free < 0.0 {
        warning(ui, t, format!("Reservations exceed your Spirit by {}.", fmt(-free)));
    }
    stat(ui, t, "Effective HP", plain(compact(n("TotalEHP"))));
    let hits = [("Physical", PHYS)].into_iter().chain(ELEMENTS).map(|(e, c)| (tiny(n(&format!("{e}MaximumHitTaken"))), c)).collect::<Vec<_>>();
    stat(ui, t, "Max hit", parts(t, &hits)).on_hover_text("Physical / Fire / Cold / Lightning / Chaos");

    ui.separator();
    caps(ui, "Recovery", t.faint());
    let per_second = |k: &str| format!("{}/s", fmt(n(k)));
    stat(ui, t, "Life regen", plain(per_second("LifeRegenRecovery")));
    stat(ui, t, "Mana regen", plain(per_second("ManaRegenRecovery")));
    for (k, name) in [("LifeLeechGainRate", "Life leech"), ("ManaLeechGainRate", "Mana leech")] {
        if n(k) > 0.0 {
            stat(ui, t, name, plain(per_second(k)));
        }
    }
    if n("EnergyShield") > 0.0 {
        stat(ui, t, "Energy shield recharge", plain(per_second("EnergyShieldRecharge")));
        stat(ui, t, "Recharge delay", plain(format!("{}s", fmt(n("EnergyShieldRechargeDelay")))));
    }
}

/// A skill with its basic and its advanced damage, separately.
fn skill(ui: &mut Ui, t: &Theme, k: &SkillDps) {
    let s = &k.stats;
    let r = ui
        .scope(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            short(ui, &k.name, bold(13.5), if k.main { t.accent_bright() } else { t.gem() });
            let value = |v: f64| {
                let mut j = LayoutJob::default();
                j.append(&compact(v), 0.0, TextFormat::simple(bold(if k.main { 15.0 } else { 13.5 }), t.text()));
                j
            };
            match &k.damage {
                Some(d) => {
                    let mut basic = value(d.basic);
                    basic.append(" +", 0.0, TextFormat::simple(bold(13.5), t.muted()));
                    stat(ui, t, "Basic", basic);
                    stat(ui, t, "Advanced", value(d.advanced - d.basic));
                }
                None => {
                    stat(ui, t, "DPS", value(k.dps));
                }
            }
            let speed = s.opt("Speed").filter(|v| *v > 0.0).map(|v| format!("{}/s", fmt(v)));
            let crit = s.opt("CritChance").map(|c| format!("{}% / {}% crit", fmt(c), fmt(s.get("CritMultiplier") * 100.0)));
            let hit = s.opt("HitChance").map(|h| format!("{}% hit", fmt(h)));
            let info: Vec<_> = speed.into_iter().chain(crit).chain(hit).collect();
            if !info.is_empty() {
                short(ui, info.join(" · "), FontId::proportional(11.5), t.faint());
            }
            ui.add_space(5.0);
        })
        .response;
    r.on_hover_ui(|ui| {
        ui.set_max_width(300.0);
        ui.label(RichText::new(if k.main { "Main skill of the build" } else { "Damage if this were the main skill" }).font(bold(12.5)).color(t.text()));
        let Some(d) = &k.damage else { return };
        text(ui, "Basic: the hits of one projectile. No ailments, no charges, no Rage.", 12.0, t.muted());
        text(ui, "Advanced: what ailments, maximum charges and Rage add. Basic and advanced together:", 12.0, t.muted());
        for p in &d.parts {
            stat(ui, t, &p.name, parts(t, &[(compact(p.dps), t.text())]));
        }
        if let (Some(n), Some(all)) = (d.projectiles, d.all_projectiles) {
            ui.separator();
            stat(ui, t, &format!("If all {} projectiles hit", fmt(n)), parts(t, &[(compact(all), t.text())]));
        }
        text(ui, format!("As set in the build: {}", compact(k.dps)), 12.0, t.faint());
    });
}
