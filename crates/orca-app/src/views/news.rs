use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::Instant;

use chrono::{DateTime, Utc};
use egui::{
    vec2, Align, Button, Color32, CornerRadius, Frame, Layout, Margin, Order, Pos2, Rect,
    RichText, Sense, Stroke, TextEdit,
};
use orca_core::news_reader::FetchedArticle;

use crate::theme::OrcaTheme;
use crate::views::alpha::workspace::render_code_badge;
use crate::views::monitor::models::{
    filter_news_items, news_matches_symbol, social_post_matches_query, NewsWireItem,
    SocialPostItem,
};
use crate::views::monitor::thumbs::NewsThumbCache;
use crate::views::settings::{
    effective_news_target_lang, news_language_label, SettingsViewState, SUPPORTED_NEWS_LANGUAGES,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NewsQuickFilter {
    #[default]
    All,
    HighImpact,
    FullText,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NewsRightTab {
    #[default]
    XPosts,
    Context,
}

#[derive(Debug, Clone, Default)]
pub struct NewsViewState {
    pub search: String,
    pub selected_source: Option<String>,
    pub quick_filter: NewsQuickFilter,
    pub symbol_only: bool,
    pub right_tab: NewsRightTab,
    pub narrow_show_x: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SocialLightboxState {
    pub urls: Vec<String>,
    pub index: usize,
    pub author: String,
    pub caption: String,
    pub post_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SocialLightboxAction {
    Close,
    OpenExternalUrl(String),
}

#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::large_enum_variant)]
pub enum NewsViewAction {
    Sync,
    SyncSocial,
    OpenArticle(NewsWireItem),
    OpenExternalUrl(String),
    OpenMediaLightbox {
        urls: Vec<String>,
        index: usize,
        author: String,
        caption: String,
        post_url: Option<String>,
    },
    FetchThumbnails(Vec<String>),
    FetchSocialMedia(Vec<String>),
    SelectSymbol(String),
    ChangeLocalePref(String),
    ToggleAutoTranslate(bool),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ReaderMode {
    #[default]
    Full,
    Summary,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachedTranslation {
    pub title: String,
    pub paragraphs: Vec<String>,
    pub detected_source_lang: Option<String>,
    pub provider: Option<String>,
}

#[derive(Debug, Clone)]
pub struct NewsReaderState {
    pub article: NewsWireItem,
    pub mode: ReaderMode,
    pub resolving: bool,
    pub fetched: Option<FetchedArticle>,
    pub fetch_error: Option<String>,
    pub show_translated: bool,
    pub translating: bool,
    pub active_target_lang: Option<String>,
    pub translations: HashMap<String, CachedTranslation>,
    pub translation_error: Option<String>,
    pub copied_until: Option<Instant>,
}

impl NewsReaderState {
    pub fn new(article: NewsWireItem) -> Self {
        Self {
            article,
            mode: ReaderMode::Full,
            resolving: false,
            fetched: None,
            fetch_error: None,
            show_translated: false,
            translating: false,
            active_target_lang: None,
            translations: HashMap::new(),
            translation_error: None,
            copied_until: None,
        }
    }

    pub fn active_translation(&self) -> Option<&CachedTranslation> {
        let lang = self.active_target_lang.as_deref()?;
        self.translations.get(lang)
    }

    pub fn paragraphs(&self) -> Vec<String> {
        extract_article_paragraphs(&self.article, self.fetched.as_ref())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum NewsReaderAction {
    Close,
    RequestTranslate {
        article_id: String,
        target_lang: String,
        title: String,
        body: String,
    },
    ChangeLocalePref(String),
    ToggleAutoTranslate(bool),
    DetectIpLocale,
    OpenExternalUrl(String),
    SelectSymbol(String),
}

pub fn is_high_impact_news(item: &NewsWireItem) -> bool {
    item.impact
        .as_deref()
        .is_some_and(|imp| {
            let l = imp.trim().to_ascii_lowercase();
            l.contains("high") || l.contains("crit") || l == "urgent"
        })
}

pub fn has_full_text(item: &NewsWireItem) -> bool {
    item.content.trim().chars().count() >= 220
}

pub fn filter_news_view_items<'a>(
    items: &'a [NewsWireItem],
    state: &NewsViewState,
    active_symbol: &str,
) -> Vec<&'a NewsWireItem> {
    let symbol = state
        .symbol_only
        .then_some(active_symbol)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let base = filter_news_items(items, symbol, &state.search);
    base.into_iter()
        .filter(|item| {
            if let Some(src) = state.selected_source.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                if !item.source.trim().eq_ignore_ascii_case(src) {
                    return false;
                }
            }
            match state.quick_filter {
                NewsQuickFilter::All => true,
                NewsQuickFilter::HighImpact => is_high_impact_news(item),
                NewsQuickFilter::FullText => has_full_text(item),
            }
        })
        .collect()
}

pub fn available_news_sources(items: &[NewsWireItem]) -> Vec<String> {
    items
        .iter()
        .map(|it| it.source.trim())
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

fn split_oversized_paragraph(block: &str, max_chars: usize) -> Vec<String> {
    let trimmed = block.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    if trimmed.chars().count() <= max_chars {
        return vec![trimmed.to_string()];
    }

    let mut out = Vec::new();
    let mut current = String::new();
    let mut start = 0usize;
    let bytes = trimmed.as_bytes();
    for (idx, ch) in trimmed.char_indices() {
        let is_end = matches!(ch, '.' | '!' | '?');
        let next_is_space = bytes
            .get(idx + ch.len_utf8())
            .is_some_and(|b| b.is_ascii_whitespace());
        if is_end && next_is_space {
            let sentence = trimmed[start..=idx].trim();
            if !sentence.is_empty() {
                if !current.is_empty()
                    && current.chars().count() + 1 + sentence.chars().count() > max_chars
                {
                    out.push(std::mem::take(&mut current));
                }
                if !current.is_empty() {
                    current.push(' ');
                }
                current.push_str(sentence);
            }
            start = idx + ch.len_utf8();
        }
    }
    let tail = trimmed[start..].trim();
    if !tail.is_empty() {
        if !current.is_empty() && current.chars().count() + 1 + tail.chars().count() > max_chars {
            out.push(std::mem::take(&mut current));
        }
        if !current.is_empty() {
            current.push(' ');
        }
        current.push_str(tail);
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

pub fn extract_article_paragraphs(
    article: &NewsWireItem,
    fetched: Option<&FetchedArticle>,
) -> Vec<String> {
    let fetched_content = fetched
        .and_then(|f| f.content.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let article_content = Some(article.content.trim()).filter(|s| !s.is_empty());
    let fetched_desc = fetched
        .and_then(|f| f.description.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let summary = Some(article.summary.trim()).filter(|s| !s.is_empty());

    let raw = match (fetched_content, article_content) {
        (Some(fc), Some(ac)) => {
            if fc.chars().count() >= ac.chars().count() {
                fc
            } else {
                ac
            }
        }
        (Some(fc), None) => fc,
        (None, Some(ac)) => ac,
        (None, None) => fetched_desc.or(summary).unwrap_or(""),
    };

    if raw.is_empty() {
        return Vec::new();
    }

    let normalized = raw.replace("\r\n", "\n");
    let mut paragraphs = Vec::new();
    for block in normalized.split("\n\n") {
        let cleaned = block
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        if !cleaned.is_empty() {
            paragraphs.extend(split_oversized_paragraph(&cleaned, 440));
        }
    }
    paragraphs
}

pub fn extract_key_takeaways(paragraphs: &[String]) -> Vec<String> {
    let mut pts = Vec::new();
    for para in paragraphs {
        for piece in para.split(". ") {
            let trimmed = piece.trim().trim_end_matches('.');
            if trimmed.chars().count() >= 36 && trimmed.chars().count() <= 220 {
                let mut line = trimmed.to_string();
                line.push('.');
                if !pts.contains(&line) {
                    pts.push(line);
                    if pts.len() >= 3 {
                        return pts;
                    }
                }
            }
        }
    }
    pts
}

pub fn estimate_read_minutes(paragraphs: &[String]) -> usize {
    let words: usize = paragraphs
        .iter()
        .map(|p| p.split_whitespace().count())
        .sum();
    ((words as f32 / 220.0).ceil() as usize).max(1)
}

fn format_news_timestamp(ts_secs: Option<i64>) -> String {
    let Some(secs) = ts_secs.filter(|&s| s > 0) else {
        return "TIME N/A".to_string();
    };
    let Some(dt) = DateTime::<Utc>::from_timestamp(secs, 0) else {
        return "TIME N/A".to_string();
    };
    let now = Utc::now().timestamp();
    let diff = (now - secs).max(0);
    let rel = if diff < 60 {
        format!("{diff}s")
    } else if diff < 3600 {
        format!("{}m", diff / 60)
    } else if diff < 86_400 {
        format!("{}h", diff / 3600)
    } else {
        format!("{}d", diff / 86_400)
    };
    format!("{} · {} UTC", rel, dt.format("%m-%d %H:%M"))
}

fn news_btn<'a>(theme: &OrcaTheme, label: &'a str, active: bool) -> Button<'a> {
    let (fg, bg, border) = if active {
        (theme.accent(), theme.sel(), theme.accent_dim())
    } else {
        (theme.text_2(), theme.bar(), theme.line())
    };
    Button::new(
        RichText::new(label)
            .size(10.0)
            .monospace()
            .strong()
            .color(fg),
    )
    .fill(bg)
    .stroke(Stroke::new(1.0, border))
    .corner_radius(CornerRadius::same(2))
    .min_size(vec2(32.0, 21.0))
}

fn news_seg_group(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    labels: &[&str],
    active_idx: Option<usize>,
) -> Option<usize> {
    let mut clicked = None;
    Frame::NONE
        .fill(theme.line())
        .stroke(Stroke::new(1.0, theme.line()))
        .corner_radius(CornerRadius::same(2))
        .inner_margin(Margin::same(0))
        .show(ui, |ui| {
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 1.0;
                for (idx, lbl) in labels.iter().enumerate() {
                    let is_active = active_idx == Some(idx);
                    let fg = if is_active {
                        theme.on_accent()
                    } else {
                        theme.text_2()
                    };
                    let bg = if is_active {
                        theme.accent()
                    } else {
                        theme.bar()
                    };
                    let btn = Button::new(RichText::new(*lbl).size(10.0).monospace().strong().color(fg))
                        .fill(bg)
                        .stroke(Stroke::NONE)
                        .corner_radius(CornerRadius::ZERO)
                        .min_size(vec2(30.0, 20.0));
                    if ui.add(btn).clicked() {
                        clicked = Some(idx);
                    }
                }
            });
        });
    clicked
}

fn outline_tag(ui: &mut egui::Ui, label: &str, fg: Color32) {
    Frame::NONE
        .fill(Color32::TRANSPARENT)
        .stroke(Stroke::new(1.0, fg.gamma_multiply(0.55)))
        .corner_radius(CornerRadius::same(2))
        .inner_margin(Margin::symmetric(5, 1))
        .show(ui, |ui| {
            ui.label(
                RichText::new(label)
                    .size(9.0)
                    .strong()
                    .monospace()
                    .color(fg),
            );
        });
}

fn sentiment_color(theme: &OrcaTheme, sentiment: &str) -> Color32 {
    let l = sentiment.trim().to_ascii_lowercase();
    if l.contains("bull") || l.contains("pos") {
        theme.up()
    } else if l.contains("bear") || l.contains("neg") {
        theme.down()
    } else {
        theme.muted()
    }
}

fn draw_news_card_thumb(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    tex: Option<&egui::TextureHandle>,
    source: &str,
    size: egui::Vec2,
) -> egui::Response {
    if let Some(texture) = tex {
        let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
        ui.painter().image(
            texture.id(),
            rect,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(2),
            Stroke::new(1.0, theme.line()),
            egui::StrokeKind::Inside,
        );
        return resp;
    }

    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(2), theme.bar_2());
    p.rect_stroke(
        rect,
        CornerRadius::same(2),
        Stroke::new(1.0, theme.line()),
        egui::StrokeKind::Inside,
    );
    let chart_h = (rect.height() - 18.0).max(12.0);
    let to_pt = |x: f32, y: f32| {
        Pos2::new(
            rect.left() + 8.0 + (x / 26.0) * (rect.width() - 16.0).max(8.0),
            rect.top() + 5.0 + (y / 18.0) * chart_h,
        )
    };
    p.add(egui::Shape::line(
        vec![
            to_pt(2.0, 13.0),
            to_pt(8.0, 7.0),
            to_pt(14.0, 11.0),
            to_pt(20.0, 4.0),
            to_pt(24.0, 6.0),
        ],
        Stroke::new(1.4, theme.accent()),
    ));
    let tag = source.split_whitespace().next().unwrap_or("WIRE");
    p.text(
        Pos2::new(rect.center().x, rect.bottom() - 3.0),
        egui::Align2::CENTER_BOTTOM,
        tag,
        egui::FontId::monospace(8.0),
        theme.accent_dim(),
    );
    resp
}

pub(crate) fn render_social_media_gallery(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    media_urls: &[String],
    social_media: &mut NewsThumbCache,
    max_width: f32,
    max_single_h: f32,
) -> Option<String> {
    let urls: Vec<&str> = media_urls
        .iter()
        .map(String::as_str)
        .filter(|u| !social_media.is_failed(u))
        .take(4)
        .collect();
    if urls.is_empty() {
        return None;
    }

    let mut clicked_url = None;
    let max_w = max_width.max(80.0);

    if urls.len() == 1 {
        let url = urls[0];
        let tex_size = social_media.texture_for(url).map(|t| t.size_vec2());
        if let Some(ts) = tex_size {
            let tw = ts.x.max(1.0);
            let th = ts.y.max(1.0);
            let scale = (max_w / tw).min(max_single_h / th).min(1.5);
            let disp_w = (tw * scale).clamp(48.0, max_w).floor();
            let disp_h = (th * scale).clamp(48.0, max_single_h).floor();
            let (rect, resp) = ui.allocate_exact_size(vec2(disp_w, disp_h), Sense::click());
            if let Some(tex) = social_media.texture_for(url) {
                ui.painter().rect_filled(rect, CornerRadius::same(2), theme.bar_2());
                ui.painter().image(
                    tex.id(),
                    rect.shrink(1.0),
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
            let stroke_col = if resp.hovered() {
                theme.accent()
            } else {
                theme.line()
            };
            ui.painter().rect_stroke(
                rect,
                CornerRadius::same(2),
                Stroke::new(1.0, stroke_col),
                egui::StrokeKind::Inside,
            );
            if resp.on_hover_text("Click to enlarge image").clicked() {
                clicked_url = Some(url.to_string());
            }
        } else if social_media.is_in_flight(url) {
            let ph_w = max_w.min(260.0);
            let (rect, resp) = ui.allocate_exact_size(vec2(ph_w, 86.0), Sense::click());
            ui.painter()
                .rect_filled(rect, CornerRadius::same(2), theme.bar_2());
            ui.painter().rect_stroke(
                rect,
                CornerRadius::same(2),
                Stroke::new(1.0, theme.line_2()),
                egui::StrokeKind::Inside,
            );
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Loading image…",
                egui::FontId::monospace(9.5),
                theme.muted(),
            );
            if resp.on_hover_text("Click to enlarge image").clicked() {
                clicked_url = Some(url.to_string());
            }
        }
        return clicked_url;
    }

    let gap = 4.0;
    let col_w = ((max_w - gap) * 0.5).floor().max(60.0);
    let cell_h = (col_w * 0.72).clamp(72.0, 140.0);
    for row in urls.chunks(2) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for &url in row {
                let tex_size = social_media.texture_for(url).map(|t| t.size_vec2());
                let is_loading = tex_size.is_none() && social_media.is_in_flight(url);
                let (rect, resp) = ui.allocate_exact_size(vec2(col_w, cell_h), Sense::click());
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(2), theme.bar_2());
                if let Some(ts) = tex_size {
                    let inner = rect.shrink(1.0);
                    let iw = inner.width().max(1.0);
                    let ih = inner.height().max(1.0);
                    let scale = (iw / ts.x.max(1.0)).min(ih / ts.y.max(1.0));
                    let fit_size = vec2(
                        (ts.x * scale).clamp(1.0, iw),
                        (ts.y * scale).clamp(1.0, ih),
                    );
                    let img_rect = Rect::from_center_size(inner.center(), fit_size);
                    if let Some(tex) = social_media.texture_for(url) {
                        ui.painter().image(
                            tex.id(),
                            img_rect,
                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    }
                } else if is_loading {
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "Loading…",
                        egui::FontId::monospace(9.0),
                        theme.muted(),
                    );
                }
                let stroke_col = if resp.hovered() {
                    theme.accent()
                } else {
                    theme.line()
                };
                ui.painter().rect_stroke(
                    rect,
                    CornerRadius::same(2),
                    Stroke::new(1.0, stroke_col),
                    egui::StrokeKind::Inside,
                );
                if resp.on_hover_text("Click to enlarge image").clicked() {
                    clicked_url = Some(url.to_string());
                }
            }
        });
    }

    clicked_url
}

#[allow(clippy::too_many_arguments)]
pub fn render_news_view(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    state: &mut NewsViewState,
    settings: &SettingsViewState,
    items: &[NewsWireItem],
    social_posts: &[SocialPostItem],
    thumbs: &mut NewsThumbCache,
    social_media: &mut NewsThumbCache,
    active_symbol: &str,
    news_syncing: bool,
    social_syncing: bool,
    social_error: Option<&str>,
) -> Vec<NewsViewAction> {
    let mut actions = Vec::new();
    let filtered = filter_news_view_items(items, state, active_symbol);
    let sources = available_news_sources(items);
    let is_split = ui.available_width().floor() >= 960.0;

    // Top Function Bar (.toolbar)
    let bar_h = 30.0;
    let bar_w = ui.available_width().max(1.0);
    let (bar_rect, _) = ui.allocate_exact_size(vec2(bar_w, bar_h), Sense::hover());
    ui.painter()
        .rect_filled(bar_rect, CornerRadius::ZERO, theme.bar());
    ui.painter().line_segment(
        [bar_rect.left_bottom(), bar_rect.right_bottom()],
        Stroke::new(1.0, theme.line()),
    );

    let mut bar_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("news_top_toolbar")
            .max_rect(bar_rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    bar_ui.set_clip_rect(bar_rect.intersect(ui.clip_rect()));
    bar_ui.spacing_mut().item_spacing.x = 8.0;
    bar_ui.add_space(6.0);
    render_code_badge(&mut bar_ui, theme, "NEWS", 22.0, theme.accent());
    bar_ui.label(
        RichText::new("INSTITUTIONAL NEWS & MARKET WIRE")
            .size(11.5)
            .strong()
            .monospace()
            .color(theme.text()),
    );
    let count_lbl = if news_syncing {
        format!("SYNCING… ({} CACHED)", items.len())
    } else {
        format!("{} / {} HEADLINES", filtered.len(), items.len())
    };
    bar_ui.label(
        RichText::new(count_lbl)
            .size(10.0)
            .monospace()
            .color(theme.muted()),
    );
    bar_ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.add_space(8.0);
        if ui
            .add_enabled(
                !news_syncing,
                news_btn(theme, if news_syncing { "SYNCING…" } else { "SYNC WIRE" }, false),
            )
            .clicked()
        {
            actions.push(NewsViewAction::Sync);
        }
        let auto_lbl = if settings.news_locale.auto_translate {
            "AUTO-TR: ON"
        } else {
            "AUTO-TR: OFF"
        };
        if ui
            .add(news_btn(theme, auto_lbl, settings.news_locale.auto_translate))
            .clicked()
        {
            actions.push(NewsViewAction::ToggleAutoTranslate(
                !settings.news_locale.auto_translate,
            ));
        }

        let target_label = if settings.news_locale.locale_pref == "auto" {
            let eff = effective_news_target_lang(
                &settings.news_locale.locale_pref,
                settings.detected_locale.as_ref(),
            );
            format!("TR: AUTO ({})", eff.to_ascii_uppercase())
        } else {
            format!(
                "TR: {}",
                settings.news_locale.locale_pref.to_ascii_uppercase()
            )
        };
        egui::ComboBox::from_id_salt("news_view_lang_combo")
            .selected_text(RichText::new(target_label).size(10.0).monospace())
            .width(125.0)
            .show_ui(ui, |ui| {
                for (code, name) in SUPPORTED_NEWS_LANGUAGES {
                    if ui
                        .selectable_label(settings.news_locale.locale_pref == code, name)
                        .clicked()
                    {
                        actions.push(NewsViewAction::ChangeLocalePref(code.to_string()));
                    }
                }
            });
    });

    // Filter Strip
    Frame::NONE
        .fill(theme.bar_2())
        .stroke(Stroke::new(1.0, theme.line()))
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            let strip_w = ui.available_width().max(1.0);
            ui.set_width(strip_w);
            ui.set_max_width(strip_w);
            ui.spacing_mut().item_spacing = vec2(8.0, 5.0);

            let search_w = if strip_w >= 920.0 { 210.0 } else { 155.0 };
            let render_search_and_source = |ui: &mut egui::Ui, state: &mut NewsViewState| {
                Frame::NONE
                    .fill(theme.bg())
                    .stroke(Stroke::new(1.0, theme.line()))
                    .corner_radius(CornerRadius::same(2))
                    .inner_margin(Margin::symmetric(6, 3))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.add(
                                TextEdit::singleline(&mut state.search)
                                    .frame(Frame::NONE)
                                    .desired_width(search_w)
                                    .hint_text("Search headlines, symbols, sources…")
                                    .font(egui::FontId::monospace(10.5)),
                            );
                            if !state.search.is_empty()
                                && ui
                                    .add(
                                        Button::new(
                                            RichText::new("×")
                                                .size(11.0)
                                                .monospace()
                                                .color(theme.muted()),
                                        )
                                        .fill(Color32::TRANSPARENT)
                                        .stroke(Stroke::NONE),
                                    )
                                    .clicked()
                            {
                                state.search.clear();
                            }
                        });
                    });

                let src_lbl = state
                    .selected_source
                    .as_deref()
                    .unwrap_or("ALL SOURCES");
                egui::ComboBox::from_id_salt("news_source_filter")
                    .selected_text(RichText::new(src_lbl).size(10.0).monospace())
                    .width(if strip_w >= 920.0 { 145.0 } else { 125.0 })
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_label(state.selected_source.is_none(), "ALL SOURCES")
                            .clicked()
                        {
                            state.selected_source = None;
                        }
                        for src in &sources {
                            let selected = state
                                .selected_source
                                .as_deref()
                                .is_some_and(|s| s.eq_ignore_ascii_case(src));
                            if ui.selectable_label(selected, src).clicked() {
                                state.selected_source = Some(src.clone());
                            }
                        }
                    });
            };

            let render_filter_groups = |ui: &mut egui::Ui, state: &mut NewsViewState| {
                let quick_idx = Some(match state.quick_filter {
                    NewsQuickFilter::All => 0,
                    NewsQuickFilter::HighImpact => 1,
                    NewsQuickFilter::FullText => 2,
                });
                if let Some(picked) =
                    news_seg_group(ui, theme, &["ALL", "HIGH IMPACT", "FULL TEXT"], quick_idx)
                {
                    state.quick_filter = match picked {
                        1 => NewsQuickFilter::HighImpact,
                        2 => NewsQuickFilter::FullText,
                        _ => NewsQuickFilter::All,
                    };
                }

                let scope_lbl = if active_symbol.trim().is_empty() {
                    "SYMBOL".to_string()
                } else {
                    active_symbol.trim().to_ascii_uppercase()
                };
                let scope_idx = Some(if state.symbol_only { 1 } else { 0 });
                if let Some(picked) =
                    news_seg_group(ui, theme, &["ALL NEWS", &scope_lbl], scope_idx)
                {
                    state.symbol_only = picked == 1;
                }
            };

            if is_split {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    render_search_and_source(ui, state);
                    render_filter_groups(ui, state);
                });
            } else {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    render_search_and_source(ui, state);
                    let x_lbl = format!("X ({})", social_posts.len());
                    let narrow_idx = Some(if state.narrow_show_x { 1 } else { 0 });
                    if let Some(picked) = news_seg_group(ui, theme, &["WIRE", &x_lbl], narrow_idx) {
                        state.narrow_show_x = picked == 1;
                        if state.narrow_show_x {
                            state.right_tab = NewsRightTab::XPosts;
                        }
                    }
                });
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    render_filter_groups(ui, state);
                });
            }
        });

    // Queue thumbnails for visible wire articles and X post media separately
    let thumb_urls = thumbs.request_missing(
        filtered
            .iter()
            .take(36)
            .filter_map(|it| it.media_url.as_deref()),
    );
    if !thumb_urls.is_empty() {
        actions.push(NewsViewAction::FetchThumbnails(thumb_urls));
    }

    let social_urls = social_media.request_missing(
        social_posts
            .iter()
            .take(25)
            .flat_map(|p| p.media_urls.iter().take(4).map(String::as_str)),
    );
    if !social_urls.is_empty() {
        actions.push(NewsViewAction::FetchSocialMedia(social_urls));
    }

    // Main Split Area
    Frame::NONE
        .inner_margin(Margin {
            left: 0,
            right: 0,
            top: 6,
            bottom: 0,
        })
        .show(ui, |ui| {
            let avail_w = ui.available_width().floor().max(260.0);
            let panel_h = ui.available_height().floor().max(260.0);
            if is_split {
                let gap = 8.0;
                let left_w = ((avail_w - gap) * 0.65).floor();
                let right_w = (avail_w - gap - left_w).max(260.0);
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    render_wire_panel(
                        ui,
                        theme,
                        &filtered,
                        thumbs,
                        news_syncing,
                        items.is_empty(),
                        left_w,
                        panel_h,
                        &mut actions,
                    );
                    render_right_panel(
                        ui,
                        theme,
                        state,
                        items,
                        social_posts,
                        social_media,
                        active_symbol,
                        social_syncing,
                        social_error,
                        right_w,
                        panel_h,
                        &mut actions,
                    );
                });
            } else if state.narrow_show_x {
                render_right_panel(
                    ui,
                    theme,
                    state,
                    items,
                    social_posts,
                    social_media,
                    active_symbol,
                    social_syncing,
                    social_error,
                    avail_w,
                    panel_h,
                    &mut actions,
                );
            } else {
                render_wire_panel(
                    ui,
                    theme,
                    &filtered,
                    thumbs,
                    news_syncing,
                    items.is_empty(),
                    avail_w,
                    panel_h,
                    &mut actions,
                );
            }
        });

    actions
}

#[allow(clippy::too_many_arguments)]
fn render_wire_panel(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    filtered: &[&NewsWireItem],
    thumbs: &mut NewsThumbCache,
    news_syncing: bool,
    feed_empty: bool,
    width: f32,
    height: f32,
    actions: &mut Vec<NewsViewAction>,
) {
    let w = width.max(80.0);
    let h = height.max(120.0);
    let (panel_rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    ui.painter()
        .rect_filled(panel_rect, CornerRadius::same(2), theme.panel());

    let inner_rect = panel_rect.shrink(1.0);
    let inner_w = inner_rect.width().max(1.0);
    let mut panel_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("news_wire_panel_root")
            .max_rect(inner_rect)
            .layout(Layout::top_down(Align::Min)),
    );
    panel_ui.set_clip_rect(inner_rect.intersect(ui.clip_rect()));
    panel_ui.spacing_mut().item_spacing = vec2(0.0, 0.0);

    let hdr_h = 24.0;
    let (hdr_rect, _) = panel_ui.allocate_exact_size(vec2(inner_w, hdr_h), Sense::hover());
    panel_ui
        .painter()
        .rect_filled(hdr_rect, CornerRadius::ZERO, theme.bar_2());
    panel_ui.painter().line_segment(
        [hdr_rect.left_bottom(), hdr_rect.right_bottom()],
        Stroke::new(1.0, theme.line()),
    );
    let mut hdr_ui = panel_ui.new_child(
        egui::UiBuilder::new()
            .id_salt("news_wire_panel_hdr")
            .max_rect(hdr_rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    hdr_ui.set_clip_rect(hdr_rect.intersect(panel_ui.clip_rect()));
    hdr_ui.spacing_mut().item_spacing.x = 8.0;
    render_code_badge(&mut hdr_ui, theme, "WIRE", hdr_h, theme.accent());
    hdr_ui.label(
        RichText::new("LIVE MARKET WIRE")
            .size(10.5)
            .strong()
            .monospace()
            .color(theme.text()),
    );
    hdr_ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.add_space(8.0);
        ui.label(
            RichText::new("CLICK ANY HEADLINE TO READ & TRANSLATE")
                .size(9.5)
                .monospace()
                .color(theme.muted()),
        );
    });

    let body_rect = Rect::from_min_max(
        Pos2::new(inner_rect.left(), hdr_rect.bottom()),
        inner_rect.max,
    );
    let body_size = vec2(body_rect.width().max(1.0), body_rect.height().max(1.0));
    let mut body_ui = panel_ui.new_child(
        egui::UiBuilder::new()
            .id_salt("body")
            .max_rect(body_rect)
            .layout(Layout::top_down(Align::Min)),
    );
    body_ui.set_clip_rect(body_rect.intersect(panel_ui.clip_rect()));
    body_ui.spacing_mut().item_spacing = ui.spacing().item_spacing;
    body_ui.set_min_size(body_size);
    body_ui.set_max_size(body_size);

    egui::ScrollArea::vertical()
        .id_salt("f5_news_wire_scroll")
        .max_height(body_size.y)
        .auto_shrink([false, false])
        .show(&mut body_ui, |ui| {
            if filtered.is_empty() {
                Frame::NONE.inner_margin(Margin::same(16)).show(ui, |ui| {
                    let msg = if feed_empty && news_syncing {
                        "Fetching market headlines from wire…"
                    } else if feed_empty {
                        "No market headlines loaded yet. Click SYNC WIRE to refresh."
                    } else {
                        "No headlines match your current search/filter criteria."
                    };
                    ui.label(RichText::new(msg).size(11.5).color(theme.muted()));
                });
                return;
            }

            ui.spacing_mut().item_spacing.y = 0.0;
            for (idx, item) in filtered.iter().take(120).enumerate() {
                let card_resp = Frame::NONE
                    .fill(Color32::TRANSPARENT)
                    .inner_margin(Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        let card_w = ui.available_width().max(120.0);
                        ui.set_width(card_w);
                        ui.set_max_width(card_w);
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 10.0;
                            let tex = item
                                .media_url
                                .as_deref()
                                .and_then(|u| thumbs.texture_for(u));
                            draw_news_card_thumb(
                                ui,
                                theme,
                                tex,
                                &item.source,
                                vec2(82.0, 56.0),
                            );

                            let text_w = (card_w - 82.0 - 10.0).max(120.0);
                            ui.allocate_ui_with_layout(
                                vec2(text_w, 0.0),
                                Layout::top_down(Align::Min),
                                |ui| {
                                    ui.set_width(text_w);
                                    ui.set_max_width(text_w);
                                    ui.spacing_mut().item_spacing.y = 3.0;
                                    let mut ext_clicked = false;
                                    let mut read_clicked = false;
                                    let mut sym_clicked: Option<String> = None;

                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        ui.label(
                                            RichText::new(item.source.to_ascii_uppercase())
                                                .size(9.5)
                                                .strong()
                                                .monospace()
                                                .color(theme.accent()),
                                        );
                                        ui.label(
                                            RichText::new(format_news_timestamp(
                                                item.published_at,
                                            ))
                                            .size(9.5)
                                            .monospace()
                                            .color(theme.muted()),
                                        );
                                        if is_high_impact_news(item) {
                                            outline_tag(ui, "HIGH IMPACT", theme.warn());
                                        }
                                        if let Some(sent) = item.sentiment.as_deref() {
                                            if !sent.trim().is_empty() {
                                                outline_tag(
                                                    ui,
                                                    &sent.trim().to_ascii_uppercase(),
                                                    sentiment_color(theme, sent),
                                                );
                                            }
                                        }
                                        if has_full_text(item) {
                                            outline_tag(
                                                ui,
                                                "FULL TEXT",
                                                theme.tokens().badge_spot_fg,
                                            );
                                        }
                                        if !item.url.is_empty() {
                                            ui.with_layout(
                                                Layout::right_to_left(Align::Center),
                                                |ui| {
                                                    if ui
                                                        .add(
                                                            Button::new(
                                                                RichText::new("READ / TR")
                                                                    .size(9.0)
                                                                    .monospace()
                                                                    .color(theme.accent()),
                                                            )
                                                            .fill(theme.code_bg())
                                                            .stroke(Stroke::new(
                                                                1.0,
                                                                theme.line(),
                                                            ))
                                                            .corner_radius(CornerRadius::same(2))
                                                            .min_size(vec2(54.0, 17.0)),
                                                        )
                                                        .clicked()
                                                    {
                                                        read_clicked = true;
                                                    }
                                                    if ui
                                                        .add(
                                                            Button::new(
                                                                RichText::new("↗")
                                                                    .size(10.0)
                                                                    .monospace()
                                                                    .color(theme.text_2()),
                                                            )
                                                            .fill(Color32::TRANSPARENT)
                                                            .stroke(Stroke::new(
                                                                1.0,
                                                                theme.line(),
                                                            ))
                                                            .corner_radius(CornerRadius::same(2))
                                                            .min_size(vec2(20.0, 17.0)),
                                                        )
                                                        .on_hover_text("Open source in browser")
                                                        .clicked()
                                                    {
                                                        ext_clicked = true;
                                                    }
                                                },
                                            );
                                        }
                                    });

                                    ui.label(
                                        RichText::new(&item.title)
                                            .size(12.5)
                                            .strong()
                                            .color(theme.text()),
                                    );

                                    let snippet = if !item.summary.trim().is_empty() {
                                        item.summary.trim()
                                    } else {
                                        item.content.trim()
                                    };
                                    if !snippet.is_empty() {
                                        let preview: String =
                                            snippet.chars().take(195).collect();
                                        let suffix = if snippet.chars().count() > 195 {
                                            "…"
                                        } else {
                                            ""
                                        };
                                        ui.label(
                                            RichText::new(format!("{preview}{suffix}"))
                                                .size(10.5)
                                                .color(theme.text_2()),
                                        );
                                    }

                                    if !item.symbols.is_empty() {
                                        ui.horizontal_wrapped(|ui| {
                                            ui.spacing_mut().item_spacing = vec2(4.0, 2.0);
                                            for sym in item.symbols.iter().take(6) {
                                                if ui
                                                    .add(
                                                        Button::new(
                                                            RichText::new(sym)
                                                                .size(9.0)
                                                                .monospace()
                                                                .color(theme.accent()),
                                                        )
                                                        .fill(theme.code_bg())
                                                        .stroke(Stroke::new(
                                                            1.0,
                                                            theme.line_2(),
                                                        ))
                                                        .corner_radius(CornerRadius::same(2))
                                                        .min_size(vec2(24.0, 16.0)),
                                                    )
                                                    .clicked()
                                                {
                                                    sym_clicked = Some(sym.clone());
                                                }
                                            }
                                        });
                                    }

                                    if read_clicked {
                                        actions.push(NewsViewAction::OpenArticle(
                                            (*item).clone(),
                                        ));
                                    }
                                    if ext_clicked {
                                        actions.push(NewsViewAction::OpenExternalUrl(
                                            item.url.clone(),
                                        ));
                                    }
                                    if let Some(sym) = sym_clicked {
                                        actions.push(NewsViewAction::SelectSymbol(sym));
                                    }
                                },
                            );
                        });
                    })
                    .response
                    .interact(Sense::click());

                if card_resp.hovered() {
                    ui.painter().rect_stroke(
                        card_resp.rect,
                        CornerRadius::ZERO,
                        Stroke::new(1.0, theme.accent_dim()),
                        egui::StrokeKind::Inside,
                    );
                }
                if card_resp.clicked() {
                    actions.push(NewsViewAction::OpenArticle((*item).clone()));
                }

                if idx + 1 < filtered.len() {
                    let (sep, _) = ui.allocate_exact_size(
                        vec2(ui.available_width().max(1.0), 1.0),
                        Sense::hover(),
                    );
                    ui.painter().rect_filled(sep, 0.0, theme.line_2());
                }
            }
        });

    ui.painter().rect_stroke(
        panel_rect,
        CornerRadius::same(2),
        Stroke::new(1.0, theme.line()),
        egui::StrokeKind::Inside,
    );
}

#[allow(clippy::too_many_arguments)]
fn render_right_panel(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    state: &mut NewsViewState,
    items: &[NewsWireItem],
    social_posts: &[SocialPostItem],
    social_media: &mut NewsThumbCache,
    active_symbol: &str,
    social_syncing: bool,
    social_error: Option<&str>,
    width: f32,
    height: f32,
    actions: &mut Vec<NewsViewAction>,
) {
    let w = width.max(80.0);
    let h = height.max(120.0);
    let (panel_rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    ui.painter()
        .rect_filled(panel_rect, CornerRadius::same(2), theme.panel());

    let inner_rect = panel_rect.shrink(1.0);
    let inner_w = inner_rect.width().max(1.0);
    let mut panel_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("news_right_panel_root")
            .max_rect(inner_rect)
            .layout(Layout::top_down(Align::Min)),
    );
    panel_ui.set_clip_rect(inner_rect.intersect(ui.clip_rect()));
    panel_ui.spacing_mut().item_spacing = vec2(0.0, 0.0);

    let hdr_h = 24.0;
    let (hdr_rect, _) = panel_ui.allocate_exact_size(vec2(inner_w, hdr_h), Sense::hover());
    panel_ui
        .painter()
        .rect_filled(hdr_rect, CornerRadius::ZERO, theme.bar_2());
    panel_ui.painter().line_segment(
        [hdr_rect.left_bottom(), hdr_rect.right_bottom()],
        Stroke::new(1.0, theme.line()),
    );
    let mut hdr_ui = panel_ui.new_child(
        egui::UiBuilder::new()
            .id_salt("news_right_panel_hdr")
            .max_rect(hdr_rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    hdr_ui.set_clip_rect(hdr_rect.intersect(panel_ui.clip_rect()));
    hdr_ui.spacing_mut().item_spacing.x = 8.0;

    let (badge_code, badge_col, title_txt) = match state.right_tab {
        NewsRightTab::XPosts => ("X", theme.accent(), "X / TWITTER FEED"),
        NewsRightTab::Context => (
            "CTX",
            theme.tokens().badge_spot_fg,
            "WIRE SENTIMENT & PUBLISHERS",
        ),
    };
    render_code_badge(&mut hdr_ui, theme, badge_code, hdr_h, badge_col);
    hdr_ui.label(
        RichText::new(title_txt)
            .size(10.5)
            .strong()
            .monospace()
            .color(theme.text()),
    );
    hdr_ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.add_space(6.0);
        ui.spacing_mut().item_spacing.x = 5.0;
        let x_tab_lbl = if social_posts.is_empty() {
            "X POSTS".to_string()
        } else {
            format!("X ({})", social_posts.len())
        };
        let active_idx = Some(match state.right_tab {
            NewsRightTab::XPosts => 0,
            NewsRightTab::Context => 1,
        });
        if let Some(picked) = news_seg_group(ui, theme, &[&x_tab_lbl, "CTX"], active_idx) {
            state.right_tab = if picked == 0 {
                NewsRightTab::XPosts
            } else {
                NewsRightTab::Context
            };
        }
        if state.right_tab == NewsRightTab::XPosts {
            let sync_lbl = if social_syncing { "SYNCING…" } else { "↻" };
            if ui
                .add_enabled(!social_syncing, news_btn(theme, sync_lbl, false))
                .on_hover_text("Refresh X / Twitter posts")
                .clicked()
            {
                actions.push(NewsViewAction::SyncSocial);
            }
        }
    });

    let body_rect = Rect::from_min_max(
        Pos2::new(inner_rect.left(), hdr_rect.bottom()),
        inner_rect.max,
    );
    let body_size = vec2(body_rect.width().max(1.0), body_rect.height().max(1.0));
    let mut body_ui = panel_ui.new_child(
        egui::UiBuilder::new()
            .id_salt("body")
            .max_rect(body_rect)
            .layout(Layout::top_down(Align::Min)),
    );
    body_ui.set_clip_rect(body_rect.intersect(panel_ui.clip_rect()));
    body_ui.spacing_mut().item_spacing = ui.spacing().item_spacing;
    body_ui.set_min_size(body_size);
    body_ui.set_max_size(body_size);

    let scroll_id = match state.right_tab {
        NewsRightTab::XPosts => "f5_news_social_scroll",
        NewsRightTab::Context => "f5_news_ctx_scroll",
    };
    egui::ScrollArea::vertical()
        .id_salt(scroll_id)
        .max_height(body_size.y)
        .auto_shrink([false, false])
        .show(&mut body_ui, |ui| match state.right_tab {
            NewsRightTab::XPosts => {
                render_social_posts_body(
                    ui,
                    theme,
                    &state.search,
                    social_posts,
                    social_media,
                    social_syncing,
                    social_error,
                    actions,
                );
            }
            NewsRightTab::Context => {
                render_context_panel_body(ui, theme, state, items, active_symbol, actions);
            }
        });

    ui.painter().rect_stroke(
        panel_rect,
        CornerRadius::same(2),
        Stroke::new(1.0, theme.line()),
        egui::StrokeKind::Inside,
    );
}

#[allow(clippy::too_many_arguments)]
fn render_social_posts_body(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    search: &str,
    posts: &[SocialPostItem],
    social_media: &mut NewsThumbCache,
    social_syncing: bool,
    social_error: Option<&str>,
    actions: &mut Vec<NewsViewAction>,
) {
    let filtered: Vec<&SocialPostItem> = posts
        .iter()
        .filter(|post| social_post_matches_query(post, search))
        .collect();

    if filtered.is_empty() {
        Frame::NONE.inner_margin(Margin::same(14)).show(ui, |ui| {
            let w = ui.available_width().max(100.0);
            ui.set_width(w);
            ui.set_max_width(w);
            ui.spacing_mut().item_spacing.y = 8.0;
            if social_syncing && posts.is_empty() {
                ui.label(
                    RichText::new("Loading X / Twitter posts…")
                        .size(11.0)
                        .color(theme.muted()),
                );
            } else if let Some(err) = social_error.filter(|_| posts.is_empty()) {
                render_notice(
                    ui,
                    theme,
                    theme.warn(),
                    &format!("X feed unavailable: {err}"),
                );
                if ui.add(news_btn(theme, "RETRY X", false)).clicked() {
                    actions.push(NewsViewAction::SyncSocial);
                }
            } else {
                let msg = if posts.is_empty() {
                    "No X posts available yet. Click SYNC WIRE to refresh."
                } else {
                    "No X posts match your search."
                };
                ui.label(RichText::new(msg).size(11.0).color(theme.muted()));
            }
        });
        return;
    }

    ui.spacing_mut().item_spacing.y = 0.0;
    if let Some(err) = social_error {
        Frame::NONE.inner_margin(Margin::symmetric(10, 6)).show(ui, |ui| {
            render_notice(ui, theme, theme.warn(), &format!("X sync error: {err}"));
        });
    }

    for (idx, post) in filtered.iter().enumerate() {
        Frame::NONE
            .fill(Color32::TRANSPARENT)
            .inner_margin(Margin::symmetric(10, 8))
            .show(ui, |ui| {
                let card_w = ui.available_width().max(120.0);
                ui.set_width(card_w);
                ui.set_max_width(card_w);
                ui.spacing_mut().item_spacing.y = 4.0;

                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.label(
                        RichText::new(&post.author_display_name)
                            .size(10.5)
                            .strong()
                            .color(theme.text()),
                    );
                    if !post.author_username.is_empty() {
                        ui.label(
                            RichText::new(format!("@{}", post.author_username))
                                .size(9.5)
                                .monospace()
                                .color(theme.accent()),
                        );
                    }
                    if let Some(sent) = post.sentiment.as_deref() {
                        if !sent.trim().is_empty() {
                            outline_tag(
                                ui,
                                &sent.trim().to_ascii_uppercase(),
                                sentiment_color(theme, sent),
                            );
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let ts_lbl = if post.created_at.is_some() {
                            format_news_timestamp(post.created_at)
                        } else {
                            post.created_at_raw
                                .as_deref()
                                .unwrap_or("—")
                                .to_string()
                        };
                        ui.label(
                            RichText::new(ts_lbl)
                                .size(9.0)
                                .monospace()
                                .color(theme.muted()),
                        );
                    });
                });

                let body_txt = if post.text.trim().is_empty() {
                    "Post text unavailable"
                } else {
                    post.text.as_str()
                };
                ui.label(RichText::new(body_txt).size(11.0).color(theme.text()));

                if let Some(media_url) = render_social_media_gallery(
                    ui,
                    theme,
                    &post.media_urls,
                    social_media,
                    card_w,
                    240.0,
                ) {
                    let index = post
                        .media_urls
                        .iter()
                        .position(|u| u == &media_url)
                        .unwrap_or(0);
                    let author = if post.author_username.is_empty() {
                        post.author_display_name.clone()
                    } else {
                        format!("{} (@{})", post.author_display_name, post.author_username)
                    };
                    actions.push(NewsViewAction::OpenMediaLightbox {
                        urls: post.media_urls.clone(),
                        index,
                        author,
                        caption: post.text.clone(),
                        post_url: post.url.clone(),
                    });
                }

                if let Some(url) = &post.url {
                    ui.horizontal(|ui| {
                        if ui
                            .add(news_btn(theme, "VIEW ON X ↗", false))
                            .on_hover_text("Open original post on X")
                            .clicked()
                        {
                            actions.push(NewsViewAction::OpenExternalUrl(url.clone()));
                        }
                    });
                }
            });

        if idx + 1 < filtered.len() {
            let (sep, _) = ui.allocate_exact_size(
                vec2(ui.available_width().max(1.0), 1.0),
                Sense::hover(),
            );
            ui.painter().rect_filled(sep, 0.0, theme.line_2());
        }
    }
}

fn render_context_panel_body(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    state: &mut NewsViewState,
    items: &[NewsWireItem],
    active_symbol: &str,
    actions: &mut Vec<NewsViewAction>,
) {
    Frame::NONE.inner_margin(Margin::same(10)).show(ui, |ui| {
                let ctx_w = ui.available_width().max(120.0);
                ui.set_width(ctx_w);
                ui.set_max_width(ctx_w);
                ui.spacing_mut().item_spacing.y = 8.0;

                // Real sentiment distribution from loaded wire
                let mut bull = 0usize;
                let mut bear = 0usize;
                let mut neutral = 0usize;
                let mut source_counts: BTreeMap<String, usize> = BTreeMap::new();
                for it in items {
                    if !it.source.trim().is_empty() {
                        *source_counts.entry(it.source.trim().to_string()).or_default() += 1;
                    }
                    let s = it
                        .sentiment
                        .as_deref()
                        .unwrap_or("")
                        .trim()
                        .to_ascii_lowercase();
                    if s.contains("bull") || s.contains("pos") {
                        bull += 1;
                    } else if s.contains("bear") || s.contains("neg") {
                        bear += 1;
                    } else {
                        neutral += 1;
                    }
                }

                ui.label(
                    RichText::new("SENTIMENT BREAKDOWN")
                        .size(10.0)
                        .strong()
                        .monospace()
                        .color(theme.muted()),
                );
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("BULL {bull}"))
                            .size(10.5)
                            .strong()
                            .monospace()
                            .color(theme.up()),
                    );
                    ui.label(
                        RichText::new(format!("NEUT {neutral}"))
                            .size(10.5)
                            .monospace()
                            .color(theme.text_2()),
                    );
                    ui.label(
                        RichText::new(format!("BEAR {bear}"))
                            .size(10.5)
                            .strong()
                            .monospace()
                            .color(theme.down()),
                    );
                });
                let total = (bull + neutral + bear).max(1) as f32;
                let bar_w = ui.available_width().max(40.0);
                let (bar_rect, _) = ui.allocate_exact_size(vec2(bar_w, 5.0), Sense::hover());
                let bull_w = (bull as f32 / total) * bar_w;
                let neut_w = (neutral as f32 / total) * bar_w;
                ui.painter().rect_filled(
                    Rect::from_min_size(bar_rect.min, vec2(bull_w, 5.0)),
                    CornerRadius::ZERO,
                    theme.up(),
                );
                ui.painter().rect_filled(
                    Rect::from_min_size(
                        Pos2::new(bar_rect.min.x + bull_w, bar_rect.min.y),
                        vec2(neut_w, 5.0),
                    ),
                    CornerRadius::ZERO,
                    theme.line(),
                );
                ui.painter().rect_filled(
                    Rect::from_min_size(
                        Pos2::new(bar_rect.min.x + bull_w + neut_w, bar_rect.min.y),
                        vec2((bar_w - bull_w - neut_w).max(0.0), 5.0),
                    ),
                    CornerRadius::ZERO,
                    theme.down(),
                );

                ui.separator();

                // Symbol focus headlines
                let sym = active_symbol.trim();
                ui.label(
                    RichText::new(format!("{} CONTEXT", sym.to_ascii_uppercase()))
                        .size(10.0)
                        .strong()
                        .monospace()
                        .color(theme.accent()),
                );
                let sym_hits: Vec<&NewsWireItem> = items
                    .iter()
                    .filter(|it| news_matches_symbol(it, sym))
                    .take(6)
                    .collect();
                if sym_hits.is_empty() {
                    ui.label(
                        RichText::new("No matching symbol headlines in current batch.")
                            .size(10.0)
                            .color(theme.muted()),
                    );
                } else {
                    for hit in sym_hits {
                        let resp = Frame::NONE
                            .fill(theme.bg())
                            .stroke(Stroke::new(1.0, theme.line_2()))
                            .corner_radius(CornerRadius::same(2))
                            .inner_margin(Margin::symmetric(7, 5))
                            .show(ui, |ui| {
                                let hit_w = ui.available_width().max(80.0);
                                ui.set_width(hit_w);
                                ui.set_max_width(hit_w);
                                ui.label(
                                    RichText::new(&hit.source)
                                        .size(9.0)
                                        .strong()
                                        .monospace()
                                        .color(theme.accent()),
                                );
                                ui.label(
                                    RichText::new(&hit.title)
                                        .size(10.5)
                                        .color(theme.text()),
                                );
                            })
                            .response
                            .interact(Sense::click());
                        if resp.clicked() {
                            actions.push(NewsViewAction::OpenArticle(hit.clone()));
                        }
                    }
                }

                ui.separator();

                ui.label(
                    RichText::new("PUBLISHERS")
                        .size(10.0)
                        .strong()
                        .monospace()
                        .color(theme.muted()),
                );
                let mut ranked: Vec<(String, usize)> = source_counts.into_iter().collect();
                ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
                for (src, cnt) in ranked.into_iter().take(10) {
                    let selected = state
                        .selected_source
                        .as_deref()
                        .is_some_and(|s| s.eq_ignore_ascii_case(&src));
                    ui.horizontal(|ui| {
                        if ui.add(news_btn(theme, &src, selected)).clicked() {
                            state.selected_source = if selected { None } else { Some(src.clone()) };
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                RichText::new(cnt.to_string())
                                    .size(10.0)
                                    .monospace()
                                    .color(theme.muted()),
                            );
                        });
                    });
                }
            });
}

pub fn render_news_reader_modal(
    ctx: &egui::Context,
    theme: &OrcaTheme,
    reader: &mut NewsReaderState,
    settings: &SettingsViewState,
    thumbs: &mut NewsThumbCache,
    now: Instant,
) -> Vec<NewsReaderAction> {
    let mut actions = Vec::new();
    let screen = ctx.viewport_rect();

    // Backdrop Scrim
    egui::Area::new(egui::Id::unique("news_reader_backdrop"))
        .order(Order::Middle)
        .fade_in(false)
        .default_size(screen.size())
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            crate::shell::consume_scroll_if_hovered(ui, rect);
            ui.painter()
                .rect_filled(rect, CornerRadius::ZERO, Color32::from_black_alpha(165));
            if resp.clicked() {
                actions.push(NewsReaderAction::Close);
            }
        });

    let modal_w = (screen.width() - 48.0).clamp(320.0, 860.0);
    let modal_h = (screen.height() - 48.0).clamp(300.0, 760.0);
    let modal_pos = Pos2::new(
        screen.center().x - modal_w * 0.5,
        screen.center().y - modal_h * 0.5,
    );

    let orig_paragraphs = reader.paragraphs();
    let read_mins = estimate_read_minutes(&orig_paragraphs);
    let eff_target = effective_news_target_lang(
        &settings.news_locale.locale_pref,
        settings.detected_locale.as_ref(),
    );
    let active_tr_owned = if reader.show_translated {
        reader.active_translation().cloned()
    } else {
        None
    };
    let active_tr = active_tr_owned.as_ref();

    egui::Area::new(egui::Id::unique("news_reader_modal_box"))
        .order(Order::Foreground)
        .fade_in(false)
        .default_size(vec2(modal_w, modal_h))
        .fixed_pos(modal_pos)
        .show(ctx, |ui| {
            ui.set_min_size(vec2(modal_w, modal_h));
            ui.set_max_size(vec2(modal_w, modal_h));
            Frame::NONE
                .fill(theme.panel())
                .stroke(Stroke::new(1.0, theme.accent_dim()))
                .corner_radius(CornerRadius::same(2))
                .show(ui, |ui| {
                    let inner_size = vec2((modal_w - 2.0).max(100.0), (modal_h - 2.0).max(100.0));
                    ui.set_min_size(inner_size);
                    ui.set_max_size(inner_size);
                    ui.spacing_mut().item_spacing.y = 0.0;

                    // Header bar
                    Frame::NONE
                        .fill(theme.bar_2())
                        .stroke(Stroke::new(1.0, theme.line()))
                        .inner_margin(Margin::symmetric(10, 6))
                        .show(ui, |ui| {
                            let w = ui.available_width().max(1.0);
                            ui.set_width(w);
                            ui.set_max_width(w);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                render_code_badge(ui, theme, "READER", 20.0, theme.accent());
                                ui.label(
                                    RichText::new(reader.article.source.to_ascii_uppercase())
                                        .size(10.5)
                                        .strong()
                                        .monospace()
                                        .color(theme.accent()),
                                );
                                ui.label(
                                    RichText::new(format!(
                                        "{} · ~{} min read",
                                        format_news_timestamp(reader.article.published_at),
                                        read_mins
                                    ))
                                    .size(10.0)
                                    .monospace()
                                    .color(theme.muted()),
                                );
                                if is_high_impact_news(&reader.article) {
                                    outline_tag(ui, "HIGH IMPACT", theme.warn());
                                }

                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.spacing_mut().item_spacing.x = 5.0;
                                    if ui.add(news_btn(theme, "ESC ✕", false)).clicked() {
                                        actions.push(NewsReaderAction::Close);
                                    }
                                    if !reader.article.url.trim().is_empty() {
                                        if ui
                                            .add(news_btn(theme, "OPEN SOURCE ↗", false))
                                            .clicked()
                                        {
                                            actions.push(NewsReaderAction::OpenExternalUrl(
                                                reader.article.url.clone(),
                                            ));
                                        }
                                        let copied =
                                            reader.copied_until.is_some_and(|t| now < t);
                                        if ui
                                            .add(news_btn(
                                                theme,
                                                if copied { "COPIED" } else { "COPY URL" },
                                                copied,
                                            ))
                                            .clicked()
                                        {
                                            ui.ctx().copy_text(reader.article.url.clone());
                                            reader.copied_until = Some(
                                                now + std::time::Duration::from_secs(2),
                                            );
                                        }
                                    }
                                });
                            });
                        });

                    // Mode & Translation Control Strip
                    Frame::NONE
                        .fill(theme.bar())
                        .stroke(Stroke::new(1.0, theme.line()))
                        .inner_margin(Margin::symmetric(10, 6))
                        .show(ui, |ui| {
                            let w = ui.available_width().max(1.0);
                            ui.set_width(w);
                            ui.set_max_width(w);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
                                let mode_idx = Some(match reader.mode {
                                    ReaderMode::Full => 0,
                                    ReaderMode::Summary => 1,
                                });
                                if let Some(idx) = news_seg_group(
                                    ui,
                                    theme,
                                    &["FULL ARTICLE", "SUMMARY"],
                                    mode_idx,
                                ) {
                                    reader.mode = if idx == 0 {
                                        ReaderMode::Full
                                    } else {
                                        ReaderMode::Summary
                                    };
                                }

                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    let mut auto_tr = settings.news_locale.auto_translate;
                                    if ui
                                        .checkbox(&mut auto_tr, "Auto")
                                        .on_hover_text("Automatically translate when opening articles")
                                        .changed()
                                    {
                                        actions.push(NewsReaderAction::ToggleAutoTranslate(auto_tr));
                                    }

                                    let ip_lbl = if settings.detecting_ip {
                                        "IP…".to_string()
                                    } else {
                                        settings
                                            .detected_locale
                                            .as_ref()
                                            .map(|l| l.country_code.clone())
                                            .unwrap_or_else(|| "IP".to_string())
                                    };
                                    if ui
                                        .add_enabled(
                                            !settings.detecting_ip,
                                            news_btn(theme, &ip_lbl, false),
                                        )
                                        .on_hover_text("Detect region & target language by IP")
                                        .clicked()
                                    {
                                        actions.push(NewsReaderAction::DetectIpLocale);
                                    }

                                    let auto_desc = match settings.detected_locale.as_ref() {
                                        Some(loc) => format!(
                                            "Auto ({} · {})",
                                            loc.country_code, loc.language_name
                                        ),
                                        None => "Auto by IP (en)".to_string(),
                                    };
                                    let cur_lang_lbl = if settings.news_locale.locale_pref == "auto" {
                                        auto_desc.as_str()
                                    } else {
                                        news_language_label(&settings.news_locale.locale_pref)
                                    };
                                    egui::ComboBox::from_id_salt("news_reader_lang_combo")
                                        .selected_text(RichText::new(cur_lang_lbl).size(10.0).monospace())
                                        .width(155.0)
                                        .show_ui(ui, |ui| {
                                            if ui
                                                .selectable_label(
                                                    settings.news_locale.locale_pref == "auto",
                                                    &auto_desc,
                                                )
                                                .clicked()
                                            {
                                                actions.push(NewsReaderAction::ChangeLocalePref(
                                                    "auto".to_string(),
                                                ));
                                            }
                                            for (code, name) in SUPPORTED_NEWS_LANGUAGES.iter().skip(1) {
                                                if ui
                                                    .selectable_label(
                                                        settings.news_locale.locale_pref == *code,
                                                        *name,
                                                    )
                                                    .clicked()
                                                {
                                                    actions.push(
                                                        NewsReaderAction::ChangeLocalePref(
                                                            (*code).to_string(),
                                                        ),
                                                    );
                                                }
                                            }
                                        });

                                    let tr_btn_lbl = if reader.translating {
                                        "TRANSLATING…".to_string()
                                    } else if active_tr.is_some() {
                                        match active_tr.and_then(|t| t.detected_source_lang.as_deref()) {
                                            Some(src) => format!("ORIGINAL ({})", src.to_ascii_uppercase()),
                                            None => "SHOW ORIGINAL".to_string(),
                                        }
                                    } else {
                                        format!("TRANSLATE → {}", eff_target.to_ascii_uppercase())
                                    };
                                    if ui
                                        .add_enabled(
                                            !reader.translating && !reader.resolving,
                                            news_btn(theme, &tr_btn_lbl, active_tr.is_some()),
                                        )
                                        .clicked()
                                    {
                                        if active_tr.is_some() {
                                            reader.show_translated = false;
                                        } else if reader.translations.contains_key(&eff_target) {
                                            reader.active_target_lang = Some(eff_target.clone());
                                            reader.show_translated = true;
                                            reader.translation_error = None;
                                        } else {
                                            actions.push(NewsReaderAction::RequestTranslate {
                                                article_id: reader.article.id.clone(),
                                                target_lang: eff_target.clone(),
                                                title: reader.article.title.clone(),
                                                body: orig_paragraphs.join("\n\n"),
                                            });
                                        }
                                    }
                                });
                            });
                        });

                    // Article Prose Scroll Body
                    egui::ScrollArea::vertical()
                        .id_salt("news_reader_body_scroll")
                        .max_height(ui.available_height().max(80.0))
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            Frame::NONE
                                .inner_margin(Margin::symmetric(20, 14))
                                .show(ui, |ui| {
                                    let w = ui.available_width().max(1.0);
                                    ui.set_width(w);
                                    ui.set_max_width(w);
                                    ui.spacing_mut().item_spacing.y = 10.0;

                                    if let Some(media) = reader.article.media_url.as_deref() {
                                        if let Some(tex) = thumbs.texture_for(media) {
                                            let w = ui.available_width().min(360.0);
                                            let h = (w * 0.52).clamp(120.0, 210.0);
                                            draw_news_card_thumb(
                                                ui,
                                                theme,
                                                Some(tex),
                                                &reader.article.source,
                                                vec2(w, h),
                                            );
                                        }
                                    }

                                    let disp_title = active_tr
                                        .map(|t| t.title.as_str())
                                        .filter(|s| !s.trim().is_empty())
                                        .unwrap_or(&reader.article.title);
                                    ui.label(
                                        RichText::new(disp_title)
                                            .size(17.5)
                                            .strong()
                                            .color(theme.text()),
                                    );
                                    if let Some(tr) = active_tr {
                                        if tr.title.trim() != reader.article.title.trim() {
                                            ui.label(
                                                RichText::new(format!(
                                                    "Original: {}",
                                                    reader.article.title
                                                ))
                                                .size(11.0)
                                                .italics()
                                                .color(theme.muted()),
                                            );
                                        }
                                    }

                                    // Sentiment & clickable symbol chips
                                    if reader.article.sentiment.is_some()
                                        || !reader.article.symbols.is_empty()
                                    {
                                        ui.horizontal_wrapped(|ui| {
                                            ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                                            if let Some(sent) = reader.article.sentiment.as_deref() {
                                                if !sent.trim().is_empty() {
                                                    outline_tag(
                                                        ui,
                                                        &sent.trim().to_ascii_uppercase(),
                                                        sentiment_color(theme, sent),
                                                    );
                                                }
                                            }
                                            for sym in &reader.article.symbols {
                                                if ui
                                                    .add(news_btn(theme, sym, false))
                                                    .on_hover_text(format!("Focus {sym}"))
                                                    .clicked()
                                                {
                                                    actions.push(NewsReaderAction::SelectSymbol(
                                                        sym.clone(),
                                                    ));
                                                }
                                            }
                                        });
                                    }

                                    // Status notices
                                    if let Some(err) = &reader.translation_error {
                                        render_notice(
                                            ui,
                                            theme,
                                            theme.warn(),
                                            &format!("Translation unavailable: {err}"),
                                        );
                                    }
                                    if let Some(tr) = active_tr {
                                        let src = tr
                                            .detected_source_lang
                                            .as_deref()
                                            .map(|s| format!(" from {}", s.to_ascii_uppercase()))
                                            .unwrap_or_default();
                                        let prov = tr
                                            .provider
                                            .as_deref()
                                            .map(|p| format!(" · {p}"))
                                            .unwrap_or_default();
                                        render_notice(
                                            ui,
                                            theme,
                                            theme.accent(),
                                            &format!(
                                                "Translated to {}{}{}",
                                                news_language_label(&eff_target),
                                                src,
                                                prov
                                            ),
                                        );
                                    }
                                    if reader.resolving {
                                        render_notice(
                                            ui,
                                            theme,
                                            theme.tokens().badge_spot_fg,
                                            "Fetching full publisher article body…",
                                        );
                                    } else if let Some(fetched) = &reader.fetched {
                                        if fetched.blocked {
                                            let reason = fetched
                                                .reason
                                                .as_deref()
                                                .unwrap_or("Publisher restricted automated reading.");
                                            render_notice(ui, theme, theme.warn(), reason);
                                        }
                                    } else if let Some(err) = &reader.fetch_error {
                                        render_notice(
                                            ui,
                                            theme,
                                            theme.warn(),
                                            &format!("Could not fetch full article: {err}"),
                                        );
                                    }

                                    let disp_paragraphs = active_tr
                                        .map(|t| t.paragraphs.as_slice())
                                        .filter(|p| !p.is_empty())
                                        .unwrap_or(&orig_paragraphs);
                                    let points = extract_key_takeaways(disp_paragraphs);

                                    match reader.mode {
                                        ReaderMode::Summary => {
                                            Frame::NONE
                                                .fill(theme.bg())
                                                .stroke(Stroke::new(1.0, theme.line()))
                                                .corner_radius(CornerRadius::same(2))
                                                .inner_margin(Margin::same(12))
                                                .show(ui, |ui| {
                                                    let w = ui.available_width().max(1.0);
                                                    ui.set_width(w);
                                                    ui.set_max_width(w);
                                                    ui.spacing_mut().item_spacing.y = 8.0;
                                                    ui.label(
                                                        RichText::new("EXECUTIVE SUMMARY")
                                                            .size(10.5)
                                                            .strong()
                                                            .monospace()
                                                            .color(theme.accent()),
                                                    );
                                                    let lead = disp_paragraphs
                                                        .first()
                                                        .map(String::as_str)
                                                        .filter(|s| !s.is_empty())
                                                        .unwrap_or_else(|| {
                                                            reader.article.summary.trim()
                                                        });
                                                    if !lead.is_empty() {
                                                        ui.label(
                                                            RichText::new(lead)
                                                                .size(12.5)
                                                                .color(theme.text()),
                                                        );
                                                    }
                                                    if !points.is_empty() {
                                                        ui.label(
                                                            RichText::new("KEY TAKEAWAYS")
                                                                .size(10.0)
                                                                .strong()
                                                                .monospace()
                                                                .color(theme.muted()),
                                                        );
                                                        for pt in &points {
                                                            ui.label(
                                                                RichText::new(format!("• {pt}"))
                                                                    .size(11.5)
                                                                    .color(theme.text_2()),
                                                            );
                                                        }
                                                    }
                                                    if disp_paragraphs.len() > 1
                                                        && ui
                                                            .add(news_btn(
                                                                theme,
                                                                "READ FULL ARTICLE",
                                                                false,
                                                            ))
                                                            .clicked()
                                                    {
                                                        reader.mode = ReaderMode::Full;
                                                    }
                                                });
                                        }
                                        ReaderMode::Full => {
                                            if !points.is_empty() && disp_paragraphs.len() > 1 {
                                                Frame::NONE
                                                    .fill(theme.bg())
                                                    .stroke(Stroke::new(1.0, theme.line()))
                                                    .corner_radius(CornerRadius::same(2))
                                                    .inner_margin(Margin::same(10))
                                                    .show(ui, |ui| {
                                                        let w = ui.available_width().max(1.0);
                                                        ui.set_width(w);
                                                        ui.set_max_width(w);
                                                        ui.spacing_mut().item_spacing.y = 4.0;
                                                        ui.label(
                                                            RichText::new("KEY POINTS")
                                                                .size(10.0)
                                                                .strong()
                                                                .monospace()
                                                                .color(theme.accent()),
                                                        );
                                                        for pt in &points {
                                                            ui.label(
                                                                RichText::new(format!("• {pt}"))
                                                                    .size(11.0)
                                                                    .color(theme.text_2()),
                                                            );
                                                        }
                                                    });
                                            }
                                            if disp_paragraphs.is_empty() {
                                                let fallback = if reader.article.summary.trim().is_empty() {
                                                    "Full text is not available for this wire alert."
                                                } else {
                                                    reader.article.summary.trim()
                                                };
                                                ui.label(
                                                    RichText::new(fallback)
                                                        .size(12.5)
                                                        .color(theme.text()),
                                                );
                                            } else {
                                                for para in disp_paragraphs {
                                                    ui.label(
                                                        RichText::new(para)
                                                            .size(12.5)
                                                            .color(theme.text()),
                                                    );
                                                }
                                            }
                                        }
                                    }
                                });
                        });
                });
        });

    actions
}

fn render_notice(ui: &mut egui::Ui, theme: &OrcaTheme, accent: Color32, msg: &str) {
    Frame::NONE
        .fill(theme.bg())
        .stroke(Stroke::new(1.0, accent.gamma_multiply(0.6)))
        .corner_radius(CornerRadius::same(2))
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            let w = ui.available_width().max(1.0);
            ui.set_width(w);
            ui.set_max_width(w);
            ui.label(RichText::new(msg).size(10.5).monospace().color(accent));
        });
}

/// Renders an in-app fullscreen-capable image lightbox for X/Twitter post media.
pub(crate) fn render_social_lightbox_modal(
    ctx: &egui::Context,
    theme: &OrcaTheme,
    state: &mut SocialLightboxState,
    social_media: &mut NewsThumbCache,
) -> Option<SocialLightboxAction> {
    if state.urls.is_empty() {
        return Some(SocialLightboxAction::Close);
    }
    state.index = state.index.min(state.urls.len().saturating_sub(1));

    if state.urls.len() > 1 {
        let (prev_key, next_key) = ctx.input(|i| {
            (
                i.key_pressed(egui::Key::ArrowLeft),
                i.key_pressed(egui::Key::ArrowRight),
            )
        });
        if prev_key {
            state.index = (state.index + state.urls.len() - 1) % state.urls.len();
        } else if next_key {
            state.index = (state.index + 1) % state.urls.len();
        }
    }

    let mut action = None;
    let viewport = ctx.viewport_rect();
    let card_w = (viewport.width() * 0.86).clamp(320.0, 980.0);
    let card_h = (viewport.height() * 0.84).clamp(280.0, 740.0);

    egui::Area::new(egui::Id::unique("orca_social_lightbox_backdrop"))
        .order(Order::Middle)
        .fixed_pos(viewport.min)
        .show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(viewport.size(), Sense::click());
            ui.painter()
                .rect_filled(rect, CornerRadius::ZERO, Color32::from_black_alpha(195));
            if resp.clicked() {
                action = Some(SocialLightboxAction::Close);
            }
        });

    egui::Area::new(egui::Id::unique("orca_social_lightbox_card"))
        .order(Order::Foreground)
        .default_size(vec2(card_w, card_h))
        .anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .show(ctx, |ui| {
            Frame::NONE
                .fill(theme.panel())
                .stroke(Stroke::new(1.0, theme.line()))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(16, 14))
                .show(ui, |ui| {
                    ui.set_min_size(vec2(card_w, card_h));
                    ui.set_max_size(vec2(card_w, card_h));
                    let inner_w = card_w - 32.0;

                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(&state.author)
                                .size(12.5)
                                .strong()
                                .color(theme.text()),
                        );
                        if state.urls.len() > 1 {
                            ui.label(
                                RichText::new(format!("{} / {}", state.index + 1, state.urls.len()))
                                    .size(11.0)
                                    .monospace()
                                    .color(theme.muted()),
                            );
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add(
                                    Button::new(RichText::new("✕").size(12.5).color(theme.muted()))
                                        .fill(Color32::TRANSPARENT)
                                        .stroke(Stroke::NONE)
                                        .min_size(vec2(24.0, 24.0)),
                                )
                                .on_hover_text("Close (Esc)")
                                .clicked()
                            {
                                action = Some(SocialLightboxAction::Close);
                            }

                            let ext_url = state
                                .post_url
                                .clone()
                                .unwrap_or_else(|| state.urls[state.index].clone());
                            if ui
                                .add(news_btn(theme, "Open ↗", false))
                                .on_hover_text("Open in browser")
                                .clicked()
                            {
                                action = Some(SocialLightboxAction::OpenExternalUrl(ext_url));
                            }

                            if state.urls.len() > 1 {
                                if ui.add(news_btn(theme, "▶", false)).clicked() {
                                    state.index = (state.index + 1) % state.urls.len();
                                }
                                if ui.add(news_btn(theme, "◀", false)).clicked() {
                                    state.index =
                                        (state.index + state.urls.len() - 1) % state.urls.len();
                                }
                            }
                        });
                    });

                    ui.add_space(10.0);
                    let active_url = state.urls[state.index].as_str();
                    let caption_clean = state.caption.trim();
                    let has_caption = !caption_clean.is_empty();
                    let img_area_h = (card_h - if has_caption { 116.0 } else { 70.0 }).max(140.0);
                    let (canvas_rect, _) =
                        ui.allocate_exact_size(vec2(inner_w, img_area_h), Sense::hover());
                    ui.painter()
                        .rect_filled(canvas_rect, CornerRadius::same(4), theme.bg());
                    ui.painter().rect_stroke(
                        canvas_rect,
                        CornerRadius::same(4),
                        Stroke::new(1.0, theme.line_2()),
                        egui::StrokeKind::Inside,
                    );

                    if let Some(tex) = social_media.texture_for(active_url) {
                        let ts = tex.size_vec2();
                        let inner = canvas_rect.shrink(6.0);
                        let iw = inner.width().max(1.0);
                        let ih = inner.height().max(1.0);
                        let scale = (iw / ts.x.max(1.0)).min(ih / ts.y.max(1.0)).min(2.0);
                        let fit_size = vec2(
                            (ts.x * scale).clamp(1.0, iw),
                            (ts.y * scale).clamp(1.0, ih),
                        );
                        let img_rect = Rect::from_center_size(inner.center(), fit_size);
                        ui.painter().image(
                            tex.id(),
                            img_rect,
                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    } else {
                        let msg = if social_media.is_failed(active_url) {
                            "Image preview unavailable — click Open ↗ to view in browser"
                        } else {
                            "Loading image…"
                        };
                        ui.painter().text(
                            canvas_rect.center(),
                            egui::Align2::CENTER_CENTER,
                            msg,
                            egui::FontId::monospace(11.0),
                            theme.muted(),
                        );
                    }

                    if has_caption {
                        ui.add_space(10.0);
                        let truncated: String = if caption_clean.chars().count() > 220 {
                            let prefix: String = caption_clean.chars().take(217).collect();
                            format!("{prefix}…")
                        } else {
                            caption_clean.to_string()
                        };
                        ui.label(RichText::new(truncated).size(11.5).color(theme.text_2()));
                    }
                });
        });

    action
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_item(id: &str, title: &str, source: &str, impact: Option<&str>, content: &str) -> NewsWireItem {
        NewsWireItem {
            id: id.to_string(),
            title: title.to_string(),
            source: source.to_string(),
            url: format!("https://example.com/{id}"),
            media_url: None,
            published_at: Some(1_700_000_000),
            impact: impact.map(str::to_string),
            sentiment: Some("Bullish".to_string()),
            summary: "Short market summary.".to_string(),
            content: content.to_string(),
            symbols: vec!["BTCUSDT".to_string()],
            category: Some("Crypto".to_string()),
        }
    }

    #[test]
    fn filter_news_view_respects_source_impact_and_fulltext() {
        let long_body = "Bitcoin institutional ETF inflows accelerated across global venues as spot liquidity deepened significantly through New York trading hours. Market makers reported tighter spreads and stronger resting depth near structural support zones.".repeat(2);
        let items = vec![
            sample_item("1", "BTC surges past key level", "Reuters", Some("High"), &long_body),
            sample_item("2", "ETH validator queue steady", "CoinDesk", Some("Low"), "Brief wire."),
        ];

        let mut st = NewsViewState::default();
        assert_eq!(filter_news_view_items(&items, &st, "BTCUSDT").len(), 2);

        st.selected_source = Some("Reuters".to_string());
        assert_eq!(filter_news_view_items(&items, &st, "BTCUSDT").len(), 1);

        st.selected_source = None;
        st.quick_filter = NewsQuickFilter::HighImpact;
        assert_eq!(filter_news_view_items(&items, &st, "BTCUSDT")[0].id, "1");

        st.quick_filter = NewsQuickFilter::FullText;
        assert_eq!(filter_news_view_items(&items, &st, "BTCUSDT")[0].id, "1");

        st.quick_filter = NewsQuickFilter::All;
        st.symbol_only = true;
        assert_eq!(filter_news_view_items(&items, &st, "ETHUSDT").len(), 1);
    }

    #[test]
    fn paragraphs_takeaways_and_read_time_work() {
        let body = "First paragraph with important institutional desk commentary on liquidity conditions and treasury yields moving higher.\n\nSecond paragraph explaining how macro flows reacted across spot equity futures during the opening bell.";
        let item = sample_item("p1", "Macro headline", "Bloomberg", Some("High"), body);
        let paras = extract_article_paragraphs(&item, None);
        assert_eq!(paras.len(), 2);
        assert!(estimate_read_minutes(&paras) >= 1);
        assert!(!extract_key_takeaways(&paras).is_empty());
    }

    fn sample_social_post() -> SocialPostItem {
        SocialPostItem {
            id: "x-1".to_string(),
            platform: "x".to_string(),
            author_display_name: "Watcher Guru".to_string(),
            author_username: "WatcherGuru".to_string(),
            text: "Bitcoin institutional flows accelerate".to_string(),
            url: Some("https://x.com/watcherguru/status/123".to_string()),
            created_at: Some(1_700_000_000),
            created_at_raw: None,
            media_urls: Vec::new(),
            sentiment: Some("BULLISH".to_string()),
        }
    }

    #[test]
    fn headless_news_view_and_reader_modal_render_cleanly() {
        let items = vec![sample_item(
            "1",
            "Fed holds rates steady while monitoring disinflation trajectory",
            "Reuters",
            Some("High"),
            "Paragraph one text for testing.\n\nParagraph two text for testing.",
        )];
        let posts = vec![sample_social_post()];
        let theme = OrcaTheme::default();
        let settings = SettingsViewState::default();
        let mut thumbs = NewsThumbCache::new();
        let mut social_media = NewsThumbCache::with_prefix("social-media", 64, 6);
        let mut state = NewsViewState::default();

        let ctx = egui::Context::default();
        for width in [1280.0_f32, 800.0_f32] {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 760.0),
                )),
                ..Default::default()
            };
            ctx.run_ui(input, |ui| {
                let _ = render_news_view(
                    ui,
                    &theme,
                    &mut state,
                    &settings,
                    &items,
                    &posts,
                    &mut thumbs,
                    &mut social_media,
                    "BTCUSDT",
                    false,
                    false,
                    None,
                );
            })
            .drop_without_applying_deltas();
        }

        let mut reader = NewsReaderState::new(items[0].clone());
        reader.translations.insert(
            "id".to_string(),
            CachedTranslation {
                title: "The Fed menahan suku bunga tetap stabil".to_string(),
                paragraphs: vec!["Paragraf satu terjemahan.".to_string()],
                detected_source_lang: Some("en".to_string()),
                provider: Some("google".to_string()),
            },
        );
        reader.active_target_lang = Some("id".to_string());
        reader.show_translated = true;

        let modal_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 820.0),
            )),
            ..Default::default()
        };
        ctx.run_ui(modal_input, |ui| {
            let _ = render_news_reader_modal(
                ui.ctx(),
                &theme,
                &mut reader,
                &settings,
                &mut thumbs,
                Instant::now(),
            );
        })
        .drop_without_applying_deltas();
    }

    fn push_shape_texts(shape: &egui::epaint::Shape, out: &mut Vec<(String, Rect)>) {
        match shape {
            egui::epaint::Shape::Vec(list) => {
                for child in list {
                    push_shape_texts(child, out);
                }
            }
            egui::epaint::Shape::Text(t) => {
                out.push((t.galley.text().to_string(), t.visual_bounding_rect()));
            }
            _ => {}
        }
    }

    fn collect_text_rects(shapes: &[egui::epaint::ClippedShape]) -> Vec<(String, Rect)> {
        let mut out = Vec::new();
        for clipped in shapes {
            push_shape_texts(&clipped.shape, &mut out);
        }
        out
    }

    fn find_text_rect(rects: &[(String, Rect)], needle: &str) -> Rect {
        rects
            .iter()
            .find_map(|(txt, r)| txt.contains(needle).then_some(*r))
            .unwrap_or_else(|| panic!("missing painted text containing {needle:?}"))
    }

    #[test]
    fn news_view_layout_stacks_headers_above_bodies_without_horizontal_overflow() {
        let items = vec![sample_item(
            "1",
            "Fed holds rates steady while monitoring disinflation trajectory",
            "Reuters",
            Some("High"),
            "Paragraph one text for testing.\n\nParagraph two text for testing.",
        )];
        let posts = vec![sample_social_post()];
        let theme = OrcaTheme::default();
        let settings = SettingsViewState::default();
        let mut thumbs = NewsThumbCache::new();
        let mut social_media = NewsThumbCache::with_prefix("social-media", 64, 6);
        let mut state = NewsViewState::default();

        for vw in [1440.0_f32, 1280.0_f32, 1024.0_f32, 800.0_f32] {
            state.right_tab = NewsRightTab::XPosts;
            state.narrow_show_x = false;
            let ctx = egui::Context::default();
            let mut inner_w_observed = 0.0_f32;
            let mut texts = Vec::new();
            for _ in 0..2 {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(vw, 800.0),
                    )),
                    ..Default::default()
                };
                let full_output = ctx.run_ui(input, |ui| {
                    egui::CentralPanel::default()
                        .frame(Frame::NONE.inner_margin(Margin::symmetric(10, 6)))
                        .show(ui, |ui| {
                            let _ = render_news_view(
                                ui,
                                &theme,
                                &mut state,
                                &settings,
                                &items,
                                &posts,
                                &mut thumbs,
                                &mut social_media,
                                "BTCUSDT",
                                false,
                                false,
                                None,
                            );
                            inner_w_observed = ui.min_rect().width();
                        });
                });
                texts = collect_text_rects(&full_output.shapes);
                full_output.drop_without_applying_deltas();
            }

            let budget = vw - 20.0;
            assert!(
                inner_w_observed <= budget + 0.5,
                "news horizontal overflow at vw={vw}: inner_w={inner_w_observed}, budget={budget}"
            );

            let wire_hdr = find_text_rect(&texts, "LIVE MARKET WIRE");
            let headline = find_text_rect(&texts, "Fed holds rates steady");
            assert!(
                headline.min.y > wire_hdr.max.y,
                "headline {headline:?} must sit strictly below LIVE MARKET WIRE {wire_hdr:?} at vw={vw}"
            );
            assert!(
                headline.min.x >= 0.0 && headline.max.x <= vw,
                "headline {headline:?} out of viewport [0, {vw}]"
            );

            if vw >= 1024.0 {
                let x_hdr = find_text_rect(&texts, "X / TWITTER FEED");
                let x_handle = find_text_rect(&texts, "@WatcherGuru");
                let x_body = find_text_rect(&texts, "Bitcoin institutional flows accelerate");
                assert!(
                    x_hdr.min.x > wire_hdr.min.x + 300.0,
                    "X header {x_hdr:?} must sit right of wire header {wire_hdr:?} at vw={vw}"
                );
                assert!(
                    x_hdr.max.x <= vw,
                    "X header {x_hdr:?} overflows viewport vw={vw}"
                );
                assert!(
                    x_handle.min.y > x_hdr.max.y && x_body.min.y > x_handle.max.y,
                    "X post body {x_body:?} and handle {x_handle:?} must stack below X header {x_hdr:?} at vw={vw}"
                );
                assert!(
                    x_body.max.x <= vw,
                    "X post body {x_body:?} overflows viewport vw={vw}"
                );
                assert!(
                    headline.max.x < x_hdr.min.x,
                    "headline {headline:?} must stay strictly left of X panel {x_hdr:?} at vw={vw}"
                );
            }
        }

        // Also verify switching desktop right panel to Context renders cleanly with no overflow
        state.right_tab = NewsRightTab::Context;
        let ctx_tab_ctx = egui::Context::default();
        let mut ctx_inner_w = 0.0_f32;
        let mut ctx_texts = Vec::new();
        for _ in 0..2 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1280.0, 800.0),
                )),
                ..Default::default()
            };
            let full_output = ctx_tab_ctx.run_ui(input, |ui| {
                egui::CentralPanel::default()
                    .frame(Frame::NONE.inner_margin(Margin::symmetric(10, 6)))
                    .show(ui, |ui| {
                        let _ = render_news_view(
                            ui,
                            &theme,
                            &mut state,
                            &settings,
                            &items,
                            &posts,
                            &mut thumbs,
                            &mut social_media,
                            "BTCUSDT",
                            false,
                            false,
                            None,
                        );
                        ctx_inner_w = ui.min_rect().width();
                    });
            });
            ctx_texts = collect_text_rects(&full_output.shapes);
            full_output.drop_without_applying_deltas();
        }
        assert!(ctx_inner_w <= 1260.5);
        let wire_hdr = find_text_rect(&ctx_texts, "LIVE MARKET WIRE");
        let ctx_hdr = find_text_rect(&ctx_texts, "WIRE SENTIMENT & PUBLISHERS");
        let sentiment = find_text_rect(&ctx_texts, "SENTIMENT BREAKDOWN");
        assert!(ctx_hdr.min.x > wire_hdr.min.x + 300.0);
        assert!(ctx_hdr.max.x <= 1280.0);
        assert!(sentiment.min.y > ctx_hdr.max.y);

        let mut reader = NewsReaderState::new(items[0].clone());
        reader.translations.insert(
            "id".to_string(),
            CachedTranslation {
                title: "The Fed menahan suku bunga tetap stabil".to_string(),
                paragraphs: vec!["Paragraf satu terjemahan.".to_string()],
                detected_source_lang: Some("en".to_string()),
                provider: Some("google".to_string()),
            },
        );
        reader.active_target_lang = Some("id".to_string());
        reader.show_translated = true;

        let modal_ctx = egui::Context::default();
        let mut modal_texts = Vec::new();
        for _ in 0..2 {
            let modal_input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1280.0, 820.0),
                )),
                ..Default::default()
            };
            let full_output = modal_ctx.run_ui(modal_input, |ui| {
                egui::CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ui, |ui| {
                        let _ = render_news_reader_modal(
                            ui.ctx(),
                            &theme,
                            &mut reader,
                            &settings,
                            &mut thumbs,
                            Instant::now(),
                        );
                    });
            });
            modal_texts = collect_text_rects(&full_output.shapes);
            full_output.drop_without_applying_deltas();
        }
        let reader_hdr = find_text_rect(&modal_texts, "READER");
        let prose = find_text_rect(&modal_texts, "Paragraf satu terjemahan.");
        assert!(
            prose.min.y > reader_hdr.max.y,
            "modal prose {prose:?} must sit below READER header {reader_hdr:?}"
        );
        assert!(
            prose.min.x >= 0.0 && prose.max.x <= 1280.0,
            "modal prose {prose:?} must remain inside viewport"
        );
    }

    #[test]
    fn social_posts_with_media_urls_queue_and_render_without_overflow() {
        let items = vec![sample_item(
            "1",
            "Fed holds rates steady",
            "Reuters",
            None,
            "Paragraph one.",
        )];
        let mut post = sample_social_post();
        post.media_urls = vec!["https://pbs.twimg.com/media/chart1.png".to_string()];
        let posts = vec![post];
        let theme = OrcaTheme::default();
        let settings = SettingsViewState::default();
        let mut thumbs = NewsThumbCache::new();
        let mut social_media = NewsThumbCache::with_prefix("social-media", 64, 6);
        let mut state = NewsViewState::default();
        let ctx = egui::Context::default();

        let mut queued_actions = Vec::new();
        let mut loading_texts = Vec::new();
        for _ in 0..2 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1280.0, 820.0),
                )),
                ..Default::default()
            };
            let full_output = ctx.run_ui(input, |ui| {
                egui::CentralPanel::default()
                    .frame(Frame::NONE.inner_margin(Margin::symmetric(10, 6)))
                    .show(ui, |ui| {
                        queued_actions.extend(render_news_view(
                            ui,
                            &theme,
                            &mut state,
                            &settings,
                            &items,
                            &posts,
                            &mut thumbs,
                            &mut social_media,
                            "BTCUSDT",
                            false,
                            false,
                            None,
                        ));
                    });
            });
            loading_texts = collect_text_rects(&full_output.shapes);
            full_output.drop_without_applying_deltas();
        }
        assert!(queued_actions.contains(&NewsViewAction::FetchSocialMedia(vec![
            "https://pbs.twimg.com/media/chart1.png".to_string()
        ])));
        assert!(social_media.is_in_flight("https://pbs.twimg.com/media/chart1.png"));
        let _loading_rect = find_text_rect(&loading_texts, "Loading image…");

        let img = egui::ColorImage::new([640, 320], vec![egui::Color32::LIGHT_BLUE; 640 * 320]);
        social_media
            .sender()
            .send((
                "https://pbs.twimg.com/media/chart1.png".to_string(),
                Ok(img),
            ))
            .unwrap();
        social_media.poll_uploads(&ctx);

        let mut inner_w = 0.0_f32;
        let ready_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 820.0),
            )),
            ..Default::default()
        };
        let ready_out = ctx.run_ui(ready_input, |ui| {
            egui::CentralPanel::default()
                .frame(Frame::NONE.inner_margin(Margin::symmetric(10, 6)))
                .show(ui, |ui| {
                    let _ = render_news_view(
                        ui,
                        &theme,
                        &mut state,
                        &settings,
                        &items,
                        &posts,
                        &mut thumbs,
                        &mut social_media,
                        "BTCUSDT",
                        false,
                        false,
                        None,
                    );
                    inner_w = ui.min_rect().width();
                });
        });
        let shapes_dbg = format!("{:?}", ready_out.shapes);
        ready_out.drop_without_applying_deltas();
        assert!(inner_w <= 1260.5);
        assert!(shapes_dbg.contains("texture_id"));
    }

    fn shape_contains_fill(shape: &egui::epaint::Shape, target: Color32) -> bool {
        match shape {
            egui::epaint::Shape::Vec(list) => list.iter().any(|s| shape_contains_fill(s, target)),
            egui::epaint::Shape::Rect(r) => r.fill == target,
            _ => false,
        }
    }

    #[test]
    fn news_reader_backdrop_stays_below_modal_and_modal_close_works() {
        let item = sample_item(
            "42",
            "Fed rate path headline",
            "Reuters",
            Some("High"),
            "Paragraph one inside reader body.\n\nParagraph two inside reader body.",
        );
        let theme = OrcaTheme::default();
        let settings = SettingsViewState::default();
        let mut thumbs = NewsThumbCache::new();
        let mut reader = NewsReaderState::new(item);
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(1280.0, 820.0));
        let scrim_color = Color32::from_black_alpha(165);

        let mut frame_time = 0.0_f64;

        // Frame 0: egui::Area runs a sizing pass (Shape::Noop) before painting visibly on Frame 1+.
        frame_time += 0.2;
        ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(frame_time),
                ..Default::default()
            },
            |ui| {
                let _ = render_news_reader_modal(
                    ui.ctx(),
                    &theme,
                    &mut reader,
                    &settings,
                    &mut thumbs,
                    Instant::now(),
                );
            },
        )
        .drop_without_applying_deltas();

        let mut run_modal = |events: Vec<egui::Event>, reader: &mut NewsReaderState| {
            let mut emitted = Vec::new();
            frame_time += 0.2;
            let input = egui::RawInput {
                screen_rect: Some(screen),
                time: Some(frame_time),
                events,
                ..Default::default()
            };
            let out = ctx.run_ui(input, |ui| {
                emitted = render_news_reader_modal(
                    ui.ctx(),
                    &theme,
                    reader,
                    &settings,
                    &mut thumbs,
                    Instant::now(),
                );
            });
            let backdrop_idx = out
                .shapes
                .iter()
                .position(|s| shape_contains_fill(&s.shape, scrim_color));
            let modal_text_idx = out
                .shapes
                .iter()
                .position(|s| format!("{s:?}").contains("Fed rate path headline"));
            let texts = collect_text_rects(&out.shapes);
            out.drop_without_applying_deltas();
            let b = backdrop_idx.expect("backdrop scrim shape missing");
            let m = modal_text_idx.expect("modal headline shape missing");
            let close_rect = find_text_rect(&texts, "ESC");
            (emitted, b, m, close_rect)
        };

        // Warmup layout pass
        let (acts0, b0, m0, _) = run_modal(vec![], &mut reader);
        assert!(acts0.is_empty());
        assert!(b0 < m0, "backdrop ({b0}) must render strictly beneath modal ({m0})");

        // Click inside modal body -> should NOT close and backdrop must still stay behind modal.
        let body_pt = Pos2::new(640.0, 420.0);
        let _ = run_modal(vec![egui::Event::PointerMoved(body_pt)], &mut reader);
        let _ = run_modal(
            vec![
                egui::Event::PointerMoved(body_pt),
                egui::Event::PointerButton {
                    pos: body_pt,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            &mut reader,
        );
        let (acts_body, b1, m1, close_rect) = run_modal(
            vec![
                egui::Event::PointerMoved(body_pt),
                egui::Event::PointerButton {
                    pos: body_pt,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            &mut reader,
        );
        assert!(acts_body.is_empty(), "clicking modal body must not emit Close: {acts_body:?}");
        assert!(
            b1 < m1,
            "after clicking modal, backdrop ({b1}) must stay beneath modal ({m1})"
        );

        // Click ESC close button inside modal -> emits Close.
        let esc_pt = close_rect.center();
        let _ = run_modal(
            vec![
                egui::Event::PointerMoved(esc_pt),
                egui::Event::PointerButton {
                    pos: esc_pt,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            &mut reader,
        );
        let (acts_close, _, _, _) = run_modal(
            vec![
                egui::Event::PointerMoved(esc_pt),
                egui::Event::PointerButton {
                    pos: esc_pt,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            &mut reader,
        );
        assert!(acts_close.contains(&NewsReaderAction::Close));
    }
}
