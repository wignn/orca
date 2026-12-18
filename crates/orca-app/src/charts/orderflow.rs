use egui_charts::{
    model::{Bar, LineStyle, PriceLine},
    studies::{CustomIndicator, IndicatorValue},
};

use crate::theme::OrcaTheme;

#[derive(Debug, Clone, PartialEq)]
pub struct VolumeProfileBin {
    pub price_low: f64,
    pub price_high: f64,
    pub mid_price: f64,
    pub volume: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SessionVolumeProfile {
    pub poc: f64,
    pub vah: f64,
    pub val: f64,
    pub total_volume: f64,
    pub bins: Vec<VolumeProfileBin>,
}

/// Computes an approximate session volume profile (POC, VAH, VAL covering 70% of volume)
/// by distributing each bar's volume proportionally across `[bar.low, bar.high]`.
pub fn compute_session_volume_profile(
    bars: &[Bar],
    num_bins: usize,
) -> Option<SessionVolumeProfile> {
    if bars.is_empty() || num_bins == 0 {
        return None;
    }

    let mut min_low = f64::INFINITY;
    let mut max_high = f64::NEG_INFINITY;
    let mut total_volume = 0.0_f64;

    for bar in bars {
        if !bar.low.is_finite()
            || !bar.high.is_finite()
            || !bar.close.is_finite()
            || !bar.volume.is_finite()
            || bar.volume < 0.0
        {
            continue;
        }
        let lo = bar.low.min(bar.high);
        let hi = bar.low.max(bar.high);
        min_low = min_low.min(lo);
        max_high = max_high.max(hi);
        total_volume += bar.volume;
    }

    if !min_low.is_finite()
        || !max_high.is_finite()
        || !(max_high > min_low)
        || !(total_volume > 0.0)
    {
        return None;
    }

    let step = (max_high - min_low) / num_bins as f64;
    if !step.is_finite() || step <= 0.0 {
        return None;
    }

    let mut bins: Vec<VolumeProfileBin> = (0..num_bins)
        .map(|i| {
            let price_low = min_low + (i as f64) * step;
            let price_high = if i + 1 == num_bins {
                max_high
            } else {
                min_low + ((i + 1) as f64) * step
            };
            VolumeProfileBin {
                price_low,
                price_high,
                mid_price: 0.5 * (price_low + price_high),
                volume: 0.0,
            }
        })
        .collect();

    for bar in bars {
        if !bar.volume.is_finite()
            || bar.volume <= 0.0
            || !bar.low.is_finite()
            || !bar.high.is_finite()
            || !bar.close.is_finite()
        {
            continue;
        }
        let lo = bar.low.min(bar.high);
        let hi = bar.low.max(bar.high);
        let span = hi - lo;
        if span <= 1e-12 {
            let raw_idx = ((bar.close - min_low) / step).floor() as isize;
            let idx = raw_idx.clamp(0, (num_bins - 1) as isize) as usize;
            bins[idx].volume += bar.volume;
            continue;
        }

        let lo_idx = (((lo - min_low) / step).floor() as isize)
            .clamp(0, (num_bins - 1) as isize) as usize;
        let hi_idx = (((hi - min_low) / step).floor() as isize)
            .clamp(0, (num_bins - 1) as isize) as usize;
        if lo_idx == hi_idx {
            bins[lo_idx].volume += bar.volume;
            continue;
        }

        let mut total_overlap = 0.0_f64;
        for bin in &bins[lo_idx..=hi_idx] {
            total_overlap += (bin.price_high.min(hi) - bin.price_low.max(lo)).max(0.0);
        }
        if total_overlap > 1e-12 {
            for bin in &mut bins[lo_idx..=hi_idx] {
                let ov = (bin.price_high.min(hi) - bin.price_low.max(lo)).max(0.0);
                bin.volume += bar.volume * (ov / total_overlap);
            }
        } else {
            let per_bin = bar.volume / ((hi_idx - lo_idx + 1) as f64);
            for bin in &mut bins[lo_idx..=hi_idx] {
                bin.volume += per_bin;
            }
        }
    }

    let poc_idx = bins
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.volume.total_cmp(&b.1.volume))
        .map(|(idx, _)| idx)?;

    let target = total_volume * 0.70;
    let mut low_idx = poc_idx;
    let mut high_idx = poc_idx;
    let mut covered = bins[poc_idx].volume;

    while covered + 1e-9 < target && (low_idx > 0 || high_idx + 1 < bins.len()) {
        let down_vol = if low_idx > 0 {
            bins[low_idx - 1].volume
        } else {
            -1.0
        };
        let up_vol = if high_idx + 1 < bins.len() {
            bins[high_idx + 1].volume
        } else {
            -1.0
        };
        if up_vol >= down_vol && high_idx + 1 < bins.len() {
            high_idx += 1;
            covered += bins[high_idx].volume;
        } else if low_idx > 0 {
            low_idx -= 1;
            covered += bins[low_idx].volume;
        } else {
            break;
        }
    }

    Some(SessionVolumeProfile {
        poc: bins[poc_idx].mid_price,
        vah: bins[high_idx].price_high,
        val: bins[low_idx].price_low,
        total_volume,
        bins,
    })
}

pub fn build_session_vp_price_lines(
    profile: &SessionVolumeProfile,
    theme: &OrcaTheme,
) -> Vec<PriceLine> {
    vec![
        PriceLine::new(profile.poc, theme.warn())
            .with_style(LineStyle::Solid)
            .with_width(1.4)
            .with_title("POC"),
        PriceLine::new(profile.vah, theme.accent())
            .with_style(LineStyle::Dashed)
            .with_width(1.0)
            .with_title("VAH"),
        PriceLine::new(profile.val, theme.accent())
            .with_style(LineStyle::Dashed)
            .with_width(1.0)
            .with_title("VAL"),
    ]
}

/// Computes an approximate Cumulative Volume Delta series from OHLCV candles.
pub fn compute_cvd_series(bars: &[Bar]) -> Vec<f64> {
    let mut cumulative = 0.0_f64;
    let mut out = Vec::with_capacity(bars.len());
    for bar in bars {
        if !bar.open.is_finite()
            || !bar.high.is_finite()
            || !bar.low.is_finite()
            || !bar.close.is_finite()
            || !bar.volume.is_finite()
        {
            out.push(cumulative);
            continue;
        }
        let span = bar.high - bar.low;
        let ratio = if span > 1e-12 {
            ((bar.close - bar.open) / span).clamp(-1.0, 1.0)
        } else if bar.close >= bar.open {
            1.0
        } else {
            -1.0
        };
        cumulative += bar.volume.max(0.0) * ratio;
        out.push(cumulative);
    }
    out
}

pub fn build_cvd_indicator(theme: &OrcaTheme) -> CustomIndicator {
    CustomIndicator::new("CVD (Order Flow)", |bars| {
        compute_cvd_series(bars)
            .into_iter()
            .map(|v| {
                if v.is_finite() {
                    IndicatorValue::Single(v)
                } else {
                    IndicatorValue::None
                }
            })
            .collect()
    })
    .with_color(theme.accent())
    .with_overlay(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{TimeDelta, Utc};

    fn make_bar(offset_min: i64, open: f64, high: f64, low: f64, close: f64, volume: f64) -> Bar {
        let time = Utc::now() + TimeDelta::minutes(offset_min);
        Bar::new(time, open, high, low, close, volume)
    }

    #[test]
    fn session_volume_profile_finds_poc_and_value_area_bounds() {
        let bars = vec![
            make_bar(0, 100.0, 104.0, 99.0, 102.0, 20.0),
            make_bar(1, 104.0, 106.0, 103.0, 105.0, 120.0),
            make_bar(2, 105.0, 106.0, 104.0, 105.5, 140.0),
            make_bar(3, 108.0, 111.0, 107.0, 109.0, 15.0),
        ];
        let profile = compute_session_volume_profile(&bars, 12).expect("profile computed");
        assert!(profile.val <= profile.poc && profile.poc <= profile.vah);
        assert!(
            profile.poc >= 103.5 && profile.poc <= 106.5,
            "expected POC near heavy 104-106 cluster, got {}",
            profile.poc
        );
        let covered: f64 = profile
            .bins
            .iter()
            .filter(|b| b.price_low >= profile.val - 1e-6 && b.price_high <= profile.vah + 1e-6)
            .map(|b| b.volume)
            .sum();
        assert!(covered >= profile.total_volume * 0.69);

        let lines = build_session_vp_price_lines(&profile, &OrcaTheme::default());
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].title.as_deref(), Some("POC"));
        assert_eq!(lines[1].title.as_deref(), Some("VAH"));
        assert_eq!(lines[2].title.as_deref(), Some("VAL"));
    }

    #[test]
    fn session_volume_profile_handles_empty_or_zero_volume() {
        assert!(compute_session_volume_profile(&[], 24).is_none());
        let flat = vec![make_bar(0, 100.0, 100.0, 100.0, 100.0, 50.0)];
        assert!(compute_session_volume_profile(&flat, 24).is_none());
        let zero_vol = vec![make_bar(0, 100.0, 105.0, 95.0, 102.0, 0.0)];
        assert!(compute_session_volume_profile(&zero_vol, 24).is_none());
    }

    #[test]
    fn cvd_series_tracks_bullish_and_bearish_pressure() {
        let bars = vec![
            make_bar(0, 100.0, 110.0, 100.0, 110.0, 50.0), // +50
            make_bar(1, 110.0, 110.0, 100.0, 105.0, 40.0), // -20
            make_bar(2, 105.0, 115.0, 105.0, 115.0, 30.0), // +30
        ];
        let cvd = compute_cvd_series(&bars);
        assert_eq!(cvd.len(), 3);
        assert!((cvd[0] - 50.0).abs() < 1e-6);
        assert!((cvd[1] - 30.0).abs() < 1e-6);
        assert!((cvd[2] - 60.0).abs() < 1e-6);
    }
}
