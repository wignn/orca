use std::hint::black_box;
use std::time::{Duration, Instant};

use chrono::NaiveDate;
use orca_econ::analytics::{
    detect_anomalies, hhi_concentration, lttb_downsample, minmax_downsample, sma, yoy_growth,
    AnomalyConfig,
};
use orca_econ::columnar::{decode_columnar_ipc, encode_columnar_ipc};
use orca_econ::models::{
    stable_obs_id, ChangeOp, CompactSeriesBatch, DataQualityFlag, DatasetChange, DatasetDelta,
    Frequency, Observation, SeasonalAdjustment, Unit,
};
use orca_econ::protocol::{
    decode_compact_binary, decompress_bounded, encode_compact_binary, maybe_compress_brotli,
    maybe_compress_gzip,
};

fn build_observations(count: usize) -> Vec<Observation> {
    let mut out = Vec::with_capacity(count);
    let countries = [
        "USA", "IDN", "JPN", "DEU", "CHN", "GBR", "IND", "BRA", "SGP", "KOR",
    ];
    for i in 0..count {
        let country = countries[i % countries.len()];
        let year = 1970 + ((i / countries.len()) % 55) as i32;
        let obs_date = NaiveDate::from_ymd_opt(year, 12, 31).unwrap();
        let value = if i % 29 == 0 {
            None
        } else {
            Some(100.0 + (i as f64) * 1.25 + ((i as f64) * 0.17).sin() * 12.0)
        };
        out.push(Observation {
            obs_id: stable_obs_id(
                "wb_macro_core",
                country,
                None,
                "NY.GDP.MKTP.CD",
                obs_date,
                Frequency::Annual,
            ),
            dataset_id: "wb_macro_core".to_string(),
            country_iso3: country.to_string(),
            region_code: None,
            indicator_code: "NY.GDP.MKTP.CD".to_string(),
            observation_date: obs_date,
            publication_date: Some(NaiveDate::from_ymd_opt(year + 1, 3, 15).unwrap()),
            revision_date: None,
            value,
            exact_value: None,
            currency: Some("USD".to_string()),
            unit: Unit::UsdBillions,
            frequency: Frequency::Annual,
            seasonal_adjustment: SeasonalAdjustment::NotAdjusted,
            quality: if value.is_some() {
                DataQualityFlag::Observed
            } else {
                DataQualityFlag::Missing
            },
            confidence_low: None,
            confidence_high: None,
            source_attribution: "World Bank Open Data (CC BY 4.0)".to_string(),
            dataset_version: 1,
        });
    }
    out
}

fn measure<F, R>(name: &str, iters: usize, mut f: F) -> Duration
where
    F: FnMut() -> R,
{
    for _ in 0..3 {
        let _ = black_box(f());
    }
    let mut samples = Vec::with_capacity(iters);
    for _ in 0..iters {
        let t0 = Instant::now();
        let _ = black_box(f());
        samples.push(t0.elapsed());
    }
    samples.sort();
    let min = samples[0];
    let med = samples[iters / 2];
    let p95 = samples[((iters * 95) / 100).min(iters - 1)];
    let mean = samples.iter().copied().sum::<Duration>() / iters as u32;
    println!(
        "{:<34} | min {:>8.3} ms | med {:>8.3} ms | p95 {:>8.3} ms | mean {:>8.3} ms",
        name,
        min.as_secs_f64() * 1000.0,
        med.as_secs_f64() * 1000.0,
        p95.as_secs_f64() * 1000.0,
        mean.as_secs_f64() * 1000.0,
    );
    med
}

fn main() {
    let obs_10k = build_observations(10_000);
    let compact_10k = CompactSeriesBatch::from_observations(&obs_10k);
    let json_bytes = serde_json::to_vec(&obs_10k).unwrap();
    let bin_bytes = encode_compact_binary(&compact_10k).unwrap();
    let col_bytes = encode_columnar_ipc(&obs_10k).unwrap();
    let (gz_json_codec, gz_json) = maybe_compress_gzip(&json_bytes).unwrap();
    let (br_json_codec, br_json) = maybe_compress_brotli(&json_bytes).unwrap();
    let (gz_bin_codec, gz_bin) = maybe_compress_gzip(&bin_bytes).unwrap();
    let (br_col_codec, br_col) = maybe_compress_brotli(&col_bytes).unwrap();

    let delta_50 = DatasetDelta {
        dataset_id: "wb_macro_core".to_string(),
        from_seq: 10_000,
        to_seq: 10_050,
        dataset_version: 2,
        changes: obs_10k
            .iter()
            .take(50)
            .enumerate()
            .map(|(i, o)| DatasetChange {
                seq: 10_001 + i as u64,
                op: ChangeOp::Update,
                obs_id: o.obs_id.clone(),
                observation: Some(o.clone()),
                changed_at: chrono::Utc::now(),
            })
            .collect(),
        checksum_sha256: "bench".to_string(),
    };
    let delta_json = serde_json::to_vec(&delta_50).unwrap();
    let (_, delta_gz) = maybe_compress_gzip(&delta_json).unwrap();

    println!("=== ORCA-ECON PAYLOAD SIZES (10,000 observations) ===");
    println!("JSON raw                 : {:>10} B", json_bytes.len());
    println!(
        "JSON + gzip ({:?})      : {:>10} B ({:.2}x)",
        gz_json_codec,
        gz_json.len(),
        json_bytes.len() as f64 / gz_json.len() as f64
    );
    println!(
        "JSON + brotli ({:?})  : {:>10} B ({:.2}x)",
        br_json_codec,
        br_json.len(),
        json_bytes.len() as f64 / br_json.len() as f64
    );
    println!(
        "Compact Binary raw       : {:>10} B ({:.2}x vs JSON)",
        bin_bytes.len(),
        json_bytes.len() as f64 / bin_bytes.len() as f64
    );
    println!(
        "Compact Binary + gzip    : {:>10} B ({:.2}x vs JSON, {:?})",
        gz_bin.len(),
        json_bytes.len() as f64 / gz_bin.len() as f64,
        gz_bin_codec
    );
    println!(
        "Columnar SoA raw         : {:>10} B ({:.2}x vs JSON)",
        col_bytes.len(),
        json_bytes.len() as f64 / col_bytes.len() as f64
    );
    println!(
        "Columnar SoA + brotli    : {:>10} B ({:.2}x vs JSON, {:?})",
        br_col.len(),
        json_bytes.len() as f64 / br_col.len() as f64,
        br_col_codec
    );
    println!(
        "Delta 50 rows JSON raw   : {:>10} B ({:.2}x smaller vs full JSON)",
        delta_json.len(),
        json_bytes.len() as f64 / delta_json.len() as f64
    );
    println!(
        "Delta 50 rows JSON gzip  : {:>10} B ({:.2}x smaller vs full JSON)",
        delta_gz.len(),
        json_bytes.len() as f64 / delta_gz.len() as f64
    );
    println!();
    println!("=== ORCA-ECON TIMINGS ===");

    measure("json_encode_10k", 20, || {
        serde_json::to_vec(&obs_10k).unwrap()
    });
    measure("json_decode_10k", 20, || {
        serde_json::from_slice::<Vec<Observation>>(&json_bytes).unwrap()
    });
    measure("compact_bin_encode_10k", 30, || {
        encode_compact_binary(&compact_10k).unwrap()
    });
    measure("compact_bin_decode_10k", 30, || {
        decode_compact_binary(&bin_bytes).unwrap()
    });
    measure("columnar_soa_encode_10k", 30, || {
        encode_columnar_ipc(&obs_10k).unwrap()
    });
    measure("columnar_soa_decode_10k", 30, || {
        decode_columnar_ipc(&col_bytes).unwrap()
    });
    measure("gzip_compress_json_10k", 15, || {
        maybe_compress_gzip(&json_bytes).unwrap()
    });
    measure("brotli_compress_col_10k", 10, || {
        maybe_compress_brotli(&col_bytes).unwrap()
    });
    measure("gzip_decompress_bin_10k", 20, || {
        decompress_bounded(gz_bin_codec, &gz_bin, 64 * 1024 * 1024).unwrap()
    });

    let obs_2k = build_observations(2_000);
    let vals: Vec<Option<f64>> = (0..10_000)
        .map(|i| Some(100.0 + (i as f64) * 0.1))
        .collect();
    let pts_100k: Vec<(f64, f64)> = (0..100_000)
        .map(|i| {
            (
                i as f64,
                (i as f64 * 0.01).sin() * 50.0 + (i as f64) * 0.001,
            )
        })
        .collect();
    let shares = vec![42.0, 18.0, 12.0, 9.0, 6.0, 5.0, 4.0, 4.0];
    let cfg = AnomalyConfig::default();

    measure("yoy_sma_10k", 50, || {
        let g = yoy_growth(&vals, 12);
        sma(&g, 12)
    });
    measure("lttb_100k_to_500", 30, || lttb_downsample(&pts_100k, 500));
    measure("minmax_100k_to_500", 30, || {
        minmax_downsample(&pts_100k, 250)
    });
    measure("detect_anomalies_2k", 20, || {
        detect_anomalies(&obs_2k, &cfg)
    });
    measure("hhi_8_producers", 100, || hhi_concentration(&shares));
}
