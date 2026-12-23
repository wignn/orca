use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::EconError;
use crate::geospatial::geo_cell_for_coord;
use crate::models::{
    stable_obs_id, CommodityRecord, CorporateEntity, CorporateRelationship, DataQualityFlag,
    EnergyRecord, FoodPriceRecord, Frequency, GeoCoord, IndicatorMeta, InfrastructureProjectRecord,
    NightlightCell, Observation, SeasonalAdjustment, SourceSpatialPrecision, Unit,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderId {
    WorldBank,
    NasaBlackMarble,
    Eia,
    UsgsMinerals,
    IndonesiaFoodPrices,
    GlobalInfrastructure,
    Gleif,
    SecEdgar,
}

impl ProviderId {
    pub const ALL: [Self; 8] = [
        Self::WorldBank,
        Self::NasaBlackMarble,
        Self::Eia,
        Self::UsgsMinerals,
        Self::IndonesiaFoodPrices,
        Self::GlobalInfrastructure,
        Self::Gleif,
        Self::SecEdgar,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::WorldBank => "world_bank",
            Self::NasaBlackMarble => "nasa_black_marble",
            Self::Eia => "eia",
            Self::UsgsMinerals => "usgs_minerals",
            Self::IndonesiaFoodPrices => "indonesia_food_prices",
            Self::GlobalInfrastructure => "global_infrastructure",
            Self::Gleif => "gleif",
            Self::SecEdgar => "sec_edgar",
        }
    }

    pub fn parse_str(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "world_bank" | "wb" => Some(Self::WorldBank),
            "nasa_black_marble" | "black_marble" => Some(Self::NasaBlackMarble),
            "eia" => Some(Self::Eia),
            "usgs_minerals" | "usgs" => Some(Self::UsgsMinerals),
            "indonesia_food_prices" | "idn_food" => Some(Self::IndonesiaFoodPrices),
            "global_infrastructure" | "ppi" => Some(Self::GlobalInfrastructure),
            "gleif" => Some(Self::Gleif),
            "sec_edgar" | "sec" => Some(Self::SecEdgar),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RedistributionStatus {
    AllowedWithAttribution,
    PublicDomain,
    RestrictedCheckTerms,
}

impl RedistributionStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::AllowedWithAttribution => "allowed_with_attribution",
            Self::PublicDomain => "public_domain",
            Self::RestrictedCheckTerms => "restricted_check_terms",
        }
    }

    pub fn is_allowed(&self) -> bool {
        !matches!(self, Self::RestrictedCheckTerms)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LicensePolicy {
    pub license_name: String,
    pub attribution_required: bool,
    pub attribution_text: String,
    pub redistribution: RedistributionStatus,
    pub allow_raw_storage: bool,
    pub terms_url: String,
    pub update_cadence: String,
    pub delay_disclosure: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderDefinition {
    pub id: ProviderId,
    pub name: String,
    pub official_url: String,
    pub requires_api_key: bool,
    pub rate_limit_per_sec: u32,
    pub license: LicensePolicy,
}

pub fn provider_definitions() -> Vec<ProviderDefinition> {
    vec![
        ProviderDefinition {
            id: ProviderId::WorldBank,
            name: "World Bank Open Data API v2".to_string(),
            official_url: "https://api.worldbank.org/v2/".to_string(),
            requires_api_key: false,
            rate_limit_per_sec: 4,
            license: LicensePolicy {
                license_name: "CC BY 4.0".to_string(),
                attribution_required: true,
                attribution_text: "Source: World Bank Open Data (api.worldbank.org), CC BY 4.0".to_string(),
                redistribution: RedistributionStatus::AllowedWithAttribution,
                allow_raw_storage: true,
                terms_url: "https://www.worldbank.org/en/about/legal/terms-of-use-for-datasets".to_string(),
                update_cadence: "Annual / Quarterly (series dependent)".to_string(),
                delay_disclosure: "Delayed official macro statistics, not real-time.".to_string(),
            },
        },
        ProviderDefinition {
            id: ProviderId::NasaBlackMarble,
            name: "NASA Black Marble via World Bank Data Catalog".to_string(),
            official_url: "https://datacatalog.worldbank.org/search/dataset/0066940/".to_string(),
            requires_api_key: false,
            rate_limit_per_sec: 2,
            license: LicensePolicy {
                license_name: "CC BY 4.0 (verify per-resource notice)".to_string(),
                attribution_required: true,
                attribution_text: "Source: NASA Black Marble aggregated via World Bank Data Catalog (0066940). Nighttime lights are an economic activity proxy.".to_string(),
                redistribution: RedistributionStatus::AllowedWithAttribution,
                allow_raw_storage: true,
                terms_url: "https://datacatalog.worldbank.org/search/dataset/0066940/".to_string(),
                update_cadence: "Monthly / Annual".to_string(),
                delay_disclosure: "Satellite radiance proxy, delayed publication, not direct GDP measurement.".to_string(),
            },
        },
        ProviderDefinition {
            id: ProviderId::Eia,
            name: "U.S. Energy Information Administration (EIA) Open Data v2".to_string(),
            official_url: "https://api.eia.gov/v2/".to_string(),
            requires_api_key: true,
            rate_limit_per_sec: 3,
            license: LicensePolicy {
                license_name: "U.S. Public Domain".to_string(),
                attribution_required: true,
                attribution_text: "Source: U.S. Energy Information Administration (eia.gov)".to_string(),
                redistribution: RedistributionStatus::PublicDomain,
                allow_raw_storage: true,
                terms_url: "https://www.eia.gov/about/copyrights_reuse.php".to_string(),
                update_cadence: "Daily / Weekly / Monthly".to_string(),
                delay_disclosure: "Delayed government energy reporting, requires free backend EIA_API_KEY.".to_string(),
            },
        },
        ProviderDefinition {
            id: ProviderId::UsgsMinerals,
            name: "USGS Mineral Commodity Summaries".to_string(),
            official_url: "https://www.usgs.gov/centers/national-minerals-information-center/mineral-commodity-summaries".to_string(),
            requires_api_key: false,
            rate_limit_per_sec: 2,
            license: LicensePolicy {
                license_name: "U.S. Public Domain".to_string(),
                attribution_required: true,
                attribution_text: "Source: U.S. Geological Survey, Mineral Commodity Summaries".to_string(),
                redistribution: RedistributionStatus::PublicDomain,
                allow_raw_storage: true,
                terms_url: "https://www.usgs.gov/information-policies-and-instructions/copyrights-and-credits".to_string(),
                update_cadence: "Annual".to_string(),
                delay_disclosure: "Annual estimates and reserves, delayed reporting.".to_string(),
            },
        },
        ProviderDefinition {
            id: ProviderId::IndonesiaFoodPrices,
            name: "Indonesia Food Price Data (World Bank Catalog 0065637)".to_string(),
            official_url: "https://datacatalog.worldbank.org/search/dataset/0065637/".to_string(),
            requires_api_key: false,
            rate_limit_per_sec: 2,
            license: LicensePolicy {
                license_name: "CC BY 4.0 (verify per-resource notice)".to_string(),
                attribution_required: true,
                attribution_text: "Source: World Bank Data Catalog 0065637 (Indonesia Food Price Estimates)".to_string(),
                redistribution: RedistributionStatus::AllowedWithAttribution,
                allow_raw_storage: true,
                terms_url: "https://datacatalog.worldbank.org/search/dataset/0065637/".to_string(),
                update_cadence: "Monthly".to_string(),
                delay_disclosure: "Delayed market-level price estimates, not live retail ticks.".to_string(),
            },
        },
        ProviderDefinition {
            id: ProviderId::GlobalInfrastructure,
            name: "Global Infrastructure Investment (World Bank Catalog 0041165)".to_string(),
            official_url: "https://datacatalog.worldbank.org/search/dataset/0041165/".to_string(),
            requires_api_key: false,
            rate_limit_per_sec: 2,
            license: LicensePolicy {
                license_name: "CC BY 4.0 (verify per-resource notice)".to_string(),
                attribution_required: true,
                attribution_text: "Source: World Bank Private Participation in Infrastructure / Catalog 0041165".to_string(),
                redistribution: RedistributionStatus::AllowedWithAttribution,
                allow_raw_storage: true,
                terms_url: "https://datacatalog.worldbank.org/search/dataset/0041165/".to_string(),
                update_cadence: "Semi-Annual / Annual".to_string(),
                delay_disclosure: "Historical project commitment records, not real-time flows.".to_string(),
            },
        },
        ProviderDefinition {
            id: ProviderId::Gleif,
            name: "GLEIF Global LEI System API".to_string(),
            official_url: "https://api.gleif.org/api/v1/lei-records".to_string(),
            requires_api_key: false,
            rate_limit_per_sec: 3,
            license: LicensePolicy {
                license_name: "CC0 1.0".to_string(),
                attribution_required: false,
                attribution_text: "Source: Global Legal Entity Identifier Foundation (GLEIF). Accounting consolidation parents do not represent full beneficial ownership.".to_string(),
                redistribution: RedistributionStatus::PublicDomain,
                allow_raw_storage: true,
                terms_url: "https://www.gleif.org/en/meta/lei-data-terms-of-use".to_string(),
                update_cadence: "Daily".to_string(),
                delay_disclosure: "Reference entity & accounting parent records; NOT complete beneficial ownership.".to_string(),
            },
        },
        ProviderDefinition {
            id: ProviderId::SecEdgar,
            name: "SEC EDGAR Public Filings & CompanyFacts API".to_string(),
            official_url: "https://data.sec.gov/api/xbrl/companyfacts/".to_string(),
            requires_api_key: false,
            rate_limit_per_sec: 5,
            license: LicensePolicy {
                license_name: "U.S. Public Domain (SEC Fair Access)".to_string(),
                attribution_required: true,
                attribution_text: "Source: U.S. Securities and Exchange Commission EDGAR (data.sec.gov)".to_string(),
                redistribution: RedistributionStatus::PublicDomain,
                allow_raw_storage: true,
                terms_url: "https://www.sec.gov/os/accessing-edgar-data".to_string(),
                update_cadence: "Quarterly / Annual / Filing-driven".to_string(),
                delay_disclosure: "Statutory filing schedule; Fair Access User-Agent required (<= 5 req/s).".to_string(),
            },
        },
    ]
}

/// Canonical World Bank v2 indicator catalog supported in Phase 1.
pub fn world_bank_default_indicators() -> Vec<IndicatorMeta> {
    let entries = [
        ("NY.GDP.MKTP.CD", "GDP (current US$)", "growth", Unit::Usd),
        (
            "NY.GDP.MKTP.KD.ZG",
            "GDP growth (annual %)",
            "growth",
            Unit::Percent,
        ),
        (
            "NY.GDP.PCAP.CD",
            "GDP per capita (current US$)",
            "growth",
            Unit::Usd,
        ),
        (
            "FP.CPI.TOTL.ZG",
            "Inflation, consumer prices (annual %)",
            "prices",
            Unit::Percent,
        ),
        (
            "SL.UEM.TOTL.ZS",
            "Unemployment, total (% labor force)",
            "labor",
            Unit::Percent,
        ),
        (
            "GC.DOD.TOTL.GD.ZS",
            "Central government debt (% of GDP)",
            "fiscal",
            Unit::Percent,
        ),
        (
            "SP.POP.TOTL",
            "Population, total",
            "demographics",
            Unit::Count,
        ),
        (
            "BX.KLT.DINV.CD.WD",
            "Foreign direct investment, net inflows (US$)",
            "trade",
            Unit::Usd,
        ),
        (
            "NE.IMP.GNFS.CD",
            "Imports of goods and services (US$)",
            "trade",
            Unit::Usd,
        ),
        (
            "NE.EXP.GNFS.CD",
            "Exports of goods and services (US$)",
            "trade",
            Unit::Usd,
        ),
        (
            "NE.RSB.GNFS.CD",
            "External balance on goods and services (US$)",
            "trade",
            Unit::Usd,
        ),
        (
            "NV.IND.MANF.ZS",
            "Manufacturing, value added (% of GDP)",
            "industry",
            Unit::Percent,
        ),
        (
            "EG.USE.ELEC.KH.PC",
            "Electric power consumption (kWh per capita)",
            "energy",
            Unit::Mwh,
        ),
        (
            "SP.URB.TOTL.IN.ZS",
            "Urban population (% of total)",
            "demographics",
            Unit::Percent,
        ),
        (
            "SI.POV.DDAY",
            "Poverty headcount ratio at $2.15/day (%)",
            "social",
            Unit::Percent,
        ),
    ];

    entries
        .into_iter()
        .map(|(code, name, category, unit)| IndicatorMeta {
            code: code.to_string(),
            name: name.to_string(),
            provider_id: ProviderId::WorldBank.as_str().to_string(),
            dataset_id: "wb_macro_core".to_string(),
            category: category.to_string(),
            unit,
            frequency: Frequency::Annual,
            seasonal_adjustment: SeasonalAdjustment::NotAdjusted,
            description: format!("World Bank Development Indicator {code}: {name}"),
            is_proxy: false,
            source_attribution: "World Bank Open Data (CC BY 4.0)".to_string(),
        })
        .collect()
}

/// Parses a World Bank v2 JSON response `[metadata, [rows...]]`.
/// Missing/null numeric values are preserved strictly as `value: None` with `DataQualityFlag::Missing`.
pub fn parse_world_bank_v2_json(
    bytes: &[u8],
    dataset_id: &str,
    indicator_meta: &IndicatorMeta,
    dataset_version: u64,
) -> Result<Vec<Observation>, EconError> {
    let val: Value = serde_json::from_slice(bytes)
        .map_err(|e| EconError::ParseError(format!("invalid World Bank JSON: {e}")))?;

    let arr = val
        .as_array()
        .ok_or_else(|| EconError::ParseError("World Bank response must be a JSON array".into()))?;

    if arr.len() < 2 {
        return Err(EconError::ParseError(
            "World Bank response missing data array element".into(),
        ));
    }

    let Some(rows) = arr[1].as_array() else {
        // World Bank returns [{"message": [...]}] when invalid indicator/country.
        if arr[0].get("message").is_some() {
            return Err(EconError::ParseError(format!(
                "World Bank API returned error payload: {}",
                arr[0]
            )));
        }
        return Ok(Vec::new());
    };

    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let country_iso3 = row
            .get("countryiso3code")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                row.get("country")
                    .and_then(|c| c.get("id"))
                    .and_then(Value::as_str)
            })
            .map(|s| s.trim().to_ascii_uppercase())
            .unwrap_or_default();
        if country_iso3.is_empty() {
            continue;
        }

        let indicator_code = row
            .get("indicator")
            .and_then(|i| i.get("id"))
            .and_then(Value::as_str)
            .unwrap_or(&indicator_meta.code)
            .trim()
            .to_string();

        let date_str = match row.get("date").and_then(Value::as_str) {
            Some(s) => s.trim(),
            None => continue,
        };
        let Some((obs_date, freq)) = parse_wb_period_date(date_str) else {
            continue;
        };

        let value = match row.get("value") {
            Some(Value::Number(n)) => Observation::sanitize_value(n.as_f64()),
            Some(Value::Null) | None => None,
            Some(Value::String(s)) => Observation::sanitize_value(s.trim().parse::<f64>().ok()),
            _ => None,
        };

        let quality = if value.is_some() {
            DataQualityFlag::Observed
        } else {
            DataQualityFlag::Missing
        };

        let obs_id = stable_obs_id(
            dataset_id,
            &country_iso3,
            None,
            &indicator_code,
            obs_date,
            freq,
        );

        out.push(Observation {
            obs_id,
            dataset_id: dataset_id.to_string(),
            country_iso3,
            region_code: None,
            indicator_code,
            observation_date: obs_date,
            publication_date: None, // WB v2 standard endpoint omits vintage pub date
            revision_date: None,
            value,
            exact_value: None,
            currency: matches!(indicator_meta.unit, Unit::Usd | Unit::UsdBillions)
                .then(|| "USD".to_string()),
            unit: indicator_meta.unit.clone(),
            frequency: freq,
            seasonal_adjustment: indicator_meta.seasonal_adjustment,
            quality,
            confidence_low: None,
            confidence_high: None,
            source_attribution: indicator_meta.source_attribution.clone(),
            dataset_version,
        });
    }

    Ok(out)
}

fn parse_wb_period_date(raw: &str) -> Option<(NaiveDate, Frequency)> {
    if raw.len() == 4 && raw.bytes().all(|b| b.is_ascii_digit()) {
        let year: i32 = raw.parse().ok()?;
        return NaiveDate::from_ymd_opt(year, 12, 31).map(|d| (d, Frequency::Annual));
    }
    if let Some((y, q)) = raw.split_once('Q') {
        let year: i32 = y.parse().ok()?;
        let month = match q {
            "1" => 3,
            "2" => 6,
            "3" => 9,
            "4" => 12,
            _ => return None,
        };
        let day = if month == 3 || month == 12 { 31 } else { 30 };
        return NaiveDate::from_ymd_opt(year, month, day).map(|d| (d, Frequency::Quarterly));
    }
    if let Some((y, m)) = raw.split_once('M') {
        let year: i32 = y.parse().ok()?;
        let month: u32 = m.parse().ok()?;
        return NaiveDate::from_ymd_opt(year, month, 1).map(|d| (d, Frequency::Monthly));
    }
    if let Ok(d) = NaiveDate::parse_from_str(raw, "%Y-%m-%d") {
        return Some((d, Frequency::Daily));
    }
    None
}

/// Parses an EIA Open Data v2 JSON payload (`response.data`).
pub fn parse_eia_v2_json(
    bytes: &[u8],
    dataset_id: &str,
    series_kind: &str,
    dataset_version: u64,
) -> Result<(Vec<Observation>, Vec<EnergyRecord>), EconError> {
    let val: Value = serde_json::from_slice(bytes)
        .map_err(|e| EconError::ParseError(format!("invalid EIA JSON: {e}")))?;

    let rows = val
        .get("response")
        .and_then(|r| r.get("data"))
        .and_then(Value::as_array)
        .ok_or_else(|| EconError::ParseError("EIA JSON missing response.data array".into()))?;

    let mut obs_out = Vec::new();
    let mut energy_out = Vec::new();
    let attribution = "U.S. Energy Information Administration (eia.gov)".to_string();

    for row in rows {
        let period = match row.get("period").and_then(Value::as_str) {
            Some(s) => s.trim(),
            None => continue,
        };
        let (obs_date, freq) = match parse_flexible_date(period) {
            Some(v) => v,
            None => continue,
        };
        let series_id = row
            .get("series")
            .or_else(|| row.get("product"))
            .and_then(Value::as_str)
            .unwrap_or(series_kind)
            .trim()
            .to_string();
        let region = row
            .get("duoarea")
            .or_else(|| row.get("area-name"))
            .and_then(Value::as_str)
            .unwrap_or("USA")
            .trim()
            .to_ascii_uppercase();
        let unit_str = row
            .get("units")
            .or_else(|| row.get("unit"))
            .and_then(Value::as_str)
            .unwrap_or("units")
            .trim()
            .to_string();
        let value = match row.get("value") {
            Some(Value::Number(n)) => Observation::sanitize_value(n.as_f64()),
            Some(Value::String(s)) => Observation::sanitize_value(s.trim().parse::<f64>().ok()),
            _ => None,
        };

        let obs_id = stable_obs_id(dataset_id, &region, None, &series_id, obs_date, freq);
        obs_out.push(Observation {
            obs_id: obs_id.clone(),
            dataset_id: dataset_id.to_string(),
            country_iso3: if region.len() == 3 {
                region.clone()
            } else {
                "USA".to_string()
            },
            region_code: Some(region.clone()),
            indicator_code: series_id.clone(),
            observation_date: obs_date,
            publication_date: None,
            revision_date: None,
            value,
            exact_value: None,
            currency: None,
            unit: Unit::from_label(&unit_str),
            frequency: freq,
            seasonal_adjustment: SeasonalAdjustment::Unknown,
            quality: if value.is_some() {
                DataQualityFlag::Observed
            } else {
                DataQualityFlag::Missing
            },
            confidence_low: None,
            confidence_high: None,
            source_attribution: attribution.clone(),
            dataset_version,
        });

        energy_out.push(EnergyRecord {
            record_id: obs_id,
            series_id,
            category: series_kind.to_string(),
            region,
            observation_date: obs_date,
            value,
            unit: unit_str,
            frequency: freq,
            source_attribution: attribution.clone(),
        });
    }

    Ok((obs_out, energy_out))
}

/// Parses a minimal CSV table into headers + rows supporting quoted commas.
pub fn parse_csv_rows(bytes: &[u8]) -> Result<(Vec<String>, Vec<Vec<String>>), EconError> {
    let text = std::str::from_utf8(bytes)
        .map_err(|e| EconError::ParseError(format!("CSV is not valid UTF-8: {e}")))?;
    let mut lines = text
        .lines()
        .map(str::trim_end)
        .filter(|l| !l.trim().is_empty());
    let header_line = lines
        .next()
        .ok_or_else(|| EconError::ParseError("CSV input is empty".into()))?;
    let headers = split_csv_line(header_line)
        .into_iter()
        .map(|h| h.trim().to_ascii_lowercase())
        .collect();
    let rows = lines.map(split_csv_line).collect();
    Ok((headers, rows))
}

fn split_csv_line(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                if in_quotes && chars.peek() == Some(&'"') {
                    chars.next();
                    cur.push('"');
                } else {
                    in_quotes = !in_quotes;
                }
            }
            ',' if !in_quotes => {
                out.push(cur.trim().to_string());
                cur.clear();
            }
            _ => cur.push(c),
        }
    }
    out.push(cur.trim().to_string());
    out
}

fn find_col(headers: &[String], candidates: &[&str]) -> Option<usize> {
    candidates
        .iter()
        .find_map(|c| headers.iter().position(|h| h == c))
}

fn parse_opt_f64(raw: Option<&str>) -> Option<f64> {
    let s = raw?.trim().replace(',', "");
    if s.is_empty() || s.eq_ignore_ascii_case("na") || s.eq_ignore_ascii_case("w") || s == "-" {
        return None;
    }
    Observation::sanitize_value(s.parse::<f64>().ok())
}

fn parse_flexible_date(raw: &str) -> Option<(NaiveDate, Frequency)> {
    let s = raw.trim();
    if let Ok(d) = NaiveDate::parse_from_str(s, "%Y-%m-%d") {
        return Some((d, Frequency::Daily));
    }
    if s.len() == 7 && s.as_bytes().get(4) == Some(&b'-') {
        let year: i32 = s[..4].parse().ok()?;
        let month: u32 = s[5..7].parse().ok()?;
        return NaiveDate::from_ymd_opt(year, month, 1).map(|d| (d, Frequency::Monthly));
    }
    parse_wb_period_date(s)
}

/// Parses USGS Mineral Commodity Summaries CSV rows into observations + `CommodityRecord`s.
pub fn parse_usgs_mcs_csv(
    bytes: &[u8],
    commodity_fallback: &str,
    dataset_version: u64,
) -> Result<(Vec<Observation>, Vec<CommodityRecord>), EconError> {
    let (headers, rows) = parse_csv_rows(bytes)?;
    let country_col = find_col(&headers, &["country", "country_iso3", "iso3"])
        .ok_or_else(|| EconError::ParseError("USGS CSV missing country column".into()))?;
    let year_col = find_col(&headers, &["year", "period"])
        .ok_or_else(|| EconError::ParseError("USGS CSV missing year column".into()))?;
    let comm_col = find_col(&headers, &["commodity", "mineral"]);
    let prod_col = find_col(&headers, &["production", "prod", "mine_production"]);
    let res_col = find_col(&headers, &["reserves", "reserve"]);
    let unit_col = find_col(&headers, &["unit", "units"]);

    let attribution = "U.S. Geological Survey, Mineral Commodity Summaries".to_string();
    let mut records = Vec::new();
    let mut obs = Vec::new();

    for row in rows {
        let country = row
            .get(country_col)
            .map(|s| s.trim().to_ascii_uppercase())
            .unwrap_or_default();
        if country.is_empty() {
            continue;
        }
        let year: i32 = match row.get(year_col).and_then(|s| s.trim().parse().ok()) {
            Some(y) => y,
            None => continue,
        };
        let commodity = comm_col
            .and_then(|i| row.get(i))
            .filter(|s| !s.is_empty())
            .cloned()
            .unwrap_or_else(|| commodity_fallback.to_string());
        let production = prod_col.and_then(|i| parse_opt_f64(row.get(i).map(String::as_str)));
        let reserves = res_col.and_then(|i| parse_opt_f64(row.get(i).map(String::as_str)));
        let unit = unit_col
            .and_then(|i| row.get(i))
            .filter(|s| !s.is_empty())
            .cloned()
            .unwrap_or_else(|| "metric_tons".to_string());
        let obs_date = NaiveDate::from_ymd_opt(year, 12, 31).unwrap();
        let code = format!(
            "USGS_{}_PROD",
            commodity.to_ascii_uppercase().replace(' ', "_")
        );
        let obs_id = stable_obs_id(
            "usgs_minerals",
            &country,
            None,
            &code,
            obs_date,
            Frequency::Annual,
        );

        obs.push(Observation {
            obs_id: obs_id.clone(),
            dataset_id: "usgs_minerals".to_string(),
            country_iso3: country.clone(),
            region_code: None,
            indicator_code: code,
            observation_date: obs_date,
            publication_date: None,
            revision_date: None,
            value: production,
            exact_value: None,
            currency: None,
            unit: Unit::from_label(&unit),
            frequency: Frequency::Annual,
            seasonal_adjustment: SeasonalAdjustment::NotAdjusted,
            quality: if production.is_some() {
                DataQualityFlag::Estimated
            } else {
                DataQualityFlag::Missing
            },
            confidence_low: None,
            confidence_high: None,
            source_attribution: attribution.clone(),
            dataset_version,
        });

        records.push(CommodityRecord {
            record_id: obs_id,
            commodity,
            country_iso3: country,
            year,
            production,
            reserves,
            unit,
            world_share_pct: None,
            source_attribution: attribution.clone(),
        });
    }

    // Compute world share per (commodity, year) where positive total production exists.
    let mut totals: std::collections::HashMap<(String, i32), f64> =
        std::collections::HashMap::new();
    for r in &records {
        if let Some(p) = r.production.filter(|v| *v > 0.0) {
            if !r.country_iso3.eq_ignore_ascii_case("WORLD")
                && !r.country_iso3.eq_ignore_ascii_case("WLD")
            {
                *totals.entry((r.commodity.clone(), r.year)).or_insert(0.0) += p;
            }
        }
    }
    for r in &mut records {
        if let (Some(p), Some(&total)) = (
            r.production.filter(|v| *v > 0.0),
            totals.get(&(r.commodity.clone(), r.year)),
        ) {
            if total > 0.0
                && !r.country_iso3.eq_ignore_ascii_case("WORLD")
                && !r.country_iso3.eq_ignore_ascii_case("WLD")
            {
                r.world_share_pct = Some((p / total) * 100.0);
            }
        }
    }

    Ok((obs, records))
}

/// Parses aggregated NASA Black Marble CSV rows from World Bank Data Catalog 0066940.
/// Explicitly marks every record as `DataQualityFlag::Proxy` and `is_activity_proxy: true`.
pub fn parse_wb_black_marble_csv(bytes: &[u8]) -> Result<Vec<NightlightCell>, EconError> {
    let (headers, rows) = parse_csv_rows(bytes)?;
    let country_col = find_col(&headers, &["country_iso3", "iso3", "country"])
        .ok_or_else(|| EconError::ParseError("Black Marble CSV missing country column".into()))?;
    let lat_col = find_col(&headers, &["lat", "latitude"])
        .ok_or_else(|| EconError::ParseError("Black Marble CSV missing latitude column".into()))?;
    let lon_col = find_col(&headers, &["lon", "lng", "longitude"])
        .ok_or_else(|| EconError::ParseError("Black Marble CSV missing longitude column".into()))?;
    let date_col = find_col(&headers, &["date", "period", "month"])
        .ok_or_else(|| EconError::ParseError("Black Marble CSV missing date column".into()))?;
    let rad_col = find_col(
        &headers,
        &["mean_radiance", "ntl_mean", "radiance", "value"],
    );
    let yoy_col = find_col(&headers, &["yoy_change_pct", "yoy"]);
    let region_col = find_col(&headers, &["region", "admin1", "name"]);

    let attribution = "NASA Black Marble via World Bank Data Catalog (0066940)".to_string();
    let mut out = Vec::new();
    for row in rows {
        let country = row
            .get(country_col)
            .map(|s| s.trim().to_ascii_uppercase())
            .unwrap_or_default();
        let (Some(lat), Some(lon)) = (
            parse_opt_f64(row.get(lat_col).map(String::as_str)),
            parse_opt_f64(row.get(lon_col).map(String::as_str)),
        ) else {
            continue;
        };
        let coord = GeoCoord { lat, lon };
        if !coord.is_valid() {
            continue;
        }
        let Some((obs_date, _)) = row.get(date_col).and_then(|s| parse_flexible_date(s)) else {
            continue;
        };
        let mean_radiance = rad_col.and_then(|i| parse_opt_f64(row.get(i).map(String::as_str)));
        let yoy_change_pct = yoy_col.and_then(|i| parse_opt_f64(row.get(i).map(String::as_str)));
        let region_name = region_col
            .and_then(|i| row.get(i))
            .cloned()
            .unwrap_or_else(|| country.clone());
        let h3_index = geo_cell_for_coord(coord, 3).unwrap_or_else(|_| "unknown".to_string());
        let cell_id = stable_obs_id(
            "wb_black_marble",
            &country,
            Some(&h3_index),
            "NTL_MEAN",
            obs_date,
            Frequency::Monthly,
        );
        out.push(NightlightCell {
            cell_id,
            h3_index,
            country_iso3: country,
            region_name,
            observation_date: obs_date,
            mean_radiance,
            yoy_change_pct,
            coord,
            precision: SourceSpatialPrecision::Admin1,
            quality: if mean_radiance.is_some() {
                DataQualityFlag::Proxy
            } else {
                DataQualityFlag::Missing
            },
            is_activity_proxy: true,
            source_attribution: attribution.clone(),
        });
    }
    Ok(out)
}

/// Parses Indonesia Food Price CSV rows from World Bank Data Catalog 0065637.
pub fn parse_wb_indonesia_food_csv(
    bytes: &[u8],
    dataset_version: u64,
) -> Result<(Vec<Observation>, Vec<FoodPriceRecord>), EconError> {
    let (headers, rows) = parse_csv_rows(bytes)?;
    let date_col = find_col(&headers, &["date", "period", "price_date"])
        .ok_or_else(|| EconError::ParseError("Food price CSV missing date column".into()))?;
    let admin1_col = find_col(&headers, &["adm1_name", "province", "admin1", "region"]);
    let market_col = find_col(&headers, &["mkt_name", "market", "market_name"]);
    let comm_col = find_col(&headers, &["commodity", "cm_name", "item"])
        .ok_or_else(|| EconError::ParseError("Food price CSV missing commodity column".into()))?;
    let price_col = find_col(&headers, &["price", "close", "value"])
        .ok_or_else(|| EconError::ParseError("Food price CSV missing price column".into()))?;
    let currency_col = find_col(&headers, &["currency", "cur"]);
    let unit_col = find_col(&headers, &["unit", "um_name"]);
    let lat_col = find_col(&headers, &["lat", "latitude"]);
    let lon_col = find_col(&headers, &["lon", "lng", "longitude"]);

    let attribution =
        "World Bank Data Catalog 0065637 (Indonesia Food Price Estimates)".to_string();
    let mut obs = Vec::new();
    let mut records = Vec::new();

    for row in rows {
        let Some((obs_date, freq)) = row.get(date_col).and_then(|s| parse_flexible_date(s)) else {
            continue;
        };
        let admin1 = admin1_col
            .and_then(|i| row.get(i))
            .cloned()
            .unwrap_or_else(|| "National".to_string());
        let market_name = market_col
            .and_then(|i| row.get(i))
            .cloned()
            .unwrap_or_else(|| admin1.clone());
        let commodity = row.get(comm_col).cloned().unwrap_or_default();
        if commodity.is_empty() {
            continue;
        }
        let price = parse_opt_f64(row.get(price_col).map(String::as_str));
        let currency = currency_col
            .and_then(|i| row.get(i))
            .filter(|s| !s.is_empty())
            .cloned()
            .unwrap_or_else(|| "IDR".to_string());
        let unit = unit_col
            .and_then(|i| row.get(i))
            .filter(|s| !s.is_empty())
            .cloned()
            .unwrap_or_else(|| "kg".to_string());
        let coord = match (
            lat_col.and_then(|i| parse_opt_f64(row.get(i).map(String::as_str))),
            lon_col.and_then(|i| parse_opt_f64(row.get(i).map(String::as_str))),
        ) {
            (Some(lat), Some(lon)) => {
                let c = GeoCoord { lat, lon };
                c.is_valid().then_some(c)
            }
            _ => None,
        };
        let code = format!(
            "IDN_FOOD_{}",
            commodity.to_ascii_uppercase().replace(' ', "_")
        );
        let region = format!("{admin1}/{market_name}");
        let rec_id = stable_obs_id("wb_idn_food", "IDN", Some(&region), &code, obs_date, freq);

        obs.push(Observation {
            obs_id: rec_id.clone(),
            dataset_id: "wb_idn_food".to_string(),
            country_iso3: "IDN".to_string(),
            region_code: Some(region),
            indicator_code: code,
            observation_date: obs_date,
            publication_date: None,
            revision_date: None,
            value: price,
            exact_value: None,
            currency: Some(currency.clone()),
            unit: Unit::Custom(unit.clone()),
            frequency: freq,
            seasonal_adjustment: SeasonalAdjustment::NotAdjusted,
            quality: if price.is_some() {
                DataQualityFlag::Estimated
            } else {
                DataQualityFlag::Missing
            },
            confidence_low: None,
            confidence_high: None,
            source_attribution: attribution.clone(),
            dataset_version,
        });

        records.push(FoodPriceRecord {
            record_id: rec_id,
            country_iso3: "IDN".to_string(),
            admin1,
            market_name,
            commodity,
            observation_date: obs_date,
            price,
            currency,
            unit,
            quality: if price.is_some() {
                DataQualityFlag::Estimated
            } else {
                DataQualityFlag::Missing
            },
            coord,
            source_attribution: attribution.clone(),
        });
    }

    Ok((obs, records))
}

/// Parses Global Infrastructure Investment CSV rows from World Bank Data Catalog 0041165.
pub fn parse_wb_infrastructure_csv(
    bytes: &[u8],
) -> Result<Vec<InfrastructureProjectRecord>, EconError> {
    let (headers, rows) = parse_csv_rows(bytes)?;
    let id_col = find_col(&headers, &["project_id", "ppi_id", "id"]);
    let country_col = find_col(&headers, &["country_iso3", "iso3", "country"])
        .ok_or_else(|| EconError::ParseError("Infrastructure CSV missing country column".into()))?;
    let sector_col = find_col(&headers, &["sector", "primary_sector"]);
    let subsector_col = find_col(&headers, &["subsector"]);
    let name_col = find_col(&headers, &["project_name", "name", "project"]);
    let year_col = find_col(&headers, &["financial_closure_year", "year"]);
    let inv_col = find_col(
        &headers,
        &["investment_usd_millions", "total_investment", "investment"],
    );
    let priv_col = find_col(&headers, &["private_share_pct", "private_pct"]);
    let sponsor_col = find_col(&headers, &["sponsors", "sponsor"]);

    let attribution = "World Bank Data Catalog 0041165 (Global Infrastructure)".to_string();
    let mut out = Vec::new();
    for (idx, row) in rows.iter().enumerate() {
        let country_iso3 = row
            .get(country_col)
            .map(|s| s.trim().to_ascii_uppercase())
            .unwrap_or_default();
        if country_iso3.is_empty() {
            continue;
        }
        let project_name = name_col
            .and_then(|i| row.get(i))
            .filter(|s| !s.is_empty())
            .cloned()
            .unwrap_or_else(|| format!("Project-{idx}"));
        let project_id = id_col
            .and_then(|i| row.get(i))
            .filter(|s| !s.is_empty())
            .cloned()
            .unwrap_or_else(|| format!("{country_iso3}_{idx}"));

        out.push(InfrastructureProjectRecord {
            project_id,
            country_iso3,
            sector: sector_col
                .and_then(|i| row.get(i))
                .cloned()
                .unwrap_or_default(),
            subsector: subsector_col
                .and_then(|i| row.get(i))
                .cloned()
                .unwrap_or_default(),
            project_name,
            financial_closure_year: year_col
                .and_then(|i| row.get(i))
                .and_then(|s| s.trim().parse().ok()),
            investment_usd_millions: inv_col
                .and_then(|i| parse_opt_f64(row.get(i).map(String::as_str))),
            private_share_pct: priv_col.and_then(|i| parse_opt_f64(row.get(i).map(String::as_str))),
            sponsors: sponsor_col
                .and_then(|i| row.get(i))
                .cloned()
                .unwrap_or_default(),
            source_attribution: attribution.clone(),
        });
    }
    Ok(out)
}

/// Parses GLEIF LEI API v1 JSON (`data` array of `lei-records`).
/// Relationships explicitly document that accounting consolidation parents are NOT complete beneficial ownership.
pub fn parse_gleif_lei_json(
    bytes: &[u8],
) -> Result<(Vec<CorporateEntity>, Vec<CorporateRelationship>), EconError> {
    let val: Value = serde_json::from_slice(bytes)
        .map_err(|e| EconError::ParseError(format!("invalid GLEIF JSON: {e}")))?;

    let items = if let Some(arr) = val.get("data").and_then(Value::as_array) {
        arr.clone()
    } else if let Some(obj) = val.get("data").filter(|d| d.is_object()) {
        vec![obj.clone()]
    } else {
        return Err(EconError::ParseError(
            "GLEIF JSON missing data field".into(),
        ));
    };

    let attribution = "GLEIF Global LEI System (CC0 1.0)".to_string();
    let scope_note =
        "Accounting consolidation relationship only; NOT complete beneficial ownership".to_string();
    let mut entities = Vec::new();
    let mut rels = Vec::new();

    for item in items {
        let lei = item
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_ascii_uppercase();
        if lei.is_empty() {
            continue;
        }
        let attrs = item.get("attributes").unwrap_or(&Value::Null);
        let entity = attrs.get("entity").unwrap_or(&Value::Null);
        let legal_name = entity
            .get("legalName")
            .and_then(|n| n.get("name"))
            .and_then(Value::as_str)
            .unwrap_or(&lei)
            .to_string();
        let legal_addr = entity.get("legalAddress").unwrap_or(&Value::Null);
        let country_iso2 = legal_addr
            .get("country")
            .and_then(Value::as_str)
            .map(|s| s.trim().to_ascii_uppercase());
        let city = legal_addr
            .get("city")
            .and_then(Value::as_str)
            .map(str::to_string);
        let reg = attrs.get("registration").unwrap_or(&Value::Null);
        let registration_status = reg
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("UNKNOWN")
            .to_string();
        let last_updated = reg
            .get("lastUpdateDate")
            .and_then(Value::as_str)
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
            .map(|dt| dt.with_timezone(&Utc));
        let category = entity
            .get("category")
            .and_then(Value::as_str)
            .map(str::to_string);

        entities.push(CorporateEntity {
            lei: lei.clone(),
            legal_name,
            country_iso2,
            city,
            registration_status,
            category,
            last_updated,
            source_attribution: attribution.clone(),
        });

        if let Some(rel_obj) = item.get("relationships") {
            for (field, rel_type) in [
                ("direct-parent", "direct_accounting_consolidation_parent"),
                (
                    "ultimate-parent",
                    "ultimate_accounting_consolidation_parent",
                ),
            ] {
                let parent_lei = rel_obj
                    .get(field)
                    .and_then(|r| r.get("data"))
                    .and_then(|d| d.get("id"))
                    .and_then(Value::as_str)
                    .map(|s| s.trim().to_ascii_uppercase());
                if let Some(parent_lei) = parent_lei.filter(|s| !s.is_empty()) {
                    rels.push(CorporateRelationship {
                        child_lei: lei.clone(),
                        parent_lei,
                        relationship_type: rel_type.to_string(),
                        relationship_scope: scope_note.clone(),
                        status: "ACTIVE".to_string(),
                        source_attribution: attribution.clone(),
                    });
                }
            }
        }
    }

    Ok((entities, rels))
}

/// Parses SEC EDGAR XBRL `companyfacts` JSON into point-in-time `Observation`s preserving `filed` date.
pub fn parse_sec_companyfacts_json(
    bytes: &[u8],
    cik: &str,
    ticker: &str,
    dataset_version: u64,
) -> Result<Vec<Observation>, EconError> {
    let val: Value = serde_json::from_slice(bytes)
        .map_err(|e| EconError::ParseError(format!("invalid SEC companyfacts JSON: {e}")))?;

    let us_gaap = val
        .get("facts")
        .and_then(|f| f.get("us-gaap"))
        .and_then(Value::as_object)
        .ok_or_else(|| {
            EconError::ParseError("SEC companyfacts JSON missing facts.us-gaap".into())
        })?;

    let target_tags = [
        "Revenues",
        "RevenueFromContractWithCustomerExcludingAssessedTax",
        "NetIncomeLoss",
        "Assets",
        "Liabilities",
        "StockholdersEquity",
    ];
    let attribution = format!("SEC EDGAR companyfacts CIK {cik} ({ticker})");
    let mut out = Vec::new();

    for tag in target_tags {
        let Some(tag_obj) = us_gaap.get(tag) else {
            continue;
        };
        let Some(usd_rows) = tag_obj
            .get("units")
            .and_then(|u| u.get("USD"))
            .and_then(Value::as_array)
        else {
            continue;
        };
        for row in usd_rows {
            let form = row.get("form").and_then(Value::as_str).unwrap_or("");
            if form != "10-K" && form != "10-Q" {
                continue;
            }
            let Some(end_str) = row.get("end").and_then(Value::as_str) else {
                continue;
            };
            let Ok(obs_date) = NaiveDate::parse_from_str(end_str, "%Y-%m-%d") else {
                continue;
            };
            let pub_date = row
                .get("filed")
                .and_then(Value::as_str)
                .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok());
            let value = row
                .get("val")
                .and_then(Value::as_f64)
                .filter(|v| v.is_finite());
            let freq = if form == "10-K" {
                Frequency::Annual
            } else {
                Frequency::Quarterly
            };
            let indicator_code = format!("SEC_{}_{}", ticker.to_ascii_uppercase(), tag);
            let obs_id = stable_obs_id(
                "sec_edgar",
                "USA",
                Some(cik),
                &indicator_code,
                obs_date,
                freq,
            );

            out.push(Observation {
                obs_id,
                dataset_id: "sec_edgar".to_string(),
                country_iso3: "USA".to_string(),
                region_code: Some(cik.to_string()),
                indicator_code,
                observation_date: obs_date,
                publication_date: pub_date,
                revision_date: None,
                value,
                exact_value: None,
                currency: Some("USD".to_string()),
                unit: Unit::Usd,
                frequency: freq,
                seasonal_adjustment: SeasonalAdjustment::NotAdjusted,
                quality: if value.is_some() {
                    DataQualityFlag::Observed
                } else {
                    DataQualityFlag::Missing
                },
                confidence_low: None,
                confidence_high: None,
                source_attribution: attribution.clone(),
                dataset_version,
            });
        }
    }

    Ok(out)
}
