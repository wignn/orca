use std::collections::HashMap;
use std::fmt;

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::EconError;

/// Compact numeric identifier for a country entry in a dictionary-encoded batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct CountryId(pub u16);

/// Compact numeric identifier for an indicator entry in a dictionary-encoded batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct IndicatorId(pub u16);

/// Strongly typed ISO 3166-1 alpha-3 code stored inline without heap allocation.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Iso3(pub [u8; 3]);

impl Iso3 {
    pub fn parse(raw: &str) -> Result<Self, EconError> {
        let trimmed = raw.trim().to_ascii_uppercase();
        let bytes = trimmed.as_bytes();
        if bytes.len() != 3 || !bytes.iter().all(|b| b.is_ascii_alphanumeric()) {
            return Err(EconError::InvalidInput(format!("invalid ISO3 code: {raw}")));
        }
        Ok(Self([bytes[0], bytes[1], bytes[2]]))
    }

    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.0).unwrap_or("UNK")
    }
}

impl fmt::Debug for Iso3 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl fmt::Display for Iso3 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl Serialize for Iso3 {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for Iso3 {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        Iso3::parse(&s).map_err(serde::de::Error::custom)
    }
}

/// Strongly typed ISO 3166-1 alpha-2 code stored inline without heap allocation.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Iso2(pub [u8; 2]);

impl Iso2 {
    pub fn parse(raw: &str) -> Result<Self, EconError> {
        let trimmed = raw.trim().to_ascii_uppercase();
        let bytes = trimmed.as_bytes();
        if bytes.len() != 2 || !bytes.iter().all(|b| b.is_ascii_alphanumeric()) {
            return Err(EconError::InvalidInput(format!("invalid ISO2 code: {raw}")));
        }
        Ok(Self([bytes[0], bytes[1]]))
    }

    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.0).unwrap_or("XX")
    }
}

impl fmt::Debug for Iso2 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl Serialize for Iso2 {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for Iso2 {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        Iso2::parse(&s).map_err(serde::de::Error::custom)
    }
}

/// Strongly typed ISO 4217 currency code stored inline without heap allocation.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CurrencyCode(pub [u8; 3]);

impl CurrencyCode {
    pub fn parse(raw: &str) -> Result<Self, EconError> {
        let trimmed = raw.trim().to_ascii_uppercase();
        let bytes = trimmed.as_bytes();
        if bytes.len() != 3 || !bytes.iter().all(|b| b.is_ascii_alphabetic()) {
            return Err(EconError::InvalidInput(format!(
                "invalid ISO 4217 currency code: {raw}"
            )));
        }
        Ok(Self([bytes[0], bytes[1], bytes[2]]))
    }

    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.0).unwrap_or("XXX")
    }
}

impl fmt::Debug for CurrencyCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl Serialize for CurrencyCode {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for CurrencyCode {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        CurrencyCode::parse(&s).map_err(serde::de::Error::custom)
    }
}

/// Exact fixed-point monetary representation (`mantissa * 10^-scale`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DecimalValue {
    pub mantissa: i128,
    pub scale: u8,
}

impl DecimalValue {
    pub fn from_str_exact(raw: &str) -> Result<Self, EconError> {
        let s = raw.trim();
        if s.is_empty() {
            return Err(EconError::ParseError("empty decimal string".into()));
        }
        let (neg, body) = if let Some(rest) = s.strip_prefix('-') {
            (true, rest)
        } else if let Some(rest) = s.strip_prefix('+') {
            (false, rest)
        } else {
            (false, s)
        };
        if let Some((int_part, frac_part)) = body.split_once('.') {
            if frac_part.len() > 28 {
                return Err(EconError::ParseError(format!(
                    "decimal scale overflow for '{raw}'"
                )));
            }
            let combined = format!("{int_part}{frac_part}");
            let mut val: i128 = combined
                .parse()
                .map_err(|e| EconError::ParseError(format!("invalid decimal '{raw}': {e}")))?;
            if neg {
                val = -val;
            }
            Ok(Self {
                mantissa: val,
                scale: frac_part.len() as u8,
            })
        } else {
            let mut val: i128 = body
                .parse()
                .map_err(|e| EconError::ParseError(format!("invalid decimal '{raw}': {e}")))?;
            if neg {
                val = -val;
            }
            Ok(Self {
                mantissa: val,
                scale: 0,
            })
        }
    }

    pub fn to_f64(&self) -> f64 {
        (self.mantissa as f64) / 10_f64.powi(self.scale as i32)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Frequency {
    Daily,
    Weekly,
    Monthly,
    Quarterly,
    #[default]
    Annual,
    Irregular,
}

impl Frequency {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Daily => "daily",
            Self::Weekly => "weekly",
            Self::Monthly => "monthly",
            Self::Quarterly => "quarterly",
            Self::Annual => "annual",
            Self::Irregular => "irregular",
        }
    }

    pub fn parse_str(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "daily" | "d" => Self::Daily,
            "weekly" | "w" => Self::Weekly,
            "monthly" | "m" => Self::Monthly,
            "quarterly" | "q" => Self::Quarterly,
            "annual" | "yearly" | "a" => Self::Annual,
            _ => Self::Irregular,
        }
    }

    pub fn periods_per_year(&self) -> Option<usize> {
        match self {
            Self::Daily => Some(252),
            Self::Weekly => Some(52),
            Self::Monthly => Some(12),
            Self::Quarterly => Some(4),
            Self::Annual => Some(1),
            Self::Irregular => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Unit {
    #[default]
    Usd,
    UsdBillions,
    Percent,
    Index,
    Count,
    BarrelsPerDay,
    ThousandBarrels,
    Mwh,
    MetricTons,
    LocalCurrency,
    RadianceNwCm2Sr,
    Custom(String),
}

impl Unit {
    pub fn as_str(&self) -> &str {
        match self {
            Self::Usd => "USD",
            Self::UsdBillions => "USD bn",
            Self::Percent => "%",
            Self::Index => "index",
            Self::Count => "count",
            Self::BarrelsPerDay => "bbl/d",
            Self::ThousandBarrels => "kbbl",
            Self::Mwh => "MWh",
            Self::MetricTons => "t",
            Self::LocalCurrency => "LCU",
            Self::RadianceNwCm2Sr => "nW/cm2/sr",
            Self::Custom(s) => s.as_str(),
        }
    }

    pub fn from_label(raw: &str) -> Self {
        match raw.trim() {
            "USD" | "usd" => Self::Usd,
            "USD bn" | "usd_billions" => Self::UsdBillions,
            "%" | "percent" => Self::Percent,
            "index" | "Index" => Self::Index,
            "count" | "Count" => Self::Count,
            "bbl/d" | "barrels_per_day" => Self::BarrelsPerDay,
            "kbbl" | "thousand_barrels" => Self::ThousandBarrels,
            "MWh" | "mwh" => Self::Mwh,
            "t" | "metric_tons" => Self::MetricTons,
            "LCU" | "local_currency" => Self::LocalCurrency,
            "nW/cm2/sr" | "radiance_nw_cm2_sr" => Self::RadianceNwCm2Sr,
            other => Self::Custom(other.to_string()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SeasonalAdjustment {
    #[default]
    Unknown,
    NotAdjusted,
    SeasonallyAdjusted,
    SeasonallyAdjustedAnnualRate,
}

impl SeasonalAdjustment {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::NotAdjusted => "not_adjusted",
            Self::SeasonallyAdjusted => "seasonally_adjusted",
            Self::SeasonallyAdjustedAnnualRate => "saar",
        }
    }

    pub fn parse_str(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "not_adjusted" | "nsa" => Self::NotAdjusted,
            "seasonally_adjusted" | "sa" => Self::SeasonallyAdjusted,
            "saar" | "seasonally_adjusted_annual_rate" => Self::SeasonallyAdjustedAnnualRate,
            _ => Self::Unknown,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DataQualityFlag {
    #[default]
    Observed,
    Estimated,
    Provisional,
    Revised,
    Missing,
    Proxy,
    Simulated,
}

impl DataQualityFlag {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Observed => "observed",
            Self::Estimated => "estimated",
            Self::Provisional => "provisional",
            Self::Revised => "revised",
            Self::Missing => "missing",
            Self::Proxy => "proxy",
            Self::Simulated => "simulated",
        }
    }

    pub fn parse_str(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "observed" => Self::Observed,
            "estimated" => Self::Estimated,
            "provisional" => Self::Provisional,
            "revised" => Self::Revised,
            "missing" => Self::Missing,
            "proxy" => Self::Proxy,
            "simulated" => Self::Simulated,
            _ => Self::Observed,
        }
    }
}

/// Computes a deterministic stable observation ID across re-ingestion and revision checks.
pub fn stable_obs_id(
    dataset_id: &str,
    country_iso3: &str,
    region_code: Option<&str>,
    indicator_code: &str,
    observation_date: NaiveDate,
    frequency: Frequency,
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(dataset_id.trim().as_bytes());
    hasher.update(b"|");
    hasher.update(country_iso3.trim().to_ascii_uppercase().as_bytes());
    hasher.update(b"|");
    hasher.update(region_code.unwrap_or("").trim().as_bytes());
    hasher.update(b"|");
    hasher.update(indicator_code.trim().as_bytes());
    hasher.update(b"|");
    hasher.update(observation_date.format("%Y-%m-%d").to_string().as_bytes());
    hasher.update(b"|");
    hasher.update(frequency.as_str().as_bytes());
    let digest = hasher.finalize();
    hex::encode(&digest[..12])
}

/// Computes a deterministic SHA-256 content checksum for a sorted slice of observations.
pub fn observations_checksum(obs: &[Observation]) -> String {
    let mut items: Vec<&Observation> = obs.iter().collect();
    items.sort_by(|a, b| a.obs_id.cmp(&b.obs_id));
    let mut hasher = Sha256::new();
    for o in items {
        hasher.update(o.obs_id.as_bytes());
        hasher.update(b":");
        match o.value {
            Some(v) if v.is_finite() => hasher.update(v.to_bits().to_le_bytes()),
            _ => hasher.update(b"NULL"),
        }
        hasher.update(b":");
        hasher.update(o.quality.as_str().as_bytes());
        hasher.update(b";");
    }
    hex::encode(hasher.finalize())
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Observation {
    pub obs_id: String,
    pub dataset_id: String,
    pub country_iso3: String,
    pub region_code: Option<String>,
    pub indicator_code: String,
    pub observation_date: NaiveDate,
    pub publication_date: Option<NaiveDate>,
    pub revision_date: Option<DateTime<Utc>>,
    /// Missing observations are strictly represented as `None`, never converted to `0.0`.
    pub value: Option<f64>,
    pub exact_value: Option<DecimalValue>,
    pub currency: Option<String>,
    pub unit: Unit,
    pub frequency: Frequency,
    pub seasonal_adjustment: SeasonalAdjustment,
    pub quality: DataQualityFlag,
    pub confidence_low: Option<f64>,
    pub confidence_high: Option<f64>,
    pub source_attribution: String,
    pub dataset_version: u64,
}

impl Observation {
    pub fn sanitize_value(raw: Option<f64>) -> Option<f64> {
        raw.filter(|v| v.is_finite())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DataRevision {
    pub obs_id: String,
    pub dataset_id: String,
    pub previous_value: Option<f64>,
    pub new_value: Option<f64>,
    pub revised_at: DateTime<Utc>,
    pub previous_version: u64,
    pub new_version: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CountryMeta {
    pub iso3: String,
    pub iso2: Option<String>,
    pub name: String,
    pub region: Option<String>,
    pub currency: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IndicatorMeta {
    pub code: String,
    pub name: String,
    pub provider_id: String,
    pub dataset_id: String,
    pub category: String,
    pub unit: Unit,
    pub frequency: Frequency,
    pub seasonal_adjustment: SeasonalAdjustment,
    pub description: String,
    pub is_proxy: bool,
    pub source_attribution: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DatasetMetadata {
    pub dataset_id: String,
    pub provider_id: String,
    pub title: String,
    pub description: String,
    pub schema_version: u32,
    pub dataset_version: u64,
    pub latest_seq: u64,
    pub observation_count: u64,
    pub checksum_sha256: String,
    pub frequency: Frequency,
    pub license_name: String,
    pub attribution_text: String,
    pub redistribution_allowed: bool,
    pub delay_disclosure: String,
    pub last_modified_at: Option<DateTime<Utc>>,
    pub last_synced_at: Option<DateTime<Utc>>,
    pub etag: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DatasetVersionInfo {
    pub dataset_id: String,
    pub schema_version: u32,
    pub dataset_version: u64,
    pub latest_seq: u64,
    pub modified_at: Option<DateTime<Utc>>,
    pub observation_count: u64,
    pub checksum_sha256: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeOp {
    Insert,
    Update,
    Delete,
}

impl ChangeOp {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Insert => "insert",
            Self::Update => "update",
            Self::Delete => "delete",
        }
    }

    pub fn parse_str(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "insert" => Self::Insert,
            "update" => Self::Update,
            "delete" => Self::Delete,
            _ => Self::Update,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DatasetChange {
    pub seq: u64,
    pub op: ChangeOp,
    pub obs_id: String,
    pub observation: Option<Observation>,
    pub changed_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DatasetDelta {
    pub dataset_id: String,
    pub from_seq: u64,
    pub to_seq: u64,
    pub dataset_version: u64,
    pub changes: Vec<DatasetChange>,
    pub checksum_sha256: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderStatusInfo {
    pub provider_id: String,
    pub name: String,
    pub enabled: bool,
    pub configured: bool,
    pub available: bool,
    pub license_name: String,
    pub attribution_text: String,
    pub redistribution_status: String,
    pub allow_raw_storage: bool,
    pub update_cadence: String,
    pub delay_disclosure: String,
    pub official_url: String,
    pub terms_url: String,
    pub last_success_at: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
    pub total_bytes_downloaded: u64,
    pub total_observations: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SyncState {
    pub dataset_id: String,
    pub local_version: u64,
    pub local_seq: u64,
    pub last_synced_at: Option<DateTime<Utc>>,
    pub pinned: bool,
    pub offline: bool,
    pub checksum_sha256: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GeoCoord {
    pub lat: f64,
    pub lon: f64,
}

impl GeoCoord {
    pub fn is_valid(&self) -> bool {
        self.lat.is_finite()
            && self.lon.is_finite()
            && (-90.0..=90.0).contains(&self.lat)
            && (-180.0..=180.0).contains(&self.lon)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BoundingBox {
    pub min_lat: f64,
    pub min_lon: f64,
    pub max_lat: f64,
    pub max_lon: f64,
}

impl BoundingBox {
    pub fn contains(&self, coord: GeoCoord) -> bool {
        coord.lat >= self.min_lat
            && coord.lat <= self.max_lat
            && coord.lon >= self.min_lon
            && coord.lon <= self.max_lon
    }

    pub fn is_valid(&self) -> bool {
        self.min_lat.is_finite()
            && self.max_lat.is_finite()
            && self.min_lon.is_finite()
            && self.max_lon.is_finite()
            && self.min_lat <= self.max_lat
            && self.min_lon <= self.max_lon
            && (-90.0..=90.0).contains(&self.min_lat)
            && (-90.0..=90.0).contains(&self.max_lat)
            && (-180.0..=180.0).contains(&self.min_lon)
            && (-180.0..=180.0).contains(&self.max_lon)
    }

    pub fn world() -> Self {
        Self {
            min_lat: -90.0,
            min_lon: -180.0,
            max_lat: 90.0,
            max_lon: 180.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SourceSpatialPrecision {
    #[default]
    Country,
    Admin1,
    Admin2,
    MarketPoint,
    GridCell,
}

impl SourceSpatialPrecision {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Country => "Country-level aggregate",
            Self::Admin1 => "Admin-1 (province/state)",
            Self::Admin2 => "Admin-2 (district)",
            Self::MarketPoint => "Market coordinate",
            Self::GridCell => "Aggregated grid cell",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EnergyRecord {
    pub record_id: String,
    pub series_id: String,
    pub category: String,
    pub region: String,
    pub observation_date: NaiveDate,
    pub value: Option<f64>,
    pub unit: String,
    pub frequency: Frequency,
    pub source_attribution: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CommodityRecord {
    pub record_id: String,
    pub commodity: String,
    pub country_iso3: String,
    pub year: i32,
    pub production: Option<f64>,
    pub reserves: Option<f64>,
    pub unit: String,
    pub world_share_pct: Option<f64>,
    pub source_attribution: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CorporateEntity {
    pub lei: String,
    pub legal_name: String,
    pub country_iso2: Option<String>,
    pub city: Option<String>,
    pub registration_status: String,
    pub category: Option<String>,
    pub last_updated: Option<DateTime<Utc>>,
    pub source_attribution: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CorporateRelationship {
    pub child_lei: String,
    pub parent_lei: String,
    pub relationship_type: String,
    /// Explicitly notes GLEIF accounting consolidation scope is not complete beneficial ownership.
    pub relationship_scope: String,
    pub status: String,
    pub source_attribution: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FoodPriceRecord {
    pub record_id: String,
    pub country_iso3: String,
    pub admin1: String,
    pub market_name: String,
    pub commodity: String,
    pub observation_date: NaiveDate,
    pub price: Option<f64>,
    pub currency: String,
    pub unit: String,
    pub quality: DataQualityFlag,
    pub coord: Option<GeoCoord>,
    pub source_attribution: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InfrastructureProjectRecord {
    pub project_id: String,
    pub country_iso3: String,
    pub sector: String,
    pub subsector: String,
    pub project_name: String,
    pub financial_closure_year: Option<i32>,
    pub investment_usd_millions: Option<f64>,
    pub private_share_pct: Option<f64>,
    pub sponsors: String,
    pub source_attribution: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NightlightCell {
    pub cell_id: String,
    pub h3_index: String,
    pub country_iso3: String,
    pub region_name: String,
    pub observation_date: NaiveDate,
    pub mean_radiance: Option<f64>,
    pub yoy_change_pct: Option<f64>,
    pub coord: GeoCoord,
    pub precision: SourceSpatialPrecision,
    pub quality: DataQualityFlag,
    pub is_activity_proxy: bool,
    pub source_attribution: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnomalySeverity {
    Low,
    Moderate,
    High,
    Extreme,
}

impl AnomalySeverity {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Moderate => "moderate",
            Self::High => "high",
            Self::Extreme => "extreme",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EconomicAnomaly {
    pub id: String,
    pub dataset_id: String,
    pub country_iso3: String,
    pub indicator_code: String,
    pub source: String,
    pub observation_date: NaiveDate,
    pub publication_date: Option<NaiveDate>,
    pub current_value: f64,
    pub baseline_value: f64,
    pub deviation: f64,
    pub method: String,
    pub sample_size: usize,
    pub severity: AnomalySeverity,
    pub quality_status: DataQualityFlag,
    /// Always true for statistical anomaly detectors so UI never labels them confirmed events.
    pub is_statistical_signal_only: bool,
}

/// Dictionary-encoded series representation minimizing repeated strings over Postcard.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct StringDictionary {
    pub entries: Vec<String>,
    #[serde(skip)]
    lookup: HashMap<String, u16>,
}

impl StringDictionary {
    pub fn from_entries(entries: Vec<String>) -> Self {
        Self {
            entries,
            lookup: HashMap::new(),
        }
    }

    pub fn intern(&mut self, value: &str) -> u16 {
        if self.lookup.is_empty() && !self.entries.is_empty() {
            for (idx, s) in self.entries.iter().enumerate() {
                self.lookup.insert(s.clone(), idx as u16);
            }
        }
        if let Some(&id) = self.lookup.get(value) {
            return id;
        }
        let id = self.entries.len().min(u16::MAX as usize) as u16;
        if (id as usize) == self.entries.len() {
            self.entries.push(value.to_string());
            self.lookup.insert(value.to_string(), id);
        }
        id
    }

    pub fn resolve(&self, id: u16) -> &str {
        self.entries
            .get(id as usize)
            .map(String::as_str)
            .unwrap_or("")
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompactObservation {
    pub dataset_idx: u16,
    pub country_idx: u16,
    pub indicator_idx: u16,
    pub unit_idx: u16,
    pub source_idx: u16,
    pub obs_epoch_days: i32,
    pub pub_epoch_days: Option<i32>,
    pub value: Option<f64>,
    pub frequency: u8,
    pub quality: u8,
    pub dataset_version: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CompactSeriesBatch {
    pub datasets: StringDictionary,
    pub countries: StringDictionary,
    pub indicators: StringDictionary,
    pub units: StringDictionary,
    pub sources: StringDictionary,
    pub rows: Vec<CompactObservation>,
}

fn freq_to_u8(f: Frequency) -> u8 {
    match f {
        Frequency::Daily => 0,
        Frequency::Weekly => 1,
        Frequency::Monthly => 2,
        Frequency::Quarterly => 3,
        Frequency::Annual => 4,
        Frequency::Irregular => 5,
    }
}

fn u8_to_freq(v: u8) -> Frequency {
    match v {
        0 => Frequency::Daily,
        1 => Frequency::Weekly,
        2 => Frequency::Monthly,
        3 => Frequency::Quarterly,
        4 => Frequency::Annual,
        _ => Frequency::Irregular,
    }
}

fn quality_to_u8(q: DataQualityFlag) -> u8 {
    match q {
        DataQualityFlag::Observed => 0,
        DataQualityFlag::Estimated => 1,
        DataQualityFlag::Provisional => 2,
        DataQualityFlag::Revised => 3,
        DataQualityFlag::Missing => 4,
        DataQualityFlag::Proxy => 5,
        DataQualityFlag::Simulated => 6,
    }
}

fn u8_to_quality(v: u8) -> DataQualityFlag {
    match v {
        0 => DataQualityFlag::Observed,
        1 => DataQualityFlag::Estimated,
        2 => DataQualityFlag::Provisional,
        3 => DataQualityFlag::Revised,
        4 => DataQualityFlag::Missing,
        5 => DataQualityFlag::Proxy,
        6 => DataQualityFlag::Simulated,
        _ => DataQualityFlag::Observed,
    }
}

impl CompactSeriesBatch {
    pub fn from_observations(obs: &[Observation]) -> Self {
        let mut batch = Self::default();
        batch.rows.reserve(obs.len());
        let epoch = NaiveDate::from_ymd_opt(1970, 1, 1).unwrap();
        for o in obs {
            batch.rows.push(CompactObservation {
                dataset_idx: batch.datasets.intern(&o.dataset_id),
                country_idx: batch.countries.intern(&o.country_iso3),
                indicator_idx: batch.indicators.intern(&o.indicator_code),
                unit_idx: batch.units.intern(o.unit.as_str()),
                source_idx: batch.sources.intern(&o.source_attribution),
                obs_epoch_days: o.observation_date.signed_duration_since(epoch).num_days() as i32,
                pub_epoch_days: o
                    .publication_date
                    .map(|d| d.signed_duration_since(epoch).num_days() as i32),
                value: o.value,
                frequency: freq_to_u8(o.frequency),
                quality: quality_to_u8(o.quality),
                dataset_version: o.dataset_version,
            });
        }
        batch
    }

    pub fn into_observations(&self) -> Vec<Observation> {
        let epoch = NaiveDate::from_ymd_opt(1970, 1, 1).unwrap();
        self.rows
            .iter()
            .map(|r| {
                let dataset_id = self.datasets.resolve(r.dataset_idx).to_string();
                let country_iso3 = self.countries.resolve(r.country_idx).to_string();
                let indicator_code = self.indicators.resolve(r.indicator_idx).to_string();
                let observation_date = epoch + chrono::Duration::days(r.obs_epoch_days as i64);
                let frequency = u8_to_freq(r.frequency);
                Observation {
                    obs_id: stable_obs_id(
                        &dataset_id,
                        &country_iso3,
                        None,
                        &indicator_code,
                        observation_date,
                        frequency,
                    ),
                    dataset_id,
                    country_iso3,
                    region_code: None,
                    indicator_code,
                    observation_date,
                    publication_date: r
                        .pub_epoch_days
                        .map(|d| epoch + chrono::Duration::days(d as i64)),
                    revision_date: None,
                    value: Observation::sanitize_value(r.value),
                    exact_value: None,
                    currency: None,
                    unit: Unit::from_label(self.units.resolve(r.unit_idx)),
                    frequency,
                    seasonal_adjustment: SeasonalAdjustment::Unknown,
                    quality: u8_to_quality(r.quality),
                    confidence_low: None,
                    confidence_high: None,
                    source_attribution: self.sources.resolve(r.source_idx).to_string(),
                    dataset_version: r.dataset_version,
                }
            })
            .collect()
    }
}
