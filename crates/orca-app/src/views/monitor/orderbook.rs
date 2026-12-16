#![allow(dead_code)]

use std::collections::VecDeque;

use chrono::{DateTime, Utc};
use egui::{Align, Color32, CornerRadius, Frame, Layout, Margin, Pos2, Rect, RichText, Sense, Stroke};

use super::models::{OrderBookLevelView, OrderBookView, TradeTapeEntry, TradeTapeSide};
use super::render_section_header;
use crate::shell::format_price;
use crate::theme::OrcaTheme;

const MAX_LADDER_LEVELS: usize = 10;
const MAX_TAPE_DISPLAY: usize = 24;

#[derive(Debug, Clone, PartialEq)]
pub struct DepthCurvePoints {
    pub bid_points: Vec<(f32, f32)>,
    pub ask_points: Vec<(f32, f32)>,
    pub mid_x: f32,
}

/// Maps `OrderBookView` cumulative bids and asks onto normalized `[0.0, 1.0]` chart points.
pub fn build_depth_curve_points(book: &OrderBookView) -> DepthCurvePoints {
    let empty = DepthCurvePoints {
        bid_points: Vec::new(),
        ask_points: Vec::new(),
        mid_x: 0.5,
    };
    if book.bids.is_empty()
        || book.asks.is_empty()
        || !book.max_cumulative.is_finite()
        || book.max_cumulative <= 0.0
    {
        return empty;
    }

    let min_price = book
        .bids
        .iter()
        .map(|l| l.price)
        .filter(|p| p.is_finite())
        .fold(f64::INFINITY, f64::min);
    let max_price = book
        .asks
        .iter()
        .map(|l| l.price)
        .filter(|p| p.is_finite())
        .fold(f64::NEG_INFINITY, f64::max);

    let span = max_price - min_price;
    if !min_price.is_finite() || !max_price.is_finite() || !span.is_finite() || span <= 0.0 {
        return empty;
    }

    let map_point = |price: f64, cumulative: f64| -> Option<(f32, f32)> {
        if !price.is_finite() || !cumulative.is_finite() {
            return None;
        }
        let x = (((price - min_price) / span) as f32).clamp(0.0, 1.0);
        let y = ((cumulative / book.max_cumulative) as f32).clamp(0.0, 1.0);
        Some((x, y))
    };

    let bid_points: Vec<(f32, f32)> = book
        .bids
        .iter()
        .rev()
        .filter_map(|lvl| map_point(lvl.price, lvl.cumulative))
        .collect();
    let ask_points: Vec<(f32, f32)> = book
        .asks
        .iter()
        .filter_map(|lvl| map_point(lvl.price, lvl.cumulative))
        .collect();

    if bid_points.is_empty() || ask_points.is_empty() {
        return empty;
    }

    let mid_x = if book.mid.is_finite() {
        (((book.mid - min_price) / span) as f32).clamp(0.0, 1.0)
    } else {
        0.5
    };

    DepthCurvePoints {
        bid_points,
        ask_points,
        mid_x,
    }
}

pub fn is_wall_level(level: &OrderBookLevelView, wall_threshold: f64) -> bool {
    level.is_wall
        || (wall_threshold.is_finite()
            && wall_threshold > 0.0
            && level.size.is_finite()
            && level.size >= wall_threshold)
}

fn format_size(size: f64) -> String {
    if !size.is_finite() {
        return "—".to_string();
    }
    if size >= 1_000.0 {
        format!("{size:.1}")
    } else if size >= 10.0 {
        format!("{size:.2}")
    } else if size >= 1.0 {
        format!("{size:.3}")
    } else {
        format!("{size:.4}")
    }
}

fn render_ladder_row(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    level: &OrderBookLevelView,
    is_bid: bool,
    max_level_size: f64,
    wall_threshold: f64,
) {
    let row_height = 17.0;
    let width = ui.available_width().max(120.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, row_height), Sense::hover());

    let frac = if max_level_size.is_finite() && max_level_size > 0.0 && level.size.is_finite() {
        (level.size / max_level_size).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let bar_w = rect.width() * frac;
    let base_color = if is_bid { theme.up() } else { theme.down() };
    let bar_fill = Color32::from_rgba_unmultiplied(
        base_color.r(),
        base_color.g(),
        base_color.b(),
        if is_wall_level(level, wall_threshold) { 52 } else { 26 },
    );

    let bar_rect = if is_bid {
        Rect::from_min_max(
            Pos2::new(rect.right() - bar_w, rect.top() + 1.0),
            Pos2::new(rect.right(), rect.bottom() - 1.0),
        )
    } else {
        Rect::from_min_max(
            Pos2::new(rect.left(), rect.top() + 1.0),
            Pos2::new(rect.left() + bar_w, rect.bottom() - 1.0),
        )
    };
    ui.painter().rect_filled(bar_rect, CornerRadius::ZERO, bar_fill);

    let wall = is_wall_level(level, wall_threshold);
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.label(
                RichText::new(format_price(level.price))
                    .size(10.5)
                    .strong()
                    .monospace()
                    .color(base_color),
            );
            if wall {
                Frame::NONE
                    .fill(theme.code_bg())
                    .corner_radius(CornerRadius::same(2))
                    .inner_margin(Margin::symmetric(3, 0))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new("WALL")
                                .size(8.5)
                                .strong()
                                .monospace()
                                .color(theme.amber()),
                        );
                    });
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(format_size(level.size))
                        .size(10.5)
                        .monospace()
                        .color(theme.text_2()),
                );
            });
        });
    });
}

fn draw_depth_chart(ui: &mut egui::Ui, theme: &OrcaTheme, book: &OrderBookView) {
    let curve = build_depth_curve_points(book);
    let width = ui.available_width().max(140.0);
    let height = 56.0;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), Sense::hover());

    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(2), theme.bar_2());
    painter.rect_stroke(
        rect,
        CornerRadius::same(2),
        Stroke::new(1.0, theme.line_2()),
        egui::StrokeKind::Inside,
    );

    if curve.bid_points.is_empty() || curve.ask_points.is_empty() {
        return;
    }

    let pad = 3.0;
    let inner_w = (rect.width() - pad * 2.0).max(1.0);
    let inner_h = (rect.height() - pad * 2.0).max(1.0);
    let to_pos = |(nx, ny): (f32, f32)| -> Pos2 {
        Pos2::new(
            rect.left() + pad + nx * inner_w,
            rect.bottom() - pad - ny * inner_h,
        )
    };

    let mid_screen_x = rect.left() + pad + curve.mid_x * inner_w;
    painter.line_segment(
        [
            Pos2::new(mid_screen_x, rect.top() + pad),
            Pos2::new(mid_screen_x, rect.bottom() - pad),
        ],
        Stroke::new(1.0, theme.line()),
    );

    let bid_screen: Vec<Pos2> = curve.bid_points.iter().copied().map(to_pos).collect();
    let ask_screen: Vec<Pos2> = curve.ask_points.iter().copied().map(to_pos).collect();

    if bid_screen.len() >= 2 {
        painter.add(egui::Shape::line(bid_screen, Stroke::new(1.5, theme.up())));
    }
    if ask_screen.len() >= 2 {
        painter.add(egui::Shape::line(ask_screen, Stroke::new(1.5, theme.down())));
    }
}

pub fn render_orderbook_panel(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    book: Option<&OrderBookView>,
    error: Option<&str>,
) {
    Frame::NONE
        .fill(theme.panel())
        .stroke(Stroke::new(1.0, theme.line()))
        .corner_radius(CornerRadius::same(3))
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            let (title, badge) = match book {
                Some(b) => (
                    format!("L2 BOOK · {}", b.symbol),
                    if b.is_live { "LIVE" } else { "SNAP" },
                ),
                None => ("L2 ORDERBOOK".to_string(), "IDLE"),
            };
            render_section_header(ui, theme, "BOOK", &title, Some(badge));
            ui.add_space(6.0);

            let Some(book) = book else {
                ui.label(
                    RichText::new(error.unwrap_or("Waiting for L2 orderbook snapshot…"))
                        .size(11.0)
                        .monospace()
                        .color(if error.is_some() {
                            theme.warn()
                        } else {
                            theme.muted()
                        }),
                );
                return;
            };

            let bps_label = book
                .spread_bps
                .filter(|v| v.is_finite())
                .map(|v| format!("{v:.2} bps"))
                .unwrap_or_else(|| "—".to_string());
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("SPREAD {} ({bps_label})", format_price(book.spread)))
                        .size(10.5)
                        .monospace()
                        .color(theme.amber()),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("MID {}", format_price(book.mid)))
                            .size(10.5)
                            .strong()
                            .monospace()
                            .color(theme.text()),
                    );
                });
            });
            ui.add_space(4.0);

            ui.columns(2, |cols| {
                cols[0].vertical(|ui| {
                    ui.label(
                        RichText::new("BIDS")
                            .size(9.5)
                            .strong()
                            .monospace()
                            .color(theme.up()),
                    );
                    for level in book.bids.iter().take(MAX_LADDER_LEVELS) {
                        render_ladder_row(
                            ui,
                            theme,
                            level,
                            true,
                            book.max_level_size,
                            book.wall_threshold,
                        );
                    }
                });
                cols[1].vertical(|ui| {
                    ui.label(
                        RichText::new("ASKS")
                            .size(9.5)
                            .strong()
                            .monospace()
                            .color(theme.down()),
                    );
                    for level in book.asks.iter().take(MAX_LADDER_LEVELS) {
                        render_ladder_row(
                            ui,
                            theme,
                            level,
                            false,
                            book.max_level_size,
                            book.wall_threshold,
                        );
                    }
                });
            });

            ui.add_space(6.0);
            draw_depth_chart(ui, theme, book);
        });
}

fn format_tape_time(ts_raw: i64) -> String {
    if ts_raw <= 0 {
        return "--:--:--".to_string();
    }
    let ms = if ts_raw < 100_000_000_000 {
        ts_raw.saturating_mul(1_000)
    } else {
        ts_raw
    };
    DateTime::<Utc>::from_timestamp_millis(ms)
        .map(|dt| dt.format("%H:%M:%S").to_string())
        .unwrap_or_else(|| "--:--:--".to_string())
}

pub fn render_trade_tape_panel(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    entries: &VecDeque<TradeTapeEntry>,
    active_symbol: &str,
    tick_count: u64,
) {
    Frame::NONE
        .fill(theme.panel())
        .stroke(Stroke::new(1.0, theme.line()))
        .corner_radius(CornerRadius::same(3))
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            let right_badge = format!("{tick_count} TICKS");
            render_section_header(
                ui,
                theme,
                "TAPE",
                &format!("TRADE TAPE · {active_symbol}"),
                Some(&right_badge),
            );
            ui.add_space(5.0);

            let (buys, sells) = entries.iter().fold((0usize, 0usize), |(b, s), e| match e.side {
                TradeTapeSide::Buy => (b + 1, s),
                TradeTapeSide::Sell => (b, s + 1),
                TradeTapeSide::Quote => (b, s),
            });
            let total_dir = buys + sells;
            let buy_ratio = if total_dir > 0 {
                buys as f32 / total_dir as f32
            } else {
                0.5
            };

            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("TICKPULSE B:{buys} / S:{sells}"))
                        .size(10.0)
                        .monospace()
                        .color(theme.muted()),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (bar_rect, _) =
                        ui.allocate_exact_size(egui::vec2(88.0, 7.0), Sense::hover());
                    let split_x = bar_rect.left() + bar_rect.width() * buy_ratio;
                    ui.painter().rect_filled(
                        Rect::from_min_max(bar_rect.min, Pos2::new(split_x, bar_rect.bottom())),
                        CornerRadius::ZERO,
                        theme.up(),
                    );
                    ui.painter().rect_filled(
                        Rect::from_min_max(Pos2::new(split_x, bar_rect.top()), bar_rect.max),
                        CornerRadius::ZERO,
                        theme.down(),
                    );
                });
            });
            ui.add_space(4.0);

            egui::ScrollArea::vertical()
                .id_salt("monitor_trade_tape_scroll")
                .max_height(145.0)
                .show(ui, |ui| {
                    if entries.is_empty() {
                        ui.label(
                            RichText::new("Waiting for live trade prints…")
                                .size(11.0)
                                .monospace()
                                .color(theme.muted()),
                        );
                        return;
                    }
                    for entry in entries.iter().take(MAX_TAPE_DISPLAY) {
                        let (side_tag, side_color) = match entry.side {
                            TradeTapeSide::Buy => ("BUY ", theme.up()),
                            TradeTapeSide::Sell => ("SELL", theme.down()),
                            TradeTapeSide::Quote => ("QTE ", theme.muted()),
                        };
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            ui.label(
                                RichText::new(format_tape_time(entry.timestamp_ms))
                                    .size(10.0)
                                    .monospace()
                                    .color(theme.muted()),
                            );
                            ui.label(
                                RichText::new(side_tag)
                                    .size(10.0)
                                    .strong()
                                    .monospace()
                                    .color(side_color),
                            );
                            ui.label(
                                RichText::new(format_price(entry.price))
                                    .size(10.5)
                                    .monospace()
                                    .color(theme.text()),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(
                                    RichText::new(format_size(entry.size))
                                        .size(10.0)
                                        .monospace()
                                        .color(theme.text_2()),
                                );
                            });
                        });
                    }
                });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_book(max_cumulative: f64) -> OrderBookView {
        OrderBookView {
            symbol: "BTCUSDT_PERP".to_string(),
            bids: vec![
                OrderBookLevelView {
                    price: 90_000.0,
                    size: 2.0,
                    cumulative: 2.0,
                    is_wall: false,
                },
                OrderBookLevelView {
                    price: 89_980.0,
                    size: 12.0,
                    cumulative: 14.0,
                    is_wall: true,
                },
            ],
            asks: vec![
                OrderBookLevelView {
                    price: 90_020.0,
                    size: 3.0,
                    cumulative: 3.0,
                    is_wall: false,
                },
                OrderBookLevelView {
                    price: 90_040.0,
                    size: 5.0,
                    cumulative: 8.0,
                    is_wall: false,
                },
            ],
            best_bid: 90_000.0,
            best_ask: 90_020.0,
            spread: 20.0,
            spread_bps: Some(2.22),
            mid: 90_010.0,
            wall_threshold: 10.0,
            max_level_size: 12.0,
            max_cumulative,
            venue: None,
            instrument_id: None,
            size_unit: None,
            depth_type: None,
            source_timestamp_ms: None,
            received_at_ms: None,
            is_live: true,
        }
    }

    #[test]
    fn build_depth_curve_points_handles_empty_zero_volume_and_valid_book() {
        let mut empty_book = sample_book(14.0);
        empty_book.bids.clear();
        let empty_pts = build_depth_curve_points(&empty_book);
        assert!(empty_pts.bid_points.is_empty());
        assert!(empty_pts.ask_points.is_empty());
        assert!((empty_pts.mid_x - 0.5).abs() < 1e-6);

        let zero_vol_book = sample_book(0.0);
        let zero_pts = build_depth_curve_points(&zero_vol_book);
        assert!(zero_pts.bid_points.is_empty());
        assert!(zero_pts.ask_points.is_empty());

        let valid_book = sample_book(14.0);
        let pts = build_depth_curve_points(&valid_book);
        assert_eq!(pts.bid_points.len(), 2);
        assert_eq!(pts.ask_points.len(), 2);
        assert!((pts.mid_x - 0.5).abs() < 1e-6);
        assert!(pts.bid_points[0].0 < pts.bid_points[1].0);
        assert!(pts.bid_points[1].0 < pts.ask_points[0].0);
        assert!(pts.ask_points[0].0 < pts.ask_points[1].0);
        for &(x, y) in pts.bid_points.iter().chain(pts.ask_points.iter()) {
            assert!((0.0..=1.0).contains(&x));
            assert!((0.0..=1.0).contains(&y));
        }
        assert!((pts.bid_points[0].1 - 1.0).abs() < 1e-6);
    }

    #[test]
    fn wall_detection_respects_flag_and_single_level_threshold() {
        let lvl = OrderBookLevelView {
            price: 100.0,
            size: 10.0,
            cumulative: 10.0,
            is_wall: false,
        };
        assert!(is_wall_level(&lvl, 10.0));
        assert!(!is_wall_level(&lvl, 10.01));
        assert!(!is_wall_level(&lvl, 0.0));
        assert!(!is_wall_level(&lvl, f64::NAN));

        let flagged = OrderBookLevelView {
            is_wall: true,
            ..lvl
        };
        assert!(is_wall_level(&flagged, 999.0));
    }
}
