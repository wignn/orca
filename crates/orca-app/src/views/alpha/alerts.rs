use std::collections::HashMap;

use chrono::Utc;
use egui::{Align, CornerRadius, Frame, Layout, Margin, RichText, Stroke, TextEdit};
use egui_charts::model::{LineStyle, PriceLine};
use orca_core::db::StoredAlert;
use orca_core::market_ipc::MarketTick;
use uuid::Uuid;

use crate::shell::format_price;
use crate::theme::OrcaTheme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlertDirection {
    Above,
    Below,
}

impl AlertDirection {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Above => "above",
            Self::Below => "below",
        }
    }

    pub fn parse(raw: &str) -> Self {
        if raw.trim().eq_ignore_ascii_case("below") {
            Self::Below
        } else {
            Self::Above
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
}

#[derive(Debug, Clone, PartialEq)]
pub enum AlertsPanelAction {
    Upsert(StoredAlert),
    Delete(String),
    FocusSymbol(String),
}

#[derive(Debug, Clone, Default)]
pub struct AlertsState {
    pub alerts: Vec<StoredAlert>,
    pub target_price_input: String,
    pub direction: Option<AlertDirection>,
    pub note_input: String,
    pub last_error: Option<String>,
}

impl AlertsState {
    pub fn add_alert(
        &mut self,
        symbol: &str,
        target_price: f64,
        direction: AlertDirection,
        note: Option<String>,
        now_ms: i64,
    ) -> Result<StoredAlert, String> {
        let clean_sym = symbol.trim().to_ascii_uppercase();
        if clean_sym.is_empty() {
            return Err("Alert symbol cannot be empty".to_string());
        }
        if !target_price.is_finite() || target_price <= 0.0 {
            return Err("Alert target price must be positive".to_string());
        }
        let clean_note = note
            .map(|n| n.trim().to_string())
            .filter(|n| !n.is_empty());
        let alert = StoredAlert {
            id: Uuid::new_v4().to_string(),
            symbol: clean_sym,
            target_price,
            direction: direction.as_str().to_string(),
            triggered: false,
            note: clean_note,
            created_at: now_ms,
            triggered_at: None,
        };
        self.alerts.insert(0, alert.clone());
        Ok(alert)
    }

    pub fn delete_alert(&mut self, id: &str) -> bool {
        let before = self.alerts.len();
        self.alerts.retain(|a| a.id != id);
        self.alerts.len() < before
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
            let matched = match dir {
                AlertDirection::Above => tick.p >= alert.target_price,
                AlertDirection::Below => tick.p <= alert.target_price,
            };
            if matched {
                alert.triggered = true;
                alert.triggered_at = Some(now_ms);
                fired.push(TriggeredAlert {
                    id: alert.id.clone(),
                    symbol: alert.symbol.clone(),
                    target_price: alert.target_price,
                    triggered_price: tick.p,
                    direction: dir,
                    note: alert.note.clone(),
                });
            }
        }
        fired
    }

    pub fn build_alert_price_lines(&self, symbol: &str, theme: &OrcaTheme) -> Vec<PriceLine> {
        self.alerts
            .iter()
            .filter(|a| !a.triggered && a.symbol.eq_ignore_ascii_case(symbol) && a.target_price.is_finite())
            .map(|a| {
                let dir = AlertDirection::parse(&a.direction);
                let title = match &a.note {
                    Some(n) => format!("ALERT {} ({n})", dir.as_str().to_ascii_uppercase()),
                    None => format!("ALERT {}", dir.as_str().to_ascii_uppercase()),
                };
                PriceLine::new(a.target_price, theme.warn())
                    .with_style(LineStyle::Dotted)
                    .with_width(1.2)
                    .with_title(title)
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

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(5.0, 4.0);
        ui.label(
            RichText::new(format!("PRICE ALERTS · {active_symbol}"))
                .size(11.0)
                .strong()
                .monospace()
                .color(theme.accent()),
        );
        ui.label(RichText::new("TARGET").size(10.0).monospace().color(theme.muted()));
        ui.add_sized(
            [88.0, 20.0],
            TextEdit::singleline(&mut state.target_price_input)
                .hint_text(
                    active_price
                        .map(format_price)
                        .as_deref()
                        .unwrap_or("price"),
                )
                .font(egui::TextStyle::Monospace),
        );
        if ui
            .small_button(match selected_dir {
                AlertDirection::Above => "ABOVE ▲",
                AlertDirection::Below => "BELOW ▼",
            })
            .clicked()
        {
            state.direction = Some(match selected_dir {
                AlertDirection::Above => AlertDirection::Below,
                AlertDirection::Below => AlertDirection::Above,
            });
        }
        ui.add_sized(
            [110.0, 20.0],
            TextEdit::singleline(&mut state.note_input)
                .hint_text("note (opt)")
                .font(egui::TextStyle::Monospace),
        );
        let add_btn = egui::Button::new(
            RichText::new("ADD ALERT")
                .size(10.0)
                .strong()
                .monospace()
                .color(theme.on_accent()),
        )
        .fill(theme.accent())
        .corner_radius(CornerRadius::same(2));
        if ui.add(add_btn).clicked() {
            match state
                .target_price_input
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite() && *v > 0.0)
            {
                Some(price) => {
                    let note = (!state.note_input.trim().is_empty()).then(|| state.note_input.clone());
                    match state.add_alert(
                        active_symbol,
                        price,
                        selected_dir,
                        note,
                        Utc::now().timestamp_millis(),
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
                None => state.last_error = Some("Enter a valid positive target price".to_string()),
            }
        }
    });

    if let Some(err) = &state.last_error {
        ui.label(RichText::new(err).size(10.0).monospace().color(theme.down()));
    }

    ui.add_space(4.0);
    egui::ScrollArea::vertical()
        .id_salt("alpha_alerts_scroll")
        .max_height(118.0)
        .show(ui, |ui| {
            if state.alerts.is_empty() {
                ui.label(
                    RichText::new("No price alerts configured.")
                        .size(10.5)
                        .monospace()
                        .color(theme.muted()),
                );
                return;
            }
            let mut delete_id: Option<String> = None;
            for alert in &state.alerts {
                let status_tag = if alert.triggered { "TRIGGERED" } else { "ACTIVE" };
                let status_color = if alert.triggered {
                    theme.muted()
                } else {
                    theme.up()
                };
                Frame::NONE
                    .fill(theme.bar_2())
                    .stroke(Stroke::new(1.0, theme.line_2()))
                    .corner_radius(CornerRadius::same(2))
                    .inner_margin(Margin::symmetric(6, 3))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            if ui
                                .selectable_label(false, RichText::new(&alert.symbol).size(10.5).strong().monospace().color(theme.accent()))
                                .clicked()
                            {
                                action = Some(AlertsPanelAction::FocusSymbol(alert.symbol.clone()));
                            }
                            ui.label(
                                RichText::new(format!(
                                    "{} {}",
                                    alert.direction.to_ascii_uppercase(),
                                    format_price(alert.target_price)
                                ))
                                .size(10.0)
                                .monospace()
                                .color(theme.text()),
                            );
                            if let Some(note) = &alert.note {
                                ui.label(RichText::new(note).size(10.0).color(theme.text_2()));
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.small_button("DEL").clicked() {
                                    delete_id = Some(alert.id.clone());
                                }
                                ui.label(
                                    RichText::new(status_tag)
                                        .size(9.5)
                                        .strong()
                                        .monospace()
                                        .color(status_color),
                                );
                            });
                        });
                    });
                ui.add_space(2.0);
            }
            if let Some(id) = delete_id {
                if state.delete_alert(&id) {
                    action = Some(AlertsPanelAction::Delete(id));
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
}
