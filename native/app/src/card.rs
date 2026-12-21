//! What the overlay shows for a checked item.
use crate::{
    core::{Check, Content},
    theme::{bold, fade, Theme},
    widgets::{btn, icon_btn, link, Kind},
};
use base::{
    types::{Change, DamageChange, Fit, ItemEffects, ModEffect, SlotVerdict, VerdictKind},
    util::{compact, fmt},
};
use eframe::egui::{self, text::LayoutJob, vec2, Align, Color32, FontId, Frame, Layout, Margin, RichText, ScrollArea, Stroke, TextFormat, Ui, Vec2};

pub const WIDTH: f32 = 380.0;
const BOTH_SIDES: f32 = 28.0;

pub enum Action {
    Close,
    Equip(String),
    Search(String),
    OpenApp,
}

pub struct Shown {
    pub size: Vec2,
    pub actions: Vec<Action>,
    pub on_control: bool,
}

/// Above the game the background is busy: brighter text than in the main window.
struct Tint {
    text: Color32,
    muted: Color32,
    faint: Color32,
    up: Color32,
    down: Color32,
}

fn lighter(c: Color32, share: f32) -> Color32 {
    c.lerp_to_gamma(Color32::WHITE, share)
}

pub fn show(ui: &mut Ui, content: &Content, t: &Theme, max_height: f32) -> Shown {
    let tint = Tint { text: lighter(t.text(), 0.5), muted: lighter(t.muted(), 0.5), faint: lighter(t.faint(), 0.45), up: lighter(t.good(), 0.35), down: lighter(t.bad(), 0.4) };
    let mut actions = Vec::new();
    let frame = Frame::new()
        .fill(fade(t.background(), t.overlay_opacity))
        .stroke(Stroke::new(1.0, t.border()))
        .corner_radius(t.radius())
        .inner_margin(Margin::symmetric(14, 12));
    let res = frame.show(ui, |ui| {
        ui.set_width(WIDTH - BOTH_SIDES - 2.0);
        ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
        ScrollArea::vertical().max_height(max_height - 26.0).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| match content {
            Content::Error(text) => {
                head(ui, "Item check", None, tint.text, &tint, &mut actions);
                ui.add_space(4.0);
                ui.add(egui::Label::new(RichText::new(text).color(tint.muted)).wrap());
            }
            Content::Check(c) => check(ui, c, t, &tint, &mut actions),
        });
    });
    let on_control = ui.ctx().input(|i| i.pointer.hover_pos()).is_some() && ui.ctx().output(|o| o.cursor_icon == egui::CursorIcon::PointingHand);
    Shown { size: res.response.rect.max.to_vec2(), actions, on_control }
}

fn head(ui: &mut Ui, title: &str, base: Option<&str>, color: Color32, tint: &Tint, actions: &mut Vec<Action>) {
    ui.horizontal_top(|ui| {
        let w = ui.available_width() - 26.0;
        ui.vertical(|ui| {
            ui.set_width(w);
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.add(egui::Label::new(RichText::new(title).font(bold(15.5)).color(color)).truncate());
            if let Some(b) = base {
                ui.add(egui::Label::new(RichText::new(b).size(12.0).color(tint.muted)).truncate());
            }
        });
        if icon_btn(ui, "✕", tint.faint, "Close (Esc)").clicked() {
            actions.push(Action::Close);
        }
    });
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
        "±"
    }
}

fn pct(p: f64) -> String {
    let r = (p * 10.0).round() / 10.0;
    format!("{}{}%", sign(r), fmt(r.abs()))
}

fn line(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 9.0), egui::Sense::hover());
    ui.painter().hline(rect.x_range(), rect.center().y, Stroke::new(1.0, color));
}

fn check(ui: &mut Ui, c: &Check, t: &Theme, tint: &Tint, actions: &mut Vec<Action>) {
    let color = if c.item.rarity == base::types::Rarity::Normal { tint.text } else { t.rarity(c.item.rarity) };
    let title = c.item.title.as_deref().filter(|n| *n != c.item.base);
    head(ui, title.unwrap_or(&c.item.base), title.map(|_| c.item.base.as_str()), color, tint, actions);
    for (i, v) in c.verdicts.iter().enumerate() {
        if i > 0 {
            line(ui, t.line());
        }
        slot(ui, c, i, v, t, tint, actions);
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(format!("Path of Building · {} ms", c.ms)).size(11.0).color(tint.faint));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if link(ui, "Open character", 11.0, tint.faint).clicked() {
                actions.push(Action::OpenApp);
            }
        });
    });
}

fn slot(ui: &mut Ui, c: &Check, i: usize, v: &SlotVerdict, t: &Theme, tint: &Tint, actions: &mut Vec<Action>) {
    let first = i == 0;
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if c.equipped.as_deref() == Some(&v.slot) {
                ui.label(RichText::new("✔ Equipped in your build").font(bold(12.0)).color(tint.up));
            } else {
                let label = if c.equipping { "Equipping…" } else { "Equip in my build" };
                let tip = format!("Puts this item into your {} in the copy of your build in this app", slot_name(&v.slot));
                let b = ui.add_enabled_ui(!c.equipping, |ui| btn(ui, t, label, if first { Kind::Primary } else { Kind::Normal }, 12.0)).inner;
                if b.on_hover_text(tip).clicked() {
                    actions.push(Action::Equip(v.slot.clone()));
                }
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                let mut job = LayoutJob::default();
                let normal = TextFormat::simple(FontId::proportional(12.0), tint.muted);
                // The slot first: a long item name is cut at the end.
                let name = slot_name(&v.slot);
                job.append(&name[..1].to_uppercase(), 0.0, normal.clone());
                job.append(&format!("{}, now ", &name[1..]), 0.0, normal);
                job.append(v.replaces.as_deref().unwrap_or("empty"), 0.0, TextFormat::simple(bold(12.0), tint.text));
                ui.add(egui::Label::new(job).truncate());
            });
        });
    });

    verdict(ui, v, c, first, t, tint);
    for w in &v.warnings {
        ui.add(egui::Label::new(RichText::new(format!("⚠ {w}")).size(12.5).color(lighter(t.bad(), 0.5))).wrap());
    }
    if let Some(f) = c.fits.get(i).and_then(Option::as_ref) {
        fit(ui, f, first, t, tint);
    }
    if !first {
        return;
    }
    // Damage and effective HP have their own lines in the verdict.
    let mut changes: Vec<&Change> = v.changes.iter().collect();
    changes.sort_by_key(|c| !c.good);
    if !changes.is_empty() {
        ui.add_space(2.0);
        let w = (ui.available_width() - 14.0) / 2.0;
        for pair in changes.chunks(2) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 14.0;
                for c in pair {
                    let amount = format!("{}{}{}", sign(c.delta), fmt(c.delta.abs()), c.unit);
                    ui.allocate_ui(vec2(w, 16.0), |ui| row(ui, w, &c.label, tint.muted, &[(amount, if c.good { tint.up } else { tint.down })]));
                }
            });
        }
    }
    if c.effects.slot == v.slot {
        effects(ui, &c.effects, v.replaces.as_deref(), t, tint);
    }
    if logic::upgrades::UPGRADE_SLOTS.contains(&v.slot.as_str()) {
        line(ui, t.line());
        match &c.search_note {
            Some(n) => {
                ui.add(egui::Label::new(RichText::new(n).size(12.0).color(tint.muted)).wrap());
            }
            None => {
                let tip = "Path of Building's weighted search for this slot, in your browser. Weighting and budget as on the Upgrades page.";
                if link(ui, &format!("Find better {} on the trade site ↗", slot_name(&v.slot)), 12.0, t.accent()).on_hover_text(tip).clicked() {
                    actions.push(Action::Search(v.slot.clone()));
                }
            }
        }
    }
}

pub fn verdict_text(k: VerdictKind) -> &'static str {
    logic::verdict::verdict_text(k)
}

/// The answer, then one line each for basic damage, advanced damage and effective HP.
fn verdict(ui: &mut Ui, v: &SlotVerdict, c: &Check, first: bool, t: &Theme, tint: &Tint) {
    let (color, box_color, strong) = match v.kind {
        VerdictKind::Better => (tint.up, t.good(), 0.10),
        VerdictKind::Worse => (tint.down, t.bad(), 0.08),
        VerdictKind::Warning => (lighter(t.bad(), 0.5), t.bad(), 0.13),
        VerdictKind::Mixed => (t.accent_bright(), t.accent(), 0.05),
        VerdictKind::Same => (tint.muted, t.text(), 0.04),
    };
    let border = if matches!(v.kind, VerdictKind::Mixed | VerdictKind::Same) { t.border() } else { fade(box_color, 0.55) };
    Frame::new().fill(fade(box_color, strong)).stroke(Stroke::new(1.0, border)).corner_radius(t.small_radius()).inner_margin(Margin::symmetric(11, 8)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.label(RichText::new(verdict_text(v.kind)).font(bold(15.0)).color(color));
        let w = ui.available_width();
        let mut numbers = |name: &str, tip: &str, delta: f64, p: f64| {
            let tone = if p >= 0.05 { tint.up } else if p <= -0.05 { tint.down } else { tint.muted };
            let amount = if delta.abs() >= 0.5 { format!("{}{}", sign(delta), compact(delta.abs().round())) } else { "no change".into() };
            let list = if delta.abs() >= 0.5 { vec![(amount, tint.muted), (pct(p), tone)] } else { vec![(amount, tint.muted)] };
            row(ui, w, name, tint.text, &list).on_hover_text(tip);
        };
        let mut damage = |name: &str, tip: &str, d: &Option<DamageChange>| {
            if let Some(d) = d {
                numbers(name, tip, d.after - d.before, d.pct);
            }
        };
        damage("Basic damage", "Hits of one projectile. No ailments, no charges, no Rage.", &v.basic);
        damage("Advanced damage", "Maximum charges and Rage. Hits, ailments and other damage together.", &v.advanced);
        if v.basic.is_none() && v.advanced.is_none() {
            numbers("Damage", "DPS as Path of Building calculates it", v.dps_delta, v.dps_pct);
        }
        numbers("Effective HP", "How much damage you can take, with all defences", v.ehp_delta, v.ehp_pct);
        if let (true, Some(skill)) = (first, &c.main_skill) {
            ui.label(RichText::new(format!("Damage of {skill}")).size(11.0).color(tint.faint));
        }
    });
}

/// A name on the left, values in fixed columns on the right.
fn row(ui: &mut Ui, width: f32, name: &str, color: Color32, values: &[(String, Color32)]) -> egui::Response {
    ui.allocate_ui_with_layout(vec2(width, 16.0), Layout::right_to_left(Align::Center), |ui| {
        ui.set_width(width);
        for (i, (text, color)) in values.iter().rev().enumerate() {
            let g = ui.painter().layout_no_wrap(text.clone(), bold(12.5), *color);
            let w = if values.len() > 1 && i == 0 { g.size().x.max(58.0) } else { g.size().x };
            let (r, _) = ui.allocate_exact_size(vec2(w, 16.0), egui::Sense::hover());
            ui.painter().galley(egui::pos2(r.right() - g.size().x, r.center().y - g.size().y / 2.0), g, *color);
        }
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| ui.add(egui::Label::new(RichText::new(name).size(12.5).color(color)).truncate()));
    })
    .response
}

fn fit(ui: &mut Ui, f: &Fit, full: bool, t: &Theme, tint: &Tint) {
    let (have, total) = logic::targets::fit_count(f);
    let share = have as f32 / total.max(1) as f32;
    let head = match (f.unique, have > 0, total) {
        (true, true, _) => format!("Fits your build: this is the {} from your target", f.target_name),
        (true, false, _) => format!("Your target has {} here", f.target_name),
        (false, _, 0) => "Fits your build: no key stats to compare".into(),
        _ => format!("Fits your build: {have} of {total} target stats"),
    };
    let color = if (f.unique && have > 0) || (total > 0 && share >= 0.67) {
        tint.up
    } else if !f.unique && share >= 0.34 {
        t.accent_bright()
    } else {
        tint.muted
    };
    Frame::new().fill(fade(t.text(), 0.03)).stroke(Stroke::new(1.0, t.line())).corner_radius(t.small_radius()).inner_margin(Margin::symmetric(10, 7)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 1.0;
        let text = |ui: &mut Ui, s: String, c: Color32| ui.add(egui::Label::new(RichText::new(s).size(12.0).color(c)).wrap());
        ui.add(egui::Label::new(RichText::new(head).font(bold(12.5)).color(color)).wrap());
        if f.unique {
            return;
        }
        if !full {
            let missing: Vec<_> = f.missing.iter().filter(|w| !w.minor).map(|w| w.label.as_str()).collect();
            if !missing.is_empty() {
                text(ui, format!("missing: {}", missing.join(", ")), tint.faint);
            }
            return;
        }
        for w in &f.have {
            let values = match (w.item_value, w.stat.value) {
                (Some(a), Some(b)) => format!(" ({} · target {})", fmt(a), fmt(b)),
                _ => String::new(),
            };
            text(ui, format!("✔ {}{values}", w.stat.label), fade(tint.up, if w.stat.minor { 0.55 } else { 1.0 }));
        }
        for w in &f.missing {
            text(ui, format!("✘ {}", w.label), fade(tint.down, if w.minor { 0.55 } else { 1.0 }));
        }
    });
}

/// What each modifier gives, then what goes missing, and the damage of each skill.
fn effects(ui: &mut Ui, e: &ItemEffects, replaces: Option<&str>, t: &Theme, tint: &Tint) {
    line(ui, t.border());
    let title = |ui: &mut Ui, text: String| {
        line(ui, t.line());
        ui.add(egui::Label::new(RichText::new(text.to_uppercase()).font(bold(10.5)).color(tint.faint)).truncate());
    };
    for m in e.gained.iter().flatten() {
        modifier(ui, m, lighter(t.magic(), 0.3), tint);
    }
    // What does not fit and changes nothing is no loss.
    let lost: Vec<_> = e.lost.iter().flatten().filter(|m| !m.dim || !m.changes.is_empty()).collect();
    if !lost.is_empty() {
        title(ui, format!("Without {}", replaces.unwrap_or("your item")));
        for m in lost {
            modifier(ui, m, tint.muted, tint);
        }
    }
    let mut skills: Vec<_> = e.skills.iter().flatten().filter(|s| (s.after - s.before).abs() >= (s.before * 0.0005).max(1.0)).collect();
    if !skills.is_empty() {
        skills.sort_by(|a, b| (b.after - b.before).total_cmp(&(a.after - a.before)));
        title(ui, "DPS per skill".into());
        for s in skills {
            let d = s.after - s.before;
            let change = Change { key: "dps".into(), label: "DPS".into(), delta: d.round(), unit: "", good: d > 0.0 };
            modifier(ui, &ModEffect { text: s.name.clone(), changes: vec![change], dim: false }, lighter(t.gem(), 0.3), tint);
        }
    }
    if e.pending {
        ui.label(RichText::new("Calculating each modifier…").size(12.0).color(tint.faint));
    }
}

/// The modifier on the left, its effects below each other on the right.
fn modifier(ui: &mut Ui, m: &ModEffect, color: Color32, tint: &Tint) {
    let share = if m.dim { 0.45 } else { 1.0 };
    let full = ui.available_width();
    let galleys: Vec<_> = m
        .changes
        .iter()
        .map(|c| {
            let n = if c.delta.abs() >= 10_000.0 { compact(c.delta.abs()) } else { fmt(c.delta.abs()) };
            let text = format!("{} {}{n}{} {}", if c.good { "▲" } else { "▼" }, sign(c.delta), c.unit, c.label);
            let color = fade(if c.good { tint.up } else { tint.down }, share);
            (ui.painter().layout_no_wrap(text, bold(12.0), color), color)
        })
        .collect();
    let right = galleys.iter().map(|g| g.0.size().x).fold(0.0, f32::max);
    let left = ui.painter().layout(m.text.clone(), FontId::proportional(12.5), fade(color, share), full - right - 12.0);
    let height = left.size().y.max(galleys.iter().map(|g| g.0.size().y).sum());
    let (r, _) = ui.allocate_exact_size(vec2(full, height), egui::Sense::hover());
    ui.painter().galley(r.min, left, color);
    let mut y = r.top();
    for (g, color) in galleys {
        let h = g.size().y;
        ui.painter().galley(egui::pos2(r.right() - g.size().x, y), g, color);
        y += h;
    }
}
