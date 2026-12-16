use std::collections::VecDeque;

use egui::{Align, Align2, FontId, Frame, Layout, Margin, Pos2, RichText, Sense, Stroke};

use crate::shell::format_price;
use crate::theme::OrcaTheme;
use crate::views::monitor::render_monitor_panel;

const WINDOW_MS: i64 = 30_000;
const RATE_WINDOW_MS: i64 = 10_000;
const MAX_POINTS: usize = 240;

#[derive(Debug, Clone, PartialEq)]
pub struct TickPulsePoint {
    pub received_at_ms: i64,
    pub price: f64,
    pub count: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TickPulseStats {
    pub latest_price: Option<f64>,
    pub ticks_per_sec_10s: f64,
    pub is_live: bool,
    pub direction: i8,
    pub received_in_window: usize,
    pub display_points: Vec<TickPulsePoint>,
    pub window_start_ms: i64,
    pub window_duration_ms: i64,
}

pub fn push_tick_pulse_point(
    history: &mut VecDeque<TickPulsePoint>,
    price: f64,
    received_at_ms: i64,
) {
    if !price.is_finite() || price <= 0.0 || received_at_ms <= 0 {
        return;
    }
    if let Some(last) = history.back_mut() {
        if last.received_at_ms == received_at_ms {
            last.price = price;
            last.count = last.count.saturating_add(1);
            return;
        }
    }
    if history.len() >= MAX_POINTS {
        history.pop_front();
    }
    history.push_back(TickPulsePoint {
        received_at_ms,
        price,
        count: 1,
    });
}

pub fn compute_tick_pulse_stats(
    history: &VecDeque<TickPulsePoint>,
    now_ms: i64,
    ws_connected: bool,
) -> TickPulseStats {
    let recent_count: u64 = history
        .iter()
        .filter(|pt| pt.received_at_ms >= now_ms - RATE_WINDOW_MS && pt.received_at_ms <= now_ms + 1_000)
        .map(|pt| u64::from(pt.count))
        .sum();

    let window_points: Vec<TickPulsePoint> = history
        .iter()
        .filter(|pt| pt.received_at_ms >= now_ms - WINDOW_MS && pt.received_at_ms <= now_ms + 1_000)
        .cloned()
        .collect();

    let latest = history.back();
    let is_live =
        ws_connected && latest.is_some_and(|pt| now_ms - pt.received_at_ms < RATE_WINDOW_MS);

    let display_points: Vec<TickPulsePoint> = if window_points.len() >= 2 {
        window_points.clone()
    } else {
        history.iter().cloned().collect()
    };

    let direction = if display_points.len() >= 2 {
        let first = display_points.first().map(|p| p.price).unwrap_or(0.0);
        let last = display_points.last().map(|p| p.price).unwrap_or(0.0);
        if last > first {
            1
        } else if last < first {
            -1
        } else {
            0
        }
    } else {
        0
    };

    let (window_start_ms, window_duration_ms) = if is_live {
        (now_ms - WINDOW_MS, WINDOW_MS)
    } else {
        let start = display_points
            .first()
            .map(|p| p.received_at_ms)
            .unwrap_or(now_ms - WINDOW_MS);
        let end = display_points
            .last()
            .map(|p| p.received_at_ms)
            .unwrap_or(now_ms);
        (start, (end - start).max(1))
    };

    TickPulseStats {
        latest_price: latest.map(|p| p.price),
        ticks_per_sec_10s: recent_count as f64 / 10.0,
        is_live,
        direction,
        received_in_window: window_points.len(),
        display_points,
        window_start_ms,
        window_duration_ms,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn render_tick_pulse_panel(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    history: &VecDeque<TickPulsePoint>,
    active_symbol: &str,
    ws_connected: bool,
    now_ms: i64,
    width: f32,
    height: f32,
) {
    let stats = compute_tick_pulse_stats(history, now_ms, ws_connected);
    let dir_color = if stats.direction > 0 {
        theme.up()
    } else if stats.direction < 0 {
        theme.down()
    } else {
        theme.muted()
    };

    let mut dummy = ();
    render_monitor_panel(
        ui,
        theme,
        width,
        height,
        "TICK",
        false,
        false,
        28.0,
        &mut dummy,
        |ui, _| {
            ui.label(
                RichText::new("LIVE PRICE PULSE")
                    .size(11.5)
                    .strong()
                    .color(theme.text_2()),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let clean = if active_symbol.trim().is_empty() {
                    "—"
                } else {
                    active_symbol.trim()
                };
                ui.label(
                    RichText::new(format!("{clean} · stream"))
                        .size(10.0)
                        .monospace()
                        .color(theme.muted()),
                );
            });
        },
        |ui, _, body_h| {
            Frame::NONE
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(
                                stats
                                    .latest_price
                                    .map(format_price)
                                    .unwrap_or_else(|| "—".to_string()),
                            )
                            .size(17.0)
                            .strong()
                            .monospace()
                            .color(dir_color),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                RichText::new(if stats.is_live {
                                    "LIVE"
                                } else {
                                    "NO RECENT TICKS"
                                })
                                .size(9.5)
                                .strong()
                                .monospace()
                                .color(if stats.is_live {
                                    theme.up()
                                } else {
                                    theme.muted()
                                }),
                            );
                        });
                    });

                    ui.label(
                        RichText::new(format!(
                            "{:.1} ticks/sec · last 10s",
                            stats.ticks_per_sec_10s
                        ))
                        .size(10.0)
                        .monospace()
                        .color(theme.muted()),
                    );

                    ui.add_space(6.0);
                    if stats.display_points.len() < 2 {
                        ui.add_space(16.0);
                        ui.label(
                            RichText::new(format!(
                                "Waiting for live {} ticks",
                                if active_symbol.is_empty() {
                                    "market"
                                } else {
                                    active_symbol
                                }
                            ))
                            .size(11.0)
                            .monospace()
                            .color(theme.muted()),
                        );
                        return;
                    }

                    let trace_h = (body_h - 86.0).max(76.0);
                    let trace_w = ui.available_width().max(120.0);
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(trace_w, trace_h), Sense::hover());

                    let painter = ui.painter_at(rect);
                    let top = rect.top() + 6.0;
                    let bottom = (rect.bottom() - 16.0).max(top + 24.0);
                    let left = rect.left() + 4.0;
                    let right = (rect.right() - 6.0).max(left + 40.0);

                    for frac in [0.0_f32, 0.5, 1.0] {
                        let y = top + frac * (bottom - top);
                        painter.line_segment(
                            [Pos2::new(left, y), Pos2::new(right, y)],
                            Stroke::new(1.0, theme.line()),
                        );
                    }

                    let mut min_p = f64::INFINITY;
                    let mut max_p = f64::NEG_INFINITY;
                    for pt in &stats.display_points {
                        if pt.price < min_p {
                            min_p = pt.price;
                        }
                        if pt.price > max_p {
                            max_p = pt.price;
                        }
                    }
                    let latest_val = stats.latest_price.unwrap_or(1.0);
                    let pad = ((max_p - min_p) * 0.15).max(latest_val * 0.00001);
                    let low = min_p - pad;
                    let high = max_p + pad;
                    let span = (high - low).max(1e-12);
                    let dur = stats.window_duration_ms.max(1) as f64;

                    let screen_pts: Vec<Pos2> = stats
                        .display_points
                        .iter()
                        .map(|pt| {
                            let nx = ((pt.received_at_ms - stats.window_start_ms) as f64 / dur)
                                .clamp(0.0, 1.0) as f32;
                            let ny = ((pt.price - low) / span).clamp(0.0, 1.0) as f32;
                            Pos2::new(
                                left + nx * (right - left),
                                bottom - ny * (bottom - top),
                            )
                        })
                        .collect();

                    if screen_pts.len() >= 2 {
                        let last_pt = *screen_pts.last().unwrap();
                        painter.add(egui::Shape::line(screen_pts, Stroke::new(1.8, dir_color)));
                        painter.circle_filled(last_pt, 3.5, dir_color);
                    }

                    painter.text(
                        Pos2::new(left, rect.bottom() - 3.0),
                        Align2::LEFT_BOTTOM,
                        "-30s",
                        FontId::monospace(9.5),
                        theme.muted(),
                    );
                    painter.text(
                        Pos2::new(right, rect.bottom() - 3.0),
                        Align2::RIGHT_BOTTOM,
                        "now",
                        FontId::monospace(9.5),
                        theme.muted(),
                    );

                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(format!(
                            "{} ticks received · 30s · {}",
                            stats.received_in_window,
                            if stats.is_live {
                                "streaming"
                            } else {
                                "stale (history)"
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
    fn tick_pulse_tracks_rolling_rate_direction_and_window_points() {
        let mut history = VecDeque::new();
        let t0 = 1_700_000_000_000_i64;
        push_tick_pulse_point(&mut history, 100.0, t0 - 20_000);
        push_tick_pulse_point(&mut history, 100.5, t0 - 5_000);
        push_tick_pulse_point(&mut history, 101.0, t0 - 2_000);
        push_tick_pulse_point(&mut history, 101.5, t0 - 2_000); // coalesces same ms
        assert_eq!(history.len(), 3);
        assert_eq!(history.back().unwrap().count, 2);

        let stats = compute_tick_pulse_stats(&history, t0, true);
        assert!(stats.is_live);
        assert_eq!(stats.latest_price, Some(101.5));
        assert_eq!(stats.direction, 1);
        assert_eq!(stats.received_in_window, 3);
        assert!((stats.ticks_per_sec_10s - 0.3).abs() < 1e-6);
        assert_eq!(stats.display_points.len(), 3);
    }
}
