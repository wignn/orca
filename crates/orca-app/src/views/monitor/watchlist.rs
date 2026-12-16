#![allow(dead_code)]

use std::collections::HashMap;

use egui::{Align, Color32, CornerRadius, Frame, Layout, Margin, Pos2, RichText, Sense, Stroke};
use orca_core::market_ipc::MarketTick;

use super::models::{
    compute_market_movers, group_cross_assets, loaded_market_categories, row_from_tick,
    split_symbol_label, WatchlistRow,
};
use super::render_section_header;
use crate::shell::{format_price, PRIORITY_SYMBOLS};
use crate::theme::OrcaTheme;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WatchlistTab {
    #[default]
    Watchlist,
    CrossAsset,
}

/// Normalizes a price series into unit `[0.0, 1.0]` `(x, y)` coordinates for `egui::Painter`.
/// Flat series emit `y = 0.5`; series with fewer than 2 finite points return empty.
pub fn normalize_sparkline_points(values: &[f64]) -> Vec<(f32, f32)> {
    let finite: Vec<f64> = values.iter().copied().filter(|v| v.is_finite()).collect();
    if finite.len() < 2 {
        return Vec::new();
    }

    let mut min_v = f64::INFINITY;
    let mut max_v = f64::NEG_INFINITY;
    for &v in &finite {
        min_v = min_v.min(v);
        max_v = max_v.max(v);
    }

    let span = max_v - min_v;
    let flat = !span.is_finite() || span.abs() <= f64::EPSILON;
    let denom = (finite.len() - 1) as f32;

    finite
        .into_iter()
        .enumerate()
        .map(|(i, v)| {
            let x = (i as f32 / denom).clamp(0.0, 1.0);
            let y = if flat {
                0.5
            } else {
                (((v - min_v) / span) as f32).clamp(0.0, 1.0)
            };
            (x, y)
        })
        .collect()
}

fn draw_sparkline(ui: &mut egui::Ui, points: &[(f32, f32)], color: Color32, width: f32, height: f32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), Sense::hover());
    if points.len() < 2 {
        return;
    }
    let pad = 1.5;
    let inner_w = (rect.width() - pad * 2.0).max(1.0);
    let inner_h = (rect.height() - pad * 2.0).max(1.0);
    let screen_pts: Vec<Pos2> = points
        .iter()
        .map(|&(nx, ny)| {
            Pos2::new(
                rect.left() + pad + nx * inner_w,
                rect.bottom() - pad - ny * inner_h,
            )
        })
        .collect();
    ui.painter().add(egui::Shape::line(screen_pts, Stroke::new(1.25, color)));
}

fn render_tab_chip(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    label: &str,
    active: bool,
) -> egui::Response {
    let btn = egui::Button::new(
        RichText::new(label)
            .size(10.0)
            .strong()
            .monospace()
            .color(if active {
                theme.on_amber()
            } else {
                theme.text_2()
            }),
    )
    .fill(if active { theme.amber() } else { theme.bar() })
    .stroke(Stroke::new(
        1.0,
        if active { theme.amber() } else { theme.line() },
    ))
    .corner_radius(CornerRadius::same(2));
    ui.add(btn)
}

fn format_pct(pct: Option<f64>) -> String {
    match pct.filter(|v| v.is_finite()) {
        Some(v) => format!("{v:+.2}%"),
        None => "—".to_string(),
    }
}

fn pct_color(theme: &OrcaTheme, pct: Option<f64>) -> Color32 {
    match pct.filter(|v| v.is_finite()) {
        Some(v) if v > 0.0 => theme.up(),
        Some(v) if v < 0.0 => theme.down(),
        _ => theme.muted(),
    }
}

fn render_treasury_footer(ui: &mut egui::Ui, theme: &OrcaTheme, treasury: &WatchlistRow) {
    Frame::NONE
        .fill(theme.bar_2())
        .stroke(Stroke::new(1.0, theme.line_2()))
        .corner_radius(CornerRadius::same(2))
        .inner_margin(Margin::symmetric(6, 4))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(&treasury.symbol)
                        .size(10.5)
                        .strong()
                        .monospace()
                        .color(theme.amber()),
                );
                ui.label(
                    RichText::new("BOND YIELD")
                        .size(9.5)
                        .monospace()
                        .color(theme.muted()),
                );
                if treasury.stale {
                    ui.label(
                        RichText::new("STALE")
                            .size(9.0)
                            .monospace()
                            .color(theme.warn()),
                    );
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(format_pct(treasury.pct_24h))
                            .size(10.5)
                            .monospace()
                            .color(pct_color(theme, treasury.pct_24h)),
                    );
                    ui.label(
                        RichText::new(format!("{:.3}%", treasury.last))
                            .size(11.0)
                            .strong()
                            .monospace()
                            .color(theme.text()),
                    );
                });
            });
        });
}

fn render_watchlist_row(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    row: &WatchlistRow,
    tick: Option<&MarketTick>,
    is_selected: bool,
) -> bool {
    let (base, badge) = split_symbol_label(&row.symbol);
    let last_price = tick
        .map(|t| t.p)
        .filter(|p| p.is_finite() && *p > 0.0)
        .unwrap_or(row.last);
    let pct = tick
        .and_then(|t| t.chg24)
        .filter(|v| v.is_finite())
        .or(row.pct_24h);
    let price_color = match tick.map(|t| t.d) {
        Some(d) if d > 0 => theme.up(),
        Some(d) if d < 0 => theme.down(),
        _ => theme.text(),
    };
    let spark_pts = normalize_sparkline_points(&row.spark);
    let spark_color = pct_color(theme, pct);

    let frame = Frame::NONE
        .fill(if is_selected {
            theme.sel()
        } else {
            Color32::TRANSPARENT
        })
        .inner_margin(Margin::symmetric(6, 4));
    let resp = frame.show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            ui.label(
                RichText::new(base)
                    .size(11.0)
                    .strong()
                    .monospace()
                    .color(if is_selected {
                        theme.amber()
                    } else {
                        theme.text()
                    }),
            );
            if let Some(tag) = badge {
                Frame::NONE
                    .fill(theme.code_bg())
                    .corner_radius(CornerRadius::same(2))
                    .inner_margin(Margin::symmetric(3, 0))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(tag)
                                .size(9.0)
                                .monospace()
                                .color(theme.amber_dim()),
                        );
                    });
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(
                    RichText::new(format_pct(pct))
                        .size(10.5)
                        .monospace()
                        .color(pct_color(theme, pct)),
                );
                ui.label(
                    RichText::new(format_price(last_price))
                        .size(11.0)
                        .monospace()
                        .color(price_color),
                );
                if spark_pts.len() >= 2 {
                    draw_sparkline(ui, &spark_pts, spark_color, 44.0, 14.0);
                }
            });
        });
    });
    resp.response.interact(Sense::click()).clicked()
}

#[allow(clippy::too_many_arguments)]
pub fn render_watchlist_panel(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    tab: &mut WatchlistTab,
    rows: &[WatchlistRow],
    treasury_row: Option<&WatchlistRow>,
    ticks: &HashMap<String, MarketTick>,
    active_symbol: &str,
    ws_connected: bool,
) -> Option<String> {
    let mut clicked_symbol = None;

    Frame::NONE
        .fill(theme.panel())
        .stroke(Stroke::new(1.0, theme.line()))
        .corner_radius(CornerRadius::same(3))
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            render_section_header(
                ui,
                theme,
                "MON",
                "MARKET MONITOR",
                Some(if ws_connected { "LIVE" } else { "OFFLINE" }),
            );
            ui.add_space(6.0);

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if render_tab_chip(ui, theme, "WATCHLIST", *tab == WatchlistTab::Watchlist)
                    .clicked()
                {
                    *tab = WatchlistTab::Watchlist;
                }
                if render_tab_chip(ui, theme, "CROSS-ASSET", *tab == WatchlistTab::CrossAsset)
                    .clicked()
                {
                    *tab = WatchlistTab::CrossAsset;
                }
            });
            ui.add_space(6.0);

            match *tab {
                WatchlistTab::Watchlist => {
                    egui::ScrollArea::vertical()
                        .id_salt("monitor_watchlist_scroll")
                        .max_height(330.0)
                        .show(ui, |ui| {
                            if !rows.is_empty() {
                                for row in rows.iter().take(40) {
                                    let is_selected = row.symbol.eq_ignore_ascii_case(active_symbol);
                                    let tick = ticks.get(&row.symbol);
                                    if render_watchlist_row(ui, theme, row, tick, is_selected) {
                                        clicked_symbol = Some(row.symbol.clone());
                                    }
                                }
                            } else {
                                for &sym in PRIORITY_SYMBOLS {
                                    let is_selected = sym.eq_ignore_ascii_case(active_symbol);
                                    if let Some(tick) = ticks.get(sym) {
                                        if let Some(row) = row_from_tick(tick) {
                                            if render_watchlist_row(
                                                ui,
                                                theme,
                                                &row,
                                                Some(tick),
                                                is_selected,
                                            ) {
                                                clicked_symbol = Some(sym.to_string());
                                            }
                                            continue;
                                        }
                                    }
                                    let (base, badge) = split_symbol_label(sym);
                                    let resp = Frame::NONE
                                        .fill(if is_selected {
                                            theme.sel()
                                        } else {
                                            Color32::TRANSPARENT
                                        })
                                        .inner_margin(Margin::symmetric(6, 4))
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    RichText::new(base)
                                                        .size(11.0)
                                                        .strong()
                                                        .monospace()
                                                        .color(if is_selected {
                                                            theme.amber()
                                                        } else {
                                                            theme.text()
                                                        }),
                                                );
                                                if let Some(tag) = badge {
                                                    ui.label(
                                                        RichText::new(tag)
                                                            .size(9.0)
                                                            .monospace()
                                                            .color(theme.amber_dim()),
                                                    );
                                                }
                                                ui.with_layout(
                                                    Layout::right_to_left(Align::Center),
                                                    |ui| {
                                                        ui.label(
                                                            RichText::new("—")
                                                                .size(11.0)
                                                                .monospace()
                                                                .color(theme.muted()),
                                                        );
                                                    },
                                                );
                                            });
                                        });
                                    if resp.response.interact(Sense::click()).clicked() {
                                        clicked_symbol = Some(sym.to_string());
                                    }
                                }
                            }
                        });

                    if let Some(treasury) = treasury_row {
                        ui.add_space(6.0);
                        render_treasury_footer(ui, theme, treasury);
                    }
                }
                WatchlistTab::CrossAsset => {
                    let groups = group_cross_assets(rows, 5);
                    egui::ScrollArea::vertical()
                        .id_salt("monitor_cross_asset_scroll")
                        .max_height(355.0)
                        .show(ui, |ui| {
                            if groups.is_empty() && treasury_row.is_none() {
                                ui.label(
                                    RichText::new("Waiting for cross-asset quotes…")
                                        .size(11.0)
                                        .monospace()
                                        .color(theme.muted()),
                                );
                                return;
                            }
                            for group in groups {
                                Frame::NONE
                                    .fill(theme.bar_2())
                                    .stroke(Stroke::new(1.0, theme.line_2()))
                                    .corner_radius(CornerRadius::same(2))
                                    .inner_margin(Margin::same(6))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(group.category.to_ascii_uppercase())
                                                    .size(10.0)
                                                    .strong()
                                                    .monospace()
                                                    .color(theme.amber()),
                                            );
                                            ui.with_layout(
                                                Layout::right_to_left(Align::Center),
                                                |ui| {
                                                    ui.label(
                                                        RichText::new(format!("{} SYM", group.total))
                                                            .size(9.5)
                                                            .monospace()
                                                            .color(theme.muted()),
                                                    );
                                                },
                                            );
                                        });
                                        ui.add_space(3.0);
                                        for row in &group.rows {
                                            let is_selected =
                                                row.symbol.eq_ignore_ascii_case(active_symbol);
                                            let tick = ticks.get(&row.symbol);
                                            if render_watchlist_row(ui, theme, row, tick, is_selected)
                                            {
                                                clicked_symbol = Some(row.symbol.clone());
                                            }
                                        }
                                    });
                                ui.add_space(4.0);
                            }

                            if let Some(treasury) = treasury_row {
                                Frame::NONE
                                    .fill(theme.bar_2())
                                    .stroke(Stroke::new(1.0, theme.line_2()))
                                    .corner_radius(CornerRadius::same(2))
                                    .inner_margin(Margin::same(6))
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new("RATES / BONDS")
                                                .size(10.0)
                                                .strong()
                                                .monospace()
                                                .color(theme.amber()),
                                        );
                                        ui.add_space(3.0);
                                        render_treasury_footer(ui, theme, treasury);
                                    });
                            }
                        });
                }
            }
        });

    clicked_symbol
}

pub fn render_market_movers_panel(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    rows: &[WatchlistRow],
    selected_category: &mut String,
    now_ms: i64,
) -> Option<String> {
    let mut clicked_symbol = None;
    let categories = loaded_market_categories(rows);
    if selected_category != "ALL"
        && !categories
            .iter()
            .any(|cat| cat.eq_ignore_ascii_case(selected_category))
    {
        *selected_category = "ALL".to_string();
    }

    let filter = if selected_category == "ALL" {
        None
    } else {
        Some(selected_category.as_str())
    };
    let summary = compute_market_movers(rows, filter, now_ms);

    Frame::NONE
        .fill(theme.panel())
        .stroke(Stroke::new(1.0, theme.line()))
        .corner_radius(CornerRadius::same(3))
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            let breadth_badge = match summary.advancing_pct {
                Some(pct) => format!("ADV {pct:.0}% ({}/{})", summary.advancing, summary.declining),
                None => format!("{} LOADED", summary.loaded),
            };
            render_section_header(ui, theme, "MVR", "MARKET MOVERS", Some(&breadth_badge));
            ui.add_space(5.0);

            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                if render_tab_chip(ui, theme, "ALL", selected_category == "ALL").clicked() {
                    *selected_category = "ALL".to_string();
                }
                for cat in &categories {
                    let is_active = selected_category.eq_ignore_ascii_case(cat);
                    if render_tab_chip(ui, theme, &cat.to_ascii_uppercase(), is_active).clicked() {
                        *selected_category = cat.clone();
                    }
                }
            });
            ui.add_space(6.0);

            if summary.gainers.is_empty() && summary.losers.is_empty() {
                ui.label(
                    RichText::new(if summary.loaded == 0 {
                        "Waiting for market snapshot…"
                    } else {
                        "No active 24h movers in current freshness window"
                    })
                    .size(11.0)
                    .monospace()
                    .color(theme.muted()),
                );
                return;
            }

            ui.columns(2, |cols| {
                cols[0].vertical(|ui| {
                    ui.label(
                        RichText::new("TOP GAINERS")
                            .size(10.0)
                            .strong()
                            .monospace()
                            .color(theme.up()),
                    );
                    ui.add_space(3.0);
                    if summary.gainers.is_empty() {
                        ui.label(RichText::new("—").size(10.5).color(theme.muted()));
                    } else {
                        for row in &summary.gainers {
                            let (base, _) = split_symbol_label(&row.symbol);
                            let resp = Frame::NONE
                                .fill(theme.bar_2())
                                .inner_margin(Margin::symmetric(5, 3))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(base)
                                                .size(10.5)
                                                .strong()
                                                .monospace()
                                                .color(theme.text()),
                                        );
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                ui.label(
                                                    RichText::new(format!("{:+.2}%", row.change_pct))
                                                        .size(10.5)
                                                        .monospace()
                                                        .color(theme.up()),
                                                );
                                                ui.label(
                                                    RichText::new(format_price(row.last))
                                                        .size(10.0)
                                                        .monospace()
                                                        .color(theme.muted()),
                                                );
                                            },
                                        );
                                    });
                                });
                            if resp.response.interact(Sense::click()).clicked() {
                                clicked_symbol = Some(row.symbol.clone());
                            }
                            ui.add_space(2.0);
                        }
                    }
                });

                cols[1].vertical(|ui| {
                    ui.label(
                        RichText::new("TOP LOSERS")
                            .size(10.0)
                            .strong()
                            .monospace()
                            .color(theme.down()),
                    );
                    ui.add_space(3.0);
                    if summary.losers.is_empty() {
                        ui.label(RichText::new("—").size(10.5).color(theme.muted()));
                    } else {
                        for row in &summary.losers {
                            let (base, _) = split_symbol_label(&row.symbol);
                            let resp = Frame::NONE
                                .fill(theme.bar_2())
                                .inner_margin(Margin::symmetric(5, 3))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(base)
                                                .size(10.5)
                                                .strong()
                                                .monospace()
                                                .color(theme.text()),
                                        );
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                ui.label(
                                                    RichText::new(format!("{:+.2}%", row.change_pct))
                                                        .size(10.5)
                                                        .monospace()
                                                        .color(theme.down()),
                                                );
                                                ui.label(
                                                    RichText::new(format_price(row.last))
                                                        .size(10.0)
                                                        .monospace()
                                                        .color(theme.muted()),
                                                );
                                            },
                                        );
                                    });
                                });
                            if resp.response.interact(Sense::click()).clicked() {
                                clicked_symbol = Some(row.symbol.clone());
                            }
                            ui.add_space(2.0);
                        }
                    }
                });
            });
        });

    clicked_symbol
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_sparkline_points_handles_flat_empty_and_non_finite_series() {
        assert!(normalize_sparkline_points(&[]).is_empty());
        assert!(normalize_sparkline_points(&[100.0]).is_empty());
        assert!(normalize_sparkline_points(&[100.0, f64::NAN, f64::INFINITY]).is_empty());

        let flat = normalize_sparkline_points(&[42.5, 42.5, 42.5, 42.5]);
        assert_eq!(flat.len(), 4);
        for (idx, &(x, y)) in flat.iter().enumerate() {
            let expected_x = idx as f32 / 3.0;
            assert!((x - expected_x).abs() < 1e-6);
            assert!((y - 0.5).abs() < 1e-6);
        }

        let rising = normalize_sparkline_points(&[10.0, f64::NAN, 15.0, 20.0]);
        assert_eq!(rising.len(), 3);
        assert!((rising[0].0 - 0.0).abs() < 1e-6);
        assert!((rising[0].1 - 0.0).abs() < 1e-6);
        assert!((rising[1].0 - 0.5).abs() < 1e-6);
        assert!((rising[1].1 - 0.5).abs() < 1e-6);
        assert!((rising[2].0 - 1.0).abs() < 1e-6);
        assert!((rising[2].1 - 1.0).abs() < 1e-6);
    }
}
