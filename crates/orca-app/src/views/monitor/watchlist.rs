use std::collections::HashMap;

use egui::{
    Align, Color32, CornerRadius, Frame, Layout, Margin, Pos2, Rect, RichText, Sense, Stroke,
};
use orca_core::{daily_change::pct_change_from_baseline, market_ipc::MarketTick};

use super::models::{
    compute_market_movers, group_cross_assets, loaded_market_categories, row_from_tick,
    split_symbol_label, WatchlistRow,
};
use super::{render_monitor_panel, DailyChangeCacheEntry, DAILY_CHANGE_BASIS};
use crate::shell::{format_price, PRIORITY_SYMBOLS};
use crate::theme::OrcaTheme;
use crate::views::watchlist_groups::{WatchlistGroupsState, GROUP_ALL_ID, GROUP_FAVORITES_ID};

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
    GroupsChanged,
}

#[derive(Debug, Clone)]
enum RowContextOp {
    ToggleFavorite(String),
    AddToGroup {
        group_id: String,
        symbol: String,
    },
    RemoveFromGroup {
        group_id: String,
        symbol: String,
    },
    MoveInGroup {
        group_id: String,
        symbol: String,
        delta: isize,
    },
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

#[derive(Debug, Clone, Copy, PartialEq)]
struct WatchlistColumns {
    sym: Rect,
    last: Rect,
    pct: Rect,
    spark: Rect,
}

fn watchlist_column_rects(inner: Rect) -> WatchlistColumns {
    let spark_w = 32.0_f32;
    let pct_w = 46.0_f32;
    let gap = 3.0_f32;
    let last_w = if inner.width() >= 245.0 {
        58.0
    } else if inner.width() >= 220.0 {
        54.0
    } else {
        48.0
    };

    let spark_left = (inner.right() - spark_w).max(inner.left());
    let spark = Rect::from_min_max(Pos2::new(spark_left, inner.top()), inner.max);

    let pct_right = (spark.left() - gap).max(inner.left());
    let pct_left = (pct_right - pct_w).max(inner.left());
    let pct = Rect::from_min_max(
        Pos2::new(pct_left, inner.top()),
        Pos2::new(pct_right, inner.bottom()),
    );

    let last_right = (pct.left() - gap).max(inner.left());
    let last_left = (last_right - last_w).max(inner.left());
    let last = Rect::from_min_max(
        Pos2::new(last_left, inner.top()),
        Pos2::new(last_right, inner.bottom()),
    );

    let sym_right = (last.left() - gap)
        .max(inner.left() + 30.0)
        .min(inner.right());
    let sym = Rect::from_min_max(inner.min, Pos2::new(sym_right, inner.bottom()));

    WatchlistColumns {
        sym,
        last,
        pct,
        spark,
    }
}

fn draw_sparkline_in_rect(
    ui: &mut egui::Ui,
    rect: Rect,
    points: &[(f32, f32)],
    color: Color32,
    muted_color: Color32,
) {
    if points.len() < 2 {
        ui.painter().text(
            Pos2::new(rect.right() - 2.0, rect.center().y),
            egui::Align2::RIGHT_CENTER,
            "—",
            egui::FontId::monospace(10.0),
            muted_color,
        );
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
    ui.painter()
        .add(egui::Shape::line(screen_pts, Stroke::new(1.25, color)));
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
        .inner_margin(Margin::symmetric(3, 0))
        .show(ui, |ui| {
            ui.label(RichText::new(tag).size(8.0).strong().monospace().color(fg));
        });
}

fn render_watchlist_row(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    row: &WatchlistRow,
    daily_entry: Option<&DailyChangeCacheEntry>,
    tick: Option<&MarketTick>,
    is_selected: bool,
    is_favorite: bool,
    groups: Option<&WatchlistGroupsState>,
    menu_op: &mut Option<RowContextOp>,
) -> bool {
    let (base, badge) = split_symbol_label(&row.symbol);
    let last_price = tick
        .map(|t| t.p)
        .filter(|p| p.is_finite() && *p > 0.0)
        .unwrap_or(row.last);
    let pct = tick
        .and_then(|t| t.chg24)
        .filter(|v| v.is_finite())
        .or_else(|| {
            (row.change_basis.as_deref() != Some(DAILY_CHANGE_BASIS))
                .then_some(row.pct_24h)
                .flatten()
                .filter(|v| v.is_finite())
        })
        .or_else(|| {
            daily_entry
                .and_then(|e| e.baseline_close)
                .and_then(|base| pct_change_from_baseline(last_price, base))
        })
        .or_else(|| row.pct_24h.filter(|v| v.is_finite()));
    let price_color = match tick.map(|t| t.d) {
        Some(d) if d > 0 => theme.up(),
        Some(d) if d < 0 => theme.down(),
        _ => theme.text(),
    };
    let spark_slice: &[f64] = if row.spark.len() >= 2 {
        &row.spark
    } else if let Some(entry) = daily_entry.filter(|e| e.spark_closes.len() >= 2) {
        &entry.spark_closes
    } else {
        &[]
    };
    let spark_pts = normalize_sparkline_points(spark_slice);
    let spark_color = if pct.is_some() {
        pct_color(theme, pct)
    } else if spark_slice.len() >= 2 {
        if spark_slice.last() >= spark_slice.first() {
            theme.up()
        } else {
            theme.down()
        }
    } else {
        theme.muted()
    };

    let row_w = ui.available_width().max(60.0);
    let row_h = 22.0;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(row_w, row_h), Sense::click());

    if is_selected {
        ui.painter()
            .rect_filled(rect, CornerRadius::ZERO, theme.sel());
        ui.painter().rect_filled(
            Rect::from_min_size(rect.min, egui::vec2(3.0, rect.height())),
            CornerRadius::ZERO,
            theme.accent(),
        );
    } else if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::ZERO, theme.bar());
    }
    ui.painter().line_segment(
        [
            Pos2::new(rect.left(), rect.bottom()),
            Pos2::new(rect.right(), rect.bottom()),
        ],
        Stroke::new(0.8, theme.line_2()),
    );

    let inner = rect.shrink2(egui::vec2(6.0, 2.0));
    let cols = watchlist_column_rects(inner);
    let clip_base = ui.clip_rect();

    ui.scope_builder(egui::UiBuilder::new().max_rect(cols.sym), |ui| {
        ui.set_clip_rect(cols.sym.intersect(clip_base));
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            if is_favorite {
                let (star_rect, _) = ui.allocate_exact_size(egui::vec2(9.0, 9.0), Sense::hover());
                crate::views::alpha::sidebar_watchlist::paint_vector_star(
                    ui.painter(),
                    star_rect.center(),
                    3.9,
                    true,
                    theme.warn(),
                );
            }
            ui.label(
                RichText::new(base)
                    .size(10.0)
                    .strong()
                    .monospace()
                    .color(theme.accent()),
            );
            if let Some(tag) = badge {
                render_market_badge(ui, theme, tag);
            }
        });
    });

    ui.painter()
        .with_clip_rect(cols.last.intersect(clip_base))
        .text(
            Pos2::new(cols.last.right(), cols.last.center().y),
            egui::Align2::RIGHT_CENTER,
            format_price(last_price),
            egui::FontId::monospace(10.5),
            price_color,
        );

    ui.painter()
        .with_clip_rect(cols.pct.intersect(clip_base))
        .text(
            Pos2::new(cols.pct.right(), cols.pct.center().y),
            egui::Align2::RIGHT_CENTER,
            format_pct(pct),
            egui::FontId::monospace(10.5),
            pct_color(theme, pct),
        );

    let spark_rect = Rect::from_center_size(
        cols.spark.center(),
        egui::vec2(cols.spark.width().min(40.0), 14.0),
    );
    draw_sparkline_in_rect(ui, spark_rect, &spark_pts, spark_color, theme.muted());

    let clicked = resp.clicked();
    if let Some(grp_state) = groups {
        let sym = row.symbol.clone();
        let active_gid = grp_state.active_group_id.clone();
        let custom_gid = grp_state.active_custom_group_id().map(str::to_string);
        let group_choices: Vec<(String, String)> = grp_state
            .groups
            .iter()
            .map(|g| (g.id.clone(), g.name.clone()))
            .collect();
        resp.context_menu(|ui| {
            let fav_lbl = if is_favorite {
                "Unpin Favorite"
            } else {
                "Pin Favorite"
            };
            if ui.button(fav_lbl).clicked() {
                *menu_op = Some(RowContextOp::ToggleFavorite(sym.clone()));
                ui.close();
            }
            if !group_choices.is_empty() {
                ui.separator();
                for (gid, gname) in &group_choices {
                    if ui.button(format!("Add to {gname}")).clicked() {
                        *menu_op = Some(RowContextOp::AddToGroup {
                            group_id: gid.clone(),
                            symbol: sym.clone(),
                        });
                        ui.close();
                    }
                }
            }
            if let Some(cid) = custom_gid.as_deref() {
                ui.separator();
                if ui.button("Move Up").clicked() {
                    *menu_op = Some(RowContextOp::MoveInGroup {
                        group_id: cid.to_string(),
                        symbol: sym.clone(),
                        delta: -1,
                    });
                    ui.close();
                }
                if ui.button("Move Down").clicked() {
                    *menu_op = Some(RowContextOp::MoveInGroup {
                        group_id: cid.to_string(),
                        symbol: sym.clone(),
                        delta: 1,
                    });
                    ui.close();
                }
                if ui.button("Remove from group").clicked() {
                    *menu_op = Some(RowContextOp::RemoveFromGroup {
                        group_id: cid.to_string(),
                        symbol: sym.clone(),
                    });
                    ui.close();
                }
            } else if active_gid == GROUP_FAVORITES_ID && is_favorite {
                ui.separator();
                if ui.button("Move Favorite Up").clicked() {
                    *menu_op = Some(RowContextOp::MoveInGroup {
                        group_id: GROUP_FAVORITES_ID.to_string(),
                        symbol: sym.clone(),
                        delta: -1,
                    });
                    ui.close();
                }
                if ui.button("Move Favorite Down").clicked() {
                    *menu_op = Some(RowContextOp::MoveInGroup {
                        group_id: GROUP_FAVORITES_ID.to_string(),
                        symbol: sym.clone(),
                        delta: 1,
                    });
                    ui.close();
                }
            }
        });
    }

    clicked
}

#[allow(clippy::too_many_arguments)]
pub fn render_watchlist_panel(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    tab: &mut WatchlistTab,
    groups: &mut WatchlistGroupsState,
    rows: &[WatchlistRow],
    daily_cache: &HashMap<String, DailyChangeCacheEntry>,
    treasury_row: Option<&WatchlistRow>,
    ticks: &HashMap<String, MarketTick>,
    active_symbol: &str,
    ws_connected: bool,
    width: f32,
    height: f32,
) -> Option<WatchlistPanelAction> {
    let mut state_bundle = (tab, groups, active_symbol, None::<WatchlistPanelAction>);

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
        |ui, (_, _, _, _)| {
            let mut act = None;
            ui.label(
                RichText::new("WATCHLIST")
                    .size(11.0)
                    .strong()
                    .color(theme.text()),
            );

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
                        let (dot, _) = ui.allocate_exact_size(egui::vec2(6.0, 6.0), Sense::hover());
                        ui.painter()
                            .rect_filled(dot, CornerRadius::ZERO, theme.up());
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
        |ui, (tab, groups, active_sym, _), body_h| {
            let mut body_act = None;
            let body_w = ui.available_width().max(60.0);

            // Flush .market-panel-tabs strip (Watchlist | Cross-Asset)
            let tab_h = 25.0;
            let (tabs_rect, _) = ui.allocate_exact_size(egui::vec2(body_w, tab_h), Sense::hover());
            let half_w = body_w * 0.5;
            for (idx, (variant, label)) in [
                (WatchlistTab::Watchlist, "Watchlist"),
                (WatchlistTab::CrossAsset, "Cross-Asset"),
            ]
            .into_iter()
            .enumerate()
            {
                let x = tabs_rect.left() + idx as f32 * half_w;
                let r =
                    Rect::from_min_size(Pos2::new(x, tabs_rect.top()), egui::vec2(half_w, tab_h));
                let active = **tab == variant;
                let resp = ui.interact(r, ui.scope_id().with(("mon_tab", idx)), Sense::click());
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
                    if active {
                        theme.accent()
                    } else {
                        theme.text_2()
                    },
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
                    // Compact custom watchlist group pill strip
                    let group_bar_h = 22.0;
                    let (group_rect, _) =
                        ui.allocate_exact_size(egui::vec2(body_w, group_bar_h), Sense::hover());
                    ui.painter()
                        .rect_filled(group_rect, CornerRadius::ZERO, theme.bar());
                    ui.painter().line_segment(
                        [
                            Pos2::new(group_rect.left(), group_rect.bottom()),
                            Pos2::new(group_rect.right(), group_rect.bottom()),
                        ],
                        Stroke::new(1.0, theme.line_2()),
                    );
                    let plus_w = 24.0;
                    let pills_rect = Rect::from_min_max(
                        Pos2::new(group_rect.left() + 4.0, group_rect.top() + 2.0),
                        Pos2::new(
                            (group_rect.right() - plus_w - 4.0).max(group_rect.left() + 30.0),
                            group_rect.bottom() - 2.0,
                        ),
                    );
                    let mut pills_ui = ui.new_child(
                        egui::UiBuilder::new()
                            .id_salt("mon_wl_group_pills")
                            .max_rect(pills_rect)
                            .layout(Layout::left_to_right(Align::Center)),
                    );
                    pills_ui.set_clip_rect(pills_rect.intersect(ui.clip_rect()));
                    egui::ScrollArea::horizontal()
                        .id_salt("mon_wl_groups_hscroll")
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                        .show(&mut pills_ui, |ui| {
                            ui.spacing_mut().item_spacing.x = 3.0;
                            let mut next_active: Option<String> = None;
                            let pill_btn = |ui: &mut egui::Ui, lbl: &str, selected: bool| -> bool {
                                let btn = egui::Button::new(
                                    RichText::new(lbl).size(9.5).monospace().strong().color(
                                        if selected {
                                            theme.accent()
                                        } else {
                                            theme.text_2()
                                        },
                                    ),
                                )
                                .fill(if selected { theme.sel() } else { theme.panel() })
                                .stroke(Stroke::new(
                                    1.0,
                                    if selected {
                                        theme.accent_dim()
                                    } else {
                                        theme.line_2()
                                    },
                                ))
                                .corner_radius(CornerRadius::same(2))
                                .min_size(egui::vec2(20.0, 16.0));
                                ui.add(btn).clicked()
                            };
                            if pill_btn(ui, "ALL", groups.active_group_id == GROUP_ALL_ID) {
                                next_active = Some(GROUP_ALL_ID.to_string());
                            }
                            if pill_btn(
                                ui,
                                &format!("FAV {}", groups.favorites.len()),
                                groups.active_group_id == GROUP_FAVORITES_ID,
                            ) {
                                next_active = Some(GROUP_FAVORITES_ID.to_string());
                            }
                            for g in &groups.groups {
                                let short: String = if g.name.chars().count() > 11 {
                                    format!("{}…", g.name.chars().take(10).collect::<String>())
                                } else {
                                    g.name.clone()
                                };
                                if pill_btn(ui, &short, groups.active_group_id == g.id) {
                                    next_active = Some(g.id.clone());
                                }
                            }
                            if let Some(id) = next_active {
                                groups.active_group_id = id;
                                body_act = Some(WatchlistPanelAction::GroupsChanged);
                            }
                        });

                    let plus_rect = Rect::from_min_max(
                        Pos2::new(
                            (group_rect.right() - plus_w - 2.0).max(pills_rect.right()),
                            group_rect.top() + 2.0,
                        ),
                        Pos2::new(group_rect.right() - 3.0, group_rect.bottom() - 2.0),
                    );
                    let mut plus_ui = ui.new_child(
                        egui::UiBuilder::new()
                            .id_salt("mon_wl_group_plus")
                            .max_rect(plus_rect)
                            .layout(Layout::centered_and_justified(egui::Direction::LeftToRight)),
                    );
                    let plus_resp = plus_ui
                        .add(
                            egui::Button::new(
                                RichText::new("+").size(10.5).strong().color(theme.accent()),
                            )
                            .fill(theme.panel())
                            .stroke(Stroke::new(1.0, theme.line_2()))
                            .corner_radius(CornerRadius::same(2)),
                        )
                        .on_hover_text("Manage watchlist groups");
                    egui::Popup::menu(&plus_resp).show(|ui| {
                        ui.set_min_width(205.0);
                        ui.label(
                            RichText::new("WATCHLIST GROUPS")
                                .size(9.5)
                                .strong()
                                .monospace()
                                .color(theme.accent()),
                        );
                        ui.horizontal(|ui| {
                            ui.add_sized(
                                [130.0, 20.0],
                                egui::TextEdit::singleline(&mut groups.new_group_name)
                                    .hint_text("Group name")
                                    .font(egui::FontId::monospace(10.0)),
                            );
                            if ui.small_button("CREATE").clicked() {
                                let name = groups.new_group_name.clone();
                                match groups.create_group(&name) {
                                    Ok(_) => {
                                        groups.new_group_name.clear();
                                        body_act = Some(WatchlistPanelAction::GroupsChanged);
                                    }
                                    Err(err) => groups.group_error = Some(err),
                                }
                            }
                        });
                        if let Some(err) = &groups.group_error {
                            ui.label(RichText::new(err).size(9.5).color(theme.down()));
                        }
                        if let Some(cid) = groups.active_custom_group_id().map(str::to_string) {
                            if ui
                                .button(format!("+ Add {active_sym} to active group"))
                                .clicked()
                            {
                                if groups.add_symbol_to_group(&cid, active_sym) {
                                    body_act = Some(WatchlistPanelAction::GroupsChanged);
                                }
                                ui.close();
                            }
                        }
                        if !groups.groups.is_empty() {
                            ui.separator();
                            let mut del_id = None;
                            for g in &groups.groups {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(format!("{} ({})", g.name, g.symbols.len()))
                                            .size(10.0)
                                            .monospace()
                                            .color(theme.text()),
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if ui.small_button("×").clicked() {
                                            del_id = Some(g.id.clone());
                                        }
                                    });
                                });
                            }
                            if let Some(id) = del_id {
                                if groups.delete_group(&id) {
                                    body_act = Some(WatchlistPanelAction::GroupsChanged);
                                }
                            }
                        }
                    });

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
                    let cols = watchlist_column_rects(hdr_rect.shrink2(egui::vec2(6.0, 2.0)));
                    let hdr_clip = ui.clip_rect();
                    ui.painter()
                        .with_clip_rect(cols.sym.intersect(hdr_clip))
                        .text(
                            Pos2::new(cols.sym.left(), cols.sym.center().y),
                            egui::Align2::LEFT_CENTER,
                            "SYM",
                            egui::FontId::monospace(10.0),
                            theme.accent_dim(),
                        );
                    ui.painter()
                        .with_clip_rect(cols.last.intersect(hdr_clip))
                        .text(
                            Pos2::new(cols.last.right(), cols.last.center().y),
                            egui::Align2::RIGHT_CENTER,
                            "LAST",
                            egui::FontId::monospace(10.0),
                            theme.accent_dim(),
                        );
                    ui.painter()
                        .with_clip_rect(cols.pct.intersect(hdr_clip))
                        .text(
                            Pos2::new(cols.pct.right(), cols.pct.center().y),
                            egui::Align2::RIGHT_CENTER,
                            "24H",
                            egui::FontId::monospace(10.0),
                            theme.accent_dim(),
                        );
                    ui.painter()
                        .with_clip_rect(cols.spark.intersect(hdr_clip))
                        .text(
                            Pos2::new(cols.spark.right(), cols.spark.center().y),
                            egui::Align2::RIGHT_CENTER,
                            "SPARK",
                            egui::FontId::monospace(10.0),
                            theme.accent_dim(),
                        );

                    let mut menu_op: Option<RowContextOp> = None;
                    let scroll_h = (body_h - tab_h - group_bar_h - col_hdr_h).max(36.0);
                    let scroll_out = egui::ScrollArea::vertical()
                        .id_salt("monitor_watchlist_scroll")
                        .max_height(scroll_h)
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            if !rows.is_empty() {
                                let filtered = groups.filter_rows(rows);
                                if filtered.is_empty() {
                                    ui.add_space(6.0);
                                    ui.label(
                                        RichText::new("No instruments in this group. Right-click a symbol to add.")
                                            .size(9.5)
                                            .monospace()
                                            .color(theme.muted()),
                                    );
                                }
                                for row in filtered.into_iter().take(80) {
                                    let is_selected = row.symbol.eq_ignore_ascii_case(active_symbol);
                                    let is_fav = groups.is_favorite(&row.symbol);
                                    let tick = ticks.get(&row.symbol);
                                    let daily_entry =
                                        daily_cache.get(&row.symbol.trim().to_ascii_uppercase());
                                    if render_watchlist_row(
                                        ui,
                                        theme,
                                        row,
                                        daily_entry,
                                        tick,
                                        is_selected,
                                        is_fav,
                                        Some(&*groups),
                                        &mut menu_op,
                                    ) {
                                        body_act = Some(WatchlistPanelAction::SelectSymbol(row.symbol.clone()));
                                    }
                                }
                            } else {
                                let owned_syms: Vec<String>;
                                let syms: Vec<&str> =
                                    if let Some(custom) = groups.ordered_symbols_for_active() {
                                        owned_syms = custom.to_vec();
                                        owned_syms.iter().map(String::as_str).collect()
                                    } else {
                                        PRIORITY_SYMBOLS.to_vec()
                                    };
                                for sym in syms {
                                    let is_selected = sym.eq_ignore_ascii_case(active_symbol);
                                    let is_fav = groups.is_favorite(sym);
                                    let daily_entry = daily_cache.get(&sym.to_ascii_uppercase());
                                    if let Some(tick) = ticks.get(sym) {
                                        if let Some(row) = row_from_tick(tick) {
                                            if render_watchlist_row(
                                                ui,
                                                theme,
                                                &row,
                                                daily_entry,
                                                Some(tick),
                                                is_selected,
                                                is_fav,
                                                Some(&*groups),
                                                &mut menu_op,
                                            ) {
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
                                    if render_watchlist_row(
                                        ui,
                                        theme,
                                        &placeholder,
                                        daily_entry,
                                        None,
                                        is_selected,
                                        is_fav,
                                        Some(&*groups),
                                        &mut menu_op,
                                    ) {
                                        body_act = Some(WatchlistPanelAction::SelectSymbol(sym.to_string()));
                                    }
                                }
                            }
                        });
                    crate::shell::consume_scroll_if_hovered(ui, scroll_out.inner_rect);
                    if let Some(op) = menu_op {
                        let changed = match op {
                            RowContextOp::ToggleFavorite(sym) => {
                                groups.toggle_favorite(&sym);
                                true
                            }
                            RowContextOp::AddToGroup { group_id, symbol } => {
                                groups.add_symbol_to_group(&group_id, &symbol)
                            }
                            RowContextOp::RemoveFromGroup { group_id, symbol } => {
                                groups.remove_symbol_from_group(&group_id, &symbol)
                            }
                            RowContextOp::MoveInGroup {
                                group_id,
                                symbol,
                                delta,
                            } => groups.move_symbol(&group_id, &symbol, delta),
                        };
                        if changed {
                            body_act = Some(WatchlistPanelAction::GroupsChanged);
                        }
                    }
                }
                WatchlistTab::CrossAsset => {
                    let cross_groups = group_cross_assets(rows, 3);
                    let mut menu_op: Option<RowContextOp> = None;
                    let scroll_h = (body_h - tab_h).max(40.0);
                    let scroll_out = egui::ScrollArea::vertical()
                        .id_salt("monitor_cross_asset_scroll")
                        .max_height(scroll_h)
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            Frame::NONE
                                .inner_margin(Margin::symmetric(8, 5))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(
                                            "Up to 3 received instruments per catalog category.",
                                        )
                                        .size(9.5)
                                        .monospace()
                                        .color(theme.text_2()),
                                    );
                                });
                            if cross_groups.is_empty() && treasury_row.is_none() {
                                Frame::NONE.inner_margin(Margin::same(8)).show(ui, |ui| {
                                    ui.label(
                                        RichText::new(
                                            "No snapshots loaded. Select Watchlist to return.",
                                        )
                                        .size(10.0)
                                        .monospace()
                                        .color(theme.muted()),
                                    );
                                });
                                return;
                            }
                            let mut has_bonds_group = false;
                            for group in cross_groups {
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
                                    let is_selected =
                                        row.symbol.eq_ignore_ascii_case(active_symbol);
                                    let is_fav = groups.is_favorite(&row.symbol);
                                    let tick = ticks.get(&row.symbol);
                                    let daily_entry =
                                        daily_cache.get(&row.symbol.trim().to_ascii_uppercase());
                                    if render_watchlist_row(
                                        ui,
                                        theme,
                                        row,
                                        daily_entry,
                                        tick,
                                        is_selected,
                                        is_fav,
                                        Some(&*groups),
                                        &mut menu_op,
                                    ) {
                                        body_act = Some(WatchlistPanelAction::SelectSymbol(
                                            row.symbol.clone(),
                                        ));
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
                    crate::shell::consume_scroll_if_hovered(ui, scroll_out.inner_rect);
                    if let Some(op) = menu_op {
                        let changed = match op {
                            RowContextOp::ToggleFavorite(sym) => {
                                groups.toggle_favorite(&sym);
                                true
                            }
                            RowContextOp::AddToGroup { group_id, symbol } => {
                                groups.add_symbol_to_group(&group_id, &symbol)
                            }
                            RowContextOp::RemoveFromGroup { group_id, symbol } => {
                                groups.remove_symbol_from_group(&group_id, &symbol)
                            }
                            RowContextOp::MoveInGroup {
                                group_id,
                                symbol,
                                delta,
                            } => groups.move_symbol(&group_id, &symbol, delta),
                        };
                        if changed {
                            body_act = Some(WatchlistPanelAction::GroupsChanged);
                        }
                    }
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
                let uses_hourly_basis = summary
                    .gainers
                    .iter()
                    .chain(summary.losers.iter())
                    .any(|r| r.change_basis == DAILY_CHANGE_BASIS)
                    || rows.iter().any(|r| {
                        r.pct_24h.is_some() && r.change_basis.as_deref() == Some(DAILY_CHANGE_BASIS)
                    });
                let basis_txt = if summary.valid == 0 {
                    "Prices only · Loaded universe"
                } else if uses_hourly_basis {
                    "24h · Loaded universe"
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
                let scroll_out = egui::ScrollArea::vertical()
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
                crate::shell::consume_scroll_if_hovered(ui, scroll_out.inner_rect);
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

                let left_rect =
                    Rect::from_min_max(split_rect.min, Pos2::new(mid_x - 1.0, split_rect.bottom()));
                let right_rect =
                    Rect::from_min_max(Pos2::new(mid_x + 1.0, split_rect.top()), split_rect.max);

                for (col_idx, (rect, heading, rows_slice, tone_color)) in [
                    (
                        left_rect,
                        "Top gainers",
                        summary.gainers.as_slice(),
                        theme.up(),
                    ),
                    (
                        right_rect,
                        "Top decliners",
                        summary.losers.as_slice(),
                        theme.down(),
                    ),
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
                        let scroll_out = egui::ScrollArea::vertical()
                            .id_salt(("f1_movers_side", col_idx))
                            .max_height((rect.height() - 24.0).max(30.0))
                            .show(ui, |ui| {
                                if rows_slice.is_empty() {
                                    Frame::NONE.inner_margin(Margin::same(8)).show(ui, |ui| {
                                        ui.label(
                                            RichText::new(format!(
                                                "No {} instruments.",
                                                if col_idx == 0 {
                                                    "advancing"
                                                } else {
                                                    "declining"
                                                }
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
                        crate::shell::consume_scroll_if_hovered(ui, scroll_out.inner_rect);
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
    let cat_title = if selected_category.eq_ignore_ascii_case("ALL") || selected_category.is_empty()
    {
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
            let uses_hourly_basis = summary
                .gainers
                .iter()
                .chain(summary.losers.iter())
                .any(|r| r.change_basis == DAILY_CHANGE_BASIS)
                || rows.iter().any(|r| {
                    r.pct_24h.is_some() && r.change_basis.as_deref() == Some(DAILY_CHANGE_BASIS)
                });
            let breadth_basis = if summary.valid == 0 {
                "No change data"
            } else if uses_hourly_basis {
                "Hourly 24h"
            } else {
                "Provider 24h"
            };
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(breadth_basis)
                        .size(10.0)
                        .monospace()
                        .color(theme.muted()),
                );
            });
        },
        |ui, _, _body_h| {
            Frame::NONE.inner_margin(Margin::same(10)).show(ui, |ui| {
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
                        [
                            Pos2::new(r.left(), r.bottom()),
                            Pos2::new(r.right(), r.bottom()),
                        ],
                        Stroke::new(1.0, theme.line_2()),
                    );
                    ui.scope_builder(egui::UiBuilder::new().max_rect(r), |ui| {
                        ui.horizontal_centered(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            let (sq, _) =
                                ui.allocate_exact_size(egui::vec2(5.0, 5.0), Sense::hover());
                            ui.painter().rect_filled(sq, CornerRadius::ZERO, dot_color);
                            ui.label(RichText::new(label).size(10.5).color(theme.text_2()));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let txt =
                                    val_opt.map(|n| n.to_string()).unwrap_or_else(|| "—".into());
                                let val_col = if val_opt.is_some() {
                                    dot_color
                                } else {
                                    theme.muted()
                                };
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
                ui.painter()
                    .rect_filled(bar_rect, CornerRadius::ZERO, theme.bar());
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
                        Rect::from_min_size(
                            Pos2::new(bar_rect.left() + up_w, bar_rect.top()),
                            egui::vec2(dn_w, 5.0),
                        ),
                        CornerRadius::ZERO,
                        theme.down(),
                    );
                    ui.painter().rect_filled(
                        Rect::from_min_size(
                            Pos2::new(bar_rect.left() + up_w + dn_w, bar_rect.top()),
                            egui::vec2(fl_w, 5.0),
                        ),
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
                    ui.label(RichText::new("advancing").size(10.0).color(theme.muted()));
                });

                ui.add_space(6.0);
                let breadth_footer_basis = if summary.valid == 0 {
                    "Prices loaded; change unavailable"
                } else if rows.iter().any(|r| {
                    r.pct_24h.is_some() && r.change_basis.as_deref() == Some(DAILY_CHANGE_BASIS)
                }) {
                    "Hourly 24h"
                } else {
                    "Provider 24h"
                };
                ui.label(
                    RichText::new(format!(
                        "{} valid / {} loaded · {}",
                        summary.valid, summary.loaded, breadth_footer_basis,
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

    #[test]
    fn watchlist_column_rects_never_overlap_at_narrow_and_wide_widths() {
        for w in [210.0_f32, 260.0, 270.0, 340.0] {
            let inner = Rect::from_min_size(Pos2::ZERO, egui::vec2(w - 12.0, 18.0));
            let cols = watchlist_column_rects(inner);
            assert!(
                cols.sym.right() < cols.last.left(),
                "sym overlaps last at w={w}"
            );
            assert!(
                cols.last.right() < cols.pct.left(),
                "last overlaps pct at w={w}"
            );
            assert!(
                cols.pct.right() < cols.spark.left(),
                "pct overlaps spark at w={w}"
            );
            assert!(cols.spark.width() >= 31.0);
            if (w - 260.0).abs() < 1.0 {
                assert!(
                    cols.sym.width() >= 95.0,
                    "expected >=95px for sym column at w={w}, got {}",
                    cols.sym.width()
                );
            }
        }
    }

    #[test]
    fn render_watchlist_panel_uses_daily_cache_fallback_for_24h_and_spark() {
        let theme = OrcaTheme::default();
        let mut tab = WatchlistTab::Watchlist;
        let rows = vec![WatchlistRow {
            symbol: "BTCUSDT_PERP".to_string(),
            name: "Bitcoin Perp".to_string(),
            category: "Crypto".to_string(),
            last: 105.0,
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
        }];
        let mut daily_cache = HashMap::new();
        daily_cache.insert(
            "BTCUSDT_PERP".to_string(),
            DailyChangeCacheEntry {
                baseline_close: Some(100.0),
                spark_closes: vec![98.0, 100.0, 102.0, 105.0],
                fetched_at: std::time::Instant::now(),
                ok: true,
            },
        );
        let ticks = HashMap::new();
        let mut groups = WatchlistGroupsState::default();

        for w in [210.0_f32, 270.0] {
            let ctx = egui::Context::default();
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(w + 20.0, 260.0))),
                ..Default::default()
            };
            let full_output = ctx.run_ui(input, |ui| {
                egui::CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ui, |ui| {
                        let _ = render_watchlist_panel(
                            ui,
                            &theme,
                            &mut tab,
                            &mut groups,
                            &rows,
                            &daily_cache,
                            None,
                            &ticks,
                            "BTCUSDT_PERP",
                            true,
                            w,
                            220.0,
                        );
                    });
            });
            let has_pct_text = format!("{:?}", full_output.shapes).contains("+5.00%");
            full_output.drop_without_applying_deltas();
            assert!(
                has_pct_text,
                "expected +5.00% 24h change from daily_cache at w={w}"
            );
        }
    }
}
