mod app;
mod charts;
mod media;
mod shell;
mod theme;
mod views;

use app::OrcaApp;
use eframe::egui;

fn main() -> eframe::Result {
    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1440.0, 900.0])
            .with_min_inner_size([1080.0, 680.0])
            .with_decorations(true),
        ..Default::default()
    };

    eframe::run_native(
        "Orca Enterprise",
        native_options,
        Box::new(|cc| {
            let app = OrcaApp::new(cc).map_err(|err| -> Box<dyn std::error::Error + Send + Sync> {
                std::io::Error::other(err).into()
            })?;
            Ok(Box::new(app))
        }),
    )
}
