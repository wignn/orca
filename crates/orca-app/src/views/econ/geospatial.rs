use super::panel::{panel, row, rows};
use egui::{CornerRadius, Pos2, RichText, Sense, Stroke};
use orca_econ::geospatial::lod_resolution_for_zoom;

use super::EconDeskState;
use crate::theme::OrcaTheme;

pub fn render(ui: &mut egui::Ui, theme: &OrcaTheme, state: &mut EconDeskState) {
    let lod = lod_resolution_for_zoom(state.geo_zoom);
    panel(ui, theme, "GEO", "BLACK MARBLE / REGIONAL ACTIVITY", |ui| {
        let mapped =
            !state.nightlights.is_empty() || state.food_prices.iter().any(|r| r.coord.is_some());
        if mapped {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(format!(
                        "LOD {lod} · NIGHTTIME LIGHTS = ECONOMIC ACTIVITY PROXY"
                    ))
                    .size(8.5)
                    .strong()
                    .monospace()
                    .color(theme.warn()),
                );
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Zoom").size(9.5).color(theme.muted()));
                ui.add(egui::Slider::new(&mut state.geo_zoom, 1.0..=10.0));
                ui.checkbox(&mut state.geo_show_nightlights, "Nightlights (Proxy)");
                ui.checkbox(&mut state.geo_show_food, "Food Markets");
            });

            let w = ui.available_width().max(260.0);
            let h = 280.0_f32;
            let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, h), Sense::drag());
            if resp.dragged() {
                let d = resp.drag_delta();
                let scale = 360.0 / (rect.width().max(1.0) * state.geo_zoom.max(1.0));
                state.geo_center_lon = (state.geo_center_lon - d.x * scale).clamp(-180.0, 180.0);
                state.geo_center_lat =
                    (state.geo_center_lat + d.y * scale * 0.5).clamp(-80.0, 80.0);
            }

            let p = ui.painter();
            p.rect_filled(rect, CornerRadius::same(2), theme.bar_2());
            // Simple equirectangular graticule
            for lat in (-60..=60).step_by(30) {
                let sy = project_lat(lat as f64, rect, state);
                if sy >= rect.top() && sy <= rect.bottom() {
                    p.line_segment(
                        [Pos2::new(rect.left(), sy), Pos2::new(rect.right(), sy)],
                        Stroke::new(0.8, theme.line()),
                    );
                }
            }
            for lon in (-150..=180).step_by(30) {
                let sx = project_lon(lon as f64, rect, state);
                if sx >= rect.left() && sx <= rect.right() {
                    p.line_segment(
                        [Pos2::new(sx, rect.top()), Pos2::new(sx, rect.bottom())],
                        Stroke::new(0.8, theme.line()),
                    );
                }
            }

            if state.geo_show_nightlights {
                for cell in &state.nightlights {
                    let pt = Pos2::new(
                        project_lon(cell.coord.lon, rect, state),
                        project_lat(cell.coord.lat, rect, state),
                    );
                    if rect.contains(pt) {
                        let Some(value) = cell.mean_radiance else {
                            continue;
                        };
                        let rad = value.clamp(2.0, 80.0) as f32;
                        let r = (3.0 + rad.sqrt()).min(14.0);
                        p.circle_filled(pt, r, theme.warn().linear_multiply(0.65));
                    }
                }
            }

            if state.geo_show_food {
                for fp in &state.food_prices {
                    if let Some(c) = fp.coord {
                        let pt = Pos2::new(
                            project_lon(c.lon, rect, state),
                            project_lat(c.lat, rect, state),
                        );
                        if rect.contains(pt) {
                            p.circle_filled(pt, 4.0, theme.accent());
                        }
                    }
                }
            }

            ui.add_space(4.0);
            ui.label(
                RichText::new(format!(
                    "{} geocoded light cells · {} food price records. Regional averages without coordinates are listed below.",
                    state.nightlights.len(),
                    state.food_prices.len()
                ))
                .size(9.0)
                .color(theme.muted()),
            );
        }
        if state.geo_show_nightlights || !mapped {
            ui.strong("Regional mean radiance");
            ui.small(format!(
                "NASA via World Bank 0066940 · {}",
                state.feed_note(super::Feed::Lights)
            ));
            ui.small(state.provider_note("nasa_black_marble"));
            if state.regions.is_empty() {
                ui.small("No regional observations to display.");
            }
            if !state.regions.is_empty() {
                row(
                    ui,
                    theme,
                    [
                        ("ISO / ADM2", 0.26),
                        ("REGION", 0.30),
                        ("PERIOD", 0.24),
                        ("MEAN", 0.2),
                    ],
                    true,
                );
                rows(ui, "regions", &state.regions, |ui, r| {
                    let mean = r
                        .mean_radiance
                        .map_or_else(|| "N/A".to_owned(), |n| format!("{n:.3}"));
                    row(
                        ui,
                        theme,
                        [
                            (&format!("{} {}", r.country_iso3, r.adm2), 0.26),
                            (&r.name, 0.30),
                            (&format!("{} {}", r.period, r.frequency), 0.24),
                            (&mean, 0.2),
                        ],
                        false,
                    );
                });
            }
        }
        ui.separator();
        ui.strong("INFRASTRUCTURE · WORLD BANK PPI");
        ui.small(state.provider_note("global_infrastructure"));
        if let Some(d) = state.datasets.iter().find(|d| d.dataset_id == "wb_infra") {
            ui.small(format!("{} · {}", d.attribution_text, d.delay_disclosure));
        }
        ui.small("Provider status only. Project records are not exposed by the gateway.");
    });
}

fn project_lon(lon: f64, rect: egui::Rect, state: &EconDeskState) -> f32 {
    let span = 360.0 / state.geo_zoom.max(1.0) as f64;
    let rel = (lon - state.geo_center_lon as f64) / span + 0.5;
    rect.left() + rel as f32 * rect.width()
}

fn project_lat(lat: f64, rect: egui::Rect, state: &EconDeskState) -> f32 {
    let span = 180.0 / state.geo_zoom.max(1.0) as f64;
    let rel = 0.5 - (lat - state.geo_center_lat as f64) / span;
    rect.top() + rel as f32 * rect.height()
}
