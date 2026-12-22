use egui::{
    vec2, CornerRadius, Frame, Id, Margin, Popup, PopupCloseBehavior, Rect, RectAlign, RichText,
    ScrollArea, Sense, Stroke, Ui, Vec2,
};
use egui_charts::{
    config::{CursorType, DrawingToolType, KeyboardAction},
    drawings::{rendering::ChartView, Drawing},
    icons::{icons as embedded_icons, Icon},
    ui::drawing_toolbar::{
        data, icons as tool_icons, DrawingToolShortcuts, DrawingToolbar, DrawingToolbarAction,
        MagnetType,
    },
    widget::ShortcutMap,
};

use crate::theme::OrcaTheme;
use crate::views::alpha::workspace;

const RAIL_BTN_SIZE: Vec2 = vec2(28.0, 26.0);
const RAIL_ICON_SIZE: f32 = 16.0;
const FLYOUT_GAP: f32 = 4.0;
const FLYOUT_ROW_HEIGHT: f32 = 24.0;
const GLYPH_CELL_SIZE: f32 = 34.0;
const GLYPH_COLUMNS: usize = 7;

const PRIMARY_CATEGORIES: [&str; 7] = [
    "Lines",
    "Fibonacci",
    "Patterns",
    "Projection",
    "Brushes/Shapes",
    "Text/Annotations",
    "Icons/Emojis",
];

const GLYPH_STICKERS: &[(&str, &str)] = &[
    ("sticker:bull", "Bull"),
    ("sticker:bear", "Bear"),
    ("sticker:rocket", "Rocket"),
    ("sticker:idea", "Idea"),
];

/// Verified Unicode emoji catalog rendered with Noto Color Emoji via `egui-charts/color-emoji`.
const GLYPH_EMOJIS: &[(&str, &str, &str)] = &[
    // Trading & Signals
    ("🚀", "rocket moon pump", "Trading & Signals"),
    ("🔥", "fire hot momentum", "Trading & Signals"),
    ("🎯", "target tp hit", "Trading & Signals"),
    ("💰", "money profit bag", "Trading & Signals"),
    ("💵", "dollar cash usd", "Trading & Signals"),
    ("📈", "chart up bullish", "Trading & Signals"),
    ("📉", "chart down bearish", "Trading & Signals"),
    ("📊", "bar chart stats", "Trading & Signals"),
    ("🐂", "bull bullish", "Trading & Signals"),
    ("🐻", "bear bearish", "Trading & Signals"),
    ("🐋", "whale large order", "Trading & Signals"),
    ("🦈", "shark liquidity hunt", "Trading & Signals"),
    ("💎", "diamond hands hold", "Trading & Signals"),
    ("⚡", "lightning volatility bolt", "Trading & Signals"),
    ("💣", "bomb drop crash", "Trading & Signals"),
    ("🧲", "magnet liquidity sweep", "Trading & Signals"),
    ("🔔", "bell alert", "Trading & Signals"),
    ("⏰", "alarm clock time", "Trading & Signals"),
    ("⏳", "hourglass waiting", "Trading & Signals"),
    ("📌", "pin level", "Trading & Signals"),
    ("📍", "location marker", "Trading & Signals"),
    ("🚩", "red flag warning", "Trading & Signals"),
    ("🏁", "finish flag target", "Trading & Signals"),
    ("✅", "check confirm valid", "Trading & Signals"),
    ("❌", "cross invalid reject", "Trading & Signals"),
    ("⚠", "warning caution risk", "Trading & Signals"),
    ("⛔", "no entry stop", "Trading & Signals"),
    ("🛑", "stop loss sl", "Trading & Signals"),
    ("🟢", "green circle long", "Trading & Signals"),
    ("🔴", "red circle short", "Trading & Signals"),
    ("🟡", "yellow circle wait", "Trading & Signals"),
    ("🔵", "blue circle info", "Trading & Signals"),
    ("⭐", "star favorite key", "Trading & Signals"),
    ("🌟", "glowing star", "Trading & Signals"),
    ("💡", "idea thesis", "Trading & Signals"),
    ("🧠", "brain smart money", "Trading & Signals"),
    ("👀", "eyes watch", "Trading & Signals"),
    ("🔍", "search inspect", "Trading & Signals"),
    ("🔒", "lock secure", "Trading & Signals"),
    ("🔓", "unlock open", "Trading & Signals"),
    ("🏆", "trophy win", "Trading & Signals"),
    ("🥇", "gold first", "Trading & Signals"),
    ("👑", "crown king", "Trading & Signals"),
    ("🎲", "dice gamble", "Trading & Signals"),
    ("🃏", "joker wildcard", "Trading & Signals"),
    ("⚖", "balance scale risk", "Trading & Signals"),
    ("🧭", "compass bias", "Trading & Signals"),
    ("🛡", "shield defense hedge", "Trading & Signals"),
    ("⚔", "swords battle", "Trading & Signals"),
    ("🔑", "key level", "Trading & Signals"),
    // Reactions & Hands
    ("😀", "grin smile happy", "Reactions & Hands"),
    ("😎", "cool sunglasses", "Reactions & Hands"),
    ("🤑", "money face rich", "Reactions & Hands"),
    ("🤔", "thinking hmm", "Reactions & Hands"),
    ("😱", "scream panic fear", "Reactions & Hands"),
    ("😤", "steam frustrated", "Reactions & Hands"),
    ("😭", "cry rekt loss", "Reactions & Hands"),
    ("🤯", "mind blown", "Reactions & Hands"),
    ("🥳", "party celebrate", "Reactions & Hands"),
    ("🥶", "cold freeze", "Reactions & Hands"),
    ("🥵", "hot overbought", "Reactions & Hands"),
    ("🤡", "clown trap", "Reactions & Hands"),
    ("💀", "skull dead liquidated", "Reactions & Hands"),
    ("👻", "ghost fakeout", "Reactions & Hands"),
    ("🤖", "robot algo bot", "Reactions & Hands"),
    ("👍", "thumbs up agree", "Reactions & Hands"),
    ("👎", "thumbs down disagree", "Reactions & Hands"),
    ("👆", "point up", "Reactions & Hands"),
    ("👇", "point down", "Reactions & Hands"),
    ("👈", "point left", "Reactions & Hands"),
    ("👉", "point right", "Reactions & Hands"),
    ("👏", "clap applause", "Reactions & Hands"),
    ("🙏", "pray hope", "Reactions & Hands"),
    ("🤝", "handshake deal", "Reactions & Hands"),
    ("💪", "muscle strong", "Reactions & Hands"),
    ("🤞", "fingers crossed", "Reactions & Hands"),
    ("🙌", "raised hands", "Reactions & Hands"),
    // Direction & Symbols
    ("⬆", "arrow up", "Direction & Symbols"),
    ("⬇", "arrow down", "Direction & Symbols"),
    ("⬅", "arrow left", "Direction & Symbols"),
    ("➡", "arrow right", "Direction & Symbols"),
    ("↗", "arrow up right", "Direction & Symbols"),
    ("↘", "arrow down right", "Direction & Symbols"),
    ("🔄", "cycle reversal flip", "Direction & Symbols"),
    ("💥", "boom breakout", "Direction & Symbols"),
    ("✨", "sparkles", "Direction & Symbols"),
    ("💧", "water liquidity", "Direction & Symbols"),
    ("🌊", "wave impulse", "Direction & Symbols"),
    ("🌙", "moon night", "Direction & Symbols"),
    ("☀", "sun day session", "Direction & Symbols"),
    ("❄", "snow freeze", "Direction & Symbols"),
    ("🦅", "eagle", "Direction & Symbols"),
    ("🦁", "lion", "Direction & Symbols"),
    ("🐺", "wolf", "Direction & Symbols"),
    ("🦊", "fox", "Direction & Symbols"),
    ("🐢", "turtle slow", "Direction & Symbols"),
    ("🇺🇸", "usa usd flag", "Direction & Symbols"),
    ("🇪🇺", "eu eur flag", "Direction & Symbols"),
    ("🇬🇧", "uk gbp flag", "Direction & Symbols"),
    ("🇯🇵", "jp jpy flag", "Direction & Symbols"),
    ("🇨🇳", "cn cny flag", "Direction & Symbols"),
    ("🇮🇩", "id idr flag", "Direction & Symbols"),
];

/// Verified built-in vector icon IDs from `egui-charts/src/drawings/glyphs.rs`.
const GLYPH_ICONS: &[(&str, &str)] = &[
    ("icon:up", "Arrow up"),
    ("icon:down", "Arrow down"),
    ("icon:solid-arrow-up", "Solid arrow up"),
    ("icon:solid-arrow-down", "Solid arrow down"),
    ("icon:solid-arrow-left", "Arrow left"),
    ("icon:solid-arrow-right", "Arrow right"),
    ("icon:solid-arrow-up-right", "Arrow up right"),
    ("icon:solid-arrow-down-right", "Arrow down right"),
    ("icon:solid-chevron-up", "Chevron up"),
    ("icon:solid-chevron-down", "Chevron down"),
    ("icon:solid-double-chevron-up", "Double chevron up"),
    ("icon:solid-double-chevron-down", "Double chevron down"),
    ("icon:solid-dollar", "Dollar"),
    ("icon:solid-euro", "Euro"),
    ("icon:solid-pound", "Pound"),
    ("icon:solid-yen", "Yen"),
    ("icon:solid-bitcoin", "Bitcoin"),
    ("icon:solid-thumbs-up", "Thumbs up"),
    ("icon:solid-thumbs-down", "Thumbs down"),
    ("icon:solid-bull", "Bull icon"),
    ("icon:solid-bear", "Bear icon"),
    ("icon:solid-rocket", "Rocket icon"),
    ("icon:solid-flame", "Flame"),
    ("icon:solid-lightning", "Lightning"),
    ("icon:solid-bell", "Bell"),
    ("icon:solid-clock", "Clock"),
    ("icon:solid-pin", "Pin"),
    ("icon:solid-lock", "Lock"),
    ("icon:solid-unlock", "Unlock"),
    ("icon:solid-lightbulb", "Lightbulb"),
    ("icon:solid-magnifier", "Magnifier"),
    ("icon:solid-trophy", "Trophy"),
    ("icon:check", "Check"),
    ("icon:cross", "Cross"),
    ("icon:flag", "Flag"),
    ("icon:target", "Target"),
    ("icon:star", "Star"),
    ("icon:heart", "Heart"),
    ("icon:bolt", "Bolt"),
    ("icon:diamond", "Diamond"),
    ("icon:circle", "Circle"),
    ("icon:square", "Square"),
    ("icon:solid-check", "Check solid"),
    ("icon:solid-cross", "Cross solid"),
    ("icon:solid-warning", "Warning"),
    ("icon:solid-info", "Info"),
    ("icon:solid-question", "Question"),
    ("icon:solid-exclamation", "Exclamation"),
    ("icon:solid-star", "Star solid"),
    ("icon:solid-target", "Target solid"),
    ("icon:solid-flag", "Flag solid"),
    ("icon:solid-checkered-flag", "Checkered flag"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum GlyphTab {
    #[default]
    All,
    Emoji,
    Icons,
    Stickers,
}

#[derive(Debug, Default)]
pub(crate) struct GlyphPickerUiState {
    pub tab: GlyphTab,
    pub recent: Vec<&'static str>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum RailExtraAction {
    None,
    Toolbar(DrawingToolbarAction),
    DeleteSelected,
}

pub(crate) fn flyout_id(category: &str) -> Id {
    Id::unique(("orca_alpha_drawing_flyout", category))
}

pub(crate) fn show_compact_drawing_rail(
    ui: &mut Ui,
    theme: &OrcaTheme,
    toolbar: &mut DrawingToolbar,
    glyph_ui: &mut GlyphPickerUiState,
) -> RailExtraAction {
    let mut out = RailExtraAction::None;

    if toolbar.state.preferences.hidden {
        let pos = ui.available_rect_before_wrap().min + Vec2::splat(8.0);
        if let Some(a) = toolbar.show_floating_with_action(ui, pos) {
            out = RailExtraAction::Toolbar(a);
        }
        return out;
    }

    if !Popup::is_any_open(ui.ctx()) && !ui.ctx().text_edit_focused() {
        if let Some(tool) = DrawingToolShortcuts::default().check(ui.ctx()) {
            if toolbar.registry.availability(tool).enabled {
                toolbar.select_tool(tool);
                out = RailExtraAction::Toolbar(DrawingToolbarAction::SelectTool(tool));
            }
        }
    }

    let sidebar_rect = ui.available_rect_before_wrap();
    let mut expanded_anchor: Option<Rect> = None;

    ui.spacing_mut().scroll.floating = true;
    ScrollArea::vertical()
        .auto_shrink([false, false])
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
        .show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                ui.add_space(4.0);

                // 1. Cursors
                let (cursor_icon, cursor_tip): (&Icon, &str) = if toolbar.state.eraser_mode_enabled
                {
                    (&embedded_icons::ERASER, "Eraser")
                } else {
                    (
                        toolbar.state.current_cursor_type.icon(),
                        toolbar.state.current_cursor_type.name(),
                    )
                };
                let cursor_selected = toolbar.state.sel_tool.is_none()
                    && !toolbar.state.zoom_mode_active
                    && !toolbar.state.eraser_mode_enabled;
                let cursor_resp =
                    rail_btn(ui, theme, cursor_icon, cursor_tip, cursor_selected, true);
                if cursor_resp.clicked() {
                    toggle_flyout(ui.ctx(), toolbar, "Cursors");
                }
                if toolbar.state.expanded_category.as_deref() == Some("Cursors") {
                    expanded_anchor = Some(cursor_resp.rect);
                }

                // 2..8. Primary drawing categories + Icons/Emojis
                for category in PRIMARY_CATEGORIES {
                    let is_icons = category == "Icons/Emojis";
                    let (icon, tip, selected): (&Icon, String, bool) = if is_icons {
                        let sel = matches!(
                            toolbar.state.sel_tool,
                            Some(DrawingToolType::FontIcon | DrawingToolType::Sticker)
                        );
                        (
                            &embedded_icons::EMOJI_ICON,
                            "Icons, emoji & stickers".to_owned(),
                            sel,
                        )
                    } else {
                        let visible_tools: Vec<DrawingToolType> =
                            data::get_category_sections(category)
                                .into_iter()
                                .flat_map(|(_, tools)| tools)
                                .filter(|tool| toolbar.registry.availability(*tool).visible)
                                .collect();
                        if visible_tools.is_empty() {
                            continue;
                        }
                        let active_in_cat = toolbar
                            .state
                            .sel_tool
                            .filter(|tool| visible_tools.contains(tool));
                        let display_tool = active_in_cat
                            .or_else(|| {
                                toolbar
                                    .state
                                    .category_last_tool
                                    .get(category)
                                    .copied()
                                    .filter(|tool| visible_tools.contains(tool))
                            })
                            .unwrap_or(visible_tools[0]);
                        (
                            tool_icons::get_icon(display_tool),
                            display_tool.as_str().to_owned(),
                            active_in_cat.is_some(),
                        )
                    };

                    let resp = rail_btn(ui, theme, icon, &tip, selected, true);
                    if resp.clicked() {
                        toggle_flyout(ui.ctx(), toolbar, category);
                    }
                    if toolbar.state.expanded_category.as_deref() == Some(category) {
                        expanded_anchor = Some(resp.rect);
                    }
                }

                workspace::rail_divider(ui, theme);

                // 9. Measure
                let measure_sel = toolbar.state.sel_tool == Some(DrawingToolType::Measure);
                if rail_btn(
                    ui,
                    theme,
                    &embedded_icons::MEASURE,
                    "Measure",
                    measure_sel,
                    false,
                )
                .clicked()
                {
                    if measure_sel {
                        let cur = toolbar.state.current_cursor_type;
                        toolbar.clear_selection();
                        out = RailExtraAction::Toolbar(DrawingToolbarAction::SetCursorType(cur));
                    } else {
                        toolbar.select_tool(DrawingToolType::Measure);
                        out = RailExtraAction::Toolbar(DrawingToolbarAction::SelectTool(
                            DrawingToolType::Measure,
                        ));
                    }
                }

                // 10. Zoom In / Out
                if rail_btn(
                    ui,
                    theme,
                    &embedded_icons::ZOOM_IN,
                    "Zoom in",
                    toolbar.state.zoom_mode_active,
                    false,
                )
                .clicked()
                {
                    toolbar.state.zoom_mode_active = !toolbar.state.zoom_mode_active;
                    out = RailExtraAction::Toolbar(DrawingToolbarAction::ZoomIn);
                }
                if toolbar.state.has_zoom_history
                    && rail_btn(
                        ui,
                        theme,
                        &embedded_icons::ZOOM_OUT,
                        "Zoom out",
                        false,
                        false,
                    )
                    .clicked()
                {
                    out = RailExtraAction::Toolbar(DrawingToolbarAction::ZoomOut);
                }

                // 11. Magnet (left-click toggles, right-click opens strength menu)
                let magnet_icon = if toolbar.state.magnet_mode {
                    &embedded_icons::DRAWING_MAGNET
                } else {
                    &embedded_icons::MAGNET
                };
                let magnet_resp = rail_btn(
                    ui,
                    theme,
                    magnet_icon,
                    "Magnet mode (right-click for options)",
                    toolbar.state.magnet_mode,
                    true,
                );
                if magnet_resp.clicked() {
                    toolbar.state.magnet_mode = !toolbar.state.magnet_mode;
                    out = RailExtraAction::Toolbar(DrawingToolbarAction::ToggleMagnet);
                }
                if magnet_resp.secondary_clicked() {
                    toggle_flyout(ui.ctx(), toolbar, "Magnet");
                }
                if toolbar.state.expanded_category.as_deref() == Some("Magnet") {
                    expanded_anchor = Some(magnet_resp.rect);
                }

                // 12. Keep drawing
                if rail_btn(
                    ui,
                    theme,
                    &embedded_icons::DRAWING_KEEP,
                    "Keep drawing",
                    toolbar.state.stay_in_drawing_mode,
                    false,
                )
                .clicked()
                {
                    toolbar.state.stay_in_drawing_mode = !toolbar.state.stay_in_drawing_mode;
                    out = RailExtraAction::Toolbar(DrawingToolbarAction::ToggleStayInDrawingMode);
                }

                // 13. Lock all
                let lock_icon = if toolbar.state.lock_all {
                    &embedded_icons::LOCK
                } else {
                    &embedded_icons::UNLOCK
                };
                let lock_tip = if toolbar.state.lock_all {
                    "Unlock all drawings"
                } else {
                    "Lock all drawings"
                };
                if rail_btn(
                    ui,
                    theme,
                    lock_icon,
                    lock_tip,
                    toolbar.state.lock_all,
                    false,
                )
                .clicked()
                {
                    toolbar.state.lock_all = !toolbar.state.lock_all;
                    out = RailExtraAction::Toolbar(DrawingToolbarAction::LockAllDrawings);
                }

                // 14. Hide menu
                let any_hidden = toolbar.state.hide_drawings || toolbar.state.hide_indicators;
                let hide_icon = if any_hidden {
                    &embedded_icons::EYE_HIDE
                } else {
                    &embedded_icons::EYE
                };
                let hide_resp = rail_btn(
                    ui,
                    theme,
                    hide_icon,
                    "Hide drawings or indicators",
                    any_hidden,
                    true,
                );
                if hide_resp.clicked() {
                    toggle_flyout(ui.ctx(), toolbar, "Hide");
                }
                if toolbar.state.expanded_category.as_deref() == Some("Hide") {
                    expanded_anchor = Some(hide_resp.rect);
                }

                // 15. Eraser (direct 1-click toggle)
                if rail_btn(
                    ui,
                    theme,
                    &embedded_icons::ERASER,
                    "Erase drawings by clicking",
                    toolbar.state.eraser_mode_enabled,
                    false,
                )
                .clicked()
                {
                    toolbar.clear_selection();
                    toolbar.state.eraser_mode_enabled = !toolbar.state.eraser_mode_enabled;
                    out = RailExtraAction::Toolbar(DrawingToolbarAction::ToggleEraserMode);
                }

                // 16. Remove menu
                let remove_resp = rail_btn(
                    ui,
                    theme,
                    &embedded_icons::TRASH,
                    "Remove drawings or indicators",
                    false,
                    true,
                );
                if remove_resp.clicked() {
                    toggle_flyout(ui.ctx(), toolbar, "Remove");
                }
                if toolbar.state.expanded_category.as_deref() == Some("Remove") {
                    expanded_anchor = Some(remove_resp.rect);
                }

                ui.add_space(4.0);
            });
        });

    if let (Some(category), Some(anchor)) = (
        toolbar.state.expanded_category.clone(),
        expanded_anchor,
    ) {
        let picked = show_flyout_popup(ui, theme, &category, anchor, toolbar, glyph_ui);
        if !Popup::is_id_open(ui.ctx(), flyout_id(&category)) {
            toolbar.state.expanded_category = None;
        }
        if let Some(action) = picked {
            let keep_open = matches!(
                action,
                RailExtraAction::Toolbar(DrawingToolbarAction::SelectTool(_))
            ) && toolbar.state.stay_in_drawing_mode;
            if !keep_open {
                close_flyout(ui.ctx(), toolbar);
            }
            out = action;
        }
    }

    if let Some(fav_action) =
        toolbar.show_floating_with_action(ui, sidebar_rect.right_top() + Vec2::splat(8.0))
    {
        out = RailExtraAction::Toolbar(fav_action);
    }

    out
}

fn toggle_flyout(ctx: &egui::Context, toolbar: &mut DrawingToolbar, category: &str) {
    if toolbar.state.expanded_category.as_deref() == Some(category) {
        close_flyout(ctx, toolbar);
    } else {
        if let Some(prev) = toolbar.state.expanded_category.replace(category.to_owned()) {
            Popup::close_id(ctx, flyout_id(&prev));
        }
        Popup::open_id(ctx, flyout_id(category));
    }
}

fn close_flyout(ctx: &egui::Context, toolbar: &mut DrawingToolbar) {
    if let Some(cat) = toolbar.state.expanded_category.take() {
        Popup::close_id(ctx, flyout_id(&cat));
    }
}

fn rail_btn(
    ui: &mut Ui,
    theme: &OrcaTheme,
    icon: &Icon,
    label: &str,
    selected: bool,
    has_submenu: bool,
) -> egui::Response {
    let mut btn = icon
        .as_button_square(RAIL_ICON_SIZE)
        .corner_radius(CornerRadius::same(2))
        .min_size(RAIL_BTN_SIZE)
        .selected(selected);
    if selected {
        btn = btn
            .fill(theme.sel())
            .stroke(Stroke::new(1.0, theme.accent_dim()));
    } else {
        btn = btn.frame_when_inactive(false);
    }
    let resp = ui.add(btn);
    if has_submenu && ui.is_rect_visible(resp.rect) {
        let br = resp.rect.right_bottom() - vec2(1.5, 1.5);
        let tri = vec![br, br - vec2(4.0, 0.0), br - vec2(0.0, 4.0)];
        let color = if selected || resp.hovered() {
            theme.text_2()
        } else {
            theme.muted()
        };
        ui.painter().add(egui::Shape::convex_polygon(
            tri,
            color,
            Stroke::NONE,
        ));
    }
    if resp.enabled() {
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    }
    resp.on_hover_text(label)
}

fn show_flyout_popup(
    ui: &Ui,
    theme: &OrcaTheme,
    category: &str,
    anchor: Rect,
    toolbar: &mut DrawingToolbar,
    glyph_ui: &mut GlyphPickerUiState,
) -> Option<RailExtraAction> {
    let ctx = ui.ctx();
    let window = ctx.content_rect();
    let pad = 12.0;
    let max_h = (window.height() - 2.0 * pad).max(160.0);
    let id = flyout_id(category);
    let frame = Frame::NONE
        .fill(theme.panel())
        .stroke(Stroke::new(1.0, theme.line()))
        .corner_radius(CornerRadius::same(3))
        .inner_margin(Margin::same(6));
    let popup = Popup::new(id, ctx.clone(), anchor, ui.layer_id())
        .open_memory(None)
        .align(RectAlign::RIGHT_START)
        .align_alternatives(&[])
        .gap(FLYOUT_GAP)
        .frame(frame)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside);
    let est_h = popup.get_expected_size().map_or(0.0, |s| s.y);
    let top = anchor
        .min
        .y
        .min(window.max.y - pad - est_h)
        .max(window.min.y + pad);
    popup
        .anchor(anchor.translate(vec2(0.0, top - anchor.min.y)))
        .show(|ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            ui.set_max_height(max_h);
            match category {
                "Cursors" => render_cursor_flyout(ui, theme, toolbar),
                "Icons/Emojis" => render_glyph_flyout(ui, theme, toolbar, glyph_ui, max_h),
                "Magnet" => render_magnet_flyout(ui, theme, toolbar),
                "Hide" => render_hide_flyout(ui, theme, toolbar),
                "Remove" => render_remove_flyout(ui, theme, toolbar),
                _ => render_tool_category_flyout(ui, theme, category, toolbar, max_h),
            }
        })
        .and_then(|resp| resp.inner)
}

fn render_tool_category_flyout(
    ui: &mut Ui,
    theme: &OrcaTheme,
    category: &str,
    toolbar: &mut DrawingToolbar,
    max_h: f32,
) -> Option<RailExtraAction> {
    let sections: Vec<(&str, Vec<DrawingToolType>)> = data::get_category_sections(category)
        .into_iter()
        .filter_map(|(section, mut tools)| {
            tools.retain(|tool| toolbar.registry.availability(*tool).visible);
            (!tools.is_empty()).then_some((section, tools))
        })
        .collect();
    let default_shortcuts = ShortcutMap::default();
    let width = 224.0_f32;
    ui.set_min_width(width);
    ui.set_max_width(width);
    let mut picked = None;
    ScrollArea::vertical()
        .max_height((max_h - 12.0).max(120.0))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            for (idx, (section, tools)) in sections.iter().enumerate() {
                if idx > 0 {
                    ui.add_space(3.0);
                    let (sep, _) = ui.allocate_exact_size(vec2(width, 1.0), Sense::hover());
                    ui.painter().rect_filled(sep, 0.0, theme.line());
                    ui.add_space(3.0);
                }
                ui.add_space(1.0);
                ui.horizontal(|ui| {
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(*section)
                            .size(9.5)
                            .monospace()
                            .strong()
                            .color(theme.muted()),
                    );
                });
                ui.add_space(2.0);
                for &tool in tools {
                    let selected = toolbar.state.sel_tool == Some(tool);
                    let hint = shortcut_hint(ui.ctx(), &default_shortcuts, tool);
                    if flyout_row(
                        ui,
                        theme,
                        width,
                        Some(tool_icons::get_icon(tool)),
                        tool.as_str(),
                        hint.as_deref(),
                        selected,
                        false,
                        None,
                    )
                    .clicked()
                    {
                        toolbar.select_tool(tool);
                        picked = Some(RailExtraAction::Toolbar(
                            DrawingToolbarAction::SelectTool(tool),
                        ));
                    }
                }
            }
        });
    picked
}

fn render_cursor_flyout(
    ui: &mut Ui,
    theme: &OrcaTheme,
    toolbar: &mut DrawingToolbar,
) -> Option<RailExtraAction> {
    let width = 204.0_f32;
    ui.set_min_width(width);
    ui.set_max_width(width);
    ui.spacing_mut().item_spacing.y = 1.0;
    let mut picked = None;
    for &cursor in CursorType::all() {
        if cursor == CursorType::Eraser {
            ui.add_space(3.0);
            let (sep, _) = ui.allocate_exact_size(vec2(width, 1.0), Sense::hover());
            ui.painter().rect_filled(sep, 0.0, theme.line());
            ui.add_space(3.0);
        }
        let active = if cursor == CursorType::Eraser {
            toolbar.state.eraser_mode_enabled
        } else {
            !toolbar.state.eraser_mode_enabled
                && toolbar.state.sel_tool.is_none()
                && toolbar.state.current_cursor_type == cursor
        };
        if flyout_row(
            ui,
            theme,
            width,
            Some(cursor.icon()),
            cursor.name(),
            None,
            active,
            false,
            None,
        )
        .clicked()
        {
            if cursor == CursorType::Eraser {
                toolbar.clear_selection();
                toolbar.state.eraser_mode_enabled = !toolbar.state.eraser_mode_enabled;
                picked = Some(RailExtraAction::Toolbar(
                    DrawingToolbarAction::ToggleEraserMode,
                ));
            } else {
                toolbar.clear_selection();
                toolbar.state.eraser_mode_enabled = false;
                toolbar.state.current_cursor_type = cursor;
                picked = Some(RailExtraAction::Toolbar(
                    DrawingToolbarAction::SetCursorType(cursor),
                ));
            }
        }
    }
    ui.add_space(3.0);
    let (sep, _) = ui.allocate_exact_size(vec2(width, 1.0), Sense::hover());
    ui.painter().rect_filled(sep, 0.0, theme.line());
    ui.add_space(3.0);
    let tip_on = toolbar.state.values_tooltip_on_long_press;
    if flyout_row(
        ui,
        theme,
        width,
        None,
        "Values tooltip",
        None,
        false,
        false,
        Some(tip_on),
    )
    .clicked()
    {
        toolbar.state.values_tooltip_on_long_press = !tip_on;
        picked = Some(RailExtraAction::Toolbar(
            DrawingToolbarAction::ToggleValuesTooltip,
        ));
    }
    let snap_close = toolbar.state.crosshair_close_snap;
    if flyout_row(
        ui,
        theme,
        width,
        None,
        "Snap crosshair to closes",
        None,
        false,
        false,
        Some(snap_close),
    )
    .clicked()
    {
        toolbar.state.crosshair_close_snap = !snap_close;
        picked = Some(RailExtraAction::Toolbar(
            DrawingToolbarAction::SetCrosshairCloseSnap(!snap_close),
        ));
    }
    picked
}

fn render_magnet_flyout(
    ui: &mut Ui,
    theme: &OrcaTheme,
    toolbar: &mut DrawingToolbar,
) -> Option<RailExtraAction> {
    let width = 186.0_f32;
    ui.set_min_width(width);
    ui.set_max_width(width);
    ui.spacing_mut().item_spacing.y = 1.0;
    let on = toolbar.state.magnet_mode;
    let mtype = toolbar.state.magnet_type;
    let snap_ind = toolbar.state.snap_to_indicators;
    let mut picked = None;
    if flyout_row(
        ui,
        theme,
        width,
        Some(&embedded_icons::CLOSE),
        "Off",
        None,
        false,
        false,
        Some(!on),
    )
    .clicked()
        && on
    {
        toolbar.state.magnet_mode = false;
        picked = Some(RailExtraAction::Toolbar(DrawingToolbarAction::ToggleMagnet));
    }
    if flyout_row(
        ui,
        theme,
        width,
        Some(&embedded_icons::MAGNET),
        "Weak magnet",
        None,
        false,
        false,
        Some(on && mtype == MagnetType::Weak),
    )
    .clicked()
    {
        toolbar.state.magnet_mode = true;
        toolbar.state.magnet_type = MagnetType::Weak;
        picked = Some(RailExtraAction::Toolbar(
            DrawingToolbarAction::SetMagnetType(MagnetType::Weak),
        ));
    }
    if flyout_row(
        ui,
        theme,
        width,
        Some(&embedded_icons::DRAWING_MAGNET),
        "Strong magnet",
        None,
        false,
        false,
        Some(on && mtype == MagnetType::Strong),
    )
    .clicked()
    {
        toolbar.state.magnet_mode = true;
        toolbar.state.magnet_type = MagnetType::Strong;
        picked = Some(RailExtraAction::Toolbar(
            DrawingToolbarAction::SetMagnetType(MagnetType::Strong),
        ));
    }
    ui.add_space(3.0);
    let (sep, _) = ui.allocate_exact_size(vec2(width, 1.0), Sense::hover());
    ui.painter().rect_filled(sep, 0.0, theme.line());
    ui.add_space(3.0);
    if flyout_row(
        ui,
        theme,
        width,
        None,
        "Snap to indicators",
        None,
        false,
        false,
        Some(snap_ind),
    )
    .clicked()
    {
        toolbar.state.snap_to_indicators = !snap_ind;
        picked = Some(RailExtraAction::Toolbar(
            DrawingToolbarAction::SetSnapToIndicators(!snap_ind),
        ));
    }
    picked
}

fn render_hide_flyout(
    ui: &mut Ui,
    theme: &OrcaTheme,
    toolbar: &mut DrawingToolbar,
) -> Option<RailExtraAction> {
    let width = 186.0_f32;
    ui.set_min_width(width);
    ui.set_max_width(width);
    ui.spacing_mut().item_spacing.y = 1.0;
    let hd = toolbar.state.hide_drawings;
    let hi = toolbar.state.hide_indicators;
    let mut picked = None;
    if flyout_row(
        ui,
        theme,
        width,
        Some(&embedded_icons::EYE_HIDE),
        "Hide drawings",
        None,
        false,
        false,
        Some(hd),
    )
    .clicked()
    {
        toolbar.state.hide_drawings = !hd;
        picked = Some(RailExtraAction::Toolbar(
            DrawingToolbarAction::HideAllDrawings,
        ));
    }
    if flyout_row(
        ui,
        theme,
        width,
        Some(&embedded_icons::EYE_HIDE),
        "Hide indicators",
        None,
        false,
        false,
        Some(hi),
    )
    .clicked()
    {
        toolbar.state.hide_indicators = !hi;
        picked = Some(RailExtraAction::Toolbar(
            DrawingToolbarAction::HideAllIndicators,
        ));
    }
    if flyout_row(
        ui,
        theme,
        width,
        Some(&embedded_icons::EYE),
        "Hide all",
        None,
        false,
        false,
        Some(hd && hi),
    )
    .clicked()
    {
        let next = !(hd && hi);
        toolbar.state.hide_drawings = next;
        toolbar.state.hide_indicators = next;
        picked = Some(RailExtraAction::Toolbar(DrawingToolbarAction::HideAll));
    }
    ui.add_space(3.0);
    let (sep, _) = ui.allocate_exact_size(vec2(width, 1.0), Sense::hover());
    ui.painter().rect_filled(sep, 0.0, theme.line());
    ui.add_space(3.0);
    if flyout_row(
        ui,
        theme,
        width,
        None,
        "Hide drawing bar",
        None,
        false,
        false,
        Some(false),
    )
    .clicked()
    {
        toolbar.state.preferences.hidden = true;
        picked = Some(RailExtraAction::Toolbar(
            DrawingToolbarAction::SetToolbarVisible(false),
        ));
    }
    picked
}

fn render_remove_flyout(
    ui: &mut Ui,
    theme: &OrcaTheme,
    toolbar: &mut DrawingToolbar,
) -> Option<RailExtraAction> {
    let width = 216.0_f32;
    ui.set_min_width(width);
    ui.set_max_width(width);
    ui.spacing_mut().item_spacing.y = 1.0;
    let include_locked = toolbar.state.preferences.remove_locked == Some(true);
    let mut picked = None;
    if flyout_row(
        ui,
        theme,
        width,
        Some(&embedded_icons::TRASH),
        "Delete selected drawings",
        None,
        false,
        false,
        None,
    )
    .clicked()
    {
        picked = Some(RailExtraAction::DeleteSelected);
    }
    ui.add_space(3.0);
    let (sep, _) = ui.allocate_exact_size(vec2(width, 1.0), Sense::hover());
    ui.painter().rect_filled(sep, 0.0, theme.line());
    ui.add_space(3.0);
    if flyout_row(
        ui,
        theme,
        width,
        Some(&embedded_icons::TRASH),
        "Remove all drawings",
        None,
        false,
        true,
        None,
    )
    .clicked()
    {
        picked = Some(RailExtraAction::Toolbar(
            DrawingToolbarAction::RemoveAllDrawings,
        ));
    }
    if flyout_row(
        ui,
        theme,
        width,
        Some(&embedded_icons::TRASH),
        "Remove all indicators",
        None,
        false,
        true,
        None,
    )
    .clicked()
    {
        picked = Some(RailExtraAction::Toolbar(
            DrawingToolbarAction::RemoveAllIndicators,
        ));
    }
    if flyout_row(
        ui,
        theme,
        width,
        Some(&embedded_icons::TRASH),
        "Remove drawings & indicators",
        None,
        false,
        true,
        None,
    )
    .clicked()
    {
        picked = Some(RailExtraAction::Toolbar(
            DrawingToolbarAction::RemoveDrawingsAndIndicators,
        ));
    }
    ui.add_space(3.0);
    let (sep, _) = ui.allocate_exact_size(vec2(width, 1.0), Sense::hover());
    ui.painter().rect_filled(sep, 0.0, theme.line());
    ui.add_space(3.0);
    if flyout_row(
        ui,
        theme,
        width,
        None,
        "Include locked drawings",
        None,
        false,
        false,
        Some(include_locked),
    )
    .clicked()
    {
        picked = Some(RailExtraAction::Toolbar(
            DrawingToolbarAction::SetLockedDrawingRemoval(!include_locked),
        ));
    }
    picked
}

fn render_glyph_flyout(
    ui: &mut Ui,
    theme: &OrcaTheme,
    toolbar: &mut DrawingToolbar,
    glyph_ui: &mut GlyphPickerUiState,
    max_h: f32,
) -> Option<RailExtraAction> {
    let width = 286.0_f32;
    ui.set_min_width(width);
    ui.set_max_width(width);
    ui.spacing_mut().item_spacing = vec2(4.0, 4.0);

    ui.add(
        egui::TextEdit::singleline(&mut toolbar.state.glyph_picker.query)
            .hint_text("Search emoji, icons, stickers...")
            .desired_width(width),
    );

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        for (tab, label) in [
            (GlyphTab::All, "ALL"),
            (GlyphTab::Emoji, "EMOJI"),
            (GlyphTab::Icons, "ICONS"),
            (GlyphTab::Stickers, "STICKERS"),
        ] {
            if ui
                .add(workspace::terminal_button(
                    theme,
                    label,
                    glyph_ui.tab == tab,
                ))
                .clicked()
            {
                glyph_ui.tab = tab;
            }
        }
    });

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.label(
            RichText::new("SIZE")
                .size(9.5)
                .monospace()
                .color(theme.muted()),
        );
        ui.add(
            egui::DragValue::new(&mut toolbar.state.glyph_picker.size)
                .range(16.0..=96.0)
                .suffix("px"),
        );
        ui.add_space(6.0);
        ui.label(
            RichText::new("STICKER")
                .size(9.5)
                .monospace()
                .color(theme.muted()),
        );
        ui.add(
            egui::DragValue::new(&mut toolbar.state.glyph_picker.sticker_size)
                .range(48.0..=160.0)
                .suffix("px"),
        );
    });

    let (sep, _) = ui.allocate_exact_size(vec2(width, 1.0), Sense::hover());
    ui.painter().rect_filled(sep, 0.0, theme.line());

    let query = toolbar.state.glyph_picker.query.trim().to_ascii_lowercase();
    let matches_query = |id: &str, keywords: &str| {
        query.is_empty()
            || id.to_ascii_lowercase().contains(&query)
            || keywords.to_ascii_lowercase().contains(&query)
    };

    let mut picked: Option<&'static str> = None;
    let scroll_max = (max_h - 110.0).clamp(160.0, 360.0);
    ScrollArea::vertical()
        .max_height(scroll_max)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            if !glyph_ui.recent.is_empty() && query.is_empty() {
                let recent_items: Vec<(&'static str, &'static str)> = glyph_ui
                    .recent
                    .iter()
                    .copied()
                    .map(|id| (id, glyph_name_for(id)))
                    .collect();
                section_caption(ui, theme, "RECENT");
                picked = picked.or(render_glyph_grid(ui, theme, &recent_items));
            }

            if matches!(glyph_ui.tab, GlyphTab::All | GlyphTab::Stickers) {
                let stickers: Vec<(&'static str, &'static str)> = GLYPH_STICKERS
                    .iter()
                    .copied()
                    .filter(|(id, name)| matches_query(id, name))
                    .collect();
                if !stickers.is_empty() {
                    section_caption(ui, theme, "STICKERS");
                    picked = picked.or(render_glyph_grid(ui, theme, &stickers));
                }
            }

            if matches!(glyph_ui.tab, GlyphTab::All | GlyphTab::Emoji) {
                let mut current_group = "";
                let mut group_items: Vec<(&'static str, &'static str)> = Vec::new();
                for &(id, kw, group) in GLYPH_EMOJIS {
                    if !matches_query(id, kw) {
                        continue;
                    }
                    if group != current_group {
                        if !group_items.is_empty() {
                            section_caption(ui, theme, current_group);
                            picked = picked.or(render_glyph_grid(ui, theme, &group_items));
                            group_items.clear();
                        }
                        current_group = group;
                    }
                    group_items.push((id, kw));
                }
                if !group_items.is_empty() {
                    section_caption(ui, theme, current_group);
                    picked = picked.or(render_glyph_grid(ui, theme, &group_items));
                }
            }

            if matches!(glyph_ui.tab, GlyphTab::All | GlyphTab::Icons) {
                let icons: Vec<(&'static str, &'static str)> = GLYPH_ICONS
                    .iter()
                    .copied()
                    .filter(|(id, name)| matches_query(id, name))
                    .collect();
                if !icons.is_empty() {
                    section_caption(ui, theme, "VECTOR ICONS");
                    picked = picked.or(render_glyph_grid(ui, theme, &icons));
                }
            }

            if picked.is_none()
                && !query.is_empty()
                && GLYPH_STICKERS.iter().all(|(id, n)| !matches_query(id, n))
                && GLYPH_EMOJIS
                    .iter()
                    .all(|(id, kw, _)| !matches_query(id, kw))
                && GLYPH_ICONS.iter().all(|(id, n)| !matches_query(id, n))
            {
                ui.add_space(12.0);
                ui.label(
                    RichText::new("No matching glyphs")
                        .size(11.0)
                        .color(theme.muted()),
                );
            }
        });

    let glyph = picked?;
    glyph_ui.recent.retain(|id| *id != glyph);
    glyph_ui.recent.insert(0, glyph);
    glyph_ui.recent.truncate(14);
    let size = if glyph.starts_with("sticker:") {
        toolbar.select_tool(DrawingToolType::Sticker);
        toolbar.state.glyph_picker.sticker_size
    } else {
        toolbar.select_tool(DrawingToolType::FontIcon);
        toolbar.state.glyph_picker.size
    };
    Some(RailExtraAction::Toolbar(
        DrawingToolbarAction::InsertGlyph {
            icon_name: glyph,
            size,
        },
    ))
}

fn shortcut_hint(
    ctx: &egui::Context,
    fallback: &ShortcutMap,
    tool: DrawingToolType,
) -> Option<String> {
    let action = KeyboardAction::DrawingTool(tool);
    if let Some(map) =
        ctx.data(|data| data.get_temp::<ShortcutMap>(Id::NULL.with("chart_shortcuts")))
    {
        return map.shortcut(action).map(|s| ctx.format_shortcut(&s));
    }
    fallback.shortcut(action).map(|s| ctx.format_shortcut(&s))
}

fn glyph_name_for(id: &'static str) -> &'static str {
    if let Some((_, name)) = GLYPH_STICKERS.iter().find(|(s, _)| *s == id) {
        return name;
    }
    if let Some((_, name)) = GLYPH_ICONS.iter().find(|(s, _)| *s == id) {
        return name;
    }
    if let Some((_, kw, _)) = GLYPH_EMOJIS.iter().find(|(s, _, _)| *s == id) {
        return kw;
    }
    id
}

fn section_caption(ui: &mut Ui, theme: &OrcaTheme, title: &str) {
    ui.add_space(2.0);
    ui.label(
        RichText::new(title.to_ascii_uppercase())
            .size(9.0)
            .monospace()
            .strong()
            .color(theme.muted()),
    );
}

fn render_glyph_grid(
    ui: &mut Ui,
    theme: &OrcaTheme,
    items: &[(&'static str, &'static str)],
) -> Option<&'static str> {
    let view = ChartView {
        instrument: None,
        price_formatter: None,
        thousands_sep: None,
        time_formatter: None,
        bar_seconds: 60,
        bars: &[],
        revision: 0,
        bar_to_x: &|x| x,
        bar_spacing: 1.0,
        price_to_y: &|p| p as f32,
        y_to_price: &f64::from,
        time_axis: true,
        executions: None,
        timeframe: None,
        finer: &[],
    };
    let mut picked = None;
    for chunk in items.chunks(GLYPH_COLUMNS) {
        let row_rect =
            Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), GLYPH_CELL_SIZE));
        if !ui.is_rect_visible(row_rect) {
            ui.allocate_space(row_rect.size());
            continue;
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            for &(id, tip) in chunk {
                let (rect, resp) =
                    ui.allocate_exact_size(Vec2::splat(GLYPH_CELL_SIZE), Sense::click());
                if resp.hovered() {
                    ui.painter()
                        .rect_filled(rect, CornerRadius::same(2), theme.sel());
                }
                let tool = if id.starts_with("sticker:") {
                    DrawingToolType::Sticker
                } else {
                    DrawingToolType::FontIcon
                };
                let mut drawing = Drawing::new(0, tool);
                drawing.points = vec![rect.center()];
                drawing.text = Some(id.to_owned());
                drawing.font_size = if tool == DrawingToolType::Sticker {
                    24.0
                } else {
                    20.0
                };
                drawing.color = theme.text().to_array();
                drawing.completed = true;
                drawing.render(ui.painter(), rect, &view);

                let resp = resp.on_hover_text(tip);
                if resp.clicked() {
                    picked = Some(id);
                }
            }
        });
    }
    picked
}

#[allow(clippy::too_many_arguments)]
fn flyout_row(
    ui: &mut Ui,
    theme: &OrcaTheme,
    width: f32,
    icon: Option<&Icon>,
    label: &str,
    shortcut: Option<&str>,
    selected: bool,
    danger: bool,
    checked: Option<bool>,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, FLYOUT_ROW_HEIGHT), Sense::click());
    if ui.is_rect_visible(rect) {
        if selected {
            ui.painter()
                .rect_filled(rect, CornerRadius::same(2), theme.sel());
            ui.painter().rect_stroke(
                rect,
                CornerRadius::same(2),
                Stroke::new(1.0, theme.accent_dim()),
                egui::StrokeKind::Inside,
            );
        } else if resp.hovered() {
            ui.painter()
                .rect_filled(rect, CornerRadius::same(2), theme.bar_2());
        }

        let fg = if danger {
            theme.down()
        } else if selected {
            theme.accent()
        } else {
            theme.text()
        };

        let mut text_x = rect.left() + 8.0;
        if let Some(ic) = icon {
            let ic_rect = Rect::from_center_size(
                egui::pos2(rect.left() + 14.0, rect.center().y),
                Vec2::splat(15.0),
            );
            ic.as_image_tinted(ic_rect.size(), fg)
                .paint_at(ui, ic_rect);
            text_x = rect.left() + 28.0;
        }
        ui.painter().text(
            egui::pos2(text_x, rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            egui::FontId::proportional(11.0),
            fg,
        );
        if let Some(hint) = shortcut {
            ui.painter().text(
                egui::pos2(rect.right() - 8.0, rect.center().y),
                egui::Align2::RIGHT_CENTER,
                hint,
                egui::FontId::monospace(9.5),
                theme.muted(),
            );
        } else if checked == Some(true) {
            let ck_rect = Rect::from_center_size(
                egui::pos2(rect.right() - 12.0, rect.center().y),
                Vec2::splat(12.0),
            );
            embedded_icons::CHECK
                .as_image_tinted(ck_rect.size(), theme.accent())
                .paint_at(ui, ck_rect);
        }
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    resp
}
