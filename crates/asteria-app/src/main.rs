//! Asteria desktop planetarium.
mod app;
mod config;
mod help;
mod timezone;
mod ui;

use app::AsteriaApp;
use egui::Vec2;

/// UTC + observer/machine local time string.
pub fn coords_time(jd: f64, prefs: &config::Prefs, locations: &[config::Location]) -> String {
    timezone::format_utc_and_local(jd, prefs, locations)
}

fn main() -> Result<(), eframe::Error> {
    let options = eframe::NativeOptions {
        // eframe queries the monitor and centers the window inside its own event loop;
        // winit 0.30 forbids creating a second event loop in the same process.
        centered: true,
        viewport: egui::ViewportBuilder::default()
            .with_title("Asteria — Planetarium & Finder Charts")
            .with_decorations(true)
            .with_titlebar_shown(true)
            .with_titlebar_buttons_shown(true)
            .with_inner_size(Vec2::new(1440.0, 900.0))
            .with_min_inner_size(Vec2::new(800.0, 500.0))
            .with_maximized(true)
            .with_clamp_size_to_monitor_size(true),
        ..Default::default()
    };
    eframe::run_native(
        "Asteria",
        options,
        Box::new(|cc| {
            egui_extras::install_image_loaders(&cc.egui_ctx);
            Ok(Box::new(AsteriaApp::new(cc)))
        }),
    )
}
