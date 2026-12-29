//! Asteria desktop planetarium.
mod app;
mod config;
mod help;
mod timezone;
mod ui;

use app::AsteriaApp;
use egui::{Pos2, Vec2};

/// UTC + observer/machine local time string.
pub fn coords_time(jd: f64, prefs: &config::Prefs, locations: &[config::Location]) -> String {
    timezone::format_utc_and_local(jd, prefs, locations)
}

/// Query the current primary screen resolution in logical points.
fn screen_size() -> Vec2 {
    #[cfg(target_os = "windows")]
    {
        unsafe {
            // DPI-aware metrics so the reported resolution is the real display size.
            windows_dpi_aware();
            let dpi = GetDpiForSystem() as f32 / 96.0;
            let w = GetSystemMetrics(0) as f32 / dpi.max(1.0);
            let h = GetSystemMetrics(1) as f32 / dpi.max(1.0);
            if w > 0.0 && h > 0.0 {
                return Vec2::new(w, h);
            }
        }
    }
    Vec2::new(1440.0, 900.0)
}

#[cfg(target_os = "windows")]
unsafe fn windows_dpi_aware() {
    // SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)
    let ctx = -4isize as *mut std::ffi::c_void;
    if let Some(f) = get_proc("user32.dll", "SetProcessDpiAwarenessContext") {
        let f: unsafe extern "system" fn(*mut std::ffi::c_void) -> i32 = std::mem::transmute(f);
        f(ctx);
    }
}

#[cfg(target_os = "windows")]
unsafe fn get_proc(dll: &str, name: &str) -> Option<usize> {
    use std::ffi::CString;
    let d = CString::new(dll).ok()?;
    let n = CString::new(name).ok()?;
    let h = LoadLibraryA(d.as_ptr());
    if h.is_null() {
        return None;
    }
    Some(GetProcAddress(h, n.as_ptr()) as usize)
}

#[cfg(target_os = "windows")]
unsafe extern "system" {
    fn LoadLibraryA(name: *const i8) -> *mut std::ffi::c_void;
    fn GetProcAddress(module: *mut std::ffi::c_void, name: *const i8) -> *mut std::ffi::c_void;
    fn GetSystemMetrics(index: i32) -> i32;
    fn GetDpiForSystem() -> u32;
}

/// Initial window inner size and centered position for a given screen resolution.
fn centered_viewport(screen: Vec2) -> (Vec2, Pos2) {
    let size = Vec2::new(
        (screen.x * 0.9).clamp(800.0, screen.x),
        (screen.y * 0.9).clamp(500.0, screen.y),
    );
    let pos = Pos2::new((screen.x - size.x) * 0.5, (screen.y - size.y) * 0.5);
    (size, pos)
}

fn main() -> Result<(), eframe::Error> {
    let screen = screen_size();
    let (size, pos) = centered_viewport(screen);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Asteria — Planetarium & Finder Charts")
            .with_decorations(true)
            .with_titlebar_shown(true)
            .with_titlebar_buttons_shown(true)
            .with_inner_size(size)
            .with_min_inner_size(Vec2::new(800.0, 500.0))
            .with_position(pos)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn centered_viewport_fits_and_centers() {
        for screen in [
            Vec2::new(1920.0, 1080.0),
            Vec2::new(1280.0, 720.0),
            Vec2::new(800.0, 600.0),
            Vec2::new(1440.0, 900.0),
        ] {
            let (size, pos) = centered_viewport(screen);
            assert!(size.x <= screen.x && size.y <= screen.y);
            assert!((pos.x * 2.0 + size.x - screen.x).abs() < 1e-3);
            assert!((pos.y * 2.0 + size.y - screen.y).abs() < 1e-3);
        }
    }
}
