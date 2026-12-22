use egui::{
    vec2, Align, Button, Color32, CornerRadius, Frame, Layout, Margin, RichText, Sense, Stroke, Ui,
};
use egui_charts::{
    config::DrawingToolType,
    icons::{icons, Icon},
    model::ChartType,
    widget::SeriesId,
};

use crate::shell::format_price;
use crate::theme::OrcaTheme;
use crate::views::alpha::split::{SplitGridMode, SplitSyncConfig, SplitSyncField};

pub(crate) const TOOLBAR_HEIGHT: f32 = 32.0;
pub(crate) const RANGE_HEIGHT: f32 = 26.0;
pub(crate) const BOTTOM_STRIP_HEIGHT: f32 = 24.0;
pub(crate) const DRAWING_RAIL_WIDTH: f32 = 38.0;
pub(crate) const TOOLS_RAIL_WIDTH: f32 = 36.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SidebarTab {
    Watchlist,
    AiAgent,
    News,
    Alerts,
    Dom,
}

impl SidebarTab {
    pub(crate) const ALL: [(Self, &'static str); 5] = [
        (Self::Watchlist, "WL"),
        (Self::AiAgent, "AI"),
        (Self::News, "NEWS"),
        (Self::Alerts, "ALRT"),
        (Self::Dom, "DOM"),
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BottomTab {
    Screener,
    PiaScript,
    Paper,
    Journal,
}

impl BottomTab {
    pub(crate) const ALL: [(Self, &'static str); 4] = [
        (Self::Screener, "SCREENER"),
        (Self::PiaScript, "PIASCRIPT"),
        (Self::Paper, "PAPER TRADING"),
        (Self::Journal, "JOURNAL"),
    ];
}

pub(crate) enum Action {
    Symbols,
    Help,
    OpenSettings,
    Timeframe(&'static str),
    ChartType(ChartType),
    AddStudy(String),
    RemoveStudy(SeriesId),
    RemoveAllStudies,
    Preset(bool),
    ToggleSidebar(SidebarTab),
    ToggleBottom(BottomTab),
    CloseBottom,
    Drawing(Option<DrawingToolType>),
    Erase,
    RemoveDrawing,
    Magnet,
    LockDrawings,
    HideDrawings,
    Undo,
    Redo,
    Replay,
    Save,
    Snapshot,
    Fullscreen,
    ToggleFootprint,
    ToggleSessionVp,
    ToggleCvd,
    DetachChart,
    SetSplitMode(SplitGridMode),
    ToggleSplitSync(SplitSyncField),
    Range(Range),
    GoToDate,
    Latest,
    Zoom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Range {
    Days(i64),
    YearToDate,
    All,
}

const TIMEFRAMES: [(&str, &str); 10] = [
    ("1m", "1"),
    ("3m", "3"),
    ("5m", "5"),
    ("15m", "15"),
    ("30m", "30"),
    ("1h", "60"),
    ("2h", "120"),
    ("4h", "240"),
    ("1D", "1D"),
    ("1W", "1W"),
];

const QUICK_TIMEFRAMES: [(&str, &str); 6] = [
    ("1m", "1"),
    ("5m", "5"),
    ("15m", "15"),
    ("1h", "60"),
    ("4h", "240"),
    ("1D", "1D"),
];

const CHART_TYPES: [(&str, ChartType, Icon); 6] = [
    ("Bars", ChartType::Bars, icons::CHART_BARS),
    ("Candles", ChartType::Candles, icons::CHART_CANDLES),
    (
        "Hollow candles",
        ChartType::HollowCandles,
        icons::CHART_HOLLOW_CANDLES,
    ),
    ("Line", ChartType::Line, icons::CHART_LINE),
    ("Area", ChartType::Area, icons::CHART_AREA),
    ("Heikin Ashi", ChartType::Heikin, icons::CHART_HEIKIN_ASHI),
];

pub(crate) struct Toolbar<'a> {
    pub symbol: &'a str,
    pub timeframe: &'a str,
    pub last_price: Option<f64>,
    pub pct_24h: Option<f64>,
    pub chart_type: ChartType,
    pub active_studies: &'a [(SeriesId, String, bool)],
    pub available_studies: &'a [String],
    pub study_filter: &'a mut String,
    pub preset: bool,
    pub replay: bool,
    pub footprint_active: bool,
    pub footprint_supported: bool,
    pub show_session_vp: bool,
    pub show_cvd: bool,
    pub split_mode: SplitGridMode,
    pub split_sync: SplitSyncConfig,
}

pub(crate) fn icon_button(
    ui: &mut Ui,
    theme: &OrcaTheme,
    icon: Icon,
    label: &str,
    selected: bool,
    size: egui::Vec2,
) -> egui::Response {
    let mut btn = icon
        .as_button_square(16.0)
        .corner_radius(CornerRadius::same(2))
        .min_size(size)
        .selected(selected);
    if selected {
        btn = btn
            .fill(theme.sel())
            .stroke(Stroke::new(1.0, theme.accent_dim()));
    } else {
        btn = btn.frame_when_inactive(false);
    }
    let response = ui.add(btn);
    if response.enabled() {
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    }
    response.on_hover_text(label)
}

pub(crate) fn terminal_button<'a>(theme: &OrcaTheme, label: &'a str, selected: bool) -> Button<'a> {
    let mut text = RichText::new(label).size(10.5).monospace();
    text = if selected {
        text.strong().color(theme.accent())
    } else {
        text.color(theme.text_2())
    };
    let mut btn = Button::new(text)
        .corner_radius(CornerRadius::same(2))
        .min_size(vec2(24.0, 22.0))
        .selected(selected);
    if selected {
        btn = btn
            .fill(theme.sel())
            .stroke(Stroke::new(1.0, theme.accent_dim()));
    } else {
        btn = btn.frame_when_inactive(false);
    }
    btn
}

fn icon_text_button(theme: &OrcaTheme, icon: Icon, label: &str, selected: bool) -> Button<'static> {
    let mut text = RichText::new(label.to_owned()).size(10.5).monospace();
    text = if selected {
        text.strong().color(theme.accent())
    } else {
        text.color(theme.text_2())
    };
    let mut btn = icon
        .as_button_with_label(vec2(14.0, 14.0), text)
        .corner_radius(CornerRadius::same(2))
        .min_size(vec2(30.0, 22.0))
        .selected(selected);
    if selected {
        btn = btn
            .fill(theme.sel())
            .stroke(Stroke::new(1.0, theme.accent_dim()));
    } else {
        btn = btn.frame_when_inactive(false);
    }
    btn
}

fn separator(ui: &mut Ui, theme: &OrcaTheme) {
    let (rect, _) = ui.allocate_exact_size(vec2(1.0, 16.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, theme.line());
}

fn rail_divider(ui: &mut Ui, theme: &OrcaTheme) {
    ui.add_space(2.0);
    let (rect, _) = ui.allocate_exact_size(vec2(20.0, 1.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, theme.line());
    ui.add_space(2.0);
}

pub(crate) fn render_code_badge(
    ui: &mut Ui,
    theme: &OrcaTheme,
    code: &str,
    height: f32,
    fg: Color32,
) {
    let galley = ui
        .painter()
        .layout_no_wrap(code.to_owned(), egui::FontId::monospace(10.5), fg);
    let width = (galley.size().x + 14.0).max(40.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::ZERO, theme.code_bg());
    painter.line_segment(
        [rect.right_top(), rect.right_bottom()],
        Stroke::new(1.0, theme.line()),
    );
    painter.galley(
        egui::pos2(
            rect.center().x - galley.size().x * 0.5,
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        fg,
    );
}

pub(crate) fn toolbar(ui: &mut Ui, theme: &OrcaTheme, view: Toolbar<'_>) -> Option<Action> {
    let mut action = None;
    let total_w = ui.available_width();
    let compact = total_w < 1150.0;
    let inline_tf = total_w >= 1220.0;
    let bar_h = TOOLBAR_HEIGHT - 1.0;

    Frame::NONE
        .inner_margin(Margin {
            left: 0,
            right: 6,
            top: 0,
            bottom: 0,
        })
        .show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                ui.set_height(bar_h);
                ui.spacing_mut().item_spacing.x = 4.0;

                render_code_badge(ui, theme, "ALPHA", bar_h, theme.accent());

                let symbol = compact_symbol(view.symbol);
                let sym_btn = icons::QUICK_SEARCH
                    .as_button_with_label(
                        vec2(14.0, 14.0),
                        RichText::new(&symbol)
                            .size(11.0)
                            .strong()
                            .monospace()
                            .color(theme.text()),
                    )
                    .fill(theme.panel())
                    .stroke(Stroke::new(1.0, theme.line()))
                    .corner_radius(CornerRadius::same(2))
                    .min_size(vec2(108.0, 22.0));
                if ui
                    .add(sym_btn)
                    .on_hover_text(format!("{} · Switch symbol", view.symbol))
                    .clicked()
                {
                    action = Some(Action::Symbols);
                }

                if !compact {
                    if let Some(price) = view.last_price {
                        ui.label(
                            RichText::new(format_price(price))
                                .size(11.0)
                                .strong()
                                .monospace()
                                .color(theme.text()),
                        );
                    }
                    if let Some(pct) = view.pct_24h.filter(|p| p.is_finite()) {
                        let col = if pct >= 0.0 { theme.up() } else { theme.down() };
                        ui.label(
                            RichText::new(format!("{pct:+.2}%"))
                                .size(10.5)
                                .monospace()
                                .color(col),
                        );
                    }
                }

                separator(ui, theme);

                let timeframe = TIMEFRAMES
                    .iter()
                    .find_map(|(label, id)| (*id == view.timeframe).then_some(*label))
                    .unwrap_or(view.timeframe);
                if inline_tf {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    for (label, id) in QUICK_TIMEFRAMES {
                        if ui
                            .add(terminal_button(theme, label, view.timeframe == id))
                            .clicked()
                        {
                            action = Some(Action::Timeframe(id));
                        }
                    }
                    let extra_tf_label =
                        if QUICK_TIMEFRAMES.iter().any(|(_, id)| *id == view.timeframe) {
                            "▾".to_owned()
                        } else {
                            format!("{timeframe} ▾")
                        };
                    let tf = ui
                        .add(terminal_button(
                            theme,
                            &extra_tf_label,
                            !QUICK_TIMEFRAMES.iter().any(|(_, id)| *id == view.timeframe),
                        ))
                        .on_hover_text("All timeframes");
                    egui::Popup::menu(&tf).show(|ui| {
                        for (label, id) in TIMEFRAMES {
                            if ui.selectable_label(view.timeframe == id, label).clicked() {
                                action = Some(Action::Timeframe(id));
                                ui.close();
                            }
                        }
                    });
                    ui.spacing_mut().item_spacing.x = 4.0;
                } else {
                    let tf_label = format!("{timeframe} ▾");
                    let tf = ui
                        .add(terminal_button(theme, &tf_label, true))
                        .on_hover_text("Timeframe");
                    egui::Popup::menu(&tf).show(|ui| {
                        for (label, id) in TIMEFRAMES {
                            if ui.selectable_label(view.timeframe == id, label).clicked() {
                                action = Some(Action::Timeframe(id));
                                ui.close();
                            }
                        }
                    });
                }

                separator(ui, theme);

                let type_icon = CHART_TYPES
                    .iter()
                    .find_map(|(_, kind, icon)| (*kind == view.chart_type).then_some(*icon))
                    .unwrap_or(icons::CHART_CANDLES);
                let types =
                    icon_button(ui, theme, type_icon, "Chart style", false, vec2(26.0, 22.0));
                egui::Popup::menu(&types).show(|ui| {
                    for (label, kind, icon) in CHART_TYPES {
                        if ui
                            .add(icon_text_button(
                                theme,
                                icon,
                                label,
                                kind == view.chart_type,
                            ))
                            .clicked()
                        {
                            action = Some(Action::ChartType(kind));
                            ui.close();
                        }
                    }
                });

                separator(ui, theme);

                let ind_label = if view.active_studies.is_empty() {
                    "IND".to_owned()
                } else {
                    format!("IND ({})", view.active_studies.len())
                };
                let studies = ui
                    .add(icon_text_button(
                        theme,
                        icons::INDICATORS,
                        &ind_label,
                        !view.active_studies.is_empty(),
                    ))
                    .on_hover_text("Indicators & studies");
                egui::Popup::menu(&studies)
                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                    .show(|ui| {
                    ui.set_min_width(245.0);
                    if ui
                        .selectable_label(view.preset, "Alpha intraday preset")
                        .clicked()
                    {
                        action = Some(Action::Preset(!view.preset));
                    }
                    ui.separator();
                    if !view.active_studies.is_empty() {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!(
                                    "ACTIVE ON CHART ({})",
                                    view.active_studies.len()
                                ))
                                .size(10.0)
                                .strong()
                                .monospace()
                                .color(theme.muted()),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let clr = Button::new(
                                    RichText::new("CLEAR ALL")
                                        .size(9.5)
                                        .strong()
                                        .monospace()
                                        .color(theme.down()),
                                )
                                .frame_when_inactive(false)
                                .corner_radius(CornerRadius::same(2));
                                if ui.add(clr).clicked() {
                                    action = Some(Action::RemoveAllStudies);
                                }
                            });
                        });
                        for (id, name, is_preset) in view.active_studies {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                ui.label(RichText::new(name).size(11.0).color(theme.text()));
                                if *is_preset {
                                    ui.label(
                                        RichText::new("[PRESET]")
                                            .size(9.0)
                                            .monospace()
                                            .color(theme.muted()),
                                    );
                                }
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let rm = Button::new(
                                        RichText::new("×").size(13.0).strong().color(theme.down()),
                                    )
                                    .frame_when_inactive(false)
                                    .corner_radius(CornerRadius::same(2))
                                    .min_size(vec2(20.0, 18.0));
                                    if ui.add(rm).on_hover_text(format!("Remove {name}")).clicked()
                                    {
                                        action = Some(Action::RemoveStudy(*id));
                                    }
                                });
                            });
                        }
                        ui.separator();
                    }
                    ui.add(
                        egui::TextEdit::singleline(view.study_filter)
                            .desired_width(f32::INFINITY)
                            .hint_text("Search indicators…")
                            .font(egui::FontId::monospace(10.5)),
                    );
                    let q = view.study_filter.trim().to_ascii_lowercase();
                    ui.add_space(3.0);
                    egui::ScrollArea::vertical()
                        .max_height(260.0)
                        .show(ui, |ui| {
                            for name in view.available_studies {
                                if !q.is_empty() && !name.to_ascii_lowercase().contains(&q) {
                                    continue;
                                }
                                if ui.button(name).clicked() {
                                    action = Some(Action::AddStudy(name.clone()));
                                    ui.close();
                                }
                            }
                        });
                });

                separator(ui, theme);

                if ui
                    .add(icon_text_button(
                        theme,
                        icons::REPLAY,
                        "REPLAY",
                        view.replay,
                    ))
                    .on_hover_text("Bar replay")
                    .clicked()
                {
                    action = Some(Action::Replay);
                }
                for (icon, label, next) in [
                    (icons::UNDO, "Undo", Action::Undo),
                    (icons::REDO, "Redo", Action::Redo),
                ] {
                    if icon_button(ui, theme, icon, label, false, vec2(24.0, 22.0)).clicked() {
                        action = Some(next);
                    }
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    for (icon, label, next) in [
                        (icons::FULLSCREEN, "Toggle fullscreen", Action::Fullscreen),
                        (icons::CAMERA, "Export chart PNG", Action::Snapshot),
                    ] {
                        if icon_button(ui, theme, icon, label, false, vec2(24.0, 22.0)).clicked() {
                            action = Some(next);
                        }
                    }
                    if ui
                        .add(terminal_button(theme, "POP", false))
                        .on_hover_text("Detach chart into an independent window")
                        .clicked()
                    {
                        action = Some(Action::DetachChart);
                    }
                    let layout_label = format!("{} v", view.split_mode.short_label());
                    let layout_btn = ui
                        .add(terminal_button(
                            theme,
                            &layout_label,
                            view.split_mode != SplitGridMode::Single,
                        ))
                        .on_hover_text("Multi-chart split layout and sync controls");
                    egui::Popup::menu(&layout_btn)
                        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                        .show(|ui| {
                        ui.set_min_width(178.0);
                        ui.label(
                            RichText::new("SPLIT LAYOUT")
                                .size(10.0)
                                .strong()
                                .monospace()
                                .color(theme.muted()),
                        );
                        for mode in SplitGridMode::ALL {
                            if ui
                                .selectable_label(view.split_mode == mode, mode.menu_label())
                                .clicked()
                            {
                                action = Some(Action::SetSplitMode(mode));
                                ui.close();
                            }
                        }
                        ui.separator();
                        ui.label(
                            RichText::new("PANE SYNC")
                                .size(10.0)
                                .strong()
                                .monospace()
                                .color(theme.muted()),
                        );
                        for (field, label, active) in [
                            (
                                SplitSyncField::Symbol,
                                "Sync Symbol",
                                view.split_sync.sync_symbol,
                            ),
                            (
                                SplitSyncField::Crosshair,
                                "Sync Crosshair",
                                view.split_sync.sync_crosshair,
                            ),
                            (
                                SplitSyncField::TimeRange,
                                "Sync Time Range",
                                view.split_sync.sync_time_range,
                            ),
                        ] {
                            let mark = if active { "[x]" } else { "[ ]" };
                            if ui
                                .selectable_label(active, format!("{mark} {label}"))
                                .clicked()
                            {
                                action = Some(Action::ToggleSplitSync(field));
                            }
                        }
                    });
                    let fp_hint = if view.footprint_supported {
                        "Toggle Footprint orderflow cluster view"
                    } else {
                        "Footprint preview supports BTC / ETH / SOL feeds"
                    };
                    if ui
                        .add(terminal_button(theme, "FP", view.footprint_active))
                        .on_hover_text(fp_hint)
                        .clicked()
                    {
                        action = Some(Action::ToggleFootprint);
                    }
                    let flow_active = view.show_session_vp || view.show_cvd;
                    let flow_btn = ui
                        .add(terminal_button(theme, "FLOW v", flow_active))
                        .on_hover_text("Orderflow overlays: Session Volume Profile & CVD");
                    egui::Popup::menu(&flow_btn)
                        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                        .show(|ui| {
                        ui.set_min_width(248.0);
                        ui.label(
                            RichText::new("ORDERFLOW OVERLAYS")
                                .size(10.0)
                                .strong()
                                .monospace()
                                .color(theme.muted()),
                        );
                        let vp_mark = if view.show_session_vp { "[x]" } else { "[ ]" };
                        if ui
                            .selectable_label(
                                view.show_session_vp,
                                format!("{vp_mark} Session Volume Profile (POC/VAH/VAL)"),
                            )
                            .clicked()
                        {
                            action = Some(Action::ToggleSessionVp);
                        }
                        let cvd_mark = if view.show_cvd { "[x]" } else { "[ ]" };
                        if ui
                            .selectable_label(
                                view.show_cvd,
                                format!("{cvd_mark} Cumulative Volume Delta (CVD)"),
                            )
                            .clicked()
                        {
                            action = Some(Action::ToggleCvd);
                        }
                        ui.separator();
                        if ui.button("Open DOM Ladder").clicked() {
                            action = Some(Action::ToggleSidebar(SidebarTab::Dom));
                            ui.close();
                        }
                    });
                    if ui
                        .add(terminal_button(theme, "SAVE", false))
                        .on_hover_text("Save chart drawings and indicators locally")
                        .clicked()
                    {
                        action = Some(Action::Save);
                    }
                });
            });
        });
    action
}

fn compact_symbol(symbol: &str) -> String {
    if symbol.chars().count() > 15 {
        format!("{}…", symbol.chars().take(14).collect::<String>())
    } else {
        symbol.to_owned()
    }
}

pub(crate) fn drawing_rail(
    ui: &mut Ui,
    theme: &OrcaTheme,
    current: Option<DrawingToolType>,
    magnet: bool,
    locked: bool,
    hidden: bool,
) -> Option<Action> {
    use DrawingToolType as Tool;
    let mut action = None;
    ui.vertical_centered(|ui| {
        ui.spacing_mut().item_spacing.y = 3.0;
        ui.add_space(4.0);
        for (icon, label, tool) in [
            (icons::CROSSHAIR, "Crosshair", None),
            (icons::TREND_LINE, "Trend line", Some(Tool::TrendLine)),
            (
                icons::FIB_RETRACEMENT,
                "Fibonacci retracement",
                Some(Tool::FibonacciRetracement),
            ),
            (
                icons::XABCD_PATTERN,
                "XABCD pattern",
                Some(Tool::XABCDPattern),
            ),
            (
                icons::LONG_POSITION,
                "Long position measurement",
                Some(Tool::LongPos),
            ),
            (icons::BRUSH, "Brush", Some(Tool::Brush)),
            (icons::TEXT, "Text", Some(Tool::TextLabel)),
            (icons::EMOJI_ICON, "Chart icon", Some(Tool::FontIcon)),
        ] {
            if icon_button(ui, theme, icon, label, current == tool, vec2(28.0, 26.0)).clicked() {
                action = Some(Action::Drawing(tool.filter(|_| current != tool)));
            }
        }
        rail_divider(ui, theme);
        for (icon, label, selected, next) in [
            (
                icons::MEASURE,
                "Measure",
                current == Some(Tool::Measure),
                Action::Drawing(Some(Tool::Measure)),
            ),
            (icons::ZOOM_IN, "Zoom in", false, Action::Zoom),
            (
                icons::MAGNET,
                "Snap drawings to price",
                magnet,
                Action::Magnet,
            ),
            (
                if locked { icons::LOCK } else { icons::UNLOCK },
                "Lock drawings",
                locked,
                Action::LockDrawings,
            ),
            (
                if hidden { icons::EYE_HIDE } else { icons::EYE },
                "Hide drawings",
                hidden,
                Action::HideDrawings,
            ),
            (
                icons::ERASER,
                "Erase drawings by clicking",
                current == Some(Tool::Eraser),
                Action::Erase,
            ),
            (
                icons::TRASH,
                "Delete selected drawings",
                false,
                Action::RemoveDrawing,
            ),
        ] {
            if icon_button(ui, theme, icon, label, selected, vec2(28.0, 26.0)).clicked() {
                action = Some(next);
            }
        }
    });
    action
}

pub(crate) fn tools_rail(
    ui: &mut Ui,
    theme: &OrcaTheme,
    active_sidebar: Option<SidebarTab>,
    ai_busy: bool,
) -> Option<Action> {
    let mut action = None;
    let total_rect = ui.available_rect_before_wrap();
    ui.vertical_centered(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.add_space(4.0);
        for (icon, label, target) in [
            (
                icons::WIDGET_BAR_WATCHLIST,
                "Watchlist (Right Sidebar)",
                SidebarTab::Watchlist,
            ),
            (
                icons::WIDGET_BAR_CHATS,
                "AI Market Intelligence (Right Sidebar)",
                SidebarTab::AiAgent,
            ),
            (
                icons::WIDGET_BAR_NEWS,
                "News Wire (Right Sidebar)",
                SidebarTab::News,
            ),
            (
                icons::ALERTS,
                "Price Alerts (Right Sidebar)",
                SidebarTab::Alerts,
            ),
            (
                icons::CHART_BARS,
                "DOM Ladder & Order Flow (Right Sidebar)",
                SidebarTab::Dom,
            ),
        ] {
            let resp = icon_button(
                ui,
                theme,
                icon,
                label,
                active_sidebar == Some(target),
                vec2(28.0, 26.0),
            );
            if target == SidebarTab::AiAgent && ai_busy {
                ui.painter().circle_filled(
                    egui::pos2(resp.rect.right() - 4.0, resp.rect.top() + 4.0),
                    2.5,
                    theme.accent(),
                );
            }
            if resp.clicked() {
                action = Some(Action::ToggleSidebar(target));
            }
        }
    });

    // Bottom utility icons (Help & Settings) pinned to bottom of right icon rail
    let bottom_rect = egui::Rect::from_min_max(
        egui::pos2(
            total_rect.left(),
            (total_rect.bottom() - 68.0).max(total_rect.top()),
        ),
        total_rect.max,
    );
    let mut bot_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("tools_rail_bottom")
            .max_rect(bottom_rect)
            .layout(Layout::bottom_up(Align::Center)),
    );
    bot_ui.spacing_mut().item_spacing.y = 4.0;
    bot_ui.add_space(4.0);
    if icon_button(
        &mut bot_ui,
        theme,
        icons::SETTINGS_NUT,
        "Terminal Settings (F8)",
        false,
        vec2(28.0, 26.0),
    )
    .clicked()
    {
        action = Some(Action::OpenSettings);
    }
    if icon_button(
        &mut bot_ui,
        theme,
        icons::WIDGET_BAR_HELP,
        "Help",
        false,
        vec2(28.0, 26.0),
    )
    .clicked()
    {
        action = Some(Action::Help);
    }
    rail_divider(&mut bot_ui, theme);

    action
}

pub(crate) fn range_bar(
    ui: &mut Ui,
    theme: &OrcaTheme,
    selected: Option<Range>,
    data_span: i64,
    status: &str,
    message: Option<&str>,
) -> Option<Action> {
    let mut action = None;
    Frame::NONE
        .inner_margin(Margin::symmetric(8, 0))
        .show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                ui.set_height(RANGE_HEIGHT - 1.0);
                ui.spacing_mut().item_spacing.x = 2.0;
                for (label, range) in [
                    ("1D", Range::Days(1)),
                    ("5D", Range::Days(5)),
                    ("1M", Range::Days(30)),
                    ("3M", Range::Days(90)),
                    ("6M", Range::Days(180)),
                    ("YTD", Range::YearToDate),
                    ("1Y", Range::Days(365)),
                    ("5Y", Range::Days(1825)),
                    ("ALL", Range::All),
                ] {
                    let enabled = match range {
                        Range::Days(days) => data_span >= days * 86_400,
                        Range::YearToDate | Range::All => data_span > 0,
                    };
                    if ui
                        .add_enabled(
                            enabled,
                            terminal_button(theme, label, selected == Some(range)),
                        )
                        .on_disabled_hover_text("Not enough loaded history for this range")
                        .clicked()
                    {
                        action = Some(Action::Range(range));
                    }
                }
                separator(ui, theme);
                if icon_button(
                    ui,
                    theme,
                    icons::GO_TO_DATE,
                    "Go to date",
                    false,
                    vec2(24.0, 20.0),
                )
                .clicked()
                {
                    action = Some(Action::GoToDate);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if ui
                        .add(terminal_button(theme, "LATEST", false))
                        .on_hover_text("Return to the most recent candle")
                        .clicked()
                    {
                        action = Some(Action::Latest);
                    }
                    separator(ui, theme);
                    let (status_label, status_color) = match status {
                        "Replay" | "REPLAY" => ("REPLAY", theme.warn()),
                        "Live" | "LIVE" => ("LIVE", theme.up()),
                        "Sample data" | "SAMPLE" => ("SAMPLE", theme.muted()),
                        _ => ("HISTORY", theme.text_2()),
                    };
                    ui.label(
                        RichText::new(status_label)
                            .size(10.0)
                            .strong()
                            .monospace()
                            .color(status_color),
                    );
                    if let Some(message) = message {
                        ui.add(
                            egui::Label::new(
                                RichText::new(message)
                                    .size(10.5)
                                    .monospace()
                                    .color(theme.text_2()),
                            )
                            .truncate(),
                        );
                    }
                });
            });
        });
    action
}

pub(crate) fn bottom_dock_strip(
    ui: &mut Ui,
    theme: &OrcaTheme,
    active: Option<BottomTab>,
) -> Option<Action> {
    let mut action = None;
    let hdr_h = BOTTOM_STRIP_HEIGHT;
    let hdr_w = ui.available_width().max(1.0);
    let (hdr_rect, _) = ui.allocate_exact_size(vec2(hdr_w, hdr_h), Sense::hover());
    ui.painter()
        .rect_filled(hdr_rect, CornerRadius::ZERO, theme.bar_2());
    if active.is_some() {
        ui.painter().line_segment(
            [hdr_rect.left_bottom(), hdr_rect.right_bottom()],
            Stroke::new(1.0, theme.line()),
        );
    }

    let mut hdr_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("alpha_bottom_strip_hdr")
            .max_rect(hdr_rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    hdr_ui.set_clip_rect(hdr_rect.intersect(ui.clip_rect()));
    hdr_ui.spacing_mut().item_spacing.x = 2.0;
    hdr_ui.add_space(6.0);

    for (tab, label) in BottomTab::ALL {
        let is_active = active == Some(tab);
        let mut text = RichText::new(label).size(10.0).monospace();
        text = if is_active {
            text.strong().color(theme.text())
        } else {
            text.color(theme.muted())
        };
        let btn = Button::new(text)
            .frame_when_inactive(false)
            .corner_radius(CornerRadius::ZERO)
            .min_size(vec2(52.0, hdr_h - 1.0));
        let resp = hdr_ui.add(btn);
        if is_active {
            hdr_ui.painter().rect_filled(
                egui::Rect::from_min_size(
                    egui::pos2(resp.rect.left(), hdr_rect.bottom() - 2.0),
                    vec2(resp.rect.width(), 2.0),
                ),
                CornerRadius::ZERO,
                theme.accent(),
            );
        }
        if resp.clicked() {
            action = Some(Action::ToggleBottom(tab));
        }
    }

    if active.is_some() {
        hdr_ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_space(4.0);
            if icon_button(
                ui,
                theme,
                icons::CLOSE,
                "Collapse bottom panel",
                false,
                vec2(20.0, 18.0),
            )
            .clicked()
            {
                action = Some(Action::CloseBottom);
            }
        });
    }

    action
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find_widget_center(output: &egui::FullOutput, role: egui::Role, needle: &str) -> egui::Pos2 {
        let tree = output
            .platform_output
            .accesskit_update
            .as_ref()
            .expect("accesskit tree");
        for (_, node) in &tree.nodes {
            if node.role() == role {
                let label = node
                    .label()
                    .or_else(|| node.placeholder())
                    .unwrap_or_default();
                if label.contains(needle) {
                    let b = node.bounds().expect("widget bounds");
                    return egui::pos2(((b.x0 + b.x1) * 0.5) as f32, ((b.y0 + b.y1) * 0.5) as f32);
                }
            }
        }
        panic!("could not find {role:?} containing {needle:?}");
    }

    fn run_toolbar_frame(
        ctx: &egui::Context,
        theme: &OrcaTheme,
        study_filter: &mut String,
        available: &[String],
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                vec2(1280.0, 720.0),
            )),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            egui::Panel::top("test_alpha_tb")
                .exact_size(TOOLBAR_HEIGHT)
                .show(ui, |ui| {
                    let _ = toolbar(
                        ui,
                        theme,
                        Toolbar {
                            symbol: "BTCUSDT_PERP",
                            timeframe: "1h",
                            last_price: Some(60000.0),
                            pct_24h: Some(1.2),
                            chart_type: ChartType::Candles,
                            active_studies: &[],
                            available_studies: available,
                            study_filter,
                            preset: false,
                            replay: false,
                            footprint_active: false,
                            footprint_supported: true,
                            show_session_vp: false,
                            show_cvd: false,
                            split_mode: SplitGridMode::Single,
                            split_sync: SplitSyncConfig::default(),
                        },
                    );
                });
        });
        out.textures_delta.clear();
        out
    }

    #[test]
    fn indicator_popup_stays_open_when_clicking_and_typing_in_search() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let theme = OrcaTheme::default();
        let available = vec!["ATR".to_string(), "EMA".to_string(), "RSI".to_string()];
        let mut filter = String::new();

        let out = run_toolbar_frame(&ctx, &theme, &mut filter, &available, vec![]);
        let ind_pos = find_widget_center(&out, egui::Role::Button, "IND");

        // Open IND popup by clicking the IND button
        let click_ind = vec![
            egui::Event::PointerMoved(ind_pos),
            egui::Event::PointerButton {
                pos: ind_pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
            egui::Event::PointerButton {
                pos: ind_pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            },
        ];
        let _ = run_toolbar_frame(&ctx, &theme, &mut filter, &available, click_ind);
        let out_open = run_toolbar_frame(&ctx, &theme, &mut filter, &available, vec![]);
        let search_pos = find_widget_center(&out_open, egui::Role::TextInput, "Search indicators");

        // Click inside search input and type text on the next frame
        let click_search = vec![
            egui::Event::PointerMoved(search_pos),
            egui::Event::PointerButton {
                pos: search_pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
            egui::Event::PointerButton {
                pos: search_pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            },
        ];
        let _ = run_toolbar_frame(&ctx, &theme, &mut filter, &available, click_search);
        let _ = run_toolbar_frame(
            &ctx,
            &theme,
            &mut filter,
            &available,
            vec![egui::Event::Text("rsi".to_string())],
        );
        let out_after = run_toolbar_frame(&ctx, &theme, &mut filter, &available, vec![]);

        // Popup must remain open and accept the typed filter
        let _ = find_widget_center(&out_after, egui::Role::TextInput, "Search indicators");
        assert_eq!(filter, "rsi");
    }
}
