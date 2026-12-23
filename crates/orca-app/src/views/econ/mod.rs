pub mod anomalies_timemachine;
pub mod commodities;
pub mod contagion;
pub mod corporate_food;
mod feeds;
pub mod geospatial;
mod monitor;
mod panel;
pub mod series_chart;
#[cfg(test)]
mod tests;

use std::collections::HashSet;
use std::sync::Arc;

use chrono::{Datelike, NaiveDate};
use egui::{CornerRadius, Frame, Margin, RichText, Stroke};
use orca_core::econ::feeds::{Feed, RegionalLight};
use orca_core::econ::{EconFreshness, DEFAULT_ECON_DATASET_ID};
use orca_econ::analytics::{
    detect_anomalies, point_in_time_series, AnomalyConfig, DependencyEdge, ShockKind,
};
use orca_econ::models::{
    CommodityRecord, CorporateEntity, CorporateRelationship, EconomicAnomaly, EnergyRecord,
    FoodPriceRecord, IndicatorMeta, NightlightCell, Observation, ProviderStatusInfo,
};
#[cfg(test)]
use orca_econ::models::{DataQualityFlag, Frequency, SeasonalAdjustment, Unit};
use orca_econ::providers::world_bank_default_indicators;
use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::theme::OrcaTheme;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SeriesTransform {
    #[default]
    Raw,
    YoYPct,
    Rebase100,
    Sma3,
    ZScore,
    LinearTrend,
}

impl SeriesTransform {
    pub const ALL: [Self; 6] = [
        Self::Raw,
        Self::YoYPct,
        Self::Rebase100,
        Self::Sma3,
        Self::ZScore,
        Self::LinearTrend,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            Self::Raw => "RAW",
            Self::YoYPct => "YoY %",
            Self::Rebase100 => "REBASE 100",
            Self::Sma3 => "SMA(3)",
            Self::ZScore => "Z-SCORE",
            Self::LinearTrend => "TREND",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EconDeskAction {
    LoadLocal {
        dataset_id: String,
        countries: Vec<String>,
        indicator: String,
    },
    SyncRemote {
        dataset_id: String,
        countries: Vec<String>,
        indicator: String,
        force_full: bool,
    },
    TogglePin {
        dataset_id: String,
        pinned: bool,
    },
    SetOffline(bool),
    RefreshFeeds,
}

#[derive(Debug)]
pub struct EconDeskState {
    scroll_to_chart: bool,
    monitor: monitor::Monitor,
    pub selected_dataset: String,
    pub selected_indicator: String,
    pub selected_countries: Vec<String>,
    pub transform: SeriesTransform,
    pub offline_mode: bool,
    pub pinned: bool,
    pub freshness: EconFreshness,
    pub status_note: String,
    pub backend_url: String,
    pub initialized: bool,

    // Immutable Arc snapshot pushed from background EconService (zero UI-thread I/O).
    pub observations: Arc<Vec<Observation>>,
    pub providers: Vec<ProviderStatusInfo>,
    pub energy: HashMap<Feed, Vec<EnergyRecord>>,
    pub regions: Vec<RegionalLight>,
    pub datasets: Vec<orca_econ::models::DatasetMetadata>,
    pub last_feed_refresh: Option<Instant>,
    pub preview: bool,
    pub mineral: String,
    feed_status: HashMap<Feed, feeds::Status>,
    pub minerals: Vec<CommodityRecord>,
    pub corporate_entities: Vec<CorporateEntity>,
    pub corporate_relationships: Vec<CorporateRelationship>,
    pub food_prices: Vec<FoodPriceRecord>,
    pub nightlights: Vec<NightlightCell>,

    // Cached derived analytics updated only when dirty (never recomputed unnecessarily on repaint).
    pub cached_anomalies: Vec<EconomicAnomaly>,
    pub anomaly_threshold: f64,
    pub anomalies_dirty: bool,
    pub time_machine_year: i32,
    pub time_machine_note: String,
    pub time_machine_count: usize,

    // Contagion simulator inputs & edges.
    pub shock_origin: String,
    pub shock_kind: ShockKind,
    pub shock_magnitude_pct: f64,
    pub shock_damping: f64,
    pub shock_hops: usize,
    pub contagion_edges: Vec<DependencyEdge>,

    // Geospatial viewport controls.
    pub geo_zoom: f32,
    pub geo_center_lat: f32,
    pub geo_center_lon: f32,
    pub geo_show_food: bool,
    pub geo_show_nightlights: bool,

    // Cached catalogs.
    pub indicators: Vec<IndicatorMeta>,
    pub hidden_countries: HashSet<String>,
}

impl Default for EconDeskState {
    fn default() -> Self {
        Self {
            scroll_to_chart: false,
            monitor: monitor::Monitor::default(),
            selected_dataset: DEFAULT_ECON_DATASET_ID.to_string(),
            selected_indicator: "NY.GDP.MKTP.CD".to_string(),
            selected_countries: vec!["USA".to_string(), "IDN".to_string(), "CHN".to_string()],
            transform: SeriesTransform::Raw,
            offline_mode: false,
            pinned: false,
            freshness: EconFreshness::Empty,
            status_note: "Loading cached macro data…".into(),
            backend_url: String::new(),
            initialized: false,
            observations: Arc::new(Vec::new()),
            providers: Vec::new(),
            energy: HashMap::new(),
            regions: Vec::new(),
            datasets: Vec::new(),
            last_feed_refresh: None,
            preview: false,
            mineral: String::new(),
            feed_status: HashMap::new(),
            minerals: Vec::new(),
            corporate_entities: Vec::new(),
            corporate_relationships: Vec::new(),
            food_prices: Vec::new(),
            nightlights: Vec::new(),
            cached_anomalies: Vec::new(),
            anomaly_threshold: 2.5,
            anomalies_dirty: true,
            time_machine_year: chrono::Utc::now().year(),
            time_machine_note: String::new(),
            time_machine_count: 0,
            shock_origin: "ENERGY_SUPPLY".to_string(),
            shock_kind: ShockKind::SupplyDisruption,
            shock_magnitude_pct: 15.0,
            shock_damping: 0.75,
            shock_hops: 3,
            contagion_edges: vec![
                DependencyEdge {
                    from: "ENERGY_SUPPLY".into(),
                    to: "TRANSPORT_COST".into(),
                    weight: 0.55,
                    channel: "Fuel pass-through".into(),
                    assumption: "Illustrative logistics sensitivity (user editable scenario)"
                        .into(),
                },
                DependencyEdge {
                    from: "TRANSPORT_COST".into(),
                    to: "FOOD_CPI".into(),
                    weight: 0.40,
                    channel: "Distribution cost".into(),
                    assumption: "Illustrative regional food pass-through".into(),
                },
                DependencyEdge {
                    from: "ENERGY_SUPPLY".into(),
                    to: "INDUSTRIAL_OUTPUT".into(),
                    weight: -0.35,
                    channel: "Input cost drag".into(),
                    assumption: "Illustrative negative margin effect".into(),
                },
                DependencyEdge {
                    from: "INDUSTRIAL_OUTPUT".into(),
                    to: "GDP_PROXY".into(),
                    weight: 0.45,
                    channel: "Value-added share".into(),
                    assumption: "Illustrative macro weight".into(),
                },
            ],
            geo_zoom: 2.0,
            geo_center_lat: 0.0,
            geo_center_lon: 20.0,
            geo_show_food: true,
            geo_show_nightlights: true,
            indicators: world_bank_default_indicators(),
            hidden_countries: HashSet::new(),
        }
    }
}

impl EconDeskState {
    pub fn apply_series_update(
        &mut self,
        observations: Arc<Vec<Observation>>,
        freshness: EconFreshness,
        note: String,
    ) {
        self.observations = observations;
        self.freshness = freshness;
        self.status_note = note;
        self.anomalies_dirty = true;
    }

    pub fn ensure_derived_fresh(&mut self) {
        if !self.anomalies_dirty {
            return;
        }
        let cfg = AnomalyConfig {
            robust_z_threshold: self.anomaly_threshold,
            ..Default::default()
        };
        self.cached_anomalies = detect_anomalies(&self.observations, &cfg);
        let as_of = NaiveDate::from_ymd_opt(self.time_machine_year, 12, 31)
            .unwrap_or_else(|| NaiveDate::from_ymd_opt(2025, 12, 31).unwrap());
        let tm = point_in_time_series(&self.observations, as_of);
        self.time_machine_count = tm.observations.len();
        self.time_machine_note = tm.note;
        self.anomalies_dirty = false;
    }

    /// Populates explicitly tagged `SIMULATED` demonstration series ONLY when running tests.
    #[cfg(test)]
    pub fn seed_test_observations(&mut self) {
        let mut obs = Vec::new();
        for country in ["USA", "IDN", "CHN"] {
            for yr in 2015..=2024 {
                let base = match country {
                    "USA" => 18_000.0,
                    "CHN" => 11_000.0,
                    _ => 900.0,
                };
                let val = if yr == 2024 && country == "IDN" {
                    Some(base * 2.8)
                } else {
                    Some(base * (1.0 + (yr - 2015) as f64 * 0.04))
                };
                obs.push(Observation {
                    obs_id: format!("{country}_{yr}"),
                    dataset_id: "wb_macro_core".into(),
                    country_iso3: country.into(),
                    region_code: None,
                    indicator_code: "NY.GDP.MKTP.CD".into(),
                    observation_date: NaiveDate::from_ymd_opt(yr, 12, 31).unwrap(),
                    publication_date: None,
                    revision_date: None,
                    value: val,
                    exact_value: None,
                    currency: Some("USD".into()),
                    unit: Unit::UsdBillions,
                    frequency: Frequency::Annual,
                    seasonal_adjustment: SeasonalAdjustment::NotAdjusted,
                    quality: DataQualityFlag::Simulated,
                    confidence_low: None,
                    confidence_high: None,
                    source_attribution: "Unit test fixture".into(),
                    dataset_version: 1,
                });
            }
        }
        self.observations = Arc::new(obs);
        self.anomalies_dirty = true;
    }
}

pub fn render_econ_intelligence_view(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    state: &mut EconDeskState,
) -> Vec<EconDeskAction> {
    let mut actions = Vec::new();

    let now = Instant::now();
    if !state.initialized || state.feeds_due(now) {
        state.initialized = true;
        state.schedule_feeds(&mut actions);
        actions.push(EconDeskAction::LoadLocal {
            dataset_id: state.selected_dataset.clone(),
            countries: state.selected_countries.clone(),
            indicator: state.selected_indicator.clone(),
        });
    }
    if !state.offline_mode && !state.preview {
        ui.ctx().request_repaint_after(
            Duration::from_secs(900).saturating_sub(
                state
                    .last_feed_refresh
                    .map_or(Duration::ZERO, |t| t.elapsed()),
            ),
        );
    }
    state.ensure_derived_fresh();

    // Keep sync actions accessible while the dashboard scrolls.
    Frame::NONE
        .fill(theme.bar())
        .stroke(Stroke::new(1.0, theme.line()))
        .corner_radius(CornerRadius::same(3))
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
                ui.label(
                    RichText::new("ECON  /  ECONOMIC MONITOR")
                        .size(11.5)
                        .monospace()
                        .strong()
                        .color(theme.text()),
                );
                ui.separator();
                if ui
                    .add_enabled(
                        !state.offline_mode
                            && !state.preview
                            && !state.feed_status.values().any(|s| s.pending),
                        egui::Button::new(
                            RichText::new("SYNC")
                                .size(9.5)
                                .strong()
                                .monospace()
                                .color(theme.on_accent()),
                        )
                        .fill(theme.accent())
                        .corner_radius(CornerRadius::same(2)),
                    )
                    .clicked()
                {
                    state.schedule_feeds(&mut actions);
                    actions.push(EconDeskAction::SyncRemote {
                        dataset_id: state.selected_dataset.clone(),
                        countries: state.selected_countries.clone(),
                        indicator: state.selected_indicator.clone(),
                        force_full: false,
                    });
                }

                let pin_label = if state.pinned { "PINNED" } else { "PIN" };
                if ui
                    .add(
                        egui::Button::new(RichText::new(pin_label).size(9.0).monospace().color(
                            if state.pinned {
                                theme.accent()
                            } else {
                                theme.muted()
                            },
                        ))
                        .fill(theme.bar_2())
                        .stroke(Stroke::new(1.0, theme.line()))
                        .corner_radius(CornerRadius::same(2)),
                    )
                    .clicked()
                {
                    state.pinned = !state.pinned;
                    actions.push(EconDeskAction::TogglePin {
                        dataset_id: state.selected_dataset.clone(),
                        pinned: state.pinned,
                    });
                }

                let off_label = if state.preview {
                    "OFFLINE PREVIEW"
                } else if state.offline_mode {
                    "OFFLINE ON"
                } else {
                    "ONLINE"
                };
                if ui
                    .add_enabled(
                        !state.preview,
                        egui::Button::new(RichText::new(off_label).size(9.0).monospace().color(
                            if state.offline_mode {
                                theme.warn()
                            } else {
                                theme.up()
                            },
                        ))
                        .fill(theme.bar_2())
                        .stroke(Stroke::new(1.0, theme.line()))
                        .corner_radius(CornerRadius::same(2)),
                    )
                    .clicked()
                {
                    state.offline_mode = !state.offline_mode;
                    state.initialized = false;
                    actions.push(EconDeskAction::SetOffline(state.offline_mode));
                }

                let (badge, badge_col) = match &state.freshness {
                    EconFreshness::Empty => ("WB: EMPTY CACHE", theme.muted()),
                    EconFreshness::LocalCache { version, seq } => (
                        match version {
                            0 => "LOCAL CACHE",
                            _ => {
                                let _ = seq;
                                "CACHED"
                            }
                        },
                        theme.text_2(),
                    ),
                    EconFreshness::Syncing { .. } => ("SYNCING...", theme.warn()),
                    EconFreshness::Synced { delta_applied, .. } => {
                        if *delta_applied {
                            ("DELTA SYNCED", theme.up())
                        } else {
                            ("SYNCED", theme.up())
                        }
                    }
                    EconFreshness::Offline { .. } => ("OFFLINE FALLBACK", theme.warn()),
                };
                ui.label(
                    RichText::new(badge)
                        .size(9.0)
                        .strong()
                        .monospace()
                        .color(badge_col),
                );
                ui.add(
                    egui::Label::new(
                        RichText::new(&state.status_note)
                            .size(10.0)
                            .color(theme.text_2()),
                    )
                    .truncate(),
                )
                .on_hover_text(format!("{}\n{}", state.status_note, state.backend_url));
            });
        });

    ui.add_space(6.0);

    egui::ScrollArea::vertical()
        .id_salt("econ_dashboard")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(6., 5.);
            let n = if ui.available_width() >= 920. { 2 } else { 1 };
            ui.columns(n, |cols| {
                monitor::ledger(&mut cols[0], theme, state);
                monitor::inspector(&mut cols[n - 1], theme, state);
                let chart = &mut cols[0];
                if std::mem::take(&mut state.scroll_to_chart) {
                    chart.scroll_to_cursor(Some(egui::Align::TOP));
                }
                series_chart::render(chart, theme, state, &mut actions);
                let feeds = &mut cols[n - 1];
                commodities::render(feeds, theme, state);
                corporate_food::render(feeds, theme, state);
                geospatial::render(feeds, theme, state);
                anomalies_timemachine::render(&mut cols[0], theme, state);
                contagion::render(&mut cols[0], theme, state);
                monitor::coverage(&mut cols[n - 1], theme, state);
                series_chart::sources(&mut cols[n - 1], theme, state);
                commodities::history(&mut cols[0], theme, state);
            });
        });

    actions
}
