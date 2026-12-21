//! What the overlay shows for a checked item, in the look of the game's item cards: a side box with the effect of
//! each modifier, in the same rows as on the game's card, and changed resistances, defences and attributes; and a wide
//! box above or below the card with verdict, damage, life, mana and warnings. Behind the side box: the worn item,
//! with its modifiers in the rows of the same modifiers on the card.
use crate::{
    core::{Check, Choice, Content},
    lines::{card_lines, lines_of, property_lines, same_kind},
    place::{around, Rect as Area},
    theme::{fade, game, Theme},
    widgets::{btn, icon_btn, Kind},
};
use base::{
    types::{Change, Fit, ItemInfo, ModEffect, Rarity, SlotVerdict, VerdictKind},
    util::{compact, fmt},
};
use eframe::egui::{self, pos2, text::LayoutJob, vec2, Align, Align2, Color32, Context, CornerRadius, Galley, Layout, Pos2, Rect, ScrollArea, Sense, Stroke, StrokeKind, TextFormat, TextureHandle, Ui, UiBuilder, Vec2};
use logic::{
    effects::{add_changes, net_effects, Net, LOST},
    verdict::added_damage,
};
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
    /// Compare with the item in this slot.
    Pick(String),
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
    /// The same for each of `property_lines`.
    pub properties: Vec<Option<f32>>,
    /// Middle of each bar between two parts.
    pub bars: Vec<f32>,
    /// Distance of two rows.
    pub row: f32,
    /// Lower edge of the title bar.
    pub head: f32,
    /// The game does not show it any more: it is painted here again.
    pub gone: bool,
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
        self.line_at(ui, rect.center(), rect.width());
    }

    fn line_at(&self, ui: &Ui, at: Pos2, width: f32) {
        let rect = Rect::from_center_size(at, vec2(width, 9.0));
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
    if c.key == LOST {
        return "▼ lost".into();
    }
    let n = match c.delta.abs() {
        d if d >= 10_000.0 => compact(d),
        // Attacks per second.
        d if d < 1.0 => format!("{d:.2}").trim_end_matches('0').to_string(),
        d => fmt(d),
    };
    format!("{} {}{n}{} {}", if c.good { "▲" } else { "▼" }, sign(c.delta), c.unit, c.label)
}

/// Room for the side box and the worn item, and the narrowest worn item.
const BOTH: f32 = 430.0;
const WORN: f32 = 230.0;

// ---------- The boxes ----------

/// `wide_height`: height of the wide box, from the last time; a box above the card must know it before it is drawn.
pub fn show(ui: &mut Ui, content: &Content, t: &Theme, art: Option<&Art>, spot: &Spot, wide_height: &mut f32) -> Shown {
    let screen = ui.max_rect();
    let check = if let Content::Check(c) = content { Some(c.as_ref()) } else { None };
    let s = Style::new(t, art, content.item().map_or(Rarity::Normal, |i| i.1));
    let mut res = Shown { parts: Vec::new(), actions: Vec::new(), on_control: false };

    // Only when both items are known: the same modifier on both is no change.
    let (mut net, ready) = match check.map(|c| &c.effects) {
        Some(e) => match (&e.gained, &e.lost) {
            (Some(gained), Some(lost)) => (net_effects(gained, lost, e.by_weapon), true),
            _ => (Net::default(), !e.pending),
        },
        None => (Net::default(), true),
    };

    let place = match spot {
        Spot::Card(card) => {
            let area = |r: Rect| Area { x: r.left(), y: r.top(), w: r.width(), h: r.height() };
            let room = around(area(card.rect), area(screen), GAP);
            if let (true, Some(item)) = (card.gone, shown_item(content)) {
                res.parts.push(checked_item(ui, card, item, &s));
            }
            if let Some(c) = check {
                let side = Side::new(card, c, net.clone(), ready);
                let worn = c.worn.as_ref().filter(|_| room.width >= BOTH).map(|w| (w, Worn::new(card, c, w, &side)));
                let own = if worn.is_some() { WORN + GAP } else { 0.0 };
                let shown = side_box(ui, card, &side, worn.as_ref().map(|w| &w.1), room.left, room.width - own, &s);
                res.parts.extend(shown.as_ref().map(|b| b.rect));
                if let Some((item, worn)) = worn {
                    let look = Style::new(t, art, item.rarity);
                    let used = shown.as_ref().map_or(0.0, |b| b.rect.width() + GAP);
                    let slot = c.verdicts.first().map_or(String::new(), |v| slot_name(&v.slot));
                    res.parts.push(worn_box(ui, card, item, &worn, &slot, shown.as_ref(), room.left, (used, room.width - used), ready, &look));
                }
            }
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
    if let Some(v) = check.and_then(|c| c.verdicts.first()) {
        net.rows.splice(0..0, v.properties.iter().map(|c| property(c.key.clone(), c)));
    }
    let list = matches!(spot, Spot::Free(_)).then_some(&net);
    res.parts.push(wide_box(ui, place, content, list, &s, wide_height, &mut res.actions));
    res.on_control = ui.ctx().input(|i| i.pointer.hover_pos()).is_some() && ui.ctx().output(|o| o.cursor_icon == egui::CursorIcon::PointingHand);
    res
}

/// Middle of the row for this line. A row that was not found: the row of the same modifier with other numbers, or
/// counted from the next one that was found. None: the place belongs to another modifier.
fn row_place(card: &Card, lines: &[String], line: usize) -> Option<f32> {
    let found = || card.rows.iter().enumerate().filter_map(|(i, y)| Some((i, (*y)?)));
    if let Some((_, y)) = found().find(|r| r.0 == line).or_else(|| found().find(|r| same_kind(&lines[r.0], &lines[line]))) {
        return Some(y);
    }
    let (near, y) = found().min_by_key(|(i, _)| i.abs_diff(line))?;
    let y = y + (line as f32 - near as f32) * card.row;
    (y > card.head && y < card.rect.bottom() && found().all(|r| (r.1 - y).abs() > card.row * 0.6)).then_some(y)
}

/// A value on the item itself as a row.
fn property(text: String, change: &Change) -> ModEffect {
    ModEffect { text, changes: vec![change.clone()], ..Default::default() }
}

/// The rows for the side box.
struct Side {
    /// Middle of the row and what changes.
    rows: Vec<(f32, ModEffect)>,
    /// Upper and lower edge of all modifiers on the card, also of those that change nothing.
    modifiers: Option<(f32, f32)>,
    /// Without a row on the card: the lost modifiers.
    others: Vec<ModEffect>,
    /// The first of `others` that belongs to the worn item.
    lost: usize,
    /// The slot has no item yet.
    empty: bool,
    ready: bool,
}

impl Side {
    fn new(card: &Card, c: &Check, net: Net, ready: bool) -> Self {
        let lines = card_lines(&c.text);
        let found = lines_of(net.rows.iter().map(|m| m.text.as_str()), &lines);
        let mut side = Side { rows: Vec::new(), modifiers: None, others: Vec::new(), lost: 0, empty: c.verdicts.first().is_some_and(|v| v.replaces.is_none()), ready };
        for (m, line) in net.rows.into_iter().zip(found) {
            match line.and_then(|i| row_place(card, &lines, i)) {
                Some(y) => {
                    let (top, bottom) = side.modifiers.unwrap_or((f32::MAX, 0.0));
                    side.modifiers = Some((top.min(y - card.row / 2.0), bottom.max(y + card.row / 2.0)));
                    // The game adds two modifiers of the same kind together.
                    match side.rows.iter_mut().find(|r| (r.0 - y).abs() < card.row * 0.5) {
                        Some((_, first)) => add_changes(&mut first.changes, m.changes),
                        None => side.rows.push((y, m)),
                    }
                }
                None => side.others.push(m),
            }
        }
        side.rows.retain(|r| !r.1.changes.is_empty());
        side.others.retain(|m| !m.changes.is_empty());
        side.lost = side.others.len();
        let names = property_names(&property_lines(&c.text));
        for change in c.verdicts.first().iter().flat_map(|v| &v.properties) {
            match property_place(card, &names, &change.key) {
                Some(y) => match side.rows.iter_mut().find(|r| r.0 == y) {
                    Some((_, m)) => m.changes.push(change.clone()),
                    None => side.rows.push((y, property(String::new(), change))),
                },
                None => side.others.push(property(change.key.clone(), change)),
            }
        }
        side.others.extend(net.lost);
        side.others.retain(|m| !m.changes.is_empty());
        side
    }
}

/// "Armour: 241" → "Armour".
fn property_names(lines: &[String]) -> Vec<String> {
    lines.iter().map(|l| l.split(':').next().unwrap_or(l).trim().into()).collect()
}

const ELEMENTS: [&str; 4] = ["Elemental Damage", "Fire Damage", "Cold Damage", "Lightning Damage"];

/// Middle of the row of this property on the card. With more than one element the game has one row for all.
fn property_place(card: &Card, names: &[String], name: &str) -> Option<f32> {
    let row = |i: Option<usize>| card.properties.get(i?).copied().flatten();
    let all = |n: &String| ELEMENTS.contains(&n.as_str()) && (n == ELEMENTS[0] || name == ELEMENTS[0]);
    row(names.iter().position(|n| n.eq_ignore_ascii_case(name))).or_else(|| row(names.iter().position(all)).filter(|_| ELEMENTS.contains(&name)))
}

/// Where a line of the worn item goes.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Place {
    /// Next to the same modifier of the card.
    Row(f32),
    /// Next to this one of `Side::others`: what goes missing.
    Lost(usize),
    /// Below all others.
    Rest,
}

/// The lines of the worn item in the order of the card.
struct Worn {
    /// Text, whether it is a property, and place.
    lines: Vec<(String, bool, Place)>,
}

impl Worn {
    fn new(card: &Card, c: &Check, item: &ItemInfo, side: &Side) -> Self {
        let on_card = card_lines(&c.text);
        let names = property_names(&property_lines(&c.text));
        let own = property_names(&item.property_rows);
        let mods = || item.mods.iter().map(|m| m.text.as_str());
        let places = own.iter().map(|n| property_place(card, &names, n)).chain(lines_of(mods(), &on_card).into_iter().map(|i| row_place(card, &on_card, i?)));
        let mut lines: Vec<(String, bool, Place)> = Vec::new();
        let texts = item.property_rows.iter().map(|t| (t.clone(), true)).chain(mods().map(|t| (t.to_string(), false)));
        for ((text, property), place) in texts.zip(places) {
            // Two modifiers of one kind have one row on the card.
            let free = |y: f32| !lines.iter().any(|l| matches!(l.2, Place::Row(o) if (o - y).abs() < card.row * 0.5));
            let place = place.filter(|y| free(*y)).map_or(Place::Rest, Place::Row);
            lines.push((text, property, place));
        }
        // What the worn item alone has.
        let open: Vec<usize> = (0..lines.len()).filter(|&i| lines[i].2 == Place::Rest).collect();
        let lost: Vec<(usize, &str)> = side.others.iter().enumerate().skip(side.lost).map(|(i, m)| (i, m.text.as_str())).collect();
        let texts: Vec<String> = lost.iter().map(|l| l.1.to_string()).collect();
        let wanted: Vec<String> = open.iter().map(|&i| if i < own.len() { own[i].clone() } else { lines[i].0.clone() }).collect();
        for (&line, other) in open.iter().zip(lines_of(wanted.iter().map(String::as_str), &texts)) {
            if let Some(o) = other {
                lines[line].2 = Place::Lost(lost[o].0);
            }
        }
        Worn { lines }
    }

    fn names(&self, other: usize) -> bool {
        self.lines.iter().any(|l| l.2 == Place::Lost(other))
    }
}

/// The amounts next to each other, or below each other with this side in line.
fn amounts(ui: &Ui, m: &ModEffect, size: f32, below: Option<Align>, s: &Style) -> Arc<Galley> {
    let mut job = LayoutJob { halign: below.unwrap_or(Align::Min), ..Default::default() };
    for (i, c) in m.changes.iter().enumerate() {
        let color = fade(s.tone(c.good), if m.dim { 0.55 } else { 1.0 });
        if below.is_some() && i > 0 {
            job.append("\n", 0.0, TextFormat::simple(game(size), color));
        }
        job.append(&amount(c), if i > 0 && below.is_none() { size } else { 0.0 }, TextFormat::simple(game(size), color));
    }
    if let Some(hint) = m.hint.as_ref().filter(|_| !m.changes.is_empty()) {
        job.append(&format!("{}({hint})", if below.is_some() { "\n" } else { " " }), 0.0, TextFormat::simple(game(size * 0.9), s.muted));
    }
    ui.painter().layout_job(job)
}

/// As high as the game's card: each property and modifier at the height of its row on the card; below a bar, what is
/// not on the card, such as the lost modifiers. A lost modifier that the worn item shows next to it has no name here.
/// None: nothing changes.
fn side_box(ui: &Ui, card: &Card, side: &Side, worn: Option<&Worn>, left: bool, room: f32, s: &Style) -> Option<SideBox> {
    if side.ready && side.rows.is_empty() && side.others.is_empty() {
        return None;
    }
    let p = ui.painter();
    let pad = 14.0;
    let (first, last) = side.modifiers.unwrap_or((card.rect.bottom(), card.rect.bottom()));

    // Smaller text until everything has room.
    let edge = if left { Align::Max } else { Align::Min };
    let far = if left { Align::Min } else { Align::Max };
    let beside = |i: usize| worn.is_some_and(|w| w.names(i));
    let mut k = 1.0;
    let (rows, others, wide, end) = loop {
        let size = TEXT * k;
        let rows: Vec<_> = side.rows.iter().map(|r| amounts(ui, &r.1, 17.0f32.min(card.row * 0.78) * k, None, s)).collect();
        let others: Vec<_> = side
            .others
            .iter()
            .enumerate()
            .map(|(i, m)| {
                let (name, edge) = if beside(i) { (String::new(), far) } else { (m.text.clone(), edge) };
                (p.layout(name, game(size), fade(s.muted, if m.dim { 0.6 } else { 1.0 }), 190.0 * k), amounts(ui, m, size, Some(edge), s))
            })
            .collect();
        let wide = rows
            .iter()
            .map(|g| g.size().x)
            .chain(others.iter().map(|(a, b)| if a.size().x > 0.0 { a.size().x + 18.0 } else { 0.0 } + b.size().x))
            .chain([160.0])
            .fold(0.0, f32::max);
        let mut end = last;
        if !others.is_empty() {
            end += 12.0 + others.iter().map(|(a, b)| a.size().y.max(b.size().y) + 4.0).sum::<f32>();
        }
        if k < 0.6 || (wide + pad * 2.0 <= room && end + 8.0 <= ui.max_rect().bottom()) {
            break (rows, others, wide, end);
        }
        k -= 0.06;
    };

    let width = (wide + pad * 2.0).ceil();
    let x = if left { card.rect.left() - GAP - width } else { card.rect.right() + GAP };
    let whole = Rect::from_min_max(pos2(x, card.rect.top()), pos2(x + width, card.rect.bottom().max(end + 8.0)));
    let head = Rect::from_min_max(whole.min, pos2(whole.right(), card.head));
    s.back(ui, Rect::from_min_max(head.left_bottom(), whole.max));
    let double = head.height() > (SINGLE_HEIGHT + DOUBLE_HEIGHT) / 2.0;
    s.head(ui, head, double);
    title(ui, head.center(), if side.empty { "If you equip" } else { "If you switch" }, if double { 19.0 } else { 16.0 }, s.name, width - if double { 100.0 } else { 62.0 });

    let inner = whole.shrink2(vec2(pad, 0.0));
    // The bars of the game, at the same height as on its card.
    for y in &card.bars {
        s.line_at(ui, pos2(whole.center().x, *y), width);
    }
    for ((y, _), g) in side.rows.iter().zip(rows) {
        // At the edge next to the card.
        let x = if left { inner.right() - g.size().x } else { inner.left() };
        p.galley(pos2(x, y - g.size().y / 2.0), g, Color32::WHITE);
    }
    if !side.ready {
        let y = if side.modifiers.is_some() { first } else { card.rect.bottom() - card.row * 1.5 };
        title(ui, pos2(whole.center().x, y + card.row / 2.0), "Calculating…", TEXT, s.muted, width);
    }

    let mut y = last;
    let mut places = Vec::new();
    if !others.is_empty() {
        s.line_at(ui, pos2(whole.center().x, y + 5.0), width);
        y += 12.0;
        for (i, (name, value)) in others.into_iter().enumerate() {
            let (a, b) = if beside(i) {
                (inner.left(), if left { inner.left() } else { inner.right() })
            } else if left { (inner.left(), inner.right()) } else { (inner.right() - name.size().x, inner.left()) };
            let height = name.size().y.max(value.size().y);
            p.galley(pos2(b, y + (height - value.size().y) / 2.0), value, s.muted);
            p.galley(pos2(a, y), name, s.muted);
            places.push(y + height / 2.0);
            y += height + 4.0;
        }
    }
    Some(SideBox { rect: whole, others: places, end: y, size: TEXT * k })
}

struct SideBox {
    rect: Rect,
    /// Middle of the row for each of `Side::others`.
    others: Vec<f32>,
    /// Below the last row.
    end: f32,
    /// Size of the text of `others`.
    size: f32,
}

/// A line of a repainted item: middle, text, size and colour.
struct Row {
    y: f32,
    text: String,
    size: f32,
    color: Color32,
}

/// An item as the game shows it: title bar, bars and rows.
fn item_box(ui: &Ui, rect: Rect, head: f32, item: &ItemInfo, bars: &[f32], rows: &[Row], s: &Style) {
    let head = Rect::from_min_max(rect.min, pos2(rect.right(), head));
    s.back(ui, Rect::from_min_max(head.left_bottom(), rect.max));
    let double = head.height() > (SINGLE_HEIGHT + DOUBLE_HEIGHT) / 2.0;
    s.head(ui, head, double);
    let room = head.width() - if double { 100.0 } else { 62.0 };
    match &item.title {
        Some(name) if double => {
            title(ui, head.center() - vec2(0.0, 9.5), name, 17.0, s.name, room);
            title(ui, head.center() + vec2(0.0, 10.0), &item.base, 17.0, s.name, room);
        }
        _ => title(ui, head.center(), item.title.as_ref().unwrap_or(&item.name), 17.0, s.name, room),
    }
    for y in bars {
        s.line_at(ui, pos2(rect.center().x, *y), rect.width());
    }
    let room = rect.width() - 16.0;
    for r in rows {
        let g = ui.painter().layout_no_wrap(r.text.clone(), game(r.size), r.color);
        // A little smaller if there is no room, and then cut with "…".
        let mut job = LayoutJob::simple_singleline(r.text.clone(), game((r.size * room / g.size().x).clamp(r.size * 0.75, r.size)), r.color);
        job.wrap = egui::text::TextWrapping::truncate_at_width(room);
        let g = ui.painter().layout_job(job);
        ui.painter().galley(pos2(rect.center().x, r.y) - g.size() / 2.0, g, r.color);
    }
}

fn row_size(card: &Card) -> f32 {
    17.0f32.min(card.row * 0.78)
}

/// The item that the card belongs to.
fn shown_item(content: &Content) -> Option<(&ItemInfo, &str)> {
    match content {
        Content::Error(..) => None,
        Content::Check(c) => Some((&c.item, &c.text)),
        Content::Choose(c) => Some((&c.item, &c.text)),
    }
}

/// The checked item in the place of the game's card.
fn checked_item(ui: &Ui, card: &Card, (item, text): (&ItemInfo, &str), s: &Style) -> Rect {
    let lines = card_lines(text);
    let size = row_size(card);
    let properties = property_lines(text).into_iter().zip(&card.properties).filter_map(|(text, y)| Some(Row { y: (*y)?, text, size, color: s.text }));
    let mut rows: Vec<Row> = properties.collect();
    for (i, line) in lines.iter().enumerate() {
        let Some(y) = row_place(card, &lines, i) else { continue };
        // The game adds two modifiers of one kind together.
        if !rows.iter().any(|r| (r.y - y).abs() < card.row * 0.5) {
            rows.push(Row { y, text: pictures::without_ranges(line), size, color: lighter(s.t.rarity(Rarity::Magic), 0.2) });
        }
    }
    item_box(ui, card.rect, card.head, item, &card.bars, &rows, s);
    card.rect
}

/// The worn item behind the side box. `used`: width of the side box; `room`: what is left up to the edge of the screen.
#[allow(clippy::too_many_arguments)]
fn worn_box(ui: &Ui, card: &Card, item: &ItemInfo, worn: &Worn, slot: &str, side: Option<&SideBox>, left: bool, (used, room): (f32, f32), ready: bool, s: &Style) -> Rect {
    let size = row_size(card);
    let small = side.map_or(TEXT, |b| b.size);
    let last = worn.lines.iter().filter_map(|l| if let Place::Row(y) = l.2 { Some(y + card.row / 2.0) } else { None });
    let mut end = last.chain(side.map(|b| b.end)).chain([card.head + card.row * 1.6]).fold(0.0, f32::max);
    let mut rows = Vec::new();
    for (text, property, place) in &worn.lines {
        let color = if *property { s.text } else { lighter(s.t.rarity(Rarity::Magic), 0.2) };
        let (y, size) = match place {
            Place::Row(y) => (*y, size),
            Place::Lost(i) => match side.and_then(|b| b.others.get(*i)) {
                Some(y) => (*y, small),
                None => continue,
            },
            // What goes missing is not known yet.
            Place::Rest if !ready => continue,
            Place::Rest => {
                end += small * 1.35;
                (end - small * 0.6, small)
            }
        };
        rows.push(Row { y, text: text.clone(), size, color });
    }
    let caption = card.head + card.row * 0.8;
    if rows.iter().all(|r| (r.y - caption).abs() > card.row * 0.8) && card.bars.iter().all(|y| (y - caption).abs() > card.row * 0.6) {
        rows.push(Row { y: caption, text: format!("Worn: {slot}"), size: TEXT, color: s.muted });
    }
    let wide = |r: &Row| ui.painter().layout_no_wrap(r.text.clone(), game(r.size), r.color).size().x;
    let width = rows.iter().map(wide).fold(0.0, f32::max) + 28.0;
    let width = width.max(WORN).min(card.rect.width().max(MIN_WIDTH) * 1.2).min(room).floor();
    let x = if left { card.rect.left() - GAP - used - width } else { card.rect.right() + GAP + used };
    let bottom = side.map_or(card.rect.bottom(), |b| b.rect.bottom()).max(end + 8.0).min(ui.max_rect().bottom());
    let rect = Rect::from_min_max(pos2(x, card.rect.top()), pos2(x + width, bottom));
    // The bar above the lost modifiers, as in the side box.
    let lost = side.filter(|b| !b.others.is_empty() && worn.lines.iter().any(|l| matches!(l.2, Place::Lost(_)))).map(|b| b.others[0] - b.size * 0.6 - 7.0);
    let bars: Vec<f32> = card.bars.iter().copied().chain(lost).collect();
    item_box(ui, rect, card.head, item, &bars, &rows, s);
    rect
}

/// The question which of the filled slots the user means.
fn choose(ui: &mut Ui, c: &Choice, s: &Style, actions: &mut Vec<Action>) {
    centered(ui, &[("Compare it with which item?".into(), s.text)], TEXT);
    ui.add_space(2.0);
    let filled = c.slots.iter().map(|j| (&j.slot, Some(&j.item)));
    for (slot_id, worn) in filled.chain(c.empty.iter().map(|slot| (slot, None))) {
        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 27.0), Sense::click());
        let r = r.on_hover_cursor(egui::CursorIcon::PointingHand);
        let (fill, line) = if r.hovered() { (s.t.hover(), s.t.accent_bright()) } else { (s.t.raised(), s.t.border()) };
        ui.painter().rect(rect, s.t.small_radius(), fill, Stroke::new(1.0, line), StrokeKind::Inside);
        let slot = slot_name(slot_id);
        let slot = ui.painter().layout_no_wrap(format!("{}{}", slot[..1].to_uppercase(), &slot[1..]), game(TEXT - 1.0), s.muted);
        let from = rect.left() + 10.0 + slot.size().x + 10.0;
        ui.painter().galley(pos2(rect.left() + 10.0, rect.center().y - slot.size().y / 2.0), slot, s.muted);
        let (name, color) = match worn {
            None => ("empty", s.muted),
            Some(i) if i.rarity == Rarity::Normal => (i.short_name(), s.text),
            Some(i) => (i.short_name(), s.t.rarity(i.rarity)),
        };
        title(ui, pos2((from + rect.right() - 10.0) / 2.0, rect.center().y), name, TEXT, color, rect.right() - 10.0 - from);
        if r.clicked() {
            actions.push(Action::Pick(slot_id.clone()));
        }
    }
}

fn wide_box(ui: &mut Ui, at: Rect, content: &Content, list: Option<&Net>, s: &Style, height: &mut f32, actions: &mut Vec<Action>) -> Rect {
    let double = matches!(content, Content::Check(_));
    let head = Rect::from_min_size(at.min, vec2(at.width(), if double { DOUBLE_HEIGHT } else { SINGLE_HEIGHT }));
    s.back(ui, Rect::from_min_max(head.left_bottom(), pos2(at.right(), (at.top() + *height).clamp(head.bottom(), at.bottom()))));
    s.head(ui, head, double);
    let room = at.width() - 110.0;
    match content {
        Content::Error(..) => title(ui, head.center(), "Item check", 19.0, s.name, room),
        Content::Choose(_) => title(ui, head.center(), "Item check", 16.0, s.name, room),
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
            Content::Error(text, _) => centered(ui, &[(text.clone(), s.text)], TEXT),
            Content::Check(c) => check(ui, c, list, s, actions),
            Content::Choose(c) => choose(ui, c, s, actions),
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

fn check(ui: &mut Ui, c: &Check, list: Option<&Net>, s: &Style, actions: &mut Vec<Action>) {
    for (i, v) in c.verdicts.iter().enumerate() {
        let first = i == 0;
        if !first {
            ui.add_space(4.0);
            let head = space(ui, SINGLE_HEIGHT);
            s.head(ui, head, false);
            title(ui, head.center(), &format!("{} – {}", verdict_text(v.kind), instead(v)), 16.0, s.verdict(v.kind), head.width() - 80.0);
            ui.add_space(2.0);
        }
        let lines = numbers(v, s);
        let skill = c.main_skill.as_ref().filter(|_| lines.iter().any(|l| l.name.contains("amage")));
        let mut both = vec![(skill.map_or("Your character".into(), |s| format!("With {s}")), lines)];
        if first {
            both.push(("DPS per skill".into(), skills(c, s)));
        }
        lists(ui, both, s);
        if first {
            if let Some(skill) = c.main_skill.as_ref().filter(|_| c.effects.by_weapon && v.dps_pct <= -99.9) {
                centered(ui, &[(format!("⚠ {skill} does no damage with this weapon"), s.warn)], TEXT);
            }
            others(ui, &v.changes, s);
        }
        for w in &v.warnings {
            centered(ui, &[(format!("⚠ {w}"), s.warn)], TEXT);
        }
        if let Some(f) = c.fits.get(i).and_then(Option::as_ref) {
            fit(ui, f, first, s);
        }
        if first {
            if let Some(net) = list {
                everything(ui, net, c.effects.pending, s);
            }
            s.line(ui);
        }
        buttons(ui, c, v, first, s, actions);
    }
}

pub fn verdict_text(k: VerdictKind) -> &'static str {
    logic::verdict::verdict_text(k)
}

/// One line of a list: name, amount in one or more colours, and a "+" behind it if the next line is added to it.
struct Line {
    name: String,
    color: Color32,
    value: Vec<(String, Color32)>,
    plus: bool,
}

/// These values of the character are in the list with the damage, the others in the table below.
fn in_first_list(c: &Change) -> bool {
    ["Life", "EnergyShield", "Mana", "SpiritUnreserved", "PhysicalMaximumHitTaken"].contains(&c.key.as_str())
}

/// Damage and effective HP, then life, mana and so on; only what changes.
fn numbers(v: &SlotVerdict, s: &Style) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut line = |name: &str, delta: f64, p: f64, plus: bool| {
        if delta.abs() >= 0.5 {
            let tone = if p.abs() < 0.05 { s.muted } else { s.tone(p > 0.0) };
            lines.push(Line { name: name.into(), color: s.muted, value: vec![(format!("{}{}", sign(delta), compact(delta.abs().round())), s.text), (format!("  {}", pct(p)), tone)], plus });
        }
    };
    match (&v.basic, &v.advanced) {
        (Some(b), Some(a)) => {
            let added = added_damage(b, a);
            line("Basic damage", b.after - b.before, b.pct, true);
            line("Advanced damage", added.after - added.before, added.pct, false);
        }
        _ => line("Damage", v.dps_delta, v.dps_pct, false),
    }
    line("Effective HP", v.ehp_delta, v.ehp_pct, false);
    let values = v.changes.iter().filter(|c| in_first_list(c));
    lines.extend(values.map(|c| Line { name: c.label.clone(), color: s.muted, value: vec![(format!("{}{}{}", sign(c.delta), fmt(c.delta.abs()), c.unit), s.tone(c.good))], plus: false }));
    lines
}

/// Up to two lists with their headings, next to each other.
fn lists(ui: &mut Ui, lists: Vec<(String, Vec<Line>)>, s: &Style) {
    let lists: Vec<_> = lists.into_iter().filter(|l| !l.1.is_empty()).collect();
    if lists.is_empty() {
        return;
    }
    let p = ui.painter().clone();
    let full = ui.available_width();
    let gap = 30.0;
    // Smaller text until both have room.
    let mut k = 1.0;
    let (drawn, widths) = loop {
        let drawn: Vec<Vec<_>> = lists
            .iter()
            .map(|(_, lines)| {
                let value = |l: &Line| {
                    let mut job = LayoutJob::default();
                    l.value.iter().for_each(|(t, c)| job.append(t, 0.0, TextFormat::simple(game(TEXT * k), *c)));
                    p.layout_job(job)
                };
                lines.iter().map(|l| (p.layout_no_wrap(l.name.clone(), game(TEXT * k), l.color), value(l))).collect()
            })
            .collect();
        let widths: Vec<f32> = drawn.iter().map(|l| l.iter().map(|(a, b)| a.size().x + 14.0 + b.size().x).fold(0.0, f32::max)).collect();
        if k < 0.6 || widths.iter().sum::<f32>() + gap * (lists.len() - 1) as f32 <= full {
            break (drawn, widths);
        }
        k -= 0.05;
    };
    let free = (full - widths.iter().sum::<f32>() - gap * (lists.len() - 1) as f32).max(0.0) / lists.len() as f32;
    let row = ROW * k.max(0.85);
    let most = lists.iter().map(|l| l.1.len()).max().unwrap_or(0);
    let rect = space(ui, 17.0 + row * most as f32);
    // One list alone stays in the middle.
    let extra = if lists.len() == 1 { free.min(60.0) } else { free };
    let mut x = rect.left() + if lists.len() == 1 { (free - extra) / 2.0 } else { 0.0 };
    for (((heading, lines), drawn), width) in lists.iter().zip(drawn).zip(widths) {
        let right = x + width + extra;
        p.text(pos2(x, rect.top() + 8.0), Align2::LEFT_CENTER, heading, game(TEXT - 2.5), fade(s.muted, 0.7));
        for (i, (l, (name, value))) in lines.iter().zip(drawn).enumerate() {
            let y = rect.top() + 17.0 + row * (i as f32 + 0.5);
            p.galley(pos2(x, y - name.size().y / 2.0), name, s.muted);
            p.galley(pos2(right - value.size().x, y - value.size().y / 2.0), value, s.muted);
            if l.plus {
                p.text(pos2(right + 5.0, y), Align2::LEFT_CENTER, "+", game(TEXT + 2.0), s.text);
            }
        }
        x = right + gap;
    }
}

/// Name and amount, in columns.
fn table(ui: &mut Ui, list: &[(String, Color32, String, Color32)], s: &Style) {
    if list.is_empty() {
        return;
    }
    s.line(ui);
    let gap = 30.0;
    let full = ui.available_width();
    let most = if list.len() == 4 { 2 } else { 3 };
    let columns = ((full / 190.0) as usize).clamp(1, most).min(list.len());
    let gaps = gap * (columns - 1) as f32;
    let width = ((full - gaps) / columns as f32).min(250.0);
    let start = (full - width * columns as f32 - gaps) / 2.0;
    for row in list.chunks(columns) {
        let rect = space(ui, ROW);
        for (i, (name, color, value, tone)) in row.iter().enumerate() {
            let x = rect.left() + start + (width + gap) * i as f32;
            let p = ui.painter();
            p.text(pos2(x, rect.center().y), Align2::LEFT_CENTER, name, game(TEXT), *color);
            p.text(pos2(x + width, rect.center().y), Align2::RIGHT_CENTER, value, game(TEXT), *tone);
        }
    }
}

/// Resistances, defences and attributes.
fn others(ui: &mut Ui, changes: &[Change], s: &Style) {
    let mut changes: Vec<&Change> = changes.iter().filter(|c| !in_first_list(c)).collect();
    changes.sort_by_key(|c| !c.good);
    let list: Vec<_> = changes.iter().map(|c| (c.label.clone(), s.muted, format!("{}{}{}", sign(c.delta), fmt(c.delta.abs()), c.unit), s.tone(c.good))).collect();
    table(ui, &list, s);
}

/// Without the game's card there is no side box: its content.
fn everything(ui: &mut Ui, net: &Net, pending: bool, s: &Style) {
    for (mods, color) in [(&net.rows, lighter(s.t.magic(), 0.3)), (&net.lost, s.muted)] {
        let mods: Vec<_> = mods.iter().filter(|m| !m.changes.is_empty()).collect();
        if !mods.is_empty() {
            s.line(ui);
        }
        for m in mods {
            modifier(ui, m, color, s);
        }
    }
    if pending {
        centered(ui, &[("Calculating…".into(), s.muted)], TEXT - 1.0);
    }
}

/// The damage of each skill, best change first.
fn skills(c: &Check, s: &Style) -> Vec<Line> {
    let mut skills: Vec<_> = c.effects.skills.iter().flatten().map(|k| (&k.name, k.after - k.before, k.before)).filter(|k| k.1.abs() >= (k.2 * 0.0005).max(1.0)).collect();
    skills.sort_by(|a, b| b.1.total_cmp(&a.1));
    let line = |(name, d, _): &(&String, f64, f64)| Line { name: name.to_string(), color: lighter(s.t.gem(), 0.3), value: vec![(format!("{}{}", sign(*d), compact(d.abs().round())), s.tone(*d > 0.0))], plus: false };
    skills.iter().map(line).collect()
}

/// The modifier on the left, its effects below each other on the right.
fn modifier(ui: &mut Ui, m: &ModEffect, color: Color32, s: &Style) {
    let share = if m.dim { 0.55 } else { 1.0 };
    let mut galleys: Vec<_> = m.changes.iter().map(|c| ui.painter().layout_no_wrap(amount(c), game(TEXT - 0.5), fade(s.tone(c.good), share))).collect();
    galleys.extend(m.hint.iter().map(|h| ui.painter().layout_no_wrap(format!("({h})"), game(TEXT - 1.5), s.muted)));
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

fn link(ui: &mut Ui, text: &str, size: f32, color: Color32) -> egui::Response {
    let g = ui.painter().layout_no_wrap(text.into(), game(size), color);
    let (rect, r) = ui.allocate_exact_size(g.size(), Sense::click());
    let color = if r.hovered() { lighter(color, 0.4) } else { color };
    ui.painter().galley_with_override_text_color(rect.min, g, color);
    ui.painter().hline(rect.x_range(), rect.bottom(), Stroke::new(1.0, fade(color, 0.7)));
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Sizes of the bottom row: the scale of the links and of the button (1 = full size), and whether the links
/// have their own row. All widths are at full size.
fn row_scale(links: f32, button: f32, gap: f32, room: f32) -> (f32, f32, bool) {
    const SMALLEST: f32 = 0.8;
    let one = room / (links + gap + button);
    if one >= SMALLEST {
        return (one.min(1.0), one.min(1.0), false);
    }
    ((room / links).min(1.0), (room / button).min(1.0), true)
}

fn buttons(ui: &mut Ui, c: &Check, v: &SlotVerdict, first: bool, s: &Style, actions: &mut Vec<Action>) {
    const LINK: f32 = TEXT - 0.5;
    const BUTTON: f32 = 12.5;
    const GAP: f32 = 18.0;
    if let (true, Some(n)) = (first, &c.search_note) {
        centered(ui, &[(n.clone(), s.muted)], TEXT - 1.0);
    }
    let mut links = Vec::new();
    if first {
        if c.search_note.is_none() && logic::upgrades::UPGRADE_SLOTS.contains(&v.slot.as_str()) {
            links.push((format!("Find better {} ↗", slot_name(&v.slot)), s.name, Action::Search(v.slot.clone())));
        }
        links.push(("Open character".into(), s.muted, Action::OpenApp));
    }
    let equipped = c.equipped.as_deref() == Some(&v.slot);
    let label = match (equipped, c.equipping) {
        (true, _) => "✔ Equipped in your build",
        (_, true) => "Equipping…",
        _ => "Equip in my build",
    };
    let wide = |text: &str, font| ui.painter().layout_no_wrap(text.into(), font, s.muted).size().x;
    let button = if equipped { wide(label, game(TEXT)) } else { wide(label, crate::theme::bold(BUTTON)) + BUTTON * 0.95 * 2.0 };
    let all = links.iter().map(|l| wide(&l.0, game(LINK))).sum::<f32>() + GAP * links.len().saturating_sub(1) as f32;
    // Two units less: rounded sizes must not touch.
    let (k, b, two_rows) = row_scale(all, button, if links.is_empty() { 0.0 } else { GAP }, ui.available_width() - 2.0);
    let mut show_links = |ui: &mut Ui| {
        ui.spacing_mut().item_spacing.x = GAP * k;
        for (text, color, action) in links.drain(..) {
            if link(ui, &text, LINK * k, color).clicked() {
                actions.push(action);
            }
        }
    };
    if two_rows {
        ui.allocate_ui_with_layout(vec2(ui.available_width(), 21.0), Layout::left_to_right(Align::Center), &mut show_links);
    }
    let mut equip = false;
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 27.0), Layout::right_to_left(Align::Center), |ui| {
        if equipped {
            ui.label(egui::RichText::new(label).font(game(TEXT * b)).color(s.up));
        } else {
            equip = ui.add_enabled_ui(!c.equipping, |ui| btn(ui, s.t, label, if first { Kind::Primary } else { Kind::Normal }, BUTTON * b)).inner.clicked();
        }
        if !two_rows {
            ui.with_layout(Layout::left_to_right(Align::Center), show_links);
        }
    });
    if equip {
        actions.push(Action::Equip(v.slot.clone()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bottom_row_becomes_smaller_but_never_larger() {
        assert_eq!(row_scale(200.0, 100.0, 20.0, 500.0), (1.0, 1.0, false));
        assert_eq!(row_scale(200.0, 100.0, 20.0, 288.0), (0.9, 0.9, false));
        // Too small to read in one row: the links get their own row.
        assert_eq!(row_scale(200.0, 100.0, 20.0, 240.0), (1.0, 1.0, true));
        assert_eq!(row_scale(300.0, 100.0, 20.0, 270.0), (0.9, 1.0, true));
    }

    fn card(rows: &[Option<f32>]) -> Card {
        Card { rect: Rect::from_min_max(pos2(100.0, 0.0), pos2(500.0, 400.0)), rows: rows.to_vec(), properties: Vec::new(), bars: Vec::new(), row: 20.0, head: 50.0, gone: false }
    }

    #[test]
    fn the_worn_item_takes_the_rows_of_the_card() {
        let c = card(&[Some(100.0), Some(120.0)]);
        let c = Card { properties: vec![Some(70.0)], ..c };
        let text = "Item Class: X\nRarity: Rare\nA\nB\n--------\nArmour: 9\n--------\nItem Level: 1\n--------\n+5 to Armour\n+47(40-50) to maximum Life";
        let line = |t: &str| base::types::ModLine { text: t.into(), ..Default::default() };
        let worn = ItemInfo {
            property_rows: vec!["Armour: 20".into(), "Evasion Rating: 7".into()],
            mods: ["+9 to maximum Life", "+3 to maximum Life", "+30% to Fire Resistance", "Bonded: x"].map(line).to_vec(),
            ..Default::default()
        };
        let other = |t: &str| ModEffect { text: t.into(), ..Default::default() };
        let side = Side { rows: Vec::new(), modifiers: None, others: ["+9 to Strength", "Evasion Rating", "+30% to Fire Resistance"].map(other).to_vec(), lost: 1, empty: false, ready: true };
        let places: Vec<_> = Worn::new(&c, &Check { text: text.into(), ..Default::default() }, &worn, &side).lines.into_iter().map(|l| l.2).collect();
        assert_eq!(places, [Place::Row(70.0), Place::Lost(1), Place::Row(120.0), Place::Rest, Place::Lost(2), Place::Rest]);
    }

    #[test]
    fn a_row_that_was_not_found_never_covers_another_modifier() {
        let lines = ["+5 to Armour", "+47 to Accuracy Rating", "+54 to Accuracy Rating", "+9 to Strength", "+9 to Dexterity"].map(String::from);
        let c = card(&[Some(100.0), None, Some(120.0), None, Some(200.0)]);
        let places: Vec<_> = (0..5).map(|i| row_place(&c, &lines, i)).collect();
        assert_eq!(places, [Some(100.0), Some(120.0), Some(120.0), Some(140.0), Some(200.0)]);
        let c = card(&[Some(100.0), None, Some(120.0), None, Some(140.0)]);
        assert_eq!(row_place(&c, &lines, 3), None);
    }
}
