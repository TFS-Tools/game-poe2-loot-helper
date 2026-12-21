//! What the overlay shows for a checked item, in the look of the game's item cards: a side box with the effect of
//! each modifier, in the same rows as on the game's card, and a wide box above or below the card with all the rest.
use crate::{
    core::{Check, Content},
    lines::{card_lines, lines_of},
    place::{around, Rect as Area},
    theme::{fade, game, Theme},
    widgets::{btn, icon_btn, Kind},
};
use base::{
    types::{Change, DamageChange, Fit, ModEffect, Rarity, SlotVerdict, VerdictKind},
    util::{compact, fmt},
};
use eframe::egui::{self, pos2, text::LayoutJob, vec2, Align, Align2, Color32, Context, CornerRadius, Galley, Layout, Pos2, Rect, ScrollArea, Sense, Stroke, StrokeKind, TextFormat, TextureHandle, Ui, UiBuilder, Vec2};
use pictures::{Head, Look, Picture};
use std::sync::Arc;

/// Width of the wide box when the game's card was not found.
pub const WIDTH: f32 = 520.0;
const MIN_WIDTH: f32 = 300.0;
const GAP: f32 = 3.0;
const TEXT: f32 = 14.5;
const ROW: f32 = 19.0;

pub enum Action {
    Close,
    Equip(String),
    Search(String),
    OpenApp,
}

/// The game's item card, in points from the corner of the game's picture.
#[derive(Clone, Debug)]
pub struct Card {
    pub rect: Rect,
    /// Middle of the row for each line of `card_lines`.
    pub rows: Vec<Option<f32>>,
    /// Distance of two rows.
    pub row: f32,
}

pub enum Spot {
    Card(Card),
    /// Upper left corner for the wide box.
    Free(Pos2),
}

pub struct Shown {
    /// The boxes, for the place of the window and the mouse. The wide box is the last one.
    pub parts: Vec<Rect>,
    pub actions: Vec<Action>,
    pub on_control: bool,
}

// ---------- The game's frames ----------

struct HeadArt {
    parts: [TextureHandle; 3],
    size: [f32; 2],
}

struct FrameArt {
    double: HeadArt,
    single: HeadArt,
    line: TextureHandle,
}

/// The game's frames as textures.
pub struct Art([FrameArt; 4]);

const RARITIES: [Rarity; 4] = [Rarity::Normal, Rarity::Magic, Rarity::Rare, Rarity::Unique];

impl Art {
    pub fn new(ctx: &Context, look: &Look) -> Self {
        let load = |p: &Picture| {
            let image = egui::ColorImage::from_rgba_unmultiplied([p.width as usize, p.height as usize], &p.rgba);
            ctx.load_texture("frame", image, egui::TextureOptions::LINEAR)
        };
        let head = |h: &Head| HeadArt { parts: [load(&h.left), load(&h.middle), load(&h.right)], size: [h.left.width as f32, h.left.height as f32] };
        Art(RARITIES.map(|r| {
            let f = look.frame(r);
            FrameArt { double: head(&f.double), single: head(&f.single), line: load(&f.line) }
        }))
    }

    fn frame(&self, r: Rarity) -> &FrameArt {
        &self.0[RARITIES.iter().position(|x| *x == r).unwrap_or(3)]
    }
}

/// One point is two pixels on a screen 2160 pixels high.
const DOUBLE_HEIGHT: f32 = 59.0;
const SINGLE_HEIGHT: f32 = 36.5;
const WHOLE: Rect = Rect { min: pos2(0.0, 0.0), max: pos2(1.0, 1.0) };

/// Colours for text above the game: brighter than in the main window.
struct Style<'a> {
    t: &'a Theme,
    art: Option<&'a FrameArt>,
    /// Colour of the item's name.
    name: Color32,
    text: Color32,
    muted: Color32,
    up: Color32,
    down: Color32,
    warn: Color32,
}

fn lighter(c: Color32, share: f32) -> Color32 {
    c.lerp_to_gamma(Color32::WHITE, share)
}

impl<'a> Style<'a> {
    fn new(t: &'a Theme, art: Option<&'a Art>, rarity: Rarity) -> Self {
        Style {
            t,
            art: art.map(|a| a.frame(rarity)),
            name: if rarity == Rarity::Normal { lighter(t.text(), 0.3) } else { t.rarity(rarity) },
            text: lighter(t.text(), 0.5),
            muted: lighter(t.muted(), 0.35),
            up: lighter(t.good(), 0.35),
            down: lighter(t.bad(), 0.35),
            warn: lighter(t.bad(), 0.5),
        }
    }

    fn tone(&self, good: bool) -> Color32 {
        if good { self.up } else { self.down }
    }

    fn verdict(&self, k: VerdictKind) -> Color32 {
        match k {
            VerdictKind::Better => self.up,
            VerdictKind::Worse => self.down,
            VerdictKind::Warning => self.warn,
            VerdictKind::Mixed => self.t.accent_bright(),
            VerdictKind::Same => self.muted,
        }
    }

    fn back(&self, ui: &Ui, rect: Rect) {
        ui.painter().rect_filled(rect, CornerRadius::ZERO, fade(Color32::BLACK, self.t.overlay_opacity * 0.94));
    }

    /// The title bar, with the game's pictures for this rarity.
    fn head(&self, ui: &Ui, rect: Rect, double: bool) {
        let p = ui.painter();
        let Some(art) = self.art else {
            p.rect_filled(rect, CornerRadius::ZERO, lighter(Color32::BLACK, 0.07));
            p.rect_stroke(rect, CornerRadius::ZERO, Stroke::new(1.5, self.name), StrokeKind::Inside);
            p.rect_stroke(rect.shrink(3.0), CornerRadius::ZERO, Stroke::new(1.0, fade(self.name, 0.5)), StrokeKind::Inside);
            return;
        };
        let art = if double { &art.double } else { &art.single };
        let w = art.size[0] * rect.height() / art.size[1];
        let part = |t: &TextureHandle, x: f32, w: f32, uv: Rect| p.image(t.id(), Rect::from_min_size(pos2(x, rect.top()), vec2(w, rect.height())), uv, Color32::WHITE);
        let [left, middle, right] = &art.parts;
        let mut x = rect.left() + w;
        while x < rect.right() - w {
            let width = (rect.right() - w - x).min(w);
            part(middle, x, width, Rect::from_min_max(WHOLE.min, pos2(width / w, 1.0)));
            x += w;
        }
        part(left, rect.left(), w, WHOLE);
        part(right, rect.right() - w, w, WHOLE);
    }

    /// The line between two parts, as in the game.
    fn line(&self, ui: &mut Ui) {
        let rect = space(ui, 9.0);
        match self.art {
            Some(art) => {
                ui.painter().image(art.line.id(), Rect::from_center_size(rect.center(), vec2(rect.width().min(245.0), 8.5)), WHOLE, Color32::WHITE);
            }
            None => {
                ui.painter().hline(rect.shrink2(vec2(rect.width() * 0.25, 0.0)).x_range(), rect.center().y, Stroke::new(1.0, fade(self.name, 0.6)));
            }
        }
    }
}

// ---------- Text ----------

/// A strip over the whole width.
fn space(ui: &mut Ui, height: f32) -> Rect {
    ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover()).0
}

/// Coloured text on one or more lines, in the middle.
fn centered(ui: &mut Ui, parts: &[(String, Color32)], size: f32) {
    let mut job = LayoutJob::default();
    for (text, color) in parts {
        job.append(text, 0.0, TextFormat::simple(game(size), *color));
    }
    job.halign = Align::Center;
    job.wrap.max_width = ui.available_width();
    let g = ui.painter().layout_job(job);
    let rect = space(ui, g.size().y);
    ui.painter().galley(pos2(rect.center().x, rect.top()), g, Color32::WHITE);
}

/// One line around this point, smaller if there is no room.
fn title(ui: &Ui, at: Pos2, text: &str, size: f32, color: Color32, room: f32) {
    let layout = |size| ui.painter().layout_no_wrap(text.into(), game(size), color);
    let mut g = layout(size);
    if g.size().x > room {
        g = layout((size * room / g.size().x).max(9.0));
    }
    ui.painter().galley(at - g.size() / 2.0, g, color);
}

pub fn slot_name(slot: &str) -> String {
    match slot {
        "Weapon 1" => "main hand".into(),
        "Weapon 2" => "off hand".into(),
        "Weapon 1 Swap" => "main hand (set II)".into(),
        "Weapon 2 Swap" => "off hand (set II)".into(),
        "Ring 1" => "left ring".into(),
        "Ring 2" => "right ring".into(),
        s => s.to_lowercase(),
    }
}

fn sign(n: f64) -> &'static str {
    if n > 0.0 {
        "+"
    } else if n < 0.0 {
        "−"
    } else {
        ""
    }
}

fn pct(p: f64) -> String {
    let r = (p * 10.0).round() / 10.0;
    format!("{}{}%", sign(r), fmt(r.abs()))
}

fn amount(c: &Change) -> String {
    let n = if c.delta.abs() >= 10_000.0 { compact(c.delta.abs()) } else { fmt(c.delta.abs()) };
    format!("{} {}{n}{} {}", if c.good { "▲" } else { "▼" }, sign(c.delta), c.unit, c.label)
}

// ---------- The two boxes ----------

/// `wide_height`: height of the wide box, from the last time; a box above the card must know it before it is drawn.
pub fn show(ui: &mut Ui, content: &Content, t: &Theme, art: Option<&Art>, spot: &Spot, wide_height: &mut f32) -> Shown {
    let screen = ui.max_rect();
    let check = if let Content::Check(c) = content { Some(c.as_ref()) } else { None };
    let s = Style::new(t, art, check.map_or(Rarity::Normal, |c| c.item.rarity));
    let mut res = Shown { parts: Vec::new(), actions: Vec::new(), on_control: false };

    // Effects in a row of the game's card go beside it, the others into the wide box.
    let gained = check.and_then(|c| c.effects.gained.as_deref()).unwrap_or(&[]);
    let mut beside: Vec<(f32, &ModEffect)> = Vec::new();
    let mut rest: Vec<&ModEffect> = Vec::new();
    let rows = match (spot, check) {
        (Spot::Card(card), Some(c)) => lines_of(gained.iter().map(|m| m.text.as_str()), &card_lines(&c.text)).into_iter().map(|line| row_place(card, line?)).collect(),
        _ => vec![None; gained.len()],
    };
    for (m, y) in gained.iter().zip(rows).filter(|(m, _)| !m.changes.is_empty()) {
        match y {
            Some(y) => beside.push((y, m)),
            None => rest.push(m),
        }
    }

    let place = match spot {
        Spot::Card(card) => {
            let area = |r: Rect| Area { x: r.left(), y: r.top(), w: r.width(), h: r.height() };
            let room = around(area(card.rect), area(screen), GAP);
            res.parts.extend(side_box(ui, card, &beside, room.left, room.width, &s));
            let width = card.rect.width().max(MIN_WIDTH);
            let x = (card.rect.center().x - width / 2.0).min(screen.right() - width).max(screen.left());
            let y = if room.above { card.rect.top() - GAP - wide_height.min(room.height) } else { card.rect.bottom() + GAP };
            Rect::from_min_size(pos2(x, y), vec2(width, room.height))
        }
        Spot::Free(at) => {
            let x = at.x.min(screen.right() - WIDTH).max(screen.left());
            let y = at.y.min(screen.bottom() - *wide_height).max(screen.top());
            Rect::from_min_size(pos2(x, y), vec2(WIDTH, screen.height()))
        }
    };
    res.parts.push(wide_box(ui, place, content, &rest, &s, wide_height, &mut res.actions));
    res.on_control = ui.ctx().input(|i| i.pointer.hover_pos()).is_some() && ui.ctx().output(|o| o.cursor_icon == egui::CursorIcon::PointingHand);
    res
}

/// Middle of the row for this line. A row that was not found: counted from the next one that was.
fn row_place(card: &Card, line: usize) -> Option<f32> {
    let (near, y) = card.rows.iter().enumerate().filter_map(|(i, y)| Some((i, (*y)?))).min_by_key(|(i, _)| i.abs_diff(line))?;
    Some(y + (line as f32 - near as f32) * card.row).filter(|y| *y > card.rect.top() && *y < card.rect.bottom())
}

/// The effects, each at the height of its modifier on the game's card. None: nothing changes.
fn side_box(ui: &Ui, card: &Card, rows: &[(f32, &ModEffect)], left: bool, room: f32, s: &Style) -> Option<Rect> {
    let top = rows.iter().map(|r| r.0).reduce(f32::min)?;
    let bottom = rows.iter().map(|r| r.0).fold(top, f32::max);
    let pad = 14.0;
    let layout = |size: f32| -> Vec<Arc<Galley>> {
        let text = |m: &ModEffect| {
            let mut job = LayoutJob::default();
            for (i, c) in m.changes.iter().enumerate() {
                let color = fade(s.tone(c.good), if m.dim { 0.55 } else { 1.0 });
                job.append(&amount(c), if i > 0 { size } else { 0.0 }, TextFormat::simple(game(size), color));
            }
            ui.painter().layout_job(job)
        };
        rows.iter().map(|r| text(r.1)).collect()
    };
    let widest = |g: &[Arc<Galley>]| g.iter().map(|g| g.size().x).fold(0.0, f32::max);
    let size = 17.0f32.min(card.row * 0.78);
    let mut galleys = layout(size);
    if widest(&galleys) > room - pad * 2.0 {
        galleys = layout((size * (room - pad * 2.0) / widest(&galleys)).max(8.0));
    }
    let width = (widest(&galleys) + pad * 2.0).max(170.0).ceil();
    let x = if left { card.rect.left() - GAP - width } else { card.rect.right() + GAP };
    let body = Rect::from_min_max(pos2(x, top - card.row * 0.5 - 3.0), pos2(x + width, bottom + card.row * 0.5 + 5.0));
    let head = Rect::from_min_max(pos2(x, body.top() - SINGLE_HEIGHT), pos2(x + width, body.top()));
    s.back(ui, body);
    s.head(ui, head, false);
    title(ui, head.center(), "For your build", 16.0, s.name, width - 62.0);
    for ((y, _), g) in rows.iter().zip(galleys) {
        // At the edge next to the card.
        let x = if left { body.right() - pad - g.size().x } else { body.left() + pad };
        ui.painter().galley(pos2(x, y - g.size().y / 2.0), g, Color32::WHITE);
    }
    Some(head.union(body))
}

fn wide_box(ui: &mut Ui, at: Rect, content: &Content, rest: &[&ModEffect], s: &Style, height: &mut f32, actions: &mut Vec<Action>) -> Rect {
    let double = matches!(content, Content::Check(_));
    let head = Rect::from_min_size(at.min, vec2(at.width(), if double { DOUBLE_HEIGHT } else { SINGLE_HEIGHT }));
    s.back(ui, Rect::from_min_max(head.left_bottom(), pos2(at.right(), (at.top() + *height).clamp(head.bottom(), at.bottom()))));
    s.head(ui, head, double);
    let room = at.width() - 110.0;
    match content {
        Content::Error(_) => title(ui, head.center(), "Item check", 19.0, s.name, room),
        Content::Check(c) => {
            if let Some(v) = c.verdicts.first() {
                title(ui, head.center() - vec2(0.0, 11.0), verdict_text(v.kind), 22.0, s.verdict(v.kind), room);
                title(ui, head.center() + vec2(0.0, 12.0), &instead(v), 16.0, s.name, room);
            }
        }
    }
    let close = Rect::from_min_size(head.right_top() + vec2(-24.0, 6.0), Vec2::splat(18.0));
    ui.painter().rect_filled(close, CornerRadius::same(4), fade(Color32::BLACK, 0.75));
    if icon_btn(&mut ui.new_child(UiBuilder::new().max_rect(close)), "✕", Color32::WHITE, "Close").clicked() {
        actions.push(Action::Close);
    }

    let inner = Rect::from_min_max(head.left_bottom() + vec2(16.0, 7.0), at.right_bottom() - vec2(16.0, 9.0));
    let mut ui = ui.new_child(UiBuilder::new().max_rect(inner).layout(Layout::top_down(Align::Min)));
    let out = ScrollArea::vertical().max_height(inner.height()).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(&mut ui, |ui| {
        ui.set_width(inner.width());
        ui.spacing_mut().item_spacing = vec2(8.0, 3.0);
        match content {
            Content::Error(text) => centered(ui, &[(text.clone(), s.text)], TEXT),
            Content::Check(c) => check(ui, c, rest, s, actions),
        }
    });
    *height = (out.content_size.y.min(inner.height()) + inner.top() - at.top() + 9.0).ceil();
    Rect::from_min_size(at.min, vec2(at.width(), height.min(at.height())))
}

fn instead(v: &SlotVerdict) -> String {
    let slot = slot_name(&v.slot);
    let worn = v.replaces.as_deref().unwrap_or("empty");
    format!("{}{}: now {worn}", slot[..1].to_uppercase(), &slot[1..])
}

fn check(ui: &mut Ui, c: &Check, rest: &[&ModEffect], s: &Style, actions: &mut Vec<Action>) {
    for (i, v) in c.verdicts.iter().enumerate() {
        let first = i == 0;
        if !first {
            ui.add_space(4.0);
            let head = space(ui, SINGLE_HEIGHT);
            s.head(ui, head, false);
            title(ui, head.center(), &format!("{} – {}", verdict_text(v.kind), instead(v)), 16.0, s.verdict(v.kind), head.width() - 80.0);
            ui.add_space(2.0);
        }
        numbers(ui, v, c, s);
        for w in &v.warnings {
            centered(ui, &[(format!("⚠ {w}"), s.warn)], TEXT);
        }
        if let Some(f) = c.fits.get(i).and_then(Option::as_ref) {
            fit(ui, f, first, s);
        }
        if first {
            stats(ui, &v.changes, s);
            if c.effects.slot == v.slot {
                effects(ui, c, v, rest, s);
            }
            s.line(ui);
        }
        buttons(ui, c, v, first, s, actions);
    }
}

pub fn verdict_text(k: VerdictKind) -> &'static str {
    logic::verdict::verdict_text(k)
}

/// One line each for basic damage, advanced damage and effective HP; only what changes.
fn numbers(ui: &mut Ui, v: &SlotVerdict, c: &Check, s: &Style) {
    let mut line = |name: &str, delta: f64, p: f64| {
        if delta.abs() >= 0.5 {
            let tone = if p.abs() < 0.05 { s.muted } else { s.tone(p > 0.0) };
            centered(ui, &[(format!("{name}: "), s.muted), (format!("{}{}", sign(delta), compact(delta.abs().round())), s.text), (format!("  {}", pct(p)), tone)], TEXT + 1.0);
        }
    };
    let skill = c.main_skill.as_ref().map(|s| format!(" ({s})")).unwrap_or_default();
    let mut damage = |name: &str, d: &Option<DamageChange>| {
        if let Some(d) = d {
            line(&format!("{name}{skill}"), d.after - d.before, d.pct);
        }
    };
    damage("Basic damage", &v.basic);
    damage("Advanced damage", &v.advanced);
    if v.basic.is_none() && v.advanced.is_none() {
        line(&format!("Damage{skill}"), v.dps_delta, v.dps_pct);
    }
    line("Effective HP", v.ehp_delta, v.ehp_pct);
}

/// Name and change of each value, in columns; first what gets better.
fn stats(ui: &mut Ui, changes: &[Change], s: &Style) {
    if changes.is_empty() {
        return;
    }
    let mut changes: Vec<&Change> = changes.iter().collect();
    changes.sort_by_key(|c| !c.good);
    s.line(ui);
    let gap = 30.0;
    let full = ui.available_width();
    let columns = ((full / 190.0) as usize).clamp(1, 4).min(changes.len());
    let gaps = gap * (columns - 1) as f32;
    let width = ((full - gaps) / columns as f32).min(230.0);
    let start = (full - width * columns as f32 - gaps) / 2.0;
    for row in changes.chunks(columns) {
        let rect = space(ui, ROW);
        for (i, c) in row.iter().enumerate() {
            let x = rect.left() + start + (width + gap) * i as f32;
            let p = ui.painter();
            p.text(pos2(x, rect.center().y), Align2::LEFT_CENTER, &c.label, game(TEXT), s.muted);
            p.text(pos2(x + width, rect.center().y), Align2::RIGHT_CENTER, format!("{}{}{}", sign(c.delta), fmt(c.delta.abs()), c.unit), game(TEXT), s.tone(c.good));
        }
    }
}

/// Modifiers without a row beside the card, what goes missing with the worn item, and the damage of each skill.
fn effects(ui: &mut Ui, c: &Check, v: &SlotVerdict, rest: &[&ModEffect], s: &Style) {
    let e = &c.effects;
    let lost: Vec<&ModEffect> = e.lost.iter().flatten().filter(|m| !m.changes.is_empty()).collect();
    let mut skills: Vec<ModEffect> = e
        .skills
        .iter()
        .flatten()
        .filter(|s| (s.after - s.before).abs() >= (s.before * 0.0005).max(1.0))
        .map(|s| {
            let d = (s.after - s.before).round();
            ModEffect { text: s.name.clone(), changes: vec![Change { key: "dps".into(), label: "DPS".into(), delta: d, unit: "", good: d > 0.0 }], dim: false }
        })
        .collect();
    skills.sort_by(|a, b| b.changes[0].delta.total_cmp(&a.changes[0].delta));
    let lists = [
        ("Each modifier".to_string(), rest.to_vec(), lighter(s.t.magic(), 0.3)),
        (format!("Without {}", v.replaces.as_deref().unwrap_or("your item")), lost, s.muted),
        ("DPS of each skill".to_string(), skills.iter().collect(), lighter(s.t.gem(), 0.3)),
    ];
    let lists: Vec<_> = lists.iter().filter(|l| !l.1.is_empty()).collect();
    // Two lists beside each other if there is room.
    let gap = 26.0;
    for pair in lists.chunks(if ui.available_width() >= 500.0 { 2 } else { 1 }) {
        s.line(ui);
        let width = (ui.available_width() - gap * (pair.len() - 1) as f32) / pair.len() as f32;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (name, mods, color) in pair {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 3.0);
                    ui.set_width(width);
                    let rect = space(ui, ROW);
                    title(ui, rect.center(), name, TEXT, s.name, rect.width());
                    for m in mods {
                        modifier(ui, m, *color, s);
                    }
                });
            }
        });
    }
    if e.pending {
        centered(ui, &[("Calculating each modifier…".into(), s.muted)], TEXT - 1.0);
    }
}

/// The modifier on the left, its effects below each other on the right.
fn modifier(ui: &mut Ui, m: &ModEffect, color: Color32, s: &Style) {
    let share = if m.dim { 0.55 } else { 1.0 };
    let galleys: Vec<_> = m.changes.iter().map(|c| ui.painter().layout_no_wrap(amount(c), game(TEXT - 0.5), fade(s.tone(c.good), share))).collect();
    let right = galleys.iter().map(|g| g.size().x).fold(0.0, f32::max);
    let left = ui.painter().layout(m.text.clone(), game(TEXT - 0.5), fade(color, share), (ui.available_width() - right - 12.0).max(60.0));
    let r = space(ui, left.size().y.max(galleys.iter().map(|g| g.size().y).sum()));
    ui.painter().galley(r.min, left, color);
    let mut y = r.top();
    for g in galleys {
        let size = g.size();
        ui.painter().galley(pos2(r.right() - size.x, y), g, color);
        y += size.y;
    }
}

fn fit(ui: &mut Ui, f: &Fit, full: bool, s: &Style) {
    let (have, total) = logic::targets::fit_count(f);
    let share = have as f32 / total.max(1) as f32;
    let head = match (f.unique, have > 0, total) {
        (true, true, _) => format!("Fits your build: this is the {} from your target", f.target_name),
        (true, false, _) => format!("Your target has {} here", f.target_name),
        (false, _, 0) => "Fits your build: no key stats to compare".into(),
        _ => format!("Fits your build: {have} of {total} target stats"),
    };
    let color = if (f.unique && have > 0) || (total > 0 && share >= 0.67) {
        s.up
    } else if !f.unique && share >= 0.34 {
        s.t.accent_bright()
    } else {
        s.muted
    };
    s.line(ui);
    centered(ui, &[(head, color)], TEXT);
    if f.unique {
        return;
    }
    let mut parts: Vec<(String, Color32)> = Vec::new();
    let mut add = |text: String, color| {
        if !parts.is_empty() {
            parts.push(("   ".into(), color));
        }
        // Lines end only between two entries.
        parts.push((text.replace(' ', "\u{a0}"), color));
    };
    for w in f.have.iter().filter(|_| full) {
        let values = match (w.item_value, w.stat.value) {
            (Some(a), Some(b)) => format!(" ({} · target {})", fmt(a), fmt(b)),
            _ => String::new(),
        };
        add(format!("✔ {}{values}", w.stat.label), fade(s.up, if w.stat.minor { 0.6 } else { 1.0 }));
    }
    for w in f.missing.iter().filter(|w| full || !w.minor) {
        add(format!("✘ {}", w.label), fade(s.down, if w.minor { 0.6 } else { 1.0 }));
    }
    if !parts.is_empty() {
        centered(ui, &parts, TEXT - 1.0);
    }
}

fn link(ui: &mut Ui, text: &str, color: Color32) -> egui::Response {
    let g = ui.painter().layout_no_wrap(text.into(), game(TEXT - 0.5), color);
    let (rect, r) = ui.allocate_exact_size(g.size(), Sense::click());
    let color = if r.hovered() { lighter(color, 0.4) } else { color };
    ui.painter().galley_with_override_text_color(rect.min, g, color);
    ui.painter().hline(rect.x_range(), rect.bottom(), Stroke::new(1.0, fade(color, 0.7)));
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn buttons(ui: &mut Ui, c: &Check, v: &SlotVerdict, first: bool, s: &Style, actions: &mut Vec<Action>) {
    if let (true, Some(n)) = (first, &c.search_note) {
        centered(ui, &[(n.clone(), s.muted)], TEXT - 1.0);
    }
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 27.0), Layout::right_to_left(Align::Center), |ui| {
        if c.equipped.as_deref() == Some(&v.slot) {
            ui.label(egui::RichText::new("✔ Equipped in your build").font(game(TEXT)).color(s.up));
        } else {
            let label = if c.equipping { "Equipping…" } else { "Equip in my build" };
            if ui.add_enabled_ui(!c.equipping, |ui| btn(ui, s.t, label, if first { Kind::Primary } else { Kind::Normal }, 12.5)).inner.clicked() {
                actions.push(Action::Equip(v.slot.clone()));
            }
        }
        if !first {
            return;
        }
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 18.0;
            if c.search_note.is_none() && logic::upgrades::UPGRADE_SLOTS.contains(&v.slot.as_str()) && link(ui, &format!("Find better {} ↗", slot_name(&v.slot)), s.name).clicked() {
                actions.push(Action::Search(v.slot.clone()));
            }
            if link(ui, "Open character", s.muted).clicked() {
                actions.push(Action::OpenApp);
            }
        });
    });
}
