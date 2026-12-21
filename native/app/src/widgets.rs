//! The app's own buttons, cards and icons, all drawn with the colours of the theme.
use crate::theme::{bold, fade, Theme};
use eframe::egui::{
    self, pos2, text::LayoutJob, vec2, Align2, Color32, CursorIcon, FontId, Frame, Margin, Painter, Rect, Response, RichText, Sense, Stroke, StrokeKind, TextFormat, Ui, UiBuilder,
};

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Normal,
    Primary,
    Ghost,
}

fn hand(r: Response) -> Response {
    r.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn btn(ui: &mut Ui, t: &Theme, text: &str, kind: Kind, size: f32) -> Response {
    let on_accent = if t.accent().intensity() > 0.35 { Color32::from_rgb(0x1a, 0x14, 0x0a) } else { Color32::WHITE };
    let color = if kind == Kind::Primary { on_accent } else { t.text() };
    let galley = ui.painter().layout_no_wrap(text.into(), bold(size), color);
    let pad = vec2(size * 0.95, size * 0.42);
    let (rect, r) = ui.allocate_exact_size(galley.size() + pad * 2.0, Sense::click());
    let hot = r.hovered() || r.has_focus();
    let (fill, line) = match (kind, hot) {
        (Kind::Primary, false) => (t.accent(), t.accent()),
        (Kind::Primary, true) => (t.accent_bright(), t.accent_bright()),
        (Kind::Normal, false) => (t.raised(), t.border()),
        (Kind::Normal, true) => (t.hover(), t.accent_deep()),
        (Kind::Ghost, false) => (Color32::TRANSPARENT, Color32::TRANSPARENT),
        (Kind::Ghost, true) => (t.hover(), t.border()),
    };
    let rect = if r.is_pointer_button_down_on() { rect.translate(vec2(0.0, 1.0)) } else { rect };
    ui.painter().rect(rect, t.small_radius(), fill, Stroke::new(1.0, line), StrokeKind::Inside);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, color);
    hand(r)
}

/// A small sign without a frame, e.g. ✕.
pub fn icon_btn(ui: &mut Ui, sign: &str, color: Color32, tip: &str) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::click());
    if r.hovered() {
        ui.painter().rect_filled(rect, 5, fade(Color32::WHITE, 0.10));
    }
    let color = if r.hovered() { Color32::WHITE } else { color };
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, sign, FontId::proportional(12.0), color);
    hand(r).on_hover_text(tip)
}

pub fn link(ui: &mut Ui, text: &str, size: f32, color: Color32) -> Response {
    let galley = ui.painter().layout_no_wrap(text.into(), FontId::proportional(size), color);
    let (rect, r) = ui.allocate_exact_size(galley.size(), Sense::click());
    let color = if r.hovered() { color.lerp_to_gamma(Color32::WHITE, 0.35) } else { color };
    ui.painter().galley_with_override_text_color(rect.min, galley, color);
    ui.painter().hline(rect.x_range(), rect.bottom() - 1.0, Stroke::new(1.0, fade(color, 0.6)));
    hand(r)
}

pub fn text(ui: &mut Ui, s: impl Into<String>, size: f32, color: Color32) -> Response {
    ui.add(egui::Label::new(RichText::new(s).size(size).color(color)).wrap())
}

/// One line, cut with "…" if there is no room.
pub fn short(ui: &mut Ui, s: impl Into<String>, font: FontId, color: Color32) -> Response {
    ui.add(egui::Label::new(RichText::new(s).font(font).color(color)).truncate())
}

/// Small headline in capitals.
pub fn caps(ui: &mut Ui, s: &str, color: Color32) -> Response {
    ui.add(egui::Label::new(RichText::new(s.to_uppercase()).font(bold(10.5)).color(color).extra_letter_spacing(0.8)).truncate())
}

/// Text with **bold** parts.
pub fn rich(ui: &mut Ui, t: &Theme, s: &str) -> Response {
    let mut job = LayoutJob::default();
    for (i, part) in s.split("**").enumerate() {
        let f = if i % 2 == 0 { TextFormat::simple(FontId::proportional(13.0), t.muted()) } else { TextFormat::simple(bold(13.0), t.text()) };
        job.append(part, 0.0, f);
    }
    ui.add(egui::Label::new(job).wrap())
}

pub fn card<R>(ui: &mut Ui, t: &Theme, add: impl FnOnce(&mut Ui) -> R) -> R {
    let r = Frame::new().fill(fade(t.surface(), t.window_opacity)).stroke(Stroke::new(1.0, t.line())).corner_radius(t.radius()).inner_margin(Margin::symmetric(18, 16)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui)
    });
    r.inner
}

/// Headline of a card, with a quiet note on the right.
pub fn head(ui: &mut Ui, t: &Theme, title: &str, note: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).font(bold(15.0)).color(t.text()));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| short(ui, note, FontId::proportional(12.0), t.faint()));
    });
    ui.add_space(4.0);
}

pub fn badge(ui: &mut Ui, s: &str, color: Color32) -> Response {
    let g = ui.painter().layout_no_wrap(s.into(), bold(11.0), color);
    let (rect, r) = ui.allocate_exact_size(g.size() + vec2(16.0, 4.0), Sense::hover());
    ui.painter().rect(rect, 20, fade(color, 0.12), Stroke::new(1.0, fade(color, 0.4)), StrokeKind::Inside);
    ui.painter().galley(rect.center() - g.size() / 2.0, g, color);
    r
}

pub fn switch(ui: &mut Ui, t: &Theme, on: bool, label: &str) -> Response {
    let galley = ui.painter().layout(label.into(), FontId::proportional(13.0), t.text(), (ui.available_width() - 44.0).max(40.0));
    let (rect, r) = ui.allocate_exact_size(vec2(44.0 + galley.size().x, galley.size().y.max(20.0)), Sense::click());
    let how = ui.ctx().animate_bool_with_time(r.id, on, 0.12);
    let track = Rect::from_min_size(pos2(rect.left(), rect.center().y - 9.0), vec2(34.0, 18.0));
    let fill = t.raised().lerp_to_gamma(t.accent_deep(), how);
    let line = if r.hovered() { t.accent() } else { t.border() };
    ui.painter().rect(track, 9, fill, Stroke::new(1.0, line), StrokeKind::Inside);
    ui.painter().circle_filled(pos2(track.left() + 9.0 + 16.0 * how, track.center().y), 6.0, t.muted().lerp_to_gamma(t.accent_bright(), how));
    ui.painter().galley(pos2(rect.left() + 44.0, rect.center().y - galley.size().y / 2.0), galley, t.text());
    hand(r)
}

/// Buttons side by side, one of them chosen. Returns the one that was clicked.
pub fn choice(ui: &mut Ui, t: &Theme, options: &[&str], chosen: usize) -> Option<usize> {
    let galleys: Vec<_> = options.iter().enumerate().map(|(i, o)| ui.painter().layout_no_wrap(o.to_string(), bold(12.0), if i == chosen { t.accent_bright() } else { t.muted() })).collect();
    let widths: Vec<f32> = galleys.iter().map(|g| g.size().x + 24.0).collect();
    let (rect, _) = ui.allocate_exact_size(vec2(widths.iter().sum(), 26.0), Sense::hover());
    let id = ui.next_auto_id();
    ui.skip_ahead_auto_ids(1);
    let mut clicked = None;
    let mut x = rect.left();
    ui.painter().rect_filled(rect, t.small_radius(), t.raised());
    for (i, (g, w)) in galleys.into_iter().zip(widths).enumerate() {
        let part = Rect::from_min_size(pos2(x, rect.top()), vec2(w, rect.height()));
        let r = hand(ui.interact(part, id.with(i), Sense::click()));
        if i == chosen || r.hovered() {
            ui.painter().rect_filled(part.shrink(1.0), t.small_radius(), if i == chosen { fade(t.accent(), 0.18) } else { t.hover() });
        }
        ui.painter().galley(part.center() - g.size() / 2.0, g, t.muted());
        if r.clicked() {
            clicked = Some(i);
        }
        x += w;
    }
    ui.painter().rect_stroke(rect, t.small_radius(), Stroke::new(1.0, t.border()), StrokeKind::Inside);
    clicked
}

/// The keys of a hotkey as key caps.
pub fn keys(ui: &mut Ui, t: &Theme, names: &[String], size: f32) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        for (i, k) in names.iter().enumerate() {
            if i > 0 {
                ui.label(RichText::new("+").size(size).color(t.faint()));
            }
            let g = ui.painter().layout_no_wrap(k.clone(), bold(size), t.text());
            let (r, _) = ui.allocate_exact_size(vec2((g.size().x + size * 1.2).max(size * 2.2), size * 2.0), Sense::hover());
            ui.painter().rect_filled(r.translate(vec2(0.0, 2.0)), t.small_radius(), t.background());
            ui.painter().rect(r, t.small_radius(), t.raised(), Stroke::new(1.0, t.border()), StrokeKind::Inside);
            ui.painter().galley(r.center() - g.size() / 2.0, g, t.text());
        }
    });
}

/// Boxes in as many columns as fit; the boxes of one row get the same height.
pub fn grid(ui: &mut Ui, name: &str, count: usize, min_width: f32, mut add: impl FnMut(&mut Ui, usize, f32)) {
    const GAP: f32 = 8.0;
    let full = ui.available_width();
    let columns = (((full + GAP) / (min_width + GAP)).floor() as usize).max(1);
    let w = (full - GAP * (columns - 1) as f32) / columns as f32;
    let start = ui.cursor().min;
    let mut top = start.y;
    for row in 0..count.div_ceil(columns) {
        let id = ui.scope_id().with((name, row, columns));
        let known: f32 = ui.data(|d| d.get_temp(id)).unwrap_or(0.0);
        let mut tallest: f32 = 0.0;
        for i in row * columns..((row + 1) * columns).min(count) {
            let at = pos2(start.x + (i - row * columns) as f32 * (w + GAP), top);
            let mut cell = ui.new_child(UiBuilder::new().id_salt((name, i)).max_rect(Rect::from_min_size(at, vec2(w, f32::INFINITY))));
            add(&mut cell, i, known);
            // The height without the added space at the bottom.
            tallest = tallest.max(cell.data(|d| d.get_temp::<f32>(cell.scope_id().with("natural"))).unwrap_or(cell.min_rect().height()));
        }
        if (tallest - known).abs() > 0.5 {
            ui.data_mut(|d| d.insert_temp(id, tallest));
            ui.ctx().request_repaint();
        }
        top += tallest + GAP;
    }
    ui.allocate_rect(Rect::from_min_max(start, pos2(start.x + full, (top - GAP).max(start.y))), Sense::hover());
}

/// A box inside `grid`.
pub fn grid_box(ui: &mut Ui, t: &Theme, height: f32, line: Color32, fill: Color32, add: impl FnOnce(&mut Ui)) -> Response {
    let id = ui.scope_id().with("natural");
    let r = Frame::new().fill(fill).stroke(Stroke::new(1.0, line)).corner_radius(t.small_radius()).inner_margin(Margin::symmetric(11, 9)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 3.0;
        add(ui);
        let natural = ui.min_rect().height() + 20.0;
        ui.data_mut(|d| d.insert_temp(id, natural));
        ui.expand_to_include_rect(Rect::from_min_size(ui.min_rect().min, vec2(0.0, height - 20.0)));
    });
    r.response
}

/// Two columns with different content; returns after the taller one.
pub fn split(ui: &mut Ui, right: f32, gap: f32, add: impl FnOnce(&mut Ui, &mut Ui)) {
    let all = ui.available_rect_before_wrap();
    let left = all.width() - right - gap;
    let mut a = ui.new_child(UiBuilder::new().id_salt("left").max_rect(Rect::from_min_size(all.min, vec2(left, f32::INFINITY))));
    let mut b = ui.new_child(UiBuilder::new().id_salt("right").max_rect(Rect::from_min_size(pos2(all.left() + left + gap, all.top()), vec2(right, f32::INFINITY))));
    add(&mut a, &mut b);
    let used = a.min_rect().union(b.min_rect());
    ui.allocate_rect(Rect::from_min_max(all.min, pos2(all.right(), used.bottom())), Sense::hover());
}

/// A bar from 0 to 1.
pub fn meter(ui: &mut Ui, t: &Theme, share: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 5.0), Sense::hover());
    ui.painter().rect_filled(r, 3, t.hover());
    ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(r.width() * share.clamp(0.0, 1.0), r.height())), 3, t.accent());
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Icon {
    Person,
    Keyboard,
    Up,
    Target,
    Reload,
    Chip,
    Look,
    Book,
    Logo,
}

/// Line icons on a grid of 24.
pub fn icon(p: &Painter, rect: Rect, which: Icon, color: Color32) {
    let k = rect.width() / 24.0;
    let s = Stroke::new(1.6 * k.max(0.75), color);
    let at = |x: f32, y: f32| rect.min + vec2(x, y) * k;
    let lines = |list: &[&[(f32, f32)]]| {
        for l in list {
            p.line(l.iter().map(|q| at(q.0, q.1)).collect(), s);
        }
    };
    let arc = |cx: f32, cy: f32, r: f32, from: f32, to: f32| {
        let pts = (0..=16).map(|i| (from + (to - from) * i as f32 / 16.0).to_radians()).map(|a| at(cx + r * a.cos(), cy + r * a.sin())).collect();
        p.line(pts, s);
    };
    let frame = |x: f32, y: f32, w: f32, h: f32| {
        p.rect_stroke(Rect::from_min_size(at(x, y), vec2(w, h) * k), 2.0 * k, s, StrokeKind::Middle);
    };
    match which {
        Icon::Person => {
            p.circle_stroke(at(12.0, 7.5), 3.5 * k, s);
            arc(12.0, 21.0, 7.2, 188.0, 352.0);
        }
        Icon::Keyboard => {
            frame(3.0, 7.0, 18.0, 11.0);
            lines(&[&[(7.0, 11.0), (9.0, 11.0)], &[(11.0, 11.0), (13.0, 11.0)], &[(15.0, 11.0), (17.0, 11.0)], &[(8.0, 14.5), (16.0, 14.5)]]);
        }
        Icon::Up => lines(&[&[(12.0, 17.0), (12.0, 5.0)], &[(6.5, 10.5), (12.0, 5.0), (17.5, 10.5)], &[(5.0, 20.0), (19.0, 20.0)]]),
        Icon::Target => {
            p.circle_stroke(at(12.0, 12.0), 8.0 * k, s);
            p.circle_stroke(at(12.0, 12.0), 4.0 * k, s);
            p.circle_filled(at(12.0, 12.0), 1.2 * k, color);
        }
        Icon::Reload => {
            arc(12.0, 12.0, 8.0, 180.0, 325.0);
            arc(12.0, 12.0, 8.0, 0.0, 145.0);
            lines(&[&[(20.0, 4.0), (20.0, 8.5), (15.5, 8.5)], &[(4.0, 20.0), (4.0, 15.5), (8.5, 15.5)]]);
        }
        Icon::Chip => {
            frame(7.0, 7.0, 10.0, 10.0);
            lines(&[&[(9.0, 4.0), (9.0, 7.0)], &[(15.0, 4.0), (15.0, 7.0)], &[(9.0, 17.0), (9.0, 20.0)], &[(15.0, 17.0), (15.0, 20.0)]]);
            lines(&[&[(4.0, 9.0), (7.0, 9.0)], &[(4.0, 15.0), (7.0, 15.0)], &[(17.0, 9.0), (20.0, 9.0)], &[(17.0, 15.0), (20.0, 15.0)]]);
        }
        Icon::Look => {
            lines(&[&[(4.0, 7.0), (11.0, 7.0)], &[(17.0, 7.0), (20.0, 7.0)], &[(4.0, 17.0), (7.0, 17.0)], &[(13.0, 17.0), (20.0, 17.0)]]);
            p.circle_stroke(at(14.0, 7.0), 2.7 * k, s);
            p.circle_stroke(at(10.0, 17.0), 2.7 * k, s);
        }
        Icon::Book => {
            lines(&[&[(12.0, 6.5), (12.0, 20.0)], &[(12.0, 6.5), (10.0, 4.5), (4.5, 4.5), (4.5, 18.5), (10.5, 18.5), (12.0, 20.0), (13.5, 18.5), (19.5, 18.5), (19.5, 4.5), (14.0, 4.5), (12.0, 6.5)]]);
        }
        Icon::Logo => {
            lines(&[&[(12.0, 1.5), (21.0, 6.8), (21.0, 17.2), (12.0, 22.5), (3.0, 17.2), (3.0, 6.8), (12.0, 1.5)]]);
            let quiet = Stroke::new(1.2 * k, fade(color, 0.55));
            for l in [vec![(12.0, 6.0), (12.0, 18.0)], vec![(7.5, 9.0), (12.0, 6.0), (16.5, 9.0)], vec![(7.5, 15.0), (12.0, 18.0), (16.5, 15.0)]] {
                p.line(l.into_iter().map(|q| at(q.0, q.1)).collect(), quiet);
            }
            p.circle_filled(at(12.0, 12.0), 2.0 * k, color);
        }
    }
}
