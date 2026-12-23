use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

use crate::error::EconError;
use crate::models::{
    BoundingBox, DataQualityFlag, GeoCoord, NightlightCell, SourceSpatialPrecision,
};

/// Maps a Web-Mercator-style zoom level to a hierarchical spatial LOD (`1..=5`).
/// Lower resolutions prevent shipping excessive fine cells on global views.
pub fn lod_resolution_for_zoom(zoom: f32) -> u8 {
    if !zoom.is_finite() || zoom < 3.0 {
        1
    } else if zoom < 5.0 {
        2
    } else if zoom < 7.0 {
        3
    } else if zoom < 9.0 {
        4
    } else {
        5
    }
}

fn interleave_u32(x: u32, y: u32) -> u64 {
    let mut z = 0u64;
    for bit in 0..16 {
        z |= (((x >> bit) & 1) as u64) << (2 * bit);
        z |= (((y >> bit) & 1) as u64) << (2 * bit + 1);
    }
    z
}

/// Deterministic hierarchical Morton/Z-order geographic grid cell identifier.
pub fn geo_cell_for_coord(coord: GeoCoord, resolution: u8) -> Result<String, EconError> {
    if !coord.is_valid() {
        return Err(EconError::InvalidInput(format!(
            "invalid coordinates lat={}, lon={}",
            coord.lat, coord.lon
        )));
    }
    let res = resolution.clamp(1, 10);
    let dim = (1u32 << (res + 1)).min(65_535);
    let norm_x = ((coord.lon + 180.0) / 360.0).clamp(0.0, 0.999_999);
    let norm_y = ((coord.lat + 90.0) / 180.0).clamp(0.0, 0.999_999);
    let gx = (norm_x * dim as f64) as u32;
    let gy = (norm_y * dim as f64) as u32;
    let code = interleave_u32(gx, gy);
    Ok(format!("g{res}_{code:x}"))
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IndexedGeoPoint {
    pub id: String,
    pub label: String,
    pub coord: GeoCoord,
    pub value: Option<f64>,
    pub precision: SourceSpatialPrecision,
    pub is_proxy: bool,
}

/// Pure-Rust grid-bucket spatial index providing fast bounding-box lookups.
pub struct GeoSpatialIndex {
    cell_deg: f64,
    buckets: HashMap<(i32, i32), Vec<usize>>,
    points: Vec<IndexedGeoPoint>,
}

impl GeoSpatialIndex {
    pub fn build(points: Vec<IndexedGeoPoint>) -> Self {
        let cell_deg = 5.0_f64;
        let clean: Vec<IndexedGeoPoint> =
            points.into_iter().filter(|p| p.coord.is_valid()).collect();
        let mut buckets: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
        for (idx, pt) in clean.iter().enumerate() {
            let key = (
                (pt.coord.lat / cell_deg).floor() as i32,
                (pt.coord.lon / cell_deg).floor() as i32,
            );
            buckets.entry(key).or_default().push(idx);
        }
        Self {
            cell_deg,
            buckets,
            points: clean,
        }
    }

    pub fn query_bbox(&self, bbox: BoundingBox, max_points: usize) -> Vec<IndexedGeoPoint> {
        if !bbox.is_valid() || max_points == 0 {
            return Vec::new();
        }
        let min_r = (bbox.min_lat / self.cell_deg).floor() as i32;
        let max_r = (bbox.max_lat / self.cell_deg).floor() as i32;
        let min_c = (bbox.min_lon / self.cell_deg).floor() as i32;
        let max_c = (bbox.max_lon / self.cell_deg).floor() as i32;

        let mut out = Vec::new();
        for r in min_r..=max_r {
            for c in min_c..=max_c {
                if let Some(indices) = self.buckets.get(&(r, c)) {
                    for &idx in indices {
                        let pt = &self.points[idx];
                        if bbox.contains(pt.coord) {
                            out.push(pt.clone());
                            if out.len() >= max_points {
                                return out;
                            }
                        }
                    }
                }
            }
        }
        out
    }

    pub fn len(&self) -> usize {
        self.points.len()
    }

    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }
}

/// Aggregates nightlight cells into coarser LOD grid bins while preserving source precision metadata.
pub fn aggregate_nightlights_lod(cells: &[NightlightCell], target_res: u8) -> Vec<NightlightCell> {
    let mut buckets: BTreeMap<String, Vec<&NightlightCell>> = BTreeMap::new();
    for c in cells {
        let key = geo_cell_for_coord(c.coord, target_res).unwrap_or_else(|_| c.h3_index.clone());
        buckets.entry(key).or_default().push(c);
    }

    buckets
        .into_iter()
        .map(|(cell_key, items)| {
            let first = items[0];
            let n = items.len() as f64;
            let avg_lat = items.iter().map(|c| c.coord.lat).sum::<f64>() / n;
            let avg_lon = items.iter().map(|c| c.coord.lon).sum::<f64>() / n;
            let rad_vals: Vec<f64> = items.iter().filter_map(|c| c.mean_radiance).collect();
            let mean_radiance = (!rad_vals.is_empty())
                .then(|| rad_vals.iter().sum::<f64>() / rad_vals.len() as f64);
            let yoy_vals: Vec<f64> = items.iter().filter_map(|c| c.yoy_change_pct).collect();
            let yoy_change_pct = (!yoy_vals.is_empty())
                .then(|| yoy_vals.iter().sum::<f64>() / yoy_vals.len() as f64);

            NightlightCell {
                cell_id: format!("agg_{target_res}_{cell_key}"),
                h3_index: cell_key,
                country_iso3: first.country_iso3.clone(),
                region_name: if items.len() == 1 {
                    first.region_name.clone()
                } else {
                    format!("{} (+{} cells)", first.region_name, items.len() - 1)
                },
                observation_date: first.observation_date,
                mean_radiance,
                yoy_change_pct,
                coord: GeoCoord {
                    lat: avg_lat,
                    lon: avg_lon,
                },
                precision: first.precision,
                quality: if mean_radiance.is_some() {
                    DataQualityFlag::Proxy
                } else {
                    DataQualityFlag::Missing
                },
                is_activity_proxy: true,
                source_attribution: first.source_attribution.clone(),
            }
        })
        .collect()
}

/// Converts a slippy-map tile `(z, x, y)` into its geographic bounding box.
pub fn tile_to_bbox(z: u8, x: u32, y: u32) -> Option<BoundingBox> {
    if z > 20 {
        return None;
    }
    let n = (1u64 << z) as f64;
    if (x as f64) >= n || (y as f64) >= n {
        return None;
    }
    let lon_min = (x as f64 / n) * 360.0 - 180.0;
    let lon_max = ((x + 1) as f64 / n) * 360.0 - 180.0;
    let lat_max = (std::f64::consts::PI * (1.0 - 2.0 * (y as f64 / n)))
        .sinh()
        .atan()
        .to_degrees();
    let lat_min = (std::f64::consts::PI * (1.0 - 2.0 * ((y + 1) as f64 / n)))
        .sinh()
        .atan()
        .to_degrees();
    let bbox = BoundingBox {
        min_lat: lat_min.clamp(-85.0511, 85.0511),
        min_lon: lon_min.clamp(-180.0, 180.0),
        max_lat: lat_max.clamp(-85.0511, 85.0511),
        max_lon: lon_max.clamp(-180.0, 180.0),
    };
    bbox.is_valid().then_some(bbox)
}
