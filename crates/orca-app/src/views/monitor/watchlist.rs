use std::collections::HashMap;

use egui::{Align, Color32, CornerRadius, Frame, Layout, Margin, Pos2, Rect, RichText, Sense, Stroke};
use orca_core::market_ipc::MarketTick;

use super::models::{
    compute_market_movers, group_cross_assets, loaded_market_categories, row_from_tick,
    split_symbol_label, WatchlistRow,
};
use super::render_monitor_panel;
use crate::shell::{format_price, PRIORITY_SYMBOLS};
use crate::theme::OrcaTheme;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WatchlistTab {
    #[default]
    Watchlist,
    CrossAsset,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WatchlistPanelAction {
    SelectSymbol(String),
    OpenUniverse,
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

fn render_treasury_row(ui: &mut egui::Ui, theme: &OrcaTheme, treasury: &WatchlistRow) {
    Frame::NONE
        .fill(theme.bar_2())
        .inner_margin(Margin::symmetric(8, 4))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(
                        RichText::new(&treasury.symbol)
                            .size(11.0)
                            .strong()
                            .monospace()
                            .color(theme.accent()),
                    );
                    ui.label(
                        RichText::new(if treasury.stale {
                            "US 10-Year Yield · STALE"
                        } else {
                            "US 10-Year Yield · Snapshot"
                        })
                        .size(9.5)
                        .color(theme.muted()),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(format_pct(treasury.pct_24h))
                            .size(10.0)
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

fn render_market_badge(ui: &mut egui::Ui, theme: &OrcaTheme, tag: &str) {
    let is_perp = tag.eq_ignore_ascii_case("PERP");
    let (fg, bg, border) = if is_perp {
        (
            theme.badge_perp_fg(),
            theme.badge_perp_bg(),
            theme.badge_perp_border(),
        )
    } else {
        (
            theme.badge_spot_fg(),
            theme.badge_spot_bg(),
            theme.badge_spot_border(),
        )
    };
    Frame::NONE
        .fill(bg)
        .stroke(Stroke::new(1.0, border))
        .corner_radius(CornerRadius::same(2))
        .inner_margin(Margin::symmetric(4, 1))
        .show(ui, |ui| {
            ui.label(
                RichText::new(tag)
                    .size(9.0)
                    .strong()
                    .monospace()
                    .color(fg),
            );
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

    let row_w = ui.available_width().max(60.0);
    let row_h = 22.0;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(row_w, row_h), Sense::click());

    if is_selected {
        ui.painter().rect_filled(rect, CornerRadius::ZERO, theme.sel());
        ui.painter().rect_filled(
            Rect::from_min_size(rect.min, egui::vec2(3.0, rect.height())),
            CornerRadius::ZERO,
            theme.accent(),
        );
    } else if resp.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::ZERO, theme.bar());
    }
    ui.painter().line_segment(
        [
            Pos2::new(rect.left(), rect.bottom()),
            Pos2::new(rect.right(), rect.bottom()),
        ],
        Stroke::new(0.8, theme.line_2()),
    );

    let inner = rect.shrink2(egui::vec2(6.0, 2.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.label(
                RichText::new(base)
                    .size(10.5)
                    .strong()
                    .monospace()
                    .color(theme.accent()),
            );
            if let Some(tag) = badge {
                render_market_badge(ui, theme, tag);
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                draw_sparkline(ui, &spark_pts, spark_color, 40.0, 14.0);
                ui.label(
                    RichText::new(format!("{:>7}", format_pct(pct)))
                        .size(10.5)
                        .monospace()
                        .color(pct_color(theme, pct)),
                );
                ui.label(
                    RichText::new(format_price(last_price))
                        .size(10.5)
                        .monospace()
                        .color(price_color),
                );
            });
        });
    });

    resp.clicked()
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
    width: f32,
    height: f32,
) -> Option<WatchlistPanelAction> {
    let mut state_bundle = (tab, None::<WatchlistPanelAction>);

    let (hdr_act, body_act) = render_monitor_panel(
        ui,
        theme,
        width,
        height,
        "MON",
        true,
        false,
        24.0,
        &mut state_bundle,
        |ui, (tab, _)| {
            let mut act = None;
            let title = if **tab == WatchlistTab::Watchlist {
                "WATCHLIST"
            } else {
                "CROSS-ASSET MONITOR"
            };
            ui.label(RichText::new(title).size(11.0).strong().color(theme.text()));

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                let univ_btn = egui::Button::new(
                    RichText::new("UNIV")
                        .size(9.5)
                        .strong()
                        .monospace()
                        .color(theme.accent()),
                )
                .fill(theme.panel())
                .stroke(Stroke::new(1.0, theme.line()))
                .corner_radius(CornerRadius::ZERO);
                if ui.add(univ_btn).clicked() {
                    act = Some(WatchlistPanelAction::OpenUniverse);
                }

                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if ws_connected {
                        let (dot, _) =
                            ui.allocate_exact_size(egui::vec2(6.0, 6.0), Sense::hover());
                        ui.painter().rect_filled(dot, CornerRadius::ZERO, theme.up());
                    }
                    ui.label(
                        RichText::new(if ws_connected { "LIVE" } else { "OFFLINE" })
                            .size(10.0)
                            .monospace()
                            .color(if ws_connected {
                                theme.up()
                            } else {
                                theme.muted()
                            }),
                    );
                });
            });
            act
        },
        |ui, (tab, _), body_h| {
            let mut body_act = None;
            let body_w = ui.available_width().max(60.0);

            // Flush .market-panel-tabs strip (Watchlist | Cross-Asset)
            let tab_h = 25.0;
            let (tabs_rect, _) =
                ui.allocate_exact_size(egui::vec2(body_w, tab_h), Sense::hover());
            let half_w = body_w * 0.5;
            for (idx, (variant, label)) in [
                (WatchlistTab::Watchlist, "Watchlist"),
                (WatchlistTab::CrossAsset, "Cross-Asset"),
            ]
            .into_iter()
            .enumerate()
            {
                let x = tabs_rect.left() + idx as f32 * half_w;
                let r = Rect::from_min_size(Pos2::new(x, tabs_rect.top()), egui::vec2(half_w, tab_h));
                let active = **tab == variant;
                let resp = ui.interact(
                    r,
                    ui.scope_id().with(("mon_tab", idx)),
                    Sense::click(),
                );
                let fill = if active { theme.sel() } else { theme.bg() };
                ui.painter().rect_filled(r, CornerRadius::ZERO, fill);
                if active {
                    ui.painter().rect_filled(
                        Rect::from_min_size(
                            Pos2::new(r.left(), r.bottom() - 2.0),
                            egui::vec2(r.width(), 2.0),
                        ),
                        CornerRadius::ZERO,
                        theme.accent(),
                    );
                }
                ui.painter().text(
                    r.center(),
                    egui::Align2::CENTER_CENTER,
                    label,
                    egui::FontId::monospace(10.5),
                    if active { theme.accent() } else { theme.text_2() },
                );
                if resp.clicked() {
                    **tab = variant;
                }
            }
            ui.painter().line_segment(
                [
                    Pos2::new(tabs_rect.left(), tabs_rect.bottom()),
                    Pos2::new(tabs_rect.right(), tabs_rect.bottom()),
                ],
                Stroke::new(1.0, theme.line()),
            );

            match **tab {
                WatchlistTab::Watchlist => {
                    // Sticky table header: SYM | LAST | 24H | SPARK
                    let col_hdr_h = 20.0;
                    let (hdr_rect, _) =
                        ui.allocate_exact_size(egui::vec2(body_w, col_hdr_h), Sense::hover());
                    ui.painter()
                        .rect_filled(hdr_rect, CornerRadius::ZERO, theme.bar_2());
                    ui.painter().line_segment(
                        [
                            Pos2::new(hdr_rect.left(), hdr_rect.bottom()),
                            Pos2::new(hdr_rect.right(), hdr_rect.bottom()),
                        ],
                        Stroke::new(1.0, theme.line()),
                    );
                    ui.scope_builder(egui::UiBuilder::new().max_rect(hdr_rect.shrink2(egui::vec2(6.0, 2.0))), |ui| {
                        ui.horizontal_centered(|ui| {
                            ui.label(
                                RichText::new("SYM")
                                    .size(10.0)
                                    .strong()
                                    .color(theme.accent_dim()),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 12.0;
                                ui.label(
                                    RichText::new("SPARK")
                                        .size(10.0)
                                        .strong()
                                        .color(theme.accent_dim()),
                                );
                                ui.label(
                                    RichText::new("24H")
                                        .size(10.0)
                                        .strong()
                                        .color(theme.accent_dim()),
                                );
                                ui.label(
                                    RichText::new("LAST")
                                        .size(10.0)
                                        .strong()
                                        .color(theme.accent_dim()),
                                );
                            });
                        });
                    });

                    let scroll_h = (body_h - tab_h - col_hdr_h).max(40.0);
                    egui::ScrollArea::vertical()
                        .id_salt("monitor_watchlist_scroll")
                        .max_height(scroll_h)
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            if !rows.is_empty() {
                                for row in rows.iter().take(60) {
                                    let is_selected = row.symbol.eq_ignore_ascii_case(active_symbol);
                                    let tick = ticks.get(&row.symbol);
                                    if render_watchlist_row(ui, theme, row, tick, is_selected) {
                                        body_act = Some(WatchlistPanelAction::SelectSymbol(row.symbol.clone()));
                                    }
                                }
                            } else {
                                for &sym in PRIORITY_SYMBOLS {
                                    let is_selected = sym.eq_ignore_ascii_case(active_symbol);
                                    if let Some(tick) = ticks.get(sym) {
                                        if let Some(row) = row_from_tick(tick) {
                                            if render_watchlist_row(ui, theme, &row, Some(tick), is_selected) {
                                                body_act = Some(WatchlistPanelAction::SelectSymbol(sym.to_string()));
                                            }
                                            continue;
                                        }
                                    }
                                    let placeholder = WatchlistRow {
                                        symbol: sym.to_string(),
                                        name: sym.to_string(),
                                        category: "PRIORITY".to_string(),
                                        last: f64::NAN,
                                        bid: None,
                                        ask: None,
                                        pct_24h: None,
                                        change_basis: None,
                                        high_24h: None,
                                        low_24h: None,
                                        volume_24h: None,
                                        spark: Vec::new(),
                                        source: None,
                                        received_at_ms: None,
                                        stale: false,
                                    };
                                    if render_watchlist_row(ui, theme, &placeholder, None, is_selected) {
                                        body_act = Some(WatchlistPanelAction::SelectSymbol(sym.to_string()));
                                    }
                                }
                            }
                        });
                }
                WatchlistTab::CrossAsset => {
                    let groups = group_cross_assets(rows, 3);
                    let scroll_h = (body_h - tab_h).max(40.0);
                    egui::ScrollArea::vertical()
                        .id_salt("monitor_cross_asset_scroll")
                        .max_height(scroll_h)
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            Frame::NONE
                                .inner_margin(Margin::symmetric(8, 5))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new("Up to 3 received instruments per catalog category.")
                                            .size(9.5)
                                            .monospace()
                                            .color(theme.text_2()),
                                    );
                                });
                            if groups.is_empty() && treasury_row.is_none() {
                                Frame::NONE
                                    .inner_margin(Margin::same(8))
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new("No snapshots loaded. Select Watchlist to return.")
                                                .size(10.0)
                                                .monospace()
                                                .color(theme.muted()),
                                        );
                                    });
                                return;
                            }
                            let mut has_bonds_group = false;
                            for group in groups {
                                let is_bonds = group.category.eq_ignore_ascii_case("bonds");
                                if is_bonds {
                                    has_bonds_group = true;
                                }
                                Frame::NONE
                                    .fill(theme.bar())
                                    .inner_margin(Margin::symmetric(8, 4))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(group.category.to_ascii_uppercase())
                                                    .size(10.5)
                                                    .strong()
                                                    .monospace()
                                                    .color(theme.accent()),
                                            );
                                            ui.with_layout(
                                                Layout::right_to_left(Align::Center),
                                                |ui| {
                                                    ui.label(
                                                        RichText::new(format!(
                                                            "{} / {} received",
                                                            group.rows.len(),
                                                            group.total
                                                        ))
                                                        .size(9.0)
                                                        .monospace()
                                                        .color(theme.text_2()),
                                                    );
                                                },
                                            );
                                        });
                                    });
                                for row in &group.rows {
                                    let is_selected = row.symbol.eq_ignore_ascii_case(active_symbol);
                                    let tick = ticks.get(&row.symbol);
                                    if render_watchlist_row(ui, theme, row, tick, is_selected) {
                                        body_act = Some(WatchlistPanelAction::SelectSymbol(row.symbol.clone()));
                                    }
                                }
                                if is_bonds {
                                    if let Some(treasury) = treasury_row {
                                        render_treasury_row(ui, theme, treasury);
                                    }
                                }
                            }
                            if !has_bonds_group {
                                if let Some(treasury) = treasury_row {
                                    Frame::NONE
                                        .fill(theme.bar())
                                        .inner_margin(Margin::symmetric(8, 4))
                                        .show(ui, |ui| {
                                            ui.label(
                                                RichText::new("BONDS · +1 YIELD")
                                                    .size(10.5)
                                                    .strong()
                                                    .monospace()
                                                    .color(theme.accent()),
                                            );
                                        });
                                    render_treasury_row(ui, theme, treasury);
                                }
                            }
                        });
                }
            }
            body_act
        },
    );

    body_act.or(hdr_act)
}

#[allow(clippy::too_many_arguments)]
pub fn render_market_movers_panel(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    rows: &[WatchlistRow],
    selected_category: &mut String,
    now_ms: i64,
    width: f32,
    height: f32,
) -> Option<String> {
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

    let (_, clicked_symbol) = render_monitor_panel(
        ui,
        theme,
        width,
        height,
        "MOVE",
        false,
        false,
        28.0,
        selected_category,
        |ui, _| {
            ui.label(
                RichText::new("MARKET MOVERS")
                    .size(11.5)
                    .strong()
                    .color(theme.text_2()),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let basis_txt = if summary.valid == 0 {
                    "Prices only · Loaded universe"
                } else {
                    "Provider 24h · Loaded universe"
                };
                ui.label(
                    RichText::new(basis_txt)
                        .size(10.0)
                        .monospace()
                        .color(theme.muted()),
                );
            });
        },
        |ui, selected_category, body_h| {
            let mut picked = None;
            let body_w = ui.available_width().max(60.0);

            // Movers toolbar
            let bar_h = 28.0;
            Frame::NONE
                .inner_margin(Margin::symmetric(8, 3))
                .show(ui, |ui| {
                    ui.set_min_height(bar_h - 6.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        ui.label(RichText::new("Category").size(10.0).color(theme.muted()));
                        let selected_lbl = if selected_category == "ALL" {
                            "All Categories".to_string()
                        } else {
                            selected_category.to_ascii_uppercase()
                        };
                        egui::ComboBox::from_id_salt("f1_movers_category_combo")
                            .selected_text(RichText::new(selected_lbl).size(10.5).monospace())
                            .width(120.0)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    selected_category,
                                    "ALL".to_string(),
                                    "All Categories",
                                );
                                for cat in &categories {
                                    ui.selectable_value(
                                        selected_category,
                                        cat.clone(),
                                        cat.to_ascii_uppercase(),
                                    );
                                }
                            });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!(
                                    "{} valid / {} loaded",
                                    summary.valid, summary.loaded
                                ))
                                .size(10.0)
                                .monospace()
                                .color(theme.muted()),
                            );
                        });
                    });
                });

            let footer_h = 22.0;
            let tables_h = (body_h - bar_h - footer_h - 4.0).max(60.0);

            if summary.valid == 0 {
                egui::ScrollArea::vertical()
                    .id_salt("f1_movers_fallback_scroll")
                    .max_height(tables_h)
                    .show(ui, |ui| {
                        if summary.prices.is_empty() {
                            Frame::NONE.inner_margin(Margin::same(10)).show(ui, |ui| {
                                ui.label(
                                    RichText::new("No loaded prices for this category.")
                                        .size(10.0)
                                        .monospace()
                                        .color(theme.muted()),
                                );
                            });
                        } else {
                            for row in summary.prices.iter().take(20) {
                                let (base, _) = split_symbol_label(&row.symbol);
                                let resp = Frame::NONE
                                    .inner_margin(Margin::symmetric(8, 3))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(base)
                                                    .size(10.0)
                                                    .strong()
                                                    .monospace()
                                                    .color(theme.accent()),
                                            );
                                            ui.with_layout(
                                                Layout::right_to_left(Align::Center),
                                                |ui| {
                                                    ui.label(
                                                        RichText::new("—")
                                                            .size(10.0)
                                                            .monospace()
                                                            .color(theme.muted()),
                                                    );
                                                    ui.label(
                                                        RichText::new(format_price(row.last))
                                                            .size(10.0)
                                                            .monospace()
                                                            .color(theme.text()),
                                                    );
                                                },
                                            );
                                        });
                                    })
                                    .response
                                    .interact(Sense::click());
                                if resp.clicked() {
                                    picked = Some(row.symbol.clone());
                                }
                            }
                        }
                    });
            } else {
                let (split_rect, _) =
                    ui.allocate_exact_size(egui::vec2(body_w, tables_h), Sense::hover());
                let mid_x = split_rect.center().x;
                ui.painter().line_segment(
                    [
                        Pos2::new(mid_x, split_rect.top()),
                        Pos2::new(mid_x, split_rect.bottom()),
                    ],
                    Stroke::new(1.0, theme.line()),
                );

                let left_rect = Rect::from_min_max(split_rect.min, Pos2::new(mid_x - 1.0, split_rect.bottom()));
                let right_rect = Rect::from_min_max(Pos2::new(mid_x + 1.0, split_rect.top()), split_rect.max);

                for (col_idx, (rect, heading, rows_slice, tone_color)) in [
                    (left_rect, "Top gainers", summary.gainers.as_slice(), theme.up()),
                    (right_rect, "Top decliners", summary.losers.as_slice(), theme.down()),
                ]
                .into_iter()
                .enumerate()
                {
                    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                        Frame::NONE
                            .fill(theme.bar_2())
                            .inner_margin(Margin::symmetric(8, 4))
                            .show(ui, |ui| {
                                ui.set_min_width((rect.width() - 16.0).max(60.0));
                                ui.label(
                                    RichText::new(heading)
                                        .size(11.0)
                                        .strong()
                                        .color(theme.text_2()),
                                );
                            });
                        egui::ScrollArea::vertical()
                            .id_salt(("f1_movers_side", col_idx))
                            .max_height((rect.height() - 24.0).max(30.0))
                            .show(ui, |ui| {
                                if rows_slice.is_empty() {
                                    Frame::NONE.inner_margin(Margin::same(8)).show(ui, |ui| {
                                        ui.label(
                                            RichText::new(format!(
                                                "No {} instruments.",
                                                if col_idx == 0 { "advancing" } else { "declining" }
                                            ))
                                            .size(10.0)
                                            .color(theme.muted()),
                                        );
                                    });
                                    return;
                                }
                                for row in rows_slice {
                                    let (base, _) = split_symbol_label(&row.symbol);
                                    let r_resp = Frame::NONE
                                        .inner_margin(Margin::symmetric(8, 3))
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    RichText::new(base)
                                                        .size(10.0)
                                                        .strong()
                                                        .monospace()
                                                        .color(theme.accent()),
                                                );
                                                ui.with_layout(
                                                    Layout::right_to_left(Align::Center),
                                                    |ui| {
                                                        ui.label(
                                                            RichText::new(format!(
                                                                "{:+.2}%",
                                                                row.change_pct
                                                            ))
                                                            .size(10.0)
                                                            .monospace()
                                                            .color(tone_color),
                                                        );
                                                        ui.label(
                                                            RichText::new(format_price(row.last))
                                                                .size(10.0)
                                                                .monospace()
                                                                .color(theme.text_2()),
                                                        );
                                                    },
                                                );
                                            });
                                        })
                                        .response
                                        .interact(Sense::click());
                                    if r_resp.clicked() {
                                        picked = Some(row.symbol.clone());
                                    }
                                }
                            });
                    });
                }
            }

            // Coverage footer
            Frame::NONE
                .inner_margin(Margin::symmetric(8, 3))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "Snapshot · {} missing change · {} stale",
                                summary.missing, summary.stale
                            ))
                            .size(9.0)
                            .monospace()
                            .color(theme.muted()),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                RichText::new("5m receipt limit")
                                    .size(9.0)
                                    .monospace()
                                    .color(theme.muted()),
                            );
                        });
                    });
                });

            picked
        },
    );

    clicked_symbol
}

#[allow(clippy::too_many_arguments)]
pub fn render_market_breadth_panel(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    rows: &[WatchlistRow],
    selected_category: &str,
    now_ms: i64,
    width: f32,
    height: f32,
) {
    let filter = if selected_category.eq_ignore_ascii_case("ALL") || selected_category.is_empty() {
        None
    } else {
        Some(selected_category)
    };
    let summary = compute_market_movers(rows, filter, now_ms);
    let cat_title = if selected_category.eq_ignore_ascii_case("ALL") || selected_category.is_empty() {
        "All Categories".to_string()
    } else {
        selected_category.to_ascii_uppercase()
    };

    let mut dummy = ();
    render_monitor_panel(
        ui,
        theme,
        width,
        height,
        "BRDT",
        false,
        false,
        28.0,
        &mut dummy,
        |ui, _| {
            ui.label(
                RichText::new("MARKET BREADTH")
                    .size(11.5)
                    .strong()
                    .color(theme.text_2()),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(if summary.valid == 0 {
                        "No change data"
                    } else {
                        "Provider 24h"
                    })
                    .size(10.0)
                    .monospace()
                    .color(theme.muted()),
                );
            });
        },
        |ui, _, _body_h| {
            Frame::NONE
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(&cat_title)
                                .size(11.0)
                                .strong()
                                .color(theme.text()),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                RichText::new("Loaded universe")
                                    .size(9.5)
                                    .color(theme.muted()),
                            );
                        });
                    });

                    ui.add_space(6.0);

                    for (dot_color, label, val_opt) in [
                        (
                            theme.up(),
                            "Advancing",
                            (summary.valid > 0).then_some(summary.advancing),
                        ),
                        (
                            theme.down(),
                            "Declining",
                            (summary.valid > 0).then_some(summary.declining),
                        ),
                        (
                            theme.muted(),
                            "Unchanged",
                            (summary.valid > 0).then_some(summary.unchanged),
                        ),
                    ] {
                        let row_w = ui.available_width().max(80.0);
                        let (r, _) = ui.allocate_exact_size(egui::vec2(row_w, 22.0), Sense::hover());
                        ui.painter().line_segment(
                            [Pos2::new(r.left(), r.bottom()), Pos2::new(r.right(), r.bottom())],
                            Stroke::new(1.0, theme.line_2()),
                        );
                        ui.scope_builder(egui::UiBuilder::new().max_rect(r), |ui| {
                            ui.horizontal_centered(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                let (sq, _) = ui.allocate_exact_size(egui::vec2(5.0, 5.0), Sense::hover());
                                ui.painter().rect_filled(sq, CornerRadius::ZERO, dot_color);
                                ui.label(RichText::new(label).size(10.5).color(theme.text_2()));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let txt = val_opt.map(|n| n.to_string()).unwrap_or_else(|| "—".into());
                                    let val_col = if val_opt.is_some() { dot_color } else { theme.muted() };
                                    ui.label(
                                        RichText::new(txt)
                                            .size(12.5)
                                            .strong()
                                            .monospace()
                                            .color(val_col),
                                    );
                                });
                            });
                        });
                    }

                    ui.add_space(8.0);

                    let bar_w = ui.available_width().max(80.0);
                    let (bar_rect, _) = ui.allocate_exact_size(egui::vec2(bar_w, 5.0), Sense::hover());
                    ui.painter().rect_filled(bar_rect, CornerRadius::ZERO, theme.bar());
                    if summary.valid > 0 {
                        let tot = summary.valid as f32;
                        let up_w = bar_rect.width() * (summary.advancing as f32 / tot);
                        let dn_w = bar_rect.width() * (summary.declining as f32 / tot);
                        let fl_w = (bar_rect.width() - up_w - dn_w).max(0.0);
                        ui.painter().rect_filled(
                            Rect::from_min_size(bar_rect.min, egui::vec2(up_w, 5.0)),
                            CornerRadius::ZERO,
                            theme.up(),
                        );
                        ui.painter().rect_filled(
                            Rect::from_min_size(Pos2::new(bar_rect.left() + up_w, bar_rect.top()), egui::vec2(dn_w, 5.0)),
                            CornerRadius::ZERO,
                            theme.down(),
                        );
                        ui.painter().rect_filled(
                            Rect::from_min_size(Pos2::new(bar_rect.left() + up_w + dn_w, bar_rect.top()), egui::vec2(fl_w, 5.0)),
                            CornerRadius::ZERO,
                            theme.muted(),
                        );
                    }

                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let ratio_txt = summary
                            .advancing_pct
                            .map(|p| format!("{p:.0}%"))
                            .unwrap_or_else(|| "—".to_string());
                        ui.label(
                            RichText::new(ratio_txt)
                                .size(24.0)
                                .strong()
                                .monospace()
                                .color(theme.text()),
                        );
                        ui.label(
                            RichText::new("advancing")
                                .size(10.0)
                                .color(theme.muted()),
                        );
                    });

                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(format!(
                            "{} valid / {} loaded · {}",
                            summary.valid,
                            summary.loaded,
                            if summary.valid == 0 {
                                "Prices loaded; change unavailable"
                            } else {
                                "Provider 24h"
                            }
                        ))
                        .size(9.5)
                        .monospace()
                        .color(theme.muted()),
                    );
                });
        },
    );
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
