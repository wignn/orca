use serde_json::{json, Value};

use super::BarSnapshot;
fn calculate_ema_series(values: &[f64], period: usize) -> Vec<f64> {
    if values.is_empty() || period == 0 {
        return Vec::new();
    }
    let k = 2.0 / (period as f64 + 1.0);
    let mut out = Vec::with_capacity(values.len());
    out.push(values[0]);
    for &v in &values[1..] {
        let prev = *out.last().unwrap_or(&v);
        out.push(v * k + prev * (1.0 - k));
    }
    out
}

fn calculate_rsi(closes: &[f64], period: usize) -> Option<f64> {
    if closes.len() <= period || period == 0 {
        return None;
    }
    let mut gains = 0.0;
    let mut losses = 0.0;
    for i in 1..=period {
        let diff = closes[i] - closes[i - 1];
        if diff >= 0.0 {
            gains += diff;
        } else {
            losses -= diff;
        }
    }
    let mut avg_gain = gains / period as f64;
    let mut avg_loss = losses / period as f64;
    for i in (period + 1)..closes.len() {
        let diff = closes[i] - closes[i - 1];
        if diff >= 0.0 {
            avg_gain = (avg_gain * (period - 1) as f64 + diff) / period as f64;
            avg_loss = (avg_loss * (period - 1) as f64) / period as f64;
        } else {
            avg_gain = (avg_gain * (period - 1) as f64) / period as f64;
            avg_loss = (avg_loss * (period - 1) as f64 - diff) / period as f64;
        }
    }
    if avg_loss <= 1e-12 {
        return Some(100.0);
    }
    let rs = avg_gain / avg_loss;
    Some(((100.0 - 100.0 / (1.0 + rs)) * 100.0).round() / 100.0)
}

fn calculate_atr(bars: &[BarSnapshot], period: usize) -> Option<f64> {
    if bars.len() < 2 || period == 0 {
        return None;
    }
    let mut trs = Vec::with_capacity(bars.len() - 1);
    for i in 1..bars.len() {
        let hl = (bars[i].high - bars[i].low).abs();
        let hc = (bars[i].high - bars[i - 1].close).abs();
        let lc = (bars[i].low - bars[i - 1].close).abs();
        trs.push(hl.max(hc).max(lc));
    }
    let start = trs.len().saturating_sub(period);
    let slice = &trs[start..];
    (!slice.is_empty()).then(|| slice.iter().sum::<f64>() / slice.len() as f64)
}

pub fn compute_technical_analysis(
    bars: &[BarSnapshot],
    symbol: &str,
    timeframe: &str,
    lookback: usize,
) -> Value {
    compute_technical_analysis_with_recent(bars, symbol, timeframe, lookback, 24)
}

pub(super) fn compute_technical_analysis_with_recent(
    bars: &[BarSnapshot],
    symbol: &str,
    timeframe: &str,
    lookback: usize,
    recent_limit: usize,
) -> Value {
    let take_n = lookback.clamp(20, 500);
    let start = bars.len().saturating_sub(take_n);
    let slice = &bars[start..];
    if slice.is_empty() {
        return json!({
            "available": false,
            "symbol": symbol,
            "timeframe": timeframe,
            "error": "No OHLCV bars loaded for this instrument",
        });
    }

    let closes: Vec<f64> = slice.iter().map(|b| b.close).collect();
    let current = slice.last().expect("non-empty bars");
    let current_price = current.close;

    let ema20_arr = calculate_ema_series(&closes, 20);
    let ema50_arr = calculate_ema_series(&closes, 50);
    let ema200_arr = calculate_ema_series(&closes, 200);
    let ema20 = ema20_arr.last().copied();
    let ema50 = ema50_arr.last().copied();
    let ema200 = (slice.len() >= 100).then(|| ema200_arr.last().copied()).flatten();
    let rsi14 = calculate_rsi(&closes, 14);
    let atr14 = calculate_atr(slice, 14).unwrap_or_else(|| (current.high - current.low).abs().max(current_price * 0.002));

    // Bollinger Bands (20, 2.0)
    let bb = if slice.len() >= 20 {
        let win = &closes[closes.len() - 20..];
        let basis = win.iter().sum::<f64>() / 20.0;
        let var = win.iter().map(|c| (c - basis).powi(2)).sum::<f64>() / 20.0;
        let stdev = var.sqrt();
        let upper = basis + 2.0 * stdev;
        let lower = basis - 2.0 * stdev;
        let width_pct = if basis > 0.0 {
            ((upper - lower) / basis) * 100.0
        } else {
            0.0
        };
        json!({ "basis": basis, "upper": upper, "lower": lower, "bandwidthPct": width_pct })
    } else {
        Value::Null
    };

    // Anchored Window VWAP (last 48 bars or full slice if smaller)
    let vwap_start = slice.len().saturating_sub(48);
    let vwap_slice = &slice[vwap_start..];
    let mut pv = 0.0;
    let mut vol_sum = 0.0;
    let mut tp_vals = Vec::with_capacity(vwap_slice.len());
    for b in vwap_slice {
        let tp = (b.high + b.low + b.close) / 3.0;
        let v = if b.volume > 0.0 { b.volume } else { 1.0 };
        pv += tp * v;
        vol_sum += v;
        tp_vals.push((tp, v));
    }
    let vwap = if vol_sum > 0.0 { pv / vol_sum } else { current_price };
    let vwap_var = if vol_sum > 0.0 {
        tp_vals
            .iter()
            .map(|(tp, v)| (tp - vwap).powi(2) * v)
            .sum::<f64>()
            / vol_sum
    } else {
        0.0
    };
    let vwap_sd = vwap_var.sqrt();

    // 3-bar left/right fractal Swing Highs & Lows
    let mut swing_highs: Vec<(usize, i64, f64)> = Vec::new();
    let mut swing_lows: Vec<(usize, i64, f64)> = Vec::new();
    let lr = 3usize;
    if slice.len() > lr * 2 {
        for i in lr..(slice.len() - lr) {
            let hi = slice[i].high;
            let lo = slice[i].low;
            let is_hi = (1..=lr).all(|j| slice[i - j].high <= hi && slice[i + j].high < hi);
            let is_lo = (1..=lr).all(|j| slice[i - j].low >= lo && slice[i + j].low > lo);
            if is_hi {
                swing_highs.push((i, slice[i].timestamp_secs, hi));
            }
            if is_lo {
                swing_lows.push((i, slice[i].timestamp_secs, lo));
            }
        }
    }

    // Dealing range & Premium / Discount
    let range_high = slice
        .iter()
        .map(|b| b.high)
        .fold(f64::NEG_INFINITY, f64::max);
    let range_low = slice.iter().map(|b| b.low).fold(f64::INFINITY, f64::min);
    let equilibrium = (range_high + range_low) * 0.5;
    let range_span = (range_high - range_low).max(1e-9);
    let range_pos_pct = ((current_price - range_low) / range_span) * 100.0;
    let zone_location = if current_price >= equilibrium {
        "PREMIUM"
    } else {
        "DISCOUNT"
    };

    // Market Structure (HH/HL vs LH/LL + BOS/CHoCH)
    let trend = match (
        swing_highs.iter().rev().take(2).collect::<Vec<_>>().as_slice(),
        swing_lows.iter().rev().take(2).collect::<Vec<_>>().as_slice(),
    ) {
        ([h2, h1], [l2, l1]) => {
            if h2.2 > h1.2 && l2.2 > l1.2 {
                "BULLISH"
            } else if h2.2 < h1.2 && l2.2 < l1.2 {
                "BEARISH"
            } else if let (Some(e20), Some(e50)) = (ema20, ema50) {
                if current_price > e20 && e20 > e50 {
                    "BULLISH"
                } else if current_price < e20 && e20 < e50 {
                    "BEARISH"
                } else {
                    "RANGING"
                }
            } else {
                "RANGING"
            }
        }
        _ => match (ema20, ema50) {
            (Some(e20), Some(e50)) if current_price > e20 && e20 > e50 => "BULLISH",
            (Some(e20), Some(e50)) if current_price < e20 && e20 < e50 => "BEARISH",
            _ => "RANGING",
        },
    };

    let mut structure_events = Vec::new();
    if let Some((_, ts, price)) = swing_highs.last().copied() {
        let broken = current_price > price;
        structure_events.push(json!({
            "label": if broken && trend == "BEARISH" { "CHoCH_UP" } else if broken { "BOS_UP" } else { "SWING_HIGH" },
            "price": price,
            "timestamp": ts,
            "broken": broken
        }));
    }
    if let Some((_, ts, price)) = swing_lows.last().copied() {
        let broken = current_price < price;
        structure_events.push(json!({
            "label": if broken && trend == "BULLISH" { "CHoCH_DOWN" } else if broken { "BOS_DOWN" } else { "SWING_LOW" },
            "price": price,
            "timestamp": ts,
            "broken": broken
        }));
    }

    // Unmitigated Fair Value Gaps (FVG) & Institutional Order Blocks (OB)
    let mut fvgs = Vec::new();
    let mut order_blocks = Vec::new();
    if slice.len() >= 4 {
        for i in 2..slice.len() {
            // Bullish FVG: bar[i].low > bar[i-2].high
            if slice[i].low > slice[i - 2].high {
                let top = slice[i].low;
                let bottom = slice[i - 2].high;
                let gap = top - bottom;
                let mitigated = slice[(i + 1)..].iter().any(|b| b.low <= bottom);
                if gap >= atr14 * 0.15 && !mitigated {
                    fvgs.push(json!({
                        "type": "bullish_fvg",
                        "timestamp": slice[i - 1].timestamp_secs,
                        "upper": top,
                        "lower": bottom,
                    }));
                }
            }
            // Bearish FVG: bar[i].high < bar[i-2].low
            if slice[i].high < slice[i - 2].low {
                let top = slice[i - 2].low;
                let bottom = slice[i].high;
                let gap = top - bottom;
                let mitigated = slice[(i + 1)..].iter().any(|b| b.high >= top);
                if gap >= atr14 * 0.15 && !mitigated {
                    fvgs.push(json!({
                        "type": "bearish_fvg",
                        "timestamp": slice[i - 1].timestamp_secs,
                        "upper": top,
                        "lower": bottom,
                    }));
                }
            }

            // Displacement Order Blocks
            let disp = &slice[i];
            let prev = &slice[i - 1];
            let body = (disp.close - disp.open).abs();
            if body >= atr14 * 1.1 {
                if disp.close > disp.open && prev.close < prev.open {
                    let invalidated = slice[(i + 1)..].iter().any(|b| b.close < prev.low);
                    if !invalidated {
                        order_blocks.push(json!({
                            "type": "order_block_bull",
                            "timestamp": prev.timestamp_secs,
                            "upper": prev.high.max(prev.open),
                            "lower": prev.low,
                        }));
                    }
                } else if disp.close < disp.open && prev.close > prev.open {
                    let invalidated = slice[(i + 1)..].iter().any(|b| b.close > prev.high);
                    if !invalidated {
                        order_blocks.push(json!({
                            "type": "order_block_bear",
                            "timestamp": prev.timestamp_secs,
                            "upper": prev.high,
                            "lower": prev.low.min(prev.open),
                        }));
                    }
                }
            }
        }
    }

    // Equal Highs / Equal Lows liquidity pools
    let tol = atr14 * 0.2;
    let mut bsl_pools = Vec::new();
    for i in 0..swing_highs.len() {
        for j in (i + 1)..swing_highs.len() {
            if (swing_highs[i].2 - swing_highs[j].2).abs() <= tol {
                bsl_pools.push(json!({
                    "price": (swing_highs[i].2 + swing_highs[j].2) * 0.5,
                    "ts1": swing_highs[i].1,
                    "ts2": swing_highs[j].1,
                }));
            }
        }
    }
    let mut ssl_pools = Vec::new();
    for i in 0..swing_lows.len() {
        for j in (i + 1)..swing_lows.len() {
            if (swing_lows[i].2 - swing_lows[j].2).abs() <= tol {
                ssl_pools.push(json!({
                    "price": (swing_lows[i].2 + swing_lows[j].2) * 0.5,
                    "ts1": swing_lows[i].1,
                    "ts2": swing_lows[j].1,
                }));
            }
        }
    }

    let interval_secs = if slice.len() >= 2 {
        (slice[slice.len() - 1].timestamp_secs - slice[slice.len() - 2].timestamp_secs).max(60)
    } else {
        300
    };
    let latest_ts = current.timestamp_secs;
    let recent_start = slice.len().saturating_sub(recent_limit);
    let recent_candles: Vec<Value> = slice[recent_start..]
        .iter()
        .map(|b| {
            json!({
                "ts": b.timestamp_secs,
                "o": b.open,
                "h": b.high,
                "l": b.low,
                "c": b.close,
                "v": b.volume,
            })
        })
        .collect();

    json!({
        "available": true,
        "symbol": symbol,
        "timeframe": timeframe,
        "candleCount": slice.len(),
        "barIntervalSecs": interval_secs,
        "oldestTimestamp": slice.first().map(|b| b.timestamp_secs),
        "latestTimestamp": latest_ts,
        "suggestedFutureEndTs": latest_ts + interval_secs * 18,
        "currentPrice": current_price,
        "trend": trend,
        "indicators": {
            "ema20": ema20,
            "ema50": ema50,
            "ema200": ema200,
            "rsi14": rsi14,
            "atr14": atr14,
            "bollingerBands": bb,
            "vwap": {
                "basis": vwap,
                "upper1sd": vwap + vwap_sd,
                "lower1sd": vwap - vwap_sd,
                "anchorTs": vwap_slice.first().map(|b| b.timestamp_secs),
            }
        },
        "dealingRange": {
            "high": range_high,
            "low": range_low,
            "equilibrium50": equilibrium,
            "fib618Discount": range_high - range_span * 0.618,
            "fib786Discount": range_high - range_span * 0.786,
            "fib618Premium": range_low + range_span * 0.618,
            "fib786Premium": range_low + range_span * 0.786,
            "zoneLocation": zone_location,
            "rangePositionPct": (range_pos_pct * 10.0).round() / 10.0,
        },
        "swingHighs": swing_highs.iter().rev().take(10).rev().map(|(_, ts, p)| json!({"timestamp": ts, "price": p})).collect::<Vec<_>>(),
        "swingLows": swing_lows.iter().rev().take(10).rev().map(|(_, ts, p)| json!({"timestamp": ts, "price": p})).collect::<Vec<_>>(),
        "structureEvents": structure_events,
        "fairValueGaps": fvgs.into_iter().rev().take(5).rev().collect::<Vec<_>>(),
        "orderBlocks": order_blocks.into_iter().rev().take(5).rev().collect::<Vec<_>>(),
        "liquidityPools": {
            "bsl": bsl_pools.into_iter().rev().take(4).rev().collect::<Vec<_>>(),
            "ssl": ssl_pools.into_iter().rev().take(4).rev().collect::<Vec<_>>(),
        },
        "recentCandles": recent_candles,
    })
}

