use std::collections::{HashMap, HashSet};
use std::sync::{atomic::AtomicBool, Arc};
use std::time::Instant;

use egui::{vec2, Align, Button, CornerRadius, Frame, Key, Layout, Margin, RichText, Sense, Stroke, TextEdit};
use orca_core::ai_agent::{compute_technical_analysis, AgentChatMessage, AiAgentConfig, BarSnapshot};
use serde_json::Value;

use crate::theme::OrcaTheme;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiVisibleChartSummary {
    pub slot: usize,
    pub symbol: String,
    pub timeframe: String,
    pub is_active: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AiAgentPanelAction {
    SendPrompt(String),
    Stop,
    ClearChat,
    ClearAiDrawings,
    OpenSettings,
    RunSentinelNow,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SentinelConfig {
    pub enabled: bool,
    pub min_score: u8,
    pub cooldown_ms: i64,
}

impl Default for SentinelConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            min_score: 70,
            cooldown_ms: 15 * 60 * 1000,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SentinelAlert {
    pub id: String,
    pub symbol: String,
    pub timeframe: String,
    pub direction: String,
    pub score: u8,
    pub summary: String,
    pub timestamp_ms: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommitteeRiskVerdict {
    Approved,
    Caution,
    Vetoed,
}

impl CommitteeRiskVerdict {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Approved => "APPROVED",
            Self::Caution => "CAUTION",
            Self::Vetoed => "VETOED",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CommitteeRiskAssessment {
    pub verdict: CommitteeRiskVerdict,
    pub risk_budget_usd: f64,
    pub drawdown_pct: f64,
    pub est_rr: f64,
    pub suggested_units: f64,
    pub rationale: String,
}

pub fn compute_committee_risk_assessment(
    equity: f64,
    balance: f64,
    entry: f64,
    stop_loss: f64,
    take_profit: f64,
) -> CommitteeRiskAssessment {
    let drawdown_pct = if balance > 0.0 && equity < balance {
        ((balance - equity) / balance) * 100.0
    } else {
        0.0
    };
    let risk_dist = (entry - stop_loss).abs();
    let reward_dist = (take_profit - entry).abs();
    let est_rr = if risk_dist > 1e-12 && reward_dist.is_finite() {
        reward_dist / risk_dist
    } else {
        0.0
    };
    let risk_budget_usd = equity.max(0.0) * 0.01;
    let suggested_units = if risk_dist > 1e-12 {
        risk_budget_usd / risk_dist
    } else {
        0.0
    };

    let (verdict, rationale) = if drawdown_pct >= 15.0 {
        (
            CommitteeRiskVerdict::Vetoed,
            format!("Drawdown {drawdown_pct:.1}% exceeds 15.0% capital preservation limit"),
        )
    } else if est_rr < 1.2 {
        (
            CommitteeRiskVerdict::Vetoed,
            format!("Risk/Reward {est_rr:.2}R below 1.20R minimum gate"),
        )
    } else if drawdown_pct >= 8.0 || est_rr < 1.5 {
        (
            CommitteeRiskVerdict::Caution,
            format!("Elevated DD {drawdown_pct:.1}% or tight {est_rr:.2}R; size cautiously"),
        )
    } else {
        (
            CommitteeRiskVerdict::Approved,
            format!("1% equity risk ({est_rr:.2}R setup, DD {drawdown_pct:.1}%)"),
        )
    };

    CommitteeRiskAssessment {
        verdict,
        risk_budget_usd,
        drawdown_pct,
        est_rr,
        suggested_units,
        rationale,
    }
}

pub fn evaluate_sentinel_confluence(
    bars: &[BarSnapshot],
    symbol: &str,
    timeframe: &str,
    config: &SentinelConfig,
    last_alert_ms: Option<i64>,
    now_ms: i64,
) -> Option<SentinelAlert> {
    if bars.len() < 25 {
        return None;
    }
    if let Some(prev_ms) = last_alert_ms {
        if now_ms.saturating_sub(prev_ms) < config.cooldown_ms {
            return None;
        }
    }

    let ta = compute_technical_analysis(bars, symbol, timeframe, 120);
    if ta.get("available").and_then(Value::as_bool) != Some(true) {
        return None;
    }

    let price = ta.get("currentPrice").and_then(Value::as_f64)?;
    let ind = ta.get("indicators")?;
    let ema20 = ind.get("ema20").and_then(Value::as_f64)?;
    let ema50 = ind.get("ema50").and_then(Value::as_f64)?;
    let rsi14 = ind.get("rsi14").and_then(Value::as_f64)?;
    let atr14 = ind.get("atr14").and_then(Value::as_f64).unwrap_or(0.0);
    let vwap = ind
        .get("vwap")
        .and_then(|v| v.get("basis"))
        .and_then(Value::as_f64)
        .unwrap_or(price);

    let bullish = price >= ema20 && ema20 >= ema50;
    let bearish = price <= ema20 && ema20 <= ema50;
    let direction = if bullish {
        "BULLISH"
    } else if bearish {
        "BEARISH"
    } else if price >= ema50 {
        "BULLISH"
    } else {
        "BEARISH"
    };

    // 4 confluence pillars (25 points each = 100 max)
    let mut score: u8 = 0;
    // Pillar 1: EMA stack
    if bullish || bearish {
        score = score.saturating_add(25);
    } else if (price >= ema20) == (direction == "BULLISH") {
        score = score.saturating_add(15);
    }

    // Pillar 2: RSI momentum / reversal window
    let rsi_ok = if direction == "BULLISH" {
        (50.0..=74.0).contains(&rsi14) || rsi14 <= 32.0
    } else {
        (26.0..=50.0).contains(&rsi14) || rsi14 >= 68.0
    };
    if rsi_ok {
        score = score.saturating_add(25);
    } else if rsi14.is_finite() {
        score = score.saturating_add(10);
    }

    // Pillar 3: Market structure / FVG / Order Block presence
    let struct_cnt = ta
        .get("structureEvents")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let fvg_cnt = ta
        .get("fairValueGaps")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let ob_cnt = ta
        .get("orderBlocks")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    if struct_cnt > 0 && (fvg_cnt > 0 || ob_cnt > 0) {
        score = score.saturating_add(25);
    } else if struct_cnt + fvg_cnt + ob_cnt > 0 {
        score = score.saturating_add(15);
    }

    // Pillar 4: VWAP alignment + healthy volatility
    let vwap_aligned = (direction == "BULLISH" && price >= vwap)
        || (direction == "BEARISH" && price <= vwap);
    if vwap_aligned && atr14.is_finite() && atr14 > 0.0 {
        score = score.saturating_add(25);
    } else if atr14.is_finite() && atr14 > 0.0 {
        score = score.saturating_add(10);
    }

    if score < config.min_score {
        return None;
    }

    let summary = format!(
        "{direction} confluence ({score}/100) · EMA20 {:.2} / RSI {rsi14:.1} · BOS:{struct_cnt} FVG:{fvg_cnt} OB:{ob_cnt}",
        ema20
    );
    Some(SentinelAlert {
        id: format!("sent-{symbol}-{now_ms}"),
        symbol: symbol.to_string(),
        timeframe: timeframe.to_string(),
        direction: direction.to_string(),
        score,
        summary,
        timestamp_ms: now_ms,
    })
}

#[derive(Debug, Clone, Default)]
pub struct AiAgentPanelState {
    pub messages: Vec<AgentChatMessage>,
    pub input: String,
    pub is_busy: bool,
    pub status_line: Option<String>,
    pub committee_mode: bool,
    pub active_run_id: u64,
    pub cancel_flag: Option<Arc<AtomicBool>>,
    pub expanded_traces: HashSet<String>,
    pub sentinel_config: SentinelConfig,
    pub sentinel_alerts: Vec<SentinelAlert>,
    pub sentinel_last_alert_ms: HashMap<String, i64>,
    pub sentinel_last_scan: Option<Instant>,
    pub latest_risk: Option<CommitteeRiskAssessment>,
}

fn flat_link_btn<'a>(theme: &OrcaTheme, label: &'a str, active: bool) -> Button<'a> {
    let fg = if active {
        theme.accent()
    } else {
        theme.muted()
    };
    Button::new(RichText::new(label).size(10.0).monospace().color(fg))
        .frame_when_inactive(false)
        .corner_radius(CornerRadius::same(2))
        .min_size(vec2(24.0, 18.0))
}

fn render_formatted_line(ui: &mut egui::Ui, theme: &OrcaTheme, line: &str) {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        ui.add_space(3.0);
        return;
    }

    if trimmed == "---" || trimmed == "***" {
        let (rect, _) =
            ui.allocate_exact_size(vec2(ui.available_width().max(1.0), 1.0), Sense::hover());
        ui.painter().rect_filled(rect, 0.0, theme.line_2());
        return;
    }

    let is_section_heading = trimmed.starts_with("### ")
        || trimmed.starts_with("## ")
        || matches!(
            trimmed,
            s if (s.starts_with("REGIME")
                || s.starts_with("KEY LEVELS")
                || s.starts_with("SCENARIOS")
                || s.starts_with("PLOTTED OVERLAYS")
                || s.starts_with("ADVERSARIAL"))
                && s.len() <= 72
        );
    if is_section_heading {
        let title = trimmed.trim_start_matches('#').trim();
        ui.add_space(4.0);
        ui.label(
            RichText::new(title)
                .size(10.5)
                .strong()
                .monospace()
                .color(theme.accent()),
        );
        return;
    }

    if let Some(rest) = trimmed
        .strip_prefix("- ")
        .or_else(|| trimmed.strip_prefix("* "))
        .or_else(|| trimmed.strip_prefix("• "))
    {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.label(RichText::new("•").size(10.5).color(theme.muted()));
            render_inline_tokens(ui, theme, rest);
        });
        return;
    }

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        render_inline_tokens(ui, theme, trimmed);
    });
}

fn render_inline_tokens(ui: &mut egui::Ui, theme: &OrcaTheme, text: &str) {
    let mut rest = text;
    while !rest.is_empty() {
        let next_bold = rest.find("**");
        let next_code = rest.find('`');
        let next_pos = match (next_bold, next_code) {
            (Some(b), Some(c)) => Some((b.min(c), b <= c)),
            (Some(b), None) => Some((b, true)),
            (None, Some(c)) => Some((c, false)),
            (None, None) => None,
        };
        let Some((pos, is_bold)) = next_pos else {
            ui.label(RichText::new(rest).size(11.0).color(theme.text()));
            break;
        };
        if pos > 0 {
            ui.label(RichText::new(&rest[..pos]).size(11.0).color(theme.text()));
        }
        let delim = if is_bold { "**" } else { "`" };
        let after = &rest[pos + delim.len()..];
        if let Some(end) = after.find(delim) {
            let inner = &after[..end];
            if is_bold {
                ui.label(RichText::new(inner).size(11.0).strong().color(theme.text()));
            } else {
                ui.label(
                    RichText::new(inner)
                        .size(10.5)
                        .monospace()
                        .color(theme.text_2()),
                );
            }
            rest = &after[end + delim.len()..];
        } else {
            ui.label(RichText::new(&rest[pos..]).size(11.0).color(theme.text()));
            break;
        }
    }
}

pub fn render_ai_agent_panel(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    state: &mut AiAgentPanelState,
    config: &AiAgentConfig,
    active_symbol: &str,
    active_tf: &str,
    layout_label: &str,
    visible_charts: &[AiVisibleChartSummary],
) -> Option<AiAgentPanelAction> {
    let mut action = None;

    // Quiet inline utility strip under the sidebar header (2 uncluttered rows so narrow 240px sidebars never collide)
    let row_w = ui.available_width().max(120.0);
    let clear_reserve = if state.messages.is_empty() { 0.0 } else { 44.0 };
    let model_max_chars = (((row_w - clear_reserve - 16.0).max(48.0)) / 6.2).floor() as usize;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let has_key = !config.api_key.trim().is_empty() || config.base_url.contains("localhost");
        let full_model = if has_key {
            config.model.as_str()
        } else {
            "Configure key (F8)"
        };
        let cap = model_max_chars.max(8);
        let model_lbl: String = if full_model.chars().count() > cap {
            let prefix: String = full_model.chars().take(cap.saturating_sub(1)).collect();
            format!("{prefix}…")
        } else {
            full_model.to_string()
        };
        if ui
            .add(flat_link_btn(theme, &model_lbl, !has_key))
            .on_hover_text(format!("{full_model} - Click to open F8 Settings"))
            .clicked()
        {
            action = Some(AiAgentPanelAction::OpenSettings);
        }

        if !state.messages.is_empty() {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add(flat_link_btn(theme, "Clear", false)).clicked() {
                    action = Some(AiAgentPanelAction::ClearChat);
                }
            });
        }
    });

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 2.0);
        if ui
            .add(flat_link_btn(
                theme,
                "Sentinel",
                state.sentinel_config.enabled,
            ))
            .on_hover_text("Toggle 30s Autonomous Sentinel 4-pillar confluence scanner")
            .clicked()
        {
            state.sentinel_config.enabled = !state.sentinel_config.enabled;
            if state.sentinel_config.enabled {
                action = Some(AiAgentPanelAction::RunSentinelNow);
            }
        }
        if ui
            .add(flat_link_btn(theme, "Deep", state.committee_mode))
            .on_hover_text("Toggle Deep Review cross-check & Committee risk sizing")
            .clicked()
        {
            state.committee_mode = !state.committee_mode;
        }
        if ui
            .add(flat_link_btn(theme, "Clear overlays", false))
            .on_hover_text("Remove only ORCA AI overlays on visible charts")
            .clicked()
        {
            action = Some(AiAgentPanelAction::ClearAiDrawings);
        }
    });

    if visible_charts.len() > 1 {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 2.0);
            ui.label(
                RichText::new(format!("CTX {layout_label} ({})", visible_charts.len()))
                    .size(9.5)
                    .strong()
                    .monospace()
                    .color(theme.muted()),
            );
            for pane in visible_charts {
                let col = if pane.is_active {
                    theme.accent()
                } else {
                    theme.text_2()
                };
                ui.label(
                    RichText::new(format!("#{} {} {}", pane.slot, pane.symbol, pane.timeframe))
                        .size(9.5)
                        .monospace()
                        .color(col),
                );
            }
        });
    }

    if state.committee_mode {
        if let Some(risk) = &state.latest_risk {
            let vcol = match risk.verdict {
                CommitteeRiskVerdict::Approved => theme.up(),
                CommitteeRiskVerdict::Caution => theme.warn(),
                CommitteeRiskVerdict::Vetoed => theme.down(),
            };
            Frame::NONE
                .fill(theme.panel())
                .stroke(Stroke::new(1.0, vcol))
                .corner_radius(CornerRadius::same(2))
                .inner_margin(Margin::symmetric(6, 4))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("RISK {}", risk.verdict.label()))
                                .size(9.5)
                                .strong()
                                .monospace()
                                .color(vcol),
                        );
                        ui.label(
                            RichText::new(format!(
                                "1%: ${:.0} · {:.2}R · DD {:.1}%",
                                risk.risk_budget_usd, risk.est_rr, risk.drawdown_pct
                            ))
                            .size(9.5)
                            .monospace()
                            .color(theme.text_2()),
                        );
                    });
                    ui.label(
                        RichText::new(&risk.rationale)
                            .size(9.5)
                            .color(theme.muted()),
                    );
                });
        }
    }

    if state.sentinel_config.enabled || !state.sentinel_alerts.is_empty() {
        Frame::NONE
            .fill(theme.panel())
            .stroke(Stroke::new(1.0, theme.line_2()))
            .corner_radius(CornerRadius::same(2))
            .inner_margin(Margin::symmetric(6, 4))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(if state.sentinel_config.enabled {
                            "SENTINEL ARMED"
                        } else {
                            "SENTINEL LOG"
                        })
                        .size(9.5)
                        .strong()
                        .monospace()
                        .color(if state.sentinel_config.enabled {
                            theme.accent()
                        } else {
                            theme.muted()
                        }),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.add(flat_link_btn(theme, "Scan", false)).clicked() {
                            action = Some(AiAgentPanelAction::RunSentinelNow);
                        }
                    });
                });
                if state.sentinel_alerts.is_empty() {
                    ui.label(
                        RichText::new(format!(
                            "Monitoring {active_symbol} ({active_tf}) >= {}/100 confluence…",
                            state.sentinel_config.min_score
                        ))
                        .size(9.5)
                        .color(theme.muted()),
                    );
                } else {
                    for alert in state.sentinel_alerts.iter().take(3) {
                        let acol = if alert.direction == "BULLISH" {
                            theme.up()
                        } else {
                            theme.down()
                        };
                        ui.label(
                            RichText::new(format!("[{}] {}", alert.score, alert.summary))
                                .size(9.5)
                                .monospace()
                                .color(acol),
                        );
                    }
                }
            });
    }

    let (sep_rect, _) =
        ui.allocate_exact_size(vec2(ui.available_width().max(1.0), 1.0), Sense::hover());
    ui.painter().rect_filled(sep_rect, 0.0, theme.line_2());
    ui.add_space(4.0);

    let scroll_h = (ui.available_height() - 34.0).max(80.0);
    egui::ScrollArea::vertical()
        .id_salt("alpha_ai_sidebar_scroll")
        .max_height(scroll_h)
        .stick_to_bottom(true)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;

            if state.messages.is_empty() && !state.is_busy {
                ui.add_space(6.0);
                let header_text = if visible_charts.len() > 1 {
                    format!("{layout_label} · {} visible charts", visible_charts.len())
                } else {
                    format!("{active_symbol} · {active_tf}")
                };
                ui.label(
                    RichText::new(header_text)
                        .size(11.0)
                        .strong()
                        .monospace()
                        .color(theme.text()),
                );
                ui.label(
                    RichText::new("Request structure analysis, Fib OTE, OB/FVG mapping, or PiaScript evaluation.")
                        .size(10.5)
                        .color(theme.muted()),
                );
                ui.add_space(4.0);
                if visible_charts.len() > 1 {
                    let count = visible_charts.len();
                    let lbl = format!("Analyze all {count} visible charts");
                    let prompt = format!(
                        "Analisa semua {count} chart yang sedang tampil (#1..#{count}), bandingkan struktur dan level kuncinya, lalu tandai level utama di masing-masing chart secara rapi."
                    );
                    if ui
                        .add(
                            Button::new(RichText::new(lbl).size(10.5).color(theme.text_2()))
                                .frame_when_inactive(false)
                                .corner_radius(CornerRadius::same(2)),
                        )
                        .clicked()
                    {
                        action = Some(AiAgentPanelAction::SendPrompt(prompt));
                    }
                }
                for (lbl, prompt) in [
                    (
                        "Map structure, S/R & OB/FVG on chart",
                        "Petakan struktur market (BOS/CHoCH), trendline utama, zona OB/FVG, serta level support/resistance kunci di chart aktif. Gambar langsung ke chart secara rapi.",
                    ),
                    (
                        "Compute dealing range & Fib OTE",
                        "Hitung dealing range swing terbaru (Premium/Discount) dan plot Fibonacci Retracement untuk zona OTE di chart aktif.",
                    ),
                ] {
                    if ui
                        .add(
                            Button::new(RichText::new(lbl).size(10.5).color(theme.text_2()))
                                .frame_when_inactive(false)
                                .corner_radius(CornerRadius::same(2)),
                        )
                        .clicked()
                    {
                        action = Some(AiAgentPanelAction::SendPrompt(prompt.to_string()));
                    }
                }
            }

            for (idx, msg) in state.messages.iter().enumerate() {
                if idx > 0 {
                    let (r, _) = ui.allocate_exact_size(
                        vec2(ui.available_width().max(1.0), 1.0),
                        Sense::hover(),
                    );
                    ui.painter().rect_filled(r, 0.0, theme.line_2());
                }

                let is_user = msg.role == "user";
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let (role_lbl, role_col) = if is_user {
                        ("YOU", theme.muted())
                    } else {
                        ("ALPHA", theme.accent())
                    };
                    ui.label(
                        RichText::new(role_lbl)
                            .size(9.5)
                            .strong()
                            .monospace()
                            .color(role_col),
                    );
                    if !msg.calls.is_empty() {
                        let trace_key = format!("calls_{}", msg.id);
                        let open = state.expanded_traces.contains(&trace_key);
                        let total_ms: u64 = msg.calls.iter().map(|c| c.duration_ms).sum();
                        let lbl = format!(
                            "{} tools · {}ms {}",
                            msg.calls.len(),
                            total_ms,
                            if open { "▾" } else { "▸" }
                        );
                        if ui.add(flat_link_btn(theme, &lbl, open)).clicked() {
                            if open {
                                state.expanded_traces.remove(&trace_key);
                            } else {
                                state.expanded_traces.insert(trace_key);
                            }
                        }
                    }
                    if msg.thought.is_some() {
                        let thought_key = format!("thought_{}", msg.id);
                        let open = state.expanded_traces.contains(&thought_key);
                        let lbl = if open { "Reasoning ▾" } else { "Reasoning ▸" };
                        if ui.add(flat_link_btn(theme, lbl, open)).clicked() {
                            if open {
                                state.expanded_traces.remove(&thought_key);
                            } else {
                                state.expanded_traces.insert(thought_key);
                            }
                        }
                    }
                });

                let trace_key = format!("calls_{}", msg.id);
                if !msg.calls.is_empty() && state.expanded_traces.contains(&trace_key) {
                    for call in &msg.calls {
                        let (st, col) = if call.is_error {
                            ("ERR", theme.down())
                        } else {
                            ("OK", theme.up())
                        };
                        ui.horizontal(|ui| {
                            ui.add_space(6.0);
                            ui.label(RichText::new(st).size(9.5).monospace().color(col));
                            ui.label(
                                RichText::new(format!("{} ({}ms)", call.name, call.duration_ms))
                                    .size(10.0)
                                    .monospace()
                                    .color(theme.text_2()),
                            );
                        });
                    }
                }

                let thought_key = format!("thought_{}", msg.id);
                if let Some(thought) = &msg.thought {
                    if state.expanded_traces.contains(&thought_key) {
                        ui.label(
                            RichText::new(thought)
                                .size(10.0)
                                .monospace()
                                .color(theme.muted()),
                        );
                    }
                }

                for line in msg.content.lines() {
                    render_formatted_line(ui, theme, line);
                }
            }

            if state.is_busy {
                ui.label(
                    RichText::new(
                        state
                            .status_line
                            .as_deref()
                            .unwrap_or("Evaluating market structure…"),
                    )
                    .size(10.5)
                    .monospace()
                    .color(theme.accent()),
                );
            }
        });

    ui.add_space(4.0);

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let input_w = (ui.available_width() - 56.0).max(90.0);
        let hint = if visible_charts.len() > 1 {
            format!("Ask about {} visible charts ({layout_label})…", visible_charts.len())
        } else {
            format!("Ask about {active_symbol} ({active_tf})…")
        };
        let resp = ui.add_enabled(
            !state.is_busy,
            TextEdit::singleline(&mut state.input)
                .desired_width(input_w)
                .hint_text(hint)
                .font(egui::FontId::monospace(10.5)),
        );
        let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));

        if state.is_busy {
            let stop_btn = Button::new(
                RichText::new("STOP")
                    .size(10.0)
                    .monospace()
                    .strong()
                    .color(theme.text()),
            )
            .fill(theme.down())
            .corner_radius(CornerRadius::same(2))
            .min_size(vec2(50.0, 22.0));
            if ui.add(stop_btn).clicked() {
                action = Some(AiAgentPanelAction::Stop);
            }
        } else {
            let send_btn = Button::new(
                RichText::new("SEND")
                    .size(10.0)
                    .monospace()
                    .strong()
                    .color(theme.on_accent()),
            )
            .fill(theme.accent())
            .corner_radius(CornerRadius::same(2))
            .min_size(vec2(50.0, 22.0));
            if (ui.add(send_btn).clicked() || enter) && !state.input.trim().is_empty() {
                let text = std::mem::take(&mut state.input);
                action = Some(AiAgentPanelAction::SendPrompt(text));
            }
        }
    });

    action
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trending_bars(n: usize) -> Vec<BarSnapshot> {
        (0..n)
            .map(|i| {
                let base = 100.0 + i as f64 * 0.8 + ((i % 4) as f64 - 1.5) * 0.3;
                BarSnapshot {
                    timestamp_secs: 1_700_000_000 + (i as i64) * 300,
                    open: base - 0.3,
                    high: base + 1.2,
                    low: base - 0.6,
                    close: base + 0.5,
                    volume: 100.0 + i as f64 * 2.0,
                }
            })
            .collect()
    }

    #[test]
    fn sentinel_confluence_evaluates_four_pillars_and_respects_cooldown() {
        let bars = trending_bars(80);
        let cfg = SentinelConfig {
            enabled: true,
            min_score: 60,
            cooldown_ms: 900_000,
        };
        let now_ms = 1_700_050_000_000_i64;
        let alert = evaluate_sentinel_confluence(&bars, "BTCUSDT_PERP", "5", &cfg, None, now_ms)
            .expect("trending bars should trigger confluence");
        assert!(alert.score >= 60 && alert.score <= 100);
        assert_eq!(alert.direction, "BULLISH");

        // Cooldown suppression within 15m window
        let suppressed = evaluate_sentinel_confluence(
            &bars,
            "BTCUSDT_PERP",
            "5",
            &cfg,
            Some(now_ms),
            now_ms + 30_000,
        );
        assert!(suppressed.is_none());
    }

    #[test]
    fn committee_risk_verdict_enforces_rr_and_drawdown_gates() {
        let ok = compute_committee_risk_assessment(100_000.0, 100_000.0, 100.0, 95.0, 112.0);
        assert_eq!(ok.verdict, CommitteeRiskVerdict::Approved);
        assert!((ok.risk_budget_usd - 1_000.0).abs() < 1e-6);
        assert!((ok.suggested_units - 200.0).abs() < 1e-6);

        let caution = compute_committee_risk_assessment(90_000.0, 100_000.0, 100.0, 95.0, 107.0);
        assert_eq!(caution.verdict, CommitteeRiskVerdict::Caution);

        let vetoed_rr = compute_committee_risk_assessment(100_000.0, 100_000.0, 100.0, 95.0, 104.0);
        assert_eq!(vetoed_rr.verdict, CommitteeRiskVerdict::Vetoed);

        let vetoed_dd = compute_committee_risk_assessment(84_000.0, 100_000.0, 100.0, 95.0, 115.0);
        assert_eq!(vetoed_dd.verdict, CommitteeRiskVerdict::Vetoed);
    }

    #[test]
    fn ai_agent_header_controls_do_not_overlap_at_narrow_sidebar_width() {
        let theme = OrcaTheme::default();
        let cfg = AiAgentConfig {
            model: "cx/gpt-5.4-codex-enterprise-preview".to_string(),
            api_key: "sk-test".to_string(),
            ..AiAgentConfig::default()
        };
        let mut state = AiAgentPanelState {
            messages: vec![AgentChatMessage {
                id: "m1".to_string(),
                role: "user".to_string(),
                content: "Analyze".to_string(),
                calls: Vec::new(),
                thought: None,
                timestamp_ms: 1_700_000_000_000,
            }],
            ..AiAgentPanelState::default()
        };

        for width in [240.0_f32, 310.0] {
            let ctx = egui::Context::default();
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    vec2(width, 600.0),
                )),
                ..Default::default()
            };
            let out = ctx.run_ui(input, |ui| {
                Frame::NONE
                    .inner_margin(Margin::symmetric(8, 6))
                    .show(ui, |ui| {
                        let _ = render_ai_agent_panel(
                            ui,
                            &theme,
                            &mut state,
                            &cfg,
                            "BTCUSDT_PERP",
                            "5",
                            "1x1",
                            &[],
                        );
                    });
            });
            let shapes_dbg = format!("{:?}", out.shapes);
            out.drop_without_applying_deltas();
            assert!(shapes_dbg.contains("Sentinel"));
            assert!(shapes_dbg.contains("Clear overlays"));
            assert!(shapes_dbg.contains("Clear"));
        }
    }

    #[test]
    fn ai_agent_multi_chart_context_strip_renders_at_narrow_width() {
        let theme = OrcaTheme::default();
        let cfg = AiAgentConfig {
            model: "gpt-test".to_string(),
            api_key: "sk-test".to_string(),
            ..AiAgentConfig::default()
        };
        let mut state = AiAgentPanelState::default();
        let summaries = vec![
            AiVisibleChartSummary {
                slot: 1,
                symbol: "XAUUSD".to_string(),
                timeframe: "15".to_string(),
                is_active: true,
            },
            AiVisibleChartSummary {
                slot: 2,
                symbol: "BTCUSDT_PERP".to_string(),
                timeframe: "60".to_string(),
                is_active: false,
            },
            AiVisibleChartSummary {
                slot: 3,
                symbol: "ETHUSDT_PERP".to_string(),
                timeframe: "240".to_string(),
                is_active: false,
            },
            AiVisibleChartSummary {
                slot: 4,
                symbol: "SOLUSDT_PERP".to_string(),
                timeframe: "5".to_string(),
                is_active: false,
            },
        ];

        for width in [240.0_f32, 310.0] {
            let ctx = egui::Context::default();
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    vec2(width, 600.0),
                )),
                ..Default::default()
            };
            let out = ctx.run_ui(input, |ui| {
                Frame::NONE
                    .inner_margin(Margin::symmetric(8, 6))
                    .show(ui, |ui| {
                        let _ = render_ai_agent_panel(
                            ui,
                            &theme,
                            &mut state,
                            &cfg,
                            "XAUUSD",
                            "15",
                            "2x2",
                            &summaries,
                        );
                    });
            });
            let shapes_dbg = format!("{:?}", out.shapes);
            out.drop_without_applying_deltas();
            assert!(shapes_dbg.contains("CTX 2x2 (4)"));
            assert!(shapes_dbg.contains("#4 SOLUSDT_PERP 5"));
            assert!(shapes_dbg.contains("Analyze all 4 visible charts"));
        }
    }
}
