use std::collections::BTreeSet;

use chrono::{DateTime, Utc};
use egui::{Align, Color32, CornerRadius, Frame, Layout, Margin, Pos2, Rect, RichText, Sense, Stroke, TextEdit};

use super::models::{
    calendar_item_phase, filter_calendar_items, filter_news_items, format_liquidity_usd,
    split_symbol_label, CalendarImpact, CalendarPhase, FearGreedView, MacroCalendarItem,
    NewsWireItem, UsLiquidityView,
};
use super::render_monitor_panel;
use super::thumbs::NewsThumbCache;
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
        return "Time unavailable".to_string();
    };
    DateTime::<Utc>::from_timestamp(secs, 0)
        .map(|dt| dt.format("%H:%M UTC").to_string())
        .unwrap_or_else(|| "Time unavailable".to_string())
}

fn draw_news_fallback_thumb(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    source: &str,
    thumb_size: egui::Vec2,
) {
    let (rect, _) = ui.allocate_exact_size(thumb_size, Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(2), theme.bar_2());
    p.rect_stroke(
        rect,
        CornerRadius::same(2),
        Stroke::new(1.0, theme.line()),
        egui::StrokeKind::Inside,
    );
    let chart_h = (rect.height() - 20.0).max(12.0);
    let to_pt = |x: f32, y: f32| {
        Pos2::new(
            rect.left() + 8.0 + (x / 26.0) * (rect.width() - 16.0).max(8.0),
            rect.top() + 6.0 + (y / 18.0) * chart_h,
        )
    };
    p.add(egui::Shape::line(
        vec![
            to_pt(2.0, 13.0),
            to_pt(7.0, 7.0),
            to_pt(13.0, 11.0),
            to_pt(20.0, 3.0),
            to_pt(24.0, 6.0),
        ],
        Stroke::new(1.4, theme.accent()),
    ));
    let tag = source.split_whitespace().next().unwrap_or("WIRE");
    p.text(
        Pos2::new(rect.center().x, rect.bottom() - 4.0),
        egui::Align2::CENTER_BOTTOM,
        tag,
        egui::FontId::monospace(8.5),
        theme.accent_dim(),
    );
}

fn draw_news_thumb(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    tex: Option<&egui::TextureHandle>,
    source: &str,
    thumb_size: egui::Vec2,
) {
    if let Some(tex) = tex {
        let (rect, _) = ui.allocate_exact_size(thumb_size, Sense::hover());
        let p = ui.painter();
        p.rect_filled(rect, CornerRadius::same(2), theme.bar_2());
        egui::Image::from_texture(egui::load::SizedTexture::new(tex.id(), thumb_size))
            .fit_to_exact_size(thumb_size)
            .corner_radius(CornerRadius::same(2))
            .paint_at(ui, rect);
        p.rect_stroke(
            rect,
            CornerRadius::same(2),
            Stroke::new(1.0, theme.line()),
            egui::StrokeKind::Inside,
        );
    } else {
        draw_news_fallback_thumb(ui, theme, source, thumb_size);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn render_news_wire_panel(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    items: &[NewsWireItem],
    active_symbol: &str,
    filter: &mut NewsPanelFilter,
    syncing: bool,
    news_error: Option<&str>,
    signed_in: bool,
    thumbs: &mut NewsThumbCache,
    width: f32,
    height: f32,
) -> (Option<NewsPanelAction>, Vec<String>) {
    let filtered = filtered_news_for_panel(items, active_symbol, filter);
    let (sym_base, _) = split_symbol_label(active_symbol);
    let thumb_size = if width >= 260.0 {
        egui::vec2(84.0, 58.0)
    } else {
        egui::vec2(64.0, 44.0)
    };
    let mut panel_ctx = (filter, thumbs);

    let (hdr_act, (body_act, to_fetch)) = render_monitor_panel(
        ui,
        theme,
        width,
        height,
        "NEWS",
        false,
        false,
        24.0,
        &mut panel_ctx,
        |ui, _| {
            let mut act = None;
            ui.label(
                RichText::new("NEWS WIRE")
                    .size(11.0)
                    .strong()
                    .color(theme.text_2()),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                let sync_btn = egui::Button::new(
                    RichText::new(if syncing { "…" } else { "SYNC" })
                        .size(9.5)
                        .strong()
                        .monospace()
                        .color(theme.accent()),
                )
                .fill(theme.panel())
                .stroke(Stroke::new(1.0, theme.line()))
                .corner_radius(CornerRadius::ZERO);
                if ui.add_enabled(!syncing, sync_btn).clicked() {
                    act = Some(NewsPanelAction::Sync);
                }
                ui.label(
                    RichText::new("WIRE")
                        .size(9.5)
                        .monospace()
                        .color(theme.muted()),
                );
            });
            act
        },
        |ui, (filter, thumbs), body_h| {
            let mut pick = None;
            let mut missing_urls: Vec<&str> = Vec::new();
            let body_w = ui.available_width().max(60.0);

            // Context toggle strip (ALL NEWS | SYMBOL) matching .news-context-filter
            let ctx_h = 26.0;
            Frame::NONE
                .inner_margin(Margin::symmetric(8, 3))
                .show(ui, |ui| {
                    ui.set_min_height(ctx_h - 6.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        for (sym_only, label) in [
                            (false, "ALL NEWS".to_string()),
                            (true, sym_base.to_string()),
                        ] {
                            let active = filter.symbol_only == sym_only;
                            let btn = egui::Button::new(
                                RichText::new(label)
                                    .size(9.5)
                                    .strong()
                                    .monospace()
                                    .color(if active { theme.accent() } else { theme.muted() }),
                            )
                            .fill(if active { theme.sel() } else { Color32::TRANSPARENT })
                            .stroke(Stroke::new(1.0, theme.line()))
                            .corner_radius(CornerRadius::ZERO);
                            if ui.add(btn).clicked() {
                                filter.symbol_only = sym_only;
                            }
                        }
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(format!("{}/{}", filtered.len(), items.len()))
                                .size(9.5)
                                .monospace()
                                .color(theme.muted()),
                        );
                    });
                });

            // Search bar
            let search_h = 24.0;
            Frame::NONE
                .inner_margin(Margin::symmetric(8, 2))
                .show(ui, |ui| {
                    ui.set_min_height(search_h - 4.0);
                    ui.horizontal(|ui| {
                        let w = (body_w - if filter.query.is_empty() { 18.0 } else { 40.0 }).max(80.0);
                        ui.add_sized(
                            [w, 19.0],
                            TextEdit::singleline(&mut filter.query)
                                .hint_text("Search wire…")
                                .font(egui::FontId::monospace(10.0)),
                        );
                        if !filter.query.is_empty() && ui.small_button("×").clicked() {
                            filter.query.clear();
                        }
                    });
                });

            let scroll_h = (body_h - ctx_h - search_h - 4.0).max(60.0);
            let scroll_out = egui::ScrollArea::vertical()
                .id_salt("monitor_news_wire_scroll")
                .max_height(scroll_h)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    if filtered.is_empty() {
                        Frame::NONE.inner_margin(Margin::same(14)).show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 6.0;
                            if !signed_in {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new("Sign in to load live institutional news wire.")
                                            .size(10.0)
                                            .monospace()
                                            .color(theme.muted()),
                                    )
                                    .wrap(),
                                );
                            } else if syncing {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new("Fetching live institutional wire…")
                                            .size(10.0)
                                            .monospace()
                                            .color(theme.accent()),
                                    )
                                    .wrap(),
                                );
                            } else if let Some(err) = news_error {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(err)
                                            .size(10.0)
                                            .monospace()
                                            .color(theme.warn()),
                                    )
                                    .wrap(),
                                );
                                let retry_btn = egui::Button::new(
                                    RichText::new("RETRY")
                                        .size(9.5)
                                        .strong()
                                        .monospace()
                                        .color(theme.on_accent()),
                                )
                                .fill(theme.accent())
                                .corner_radius(CornerRadius::same(2));
                                if ui.add(retry_btn).clicked() {
                                    pick = Some(NewsPanelAction::Sync);
                                }
                            } else {
                                let msg = if items.is_empty() {
                                    "No headlines available yet. Click SYNC to refresh.".to_string()
                                } else if filter.symbol_only && filter.query.is_empty() {
                                    format!("No headlines matching {sym_base}. Switch to ALL NEWS.")
                                } else {
                                    "No headlines match active filter.".to_string()
                                };
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(msg)
                                            .size(10.0)
                                            .monospace()
                                            .color(theme.muted()),
                                    )
                                    .wrap(),
                                );
                            }
                        });
                        return;
                    }
                    for item in filtered.into_iter().take(40) {
                        let resp = Frame::NONE
                            .inner_margin(Margin::symmetric(8, 6))
                            .show(ui, |ui| {
                                ui.horizontal_top(|ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    let tex = item
                                        .media_url
                                        .as_deref()
                                        .and_then(|url| thumbs.texture_for(url));
                                    if tex.is_none() {
                                        if let Some(url) = item.media_url.as_deref() {
                                            missing_urls.push(url);
                                        }
                                    }
                                    draw_news_thumb(ui, theme, tex, &item.source, thumb_size);
                                    ui.vertical(|ui| {
                                        ui.spacing_mut().item_spacing.y = 2.0;
                                        ui.horizontal_wrapped(|ui| {
                                            ui.spacing_mut().item_spacing.x = 5.0;
                                            ui.label(
                                                RichText::new(item.source.to_ascii_uppercase())
                                                    .size(9.5)
                                                    .strong()
                                                    .color(theme.accent()),
                                            );
                                            ui.label(
                                                RichText::new(format!("· {}", format_news_ts(item.published_at)))
                                                    .size(9.0)
                                                    .monospace()
                                                    .color(theme.muted()),
                                            );
                                            if let Some(imp) = &item.impact {
                                                if !imp.eq_ignore_ascii_case("MEDIUM") {
                                                    let is_hi = imp.eq_ignore_ascii_case("HIGH");
                                                    Frame::NONE
                                                        .fill(if is_hi { theme.down_bg() } else { theme.bar() })
                                                        .stroke(Stroke::new(
                                                            1.0,
                                                            if is_hi { theme.down() } else { theme.line() },
                                                        ))
                                                        .corner_radius(CornerRadius::same(2))
                                                        .inner_margin(Margin::symmetric(3, 0))
                                                        .show(ui, |ui| {
                                                            ui.label(
                                                                RichText::new(imp.to_ascii_uppercase())
                                                                    .size(8.5)
                                                                    .strong()
                                                                    .monospace()
                                                                    .color(if is_hi {
                                                                        theme.down()
                                                                    } else {
                                                                        theme.warn()
                                                                    }),
                                                            );
                                                        });
                                                }
                                            }
                                        });
                                        ui.label(
                                            RichText::new(&item.title)
                                                .size(10.5)
                                                .strong()
                                                .color(theme.text()),
                                        );
                                        if !item.summary.is_empty() {
                                            let preview: String = item.summary.chars().take(105).collect();
                                            ui.label(
                                                RichText::new(preview)
                                                    .size(9.5)
                                                    .color(theme.text_2()),
                                            );
                                        }
                                    });
                                });
                            })
                            .response;
                        ui.painter().line_segment(
                            [
                                Pos2::new(resp.rect.left(), resp.rect.bottom()),
                                Pos2::new(resp.rect.right(), resp.rect.bottom()),
                            ],
                            Stroke::new(0.8, theme.line_2()),
                        );
                        if resp.interact(Sense::click()).clicked() {
                            pick = Some(NewsPanelAction::OpenArticle(item.clone()));
                        }
                    }
                });
            crate::shell::consume_scroll_if_hovered(ui, scroll_out.inner_rect);
            let to_fetch = thumbs.request_missing(missing_urls);
            (pick, to_fetch)
        },
    );

    (body_act.or(hdr_act), to_fetch)
}

pub fn render_macro_calendar_panel(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    items: &[MacroCalendarItem],
    filter: &mut CalendarPanelFilter,
    now_ms: i64,
    width: f32,
    height: f32,
) -> bool {
    let countries = available_calendar_countries(items);
    if let Some(selected) = &filter.country {
        if !countries.iter().any(|c| c.eq_ignore_ascii_case(selected)) {
            filter.country = None;
        }
    }
    let filtered = filtered_calendar_for_panel(items, filter);

    let (hdr_refresh, _) = render_monitor_panel(
        ui,
        theme,
        width,
        height,
        "ECON",
        false,
        false,
        28.0,
        filter,
        |ui, _| {
            ui.label(
                RichText::new("ECONOMIC EVENTS")
                    .size(11.5)
                    .strong()
                    .color(theme.text_2()),
            );
            let mut clicked = false;
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let btn = egui::Button::new(
                    RichText::new("Refresh")
                        .size(10.0)
                        .monospace()
                        .color(theme.accent()),
                )
                .fill(theme.panel())
                .stroke(Stroke::new(1.0, theme.line()))
                .corner_radius(CornerRadius::ZERO);
                if ui.add(btn).clicked() {
                    clicked = true;
                }
            });
            clicked
        },
        |ui, filter, body_h| {
            let body_w = ui.available_width().max(60.0);

            // Filter bar
            let filter_h = 28.0;
            Frame::NONE
                .inner_margin(Margin::symmetric(8, 3))
                .show(ui, |ui| {
                    ui.set_min_height(filter_h - 6.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let country_lbl = filter
                            .country
                            .clone()
                            .unwrap_or_else(|| "All countries".to_string());
                        egui::ComboBox::from_id_salt("f1_econ_country_combo")
                            .selected_text(RichText::new(country_lbl).size(10.0).monospace())
                            .width(96.0)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut filter.country, None, "All countries");
                                for c in &countries {
                                    ui.selectable_value(&mut filter.country, Some(c.clone()), c);
                                }
                            });

                        let impact_lbl = match filter.impact {
                            None => "All impact",
                            Some(CalendarImpact::High) => "High",
                            Some(CalendarImpact::Medium) => "Medium",
                            Some(CalendarImpact::Low) => "Low",
                            Some(CalendarImpact::Unknown) => "Unknown",
                        };
                        egui::ComboBox::from_id_salt("f1_econ_impact_combo")
                            .selected_text(RichText::new(impact_lbl).size(10.0).monospace())
                            .width(86.0)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut filter.impact, None, "All impact");
                                ui.selectable_value(&mut filter.impact, Some(CalendarImpact::High), "High");
                                ui.selectable_value(&mut filter.impact, Some(CalendarImpact::Medium), "Medium");
                                ui.selectable_value(&mut filter.impact, Some(CalendarImpact::Low), "Low");
                            });

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!("{}/{}", filtered.len(), items.len()))
                                    .size(9.5)
                                    .monospace()
                                    .color(theme.muted()),
                            );
                        });
                    });
                });

            // 6-column table header: UTC | CTRY | EVENT / IMPACT | ACT | FCST | PREV
            let hdr_h = 20.0;
            let (hdr_rect, _) = ui.allocate_exact_size(egui::vec2(body_w, hdr_h), Sense::hover());
            ui.painter().rect_filled(hdr_rect, CornerRadius::ZERO, theme.bar_2());
            ui.painter().line_segment(
                [Pos2::new(hdr_rect.left(), hdr_rect.bottom()), Pos2::new(hdr_rect.right(), hdr_rect.bottom())],
                Stroke::new(1.0, theme.line()),
            );

            let x0 = hdr_rect.left() + 8.0;
            let x1 = hdr_rect.left() + body_w * 0.14;
            let x2 = hdr_rect.left() + body_w * 0.24;
            let x3 = hdr_rect.left() + body_w * 0.67;
            let x4 = hdr_rect.left() + body_w * 0.80;
            let x5 = hdr_rect.right() - 8.0;
            let cy = hdr_rect.center().y;
            let p = ui.painter();
            p.text(Pos2::new(x0, cy), egui::Align2::LEFT_CENTER, "UTC", egui::FontId::monospace(9.5), theme.accent_dim());
            p.text(Pos2::new(x1, cy), egui::Align2::LEFT_CENTER, "CTRY", egui::FontId::monospace(9.5), theme.accent_dim());
            p.text(Pos2::new(x2, cy), egui::Align2::LEFT_CENTER, "EVENT / IMPACT", egui::FontId::monospace(9.5), theme.accent_dim());
            p.text(Pos2::new(x3, cy), egui::Align2::RIGHT_CENTER, "ACTUAL", egui::FontId::monospace(9.5), theme.accent_dim());
            p.text(Pos2::new(x4, cy), egui::Align2::RIGHT_CENTER, "FCST", egui::FontId::monospace(9.5), theme.accent_dim());
            p.text(Pos2::new(x5, cy), egui::Align2::RIGHT_CENTER, "PREV", egui::FontId::monospace(9.5), theme.accent_dim());

            let scroll_h = (body_h - filter_h - hdr_h - 2.0).max(40.0);
            let scroll_out = egui::ScrollArea::vertical()
                .id_salt("monitor_macro_calendar_scroll")
                .max_height(scroll_h)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    if filtered.is_empty() {
                        Frame::NONE.inner_margin(Margin::same(12)).show(ui, |ui| {
                            ui.label(
                                RichText::new(if items.is_empty() {
                                    "Waiting for economic calendar…"
                                } else {
                                    "No loaded events match active filters."
                                })
                                .size(10.0)
                                .monospace()
                                .color(theme.muted()),
                            );
                        });
                        return;
                    }

                    let mut current_phase: Option<CalendarPhase> = None;
                    for item in filtered.into_iter().take(48) {
                        let phase = calendar_item_phase(item, now_ms);
                        if current_phase != Some(phase) {
                            current_phase = Some(phase);
                            let (pr, _) = ui.allocate_exact_size(egui::vec2(body_w, 18.0), Sense::hover());
                            ui.painter().rect_filled(pr, CornerRadius::ZERO, theme.bar());
                            ui.painter().text(
                                Pos2::new(x0, pr.center().y),
                                egui::Align2::LEFT_CENTER,
                                phase.label(),
                                egui::FontId::monospace(9.5),
                                theme.accent(),
                            );
                        }

                        let (r, _) = ui.allocate_exact_size(egui::vec2(body_w, 26.0), Sense::hover());
                        ui.painter().line_segment(
                            [Pos2::new(r.left(), r.bottom()), Pos2::new(r.right(), r.bottom())],
                            Stroke::new(0.7, theme.line_2()),
                        );
                        let rp = ui.painter();
                        rp.text(Pos2::new(x0, r.top() + 9.0), egui::Align2::LEFT_CENTER, &item.time_label, egui::FontId::monospace(9.5), theme.muted());
                        rp.text(
                            Pos2::new(x1, r.top() + 9.0),
                            egui::Align2::LEFT_CENTER,
                            item.country.as_deref().unwrap_or("—"),
                            egui::FontId::monospace(9.5),
                            theme.text_2(),
                        );

                        let title_char_cap = ((x3 - x2 - 48.0).max(80.0) / 5.8) as usize;
                        let title_short: String = item.title.chars().take(title_char_cap).collect();
                        rp.text(Pos2::new(x2, r.top() + 8.0), egui::Align2::LEFT_CENTER, title_short, egui::FontId::monospace(9.5), theme.text());
                        let imp_color = match item.impact {
                            CalendarImpact::High => theme.down(),
                            CalendarImpact::Medium => theme.warn(),
                            CalendarImpact::Low | CalendarImpact::Unknown => theme.muted(),
                        };
                        rp.text(Pos2::new(x2, r.top() + 19.0), egui::Align2::LEFT_CENTER, item.impact.as_str(), egui::FontId::monospace(8.5), imp_color);

                        rp.text(Pos2::new(x3, r.top() + 9.0), egui::Align2::RIGHT_CENTER, &item.actual, egui::FontId::monospace(9.5), theme.text());
                        rp.text(Pos2::new(x4, r.top() + 9.0), egui::Align2::RIGHT_CENTER, &item.forecast, egui::FontId::monospace(9.5), theme.text_2());
                        rp.text(Pos2::new(x5, r.top() + 9.0), egui::Align2::RIGHT_CENTER, &item.previous, egui::FontId::monospace(9.5), theme.muted());
                    }
                });
            crate::shell::consume_scroll_if_hovered(ui, scroll_out.inner_rect);
        },
    );

    hdr_refresh
}

pub fn render_us_liquidity_panel(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    view: Option<&UsLiquidityView>,
    error: Option<&str>,
    width: f32,
    height: f32,
) {
    let mut dummy = ();
    render_monitor_panel(
        ui,
        theme,
        width,
        height,
        "LIQ",
        false,
        false,
        28.0,
        &mut dummy,
        |ui, _| {
            ui.label(
                RichText::new("US LIQUIDITY")
                    .size(11.5)
                    .strong()
                    .color(theme.text_2()),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let badge = view.map(|v| v.as_of.as_str()).unwrap_or("FRED snapshot");
                ui.label(RichText::new(badge).size(10.0).monospace().color(theme.muted()));
            });
        },
        |ui, _, _body_h| {
            Frame::NONE.inner_margin(Margin::same(10)).show(ui, |ui| {
                let Some(liq) = view else {
                    ui.label(
                        RichText::new(error.unwrap_or("Loading US liquidity…"))
                            .size(10.5)
                            .monospace()
                            .color(if error.is_some() { theme.warn() } else { theme.muted() }),
                    );
                    return;
                };

                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if let Some(score) = liq.score {
                        ui.label(
                            RichText::new(format!("{score}"))
                                .size(28.0)
                                .strong()
                                .monospace()
                                .color(theme.accent()),
                        );
                        if let Some(label) = &liq.label {
                            ui.label(RichText::new(label).size(12.0).color(theme.text()));
                        }
                    } else {
                        ui.label(
                            RichText::new("FRED snapshot")
                                .size(12.0)
                                .strong()
                                .color(theme.accent()),
                        );
                    }
                });

                ui.add_space(4.0);
                let narrative = match (liq.net, liq.trend) {
                    (Some(_), Some(t)) => {
                        let dir = if t.abs() < 0.000005 {
                            "flat over 4 weeks".to_string()
                        } else if t > 0.0 {
                            format!("up {} in 4 weeks", format_liquidity_usd(Some(t)))
                        } else {
                            format!("down {} in 4 weeks", format_liquidity_usd(Some(-t)))
                        };
                        format!("Net {}, {dir}", format_liquidity_usd(liq.net))
                    }
                    (Some(_), None) => format!("Net {}", format_liquidity_usd(liq.net)),
                    (None, _) => "Net needs all three components.".to_string(),
                };
                ui.label(RichText::new(narrative).size(10.0).color(theme.text_2()));

                ui.add_space(10.0);
                // Exact 2x2 grid matching .liquidity-metrics in monitor-layout.css:99-102
                ui.columns(2, |cols| {
                    for (col_idx, label, val) in [
                        (0usize, "Net", format_liquidity_usd(liq.net)),
                        (1usize, "Fed B/S", format_liquidity_usd(liq.fed)),
                        (0usize, "TGA", format_liquidity_usd(liq.tga)),
                        (1usize, "RRP", format_liquidity_usd(liq.rrp)),
                    ] {
                        let c = &mut cols[col_idx];
                        let w = c.available_width().max(60.0);
                        let (line_rect, _) = c.allocate_exact_size(egui::vec2(w, 2.0), Sense::hover());
                        c.painter().line_segment(
                            [line_rect.left_top(), line_rect.right_top()],
                            Stroke::new(1.0, theme.line_2()),
                        );
                        c.label(RichText::new(label).size(10.0).color(theme.muted()));
                        c.label(
                            RichText::new(val)
                                .size(13.5)
                                .strong()
                                .monospace()
                                .color(theme.text()),
                        );
                        c.add_space(8.0);
                    }
                });
            });
        },
    );
}

fn draw_fear_greed_gauge(ui: &mut egui::Ui, theme: &OrcaTheme, score: f64) {
    let width = ui.available_width().max(60.0);
    let height = 14.0;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), Sense::hover());

    let bar_rect = Rect::from_min_max(
        Pos2::new(rect.left(), rect.top() + 3.0),
        Pos2::new(rect.right(), rect.bottom() - 3.0),
    );
    let segments = [
        (0.0_f32, 0.2_f32, Color32::from_rgb(0xc7, 0x4f, 0x50)),
        (0.2, 0.4, Color32::from_rgb(0xe5, 0x8d, 0x50)),
        (0.4, 0.6, Color32::from_rgb(0xa8, 0xa5, 0x9b)),
        (0.6, 0.8, Color32::from_rgb(0xa7, 0xb7, 0x6c)),
        (0.8, 1.0, Color32::from_rgb(0x53, 0xb7, 0x78)),
    ];
    let painter = ui.painter();
    for (start, end, color) in segments {
        let seg_rect = Rect::from_min_max(
            Pos2::new(bar_rect.left() + bar_rect.width() * start, bar_rect.top()),
            Pos2::new(bar_rect.left() + bar_rect.width() * end, bar_rect.bottom()),
        );
        painter.rect_filled(seg_rect, CornerRadius::ZERO, color);
    }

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
        Stroke::new(2.0, theme.text()),
    );
}

pub fn render_fear_greed_panel(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    view: Option<&FearGreedView>,
    error: Option<&str>,
    width: f32,
    height: f32,
) {
    let mut dummy = ();
    render_monitor_panel(
        ui,
        theme,
        width,
        height,
        "FGI",
        false,
        false,
        28.0,
        &mut dummy,
        |ui, _| {
            ui.label(
                RichText::new("FEAR & GREED")
                    .size(11.5)
                    .strong()
                    .color(theme.text_2()),
            );
        },
        |ui, _, _body_h| {
            Frame::NONE.inner_margin(Margin::same(10)).show(ui, |ui| {
                let Some(fg) = view else {
                    ui.label(
                        RichText::new(error.unwrap_or("Loading Fear & Greed Index…"))
                            .size(10.5)
                            .monospace()
                            .color(if error.is_some() { theme.warn() } else { theme.muted() }),
                    );
                    return;
                };

                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    ui.label(
                        RichText::new(format!("{:.0}", fg.score))
                            .size(40.0)
                            .strong()
                            .monospace()
                            .color(theme.accent()),
                    );
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.label(
                            RichText::new(&fg.label)
                                .size(15.0)
                                .strong()
                                .color(theme.text()),
                        );
                        ui.label(
                            RichText::new("Market sentiment · 0–100")
                                .size(9.5)
                                .color(theme.muted()),
                        );
                    });
                });

                let div_w = ui.available_width().max(80.0);
                let (div_rect, _) = ui.allocate_exact_size(egui::vec2(div_w, 4.0), Sense::hover());
                ui.painter().line_segment(
                    [div_rect.left_center(), div_rect.right_center()],
                    Stroke::new(1.0, theme.line_2()),
                );

                draw_fear_greed_gauge(ui, theme, fg.score);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Extreme Fear").size(9.0).color(theme.muted()));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new("Extreme Greed").size(9.0).color(theme.muted()));
                    });
                });

                if !fg.components.is_empty() {
                    ui.add_space(6.0);
                    let (d2, _) = ui.allocate_exact_size(egui::vec2(div_w, 2.0), Sense::hover());
                    ui.painter().line_segment([d2.left_top(), d2.right_top()], Stroke::new(1.0, theme.line_2()));
                    ui.add_space(4.0);
                    for comp in fg.components.iter().take(4) {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            ui.add_sized(
                                [86.0, 14.0],
                                egui::Label::new(
                                    RichText::new(&comp.name).size(9.5).color(theme.text_2()),
                                )
                                .truncate(),
                            );
                            let track_w = (ui.available_width() - 32.0).max(36.0);
                            let (track_r, _) = ui.allocate_exact_size(egui::vec2(track_w, 5.0), Sense::hover());
                            ui.painter().rect_filled(track_r, CornerRadius::ZERO, theme.bar());
                            let fill_frac = (comp.val / 100.0).clamp(0.0, 1.0) as f32;
                            ui.painter().rect_filled(
                                Rect::from_min_size(track_r.min, egui::vec2(track_r.width() * fill_frac, 5.0)),
                                CornerRadius::ZERO,
                                theme.accent_dim(),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(
                                    RichText::new(format!("{:.0}", comp.val))
                                        .size(9.5)
                                        .strong()
                                        .monospace()
                                        .color(theme.text()),
                                );
                            });
                        });
                    }
                }
            });
        },
    );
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
