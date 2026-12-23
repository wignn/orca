use std::path::Path;

use chrono::{DateTime, NaiveDate, Utc};
use orca_econ::columnar::{read_columnar_compressed, write_columnar_compressed};
use orca_econ::models::{
    observations_checksum, ChangeOp, DataQualityFlag, DatasetDelta, DatasetMetadata,
    DatasetVersionInfo, Frequency, Observation, SeasonalAdjustment, SyncState, Unit,
};
use orca_econ::protocol::{
    decompress_bounded, maybe_compress_gzip, CompressionCodec, MAX_DECOMPRESSED_BYTES,
};
use rusqlite::{params, OptionalExtension};
use sha2::{Digest, Sha256};

use crate::db::Database;

#[derive(Debug, Clone, PartialEq)]
pub struct LocalSeriesResult {
    pub dataset_id: String,
    pub version: Option<DatasetVersionInfo>,
    pub sync_state: Option<SyncState>,
    pub observations: Vec<Observation>,
}

/// Normalizes an account identifier into an isolated non-secret local cache scope.
pub fn account_scope_for_email(email: Option<&str>) -> String {
    let Some(raw) = email.map(str::trim).filter(|s| !s.is_empty()) else {
        return "public".to_string();
    };
    let digest = Sha256::digest(raw.to_ascii_lowercase().as_bytes());
    format!("acct_{}", hex_prefix(&digest, 8))
}

fn hex_prefix(bytes: &[u8], n: usize) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(n * 2);
    for &b in bytes.iter().take(n) {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0F) as usize] as char);
    }
    out
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    hex_prefix(&digest, digest.len())
}

fn parse_dt(raw: Option<String>) -> Option<DateTime<Utc>> {
    raw.and_then(|s| DateTime::parse_from_rfc3339(&s).ok())
        .map(|dt| dt.with_timezone(&Utc))
}

pub fn load_econ_series_local(
    db: &Database,
    account_scope: &str,
    dataset_id: &str,
    countries: &[String],
    indicator: Option<&str>,
) -> Result<LocalSeriesResult, String> {
    db.with_conn(|conn| {
        let sync_state = conn
            .query_row(
                "SELECT local_version, local_seq, last_synced_at, pinned, checksum_sha256
                 FROM econ_sync_meta WHERE account_scope = ?1 AND dataset_id = ?2",
                params![account_scope, dataset_id],
                |r| {
                    Ok(SyncState {
                        dataset_id: dataset_id.to_string(),
                        local_version: r.get::<_, i64>(0)? as u64,
                        local_seq: r.get::<_, i64>(1)? as u64,
                        last_synced_at: parse_dt(r.get(2)?),
                        pinned: r.get::<_, i64>(3)? != 0,
                        offline: false,
                        checksum_sha256: r.get(4)?,
                    })
                },
            )
            .optional()
            .map_err(|e| format!("failed to read econ_sync_meta: {e}"))?;

        let version = conn
            .query_row(
                "SELECT schema_version, dataset_version, latest_seq, last_modified_at,
                        observation_count, checksum_sha256
                 FROM econ_datasets WHERE account_scope = ?1 AND dataset_id = ?2",
                params![account_scope, dataset_id],
                |r| {
                    Ok(DatasetVersionInfo {
                        dataset_id: dataset_id.to_string(),
                        schema_version: r.get::<_, i64>(0)? as u32,
                        dataset_version: r.get::<_, i64>(1)? as u64,
                        latest_seq: r.get::<_, i64>(2)? as u64,
                        modified_at: parse_dt(r.get(3)?),
                        observation_count: r.get::<_, i64>(4)? as u64,
                        checksum_sha256: r.get(5)?,
                    })
                },
            )
            .optional()
            .map_err(|e| format!("failed to read econ_datasets: {e}"))?;

        let mut stmt = conn
            .prepare(
                "SELECT obs_id, dataset_id, country_iso3, region_code, indicator_code,
                        observation_date, publication_date, revision_date, value,
                        currency, unit, frequency, seasonal_adjustment, quality,
                        source_attribution, dataset_version
                 FROM econ_observations
                 WHERE account_scope = ?1 AND dataset_id = ?2
                   AND (?3 IS NULL OR indicator_code = ?3)
                 ORDER BY country_iso3 ASC, indicator_code ASC, observation_date ASC",
            )
            .map_err(|e| format!("failed to prepare econ_observations query: {e}"))?;

        let rows = stmt
            .query_map(params![account_scope, dataset_id, indicator], map_obs_row)
            .map_err(|e| format!("failed to query econ_observations: {e}"))?;

        let mut observations = Vec::new();
        for row in rows {
            let obs = row.map_err(|e| format!("failed to decode econ observation row: {e}"))?;
            if countries.is_empty()
                || countries
                    .iter()
                    .any(|c| c.eq_ignore_ascii_case(&obs.country_iso3))
            {
                observations.push(obs);
            }
        }

        Ok(LocalSeriesResult {
            dataset_id: dataset_id.to_string(),
            version,
            sync_state,
            observations,
        })
    })
}

pub fn list_econ_datasets_local(
    db: &Database,
    account_scope: &str,
) -> Result<Vec<SyncState>, String> {
    db.with_conn(|conn| {
        let mut stmt = conn
            .prepare(
                "SELECT dataset_id, local_version, local_seq, last_synced_at, pinned, checksum_sha256
                 FROM econ_sync_meta
                 WHERE account_scope = ?1
                 ORDER BY dataset_id ASC",
            )
            .map_err(|e| format!("failed to list econ_sync_meta: {e}"))?;
        let rows = stmt
            .query_map(params![account_scope], |r| {
                Ok(SyncState {
                    dataset_id: r.get(0)?,
                    local_version: r.get::<_, i64>(1)? as u64,
                    local_seq: r.get::<_, i64>(2)? as u64,
                    last_synced_at: parse_dt(r.get(3)?),
                    pinned: r.get::<_, i64>(4)? != 0,
                    offline: false,
                    checksum_sha256: r.get(5)?,
                })
            })
            .map_err(|e| format!("failed to query econ_sync_meta: {e}"))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("failed to collect econ_sync_meta: {e}"))
    })
}

/// Atomically stores a full economic dataset snapshot with optional compressed columnar export.
pub fn apply_econ_snapshot_atomic(
    db: &Database,
    account_scope: &str,
    meta: &DatasetMetadata,
    observations: &[Observation],
    columnar_cache_dir: Option<&Path>,
) -> Result<(), String> {
    let computed_checksum = observations_checksum(observations);
    if !meta.checksum_sha256.is_empty() && meta.checksum_sha256 != computed_checksum {
        return Err(format!(
            "checksum mismatch for '{}': expected {}, got {}",
            meta.dataset_id, meta.checksum_sha256, computed_checksum
        ));
    }

    let now_str = Utc::now().to_rfc3339();
    let approx_bytes = (observations.len() * 160) as i64;

    db.with_conn(|conn| {
        let tx = conn
            .transaction()
            .map_err(|e| format!("failed to start econ snapshot tx: {e}"))?;

        tx.execute(
            "INSERT INTO econ_datasets (
                account_scope, dataset_id, provider_id, title, schema_version,
                dataset_version, latest_seq, observation_count, checksum_sha256,
                frequency, license_name, attribution_text, delay_disclosure,
                last_modified_at, size_bytes, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
             ON CONFLICT(account_scope, dataset_id) DO UPDATE SET
                title = excluded.title,
                dataset_version = excluded.dataset_version,
                latest_seq = excluded.latest_seq,
                observation_count = excluded.observation_count,
                checksum_sha256 = excluded.checksum_sha256,
                last_modified_at = excluded.last_modified_at,
                size_bytes = excluded.size_bytes,
                updated_at = excluded.updated_at",
            params![
                account_scope,
                meta.dataset_id,
                meta.provider_id,
                meta.title,
                meta.schema_version as i64,
                meta.dataset_version as i64,
                meta.latest_seq as i64,
                observations.len() as i64,
                computed_checksum,
                meta.frequency.as_str(),
                meta.license_name,
                meta.attribution_text,
                meta.delay_disclosure,
                meta.last_modified_at.map(|d| d.to_rfc3339()),
                approx_bytes,
                now_str,
            ],
        )
        .map_err(|e| format!("failed to upsert econ_datasets: {e}"))?;

        tx.execute(
            "DELETE FROM econ_observations WHERE account_scope = ?1 AND dataset_id = ?2",
            params![account_scope, meta.dataset_id],
        )
        .map_err(|e| format!("failed to clear stale econ_observations: {e}"))?;

        for obs in observations {
            upsert_obs_tx(&tx, account_scope, obs, &now_str)?;
        }

        tx.execute(
            "INSERT INTO econ_sync_meta (
                account_scope, dataset_id, local_version, local_seq,
                last_synced_at, pinned, checksum_sha256
             ) VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6)
             ON CONFLICT(account_scope, dataset_id) DO UPDATE SET
                local_version = excluded.local_version,
                local_seq = excluded.local_seq,
                last_synced_at = excluded.last_synced_at,
                checksum_sha256 = excluded.checksum_sha256",
            params![
                account_scope,
                meta.dataset_id,
                meta.dataset_version as i64,
                meta.latest_seq as i64,
                now_str,
                computed_checksum,
            ],
        )
        .map_err(|e| format!("failed to upsert econ_sync_meta: {e}"))?;

        tx.commit()
            .map_err(|e| format!("failed to commit econ snapshot tx: {e}"))
    })?;

    if let Some(dir) = columnar_cache_dir {
        if !observations.is_empty() {
            let file = dir.join(format!("{}_{}.ocf", account_scope, meta.dataset_id));
            let _ = write_columnar_compressed(&file, observations);
        }
    }
    Ok(())
}

pub fn load_columnar_cache_file(
    columnar_cache_dir: &Path,
    account_scope: &str,
    dataset_id: &str,
) -> Result<Option<Vec<Observation>>, String> {
    let file = columnar_cache_dir.join(format!("{}_{}.ocf", account_scope, dataset_id));
    if !file.is_file() {
        return Ok(None);
    }
    match read_columnar_compressed(&file) {
        Ok(obs) => Ok(Some(obs)),
        Err(err) => {
            // Corruption recovery: delete damaged cache file so caller cleanly re-syncs.
            let _ = std::fs::remove_file(&file);
            Err(format!("corrupted columnar cache removed: {err}"))
        }
    }
}

/// Atomically applies incremental insert/update/delete changes and records local revisions.
pub fn apply_econ_delta_atomic(
    db: &Database,
    account_scope: &str,
    delta: &DatasetDelta,
) -> Result<usize, String> {
    let now_str = Utc::now().to_rfc3339();
    db.with_conn(|conn| {
        let tx = conn
            .transaction()
            .map_err(|e| format!("failed to start econ delta tx: {e}"))?;

        let prev_ver: u64 = tx
            .query_row(
                "SELECT local_version FROM econ_sync_meta
                 WHERE account_scope = ?1 AND dataset_id = ?2",
                params![account_scope, delta.dataset_id],
                |r| Ok(r.get::<_, i64>(0)? as u64),
            )
            .optional()
            .map_err(|e| e.to_string())?
            .unwrap_or(0);

        let mut applied = 0usize;
        for ch in &delta.changes {
            match ch.op {
                ChangeOp::Delete => {
                    tx.execute(
                        "DELETE FROM econ_observations
                         WHERE account_scope = ?1 AND obs_id = ?2",
                        params![account_scope, ch.obs_id],
                    )
                    .map_err(|e| e.to_string())?;
                    applied += 1;
                }
                ChangeOp::Insert | ChangeOp::Update => {
                    let Some(obs) = ch.observation.as_ref() else {
                        continue;
                    };
                    let old_val: Option<Option<f64>> = tx
                        .query_row(
                            "SELECT value FROM econ_observations
                             WHERE account_scope = ?1 AND obs_id = ?2",
                            params![account_scope, obs.obs_id],
                            |r| r.get(0),
                        )
                        .optional()
                        .map_err(|e| e.to_string())?;
                    if let Some(prev) = old_val {
                        let changed = match (prev, obs.value) {
                            (None, None) => false,
                            (Some(a), Some(b)) => (a - b).abs() > 1e-12,
                            _ => true,
                        };
                        if changed {
                            tx.execute(
                                "INSERT INTO econ_revisions (
                                    account_scope, obs_id, dataset_id, previous_value,
                                    new_value, revised_at, previous_version, new_version
                                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                                params![
                                    account_scope,
                                    obs.obs_id,
                                    delta.dataset_id,
                                    prev,
                                    obs.value,
                                    now_str,
                                    prev_ver as i64,
                                    delta.dataset_version as i64,
                                ],
                            )
                            .map_err(|e| e.to_string())?;
                        }
                    }
                    upsert_obs_tx(&tx, account_scope, obs, &now_str)?;
                    applied += 1;
                }
            }
        }

        let obs_count: i64 = tx
            .query_row(
                "SELECT COUNT(*) FROM econ_observations
                 WHERE account_scope = ?1 AND dataset_id = ?2",
                params![account_scope, delta.dataset_id],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;

        tx.execute(
            "INSERT INTO econ_sync_meta (
                account_scope, dataset_id, local_version, local_seq,
                last_synced_at, pinned, checksum_sha256
             ) VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6)
             ON CONFLICT(account_scope, dataset_id) DO UPDATE SET
                local_version = excluded.local_version,
                local_seq = excluded.local_seq,
                last_synced_at = excluded.last_synced_at,
                checksum_sha256 = excluded.checksum_sha256",
            params![
                account_scope,
                delta.dataset_id,
                delta.dataset_version as i64,
                delta.to_seq as i64,
                now_str,
                delta.checksum_sha256,
            ],
        )
        .map_err(|e| e.to_string())?;

        tx.execute(
            "UPDATE econ_datasets SET
                dataset_version = ?3,
                latest_seq = ?4,
                observation_count = ?5,
                checksum_sha256 = ?6,
                updated_at = ?7
             WHERE account_scope = ?1 AND dataset_id = ?2",
            params![
                account_scope,
                delta.dataset_id,
                delta.dataset_version as i64,
                delta.to_seq as i64,
                obs_count,
                delta.checksum_sha256,
                now_str,
            ],
        )
        .map_err(|e| e.to_string())?;

        tx.commit()
            .map_err(|e| format!("failed to commit econ delta tx: {e}"))?;
        Ok(applied)
    })
}

pub fn set_dataset_pinned(
    db: &Database,
    account_scope: &str,
    dataset_id: &str,
    pinned: bool,
) -> Result<(), String> {
    db.with_conn(|conn| {
        conn.execute(
            "INSERT INTO econ_sync_meta (
                account_scope, dataset_id, local_version, local_seq,
                last_synced_at, pinned, checksum_sha256
             ) VALUES (?1, ?2, 0, 0, NULL, ?3, '')
             ON CONFLICT(account_scope, dataset_id) DO UPDATE SET
                pinned = excluded.pinned",
            params![account_scope, dataset_id, pinned as i64],
        )
        .map_err(|e| format!("failed to update pin state: {e}"))?;
        Ok(())
    })
}

/// Evicts oldest unpinned cached datasets until total stored bytes <= `max_bytes`.
pub fn evict_unpinned_over_budget(
    db: &Database,
    account_scope: &str,
    max_bytes: u64,
) -> Result<usize, String> {
    db.with_conn(|conn| {
        let mut total: i64 = conn
            .query_row(
                "SELECT COALESCE(SUM(size_bytes), 0) FROM econ_datasets WHERE account_scope = ?1",
                params![account_scope],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        if total <= max_bytes as i64 {
            return Ok(0);
        }

        let mut stmt = conn
            .prepare(
                "SELECT d.dataset_id, d.size_bytes
                 FROM econ_datasets d
                 LEFT JOIN econ_sync_meta s
                   ON s.account_scope = d.account_scope AND s.dataset_id = d.dataset_id
                 WHERE d.account_scope = ?1 AND COALESCE(s.pinned, 0) = 0
                 ORDER BY d.updated_at ASC",
            )
            .map_err(|e| e.to_string())?;
        let candidates: Vec<(String, i64)> = stmt
            .query_map(params![account_scope], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        drop(stmt);

        let mut evicted = 0usize;
        for (ds_id, sz) in candidates {
            if total <= max_bytes as i64 {
                break;
            }
            conn.execute(
                "DELETE FROM econ_observations WHERE account_scope = ?1 AND dataset_id = ?2",
                params![account_scope, ds_id],
            )
            .map_err(|e| e.to_string())?;
            conn.execute(
                "DELETE FROM econ_datasets WHERE account_scope = ?1 AND dataset_id = ?2",
                params![account_scope, ds_id],
            )
            .map_err(|e| e.to_string())?;
            conn.execute(
                "DELETE FROM econ_sync_meta WHERE account_scope = ?1 AND dataset_id = ?2",
                params![account_scope, ds_id],
            )
            .map_err(|e| e.to_string())?;
            total -= sz;
            evicted += 1;
        }
        Ok(evicted)
    })
}

pub fn save_econ_blob(
    db: &Database,
    account_scope: &str,
    blob_key: &str,
    raw_bytes: &[u8],
) -> Result<(), String> {
    let checksum = sha256_hex(raw_bytes);
    let (codec, payload) = maybe_compress_gzip(raw_bytes).map_err(|e| e.to_string())?;
    let now_str = Utc::now().to_rfc3339();
    db.with_conn(|conn| {
        conn.execute(
            "INSERT INTO econ_blobs (
                account_scope, blob_key, codec, payload, checksum_sha256,
                uncompressed_bytes, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(account_scope, blob_key) DO UPDATE SET
                codec = excluded.codec,
                payload = excluded.payload,
                checksum_sha256 = excluded.checksum_sha256,
                uncompressed_bytes = excluded.uncompressed_bytes,
                updated_at = excluded.updated_at",
            params![
                account_scope,
                blob_key,
                codec.to_tag() as i64,
                payload,
                checksum,
                raw_bytes.len() as i64,
                now_str,
            ],
        )
        .map_err(|e| format!("failed to save econ blob '{blob_key}': {e}"))?;
        Ok(())
    })
}

/// Loads and SHA-256-verifies a cached blob. Automatically purges corrupted rows instead of panicking.
pub fn load_econ_blob(
    db: &Database,
    account_scope: &str,
    blob_key: &str,
) -> Result<Option<Vec<u8>>, String> {
    let row: Option<(i64, Vec<u8>, String)> = db.with_conn(|conn| {
        conn.query_row(
            "SELECT codec, payload, checksum_sha256 FROM econ_blobs
             WHERE account_scope = ?1 AND blob_key = ?2",
            params![account_scope, blob_key],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .map_err(|e| format!("failed to read econ blob '{blob_key}': {e}"))
    })?;

    let Some((codec_tag, payload, expected_checksum)) = row else {
        return Ok(None);
    };
    let codec = match CompressionCodec::from_tag(codec_tag as u8) {
        Ok(c) => c,
        Err(err) => {
            let _ = delete_econ_blob(db, account_scope, blob_key);
            return Err(format!("cache corrupted (codec): {err}"));
        }
    };
    let raw = match decompress_bounded(codec, &payload, MAX_DECOMPRESSED_BYTES) {
        Ok(b) => b,
        Err(err) => {
            let _ = delete_econ_blob(db, account_scope, blob_key);
            return Err(format!("cache corrupted (decompress): {err}"));
        }
    };
    let actual_checksum = sha256_hex(&raw);
    if actual_checksum != expected_checksum {
        let _ = delete_econ_blob(db, account_scope, blob_key);
        return Err(format!(
            "cache corrupted (checksum mismatch for '{blob_key}'): purged entry"
        ));
    }
    Ok(Some(raw))
}

fn delete_econ_blob(db: &Database, account_scope: &str, blob_key: &str) -> Result<(), String> {
    db.with_conn(|conn| {
        conn.execute(
            "DELETE FROM econ_blobs WHERE account_scope = ?1 AND blob_key = ?2",
            params![account_scope, blob_key],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    })
}

fn upsert_obs_tx(
    tx: &rusqlite::Transaction<'_>,
    account_scope: &str,
    o: &Observation,
    now_str: &str,
) -> Result<(), String> {
    tx.execute(
        "INSERT OR REPLACE INTO econ_observations (
            account_scope, obs_id, dataset_id, country_iso3, region_code,
            indicator_code, observation_date, publication_date, revision_date,
            value, currency, unit, frequency, seasonal_adjustment, quality,
            source_attribution, dataset_version, updated_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)",
        params![
            account_scope,
            o.obs_id,
            o.dataset_id,
            o.country_iso3,
            o.region_code,
            o.indicator_code,
            o.observation_date.format("%Y-%m-%d").to_string(),
            o.publication_date
                .map(|d| d.format("%Y-%m-%d").to_string()),
            o.revision_date.map(|d| d.to_rfc3339()),
            o.value,
            o.currency,
            o.unit.as_str(),
            o.frequency.as_str(),
            o.seasonal_adjustment.as_str(),
            o.quality.as_str(),
            o.source_attribution,
            o.dataset_version as i64,
            now_str,
        ],
    )
    .map_err(|e| format!("failed to upsert econ observation: {e}"))?;
    Ok(())
}

fn map_obs_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Observation> {
    let obs_date_s: String = r.get(5)?;
    let pub_date_s: Option<String> = r.get(6)?;
    let rev_date_s: Option<String> = r.get(7)?;
    Ok(Observation {
        obs_id: r.get(0)?,
        dataset_id: r.get(1)?,
        country_iso3: r.get(2)?,
        region_code: r.get(3)?,
        indicator_code: r.get(4)?,
        observation_date: NaiveDate::parse_from_str(&obs_date_s, "%Y-%m-%d")
            .unwrap_or_else(|_| NaiveDate::from_ymd_opt(1970, 1, 1).unwrap()),
        publication_date: pub_date_s
            .as_deref()
            .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()),
        revision_date: parse_dt(rev_date_s),
        value: r.get(8)?,
        exact_value: None,
        currency: r.get(9)?,
        unit: Unit::from_label(&r.get::<_, String>(10)?),
        frequency: Frequency::parse_str(&r.get::<_, String>(11)?),
        seasonal_adjustment: SeasonalAdjustment::parse_str(&r.get::<_, String>(12)?),
        quality: DataQualityFlag::parse_str(&r.get::<_, String>(13)?),
        confidence_low: None,
        confidence_high: None,
        source_attribution: r.get(14)?,
        dataset_version: r.get::<_, i64>(15)? as u64,
    })
}
