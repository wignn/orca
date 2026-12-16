use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use egui::{Align2, Color32, CornerRadius, FontId, Frame, Margin, Pos2, Rect, RichText, Stroke, Vec2};

use crate::theme::OrcaTheme;

pub const FOOTPRINT_SNAPSHOT_LIMIT: usize = 20;
const QTY_SCALE: i128 = 100_000_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FootprintLevel {
    pub sell: i128,
    pub buy: i128,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FootprintCandle {
    pub start_ms: i64,
    pub status: String,
    pub levels: BTreeMap<i64, FootprintLevel>,
    pub poc: i64,
    pub ohlc: Option<[i64; 4]>,
    pub delta: i128,
    pub volume: i128,
    pub cumulative_delta: Option<i128>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FootprintSnapshot {
    pub symbol: String,
    pub resolution: String,
    pub status: String,
    pub ticks_per_level: i64,
    pub last_trade_ms: Option<i64>,
    pub candles: BTreeMap<i64, FootprintCandle>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FootprintProfile {
    pub levels: BTreeMap<i64, FootprintLevel>,
    pub peak: i128,
}

pub fn is_footprint_symbol(symbol: &str) -> bool {
    ticks_per_level(symbol).is_some()
}

pub fn ticks_per_level(symbol: &str) -> Option<i64> {
    match symbol.trim().to_ascii_uppercase().as_str() {
        "BTCUSDT_SPOT" => Some(1000),
        "ETHUSDT_SPOT" => Some(100),
        "SOLUSDT_SPOT" => Some(10),
        _ => None,
    }
}

pub fn normalize_footprint_resolution(tf: &str) -> &'static str {
    match tf.trim().to_ascii_lowercase().as_str() {
        "1" | "1m" => "1m",
        "15" | "15m" => "15m",
        _ => "5m",
    }
}

pub fn resolution_width_ms(res: &str) -> Option<i64> {
    match res.trim() {
        "1m" => Some(60_000),
        "5m" => Some(300_000),
        "15m" => Some(900_000),
        _ => None,
    }
}

fn parse_scaled_int(value: &serde_json::Value) -> Result<i128, String> {
    let raw = value
        .as_str()
        .ok_or_else(|| "Invalid Footprint quantity".to_string())?;
    if raw.is_empty() || raw.len() > 21 {
        return Err("Invalid Footprint quantity".to_string());
    }
    let digits = raw.strip_prefix('-').unwrap_or(raw);
    if digits.is_empty() || digits.len() > 20 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err("Invalid Footprint quantity".to_string());
    }
    raw.parse::<i128>()
        .map_err(|_| "Invalid Footprint quantity".to_string())
}

fn parse_non_neg_i64(value: &serde_json::Value) -> Result<i64, String> {
    let n = value
        .as_i64()
        .ok_or_else(|| "Invalid Footprint coordinate".to_string())?;
    if n < 0 {
        return Err("Invalid Footprint coordinate".to_string());
    }
    Ok(n)
}

pub fn parse_footprint_snapshot(
    input: &serde_json::Value,
    symbol: &str,
    resolution: &str,
) -> Result<FootprintSnapshot, String> {
    let raw = input
        .as_object()
        .ok_or_else(|| "Invalid Footprint snapshot".to_string())?;
    let canonical_sym = symbol.trim().to_ascii_uppercase();
    let expected_ticks = ticks_per_level(&canonical_sym)
        .ok_or_else(|| format!("Unsupported Footprint symbol: {symbol}"))?;
    let width_ms = resolution_width_ms(resolution)
        .ok_or_else(|| format!("Unsupported Footprint resolution: {resolution}"))?;

    let raw_sym = raw
        .get("symbol")
        .and_then(|v| v.as_str())
        .unwrap_or_default();
    let raw_res = raw
        .get("resolution")
        .and_then(|v| v.as_str())
        .unwrap_or_default();
    let price_scale = raw.get("price_scale").and_then(|v| v.as_i64());
    let qty_scale = raw.get("quantity_scale").and_then(|v| v.as_i64());
    let raw_ticks = raw.get("ticks_per_level").and_then(|v| v.as_i64());
    let status = raw
        .get("status")
        .and_then(|v| v.as_str())
        .unwrap_or_default();

    if !raw_sym.eq_ignore_ascii_case(&canonical_sym)
        || raw_res != resolution
        || price_scale != Some(2)
        || qty_scale != Some(8)
        || raw_ticks != Some(expected_ticks)
        || !matches!(status, "Live" | "Incomplete" | "Reconnecting")
    {
        return Err("Invalid Footprint snapshot header".to_string());
    }

    let last_trade_ms = match raw.get("last_trade_ms") {
        None | Some(serde_json::Value::Null) => None,
        Some(val) => Some(parse_non_neg_i64(val)?),
    };

    let raw_candles = raw
        .get("candles")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "Invalid Footprint candles".to_string())?;
    if raw_candles.len() > FOOTPRINT_SNAPSHOT_LIMIT {
        return Err("Footprint snapshot exceeds candle limit".to_string());
    }

    let mut candles = BTreeMap::new();
    for item in raw_candles {
        let obj = item
            .as_object()
            .ok_or_else(|| "Invalid Footprint candle".to_string())?;
        let start_ms = parse_non_neg_i64(
            obj.get("start_ms")
                .ok_or_else(|| "Invalid Footprint candle timestamp".to_string())?,
        )?;
        if start_ms % width_ms != 0 || candles.contains_key(&start_ms) {
            return Err("Invalid Footprint candle timestamp alignment".to_string());
        }
        let candle_status = obj
            .get("status")
            .and_then(|v| v.as_str())
            .ok_or_else(|| "Invalid Footprint candle status".to_string())?;
        if !matches!(candle_status, "Complete" | "Incomplete") {
            return Err("Invalid Footprint candle status".to_string());
        }
        let raw_levels = obj
            .get("levels")
            .and_then(|v| v.as_array())
            .ok_or_else(|| "Invalid Footprint levels".to_string())?;
        if raw_levels.is_empty() {
            return Err("Footprint candle has no levels".to_string());
        }

        let mut levels = BTreeMap::new();
        for row in raw_levels {
            let tuple = row
                .as_array()
                .ok_or_else(|| "Invalid Footprint level".to_string())?;
            if tuple.len() != 3 {
                return Err("Invalid Footprint level tuple".to_string());
            }
            let price = parse_non_neg_i64(&tuple[0])?;
            let sell = parse_scaled_int(&tuple[1])?;
            let buy = parse_scaled_int(&tuple[2])?;
            if price % expected_ticks != 0
                || sell < 0
                || buy < 0
                || sell.saturating_add(buy) == 0
                || levels.contains_key(&price)
            {
                return Err("Invalid Footprint level data".to_string());
            }
            levels.insert(price, FootprintLevel { sell, buy });
        }

        let poc = parse_non_neg_i64(
            obj.get("poc")
                .ok_or_else(|| "Invalid Footprint POC".to_string())?,
        )?;
        if !levels.contains_key(&poc) {
            return Err("Footprint POC missing from levels".to_string());
        }

        let ohlc = match obj.get("ohlc") {
            None | Some(serde_json::Value::Null) => None,
            Some(val) => {
                let arr = val
                    .as_array()
                    .ok_or_else(|| "Invalid Footprint OHLC".to_string())?;
                if arr.len() != 4 {
                    return Err("Invalid Footprint OHLC".to_string());
                }
                let o = parse_non_neg_i64(&arr[0])?;
                let h = parse_non_neg_i64(&arr[1])?;
                let l = parse_non_neg_i64(&arr[2])?;
                let c = parse_non_neg_i64(&arr[3])?;
                if h < o.max(c)
                    || l > o.min(c)
                    || !levels.contains_key(&o)
                    || !levels.contains_key(&h)
                    || !levels.contains_key(&l)
                    || !levels.contains_key(&c)
                {
                    return Err("Invalid Footprint OHLC consistency".to_string());
                }
                Some([o, h, l, c])
            }
        };

        let delta = parse_scaled_int(
            obj.get("delta")
                .ok_or_else(|| "Invalid Footprint delta".to_string())?,
        )?;
        let volume = parse_scaled_int(
            obj.get("volume")
                .ok_or_else(|| "Invalid Footprint volume".to_string())?,
        )?;
        let cumulative_delta = match obj.get("cumulative_delta") {
            None | Some(serde_json::Value::Null) => None,
            Some(v) => Some(parse_scaled_int(v)?),
        };

        candles.insert(
            start_ms,
            FootprintCandle {
                start_ms,
                status: candle_status.to_string(),
                levels,
                poc,
                ohlc,
                delta,
                volume,
                cumulative_delta,
            },
        );
    }

    Ok(FootprintSnapshot {
        symbol: canonical_sym,
        resolution: resolution.to_string(),
        status: status.to_string(),
        ticks_per_level: expected_ticks,
        last_trade_ms,
        candles,
    })
}

pub fn format_scaled_qty(value: i128) -> String {
    let abs = value.unsigned_abs();
    let scale = QTY_SCALE as u128;
    let whole = abs / scale;
    let frac = abs % scale;
    let sign = if value < 0 { "-" } else { "" };
    if frac == 0 {
        format!("{sign}{whole}")
    } else {
        let padded = format!("{frac:08}");
        let trimmed = padded.trim_end_matches('0');
        format!("{sign}{whole}.{trimmed}")
    }
}

pub fn compute_footprint_profile(snapshot: &FootprintSnapshot) -> FootprintProfile {
    let mut levels: BTreeMap<i64, FootprintLevel> = BTreeMap::new();
    let mut peak: i128 = 0;
    for candle in snapshot.candles.values() {
        for (&price, lvl) in &candle.levels {
            let entry = levels.entry(price).or_insert(FootprintLevel { sell: 0, buy: 0 });
            entry.sell = entry.sell.saturating_add(lvl.sell);
            entry.buy = entry.buy.saturating_add(lvl.buy);
            let total = entry.sell.saturating_add(entry.buy);
            if total > peak {
                peak = total;
            }
        }
    }
    FootprintProfile { levels, peak }
}

pub fn has_buy_imbalance(candle: &FootprintCandle, price_ticks: i64, step_ticks: i64) -> bool {
    let Some(cur) = candle.levels.get(&price_ticks) else {
        return false;
    };
    let Some(lower_price) = price_ticks.checked_sub(step_ticks) else {
        return false;
    };
    let Some(lower) = candle.levels.get(&lower_price) else {
        return false;
    };
    lower.sell > 0 && cur.buy >= lower.sell.saturating_mul(3)
}

pub fn has_sell_imbalance(candle: &FootprintCandle, price_ticks: i64, step_ticks: i64) -> bool {
    let Some(cur) = candle.levels.get(&price_ticks) else {
        return false;
    };
    let Some(upper_price) = price_ticks.checked_add(step_ticks) else {
        return false;
    };
    let Some(upper) = candle.levels.get(&upper_price) else {
        return false;
    };
    upper.buy > 0 && cur.sell >= upper.buy.saturating_mul(3)
}

pub fn render_footprint_canvas(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    snapshot: Option<&FootprintSnapshot>,
    status_note: Option<&str>,
    show_profile: bool,
) {
    Frame::NONE
        .fill(theme.bar())
        .stroke(Stroke::new(1.0, theme.line()))
        .inner_margin(Margin::symmetric(8, 4))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("FOOTPRINT CLUSTER")
                        .size(10.5)
                        .strong()
                        .monospace()
                        .color(theme.accent()),
                );
                if let Some(snap) = snapshot {
                    let status_color = match snap.status.as_str() {
                        "Live" => theme.up(),
                        "Reconnecting" => theme.down(),
                        _ => theme.warn(),
                    };
                    ui.label(
                        RichText::new(format!(
                            "{} · {} · {} · STEP ${:.2} · {} CANDLES",
                            snap.symbol,
                            snap.resolution,
                            snap.status.to_ascii_uppercase(),
                            snap.ticks_per_level as f64 / 100.0,
                            snap.candles.len()
                        ))
                        .size(10.0)
                        .monospace()
                        .color(status_color),
                    );
                }
                if let Some(note) = status_note {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(note).size(10.0).monospace().color(theme.warn()));
                    });
                }
            });
        });

    ui.add_space(4.0);
    let avail = Vec2::new(ui.available_width().max(200.0), ui.available_height().max(220.0));
    let (rect, _response) = ui.allocate_exact_size(avail, egui::Sense::hover());
    let painter = ui.painter_at(rect);

    painter.rect_filled(rect, CornerRadius::same(2), theme.bg());
    painter.rect_stroke(
        rect,
        CornerRadius::same(2),
        Stroke::new(1.0, theme.line()),
        egui::StrokeKind::Inside,
    );

    let Some(snap) = snapshot else {
        let msg = status_note.unwrap_or(
            "NO FOOTPRINT SNAPSHOT — Supported spot markets: BTCUSDT_SPOT, ETHUSDT_SPOT, SOLUSDT_SPOT (1m / 5m / 15m)",
        );
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            msg,
            FontId::monospace(11.5),
            theme.muted(),
        );
        return;
    };

    if snap.candles.is_empty() {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "Waiting for executed Footprint trades...",
            FontId::monospace(11.5),
            theme.muted(),
        );
        return;
    }

    let profile = compute_footprint_profile(snap);
    if profile.levels.is_empty() {
        return;
    }

    let min_price = *profile.levels.keys().next().unwrap_or(&0);
    let max_price = *profile.levels.keys().next_back().unwrap_or(&0);
    let step = snap.ticks_per_level.max(1);
    let span_rows = ((max_price - min_price) / step + 1).max(1) as usize;

    let price_levels: Vec<i64> = if span_rows <= 64 {
        let mut v = Vec::with_capacity(span_rows);
        let mut p = max_price;
        while p >= min_price {
            v.push(p);
            if p < min_price + step {
                break;
            }
            p -= step;
        }
        v
    } else {
        profile.levels.keys().copied().rev().take(64).collect()
    };

    let axis_w = 68.0_f32;
    let profile_w = if show_profile { 74.0_f32 } else { 0.0 };
    let footer_h = 54.0_f32;
    let time_h = 18.0_f32;

    let inner = rect.shrink(6.0);
    let plot_w = (inner.width() - axis_w - profile_w).max(80.0);
    let plot_h = (inner.height() - footer_h - time_h).max(80.0);

    let plot_rect = Rect::from_min_size(inner.min, Vec2::new(plot_w, plot_h));
    let profile_rect = Rect::from_min_size(
        Pos2::new(plot_rect.right(), plot_rect.top()),
        Vec2::new(profile_w, plot_h),
    );
    let axis_rect = Rect::from_min_size(
        Pos2::new(plot_rect.right() + profile_w, plot_rect.top()),
        Vec2::new(axis_w, plot_h),
    );
    let time_rect = Rect::from_min_size(
        Pos2::new(plot_rect.left(), plot_rect.bottom()),
        Vec2::new(plot_w, time_h),
    );
    let summary_rect = Rect::from_min_size(
        Pos2::new(plot_rect.left(), time_rect.bottom()),
        Vec2::new(plot_w, footer_h),
    );

    let row_count = price_levels.len().max(1) as f32;
    let row_h = (plot_rect.height() / row_count).max(8.0);
    let plot_painter = painter.with_clip_rect(plot_rect);

    // Draw horizontal level separators + right price axis labels
    let axis_painter = painter.with_clip_rect(axis_rect);
    for (idx, &price) in price_levels.iter().enumerate() {
        let y = plot_rect.top() + idx as f32 * row_h;
        if y > plot_rect.bottom() {
            break;
        }
        plot_painter.line_segment(
            [Pos2::new(plot_rect.left(), y), Pos2::new(plot_rect.right(), y)],
            Stroke::new(0.5, theme.line()),
        );
        if row_h >= 11.0 || idx % 2 == 0 {
            axis_painter.text(
                Pos2::new(axis_rect.right() - 4.0, y + row_h * 0.5),
                Align2::RIGHT_CENTER,
                format!("{:.2}", price as f64 / 100.0),
                FontId::monospace(9.5),
                theme.text_2(),
            );
        }
    }

    // Candle columns
    let candles: Vec<&FootprintCandle> = snap.candles.values().collect();
    let col_count = candles.len().max(1) as f32;
    let col_w = (plot_rect.width() / col_count).max(24.0);

    let summary_painter = painter.with_clip_rect(summary_rect);
    let time_painter = painter.with_clip_rect(time_rect);

    // Draw summary row backgrounds
    painter.rect_filled(summary_rect, CornerRadius::ZERO, theme.bar_2());
    painter.rect_stroke(
        summary_rect,
        CornerRadius::ZERO,
        Stroke::new(1.0, theme.line()),
        egui::StrokeKind::Inside,
    );

    for (col_idx, candle) in candles.iter().enumerate() {
        let x0 = plot_rect.left() + col_idx as f32 * col_w;
        let col_rect = Rect::from_min_size(Pos2::new(x0, plot_rect.top()), Vec2::new(col_w, plot_h));
        plot_painter.line_segment(
            [Pos2::new(x0, plot_rect.top()), Pos2::new(x0, plot_rect.bottom())],
            Stroke::new(0.6, theme.line()),
        );

        let candle_peak = candle
            .levels
            .values()
            .map(|l| l.sell.saturating_add(l.buy))
            .max()
            .unwrap_or(1)
            .max(1);

        for (row_idx, &price) in price_levels.iter().enumerate() {
            let y0 = plot_rect.top() + row_idx as f32 * row_h;
            if y0 >= plot_rect.bottom() {
                break;
            }
            let Some(level) = candle.levels.get(&price) else {
                continue;
            };
            let cell_rect = Rect::from_min_size(
                Pos2::new(x0 + 2.0, y0 + 0.5),
                Vec2::new((col_w - 4.0).max(4.0), (row_h - 1.0).max(2.0)),
            );

            let buy_imb = has_buy_imbalance(candle, price, step);
            let sell_imb = has_sell_imbalance(candle, price, step);
            let intensity = ((level.sell.saturating_add(level.buy) as f64) / (candle_peak as f64))
                .clamp(0.08, 0.55) as f32;

            let bg = if buy_imb && sell_imb {
                theme.accent().gamma_multiply(0.32)
            } else if buy_imb {
                theme.up().gamma_multiply(0.28)
            } else if sell_imb {
                theme.down().gamma_multiply(0.28)
            } else {
                theme.bar().gamma_multiply(intensity + 0.3)
            };
            plot_painter.rect_filled(cell_rect, CornerRadius::same(1), bg);

            if price == candle.poc {
                plot_painter.rect_stroke(
                    cell_rect,
                    CornerRadius::same(1),
                    Stroke::new(1.2, theme.accent()),
                    egui::StrokeKind::Inside,
                );
            }

            if row_h >= 11.5 && col_w >= 46.0 {
                let sell_txt = format_scaled_qty(level.sell);
                let buy_txt = format_scaled_qty(level.buy);
                plot_painter.text(
                    Pos2::new(cell_rect.left() + 3.0, cell_rect.center().y),
                    Align2::LEFT_CENTER,
                    sell_txt,
                    FontId::monospace(9.0),
                    if sell_imb { theme.down() } else { theme.text_2() },
                );
                plot_painter.text(
                    Pos2::new(cell_rect.right() - 3.0, cell_rect.center().y),
                    Align2::RIGHT_CENTER,
                    buy_txt,
                    FontId::monospace(9.0),
                    if buy_imb { theme.up() } else { theme.text_2() },
                );
            }
        }

        // OHLC marker strip on left edge of column
        if let Some([open, _high, _low, close]) = candle.ohlc {
            if let (Some(o_idx), Some(c_idx)) = (
                price_levels.iter().position(|&p| p == open),
                price_levels.iter().position(|&p| p == close),
            ) {
                let oy = plot_rect.top() + (o_idx as f32 + 0.5) * row_h;
                let cy = plot_rect.top() + (c_idx as f32 + 0.5) * row_h;
                let top_y = oy.min(cy);
                let h = (oy - cy).abs().max(3.0);
                let body_color = if close >= open { theme.up() } else { theme.down() };
                plot_painter.rect_filled(
                    Rect::from_min_size(Pos2::new(x0 + 1.0, top_y), Vec2::new(2.5, h)),
                    CornerRadius::ZERO,
                    body_color,
                );
            }
        }

        // Timestamp label
        let ts_label = DateTime::<Utc>::from_timestamp_millis(candle.start_ms)
            .map(|dt| dt.format("%H:%M").to_string())
            .unwrap_or_else(|| "--:--".to_string());
        time_painter.text(
            Pos2::new(col_rect.center().x, time_rect.center().y),
            Align2::CENTER_CENTER,
            ts_label,
            FontId::monospace(9.0),
            theme.muted(),
        );

        // Summary metrics: DELTA / VOL / CUM
        let delta_color = if candle.delta >= 0 { theme.up() } else { theme.down() };
        let cum_txt = candle
            .cumulative_delta
            .map(format_scaled_qty)
            .unwrap_or_else(|| "—".to_string());
        let cum_color = match candle.cumulative_delta {
            Some(c) if c >= 0 => theme.up(),
            Some(_) => theme.down(),
            None => theme.muted(),
        };
        let cx = col_rect.center().x;
        summary_painter.text(
            Pos2::new(cx, summary_rect.top() + 10.0),
            Align2::CENTER_CENTER,
            format!("D {}", format_scaled_qty(candle.delta)),
            FontId::monospace(9.0),
            delta_color,
        );
        summary_painter.text(
            Pos2::new(cx, summary_rect.top() + 26.0),
            Align2::CENTER_CENTER,
            format!("V {}", format_scaled_qty(candle.volume)),
            FontId::monospace(9.0),
            theme.text_2(),
        );
        summary_painter.text(
            Pos2::new(cx, summary_rect.top() + 42.0),
            Align2::CENTER_CENTER,
            format!("C {cum_txt}"),
            FontId::monospace(9.0),
            cum_color,
        );
    }

    // Optional Volume Profile pane on the right of the cluster plot
    if show_profile && profile_rect.width() > 16.0 {
        let prof_painter = painter.with_clip_rect(profile_rect);
        prof_painter.rect_filled(profile_rect, CornerRadius::ZERO, theme.panel());
        prof_painter.line_segment(
            [profile_rect.left_top(), profile_rect.left_bottom()],
            Stroke::new(1.0, theme.line()),
        );
        let peak = profile.peak.max(1) as f64;
        for (row_idx, &price) in price_levels.iter().enumerate() {
            let y0 = profile_rect.top() + row_idx as f32 * row_h;
            if y0 >= profile_rect.bottom() {
                break;
            }
            let Some(lvl) = profile.levels.get(&price) else {
                continue;
            };
            let total = lvl.sell.saturating_add(lvl.buy) as f64;
            let bar_w = ((total / peak) as f32 * (profile_rect.width() - 6.0)).max(2.0);
            let bar_rect = Rect::from_min_size(
                Pos2::new(profile_rect.right() - 2.0 - bar_w, y0 + 1.0),
                Vec2::new(bar_w, (row_h - 2.0).max(2.0)),
            );
            let color = if lvl.sell.saturating_add(lvl.buy) == profile.peak {
                theme.accent()
            } else if lvl.buy >= lvl.sell {
                Color32::from_rgba_unmultiplied(theme.up().r(), theme.up().g(), theme.up().b(), 145)
            } else {
                Color32::from_rgba_unmultiplied(theme.down().r(), theme.down().g(), theme.down().b(), 145)
            };
            prof_painter.rect_filled(bar_rect, CornerRadius::same(1), color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_footprint_snapshot_validates_schema_computes_profile_and_formats_qty() {
        assert!(is_footprint_symbol("BTCUSDT_SPOT"));
        assert!(is_footprint_symbol(" ethusdt_spot "));
        assert!(!is_footprint_symbol("XAUUSD"));
        assert_eq!(ticks_per_level("BTCUSDT_SPOT"), Some(1000));
        assert_eq!(ticks_per_level("ETHUSDT_SPOT"), Some(100));
        assert_eq!(ticks_per_level("SOLUSDT_SPOT"), Some(10));
        assert_eq!(normalize_footprint_resolution("1"), "1m");
        assert_eq!(normalize_footprint_resolution("5"), "5m");
        assert_eq!(normalize_footprint_resolution("15m"), "15m");
        assert_eq!(resolution_width_ms("5m"), Some(300_000));

        assert_eq!(format_scaled_qty(125_000_000), "1.25");
        assert_eq!(format_scaled_qty(0), "0");
        assert_eq!(format_scaled_qty(-50_000_000), "-0.5");

        let payload = serde_json::json!({
            "symbol": "BTCUSDT_SPOT",
            "resolution": "5m",
            "price_scale": 2,
            "quantity_scale": 8,
            "ticks_per_level": 1000,
            "status": "Live",
            "last_trade_ms": 1_700_000_400_000_i64,
            "candles": [
                {
                    "start_ms": 1_700_000_100_000_i64,
                    "status": "Complete",
                    "levels": [
                        [6_000_000, "100000000", "400000000"],
                        [6_001_000, "50000000", "350000000"]
                    ],
                    "poc": 6_000_000,
                    "ohlc": [6_000_000, 6_001_000, 6_000_000, 6_001_000],
                    "delta": "600000000",
                    "volume": "900000000",
                    "cumulative_delta": "600000000"
                }
            ]
        });

        let snap = parse_footprint_snapshot(&payload, "BTCUSDT_SPOT", "5m")
            .expect("valid footprint snapshot should parse");
        assert_eq!(snap.candles.len(), 1);
        let candle = snap.candles.get(&1_700_000_100_000).unwrap();
        assert!(has_buy_imbalance(candle, 6_001_000, 1000));
        assert!(!has_sell_imbalance(candle, 6_000_000, 1000));

        let profile = compute_footprint_profile(&snap);
        assert_eq!(profile.peak, 500_000_000);
        assert_eq!(profile.levels.len(), 2);

        let bad_payload = serde_json::json!({
            "symbol": "BTCUSDT_SPOT",
            "resolution": "5m",
            "price_scale": 3,
            "quantity_scale": 8,
            "ticks_per_level": 1000,
            "status": "Live",
            "last_trade_ms": null,
            "candles": []
        });
        assert!(parse_footprint_snapshot(&bad_payload, "BTCUSDT_SPOT", "5m").is_err());
    }
}
