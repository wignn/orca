use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use chrono::Utc;
use orca_econ::models::{
    DatasetDelta, DatasetMetadata, DatasetVersionInfo, Observation, ProviderStatusInfo, SyncState,
};
use orca_econ::protocol::{
    decode_compact_binary, decode_envelope_bytes, decompress_bounded, MAX_DECOMPRESSED_BYTES,
};

use crate::db::Database;
use crate::econ_store::{
    account_scope_for_email, apply_econ_delta_atomic, apply_econ_snapshot_atomic,
    load_econ_series_local, set_dataset_pinned,
};
use crate::paths::AppPaths;

pub mod feeds;

// A development override must never receive the signed-in gateway's credentials.
fn gateway_token(base: &str) -> String {
    let (token, gateway, _) = crate::auth::resolve_credentials();
    if gateway.trim_end_matches('/') == base.trim_end_matches('/') {
        token
    } else {
        String::new()
    }
}
pub const DEFAULT_ECON_DATASET_ID: &str = "wb_macro_core";

#[derive(Debug, Clone, PartialEq)]
pub enum EconFreshness {
    Empty,
    LocalCache {
        version: u64,
        seq: u64,
    },
    Syncing {
        local_version: u64,
    },
    Synced {
        version: u64,
        seq: u64,
        delta_applied: bool,
    },
    Offline {
        local_version: u64,
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum EconEvent {
    SeriesLoaded {
        dataset_id: String,
        indicator: String,
        observations: Arc<Vec<Observation>>,
        freshness: EconFreshness,
        source_note: String,
    },
    Feed(feeds::FeedUpdate),
    ProvidersLoaded(Vec<ProviderStatusInfo>),
    DatasetsLoaded(Vec<SyncState>),
    SyncError {
        dataset_id: String,
        message: String,
    },
}

/// Local-first Economic Intelligence sync client with bounded memory cache,
/// request deduplication, generation cancellation, and offline-safe SQLite fallback.
pub struct EconService {
    db: Arc<Database>,
    cache_dir: PathBuf,
    offline_mode: AtomicBool,
    generation: AtomicU64,
    feed_generation: AtomicU64,
    series_lock: tokio::sync::Mutex<()>,
    memory_cache: Mutex<HashMap<String, Arc<Vec<Observation>>>>,
    cancelled: AtomicBool,
}

impl EconService {
    pub fn new(db: Arc<Database>, paths: &AppPaths) -> Self {
        let cache_dir = paths.app_data_dir().join("econ_cache");
        let _ = std::fs::create_dir_all(&cache_dir);
        Self {
            db,
            cache_dir,
            offline_mode: AtomicBool::new(false),
            generation: AtomicU64::new(0),
            feed_generation: AtomicU64::new(0),
            series_lock: tokio::sync::Mutex::new(()),
            memory_cache: Mutex::new(HashMap::new()),
            cancelled: AtomicBool::new(false),
        }
    }

    pub fn base_url(&self) -> String {
        if let Ok(override_url) = std::env::var("ORCA_ECON_BASE_URL") {
            let trimmed = override_url.trim();
            if !trimmed.is_empty() {
                return trimmed.trim_end_matches('/').to_string();
            }
        }
        let (_, base, _) = crate::auth::resolve_credentials();
        base.trim_end_matches('/').to_string()
    }

    pub fn current_account_scope(&self) -> String {
        let email = crate::auth::auth_status().and_then(|p| p.email);
        account_scope_for_email(email.as_deref())
    }

    pub fn is_offline(&self) -> bool {
        self.offline_mode.load(Ordering::Acquire)
    }

    pub fn set_offline(&self, offline: bool) {
        self.offline_mode.store(offline, Ordering::Release);
        self.begin_series_request();
        self.begin_feed_refresh();
    }

    pub fn begin_series_request(&self) -> u64 {
        self.generation.fetch_add(1, Ordering::AcqRel) + 1
    }
    pub fn current_series_request(&self, request: u64) -> bool {
        self.generation.load(Ordering::Acquire) == request
            && !self.cancelled.load(Ordering::Acquire)
    }

    pub fn shutdown(&self) {
        self.cancelled.store(true, Ordering::Release);
        self.generation.fetch_add(1, Ordering::AcqRel);
    }

    pub fn toggle_pin(&self, dataset_id: &str, pinned: bool) -> Result<(), String> {
        let scope = self.current_account_scope();
        set_dataset_pinned(&self.db, &scope, dataset_id, pinned)
    }

    /// Reads local persistent cache synchronously for sub-100ms module opening.
    pub fn read_local_series(
        &self,
        account_scope: &str,
        dataset_id: &str,
        countries: &[String],
        indicator: Option<&str>,
    ) -> Result<EconEvent, String> {
        let mem_key = format!(
            "{account_scope}:{dataset_id}:{}:{}",
            countries.join(","),
            indicator.unwrap_or("*")
        );
        let local =
            load_econ_series_local(&self.db, account_scope, dataset_id, countries, indicator)?;
        let obs_arc = Arc::new(local.observations);
        if !obs_arc.is_empty() {
            if let Ok(mut guard) = self.memory_cache.lock() {
                if guard.len() > 32 {
                    guard.clear();
                }
                guard.insert(mem_key, Arc::clone(&obs_arc));
            }
        }
        let (ver, seq) = local
            .sync_state
            .as_ref()
            .map(|s| (s.local_version, s.local_seq))
            .unwrap_or((0, 0));
        let freshness = if obs_arc.is_empty() {
            EconFreshness::Empty
        } else if self.is_offline() {
            EconFreshness::Offline {
                local_version: ver,
                reason: "Offline mode enabled".to_string(),
            }
        } else {
            EconFreshness::LocalCache { version: ver, seq }
        };
        let note = match local.sync_state.and_then(|s| s.last_synced_at) {
            Some(dt) => format!("Local cache (synced {})", dt.format("%Y-%m-%d %H:%M UTC")),
            None if obs_arc.is_empty() => "No cached observations yet".to_string(),
            None => "Local cache".to_string(),
        };
        Ok(EconEvent::SeriesLoaded {
            dataset_id: dataset_id.to_string(),
            indicator: indicator.unwrap_or("").to_string(),
            observations: obs_arc,
            freshness,
            source_note: note,
        })
    }

    /// Performs version check -> incremental delta sync or full binary snapshot fetch
    /// against `base_url`, updating local SQLite atomically and falling back cleanly when offline.
    pub async fn sync_series(
        self: &Arc<Self>,
        base_url: String,
        account_scope: String,
        dataset_id: String,
        countries: Vec<String>,
        indicator: String,
        force_full: bool,
        request: u64,
    ) -> EconEvent {
        let _guard = self.series_lock.lock().await;
        let active = || self.current_series_request(request) && !self.is_offline();
        let cancelled = || EconEvent::SyncError {
            dataset_id: dataset_id.clone(),
            message: "Superseded request".into(),
        };
        if !self.current_series_request(request) {
            return cancelled();
        }

        let local = load_econ_series_local(
            &self.db,
            &account_scope,
            &dataset_id,
            &countries,
            (!indicator.is_empty()).then_some(indicator.as_str()),
        )
        .ok();
        let (local_ver, local_seq) = local
            .as_ref()
            .and_then(|l| l.sync_state.as_ref())
            .map(|s| (s.local_version, s.local_seq))
            .unwrap_or((0, 0));
        let cached_obs = Arc::new(
            local
                .as_ref()
                .map(|l| l.observations.clone())
                .unwrap_or_default(),
        );

        if self.cancelled.load(Ordering::Acquire) || self.is_offline() {
            return EconEvent::SeriesLoaded {
                dataset_id,
                indicator,
                observations: cached_obs,
                freshness: EconFreshness::Offline {
                    local_version: local_ver,
                    reason: "Offline mode active".into(),
                },
                source_note: "Serving local cache (offline)".into(),
            };
        }

        let client = match crate::auth::shared_http_client() {
            Ok(c) => c,
            Err(err) => {
                return EconEvent::SeriesLoaded {
                    dataset_id,
                    indicator,
                    observations: cached_obs,
                    freshness: EconFreshness::Offline {
                        local_version: local_ver,
                        reason: err,
                    },
                    source_note: "HTTP client unavailable; serving local cache".into(),
                };
            }
        };

        let token = gateway_token(&base_url);
        let base = base_url.trim_end_matches('/');

        // Step 1: lightweight dataset version check
        let ver_url = format!("{base}/api/v1/datasets/{dataset_id}/version");
        let mut req = client.get(&ver_url);
        if !token.is_empty() {
            req = req.bearer_auth(&token);
        }
        let remote_ver: DatasetVersionInfo = match req.send().await {
            Ok(resp) if resp.status().is_success() => match resp.json().await {
                Ok(v) => v,
                Err(err) => {
                    return EconEvent::SeriesLoaded {
                        dataset_id,
                        indicator,
                        observations: cached_obs,
                        freshness: EconFreshness::Offline {
                            local_version: local_ver,
                            reason: format!("invalid version response: {err}"),
                        },
                        source_note: "Serving local cache (invalid remote metadata)".into(),
                    };
                }
            },
            Ok(resp) => {
                let status = resp.status();
                return EconEvent::SeriesLoaded {
                    dataset_id,
                    indicator,
                    observations: cached_obs,
                    freshness: EconFreshness::Offline {
                        local_version: local_ver,
                        reason: format!("HTTP {status}"),
                    },
                    source_note: format!("Serving local cache (remote HTTP {status})"),
                };
            }
            Err(err) => {
                return EconEvent::SeriesLoaded {
                    dataset_id,
                    indicator,
                    observations: cached_obs,
                    freshness: EconFreshness::Offline {
                        local_version: local_ver,
                        reason: err.to_string(),
                    },
                    source_note: "Backend unreachable; serving local cache".into(),
                };
            }
        };

        if !active() {
            return cancelled();
        }
        if remote_ver.dataset_id != dataset_id
            || remote_ver.observation_count == 0 && !cached_obs.is_empty()
        {
            return EconEvent::SyncError {
                dataset_id,
                message: "No compatible remote snapshot; retaining cache".into(),
            };
        }
        let complete = local
            .as_ref()
            .and_then(|l| l.version.as_ref())
            .is_some_and(|v| v.observation_count == remote_ver.observation_count);
        // Do not consider an old, filtered cache a full snapshot.
        // Already up to date with non-empty local cache.
        if !force_full
            && complete
            && local_ver == remote_ver.dataset_version
            && local_seq == remote_ver.latest_seq
            && !cached_obs.is_empty()
        {
            return EconEvent::SeriesLoaded {
                dataset_id,
                indicator,
                observations: cached_obs,
                freshness: EconFreshness::Synced {
                    version: local_ver,
                    seq: local_seq,
                    delta_applied: false,
                },
                source_note: format!("Up to date (v{local_ver}, seq {local_seq})"),
            };
        }

        // Step 2: attempt incremental delta sync when we already hold a local version.
        if !force_full
            && complete
            && local_ver > 0
            && remote_ver.latest_seq > local_seq
            && remote_ver.latest_seq - local_seq <= 500
        {
            let changes_url = format!(
                "{base}/api/v1/datasets/{dataset_id}/changes?since_seq={local_seq}&limit=500&format=json"
            );
            let mut creq = client.get(&changes_url);
            if !token.is_empty() {
                creq = creq.bearer_auth(&token);
            }
            if let Ok(resp) = creq.send().await {
                if resp.status().is_success() {
                    if let Ok(delta) = resp.json::<DatasetDelta>().await {
                        if !active() {
                            return cancelled();
                        }
                        let valid = delta.dataset_id == dataset_id
                            && delta.from_seq == local_seq
                            && delta.to_seq == remote_ver.latest_seq
                            && delta.dataset_version == remote_ver.dataset_version
                            && delta.changes.len() as u64 == delta.to_seq - local_seq
                            && delta.changes.iter().enumerate().all(|(index, c)| {
                                c.seq == local_seq + 1 + index as u64
                                    && (c.op == orca_econ::models::ChangeOp::Delete
                                        || c.observation.as_ref().is_some_and(|o| {
                                            o.dataset_id == dataset_id && o.obs_id == c.obs_id
                                        }))
                            });
                        if let Some(Ok(applied)) =
                            valid.then(|| apply_econ_delta_atomic(&self.db, &account_scope, &delta))
                        {
                            let refreshed = load_econ_series_local(
                                &self.db,
                                &account_scope,
                                &dataset_id,
                                &countries,
                                (!indicator.is_empty()).then_some(indicator.as_str()),
                            )
                            .map(|l| Arc::new(l.observations))
                            .unwrap_or(cached_obs);
                            return EconEvent::SeriesLoaded {
                                dataset_id,
                                indicator,
                                observations: refreshed,
                                freshness: EconFreshness::Synced {
                                    version: delta.dataset_version,
                                    seq: delta.to_seq,
                                    delta_applied: true,
                                },
                                source_note: format!(
                                    "Delta synced {applied} changes (v{}, seq {})",
                                    delta.dataset_version, delta.to_seq
                                ),
                            };
                        }
                    }
                }
            }
        }

        // Step 3: full binary+gzip snapshot fallback (handles cold cache & sequence gaps).
        if !active() {
            return cancelled();
        }
        // The SQLite cursor is dataset-wide, so never replace its rows with just one UI filter.
        let s_url = format!(
            "{base}/api/v1/economy/series?dataset_id={dataset_id}&format=binary&limit=20000"
        );
        let mut sreq = client.get(&s_url).header("Accept-Encoding", "gzip");
        if !token.is_empty() {
            sreq = sreq.bearer_auth(&token);
        }
        let obs_res = match sreq.send().await {
            Ok(resp) if resp.status().is_success() => match resp.bytes().await {
                Ok(raw_bytes) => decode_envelope_bytes(&raw_bytes)
                    .and_then(|env| {
                        decompress_bounded(env.compression, &env.payload, MAX_DECOMPRESSED_BYTES)
                    })
                    .and_then(|buf| decode_compact_binary(&buf))
                    .map(|b| b.into_observations())
                    .map_err(|e| e.to_string()),
                Err(e) => Err(e.to_string()),
            },
            Ok(resp) => Err(format!("HTTP {}", resp.status())),
            Err(e) => Err(e.to_string()),
        };

        match obs_res {
            Ok(mut observations) => {
                if !active() {
                    return cancelled();
                }
                if observations.len() as u64 != remote_ver.observation_count
                    || observations.iter().any(|o| o.dataset_id != dataset_id)
                {
                    return EconEvent::SyncError {
                        dataset_id,
                        message: "Incomplete macro snapshot; retaining cache".into(),
                    };
                }
                let meta = DatasetMetadata {
                    dataset_id: dataset_id.clone(),
                    provider_id: "world_bank".to_string(),
                    title: dataset_id.clone(),
                    description: String::new(),
                    schema_version: remote_ver.schema_version,
                    dataset_version: remote_ver.dataset_version,
                    latest_seq: remote_ver.latest_seq,
                    observation_count: observations.len() as u64,
                    checksum_sha256: remote_ver.checksum_sha256.clone(),
                    frequency: orca_econ::models::Frequency::Annual,
                    license_name: "CC BY 4.0".to_string(),
                    attribution_text: "World Bank Open Data (api.worldbank.org)".to_string(),
                    redistribution_allowed: true,
                    delay_disclosure: "Delayed official statistics, not real-time.".to_string(),
                    last_modified_at: remote_ver.modified_at,
                    last_synced_at: Some(Utc::now()),
                    etag: None,
                };
                if let Err(reason) = apply_econ_snapshot_atomic(
                    &self.db,
                    &account_scope,
                    &meta,
                    &observations,
                    Some(&self.cache_dir),
                ) {
                    return EconEvent::SeriesLoaded {
                        dataset_id,
                        indicator,
                        observations: cached_obs,
                        freshness: EconFreshness::Offline {
                            local_version: local_ver,
                            reason: reason.clone(),
                        },
                        source_note: format!("Cache retained: {reason}"),
                    };
                }
                observations.retain(|o| {
                    (indicator.is_empty() || o.indicator_code == indicator)
                        && (countries.is_empty() || countries.contains(&o.country_iso3))
                });
                let out_arc = Arc::new(observations);
                EconEvent::SeriesLoaded {
                    dataset_id,
                    indicator,
                    observations: out_arc,
                    freshness: EconFreshness::Synced {
                        version: remote_ver.dataset_version,
                        seq: remote_ver.latest_seq,
                        delta_applied: false,
                    },
                    source_note: format!(
                        "Snapshot synced (v{}, seq {})",
                        remote_ver.dataset_version, remote_ver.latest_seq
                    ),
                }
            }
            Err(err) => EconEvent::SeriesLoaded {
                dataset_id,
                indicator,
                observations: cached_obs,
                freshness: EconFreshness::Offline {
                    local_version: local_ver,
                    reason: err.clone(),
                },
                source_note: format!("Serving local cache ({err})"),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;
    use orca_econ::models::{
        stable_obs_id, ChangeOp, DataQualityFlag, DatasetChange, Frequency, SeasonalAdjustment,
        Unit,
    };

    #[tokio::test]
    async fn econ_gateway_snapshot_keeps_other_countries_and_rejects_old_requests() {
        use orca_econ::{
            models::{observations_checksum, CompactSeriesBatch},
            protocol::{
                encode_compact_binary, encode_envelope_bytes, encode_raw_envelope,
                CompressionCodec, WireFormat,
            },
            providers::{parse_world_bank_v2_json, world_bank_default_indicators},
        };
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let tmp = std::env::temp_dir().join(format!("orca-econ-series-{}", uuid::Uuid::new_v4()));
        let paths = AppPaths::from_data_dir(tmp.clone());
        let db = Arc::new(Database::open_isolated(&paths).unwrap());
        let svc = Arc::new(EconService::new(db.clone(), &paths));
        let ds = DEFAULT_ECON_DATASET_ID;
        let indicator = &world_bank_default_indicators()[0];
        let data=parse_world_bank_v2_json(br#"[{},[{"countryiso3code":"IDN","date":"2022","value":10},{"countryiso3code":"USA","date":"2022","value":20}]]"#,ds,indicator,1).unwrap();
        assert_eq!(data.len(), 2);
        let meta = DatasetVersionInfo {
            dataset_id: ds.into(),
            dataset_version: 1,
            latest_seq: 2,
            observation_count: 2,
            checksum_sha256: observations_checksum(&data),
            modified_at: None,
            schema_version: 1,
        };
        let payload = encode_compact_binary(&CompactSeriesBatch::from_observations(&data)).unwrap();
        let bytes = encode_envelope_bytes(
            &encode_raw_envelope(payload, WireFormat::Binary, 0, 0, 1, CompressionCodec::Gzip)
                .unwrap(),
        )
        .unwrap();
        let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", socket.local_addr().unwrap());
        let server = tokio::spawn(async move {
            for reply in [serde_json::to_vec(&meta).unwrap(), bytes] {
                let (mut stream, _) = socket.accept().await.unwrap();
                let mut req = [0; 2048];
                let n = stream.read(&mut req).await.unwrap();
                let text = String::from_utf8_lossy(&req[..n]).to_lowercase();
                assert!(!text.contains("authorization:"));
                assert!(!text.contains("&country="));
                stream
                    .write_all(
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            reply.len()
                        )
                        .as_bytes(),
                    )
                    .await
                    .unwrap();
                stream.write_all(&reply).await.unwrap();
            }
        });
        let request = svc.begin_series_request();
        let event = svc
            .sync_series(
                base,
                "scope".into(),
                ds.into(),
                vec!["IDN".into()],
                indicator.code.clone(),
                false,
                request,
            )
            .await;
        assert!(
            matches!(&event,EconEvent::SeriesLoaded{observations,freshness:EconFreshness::Synced{..},..} if observations.len()==1 && observations[0].country_iso3=="IDN"),
            "{event:?}"
        );
        server.await.unwrap();
        assert_eq!(
            load_econ_series_local(&db, "scope", ds, &["USA".into()], None)
                .unwrap()
                .observations
                .len(),
            1
        );
        let feeds = svc.begin_feed_refresh();
        svc.set_offline(true);
        assert!(!svc.current_series_request(request));
        assert!(!svc.current_feed_request(feeds));
        drop(svc);
        drop(db);
        let _ = std::fs::remove_dir_all(tmp);
    }

    #[test]
    fn econ_store_handles_account_isolation_delta_revisions_pin_eviction_and_corruption() {
        let tmp = std::env::temp_dir().join(format!("orca-econ-store-{}", uuid::Uuid::new_v4()));
        let paths = AppPaths::from_data_dir(tmp.clone());
        let db = Arc::new(Database::open_isolated(&paths).expect("open db v8"));
        assert_eq!(db.schema_version().unwrap(), 8);

        let d2024 = NaiveDate::from_ymd_opt(2024, 12, 31).unwrap();
        let obs_a = vec![Observation {
            obs_id: stable_obs_id(
                "wb_macro_core",
                "IDN",
                None,
                "FP.CPI.TOTL.ZG",
                d2024,
                Frequency::Annual,
            ),
            dataset_id: "wb_macro_core".into(),
            country_iso3: "IDN".into(),
            region_code: None,
            indicator_code: "FP.CPI.TOTL.ZG".into(),
            observation_date: d2024,
            publication_date: None,
            revision_date: None,
            value: Some(2.6),
            exact_value: None,
            currency: None,
            unit: Unit::Percent,
            frequency: Frequency::Annual,
            seasonal_adjustment: SeasonalAdjustment::NotAdjusted,
            quality: DataQualityFlag::Observed,
            confidence_low: None,
            confidence_high: None,
            source_attribution: "World Bank".into(),
            dataset_version: 1,
        }];
        let meta = DatasetMetadata {
            dataset_id: "wb_macro_core".into(),
            provider_id: "world_bank".into(),
            title: "World Bank Macro Core".into(),
            description: String::new(),
            schema_version: 1,
            dataset_version: 1,
            latest_seq: 1,
            observation_count: 1,
            checksum_sha256: String::new(),
            frequency: Frequency::Annual,
            license_name: "CC BY 4.0".into(),
            attribution_text: "World Bank".into(),
            redistribution_allowed: true,
            delay_disclosure: "Delayed".into(),
            last_modified_at: None,
            last_synced_at: Some(Utc::now()),
            etag: None,
        };

        let cache_dir = tmp.join("econ_cache");
        apply_econ_snapshot_atomic(&db, "acct_alice", &meta, &obs_a, Some(&cache_dir)).unwrap();
        // Bob must NOT see Alice's cached rows (account-scoped isolation).
        let bob = load_econ_series_local(&db, "acct_bob", "wb_macro_core", &[], None).unwrap();
        assert!(bob.observations.is_empty());

        // Apply delta revision for Alice.
        let mut revised = obs_a[0].clone();
        revised.value = Some(2.9);
        revised.dataset_version = 2;
        let delta = DatasetDelta {
            dataset_id: "wb_macro_core".into(),
            from_seq: 1,
            to_seq: 2,
            dataset_version: 2,
            changes: vec![DatasetChange {
                seq: 2,
                op: ChangeOp::Update,
                obs_id: revised.obs_id.clone(),
                observation: Some(revised),
                changed_at: Utc::now(),
            }],
            checksum_sha256: "v2".into(),
        };
        assert_eq!(
            apply_econ_delta_atomic(&db, "acct_alice", &delta).unwrap(),
            1
        );
        let alice = load_econ_series_local(&db, "acct_alice", "wb_macro_core", &[], None).unwrap();
        assert_eq!(alice.observations[0].value, Some(2.9));
        assert_eq!(alice.sync_state.unwrap().local_version, 2);

        // Pin protects against eviction over budget.
        set_dataset_pinned(&db, "acct_alice", "wb_macro_core", true).unwrap();
        assert_eq!(
            crate::econ_store::evict_unpinned_over_budget(&db, "acct_alice", 0).unwrap(),
            0
        );

        // Blob corruption recovery removes damaged row without panicking.
        crate::econ_store::save_econ_blob(&db, "acct_alice", "snap", b"hello world").unwrap();
        assert_eq!(
            crate::econ_store::load_econ_blob(&db, "acct_alice", "snap").unwrap(),
            Some(b"hello world".to_vec())
        );
        db.with_conn(|conn| {
            conn.execute(
                "UPDATE econ_blobs SET checksum_sha256 = 'badhash' WHERE blob_key = 'snap'",
                [],
            )
            .map_err(|e| e.to_string())
        })
        .unwrap();
        assert!(crate::econ_store::load_econ_blob(&db, "acct_alice", "snap").is_err());
        assert_eq!(
            crate::econ_store::load_econ_blob(&db, "acct_alice", "snap").unwrap(),
            None
        );

        // Reopen DB offline via EconService and confirm cached series loads immediately.
        let svc = EconService::new(Arc::clone(&db), &paths);
        svc.set_offline(true);
        let ev = svc
            .read_local_series("acct_alice", "wb_macro_core", &[], Some("FP.CPI.TOTL.ZG"))
            .unwrap();
        assert!(matches!(
            ev,
            EconEvent::SeriesLoaded {
                observations,
                freshness: EconFreshness::Offline { local_version: 2, .. },
                ..
            } if observations.len() == 1 && observations[0].value == Some(2.9)
        ));

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
