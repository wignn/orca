use chrono::{DateTime, Utc};
use egui::{Align, ComboBox, CornerRadius, Frame, Layout, Margin, RichText, Stroke};
use serde_json::Value;

use crate::theme::OrcaTheme;
use crate::views::alpha::workspace::{render_code_badge, terminal_button};

const DEFAULT_BENCHMARKS: [&str; 6] = [
    "BTCUSDT_PERP",
    "ETHUSDT_PERP",
    "SOLUSDT_PERP",
    "XAUUSD",
    "NAS100",
    "EURUSD",
];

const DEFAULT_UNIVERSE: [&str; 10] = [
    "BTCUSDT_PERP",
    "ETHUSDT_PERP",
    "SOLUSDT_PERP",
    "BNBUSDT_PERP",
    "XRPUSDT_PERP",
    "ADAUSDT_PERP",
    "XAUUSD",
    "EURUSD",
    "NAS100",
    "US30",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ResearchTab {
    #[default]
    Scan,
    Strength,
    Corr,
    Coverage,
}

impl ResearchTab {
    pub const ALL: [Self; 4] = [Self::Scan, Self::Strength, Self::Corr, Self::Coverage];

    pub fn label(self) -> &'static str {
        match self {
            Self::Scan => "SCANNER",
            Self::Strength => "STRENGTH",
            Self::Corr => "CORRELATION",
            Self::Coverage => "COVERAGE",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ResearchScanRow {
    pub symbol: String,
    pub samples: usize,
    pub last_close_ms: Option<u64>,
    pub coverage: String,
    pub return_pct: Option<f64>,
    pub relative_volume: Option<f64>,
    pub breakout: Option<bool>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ResearchStrengthRow {
    pub symbol: String,
    pub samples: usize,
    pub matched_closes: usize,
    pub first_close_ms: Option<u64>,
    pub last_close_ms: Option<u64>,
    pub return_pct: Option<f64>,
    pub excess_pct_points: Option<f64>,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ResearchPairRow {
    pub left: String,
    pub right: String,
    pub correlation: Option<f64>,
    pub samples: usize,
    pub window_days: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ResearchReport {
    pub source: String,
    pub as_of_ms: u64,
    pub benchmark: String,
    pub window_days: u64,
    pub window_start_close_ms: Option<u64>,
    pub window_end_close_ms: Option<u64>,
    pub benchmark_samples: usize,
    pub benchmark_return_pct: Option<f64>,
    pub scan: Vec<ResearchScanRow>,
    pub strength: Vec<ResearchStrengthRow>,
    pub pairs: Vec<ResearchPairRow>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResearchAction {
    RunResearch {
        benchmark: String,
        symbols: Vec<String>,
    },
    OpenSymbol(String),
}

#[derive(Debug, Clone)]
pub struct ResearchViewState {
    pub benchmark: String,
    pub universe: Vec<String>,
    pub active_tab: ResearchTab,
    pub syncing: bool,
    pub report: Option<ResearchReport>,
    pub error: Option<String>,
    pub last_request_key: Option<String>,
}

impl Default for ResearchViewState {
    fn default() -> Self {
        Self {
            benchmark: "BTCUSDT_PERP".to_string(),
            universe: DEFAULT_UNIVERSE.iter().map(|s| (*s).to_string()).collect(),
            active_tab: ResearchTab::Scan,
            syncing: false,
            report: None,
            error: None,
            last_request_key: None,
        }
    }
}

impl ResearchViewState {
    pub fn request_symbols(&self, catalog: &[String]) -> Vec<String> {
        let mut ordered = Vec::new();
        let bench = self.benchmark.trim().to_ascii_uppercase();
        if !bench.is_empty() {
            ordered.push(bench);
        }
        for sym in self.universe.iter().chain(catalog.iter()) {
            let clean = sym.trim().to_ascii_uppercase();
            if clean.is_empty() || ordered.iter().any(|s| s == &clean) {
                continue;
            }
            ordered.push(clean);
            if ordered.len() >= 18 {
                break;
            }
        }
        ordered
    }

    pub fn benchmark_choices(&self, catalog: &[String]) -> Vec<String> {
        let mut choices = Vec::new();
        for sym in std::iter::once(self.benchmark.as_str())
            .chain(DEFAULT_BENCHMARKS.iter().copied())
            .chain(self.universe.iter().map(String::as_str))
            .chain(catalog.iter().map(String::as_str))
        {
            let clean = sym.trim().to_ascii_uppercase();
            if !clean.is_empty() && !choices.iter().any(|c| c == &clean) {
                choices.push(clean);
            }
            if choices.len() >= 20 {
                break;
            }
        }
        choices
    }

    pub fn on_research_loaded(&mut self, request_key: String, result: Result<Value, String>) {
        if let Some(expected) = self.last_request_key.as_deref() {
            if expected != request_key {
                return;
            }
        }
        self.syncing = false;
        match result {
            Ok(payload) => match decode_research_report(&payload) {
                Ok(report) => {
                    self.report = Some(report);
                    self.error = None;
                }
                Err(err) => {
                    self.error = Some(err);
                }
            },
            Err(err) => {
                self.error = Some(err);
            }
        }
    }
}

pub fn decode_research_report(raw: &Value) -> Result<ResearchReport, String> {
    let obj = raw
        .as_object()
        .ok_or_else(|| "Research payload must be a JSON object".to_string())?;
    let benchmark = obj
        .get("benchmark")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Research payload missing benchmark symbol".to_string())?
        .to_string();

    let source = obj
        .get("source")
        .and_then(Value::as_str)
        .unwrap_or("PIA")
        .to_string();
    let as_of_ms = obj.get("asOfMs").and_then(Value::as_u64).unwrap_or(0);
    let window_days = obj.get("windowDays").and_then(Value::as_u64).unwrap_or(30);
    let window_start_close_ms = obj.get("windowStartCloseMs").and_then(Value::as_u64);
    let window_end_close_ms = obj.get("windowEndCloseMs").and_then(Value::as_u64);
    let benchmark_samples = obj
        .get("benchmarkSamples")
        .and_then(Value::as_u64)
        .unwrap_or(0) as usize;
    let benchmark_return_pct = obj.get("benchmarkReturnPct").and_then(Value::as_f64);

    let scan = obj
        .get("scan")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|row| {
                    let sym = row.get("symbol").and_then(Value::as_str)?.trim();
                    if sym.is_empty() {
                        return None;
                    }
                    Some(ResearchScanRow {
                        symbol: sym.to_string(),
                        samples: row.get("samples").and_then(Value::as_u64).unwrap_or(0) as usize,
                        last_close_ms: row.get("lastCloseMs").and_then(Value::as_u64),
                        coverage: row
                            .get("coverage")
                            .and_then(Value::as_str)
                            .unwrap_or("unavailable")
                            .to_string(),
                        return_pct: row.get("returnPct").and_then(Value::as_f64),
                        relative_volume: row.get("relativeVolume").and_then(Value::as_f64),
                        breakout: row.get("breakout").and_then(Value::as_bool),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let strength = obj
        .get("strength")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|row| {
                    let sym = row.get("symbol").and_then(Value::as_str)?.trim();
                    if sym.is_empty() {
                        return None;
                    }
                    Some(ResearchStrengthRow {
                        symbol: sym.to_string(),
                        samples: row.get("samples").and_then(Value::as_u64).unwrap_or(0) as usize,
                        matched_closes: row
                            .get("matchedCloses")
                            .and_then(Value::as_u64)
                            .unwrap_or(0) as usize,
                        first_close_ms: row.get("firstCloseMs").and_then(Value::as_u64),
                        last_close_ms: row.get("lastCloseMs").and_then(Value::as_u64),
                        return_pct: row.get("returnPct").and_then(Value::as_f64),
                        excess_pct_points: row.get("excessPctPoints").and_then(Value::as_f64),
                        reason: row
                            .get("reason")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let pairs = obj
        .get("pairs")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|row| {
                    let left = row.get("left").and_then(Value::as_str)?.trim();
                    let right = row.get("right").and_then(Value::as_str)?.trim();
                    if left.is_empty() || right.is_empty() {
                        return None;
                    }
                    Some(ResearchPairRow {
                        left: left.to_string(),
                        right: right.to_string(),
                        correlation: row.get("correlation").and_then(Value::as_f64),
                        samples: row.get("samples").and_then(Value::as_u64).unwrap_or(0) as usize,
                        window_days: row.get("windowDays").and_then(Value::as_u64).unwrap_or(30),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    Ok(ResearchReport {
        source,
        as_of_ms,
        benchmark,
        window_days,
        window_start_close_ms,
        window_end_close_ms,
        benchmark_samples,
        benchmark_return_pct,
        scan,
        strength,
        pairs,
    })
}

fn format_utc_date(ms: Option<u64>) -> String {
    let Some(ms) = ms.and_then(|v| i64::try_from(v).ok()) else {
        return "—".to_string();
    };
    DateTime::<Utc>::from_timestamp_millis(ms)
        .map(|dt| dt.format("%Y-%m-%d").to_string())
        .unwrap_or_else(|| "—".to_string())
}

fn format_pct(v: Option<f64>) -> String {
    match v {
        Some(n) if n.is_finite() => format!("{n:+.2}%"),
        _ => "—".to_string(),
    }
}

pub fn render_research_view(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    state: &mut ResearchViewState,
    catalog: &[String],
    research_enabled: bool,
) -> Vec<ResearchAction> {
    let mut actions = Vec::new();
    let choices = state.benchmark_choices(catalog);
    let mut selected_benchmark_changed = false;

    Frame::NONE
        .fill(theme.bar())
        .stroke(Stroke::new(1.0, theme.line()))
        .inner_margin(Margin::symmetric(8, 5))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                render_code_badge(ui, theme, "RESEARCH", 22.0, theme.accent());
                ui.label(
                    RichText::new("PRIVATE RESEARCH & RELATIVE STRENGTH")
                        .size(11.5)
                        .strong()
                        .monospace()
                        .color(theme.text()),
                );

                ui.separator();
                ui.label(
                    RichText::new("BENCHMARK:")
                        .size(10.0)
                        .monospace()
                        .color(theme.muted()),
                );
                let prev_bench = state.benchmark.clone();
                ComboBox::from_id_salt("research_benchmark_selector")
                    .selected_text(
                        RichText::new(&state.benchmark)
                            .size(10.5)
                            .monospace()
                            .color(theme.accent()),
                    )
                    .width(136.0)
                    .show_ui(ui, |ui| {
                        for sym in &choices {
                            ui.selectable_value(&mut state.benchmark, sym.clone(), sym);
                        }
                    });
                if state.benchmark != prev_bench {
                    selected_benchmark_changed = true;
                }

                if ui
                    .add_enabled(
                        !state.syncing,
                        terminal_button(
                            theme,
                            if state.syncing {
                                "RUNNING…"
                            } else {
                                "REFRESH RESEARCH"
                            },
                            state.syncing,
                        ),
                    )
                    .clicked()
                    || selected_benchmark_changed
                {
                    let symbols = state.request_symbols(catalog);
                    actions.push(ResearchAction::RunResearch {
                        benchmark: state.benchmark.clone(),
                        symbols,
                    });
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let badge_txt = if state.syncing {
                        "COMPUTING"
                    } else if research_enabled {
                        "OPT-IN ACTIVE"
                    } else {
                        "ORCA_RESEARCH=1 REQUIRED"
                    };
                    let badge_col = if state.syncing {
                        theme.accent()
                    } else if research_enabled {
                        theme.up()
                    } else {
                        theme.warn()
                    };
                    ui.label(
                        RichText::new(badge_txt)
                            .size(10.0)
                            .monospace()
                            .strong()
                            .color(badge_col),
                    );
                });
            });
        });

    ui.add_space(6.0);

    if let Some(err) = state.error.as_deref() {
        Frame::NONE
            .fill(theme.panel())
            .stroke(Stroke::new(1.0, theme.down()))
            .corner_radius(CornerRadius::same(2))
            .inner_margin(Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(format!("Research error: {err}"))
                        .size(11.0)
                        .color(theme.down()),
                );
            });
        ui.add_space(6.0);
    }

    if let Some(report) = &state.report {
        Frame::NONE
            .fill(theme.panel())
            .stroke(Stroke::new(1.0, theme.line()))
            .corner_radius(CornerRadius::same(2))
            .inner_margin(Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 14.0;
                    ui.label(
                        RichText::new(format!("SOURCE: {}", report.source))
                            .size(10.0)
                            .monospace()
                            .color(theme.accent()),
                    );
                    ui.label(
                        RichText::new(format!(
                            "BENCHMARK: {} ({}, {} samples)",
                            report.benchmark,
                            format_pct(report.benchmark_return_pct),
                            report.benchmark_samples
                        ))
                        .size(10.5)
                        .strong()
                        .monospace()
                        .color(theme.text()),
                    );
                    ui.label(
                        RichText::new(format!(
                            "WINDOW: {}D ({} -> {})",
                            report.window_days,
                            format_utc_date(report.window_start_close_ms),
                            format_utc_date(report.window_end_close_ms)
                        ))
                        .size(10.0)
                        .monospace()
                        .color(theme.muted()),
                    );
                });
            });

        ui.add_space(6.0);
    }

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for tab in ResearchTab::ALL {
            let count = state.report.as_ref().map(|r| match tab {
                ResearchTab::Scan => r.scan.len(),
                ResearchTab::Strength => r.strength.len(),
                ResearchTab::Corr => r.pairs.len(),
                ResearchTab::Coverage => r.scan.len().max(r.strength.len()),
            });
            let text = match count {
                Some(n) => format!("{} ({n})", tab.label()),
                None => tab.label().to_string(),
            };
            if ui
                .add(terminal_button(theme, &text, state.active_tab == tab))
                .clicked()
            {
                state.active_tab = tab;
            }
        }
    });

    ui.add_space(6.0);

    let scroll_h = (ui.available_height() - 28.0).max(120.0);
    Frame::NONE
        .fill(theme.panel())
        .stroke(Stroke::new(1.0, theme.line()))
        .corner_radius(CornerRadius::same(2))
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            ui.set_min_height(scroll_h);
            egui::ScrollArea::vertical()
                .id_salt("research_table_scroll")
                .max_height(scroll_h - 8.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let Some(report) = state.report.clone() else {
                        ui.label(
                            RichText::new(if state.syncing {
                                "Computing benchmark-aligned daily analytics…"
                            } else if !research_enabled {
                                "Private Research is opt-in (set ORCA_RESEARCH=1 and sign in). Click REFRESH RESEARCH once enabled to inspect Scanner, Relative Strength, Correlation, and Coverage."
                            } else {
                                "Click REFRESH RESEARCH to run native multi-symbol research across your watchlist."
                            })
                            .size(11.5)
                            .color(theme.text_2()),
                        );
                        return;
                    };

                    match state.active_tab {
                        ResearchTab::Scan => {
                            egui::Grid::new("research_scan_grid")
                                .num_columns(6)
                                .spacing([16.0, 6.0])
                                .striped(true)
                                .show(ui, |ui| {
                                    for hdr in [
                                        "INSTRUMENT",
                                        "LAST RET",
                                        "REL VOL",
                                        "BREAKOUT",
                                        "SAMPLES",
                                        "COVERAGE",
                                    ] {
                                        ui.label(
                                            RichText::new(hdr)
                                                .size(10.0)
                                                .strong()
                                                .monospace()
                                                .color(theme.muted()),
                                        );
                                    }
                                    ui.end_row();
                                    for row in &report.scan {
                                        if ui
                                            .add(terminal_button(theme, &row.symbol, false))
                                            .clicked()
                                        {
                                            actions.push(ResearchAction::OpenSymbol(
                                                row.symbol.clone(),
                                            ));
                                        }
                                        let ret_col = match row.return_pct {
                                            Some(v) if v >= 0.0 => theme.up(),
                                            Some(_) => theme.down(),
                                            None => theme.muted(),
                                        };
                                        ui.label(
                                            RichText::new(format_pct(row.return_pct))
                                                .size(11.0)
                                                .monospace()
                                                .color(ret_col),
                                        );
                                        ui.label(
                                            RichText::new(match row.relative_volume {
                                                Some(rv) => format!("{rv:.2}x"),
                                                None => "—".to_string(),
                                            })
                                            .size(11.0)
                                            .monospace()
                                            .color(theme.text()),
                                        );
                                        let (bo_txt, bo_col) = match row.breakout {
                                            Some(true) => ("20D HIGH", theme.up()),
                                            Some(false) => ("RANGE", theme.muted()),
                                            None => ("—", theme.muted()),
                                        };
                                        ui.label(
                                            RichText::new(bo_txt)
                                                .size(10.5)
                                                .monospace()
                                                .color(bo_col),
                                        );
                                        ui.label(
                                            RichText::new(row.samples.to_string())
                                                .size(10.5)
                                                .monospace()
                                                .color(theme.text_2()),
                                        );
                                        let cov_col = match row.coverage.as_str() {
                                            "available" => theme.up(),
                                            "partial" => theme.warn(),
                                            _ => theme.down(),
                                        };
                                        ui.label(
                                            RichText::new(row.coverage.to_ascii_uppercase())
                                                .size(10.0)
                                                .monospace()
                                                .color(cov_col),
                                        );
                                        ui.end_row();
                                    }
                                });
                        }
                        ResearchTab::Strength => {
                            egui::Grid::new("research_strength_grid")
                                .num_columns(6)
                                .spacing([16.0, 6.0])
                                .striped(true)
                                .show(ui, |ui| {
                                    for hdr in [
                                        "INSTRUMENT",
                                        "WINDOW RET",
                                        "EXCESS PTS",
                                        "MATCHED",
                                        "SAMPLES",
                                        "STATUS",
                                    ] {
                                        ui.label(
                                            RichText::new(hdr)
                                                .size(10.0)
                                                .strong()
                                                .monospace()
                                                .color(theme.muted()),
                                        );
                                    }
                                    ui.end_row();
                                    for row in &report.strength {
                                        if ui
                                            .add(terminal_button(
                                                theme,
                                                &row.symbol,
                                                row.symbol == report.benchmark,
                                            ))
                                            .clicked()
                                        {
                                            actions.push(ResearchAction::OpenSymbol(
                                                row.symbol.clone(),
                                            ));
                                        }
                                        let ret_col = match row.return_pct {
                                            Some(v) if v >= 0.0 => theme.up(),
                                            Some(_) => theme.down(),
                                            None => theme.muted(),
                                        };
                                        ui.label(
                                            RichText::new(format_pct(row.return_pct))
                                                .size(11.0)
                                                .monospace()
                                                .color(ret_col),
                                        );
                                        let ex_col = match row.excess_pct_points {
                                            Some(v) if v >= 0.0 => theme.up(),
                                            Some(_) => theme.down(),
                                            None => theme.muted(),
                                        };
                                        ui.label(
                                            RichText::new(match row.excess_pct_points {
                                                Some(v) => format!("{v:+.2} pts"),
                                                None => "—".to_string(),
                                            })
                                            .size(11.0)
                                            .strong()
                                            .monospace()
                                            .color(ex_col),
                                        );
                                        ui.label(
                                            RichText::new(row.matched_closes.to_string())
                                                .size(10.5)
                                                .monospace()
                                                .color(theme.text_2()),
                                        );
                                        ui.label(
                                            RichText::new(row.samples.to_string())
                                                .size(10.5)
                                                .monospace()
                                                .color(theme.text_2()),
                                        );
                                        ui.label(
                                            RichText::new(&row.reason)
                                                .size(10.5)
                                                .color(if row.reason == "Comparable" {
                                                    theme.up()
                                                } else {
                                                    theme.muted()
                                                }),
                                        );
                                        ui.end_row();
                                    }
                                });
                        }
                        ResearchTab::Corr => {
                            egui::Grid::new("research_corr_grid")
                                .num_columns(5)
                                .spacing([18.0, 6.0])
                                .striped(true)
                                .show(ui, |ui| {
                                    for hdr in [
                                        "BENCHMARK",
                                        "INSTRUMENT",
                                        "PEARSON R",
                                        "COMMON DAYS",
                                        "WINDOW",
                                    ] {
                                        ui.label(
                                            RichText::new(hdr)
                                                .size(10.0)
                                                .strong()
                                                .monospace()
                                                .color(theme.muted()),
                                        );
                                    }
                                    ui.end_row();
                                    for row in &report.pairs {
                                        ui.label(
                                            RichText::new(&row.left)
                                                .size(10.5)
                                                .monospace()
                                                .color(theme.muted()),
                                        );
                                        if ui
                                            .add(terminal_button(theme, &row.right, false))
                                            .clicked()
                                        {
                                            actions.push(ResearchAction::OpenSymbol(
                                                row.right.clone(),
                                            ));
                                        }
                                        let corr_col = match row.correlation {
                                            Some(r) if r >= 0.5 => theme.up(),
                                            Some(r) if r <= -0.5 => theme.down(),
                                            Some(_) => theme.text(),
                                            None => theme.muted(),
                                        };
                                        ui.label(
                                            RichText::new(match row.correlation {
                                                Some(r) => format!("{r:+.3}"),
                                                None => "INSUFFICIENT".to_string(),
                                            })
                                            .size(11.0)
                                            .strong()
                                            .monospace()
                                            .color(corr_col),
                                        );
                                        ui.label(
                                            RichText::new(row.samples.to_string())
                                                .size(10.5)
                                                .monospace()
                                                .color(theme.text_2()),
                                        );
                                        ui.label(
                                            RichText::new(format!("{}D", row.window_days))
                                                .size(10.5)
                                                .monospace()
                                                .color(theme.muted()),
                                        );
                                        ui.end_row();
                                    }
                                });
                        }
                        ResearchTab::Coverage => {
                            egui::Grid::new("research_coverage_grid")
                                .num_columns(5)
                                .spacing([16.0, 6.0])
                                .striped(true)
                                .show(ui, |ui| {
                                    for hdr in [
                                        "INSTRUMENT",
                                        "LAST CLOSE (UTC)",
                                        "SAMPLES",
                                        "COVERAGE",
                                        "WINDOW NOTE",
                                    ] {
                                        ui.label(
                                            RichText::new(hdr)
                                                .size(10.0)
                                                .strong()
                                                .monospace()
                                                .color(theme.muted()),
                                        );
                                    }
                                    ui.end_row();
                                    for row in &report.scan {
                                        if ui
                                            .add(terminal_button(theme, &row.symbol, false))
                                            .clicked()
                                        {
                                            actions.push(ResearchAction::OpenSymbol(
                                                row.symbol.clone(),
                                            ));
                                        }
                                        ui.label(
                                            RichText::new(format_utc_date(row.last_close_ms))
                                                .size(10.5)
                                                .monospace()
                                                .color(theme.text()),
                                        );
                                        ui.label(
                                            RichText::new(row.samples.to_string())
                                                .size(10.5)
                                                .monospace()
                                                .color(theme.text_2()),
                                        );
                                        ui.label(
                                            RichText::new(row.coverage.to_ascii_uppercase())
                                                .size(10.0)
                                                .monospace()
                                                .color(theme.accent()),
                                        );
                                        let reason = report
                                            .strength
                                            .iter()
                                            .find(|s| s.symbol == row.symbol)
                                            .map(|s| s.reason.as_str())
                                            .unwrap_or("—");
                                        ui.label(
                                            RichText::new(reason)
                                                .size(10.5)
                                                .color(theme.muted()),
                                        );
                                        ui.end_row();
                                    }
                                });
                        }
                    }
                });
        });

    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(
                "RESEARCH WORKSPACE · COMPLETE DAILY BAR WINDOW · NOT INVESTMENT ADVICE",
            )
            .size(9.5)
            .monospace()
            .color(theme.muted()),
        );
    });

    actions
}

#[cfg(test)]
mod tests {
    use super::*;
    use orca_core::private_analytics::compute_research_native;
    use serde_json::json;

    fn daily_series(symbol: &str, end_ms: u64, slope: f64) -> Value {
        const DAY_MS: u64 = 86_400_000;
        let bars: Vec<_> = (0..22)
            .map(|i| {
                let close = 100.0 + i as f64 * slope;
                json!({
                    "startMs": end_ms - (22 - i) * DAY_MS,
                    "high": close + 2.0,
                    "close": close,
                    "volume": 1000.0 + i as f64 * 10.0,
                })
            })
            .collect();
        json!({ "symbol": symbol, "partial": false, "bars": bars })
    }

    #[test]
    fn decodes_research_report_and_renders_all_tabs_cleanly() {
        const DAY_MS: u64 = 86_400_000;
        let end_ms = 20_000 * DAY_MS;
        let raw = compute_research_native(
            end_ms,
            &[
                daily_series("BTCUSDT_PERP", end_ms, 1.0),
                daily_series("SOLUSDT_PERP", end_ms, 2.5),
            ],
        )
        .expect("compute_research_native");

        let mut state = ResearchViewState::default();
        state.last_request_key = Some("req-1".to_string());
        state.on_research_loaded("req-1".to_string(), Ok(raw));
        let report = state.report.as_ref().expect("decoded report");
        assert_eq!(report.benchmark, "BTCUSDT_PERP");
        assert_eq!(report.strength.len(), 2);
        assert_eq!(report.pairs.len(), 1);
        assert_eq!(report.scan.len(), 2);

        let theme = OrcaTheme::default();
        let ctx = egui::Context::default();
        for tab in ResearchTab::ALL {
            state.active_tab = tab;
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1080.0, 680.0),
                )),
                ..Default::default()
            };
            ctx.run_ui(input, |ui| {
                render_research_view(ui, &theme, &mut state, &[], true);
            })
            .drop_without_applying_deltas();
        }
    }
}
