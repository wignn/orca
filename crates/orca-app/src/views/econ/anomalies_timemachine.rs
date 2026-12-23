use super::{
    panel::{panel, row, rows},
    EconDeskState,
};
use crate::theme::OrcaTheme;
use chrono::Datelike;

pub fn render(ui: &mut egui::Ui, theme: &OrcaTheme, state: &mut EconDeskState) {
    panel(ui, theme, "MAD", "ANOMALY DETECTION / ROBUST Z", |ui| {
        if ui
            .add(
                egui::Slider::new(&mut state.anomaly_threshold, 1.5..=5.0)
                    .step_by(0.1)
                    .text("Threshold"),
            )
            .changed()
        {
            state.anomalies_dirty = true;
            state.ensure_derived_fresh();
        }
        if state.observations.is_empty() {
            ui.small("Waiting for indicator history.");
            return;
        }
        if state.cached_anomalies.is_empty() {
            ui.small("No statistical anomalies above this threshold.");
            return;
        }
        ui.small("Statistical signals, not confirmed events.");
        rows(ui, "anomalies", &state.cached_anomalies, |ui, a| {
            row(
                ui,
                theme,
                [
                    (a.severity.as_str(), 0.19),
                    (&a.country_iso3, 0.12),
                    (&a.indicator_code, 0.39),
                    (&a.observation_date.to_string(), 0.30),
                ],
                false,
            );
            ui.small(format!(
                "Value {:.2} · Base {:.2} · Z {:+.2} · n={}",
                a.current_value, a.baseline_value, a.deviation, a.sample_size
            ));
        });
    });
    panel(ui, theme, "PIT", "ECONOMIC TIME MACHINE", |ui| {
        if ui
            .add(
                egui::Slider::new(
                    &mut state.time_machine_year,
                    1990..=chrono::Utc::now().year(),
                )
                .text("As of year"),
            )
            .changed()
        {
            state.anomalies_dirty = true;
            state.ensure_derived_fresh();
        }
        ui.small(&state.time_machine_note);
        ui.label(format!(
            "Visible point-in-time records: {}",
            state.time_machine_count
        ));
    });
}
