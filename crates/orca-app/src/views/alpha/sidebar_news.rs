use chrono::{DateTime, Utc};
use egui::{
    vec2, Align, Color32, CornerRadius, Frame, Layout, Margin, RichText, Sense, Stroke,
};

use crate::theme::OrcaTheme;
use crate::views::monitor::models::{
    filter_news_items, split_symbol_label, NewsWireItem, SocialPostItem,
};
use crate::views::monitor::thumbs::NewsThumbCache;
use crate::views::news::{render_social_media_gallery, SocialLightboxState};

#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::large_enum_variant)]
pub enum SidebarNewsAction {
    OpenArticle(NewsWireItem),
    OpenExternalUrl(String),
    OpenLightbox(SocialLightboxState),
    RefreshNews,
    RefreshSocial,
    QueueSocialMedia(Vec<String>),
}

fn format_utc_hhmm(ts_secs: Option<i64>) -> Option<String> {
    let secs = ts_secs.filter(|&s| s > 0)?;
    DateTime::<Utc>::from_timestamp(secs, 0).map(|dt| dt.format("%H:%M UTC").to_string())
}

fn segmented_tab(ui: &mut egui::Ui, theme: &OrcaTheme, label: &str, width: f32, active: bool) -> bool {
    let btn = egui::Button::new(
        RichText::new(label)
            .size(9.5)
            .strong()
            .monospace()
            .color(if active {
                theme.accent()
            } else {
                theme.muted()
            }),
    )
    .fill(if active {
        theme.sel()
    } else {
        Color32::TRANSPARENT
    })
    .stroke(Stroke::new(
        1.0,
        if active {
            theme.accent_dim()
        } else {
            Color32::TRANSPARENT
        },
    ))
    .corner_radius(CornerRadius::same(2))
    .min_size(vec2(width, 22.0));
    ui.add(btn).clicked()
}

fn mini_action_btn(ui: &mut egui::Ui, theme: &OrcaTheme, label: &str, enabled: bool) -> bool {
    let btn = egui::Button::new(
        RichText::new(label)
            .size(9.0)
            .strong()
            .monospace()
            .color(if enabled {
                theme.text_2()
            } else {
                theme.muted()
            }),
    )
    .fill(theme.bar_2())
    .stroke(Stroke::new(1.0, theme.line_2()))
    .corner_radius(CornerRadius::same(2))
    .min_size(vec2(38.0, 18.0));
    ui.add_enabled(enabled, btn).clicked()
}

#[allow(clippy::too_many_arguments)]
pub fn render_alpha_news_sidebar(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    news: &[NewsWireItem],
    news_syncing: bool,
    social_posts: &[SocialPostItem],
    social_syncing: bool,
    social_error: Option<&str>,
    social_media: &mut NewsThumbCache,
    show_social: &mut bool,
    symbol_only: &mut bool,
    active_symbol: &str,
    signed_in: bool,
) -> Vec<SidebarNewsAction> {
    let mut actions = Vec::new();
    let total_w = ui.available_width().max(180.0);
    let (sym_base, _) = split_symbol_label(active_symbol);

    // Full-width segmented switcher: WIRE (N) | X POSTS (M)
    Frame::NONE
        .fill(theme.bar_2())
        .stroke(Stroke::new(1.0, theme.line()))
        .corner_radius(CornerRadius::same(3))
        .inner_margin(Margin::same(2))
        .show(ui, |ui| {
            let seg_w = ((total_w - 8.0) / 2.0).max(60.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                if segmented_tab(
                    ui,
                    theme,
                    &format!("WIRE ({})", news.len()),
                    seg_w,
                    !*show_social,
                ) {
                    *show_social = false;
                }
                if segmented_tab(
                    ui,
                    theme,
                    &format!("X POSTS ({})", social_posts.len()),
                    seg_w,
                    *show_social,
                ) {
                    *show_social = true;
                    if signed_in && social_posts.is_empty() && !social_syncing {
                        actions.push(SidebarNewsAction::RefreshSocial);
                    }
                }
            });
        });

    ui.add_space(4.0);

    // Secondary compact toolbar
    if !*show_social {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (is_sym, lbl) in [(false, "ALL"), (true, sym_base)] {
                let active = *symbol_only == is_sym;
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
                .fill(if active {
                    theme.sel()
                } else {
                    Color32::TRANSPARENT
                })
                .stroke(Stroke::new(1.0, theme.line_2()))
                .corner_radius(CornerRadius::same(2))
                .min_size(vec2(34.0, 18.0));
                if ui.add(btn).clicked() {
                    *symbol_only = is_sym;
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let lbl = if news_syncing { "SYNC..." } else { "SYNC" };
                if mini_action_btn(ui, theme, lbl, !news_syncing) {
                    actions.push(SidebarNewsAction::RefreshNews);
                }
            });
        });
    } else {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("{} posts", social_posts.len()))
                    .size(9.5)
                    .monospace()
                    .color(theme.muted()),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let lbl = if social_syncing { "SYNC..." } else { "SYNC" };
                if mini_action_btn(ui, theme, lbl, !social_syncing) {
                    actions.push(SidebarNewsAction::RefreshSocial);
                }
            });
        });
    }

    ui.add_space(4.0);
    let (sep, _) = ui.allocate_exact_size(vec2(ui.available_width().max(1.0), 1.0), Sense::hover());
    ui.painter().rect_filled(sep, 0.0, theme.line_2());

    if !*show_social {
        let sym_filter = symbol_only
            .then_some(active_symbol)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let filtered = filter_news_items(news, sym_filter, "");

        egui::ScrollArea::vertical()
            .id_salt("alpha_sidebar_news")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if filtered.is_empty() {
                    ui.add_space(12.0);
                    ui.label(
                        RichText::new(if news.is_empty() {
                            "No live headlines loaded yet."
                        } else {
                            "No headlines match the active symbol filter."
                        })
                        .size(10.5)
                        .color(theme.muted()),
                    );
                    return;
                }

                for item in filtered.into_iter().take(40) {
                    let row_w = ui.available_width().max(160.0);
                    let mut ext_clicked = false;
                    let resp = Frame::NONE
                        .fill(Color32::TRANSPARENT)
                        .inner_margin(Margin::symmetric(4, 7))
                        .show(ui, |ui| {
                            ui.set_min_width((row_w - 8.0).max(120.0));
                            ui.spacing_mut().item_spacing.y = 3.0;
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 5.0;
                                ui.label(
                                    RichText::new(item.source.to_ascii_uppercase())
                                        .size(9.0)
                                        .strong()
                                        .monospace()
                                        .color(theme.accent()),
                                );
                                if let Some(ts) = format_utc_hhmm(item.published_at) {
                                    ui.label(
                                        RichText::new(ts)
                                            .size(8.5)
                                            .monospace()
                                            .color(theme.muted()),
                                    );
                                }
                                if let Some(imp) = &item.impact {
                                    if imp.eq_ignore_ascii_case("HIGH") {
                                        Frame::NONE
                                            .fill(theme.down_bg())
                                            .stroke(Stroke::new(1.0, theme.down().gamma_multiply(0.6)))
                                            .corner_radius(CornerRadius::same(2))
                                            .inner_margin(Margin::symmetric(3, 0))
                                            .show(ui, |ui| {
                                                ui.label(
                                                    RichText::new("HIGH")
                                                        .size(8.0)
                                                        .strong()
                                                        .monospace()
                                                        .color(theme.down()),
                                                );
                                            });
                                    }
                                }
                                if !item.url.trim().is_empty() {
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        let ext = egui::Button::new(
                                            RichText::new("EXT")
                                                .size(8.5)
                                                .monospace()
                                                .color(theme.muted()),
                                        )
                                        .fill(Color32::TRANSPARENT)
                                        .stroke(Stroke::new(1.0, theme.line_2()))
                                        .corner_radius(CornerRadius::same(2))
                                        .min_size(vec2(26.0, 15.0));
                                        if ui
                                            .add(ext)
                                            .on_hover_text("Open external source")
                                            .clicked()
                                        {
                                            ext_clicked = true;
                                        }
                                    });
                                }
                            });
                            ui.label(
                                RichText::new(&item.title)
                                    .size(11.0)
                                    .color(theme.text()),
                            );
                        })
                        .response
                        .interact(Sense::click());

                    if resp.hovered() {
                        ui.painter().rect_filled(
                            resp.rect,
                            CornerRadius::ZERO,
                            theme.bar_2().gamma_multiply(0.65),
                        );
                    }
                    ui.painter().line_segment(
                        [resp.rect.left_bottom(), resp.rect.right_bottom()],
                        Stroke::new(1.0, theme.line_2()),
                    );

                    if ext_clicked {
                        actions.push(SidebarNewsAction::OpenExternalUrl(item.url.clone()));
                    } else if resp.clicked() {
                        actions.push(SidebarNewsAction::OpenArticle(item.clone()));
                    }
                }
            });
    } else {
        social_media.poll_uploads(ui.ctx());
        let queued = social_media.request_missing(
            social_posts
                .iter()
                .take(25)
                .flat_map(|p| p.media_urls.iter().take(4).map(String::as_str)),
        );
        if !queued.is_empty() {
            actions.push(SidebarNewsAction::QueueSocialMedia(queued));
        }

        egui::ScrollArea::vertical()
            .id_salt("alpha_sidebar_social")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(4.0);
                ui.spacing_mut().item_spacing.y = 6.0;
                if social_syncing && social_posts.is_empty() {
                    ui.label(
                        RichText::new("Loading X posts...")
                            .size(10.5)
                            .color(theme.muted()),
                    );
                } else if let Some(err) = social_error.filter(|_| social_posts.is_empty()) {
                    ui.label(
                        RichText::new(format!("X feed unavailable: {err}"))
                            .size(10.0)
                            .color(theme.warn()),
                    );
                } else if social_posts.is_empty() {
                    ui.label(
                        RichText::new("No X posts loaded yet.")
                            .size(10.5)
                            .color(theme.muted()),
                    );
                }
                for post in social_posts.iter().take(25) {
                    Frame::NONE
                        .fill(theme.bg())
                        .stroke(Stroke::new(1.0, theme.line_2()))
                        .corner_radius(CornerRadius::same(2))
                        .inner_margin(Margin::symmetric(7, 6))
                        .show(ui, |ui| {
                            let card_w = ui.available_width().max(120.0);
                            ui.set_width(card_w);
                            ui.set_max_width(card_w);
                            ui.spacing_mut().item_spacing.y = 4.0;
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(&post.author_display_name)
                                        .size(10.0)
                                        .strong()
                                        .color(theme.text()),
                                );
                                if !post.author_username.is_empty() {
                                    ui.label(
                                        RichText::new(format!("@{}", post.author_username))
                                            .size(9.0)
                                            .monospace()
                                            .color(theme.accent()),
                                    );
                                }
                                if let Some(url) = &post.url {
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if mini_action_btn(ui, theme, "OPEN", true) {
                                            actions.push(SidebarNewsAction::OpenExternalUrl(
                                                url.clone(),
                                            ));
                                        }
                                    });
                                }
                            });
                            let body_txt = if post.text.trim().is_empty() {
                                "Post text unavailable"
                            } else {
                                post.text.as_str()
                            };
                            ui.label(RichText::new(body_txt).size(10.5).color(theme.text_2()));
                            if let Some(img_url) = render_social_media_gallery(
                                ui,
                                theme,
                                &post.media_urls,
                                social_media,
                                card_w,
                                175.0,
                            ) {
                                let idx = post
                                    .media_urls
                                    .iter()
                                    .position(|u| u == &img_url)
                                    .unwrap_or(0);
                                let author = if post.author_username.is_empty() {
                                    post.author_display_name.clone()
                                } else {
                                    format!(
                                        "{} (@{})",
                                        post.author_display_name, post.author_username
                                    )
                                };
                                actions.push(SidebarNewsAction::OpenLightbox(
                                    SocialLightboxState {
                                        urls: post.media_urls.clone(),
                                        index: idx,
                                        author,
                                        caption: post.text.clone(),
                                        post_url: post.url.clone(),
                                    },
                                ));
                            }
                        });
                }
            });
    }

    actions
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::ThemePreference;

    #[test]
    fn news_sidebar_renders_wire_and_social_cleanly_at_narrow_widths() {
        let news = vec![NewsWireItem {
            id: "n1".into(),
            title: "US PCE preview: core inflation tested ahead of Fed meeting".into(),
            source: "InvestingLive".into(),
            url: "https://example.com/pce".into(),
            media_url: None,
            published_at: Some(1_766_270_000),
            impact: Some("HIGH".into()),
            sentiment: None,
            summary: String::new(),
            content: String::new(),
            symbols: vec!["XAUUSD".into()],
            category: None,
        }];
        let posts = Vec::new();
        for pref in [ThemePreference::Dark, ThemePreference::Light] {
            let mut theme = OrcaTheme::default();
            theme.set_preference(pref);
            for width in [240.0_f32, 310.0_f32] {
                let mut cache = NewsThumbCache::new();
                let mut show_social = false;
                let mut sym_only = false;
                let ctx = egui::Context::default();
                let raw = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        vec2(width, 640.0),
                    )),
                    ..Default::default()
                };
                let out = ctx.run_ui(raw, |ui| {
                    egui::Panel::right("news_test_sidebar")
                        .exact_size(width)
                        .show(ui, |ui| {
                            let _ = render_alpha_news_sidebar(
                                ui,
                                &theme,
                                &news,
                                false,
                                &posts,
                                false,
                                None,
                                &mut cache,
                                &mut show_social,
                                &mut sym_only,
                                "XAUUSD",
                                true,
                            );
                        });
                });
                let dbg = format!("{:?}", out.shapes);
                out.drop_without_applying_deltas();
                assert!(dbg.contains("WIRE (1)"));
                assert!(dbg.contains("X POSTS (0)"));
                assert!(dbg.contains("SYNC"));
            }
        }
    }
}
