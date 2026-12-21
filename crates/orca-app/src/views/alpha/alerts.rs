use std::collections::HashMap;

use chrono::Utc;
use egui::{Align, CornerRadius, Frame, Layout, Margin, RichText, Stroke, TextEdit};
use egui_charts::model::{LineStyle, PriceLine};
use orca_core::db::StoredAlert;
use orca_core::market_ipc::MarketTick;
use orca_core::Database;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::shell::format_price;
use crate::theme::OrcaTheme;

pub const ALERT_RULES_META_KEY: &str = "orca_alert_rules_v1";

const COOLDOWN_PRESETS_SECS: [u64; 4] = [60, 300, 900, 3600];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlertDirection {
    Above,
    Below,
    PctUp,
    PctDown,
}

impl AlertDirection {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Above => "above",
            Self::Below => "below",
            Self::PctUp => "pct_up",
            Self::PctDown => "pct_down",
        }
    }

    pub fn parse(raw: &str) -> Self {
        let trimmed = raw.trim().to_ascii_lowercase();
        match trimmed.as_str() {
            "below" => Self::Below,
            "pct_up" | "+pct" => Self::PctUp,
            "pct_down" | "-pct" => Self::PctDown,
            _ => Self::Above,
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Above => "ABOVE",
            Self::Below => "BELOW",
            Self::PctUp => "+PCT%",
            Self::PctDown => "-PCT%",
        }
    }

    pub fn is_pct(self) -> bool {
        matches!(self, Self::PctUp | Self::PctDown)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AlertRuleMeta {
    pub recurring: bool,
    pub cooldown_secs: u64,
    pub baseline_price: Option<f64>,
    pub trigger_count: u32,
}

impl Default for AlertRuleMeta {
    fn default() -> Self {
        Self {
            recurring: false,
            cooldown_secs: 300,
            baseline_price: None,
            trigger_count: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct TriggeredAlert {
    pub id: String,
    pub symbol: String,
    pub target_price: f64,
    pub triggered_price: f64,
    pub direction: AlertDirection,
    pub note: Option<String>,
    pub recurring: bool,
    pub target_desc: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum AlertsPanelAction {
    Upsert(StoredAlert),
    Delete(String),
    Reset(String),
    MetaChanged,
    FocusSymbol(String),
}

#[derive(Debug, Clone)]
pub struct AlertsState {
    pub alerts: Vec<StoredAlert>,
    pub rule_meta: HashMap<String, AlertRuleMeta>,
    pub target_price_input: String,
    pub direction: Option<AlertDirection>,
    pub recurring_input: bool,
    pub cooldown_secs_input: u64,
    pub note_input: String,
    pub last_error: Option<String>,
}

impl Default for AlertsState {
    fn default() -> Self {
        Self {
            alerts: Vec::new(),
            rule_meta: HashMap::new(),
            target_price_input: String::new(),
            direction: None,
            recurring_input: false,
            cooldown_secs_input: 300,
            note_input: String::new(),
            last_error: None,
        }
    }
}

fn format_cooldown_label(secs: u64) -> String {
    if secs >= 3600 {
        format!("{}h", secs / 3600)
    } else if secs >= 60 {
        format!("{}m", secs / 60)
    } else {
        format!("{secs}s")
    }
}

impl AlertsState {
    pub fn load_meta_from_db(&mut self, db: &Database) {
        if let Ok(Some(raw)) = db.get_setting(ALERT_RULES_META_KEY) {
            if let Ok(parsed) = serde_json::from_str::<HashMap<String, AlertRuleMeta>>(&raw) {
                self.rule_meta = parsed;
            }
        }
        let valid_ids: std::collections::HashSet<&str> =
            self.alerts.iter().map(|a| a.id.as_str()).collect();
        self.rule_meta.retain(|id, _| valid_ids.contains(id.as_str()));
    }

    pub fn save_meta_to_db(&self, db: &Database) -> Result<(), String> {
        let json = serde_json::to_string(&self.rule_meta)
            .map_err(|e| format!("Failed to serialize alert rule metadata: {e}"))?;
        db.set_setting(ALERT_RULES_META_KEY, &json)
    }

    pub fn add_alert(
        &mut self,
        symbol: &str,
        target_price: f64,
        direction: AlertDirection,
        note: Option<String>,
        now_ms: i64,
    ) -> Result<StoredAlert, String> {
        self.add_alert_with_meta(
            symbol,
            target_price,
            direction,
            note,
            now_ms,
            false,
            300,
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn add_alert_with_meta(
        &mut self,
        symbol: &str,
        target_price: f64,
        direction: AlertDirection,
        note: Option<String>,
        now_ms: i64,
        recurring: bool,
        cooldown_secs: u64,
        baseline_price: Option<f64>,
    ) -> Result<StoredAlert, String> {
        let clean_sym = symbol.trim().to_ascii_uppercase();
        if clean_sym.is_empty() {
            return Err("Alert symbol cannot be empty".to_string());
        }
        if !target_price.is_finite() || target_price <= 0.0 {
            return Err(if direction.is_pct() {
                "Alert percent threshold must be positive".to_string()
            } else {
                "Alert target price must be positive".to_string()
            });
        }
        let clean_note = note
            .map(|n| n.trim().to_string())
            .filter(|n| !n.is_empty());
        let id = Uuid::new_v4().to_string();
        let alert = StoredAlert {
            id: id.clone(),
            symbol: clean_sym,
            target_price,
            direction: direction.as_str().to_string(),
            triggered: false,
            note: clean_note,
            created_at: now_ms,
            triggered_at: None,
        };
        let clean_baseline = baseline_price.filter(|p| p.is_finite() && *p > 0.0);
        if recurring || direction.is_pct() {
            self.rule_meta.insert(
                id,
                AlertRuleMeta {
                    recurring,
                    cooldown_secs: cooldown_secs.max(10),
                    baseline_price: if direction.is_pct() {
                        clean_baseline
                    } else {
                        None
                    },
                    trigger_count: 0,
                },
            );
        }
        self.alerts.insert(0, alert.clone());
        Ok(alert)
    }

    pub fn delete_alert(&mut self, id: &str) -> bool {
        let before = self.alerts.len();
        self.alerts.retain(|a| a.id != id);
        self.rule_meta.remove(id);
        self.alerts.len() < before
    }

    pub fn reset_alert(&mut self, id: &str) -> Option<StoredAlert> {
        let alert = self.alerts.iter_mut().find(|a| a.id == id)?;
        alert.triggered = false;
        alert.triggered_at = None;
        if let Some(meta) = self.rule_meta.get_mut(id) {
            meta.baseline_price = None;
        }
        Some(alert.clone())
    }

    pub fn evaluate_ticks(
        &mut self,
        ticks: &HashMap<String, MarketTick>,
        now_ms: i64,
    ) -> Vec<TriggeredAlert> {
        let mut fired = Vec::new();
        for alert in &mut self.alerts {
            if alert.triggered {
                continue;
            }
            let tick = ticks.get(&alert.symbol).or_else(|| {
                ticks
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case(&alert.symbol))
                    .map(|(_, v)| v)
            });
            let Some(tick) = tick else {
                continue;
            };
            if !tick.p.is_finite() || tick.p <= 0.0 || !alert.target_price.is_finite() {
                continue;
            }

            let dir = AlertDirection::parse(&alert.direction);
            let recurring = self
                .rule_meta
                .get(&alert.id)
                .is_some_and(|m| m.recurring);
            let cooldown_secs = self
                .rule_meta
                .get(&alert.id)
                .map_or(300, |m| m.cooldown_secs.max(10));

            if recurring {
                if let Some(last_ms) = alert.triggered_at {
                    let cooldown_ms = (cooldown_secs as i64).saturating_mul(1000);
                    if now_ms.saturating_sub(last_ms) < cooldown_ms {
                        continue;
                    }
                }
            }

            let (matched, target_desc) = match dir {
                AlertDirection::Above => (tick.p >= alert.target_price, format_price(alert.target_price)),
                AlertDirection::Below => (tick.p <= alert.target_price, format_price(alert.target_price)),
                AlertDirection::PctUp | AlertDirection::PctDown => {
                    let meta = self.rule_meta.entry(alert.id.clone()).or_default();
                    let baseline = match meta.baseline_price.filter(|b| b.is_finite() && *b > 0.0) {
                        Some(b) => b,
                        None => {
                            meta.baseline_price = Some(tick.p);
                            continue;
                        }
                    };
                    let pct_move = ((tick.p - baseline) / baseline) * 100.0;
                    if dir == AlertDirection::PctUp {
                        (
                            pct_move >= alert.target_price,
                            format!("+{:.2}% from {}", alert.target_price, format_price(baseline)),
                        )
                    } else {
                        (
                            -pct_move >= alert.target_price,
                            format!("-{:.2}% from {}", alert.target_price, format_price(baseline)),
                        )
                    }
                }
            };

            if matched {
                if recurring {
                    alert.triggered_at = Some(now_ms);
                    let meta = self.rule_meta.entry(alert.id.clone()).or_default();
                    meta.trigger_count = meta.trigger_count.saturating_add(1);
                    if dir.is_pct() {
                        meta.baseline_price = Some(tick.p);
                    }
                } else {
                    alert.triggered = true;
                    alert.triggered_at = Some(now_ms);
                }
                fired.push(TriggeredAlert {
                    id: alert.id.clone(),
                    symbol: alert.symbol.clone(),
                    target_price: alert.target_price,
                    triggered_price: tick.p,
                    direction: dir,
                    note: alert.note.clone(),
                    recurring,
                    target_desc,
                });
            }
        }
        fired
    }

    pub fn build_alert_price_lines(&self, symbol: &str, theme: &OrcaTheme) -> Vec<PriceLine> {
        self.alerts
            .iter()
            .filter(|a| !a.triggered && a.symbol.eq_ignore_ascii_case(symbol) && a.target_price.is_finite())
            .filter_map(|a| {
                let dir = AlertDirection::parse(&a.direction);
                let meta = self.rule_meta.get(&a.id);
                let effective_price = match dir {
                    AlertDirection::Above | AlertDirection::Below => Some(a.target_price),
                    AlertDirection::PctUp => meta
                        .and_then(|m| m.baseline_price)
                        .filter(|b| b.is_finite() && *b > 0.0)
                        .map(|b| b * (1.0 + a.target_price / 100.0)),
                    AlertDirection::PctDown => meta
                        .and_then(|m| m.baseline_price)
                        .filter(|b| b.is_finite() && *b > 0.0)
                        .map(|b| b * (1.0 - a.target_price / 100.0).max(0.0001)),
                }?;
                let prefix = match dir {
                    AlertDirection::PctUp => format!("ALERT +{:.2}%", a.target_price),
                    AlertDirection::PctDown => format!("ALERT -{:.2}%", a.target_price),
                    _ => format!("ALERT {}", dir.short_label()),
                };
                let title = match &a.note {
                    Some(n) => format!("{prefix} ({n})"),
                    None => prefix,
                };
                Some(
                    PriceLine::new(effective_price, theme.warn())
                        .with_style(LineStyle::Dotted)
                        .with_width(1.2)
                        .with_title(title),
                )
            })
            .collect()
    }
}

pub fn render_alerts_panel(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    state: &mut AlertsState,
    active_symbol: &str,
    active_price: Option<f64>,
) -> Option<AlertsPanelAction> {
    let mut action = None;
    let selected_dir = state.direction.unwrap_or(AlertDirection::Above);
    let panel_w = ui.available_width().max(180.0);

    // Clean section header with live symbol pill
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("PRICE ALERTS")
                .size(10.5)
                .strong()
                .monospace()
                .color(theme.accent()),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let live_txt = match active_price.filter(|p| p.is_finite() && *p > 0.0) {
                Some(p) => format!("{active_symbol} · {}", format_price(p)),
                None => active_symbol.to_string(),
            };
            Frame::NONE
                .fill(theme.bar_2())
                .stroke(Stroke::new(1.0, theme.line_2()))
                .corner_radius(CornerRadius::same(2))
                .inner_margin(Margin::symmetric(5, 1))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(live_txt)
                            .size(9.0)
                            .monospace()
                            .color(theme.text_2()),
                    );
                });
        });
    });

    ui.add_space(5.0);

    // Full-width "New Alert" Composer Card
    Frame::NONE
        .fill(theme.bar_2())
        .stroke(Stroke::new(1.0, theme.line()))
        .corner_radius(CornerRadius::same(3))
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            let inner_w = (panel_w - 18.0).max(150.0);
            ui.set_min_width(inner_w);
            ui.set_max_width(inner_w);
            ui.spacing_mut().item_spacing.y = 6.0;

            // Row 1: 4-way segmented condition selector
            let seg_w = ((inner_w - 6.0) / 4.0).floor().max(32.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for (dir, lbl) in [
                    (AlertDirection::Above, "ABOVE"),
                    (AlertDirection::Below, "BELOW"),
                    (AlertDirection::PctUp, "+PCT%"),
                    (AlertDirection::PctDown, "-PCT%"),
                ] {
                    let active = selected_dir == dir;
                    let accent_col = match dir {
                        AlertDirection::Above | AlertDirection::PctUp => theme.up(),
                        AlertDirection::Below | AlertDirection::PctDown => theme.down(),
                    };
                    let btn = egui::Button::new(
                        RichText::new(lbl)
                            .size(9.0)
                            .strong()
                            .monospace()
                            .color(if active { accent_col } else { theme.muted() }),
                    )
                    .fill(if active {
                        accent_col.gamma_multiply(0.18)
                    } else {
                        theme.bg()
                    })
                    .stroke(Stroke::new(
                        1.0,
                        if active { accent_col } else { theme.line_2() },
                    ))
                    .corner_radius(CornerRadius::same(2))
                    .min_size(egui::vec2(seg_w, 22.0));
                    if ui.add(btn).clicked() {
                        state.direction = Some(dir);
                    }
                }
            });

            // Row 2: Target input + quick-fill pills
            ui.label(
                RichText::new(if selected_dir.is_pct() {
                    "MOVE THRESHOLD (%)"
                } else {
                    "TARGET PRICE"
                })
                .size(8.5)
                .strong()
                .monospace()
                .color(theme.muted()),
            );
            let hint_str = if selected_dir.is_pct() {
                "2.5 (%)".to_string()
            } else {
                active_price
                    .map(format_price)
                    .unwrap_or_else(|| "price".to_string())
            };
            ui.add_sized(
                [inner_w, 24.0],
                TextEdit::singleline(&mut state.target_price_input)
                    .hint_text(hint_str)
                    .font(egui::FontId::monospace(11.0)),
            );

            let q_w = ((inner_w - 8.0) / 3.0).floor().max(40.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if selected_dir.is_pct() {
                    for pct in ["0.5", "1.0", "2.5"] {
                        let btn = egui::Button::new(
                            RichText::new(format!("{pct}%"))
                                .size(9.0)
                                .monospace()
                                .color(theme.text_2()),
                        )
                        .fill(theme.bg())
                        .stroke(Stroke::new(1.0, theme.line_2()))
                        .corner_radius(CornerRadius::same(2))
                        .min_size(egui::vec2(q_w, 19.0));
                        if ui.add(btn).clicked() {
                            state.target_price_input = pct.to_string();
                        }
                    }
                } else if let Some(last_px) = active_price.filter(|p| p.is_finite() && *p > 0.0) {
                    for (lbl, mult) in [("-0.5%", 0.995_f64), ("LAST", 1.0), ("+0.5%", 1.005)] {
                        let btn = egui::Button::new(
                            RichText::new(lbl)
                                .size(9.0)
                                .monospace()
                                .color(theme.text_2()),
                        )
                        .fill(theme.bg())
                        .stroke(Stroke::new(1.0, theme.line_2()))
                        .corner_radius(CornerRadius::same(2))
                        .min_size(egui::vec2(q_w, 19.0));
                        if ui.add(btn).clicked() {
                            state.target_price_input = format_price(last_px * mult);
                        }
                    }
                }
            });

            // Row 3: Trigger mode segmented ONCE / REPEAT + cooldown pills
            let mode_w = ((inner_w - 4.0) / 2.0).floor().max(56.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for (is_rep, lbl) in [(false, "ONCE"), (true, "REPEAT")] {
                    let active = state.recurring_input == is_rep;
                    let btn = egui::Button::new(
                        RichText::new(lbl)
                            .size(9.0)
                            .strong()
                            .monospace()
                            .color(if active {
                                theme.accent()
                            } else {
                                theme.muted()
                            }),
                    )
                    .fill(if active { theme.sel() } else { theme.bg() })
                    .stroke(Stroke::new(
                        1.0,
                        if active {
                            theme.accent_dim()
                        } else {
                            theme.line_2()
                        },
                    ))
                    .corner_radius(CornerRadius::same(2))
                    .min_size(egui::vec2(mode_w, 20.0));
                    if ui.add(btn).clicked() {
                        state.recurring_input = is_rep;
                    }
                }
            });

            if state.recurring_input {
                let cd_w = ((inner_w - 12.0) / 4.0).floor().max(28.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    for secs in COOLDOWN_PRESETS_SECS {
                        let active = state.cooldown_secs_input == secs;
                        let lbl = format_cooldown_label(secs);
                        let btn = egui::Button::new(
                            RichText::new(lbl)
                                .size(9.0)
                                .monospace()
                                .color(if active {
                                    theme.accent()
                                } else {
                                    theme.muted()
                                }),
                        )
                        .fill(if active { theme.sel() } else { theme.bg() })
                        .stroke(Stroke::new(1.0, theme.line_2()))
                        .corner_radius(CornerRadius::same(2))
                        .min_size(egui::vec2(cd_w, 18.0));
                        if ui.add(btn).clicked() {
                            state.cooldown_secs_input = secs;
                        }
                    }
                });
            }

            // Row 4: Note input
            ui.add_sized(
                [inner_w, 22.0],
                TextEdit::singleline(&mut state.note_input)
                    .hint_text("Optional note...")
                    .font(egui::FontId::monospace(10.0)),
            );

            // Row 5: Full-width CREATE ALERT button
            let create_btn = egui::Button::new(
                RichText::new("CREATE ALERT")
                    .size(10.0)
                    .strong()
                    .monospace()
                    .color(theme.on_accent()),
            )
            .fill(theme.accent())
            .corner_radius(CornerRadius::same(2))
            .min_size(egui::vec2(inner_w, 26.0));
            if ui.add(create_btn).clicked() {
                match state
                    .target_price_input
                    .trim()
                    .replace(',', "")
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite() && *v > 0.0)
                {
                    Some(price) => {
                        let note = (!state.note_input.trim().is_empty())
                            .then(|| state.note_input.clone());
                        match state.add_alert_with_meta(
                            active_symbol,
                            price,
                            selected_dir,
                            note,
                            Utc::now().timestamp_millis(),
                            state.recurring_input,
                            state.cooldown_secs_input,
                            active_price,
                        ) {
                            Ok(created) => {
                                state.last_error = None;
                                state.target_price_input.clear();
                                state.note_input.clear();
                                action = Some(AlertsPanelAction::Upsert(created));
                            }
                            Err(err) => state.last_error = Some(err),
                        }
                    }
                    None => state.last_error = Some("Enter a valid positive value".to_string()),
                }
            }

            if let Some(err) = &state.last_error {
                ui.label(RichText::new(err).size(9.5).monospace().color(theme.down()));
            }
        });

    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format!("ARMED & HISTORY ({})", state.alerts.len()))
                .size(9.5)
                .strong()
                .monospace()
                .color(theme.muted()),
        );
    });
    ui.add_space(4.0);

    let list_h = ui.available_height().max(120.0);
    egui::ScrollArea::vertical()
        .id_salt("alpha_alerts_scroll")
        .max_height(list_h)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let list_w = ui.available_width().max(150.0);
            if state.alerts.is_empty() {
                Frame::NONE
                    .fill(theme.bg())
                    .stroke(Stroke::new(1.0, theme.line_2()))
                    .corner_radius(CornerRadius::same(3))
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ui.set_min_width((list_w - 22.0).max(110.0));
                        ui.label(
                            RichText::new("No price alerts armed yet.")
                                .size(10.5)
                                .strong()
                                .color(theme.text_2()),
                        );
                        ui.add_space(3.0);
                        ui.label(
                            RichText::new("Tip: type 'alert XAUUSD 3700 above' in the command bar.")
                                .size(9.5)
                                .monospace()
                                .color(theme.muted()),
                        );
                    });
                return;
            }

            let mut delete_id: Option<String> = None;
            let mut reset_id: Option<String> = None;
            for alert in &state.alerts {
                let dir = AlertDirection::parse(&alert.direction);
                let meta = state.rule_meta.get(&alert.id);
                let is_recurring = meta.is_some_and(|m| m.recurring);
                let trig_count = meta.map_or(0, |m| m.trigger_count);

                let status_tag = if alert.triggered {
                    "TRIGGERED".to_string()
                } else if is_recurring {
                    if trig_count > 0 {
                        format!("REPEAT x{trig_count}")
                    } else {
                        "REPEAT".to_string()
                    }
                } else {
                    "ACTIVE".to_string()
                };
                let status_color = if alert.triggered {
                    theme.muted()
                } else if is_recurring {
                    theme.accent()
                } else {
                    theme.up()
                };
                let target_txt = match dir {
                    AlertDirection::PctUp => format!("+{:.2}%", alert.target_price),
                    AlertDirection::PctDown => format!("-{:.2}%", alert.target_price),
                    _ => format!("{} {}", dir.short_label(), format_price(alert.target_price)),
                };

                let resp = Frame::NONE
                    .fill(theme.bg())
                    .stroke(Stroke::new(1.0, theme.line_2()))
                    .corner_radius(CornerRadius::same(2))
                    .inner_margin(Margin::symmetric(8, 6))
                    .show(ui, |ui| {
                        ui.set_min_width((list_w - 18.0).max(110.0));
                        ui.spacing_mut().item_spacing.y = 3.0;
                        ui.horizontal(|ui| {
                            if ui
                                .selectable_label(
                                    false,
                                    RichText::new(&alert.symbol)
                                        .size(10.0)
                                        .strong()
                                        .monospace()
                                        .color(theme.accent()),
                                )
                                .clicked()
                            {
                                action = Some(AlertsPanelAction::FocusSymbol(alert.symbol.clone()));
                            }
                            ui.label(
                                RichText::new(target_txt)
                                    .size(10.0)
                                    .monospace()
                                    .color(theme.text()),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(
                                    RichText::new(status_tag)
                                        .size(8.5)
                                        .strong()
                                        .monospace()
                                        .color(status_color),
                                );
                            });
                        });
                        ui.horizontal(|ui| {
                            if let Some(note) = &alert.note {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(note).size(9.5).color(theme.text_2()),
                                    )
                                    .truncate(),
                                );
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                let del_btn = egui::Button::new(
                                    RichText::new("DEL")
                                        .size(8.5)
                                        .monospace()
                                        .color(theme.down()),
                                )
                                .fill(theme.bar_2())
                                .stroke(Stroke::new(1.0, theme.line_2()))
                                .corner_radius(CornerRadius::same(2))
                                .min_size(egui::vec2(32.0, 17.0));
                                if ui.add(del_btn).clicked() {
                                    delete_id = Some(alert.id.clone());
                                }
                                if alert.triggered {
                                    let rearm_btn = egui::Button::new(
                                        RichText::new("REARM")
                                            .size(8.5)
                                            .monospace()
                                            .color(theme.accent()),
                                    )
                                    .fill(theme.bar_2())
                                    .stroke(Stroke::new(1.0, theme.line_2()))
                                    .corner_radius(CornerRadius::same(2))
                                    .min_size(egui::vec2(42.0, 17.0));
                                    if ui
                                        .add(rearm_btn)
                                        .on_hover_text("Re-arm alert")
                                        .clicked()
                                    {
                                        reset_id = Some(alert.id.clone());
                                    }
                                }
                            });
                        });
                    })
                    .response;
                ui.painter().rect_filled(
                    egui::Rect::from_min_size(resp.rect.min, egui::vec2(3.0, resp.rect.height())),
                    CornerRadius::ZERO,
                    status_color,
                );
                ui.add_space(4.0);
            }
            if let Some(id) = delete_id {
                if state.delete_alert(&id) {
                    action = Some(AlertsPanelAction::Delete(id));
                }
            } else if let Some(id) = reset_id {
                if state.reset_alert(&id).is_some() {
                    action = Some(AlertsPanelAction::Reset(id));
                }
            }
        });

    action
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alerts_engine_triggers_above_and_below_once_and_emits_price_lines() {
        let theme = OrcaTheme::default();
        let mut state = AlertsState::default();
        state
            .add_alert(
                "BTCUSDT_PERP",
                96_000.0,
                AlertDirection::Above,
                Some("Breakout".to_string()),
                1000,
            )
            .expect("add above alert");
        state
            .add_alert(
                "BTCUSDT_PERP",
                94_000.0,
                AlertDirection::Below,
                None,
                1001,
            )
            .expect("add below alert");

        assert_eq!(
            state.build_alert_price_lines("BTCUSDT_PERP", &theme).len(),
            2
        );

        let mut ticks = HashMap::new();
        ticks.insert(
            "BTCUSDT_PERP".to_string(),
            MarketTick {
                s: "BTCUSDT_PERP".to_string(),
                p: 95_000.0,
                ..Default::default()
            },
        );
        assert!(state.evaluate_ticks(&ticks, 2000).is_empty());

        ticks.get_mut("BTCUSDT_PERP").unwrap().p = 96_100.0;
        let triggered = state.evaluate_ticks(&ticks, 3000);
        assert_eq!(triggered.len(), 1);
        assert_eq!(triggered[0].direction, AlertDirection::Above);
        assert_eq!(
            state.build_alert_price_lines("BTCUSDT_PERP", &theme).len(),
            1
        );

        // Must not re-trigger an already triggered alert
        assert!(state.evaluate_ticks(&ticks, 4000).is_empty());
    }

    #[test]
    fn alerts_engine_supports_pct_change_and_recurring_cooldown() {
        let theme = OrcaTheme::default();
        let mut state = AlertsState::default();
        let pct_alert = state
            .add_alert_with_meta(
                "XAUUSD",
                2.0,
                AlertDirection::PctUp,
                Some("Momentum".to_string()),
                1_000,
                true,
                60,
                Some(2_000.0),
            )
            .expect("add recurring pct alert");

        let lines = state.build_alert_price_lines("XAUUSD", &theme);
        assert_eq!(lines.len(), 1);
        assert!((lines[0].price - 2_040.0).abs() < 1e-6);

        let mut ticks = HashMap::new();
        ticks.insert(
            "XAUUSD".to_string(),
            MarketTick {
                s: "XAUUSD".to_string(),
                p: 2_045.0, // +2.25% from 2000
                ..Default::default()
            },
        );
        let first = state.evaluate_ticks(&ticks, 10_000);
        assert_eq!(first.len(), 1);
        assert!(first[0].recurring);
        assert_eq!(state.rule_meta.get(&pct_alert.id).map(|m| m.trigger_count), Some(1));

        // Within 60s cooldown -> must NOT refire even on big jump
        ticks.get_mut("XAUUSD").unwrap().p = 2_200.0;
        assert!(state.evaluate_ticks(&ticks, 30_000).is_empty());

        // Past 60s cooldown + 2% move from reset baseline (2045 -> 2090 = +2.2%) -> fires again
        ticks.get_mut("XAUUSD").unwrap().p = 2_090.0;
        let second = state.evaluate_ticks(&ticks, 75_000);
        assert_eq!(second.len(), 1);
        assert_eq!(state.rule_meta.get(&pct_alert.id).map(|m| m.trigger_count), Some(2));
    }

    #[test]
    fn alerts_panel_renders_cleanly_at_narrow_sidebar_widths() {
        use crate::theme::ThemePreference;
        for pref in [ThemePreference::Dark, ThemePreference::Light] {
            let mut theme = OrcaTheme::default();
            theme.set_preference(pref);
            for width in [240.0_f32, 310.0_f32] {
                let mut state = AlertsState::default();
                let ctx = egui::Context::default();
                let raw = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 640.0),
                    )),
                    ..Default::default()
                };
                let out = ctx.run_ui(raw, |ui| {
                    egui::Panel::right("alerts_test_sidebar")
                        .exact_size(width)
                        .show(ui, |ui| {
                            let _ = render_alerts_panel(
                                ui,
                                &theme,
                                &mut state,
                                "XAUUSD",
                                Some(3674.26),
                            );
                        });
                });
                let dbg = format!("{:?}", out.shapes);
                out.drop_without_applying_deltas();
                assert!(dbg.contains("PRICE ALERTS"));
                assert!(dbg.contains("CREATE ALERT"));
            }
        }
    }
}
