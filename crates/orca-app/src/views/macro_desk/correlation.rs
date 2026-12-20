use std::collections::HashSet;

use chrono::DateTime;
use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Layout, Pos2, Rect, RichText, Sense, Shape,
    Stroke,
};

use super::analytics::{describe_correlation, CorrelationMatrix, NormalizedSeries};
use super::MacroDeskAction;
use crate::theme::{OrcaTheme, ResolvedTheme};

const MATRIX_COL_HDR_H: f32 = 20.0;
const MATRIX_CELL_H: f32 = 26.0;
const MATRIX_GAP: f32 = 2.0;

pub fn correlation_matrix_card_height(row_count: usize, has_selected_pair: bool) -> f32 {
    if row_count == 0 {
        return 72.0;
    }
    let grid_h =
        MATRIX_COL_HDR_H + row_count as f32 * MATRIX_CELL_H + (row_count - 1) as f32 * MATRIX_GAP;
    let footer_h = if has_selected_pair { 28.0 } else { 0.0 };
    16.0 + 22.0 + grid_h + footer_h + 6.0
}

fn render_fixed_panel(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    width: f32,
    height: f32,
    add_contents: impl FnOnce(&mut egui::Ui, f32),
) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(3), theme.panel());
    p.rect_stroke(
        rect,
        CornerRadius::same(3),
        Stroke::new(1.0, theme.line()),
        egui::StrokeKind::Inside,
    );
    let inner_rect = rect.shrink2(egui::vec2(10.0, 8.0));
    let inner_w = inner_rect.width().max(120.0);
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(inner_rect)
            .layout(Layout::top_down(Align::Min)),
    );
    child.set_clip_rect(inner_rect.intersect(ui.clip_rect()));
    add_contents(&mut child, inner_w);
}

fn series_color(theme: &OrcaTheme, idx: usize) -> Color32 {
    if theme.resolved() == ResolvedTheme::Dark {
        const DARK_PALETTE: [Color32; 6] = [
            Color32::from_rgb(0x4c, 0xa6, 0xff),
            Color32::from_rgb(0xf4, 0xc1, 0x6b),
            Color32::from_rgb(0x1f, 0xc4, 0x9b),
            Color32::from_rgb(0xc6, 0x8b, 0xff),
            Color32::from_rgb(0xff, 0x74, 0x7c),
            Color32::from_rgb(0x9a, 0xd8, 0x5c),
        ];
        DARK_PALETTE[idx % DARK_PALETTE.len()]
    } else {
        const LIGHT_PALETTE: [Color32; 6] = [
            Color32::from_rgb(0x14, 0x5d, 0xb8),
            Color32::from_rgb(0xb0, 0x6d, 0x00),
            Color32::from_rgb(0x0c, 0x7a, 0x62),
            Color32::from_rgb(0x6e, 0x36, 0xb5),
            Color32::from_rgb(0xb8, 0x26, 0x33),
            Color32::from_rgb(0x3a, 0x72, 0x16),
        ];
        LIGHT_PALETTE[idx % LIGHT_PALETTE.len()]
    }
}

fn blend_color(base: Color32, target: Color32, t: f32) -> Color32 {
    let f = t.clamp(0.0, 1.0);
    let lerp = |a: u8, b: u8| -> u8 {
        (a as f32 + (b as f32 - a as f32) * f)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Color32::from_rgb(
        lerp(base.r(), target.r()),
        lerp(base.g(), target.g()),
        lerp(base.b(), target.b()),
    )
}

fn cell_fill_and_fg(theme: &OrcaTheme, is_diag: bool, value: Option<f64>) -> (Color32, Color32) {
    if is_diag {
        return (theme.bar_2(), theme.muted());
    }
    let Some(r) = value else {
        return (theme.bar_2(), theme.muted());
    };
    let intensity = r.abs() as f32;
    let tint = if r >= 0.0 { theme.up() } else { theme.down() };
    let bg = blend_color(theme.panel(), tint, 0.12 + intensity * 0.56);
    let fg = if intensity >= 0.62 && theme.resolved() == ResolvedTheme::Light {
        Color32::WHITE
    } else {
        theme.text()
    };
    (bg, fg)
}

#[allow(clippy::too_many_arguments)]
pub fn render_correlation_matrix_card(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    matrix: &CorrelationMatrix,
    selected_pair: &mut Option<(String, String)>,
    horizon_label: &str,
    loaded_count: usize,
    total_count: usize,
    offline_preview: bool,
    width: f32,
    height: f32,
    actions: &mut Vec<MacroDeskAction>,
) {
    render_fixed_panel(ui, theme, width, height, |ui, inner_w| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("CROSS-ASSET CORRELATION MATRIX")
                    .size(10.5)
                    .strong()
                    .color(theme.accent()),
            );
            ui.label(
                RichText::new(format!("LOG RETURNS · {horizon_label}"))
                    .size(9.5)
                    .monospace()
                    .color(theme.muted()),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (badge_txt, badge_col) = if offline_preview {
                    ("PREVIEW".to_string(), theme.warn())
                } else if loaded_count == total_count && total_count > 0 {
                    (format!("{loaded_count}/{total_count} LIVE"), theme.up())
                } else {
                    (format!("SYNCING {loaded_count}/{total_count}"), theme.warn())
                };
                ui.label(
                    RichText::new(badge_txt)
                        .size(9.5)
                        .monospace()
                        .strong()
                        .color(badge_col),
                );
            });
        });
        ui.add_space(4.0);

        let n = matrix.labels.len();
        if n == 0 {
            ui.label(
                RichText::new("No basket instruments configured.")
                    .size(11.0)
                    .color(theme.muted()),
            );
            return;
        }

        let row_lbl_w = 44.0_f32;
        let grid_w = (inner_w - row_lbl_w).max(120.0);
        let cell_w = ((grid_w - MATRIX_GAP * (n as f32 - 1.0)) / n as f32)
            .floor()
            .max(24.0);
        let total_h =
            MATRIX_COL_HDR_H + n as f32 * MATRIX_CELL_H + (n.saturating_sub(1)) as f32 * MATRIX_GAP;

        let (rect, resp) =
            ui.allocate_exact_size(egui::vec2(inner_w, total_h), Sense::click_and_drag());
        let p = ui.painter();
        let pointer_pos = resp.hover_pos();
        let clicked = resp.clicked();
        let mut tooltip_text: Option<String> = None;

        for (col, label) in matrix.labels.iter().enumerate() {
            let x = rect.left() + row_lbl_w + col as f32 * (cell_w + MATRIX_GAP);
            let hdr_rect = Rect::from_min_size(
                Pos2::new(x, rect.top()),
                egui::vec2(cell_w, MATRIX_COL_HDR_H),
            );
            let hovered = pointer_pos.is_some_and(|pos| hdr_rect.contains(pos));
            if hovered {
                p.rect_filled(hdr_rect, CornerRadius::same(2), theme.bar());
                tooltip_text = Some(format!("Open {} in Alpha (F2)", matrix.symbols[col]));
                if clicked {
                    actions.push(MacroDeskAction::OpenSymbolInAlpha(
                        matrix.symbols[col].clone(),
                    ));
                }
            }
            p.text(
                hdr_rect.center(),
                Align2::CENTER_CENTER,
                label,
                FontId::monospace(10.0),
                if hovered {
                    theme.accent()
                } else {
                    theme.text_2()
                },
            );
        }

        for row in 0..n {
            let y = rect.top() + MATRIX_COL_HDR_H + row as f32 * (MATRIX_CELL_H + MATRIX_GAP);
            let lbl_rect = Rect::from_min_size(
                Pos2::new(rect.left(), y),
                egui::vec2(row_lbl_w - 4.0, MATRIX_CELL_H),
            );
            let lbl_hover = pointer_pos.is_some_and(|pos| lbl_rect.contains(pos));
            if lbl_hover {
                p.rect_filled(lbl_rect, CornerRadius::same(2), theme.bar());
                tooltip_text = Some(format!("Open {} in Alpha (F2)", matrix.symbols[row]));
                if clicked {
                    actions.push(MacroDeskAction::OpenSymbolInAlpha(
                        matrix.symbols[row].clone(),
                    ));
                }
            }
            p.text(
                Pos2::new(lbl_rect.right() - 2.0, lbl_rect.center().y),
                Align2::RIGHT_CENTER,
                &matrix.labels[row],
                FontId::monospace(10.0),
                if lbl_hover {
                    theme.accent()
                } else {
                    theme.text_2()
                },
            );

            for col in 0..n {
                let x = rect.left() + row_lbl_w + col as f32 * (cell_w + MATRIX_GAP);
                let cell_rect =
                    Rect::from_min_size(Pos2::new(x, y), egui::vec2(cell_w, MATRIX_CELL_H));
                let is_diag = row == col;
                let entry = matrix.cells[row][col];
                let val = entry.map(|(r, _)| r);
                let (fill, fg) = cell_fill_and_fg(theme, is_diag, val);
                let sym_a = &matrix.symbols[row];
                let sym_b = &matrix.symbols[col];
                let is_selected = selected_pair.as_ref().is_some_and(|(a, b)| {
                    (a == sym_a && b == sym_b) || (a == sym_b && b == sym_a)
                });

                p.rect_filled(cell_rect, CornerRadius::same(2), fill);
                let hovered = pointer_pos.is_some_and(|pos| cell_rect.contains(pos));
                if is_selected {
                    p.rect_stroke(
                        cell_rect,
                        CornerRadius::same(2),
                        Stroke::new(1.5, theme.accent()),
                        egui::StrokeKind::Inside,
                    );
                } else if hovered {
                    p.rect_stroke(
                        cell_rect,
                        CornerRadius::same(2),
                        Stroke::new(1.0, theme.text_2()),
                        egui::StrokeKind::Inside,
                    );
                }

                let txt = match (is_diag, entry) {
                    (true, _) => "1.00".to_string(),
                    (false, Some((r, _))) => format!("{r:+.2}"),
                    (false, None) if loaded_count < total_count && !offline_preview => {
                        "...".to_string()
                    }
                    (false, None) => "--".to_string(),
                };
                p.text(
                    cell_rect.center(),
                    Align2::CENTER_CENTER,
                    txt,
                    FontId::monospace(10.0),
                    fg,
                );

                if hovered {
                    tooltip_text = Some(match entry {
                        Some((r, samples)) => format!(
                            "{sym_a} vs {sym_b}\nr = {r:+.3} ({samples} returns)\n{}",
                            describe_correlation(r)
                        ),
                        None => format!("{sym_a} vs {sym_b}\nInsufficient overlapping bars"),
                    });
                    if clicked && !is_diag {
                        *selected_pair = Some((sym_a.clone(), sym_b.clone()));
                    }
                }
            }
        }

        if let Some(tip) = tooltip_text {
            resp.on_hover_text(tip);
        }

        if let Some((sym_a, sym_b)) = selected_pair.clone() {
            ui.add_space(4.0);
            let pair_info = matrix
                .symbols
                .iter()
                .position(|s| s == &sym_a)
                .zip(matrix.symbols.iter().position(|s| s == &sym_b))
                .and_then(|(i, j)| matrix.cells[i][j]);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let summary = match pair_info {
                    Some((r, n)) => format!(
                        "SELECTED: {sym_a} / {sym_b} · r={r:+.2} ({n} bars, {})",
                        describe_correlation(r)
                    ),
                    None => format!("SELECTED: {sym_a} / {sym_b} · waiting for overlap"),
                };
                ui.label(
                    RichText::new(summary)
                        .size(9.5)
                        .monospace()
                        .color(theme.text_2()),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .small_button(format!(
                            "OPEN {}",
                            sym_b.chars().take(6).collect::<String>()
                        ))
                        .clicked()
                    {
                        actions.push(MacroDeskAction::OpenSymbolInAlpha(sym_b));
                    }
                    if ui
                        .small_button(format!(
                            "OPEN {}",
                            sym_a.chars().take(6).collect::<String>()
                        ))
                        .clicked()
                    {
                        actions.push(MacroDeskAction::OpenSymbolInAlpha(sym_a));
                    }
                });
            });
        }
    });
}

#[allow(clippy::too_many_arguments)]
pub fn render_relative_performance_card(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    normalized: &[NormalizedSeries],
    hidden_symbols: &mut HashSet<String>,
    horizon_label: &str,
    offline_preview: bool,
    width: f32,
    height: f32,
) {
    render_fixed_panel(ui, theme, width, height, |ui, inner_w| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("NORMALIZED RELATIVE PERFORMANCE (%)")
                    .size(10.5)
                    .strong()
                    .color(theme.accent()),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let tag = if offline_preview {
                    format!("PREVIEW · {horizon_label}")
                } else {
                    format!("SHARED WINDOW · {horizon_label}")
                };
                ui.label(
                    RichText::new(tag)
                        .size(9.5)
                        .monospace()
                        .color(theme.muted()),
                );
            });
        });
        ui.add_space(4.0);

        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(5.0, 3.0);
            for (idx, s) in normalized.iter().enumerate() {
                let hidden = hidden_symbols.contains(&s.symbol);
                let col = if s.stale {
                    theme.muted()
                } else {
                    series_color(theme, idx)
                };
                let label = if s.stale {
                    format!("{} STALE", s.short_label)
                } else {
                    let sign = if s.latest_pct >= 0.0 { "+" } else { "" };
                    format!("{} {sign}{:.2}%", s.short_label, s.latest_pct)
                };
                let btn = egui::Button::new(
                    RichText::new(label)
                        .size(9.5)
                        .monospace()
                        .color(if hidden || s.stale {
                            theme.muted()
                        } else {
                            col
                        }),
                )
                .fill(if hidden || s.stale {
                    Color32::TRANSPARENT
                } else {
                    theme.bar_2()
                })
                .stroke(Stroke::new(
                    1.0,
                    if hidden || s.stale {
                        theme.line_2()
                    } else {
                        col
                    },
                ))
                .corner_radius(CornerRadius::same(2));
                let hover = if s.stale {
                    "Outside active correlation window (excluded from plot)"
                } else {
                    "Toggle series visibility"
                };
                if ui.add(btn).on_hover_text(hover).clicked() && !s.stale {
                    if hidden {
                        hidden_symbols.remove(&s.symbol);
                    } else {
                        hidden_symbols.insert(s.symbol.clone());
                    }
                }
            }
        });
        ui.add_space(5.0);

        let chart_h = ui.available_height().max(110.0);
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(inner_w, chart_h), Sense::hover());
        let p = ui.painter();
        p.rect_filled(rect, CornerRadius::same(2), theme.bar_2());
        p.rect_stroke(
            rect,
            CornerRadius::same(2),
            Stroke::new(1.0, theme.line_2()),
            egui::StrokeKind::Inside,
        );

        let visible: Vec<(usize, &NormalizedSeries)> = normalized
            .iter()
            .enumerate()
            .filter(|(_, s)| !s.stale && !hidden_symbols.contains(&s.symbol) && s.points.len() >= 2)
            .collect();

        if visible.is_empty() {
            p.text(
                rect.center(),
                Align2::CENTER_CENTER,
                if normalized.is_empty() {
                    "Waiting for basket candle data..."
                } else {
                    "No active in-window series visible. Click a legend chip above."
                },
                FontId::proportional(11.0),
                theme.muted(),
            );
            return;
        }

        let mut min_ts = i64::MAX;
        let mut max_ts = i64::MIN;
        let mut min_v = 0.0_f64;
        let mut max_v = 0.0_f64;
        for (_, s) in &visible {
            for &(ts, v) in &s.points {
                min_ts = min_ts.min(ts);
                max_ts = max_ts.max(ts);
                min_v = min_v.min(v);
                max_v = max_v.max(v);
            }
        }
        let span_v = (max_v - min_v).max(0.5);
        min_v -= span_v * 0.12;
        max_v += span_v * 0.12;
        let span_ts = (max_ts - min_ts).max(1) as f32;

        // Dedicated left Y-axis gutter, right series-tag gutter, bottom X-axis gutter
        let pad_left = 44.0_f32;
        let pad_right = 42.0_f32;
        let pad_top = 10.0_f32;
        let pad_bot = 16.0_f32;
        let plot = Rect::from_min_max(
            Pos2::new(rect.left() + pad_left, rect.top() + pad_top),
            Pos2::new(
                (rect.right() - pad_right).max(rect.left() + pad_left + 40.0),
                (rect.bottom() - pad_bot).max(rect.top() + pad_top + 40.0),
            ),
        );

        let map_x = |ts: i64| plot.left() + ((ts - min_ts) as f32 / span_ts) * plot.width();
        let map_y = |v: f64| {
            let norm = ((v - min_v) / (max_v - min_v)) as f32;
            plot.bottom() - norm * plot.height()
        };

        // Horizontal gridlines & left Y-axis labels
        for frac in [0.0_f64, 0.5, 1.0] {
            let val = min_v + (max_v - min_v) * frac;
            let y = map_y(val);
            p.line_segment(
                [Pos2::new(plot.left(), y), Pos2::new(plot.right(), y)],
                Stroke::new(1.0, theme.line_2()),
            );
            let sign = if val > 0.005 { "+" } else { "" };
            p.text(
                Pos2::new(plot.left() - 5.0, y),
                Align2::RIGHT_CENTER,
                format!("{sign}{val:.1}%"),
                FontId::monospace(8.5),
                theme.muted(),
            );
        }

        // Dashed 0.0% baseline
        if min_v <= 0.0 && max_v >= 0.0 {
            let zero_y = map_y(0.0);
            let mut x = plot.left();
            while x < plot.right() {
                let x2 = (x + 5.0).min(plot.right());
                p.line_segment(
                    [Pos2::new(x, zero_y), Pos2::new(x2, zero_y)],
                    Stroke::new(1.0, theme.muted()),
                );
                x += 9.0;
            }
        }

        // Bottom X-axis timestamps (start, mid, end)
        let format_ts = |ts: i64| {
            DateTime::from_timestamp(ts, 0)
                .map(|dt| dt.format("%d %b %H:%M").to_string())
                .unwrap_or_default()
        };
        let mid_ts = min_ts + (max_ts - min_ts) / 2;
        p.text(
            Pos2::new(plot.left(), rect.bottom() - 3.0),
            Align2::LEFT_BOTTOM,
            format_ts(min_ts),
            FontId::monospace(8.0),
            theme.muted(),
        );
        p.text(
            Pos2::new(plot.center().x, rect.bottom() - 3.0),
            Align2::CENTER_BOTTOM,
            format_ts(mid_ts),
            FontId::monospace(8.0),
            theme.muted(),
        );
        p.text(
            Pos2::new(plot.right(), rect.bottom() - 3.0),
            Align2::RIGHT_BOTTOM,
            format_ts(max_ts),
            FontId::monospace(8.0),
            theme.muted(),
        );

        // Plot clipped series lines inside plot rect
        let plot_painter = p.with_clip_rect(plot.intersect(ui.clip_rect()));
        let mut end_tags: Vec<(f32, String, Color32)> = Vec::with_capacity(visible.len());
        for (idx, s) in &visible {
            let col = series_color(theme, *idx);
            let pts: Vec<Pos2> = s
                .points
                .iter()
                .map(|&(ts, v)| Pos2::new(map_x(ts), map_y(v)))
                .collect();
            plot_painter.add(Shape::line(pts, Stroke::new(1.6, col)));
            if let Some(&(_, last_v)) = s.points.last() {
                let y = map_y(last_v).clamp(plot.top() + 5.0, plot.bottom() - 5.0);
                end_tags.push((y, s.short_label.clone(), col));
            }
        }

        // Vertical de-collision for right-gutter labels, clamped inside plot bounds
        end_tags.sort_by(|a, b| a.0.total_cmp(&b.0));
        let min_gap = 10.5_f32;
        let top_lim = plot.top() + 5.0;
        let bot_lim = plot.bottom() - 5.0;
        let mut ys: Vec<f32> = end_tags.iter().map(|(y, _, _)| *y).collect();
        for i in 1..ys.len() {
            if ys[i] < ys[i - 1] + min_gap {
                ys[i] = ys[i - 1] + min_gap;
            }
        }
        if let Some(last) = ys.last_mut() {
            if *last > bot_lim {
                let shift = *last - bot_lim;
                for y in &mut ys {
                    *y -= shift;
                }
            }
        }
        for (i, (_, lbl, col)) in end_tags.into_iter().enumerate() {
            let y = ys[i].clamp(top_lim, bot_lim);
            p.text(
                Pos2::new(plot.right() + 5.0, y),
                Align2::LEFT_CENTER,
                lbl,
                FontId::monospace(8.5),
                col,
            );
        }

        // Hover crosshair readout
        if let Some(pos) = resp.hover_pos() {
            if plot.contains(pos) {
                let ratio = ((pos.x - plot.left()) / plot.width()).clamp(0.0, 1.0);
                let target_ts = min_ts + (ratio * span_ts) as i64;
                let cx = map_x(target_ts);
                p.line_segment(
                    [Pos2::new(cx, plot.top()), Pos2::new(cx, plot.bottom())],
                    Stroke::new(1.0, theme.accent().gamma_multiply(0.65)),
                );

                let mut readouts: Vec<(&str, f64)> = visible
                    .iter()
                    .filter_map(|(_, s)| {
                        s.points
                            .iter()
                            .min_by_key(|(ts, _)| (ts - target_ts).abs())
                            .map(|(_, v)| (s.short_label.as_str(), *v))
                    })
                    .collect();
                readouts.sort_by(|a, b| b.1.total_cmp(&a.1));

                let ts_label = DateTime::from_timestamp(target_ts, 0)
                    .map(|dt| dt.format("%d %b %H:%M UTC").to_string())
                    .unwrap_or_else(|| target_ts.to_string());
                let mut tip_lines = vec![ts_label];
                for (lbl, v) in readouts {
                    let sign = if v >= 0.0 { "+" } else { "" };
                    tip_lines.push(format!("{lbl}: {sign}{v:.2}%"));
                }
                resp.on_hover_text(tip_lines.join("\n"));
            }
        }
    });
}
