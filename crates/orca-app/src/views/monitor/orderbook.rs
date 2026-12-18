use std::collections::VecDeque;

use chrono::{DateTime, Utc};
use egui::{Align, Color32, CornerRadius, Frame, Layout, Margin, Pos2, Rect, RichText, Sense, Stroke};

use super::models::{OrderBookLevelView, OrderBookView, TradeTapeEntry, TradeTapeSide};
use super::render_monitor_panel;
use crate::shell::format_price;
use crate::theme::OrcaTheme;

const MAX_TAPE_DISPLAY: usize = 36;

#[cfg(test)]
#[derive(Debug, Clone, PartialEq)]
pub struct DepthCurvePoints {
    pub bid_points: Vec<(f32, f32)>,
    pub ask_points: Vec<(f32, f32)>,
    pub mid_x: f32,
}

/// Maps `OrderBookView` cumulative bids and asks onto normalized `[0.0, 1.0]` chart points.
#[cfg(test)]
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

fn ladder_column_widths(body_w: f32) -> [f32; 4] {
    let w = body_w.max(60.0);
    let c0 = (w * 0.18).floor().max(1.0);
    let c1 = (w * 0.32).floor().max(1.0);
    let c2 = (w * 0.32).floor().max(1.0);
    let c3 = (w - c0 - c1 - c2).max(1.0);
    [c0, c1, c2, c3]
}

fn format_orderbook_header_badge(book: Option<&OrderBookView>, width: f32) -> String {
    let Some(b) = book else {
        return "— · UNAVAILABLE".to_string();
    };
    let (sym_base, _) = super::models::split_symbol_label(&b.symbol);
    if b.is_live {
        if width >= 290.0 {
            let venue = b.venue.as_deref().map(str::trim).unwrap_or("");
            let inst = b.instrument_id.as_deref().map(str::trim).unwrap_or("");
            let unit = b.size_unit.as_deref().map(str::trim).unwrap_or("");
            let venue_inst = match (venue.is_empty(), inst.is_empty()) {
                (false, false) => format!("{venue} {inst}"),
                (false, true) => venue.to_string(),
                (true, false) => inst.to_string(),
                (true, true) => String::new(),
            };
            let mut parts = vec![b.symbol.as_str()];
            if !venue_inst.is_empty() {
                parts.push(venue_inst.as_str());
            }
            if !unit.is_empty() {
                parts.push(unit);
            }
            parts.join(" · ")
        } else {
            let venue = b.venue.as_deref().map(str::trim).unwrap_or("");
            if venue.is_empty() {
                sym_base.to_string()
            } else {
                format!("{sym_base} · {venue}")
            }
        }
    } else if width >= 290.0 {
        format!("{sym_base} · STALE · last exchange snapshot")
    } else {
        format!("{sym_base} · STALE")
    }
}

#[allow(clippy::too_many_arguments)]
fn render_split_ladder_row(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    level: &OrderBookLevelView,
    max_size: f64,
    wall_threshold: f64,
    col_w: [f32; 4],
    row_h: f32,
    is_ask: bool,
) {
    let total_w = col_w.iter().sum::<f32>();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(total_w, row_h), Sense::hover());
    let p = ui.painter();
    p.line_segment(
        [
            Pos2::new(rect.left(), rect.bottom()),
            Pos2::new(rect.right(), rect.bottom()),
        ],
        Stroke::new(0.8, theme.line_2()),
    );

    let x0 = rect.left();
    let x1 = x0 + col_w[0];
    let x2 = x1 + col_w[1];
    let x3 = x2 + col_w[2];
    let x4 = rect.right();
    let cy = rect.center().y;
    let base_clip = ui.clip_rect();

    let frac = if max_size.is_finite() && max_size > 0.0 && level.size.is_finite() {
        (level.size / max_size).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };

    let c0 = Rect::from_min_max(
        Pos2::new(x0 + 4.0, rect.top()),
        Pos2::new((x1 - 2.0).max(x0 + 4.0), rect.bottom()),
    );
    let c1 = Rect::from_min_max(
        Pos2::new(x1 + 2.0, rect.top()),
        Pos2::new((x2 - 3.0).max(x1 + 2.0), rect.bottom()),
    );
    let c2 = Rect::from_min_max(
        Pos2::new(x2 + 3.0, rect.top()),
        Pos2::new((x3 - 2.0).max(x2 + 3.0), rect.bottom()),
    );
    let c3 = Rect::from_min_max(
        Pos2::new(x3 + 2.0, rect.top()),
        Pos2::new((x4 - 4.0).max(x3 + 2.0), rect.bottom()),
    );

    let is_wall = is_wall_level(level, wall_threshold);
    let size_color = if is_wall { theme.accent() } else { theme.text() };

    if is_ask {
        let bar_w = col_w[2] * frac;
        if bar_w > 0.5 {
            let dn = theme.down();
            let bar_rect = Rect::from_min_max(
                Pos2::new((x3 - bar_w).max(x2), rect.top() + 1.0),
                Pos2::new(x3, rect.bottom() - 1.0),
            );
            p.rect_filled(
                bar_rect,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(dn.r(), dn.g(), dn.b(), 72),
            );
        }

        p.with_clip_rect(c0.intersect(base_clip)).text(
            Pos2::new(c0.left(), cy),
            egui::Align2::LEFT_CENTER,
            "—",
            egui::FontId::monospace(10.0),
            theme.muted(),
        );
        p.with_clip_rect(c1.intersect(base_clip)).text(
            Pos2::new(c1.right(), cy),
            egui::Align2::RIGHT_CENTER,
            "—",
            egui::FontId::monospace(10.0),
            theme.muted(),
        );
        p.with_clip_rect(c2.intersect(base_clip)).text(
            Pos2::new(c2.left(), cy),
            egui::Align2::LEFT_CENTER,
            format_price(level.price),
            egui::FontId::monospace(10.0),
            theme.down(),
        );
        p.with_clip_rect(c3.intersect(base_clip)).text(
            Pos2::new(c3.right(), cy),
            egui::Align2::RIGHT_CENTER,
            format_size(level.size),
            egui::FontId::monospace(10.0),
            size_color,
        );
    } else {
        let bar_w = col_w[0] * frac;
        if bar_w > 0.5 {
            let up = theme.up();
            let bar_rect = Rect::from_min_max(
                Pos2::new((x1 - bar_w).max(x0), rect.top() + 1.0),
                Pos2::new(x1, rect.bottom() - 1.0),
            );
            p.rect_filled(
                bar_rect,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(up.r(), up.g(), up.b(), 72),
            );
        }

        p.with_clip_rect(c0.intersect(base_clip)).text(
            Pos2::new(c0.left(), cy),
            egui::Align2::LEFT_CENTER,
            format_size(level.size),
            egui::FontId::monospace(10.0),
            size_color,
        );
        p.with_clip_rect(c1.intersect(base_clip)).text(
            Pos2::new(c1.right(), cy),
            egui::Align2::RIGHT_CENTER,
            format_price(level.price),
            egui::FontId::monospace(10.0),
            theme.up(),
        );
        p.with_clip_rect(c2.intersect(base_clip)).text(
            Pos2::new(c2.left(), cy),
            egui::Align2::LEFT_CENTER,
            "—",
            egui::FontId::monospace(10.0),
            theme.muted(),
        );
        p.with_clip_rect(c3.intersect(base_clip)).text(
            Pos2::new(c3.right(), cy),
            egui::Align2::RIGHT_CENTER,
            "—",
            egui::FontId::monospace(10.0),
            theme.muted(),
        );
    }
}

fn render_spread_bar(ui: &mut egui::Ui, theme: &OrcaTheme, width: f32, height: f32, book: Option<&OrderBookView>) {
    let (mid_rect, _) = ui.allocate_exact_size(egui::vec2(width, height), Sense::hover());
    let base_clip = ui.clip_rect();
    let mp = ui.painter();
    mp.rect_filled(mid_rect, CornerRadius::ZERO, theme.bar());
    mp.line_segment(
        [mid_rect.left_top(), mid_rect.right_top()],
        Stroke::new(1.0, theme.line()),
    );
    mp.line_segment(
        [mid_rect.left_bottom(), mid_rect.right_bottom()],
        Stroke::new(1.0, theme.line()),
    );
    let spread_txt = match book.filter(|b| b.is_live).and_then(|b| b.spread_bps).filter(|v| v.is_finite()) {
        Some(bps) => format!("SPREAD: {bps:.1} bp"),
        None => "SPREAD: —".to_string(),
    };
    mp.with_clip_rect(mid_rect.intersect(base_clip)).text(
        mid_rect.center(),
        egui::Align2::CENTER_CENTER,
        spread_txt,
        egui::FontId::monospace(9.5),
        theme.accent(),
    );
}

pub fn render_orderbook_panel(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    book: Option<&OrderBookView>,
    error: Option<&str>,
    width: f32,
    height: f32,
) {
    let is_live = book.is_some_and(|b| b.is_live);
    let code = if is_live { "L2" } else { "BOOK" };
    let mut dummy = ();

    render_monitor_panel(
        ui,
        theme,
        width,
        height,
        code,
        true,
        false,
        24.0,
        &mut dummy,
        |ui, _| {
            let avail_rect = ui.max_rect();
            let base_clip = ui.clip_rect();
            let p = ui.painter();
            let title_galley = p.layout_no_wrap(
                "ORDER BOOK DEPTH".to_string(),
                egui::FontId::proportional(11.0),
                theme.text(),
            );
            let badge = format_orderbook_header_badge(book, width);
            let badge_galley =
                p.layout_no_wrap(badge, egui::FontId::monospace(9.5), theme.muted());
            let badge_left =
                (avail_rect.right() - badge_galley.size().x).max(avail_rect.left() + 56.0);
            let title_clip = Rect::from_min_max(
                avail_rect.min,
                Pos2::new(
                    (badge_left - 6.0).max(avail_rect.left()),
                    avail_rect.bottom(),
                ),
            );
            p.with_clip_rect(title_clip.intersect(base_clip)).galley(
                Pos2::new(
                    avail_rect.left(),
                    avail_rect.center().y - title_galley.size().y * 0.5,
                ),
                title_galley,
                theme.text(),
            );
            let badge_clip = Rect::from_min_max(
                Pos2::new(badge_left, avail_rect.top()),
                avail_rect.max,
            );
            p.with_clip_rect(badge_clip.intersect(base_clip)).galley(
                Pos2::new(
                    (avail_rect.right() - badge_galley.size().x).max(badge_left),
                    avail_rect.center().y - badge_galley.size().y * 0.5,
                ),
                badge_galley,
                theme.muted(),
            );
        },
        |ui, _, body_h| {
            let body_w = ui.available_width().max(60.0);
            let body_top = ui.cursor().top();

            if !is_live {
                match book {
                    Some(_) => {
                        Frame::NONE.inner_margin(Margin::symmetric(8, 4)).show(ui, |ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new("Last exchange snapshot shown below; waiting for fresh depth.")
                                        .size(9.5)
                                        .monospace()
                                        .color(theme.muted()),
                                )
                                .wrap(),
                            );
                        });
                    }
                    None => {
                        Frame::NONE.inner_margin(Margin::symmetric(8, 5)).show(ui, |ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(
                                        error.unwrap_or("No fresh exchange order book snapshot."),
                                    )
                                    .size(9.5)
                                    .monospace()
                                    .color(if error.is_some() {
                                        theme.warn()
                                    } else {
                                        theme.muted()
                                    }),
                                )
                                .wrap(),
                            );
                        });
                    }
                }
            }

            let banner_h = (ui.cursor().top() - body_top).max(0.0);
            let col_w = ladder_column_widths(body_w);

            let hdr_h = 20.0;
            let (hdr_rect, _) = ui.allocate_exact_size(egui::vec2(body_w, hdr_h), Sense::hover());
            let base_clip = ui.clip_rect();
            let p = ui.painter();
            p.rect_filled(hdr_rect, CornerRadius::ZERO, theme.bar_2());
            p.line_segment(
                [
                    Pos2::new(hdr_rect.left(), hdr_rect.bottom()),
                    Pos2::new(hdr_rect.right(), hdr_rect.bottom()),
                ],
                Stroke::new(1.0, theme.line()),
            );

            let x0 = hdr_rect.left();
            let x1 = x0 + col_w[0];
            let x2 = x1 + col_w[1];
            let x3 = x2 + col_w[2];
            let x4 = hdr_rect.right();
            let cy = hdr_rect.center().y;
            let unit = book
                .and_then(|b| b.size_unit.as_deref())
                .map(str::trim)
                .filter(|u| !u.is_empty())
                .unwrap_or("");
            let bid_size_hdr = if body_w >= 310.0 && !unit.is_empty() {
                format!("Bid Size ({unit})")
            } else {
                "Bid Size".to_string()
            };
            let ask_size_hdr = if body_w >= 310.0 && !unit.is_empty() {
                format!("Ask Size ({unit})")
            } else {
                "Ask Size".to_string()
            };
            let bid_hdr = if body_w >= 230.0 { "Bid (USD)" } else { "Bid" };
            let ask_hdr = if body_w >= 230.0 { "Ask (USD)" } else { "Ask" };

            let h0 = Rect::from_min_max(
                Pos2::new(x0 + 4.0, hdr_rect.top()),
                Pos2::new((x1 - 2.0).max(x0 + 4.0), hdr_rect.bottom()),
            );
            let h1 = Rect::from_min_max(
                Pos2::new(x1 + 2.0, hdr_rect.top()),
                Pos2::new((x2 - 3.0).max(x1 + 2.0), hdr_rect.bottom()),
            );
            let h2 = Rect::from_min_max(
                Pos2::new(x2 + 3.0, hdr_rect.top()),
                Pos2::new((x3 - 2.0).max(x2 + 3.0), hdr_rect.bottom()),
            );
            let h3 = Rect::from_min_max(
                Pos2::new(x3 + 2.0, hdr_rect.top()),
                Pos2::new((x4 - 4.0).max(x3 + 2.0), hdr_rect.bottom()),
            );

            p.with_clip_rect(h0.intersect(base_clip)).text(
                Pos2::new(h0.left(), cy),
                egui::Align2::LEFT_CENTER,
                bid_size_hdr,
                egui::FontId::monospace(9.5),
                theme.accent_dim(),
            );
            p.with_clip_rect(h1.intersect(base_clip)).text(
                Pos2::new(h1.right(), cy),
                egui::Align2::RIGHT_CENTER,
                bid_hdr,
                egui::FontId::monospace(9.5),
                theme.accent_dim(),
            );
            p.with_clip_rect(h2.intersect(base_clip)).text(
                Pos2::new(h2.left(), cy),
                egui::Align2::LEFT_CENTER,
                ask_hdr,
                egui::FontId::monospace(9.5),
                theme.accent_dim(),
            );
            p.with_clip_rect(h3.intersect(base_clip)).text(
                Pos2::new(h3.right(), cy),
                egui::Align2::RIGHT_CENTER,
                ask_size_hdr,
                egui::FontId::monospace(9.5),
                theme.accent_dim(),
            );

            let spread_h = 20.0;
            let Some(book) = book else {
                render_spread_bar(ui, theme, body_w, spread_h, None);
                return;
            };

            let levels_per_side = 5_usize;
            let remaining_h = (body_h - banner_h - hdr_h - 2.0).max(spread_h + 40.0);
            let row_h = ((remaining_h - spread_h) / 10.0).clamp(15.0, 22.0);
            let max_size = book
                .bids
                .iter()
                .take(levels_per_side)
                .chain(book.asks.iter().take(levels_per_side))
                .map(|l| l.size)
                .filter(|s| s.is_finite() && *s > 0.0)
                .fold(1.0_f64, f64::max);

            // Top asks reversed (best ask closest to spread bar)
            let asks: Vec<&OrderBookLevelView> = book.asks.iter().take(levels_per_side).collect();
            for level in asks.into_iter().rev() {
                render_split_ladder_row(
                    ui,
                    theme,
                    level,
                    max_size,
                    book.wall_threshold,
                    col_w,
                    row_h,
                    true,
                );
            }

            // Center Spread row
            render_spread_bar(ui, theme, body_w, spread_h, Some(book));

            // Bottom bids (best bid directly below spread bar)
            for level in book.bids.iter().take(levels_per_side) {
                render_split_ladder_row(
                    ui,
                    theme,
                    level,
                    max_size,
                    book.wall_threshold,
                    col_w,
                    row_h,
                    false,
                );
            }
        },
    );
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
    width: f32,
    height: f32,
) {
    let trade_mode = entries
        .front()
        .is_some_and(|e| matches!(e.side, TradeTapeSide::Buy | TradeTapeSide::Sell));
    let mut dummy = ();

    render_monitor_panel(
        ui,
        theme,
        width,
        height,
        "TAPE",
        false,
        false,
        24.0,
        &mut dummy,
        |ui, _| {
            let title = if trade_mode {
                format!("LIVE TRADES · {active_symbol}")
            } else {
                format!("QUOTE ACTIVITY · {active_symbol}")
            };
            ui.label(RichText::new(title).size(11.0).strong().color(theme.text_2()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("{tick_count}"))
                        .size(9.5)
                        .monospace()
                        .color(theme.muted()),
                );
            });
        },
        |ui, _, body_h| {
            let body_w = ui.available_width().max(60.0);
            let hdr_h = 20.0;
            let (hdr_rect, _) = ui.allocate_exact_size(egui::vec2(body_w, hdr_h), Sense::hover());
            ui.painter().rect_filled(hdr_rect, CornerRadius::ZERO, theme.bar_2());
            ui.painter().line_segment(
                [Pos2::new(hdr_rect.left(), hdr_rect.bottom()), Pos2::new(hdr_rect.right(), hdr_rect.bottom())],
                Stroke::new(1.0, theme.line()),
            );

            let cy = hdr_rect.center().y;
            let x_time = hdr_rect.left() + 8.0;
            let x_c2 = hdr_rect.left() + body_w * 0.28;
            let x_c3_r = hdr_rect.left() + body_w * 0.68;
            let x_c4_r = hdr_rect.right() - 8.0;

            let p = ui.painter();
            p.text(Pos2::new(x_time, cy), egui::Align2::LEFT_CENTER, "TIME", egui::FontId::monospace(9.5), theme.accent_dim());
            p.text(Pos2::new(x_c2, cy), egui::Align2::LEFT_CENTER, if trade_mode { "SIDE" } else { "BID" }, egui::FontId::monospace(9.5), theme.accent_dim());
            p.text(Pos2::new(x_c3_r, cy), egui::Align2::RIGHT_CENTER, if trade_mode { "SIZE" } else { "ASK" }, egui::FontId::monospace(9.5), theme.accent_dim());
            p.text(Pos2::new(x_c4_r, cy), egui::Align2::RIGHT_CENTER, if trade_mode { "PRICE" } else { "SPREAD / LAST" }, egui::FontId::monospace(9.5), theme.accent_dim());

            let scroll_h = (body_h - hdr_h).max(40.0);
            let scroll_out = egui::ScrollArea::vertical()
                .id_salt("monitor_trade_tape_scroll")
                .max_height(scroll_h)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    if entries.is_empty() {
                        Frame::NONE.inner_margin(Margin::same(14)).show(ui, |ui| {
                            ui.label(
                                RichText::new("Waiting for live trade / quote updates.")
                                    .size(10.5)
                                    .monospace()
                                    .color(theme.muted()),
                            );
                        });
                        return;
                    }
                    for entry in entries.iter().take(MAX_TAPE_DISPLAY) {
                        let (r, _) = ui.allocate_exact_size(egui::vec2(body_w, 19.0), Sense::hover());
                        ui.painter().line_segment(
                            [Pos2::new(r.left(), r.bottom()), Pos2::new(r.right(), r.bottom())],
                            Stroke::new(0.7, theme.line_2()),
                        );
                        let rcy = r.center().y;
                        let rp = ui.painter();
                        rp.text(
                            Pos2::new(x_time, rcy),
                            egui::Align2::LEFT_CENTER,
                            format_tape_time(entry.timestamp_ms),
                            egui::FontId::monospace(9.5),
                            theme.muted(),
                        );

                        if matches!(entry.side, TradeTapeSide::Buy | TradeTapeSide::Sell) {
                            let is_buy = entry.side == TradeTapeSide::Buy;
                            rp.text(
                                Pos2::new(x_c2, rcy),
                                egui::Align2::LEFT_CENTER,
                                if is_buy { "BUY" } else { "SELL" },
                                egui::FontId::monospace(9.5),
                                if is_buy { theme.up() } else { theme.down() },
                            );
                            rp.text(
                                Pos2::new(x_c3_r, rcy),
                                egui::Align2::RIGHT_CENTER,
                                format_size(entry.size),
                                egui::FontId::monospace(9.5),
                                theme.text_2(),
                            );
                            rp.text(
                                Pos2::new(x_c4_r, rcy),
                                egui::Align2::RIGHT_CENTER,
                                format_price(entry.price),
                                egui::FontId::monospace(9.5),
                                theme.text(),
                            );
                        } else {
                            let bid_txt = entry.bid.map(format_price).unwrap_or_else(|| "—".into());
                            let ask_txt = entry.ask.map(format_price).unwrap_or_else(|| "—".into());
                            let last_col = match (entry.bid, entry.ask) {
                                (Some(b), Some(a)) if a >= b => {
                                    format!("{} / {}", format_price(a - b), format_price(entry.price))
                                }
                                _ => format!("— / {}", format_price(entry.price)),
                            };
                            rp.text(Pos2::new(x_c2, rcy), egui::Align2::LEFT_CENTER, bid_txt, egui::FontId::monospace(9.5), theme.text_2());
                            rp.text(Pos2::new(x_c3_r, rcy), egui::Align2::RIGHT_CENTER, ask_txt, egui::FontId::monospace(9.5), theme.text_2());
                            rp.text(Pos2::new(x_c4_r, rcy), egui::Align2::RIGHT_CENTER, last_col, egui::FontId::monospace(9.5), theme.text());
                        }
                    }
                });
            crate::shell::consume_scroll_if_hovered(ui, scroll_out.inner_rect);
        },
    );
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

    #[test]
    fn orderbook_panel_renders_cleanly_at_compact_and_desktop_widths() {
        let theme = OrcaTheme::default();
        let mut book = sample_book(14.0);
        book.venue = Some("BINANCE".to_string());
        book.size_unit = Some("BTC".to_string());

        for w in [200.0_f32, 280.0] {
            let ctx = egui::Context::default();
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(w, 265.0))),
                ..Default::default()
            };
            let mut observed_w = 0.0_f32;
            let full_output = ctx.run_ui(input, |ui| {
                egui::CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ui, |ui| {
                        render_orderbook_panel(ui, &theme, Some(&book), None, w, 265.0);
                        observed_w = ui.min_rect().width();
                    });
            });
            if w >= 260.0 {
                let shapes_dbg = format!("{:?}", full_output.shapes);
                assert!(shapes_dbg.contains("Bid (USD)"), "missing Bid (USD) at w={w}");
                assert!(shapes_dbg.contains("Ask (USD)"), "missing Ask (USD) at w={w}");
                assert!(
                    shapes_dbg.contains("SPREAD: 2.2 bp"),
                    "missing SPREAD: 2.2 bp at w={w}"
                );
            }
            full_output.drop_without_applying_deltas();
            assert!(
                observed_w <= w + 0.5,
                "orderbook overflow at w={w}: {observed_w}"
            );
        }
    }

    #[test]
    fn ladder_column_widths_match_legacy_18_32_32_18_split() {
        let cols = ladder_column_widths(300.0);
        assert_eq!(cols, [54.0, 96.0, 96.0, 54.0]);
        assert!((cols.iter().sum::<f32>() - 300.0).abs() < 1e-4);
    }
}
