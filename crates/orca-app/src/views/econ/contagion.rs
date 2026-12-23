use egui::RichText;
use orca_econ::analytics::{ContagionSimulator, ShockKind, ShockScenario};

use super::EconDeskState;
use crate::theme::OrcaTheme;

pub fn render(ui: &mut egui::Ui, theme: &OrcaTheme, state: &mut EconDeskState) {
    super::panel::panel(
        ui,
        theme,
        "SIM",
        "CONTAGION SIMULATOR / SIMULATED SCENARIO",
        |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Shock Type").size(9.5).color(theme.muted()));
                for k in [
                    ShockKind::SupplyDisruption,
                    ShockKind::ProductionReduction,
                    ShockKind::CommodityPriceShock,
                    ShockKind::TradeRestriction,
                    ShockKind::RegionalDisruption,
                ] {
                    let active = state.shock_kind == k;
                    if ui
                        .selectable_label(active, RichText::new(k.label()).size(9.0))
                        .clicked()
                    {
                        state.shock_kind = k;
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Magnitude %").size(9.5).color(theme.muted()));
                ui.add(egui::Slider::new(
                    &mut state.shock_magnitude_pct,
                    -50.0..=50.0,
                ));
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Damping").size(9.5).color(theme.muted()));
                ui.add(egui::Slider::new(&mut state.shock_damping, 0.1..=1.0));
                ui.label(RichText::new("Hops").size(9.5).color(theme.muted()));
                ui.add(egui::Slider::new(&mut state.shock_hops, 1..=6));
            });

            let sim = ContagionSimulator::new(state.contagion_edges.clone());
            let result = sim.simulate(&ShockScenario {
                origin: state.shock_origin.clone(),
                shock_kind: state.shock_kind,
                magnitude_pct: state.shock_magnitude_pct,
                damping: state.shock_damping,
                max_hops: state.shock_hops,
            });

            ui.add_space(6.0);
            for imp in &result.impacts {
                let col = if imp.impact_pct >= 0.0 {
                    theme.up()
                } else {
                    theme.down()
                };
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(format!("H{}", imp.hop))
                            .monospace()
                            .size(8.5)
                            .color(theme.muted()),
                    );
                    ui.label(
                        RichText::new(&imp.node)
                            .monospace()
                            .strong()
                            .size(9.5)
                            .color(theme.text()),
                    );
                    ui.label(
                        RichText::new(format!(
                            "{:+.2}% (band {:+.2}% .. {:+.2}%)",
                            imp.impact_pct, imp.low_sensitivity_pct, imp.high_sensitivity_pct
                        ))
                        .monospace()
                        .size(9.0)
                        .color(col),
                    );
                    ui.label(RichText::new(&imp.channel).size(8.5).color(theme.muted()));
                });
            }

            ui.add_space(6.0);
            ui.label(
                RichText::new("EXPLICIT SCENARIO ASSUMPTIONS")
                    .size(9.0)
                    .strong()
                    .monospace()
                    .color(theme.muted()),
            );
            for a in &result.assumptions {
                ui.label(
                    RichText::new(format!("• {a}"))
                        .size(8.5)
                        .color(theme.muted()),
                );
            }
        },
    );
}
