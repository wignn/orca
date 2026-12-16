use egui::{vec2, Align, Button, Frame, Layout, Margin, RichText, Sense, Stroke, Ui};
use egui_charts::{
    config::DrawingToolType,
    icons::{icons, Icon},
    model::ChartType,
    widget::SeriesId,
};

use crate::shell::{ViewId, VIEW_NAVIGATION};
use crate::theme::{OrcaTheme, ResolvedTheme};

pub(crate) const TOOLBAR_HEIGHT: f32 = 40.0;
pub(crate) const RANGE_HEIGHT: f32 = 39.0;
pub(crate) const DRAWING_RAIL_WIDTH: f32 = 55.0;
pub(crate) const TOOLS_RAIL_WIDTH: f32 = 45.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AlphaPanel {
    PiaScript,
    Screener,
    Paper,
    Alerts,
}

impl AlphaPanel {
    pub(crate) const ALL: [(Self, &'static str); 4] = [
        (Self::PiaScript, "PiaScript"),
        (Self::Screener, "Screener"),
        (Self::Paper, "Paper Trading"),
        (Self::Alerts, "Alerts"),
    ];
}

pub(crate) enum Action {
    Navigate(ViewId),
    Command,
    Symbols,
    Account,
    Help,
    Timeframe(&'static str),
    ChartType(ChartType),
    AddStudy(String),
    RemoveStudy(SeriesId),
    Preset(bool),
    Panel(AlphaPanel),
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
    Range(Range),
    GoToDate,
    Latest,
    Zoom,
    ToggleTheme,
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
    pub chart_type: ChartType,
    pub active_studies: &'a [(SeriesId, String)],
    pub available_studies: &'a [String],
    pub preset: bool,
    pub panel: Option<AlphaPanel>,
    pub replay: bool,
    pub research_enabled: bool,
}

pub(crate) fn icon_button(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    selected: bool,
    width: f32,
) -> egui::Response {
    let response = ui.add(
        icon.as_button_square(22.0)
            .frame_when_inactive(false)
            .selected(selected)
            .min_size(vec2(width, 30.0)),
    );
    if response.enabled() {
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    }
    response.on_hover_text(label)
}

fn text_button(label: &str) -> Button<'_> {
    Button::new(RichText::new(label).size(13.0))
        .frame_when_inactive(false)
        .min_size(vec2(26.0, 28.0))
}

fn icon_text_button(icon: Icon, label: &str) -> Button<'static> {
    icon.as_button_with_label(vec2(20.0, 20.0), RichText::new(label.to_owned()).size(13.0))
        .frame_when_inactive(false)
        .min_size(vec2(32.0, 28.0))
}

fn separator(ui: &mut Ui, theme: &OrcaTheme) {
    let (rect, _) = ui.allocate_exact_size(vec2(1.0, 21.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, theme.line_2());
}

fn menu_item(ui: &mut Ui, label: &str, next: Action, action: &mut Option<Action>) {
    if ui.button(label).clicked() {
        *action = Some(next);
        ui.close();
    }
}

pub(crate) fn toolbar(ui: &mut Ui, theme: &OrcaTheme, view: Toolbar<'_>) -> Option<Action> {
    let mut action = None;
    let compact = ui.available_width() < 1150.0;
    Frame::NONE
        .inner_margin(Margin::symmetric(6, 0))
        .show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                ui.set_height(TOOLBAR_HEIGHT - 1.0);
                ui.spacing_mut().item_spacing.x = 4.0;
                let menu = icon_button(ui, icons::MENU, "Workspace menu", false, 36.0);
                egui::Popup::menu(&menu).show(|ui| {
                    for entry in VIEW_NAVIGATION {
                        let label = match entry.id {
                            ViewId::Monitor => "Monitor",
                            ViewId::Alpha => "ORCA Alpha",
                            ViewId::Heatmap => "Heatmap",
                            ViewId::GlobalMap => "Global Map",
                            ViewId::News => "News",
                            ViewId::SystemLog => "System Log",
                            ViewId::Settings => "Settings",
                            ViewId::Research => "Research",
                        };
                        menu_item(
                            ui,
                            &format!("{}  {label}", entry.fkey),
                            Action::Navigate(entry.id),
                            &mut action,
                        );
                    }
                    if view.research_enabled {
                        menu_item(
                            ui,
                            "Research",
                            Action::Navigate(ViewId::Research),
                            &mut action,
                        );
                    }
                    ui.separator();
                    menu_item(ui, "Command line  /", Action::Command, &mut action);
                    menu_item(ui, "Account", Action::Account, &mut action);
                    menu_item(ui, "Help", Action::Help, &mut action);
                });
                let symbol = compact_symbol(view.symbol);
                if ui
                    .add(
                        icon_text_button(icons::QUICK_SEARCH, &symbol)
                            .fill(theme.panel())
                            .corner_radius(14)
                            .min_size(vec2(125.0, 27.0)),
                    )
                    .on_hover_text(view.symbol)
                    .clicked()
                {
                    action = Some(Action::Symbols);
                }
                if icon_button(ui, icons::COMPARE_ADD, "Find another symbol", false, 30.0).clicked()
                {
                    action = Some(Action::Symbols);
                }
                separator(ui, theme);
                let timeframe = TIMEFRAMES
                    .iter()
                    .find_map(|(label, id)| (*id == view.timeframe).then_some(*label))
                    .unwrap_or(view.timeframe);
                let tf = ui.add(text_button(timeframe)).on_hover_text("Timeframe");
                egui::Popup::menu(&tf).show(|ui| {
                    for (label, id) in TIMEFRAMES {
                        if ui.selectable_label(view.timeframe == id, label).clicked() {
                            action = Some(Action::Timeframe(id));
                            ui.close();
                        }
                    }
                });
                separator(ui, theme);
                let type_icon = CHART_TYPES
                    .iter()
                    .find_map(|(_, kind, icon)| (*kind == view.chart_type).then_some(*icon))
                    .unwrap_or(icons::CHART_CANDLES);
                let types = icon_button(ui, type_icon, "Chart type", false, 34.0);
                egui::Popup::menu(&types).show(|ui| {
                    for (label, kind, icon) in CHART_TYPES {
                        if ui
                            .add(icon_text_button(icon, label).selected(kind == view.chart_type))
                            .clicked()
                        {
                            action = Some(Action::ChartType(kind));
                            ui.close();
                        }
                    }
                });
                separator(ui, theme);
                let studies = ui.add(icon_text_button(icons::INDICATORS, "Indicators"));
                egui::Popup::menu(&studies).show(|ui| {
                    ui.set_min_width(220.0);
                    if ui
                        .selectable_label(view.preset, "Alpha study preset")
                        .clicked()
                    {
                        action = Some(Action::Preset(!view.preset));
                    }
                    ui.separator();
                    if !view.active_studies.is_empty() {
                        ui.label(RichText::new("On this chart").color(theme.muted()));
                        for (id, name) in view.active_studies {
                            if ui.button(format!("Remove {name}")).clicked() {
                                action = Some(Action::RemoveStudy(*id));
                            }
                        }
                        ui.separator();
                    }
                    egui::ScrollArea::vertical()
                        .max_height(270.0)
                        .show(ui, |ui| {
                            for name in view.available_studies {
                                if ui.button(name).clicked() {
                                    action = Some(Action::AddStudy(name.clone()));
                                    ui.close();
                                }
                            }
                        });
                });
                let tools = icon_button(
                    ui,
                    icons::LAYOUT_GRID,
                    "Alpha tools",
                    view.panel.is_some(),
                    30.0,
                );
                egui::Popup::menu(&tools).show(|ui| {
                    for (panel, name) in AlphaPanel::ALL {
                        menu_item(ui, name, Action::Panel(panel), &mut action);
                    }
                });
                separator(ui, theme);
                if ui
                    .add(
                        icon_text_button(icons::ALERTS, "Alert")
                            .selected(view.panel == Some(AlphaPanel::Alerts)),
                    )
                    .clicked()
                {
                    action = Some(Action::Panel(AlphaPanel::Alerts));
                }
                if ui
                    .add(icon_text_button(icons::REPLAY, "Replay").selected(view.replay))
                    .clicked()
                {
                    action = Some(Action::Replay);
                }
                separator(ui, theme);
                for (icon, label, next) in [
                    (icons::UNDO, "Undo", Action::Undo),
                    (icons::REDO, "Redo", Action::Redo),
                ] {
                    if icon_button(ui, icon, label, false, 29.0).clicked() {
                        action = Some(next);
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add(
                            text_button("Trade")
                                .selected(view.panel == Some(AlphaPanel::Paper))
                                .stroke(Stroke::new(1.0, theme.line()))
                                .corner_radius(14)
                                .min_size(vec2(56.0, 27.0)),
                        )
                        .on_hover_text("Paper trading")
                        .clicked()
                    {
                        action = Some(Action::Panel(AlphaPanel::Paper));
                    }
                    for (icon, label, next) in [
                        (icons::CAMERA, "Export chart PNG", Action::Snapshot),
                        (icons::FULLSCREEN, "Toggle fullscreen", Action::Fullscreen),
                        (
                            icons::SETTINGS_NUT,
                            "Settings",
                            Action::Navigate(ViewId::Settings),
                        ),
                    ] {
                        if icon_button(ui, icon, label, false, 30.0).clicked() {
                            action = Some(next);
                        }
                    }
                    separator(ui, theme);
                    if ui
                        .add(text_button("Save"))
                        .on_hover_text("Save chart drawings and indicators locally")
                        .clicked()
                    {
                        action = Some(Action::Save);
                    }
                    if !compact {
                        let layout = ui.add(icon_text_button(icons::LAYOUT_SINGLE, "Intraday"));
                        egui::Popup::menu(&layout).show(|ui| {
                            menu_item(
                                ui,
                                "Intraday study preset",
                                Action::Preset(true),
                                &mut action,
                            );
                            menu_item(
                                ui,
                                "Price chart without preset",
                                Action::Preset(false),
                                &mut action,
                            );
                        });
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
    current: Option<DrawingToolType>,
    magnet: bool,
    locked: bool,
    hidden: bool,
) -> Option<Action> {
    use DrawingToolType as Tool;
    let mut action = None;
    ui.vertical_centered(|ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        ui.add_space(3.0);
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
            if icon_button(ui, icon, label, current == tool, 36.0).clicked() {
                action = Some(Action::Drawing(tool.filter(|_| current != tool)));
            }
        }
        ui.separator();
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
            if icon_button(ui, icon, label, selected, 36.0).clicked() {
                action = Some(next);
            }
        }
    });
    action
}

pub(crate) fn tools_rail(ui: &mut Ui, panel: Option<AlphaPanel>) -> Option<Action> {
    let mut action = None;
    ui.vertical_centered(|ui| {
        ui.spacing_mut().item_spacing.y = 11.0;
        ui.add_space(5.0);
        for (icon, label, target, next) in [
            (
                icons::WIDGET_BAR_WATCHLIST,
                "Find symbols",
                None,
                Action::Symbols,
            ),
            (
                icons::ALERTS,
                "Price alerts",
                Some(AlphaPanel::Alerts),
                Action::Panel(AlphaPanel::Alerts),
            ),
            (
                icons::WIDGET_BAR_LAYERS,
                "PiaScript",
                Some(AlphaPanel::PiaScript),
                Action::Panel(AlphaPanel::PiaScript),
            ),
        ] {
            if icon_button(ui, icon, label, target.is_some() && target == panel, 36.0).clicked() {
                action = Some(next);
            }
        }
        ui.add_space((ui.available_height() - 314.0).max(8.0));
        for (icon, label, target, next) in [
            (
                icons::WIDGET_BAR_SCREENER,
                "Screener",
                Some(AlphaPanel::Screener),
                Action::Panel(AlphaPanel::Screener),
            ),
            (
                icons::SETTINGS_TRADING,
                "Paper trading",
                Some(AlphaPanel::Paper),
                Action::Panel(AlphaPanel::Paper),
            ),
            (
                icons::WIDGET_BAR_CALENDAR,
                "Go to date",
                None,
                Action::GoToDate,
            ),
            (
                icons::WIDGET_BAR_NEWS,
                "News",
                None,
                Action::Navigate(ViewId::News),
            ),
            (
                icons::WIDGET_BAR_NOTIFICATIONS,
                "Alerts",
                Some(AlphaPanel::Alerts),
                Action::Panel(AlphaPanel::Alerts),
            ),
            (
                icons::WIDGET_BAR_PRODUCTS,
                "Monitor",
                None,
                Action::Navigate(ViewId::Monitor),
            ),
            (icons::WIDGET_BAR_HELP, "Help", None, Action::Help),
        ] {
            if icon_button(ui, icon, label, target.is_some() && target == panel, 36.0).clicked() {
                action = Some(next);
            }
        }
    });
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
                    ("All", Range::All),
                ] {
                    let enabled = match range {
                        Range::Days(days) => data_span >= days * 86_400,
                        Range::YearToDate | Range::All => data_span > 0,
                    };
                    if ui
                        .add_enabled(
                            enabled,
                            text_button(label).selected(selected == Some(range)),
                        )
                        .on_disabled_hover_text("Not enough loaded history for this range")
                        .clicked()
                    {
                        action = Some(Action::Range(range));
                    }
                }
                separator(ui, theme);
                if icon_button(ui, icons::GO_TO_DATE, "Go to date", false, 34.0).clicked() {
                    action = Some(Action::GoToDate);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let label = if theme.resolved() == ResolvedTheme::Dark {
                        "Dark"
                    } else {
                        "Light"
                    };
                    if ui
                        .add(text_button(label))
                        .on_hover_text("Toggle light or dark theme")
                        .clicked()
                    {
                        action = Some(Action::ToggleTheme);
                    }
                    if ui
                        .add(text_button("Latest"))
                        .on_hover_text("Return to the most recent candle")
                        .clicked()
                    {
                        action = Some(Action::Latest);
                    }
                    separator(ui, theme);
                    ui.label(RichText::new(status).size(11.0).color(theme.muted()));
                    if let Some(message) = message {
                        ui.add(
                            egui::Label::new(
                                RichText::new(message).size(11.0).color(theme.text_2()),
                            )
                            .truncate(),
                        );
                    }
                });
            });
        });
    action
}
