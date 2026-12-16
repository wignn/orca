#![allow(dead_code)]

use std::collections::BTreeSet;

use chrono::{DateTime, Utc};
use egui::{Align, Color32, CornerRadius, Frame, Layout, Margin, Pos2, Rect, RichText, Sense, Stroke, TextEdit};

use super::models::{
    calendar_item_phase, filter_calendar_items, filter_news_items, format_liquidity_usd,
    split_symbol_label, CalendarImpact, CalendarPhase, FearGreedView, MacroCalendarItem,
    NewsWireItem, UsLiquidityView,
};
use super::{render_filter_chip, render_section_header};
use crate::theme::OrcaTheme;

#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::large_enum_variant)]
pub enum NewsPanelAction {
    Sync,
    OpenArticle(NewsWireItem),
}

#[derive(Debug, Clone, Default)]
pub struct NewsPanelFilter {
    pub symbol_only: bool,
    pub query: String,
}

#[derive(Debug, Clone, Default)]
pub struct CalendarPanelFilter {
    pub country: Option<String>,
    pub impact: Option<CalendarImpact>,
}

pub fn filtered_news_for_panel<'a>(
    items: &'a [NewsWireItem],
    active_symbol: &str,
    filter: &NewsPanelFilter,
) -> Vec<&'a NewsWireItem> {
    let symbol = filter
        .symbol_only
        .then_some(active_symbol)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    filter_news_items(items, symbol, &filter.query)
}

pub fn filtered_calendar_for_panel<'a>(
    items: &'a [MacroCalendarItem],
    filter: &CalendarPanelFilter,
) -> Vec<&'a MacroCalendarItem> {
    filter_calendar_items(items, filter.country.as_deref(), filter.impact)
}

pub fn available_calendar_countries(items: &[MacroCalendarItem]) -> Vec<String> {
    items
        .iter()
        .filter_map(|item| item.country.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_uppercase)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

fn format_news_ts(ts_secs: Option<i64>) -> String {
    let Some(secs) = ts_secs.filter(|&s| s > 0) else {
        return "—".to_string();
    };
    DateTime::<Utc>::from_timestamp(secs, 0)
        .map(|dt| dt.format("%H:%M UTC").to_string())
        .unwrap_or_else(|| "—".to_string())
}

pub fn render_news_wire_panel(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    items: &[NewsWireItem],
    active_symbol: &str,
    filter: &mut NewsPanelFilter,
    syncing: bool,
) -> Option<NewsPanelAction> {
    let mut action = None;
    let filtered = filtered_news_for_panel(items, active_symbol, filter);
    let (sym_base, _) = split_symbol_label(active_symbol);

    Frame::NONE
        .fill(theme.panel())
        .stroke(Stroke::new(1.0, theme.line()))
        .corner_radius(CornerRadius::same(3))
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            let right_badge = if syncing {
                "SYNCING…".to_string()
            } else {
                format!("{}/{}", filtered.len(), items.len())
            };
            render_section_header(ui, theme, "NEWS", "NEWS WIRE", Some(&right_badge));
            ui.add_space(5.0);

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if render_filter_chip(ui, theme, &format!("CTX {sym_base}"), filter.symbol_only)
                    .clicked()
                {
                    filter.symbol_only = !filter.symbol_only;
                }
                let search_w = (ui.available_width() - 56.0).max(70.0);
                ui.add_sized(
                    [search_w, 20.0],
                    TextEdit::singleline(&mut filter.query)
                        .hint_text("Search news…")
                        .font(egui::TextStyle::Monospace),
                );
                let sync_btn = egui::Button::new(
                    RichText::new(if syncing { "…" } else { "SYNC" })
                        .size(10.0)
                        .strong()
                        .monospace()
                        .color(theme.on_amber()),
                )
                .fill(theme.amber())
                .corner_radius(CornerRadius::same(2));
                if ui.add_enabled(!syncing, sync_btn).clicked() {
                    action = Some(NewsPanelAction::Sync);
                }
            });
            ui.add_space(5.0);

            egui::ScrollArea::vertical()
                .id_salt("monitor_news_wire_scroll")
                .max_height(190.0)
                .show(ui, |ui| {
                    if filtered.is_empty() {
                        ui.label(
                            RichText::new(if items.is_empty() {
                                "Waiting for news wire… Click SYNC to fetch headlines."
                            } else {
                                "No news headlines match current filter."
                            })
                            .size(10.5)
                            .monospace()
                            .color(theme.muted()),
                        );
                        return;
                    }
                    for item in filtered.into_iter().take(40) {
                        let resp = Frame::NONE
                            .fill(theme.bar_2())
                            .stroke(Stroke::new(1.0, theme.line_2()))
                            .corner_radius(CornerRadius::same(2))
                            .inner_margin(Margin::symmetric(6, 4))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(&item.source)
                                            .size(9.5)
                                            .strong()
                                            .monospace()
                                            .color(theme.amber()),
                                    );
                                    if let Some(imp) = &item.impact {
                                        let imp_color = if imp.contains("HIGH") {
                                            theme.down()
                                        } else {
                                            theme.warn()
                                        };
                                        ui.label(
                                            RichText::new(imp)
                                                .size(9.0)
                                                .monospace()
                                                .color(imp_color),
                                        );
                                    }
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.label(
                                            RichText::new(format_news_ts(item.published_at))
                                                .size(9.5)
                                                .monospace()
                                                .color(theme.muted()),
                                        );
                                    });
                                });
                                ui.label(
                                    RichText::new(&item.title)
                                        .size(11.0)
                                        .strong()
                                        .color(theme.text()),
                                );
                                if !item.summary.is_empty() {
                                    let preview: String = item.summary.chars().take(120).collect();
                                    ui.label(
                                        RichText::new(preview)
                                            .size(10.0)
                                            .color(theme.text_2()),
                                    );
                                }
                            });
                        if resp.response.interact(Sense::click()).clicked() {
                            action = Some(NewsPanelAction::OpenArticle(item.clone()));
                        }
                        ui.add_space(3.0);
                    }
                });
        });

    action
}

pub fn render_macro_calendar_panel(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    items: &[MacroCalendarItem],
    filter: &mut CalendarPanelFilter,
    now_ms: i64,
) -> bool {
    let mut refresh_clicked = false;
    let countries = available_calendar_countries(items);
    if let Some(selected) = &filter.country {
        if !countries.iter().any(|c| c.eq_ignore_ascii_case(selected)) {
            filter.country = None;
        }
    }
    let filtered = filtered_calendar_for_panel(items, filter);

    Frame::NONE
        .fill(theme.panel())
        .stroke(Stroke::new(1.0, theme.line()))
        .corner_radius(CornerRadius::same(3))
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            let right_badge = format!("{}/{} EVT", filtered.len(), items.len());
            render_section_header(ui, theme, "CAL", "MACRO CALENDAR", Some(&right_badge));
            ui.add_space(5.0);

            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                if render_filter_chip(ui, theme, "ALL", filter.country.is_none()).clicked() {
                    filter.country = None;
                }
                for country in countries.iter().take(5) {
                    let active = filter
                        .country
                        .as_deref()
                        .is_some_and(|c| c.eq_ignore_ascii_case(country));
                    if render_filter_chip(ui, theme, country, active).clicked() {
                        filter.country = Some(country.clone());
                    }
                }
                ui.separator();
                for (label, impact_opt) in [
                    ("ALL", None),
                    ("HIGH", Some(CalendarImpact::High)),
                    ("MED", Some(CalendarImpact::Medium)),
                    ("LOW", Some(CalendarImpact::Low)),
                ] {
                    if render_filter_chip(ui, theme, label, filter.impact == impact_opt).clicked() {
                        filter.impact = impact_opt;
                    }
                }
                let refresh_btn = egui::Button::new(
                    RichText::new("REFRESH")
                        .size(9.5)
                        .strong()
                        .monospace()
                        .color(theme.text()),
                )
                .fill(theme.bar())
                .stroke(Stroke::new(1.0, theme.line()))
                .corner_radius(CornerRadius::same(2));
                if ui.add(refresh_btn).clicked() {
                    refresh_clicked = true;
                }
            });
            ui.add_space(5.0);

            egui::ScrollArea::vertical()
                .id_salt("monitor_macro_calendar_scroll")
                .max_height(185.0)
                .show(ui, |ui| {
                    if filtered.is_empty() {
                        ui.label(
                            RichText::new(if items.is_empty() {
                                "Waiting for economic calendar…"
                            } else {
                                "No calendar events match active filters."
                            })
                            .size(10.5)
                            .monospace()
                            .color(theme.muted()),
                        );
                        return;
                    }
                    for item in filtered.into_iter().take(40) {
                        let impact_color = match item.impact {
                            CalendarImpact::High => theme.down(),
                            CalendarImpact::Medium => theme.amber(),
                            CalendarImpact::Low | CalendarImpact::Unknown => theme.muted(),
                        };
                        let phase = calendar_item_phase(item, now_ms);
                        let phase_color = match phase {
                            CalendarPhase::ActualReported => theme.up(),
                            CalendarPhase::AwaitingActual => theme.warn(),
                            CalendarPhase::Upcoming | CalendarPhase::TimeUnverified => {
                                theme.muted()
                            }
                        };

                        Frame::NONE
                            .fill(theme.bar_2())
                            .stroke(Stroke::new(1.0, theme.line_2()))
                            .corner_radius(CornerRadius::same(2))
                            .inner_margin(Margin::symmetric(6, 4))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(&item.time_label)
                                            .size(9.5)
                                            .monospace()
                                            .color(theme.muted()),
                                    );
                                    if let Some(country) = &item.country {
                                        ui.label(
                                            RichText::new(country)
                                                .size(9.5)
                                                .strong()
                                                .monospace()
                                                .color(theme.amber()),
                                        );
                                    }
                                    ui.label(
                                        RichText::new(item.impact.as_str())
                                            .size(9.0)
                                            .strong()
                                            .monospace()
                                            .color(impact_color),
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.label(
                                            RichText::new(phase.label())
                                                .size(9.0)
                                                .monospace()
                                                .color(phase_color),
                                        );
                                    });
                                });
                                ui.label(
                                    RichText::new(&item.title)
                                        .size(10.5)
                                        .strong()
                                        .color(theme.text()),
                                );
                                ui.label(
                                    RichText::new(format!(
                                        "ACT {}   FCST {}   PREV {}",
                                        item.actual, item.forecast, item.previous
                                    ))
                                    .size(9.5)
                                    .monospace()
                                    .color(theme.text_2()),
                                );
                            });
                        ui.add_space(3.0);
                    }
                });
        });

    refresh_clicked
}

pub fn render_us_liquidity_panel(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    view: Option<&UsLiquidityView>,
    error: Option<&str>,
) {
    Frame::NONE
        .fill(theme.panel())
        .stroke(Stroke::new(1.0, theme.line()))
        .corner_radius(CornerRadius::same(3))
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            let badge = view
                .map(|v| format!("{} · {}", v.source.to_ascii_uppercase(), v.as_of))
                .unwrap_or_else(|| "FRED/PIA".to_string());
            render_section_header(ui, theme, "LIQ", "US NET LIQUIDITY", Some(&badge));
            ui.add_space(6.0);

            let Some(liq) = view else {
                ui.label(
                    RichText::new(error.unwrap_or("Loading US liquidity (Fed B/S − TGA − RRP)…"))
                        .size(10.5)
                        .monospace()
                        .color(if error.is_some() {
                            theme.warn()
                        } else {
                            theme.muted()
                        }),
                );
                return;
            };

            ui.horizontal(|ui| {
                let score_text = liq
                    .score
                    .map(|s| format!("{s}/100"))
                    .unwrap_or_else(|| "—".to_string());
                let score_color = match liq.score {
                    Some(s) if s >= 60 => theme.up(),
                    Some(s) if s <= 40 => theme.down(),
                    _ => theme.amber(),
                };
                ui.label(
                    RichText::new(score_text)
                        .size(16.0)
                        .strong()
                        .monospace()
                        .color(score_color),
                );
                if let Some(label) = &liq.label {
                    ui.label(
                        RichText::new(label.to_ascii_uppercase())
                            .size(11.0)
                            .strong()
                            .monospace()
                            .color(theme.text()),
                    );
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let trend_str = liq
                        .trend
                        .filter(|v| v.is_finite())
                        .map(|t| format!("4W TREND {t:+.2}%"))
                        .unwrap_or_else(|| "4W TREND N/A".to_string());
                    let trend_color = match liq.trend.filter(|v| v.is_finite()) {
                        Some(t) if t > 0.0 => theme.up(),
                        Some(t) if t < 0.0 => theme.down(),
                        _ => theme.muted(),
                    };
                    ui.label(
                        RichText::new(trend_str)
                            .size(10.0)
                            .monospace()
                            .color(trend_color),
                    );
                });
            });
            ui.add_space(6.0);

            ui.columns(2, |cols| {
                for (col_idx, (label, val, highlight)) in [
                    (0usize, ("NET LIQ", format_liquidity_usd(liq.net), true)),
                    (1usize, ("FED B/S", format_liquidity_usd(liq.fed), false)),
                    (0usize, ("TGA", format_liquidity_usd(liq.tga), false)),
                    (1usize, ("RRP", format_liquidity_usd(liq.rrp), false)),
                ] {
                    Frame::NONE
                        .fill(theme.bar_2())
                        .inner_margin(Margin::symmetric(6, 4))
                        .show(&mut cols[col_idx], |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(label)
                                        .size(10.0)
                                        .monospace()
                                        .color(theme.muted()),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(
                                        RichText::new(val)
                                            .size(10.5)
                                            .strong()
                                            .monospace()
                                            .color(if highlight {
                                                theme.amber()
                                            } else {
                                                theme.text()
                                            }),
                                    );
                                });
                            });
                        });
                    cols[col_idx].add_space(3.0);
                }
            });
        });
}

fn draw_fear_greed_gauge(ui: &mut egui::Ui, theme: &OrcaTheme, score: f64) {
    let width = ui.available_width().max(120.0);
    let height = 16.0;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), Sense::hover());

    let bar_rect = Rect::from_min_max(
        Pos2::new(rect.left(), rect.top() + 3.0),
        Pos2::new(rect.right(), rect.bottom() - 3.0),
    );
    let segments = [
        (0.0_f32, 0.2_f32, theme.down()),
        (0.2, 0.4, Color32::from_rgb(0xd9, 0x77, 0x45)),
        (0.4, 0.6, theme.warn()),
        (0.6, 0.8, Color32::from_rgb(0x88, 0xc9, 0x7e)),
        (0.8, 1.0, theme.up()),
    ];
    let painter = ui.painter();
    for (start, end, color) in segments {
        let seg_rect = Rect::from_min_max(
            Pos2::new(bar_rect.left() + bar_rect.width() * start, bar_rect.top()),
            Pos2::new(bar_rect.left() + bar_rect.width() * end, bar_rect.bottom()),
        );
        painter.rect_filled(seg_rect, CornerRadius::ZERO, color);
    }
    painter.rect_stroke(
        bar_rect,
        CornerRadius::same(2),
        Stroke::new(1.0, theme.line()),
        egui::StrokeKind::Outside,
    );

    let norm = if score.is_finite() {
        (score / 100.0).clamp(0.0, 1.0) as f32
    } else {
        0.5
    };
    let needle_x = bar_rect.left() + bar_rect.width() * norm;
    painter.line_segment(
        [
            Pos2::new(needle_x, rect.top()),
            Pos2::new(needle_x, rect.bottom()),
        ],
        Stroke::new(2.5, theme.text()),
    );
}

pub fn render_fear_greed_panel(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    view: Option<&FearGreedView>,
    error: Option<&str>,
) {
    Frame::NONE
        .fill(theme.panel())
        .stroke(Stroke::new(1.0, theme.line()))
        .corner_radius(CornerRadius::same(3))
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            let right = view
                .map(|v| v.label.to_ascii_uppercase())
                .unwrap_or_else(|| "SENTIMENT".to_string());
            render_section_header(ui, theme, "F&G", "FEAR & GREED INDEX", Some(&right));
            ui.add_space(6.0);

            let Some(fg) = view else {
                ui.label(
                    RichText::new(error.unwrap_or("Loading Fear & Greed index…"))
                        .size(10.5)
                        .monospace()
                        .color(if error.is_some() {
                            theme.warn()
                        } else {
                            theme.muted()
                        }),
                );
                return;
            };

            let score_color = if fg.score <= 40.0 {
                theme.down()
            } else if fg.score >= 60.0 {
                theme.up()
            } else {
                theme.warn()
            };
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("{:.0}", fg.score))
                        .size(18.0)
                        .strong()
                        .monospace()
                        .color(score_color),
                );
                ui.label(
                    RichText::new(&fg.label)
                        .size(11.5)
                        .strong()
                        .color(theme.text()),
                );
            });
            ui.add_space(4.0);
            draw_fear_greed_gauge(ui, theme, fg.score);
            ui.add_space(6.0);

            for comp in fg.components.iter().take(5) {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(&comp.name)
                            .size(10.0)
                            .monospace()
                            .color(theme.text_2()),
                    );
                    if let Some(desc) = &comp.desc {
                        ui.label(
                            RichText::new(desc)
                                .size(9.5)
                                .color(theme.muted()),
                        );
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!("{:.0}", comp.val))
                                .size(10.0)
                                .strong()
                                .monospace()
                                .color(theme.amber()),
                        );
                    });
                });
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_news() -> Vec<NewsWireItem> {
        vec![
            NewsWireItem {
                id: "n1".to_string(),
                title: "Bitcoin ETF Inflows Accelerate".to_string(),
                source: "Reuters".to_string(),
                url: "https://example.com/1".to_string(),
                media_url: None,
                published_at: Some(1_700_000_200),
                impact: Some("HIGH".to_string()),
                sentiment: Some("POSITIVE".to_string()),
                summary: "Spot inflows surge across major venues.".to_string(),
                content: String::new(),
                symbols: vec!["BTCUSDT".to_string()],
                category: Some("Crypto".to_string()),
            },
            NewsWireItem {
                id: "n2".to_string(),
                title: "Gold Holds Steady Before US CPI".to_string(),
                source: "Bloomberg".to_string(),
                url: "https://example.com/2".to_string(),
                media_url: None,
                published_at: Some(1_700_000_100),
                impact: Some("MEDIUM".to_string()),
                sentiment: None,
                summary: "Bullion traders await inflation print.".to_string(),
                content: String::new(),
                symbols: vec!["XAUUSD".to_string()],
                category: Some("Commodities".to_string()),
            },
        ]
    }

    fn sample_calendar() -> Vec<MacroCalendarItem> {
        vec![
            MacroCalendarItem {
                id: Some("c1".to_string()),
                title: "US CPI YoY".to_string(),
                country: Some("US".to_string()),
                currency: Some("USD".to_string()),
                timestamp_ms: Some(1_700_000_000_000),
                time_label: "13:30".to_string(),
                actual: "2.7%".to_string(),
                forecast: "2.6%".to_string(),
                previous: "2.5%".to_string(),
                impact: CalendarImpact::High,
                source: Some("Calendar".to_string()),
            },
            MacroCalendarItem {
                id: Some("c2".to_string()),
                title: "ECB Bulletin".to_string(),
                country: Some("EU".to_string()),
                currency: Some("EUR".to_string()),
                timestamp_ms: Some(1_700_003_600_000),
                time_label: "14:30".to_string(),
                actual: "—".to_string(),
                forecast: "—".to_string(),
                previous: "—".to_string(),
                impact: CalendarImpact::Medium,
                source: Some("Calendar".to_string()),
            },
        ]
    }

    #[test]
    fn news_panel_filter_respects_symbol_context_and_search_query() {
        let items = sample_news();
        let all = filtered_news_for_panel(&items, "BTCUSDT_PERP", &NewsPanelFilter::default());
        assert_eq!(all.len(), 2);

        let ctx_only = filtered_news_for_panel(
            &items,
            "BTCUSDT_PERP",
            &NewsPanelFilter {
                symbol_only: true,
                query: String::new(),
            },
        );
        assert_eq!(ctx_only.len(), 1);
        assert_eq!(ctx_only[0].id, "n1");

        let query_match = filtered_news_for_panel(
            &items,
            "BTCUSDT_PERP",
            &NewsPanelFilter {
                symbol_only: false,
                query: "inflation".to_string(),
            },
        );
        assert_eq!(query_match.len(), 1);
        assert_eq!(query_match[0].id, "n2");
    }

    #[test]
    fn calendar_panel_filter_applies_country_and_impact_filters() {
        let items = sample_calendar();
        assert_eq!(
            available_calendar_countries(&items),
            vec!["EU".to_string(), "US".to_string()]
        );

        let us_high = filtered_calendar_for_panel(
            &items,
            &CalendarPanelFilter {
                country: Some("US".to_string()),
                impact: Some(CalendarImpact::High),
            },
        );
        assert_eq!(us_high.len(), 1);
        assert_eq!(us_high[0].title, "US CPI YoY");

        let all_med = filtered_calendar_for_panel(
            &items,
            &CalendarPanelFilter {
                country: None,
                impact: Some(CalendarImpact::Medium),
            },
        );
        assert_eq!(all_med.len(), 1);
        assert_eq!(all_med[0].title, "ECB Bulletin");
    }
}
