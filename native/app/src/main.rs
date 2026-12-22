//! PoE2 Loot Helper: is the item better for your build? Calculated by Path of Building.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod card;
mod core;
mod hotkey;
mod lines;
mod overlay;
mod pages;
mod place;
mod raster;
mod theme;
mod ui;
mod update;
mod widgets;
mod win;

#[cfg(test)]
mod tests;

use eframe::egui;
use std::sync::Arc;

pub const TITLE: &str = "PoE2 Loot Helper";

struct Window {
    app: ui::App,
    started: bool,
}

impl eframe::App for Window {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if !std::mem::replace(&mut self.started, true) {
            win::set_icon(win::find_window(TITLE));
        }
        self.app.draw(ui);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }
}

fn main() {
    engine::store::take_over_old_data();
    if std::env::args().any(|a| a == "--mcp") {
        return mcp::run(win::documents());
    }
    // Tests never use the global hotkey and never send keys.
    let test = std::env::var_os("LOOT_HELPER_TEST").is_some();
    // After an update the old version needs a moment to end.
    let updated = std::env::args().any(|a| a == update::AFTER_UPDATE);
    if !test && !win::first_instance(TITLE, if updated { 20 } else { 0 }) {
        return;
    }
    if let (false, Ok(exe)) = (test, std::env::current_exe()) {
        std::thread::spawn(move || update::clean_up(&exe));
    }
    let core = core::Core::new();
    let _ = core.overlay.set(overlay::start(core.clone()));
    if !test {
        let active = core.overlay.get().is_some_and(|o| o.register(&core.state().stored.settings.hotkey));
        core.change(|s| s.hotkey_active = active);
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(TITLE)
            .with_inner_size([1240.0, 820.0])
            .with_min_inner_size([980.0, 640.0])
            .with_decorations(false)
            .with_transparent(true)
            .with_icon(Arc::new(egui::IconData::default())),
        centered: true,
        ..Default::default()
    };
    let shared = core.clone();
    let res = eframe::run_native(
        TITLE,
        options,
        Box::new(move |cc| {
            let _ = shared.ctx.set(cc.egui_ctx.clone());
            shared.start();
            Ok(Box::new(Window { app: ui::App::new(shared), started: false }))
        }),
    );
    if let Some(o) = core.overlay.get() {
        o.quit();
    }
    if core.restart.load(std::sync::atomic::Ordering::SeqCst) {
        if let Err(e) = std::env::current_exe().map_err(|e| e.to_string()).and_then(|exe| update::start(&exe)) {
            win::error_box(&format!("{e}\nStart the program again."));
        }
    }
    if let Err(e) = res {
        win::error_box(&format!("The window could not be opened: {e}"));
    }
}
