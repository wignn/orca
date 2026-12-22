use std::collections::HashMap;
use std::f32::consts::{FRAC_PI_2, TAU};

use egui::{
    vec2, Align, Align2, Color32, CornerRadius, FontId, Layout, Pos2, Rect, RichText, Sense, Shape,
    Stroke, TextEdit,
};
use orca_core::market_ipc::MarketTick;

use crate::shell::format_price;
use crate::theme::OrcaTheme;
use crate::views::monitor::logos::{fallback_logo_badge, symbol_logo_uri};
use crate::views::monitor::models::{split_symbol_label, WatchlistRow};
use crate::views::watchlist_groups::{WatchlistGroupsState, GROUP_ALL_ID, GROUP_FAVORITES_ID};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SidebarWatchlistAction {
    FocusSymbol(String),
    GroupsChanged,
}

/// Paints a crisp 5-point vector star without relying on font glyph fallback.
pub fn paint_vector_star(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    filled: bool,
    color: Color32,
) {
    let inner_r = radius * 0.44;
    let mut pts = [Pos2::ZERO; 10];
    for (k, pt) in pts.iter_mut().enumerate() {
        let angle = -FRAC_PI_2 + (k as f32) * (TAU / 10.0);
        let r = if k % 2 == 0 { radius } else { inner_r };
        *pt = Pos2::new(center.x + angle.cos() * r, center.y + angle.sin() * r);
    }

    if filled {
        let mut mesh = egui::Mesh::default();
        let c_idx = mesh.vertices.len() as u32;
        mesh.colored_vertex(center, color);
        for &p in &pts {
            mesh.colored_vertex(p, color);
        }
        for k in 0..10u32 {
            let a = c_idx + 1 + k;
            let b = c_idx + 1 + ((k + 1) % 10);
            mesh.add_triangle(c_idx, a, b);
        }
        painter.add(Shape::mesh(mesh));
    } else {
        painter.add(Shape::closed_line(pts.to_vec(), Stroke::new(1.05, color)));
    }
}

fn group_pill(ui: &mut egui::Ui, theme: &OrcaTheme, label: &str, selected: bool) -> bool {
    let btn = egui::Button::new(RichText::new(label).size(9.5).strong().monospace().color(
        if selected {
            theme.accent()
        } else {
            theme.text_2()
        },
    ))
    .fill(if selected { theme.sel() } else { theme.bar_2() })
    .stroke(Stroke::new(
        1.0,
        if selected {
            theme.accent_dim()
        } else {
            theme.line_2()
        },
    ))
    .corner_radius(CornerRadius::same(2))
    .min_size(vec2(26.0, 20.0));
    ui.add(btn).clicked()
}

fn favorites_pill(ui: &mut egui::Ui, theme: &OrcaTheme, count: usize, selected: bool) -> bool {
    let count_txt = count.to_string();
    let font = FontId::monospace(9.5);
    let fg = if selected {
        theme.accent()
    } else {
        theme.text_2()
    };
    let galley = ui
        .painter()
        .layout_no_wrap(count_txt.clone(), font.clone(), fg);
    let w = (10.0 + 4.0 + galley.size().x + 12.0).max(34.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 20.0), Sense::click());
    let bg = if selected {
        theme.sel()
    } else if resp.hovered() {
        theme.bar()
    } else {
        theme.bar_2()
    };
    let border = if selected {
        theme.accent_dim()
    } else {
        theme.line_2()
    };
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(2), bg);
    p.rect_stroke(
        rect,
        CornerRadius::same(2),
        Stroke::new(1.0, border),
        egui::StrokeKind::Inside,
    );
    let star_center = Pos2::new(rect.left() + 9.0, rect.center().y);
    let star_color = if selected || count > 0 {
        theme.warn()
    } else {
        theme.muted()
    };
    paint_vector_star(p, star_center, 4.4, count > 0 || selected, star_color);
    p.text(
        Pos2::new(rect.left() + 17.0, rect.center().y),
        Align2::LEFT_CENTER,
        count_txt,
        font,
        fg,
    );
    resp.clicked()
}

pub fn render_alpha_watchlist_sidebar(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    groups: &mut WatchlistGroupsState,
    rows: &[WatchlistRow],
    ticks: &HashMap<String, MarketTick>,
    active_symbol: &str,
    filter_query: &mut String,
) -> Vec<SidebarWatchlistAction> {
    let mut actions = Vec::new();
    let mut groups_changed = false;
    let width = ui.available_width().max(180.0);

    // Single horizontal row for group pills
    egui::ScrollArea::horizontal()
        .id_salt("alpha_sidebar_wl_groups")
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if group_pill(ui, theme, "ALL", groups.active_group_id == GROUP_ALL_ID) {
                    groups.active_group_id = GROUP_ALL_ID.to_string();
                    groups_changed = true;
                }
                if favorites_pill(
                    ui,
                    theme,
                    groups.favorites.len(),
                    groups.active_group_id == GROUP_FAVORITES_ID,
                ) {
                    groups.active_group_id = GROUP_FAVORITES_ID.to_string();
                    groups_changed = true;
                }
                let group_list: Vec<(String, String)> = groups
                    .groups
                    .iter()
                    .map(|g| (g.id.clone(), g.name.clone()))
                    .collect();
                for (gid, gname) in group_list {
                    if group_pill(ui, theme, &gname, groups.active_group_id == gid) {
                        groups.active_group_id = gid;
                        groups_changed = true;
                    }
                }
            });
        });

    if let Some(cid) = groups.active_custom_group_id().map(str::to_string) {
        ui.add_space(4.0);
        let add_btn = egui::Button::new(
            RichText::new(format!("+ Add {active_symbol} to group"))
                .size(9.5)
                .monospace()
                .color(theme.accent()),
        )
        .fill(theme.bar_2())
        .stroke(Stroke::new(1.0, theme.line_2()))
        .corner_radius(CornerRadius::same(2))
        .min_size(vec2(width, 20.0));
        if ui.add(add_btn).clicked() && groups.add_symbol_to_group(&cid, active_symbol) {
            groups_changed = true;
        }
    }

    ui.add_space(5.0);

    // Full-width compact filter bar with clear button
    let clear_w = if filter_query.is_empty() { 0.0 } else { 22.0 };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        let input_w =
            (ui.available_width() - clear_w - if clear_w > 0.0 { 3.0 } else { 0.0 }).max(80.0);
        ui.add_sized(
            [input_w, 24.0],
            TextEdit::singleline(filter_query)
                .hint_text("Filter watchlist...")
                .font(FontId::monospace(10.5)),
        );
        if clear_w > 0.0 {
            let clr = egui::Button::new(
                RichText::new("x")
                    .size(10.0)
                    .monospace()
                    .color(theme.muted()),
            )
            .fill(theme.bar_2())
            .stroke(Stroke::new(1.0, theme.line_2()))
            .corner_radius(CornerRadius::same(2))
            .min_size(vec2(20.0, 24.0));
            if ui.add(clr).on_hover_text("Clear filter").clicked() {
                filter_query.clear();
            }
        }
    });

    ui.add_space(5.0);

    // Column widths
    let pct_w = 54.0_f32;
    let last_w = 72.0_f32;
    let col_gap = 6.0_f32;

    // Column header strip
    let hdr_w = ui.available_width().max(180.0);
    let (hdr_rect, _) = ui.allocate_exact_size(vec2(hdr_w, 20.0), Sense::hover());
    let hp = ui.painter();
    hp.rect_filled(hdr_rect, CornerRadius::ZERO, theme.bar_2());
    hp.line_segment(
        [hdr_rect.left_bottom(), hdr_rect.right_bottom()],
        Stroke::new(1.0, theme.line_2()),
    );
    hp.text(
        Pos2::new(hdr_rect.left() + 8.0, hdr_rect.center().y),
        Align2::LEFT_CENTER,
        "SYMBOL",
        FontId::monospace(9.0),
        theme.muted(),
    );
    let pct_right = hdr_rect.right() - 8.0;
    let last_right = pct_right - pct_w - col_gap;
    hp.text(
        Pos2::new(pct_right, hdr_rect.center().y),
        Align2::RIGHT_CENTER,
        "CHG%",
        FontId::monospace(9.0),
        theme.muted(),
    );
    hp.text(
        Pos2::new(last_right, hdr_rect.center().y),
        Align2::RIGHT_CENTER,
        "LAST",
        FontId::monospace(9.0),
        theme.muted(),
    );

    let q = filter_query.trim().to_ascii_lowercase();
    let visible_rows: Vec<&WatchlistRow> = groups
        .filter_rows(rows)
        .into_iter()
        .filter(|row| {
            q.is_empty()
                || row.symbol.to_ascii_lowercase().contains(&q)
                || row.name.to_ascii_lowercase().contains(&q)
        })
        .collect();
    let mut focus_sym: Option<String> = None;
    let mut fav_toggle_sym: Option<String> = None;

    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        egui::ScrollArea::vertical()
            .id_salt("alpha_sidebar_wl")
            .auto_shrink([false, false])
            .show_rows(ui, 30.0, visible_rows.len(), |ui, row_range| {
                let row_w = ui.available_width().max(180.0);
                if visible_rows.is_empty() {
                    ui.add_space(12.0);
                    ui.label(
                        RichText::new("No symbols in this watchlist group.")
                            .size(10.5)
                            .color(theme.muted()),
                    );
                    return;
                }
                for row in &visible_rows[row_range] {
                    let active = row.symbol.eq_ignore_ascii_case(active_symbol);
                    let is_fav = groups.is_favorite(&row.symbol);
                    let tick = ticks.get(&row.symbol).or_else(|| {
                        ticks
                            .iter()
                            .find(|(k, _)| k.eq_ignore_ascii_case(&row.symbol))
                            .map(|(_, v)| v)
                    });
                    let last_price = tick
                        .map(|t| t.p)
                        .filter(|p| p.is_finite() && *p > 0.0)
                        .unwrap_or(row.last);
                    let pct = tick
                        .and_then(|t| t.chg24)
                        .filter(|v| v.is_finite())
                        .or_else(|| row.pct_24h.filter(|v| v.is_finite()));
                    let (base, badge) = split_symbol_label(&row.symbol);

                    let row_h = 30.0_f32;
                    let (row_rect, row_resp) =
                        ui.allocate_exact_size(vec2(row_w, row_h), Sense::click());

                    // Separate star click zone on left
                    let star_rect = Rect::from_min_size(
                        Pos2::new(row_rect.left() + 4.0, row_rect.top()),
                        vec2(18.0, row_h),
                    );
                    let star_resp = ui.interact(
                        star_rect,
                        ui.scope_id().with(("wl_star", &row.symbol)),
                        Sense::click(),
                    );
                    let row_bg = if active {
                        theme.sel()
                    } else if row_resp.hovered() || star_resp.hovered() {
                        theme.bar_2()
                    } else {
                        Color32::TRANSPARENT
                    };
                    let p = ui.painter();
                    p.rect_filled(row_rect, CornerRadius::ZERO, row_bg);
                    if active {
                        p.rect_filled(
                            Rect::from_min_size(row_rect.min, vec2(3.0, row_h)),
                            CornerRadius::ZERO,
                            theme.accent(),
                        );
                    }
                    p.line_segment(
                        [row_rect.left_bottom(), row_rect.right_bottom()],
                        Stroke::new(1.0, theme.line_2()),
                    );

                    // Vector star
                    paint_vector_star(
                        p,
                        star_rect.center(),
                        4.6,
                        is_fav,
                        if is_fav {
                            theme.warn()
                        } else if star_resp.hovered() {
                            theme.text_2()
                        } else {
                            theme.muted()
                        },
                    );

                    // Real 16x16 instrument logo without egui::Image's spinning loader fallback
                    let logo_rect = Rect::from_center_size(
                        Pos2::new(star_rect.right() + 9.0, row_rect.center().y),
                        vec2(16.0, 16.0),
                    );
                    let uri = symbol_logo_uri(&row.symbol);
                    match ui.ctx().try_load_texture(
                        &uri,
                        egui::TextureOptions::LINEAR,
                        egui::SizeHint::default(),
                    ) {
                        Ok(egui::load::TexturePoll::Ready { texture }) => {
                            egui::Image::from_texture(texture)
                                .fit_to_exact_size(vec2(16.0, 16.0))
                                .corner_radius(CornerRadius::same(8))
                                .paint_at(ui, logo_rect);
                        }
                        _ => {
                            let (bg, initials) = fallback_logo_badge(&row.symbol);
                            p.circle_filled(logo_rect.center(), 8.0, bg);
                            p.text(
                                logo_rect.center(),
                                Align2::CENTER_CENTER,
                                initials,
                                FontId::monospace(7.5),
                                Color32::WHITE,
                            );
                        }
                    }

                    // Right-aligned price and % change
                    let r_pct_right = row_rect.right() - 8.0;
                    let r_last_right = r_pct_right - pct_w - col_gap;
                    let pct_col = match pct {
                        Some(v) if v > 0.0 => theme.up(),
                        Some(v) if v < 0.0 => theme.down(),
                        _ => theme.muted(),
                    };
                    let pct_txt = match pct {
                        Some(v) => format!("{v:+.2}%"),
                        None => "-".to_string(),
                    };
                    p.text(
                        Pos2::new(r_pct_right, row_rect.center().y),
                        Align2::RIGHT_CENTER,
                        pct_txt,
                        FontId::monospace(10.0),
                        pct_col,
                    );
                    p.text(
                        Pos2::new(r_last_right, row_rect.center().y),
                        Align2::RIGHT_CENTER,
                        format_price(last_price),
                        FontId::monospace(10.0),
                        if active { theme.text() } else { theme.text_2() },
                    );

                    // Truncated symbol label (+ subtle badge if space allows)
                    let sym_left = logo_rect.right() + 6.0;
                    let sym_right = (r_last_right - last_w - 4.0).max(sym_left + 20.0);
                    let sym_rect = Rect::from_min_max(
                        Pos2::new(sym_left, row_rect.top()),
                        Pos2::new(sym_right, row_rect.bottom()),
                    );
                    let mut sym_ui = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(sym_rect)
                            .layout(Layout::left_to_right(Align::Center)),
                    );
                    sym_ui.set_clip_rect(sym_rect.intersect(ui.clip_rect()));
                    sym_ui.spacing_mut().item_spacing.x = 3.0;
                    sym_ui.add(
                        egui::Label::new(
                            RichText::new(base)
                                .size(10.5)
                                .strong()
                                .monospace()
                                .color(if active { theme.accent() } else { theme.text() }),
                        )
                        .truncate(),
                    );
                    if let Some(tag) = badge {
                        if sym_rect.width() >= 76.0 {
                            sym_ui.label(
                                RichText::new(tag)
                                    .size(8.0)
                                    .monospace()
                                    .color(theme.muted()),
                            );
                        }
                    }

                    if star_resp.on_hover_text("Toggle favorite").clicked() {
                        fav_toggle_sym = Some(row.symbol.clone());
                    } else if row_resp.clicked() {
                        focus_sym = Some(row.symbol.clone());
                    }
                }
            });
    });

    if let Some(sym) = fav_toggle_sym {
        groups.toggle_favorite(&sym);
        groups_changed = true;
    }
    if groups_changed {
        actions.push(SidebarWatchlistAction::GroupsChanged);
    }
    if let Some(sym) = focus_sym {
        actions.push(SidebarWatchlistAction::FocusSymbol(sym));
    }
    actions
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::ThemePreference;

    #[test]
    fn watchlist_sidebar_renders_single_row_pills_without_overflow() {
        let rows = vec![
            WatchlistRow {
                symbol: "BTCUSDT_PERP".into(),
                name: "Bitcoin Perp".into(),
                category: "CRYPTO".into(),
                last: 46_380.0,
                bid: None,
                ask: None,
                pct_24h: Some(-1.44),
                change_basis: None,
                high_24h: None,
                low_24h: None,
                volume_24h: None,
                spark: Vec::new(),
                source: None,
                received_at_ms: None,
                stale: false,
            },
            WatchlistRow {
                symbol: "XAUUSD".into(),
                name: "Gold Spot".into(),
                category: "COMMODITIES".into(),
                last: 3_674.43,
                bid: None,
                ask: None,
                pct_24h: Some(0.45),
                change_basis: None,
                high_24h: None,
                low_24h: None,
                volume_24h: None,
                spark: Vec::new(),
                source: None,
                received_at_ms: None,
                stale: false,
            },
        ];
        let ticks = HashMap::new();

        for pref in [ThemePreference::Dark, ThemePreference::Light] {
            let mut theme = OrcaTheme::default();
            theme.set_preference(pref);
            for width in [240.0_f32, 310.0_f32] {
                let mut groups = WatchlistGroupsState::default();
                let mut filter = String::new();
                let ctx = egui::Context::default();
                let raw = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 640.0))),
                    ..Default::default()
                };
                let out = ctx.run_ui(raw, |ui| {
                    egui::Panel::right("wl_test_sidebar")
                        .exact_size(width)
                        .show(ui, |ui| {
                            let _ = render_alpha_watchlist_sidebar(
                                ui,
                                &theme,
                                &mut groups,
                                &rows,
                                &ticks,
                                "XAUUSD",
                                &mut filter,
                            );
                        });
                });
                let dbg = format!("{:?}", out.shapes);
                out.drop_without_applying_deltas();
                assert!(dbg.contains("SYMBOL"));
                assert!(dbg.contains("LAST"));
                assert!(dbg.contains("CHG%"));
            }
        }
    }
}
