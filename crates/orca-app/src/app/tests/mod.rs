mod alpha;
mod backend;

use super::*;
use crate::theme::ResolvedTheme;
use egui::Color32;

pub(super) fn test_app() -> (OrcaApp, std::path::PathBuf, egui::Context) {
        let dir = std::env::temp_dir().join(format!(
            "orca-app-test-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let paths = AppPaths::from_data_dir(dir.clone());
        let ctx = egui::Context::default();
        let ctx_repaint = ctx.clone();
        let core = Arc::new(
            CoreServices::new(paths, Arc::new(move || ctx_repaint.request_repaint()))
                .expect("CoreServices::new should succeed"),
        );
        let app = OrcaApp::with_core(core, &ctx);
        (app, dir, ctx)
    }
