use super::{
    panel::{panel, row, rows},
    EconDeskState, Feed,
};
use crate::theme::OrcaTheme;
use orca_econ::analytics::hhi_concentration;

pub fn render(ui: &mut egui::Ui, t: &OrcaTheme, state: &mut EconDeskState) {
    panel(
        ui,
        t,
        "USGS",
        "STRATEGIC MINERALS & HHI CONCENTRATION",
        |ui| {
            ui.small(state.provider_note("usgs_minerals"));
            ui.small(state.feed_note(Feed::Minerals));
            if state.minerals.is_empty() {
                ui.small("No mineral records to display.");
                return;
            }
            let names: std::collections::BTreeSet<_> = state
                .minerals
                .iter()
                .map(|m| m.commodity.as_str())
                .collect();
            egui::ComboBox::from_id_salt("econ_mineral")
                .selected_text(&state.mineral)
                .show_ui(ui, |ui| {
                    for name in names {
                        ui.selectable_value(&mut state.mineral, name.to_owned(), name);
                    }
                });
            let records: Vec<_> = state
                .minerals
                .iter()
                .filter(|m| m.commodity == state.mineral)
                .collect();
            let Some(first) = records.first() else { return };
            let vols: Vec<_> = records
                .iter()
                .filter(|m| m.year == first.year && m.unit == first.unit && m.country_iso3 != "WLD")
                .filter_map(|m| m.production)
                .collect();
            if let Some(hhi) = hhi_concentration(&vols).filter(|_| vols.len() > 1) {
                let risk = if hhi >= 2500. {
                    "Highly concentrated"
                } else if hhi >= 1500. {
                    "Moderately concentrated"
                } else {
                    "Unconcentrated"
                };
                ui.label(format!(
                    "{} · {} · HHI {hhi:.0} / 10000 · {risk}",
                    first.year, first.unit
                ));
                ui.small("Reporting countries only");
            }
            row(
                ui,
                t,
                [
                    ("YEAR / ISO", 0.2),
                    ("OUTPUT", 0.22),
                    ("RESERVES", 0.24),
                    ("UNIT", 0.17),
                    ("SHARE", 0.17),
                ],
                true,
            );
            rows(ui, &state.mineral, &records, |ui, m| {
                let amount = |v: Option<f64>| v.map_or_else(|| "N/A".into(), |x| x.to_string());
                let share = m
                    .world_share_pct
                    .map_or_else(|| "N/A".into(), |v| format!("{v:.1}%"));
                row(
                    ui,
                    t,
                    [
                        (&format!("{} {}", m.year, m.country_iso3), 0.2),
                        (&amount(m.production), 0.22),
                        (&amount(m.reserves), 0.24),
                        (&m.unit, 0.17),
                        (&share, 0.17),
                    ],
                    false,
                );
            });
        },
    );
}

pub(super) fn history(ui: &mut egui::Ui, t: &OrcaTheme, state: &EconDeskState) {
    if state.energy.values().all(Vec::is_empty) {
        return;
    }
    panel(ui, t, "EIA", "ENERGY OBSERVATIONS", |ui| {
        ui.small(state.provider_note("eia"));
        for (feed, name) in [
            (Feed::Inventory, "Inventory"),
            (Feed::Production, "Production"),
            (Feed::Prices, "Prices"),
        ] {
            let Some(data) = state.energy.get(&feed).filter(|v| !v.is_empty()) else {
                continue;
            };
            ui.small(format!("{name} · {}", state.feed_note(feed)));
            row(
                ui,
                t,
                [
                    ("DATE", 0.23),
                    ("SERIES", 0.24),
                    ("REGION", 0.18),
                    ("VALUE", 0.35),
                ],
                true,
            );
            rows(ui, name, data, |ui, r| {
                let value = r
                    .value
                    .filter(|v| v.is_finite())
                    .map_or_else(|| "N/A".into(), |v| format!("{v} {}", r.unit));
                row(
                    ui,
                    t,
                    [
                        (&r.observation_date.to_string(), 0.23),
                        (&r.series_id, 0.24),
                        (&r.region, 0.18),
                        (&value, 0.35),
                    ],
                    false,
                );
            });
        }
    });
}
