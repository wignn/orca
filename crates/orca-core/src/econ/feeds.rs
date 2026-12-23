//! Bounded gateway snapshots for the non-series panels in Macro Desk.
use super::{EconEvent, EconService};
use crate::econ_store::{load_econ_blob, save_econ_blob};
use chrono::{DateTime, Utc};
use orca_econ::models::{
    CommodityRecord, CorporateEntity, CorporateRelationship, DatasetMetadata, EnergyRecord,
    FoodPriceRecord, NightlightCell, ProviderStatusInfo,
};
use serde::{Deserialize, Serialize};
use std::{
    sync::{atomic::Ordering, Arc},
    time::Duration,
};

const MAX_BODY: usize = 8 * 1024 * 1024;
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Feed {
    Providers,
    Datasets,
    Minerals,
    Food,
    Lights,
    Production,
    Inventory,
    Prices,
    Entities,
    Relationships,
}
impl Feed {
    pub const ALL: [Self; 10] = [
        Self::Providers,
        Self::Datasets,
        Self::Minerals,
        Self::Food,
        Self::Lights,
        Self::Production,
        Self::Inventory,
        Self::Prices,
        Self::Entities,
        Self::Relationships,
    ];
    fn path(self) -> &'static str {
        match self {
            Self::Providers => "providers",
            Self::Datasets => "datasets",
            Self::Minerals => "minerals/production?limit=5000", // records also contain reserves
            Self::Food => "food/prices",
            Self::Lights => "geospatial/nightlights?limit=1000",
            Self::Production => "energy/production",
            Self::Inventory => "energy/inventory",
            Self::Prices => "energy/prices",
            Self::Entities => "corporate/entities",
            Self::Relationships => "corporate/relationships",
        }
    }
    fn decode(self, body: &[u8]) -> Result<FeedData, String> {
        #[derive(Deserialize)]
        struct Records<T> {
            records: Vec<T>,
        }
        #[derive(Deserialize)]
        struct Providers {
            providers: Vec<ProviderStatusInfo>,
        }
        #[derive(Deserialize)]
        struct Datasets {
            datasets: Vec<DatasetMetadata>,
        }
        #[derive(Deserialize)]
        struct Entities {
            entities: Vec<CorporateEntity>,
        }
        #[derive(Deserialize)]
        struct Relationships {
            relationships: Vec<CorporateRelationship>,
        }
        #[derive(Deserialize)]
        struct Lights {
            cells: Vec<NightlightCell>,
            #[serde(default)]
            regions: Vec<RegionalLight>,
        }
        fn decode<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, String> {
            serde_json::from_slice(body).map_err(|e| format!("Invalid gateway response: {e}"))
        }
        Ok(match self {
            Self::Providers => FeedData::Providers(decode::<Providers>(body)?.providers),
            Self::Datasets => FeedData::Datasets(decode::<Datasets>(body)?.datasets),
            Self::Minerals => FeedData::Minerals(decode::<Records<CommodityRecord>>(body)?.records),
            Self::Food => FeedData::Food(decode::<Records<FoodPriceRecord>>(body)?.records),
            Self::Lights => {
                let Lights { cells, regions } = decode(body)?;
                FeedData::Lights { cells, regions }
            }
            Self::Production | Self::Inventory | Self::Prices => {
                FeedData::Energy(decode::<Records<EnergyRecord>>(body)?.records)
            }
            Self::Entities => FeedData::Entities(decode::<Entities>(body)?.entities),
            Self::Relationships => {
                FeedData::Relationships(decode::<Relationships>(body)?.relationships)
            }
        })
    }
}
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct RegionalLight {
    pub country_iso3: String,
    pub adm2: String,
    pub name: String,
    pub period: String,
    pub frequency: String,
    pub mean_radiance: Option<f64>,
}
#[derive(Debug, Clone, PartialEq)]
pub enum FeedData {
    Providers(Vec<ProviderStatusInfo>),
    Datasets(Vec<DatasetMetadata>),
    Minerals(Vec<CommodityRecord>),
    Food(Vec<FoodPriceRecord>),
    Lights {
        cells: Vec<NightlightCell>,
        regions: Vec<RegionalLight>,
    },
    Energy(Vec<EnergyRecord>),
    Entities(Vec<CorporateEntity>),
    Relationships(Vec<CorporateRelationship>),
}
#[derive(Debug, Clone, PartialEq)]
pub struct FeedUpdate {
    pub request: u64,
    pub feed: Feed,
    pub data: Option<FeedData>,
    pub cached: bool,
    pub at: Option<DateTime<Utc>>,
    pub error: Option<String>,
}
#[derive(Serialize, Deserialize)]
struct Cached {
    at: DateTime<Utc>,
    body: String,
}

impl EconService {
    pub fn begin_feed_refresh(&self) -> u64 {
        self.feed_generation.fetch_add(1, Ordering::AcqRel) + 1
    }
    pub fn current_feed_request(&self, request: u64) -> bool {
        self.feed_generation.load(Ordering::Acquire) == request
            && !self.cancelled.load(Ordering::Acquire)
    }
    fn cached_feed(
        &self,
        scope: &str,
        feed: Feed,
    ) -> Result<Option<(FeedData, DateTime<Utc>)>, String> {
        let Some(bytes) = load_econ_blob(&self.db, scope, feed.path())? else {
            return Ok(None);
        };
        let stored: Cached = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        Ok(Some((feed.decode(stored.body.as_bytes())?, stored.at)))
    }
    async fn fetch_feed(
        &self,
        base: &str,
        token: &str,
        scope: &str,
        feed: Feed,
    ) -> Result<FeedData, String> {
        if self.is_offline() || self.cancelled.load(Ordering::Acquire) {
            return Err("offline".into());
        }
        let mut req = crate::auth::shared_http_client()?
            .get(format!(
                "{}/api/v1/{}",
                base.trim_end_matches('/'),
                feed.path()
            ))
            .timeout(Duration::from_secs(18));
        if !token.is_empty() {
            req = req.bearer_auth(token)
        }
        let mut response = req.send().await.map_err(|e| e.without_url().to_string())?;
        if !response.status().is_success() {
            return Err(format!("HTTP {}", response.status()));
        }
        if response
            .content_length()
            .is_some_and(|n| n > MAX_BODY as u64)
        {
            return Err("Response exceeds 8 MiB".into());
        }
        let mut body = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|e| e.without_url().to_string())?
        {
            if body.len() + chunk.len() > MAX_BODY {
                return Err("Response exceeds 8 MiB".into());
            }
            body.extend_from_slice(&chunk);
        }
        let data = feed.decode(&body)?;
        if self.is_offline() || self.cancelled.load(Ordering::Acquire) {
            return Err("offline".into());
        }
        let cached = Cached {
            at: Utc::now(),
            body: String::from_utf8(body).map_err(|e| e.to_string())?,
        };
        let payload = serde_json::to_vec(&cached).map_err(|e| e.to_string())?;
        let db = self.db.clone();
        let scope = scope.to_owned();
        tokio::task::spawn_blocking(move || save_econ_blob(&db, &scope, feed.path(), &payload))
            .await
            .map_err(|e| e.to_string())??;
        Ok(data)
    }
    pub async fn refresh_feeds(
        self: &Arc<Self>,
        request: u64,
        base: String,
        scope: String,
        online: bool,
        sink: crate::EventSink,
    ) {
        let credentials = crate::auth::credentials_epoch();
        let token = if online && !self.is_offline() {
            super::gateway_token(&base)
        } else {
            String::new()
        };
        let scope = format!("{scope}|{base}");
        let mut tasks = tokio::task::JoinSet::new();
        // Finish the local pass before any slow gateway request can delay other panels.
        for feed in Feed::ALL {
            if !self.current_feed_request(request)
                || credentials != crate::auth::credentials_epoch()
            {
                return;
            }
            let svc = self.clone();
            let key = scope.clone();
            let local = tokio::task::spawn_blocking(move || svc.cached_feed(&key, feed))
                .await
                .ok()
                .and_then(Result::ok)
                .flatten();
            let can_fetch = online && !self.is_offline();
            if local.is_some() || !can_fetch {
                let (data, at) = local.map_or((None, None), |(d, t)| (Some(d), Some(t)));
                sink.emit(crate::CoreEvent::EconUpdated(EconEvent::Feed(FeedUpdate {
                    request,
                    feed,
                    data,
                    cached: true,
                    at,
                    error: None,
                })));
            }
        }
        if !online || self.is_offline() {
            return;
        }
        for feed in Feed::ALL {
            while tasks.len() >= 3 {
                tasks.join_next().await;
            }
            let (svc, key, url, token, sink) = (
                self.clone(),
                scope.clone(),
                base.clone(),
                token.clone(),
                sink.clone(),
            );
            tasks.spawn(async move {
                if !svc.current_feed_request(request)
                    || credentials != crate::auth::credentials_epoch()
                {
                    return;
                }
                let result = svc.fetch_feed(&url, &token, &key, feed).await;
                if !svc.current_feed_request(request)
                    || credentials != crate::auth::credentials_epoch()
                {
                    return;
                }
                let (data, error) = match result {
                    Ok(d) => (Some(d), None),
                    Err(e) => (None, Some(e)),
                };
                sink.emit(crate::CoreEvent::EconUpdated(EconEvent::Feed(FeedUpdate {
                    request,
                    feed,
                    data,
                    cached: false,
                    at: error.is_none().then(Utc::now),
                    error,
                })));
            });
        }
        while tasks.join_next().await.is_some() {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[test]
    fn regions_without_coordinates_are_not_map_points() {
        let body=br#"{"cells":[],"regions":[{"country_iso3":"IDN","adm2":"IDN001","name":"Bandung","period":"2023","frequency":"annual","mean_radiance":null}]}"#;
        let FeedData::Lights { cells, regions } = Feed::Lights.decode(body).unwrap() else {
            panic!()
        };
        assert!(cells.is_empty());
        assert_eq!(regions[0].name, "Bandung");
        assert_eq!(regions[0].mean_radiance, None);
        assert!(Feed::Food.decode(br#"{"error":"failed"}"#).is_err());
        assert!(Feed::Minerals.decode(b"<html>").is_err());
        assert!(Feed::Food.decode(br#"{"records":[]}"#).is_ok());
    }

    #[tokio::test]
    async fn gateway_auth_cache_and_partial_outage_are_account_scoped() {
        let root = std::env::temp_dir().join(format!("orca-gateway-{}", uuid::Uuid::new_v4()));
        let paths = crate::paths::AppPaths::from_data_dir(root.clone());
        let db = Arc::new(crate::db::Database::open_isolated(&paths).unwrap());
        let service = EconService::new(db.clone(), &paths);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            for reply in [
                r#"{"records":[{"record_id":"a","commodity":"Nickel","country_iso3":"IDN","year":2024,"production":12,"unit":"t","source_attribution":"USGS"}]}"#,
                r#"{"error":"no records"}"#,
            ] {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).await.unwrap();
                let request = String::from_utf8_lossy(&buf[..n]).to_ascii_lowercase();
                assert!(request.starts_with("get /api/v1/minerals/production?limit=5000 "));
                assert!(request.contains("authorization: bearer unit-test"));
                stream.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",reply.len(),reply).as_bytes()).await.unwrap();
            }
        });
        let feed = Feed::Minerals;
        let first = service
            .fetch_feed(&base, "unit-test", "acct-a", feed)
            .await
            .unwrap();
        assert!(matches!(first,FeedData::Minerals(ref m) if m[0].production==Some(12.0)));
        assert!(service
            .fetch_feed(&base, "unit-test", "acct-a", feed)
            .await
            .is_err());
        assert_eq!(
            service.cached_feed("acct-a", feed).unwrap().unwrap().0,
            first
        );
        assert!(service.cached_feed("acct-b", feed).unwrap().is_none());
        service.set_offline(true);
        assert!(service
            .fetch_feed(&base, "unit-test", "acct-a", feed)
            .await
            .unwrap_err()
            .contains("offline"));
        server.await.unwrap();
        drop(service);
        drop(db);
        let _ = std::fs::remove_dir_all(root);
    }
}
