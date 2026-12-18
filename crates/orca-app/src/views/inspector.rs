use egui::{Align, CornerRadius, Frame, Layout, Margin, RichText, Stroke, TextEdit};
use orca_core::db::StoredAlert;
use orca_core::market_ipc::MarketTick;

use crate::shell::format_price;
use crate::theme::OrcaTheme;
use crate::views::alpha::alerts::AlertDirection;
use crate::views::alpha::workspace::{render_code_badge, terminal_button};
use crate::views::monitor::models::NewsWireItem;

#[derive(Debug, Clone, PartialEq)]
pub enum InspectorAction {
    Close,
    OpenAlpha(String),
    OpenSymbolNews(String),
    OpenArticle(NewsWireItem),
    CreateAlert {
        symbol: String,
        price: f64,
        direction: AlertDirection,
    },
    DeleteAlert(String),
}

#[derive(Debug, Clone)]
pub struct InspectorState {
    pub alert_price_input: String,
    pub alert_above: bool,
    pub alert_error: Option<String>,
}

impl Default for InspectorState {
    fn default() -> Self {
        Self {
            alert_price_input: String::new(),
            alert_above: true,
            alert_error: None,
        }
    }
}

pub fn infer_instrument_facts(symbol: &str) -> (&'static str, &'static str, &'static str) {
    let up = symbol.trim().to_ascii_uppercase();
    if up.ends_with("_PERP") {
        ("Crypto Perpetual", "PIA Perpetuals", "24/7 Continuous")
    } else if up.ends_with("_SPOT") {
        ("Crypto Spot", "PIA Spot", "24/7 Continuous")
    } else if up.contains("XAU") || up.contains("XAG") {
        ("Precious Metal", "OTC / Metals", "23/5 Global")
    } else if up.contains("NAS100") || up.contains("US30") || up.contains("SPX") || up.starts_with("FH_") {
        ("Equity Index", "Futures / CFD", "NY + Globex")
    } else {
        ("FX / Macro Cross", "Interbank Liquidity", "24/5 Sydney-NY")
    }
}

fn related_news_for_symbol<'a>(symbol: &str, news: &'a [NewsWireItem]) -> (Vec<&'a NewsWireItem>, bool) {
    let up = symbol.trim().to_ascii_uppercase();
    let base = up
        .trim_end_matches("_PERP")
        .trim_end_matches("_SPOT")
        .trim_end_matches("USDT")
        .trim_end_matches("USD");
    let matched: Vec<&NewsWireItem> = news
        .iter()
        .filter(|item| {
            item.symbols.iter().any(|s| {
                let su = s.trim().to_ascii_uppercase();
                su == up || (!base.is_empty() && su.contains(base))
            }) || (!base.is_empty()
                && (item.title.to_ascii_uppercase().contains(base)
                    || item.summary.to_ascii_uppercase().contains(base)))
        })
        .take(3)
        .collect();
    if !matched.is_empty() {
        return (matched, true);
    }
    (news.iter().take(3).collect(), false)
}

pub fn render_instrument_inspector(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    state: &mut InspectorState,
    symbol: &str,
    tick: Option<&MarketTick>,
    last_price: Option<f64>,
    pct_24h: Option<f64>,
    news: &[NewsWireItem],
    alerts: &[StoredAlert],
) -> Vec<InspectorAction> {
    let mut actions = Vec::new();
    let clean_sym = symbol.trim();
    let (asset_class, venue, session) = infer_instrument_facts(clean_sym);

    // Header
    Frame::NONE
        .fill(theme.bar())
        .stroke(Stroke::new(1.0, theme.line()))
        .inner_margin(Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                render_code_badge(ui, theme, "LINK A", 20.0, theme.accent());
                ui.label(
                    RichText::new(if clean_sym.is_empty() {
                        "—"
                    } else {
                        clean_sym
                    })
                    .size(12.0)
                    .strong()
                    .monospace()
                    .color(theme.text()),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add(terminal_button(theme, "×", false))
                        .on_hover_text("Close Inspector (Esc)")
                        .clicked()
                    {
                        actions.push(InspectorAction::Close);
                    }
                });
            });
        });

    egui::ScrollArea::vertical()
        .id_salt("instrument_inspector_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            Frame::NONE
                .inner_margin(Margin::symmetric(8, 8))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;

                    // Live Quote card
                    Frame::NONE
                        .fill(theme.panel())
                        .stroke(Stroke::new(1.0, theme.line()))
                        .corner_radius(CornerRadius::same(2))
                        .inner_margin(Margin::same(8))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new("LIVE QUOTE")
                                    .size(10.0)
                                    .strong()
                                    .monospace()
                                    .color(theme.accent()),
                            );
                            ui.add_space(4.0);
                            let bid = tick.and_then(|t| t.bid);
                            let ask = tick.and_then(|t| t.ask);
                            let spread = match (bid, ask) {
                                (Some(b), Some(a)) if a >= b => Some(a - b),
                                _ => None,
                            };
                            egui::Grid::new("inspector_quote_grid")
                                .num_columns(2)
                                .spacing([12.0, 4.0])
                                .show(ui, |ui| {
                                    ui.label(RichText::new("LAST").size(10.0).monospace().color(theme.muted()));
                                    ui.label(
                                        RichText::new(last_price.map(format_price).unwrap_or_else(|| "—".to_string()))
                                            .size(11.0)
                                            .strong()
                                            .monospace()
                                            .color(theme.text()),
                                    );
                                    ui.end_row();

                                    ui.label(RichText::new("24H").size(10.0).monospace().color(theme.muted()));
                                    let (pct_txt, pct_col) = match pct_24h.filter(|v| v.is_finite()) {
                                        Some(v) if v >= 0.0 => (format!("{v:+.2}%"), theme.up()),
                                        Some(v) => (format!("{v:+.2}%"), theme.down()),
                                        None => ("—".to_string(), theme.muted()),
                                    };
                                    ui.label(RichText::new(pct_txt).size(11.0).monospace().color(pct_col));
                                    ui.end_row();

                                    ui.label(RichText::new("BID").size(10.0).monospace().color(theme.muted()));
                                    ui.label(
                                        RichText::new(bid.map(format_price).unwrap_or_else(|| "—".to_string()))
                                            .size(10.5)
                                            .monospace()
                                            .color(theme.up()),
                                    );
                                    ui.end_row();

                                    ui.label(RichText::new("ASK").size(10.0).monospace().color(theme.muted()));
                                    ui.label(
                                        RichText::new(ask.map(format_price).unwrap_or_else(|| "—".to_string()))
                                            .size(10.5)
                                            .monospace()
                                            .color(theme.down()),
                                    );
                                    ui.end_row();

                                    ui.label(RichText::new("SPREAD").size(10.0).monospace().color(theme.muted()));
                                    ui.label(
                                        RichText::new(spread.map(format_price).unwrap_or_else(|| "—".to_string()))
                                            .size(10.5)
                                            .monospace()
                                            .color(theme.text_2()),
                                    );
                                    ui.end_row();
                                });
                        });

                    // Metadata facts card
                    Frame::NONE
                        .fill(theme.panel())
                        .stroke(Stroke::new(1.0, theme.line()))
                        .corner_radius(CornerRadius::same(2))
                        .inner_margin(Margin::same(8))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new("INSTRUMENT PROFILE")
                                    .size(10.0)
                                    .strong()
                                    .monospace()
                                    .color(theme.accent()),
                            );
                            ui.add_space(4.0);
                            egui::Grid::new("inspector_facts_grid")
                                .num_columns(2)
                                .spacing([12.0, 4.0])
                                .show(ui, |ui| {
                                    for (k, v) in [
                                        ("CLASS", asset_class),
                                        ("VENUE", venue),
                                        ("SESSION", session),
                                    ] {
                                        ui.label(RichText::new(k).size(10.0).monospace().color(theme.muted()));
                                        ui.label(RichText::new(v).size(10.5).color(theme.text()));
                                        ui.end_row();
                                    }
                                });
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                if ui
                                    .add_enabled(
                                        !clean_sym.is_empty(),
                                        terminal_button(theme, "OPEN ALPHA", false),
                                    )
                                    .clicked()
                                {
                                    actions.push(InspectorAction::OpenAlpha(clean_sym.to_string()));
                                }
                                if ui
                                    .add_enabled(
                                        !clean_sym.is_empty(),
                                        terminal_button(theme, "SYMBOL NEWS", false),
                                    )
                                    .clicked()
                                {
                                    actions.push(InspectorAction::OpenSymbolNews(
                                        clean_sym.to_string(),
                                    ));
                                }
                            });
                        });

                    // Alerts card
                    Frame::NONE
                        .fill(theme.panel())
                        .stroke(Stroke::new(1.0, theme.line()))
                        .corner_radius(CornerRadius::same(2))
                        .inner_margin(Margin::same(8))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new("PRICE ALERTS")
                                    .size(10.0)
                                    .strong()
                                    .monospace()
                                    .color(theme.accent()),
                            );
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                ui.add(
                                    TextEdit::singleline(&mut state.alert_price_input)
                                        .desired_width(105.0)
                                        .hint_text("Target price")
                                        .font(egui::FontId::monospace(10.5)),
                                );
                                let dir_lbl = if state.alert_above { "ABOVE" } else { "BELOW" };
                                if ui
                                    .add(terminal_button(theme, dir_lbl, true))
                                    .clicked()
                                {
                                    state.alert_above = !state.alert_above;
                                }
                                if ui
                                    .add_enabled(
                                        !clean_sym.is_empty(),
                                        terminal_button(theme, "+ ADD", false),
                                    )
                                    .clicked()
                                {
                                    match state.alert_price_input.trim().parse::<f64>() {
                                        Ok(price) if price.is_finite() && price > 0.0 => {
                                            state.alert_error = None;
                                            let direction = if state.alert_above {
                                                AlertDirection::Above
                                            } else {
                                                AlertDirection::Below
                                            };
                                            state.alert_price_input.clear();
                                            actions.push(InspectorAction::CreateAlert {
                                                symbol: clean_sym.to_string(),
                                                price,
                                                direction,
                                            });
                                        }
                                        _ => {
                                            state.alert_error =
                                                Some("Enter a positive numeric target".to_string());
                                        }
                                    }
                                }
                            });
                            if let Some(err) = state.alert_error.as_deref() {
                                ui.label(RichText::new(err).size(10.0).color(theme.down()));
                            }

                            let sym_alerts: Vec<&StoredAlert> = alerts
                                .iter()
                                .filter(|a| a.symbol.eq_ignore_ascii_case(clean_sym))
                                .collect();
                            if sym_alerts.is_empty() {
                                ui.label(
                                    RichText::new("No active price alerts for this symbol.")
                                        .size(10.0)
                                        .color(theme.muted()),
                                );
                            } else {
                                for alert in sym_alerts.into_iter().take(5) {
                                    ui.horizontal(|ui| {
                                        let col = if alert.triggered {
                                            theme.muted()
                                        } else {
                                            theme.text()
                                        };
                                        ui.label(
                                            RichText::new(format!(
                                                "{} {} {}",
                                                alert.direction.to_ascii_uppercase(),
                                                format_price(alert.target_price),
                                                if alert.triggered { "[HIT]" } else { "" }
                                            ))
                                            .size(10.5)
                                            .monospace()
                                            .color(col),
                                        );
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            if ui.add(terminal_button(theme, "DEL", false)).clicked() {
                                                actions.push(InspectorAction::DeleteAlert(
                                                    alert.id.clone(),
                                                ));
                                            }
                                        });
                                    });
                                }
                            }
                        });

                    // Related headlines card
                    Frame::NONE
                        .fill(theme.panel())
                        .stroke(Stroke::new(1.0, theme.line()))
                        .corner_radius(CornerRadius::same(2))
                        .inner_margin(Margin::same(8))
                        .show(ui, |ui| {
                            let (items, symbol_matched) = related_news_for_symbol(clean_sym, news);
                            ui.label(
                                RichText::new(if symbol_matched {
                                    "RELATED HEADLINES"
                                } else {
                                    "LATEST WIRE HEADLINES"
                                })
                                .size(10.0)
                                .strong()
                                .monospace()
                                .color(theme.accent()),
                            );
                            ui.add_space(4.0);
                            if items.is_empty() {
                                ui.label(
                                    RichText::new("No news items synced yet.")
                                        .size(10.5)
                                        .color(theme.muted()),
                                );
                            } else {
                                for item in items {
                                    if ui
                                        .selectable_label(
                                            false,
                                            RichText::new(&item.title).size(10.5).color(theme.text()),
                                        )
                                        .clicked()
                                    {
                                        actions.push(InspectorAction::OpenArticle(item.clone()));
                                    }
                                    ui.label(
                                        RichText::new(item.source.to_ascii_uppercase())
                                            .size(9.5)
                                            .monospace()
                                            .color(theme.muted()),
                                    );
                                    ui.separator();
                                }
                            }
                        });
                });
        });

    actions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inspector_renders_facts_quote_alerts_and_news_at_300px() {
        assert_eq!(
            infer_instrument_facts("BTCUSDT_PERP").0,
            "Crypto Perpetual"
        );
        assert_eq!(infer_instrument_facts("XAUUSD").0, "Precious Metal");

        let theme = OrcaTheme::default();
        let mut state = InspectorState::default();
        let tick = MarketTick {
            s: "BTCUSDT_PERP".to_string(),
            p: 95_000.0,
            bid: Some(94_995.0),
            ask: Some(95_005.0),
            chg24: Some(2.4),
            ..Default::default()
        };
        let alerts = vec![StoredAlert {
            id: "a1".to_string(),
            symbol: "BTCUSDT_PERP".to_string(),
            target_price: 96_000.0,
            direction: "above".to_string(),
            triggered: false,
            note: None,
            created_at: 1_700_000_000_000,
            triggered_at: None,
        }];
        let news = vec![NewsWireItem {
            id: "n1".to_string(),
            title: "BTC spot inflows accelerate".to_string(),
            source: "REUTERS".to_string(),
            url: "https://example.com".to_string(),
            media_url: None,
            published_at: None,
            impact: None,
            sentiment: None,
            summary: String::new(),
            content: String::new(),
            symbols: vec!["BTCUSDT_PERP".to_string()],
            category: None,
        }];

        let ctx = egui::Context::default();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(300.0, 620.0),
            )),
            ..Default::default()
        };
        let out = ctx.run_ui(input, |ui| {
            let actions = render_instrument_inspector(
                ui,
                &theme,
                &mut state,
                "BTCUSDT_PERP",
                Some(&tick),
                Some(95_000.0),
                Some(2.4),
                &news,
                &alerts,
            );
            assert!(actions.is_empty());
        });
        let shapes_dbg = format!("{:?}", out.shapes);
        out.drop_without_applying_deltas();
        assert!(shapes_dbg.contains("LIVE QUOTE"));
        assert!(shapes_dbg.contains("96000.00"));
        assert!(shapes_dbg.contains("BTC spot inflows accelerate"));
    }
}
