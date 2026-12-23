use std::collections::BTreeMap;

use egui::{Align2, Color32, CornerRadius, FontId, Frame, Margin, Pos2, RichText, Sense, Stroke};
use orca_econ::analytics::{
    cagr, linear_regression, lttb_downsample, max_drawdown, rebase_index, sma, yoy_growth, z_score,
};
use orca_econ::models::Observation;

use super::{EconDeskAction, EconDeskState, SeriesTransform};
use crate::theme::{OrcaTheme, ResolvedTheme};

fn country_color(theme: &OrcaTheme, idx: usize) -> Color32 {
    if theme.resolved() == ResolvedTheme::Dark {
        const P: [Color32; 6] = [
            Color32::from_rgb(0x4c, 0xa6, 0xff),
            Color32::from_rgb(0x1f, 0xc4, 0x9b),
            Color32::from_rgb(0xf4, 0xc1, 0x6b),
            Color32::from_rgb(0xc6, 0x8b, 0xff),
            Color32::from_rgb(0xff, 0x74, 0x7c),
            Color32::from_rgb(0x9a, 0xd8, 0x5c),
        ];
        P[idx % P.len()]
    } else {
        const P: [Color32; 6] = [
            Color32::from_rgb(0x14, 0x5d, 0xb8),
            Color32::from_rgb(0x0c, 0x7a, 0x62),
            Color32::from_rgb(0xb0, 0x6d, 0x00),
            Color32::from_rgb(0x6e, 0x36, 0xb5),
            Color32::from_rgb(0xb8, 0x26, 0x33),
            Color32::from_rgb(0x3a, 0x72, 0x16),
        ];
        P[idx % P.len()]
    }
}

pub fn render(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    state: &mut EconDeskState,
    actions: &mut Vec<EconDeskAction>,
) {
    super::panel::panel(ui, theme, "WDI", "WORLD BANK / INDICATOR HISTORY", |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new("INDICATOR")
                    .size(9.5)
                    .strong()
                    .monospace()
                    .color(theme.accent()),
            );
            let prev_ind = state.selected_indicator.clone();
            egui::ComboBox::from_id_salt("econ_indicator_combo")
                .selected_text(&state.selected_indicator)
                .width(260.0)
                .show_ui(ui, |ui| {
                    for ind in &state.indicators {
                        ui.selectable_value(
                            &mut state.selected_indicator,
                            ind.code.clone(),
                            format!("{} · {}", ind.code, ind.name),
                        );
                    }
                });
            if state.selected_indicator != prev_ind {
                actions.push(EconDeskAction::LoadLocal {
                    dataset_id: state.selected_dataset.clone(),
                    countries: state.selected_countries.clone(),
                    indicator: state.selected_indicator.clone(),
                });
            }
        });
        ui.horizontal_wrapped(|ui| {
            for t in SeriesTransform::ALL {
                let active = state.transform == t;
                let btn = egui::Button::new(RichText::new(t.label()).size(9.0).monospace().color(
                    if active {
                        theme.on_accent()
                    } else {
                        theme.text_2()
                    },
                ))
                .fill(if active {
                    theme.accent()
                } else {
                    theme.bar_2()
                })
                .corner_radius(CornerRadius::same(2));
                if ui.add(btn).clicked() {
                    state.transform = t;
                }
            }
        });

        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new("COUNTRIES")
                    .size(9.0)
                    .strong()
                    .monospace()
                    .color(theme.muted()),
            );
            for code in [
                "USA", "IDN", "CHN", "JPN", "DEU", "GBR", "IND", "BRA", "SGP", "KOR",
            ] {
                let selected = state.selected_countries.iter().any(|c| c == code);
                let btn = egui::Button::new(RichText::new(code).size(9.0).monospace().color(
                    if selected {
                        theme.on_accent()
                    } else {
                        theme.text_2()
                    },
                ))
                .fill(if selected {
                    theme.accent()
                } else {
                    theme.bar_2()
                })
                .stroke(Stroke::new(1.0, theme.line()))
                .corner_radius(CornerRadius::same(2));
                if ui.add(btn).clicked() {
                    state.hidden_countries.clear();
                    if selected && state.selected_countries.len() > 1 {
                        state.selected_countries.retain(|c| c != code);
                    } else if !selected {
                        state.selected_countries.push(code.to_string());
                    }
                    actions.push(EconDeskAction::LoadLocal {
                        dataset_id: state.selected_dataset.clone(),
                        countries: state.selected_countries.clone(),
                        indicator: state.selected_indicator.clone(),
                    });
                }
            }
        });
    });

    ui.add_space(6.0);

    let mut grouped: BTreeMap<String, Vec<&Observation>> = BTreeMap::new();
    for o in state.observations.iter() {
        if o.indicator_code == state.selected_indicator
            && state
                .selected_countries
                .iter()
                .any(|c| c.eq_ignore_ascii_case(&o.country_iso3))
        {
            grouped.entry(o.country_iso3.clone()).or_default().push(o);
        }
    }
    for rows in grouped.values_mut() {
        rows.sort_by_key(|o| o.observation_date);
    }

    if grouped.is_empty() {
        Frame::NONE
            .fill(theme.panel())
            .stroke(Stroke::new(1.0, theme.line()))
            .corner_radius(CornerRadius::same(3))
            .inner_margin(Margin::same(16))
            .show(ui, |ui| {
                ui.label(
                    RichText::new("No cached economic observations for the selected indicator.")
                        .size(12.0)
                        .strong()
                        .color(theme.text()),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new(
                        "Click SYNC while connected to your Economic Intelligence backend (intelligence-service / api-gateway). Missing data is never fabricated.",
                    )
                    .size(10.5)
                    .color(theme.muted()),
                );
            });
    } else {
        // Chart card
        Frame::NONE
            .fill(theme.panel())
            .stroke(Stroke::new(1.0, theme.line()))
            .corner_radius(CornerRadius::same(3))
            .inner_margin(Margin::same(10))
            .show(ui, |ui| {
                let width = ui.available_width().max(260.0);
                let chart_h = 260.0_f32;
                let (rect, resp) =
                    ui.allocate_exact_size(egui::vec2(width, chart_h), Sense::hover());
                let p = ui.painter();
                p.rect_filled(rect, CornerRadius::same(2), theme.bar_2());
                let plot = rect.shrink2(egui::vec2(48.0, 20.0));

                let mut transformed: Vec<(String, Vec<(f64, Option<f64>)>, Color32)> = Vec::new();
                let mut x_min = f64::INFINITY;
                let mut x_max = f64::NEG_INFINITY;
                let mut y_min = f64::INFINITY;
                let mut y_max = f64::NEG_INFINITY;

                for (idx, (country, rows)) in grouped.iter().enumerate() {
                    if state.hidden_countries.contains(country) {
                        continue;
                    }
                    let xs: Vec<f64> = rows
                        .iter()
                        .map(|o| o.observation_date.num_days_from_ce_f64())
                        .collect();
                    let raw_vals: Vec<Option<f64>> = rows.iter().map(|o| o.value).collect();
                    let ys: Vec<Option<f64>> = match state.transform {
                        SeriesTransform::Raw => raw_vals,
                        SeriesTransform::YoYPct => yoy_growth(&raw_vals, 1),
                        SeriesTransform::Rebase100 => rebase_index(&raw_vals, 100.0),
                        SeriesTransform::Sma3 => sma(&raw_vals, 3),
                        SeriesTransform::ZScore => z_score(&raw_vals),
                        SeriesTransform::LinearTrend => {
                            let pts: Vec<(f64, f64)> = xs
                                .iter()
                                .copied()
                                .zip(raw_vals.iter().copied())
                                .filter_map(|(x, y)| y.map(|v| (x, v)))
                                .collect();
                            match linear_regression(&pts) {
                                Some(fit) => xs
                                    .iter()
                                    .map(|x| Some(fit.slope * x + fit.intercept))
                                    .collect(),
                                None => vec![None; xs.len()],
                            }
                        }
                    };
                    for (&x, &y) in xs.iter().zip(ys.iter()) {
                        if x < x_min {
                            x_min = x;
                        }
                        if x > x_max {
                            x_max = x;
                        }
                        if let Some(v) = y.filter(|v| v.is_finite()) {
                            if v < y_min {
                                y_min = v;
                            }
                            if v > y_max {
                                y_max = v;
                            }
                        }
                    }
                    let pairs: Vec<(f64, Option<f64>)> = xs.into_iter().zip(ys).collect();
                    transformed.push((country.clone(), pairs, country_color(theme, idx)));
                }

                if x_min.is_finite() && x_max > x_min && y_min.is_finite() && y_max.is_finite() {
                    let y_pad = ((y_max - y_min).abs() * 0.1).max(1e-6);
                    let y0 = y_min - y_pad;
                    let y1 = y_max + y_pad;
                    let to_screen = |x: f64, y: f64| -> Pos2 {
                        let tx = ((x - x_min) / (x_max - x_min)) as f32;
                        let ty = ((y - y0) / (y1 - y0)) as f32;
                        Pos2::new(
                            plot.left() + tx * plot.width(),
                            plot.bottom() - ty * plot.height(),
                        )
                    };

                    // Grid lines
                    for g in 0..=4 {
                        let t = g as f32 / 4.0;
                        let gy = plot.bottom() - t * plot.height();
                        p.line_segment(
                            [Pos2::new(plot.left(), gy), Pos2::new(plot.right(), gy)],
                            Stroke::new(1.0, theme.line()),
                        );
                        let val = y0 + (y1 - y0) * t as f64;
                        p.text(
                            Pos2::new(plot.left() - 6.0, gy),
                            Align2::RIGHT_CENTER,
                            if val.abs() >= 1e12 {
                                format!("{:.1}T", val / 1e12)
                            } else if val.abs() >= 1e9 {
                                format!("{:.1}B", val / 1e9)
                            } else if val.abs() >= 1e6 {
                                format!("{:.1}M", val / 1e6)
                            } else if val.abs() >= 1e4 {
                                format!("{:.1}K", val / 1e3)
                            } else {
                                format!("{val:.1}")
                            },
                            FontId::monospace(9.5),
                            theme.muted(),
                        );
                    }

                    for (x, align) in [(x_min, Align2::LEFT_TOP), (x_max, Align2::RIGHT_TOP)] {
                        if let Some(date) = chrono::NaiveDate::from_num_days_from_ce_opt(x as i32) {
                            p.text(
                                Pos2::new(to_screen(x, y0).x, plot.bottom() + 4.),
                                align,
                                date.to_string(),
                                FontId::monospace(10.),
                                theme.text_2(),
                            );
                        }
                    }
                    // Plot each country segment breaking on missing values (never plots None as 0).
                    for (_, pairs, col) in &transformed {
                        let mut seg: Vec<(f64, f64)> = Vec::new();
                        let flush = |segment: &mut Vec<(f64, f64)>| {
                            if segment.len() >= 2 {
                                let sampled = if segment.len() > 200 {
                                    lttb_downsample(segment, 200)
                                } else {
                                    segment.clone()
                                };
                                let pts: Vec<Pos2> =
                                    sampled.iter().map(|(x, y)| to_screen(*x, *y)).collect();
                                p.add(egui::Shape::line(pts, Stroke::new(1.8, *col)));
                            }
                            segment.clear();
                        };
                        for &(x, y_opt) in pairs {
                            match y_opt.filter(|v| v.is_finite()) {
                                Some(v) => seg.push((x, v)),
                                None => flush(&mut seg),
                            }
                        }
                        flush(&mut seg);
                    }

                    if let Some(pos) = resp.hover_pos() {
                        if plot.contains(pos) {
                            p.line_segment(
                                [
                                    Pos2::new(pos.x, plot.top()),
                                    Pos2::new(pos.x, plot.bottom()),
                                ],
                                Stroke::new(1.0, theme.accent()),
                            );
                        }
                    }
                }

                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    for (country, _, col) in &transformed {
                        ui.label(
                            RichText::new(format!("■ {country}"))
                                .size(9.5)
                                .monospace()
                                .color(*col),
                        );
                    }
                    ui.label(
                        RichText::new(
                            "· Source: World Bank Open Data (CC BY 4.0) · Delayed official stats",
                        )
                        .size(9.0)
                        .color(theme.muted()),
                    );
                });
            });

        ui.add_space(6.0);

        // KPI summary strip
        Frame::NONE
            .fill(theme.panel())
            .stroke(Stroke::new(1.0, theme.line()))
            .corner_radius(CornerRadius::same(3))
            .inner_margin(Margin::same(8))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(16.0, 4.0);
                    for (country, rows) in &grouped {
                        if state.hidden_countries.contains(country) {
                            continue;
                        }
                        let valid = rows.iter().filter_map(|o| {
                            o.value
                                .filter(|v| v.is_finite())
                                .map(|v| (o.observation_date, v))
                        });
                        let vals: Vec<_> = valid.clone().map(|(_, v)| v).collect();
                        let latest = vals.last().copied();
                        let cagr_val = valid.clone().next().zip(valid.last()).and_then(
                            |((from, a), (to, b))| {
                                let years = (to - from).num_days() as f64 / 365.2425;
                                cagr(a, b, years)
                            },
                        );
                        let dd = max_drawdown(&vals);
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new(country)
                                    .size(9.5)
                                    .strong()
                                    .monospace()
                                    .color(theme.accent()),
                            );
                            ui.label(
                                RichText::new(
                                    latest
                                        .map(|v| format!("Raw latest:{v:.2}"))
                                        .unwrap_or_else(|| "Raw latest:N/A".into()),
                                )
                                .size(10.0)
                                .monospace()
                                .color(theme.text()),
                            );
                            ui.label(
                                RichText::new(format!(
                                    "CAGR {} · DD {}",
                                    cagr_val
                                        .map(|v| format!("{v:+.1}%"))
                                        .unwrap_or_else(|| "N/A".into()),
                                    dd.map(|v| format!("{v:.1}%"))
                                        .unwrap_or_else(|| "N/A".into())
                                ))
                                .size(9.0)
                                .monospace()
                                .color(theme.muted()),
                            );
                        });
                    }
                });
            });
    }
}

pub(super) fn sources(ui: &mut egui::Ui, theme: &OrcaTheme, state: &EconDeskState) {
    super::panel::panel(
        ui,
        theme,
        "SRC",
        "DATA PROVIDERS, LICENSES & DELAYS",
        |ui| {
            ui.small(format!(
                "Providers: {} · Datasets: {}",
                state.feed_note(super::Feed::Providers),
                state.feed_note(super::Feed::Datasets)
            ));
            for p in &state.providers {
                ui.horizontal_wrapped(|ui| {
                    let dot_col = if p.enabled
                        && p.configured
                        && p.available
                        && p.last_success_at.is_some()
                        && p.last_error.is_none()
                    {
                        theme.up()
                    } else if p.enabled {
                        theme.warn()
                    } else {
                        theme.muted()
                    };
                    ui.label(RichText::new("●").size(9.0).color(dot_col));
                    ui.label(
                        RichText::new(&p.name)
                            .size(9.5)
                            .strong()
                            .color(theme.text()),
                    );
                    ui.small(state.provider_note(&p.provider_id));
                    ui.label(
                        RichText::new(format!("[{}]", p.license_name))
                            .size(8.5)
                            .monospace()
                            .color(theme.muted()),
                    );
                    ui.label(
                        RichText::new(&p.delay_disclosure)
                            .size(8.5)
                            .color(theme.muted()),
                    );
                });
            }
        },
    );
}

trait DateDaysExt {
    fn num_days_from_ce_f64(&self) -> f64;
}

impl DateDaysExt for chrono::NaiveDate {
    fn num_days_from_ce_f64(&self) -> f64 {
        use chrono::Datelike;
        self.num_days_from_ce() as f64
    }
}
