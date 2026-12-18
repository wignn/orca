#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod charts;
mod media;
mod shell;
mod theme;
mod views;

use app::OrcaApp;
use eframe::egui;
use shell::{
    WindowGeometryPrefs, LOGIN_WINDOW_SIZE, OFFLINE_WINDOW_SIZE, TERMINAL_MIN_SIZE,
    TERMINAL_WINDOW_SIZE,
};

fn load_saved_terminal_geometry() -> Option<WindowGeometryPrefs> {
    let paths = orca_core::paths::AppPaths::resolve().ok()?;
    let db = orca_core::Database::open_isolated(&paths).ok()?;
    WindowGeometryPrefs::load_from_db(&db)
}

fn main() -> eframe::Result {
    let offline_preview = std::env::args().any(|arg| arg == "--offline-preview");
    let has_saved_session = !offline_preview && orca_core::auth::auth_status().is_some();
    let start_in_login_mode = !offline_preview && !has_saved_session;

    let mut centered = true;
    let mut viewport = egui::ViewportBuilder::default().with_decorations(false);
    if start_in_login_mode {
        viewport = viewport
            .with_inner_size(LOGIN_WINDOW_SIZE)
            .with_min_inner_size(LOGIN_WINDOW_SIZE)
            .with_max_inner_size(LOGIN_WINDOW_SIZE)
            .with_resizable(false);
    } else if offline_preview {
        viewport = viewport
            .with_inner_size(OFFLINE_WINDOW_SIZE)
            .with_min_inner_size(TERMINAL_MIN_SIZE)
            .with_resizable(true);
    } else if let Some(geom) = load_saved_terminal_geometry() {
        viewport = viewport
            .with_inner_size([geom.width, geom.height])
            .with_min_inner_size(TERMINAL_MIN_SIZE)
            .with_maximized(geom.maximized)
            .with_resizable(true);
        if let (Some(x), Some(y)) = (geom.x, geom.y) {
            viewport = viewport.with_position([x, y]);
            centered = false;
        }
    } else {
        viewport = viewport
            .with_inner_size(TERMINAL_WINDOW_SIZE)
            .with_min_inner_size(TERMINAL_MIN_SIZE)
            .with_resizable(true);
    }

    if let Ok(icon) = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")) {
        viewport = viewport.with_icon(std::sync::Arc::new(icon));
    }

    let native_options = eframe::NativeOptions {
        viewport,
        centered,
        ..Default::default()
    };

    eframe::run_native(
        "ORCA Enterprise",
        native_options,
        Box::new(move |cc| {
            let app = OrcaApp::new(cc, offline_preview, start_in_login_mode).map_err(
                |err| -> Box<dyn std::error::Error + Send + Sync> {
                    std::io::Error::other(err).into()
                },
            )?;
            Ok(Box::new(app))
        }),
    )
}
