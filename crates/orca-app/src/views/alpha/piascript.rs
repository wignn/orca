use std::collections::HashMap;

use chrono::{DateTime, Utc};
use egui::{Align, Color32, CornerRadius, Frame, Layout, Margin, RichText, Stroke, TextEdit};
use egui_charts::{
    model::{Bar, Marker, MarkerPos, MarkerShape},
    studies::{CustomIndicator, IndicatorValue},
};
use orca_core::piascript::{PiaCandle, PiaPlot, PiaScriptResult, PiaSignal};

use crate::theme::OrcaTheme;

#[derive(Debug, Clone, PartialEq)]
pub enum PiaScriptPanelAction {
    Run { script: String, initial_capital: f64 },
    ClearOverlays,
}

#[derive(Debug, Clone)]
pub struct PiaScriptPanelState {
    pub script: String,
    pub initial_capital_input: String,
    pub running: bool,
    pub last_result: Option<PiaScriptResult>,
    pub overlay_error: Option<String>,
}

impl Default for PiaScriptPanelState {
    fn default() -> Self {
        Self {
            script: "// ORCA PiaScript EMA Crossover\nfast = ema(close, 9)\nslow = ema(close, 21)\nplot(fast, title=\"EMA9\", color=\"#ff9e32\")\nplot(slow, title=\"EMA21\", color=\"#38bdf8\")\nif crossover(fast, slow)\n    strategy.entry(\"Long\", strategy.long)\nif crossunder(fast, slow)\n    strategy.close(\"Long\")\n"
                .to_string(),
            initial_capital_input: "10000".to_string(),
            running: false,
            last_result: None,
            overlay_error: None,
        }
    }
}

pub fn bars_to_pia_candles(bars: &[Bar]) -> Vec<PiaCandle> {
    bars.iter()
        .filter(|b| {
            b.open.is_finite()
                && b.high.is_finite()
                && b.low.is_finite()
                && b.close.is_finite()
                && b.close > 0.0
        })
        .map(|b| PiaCandle {
            timestamp: b.time.timestamp(),
            open: b.open,
            high: b.high,
            low: b.low,
            close: b.close,
            volume: (b.volume.is_finite() && b.volume >= 0.0).then_some(b.volume),
        })
        .collect()
}

pub fn parse_hex_color(raw: &str, fallback: Color32) -> Color32 {
    let trimmed = raw.trim().trim_start_matches('#');
    if !trimmed.is_ascii() {
        return fallback;
    }
    match trimmed.len() {
        6 => {
            let Ok(r) = u8::from_str_radix(&trimmed[0..2], 16) else {
                return fallback;
            };
            let Ok(g) = u8::from_str_radix(&trimmed[2..4], 16) else {
                return fallback;
            };
            let Ok(b) = u8::from_str_radix(&trimmed[4..6], 16) else {
                return fallback;
            };
            Color32::from_rgb(r, g, b)
        }
        3 => {
            let bytes = trimmed.as_bytes();
            let nibble = |b: u8| -> Option<u8> {
                let v = match b {
                    b'0'..=b'9' => b - b'0',
                    b'a'..=b'f' => b - b'a' + 10,
                    b'A'..=b'F' => b - b'A' + 10,
                    _ => return None,
                };
                Some(v * 17)
            };
            match (nibble(bytes[0]), nibble(bytes[1]), nibble(bytes[2])) {
                (Some(r), Some(g), Some(b)) => Color32::from_rgb(r, g, b),
                _ => fallback,
            }
        }
        _ => fallback,
    }
}

fn timestamp_to_utc(raw: i64) -> Option<DateTime<Utc>> {
    if raw <= 0 {
        return None;
    }
    if raw > 100_000_000_000 {
        DateTime::from_timestamp_millis(raw)
    } else {
        DateTime::from_timestamp(raw, 0)
    }
}

pub fn pia_signals_to_markers(signals: &[PiaSignal], theme: &OrcaTheme) -> Vec<Marker> {
    signals
        .iter()
        .filter_map(|sig| {
            let time = timestamp_to_utc(sig.timestamp)?;
            let action = sig.action.trim().to_ascii_uppercase();
            let is_buy = matches!(action.as_str(), "BUY" | "LONG" | "ENTRY_LONG");
            let mut marker = Marker::new(time);
            marker.shape = if is_buy {
                MarkerShape::ArrowUp
            } else {
                MarkerShape::ArrowDown
            };
            marker.position = if is_buy {
                MarkerPos::BelowBar
            } else {
                MarkerPos::AboveBar
            };
            marker.color = if is_buy { theme.up() } else { theme.down() };
            marker.text = Some(
                sig.comment
                    .clone()
                    .unwrap_or_else(|| action.clone()),
            );
            marker.tooltip = Some(format!("{action} @ {:.2}", sig.price));
            marker.id = Some(format!("pia-sig-{}-{}", sig.index, sig.timestamp));
            if sig.price.is_finite() && sig.price > 0.0 {
                marker.price = Some(sig.price);
            }
            Some(marker)
        })
        .collect()
}

pub fn pia_plot_to_indicator(
    plot: &PiaPlot,
    bar_times: &[DateTime<Utc>],
    fallback: Color32,
) -> CustomIndicator {
    let mut series_map: HashMap<i64, f64> = HashMap::with_capacity(plot.values.len());
    for (time, maybe_val) in bar_times.iter().zip(plot.values.iter()) {
        if let Some(val) = maybe_val.filter(|v| v.is_finite()) {
            series_map.insert(time.timestamp_millis(), val);
        }
    }
    let title = if plot.title.trim().is_empty() {
        "PiaScript".to_string()
    } else {
        plot.title.trim().to_string()
    };
    let color = parse_hex_color(&plot.color, fallback);

    CustomIndicator::new(title, move |bars| {
        bars.iter()
            .map(|bar| match series_map.get(&bar.time.timestamp_millis()) {
                Some(&v) if v.is_finite() => IndicatorValue::Single(v),
                _ => IndicatorValue::None,
            })
            .collect()
    })
    .with_color(color)
    .with_overlay(true)
}

pub fn render_piascript_panel(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    state: &mut PiaScriptPanelState,
) -> Option<PiaScriptPanelAction> {
    let mut action = None;

    ui.columns(2, |cols| {
        // Left: Editor + Controls
        cols[0].vertical(|ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("PIASCRIPT EDITOR")
                        .size(11.0)
                        .strong()
                        .monospace()
                        .color(theme.accent()),
                );
                ui.label(
                    RichText::new("CAP:")
                        .size(10.0)
                        .monospace()
                        .color(theme.muted()),
                );
                ui.add_sized(
                    [82.0, 20.0],
                    TextEdit::singleline(&mut state.initial_capital_input)
                        .font(egui::TextStyle::Monospace),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("CLEAR")
                                    .size(10.0)
                                    .monospace()
                                    .color(theme.text_2()),
                            )
                            .fill(theme.bar())
                            .corner_radius(CornerRadius::same(2)),
                        )
                        .clicked()
                    {
                        action = Some(PiaScriptPanelAction::ClearOverlays);
                    }
                    let run_btn = egui::Button::new(
                        RichText::new(if state.running { "RUNNING…" } else { "RUN & PLOT" })
                            .size(10.0)
                            .strong()
                            .monospace()
                            .color(theme.on_accent()),
                    )
                    .fill(theme.accent())
                    .corner_radius(CornerRadius::same(2));
                    if ui.add_enabled(!state.running, run_btn).clicked() {
                        let cap = state
                            .initial_capital_input
                            .trim()
                            .parse::<f64>()
                            .ok()
                            .filter(|v| v.is_finite() && *v > 0.0)
                            .unwrap_or(10_000.0);
                        action = Some(PiaScriptPanelAction::Run {
                            script: state.script.clone(),
                            initial_capital: cap,
                        });
                    }
                });
            });
            ui.add_space(4.0);
            egui::ScrollArea::vertical()
                .id_salt("alpha_piascript_editor_scroll")
                .max_height(148.0)
                .show(ui, |ui| {
                    ui.add_sized(
                        [ui.available_width().max(220.0), 144.0],
                        TextEdit::multiline(&mut state.script)
                            .font(egui::TextStyle::Monospace)
                            .desired_rows(7),
                    );
                });
        });

        // Right: Backtest Results + Signals
        cols[1].vertical(|ui| {
            ui.label(
                RichText::new("BACKTEST & SIGNALS")
                    .size(11.0)
                    .strong()
                    .monospace()
                    .color(theme.accent()),
            );
            ui.add_space(4.0);

            if let Some(err) = &state.overlay_error {
                ui.label(
                    RichText::new(err)
                        .size(10.5)
                        .monospace()
                        .color(theme.down()),
                );
            }

            let Some(res) = &state.last_result else {
                ui.label(
                    RichText::new("Click RUN & PLOT to evaluate PiaScript on active chart bars.")
                        .size(10.5)
                        .monospace()
                        .color(theme.muted()),
                );
                return;
            };

            if let Some(err) = &res.error {
                ui.label(
                    RichText::new(format!("Script error: {err}"))
                        .size(10.5)
                        .monospace()
                        .color(theme.down()),
                );
                return;
            }

            ui.label(
                RichText::new(format!(
                    "Plots: {}   Signals: {}",
                    res.plots.len(),
                    res.signals.len()
                ))
                .size(10.0)
                .monospace()
                .color(theme.text_2()),
            );

            if let Some(bt) = &res.backtest {
                ui.add_space(4.0);
                Frame::NONE
                    .fill(theme.bar_2())
                    .stroke(Stroke::new(1.0, theme.line_2()))
                    .corner_radius(CornerRadius::same(2))
                    .inner_margin(Margin::same(6))
                    .show(ui, |ui| {
                        let pnl_color = if bt.net_profit >= 0.0 {
                            theme.up()
                        } else {
                            theme.down()
                        };
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 10.0;
                            ui.label(
                                RichText::new(format!(
                                    "NET {:+.2} ({:+.2}%)",
                                    bt.net_profit, bt.net_profit_percent
                                ))
                                .size(10.5)
                                .strong()
                                .monospace()
                                .color(pnl_color),
                            );
                            ui.label(
                                RichText::new(format!(
                                    "WIN {:.1}% ({}W/{}L)",
                                    bt.win_rate, bt.win_trades, bt.loss_trades
                                ))
                                .size(10.0)
                                .monospace()
                                .color(theme.text()),
                            );
                            ui.label(
                                RichText::new(format!(
                                    "DD -{:.2}%  PF {:.2}  SHARPE {:.2}",
                                    bt.max_drawdown_percent, bt.profit_factor, bt.sharpe_ratio
                                ))
                                .size(10.0)
                                .monospace()
                                .color(theme.muted()),
                            );
                        });
                    });

                ui.add_space(4.0);
                egui::ScrollArea::vertical()
                    .id_salt("alpha_piascript_trades_scroll")
                    .max_height(88.0)
                    .show(ui, |ui| {
                        for tr in bt.trades.iter().rev().take(12) {
                            let color = if tr.pnl >= 0.0 {
                                theme.up()
                            } else {
                                theme.down()
                            };
                            ui.label(
                                RichText::new(format!(
                                    "{} {:.2} -> {:.2}   {:+.2} ({:+.2}%)",
                                    tr.action, tr.entry_price, tr.exit_price, tr.pnl, tr.pnl_percent
                                ))
                                .size(10.0)
                                .monospace()
                                .color(color),
                            );
                        }
                    });
            }
        });
    });

    action
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use egui_charts::studies::Indicator;

    #[test]
    fn bars_to_pia_candles_and_signal_markers_map_buy_and_sell_accurately() {
        let t0 = Utc.timestamp_opt(1_700_000_000, 0).unwrap();
        let t1 = Utc.timestamp_opt(1_700_000_300, 0).unwrap();
        let bars = vec![
            Bar::new(t0, 100.0, 105.0, 99.0, 104.0, 25.0),
            Bar::new(t1, 104.0, 106.0, 101.0, 102.0, 15.0),
        ];
        let candles = bars_to_pia_candles(&bars);
        assert_eq!(candles.len(), 2);
        assert_eq!(candles[0].timestamp, 1_700_000_000);
        assert_eq!(candles[0].close, 104.0);
        assert_eq!(candles[0].volume, Some(25.0));

        let signals = vec![
            PiaSignal {
                index: 0,
                timestamp: 1_700_000_000,
                action: "BUY".to_string(),
                price: 104.0,
                comment: Some("Golden cross".to_string()),
                stop_loss: None,
                take_profit: None,
            },
            PiaSignal {
                index: 1,
                timestamp: 1_700_000_300,
                action: "SELL".to_string(),
                price: 102.0,
                comment: None,
                stop_loss: None,
                take_profit: None,
            },
        ];
        let theme = OrcaTheme::default();
        let markers = pia_signals_to_markers(&signals, &theme);
        assert_eq!(markers.len(), 2);
        assert_eq!(markers[0].shape, MarkerShape::ArrowUp);
        assert_eq!(markers[0].position, MarkerPos::BelowBar);
        assert_eq!(markers[0].color, theme.up());
        assert_eq!(markers[1].shape, MarkerShape::ArrowDown);
        assert_eq!(markers[1].position, MarkerPos::AboveBar);
        assert_eq!(markers[1].color, theme.down());
    }

    #[test]
    fn pia_plot_to_indicator_evaluates_aligned_values_and_handles_missing_timestamps() {
        let t0 = Utc.timestamp_opt(1_700_000_000, 0).unwrap();
        let t1 = Utc.timestamp_opt(1_700_000_300, 0).unwrap();
        let t2 = Utc.timestamp_opt(1_700_000_600, 0).unwrap();
        let plot = PiaPlot {
            title: "EMA9".to_string(),
            color: "#ff9e32".to_string(),
            values: vec![None, Some(102.5)],
        };
        let mut ind = pia_plot_to_indicator(&plot, &[t0, t1], Color32::WHITE);
        assert_eq!(ind.name(), "EMA9");
        assert!(ind.is_overlay());
        assert_eq!(ind.colors()[0], Color32::from_rgb(0xff, 0x9e, 0x32));

        let bars = vec![
            Bar::new(t0, 100.0, 101.0, 99.0, 100.5, 1.0),
            Bar::new(t1, 100.5, 103.0, 100.0, 102.5, 1.0),
            Bar::new(t2, 102.5, 104.0, 102.0, 103.5, 1.0),
        ];
        ind.calculate(&bars);
        let values = ind.values();
        assert_eq!(values.value(0, 0), None);
        assert_eq!(values.value(0, 1), Some(102.5));
        assert_eq!(values.value(0, 2), None);
    }
}
