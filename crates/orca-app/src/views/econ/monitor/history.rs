use std::collections::BTreeMap;

use chrono::NaiveDate;
use orca_econ::models::{EnergyRecord, Frequency};

use super::super::Feed;

const WINDOW: usize = 13;
const INVENTORY: [(&str, &str); 5] = [
    ("WCESTUS1", "Minyak mentah AS, non-SPR"),
    ("WCRSTUS1", "Minyak mentah AS, total"),
    ("WCSSTUS1", "Cadangan strategis SPR"),
    ("WDISTUS1", "Distilat bahan bakar AS"),
    ("WGFSTUS1", "Bensin jadi AS"),
];

#[derive(Debug, PartialEq, Clone)]
pub(super) struct Key {
    pub feed: Feed,
    pub id: String,
    pub region: String,
    pub unit: String,
    pub frequency: Frequency,
}

#[derive(Debug)]
pub(super) struct Series {
    pub key: Key,
    pub points: Vec<(NaiveDate, f64)>,
    pub low: f64,
    pub high: f64,
    pub mean: f64,
    pub weekly: bool,
    pub source: String,
}

impl Series {
    pub fn latest(&self) -> (NaiveDate, f64) {
        self.points[self.points.len() - 1]
    }

    pub fn position(&self, value: f64) -> f32 {
        if self.high == self.low {
            0.5
        } else {
            ((value - self.low) / (self.high - self.low)) as f32
        }
    }

    pub fn change(&self, i: usize) -> Option<(f64, Option<f64>)> {
        let (date, previous) = self.points[i.checked_sub(1)?];
        let (now, value) = self.points[i];
        if self.weekly && (now - date).num_days() != 7 {
            return None;
        }
        let delta = value - previous;
        let pct = (previous != 0.)
            .then(|| 100. * delta / previous.abs())
            .filter(|p| p.is_finite());
        Some((delta, pct))
    }

    pub fn name(&self) -> &str {
        INVENTORY
            .iter()
            .find(|(id, _)| *id == self.key.id)
            .map_or(&self.key.id, |(_, name)| name)
    }
}

// Build the display window on feed updates, not on every egui repaint. A date
// repeated in a response is a replacement, never a second observation.
pub(super) fn group(feed: Feed, rows: &[EnergyRecord]) -> Vec<Series> {
    let mut grouped = BTreeMap::new();
    for r in rows {
        let key = (&r.series_id, &r.region, &r.unit, r.frequency.as_str());
        grouped
            .entry(key)
            .or_insert_with(BTreeMap::new)
            .insert(r.observation_date, r);
    }
    let mut result = Vec::new();
    for (_, dates) in grouped {
        let Some(last) = dates
            .values()
            .rev()
            .find(|r| r.value.is_some_and(f64::is_finite))
        else {
            continue;
        };
        let known_weekly = INVENTORY.iter().any(|(id, _)| *id == last.series_id);
        // EIA can encode a weekly period as YYYY-MM-DD, parsed as Daily upstream.
        let weekly = last.frequency == Frequency::Weekly || known_weekly;
        let kbbl = matches!(
            last.unit.trim().to_ascii_lowercase().as_str(),
            "kbbl" | "mbbl" | "thousand_barrels" | "thousand barrels"
        );
        let mut points: Vec<_> = dates
            .values()
            .rev()
            .filter_map(|r| {
                let v = r.value.filter(|v| v.is_finite())?;
                if weekly && (last.observation_date - r.observation_date).num_days() > 84 {
                    return None;
                }
                Some((r.observation_date, if kbbl { v / 1000. } else { v }))
            })
            .take(WINDOW)
            .collect();
        points.reverse();
        let mut low = points[0].1;
        let mut high = low;
        let mut mean = 0.;
        for &(_, v) in &points {
            low = low.min(v);
            high = high.max(v);
            mean += v / points.len() as f64;
        }
        let key = Key {
            feed,
            id: last.series_id.clone(),
            region: last.region.clone(),
            unit: if kbbl {
                "juta bbl".into()
            } else {
                last.unit.clone()
            },
            frequency: last.frequency,
        };
        result.push(Series {
            key,
            points,
            low,
            high,
            mean,
            weekly,
            source: last.source_attribution.clone(),
        });
    }
    result.sort_by_key(|s| {
        INVENTORY
            .iter()
            .position(|(id, _)| *id == s.key.id)
            .unwrap_or(usize::MAX)
    });
    result
}

pub(super) fn composition(series: &[Series]) -> Option<(&Series, &Series, f64)> {
    let commercial = series
        .iter()
        .find(|s| s.key.feed == Feed::Inventory && s.key.id == "WCESTUS1")?;
    let matching = |id: &str| {
        series.iter().find(|s| {
            s.key.feed == Feed::Inventory
                && s.key.id == id
                && s.key.region == commercial.key.region
                && s.key.unit == commercial.key.unit
                && s.key.frequency == commercial.key.frequency
                && s.latest().0 == commercial.latest().0
        })
    };
    let reserve = matching("WCSSTUS1")?;
    let total = matching("WCRSTUS1")?.latest().1;
    let a = commercial.latest().1;
    let b = reserve.latest().1;
    (a >= 0. && b >= 0. && total > 0. && (a + b - total).abs() <= total * 1e-6)
        .then_some((commercial, reserve, total))
}
