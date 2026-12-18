use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use egui::{
    vec2, Align, Button, Color32, CornerRadius, Frame, Id, Layout, Margin, Mesh, Pos2, Rect,
    RichText, Sense, Stroke, TextEdit,
};
use orca_core::flights::Flight;
use serde_json::Value;

use crate::theme::{OrcaTheme, ResolvedTheme};

const WORLD_COUNTRIES_JSON: &str = include_str!("../../assets/world-countries.json");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MacroMetric {
    #[default]
    Inflation,
    PolicyRate,
    GdpGrowth,
    DebtToGdp,
    Unemployment,
}

impl MacroMetric {
    pub const ALL: [Self; 5] = [
        Self::Inflation,
        Self::PolicyRate,
        Self::GdpGrowth,
        Self::DebtToGdp,
        Self::Unemployment,
    ];

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Inflation => "INFLATION",
            Self::PolicyRate => "POLICY RATE",
            Self::GdpGrowth => "GDP GROWTH",
            Self::DebtToGdp => "DEBT / GDP",
            Self::Unemployment => "UNEMPLOYMENT",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Inflation => "Inflation Rate (CPI YoY)",
            Self::PolicyRate => "Central Bank Policy Rate",
            Self::GdpGrowth => "Real GDP Growth (YoY)",
            Self::DebtToGdp => "Government Debt to GDP",
            Self::Unemployment => "Unemployment Rate",
        }
    }

    pub const fn unit(self) -> &'static str {
        "%"
    }

    fn stops(self) -> &'static [(f64, [u8; 3])] {
        match self {
            Self::Inflation => &[
                (0.0, [0x1e, 0x29, 0x3b]),
                (2.0, [0x06, 0x5f, 0x46]),
                (3.5, [0xd9, 0x77, 0x06]),
                (6.0, [0xea, 0x58, 0x0c]),
                (10.0, [0xdc, 0x26, 0x26]),
                (20.0, [0x99, 0x1b, 0x1b]),
            ],
            Self::PolicyRate => &[
                (0.0, [0x0f, 0x17, 0x2a]),
                (2.0, [0x1e, 0x3a, 0x8a]),
                (4.5, [0x25, 0x63, 0xeb]),
                (7.0, [0x7c, 0x3a, 0xed]),
                (12.0, [0xc0, 0x26, 0xd3]),
                (25.0, [0xe1, 0x1d, 0x48]),
            ],
            Self::GdpGrowth => &[
                (-2.0, [0x7f, 0x1d, 0x1d]),
                (0.0, [0x33, 0x23, 0x14]),
                (1.5, [0x36, 0x53, 0x14]),
                (3.5, [0x15, 0x80, 0x3d]),
                (5.5, [0x22, 0xc5, 0x5e]),
                (8.0, [0x4a, 0xde, 0x80]),
            ],
            Self::DebtToGdp => &[
                (20.0, [0x06, 0x4e, 0x3b]),
                (50.0, [0x1e, 0x29, 0x3b]),
                (80.0, [0xb4, 0x53, 0x09]),
                (110.0, [0xc2, 0x41, 0x0c]),
                (150.0, [0xb9, 0x1c, 0x1c]),
                (200.0, [0x7f, 0x1d, 0x1d]),
            ],
            Self::Unemployment => &[
                (2.0, [0x06, 0x4e, 0x3b]),
                (4.0, [0x16, 0x65, 0x34]),
                (6.0, [0xb4, 0x53, 0x09]),
                (9.0, [0xc2, 0x41, 0x0c]),
                (15.0, [0x99, 0x1b, 0x1b]),
            ],
        }
    }

    pub fn color_for(self, value: f64) -> Color32 {
        let ramp = self.stops();
        if value <= ramp[0].0 {
            let [r, g, b] = ramp[0].1;
            return Color32::from_rgb(r, g, b);
        }
        let last = ramp[ramp.len() - 1];
        if value >= last.0 {
            let [r, g, b] = last.1;
            return Color32::from_rgb(r, g, b);
        }
        for pair in ramp.windows(2) {
            let (s0, [r0, g0, b0]) = pair[0];
            let (s1, [r1, g1, b1]) = pair[1];
            if value >= s0 && value <= s1 {
                let t = if (s1 - s0).abs() > f64::EPSILON {
                    ((value - s0) / (s1 - s0)).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                let lerp = |a: u8, b: u8| -> u8 {
                    (a as f64 + (b as f64 - a as f64) * t).round().clamp(0.0, 255.0) as u8
                };
                return Color32::from_rgb(lerp(r0, r1), lerp(g0, g1), lerp(b0, b1));
            }
        }
        let [r, g, b] = last.1;
        Color32::from_rgb(r, g, b)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CountryMacroDetails {
    pub id: String,
    pub iso3: String,
    pub name: String,
    pub region: String,
    pub capital: String,
    pub currency: String,
    pub policy_rate: f64,
    pub policy_rate_name: String,
    pub central_bank: String,
    pub governor: String,
    pub policy_stance: String,
    pub inflation_yoy: f64,
    pub inflation_target: String,
    pub gdp_growth_yoy: f64,
    pub nominal_gdp_usd_trillion: f64,
    pub unemployment_rate: f64,
    pub debt_to_gdp: f64,
    pub yield_10y: f64,
}

impl CountryMacroDetails {
    pub fn metric_value(&self, metric: MacroMetric) -> f64 {
        match metric {
            MacroMetric::Inflation => self.inflation_yoy,
            MacroMetric::PolicyRate => self.policy_rate,
            MacroMetric::GdpGrowth => self.gdp_growth_yoy,
            MacroMetric::DebtToGdp => self.debt_to_gdp,
            MacroMetric::Unemployment => self.unemployment_rate,
        }
    }
}

struct BaseMacroSeed {
    id: &'static str,
    iso3: &'static str,
    name: &'static str,
    region: &'static str,
    capital: &'static str,
    currency: &'static str,
    policy_rate: f64,
    policy_rate_name: &'static str,
    central_bank: &'static str,
    governor: &'static str,
    policy_stance: &'static str,
    inflation_yoy: f64,
    inflation_target: &'static str,
    gdp_growth_yoy: f64,
    nominal_gdp_usd_trillion: f64,
    unemployment_rate: f64,
    debt_to_gdp: f64,
    yield_10y: f64,
}

const BASE_MACRO_SEEDS: &[BaseMacroSeed] = &[
    BaseMacroSeed {
        id: "US", iso3: "USA", name: "United States", region: "North America · G7",
        capital: "Washington, D.C.", currency: "USD ($)", policy_rate: 4.50,
        policy_rate_name: "Federal Funds Target Rate (Upper)", central_bank: "Federal Reserve",
        governor: "Jerome Powell", policy_stance: "NEUTRAL", inflation_yoy: 2.60,
        inflation_target: "2.0%", gdp_growth_yoy: 2.80, nominal_gdp_usd_trillion: 28.78,
        unemployment_rate: 4.10, debt_to_gdp: 123.0, yield_10y: 4.41,
    },
    BaseMacroSeed {
        id: "ID", iso3: "IDN", name: "Indonesia", region: "Southeast Asia · ASEAN · G20",
        capital: "Jakarta", currency: "IDR (Rp)", policy_rate: 6.00,
        policy_rate_name: "BI-Rate (7-Day Reverse Repo)", central_bank: "Bank Indonesia",
        governor: "Perry Warjiyo", policy_stance: "NEUTRAL", inflation_yoy: 1.71,
        inflation_target: "1.5% - 3.5%", gdp_growth_yoy: 4.95, nominal_gdp_usd_trillion: 1.49,
        unemployment_rate: 4.91, debt_to_gdp: 39.2, yield_10y: 6.85,
    },
    BaseMacroSeed {
        id: "CN", iso3: "CHN", name: "China", region: "East Asia · BRICS · G20",
        capital: "Beijing", currency: "CNY (¥)", policy_rate: 3.10,
        policy_rate_name: "PBOC 1-Year Loan Prime Rate (LPR)", central_bank: "People's Bank of China",
        governor: "Pan Gongsheng", policy_stance: "DOVISH", inflation_yoy: 0.30,
        inflation_target: "3.0%", gdp_growth_yoy: 4.80, nominal_gdp_usd_trillion: 18.53,
        unemployment_rate: 5.00, debt_to_gdp: 83.0, yield_10y: 2.08,
    },
    BaseMacroSeed {
        id: "JP", iso3: "JPN", name: "Japan", region: "East Asia · G7",
        capital: "Tokyo", currency: "JPY (¥)", policy_rate: 0.25,
        policy_rate_name: "BOJ Uncollateralized Overnight Call Rate", central_bank: "Bank of Japan",
        governor: "Kazuo Ueda", policy_stance: "HAWKISH", inflation_yoy: 2.50,
        inflation_target: "2.0%", gdp_growth_yoy: 0.90, nominal_gdp_usd_trillion: 4.11,
        unemployment_rate: 2.50, debt_to_gdp: 255.0, yield_10y: 1.07,
    },
    BaseMacroSeed {
        id: "DE", iso3: "DEU", name: "Germany", region: "Western Europe · Eurozone · G7",
        capital: "Berlin", currency: "EUR (€)", policy_rate: 3.00,
        policy_rate_name: "ECB Deposit Facility Rate", central_bank: "Deutsche Bundesbank / ECB",
        governor: "Joachim Nagel", policy_stance: "DOVISH", inflation_yoy: 2.20,
        inflation_target: "2.0%", gdp_growth_yoy: 0.20, nominal_gdp_usd_trillion: 4.59,
        unemployment_rate: 6.10, debt_to_gdp: 63.6, yield_10y: 2.35,
    },
    BaseMacroSeed {
        id: "GB", iso3: "GBR", name: "United Kingdom", region: "Northern Europe · G7",
        capital: "London", currency: "GBP (£)", policy_rate: 4.75,
        policy_rate_name: "Bank of England Official Bank Rate", central_bank: "Bank of England",
        governor: "Andrew Bailey", policy_stance: "NEUTRAL", inflation_yoy: 2.30,
        inflation_target: "2.0%", gdp_growth_yoy: 1.00, nominal_gdp_usd_trillion: 3.49,
        unemployment_rate: 4.30, debt_to_gdp: 98.5, yield_10y: 4.47,
    },
    BaseMacroSeed {
        id: "IN", iso3: "IND", name: "India", region: "South Asia · BRICS · G20",
        capital: "New Delhi", currency: "INR (₹)", policy_rate: 6.50,
        policy_rate_name: "RBI Policy Repo Rate", central_bank: "Reserve Bank of India",
        governor: "Shaktikanta Das", policy_stance: "NEUTRAL", inflation_yoy: 6.21,
        inflation_target: "4.0% ± 2.0%", gdp_growth_yoy: 7.00, nominal_gdp_usd_trillion: 3.94,
        unemployment_rate: 7.90, debt_to_gdp: 82.5, yield_10y: 6.82,
    },
    BaseMacroSeed {
        id: "BR", iso3: "BRA", name: "Brazil", region: "South America · BRICS · G20",
        capital: "Brasília", currency: "BRL (R$)", policy_rate: 12.25,
        policy_rate_name: "BCB Selic Target Rate", central_bank: "Banco Central do Brasil",
        governor: "Gabriel Galípolo", policy_stance: "HAWKISH", inflation_yoy: 4.76,
        inflation_target: "3.0% ± 1.5%", gdp_growth_yoy: 3.20, nominal_gdp_usd_trillion: 2.33,
        unemployment_rate: 6.20, debt_to_gdp: 77.8, yield_10y: 12.80,
    },
    BaseMacroSeed {
        id: "RU", iso3: "RUS", name: "Russia", region: "Eastern Europe · BRICS · G20",
        capital: "Moscow", currency: "RUB (₽)", policy_rate: 21.00,
        policy_rate_name: "Bank of Russia Key Rate", central_bank: "Bank of Russia",
        governor: "Elvira Nabiullina", policy_stance: "HAWKISH", inflation_yoy: 8.54,
        inflation_target: "4.0%", gdp_growth_yoy: 3.80, nominal_gdp_usd_trillion: 2.06,
        unemployment_rate: 2.30, debt_to_gdp: 14.9, yield_10y: 16.50,
    },
    BaseMacroSeed {
        id: "SA", iso3: "SAU", name: "Saudi Arabia", region: "Middle East · OPEC · G20",
        capital: "Riyadh", currency: "SAR (﷼)", policy_rate: 5.25,
        policy_rate_name: "SAMA Repo Rate", central_bank: "Saudi Central Bank",
        governor: "Ayman Al-Sayari", policy_stance: "NEUTRAL", inflation_yoy: 1.70,
        inflation_target: "2.0%", gdp_growth_yoy: 2.80, nominal_gdp_usd_trillion: 1.11,
        unemployment_rate: 7.10, debt_to_gdp: 26.2, yield_10y: 4.80,
    },
    BaseMacroSeed {
        id: "SG", iso3: "SGP", name: "Singapore", region: "Southeast Asia · ASEAN",
        capital: "Singapore", currency: "SGD (S$)", policy_rate: 3.20,
        policy_rate_name: "SORA 3-Month Benchmark", central_bank: "Monetary Authority of Singapore",
        governor: "Chia Der Jiun", policy_stance: "NEUTRAL", inflation_yoy: 1.40,
        inflation_target: "2.0%", gdp_growth_yoy: 4.10, nominal_gdp_usd_trillion: 0.52,
        unemployment_rate: 1.80, debt_to_gdp: 168.0, yield_10y: 2.82,
    },
    BaseMacroSeed {
        id: "MY", iso3: "MYS", name: "Malaysia", region: "Southeast Asia · ASEAN",
        capital: "Kuala Lumpur", currency: "MYR (RM)", policy_rate: 3.00,
        policy_rate_name: "Overnight Policy Rate (OPR)", central_bank: "Bank Negara Malaysia",
        governor: "Shaik Abdul Rasheed", policy_stance: "NEUTRAL", inflation_yoy: 1.90,
        inflation_target: "2.0% - 3.0%", gdp_growth_yoy: 5.30, nominal_gdp_usd_trillion: 0.44,
        unemployment_rate: 3.20, debt_to_gdp: 64.3, yield_10y: 3.85,
    },
    BaseMacroSeed {
        id: "TH", iso3: "THA", name: "Thailand", region: "Southeast Asia · ASEAN",
        capital: "Bangkok", currency: "THB (฿)", policy_rate: 2.25,
        policy_rate_name: "BOT Policy Interest Rate", central_bank: "Bank of Thailand",
        governor: "Sethaput Suthiwartnarueput", policy_stance: "DOVISH", inflation_yoy: 0.83,
        inflation_target: "1.0% - 3.0%", gdp_growth_yoy: 3.00, nominal_gdp_usd_trillion: 0.54,
        unemployment_rate: 1.00, debt_to_gdp: 63.7, yield_10y: 2.45,
    },
    BaseMacroSeed {
        id: "VN", iso3: "VNM", name: "Vietnam", region: "Southeast Asia · ASEAN",
        capital: "Hanoi", currency: "VND (₫)", policy_rate: 4.50,
        policy_rate_name: "SBV Refinancing Rate", central_bank: "State Bank of Vietnam",
        governor: "Nguyen Thi Hong", policy_stance: "NEUTRAL", inflation_yoy: 2.89,
        inflation_target: "4.0% - 4.5%", gdp_growth_yoy: 7.40, nominal_gdp_usd_trillion: 0.47,
        unemployment_rate: 2.20, debt_to_gdp: 37.0, yield_10y: 2.90,
    },
    BaseMacroSeed {
        id: "PH", iso3: "PHL", name: "Philippines", region: "Southeast Asia · ASEAN",
        capital: "Manila", currency: "PHP (₱)", policy_rate: 6.50,
        policy_rate_name: "BSP Target Reverse Repurchase (RRP)", central_bank: "Bangko Sentral ng Pilipinas",
        governor: "Eli Remolona", policy_stance: "NEUTRAL", inflation_yoy: 2.30,
        inflation_target: "2.0% - 4.0%", gdp_growth_yoy: 5.20, nominal_gdp_usd_trillion: 0.47,
        unemployment_rate: 3.70, debt_to_gdp: 60.6, yield_10y: 5.95,
    },
    BaseMacroSeed {
        id: "AU", iso3: "AUS", name: "Australia", region: "Oceania · G20",
        capital: "Canberra", currency: "AUD (A$)", policy_rate: 4.35,
        policy_rate_name: "RBA Cash Rate Target", central_bank: "Reserve Bank of Australia",
        governor: "Michele Bullock", policy_stance: "HAWKISH", inflation_yoy: 2.80,
        inflation_target: "2.0% - 3.0%", gdp_growth_yoy: 1.00, nominal_gdp_usd_trillion: 1.75,
        unemployment_rate: 4.10, debt_to_gdp: 50.1, yield_10y: 4.52,
    },
    BaseMacroSeed {
        id: "KR", iso3: "KOR", name: "South Korea", region: "East Asia · G20",
        capital: "Seoul", currency: "KRW (₩)", policy_rate: 3.00,
        policy_rate_name: "Bank of Korea Base Rate", central_bank: "Bank of Korea",
        governor: "Rhee Chang-yong", policy_stance: "DOVISH", inflation_yoy: 1.30,
        inflation_target: "2.0%", gdp_growth_yoy: 2.40, nominal_gdp_usd_trillion: 1.76,
        unemployment_rate: 2.70, debt_to_gdp: 51.3, yield_10y: 2.89,
    },
    BaseMacroSeed {
        id: "CA", iso3: "CAN", name: "Canada", region: "North America · G7",
        capital: "Ottawa", currency: "CAD (C$)", policy_rate: 3.25,
        policy_rate_name: "Bank of Canada Overnight Rate", central_bank: "Bank of Canada",
        governor: "Tiff Macklem", policy_stance: "DOVISH", inflation_yoy: 2.00,
        inflation_target: "2.0%", gdp_growth_yoy: 1.30, nominal_gdp_usd_trillion: 2.24,
        unemployment_rate: 6.50, debt_to_gdp: 106.6, yield_10y: 3.32,
    },
    BaseMacroSeed {
        id: "FR", iso3: "FRA", name: "France", region: "Western Europe · Eurozone · G7",
        capital: "Paris", currency: "EUR (€)", policy_rate: 3.00,
        policy_rate_name: "ECB Deposit Facility Rate", central_bank: "Banque de France / ECB",
        governor: "François Villeroy de Galhau", policy_stance: "DOVISH", inflation_yoy: 1.30,
        inflation_target: "2.0%", gdp_growth_yoy: 1.10, nominal_gdp_usd_trillion: 3.13,
        unemployment_rate: 7.40, debt_to_gdp: 112.0, yield_10y: 3.15,
    },
    BaseMacroSeed {
        id: "IT", iso3: "ITA", name: "Italy", region: "Southern Europe · Eurozone · G7",
        capital: "Rome", currency: "EUR (€)", policy_rate: 3.00,
        policy_rate_name: "ECB Deposit Facility Rate", central_bank: "Banca d'Italia / ECB",
        governor: "Fabio Panetta", policy_stance: "DOVISH", inflation_yoy: 1.40,
        inflation_target: "2.0%", gdp_growth_yoy: 0.60, nominal_gdp_usd_trillion: 2.33,
        unemployment_rate: 5.80, debt_to_gdp: 137.3, yield_10y: 3.55,
    },
    BaseMacroSeed {
        id: "TR", iso3: "TUR", name: "Turkey", region: "Eurasia · G20",
        capital: "Ankara", currency: "TRY (₺)", policy_rate: 50.00,
        policy_rate_name: "CBRT 1-Week Repo Rate", central_bank: "Central Bank of the Republic of Turkey",
        governor: "Fatih Karahan", policy_stance: "HAWKISH", inflation_yoy: 48.58,
        inflation_target: "5.0%", gdp_growth_yoy: 2.50, nominal_gdp_usd_trillion: 1.15,
        unemployment_rate: 8.60, debt_to_gdp: 29.5, yield_10y: 28.50,
    },
    BaseMacroSeed {
        id: "MX", iso3: "MEX", name: "Mexico", region: "Latin America · G20",
        capital: "Mexico City", currency: "MXN ($)", policy_rate: 10.25,
        policy_rate_name: "Banxico Overnight Interbank Rate", central_bank: "Bank of Mexico",
        governor: "Victoria Rodríguez Ceja", policy_stance: "DOVISH", inflation_yoy: 4.76,
        inflation_target: "3.0% ± 1.0%", gdp_growth_yoy: 1.50, nominal_gdp_usd_trillion: 1.81,
        unemployment_rate: 2.70, debt_to_gdp: 49.8, yield_10y: 10.05,
    },
    BaseMacroSeed {
        id: "CH", iso3: "CHE", name: "Switzerland", region: "Western Europe",
        capital: "Bern", currency: "CHF (Fr)", policy_rate: 1.00,
        policy_rate_name: "SNB Policy Rate", central_bank: "Swiss National Bank",
        governor: "Martin Schlegel", policy_stance: "DOVISH", inflation_yoy: 0.60,
        inflation_target: "0.0% - 2.0%", gdp_growth_yoy: 1.20, nominal_gdp_usd_trillion: 0.94,
        unemployment_rate: 2.60, debt_to_gdp: 38.0, yield_10y: 0.45,
    },
    BaseMacroSeed {
        id: "ZA", iso3: "ZAF", name: "South Africa", region: "Sub-Saharan Africa · BRICS · G20",
        capital: "Pretoria", currency: "ZAR (R)", policy_rate: 7.75,
        policy_rate_name: "SARB Main Repo Rate", central_bank: "South African Reserve Bank",
        governor: "Lesetja Kganyago", policy_stance: "DOVISH", inflation_yoy: 2.80,
        inflation_target: "3.0% - 6.0%", gdp_growth_yoy: 0.80, nominal_gdp_usd_trillion: 0.40,
        unemployment_rate: 32.10, debt_to_gdp: 74.6, yield_10y: 10.25,
    },
];

fn base_macro_list() -> Vec<CountryMacroDetails> {
    BASE_MACRO_SEEDS
        .iter()
        .map(|s| CountryMacroDetails {
            id: s.id.to_string(),
            iso3: s.iso3.to_string(),
            name: s.name.to_string(),
            region: s.region.to_string(),
            capital: s.capital.to_string(),
            currency: s.currency.to_string(),
            policy_rate: s.policy_rate,
            policy_rate_name: s.policy_rate_name.to_string(),
            central_bank: s.central_bank.to_string(),
            governor: s.governor.to_string(),
            policy_stance: s.policy_stance.to_string(),
            inflation_yoy: s.inflation_yoy,
            inflation_target: s.inflation_target.to_string(),
            gdp_growth_yoy: s.gdp_growth_yoy,
            nominal_gdp_usd_trillion: s.nominal_gdp_usd_trillion,
            unemployment_rate: s.unemployment_rate,
            debt_to_gdp: s.debt_to_gdp,
            yield_10y: s.yield_10y,
        })
        .collect()
}

pub fn lookup_base_macro(id_or_name: &str) -> Option<CountryMacroDetails> {
    let key = id_or_name.trim().to_ascii_uppercase();
    if key.is_empty() {
        return None;
    }
    BASE_MACRO_SEEDS
        .iter()
        .find(|s| s.id == key || s.iso3 == key || s.name.to_ascii_uppercase() == key)
        .map(|s| CountryMacroDetails {
            id: s.id.to_string(),
            iso3: s.iso3.to_string(),
            name: s.name.to_string(),
            region: s.region.to_string(),
            capital: s.capital.to_string(),
            currency: s.currency.to_string(),
            policy_rate: s.policy_rate,
            policy_rate_name: s.policy_rate_name.to_string(),
            central_bank: s.central_bank.to_string(),
            governor: s.governor.to_string(),
            policy_stance: s.policy_stance.to_string(),
            inflation_yoy: s.inflation_yoy,
            inflation_target: s.inflation_target.to_string(),
            gdp_growth_yoy: s.gdp_growth_yoy,
            nominal_gdp_usd_trillion: s.nominal_gdp_usd_trillion,
            unemployment_rate: s.unemployment_rate,
            debt_to_gdp: s.debt_to_gdp,
            yield_10y: s.yield_10y,
        })
}

fn procedural_country_macro(
    iso2: &str,
    iso3: &str,
    name: &str,
    income_grp: &str,
    economy: &str,
    gdp_md_est: f64,
) -> CountryMacroDetails {
    let is_high_income = income_grp.contains("High");
    let is_emerging = economy.contains("Emerging");

    let policy_rate = if is_high_income {
        3.25
    } else if is_emerging {
        5.50
    } else {
        8.00
    };
    let inflation_yoy = if is_high_income {
        2.10
    } else if is_emerging {
        3.80
    } else {
        7.20
    };
    let gdp_growth_yoy = if is_high_income {
        1.40
    } else if is_emerging {
        4.50
    } else {
        3.00
    };
    let debt_to_gdp = if is_high_income {
        75.0
    } else if is_emerging {
        52.0
    } else {
        68.0
    };
    let unemployment_rate = if is_high_income {
        4.80
    } else if is_emerging {
        6.20
    } else {
        9.50
    };
    let yield_10y = policy_rate + if is_high_income { 0.8 } else { 2.5 };

    let fallback_id = if !iso2.is_empty() {
        iso2.to_string()
    } else {
        iso3.chars().take(2).collect()
    };

    CountryMacroDetails {
        id: fallback_id,
        iso3: iso3.to_string(),
        name: name.to_string(),
        region: if economy.trim().is_empty() {
            "Global Economy".to_string()
        } else {
            economy.to_string()
        },
        capital: "Capital City".to_string(),
        currency: "National Currency".to_string(),
        policy_rate,
        policy_rate_name: "Central Bank Benchmark Rate".to_string(),
        central_bank: format!("{name} Central Bank"),
        governor: "Governor".to_string(),
        policy_stance: "NEUTRAL".to_string(),
        inflation_yoy,
        inflation_target: "2.0% - 4.0%".to_string(),
        gdp_growth_yoy,
        nominal_gdp_usd_trillion: ((gdp_md_est / 1_000_000.0) * 100.0).round() / 100.0,
        unemployment_rate,
        debt_to_gdp,
        yield_10y,
    }
}

#[derive(Debug, Clone)]
pub struct WorldRing {
    pub points: Vec<(f32, f32)>,
    pub triangles: Vec<[u32; 3]>,
    pub bbox: (f32, f32, f32, f32),
}

#[derive(Debug, Clone)]
pub struct WorldCountry {
    pub id: String,
    pub iso3: String,
    pub name: String,
    pub macro_details: CountryMacroDetails,
    pub rings: Vec<WorldRing>,
    pub bbox: (f32, f32, f32, f32),
    pub centroid: (f64, f64),
    pub bbox_area: f32,
}

fn polygon_signed_area(pts: &[(f32, f32)]) -> f64 {
    let n = pts.len();
    if n < 3 {
        return 0.0;
    }
    let mut sum = 0.0_f64;
    for i in 0..n {
        let a = pts[i];
        let b = pts[(i + 1) % n];
        sum += (a.0 as f64) * (b.1 as f64) - (b.0 as f64) * (a.1 as f64);
    }
    sum * 0.5
}

fn cross2(a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> f64 {
    let bax = b.0 as f64 - a.0 as f64;
    let bay = b.1 as f64 - a.1 as f64;
    let cax = c.0 as f64 - a.0 as f64;
    let cay = c.1 as f64 - a.1 as f64;
    bax * cay - bay * cax
}

fn point_in_triangle_ccw(
    p: (f32, f32),
    a: (f32, f32),
    b: (f32, f32),
    c: (f32, f32),
) -> bool {
    let c1 = cross2(a, b, p);
    let c2 = cross2(b, c, p);
    let c3 = cross2(c, a, p);
    c1 >= -1e-9 && c2 >= -1e-9 && c3 >= -1e-9
}

fn triangulate_ccw_points(points: &[(f32, f32)]) -> Vec<[u32; 3]> {
    if points.len() < 3 {
        return Vec::new();
    }
    let area = polygon_signed_area(points);
    let mut active: Vec<u32> = if area >= 0.0 {
        (0..points.len() as u32).collect()
    } else {
        (0..points.len() as u32).rev().collect()
    };

    let mut triangles = Vec::with_capacity(active.len().saturating_sub(2));
    while active.len() > 3 {
        let n = active.len();
        let mut clipped = false;
        let mut best_fallback_idx = 0usize;
        let mut best_fallback_cross = f64::NEG_INFINITY;

        for i in 0..n {
            let prev = active[(i + n - 1) % n];
            let curr = active[i];
            let next = active[(i + 1) % n];
            let a = points[prev as usize];
            let b = points[curr as usize];
            let c = points[next as usize];
            let cr = cross2(a, b, c);
            if cr > best_fallback_cross {
                best_fallback_cross = cr;
                best_fallback_idx = i;
            }
            if cr <= 1e-9 {
                continue;
            }
            let contains_other = active.iter().any(|&v| {
                v != prev
                    && v != curr
                    && v != next
                    && point_in_triangle_ccw(points[v as usize], a, b, c)
            });
            if !contains_other {
                triangles.push([prev, curr, next]);
                active.remove(i);
                clipped = true;
                break;
            }
        }

        if !clipped {
            let i = best_fallback_idx;
            let prev = active[(i + n - 1) % n];
            let curr = active[i];
            let next = active[(i + 1) % n];
            triangles.push([prev, curr, next]);
            active.remove(i);
        }
    }
    if active.len() == 3 {
        triangles.push([active[0], active[1], active[2]]);
    }
    triangles
}

fn build_world_ring(raw_coords: &[Value]) -> Option<WorldRing> {
    let mut points: Vec<(f32, f32)> = Vec::with_capacity(raw_coords.len());
    for coord in raw_coords {
        let Some(pair) = coord.as_array() else {
            continue;
        };
        let (Some(lon), Some(lat)) = (
            pair.first().and_then(Value::as_f64),
            pair.get(1).and_then(Value::as_f64),
        ) else {
            continue;
        };
        let p = (lon.clamp(-180.0, 180.0) as f32, lat.clamp(-84.5, 84.5) as f32);
        if let Some(&prev) = points.last() {
            let dx = (p.0 - prev.0) as f64;
            let dy = (p.1 - prev.1) as f64;
            if dx * dx + dy * dy < 1e-10 {
                continue;
            }
        }
        points.push(p);
    }
    if points.len() >= 2 {
        let first = points[0];
        let last = points[points.len() - 1];
        let dx = (first.0 - last.0) as f64;
        let dy = (first.1 - last.1) as f64;
        if dx * dx + dy * dy < 1e-10 {
            points.pop();
        }
    }
    if points.len() < 3 {
        return None;
    }

    let (mut min_x, mut min_y, mut max_x, mut max_y) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for &(x, y) in &points {
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        max_x = max_x.max(x);
        max_y = max_y.max(y);
    }

    let triangles = triangulate_ccw_points(&points);

    Some(WorldRing {
        points,
        triangles,
        bbox: (min_x, min_y, max_x, max_y),
    })
}

fn point_in_ring(lon: f32, lat: f32, pts: &[(f32, f32)]) -> bool {
    let n = pts.len();
    if n < 3 {
        return false;
    }
    let mut inside = false;
    let mut j = n - 1;
    for i in 0..n {
        let (xi, yi) = pts[i];
        let (xj, yj) = pts[j];
        let intersect = ((yi > lat) != (yj > lat))
            && (lon < (xj - xi) * (lat - yi) / ((yj - yi) + 1e-12) + xi);
        if intersect {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn parse_world_countries() -> Vec<WorldCountry> {
    let Ok(root) = serde_json::from_str::<Value>(WORLD_COUNTRIES_JSON) else {
        return Vec::new();
    };
    let Some(features) = root.get("features").and_then(Value::as_array) else {
        return Vec::new();
    };

    let mut countries = Vec::with_capacity(features.len());
    for feat in features {
        let Some(props) = feat.get("properties").and_then(Value::as_object) else {
            continue;
        };
        let prop_str = |k: &str| -> String {
            props
                .get(k)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty() && *s != "-99")
                .unwrap_or("")
                .to_string()
        };

        let iso2 = {
            let v = prop_str("iso_a2");
            if !v.is_empty() {
                v
            } else {
                let wb = prop_str("wb_a2");
                if !wb.is_empty() {
                    wb
                } else {
                    prop_str("postal")
                }
            }
        }
        .to_ascii_uppercase();

        let iso3 = {
            let v = prop_str("iso_a3");
            if !v.is_empty() {
                v
            } else {
                let sov = prop_str("sov_a3");
                if !sov.is_empty() {
                    sov
                } else {
                    prop_str("adm0_a3")
                }
            }
        }
        .to_ascii_uppercase();

        let name = {
            let v = prop_str("name");
            if !v.is_empty() {
                v
            } else {
                let adm = prop_str("admin");
                if !adm.is_empty() {
                    adm
                } else {
                    prop_str("name_long")
                }
            }
        };
        if name.is_empty() {
            continue;
        }

        let macro_details = lookup_base_macro(&iso2)
            .or_else(|| lookup_base_macro(&iso3))
            .or_else(|| lookup_base_macro(&name))
            .unwrap_or_else(|| {
                let income_grp = prop_str("income_grp");
                let economy = prop_str("economy");
                let gdp_md = props
                    .get("gdp_md_est")
                    .and_then(Value::as_f64)
                    .unwrap_or(15_000.0);
                procedural_country_macro(&iso2, &iso3, &name, &income_grp, &economy, gdp_md)
            });

        let Some(geom) = feat.get("geometry").and_then(Value::as_object) else {
            continue;
        };
        let geom_type = geom.get("type").and_then(Value::as_str).unwrap_or("");
        let Some(coords) = geom.get("coordinates").and_then(Value::as_array) else {
            continue;
        };

        let mut rings = Vec::new();
        match geom_type {
            "Polygon" => {
                if let Some(outer) = coords.first().and_then(Value::as_array) {
                    if let Some(ring) = build_world_ring(outer) {
                        rings.push(ring);
                    }
                }
            }
            "MultiPolygon" => {
                for poly in coords {
                    if let Some(outer) = poly
                        .as_array()
                        .and_then(|arr| arr.first())
                        .and_then(Value::as_array)
                    {
                        if let Some(ring) = build_world_ring(outer) {
                            rings.push(ring);
                        }
                    }
                }
            }
            _ => continue,
        }
        if rings.is_empty() {
            continue;
        }

        let (mut min_x, mut min_y, mut max_x, mut max_y) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        let mut largest_ring_area = -1.0_f32;
        let mut best_centroid = (0.0_f64, 0.0_f64);
        for ring in &rings {
            min_x = min_x.min(ring.bbox.0);
            min_y = min_y.min(ring.bbox.1);
            max_x = max_x.max(ring.bbox.2);
            max_y = max_y.max(ring.bbox.3);
            let rw = (ring.bbox.2 - ring.bbox.0).max(0.0);
            let rh = (ring.bbox.3 - ring.bbox.1).max(0.0);
            let area = rw * rh;
            if area > largest_ring_area {
                largest_ring_area = area;
                best_centroid = (
                    ((ring.bbox.0 + ring.bbox.2) * 0.5) as f64,
                    ((ring.bbox.1 + ring.bbox.3) * 0.5) as f64,
                );
            }
        }
        let bbox_area = (max_x - min_x).max(0.0) * (max_y - min_y).max(0.0);

        countries.push(WorldCountry {
            id: macro_details.id.clone(),
            iso3: macro_details.iso3.clone(),
            name,
            macro_details,
            rings,
            bbox: (min_x, min_y, max_x, max_y),
            centroid: best_centroid,
            bbox_area,
        });
    }

    // Draw larger countries first so smaller enclaves (e.g. Lesotho inside South Africa) appear on top
    countries.sort_by(|a, b| b.bbox_area.total_cmp(&a.bbox_area));
    countries
}

pub fn world_countries() -> &'static [WorldCountry] {
    static CACHE: OnceLock<Vec<WorldCountry>> = OnceLock::new();
    CACHE.get_or_init(parse_world_countries)
}

pub fn find_country_at(lon: f64, lat: f64) -> Option<&'static WorldCountry> {
    let lx = lon as f32;
    let ly = lat as f32;
    // Check smallest/topmost bbox first
    world_countries().iter().rev().find(|c| {
        if lx < c.bbox.0 || lx > c.bbox.2 || ly < c.bbox.1 || ly > c.bbox.3 {
            return false;
        }
        c.rings.iter().any(|r| {
            lx >= r.bbox.0
                && lx <= r.bbox.2
                && ly >= r.bbox.1
                && ly <= r.bbox.3
                && point_in_ring(lx, ly, &r.points)
        })
    })
}

pub fn country_centroid(id_or_name: &str) -> Option<(f64, f64)> {
    let key = id_or_name.trim().to_ascii_uppercase();
    if let Some((lon, lat)) = match key.as_str() {
        "US" => Some((-98.5, 39.8)),
        "ID" => Some((113.9, -0.7)),
        "CN" => Some((104.1, 35.8)),
        "JP" => Some((138.2, 36.2)),
        "DE" => Some((10.4, 51.1)),
        "GB" => Some((-3.4, 55.3)),
        "IN" => Some((78.9, 20.5)),
        "BR" => Some((-51.9, -14.2)),
        "RU" => Some((95.0, 60.0)),
        "SA" => Some((45.0, 23.8)),
        "SG" => Some((103.8, 1.3)),
        "MY" => Some((101.9, 4.2)),
        "TH" => Some((100.9, 15.8)),
        "VN" => Some((108.2, 14.0)),
        "PH" => Some((121.7, 12.8)),
        "AU" => Some((133.7, -25.2)),
        "KR" => Some((127.7, 35.9)),
        "CA" => Some((-106.3, 56.1)),
        "FR" => Some((2.2, 46.2)),
        "IT" => Some((12.5, 41.8)),
        "TR" => Some((35.2, 38.9)),
        "MX" => Some((-102.5, 23.6)),
        "CH" => Some((8.2, 46.8)),
        "ZA" => Some((24.0, -30.5)),
        _ => None,
    } {
        return Some((lon, lat));
    }
    world_countries()
        .iter()
        .find(|c| c.id == key || c.iso3 == key || c.name.to_ascii_uppercase() == key)
        .map(|c| c.centroid)
}

#[derive(Debug, Clone, Copy)]
pub struct ChokePoint {
    pub id: &'static str,
    pub name: &'static str,
    pub short_code: &'static str,
    pub lon: f64,
    pub lat: f64,
    pub throughput_bpd: f64,
    pub global_share_pct: f64,
    pub controlling_states: &'static [&'static str],
    pub risk_level: &'static str,
    pub description: &'static str,
}

pub const CHOKEPOINTS: &[ChokePoint] = &[
    ChokePoint {
        id: "malacca",
        name: "Strait of Malacca",
        short_code: "MLC",
        lon: 102.5,
        lat: 2.2,
        throughput_bpd: 16.0,
        global_share_pct: 25.0,
        controlling_states: &["Indonesia", "Malaysia", "Singapore"],
        risk_level: "ELEVATED",
        description: "Main corridor connecting the Indian Ocean to the South China Sea and East Asian industrial economies. Carries over 85,000 vessels annually.",
    },
    ChokePoint {
        id: "hormuz",
        name: "Strait of Hormuz",
        short_code: "HMZ",
        lon: 56.4,
        lat: 26.6,
        throughput_bpd: 21.0,
        global_share_pct: 21.0,
        controlling_states: &["Iran", "Oman", "UAE"],
        risk_level: "CRITICAL",
        description: "The world's most critical petroleum bottleneck. Transits 21 million barrels of petroleum and petroleum products daily (1/5th of global oil consumption).",
    },
    ChokePoint {
        id: "suez",
        name: "Suez Canal",
        short_code: "SEZ",
        lon: 32.35,
        lat: 30.7,
        throughput_bpd: 5.5,
        global_share_pct: 12.0,
        controlling_states: &["Egypt"],
        risk_level: "HIGH",
        description: "Man-made waterway connecting the Mediterranean Sea to the Red Sea, enabling the shortest maritime route between Europe and Asia without circumnavigating Africa.",
    },
    ChokePoint {
        id: "bab-el-mandeb",
        name: "Bab el-Mandeb",
        short_code: "BEM",
        lon: 43.35,
        lat: 12.6,
        throughput_bpd: 4.8,
        global_share_pct: 9.0,
        controlling_states: &["Djibouti", "Yemen", "Eritrea"],
        risk_level: "CRITICAL",
        description: "Strategic link between the Horn of Africa and the Arabian Peninsula leading to the Red Sea and Suez. Prime security flashpoint due to maritime threats and drone strikes.",
    },
    ChokePoint {
        id: "panama",
        name: "Panama Canal",
        short_code: "PNM",
        lon: -79.9,
        lat: 9.1,
        throughput_bpd: 1.0,
        global_share_pct: 5.0,
        controlling_states: &["Panama"],
        risk_level: "ELEVATED",
        description: "Connects the Atlantic and Pacific oceans. Essential for US Gulf Coast LNG shipments to Asia and containerized freight between East Asia and US East Coast.",
    },
    ChokePoint {
        id: "bosporus",
        name: "Turkish Straits (Bosporus / Dardanelles)",
        short_code: "BOS",
        lon: 29.05,
        lat: 41.1,
        throughput_bpd: 3.0,
        global_share_pct: 3.5,
        controlling_states: &["Turkey"],
        risk_level: "ELEVATED",
        description: "Key passage connecting the Black Sea to the Mediterranean. Vital artery for Russian and Central Asian oil, grain, and agricultural exports.",
    },
    ChokePoint {
        id: "danish",
        name: "Danish Straits",
        short_code: "DNS",
        lon: 11.1,
        lat: 55.6,
        throughput_bpd: 3.2,
        global_share_pct: 3.0,
        controlling_states: &["Denmark", "Sweden"],
        risk_level: "STANDARD",
        description: "Series of channels (Oresund, Great Belt, Little Belt) connecting the Baltic Sea to the North Sea. Primary outlet for Baltic and Russian seaborne petroleum exports.",
    },
    ChokePoint {
        id: "cape-good-hope",
        name: "Cape of Good Hope",
        short_code: "CGH",
        lon: 18.48,
        lat: -34.35,
        throughput_bpd: 5.8,
        global_share_pct: 10.0,
        controlling_states: &["South Africa"],
        risk_level: "STANDARD",
        description: "Southern tip of Africa providing alternate bypass route for shipping rerouting around Red Sea and Suez Canal security disruptions. Adds 10-14 days sailing time.",
    },
    ChokePoint {
        id: "taiwan-strait",
        name: "Taiwan Strait",
        short_code: "TWS",
        lon: 119.5,
        lat: 24.3,
        throughput_bpd: 7.2,
        global_share_pct: 20.0,
        controlling_states: &["Taiwan", "China"],
        risk_level: "HIGH",
        description: "Major passage connecting the South China Sea and East China Sea. Transits nearly half of global container fleet voyages and key semiconductor supply chains.",
    },
];

pub struct ShippingLane {
    pub id: &'static str,
    pub name: &'static str,
    pub coordinates: &'static [(f64, f64)],
}

pub const SHIPPING_LANES: &[ShippingLane] = &[
    ShippingLane {
        id: "asia-europe",
        name: "Asia - Europe Maritime Highway",
        coordinates: &[
            (122.1, 31.1), (122.5, 30.0), (121.8, 27.5), (119.8, 24.5), (117.5, 22.8),
            (114.5, 21.5), (112.5, 18.0), (110.8, 14.0), (109.2, 10.5), (107.5, 8.2),
            (105.0, 5.0), (104.3, 2.0), (103.8, 1.25), (103.1, 1.45), (102.1, 2.15),
            (101.1, 2.8), (100.1, 4.0), (98.7, 5.3), (96.8, 5.8), (95.3, 5.95),
            (90.0, 5.8), (84.0, 5.6), (80.6, 5.8), (77.0, 6.5), (70.0, 9.0),
            (60.0, 11.5), (54.0, 12.3), (49.0, 12.0), (45.5, 12.1), (43.8, 12.4),
            (43.35, 12.6), (42.6, 13.8), (41.5, 15.5), (39.5, 18.5), (37.5, 22.0),
            (35.0, 26.5), (33.7, 28.0), (32.6, 29.8), (32.35, 30.7), (32.3, 31.3),
            (30.5, 32.5), (26.0, 34.2), (21.5, 35.5), (16.0, 36.3), (11.5, 37.4),
            (6.5, 37.8), (0.5, 36.8), (-3.0, 36.2), (-5.35, 35.95), (-6.2, 36.0),
            (-8.9, 36.8), (-9.6, 38.6), (-9.5, 42.0), (-9.3, 43.5), (-6.0, 46.5),
            (-5.0, 48.4), (-3.0, 49.6), (-0.5, 50.2), (1.4, 51.0), (2.0, 51.3),
            (3.5, 51.9), (4.1, 51.95),
        ],
    },
    ShippingLane {
        id: "persian-gulf-asia",
        name: "Middle East - East Asia Crude Arteries",
        coordinates: &[
            (48.6, 29.2), (50.2, 27.1), (52.0, 25.5), (55.8, 26.2), (56.45, 26.55),
            (57.2, 25.8), (59.5, 24.2), (62.0, 22.5), (67.0, 17.5), (72.0, 13.0),
            (76.0, 8.5), (80.5, 5.7), (85.0, 5.8), (91.0, 5.8), (95.3, 5.95),
            (98.7, 5.3), (100.1, 4.0), (102.1, 2.15), (103.8, 1.25), (105.5, 2.5),
            (109.0, 6.5), (113.0, 12.0), (116.5, 17.5), (119.8, 24.5), (124.0, 28.5),
            (128.5, 31.5), (131.0, 30.8), (135.0, 32.5), (138.5, 34.3), (139.75, 35.35),
        ],
    },
    ShippingLane {
        id: "transpacific-west",
        name: "Trans-Pacific Great Circle (Asia Corridor)",
        coordinates: &[
            (122.1, 31.1), (129.0, 35.1), (131.5, 34.0), (139.8, 35.3), (142.5, 36.5),
            (148.0, 40.0), (155.0, 43.5), (165.0, 47.0), (173.0, 49.0), (180.0, 50.2),
        ],
    },
    ShippingLane {
        id: "transpacific-east",
        name: "Trans-Pacific Great Circle (Americas Corridor)",
        coordinates: &[
            (-180.0, 50.2), (-172.0, 50.8), (-160.0, 50.5), (-148.0, 49.0), (-135.0, 46.0),
            (-128.0, 43.5), (-124.8, 40.0), (-122.6, 37.6), (-119.5, 34.0), (-118.25, 33.7),
        ],
    },
    ShippingLane {
        id: "cape-route",
        name: "Cape of Good Hope Oceanic Route",
        coordinates: &[
            (103.8, 1.25), (102.0, -1.0), (105.5, -5.8), (104.0, -7.5), (90.0, -15.0),
            (75.0, -22.0), (55.0, -28.0), (35.0, -32.5), (28.0, -34.5), (20.0, -35.2),
            (18.48, -34.5), (16.0, -32.0), (10.0, -22.0), (0.0, -10.0), (-12.0, 2.0),
            (-18.0, 14.0), (-19.0, 23.0), (-14.0, 31.0), (-9.6, 36.8), (-9.4, 43.5),
            (-5.0, 48.4), (1.4, 51.0), (4.1, 51.95),
        ],
    },
    ShippingLane {
        id: "transatlantic",
        name: "North Atlantic Trade Artery",
        coordinates: &[
            (-74.0, 40.5), (-71.0, 41.0), (-65.0, 42.5), (-58.0, 43.5), (-48.0, 46.0),
            (-38.0, 48.5), (-25.0, 50.0), (-15.0, 50.5), (-6.5, 49.8), (-3.0, 49.6),
            (1.4, 51.0), (4.1, 51.95),
        ],
    },
    ShippingLane {
        id: "panama-route-americas",
        name: "Panama Canal Transit (Americas Corridor)",
        coordinates: &[
            (-94.8, 29.3), (-89.5, 27.5), (-85.0, 23.5), (-82.5, 21.8), (-80.5, 15.0),
            (-79.9, 9.3), (-79.9, 9.1), (-79.55, 8.95), (-83.0, 6.0), (-95.0, 4.0),
            (-115.0, 6.5), (-135.0, 9.5), (-155.0, 13.0), (-170.0, 15.0), (-180.0, 16.5),
        ],
    },
    ShippingLane {
        id: "panama-route-asia",
        name: "Panama Canal Transit (Asia Corridor)",
        coordinates: &[
            (180.0, 16.5), (168.0, 18.0), (155.0, 19.5), (142.0, 21.0), (130.0, 23.5),
            (124.0, 25.5), (122.5, 29.0), (122.1, 31.1),
        ],
    },
    ShippingLane {
        id: "black-sea-corridor",
        name: "Black Sea - Mediterranean Grain & Energy Corridor",
        coordinates: &[
            (37.8, 44.7), (35.0, 44.2), (31.0, 45.0), (30.2, 43.5), (29.1, 41.25),
            (29.02, 41.05), (28.8, 40.9), (26.6, 40.2), (26.1, 39.9), (25.0, 37.5),
            (23.5, 36.3), (16.0, 36.3),
        ],
    },
    ShippingLane {
        id: "baltic-corridor",
        name: "Baltic Sea - Danish Straits Trade Corridor",
        coordinates: &[
            (30.0, 60.0), (27.0, 59.9), (24.0, 59.5), (20.5, 58.5), (16.0, 56.0),
            (12.6, 55.6), (11.5, 56.5), (9.5, 57.8), (6.5, 57.5), (3.5, 54.0),
            (4.1, 51.95),
        ],
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VesselCategory {
    Tanker,
    Cargo,
    Passenger,
    Fishing,
    Tug,
    Pleasure,
    Other,
}

impl VesselCategory {
    pub const FILTER_CHOICES: [Option<Self>; 6] = [
        None,
        Some(Self::Tanker),
        Some(Self::Cargo),
        Some(Self::Passenger),
        Some(Self::Fishing),
        Some(Self::Tug),
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Tanker => "TANKER",
            Self::Cargo => "CARGO",
            Self::Passenger => "PASSENGER",
            Self::Fishing => "FISHING",
            Self::Tug => "TUG",
            Self::Pleasure => "PLEASURE",
            Self::Other => "OTHER",
        }
    }

    pub fn from_type_code(code: Option<u16>) -> Self {
        match code {
            Some(80..=89) => Self::Tanker,
            Some(70..=79) => Self::Cargo,
            Some(60..=69) => Self::Passenger,
            Some(30) => Self::Fishing,
            Some(52 | 31 | 32 | 50 | 53) => Self::Tug,
            Some(36 | 37) => Self::Pleasure,
            _ => Self::Other,
        }
    }

    pub fn color(self, resolved: ResolvedTheme) -> Color32 {
        match (self, resolved) {
            (Self::Tanker, ResolvedTheme::Light) => Color32::from_rgb(0xc2, 0x41, 0x0c),
            (Self::Cargo, ResolvedTheme::Light) => Color32::from_rgb(0x03, 0x69, 0xa1),
            (Self::Passenger, ResolvedTheme::Light) => Color32::from_rgb(0x15, 0x80, 0x3d),
            (Self::Fishing, ResolvedTheme::Light) => Color32::from_rgb(0xa1, 0x62, 0x07),
            (Self::Tug, ResolvedTheme::Light) => Color32::from_rgb(0x7e, 0x22, 0xce),
            (Self::Pleasure, ResolvedTheme::Light) => Color32::from_rgb(0xbe, 0x12, 0x3c),
            (Self::Other, ResolvedTheme::Light) => Color32::from_rgb(0x47, 0x55, 0x69),
            (Self::Tanker, ResolvedTheme::Dark) => Color32::from_rgb(0xff, 0x6b, 0x35),
            (Self::Cargo, ResolvedTheme::Dark) => Color32::from_rgb(0x00, 0xe5, 0xff),
            (Self::Passenger, ResolvedTheme::Dark) => Color32::from_rgb(0x4a, 0xde, 0x80),
            (Self::Fishing, ResolvedTheme::Dark) => Color32::from_rgb(0xfa, 0xcc, 0x15),
            (Self::Tug, ResolvedTheme::Dark) => Color32::from_rgb(0xc0, 0x84, 0xfc),
            (Self::Pleasure, ResolvedTheme::Dark) => Color32::from_rgb(0xf4, 0x3f, 0x5e),
            (Self::Other, ResolvedTheme::Dark) => Color32::from_rgb(0x94, 0xa3, 0xb8),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Vessel {
    pub mmsi: u64,
    pub lat: f64,
    pub lon: f64,
    pub position_at_ms: i64,
    pub position_time_source: String,
    pub name: Option<String>,
    pub call_sign: Option<String>,
    pub destination: Option<String>,
    pub imo: Option<u64>,
    pub sog: Option<f64>,
    pub cog: Option<f64>,
    pub heading: Option<u16>,
    pub nav_status: Option<u16>,
    pub type_code: Option<u16>,
    pub length_m: Option<u16>,
    pub beam_m: Option<u16>,
    pub draught_m: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MaritimeSnapshot {
    pub status: String,
    pub coverage: Vec<[f64; 4]>,
    pub generated_at_ms: i64,
    pub stale_after_ms: i64,
    pub expires_after_ms: i64,
    pub vessels: Vec<Vessel>,
}

fn json_finite(v: &Value, min: f64, max: f64) -> Option<f64> {
    let n = v.as_f64()?;
    (n.is_finite() && n >= min && n <= max).then_some(n)
}

fn json_int_u64(v: &Value, min: u64, max: u64) -> Option<u64> {
    let n = v.as_u64()?;
    (n >= min && n <= max).then_some(n)
}

fn clean_ais_text(v: Option<&Value>, max_len: usize) -> Option<String> {
    let s = v?.as_str()?.trim();
    if s.is_empty() || s.len() > max_len || s.chars().any(|c| c.is_control()) {
        return None;
    }
    Some(s.to_string())
}

pub fn parse_maritime_snapshot(input: &Value) -> Result<MaritimeSnapshot, String> {
    let obj = input
        .as_object()
        .ok_or_else(|| "Invalid AIS snapshot".to_string())?;
    if obj.get("version").and_then(Value::as_u64) != Some(1)
        || obj.get("source").and_then(Value::as_str) != Some("AIS Stream")
    {
        return Err("Invalid AIS snapshot".to_string());
    }
    let status = obj
        .get("status")
        .and_then(Value::as_str)
        .filter(|s| matches!(*s, "connecting" | "connected" | "reconnecting"))
        .ok_or_else(|| "Invalid AIS status".to_string())?
        .to_string();

    let generated_at_ms = obj
        .get("generated_at_ms")
        .and_then(Value::as_i64)
        .filter(|v| *v > 0)
        .ok_or_else(|| "Invalid AIS timestamp".to_string())?;
    let stale_after_ms = obj
        .get("stale_after_ms")
        .and_then(Value::as_i64)
        .filter(|v| *v >= 1 && *v <= 30 * 60_000)
        .ok_or_else(|| "Invalid AIS stale window".to_string())?;
    let expires_after_ms = obj
        .get("expires_after_ms")
        .and_then(Value::as_i64)
        .filter(|v| *v > stale_after_ms && *v <= 30 * 60_000)
        .ok_or_else(|| "Invalid AIS expiry window".to_string())?;

    let mut coverage = Vec::new();
    if let Some(cov_arr) = obj.get("coverage").and_then(Value::as_array) {
        for entry in cov_arr.iter().take(8) {
            if let Some(arr) = entry.as_array() {
                if arr.len() == 4 {
                    if let (Some(w), Some(s), Some(e), Some(n)) = (
                        json_finite(&arr[0], -180.0, 180.0),
                        json_finite(&arr[1], -85.0, 85.0),
                        json_finite(&arr[2], -180.0, 180.0),
                        json_finite(&arr[3], -85.0, 85.0),
                    ) {
                        if e > w && n > s {
                            coverage.push([w, s, e, n]);
                        }
                    }
                }
            }
        }
    }
    if coverage.is_empty() {
        coverage.push([-180.0, -85.0, 180.0, 85.0]);
    }

    let raw_vessels = obj
        .get("vessels")
        .and_then(Value::as_array)
        .ok_or_else(|| "Invalid AIS vessels list".to_string())?;

    let mut by_mmsi: HashMap<u64, Vessel> = HashMap::with_capacity(raw_vessels.len().min(2000));
    for entry in raw_vessels.iter().take(5000) {
        let Some(v) = entry.as_object() else {
            continue;
        };
        let Some(mmsi) = v.get("mmsi").and_then(|x| json_int_u64(x, 100_000_000, 999_999_999)) else {
            continue;
        };
        let Some(lat) = v.get("lat").and_then(|x| json_finite(x, -85.0, 85.0)) else {
            continue;
        };
        let Some(lon) = v.get("lon").and_then(|x| json_finite(x, -180.0, 180.0)) else {
            continue;
        };
        let Some(at) = v
            .get("position_at_ms")
            .and_then(Value::as_i64)
            .filter(|t| *t >= 1 && *t <= generated_at_ms && generated_at_ms - *t < expires_after_ms)
        else {
            continue;
        };
        let time_src = v
            .get("position_time_source")
            .and_then(Value::as_str)
            .filter(|s| matches!(*s, "received" | "provider"))
            .unwrap_or("received")
            .to_string();

        by_mmsi.insert(
            mmsi,
            Vessel {
                mmsi,
                lat,
                lon,
                position_at_ms: at,
                position_time_source: time_src,
                name: clean_ais_text(v.get("name"), 24),
                call_sign: clean_ais_text(v.get("call_sign"), 12),
                destination: clean_ais_text(v.get("destination"), 28),
                imo: v.get("imo").and_then(|x| json_int_u64(x, 1_000_000, 9_999_999)),
                sog: v.get("sog").and_then(|x| json_finite(x, 0.0, 102.2)),
                cog: v.get("cog").and_then(|x| json_finite(x, 0.0, 359.9)),
                heading: v.get("heading").and_then(|x| json_int_u64(x, 0, 359)).map(|n| n as u16),
                nav_status: v.get("nav_status").and_then(|x| json_int_u64(x, 0, 14)).map(|n| n as u16),
                type_code: v.get("type_code").and_then(|x| json_int_u64(x, 1, 99)).map(|n| n as u16),
                length_m: v.get("length_m").and_then(|x| json_int_u64(x, 1, 1022)).map(|n| n as u16),
                beam_m: v.get("beam_m").and_then(|x| json_int_u64(x, 1, 126)).map(|n| n as u16),
                draught_m: v.get("draught_m").and_then(|x| json_finite(x, 0.1, 25.5)),
            },
        );
    }

    let mut vessels: Vec<Vessel> = by_mmsi.into_values().collect();
    vessels.sort_by(|a, b| {
        b.position_at_ms
            .cmp(&a.position_at_ms)
            .then_with(|| a.mmsi.cmp(&b.mmsi))
    });

    Ok(MaritimeSnapshot {
        status,
        coverage,
        generated_at_ms,
        stale_after_ms,
        expires_after_ms,
        vessels,
    })
}

pub fn decode_flights_snapshot(input: &Value) -> Vec<Flight> {
    let Some(arr) = input.get("flights").and_then(Value::as_array) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|v| serde_json::from_value::<Flight>(v.clone()).ok())
        .filter(|f| {
            f.lon.is_finite()
                && f.lat.is_finite()
                && (-180.0..=180.0).contains(&f.lon)
                && (-85.0..=85.0).contains(&f.lat)
        })
        .collect()
}

fn vessel_type_label(code: Option<u16>) -> String {
    let Some(c) = code else {
        return "Not reported".to_string();
    };
    let desc = match c {
        30 => "Fishing",
        31 => "Towing",
        32 => "Large towing",
        33 => "Dredging / underwater",
        34 => "Diving operations",
        35 => "Military operations",
        36 => "Sailing",
        37 => "Pleasure craft",
        50 => "Pilot vessel",
        51 => "Search and rescue",
        52 => "Tug",
        53 => "Port tender",
        54 => "Anti-pollution",
        55 => "Law enforcement",
        58 => "Medical transport",
        59 => "Noncombatant ship",
        _ => match c / 10 {
            2 => "Wing-in-ground craft",
            4 => "High-speed craft",
            6 => "Passenger",
            7 => "Cargo",
            8 => "Tanker",
            9 => "Other",
            _ => "Unclassified",
        },
    };
    format!("{desc} ({c})")
}

fn nav_status_label(code: Option<u16>) -> String {
    let Some(c) = code else {
        return "Not reported".to_string();
    };
    match c {
        0 => "Under way using engine".to_string(),
        1 => "At anchor".to_string(),
        2 => "Not under command".to_string(),
        3 => "Restricted maneuverability".to_string(),
        4 => "Constrained by draught".to_string(),
        5 => "Moored".to_string(),
        6 => "Aground".to_string(),
        7 => "Fishing".to_string(),
        8 => "Under sail".to_string(),
        other => format!("AIS code {other}"),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct MapCamera {
    pub center_lon: f64,
    pub center_lat: f64,
    pub zoom: f64,
}

impl Default for MapCamera {
    fn default() -> Self {
        Self {
            center_lon: 15.0,
            center_lat: 16.0,
            zoom: 1.15,
        }
    }
}

fn mercator_norm_x(lon: f64) -> f64 {
    (lon.clamp(-180.0, 180.0) + 180.0) / 360.0
}

fn mercator_norm_y(lat: f64) -> f64 {
    let cl = lat.clamp(-84.5, 84.5).to_radians();
    let sin = cl.sin();
    0.5 - ((1.0 + sin) / (1.0 - sin)).ln() / (4.0 * std::f64::consts::PI)
}

fn inv_mercator_y(ny: f64) -> f64 {
    let n = std::f64::consts::PI * (1.0 - 2.0 * ny.clamp(0.005, 0.995));
    n.sinh().atan().to_degrees().clamp(-84.5, 84.5)
}

fn lon_lat_to_screen(rect: Rect, cam: &MapCamera, lon: f64, lat: f64) -> Pos2 {
    let world_px = (rect.width().max(1.0) as f64) * cam.zoom;
    let cx = mercator_norm_x(cam.center_lon);
    let cy = mercator_norm_y(cam.center_lat);
    let x = rect.center().x + ((mercator_norm_x(lon) - cx) * world_px) as f32;
    let y = rect.center().y + ((mercator_norm_y(lat) - cy) * world_px) as f32;
    Pos2::new(x, y)
}

fn screen_to_lon_lat(rect: Rect, cam: &MapCamera, pos: Pos2) -> (f64, f64) {
    let world_px = (rect.width().max(1.0) as f64) * cam.zoom;
    let cx = mercator_norm_x(cam.center_lon);
    let cy = mercator_norm_y(cam.center_lat);
    let nx = cx + ((pos.x - rect.center().x) as f64) / world_px;
    let ny = cy + ((pos.y - rect.center().y) as f64) / world_px;
    let lon = (nx * 360.0 - 180.0).clamp(-180.0, 180.0);
    let lat = inv_mercator_y(ny);
    (lon, lat)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MapTileKey {
    pub dark: bool,
    pub labels: bool,
    pub z: u8,
    pub x: u32,
    pub y: u32,
}

impl MapTileKey {
    pub fn tile_url(self) -> String {
        let style = match (self.dark, self.labels) {
            (true, false) => "World_Dark_Gray_Base",
            (false, false) => "World_Light_Gray_Base",
            (true, true) => "World_Dark_Gray_Reference",
            (false, true) => "World_Light_Gray_Reference",
        };
        format!(
            "https://services.arcgisonline.com/ArcGIS/rest/services/Canvas/{style}/MapServer/tile/{}/{}/{}",
            self.z, self.y, self.x
        )
    }

    pub fn cache_rel_path(self) -> String {
        let dir = if self.dark { "dark" } else { "light" };
        if self.labels {
            format!("esri-v1/{dir}-ref/{}_{}_{}.png", self.z, self.y, self.x)
        } else {
            format!("esri-v1/{dir}/{}_{}_{}.jpg", self.z, self.y, self.x)
        }
    }
}

const MAX_MAP_TILE_CACHE: usize = 192;
const TILE_RETRY_BACKOFF: Duration = Duration::from_secs(60);

#[derive(Default)]
pub struct MapTileCache {
    textures: HashMap<MapTileKey, egui::TextureHandle>,
    lru: VecDeque<MapTileKey>,
    in_flight: HashSet<MapTileKey>,
    pending: VecDeque<MapTileKey>,
    failed: HashMap<MapTileKey, Instant>,
}

impl MapTileCache {
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.textures.len()
    }

    pub fn get(&mut self, key: &MapTileKey) -> Option<&egui::TextureHandle> {
        if self.textures.contains_key(key) {
            self.lru.retain(|k| k != key);
            self.lru.push_back(*key);
            return self.textures.get(key);
        }
        None
    }

    pub fn queue_if_needed(&mut self, key: MapTileKey) {
        if self.textures.contains_key(&key)
            || self.in_flight.contains(&key)
            || self.pending.contains(&key)
        {
            return;
        }
        if let Some(failed_at) = self.failed.get(&key) {
            if failed_at.elapsed() < TILE_RETRY_BACKOFF {
                return;
            }
        }
        self.pending.push_back(key);
    }

    pub fn drain_pending_requests(&mut self, max_concurrent: usize) -> Vec<MapTileKey> {
        let mut out = Vec::new();
        while self.in_flight.len() < max_concurrent {
            let Some(key) = self.pending.pop_front() else {
                break;
            };
            if self.textures.contains_key(&key) || !self.in_flight.insert(key) {
                continue;
            }
            out.push(key);
        }
        out
    }

    pub fn insert_decoded(
        &mut self,
        ctx: &egui::Context,
        key: MapTileKey,
        image: egui::ColorImage,
    ) {
        self.in_flight.remove(&key);
        self.failed.remove(&key);
        let name = format!("orca-map-tile-{}", key.cache_rel_path());
        let handle = ctx.load_texture(name, image, egui::TextureOptions::LINEAR);
        self.textures.insert(key, handle);
        self.lru.retain(|k| k != &key);
        self.lru.push_back(key);
        while self.textures.len() > MAX_MAP_TILE_CACHE {
            let Some(evict) = self.lru.pop_front() else {
                break;
            };
            self.textures.remove(&evict);
        }
    }

    pub fn mark_failed(&mut self, key: MapTileKey) {
        self.in_flight.remove(&key);
        self.failed.insert(key, Instant::now());
    }
}

pub fn compute_visible_tiles(
    map_rect: Rect,
    cam: &MapCamera,
    dark: bool,
    labels: bool,
) -> Vec<(MapTileKey, Rect)> {
    let world_px = (map_rect.width().max(1.0) as f64) * cam.zoom.max(1.0);
    let z = (world_px / 256.0).log2().round().clamp(1.0, 9.0) as u8;
    let n = 1u32 << z;
    let nf = n as f64;
    let n_i64 = n as i64;
    let cx = mercator_norm_x(cam.center_lon);
    let cy = mercator_norm_y(cam.center_lat);

    let nx_min = cx + ((map_rect.left() - map_rect.center().x) as f64) / world_px;
    let nx_max = cx + ((map_rect.right() - map_rect.center().x) as f64) / world_px;
    let ny_min = cy + ((map_rect.top() - map_rect.center().y) as f64) / world_px;
    let ny_max = cy + ((map_rect.bottom() - map_rect.center().y) as f64) / world_px;

    let min_tx = (nx_min * nf).floor() as i64;
    let max_tx = (nx_max * nf).floor() as i64;
    let min_ty = ((ny_min * nf).floor() as i64).clamp(0, n_i64 - 1);
    let max_ty = ((ny_max * nf).floor() as i64).clamp(0, n_i64 - 1);

    let mut tiles = Vec::new();
    let max_span = (max_tx - min_tx + 1).min(n_i64);
    for offset_x in 0..max_span {
        let tx = min_tx + offset_x;
        let wrapped_x = tx.rem_euclid(n_i64) as u32;
        let sx0 = map_rect.center().x + ((tx as f64 / nf - cx) * world_px) as f32;
        let sx1 = map_rect.center().x + (((tx + 1) as f64 / nf - cx) * world_px) as f32;
        for ty in min_ty..=max_ty {
            let sy0 = map_rect.center().y + ((ty as f64 / nf - cy) * world_px) as f32;
            let sy1 = map_rect.center().y + (((ty + 1) as f64 / nf - cy) * world_px) as f32;
            let rect = Rect::from_min_max(Pos2::new(sx0, sy0), Pos2::new(sx1, sy1));
            tiles.push((
                MapTileKey {
                    dark,
                    labels,
                    z,
                    x: wrapped_x,
                    y: ty as u32,
                },
                rect,
            ));
        }
    }
    tiles
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GlobalMapLayers {
    pub vessels: bool,
    pub flights: bool,
    pub chokepoints: bool,
    pub lanes: bool,
    pub macro_overlay: bool,
    pub basemap_tiles: bool,
    pub label_tiles: bool,
}

impl Default for GlobalMapLayers {
    fn default() -> Self {
        Self {
            vessels: true,
            flights: true,
            chokepoints: true,
            lanes: true,
            macro_overlay: false,
            basemap_tiles: true,
            label_tiles: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GeointSelection {
    Vessel(u64),
    Flight(String),
    Chokepoint(&'static str),
    Country { id: String, name: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum AisFeedStatus {
    #[default]
    Idle,
    Polling,
    Disabled,
    Unavailable(String),
}

impl AisFeedStatus {
    pub fn label(&self) -> String {
        match self {
            Self::Idle => "READY".to_string(),
            Self::Polling => "POLLING".to_string(),
            Self::Disabled => "DISABLED".to_string(),
            Self::Unavailable(_) => "UNAVAILABLE".to_string(),
        }
    }
}

pub struct GlobalMapState {
    pub camera: MapCamera,
    pub layers: GlobalMapLayers,
    pub tile_cache: MapTileCache,
    pub macro_metric: MacroMetric,
    pub vessel_category: Option<VesselCategory>,
    pub underway_only: bool,
    pub hide_stale: bool,
    pub query: String,
    pub vessel_limit: usize,
    pub selected: Option<GeointSelection>,
    pub narrow_show_inspector: bool,
    pub ais_status: AisFeedStatus,
    pub maritime: Option<MaritimeSnapshot>,
    pub maritime_received_at: Option<Instant>,
    pub flights: Vec<Flight>,
    pub flights_error: Option<String>,
    pub maritime_syncing: bool,
    pub flights_syncing: bool,
    pub last_maritime_poll: Option<Instant>,
    pub last_flights_poll: Option<Instant>,
}

impl Default for GlobalMapState {
    fn default() -> Self {
        Self {
            camera: MapCamera::default(),
            layers: GlobalMapLayers::default(),
            tile_cache: MapTileCache::default(),
            macro_metric: MacroMetric::default(),
            vessel_category: None,
            underway_only: false,
            hide_stale: false,
            query: String::new(),
            vessel_limit: 60,
            selected: None,
            narrow_show_inspector: false,
            ais_status: AisFeedStatus::Idle,
            maritime: None,
            maritime_received_at: None,
            flights: Vec::new(),
            flights_error: None,
            maritime_syncing: false,
            flights_syncing: false,
            last_maritime_poll: None,
            last_flights_poll: None,
        }
    }
}

impl GlobalMapState {
    pub fn on_maritime_loaded(&mut self, result: Result<Value, String>) {
        self.maritime_syncing = false;
        match result {
            Ok(payload) => match parse_maritime_snapshot(&payload) {
                Ok(snapshot) => {
                    self.maritime = Some(snapshot);
                    self.maritime_received_at = Some(Instant::now());
                    self.ais_status = AisFeedStatus::Polling;
                }
                Err(err) => {
                    self.ais_status = AisFeedStatus::Unavailable(err);
                }
            },
            Err(err) => {
                if err.contains("Sign in") {
                    self.ais_status = AisFeedStatus::Disabled;
                } else {
                    self.ais_status = AisFeedStatus::Unavailable(err);
                }
            }
        }
    }

    pub fn on_flights_loaded(&mut self, result: Result<Value, String>) {
        self.flights_syncing = false;
        match result {
            Ok(payload) => {
                self.flights = decode_flights_snapshot(&payload);
                self.flights_error = None;
            }
            Err(err) => {
                self.flights_error = Some(err);
            }
        }
    }

    fn is_vessel_stale(&self, v: &Vessel) -> bool {
        let Some(snap) = self.maritime.as_ref() else {
            return false;
        };
        let elapsed_ms = self
            .maritime_received_at
            .map(|t| t.elapsed().as_millis() as i64)
            .unwrap_or(0);
        snap.generated_at_ms.saturating_sub(v.position_at_ms) + elapsed_ms >= snap.stale_after_ms
    }

    pub fn filtered_vessels(&self) -> Vec<&Vessel> {
        let Some(snap) = self.maritime.as_ref() else {
            return Vec::new();
        };
        let q = self.query.trim().to_ascii_lowercase();
        snap.vessels
            .iter()
            .filter(|v| {
                if self.hide_stale && self.is_vessel_stale(v) {
                    return false;
                }
                if self.underway_only
                    && (v.sog.is_none_or(|s| s < 1.0)
                        || matches!(v.nav_status, Some(5) | Some(6)))
                {
                    return false;
                }
                if let Some(cat) = self.vessel_category {
                    if VesselCategory::from_type_code(v.type_code) != cat {
                        return false;
                    }
                }
                if q.is_empty() {
                    return true;
                }
                let mmsi_str = v.mmsi.to_string();
                let imo_str = v.imo.map(|n| n.to_string()).unwrap_or_default();
                mmsi_str.contains(&q)
                    || imo_str.contains(&q)
                    || v.name
                        .as_deref()
                        .is_some_and(|n| n.to_ascii_lowercase().contains(&q))
                    || v.call_sign
                        .as_deref()
                        .is_some_and(|c| c.to_ascii_lowercase().contains(&q))
            })
            .collect()
    }

    pub fn focus_point(&mut self, lon: f64, lat: f64, min_zoom: f64) {
        self.camera.center_lon = lon.clamp(-180.0, 180.0);
        self.camera.center_lat = lat.clamp(-82.0, 82.0);
        if self.camera.zoom < min_zoom {
            self.camera.zoom = min_zoom;
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlobalMapAction {
    RefreshAll,
}

fn map_btn(theme: &OrcaTheme, label: &str, active: bool) -> Button<'static> {
    let fg = if active {
        theme.on_accent()
    } else {
        theme.text_2()
    };
    let fill = if active { theme.accent() } else { theme.bar_2() };
    let stroke = if active {
        theme.accent()
    } else {
        theme.line()
    };
    Button::new(RichText::new(label).size(9.5).monospace().color(fg))
        .fill(fill)
        .stroke(Stroke::new(1.0, stroke))
        .corner_radius(CornerRadius::same(2))
        .min_size(vec2(26.0, 20.0))
}

#[derive(Clone)]
enum HoveredGeoEntity {
    Chokepoint(&'static ChokePoint),
    Vessel(u64),
    Flight(String),
    Lane(&'static ShippingLane),
    Country(&'static WorldCountry),
}

fn point_to_segment_dist_sq(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let len_sq = ab.length_sq();
    if len_sq <= f32::EPSILON {
        return p.distance_sq(a);
    }
    let t = ((p - a).dot(ab) / len_sq).clamp(0.0, 1.0);
    p.distance_sq(a + ab * t)
}

pub fn render_global_map_view(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    state: &mut GlobalMapState,
) -> Option<GlobalMapAction> {
    let mut action = None;
    let filtered_vessels: Vec<Vessel> = state.filtered_vessels().into_iter().cloned().collect();
    let avail_w = ui.available_width().floor().max(260.0);
    let is_split = avail_w >= 880.0;

    // Top Geospatial Control Strip
    let hdr_bg = theme.bar();
    Frame::NONE
        .fill(hdr_bg)
        .stroke(Stroke::new(1.0, theme.line()))
        .corner_radius(CornerRadius::same(2))
        .inner_margin(Margin::symmetric(8, 5))
        .show(ui, |ui| {
            let strip_w = ui.available_width().max(200.0);
            ui.set_width(strip_w);
            ui.set_max_width(strip_w);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                Frame::NONE
                    .fill(theme.code_bg())
                    .corner_radius(CornerRadius::same(2))
                    .inner_margin(Margin::symmetric(5, 1))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new("MAP")
                                .size(10.0)
                                .strong()
                                .monospace()
                                .color(theme.accent()),
                        );
                    });
                ui.label(
                    RichText::new("GLOBAL GEOPOLITICAL & LOGISTICS RADAR")
                        .size(11.0)
                        .strong()
                        .monospace()
                        .color(theme.text()),
                );

                let vessel_lbl = format!(
                    "{} VESSELS ({})",
                    if state.layers.vessels { "✓" } else { "○" },
                    filtered_vessels.len()
                );
                if ui
                    .add(map_btn(theme, &vessel_lbl, state.layers.vessels))
                    .clicked()
                {
                    state.layers.vessels = !state.layers.vessels;
                }

                let flight_lbl = format!(
                    "{} FLIGHTS ({})",
                    if state.layers.flights { "✓" } else { "○" },
                    state.flights.len()
                );
                if ui
                    .add(map_btn(theme, &flight_lbl, state.layers.flights))
                    .clicked()
                {
                    state.layers.flights = !state.layers.flights;
                }

                let cp_lbl = format!(
                    "{} CHOKEPOINTS ({})",
                    if state.layers.chokepoints { "✓" } else { "○" },
                    CHOKEPOINTS.len()
                );
                if ui
                    .add(map_btn(theme, &cp_lbl, state.layers.chokepoints))
                    .clicked()
                {
                    state.layers.chokepoints = !state.layers.chokepoints;
                }

                let lane_lbl = format!(
                    "{} SEA LANES",
                    if state.layers.lanes { "✓" } else { "○" }
                );
                if ui.add(map_btn(theme, &lane_lbl, state.layers.lanes)).clicked() {
                    state.layers.lanes = !state.layers.lanes;
                }

                let macro_lbl = format!(
                    "{} MACRO OVERLAY",
                    if state.layers.macro_overlay {
                        "✓"
                    } else {
                        "○"
                    }
                );
                if ui
                    .add(map_btn(theme, &macro_lbl, state.layers.macro_overlay))
                    .clicked()
                {
                    state.layers.macro_overlay = !state.layers.macro_overlay;
                }

                let tiles_lbl = format!(
                    "{} TILES",
                    if state.layers.basemap_tiles {
                        "✓"
                    } else {
                        "○"
                    }
                );
                if ui
                    .add(map_btn(theme, &tiles_lbl, state.layers.basemap_tiles))
                    .on_hover_text("Toggle Esri ArcGIS raster basemap tiles with local disk cache")
                    .clicked()
                {
                    state.layers.basemap_tiles = !state.layers.basemap_tiles;
                }

                let labels_lbl = format!(
                    "{} LABELS",
                    if state.layers.label_tiles {
                        "✓"
                    } else {
                        "○"
                    }
                );
                if ui
                    .add_enabled(
                        state.layers.basemap_tiles,
                        map_btn(theme, &labels_lbl, state.layers.label_tiles),
                    )
                    .on_hover_text("Toggle Esri country & city name overlay tiles")
                    .clicked()
                {
                    state.layers.label_tiles = !state.layers.label_tiles;
                }

                if !is_split {
                    let toggle_lbl = if state.narrow_show_inspector {
                        "VIEW: MAP"
                    } else {
                        "VIEW: INSPECTOR"
                    };
                    if ui
                        .add(map_btn(theme, toggle_lbl, state.narrow_show_inspector))
                        .clicked()
                    {
                        state.narrow_show_inspector = !state.narrow_show_inspector;
                    }
                }

                let refreshing = state.maritime_syncing || state.flights_syncing;
                if ui
                    .add_enabled(
                        !refreshing,
                        map_btn(theme, if refreshing { "SYNC…" } else { "↻ SYNC" }, false),
                    )
                    .on_hover_text("Refresh Vessels & ADS-B Flights")
                    .clicked()
                {
                    action = Some(GlobalMapAction::RefreshAll);
                }

                let ais_col = match state.ais_status {
                    AisFeedStatus::Polling => theme.up(),
                    AisFeedStatus::Idle => theme.muted(),
                    AisFeedStatus::Disabled | AisFeedStatus::Unavailable(_) => theme.warn(),
                };
                ui.label(
                    RichText::new(format!("AIS: {}", state.ais_status.label()))
                        .size(9.5)
                        .strong()
                        .monospace()
                        .color(ais_col),
                );
            });

            // Secondary filter strip: Macro metric selector OR Vessel filters
            if state.layers.macro_overlay {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(4.0, 3.0);
                    ui.label(
                        RichText::new("CHOROPLETH:")
                            .size(9.5)
                            .monospace()
                            .color(theme.muted()),
                    );
                    for metric in MacroMetric::ALL {
                        let on = state.macro_metric == metric;
                        if ui
                            .add(map_btn(theme, metric.short_label(), on))
                            .on_hover_text(metric.description())
                            .clicked()
                        {
                            state.macro_metric = metric;
                        }
                    }
                });
            } else if state.layers.vessels {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(4.0, 3.0);
                    for choice in VesselCategory::FILTER_CHOICES {
                        let active = state.vessel_category == choice;
                        let lbl = choice.map(VesselCategory::label).unwrap_or("ALL");
                        if ui.add(map_btn(theme, lbl, active)).clicked() {
                            state.vessel_category = choice;
                        }
                    }
                    ui.add_space(6.0);
                    if ui
                        .add(map_btn(
                            theme,
                            if state.underway_only {
                                "✓ UNDERWAY"
                            } else {
                                "○ UNDERWAY"
                            },
                            state.underway_only,
                        ))
                        .on_hover_text("Moving vessels (SOG >= 1 kn, excludes docked/aground)")
                        .clicked()
                    {
                        state.underway_only = !state.underway_only;
                    }
                    if ui
                        .add(map_btn(
                            theme,
                            if state.hide_stale {
                                "✓ ACTIVE ONLY"
                            } else {
                                "○ ACTIVE ONLY"
                            },
                            state.hide_stale,
                        ))
                        .clicked()
                    {
                        state.hide_stale = !state.hide_stale;
                    }
                });
            }
        });

    ui.add_space(6.0);

    // Main Map + Inspector Grid
    let body_w = ui.available_width().floor().max(260.0);
    let body_h = ui.available_height().floor().max(280.0);

    if is_split {
        let gap = 8.0;
        let inspector_w = 310.0_f32.min((body_w * 0.34).floor()).max(260.0);
        let map_w = (body_w - gap - inspector_w).max(240.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            render_map_canvas(ui, theme, state, &filtered_vessels, map_w, body_h);
            render_inspector_panel(ui, theme, state, &filtered_vessels, inspector_w, body_h);
        });
    } else if state.narrow_show_inspector {
        render_inspector_panel(ui, theme, state, &filtered_vessels, body_w, body_h);
    } else {
        render_map_canvas(ui, theme, state, &filtered_vessels, body_w, body_h);
    }

    action
}

impl MacroMetric {
    const fn description(self) -> &'static str {
        match self {
            Self::Inflation => "Year-over-year percentage change in national Consumer Price Index",
            Self::PolicyRate => "Benchmark lending / policy rate set by national monetary authorities",
            Self::GdpGrowth => "Annualized real economic expansion rate adjusted for inflation",
            Self::DebtToGdp => "Gross sovereign debt as percentage of national GDP",
            Self::Unemployment => "Percentage of civilian labor force actively seeking employment",
        }
    }
}

fn render_map_canvas(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    state: &mut GlobalMapState,
    filtered_vessels: &[Vessel],
    width: f32,
    height: f32,
) {
    let w = width.max(200.0);
    let h = height.max(220.0);
    let (map_rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    let resolved = theme.resolved();
    let is_light = resolved == ResolvedTheme::Light;

    let sea_bg = if is_light {
        Color32::from_rgb(0xdb, 0xe7, 0xee)
    } else {
        Color32::from_rgb(0x0c, 0x20, 0x29)
    };
    let land_default = if is_light {
        Color32::from_rgb(0xf2, 0xef, 0xe9)
    } else {
        Color32::from_rgb(0x1b, 0x25, 0x2c)
    };
    let border_default = if is_light {
        Color32::from_rgb(0xbf, 0xb8, 0xac)
    } else {
        Color32::from_rgb(0x33, 0x45, 0x52)
    };
    let grid_col = if is_light {
        Color32::from_rgba_unmultiplied(0x64, 0x74, 0x8b, 42)
    } else {
        Color32::from_rgba_unmultiplied(0x38, 0xbd, 0xf8, 22)
    };

    let controls_size = vec2(98.0, 26.0);
    let controls_rect = Rect::from_min_size(
        Pos2::new(
            map_rect.right() - controls_size.x - 10.0,
            map_rect.bottom() - controls_size.y - 10.0,
        ),
        controls_size,
    );
    let pointer_pos = ui.input(|i| i.pointer.hover_pos());
    let over_controls = pointer_pos.is_some_and(|p| controls_rect.contains(p));

    let canvas_resp = ui.interact(
        map_rect,
        Id::unique("orca_global_map_canvas"),
        if over_controls {
            Sense::hover()
        } else {
            Sense::click_and_drag()
        },
    );

    if !over_controls {
        if canvas_resp.dragged_by(egui::PointerButton::Primary) {
            let delta = canvas_resp.drag_delta();
            if delta.length_sq() > 0.0 {
                let world_px = (map_rect.width().max(1.0) as f64) * state.camera.zoom;
                state.camera.center_lon =
                    (state.camera.center_lon - (delta.x as f64) * 360.0 / world_px)
                        .clamp(-179.9, 179.9);
                let next_ny = mercator_norm_y(state.camera.center_lat) - (delta.y as f64) / world_px;
                state.camera.center_lat = inv_mercator_y(next_ny);
            }
        }
        if canvas_resp.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll.abs() > 0.1 {
                let factor = (1.0 + (scroll as f64) * 0.0028).clamp(0.65, 1.55);
                let anchor = pointer_pos.unwrap_or(map_rect.center());
                let (anchor_lon, anchor_lat) = screen_to_lon_lat(map_rect, &state.camera, anchor);
                state.camera.zoom = (state.camera.zoom * factor).clamp(1.0, 28.0);
                // Re-anchor pointer coordinate under cursor after zoom change
                let new_world_px = (map_rect.width().max(1.0) as f64) * state.camera.zoom;
                let dx_px = (anchor.x - map_rect.center().x) as f64;
                let dy_px = (anchor.y - map_rect.center().y) as f64;
                state.camera.center_lon =
                    (anchor_lon - (dx_px * 360.0) / new_world_px).clamp(-179.9, 179.9);
                let new_cy = mercator_norm_y(anchor_lat) - dy_px / new_world_px;
                state.camera.center_lat = inv_mercator_y(new_cy);
            }
            crate::shell::consume_scroll_if_hovered(ui, map_rect);
        }
        if canvas_resp.double_clicked_by(egui::PointerButton::Primary) {
            if let Some(pos) = canvas_resp.interact_pointer_pos() {
                let (lon, lat) = screen_to_lon_lat(map_rect, &state.camera, pos);
                let next_zoom = (state.camera.zoom * 1.8).clamp(1.0, 28.0);
                state.focus_point(lon, lat, next_zoom);
            }
        }
    }

    // Hover entity detection
    let wrap_threshold = map_rect.width() * 0.45;
    let mut hovered_entity: Option<HoveredGeoEntity> = None;
    if let Some(pos) = pointer_pos.filter(|p| map_rect.contains(*p) && !over_controls) {
        if state.layers.chokepoints {
            let mut best = (f32::MAX, None);
            for cp in CHOKEPOINTS {
                let sp = lon_lat_to_screen(map_rect, &state.camera, cp.lon, cp.lat);
                let d2 = sp.distance_sq(pos);
                if d2 <= 16.0 * 16.0 && d2 < best.0 {
                    best = (d2, Some(cp));
                }
            }
            if let Some(cp) = best.1 {
                hovered_entity = Some(HoveredGeoEntity::Chokepoint(cp));
            }
        }

        if hovered_entity.is_none() && state.layers.vessels {
            let mut best = (f32::MAX, None);
            for v in filtered_vessels {
                let sp = lon_lat_to_screen(map_rect, &state.camera, v.lon, v.lat);
                let d2 = sp.distance_sq(pos);
                if d2 <= 11.0 * 11.0 && d2 < best.0 {
                    best = (d2, Some(v.mmsi));
                }
            }
            if let Some(mmsi) = best.1 {
                hovered_entity = Some(HoveredGeoEntity::Vessel(mmsi));
            }
        }

        if hovered_entity.is_none() && state.layers.flights {
            let mut best = (f32::MAX, None);
            for f in &state.flights {
                let sp = lon_lat_to_screen(map_rect, &state.camera, f.lon, f.lat);
                let d2 = sp.distance_sq(pos);
                if d2 <= 10.0 * 10.0 && d2 < best.0 {
                    best = (d2, Some(f.icao24.clone()));
                }
            }
            if let Some(icao) = best.1 {
                hovered_entity = Some(HoveredGeoEntity::Flight(icao));
            }
        }

        if hovered_entity.is_none() && state.layers.lanes {
            let mut best = (f32::MAX, None);
            for lane in SHIPPING_LANES {
                let mut prev_pt: Option<Pos2> = None;
                for &(lon, lat) in lane.coordinates {
                    let pt = lon_lat_to_screen(map_rect, &state.camera, lon, lat);
                    if let Some(prev) = prev_pt {
                        if (prev.x - pt.x).abs() < wrap_threshold {
                            let d2 = point_to_segment_dist_sq(pos, prev, pt);
                            if d2 <= 6.0 * 6.0 && d2 < best.0 {
                                best = (d2, Some(lane));
                            }
                        }
                    }
                    prev_pt = Some(pt);
                }
            }
            if let Some(lane) = best.1 {
                hovered_entity = Some(HoveredGeoEntity::Lane(lane));
            }
        }

        if hovered_entity.is_none() {
            let (lon, lat) = screen_to_lon_lat(map_rect, &state.camera, pos);
            if let Some(country) = find_country_at(lon, lat) {
                hovered_entity = Some(HoveredGeoEntity::Country(country));
            }
        }
    }

    if !over_controls && canvas_resp.clicked() {
        match &hovered_entity {
            Some(HoveredGeoEntity::Chokepoint(cp)) => {
                state.selected = Some(GeointSelection::Chokepoint(cp.id));
            }
            Some(HoveredGeoEntity::Vessel(mmsi)) => {
                state.selected = Some(GeointSelection::Vessel(*mmsi));
            }
            Some(HoveredGeoEntity::Flight(icao)) => {
                state.selected = Some(GeointSelection::Flight(icao.clone()));
            }
            Some(HoveredGeoEntity::Country(c)) => {
                state.selected = Some(GeointSelection::Country {
                    id: c.id.clone(),
                    name: c.name.clone(),
                });
            }
            Some(HoveredGeoEntity::Lane(_)) | None => {}
        }
    }

    // Paint Map Canvas (strictly clipped inside map_rect)
    let painter = ui.painter().with_clip_rect(map_rect);
    painter.rect_filled(map_rect, CornerRadius::same(2), sea_bg);

    let mut any_tile_painted = false;
    if state.layers.basemap_tiles {
        let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        for (tile_key, tile_rect) in
            compute_visible_tiles(map_rect, &state.camera, !is_light, false)
        {
            if let Some(tex) = state.tile_cache.get(&tile_key) {
                painter.image(tex.id(), tile_rect, uv, Color32::WHITE);
                any_tile_painted = true;
            } else {
                state.tile_cache.queue_if_needed(tile_key);
            }
        }
    }

    // 1. Graticule lines
    for lon_step in (-150..=150).step_by(30) {
        let p0 = lon_lat_to_screen(map_rect, &state.camera, lon_step as f64, 83.0);
        let p1 = lon_lat_to_screen(map_rect, &state.camera, lon_step as f64, -83.0);
        let stroke = if lon_step == 0 {
            Stroke::new(1.0, grid_col)
        } else {
            Stroke::new(0.6, grid_col)
        };
        painter.line_segment([p0, p1], stroke);
    }
    for lat_step in [-60, -30, 0, 30, 60] {
        let p0 = lon_lat_to_screen(map_rect, &state.camera, -180.0, lat_step as f64);
        let p1 = lon_lat_to_screen(map_rect, &state.camera, 180.0, lat_step as f64);
        let stroke = if lat_step == 0 {
            Stroke::new(1.0, theme.line_2())
        } else {
            Stroke::new(0.6, grid_col)
        };
        painter.line_segment([p0, p1], stroke);
    }

    // 2. Countries Mesh (GPU batched ear-clipped polygons)
    let world_px = (map_rect.width().max(1.0) as f64) * state.camera.zoom;
    let cam_nx = mercator_norm_x(state.camera.center_lon);
    let cam_ny = mercator_norm_y(state.camera.center_lat);
    let map_cx = map_rect.center().x as f64;
    let map_cy = map_rect.center().y as f64;

    let selected_country_id = match &state.selected {
        Some(GeointSelection::Country { id, .. }) => Some(id.as_str()),
        _ => None,
    };
    let hovered_country_id = match &hovered_entity {
        Some(HoveredGeoEntity::Country(c)) => Some(c.id.as_str()),
        _ => None,
    };

    let mut land_mesh = Mesh::default();
    let mut highlight_outlines: Vec<(Vec<Pos2>, Color32)> = Vec::new();
    let mut regular_outlines: Vec<Vec<Pos2>> = Vec::new();

    for country in world_countries() {
        let is_selected = selected_country_id == Some(country.id.as_str());
        let is_hovered = hovered_country_id == Some(country.id.as_str());
        let fill_color: Option<Color32> = if state.layers.macro_overlay {
            let base = state
                .macro_metric
                .color_for(country.macro_details.metric_value(state.macro_metric));
            let c = if is_selected {
                theme.accent()
            } else if is_hovered {
                Color32::from_rgb(
                    base.r().saturating_add(28),
                    base.g().saturating_add(28),
                    base.b().saturating_add(28),
                )
            } else {
                base
            };
            Some(if any_tile_painted {
                Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), 155)
            } else {
                c
            })
        } else if is_selected {
            let c = if is_light {
                Color32::from_rgb(0xe0, 0xec, 0xf5)
            } else {
                Color32::from_rgb(0x28, 0x3b, 0x49)
            };
            Some(if any_tile_painted {
                Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), 90)
            } else {
                c
            })
        } else if is_hovered {
            let c = if is_light {
                Color32::from_rgb(0xe6, 0xe9, 0xec)
            } else {
                Color32::from_rgb(0x22, 0x31, 0x3c)
            };
            Some(if any_tile_painted {
                Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), 72)
            } else {
                c
            })
        } else if any_tile_painted {
            None
        } else {
            Some(land_default)
        };

        for ring in &country.rings {
            // Coarse frustum cull via ring bbox
            let min_sx = map_cx + (mercator_norm_x(ring.bbox.0 as f64) - cam_nx) * world_px;
            let max_sx = map_cx + (mercator_norm_x(ring.bbox.2 as f64) - cam_nx) * world_px;
            let min_sy = map_cy + (mercator_norm_y(ring.bbox.3 as f64) - cam_ny) * world_px;
            let max_sy = map_cy + (mercator_norm_y(ring.bbox.1 as f64) - cam_ny) * world_px;
            if max_sx < map_rect.left() as f64 - 2.0
                || min_sx > map_rect.right() as f64 + 2.0
                || max_sy < map_rect.top() as f64 - 2.0
                || min_sy > map_rect.bottom() as f64 + 2.0
            {
                continue;
            }

            let base_v = land_mesh.vertices.len() as u32;
            let mut screen_pts = Vec::with_capacity(ring.points.len());
            for &(lon, lat) in &ring.points {
                let p = lon_lat_to_screen(map_rect, &state.camera, lon as f64, lat as f64);
                if let Some(fill) = fill_color {
                    land_mesh.colored_vertex(p, fill);
                }
                screen_pts.push(p);
            }
            if fill_color.is_some() {
                for &[a, b, c] in &ring.triangles {
                    land_mesh.add_triangle(base_v + a, base_v + b, base_v + c);
                }
            }

            if is_selected {
                highlight_outlines.push((screen_pts, theme.accent()));
            } else if is_hovered {
                highlight_outlines.push((screen_pts, theme.text_2()));
            } else {
                regular_outlines.push(screen_pts);
            }
        }
    }

    if !land_mesh.is_empty() {
        painter.add(egui::Shape::mesh(land_mesh));
    }

    let country_border_col = if state.layers.macro_overlay {
        if is_light {
            Color32::from_rgba_unmultiplied(0x02, 0x84, 0xc7, 170)
        } else {
            Color32::from_rgba_unmultiplied(0x38, 0xbd, 0xf8, 120)
        }
    } else {
        border_default
    };
    let border_stroke = Stroke::new(0.75, country_border_col);
    for pts in regular_outlines {
        draw_closed_outline(&painter, &pts, border_stroke, wrap_threshold);
    }
    for (pts, col) in highlight_outlines {
        draw_closed_outline(&painter, &pts, Stroke::new(1.5, col), wrap_threshold);
    }

    // 2b. Esri transparent geographic labels (country/city names) above polygons/choropleth
    if state.layers.basemap_tiles && state.layers.label_tiles {
        let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        for (tile_key, tile_rect) in
            compute_visible_tiles(map_rect, &state.camera, !is_light, true)
        {
            if let Some(tex) = state.tile_cache.get(&tile_key) {
                painter.image(tex.id(), tile_rect, uv, Color32::WHITE);
            } else {
                state.tile_cache.queue_if_needed(tile_key);
            }
        }
    }

    // 3. AIS coverage bounding boxes (when non-world coverage exists)
    if state.layers.vessels {
        if let Some(snap) = state.maritime.as_ref() {
            for &[w_lon, s_lat, e_lon, n_lat] in &snap.coverage {
                let is_world =
                    (w_lon + 180.0).abs() < 0.1 && (e_lon - 180.0).abs() < 0.1 && s_lat <= -80.0;
                if is_world {
                    continue;
                }
                let tl = lon_lat_to_screen(map_rect, &state.camera, w_lon, n_lat);
                let br = lon_lat_to_screen(map_rect, &state.camera, e_lon, s_lat);
                let cov_rect = Rect::from_two_pos(tl, br);
                let cov_col = Color32::from_rgba_unmultiplied(0x0f, 0x76, 0x6e, 24);
                painter.rect_filled(cov_rect, CornerRadius::ZERO, cov_col);
                painter.rect_stroke(
                    cov_rect,
                    CornerRadius::ZERO,
                    Stroke::new(1.0, Color32::from_rgb(0x0f, 0x76, 0x6e)),
                    egui::StrokeKind::Inside,
                );
            }
        }
    }

    // 4. Maritime Shipping Lanes
    if state.layers.lanes {
        let glow_col = if is_light {
            Color32::from_rgba_unmultiplied(0x02, 0x84, 0xc7, 56)
        } else {
            Color32::from_rgba_unmultiplied(0x00, 0xe5, 0xff, 68)
        };
        let line_col = if is_light {
            Color32::from_rgba_unmultiplied(0x03, 0x69, 0xa1, 210)
        } else {
            Color32::from_rgba_unmultiplied(0x67, 0xe8, 0xf9, 210)
        };
        for lane in SHIPPING_LANES {
            let pts: Vec<Pos2> = lane
                .coordinates
                .iter()
                .map(|&(lon, lat)| lon_lat_to_screen(map_rect, &state.camera, lon, lat))
                .collect();
            for win in pts.windows(2) {
                if (win[0].x - win[1].x).abs() < wrap_threshold {
                    painter.line_segment([win[0], win[1]], Stroke::new(3.2, glow_col));
                    painter.line_segment([win[0], win[1]], Stroke::new(1.2, line_col));
                }
            }
        }
    }

    // 5. Strategic Chokepoints
    let selected_cp = match &state.selected {
        Some(GeointSelection::Chokepoint(id)) => Some(*id),
        _ => None,
    };
    if state.layers.chokepoints {
        for cp in CHOKEPOINTS {
            let pos = lon_lat_to_screen(map_rect, &state.camera, cp.lon, cp.lat);
            if !map_rect.expand(16.0).contains(pos) {
                continue;
            }
            let is_sel = selected_cp == Some(cp.id);
            let ring_col = if cp.risk_level == "CRITICAL" {
                theme.down()
            } else if is_light {
                Color32::from_rgb(0xb4, 0x53, 0x09)
            } else {
                Color32::from_rgb(0xff, 0x9e, 0x32)
            };
            let fill = Color32::from_rgba_unmultiplied(ring_col.r(), ring_col.g(), ring_col.b(), 64);
            let radius = if is_sel { 11.0 } else { 8.5 };
            painter.circle(pos, radius, fill, Stroke::new(if is_sel { 2.0 } else { 1.4 }, ring_col));
            let marker_center_col = if is_sel {
                theme.accent()
            } else if is_light {
                Color32::from_rgb(0x0f, 0x17, 0x2a)
            } else {
                Color32::WHITE
            };
            painter.circle_filled(pos, 3.2, marker_center_col);
            if state.camera.zoom >= 1.35 || is_sel {
                painter.text(
                    Pos2::new(pos.x, pos.y - radius - 2.0),
                    egui::Align2::CENTER_BOTTOM,
                    cp.short_code,
                    egui::FontId::monospace(8.5),
                    ring_col,
                );
            }
        }
    }

    // 6. AIS Vessels
    let selected_mmsi = match &state.selected {
        Some(GeointSelection::Vessel(m)) => Some(*m),
        _ => None,
    };
    if state.layers.vessels {
        let stroke_col = if is_light {
            Color32::WHITE
        } else {
            Color32::from_rgb(0x07, 0x12, 0x17)
        };
        for v in filtered_vessels {
            let pos = lon_lat_to_screen(map_rect, &state.camera, v.lon, v.lat);
            if !map_rect.expand(10.0).contains(pos) {
                continue;
            }
            let is_sel = selected_mmsi == Some(v.mmsi);
            let is_stale = state.is_vessel_stale(v);
            let col = if is_sel {
                if is_light {
                    Color32::from_rgb(0x0f, 0x17, 0x2a)
                } else {
                    Color32::WHITE
                }
            } else if is_stale {
                Color32::from_rgb(0x64, 0x74, 0x8b)
            } else {
                VesselCategory::from_type_code(v.type_code).color(resolved)
            };
            let r = if is_sel { 6.5 } else { 3.8 };
            painter.circle(
                pos,
                r,
                col,
                Stroke::new(if is_sel { 2.0 } else { 1.0 }, if is_sel { theme.accent() } else { stroke_col }),
            );
        }
    }

    // 7. ADS-B Flights
    let selected_icao = match &state.selected {
        Some(GeointSelection::Flight(id)) => Some(id.as_str()),
        _ => None,
    };
    if state.layers.flights {
        let flight_col = if is_light {
            Color32::from_rgb(0x03, 0x69, 0xa1)
        } else {
            Color32::from_rgb(0x38, 0xbd, 0xf8)
        };
        let stroke_col = if is_light {
            Color32::WHITE
        } else {
            Color32::from_rgb(0x05, 0x13, 0x1d)
        };
        for f in &state.flights {
            let pos = lon_lat_to_screen(map_rect, &state.camera, f.lon, f.lat);
            if !map_rect.expand(10.0).contains(pos) {
                continue;
            }
            let is_sel = selected_icao == Some(f.icao24.as_str());
            let fill = if is_sel {
                if is_light {
                    Color32::from_rgb(0x0f, 0x17, 0x2a)
                } else {
                    Color32::WHITE
                }
            } else {
                flight_col
            };
            let r = if is_sel { 6.5 } else { 4.2 };
            let hdg_rad = f.heading.unwrap_or(0.0).to_radians() as f32;
            let (s, c) = (hdg_rad.sin(), hdg_rad.cos());
            let rot = |dx: f32, dy: f32| Pos2::new(pos.x + dx * c - dy * s, pos.y + dx * s + dy * c);
            // Directional chevron oriented by heading (0 deg = North = -y)
            let nose = rot(0.0, -r * 1.25);
            let left = rot(-r * 0.85, r * 0.85);
            let tail = rot(0.0, r * 0.35);
            let right = rot(r * 0.85, r * 0.85);
            painter.add(egui::Shape::convex_polygon(
                vec![nose, right, tail, left],
                fill,
                Stroke::new(1.0, if is_sel { theme.accent() } else { stroke_col }),
            ));
        }
    }

    // 8. Top-Left Coordinate & Zoom HUD
    let cursor_geo = pointer_pos
        .filter(|p| map_rect.contains(*p))
        .map(|p| screen_to_lon_lat(map_rect, &state.camera, p))
        .unwrap_or((state.camera.center_lon, state.camera.center_lat));
    let hud_txt = format!(
        "LAT {:+.2}°  LON {:+.2}°  ·  Z{:.2}×",
        cursor_geo.1, cursor_geo.0, state.camera.zoom
    );
    let hud_galley =
        painter.layout_no_wrap(hud_txt, egui::FontId::monospace(9.5), theme.text_2());
    let hud_rect = Rect::from_min_size(
        Pos2::new(map_rect.left() + 10.0, map_rect.top() + 10.0),
        hud_galley.size() + vec2(12.0, 6.0),
    );
    painter.rect_filled(hud_rect, CornerRadius::same(2), theme.panel().linear_multiply(0.92));
    painter.rect_stroke(
        hud_rect,
        CornerRadius::same(2),
        Stroke::new(1.0, theme.line()),
        egui::StrokeKind::Inside,
    );
    painter.galley(hud_rect.min + vec2(6.0, 3.0), hud_galley, theme.text_2());

    // 9. Bottom-Left Legend (when Macro Overlay is ON)
    if state.layers.macro_overlay {
        let stops = state.macro_metric.stops();
        let legend_w = 216.0;
        let legend_h = 44.0;
        let leg_rect = Rect::from_min_size(
            Pos2::new(map_rect.left() + 10.0, map_rect.bottom() - legend_h - 10.0),
            vec2(legend_w, legend_h),
        );
        painter.rect_filled(leg_rect, CornerRadius::same(2), theme.panel().linear_multiply(0.94));
        painter.rect_stroke(
            leg_rect,
            CornerRadius::same(2),
            Stroke::new(1.0, theme.line()),
            egui::StrokeKind::Inside,
        );
        painter.text(
            Pos2::new(leg_rect.left() + 8.0, leg_rect.top() + 6.0),
            egui::Align2::LEFT_TOP,
            state.macro_metric.label().to_ascii_uppercase(),
            egui::FontId::monospace(8.5),
            theme.accent(),
        );
        let swatch_w = (legend_w - 16.0) / stops.len() as f32;
        for (idx, (_, rgb)) in stops.iter().enumerate() {
            let sr = Rect::from_min_size(
                Pos2::new(
                    leg_rect.left() + 8.0 + idx as f32 * swatch_w,
                    leg_rect.top() + 20.0,
                ),
                vec2(swatch_w.max(2.0), 8.0),
            );
            painter.rect_filled(sr, CornerRadius::ZERO, Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
        }
        let min_lbl = format!("{:.1}{}", stops[0].0, state.macro_metric.unit());
        let max_lbl = format!("{:.1}{}", stops[stops.len() - 1].0, state.macro_metric.unit());
        painter.text(
            Pos2::new(leg_rect.left() + 8.0, leg_rect.bottom() - 4.0),
            egui::Align2::LEFT_BOTTOM,
            min_lbl,
            egui::FontId::monospace(8.5),
            theme.muted(),
        );
        painter.text(
            Pos2::new(leg_rect.right() - 8.0, leg_rect.bottom() - 4.0),
            egui::Align2::RIGHT_BOTTOM,
            max_lbl,
            egui::FontId::monospace(8.5),
            theme.muted(),
        );
    }

    // 10. Floating Zoom Controls (+ / - / RST)
    let mut ctrl_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("orca_global_map_zoom_ctrls")
            .max_rect(controls_rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    ctrl_ui.set_clip_rect(controls_rect.intersect(ui.clip_rect()));
    ctrl_ui.spacing_mut().item_spacing.x = 3.0;
    if ctrl_ui.add(map_btn(theme, " + ", false)).clicked() {
        state.camera.zoom = (state.camera.zoom * 1.45).clamp(1.0, 28.0);
    }
    if ctrl_ui.add(map_btn(theme, " - ", false)).clicked() {
        state.camera.zoom = (state.camera.zoom / 1.45).clamp(1.0, 28.0);
    }
    if ctrl_ui.add(map_btn(theme, "RST", false)).clicked() {
        state.camera = MapCamera::default();
    }

    // 11. Hover Tooltip
    if let (Some(pos), Some(hovered)) = (pointer_pos, hovered_entity) {
        let lines: Vec<String> = match hovered {
            HoveredGeoEntity::Chokepoint(cp) => vec![
                format!("{} [{}]", cp.name, cp.short_code),
                format!(
                    "{} RISK · ~{:.1}M bpd ({:.0}% trade)",
                    cp.risk_level, cp.throughput_bpd, cp.global_share_pct
                ),
            ],
            HoveredGeoEntity::Vessel(mmsi) => {
                if let Some(v) = filtered_vessels.iter().find(|v| v.mmsi == mmsi) {
                    let cat = VesselCategory::from_type_code(v.type_code);
                    vec![
                        v.name.clone().unwrap_or_else(|| format!("MMSI {}", v.mmsi)),
                        format!(
                            "{} · SOG {}",
                            cat.label(),
                            v.sog.map_or("—".into(), |s| format!("{s:.1} kn"))
                        ),
                    ]
                } else {
                    Vec::new()
                }
            }
            HoveredGeoEntity::Flight(icao) => {
                if let Some(f) = state.flights.iter().find(|f| f.icao24 == icao) {
                    vec![
                        f.callsign
                            .clone()
                            .unwrap_or_else(|| format!("ICAO {}", f.icao24)),
                        format!(
                            "ADS-B {} · {}",
                            f.country.as_deref().unwrap_or("INTL"),
                            f.velocity_knots
                                .map_or("—".into(), |v| format!("{} kn", v.round() as i64))
                        ),
                    ]
                } else {
                    Vec::new()
                }
            }
            HoveredGeoEntity::Lane(lane) => vec![
                lane.name.to_string(),
                format!("SEA LANE · {}", lane.id.to_ascii_uppercase()),
            ],
            HoveredGeoEntity::Country(c) => {
                vec![
                    format!("{} ({})", c.name, c.id),
                    format!(
                        "{}: {:.2}% · Policy {:.2}%",
                        state.macro_metric.short_label(),
                        c.macro_details.metric_value(state.macro_metric),
                        c.macro_details.policy_rate
                    ),
                ]
            }
        };

        if !lines.is_empty() {
            let mut max_w = 0.0_f32;
            let mut total_h = 8.0_f32;
            let galleys: Vec<_> = lines
                .iter()
                .enumerate()
                .map(|(i, l)| {
                    let col = if i == 0 { theme.text() } else { theme.accent() };
                    let g = painter.layout_no_wrap(
                        l.clone(),
                        egui::FontId::monospace(if i == 0 { 10.5 } else { 9.5 }),
                        col,
                    );
                    max_w = max_w.max(g.size().x);
                    total_h += g.size().y + 2.0;
                    g
                })
                .collect();
            let tip_w = (max_w + 14.0).min(map_rect.width() - 16.0);
            let mut tx = pos.x + 12.0;
            if tx + tip_w > map_rect.right() - 6.0 {
                tx = (pos.x - tip_w - 12.0).max(map_rect.left() + 6.0);
            }
            let mut ty = pos.y - total_h - 10.0;
            if ty < map_rect.top() + 6.0 {
                ty = (pos.y + 14.0).min(map_rect.bottom() - total_h - 6.0);
            }
            let tip_rect = Rect::from_min_size(Pos2::new(tx, ty), vec2(tip_w, total_h));
            painter.rect_filled(tip_rect, CornerRadius::same(2), theme.bar().linear_multiply(0.96));
            painter.rect_stroke(
                tip_rect,
                CornerRadius::same(2),
                Stroke::new(1.0, theme.line()),
                egui::StrokeKind::Inside,
            );
            let mut cur_y = tip_rect.top() + 4.0;
            for (i, g) in galleys.into_iter().enumerate() {
                let h_line = g.size().y;
                let col = if i == 0 { theme.text() } else { theme.accent() };
                painter.galley(Pos2::new(tip_rect.left() + 7.0, cur_y), g, col);
                cur_y += h_line + 2.0;
            }
        }
    }

    painter.rect_stroke(
        map_rect,
        CornerRadius::same(2),
        Stroke::new(1.0, theme.line()),
        egui::StrokeKind::Inside,
    );
}

fn draw_closed_outline(
    painter: &egui::Painter,
    pts: &[Pos2],
    stroke: Stroke,
    wrap_threshold: f32,
) {
    let n = pts.len();
    if n < 2 {
        return;
    }
    for i in 0..n {
        let a = pts[i];
        let b = pts[(i + 1) % n];
        if (a.x - b.x).abs() < wrap_threshold {
            painter.line_segment([a, b], stroke);
        }
    }
}

fn render_inspector_panel(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    state: &mut GlobalMapState,
    filtered_vessels: &[Vessel],
    width: f32,
    height: f32,
) {
    let w = width.max(200.0);
    let h = height.max(220.0);
    let (panel_rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    ui.painter()
        .rect_filled(panel_rect, CornerRadius::same(2), theme.panel());

    let inner_rect = panel_rect.shrink(1.0);
    let inner_w = inner_rect.width().max(1.0);
    let mut panel_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("global_map_inspector_root")
            .max_rect(inner_rect)
            .layout(Layout::top_down(Align::Min)),
    );
    panel_ui.set_clip_rect(inner_rect.intersect(ui.clip_rect()));
    panel_ui.spacing_mut().item_spacing = vec2(0.0, 0.0);

    // Header
    let hdr_h = 24.0;
    let (hdr_rect, _) = panel_ui.allocate_exact_size(vec2(inner_w, hdr_h), Sense::hover());
    panel_ui
        .painter()
        .rect_filled(hdr_rect, CornerRadius::ZERO, theme.bar_2());
    panel_ui.painter().line_segment(
        [hdr_rect.left_bottom(), hdr_rect.right_bottom()],
        Stroke::new(1.0, theme.line()),
    );
    let mut hdr_ui = panel_ui.new_child(
        egui::UiBuilder::new()
            .id_salt("global_map_inspector_hdr")
            .max_rect(hdr_rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    hdr_ui.set_clip_rect(hdr_rect.intersect(panel_ui.clip_rect()));
    hdr_ui.spacing_mut().item_spacing.x = 6.0;
    hdr_ui.add_space(8.0);
    hdr_ui.label(
        RichText::new("INSPECTOR")
            .size(10.5)
            .strong()
            .monospace()
            .color(theme.accent()),
    );
    hdr_ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.add_space(8.0);
        ui.label(
            RichText::new(format!(
                "{} Vessels · {} Flights",
                filtered_vessels.len(),
                state.flights.len()
            ))
            .size(9.5)
            .monospace()
            .color(theme.muted()),
        );
    });

    // Search bar strip
    let search_h = 34.0;
    let (search_rect, _) = panel_ui.allocate_exact_size(vec2(inner_w, search_h), Sense::hover());
    panel_ui.painter().line_segment(
        [search_rect.left_bottom(), search_rect.right_bottom()],
        Stroke::new(1.0, theme.line_2()),
    );
    let mut search_ui = panel_ui.new_child(
        egui::UiBuilder::new()
            .id_salt("global_map_inspector_search")
            .max_rect(search_rect.shrink2(vec2(8.0, 5.0)))
            .layout(Layout::left_to_right(Align::Center)),
    );
    search_ui.set_clip_rect(search_rect.intersect(panel_ui.clip_rect()));
    Frame::NONE
        .fill(theme.bg())
        .stroke(Stroke::new(1.0, theme.line()))
        .corner_radius(CornerRadius::same(2))
        .inner_margin(Margin::symmetric(6, 3))
        .show(&mut search_ui, |ui| {
            let sw = (search_rect.width() - 28.0).max(80.0);
            ui.add(
                TextEdit::singleline(&mut state.query)
                    .frame(Frame::NONE)
                    .desired_width(sw)
                    .hint_text("Search vessel, flight, chokepoint, country…")
                    .font(egui::FontId::monospace(10.0)),
            );
        });

    let body_rect = Rect::from_min_max(
        Pos2::new(inner_rect.left(), search_rect.bottom()),
        inner_rect.max,
    );
    let body_size = vec2(body_rect.width().max(1.0), body_rect.height().max(1.0));
    let mut body_ui = panel_ui.new_child(
        egui::UiBuilder::new()
            .id_salt("global_map_inspector_body")
            .max_rect(body_rect)
            .layout(Layout::top_down(Align::Min)),
    );
    body_ui.set_clip_rect(body_rect.intersect(panel_ui.clip_rect()));
    body_ui.set_min_size(body_size);
    body_ui.set_max_size(body_size);

    let scroll_out = egui::ScrollArea::vertical()
        .id_salt("global_map_inspector_scroll")
        .max_height(body_size.y)
        .auto_shrink([false, false])
        .show(&mut body_ui, |ui| {
            Frame::NONE.inner_margin(Margin::same(10)).show(ui, |ui| {
                let cw = ui.available_width().max(120.0);
                ui.set_width(cw);
                ui.set_max_width(cw);
                ui.spacing_mut().item_spacing.y = 6.0;

                match state.selected.clone() {
                    Some(GeointSelection::Country { id, name }) => {
                        render_country_details(ui, theme, state, &id, &name);
                    }
                    Some(GeointSelection::Chokepoint(cp_id)) => {
                        render_chokepoint_details(ui, theme, state, cp_id);
                    }
                    Some(GeointSelection::Vessel(mmsi)) => {
                        render_vessel_details(ui, theme, state, filtered_vessels, mmsi);
                    }
                    Some(GeointSelection::Flight(icao)) => {
                        render_flight_details(ui, theme, state, &icao);
                    }
                    None => {
                        render_directory_list(ui, theme, state, filtered_vessels);
                    }
                }
            });
        });
    crate::shell::consume_scroll_if_hovered(&body_ui, scroll_out.inner_rect);

    ui.painter().rect_stroke(
        panel_rect,
        CornerRadius::same(2),
        Stroke::new(1.0, theme.line()),
        egui::StrokeKind::Inside,
    );
}

fn inspector_kv(ui: &mut egui::Ui, theme: &OrcaTheme, label: &str, value: &str, val_color: Color32) {
    let w = ui.available_width().max(100.0);
    let (sep, _) = ui.allocate_exact_size(vec2(w, 1.0), Sense::hover());
    ui.painter().rect_filled(sep, CornerRadius::ZERO, theme.line_2());
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(10.0).color(theme.muted()));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(value)
                    .size(10.0)
                    .monospace()
                    .strong()
                    .color(val_color),
            );
        });
    });
}

fn render_details_header(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    title: &str,
    subtitle: &str,
    focus_pos: Option<(f64, f64)>,
    state: &mut GlobalMapState,
) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(
                RichText::new(title)
                    .size(13.0)
                    .strong()
                    .color(theme.text()),
            );
            ui.label(
                RichText::new(subtitle)
                    .size(9.5)
                    .monospace()
                    .color(theme.accent()),
            );
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.add(map_btn(theme, "CLOSE", false)).clicked() {
                state.selected = None;
            }
            if let Some((lon, lat)) = focus_pos {
                if ui.add(map_btn(theme, "FOCUS", false)).clicked() {
                    state.focus_point(lon, lat, 3.2);
                }
            }
        });
    });
}

fn render_country_details(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    state: &mut GlobalMapState,
    id: &str,
    name: &str,
) {
    let country = world_countries()
        .iter()
        .find(|c| c.id == id || c.name.eq_ignore_ascii_case(name));
    let macro_data = country
        .map(|c| c.macro_details.clone())
        .or_else(|| lookup_base_macro(id))
        .unwrap_or_else(|| procedural_country_macro(id, id, name, "", "", 15_000.0));
    let focus_pt = country.map(|c| c.centroid).or_else(|| country_centroid(id));

    render_details_header(
        ui,
        theme,
        &macro_data.name.to_ascii_uppercase(),
        &format!("{} · {} · {}", macro_data.id, macro_data.iso3, macro_data.region),
        focus_pt,
        state,
    );

    let stance_col = match macro_data.policy_stance.as_str() {
        "HAWKISH" => theme.down(),
        "DOVISH" => theme.up(),
        _ => theme.accent(),
    };
    Frame::NONE
        .fill(theme.bar_2())
        .stroke(Stroke::new(1.0, theme.line()))
        .corner_radius(CornerRadius::same(2))
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            let bw = ui.available_width().max(100.0);
            ui.set_width(bw);
            ui.set_max_width(bw);
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("BENCHMARK POLICY RATE")
                            .size(8.5)
                            .monospace()
                            .color(theme.muted()),
                    );
                    ui.label(
                        RichText::new(format!("{:.2}%", macro_data.policy_rate))
                            .size(16.0)
                            .strong()
                            .monospace()
                            .color(theme.accent()),
                    );
                    ui.label(
                        RichText::new(&macro_data.policy_rate_name)
                            .size(9.5)
                            .color(theme.text_2()),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(format!("{} STANCE", macro_data.policy_stance))
                                .size(9.0)
                                .strong()
                                .monospace()
                                .color(stance_col),
                        );
                        ui.label(
                            RichText::new(format!("Target: {}", macro_data.inflation_target))
                                .size(9.0)
                                .color(theme.muted()),
                        );
                    });
                });
            });
        });

    let cpi_col = if macro_data.inflation_yoy > 4.0 {
        theme.down()
    } else if macro_data.inflation_yoy > 2.5 {
        theme.warn()
    } else {
        theme.up()
    };
    inspector_kv(
        ui,
        theme,
        "Inflation (CPI YoY)",
        &format!("{:.2}%", macro_data.inflation_yoy),
        cpi_col,
    );
    inspector_kv(
        ui,
        theme,
        "Real GDP Growth (YoY)",
        &format!("{:+.2}%", macro_data.gdp_growth_yoy),
        if macro_data.gdp_growth_yoy >= 0.0 {
            theme.up()
        } else {
            theme.down()
        },
    );
    inspector_kv(
        ui,
        theme,
        "Nominal GDP",
        &format!("${:.2}T", macro_data.nominal_gdp_usd_trillion),
        theme.text(),
    );
    inspector_kv(
        ui,
        theme,
        "10Y Sovereign Yield",
        &format!("{:.2}%", macro_data.yield_10y),
        theme.accent(),
    );
    inspector_kv(
        ui,
        theme,
        "Unemployment Rate",
        &format!("{:.2}%", macro_data.unemployment_rate),
        theme.text(),
    );
    inspector_kv(
        ui,
        theme,
        "Gov Debt / GDP",
        &format!("{:.1}%", macro_data.debt_to_gdp),
        theme.text(),
    );
    inspector_kv(ui, theme, "Central Bank", &macro_data.central_bank, theme.text_2());
    inspector_kv(ui, theme, "Governor / Chair", &macro_data.governor, theme.text_2());
    inspector_kv(ui, theme, "Currency", &macro_data.currency, theme.text());
    inspector_kv(ui, theme, "Capital", &macro_data.capital, theme.text_2());

    ui.add_space(4.0);
    ui.label(
        RichText::new("SWITCH MAP CHOROPLETH METRIC")
            .size(9.5)
            .strong()
            .monospace()
            .color(theme.muted()),
    );
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        for metric in MacroMetric::ALL {
            if ui
                .add(map_btn(
                    theme,
                    metric.short_label(),
                    state.layers.macro_overlay && state.macro_metric == metric,
                ))
                .clicked()
            {
                state.layers.macro_overlay = true;
                state.macro_metric = metric;
            }
        }
    });
}

fn render_chokepoint_details(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    state: &mut GlobalMapState,
    cp_id: &str,
) {
    let Some(cp) = CHOKEPOINTS.iter().find(|c| c.id == cp_id) else {
        state.selected = None;
        return;
    };
    render_details_header(
        ui,
        theme,
        cp.name,
        &format!("{} RISK · CODE {}", cp.risk_level, cp.short_code),
        Some((cp.lon, cp.lat)),
        state,
    );
    inspector_kv(
        ui,
        theme,
        "Coordinates",
        &format!("{:.2}°, {:.2}°", cp.lat, cp.lon),
        theme.text(),
    );
    inspector_kv(
        ui,
        theme,
        "Daily Throughput",
        &format!("~{:.1}M bpd", cp.throughput_bpd),
        theme.accent(),
    );
    inspector_kv(
        ui,
        theme,
        "Seaborne Share",
        &format!("~{:.1}% global", cp.global_share_pct),
        theme.text(),
    );
    inspector_kv(
        ui,
        theme,
        "Bordering Nations",
        &cp.controlling_states.join(", "),
        theme.text_2(),
    );
    ui.add_space(4.0);
    ui.label(
        RichText::new("GEOPOLITICAL SIGNIFICANCE")
            .size(9.5)
            .strong()
            .monospace()
            .color(theme.muted()),
    );
    ui.label(RichText::new(cp.description).size(10.5).color(theme.text_2()));
}

fn render_vessel_details(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    state: &mut GlobalMapState,
    vessels: &[Vessel],
    mmsi: u64,
) {
    let Some(v) = vessels
        .iter()
        .find(|v| v.mmsi == mmsi)
        .or_else(|| {
            state
                .maritime
                .as_ref()
                .and_then(|s| s.vessels.iter().find(|v| v.mmsi == mmsi))
        })
        .cloned()
    else {
        state.selected = None;
        return;
    };
    let cat = VesselCategory::from_type_code(v.type_code);
    let stale = state.is_vessel_stale(&v);
    let title = v.name.clone().unwrap_or_else(|| format!("MMSI {}", v.mmsi));
    render_details_header(
        ui,
        theme,
        &title,
        &format!(
            "{} · {}",
            cat.label(),
            if stale { "Stale position" } else { "Active position" }
        ),
        Some((v.lon, v.lat)),
        state,
    );
    inspector_kv(ui, theme, "MMSI", &v.mmsi.to_string(), theme.text());
    inspector_kv(
        ui,
        theme,
        "IMO",
        &v.imo.map_or("—".into(), |n| n.to_string()),
        theme.text(),
    );
    inspector_kv(
        ui,
        theme,
        "Call sign",
        v.call_sign.as_deref().unwrap_or("—"),
        theme.text(),
    );
    inspector_kv(
        ui,
        theme,
        "Vessel type",
        &vessel_type_label(v.type_code),
        theme.text(),
    );
    inspector_kv(
        ui,
        theme,
        "Position",
        &format!("{:.4}°, {:.4}°", v.lat, v.lon),
        theme.text(),
    );
    inspector_kv(
        ui,
        theme,
        "Speed (SOG)",
        &v.sog.map_or("—".into(), |s| format!("{s:.1} kn")),
        theme.accent(),
    );
    inspector_kv(
        ui,
        theme,
        "Course (COG)",
        &v.cog.map_or("—".into(), |c| format!("{c:.1}°")),
        theme.text(),
    );
    inspector_kv(
        ui,
        theme,
        "True Heading",
        &v.heading.map_or("—".into(), |h| format!("{h}°")),
        theme.text(),
    );
    inspector_kv(
        ui,
        theme,
        "Nav Status",
        &nav_status_label(v.nav_status),
        theme.text_2(),
    );
    inspector_kv(
        ui,
        theme,
        "Destination",
        v.destination.as_deref().unwrap_or("—"),
        theme.text(),
    );
    inspector_kv(
        ui,
        theme,
        "Draught / Size",
        &format!(
            "{} / {}×{}m",
            v.draught_m.map_or("—".into(), |d| format!("{d:.1}m")),
            v.length_m.map_or("—".into(), |l| l.to_string()),
            v.beam_m.map_or("—".into(), |b| b.to_string()),
        ),
        theme.text_2(),
    );
}

fn render_flight_details(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    state: &mut GlobalMapState,
    icao: &str,
) {
    let Some(f) = state.flights.iter().find(|f| f.icao24 == icao).cloned() else {
        state.selected = None;
        return;
    };
    let title = f
        .callsign
        .clone()
        .unwrap_or_else(|| format!("ICAO {}", f.icao24));
    render_details_header(
        ui,
        theme,
        &title,
        &format!(
            "ADS-B RADAR · {}",
            f.country.as_deref().unwrap_or("International Flight")
        ),
        Some((f.lon, f.lat)),
        state,
    );
    inspector_kv(
        ui,
        theme,
        "Callsign",
        f.callsign.as_deref().unwrap_or("—"),
        theme.text(),
    );
    inspector_kv(
        ui,
        theme,
        "ICAO24",
        &f.icao24.to_ascii_uppercase(),
        theme.accent(),
    );
    inspector_kv(
        ui,
        theme,
        "Type / Origin",
        f.country.as_deref().unwrap_or("—"),
        theme.text(),
    );
    inspector_kv(
        ui,
        theme,
        "Position",
        &format!("{:.4}°, {:.4}°", f.lat, f.lon),
        theme.text(),
    );
    inspector_kv(
        ui,
        theme,
        "Altitude",
        &f.altitude_m.map_or("—".into(), |m| {
            let ft = (m * 3.28084).round() as i64;
            format!("{} m ({ft} ft)", m.round() as i64)
        }),
        theme.text(),
    );
    inspector_kv(
        ui,
        theme,
        "Ground Speed",
        &f.velocity_knots.map_or("—".into(), |kn| {
            let kmh = (kn * 1.852).round() as i64;
            format!("{} kn ({kmh} km/h)", kn.round() as i64)
        }),
        theme.accent(),
    );
    inspector_kv(
        ui,
        theme,
        "Track Heading",
        &f.heading.map_or("—".into(), |h| format!("{}°", h.round() as i64)),
        theme.text(),
    );
    inspector_kv(
        ui,
        theme,
        "Airborne State",
        if f.on_ground { "On Ground" } else { "Airborne" },
        if f.on_ground { theme.muted() } else { theme.up() },
    );
}

fn directory_row(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    left: &str,
    left_col: Color32,
    sub: Option<&str>,
    right: &str,
    right_col: Color32,
) -> bool {
    let resp = Frame::NONE
        .fill(theme.bg())
        .stroke(Stroke::new(1.0, theme.line_2()))
        .corner_radius(CornerRadius::same(2))
        .inner_margin(Margin::symmetric(7, 5))
        .show(ui, |ui| {
            let rw = ui.available_width().max(80.0);
            ui.set_width(rw);
            ui.set_max_width(rw);
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(left)
                            .size(10.0)
                            .strong()
                            .color(left_col),
                    );
                    if let Some(sub_txt) = sub {
                        ui.label(
                            RichText::new(sub_txt)
                                .size(9.0)
                                .monospace()
                                .color(theme.muted()),
                        );
                    }
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(right)
                            .size(9.5)
                            .monospace()
                            .color(right_col),
                    );
                });
            });
        })
        .response
        .interact(Sense::click());
    if resp.hovered() {
        ui.painter().rect_stroke(
            resp.rect,
            CornerRadius::same(2),
            Stroke::new(1.0, theme.accent_dim()),
            egui::StrokeKind::Inside,
        );
    }
    resp.clicked()
}

fn render_directory_list(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    state: &mut GlobalMapState,
    filtered_vessels: &[Vessel],
) {
    let q = state.query.trim().to_ascii_lowercase();
    let base_macros = base_macro_list();

    // Matching Macro Countries on search OR G20/ASEAN Directory when macro overlay active
    if !q.is_empty() {
        let matching_countries: Vec<_> = base_macros
            .iter()
            .filter(|c| {
                c.name.to_ascii_lowercase().contains(&q)
                    || c.id.to_ascii_lowercase().contains(&q)
                    || c.iso3.to_ascii_lowercase().contains(&q)
                    || c.region.to_ascii_lowercase().contains(&q)
            })
            .collect();
        if !matching_countries.is_empty() {
            ui.label(
                RichText::new(format!("MATCHING COUNTRIES ({})", matching_countries.len()))
                    .size(9.5)
                    .strong()
                    .monospace()
                    .color(theme.muted()),
            );
            for c in matching_countries {
                let right = format!("Rate {:.2}% · CPI {:.1}%", c.policy_rate, c.inflation_yoy);
                if directory_row(
                    ui,
                    theme,
                    &format!("{} ({})", c.name, c.id),
                    theme.accent(),
                    Some(&c.region),
                    &right,
                    theme.text(),
                ) {
                    if let Some((lon, lat)) = country_centroid(&c.id) {
                        state.focus_point(lon, lat, 2.5);
                    }
                    state.selected = Some(GeointSelection::Country {
                        id: c.id.clone(),
                        name: c.name.clone(),
                    });
                }
            }
        }
    } else if state.layers.macro_overlay {
        ui.label(
            RichText::new("GLOBAL MACRO ECONOMIES (G20 & ASEAN)")
                .size(9.5)
                .strong()
                .monospace()
                .color(theme.muted()),
        );
        for c in base_macros.iter().take(15) {
            let right = format!("Rate {:.2}% · GDP {:+.1}%", c.policy_rate, c.gdp_growth_yoy);
            if directory_row(
                ui,
                theme,
                &format!("{} ({})", c.name, c.id),
                theme.accent(),
                None,
                &right,
                theme.text_2(),
            ) {
                if let Some((lon, lat)) = country_centroid(&c.id) {
                    state.focus_point(lon, lat, 2.5);
                }
                state.selected = Some(GeointSelection::Country {
                    id: c.id.clone(),
                    name: c.name.clone(),
                });
            }
        }
    }

    // Strategic Chokepoints
    let filtered_cps: Vec<_> = CHOKEPOINTS
        .iter()
        .filter(|cp| {
            q.is_empty()
                || cp.name.to_ascii_lowercase().contains(&q)
                || cp.short_code.to_ascii_lowercase().contains(&q)
        })
        .collect();
    if !filtered_cps.is_empty() {
        ui.label(
            RichText::new(format!("{} STRATEGIC CHOKEPOINTS", filtered_cps.len()))
                .size(9.5)
                .strong()
                .monospace()
                .color(theme.muted()),
        );
        for cp in filtered_cps {
            if directory_row(
                ui,
                theme,
                cp.name,
                theme.accent(),
                Some(cp.risk_level),
                &format!("{:.1}M bpd", cp.throughput_bpd),
                theme.text(),
            ) {
                state.focus_point(cp.lon, cp.lat, 3.0);
                state.selected = Some(GeointSelection::Chokepoint(cp.id));
            }
        }
    }

    // Vessels
    ui.label(
        RichText::new(format!("VESSELS ({})", filtered_vessels.len()))
            .size(9.5)
            .strong()
            .monospace()
            .color(theme.muted()),
    );
    if filtered_vessels.is_empty() {
        let msg = match &state.ais_status {
            AisFeedStatus::Disabled => "Sign in to view live AIS vessels.",
            AisFeedStatus::Unavailable(err) => err.as_str(),
            _ => "No vessels matching active filter.",
        };
        ui.label(RichText::new(msg).size(10.0).color(theme.muted()));
    } else {
        let resolved = theme.resolved();
        for v in filtered_vessels.iter().take(state.vessel_limit) {
            let cat = VesselCategory::from_type_code(v.type_code);
            let title = v.name.clone().unwrap_or_else(|| format!("MMSI {}", v.mmsi));
            let sub = format!("{} · {}", v.mmsi, cat.label());
            let right = if state.is_vessel_stale(v) {
                "Stale".to_string()
            } else {
                v.sog.map_or("—".to_string(), |s| format!("{s:.1} kn"))
            };
            if directory_row(
                ui,
                theme,
                &title,
                cat.color(resolved),
                Some(&sub),
                &right,
                theme.text_2(),
            ) {
                state.focus_point(v.lon, v.lat, 3.5);
                state.selected = Some(GeointSelection::Vessel(v.mmsi));
            }
        }
        if filtered_vessels.len() > state.vessel_limit
            && ui.add(map_btn(theme, "SHOW MORE VESSELS", false)).clicked()
        {
            state.vessel_limit += 60;
        }
    }

    // Flights
    let filtered_flights: Vec<Flight> = state
        .flights
        .iter()
        .filter(|f| {
            q.is_empty()
                || f.icao24.to_ascii_lowercase().contains(&q)
                || f.callsign
                    .as_deref()
                    .is_some_and(|c| c.to_ascii_lowercase().contains(&q))
                || f.country
                    .as_deref()
                    .is_some_and(|c| c.to_ascii_lowercase().contains(&q))
        })
        .take(25)
        .cloned()
        .collect();
    ui.label(
        RichText::new(format!("FLIGHTS ({})", state.flights.len()))
            .size(9.5)
            .strong()
            .monospace()
            .color(theme.muted()),
    );
    for f in &filtered_flights {
        let title = f
            .callsign
            .clone()
            .unwrap_or_else(|| format!("ICAO {}", f.icao24));
        let sub = format!(
            "{} · {}",
            f.icao24.to_ascii_uppercase(),
            f.country.as_deref().unwrap_or("ADS-B")
        );
        let right = f
            .velocity_knots
            .map_or("—".to_string(), |v| format!("{} kn", v.round() as i64));
        if directory_row(
            ui,
            theme,
            &title,
            Color32::from_rgb(0x38, 0xbd, 0xf8),
            Some(&sub),
            &right,
            theme.text_2(),
        ) {
            state.focus_point(f.lon, f.lat, 3.2);
            state.selected = Some(GeointSelection::Flight(f.icao24.clone()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn world_countries_geojson_parses_and_triangulates_cleanly() {
        let countries = world_countries();
        assert!(
            countries.len() >= 150,
            "expected >= 150 parsed countries, got {}",
            countries.len()
        );
        for c in countries {
            assert!(!c.rings.is_empty());
            for r in &c.rings {
                assert!(r.points.len() >= 3);
                assert!(!r.triangles.is_empty());
                let max_idx = r.points.len() as u32;
                for &[a, b, c_idx] in &r.triangles {
                    assert!(a < max_idx && b < max_idx && c_idx < max_idx);
                }
            }
        }

        let id = find_country_at(106.8, -6.2).expect("Jakarta should hit Indonesia");
        assert_eq!(id.id, "ID");
        let us = find_country_at(-98.5, 39.8).expect("Central US should hit United States");
        assert_eq!(us.id, "US");
        let jp = find_country_at(136.5, 36.2).expect("Honshu should hit Japan");
        assert_eq!(jp.id, "JP");
    }

    #[test]
    fn parse_maritime_snapshot_and_flights_decode_valid_payloads() {
        let ais_payload = serde_json::json!({
            "version": 1,
            "source": "AIS Stream",
            "status": "connected",
            "generated_at_ms": 1_700_000_000_000_i64,
            "stale_after_ms": 300_000_i64,
            "expires_after_ms": 600_000_i64,
            "coverage": [[95.0, -8.0, 110.0, 8.0]],
            "vessels": [
                {
                    "mmsi": 525001234,
                    "lat": 1.25,
                    "lon": 103.8,
                    "position_at_ms": 1_699_999_950_000_i64,
                    "position_time_source": "provider",
                    "name": "ORCA TANKER",
                    "sog": 14.2,
                    "cog": 112.0,
                    "type_code": 80
                },
                {
                    "mmsi": 525009999,
                    "lat": 1.3,
                    "lon": 104.1,
                    "position_at_ms": 1_699_999_900_000_i64,
                    "position_time_source": "received",
                    "name": "DOCKED BARGE",
                    "sog": 0.2,
                    "nav_status": 5,
                    "type_code": 70
                }
            ]
        });
        let flights_payload = serde_json::json!({
            "flights": [
                {
                    "icao24": "8a04c1",
                    "callsign": "GIA820",
                    "country": "B773",
                    "lon": 104.5,
                    "lat": 1.8,
                    "altitudeM": 9753.0,
                    "velocityKnots": 430.0,
                    "heading": 340.0,
                    "onGround": false
                }
            ]
        });

        let mut state = GlobalMapState::default();
        state.on_maritime_loaded(Ok(ais_payload));
        state.on_flights_loaded(Ok(flights_payload));

        assert_eq!(state.ais_status, AisFeedStatus::Polling);
        assert_eq!(state.flights.len(), 1);
        assert_eq!(state.filtered_vessels().len(), 2);

        state.underway_only = true;
        let underway = state.filtered_vessels();
        assert_eq!(underway.len(), 1);
        assert_eq!(underway[0].mmsi, 525_001_234);

        state.underway_only = false;
        state.vessel_category = Some(VesselCategory::Tanker);
        assert_eq!(state.filtered_vessels().len(), 1);
    }

    fn push_shape_texts(shape: &egui::epaint::Shape, out: &mut Vec<(String, Rect)>) {
        match shape {
            egui::epaint::Shape::Vec(list) => {
                for child in list {
                    push_shape_texts(child, out);
                }
            }
            egui::epaint::Shape::Text(t) => {
                out.push((t.galley.text().to_string(), t.visual_bounding_rect()));
            }
            _ => {}
        }
    }

    fn collect_text_rects(shapes: &[egui::epaint::ClippedShape]) -> Vec<(String, Rect)> {
        let mut out = Vec::new();
        for clipped in shapes {
            push_shape_texts(&clipped.shape, &mut out);
        }
        out
    }

    #[test]
    fn global_map_renders_cleanly_without_horizontal_overflow() {
        let theme = OrcaTheme::default();
        let mut state = GlobalMapState::default();
        state.on_maritime_loaded(Ok(serde_json::json!({
            "version": 1,
            "source": "AIS Stream",
            "status": "connected",
            "generated_at_ms": 1_700_000_000_000_i64,
            "stale_after_ms": 300_000_i64,
            "expires_after_ms": 600_000_i64,
            "coverage": [[-180.0, -85.0, 180.0, 85.0]],
            "vessels": [
                {
                    "mmsi": 525001234,
                    "lat": 1.25,
                    "lon": 103.8,
                    "position_at_ms": 1_699_999_990_000_i64,
                    "position_time_source": "provider",
                    "name": "ORCA TANKER",
                    "sog": 14.2,
                    "type_code": 80
                }
            ]
        })));
        state.on_flights_loaded(Ok(serde_json::json!({
            "flights": [{
                "icao24": "8a04c1",
                "callsign": "GIA820",
                "country": "B773",
                "lon": 104.5,
                "lat": 1.8,
                "altitudeM": 9753.0,
                "velocityKnots": 430.0,
                "heading": 340.0,
                "onGround": false
            }]
        })));

        let scenarios = [
            (false, false, None),
            (
                true,
                false,
                Some(GeointSelection::Country {
                    id: "ID".to_string(),
                    name: "Indonesia".to_string(),
                }),
            ),
            (false, true, Some(GeointSelection::Chokepoint("hormuz"))),
        ];

        for (macro_on, show_insp_narrow, selection) in scenarios {
            for vw in [1440.0_f32, 1280.0_f32, 960.0_f32, 760.0_f32] {
                state.layers.macro_overlay = macro_on;
                state.narrow_show_inspector = show_insp_narrow;
                state.selected = selection.clone();
                let ctx = egui::Context::default();
                let mut inner_w_observed = 0.0_f32;
                let mut texts = Vec::new();
                for _ in 0..2 {
                    let input = egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            Pos2::ZERO,
                            vec2(vw, 820.0),
                        )),
                        ..Default::default()
                    };
                    let full_output = ctx.run_ui(input, |ui| {
                        egui::CentralPanel::default()
                            .frame(Frame::NONE.inner_margin(Margin::symmetric(10, 6)))
                            .show(ui, |ui| {
                                let _ = render_global_map_view(ui, &theme, &mut state);
                                inner_w_observed = ui.min_rect().width();
                            });
                    });
                    texts = collect_text_rects(&full_output.shapes);
                    full_output.drop_without_applying_deltas();
                }

                let budget = vw - 20.0;
                assert!(
                    inner_w_observed <= budget + 0.5,
                    "global map overflow at vw={vw}, macro={macro_on}: inner_w={inner_w_observed}, budget={budget}"
                );
                assert!(
                    texts
                        .iter()
                        .any(|(t, _)| t.contains("GLOBAL GEOPOLITICAL & LOGISTICS RADAR")),
                    "missing Global Map header at vw={vw}"
                );
                if vw >= 880.0 {
                    assert!(
                        texts.iter().any(|(t, _)| t.contains("INSPECTOR")),
                        "missing desktop inspector header at vw={vw}"
                    );
                }
            }
        }
    }

    #[test]
    fn visible_tile_projection_and_lru_cache_eviction_work_cleanly() {
        let map_rect = Rect::from_min_size(Pos2::ZERO, vec2(900.0, 560.0));
        let cam = MapCamera::default();
        let tiles = compute_visible_tiles(map_rect, &cam, true, false);
        let label_tiles = compute_visible_tiles(map_rect, &cam, true, true);
        assert!(!tiles.is_empty());
        assert_eq!(tiles.len(), label_tiles.len());
        let dark_sample = MapTileKey {
            dark: true,
            labels: false,
            z: 2,
            x: 3,
            y: 1,
        };
        let light_sample = MapTileKey {
            dark: false,
            labels: false,
            z: 2,
            x: 3,
            y: 1,
        };
        let dark_ref = MapTileKey {
            dark: true,
            labels: true,
            z: 2,
            x: 3,
            y: 1,
        };
        let light_ref = MapTileKey {
            dark: false,
            labels: true,
            z: 2,
            x: 3,
            y: 1,
        };
        assert_eq!(
            dark_sample.tile_url(),
            "https://services.arcgisonline.com/ArcGIS/rest/services/Canvas/World_Dark_Gray_Base/MapServer/tile/2/1/3"
        );
        assert_eq!(
            light_sample.tile_url(),
            "https://services.arcgisonline.com/ArcGIS/rest/services/Canvas/World_Light_Gray_Base/MapServer/tile/2/1/3"
        );
        assert_eq!(
            dark_ref.tile_url(),
            "https://services.arcgisonline.com/ArcGIS/rest/services/Canvas/World_Dark_Gray_Reference/MapServer/tile/2/1/3"
        );
        assert_eq!(
            light_ref.tile_url(),
            "https://services.arcgisonline.com/ArcGIS/rest/services/Canvas/World_Light_Gray_Reference/MapServer/tile/2/1/3"
        );
        assert_eq!(dark_sample.cache_rel_path(), "esri-v1/dark/2_1_3.jpg");
        assert_eq!(dark_ref.cache_rel_path(), "esri-v1/dark-ref/2_1_3.png");
        assert!(tiles.iter().all(|(k, _)| !k.labels && k.z >= 1 && k.z <= 9 && k.x < (1 << k.z) && k.y < (1 << k.z)));
        assert!(label_tiles.iter().all(|(k, _)| k.labels && k.tile_url().contains("World_Dark_Gray_Reference")));
        assert!(tiles[0].0.tile_url().starts_with("https://services.arcgisonline.com/"));
        assert!(tiles[0].0.tile_url().contains("World_Dark_Gray_Base"));

        let ctx = egui::Context::default();
        let mut cache = MapTileCache::default();
        let overflow = (MAX_MAP_TILE_CACHE + 16) as u32;
        for idx in 0..overflow {
            let key = MapTileKey {
                dark: true,
                labels: false,
                z: 8,
                x: idx,
                y: idx,
            };
            cache.queue_if_needed(key);
        }
        let batch = cache.drain_pending_requests(10);
        assert_eq!(batch.len(), 10);
        for key in (0..overflow).map(|idx| MapTileKey {
            dark: true,
            labels: false,
            z: 8,
            x: idx,
            y: idx,
        }) {
            cache.insert_decoded(
                &ctx,
                key,
                egui::ColorImage::filled([2, 2], Color32::DARK_GRAY),
            );
        }
        assert_eq!(cache.len(), MAX_MAP_TILE_CACHE);
    }
}
