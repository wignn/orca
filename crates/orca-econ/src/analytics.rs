use std::collections::{BTreeMap, HashMap};

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::models::{AnomalySeverity, EconomicAnomaly, Observation};

fn is_valid_num(v: f64) -> bool {
    v.is_finite()
}

pub fn pct_change(previous: Option<f64>, current: Option<f64>) -> Option<f64> {
    let (prev, curr) = (previous?, current?);
    if !is_valid_num(prev) || !is_valid_num(curr) || prev.abs() < f64::EPSILON {
        return None;
    }
    let out = ((curr - prev) / prev.abs()) * 100.0;
    is_valid_num(out).then_some(out)
}

pub fn lag_growth_series(values: &[Option<f64>], lag: usize) -> Vec<Option<f64>> {
    if lag == 0 {
        return vec![None; values.len()];
    }
    values
        .iter()
        .enumerate()
        .map(|(i, &curr)| {
            if i < lag {
                None
            } else {
                pct_change(values[i - lag], curr)
            }
        })
        .collect()
}

pub fn mom_growth(monthly: &[Option<f64>]) -> Vec<Option<f64>> {
    lag_growth_series(monthly, 1)
}

pub fn qoq_growth(quarterly: &[Option<f64>]) -> Vec<Option<f64>> {
    lag_growth_series(quarterly, 1)
}

pub fn yoy_growth(values: &[Option<f64>], periods_per_year: usize) -> Vec<Option<f64>> {
    lag_growth_series(values, periods_per_year)
}

pub fn cagr(start_value: f64, end_value: f64, years: f64) -> Option<f64> {
    if !is_valid_num(start_value)
        || !is_valid_num(end_value)
        || !is_valid_num(years)
        || start_value <= 0.0
        || end_value <= 0.0
        || years <= 0.0
    {
        return None;
    }
    let out = ((end_value / start_value).powf(1.0 / years) - 1.0) * 100.0;
    is_valid_num(out).then_some(out)
}

pub fn sma(values: &[Option<f64>], window: usize) -> Vec<Option<f64>> {
    if window == 0 {
        return vec![None; values.len()];
    }
    let mut out = vec![None; values.len()];
    for i in (window - 1)..values.len() {
        let mut sum = 0.0;
        let mut count = 0usize;
        for &v in &values[(i + 1 - window)..=i] {
            if let Some(x) = v.filter(|x| is_valid_num(*x)) {
                sum += x;
                count += 1;
            }
        }
        if count == window {
            out[i] = Some(sum / count as f64);
        }
    }
    out
}

pub fn ema(values: &[Option<f64>], window: usize) -> Vec<Option<f64>> {
    if window == 0 {
        return vec![None; values.len()];
    }
    let alpha = 2.0 / (window as f64 + 1.0);
    let mut out = vec![None; values.len()];
    let mut state: Option<f64> = None;
    for (i, &v) in values.iter().enumerate() {
        if let Some(x) = v.filter(|x| is_valid_num(*x)) {
            let next = match state {
                Some(prev) => alpha * x + (1.0 - alpha) * prev,
                None => x,
            };
            state = Some(next);
            out[i] = Some(next);
        }
    }
    out
}

pub fn rolling_std(values: &[Option<f64>], window: usize) -> Vec<Option<f64>> {
    if window < 2 {
        return vec![None; values.len()];
    }
    let mut out = vec![None; values.len()];
    for i in (window - 1)..values.len() {
        let sample: Vec<f64> = values[(i + 1 - window)..=i]
            .iter()
            .filter_map(|v| (*v).filter(|x| is_valid_num(*x)))
            .collect();
        if sample.len() < window {
            continue;
        }
        let mean = sample.iter().sum::<f64>() / sample.len() as f64;
        let var =
            sample.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (sample.len() as f64 - 1.0);
        let sd = var.sqrt();
        if is_valid_num(sd) {
            out[i] = Some(sd);
        }
    }
    out
}

pub fn pearson_corr(xs: &[f64], ys: &[f64]) -> Option<f64> {
    if xs.len() != ys.len() || xs.len() < 2 {
        return None;
    }
    let n = xs.len() as f64;
    let mx = xs.iter().sum::<f64>() / n;
    let my = ys.iter().sum::<f64>() / n;
    let mut cov = 0.0;
    let mut vx = 0.0;
    let mut vy = 0.0;
    for (&x, &y) in xs.iter().zip(ys.iter()) {
        if !is_valid_num(x) || !is_valid_num(y) {
            return None;
        }
        let dx = x - mx;
        let dy = y - my;
        cov += dx * dy;
        vx += dx * dx;
        vy += dy * dy;
    }
    let denom = (vx * vy).sqrt();
    if denom < f64::EPSILON {
        return None;
    }
    let r = (cov / denom).clamp(-1.0, 1.0);
    is_valid_num(r).then_some(r)
}

pub fn rolling_corr(a: &[Option<f64>], b: &[Option<f64>], window: usize) -> Vec<Option<f64>> {
    let n = a.len().min(b.len());
    if window < 2 {
        return vec![None; n];
    }
    let mut out = vec![None; n];
    for i in (window - 1)..n {
        let mut xs = Vec::with_capacity(window);
        let mut ys = Vec::with_capacity(window);
        for j in (i + 1 - window)..=i {
            if let (Some(x), Some(y)) = (
                a[j].filter(|v| is_valid_num(*v)),
                b[j].filter(|v| is_valid_num(*v)),
            ) {
                xs.push(x);
                ys.push(y);
            }
        }
        if xs.len() == window {
            out[i] = pearson_corr(&xs, &ys);
        }
    }
    out
}

pub fn z_score(values: &[Option<f64>]) -> Vec<Option<f64>> {
    let clean: Vec<f64> = values
        .iter()
        .filter_map(|v| (*v).filter(|x| is_valid_num(*x)))
        .collect();
    if clean.len() < 2 {
        return vec![None; values.len()];
    }
    let mean = clean.iter().sum::<f64>() / clean.len() as f64;
    let var = clean.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (clean.len() as f64 - 1.0);
    let sd = var.sqrt();
    if sd < f64::EPSILON || !is_valid_num(sd) {
        return vec![None; values.len()];
    }
    values
        .iter()
        .map(|v| {
            let x = (*v).filter(|x| is_valid_num(*x))?;
            Some((x - mean) / sd)
        })
        .collect()
}

pub fn median(sorted: &[f64]) -> Option<f64> {
    if sorted.is_empty() {
        return None;
    }
    let mid = sorted.len() / 2;
    if sorted.len() % 2 == 1 {
        Some(sorted[mid])
    } else {
        Some((sorted[mid - 1] + sorted[mid]) * 0.5)
    }
}

/// Robust Z-score using Median Absolute Deviation (`0.6745 * (x - median) / MAD`).
pub fn robust_z_mad(sample: &[f64], target: f64) -> Option<(f64, f64, f64)> {
    let mut clean: Vec<f64> = sample
        .iter()
        .copied()
        .filter(|x| is_valid_num(*x))
        .collect();
    if clean.len() < 4 || !is_valid_num(target) {
        return None;
    }
    clean.sort_by(|a, b| a.total_cmp(b));
    let med = median(&clean)?;
    let mut abs_dev: Vec<f64> = clean.iter().map(|x| (x - med).abs()).collect();
    abs_dev.sort_by(|a, b| a.total_cmp(b));
    let mad = median(&abs_dev)?;
    if mad < f64::EPSILON {
        return None;
    }
    let rz = 0.6745 * (target - med) / mad;
    is_valid_num(rz).then_some((rz, med, mad))
}

pub fn percentile_rank(sample: &[f64], target: f64) -> Option<f64> {
    let clean: Vec<f64> = sample
        .iter()
        .copied()
        .filter(|x| is_valid_num(*x))
        .collect();
    if clean.is_empty() || !is_valid_num(target) {
        return None;
    }
    let below_or_eq = clean.iter().filter(|&&x| x <= target).count();
    Some((below_or_eq as f64 / clean.len() as f64) * 100.0)
}

pub fn normalize_minmax(values: &[Option<f64>]) -> Vec<Option<f64>> {
    let clean: Vec<f64> = values
        .iter()
        .filter_map(|v| (*v).filter(|x| is_valid_num(*x)))
        .collect();
    let (Some(&min), Some(&max)) = (
        clean.iter().min_by(|a, b| a.total_cmp(b)),
        clean.iter().max_by(|a, b| a.total_cmp(b)),
    ) else {
        return vec![None; values.len()];
    };
    let span = max - min;
    if span.abs() < f64::EPSILON {
        return values.iter().map(|v| v.map(|_| 0.5)).collect();
    }
    values
        .iter()
        .map(|v| (*v).filter(|x| is_valid_num(*x)).map(|x| (x - min) / span))
        .collect()
}

pub fn rebase_index(values: &[Option<f64>], base_value: f64) -> Vec<Option<f64>> {
    let base = if is_valid_num(base_value) && base_value.abs() > f64::EPSILON {
        base_value
    } else {
        return vec![None; values.len()];
    };
    let first = match values
        .iter()
        .find_map(|v| (*v).filter(|x| is_valid_num(*x) && x.abs() > f64::EPSILON))
    {
        Some(x) => x,
        None => return vec![None; values.len()],
    };
    values
        .iter()
        .map(|v| {
            (*v).filter(|x| is_valid_num(*x))
                .map(|x| (x / first) * base)
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct LinearFit {
    pub slope: f64,
    pub intercept: f64,
    pub r_squared: f64,
}

pub fn linear_regression(points: &[(f64, f64)]) -> Option<LinearFit> {
    let clean: Vec<(f64, f64)> = points
        .iter()
        .copied()
        .filter(|(x, y)| is_valid_num(*x) && is_valid_num(*y))
        .collect();
    if clean.len() < 2 {
        return None;
    }
    let n = clean.len() as f64;
    let mx = clean.iter().map(|(x, _)| *x).sum::<f64>() / n;
    let my = clean.iter().map(|(_, y)| *y).sum::<f64>() / n;
    let mut sxx = 0.0;
    let mut sxy = 0.0;
    let mut syy = 0.0;
    for (x, y) in clean {
        let dx = x - mx;
        let dy = y - my;
        sxx += dx * dx;
        sxy += dx * dy;
        syy += dy * dy;
    }
    if sxx.abs() < f64::EPSILON {
        return None;
    }
    let slope = sxy / sxx;
    let intercept = my - slope * mx;
    let r_squared = if syy.abs() < f64::EPSILON {
        1.0
    } else {
        (sxy * sxy / (sxx * syy)).clamp(0.0, 1.0)
    };
    Some(LinearFit {
        slope,
        intercept,
        r_squared,
    })
}

pub fn historical_volatility(values: &[f64], periods_per_year: f64) -> Option<f64> {
    if values.len() < 3 || !is_valid_num(periods_per_year) || periods_per_year <= 0.0 {
        return None;
    }
    let rets: Vec<f64> = values
        .windows(2)
        .filter_map(|w| {
            let (a, b) = (w[0], w[1]);
            if is_valid_num(a) && is_valid_num(b) && a > 0.0 && b > 0.0 {
                Some((b / a).ln())
            } else {
                None
            }
        })
        .collect();
    if rets.len() < 2 {
        return None;
    }
    let mean = rets.iter().sum::<f64>() / rets.len() as f64;
    let var = rets.iter().map(|r| (r - mean).powi(2)).sum::<f64>() / (rets.len() as f64 - 1.0);
    let vol = var.sqrt() * periods_per_year.sqrt() * 100.0;
    is_valid_num(vol).then_some(vol)
}

pub fn max_drawdown(values: &[f64]) -> Option<f64> {
    let mut peak: Option<f64> = None;
    let mut worst = 0.0_f64;
    let mut saw_positive = false;
    for &v in values {
        if !is_valid_num(v) || v <= 0.0 {
            continue;
        }
        saw_positive = true;
        let p = peak.map(|p| p.max(v)).unwrap_or(v);
        peak = Some(p);
        let dd = ((v - p) / p) * 100.0;
        if dd < worst {
            worst = dd;
        }
    }
    saw_positive.then_some(worst)
}

pub fn weighted_average(items: &[(f64, f64)]) -> Option<f64> {
    let mut num = 0.0;
    let mut den = 0.0;
    for &(v, w) in items {
        if is_valid_num(v) && is_valid_num(w) && w > 0.0 {
            num += v * w;
            den += w;
        }
    }
    (den > 0.0).then_some(num / den)
}

/// Herfindahl-Hirschman Index on shares (`0..=10_000`). Accepts either percentages summing to ~100
/// or raw positive production values (automatically converted to market shares).
pub fn hhi_concentration(shares_or_volumes: &[f64]) -> Option<f64> {
    let clean: Vec<f64> = shares_or_volumes
        .iter()
        .copied()
        .filter(|v| is_valid_num(*v) && *v >= 0.0)
        .collect();
    let total: f64 = clean.iter().sum();
    if total <= 0.0 {
        return None;
    }
    let hhi: f64 = clean
        .iter()
        .map(|v| {
            let share_pct = (v / total) * 100.0;
            share_pct * share_pct
        })
        .sum();
    is_valid_num(hhi).then_some(hhi.clamp(0.0, 10_000.0))
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CrossCountryComparison {
    pub indicator_code: String,
    pub country_iso3: String,
    pub latest_date: NaiveDate,
    pub latest_value: f64,
    pub previous_value: Option<f64>,
    pub yoy_pct: Option<f64>,
    pub unit: String,
}

pub fn cross_country_compare(obs: &[Observation]) -> Vec<CrossCountryComparison> {
    let mut grouped: BTreeMap<(String, String), Vec<&Observation>> = BTreeMap::new();
    for o in obs {
        if o.value.is_some() {
            grouped
                .entry((o.indicator_code.clone(), o.country_iso3.clone()))
                .or_default()
                .push(o);
        }
    }
    let mut out = Vec::new();
    for ((indicator_code, country_iso3), mut rows) in grouped {
        rows.sort_by_key(|o| o.observation_date);
        let latest = rows[rows.len() - 1];
        let latest_value = match latest.value {
            Some(v) => v,
            None => continue,
        };
        let previous_value = if rows.len() >= 2 {
            rows[rows.len() - 2].value
        } else {
            None
        };
        out.push(CrossCountryComparison {
            indicator_code,
            country_iso3,
            latest_date: latest.observation_date,
            latest_value,
            previous_value,
            yoy_pct: pct_change(previous_value, Some(latest_value)),
            unit: latest.unit.as_str().to_string(),
        });
    }
    out
}

/// Largest-Triangle-Three-Buckets downsampling preserving visual shape, endpoints, and spikes.
pub fn lttb_downsample(points: &[(f64, f64)], threshold: usize) -> Vec<(f64, f64)> {
    let n = points.len();
    if threshold >= n || threshold <= 2 {
        return points.to_vec();
    }
    let mut sampled = Vec::with_capacity(threshold);
    sampled.push(points[0]);
    let every = (n - 2) as f64 / (threshold - 2) as f64;
    let mut a = 0usize;

    for i in 0..(threshold - 2) {
        let avg_start = ((i + 1) as f64 * every).floor() as usize + 1;
        let avg_end = (((i + 2) as f64 * every).floor() as usize + 1).min(n);
        let (mut avg_x, mut avg_y) = (0.0, 0.0);
        let avg_len = (avg_end.saturating_sub(avg_start)).max(1) as f64;
        for pt in &points[avg_start..avg_end] {
            avg_x += pt.0;
            avg_y += pt.1;
        }
        avg_x /= avg_len;
        avg_y /= avg_len;

        let range_offs = (i as f64 * every).floor() as usize + 1;
        let range_to = (((i + 1) as f64 * every).floor() as usize + 1).min(n);
        let (ax, ay) = points[a];

        let mut max_area = -1.0_f64;
        let mut next_a = range_offs;
        for (idx, &(px, py)) in points[range_offs..range_to].iter().enumerate() {
            let area = ((ax - avg_x) * (py - ay) - (ax - px) * (avg_y - ay)).abs() * 0.5;
            if area > max_area {
                max_area = area;
                next_a = range_offs + idx;
            }
        }
        sampled.push(points[next_a]);
        a = next_a;
    }

    sampled.push(points[n - 1]);
    sampled
}

/// Min-max bucket downsampling explicitly retaining the trough and peak in each bucket.
pub fn minmax_downsample(points: &[(f64, f64)], buckets: usize) -> Vec<(f64, f64)> {
    let n = points.len();
    if buckets == 0 || buckets * 2 >= n {
        return points.to_vec();
    }
    let mut out = Vec::with_capacity(buckets * 2);
    let step = n as f64 / buckets as f64;
    for b in 0..buckets {
        let start = (b as f64 * step).floor() as usize;
        let end = (((b + 1) as f64 * step).floor() as usize).min(n);
        if start >= end {
            continue;
        }
        let mut min_idx = start;
        let mut max_idx = start;
        for i in (start + 1)..end {
            if points[i].1 < points[min_idx].1 {
                min_idx = i;
            }
            if points[i].1 > points[max_idx].1 {
                max_idx = i;
            }
        }
        if min_idx == max_idx {
            out.push(points[min_idx]);
        } else if min_idx < max_idx {
            out.push(points[min_idx]);
            out.push(points[max_idx]);
        } else {
            out.push(points[max_idx]);
            out.push(points[min_idx]);
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnomalyConfig {
    pub min_sample_size: usize,
    pub rolling_window: usize,
    pub robust_z_threshold: f64,
}

impl Default for AnomalyConfig {
    fn default() -> Self {
        Self {
            min_sample_size: 5,
            rolling_window: 12,
            robust_z_threshold: 2.5,
        }
    }
}

/// Detects statistical anomalies using rolling robust Z-score (MAD) baselines.
/// Every emitted item is marked `is_statistical_signal_only = true`.
pub fn detect_anomalies(obs: &[Observation], config: &AnomalyConfig) -> Vec<EconomicAnomaly> {
    let mut groups: BTreeMap<(String, String, String), Vec<&Observation>> = BTreeMap::new();
    for o in obs {
        if o.value.is_some() {
            groups
                .entry((
                    o.dataset_id.clone(),
                    o.country_iso3.clone(),
                    o.indicator_code.clone(),
                ))
                .or_default()
                .push(o);
        }
    }

    let mut anomalies = Vec::new();
    for ((dataset_id, country_iso3, indicator_code), mut rows) in groups {
        rows.sort_by_key(|o| o.observation_date);
        if rows.len() < config.min_sample_size {
            continue;
        }
        for i in config.min_sample_size..rows.len() {
            let start = i.saturating_sub(config.rolling_window);
            let baseline: Vec<f64> = rows[start..i].iter().filter_map(|o| o.value).collect();
            let current = rows[i];
            let Some(curr_val) = current.value else {
                continue;
            };
            let Some((rz, med, _mad)) = robust_z_mad(&baseline, curr_val) else {
                continue;
            };
            let abs_rz = rz.abs();
            if abs_rz >= config.robust_z_threshold {
                let severity = if abs_rz >= 4.5 {
                    AnomalySeverity::Extreme
                } else if abs_rz >= 3.5 {
                    AnomalySeverity::High
                } else if abs_rz >= 2.8 {
                    AnomalySeverity::Moderate
                } else {
                    AnomalySeverity::Low
                };
                anomalies.push(EconomicAnomaly {
                    id: format!(
                        "{}:{}:{}:{}",
                        dataset_id, country_iso3, indicator_code, current.observation_date
                    ),
                    dataset_id: dataset_id.clone(),
                    country_iso3: country_iso3.clone(),
                    indicator_code: indicator_code.clone(),
                    source: current.source_attribution.clone(),
                    observation_date: current.observation_date,
                    publication_date: current.publication_date,
                    current_value: curr_val,
                    baseline_value: med,
                    deviation: rz,
                    method: "rolling_robust_z_mad".to_string(),
                    sample_size: baseline.len(),
                    severity,
                    quality_status: current.quality,
                    is_statistical_signal_only: true,
                });
            }
        }
    }

    anomalies.sort_by(|a, b| b.deviation.abs().total_cmp(&a.deviation.abs()));
    anomalies
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VintageStatus {
    PointInTimeAvailable,
    PartialVintageData,
    UnavailableNoPublicationDates,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimeMachineResult {
    pub as_of: NaiveDate,
    pub status: VintageStatus,
    pub observations: Vec<Observation>,
    pub excluded_future_publications: usize,
    pub note: String,
}

/// Reconstructs observations visible on `as_of` without look-ahead bias or fabricated vintages.
pub fn point_in_time_series(obs: &[Observation], as_of: NaiveDate) -> TimeMachineResult {
    let with_pub = obs.iter().filter(|o| o.publication_date.is_some()).count();
    if obs.is_empty() || with_pub == 0 {
        return TimeMachineResult {
            as_of,
            status: VintageStatus::UnavailableNoPublicationDates,
            observations: Vec::new(),
            excluded_future_publications: 0,
            note: "Historical publication vintages are unavailable for this series; no synthetic vintage was fabricated.".to_string(),
        };
    }

    let mut excluded = 0usize;
    let mut best_by_key: HashMap<(String, String, NaiveDate), &Observation> = HashMap::new();
    for o in obs {
        let Some(pub_d) = o.publication_date else {
            excluded += 1;
            continue;
        };
        if pub_d > as_of {
            excluded += 1;
            continue;
        }
        let key = (
            o.country_iso3.clone(),
            o.indicator_code.clone(),
            o.observation_date,
        );
        match best_by_key.get(&key) {
            Some(existing)
                if existing.publication_date.unwrap_or(pub_d) > pub_d
                    || (existing.publication_date == Some(pub_d)
                        && existing.dataset_version >= o.dataset_version) => {}
            _ => {
                best_by_key.insert(key, o);
            }
        }
    }

    let mut selected: Vec<Observation> = best_by_key.into_values().cloned().collect();
    selected.sort_by_key(|o| o.observation_date);
    let status = if with_pub == obs.len() {
        VintageStatus::PointInTimeAvailable
    } else {
        VintageStatus::PartialVintageData
    };
    let note = match status {
        VintageStatus::PointInTimeAvailable => format!(
            "Reconstructed {} point-in-time observations published on or before {as_of}.",
            selected.len()
        ),
        VintageStatus::PartialVintageData => format!(
            "Partial vintage coverage ({with_pub}/{} records carry publication dates). Filtered as of {as_of}.",
            obs.len()
        ),
        VintageStatus::UnavailableNoPublicationDates => String::new(),
    };

    TimeMachineResult {
        as_of,
        status,
        observations: selected,
        excluded_future_publications: excluded,
        note,
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DependencyEdge {
    pub from: String,
    pub to: String,
    pub weight: f64,
    pub channel: String,
    pub assumption: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShockKind {
    SupplyDisruption,
    ProductionReduction,
    CommodityPriceShock,
    TradeRestriction,
    RegionalDisruption,
}

impl ShockKind {
    pub fn label(&self) -> &'static str {
        match self {
            Self::SupplyDisruption => "Supply Disruption",
            Self::ProductionReduction => "Production Reduction",
            Self::CommodityPriceShock => "Commodity Price Shock",
            Self::TradeRestriction => "Trade Restriction",
            Self::RegionalDisruption => "Regional Disruption",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShockScenario {
    pub origin: String,
    pub shock_kind: ShockKind,
    pub magnitude_pct: f64,
    pub damping: f64,
    pub max_hops: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NodeImpact {
    pub node: String,
    pub hop: usize,
    pub impact_pct: f64,
    pub low_sensitivity_pct: f64,
    pub high_sensitivity_pct: f64,
    pub channel: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SimulationResult {
    pub scenario: ShockScenario,
    /// Explicitly distinguishes modeled scenario outputs from observed economic data.
    pub is_simulated: bool,
    pub assumptions: Vec<String>,
    pub impacts: Vec<NodeImpact>,
}

/// Scenario-based linear propagation simulator with explicit sensitivity bands.
#[derive(Debug, Clone, Default)]
pub struct ContagionSimulator {
    pub edges: Vec<DependencyEdge>,
}

impl ContagionSimulator {
    pub fn new(edges: Vec<DependencyEdge>) -> Self {
        Self { edges }
    }

    pub fn simulate(&self, scenario: &ShockScenario) -> SimulationResult {
        let mut current_impacts: HashMap<String, (f64, usize, String)> = HashMap::new();
        current_impacts.insert(
            scenario.origin.clone(),
            (
                scenario.magnitude_pct,
                0,
                scenario.shock_kind.label().to_string(),
            ),
        );

        let damping = scenario.damping.clamp(0.0, 1.0);
        let max_hops = scenario.max_hops.clamp(1, 8);
        let mut frontier: Vec<(String, f64)> =
            vec![(scenario.origin.clone(), scenario.magnitude_pct)];

        for hop in 1..=max_hops {
            let mut next_frontier: HashMap<String, (f64, String)> = HashMap::new();
            for (src, src_shock) in &frontier {
                for edge in self.edges.iter().filter(|e| &e.from == src) {
                    let propagated = src_shock * edge.weight.clamp(-2.0, 2.0) * damping;
                    if propagated.abs() < 0.01 {
                        continue;
                    }
                    let entry = next_frontier
                        .entry(edge.to.clone())
                        .or_insert((0.0, edge.channel.clone()));
                    entry.0 += propagated;
                }
            }
            frontier.clear();
            for (node, (delta, channel)) in next_frontier {
                current_impacts
                    .entry(node.clone())
                    .and_modify(|e| e.0 += delta)
                    .or_insert((delta, hop, channel));
                frontier.push((node, delta));
            }
            if frontier.is_empty() {
                break;
            }
        }

        let mut impacts: Vec<NodeImpact> = current_impacts
            .into_iter()
            .map(|(node, (impact_pct, hop, channel))| NodeImpact {
                node,
                hop,
                impact_pct,
                low_sensitivity_pct: impact_pct * 0.5,
                high_sensitivity_pct: impact_pct * 1.5,
                channel,
            })
            .collect();
        impacts.sort_by(|a, b| b.impact_pct.abs().total_cmp(&a.impact_pct.abs()));

        let mut assumptions = vec![
            "SIMULATED SCENARIO OUTPUT - NOT OBSERVED MARKET OR MACRO DATA.".to_string(),
            format!(
                "Linear damped propagation with damping={damping:.2}, max_hops={max_hops}, origin={} ({:.1}%).",
                scenario.origin, scenario.magnitude_pct
            ),
            "Sensitivity bands represent 0.5x (low) and 1.5x (high) linear shock multipliers."
                .to_string(),
        ];
        for e in &self.edges {
            assumptions.push(format!(
                "{} -> {} [weight={:.2}, {}]: {}",
                e.from, e.to, e.weight, e.channel, e.assumption
            ));
        }

        SimulationResult {
            scenario: scenario.clone(),
            is_simulated: true,
            assumptions,
            impacts,
        }
    }
}
