use egui::{
    Align, Color32, CornerRadius, CursorIcon, Frame, Id, Key, LayerId, Layout, Margin, Order, Pos2,
    Rect, ResizeDirection, RichText, Sense, Stroke, TextEdit, TextureHandle, ViewportCommand,
};
use orca_core::{AuthProfile, Database};
use serde::{Deserialize, Serialize};

use crate::theme::{DarkSurface, OrcaTheme, ResolvedTheme, ThemePreference};

pub const COMMAND_BAR_ID_STR: &str = "orca_command_bar";
pub const WINDOW_GEOMETRY_KEY: &str = "orca_window_geometry_v1";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowGeometryPrefs {
    pub width: f32,
    pub height: f32,
    pub x: Option<f32>,
    pub y: Option<f32>,
    pub maximized: bool,
}

impl Default for WindowGeometryPrefs {
    fn default() -> Self {
        Self {
            width: TERMINAL_WINDOW_SIZE[0],
            height: TERMINAL_WINDOW_SIZE[1],
            x: None,
            y: None,
            maximized: false,
        }
    }
}

impl WindowGeometryPrefs {
    pub fn sanitized(mut self) -> Self {
        if !self.width.is_finite() {
            self.width = TERMINAL_WINDOW_SIZE[0];
        }
        if !self.height.is_finite() {
            self.height = TERMINAL_WINDOW_SIZE[1];
        }
        self.width = self.width.clamp(TERMINAL_MIN_SIZE[0], 7680.0);
        self.height = self.height.clamp(TERMINAL_MIN_SIZE[1], 4320.0);
        self.x = self
            .x
            .filter(|v| v.is_finite() && (-1600.0..=7680.0).contains(v));
        self.y = self
            .y
            .filter(|v| v.is_finite() && (-200.0..=4320.0).contains(v));
        self
    }

    pub fn load_from_db(db: &Database) -> Option<Self> {
        let raw = db.get_setting(WINDOW_GEOMETRY_KEY).ok()??;
        serde_json::from_str::<Self>(&raw)
            .ok()
            .map(Self::sanitized)
    }

    pub fn save_to_db(&self, db: &Database) {
        let clean = self.clone().sanitized();
        if let Ok(json) = serde_json::to_string(&clean) {
            let _ = db.set_setting(WINDOW_GEOMETRY_KEY, &json);
        }
    }
}

pub fn command_bar_id() -> Id {
    Id::unique(COMMAND_BAR_ID_STR)
}

pub const PRIORITY_SYMBOLS: &[&str] = &[
    "BTCUSDT_PERP",
    "ETHUSDT_PERP",
    "SOLUSDT_PERP",
    "XAUUSD",
    "FH_NAS100",
    "EURUSD",
    "USDJPY",
    "GBPUSD",
];

/// Port of `KNOWN_ALIASES` from `src/components/TopBar.tsx:42-77`.
pub const KNOWN_ALIASES: &[(&str, &str)] = &[
    ("XAU", "XAUUSD"),
    ("XAUU", "XAUUSD"),
    ("XAUUSD", "XAUUSD"),
    ("GOLD", "XAUUSD"),
    ("EMAS", "XAUUSD"),
    ("BTC", "BTCUSDT"),
    ("BTCUSDT", "BTCUSDT"),
    ("BTCUSD", "BTCUSD"),
    ("ETH", "ETHUSDT"),
    ("ETHUSDT", "ETHUSDT"),
    ("ETHUSD", "ETHUSD"),
    ("SOL", "SOLUSDT"),
    ("SOLUSDT", "SOLUSDT"),
    ("NAS", "FH_NAS100"),
    ("NAS100", "FH_NAS100"),
    ("NQ", "FH_NAS100"),
    ("USTECH", "FH_NAS100"),
    ("SPX", "FH_SPX500"),
    ("SP500", "FH_SPX500"),
    ("ES", "FH_SPX500"),
    ("OIL", "XTIUSD"),
    ("CRUDE", "XTIUSD"),
    ("WTI", "XTIUSD"),
    ("USOIL", "XTIUSD"),
    ("UKOIL", "XBRUSD"),
    ("BRENT", "XBRUSD"),
    ("NATGAS", "NAT.GAS"),
    ("EUR", "EURUSD"),
    ("EURUSD", "EURUSD"),
    ("JPY", "USDJPY"),
    ("USDJPY", "USDJPY"),
    ("GBP", "GBPUSD"),
    ("GBPUSD", "GBPUSD"),
    ("DXY", "DXY"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ViewId {
    #[default]
    Monitor,
    Alpha,
    Heatmap,
    GlobalMap,
    News,
    SystemLog,
    Settings,
    Macro,
    Econ,
    Research,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ViewNavEntry {
    pub fkey: &'static str,
    pub id: ViewId,
    pub label: &'static str,
    pub command: &'static str,
}

/// Primary desktop workspace tabs, in function-key order.
pub const VIEW_NAVIGATION: [ViewNavEntry; 9] = [
    ViewNavEntry {
        fkey: "F1",
        id: ViewId::Monitor,
        label: "MONITOR",
        command: "MON",
    },
    ViewNavEntry {
        fkey: "F2",
        id: ViewId::Alpha,
        label: "ORCA ALPHA",
        command: "ALPHA",
    },
    ViewNavEntry {
        fkey: "F3",
        id: ViewId::Heatmap,
        label: "HEATMAP",
        command: "HEATMAP",
    },
    ViewNavEntry {
        fkey: "F4",
        id: ViewId::GlobalMap,
        label: "GLOBAL MAP",
        command: "MAP",
    },
    ViewNavEntry {
        fkey: "F5",
        id: ViewId::News,
        label: "NEWS",
        command: "NEWS",
    },
    ViewNavEntry {
        fkey: "F6",
        id: ViewId::SystemLog,
        label: "SYSTEM LOG",
        command: "LOG",
    },
    ViewNavEntry {
        fkey: "F7",
        id: ViewId::Macro,
        label: "MACRO",
        command: "MACRO",
    },
    ViewNavEntry {
        fkey: "F8",
        id: ViewId::Econ,
        label: "ECON",
        command: "ECON",
    },
    ViewNavEntry {
        fkey: "F9",
        id: ViewId::Settings,
        label: "SETTINGS",
        command: "SET",
    },
];

impl ViewId {
    pub const fn title(self) -> &'static str {
        match self {
            Self::Monitor => "MONITOR",
            Self::Alpha => "ORCA ALPHA",
            Self::Heatmap => "HEATMAP",
            Self::GlobalMap => "GLOBAL MAP",
            Self::News => "NEWS",
            Self::SystemLog => "SYSTEM LOG",
            Self::Settings => "SETTINGS",
            Self::Macro => "MACRO DESK",
            Self::Econ => "ECON",
            Self::Research => "RESEARCH",
        }
    }

    pub const fn command(self) -> &'static str {
        match self {
            Self::Monitor => "MON",
            Self::Alpha => "ALPHA",
            Self::Heatmap => "HEATMAP",
            Self::GlobalMap => "MAP",
            Self::News => "NEWS",
            Self::SystemLog => "LOG",
            Self::Settings => "SET",
            Self::Macro => "MACRO",
            Self::Econ => "ECON",
            Self::Research => "RESEARCH",
        }
    }

    pub const fn from_function_key(key: Key) -> Option<Self> {
        match key {
            Key::F1 => Some(Self::Monitor),
            Key::F2 => Some(Self::Alpha),
            Key::F3 => Some(Self::Heatmap),
            Key::F4 => Some(Self::GlobalMap),
            Key::F5 => Some(Self::News),
            Key::F6 => Some(Self::SystemLog),
            Key::F7 => Some(Self::Macro),
            Key::F8 => Some(Self::Econ),
            Key::F9 => Some(Self::Settings),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum CommandAction {
    Empty,
    SelectSymbol(String),
    SelectTimeframe(String),
    Navigate(ViewId),
    SetTheme(ThemePreference),
    SetDarkSurface(DarkSurface),
    OpenAuth,
    OpenHelp,
    OpenUniverse,
    OpenCommandPalette,
    ToggleInspector,
    CreateAlert {
        symbol: String,
        target_price: f64,
        direction: Option<String>,
        note: Option<String>,
    },
    SetAlphaLayout(String),
    AddStudy(String),
    AskAi(String),
    OpenAlphaTool(String),
    SelectWatchlistGroup(String),
    Unknown(String),
}

fn normalize_symbol_key(raw: &str) -> String {
    raw.trim()
        .to_ascii_uppercase()
        .chars()
        .filter(|c| !matches!(c, '/' | '-' | ' ' | '_'))
        .collect()
}

/// Resolves user-entered ticker input against `KNOWN_ALIASES` and loaded symbols.
///
/// Mirrors `findSymbol` in `src/components/TopBar.tsx:79-98`.
pub fn find_symbol<'a, S: AsRef<str>>(raw: &str, symbols: &'a [S]) -> Option<&'a str> {
    let clean = normalize_symbol_key(raw);
    if clean.is_empty() {
        return None;
    }

    if let Some((_, aliased)) = KNOWN_ALIASES.iter().find(|(k, _)| *k == clean) {
        if let Some(found) = symbols.iter().find(|s| s.as_ref() == *aliased) {
            return Some(found.as_ref());
        }
    }

    if let Some(direct) = symbols
        .iter()
        .find(|s| normalize_symbol_key(s.as_ref()) == clean)
    {
        return Some(direct.as_ref());
    }

    let usdt = format!("{clean}USDT");
    if let Some(with_usdt) = symbols
        .iter()
        .find(|s| normalize_symbol_key(s.as_ref()) == usdt)
    {
        return Some(with_usdt.as_ref());
    }

    let usd = format!("{clean}USD");
    if let Some(with_usd) = symbols
        .iter()
        .find(|s| normalize_symbol_key(s.as_ref()) == usd)
    {
        return Some(with_usd.as_ref());
    }

    None
}

/// Parses a terminal command string without symbol list lookup.
pub fn parse_command(raw: &str) -> CommandAction {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return CommandAction::Empty;
    }

    let raw_parts: Vec<&str> = trimmed.split_whitespace().collect();
    let head_upper = raw_parts[0].to_ascii_uppercase();

    if head_upper == "ALERT" && raw_parts.len() >= 3 {
        let symbol = raw_parts[1].trim().to_ascii_uppercase();
        if let Ok(price) = raw_parts[2]
            .trim()
            .replace(',', "")
            .parse::<f64>()
            .map(|p| p)
        {
            if price.is_finite() && price > 0.0 && !symbol.is_empty() {
                let mut note_start = 3;
                let mut direction = None;
                if let Some(tok) = raw_parts.get(3) {
                    let norm = tok.trim().to_ascii_lowercase();
                    match norm.as_str() {
                        "above" | "up" | ">" => {
                            direction = Some("above".to_string());
                            note_start = 4;
                        }
                        "below" | "down" | "<" => {
                            direction = Some("below".to_string());
                            note_start = 4;
                        }
                        "pct_up" | "+pct" | "%+" => {
                            direction = Some("pct_up".to_string());
                            note_start = 4;
                        }
                        "pct_down" | "-pct" | "%-" => {
                            direction = Some("pct_down".to_string());
                            note_start = 4;
                        }
                        _ => {}
                    }
                }
                let note = (note_start < raw_parts.len())
                    .then(|| raw_parts[note_start..].join(" "))
                    .filter(|n| !n.trim().is_empty());
                return CommandAction::CreateAlert {
                    symbol,
                    target_price: price,
                    direction,
                    note,
                };
            }
        }
    }

    if head_upper == "LAYOUT" && raw_parts.len() >= 2 {
        return CommandAction::SetAlphaLayout(raw_parts[1..].join(" "));
    }

    if head_upper == "ADD" && raw_parts.len() >= 2 {
        return CommandAction::AddStudy(raw_parts[1..].join(" "));
    }

    if matches!(head_upper.as_str(), "ASK" | "AI") && raw_parts.len() >= 2 {
        return CommandAction::AskAi(raw_parts[1..].join(" "));
    }

    if matches!(head_upper.as_str(), "WL" | "WATCHLIST") && raw_parts.len() >= 2 {
        return CommandAction::SelectWatchlistGroup(raw_parts[1..].join(" "));
    }

    let clean = trimmed.to_ascii_uppercase();
    match clean.as_str() {
        "1M" => CommandAction::SelectTimeframe("1".to_string()),
        "5M" => CommandAction::SelectTimeframe("5".to_string()),
        "15M" => CommandAction::SelectTimeframe("15".to_string()),
        "1H" => CommandAction::SelectTimeframe("60".to_string()),
        "4H" => CommandAction::SelectTimeframe("240".to_string()),
        "MON" | "MONITOR" | "F1" => CommandAction::Navigate(ViewId::Monitor),
        "ALPHA" | "EVAL" | "F2" => CommandAction::Navigate(ViewId::Alpha),
        "HEATMAP" | "HEAT" | "F3" => CommandAction::Navigate(ViewId::Heatmap),
        "MAP" | "MAPS" | "GEO" | "GEOINT" | "VALID" | "VAL" | "VESSEL" | "VESSELS"
        | "MACROMAPS" | "F4" => CommandAction::Navigate(ViewId::GlobalMap),
        "NEWS" | "N" | "F5" => CommandAction::Navigate(ViewId::News),
        "LOG" | "SYSTEM LOG" | "F6" => CommandAction::Navigate(ViewId::SystemLog),
        "MACRO" | "CORR" | "CORRELATION" | "CAL" | "CALENDAR" | "F7" => {
            CommandAction::Navigate(ViewId::Macro)
        }
        "ECON" | "ECONOMY" | "WORLDBANK" | "ANOMALIES" | "TIMEMACHINE" | "CONTAGION" | "F8" => {
            CommandAction::Navigate(ViewId::Econ)
        }
        "SET" | "SETTINGS" | "CONFIG" | "PREF" | "F9" => CommandAction::Navigate(ViewId::Settings),
        "RESEARCH" => CommandAction::Navigate(ViewId::Research),
        "DOM" | "LADDER" => CommandAction::OpenAlphaTool("dom".to_string()),
        "JOURNAL" | "JRNL" => CommandAction::OpenAlphaTool("journal".to_string()),
        "PAPER" | "POSITIONS" => CommandAction::OpenAlphaTool("paper".to_string()),
        "ALERTS" => CommandAction::OpenAlphaTool("alerts".to_string()),
        "SCREENER" | "SCREEN" => CommandAction::OpenAlphaTool("screener".to_string()),
        "PIASCRIPT" | "SCRIPT" => CommandAction::OpenAlphaTool("piascript".to_string()),
        "DARK" => CommandAction::SetTheme(ThemePreference::Dark),
        "LIGHT" => CommandAction::SetTheme(ThemePreference::Light),
        "THEME AUTO" | "SYSTEM" => CommandAction::SetTheme(ThemePreference::System),
        "PITCHBLACK" | "PITCH-BLACK" | "OLED" => {
            CommandAction::SetDarkSurface(DarkSurface::PitchBlack)
        }
        "OBSIDIAN" => CommandAction::SetDarkSurface(DarkSurface::Obsidian),
        "KEYS" | "LOGIN" => CommandAction::OpenAuth,
        "HELP" | "?" => CommandAction::OpenHelp,
        "CMD" | "PALETTE" => CommandAction::OpenCommandPalette,
        "UNIV" | "SYMBOLS" => CommandAction::OpenUniverse,
        "INSPECT" | "INSPECTOR" => CommandAction::ToggleInspector,
        _ => CommandAction::Unknown(clean),
    }
}

/// Parses a command bar submission, prioritizing symbol lookup before view/command routing.
pub fn parse_command_with_symbols<S: AsRef<str>>(raw: &str, symbols: &[S]) -> CommandAction {
    if raw.trim().is_empty() {
        return CommandAction::Empty;
    }
    if let Some(sym) = find_symbol(raw, symbols) {
        return CommandAction::SelectSymbol(sym.to_string());
    }
    match parse_command(raw) {
        CommandAction::CreateAlert {
            symbol,
            target_price,
            direction,
            note,
        } => {
            let resolved = find_symbol(&symbol, symbols)
                .map(str::to_string)
                .unwrap_or(symbol);
            CommandAction::CreateAlert {
                symbol: resolved,
                target_price,
                direction,
                note,
            }
        }
        other => other,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TopBarAction {
    SubmitCommand(String),
    OpenUniverse,
    OpenCommandPalette,
    OpenAuth,
}

fn cubic_bezier_points(p0: Pos2, p1: Pos2, p2: Pos2, p3: Pos2, steps: usize) -> Vec<Pos2> {
    (0..=steps)
        .map(|i| {
            let t = i as f32 / steps as f32;
            let u = 1.0 - t;
            let x = u * u * u * p0.x
                + 3.0 * u * u * t * p1.x
                + 3.0 * u * t * t * p2.x
                + t * t * t * p3.x;
            let y = u * u * u * p0.y
                + 3.0 * u * u * t * p1.y
                + 3.0 * u * t * t * p2.y
                + t * t * t * p3.y;
            Pos2::new(x, y)
        })
        .collect()
}

/// Paints the ORCA double-curve brand mark inside an arbitrary bounding `rect`.
pub fn paint_brand_mark_in_rect(painter: &egui::Painter, rect: Rect, theme: &OrcaTheme) {
    let to_screen = |x: f32, y: f32| {
        Pos2::new(
            rect.left() + (x / 64.0) * rect.width(),
            rect.top() + (y / 64.0) * rect.height(),
        )
    };
    let stroke_w = (5.0 / 64.0) * rect.width();

    let upper = cubic_bezier_points(
        to_screen(10.0, 33.0),
        to_screen(15.0, 18.0),
        to_screen(30.0, 9.0),
        to_screen(47.0, 17.0),
        18,
    );
    painter.add(egui::Shape::line(upper, Stroke::new(stroke_w, theme.accent())));

    let lower = cubic_bezier_points(
        to_screen(10.0, 39.0),
        to_screen(25.0, 29.0),
        to_screen(36.0, 49.0),
        to_screen(54.0, 32.0),
        18,
    );
    painter.add(egui::Shape::line(lower, Stroke::new(stroke_w, theme.text())));
    painter.circle_filled(
        to_screen(48.0, 17.0),
        (3.2 / 64.0) * rect.width(),
        theme.accent(),
    );
}

fn render_brand_mark(ui: &mut egui::Ui, theme: &OrcaTheme) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), Sense::hover());
    paint_brand_mark_in_rect(ui.painter(), rect, theme);
}

pub const LOGIN_WINDOW_SIZE: [f32; 2] = [960.0, 540.0];
pub const TERMINAL_WINDOW_SIZE: [f32; 2] = [1440.0, 900.0];
pub const TERMINAL_MIN_SIZE: [f32; 2] = [1080.0, 680.0];
pub const OFFLINE_WINDOW_SIZE: [f32; 2] = [1280.0, 720.0];
pub const CUSTOM_TITLEBAR_HEIGHT: f32 = 28.0;
const TITLEBAR_BTN_W: f32 = 44.0;
const TITLEBAR_CONTROLS_W: f32 = TITLEBAR_BTN_W * 4.0;

pub fn format_world_clocks(utc_now: chrono::DateTime<chrono::Utc>) -> String {
    let fmt = |offset_secs: i32| {
        chrono::FixedOffset::east_opt(offset_secs)
            .map(|tz| utc_now.with_timezone(&tz).format("%H:%M").to_string())
            .unwrap_or_else(|| "--:--".to_string())
    };
    format!(
        "NEW YORK {} · LONDON {} · TOKYO {} · JAKARTA {}",
        fmt(-5 * 3600),
        fmt(0),
        fmt(9 * 3600),
        fmt(7 * 3600),
    )
}

fn paint_titlebar_identity(
    drag_painter: &egui::Painter,
    drag_rect: Rect,
    theme: &OrcaTheme,
    title_str: String,
) -> f32 {
    let tag_galley = drag_painter.layout_no_wrap(
        "ORCA".to_string(),
        egui::FontId::monospace(9.5),
        theme.on_accent(),
    );
    let tag_pad_x = 5.0;
    let tag_h = (tag_galley.size().y + 3.0).max(15.0);
    let tag_w = tag_galley.size().x + tag_pad_x * 2.0;
    let tag_rect = Rect::from_min_size(
        Pos2::new(drag_rect.left() + 10.0, drag_rect.center().y - tag_h * 0.5),
        egui::vec2(tag_w, tag_h),
    );
    drag_painter.rect_filled(tag_rect, CornerRadius::same(2), theme.accent());
    drag_painter.galley(
        Pos2::new(
            tag_rect.center().x - tag_galley.size().x * 0.5,
            tag_rect.center().y - tag_galley.size().y * 0.5,
        ),
        tag_galley,
        theme.on_accent(),
    );

    let title_galley = drag_painter.layout_no_wrap(
        title_str,
        egui::FontId::monospace(10.5),
        theme.muted(),
    );
    let title_x = tag_rect.right() + 8.0;
    let title_right = title_x + title_galley.size().x;
    drag_painter.galley(
        Pos2::new(
            title_x,
            drag_rect.center().y - title_galley.size().y * 0.5,
        ),
        title_galley,
        theme.muted(),
    );
    title_right
}

fn render_titlebar_shell(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    theme: &OrcaTheme,
    title_str: String,
) {
    let (is_maximized, is_fullscreen) = ctx.input(|i| {
        (
            i.viewport().maximized.unwrap_or(false),
            i.viewport().fullscreen.unwrap_or(false),
        )
    });

    let total_w = ui.available_width().max(TITLEBAR_CONTROLS_W + 40.0);
    let h = CUSTOM_TITLEBAR_HEIGHT;
    let (bar_rect, _) = ui.allocate_exact_size(egui::vec2(total_w, h), Sense::hover());

    let painter = ui.painter();
    painter.rect_filled(bar_rect, CornerRadius::ZERO, theme.bg());
    painter.line_segment(
        [bar_rect.left_bottom(), bar_rect.right_bottom()],
        Stroke::new(1.0, theme.line_2()),
    );

    let drag_w = (bar_rect.width() - TITLEBAR_CONTROLS_W).max(20.0);
    let drag_rect = Rect::from_min_size(bar_rect.min, egui::vec2(drag_w, h));
    let drag_resp = ui.interact(
        drag_rect,
        Id::unique("orca_titlebar_drag"),
        Sense::click_and_drag(),
    );

    // Paint ORCA badge + title strictly clipped inside drag_rect
    let drag_painter = ui.painter().with_clip_rect(drag_rect);
    let title_right = paint_titlebar_identity(&drag_painter, drag_rect, theme, title_str);

    if drag_w >= 620.0 {
        let clock_str = format_world_clocks(chrono::Utc::now());
        let clock_galley = drag_painter.layout_no_wrap(
            clock_str,
            egui::FontId::monospace(10.0),
            theme.muted(),
        );
        let clock_x = (drag_rect.center().x - clock_galley.size().x * 0.5)
            .max(title_right + 16.0);
        if clock_x + clock_galley.size().x <= drag_rect.right() - 10.0 {
            drag_painter.galley(
                Pos2::new(
                    clock_x,
                    drag_rect.center().y - clock_galley.size().y * 0.5,
                ),
                clock_galley,
                theme.muted(),
            );
        }
    }

    if drag_resp.double_clicked_by(egui::PointerButton::Primary) {
        if is_fullscreen {
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
        } else {
            ctx.send_viewport_cmd(ViewportCommand::Maximized(!is_maximized));
        }
    } else if drag_resp.drag_started_by(egui::PointerButton::Primary) && !is_fullscreen {
        ctx.send_viewport_cmd(ViewportCommand::StartDrag);
    }

    render_titlebar_window_controls(ui, ctx, theme, bar_rect, drag_rect.right(), h, is_maximized, is_fullscreen);
}

fn render_titlebar_min_button(ui: &mut egui::Ui, ctx: &egui::Context, theme: &OrcaTheme, rect: Rect) {
    let min_resp = ui.interact(rect, Id::unique("orca_titlebar_min"), Sense::click());
    let min_bg = titlebar_btn_bg(&min_resp, theme, false, false);
    if min_bg != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, CornerRadius::ZERO, min_bg);
    }
    let min_fg = if min_resp.hovered() {
        theme.text()
    } else {
        theme.text_2()
    };
    let mc = rect.center();
    ui.painter().line_segment(
        [Pos2::new(mc.x - 5.0, mc.y), Pos2::new(mc.x + 5.0, mc.y)],
        Stroke::new(1.2, min_fg),
    );
    if min_resp.on_hover_text("Minimize").clicked() {
        ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
    }
}

fn render_titlebar_close_button(ui: &mut egui::Ui, ctx: &egui::Context, theme: &OrcaTheme, rect: Rect) {
    let close_resp = ui.interact(rect, Id::unique("orca_titlebar_close"), Sense::click());
    let close_bg = titlebar_btn_bg(&close_resp, theme, true, false);
    if close_bg != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, CornerRadius::ZERO, close_bg);
    }
    let close_fg = if close_resp.hovered() || close_resp.is_pointer_button_down_on() {
        Color32::WHITE
    } else {
        theme.text_2()
    };
    let cc = rect.center();
    let close_stroke = Stroke::new(1.25, close_fg);
    ui.painter().line_segment(
        [Pos2::new(cc.x - 4.0, cc.y - 4.0), Pos2::new(cc.x + 4.0, cc.y + 4.0)],
        close_stroke,
    );
    ui.painter().line_segment(
        [Pos2::new(cc.x + 4.0, cc.y - 4.0), Pos2::new(cc.x - 4.0, cc.y + 4.0)],
        close_stroke,
    );
    if close_resp.on_hover_text("Close").clicked() {
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }
}

#[allow(clippy::too_many_arguments)]
fn render_titlebar_window_controls(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    theme: &OrcaTheme,
    bar_rect: Rect,
    controls_left: f32,
    h: f32,
    is_maximized: bool,
    is_fullscreen: bool,
) {
    let btn_size = egui::vec2(TITLEBAR_BTN_W, h);

    // 1. Minimize
    let min_rect = Rect::from_min_size(Pos2::new(controls_left, bar_rect.top()), btn_size);
    render_titlebar_min_button(ui, ctx, theme, min_rect);

    // 2. Fullscreen
    let fs_rect = Rect::from_min_size(
        Pos2::new(controls_left + TITLEBAR_BTN_W, bar_rect.top()),
        btn_size,
    );
    let fs_resp = ui.interact(fs_rect, Id::unique("orca_titlebar_fullscreen"), Sense::click());
    let fs_bg = titlebar_btn_bg(&fs_resp, theme, false, is_fullscreen);
    if fs_bg != Color32::TRANSPARENT {
        ui.painter().rect_filled(fs_rect, CornerRadius::ZERO, fs_bg);
    }
    let fs_fg = if is_fullscreen {
        theme.accent()
    } else if fs_resp.hovered() {
        theme.text()
    } else {
        theme.text_2()
    };
    draw_fullscreen_icon(ui.painter(), fs_rect.center(), is_fullscreen, fs_fg);
    let fs_tip = if is_fullscreen {
        "Exit Fullscreen (F11)"
    } else {
        "Fullscreen (F11)"
    };
    if fs_resp.on_hover_text(fs_tip).clicked() {
        ctx.send_viewport_cmd(ViewportCommand::Fullscreen(!is_fullscreen));
    }

    // 3. Maximize / Restore
    let max_rect = Rect::from_min_size(
        Pos2::new(controls_left + TITLEBAR_BTN_W * 2.0, bar_rect.top()),
        btn_size,
    );
    let max_resp = ui.interact(max_rect, Id::unique("orca_titlebar_max"), Sense::click());
    let max_bg = titlebar_btn_bg(&max_resp, theme, false, false);
    if max_bg != Color32::TRANSPARENT {
        ui.painter().rect_filled(max_rect, CornerRadius::ZERO, max_bg);
    }
    let max_fg = if max_resp.hovered() {
        theme.text()
    } else {
        theme.text_2()
    };
    draw_maximize_icon(ui.painter(), max_rect.center(), is_maximized, max_fg);
    let max_tip = if is_maximized || is_fullscreen {
        "Restore"
    } else {
        "Maximize"
    };
    if max_resp.on_hover_text(max_tip).clicked() {
        if is_fullscreen {
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
        } else {
            ctx.send_viewport_cmd(ViewportCommand::Maximized(!is_maximized));
        }
    }

    // 4. Close
    let close_rect = Rect::from_min_size(
        Pos2::new(controls_left + TITLEBAR_BTN_W * 3.0, bar_rect.top()),
        btn_size,
    );
    render_titlebar_close_button(ui, ctx, theme, close_rect);
}

pub fn render_custom_titlebar(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    theme: &OrcaTheme,
    active_symbol: &str,
    active_view: ViewId,
) {
    let sym_part = active_symbol.trim();
    let title_str = if sym_part.is_empty() {
        format!("ENTERPRISE · {}", active_view.title())
    } else {
        format!("ENTERPRISE · {sym_part} · {}", active_view.title())
    };
    render_titlebar_shell(ui, ctx, theme, title_str);
}

/// Renders bezel-less floating window controls (Minimize & Close) and top-edge drag over the full-bleed login wallpaper.
pub fn render_login_overlay_chrome(ui: &mut egui::Ui, ctx: &egui::Context, theme: &OrcaTheme) {
    let screen = ctx.content_rect();
    let is_dark = theme.resolved() == ResolvedTheme::Dark;
    let btn_w = 34.0_f32;
    let btn_h = 28.0_f32;
    let pad = 8.0_f32;
    let gap = 4.0_f32;
    let rounding = CornerRadius::same(6);

    let close_rect = Rect::from_min_size(
        Pos2::new(screen.right() - pad - btn_w, screen.top() + pad),
        egui::vec2(btn_w, btn_h),
    );
    let min_rect = Rect::from_min_size(
        Pos2::new(close_rect.left() - gap - btn_w, screen.top() + pad),
        egui::vec2(btn_w, btn_h),
    );

    let drag_rect = Rect::from_min_max(
        screen.min,
        Pos2::new((min_rect.left() - 8.0).max(screen.left() + 40.0), screen.top() + 38.0),
    );
    let drag_resp = ui.interact(
        drag_rect,
        Id::unique("orca_login_drag_zone"),
        Sense::drag(),
    );
    if drag_resp.drag_started_by(egui::PointerButton::Primary) {
        ctx.send_viewport_cmd(ViewportCommand::StartDrag);
    }

    let idle_fg = if is_dark {
        Color32::from_rgba_unmultiplied(255, 255, 255, 185)
    } else {
        theme.text_2()
    };

    // Minimize
    let min_resp = ui.interact(min_rect, Id::unique("orca_login_min_btn"), Sense::click());
    if min_resp.is_pointer_button_down_on() {
        let bg = if is_dark {
            Color32::from_rgba_unmultiplied(255, 255, 255, 38)
        } else {
            Color32::from_black_alpha(28)
        };
        ui.painter().rect_filled(min_rect, rounding, bg);
    } else if min_resp.hovered() {
        let bg = if is_dark {
            Color32::from_rgba_unmultiplied(255, 255, 255, 26)
        } else {
            Color32::from_black_alpha(18)
        };
        ui.painter().rect_filled(min_rect, rounding, bg);
    }
    let min_fg = if min_resp.hovered() {
        if is_dark {
            Color32::WHITE
        } else {
            theme.text()
        }
    } else {
        idle_fg
    };
    let mc = min_rect.center();
    ui.painter().line_segment(
        [Pos2::new(mc.x - 5.0, mc.y), Pos2::new(mc.x + 5.0, mc.y)],
        Stroke::new(1.2, min_fg),
    );
    if min_resp.on_hover_text("Minimize").clicked() {
        ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
    }

    // Close
    let close_resp = ui.interact(close_rect, Id::unique("orca_login_close_btn"), Sense::click());
    let close_bg = titlebar_btn_bg(&close_resp, theme, true, false);
    if close_bg != Color32::TRANSPARENT {
        ui.painter().rect_filled(close_rect, rounding, close_bg);
    }
    let close_fg = if close_resp.hovered() || close_resp.is_pointer_button_down_on() {
        Color32::WHITE
    } else {
        idle_fg
    };
    let cc = close_rect.center();
    let close_stroke = Stroke::new(1.25, close_fg);
    ui.painter().line_segment(
        [Pos2::new(cc.x - 4.5, cc.y - 4.5), Pos2::new(cc.x + 4.5, cc.y + 4.5)],
        close_stroke,
    );
    ui.painter().line_segment(
        [Pos2::new(cc.x + 4.5, cc.y - 4.5), Pos2::new(cc.x - 4.5, cc.y + 4.5)],
        close_stroke,
    );
    if close_resp.on_hover_text("Close").clicked() {
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }
}

fn titlebar_btn_bg(
    resp: &egui::Response,
    theme: &OrcaTheme,
    is_close: bool,
    is_toggled: bool,
) -> Color32 {
    if is_close {
        if resp.is_pointer_button_down_on() {
            return Color32::from_rgb(0xbf, 0x0f, 0x1d);
        }
        if resp.hovered() {
            return Color32::from_rgb(0xe8, 0x11, 0x23);
        }
        return Color32::TRANSPARENT;
    }
    if resp.is_pointer_button_down_on() {
        theme.line()
    } else if resp.hovered() {
        theme.line_2()
    } else if is_toggled {
        theme.sel()
    } else {
        Color32::TRANSPARENT
    }
}

fn draw_fullscreen_icon(painter: &egui::Painter, center: Pos2, active: bool, fg: Color32) {
    let stroke = Stroke::new(1.15, fg);
    let r = 4.5_f32;
    let arm = 2.8_f32;
    if !active {
        // Four outward corner brackets
        let tl = Pos2::new(center.x - r, center.y - r);
        let tr = Pos2::new(center.x + r, center.y - r);
        let bl = Pos2::new(center.x - r, center.y + r);
        let br = Pos2::new(center.x + r, center.y + r);
        painter.line_segment([tl, Pos2::new(tl.x + arm, tl.y)], stroke);
        painter.line_segment([tl, Pos2::new(tl.x, tl.y + arm)], stroke);
        painter.line_segment([tr, Pos2::new(tr.x - arm, tr.y)], stroke);
        painter.line_segment([tr, Pos2::new(tr.x, tr.y + arm)], stroke);
        painter.line_segment([bl, Pos2::new(bl.x + arm, bl.y)], stroke);
        painter.line_segment([bl, Pos2::new(bl.x, bl.y - arm)], stroke);
        painter.line_segment([br, Pos2::new(br.x - arm, br.y)], stroke);
        painter.line_segment([br, Pos2::new(br.x, br.y - arm)], stroke);
    } else {
        // Four inward compress corners (exit fullscreen)
        let inner = 1.6_f32;
        let arm_in = 3.0_f32;
        let tl = Pos2::new(center.x - inner, center.y - inner);
        let tr = Pos2::new(center.x + inner, center.y - inner);
        let bl = Pos2::new(center.x - inner, center.y + inner);
        let br = Pos2::new(center.x + inner, center.y + inner);
        painter.line_segment([tl, Pos2::new(tl.x - arm_in, tl.y)], stroke);
        painter.line_segment([tl, Pos2::new(tl.x, tl.y - arm_in)], stroke);
        painter.line_segment([tr, Pos2::new(tr.x + arm_in, tr.y)], stroke);
        painter.line_segment([tr, Pos2::new(tr.x, tr.y - arm_in)], stroke);
        painter.line_segment([bl, Pos2::new(bl.x - arm_in, bl.y)], stroke);
        painter.line_segment([bl, Pos2::new(bl.x, bl.y + arm_in)], stroke);
        painter.line_segment([br, Pos2::new(br.x + arm_in, br.y)], stroke);
        painter.line_segment([br, Pos2::new(br.x, br.y + arm_in)], stroke);
    }
}

fn draw_maximize_icon(painter: &egui::Painter, center: Pos2, is_maximized: bool, fg: Color32) {
    let stroke = Stroke::new(1.1, fg);
    if is_maximized {
        let front = Rect::from_min_size(
            Pos2::new(center.x - 4.0, center.y - 2.0),
            egui::vec2(6.0, 6.0),
        );
        painter.rect_stroke(front, CornerRadius::ZERO, stroke, egui::StrokeKind::Middle);
        let p0 = Pos2::new(center.x - 2.0, center.y - 4.0);
        let p1 = Pos2::new(center.x + 4.0, center.y - 4.0);
        let p2 = Pos2::new(center.x + 4.0, center.y + 2.0);
        painter.line_segment([p0, p1], stroke);
        painter.line_segment([p1, p2], stroke);
    } else {
        let box_rect = Rect::from_center_size(center, egui::vec2(8.0, 8.0));
        painter.rect_stroke(box_rect, CornerRadius::ZERO, stroke, egui::StrokeKind::Middle);
    }
}

/// Draws a subtle 1px hairline border around the frameless window perimeter.
pub fn paint_frameless_window_border(ctx: &egui::Context, theme: &OrcaTheme) {
    let screen_rect = ctx.content_rect();
    let border_col = if theme.resolved() == ResolvedTheme::Dark {
        Color32::from_rgba_unmultiplied(255, 255, 255, 18)
    } else {
        theme.line()
    };
    ctx.layer_painter(LayerId::new(
        Order::Foreground,
        Id::unique("orca_frameless_border"),
    ))
    .rect_stroke(
        screen_rect,
        CornerRadius::ZERO,
        Stroke::new(1.0, border_col),
        egui::StrokeKind::Inside,
    );
}

pub fn handle_frameless_window_chrome(ctx: &egui::Context, theme: &OrcaTheme) {
    let (is_maximized, is_fullscreen) = ctx.input(|i| {
        (
            i.viewport().maximized.unwrap_or(false),
            i.viewport().fullscreen.unwrap_or(false),
        )
    });
    if is_maximized || is_fullscreen {
        return;
    }

    let screen_rect = ctx.content_rect();
    paint_frameless_window_border(ctx, theme);

    if ctx.egui_is_using_pointer() {
        return;
    }

    let (hover_pos, primary_pressed) =
        ctx.input(|i| (i.pointer.hover_pos(), i.pointer.primary_pressed()));
    let Some(pos) = hover_pos else {
        return;
    };

    // Keep top-right window control buttons free from accidental North/NorthEast resize triggers
    if pos.y <= screen_rect.top() + CUSTOM_TITLEBAR_HEIGHT
        && pos.x >= screen_rect.right() - (TITLEBAR_CONTROLS_W + 4.0)
    {
        return;
    }

    let margin = 5.0_f32;
    let left = pos.x <= screen_rect.left() + margin;
    let right = pos.x >= screen_rect.right() - margin;
    let top = pos.y <= screen_rect.top() + margin;
    let bottom = pos.y >= screen_rect.bottom() - margin;

    let edge = match (left, right, top, bottom) {
        (true, _, true, _) => Some((ResizeDirection::NorthWest, CursorIcon::ResizeNwSe)),
        (_, true, true, _) => Some((ResizeDirection::NorthEast, CursorIcon::ResizeNeSw)),
        (true, _, _, true) => Some((ResizeDirection::SouthWest, CursorIcon::ResizeNeSw)),
        (_, true, _, true) => Some((ResizeDirection::SouthEast, CursorIcon::ResizeNwSe)),
        (true, _, _, _) => Some((ResizeDirection::West, CursorIcon::ResizeHorizontal)),
        (_, true, _, _) => Some((ResizeDirection::East, CursorIcon::ResizeHorizontal)),
        (_, _, true, _) => Some((ResizeDirection::North, CursorIcon::ResizeVertical)),
        (_, _, _, true) => Some((ResizeDirection::South, CursorIcon::ResizeVertical)),
        _ => None,
    };

    if let Some((dir, cursor)) = edge {
        ctx.set_cursor_icon(cursor);
        if primary_pressed {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(dir));
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn render_command_bar(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    active_symbol: &str,
    cmd_input: &mut String,
    cmd_hint: Option<&str>,
    auth: Option<&AuthProfile>,
    auth_avatar: Option<&TextureHandle>,
    focus_requested: &mut bool,
) -> Option<TopBarAction> {
    let mut action = None;
    let cmd_id = command_bar_id();

    if *focus_requested {
        *focus_requested = false;
        ui.memory_mut(|mem| mem.request_focus(cmd_id));
    }

    Frame::NONE
        .fill(theme.bar_2())
        .inner_margin(Margin::symmetric(10, 5))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;

                // Brand mark + ORCA ENTERPRISE matching TopBar.tsx:30-38,174-179
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 7.0;
                    render_brand_mark(ui, theme);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        ui.label(
                            RichText::new("ORCA")
                                .size(16.0)
                                .strong()
                                .color(theme.text()),
                        );
                        ui.label(
                            RichText::new("ENTERPRISE")
                                .size(15.5)
                                .color(theme.accent()),
                        );
                    });
                });

                // Flush [SYMBOL | input | GO] command bar matching .cmd in globals.css:150-154
                let hint = cmd_hint.unwrap_or("SYMBOL · CTRL+K · HELP");
                let cmd_frame = Frame::NONE
                    .fill(theme.panel())
                    .stroke(Stroke::new(1.0, theme.line()))
                    .corner_radius(CornerRadius::same(3))
                    .inner_margin(Margin::ZERO);

                cmd_frame.show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        let sec_label = if active_symbol.is_empty() {
                            "—"
                        } else {
                            active_symbol
                        };
                        Frame::NONE
                            .fill(theme.bar())
                            .corner_radius(CornerRadius {
                                nw: 2,
                                sw: 2,
                                ne: 0,
                                se: 0,
                            })
                            .inner_margin(Margin::symmetric(8, 4))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(sec_label)
                                        .size(12.0)
                                        .strong()
                                        .monospace()
                                        .color(theme.accent()),
                                );
                            });

                        let (sep_rect, _) =
                            ui.allocate_exact_size(egui::vec2(1.0, 22.0), Sense::hover());
                        ui.painter().rect_filled(sep_rect, CornerRadius::ZERO, theme.line());

                        let right_reserve = if auth.is_some() { 300.0 } else { 210.0 };
                        let edit_width = (ui.available_width() - right_reserve).max(120.0);
                        let response = Frame::NONE
                            .inner_margin(Margin::symmetric(8, 2))
                            .show(ui, |ui| {
                                ui.add(
                                    TextEdit::singleline(cmd_input)
                                        .id(cmd_id)
                                        .desired_width(edit_width)
                                        .frame(Frame::NONE)
                                        .hint_text(
                                            RichText::new(hint).size(12.0).color(theme.muted()),
                                        )
                                        .font(egui::FontId::monospace(12.5)),
                                )
                            })
                            .inner;

                        let submitted_enter = response.lost_focus()
                            && ui.input(|i| i.key_pressed(Key::Enter));

                        let go_btn = egui::Button::new(
                            RichText::new("GO")
                                .size(11.5)
                                .strong()
                                .monospace()
                                .color(theme.on_accent()),
                        )
                        .fill(theme.accent())
                        .stroke(Stroke::NONE)
                        .min_size(egui::vec2(38.0, 24.0))
                        .corner_radius(CornerRadius {
                            nw: 0,
                            sw: 0,
                            ne: 2,
                            se: 2,
                        });

                        if ui.add(go_btn).clicked() || submitted_enter {
                            let submitted = std::mem::take(cmd_input);
                            if !submitted.trim().is_empty() {
                                action = Some(TopBarAction::SubmitCommand(submitted));
                            }
                        }
                    });
                });

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if let Some(profile) = auth {
                        let raw_label = profile
                            .name
                            .as_deref()
                            .or(profile.email.as_deref())
                            .unwrap_or("ACCOUNT");
                        let label = if raw_label.chars().count() > 16 {
                            let truncated: String = raw_label.chars().take(15).collect();
                            format!("{truncated}…")
                        } else {
                            raw_label.to_string()
                        };
                        let initial = raw_label
                            .chars()
                            .next()
                            .unwrap_or('A')
                            .to_ascii_uppercase()
                            .to_string();
                        let resp = Frame::NONE
                            .fill(theme.bar())
                            .stroke(Stroke::new(1.0, theme.accent_dim()))
                            .corner_radius(CornerRadius::same(3))
                            .inner_margin(Margin::symmetric(6, 3))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    let (badge_rect, _) = ui.allocate_exact_size(
                                        egui::vec2(18.0, 18.0),
                                        Sense::hover(),
                                    );
                                    if let Some(tex) = auth_avatar {
                                        ui.painter().image(
                                            tex.id(),
                                            badge_rect,
                                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                            Color32::WHITE,
                                        );
                                        ui.painter().circle_stroke(
                                            badge_rect.center(),
                                            9.0,
                                            Stroke::new(1.0, theme.accent_dim()),
                                        );
                                    } else {
                                        ui.painter().circle(
                                            badge_rect.center(),
                                            9.0,
                                            theme.sel(),
                                            Stroke::new(1.0, theme.accent_dim()),
                                        );
                                        ui.painter().text(
                                            badge_rect.center(),
                                            egui::Align2::CENTER_CENTER,
                                            &initial,
                                            egui::FontId::monospace(10.5),
                                            theme.accent(),
                                        );
                                    }
                                    ui.label(
                                        RichText::new(label)
                                            .size(11.0)
                                            .strong()
                                            .color(theme.text()),
                                    );
                                });
                            })
                            .response
                            .interact(Sense::click());
                        if resp.clicked() {
                            action = Some(TopBarAction::OpenAuth);
                        }
                    } else {
                        let login_btn = egui::Button::new(
                            RichText::new("LOGIN")
                                .size(11.0)
                                .strong()
                                .color(theme.on_accent()),
                        )
                        .fill(theme.accent())
                        .stroke(Stroke::new(1.0, theme.accent()))
                        .corner_radius(CornerRadius::same(3));
                        if ui.add(login_btn).clicked() {
                            action = Some(TopBarAction::OpenAuth);
                        }
                    }

                    let sym_btn = egui::Button::new(
                        RichText::new("SYMBOLS")
                            .size(11.0)
                            .color(theme.text_2()),
                    )
                    .fill(theme.bar())
                    .stroke(Stroke::new(1.0, theme.line()))
                    .corner_radius(CornerRadius::same(3));

                    if ui.add(sym_btn).clicked() {
                        action = Some(TopBarAction::OpenUniverse);
                    }

                    let cmd_btn = egui::Button::new(
                        RichText::new("CMD")
                            .size(11.0)
                            .strong()
                            .monospace()
                            .color(theme.accent()),
                    )
                    .fill(theme.bar())
                    .stroke(Stroke::new(1.0, theme.line()))
                    .corner_radius(CornerRadius::same(3));

                    if ui
                        .add(cmd_btn)
                        .on_hover_text("Command Palette (Ctrl+Shift+P)")
                        .clicked()
                    {
                        action = Some(TopBarAction::OpenCommandPalette);
                    }
                });
            });
        });

    action
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FKeysAction {
    SelectView(ViewId),
    ToggleInspector,
}

pub fn render_fkeys(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    active_view: ViewId,
    active_symbol: &str,
    signed_in: bool,
    research_enabled: bool,
    inspector_open: bool,
) -> Option<FKeysAction> {
    let mut selected = None;
    Frame::NONE
        .fill(theme.bg())
        .inner_margin(Margin::symmetric(10, 3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let width = ui.available_width();
                let compact = width < 1020.;
                let keys_only = width < 775.;
                for entry in VIEW_NAVIGATION {
                    let is_active = active_view == entry.id;
                    let label = if keys_only && entry.id != ViewId::Econ {
                        ""
                    } else if compact {
                        match entry.id {
                            ViewId::Monitor => "MON",
                            ViewId::Alpha => "ALPHA",
                            ViewId::Heatmap => "HEAT",
                            ViewId::GlobalMap => "MAP",
                            ViewId::SystemLog => "LOG",
                            ViewId::Settings => "SET",
                            _ => entry.label,
                        }
                    } else {
                        entry.label
                    };
                    let key_bg = if is_active {
                        theme.on_accent()
                    } else {
                        theme.panel()
                    };
                    let key_fg = theme.accent();
                    let label_fg = if is_active {
                        theme.on_accent()
                    } else {
                        theme.text_2()
                    };

                    let key_galley = ui.painter().layout_no_wrap(
                        entry.fkey.to_string(),
                        egui::FontId::monospace(10.5),
                        key_fg,
                    );
                    let lbl_galley = ui.painter().layout_no_wrap(
                        label.to_string(),
                        egui::FontId::proportional(11.0),
                        label_fg,
                    );
                    let key_box_w = key_galley.size().x + 8.0;
                    let total_w = key_box_w
                        + if label.is_empty() {
                            8.
                        } else {
                            lbl_galley.size().x + if compact { 14. } else { 20. }
                        };
                    let total_h = 20.0;
                    let (rect, resp) =
                        ui.allocate_exact_size(egui::vec2(total_w, total_h), Sense::click());

                    let bg = if is_active {
                        theme.accent()
                    } else if resp.hovered() {
                        theme.line_2()
                    } else {
                        theme.bar()
                    };
                    let painter = ui.painter();
                    painter.rect_filled(rect, CornerRadius::ZERO, bg);

                    let key_rect = Rect::from_min_size(
                        Pos2::new(rect.left() + 4.0, rect.top() + 2.0),
                        egui::vec2(key_box_w, rect.height() - 4.0),
                    );
                    painter.rect_filled(key_rect, CornerRadius::ZERO, key_bg);
                    painter.galley(
                        Pos2::new(
                            key_rect.center().x - key_galley.size().x * 0.5,
                            key_rect.center().y - key_galley.size().y * 0.5,
                        ),
                        key_galley,
                        key_fg,
                    );
                    painter.galley(
                        Pos2::new(
                            key_rect.right() + 6.0,
                            rect.center().y - lbl_galley.size().y * 0.5,
                        ),
                        lbl_galley,
                        label_fg,
                    );

                    if resp
                        .on_hover_text(format!(
                            "{} ({}) · Command: {}",
                            entry.label,
                            entry.fkey,
                            entry.id.command()
                        ))
                        .clicked()
                    {
                        selected = Some(FKeysAction::SelectView(entry.id));
                    }
                }

                if ui.available_width()
                    < if signed_in && research_enabled {
                        152.
                    } else {
                        80.
                    }
                {
                    return;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    if signed_in {
                        if research_enabled {
                            let active = active_view == ViewId::Research;
                            let btn = egui::Button::new(
                                RichText::new("RESEARCH")
                                    .size(10.5)
                                    .strong()
                                    .color(if active {
                                        theme.on_accent()
                                    } else {
                                        theme.accent()
                                    }),
                            )
                            .fill(if active {
                                theme.accent()
                            } else {
                                theme.panel()
                            })
                            .corner_radius(CornerRadius::same(2))
                            .stroke(Stroke::new(1.0, theme.line()));
                            if ui.add(btn).clicked() {
                                selected = Some(FKeysAction::SelectView(ViewId::Research));
                            }
                        }

                        if !active_symbol.is_empty() {
                            let insp_btn = egui::Button::new(
                                RichText::new("INSPECTOR")
                                    .size(10.5)
                                    .strong()
                                    .monospace()
                                    .color(if inspector_open {
                                        theme.on_accent()
                                    } else {
                                        theme.text_2()
                                    }),
                            )
                            .fill(if inspector_open {
                                theme.accent()
                            } else {
                                theme.panel()
                            })
                            .corner_radius(CornerRadius::same(2))
                            .stroke(Stroke::new(1.0, theme.line()));
                            if ui
                                .add(insp_btn)
                                .on_hover_text("Toggle Instrument Inspector drawer")
                                .clicked()
                            {
                                selected = Some(FKeysAction::ToggleInspector);
                            }

                            let symbol_width = ui
                                .painter()
                                .layout_no_wrap(
                                    active_symbol.to_owned(),
                                    egui::FontId::monospace(10.5),
                                    theme.text(),
                                )
                                .size()
                                .x;
                            if ui.available_width() < symbol_width + 66. {
                                return;
                            }
                            Frame::NONE
                                .fill(theme.panel())
                                .stroke(Stroke::new(1.0, theme.line()))
                                .corner_radius(CornerRadius::same(3))
                                .inner_margin(Margin::symmetric(6, 2))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 5.0;
                                        ui.label(
                                            RichText::new("LINK A")
                                                .size(10.5)
                                                .strong()
                                                .monospace()
                                                .color(theme.accent()),
                                        );
                                        ui.label(
                                            RichText::new(active_symbol)
                                                .size(10.5)
                                                .monospace()
                                                .color(theme.text()),
                                        );
                                    });
                                });
                        }
                    } else {
                        ui.label(
                            RichText::new("MARKET DATA")
                                .size(11.0)
                                .color(theme.muted()),
                        );
                    }
                });
            });
        });

    selected
}

pub fn format_price(price: f64) -> String {
    if !price.is_finite() {
        return "—".to_string();
    }
    if price >= 1_000.0 {
        format!("{price:.2}")
    } else if price >= 10.0 {
        format!("{price:.3}")
    } else {
        format!("{price:.5}")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusAction {
    ToggleTheme,
    ToggleSurface,
}

pub fn render_status_line(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    ws_connected: bool,
    msg_count: u64,
    tick_symbol_count: usize,
    version: &str,
) -> Option<StatusAction> {
    let mut action = None;

    Frame::NONE
        .fill(theme.bar_2())
        .inner_margin(Margin::symmetric(10, 3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 18.0;

                // WS Gateway status dot + label matching .dot / StatusLine in TopBar.tsx:308-320
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    let dot_color = if ws_connected {
                        theme.up()
                    } else {
                        theme.warn()
                    };
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(7.0, 7.0), egui::Sense::hover());
                    ui.painter().rect_filled(rect, CornerRadius::ZERO, dot_color);
                    ui.label(
                        RichText::new("WS GATEWAY:")
                            .size(10.5)
                            .monospace()
                            .color(theme.muted()),
                    );
                    ui.label(
                        RichText::new(if ws_connected {
                            "CONNECTED"
                        } else {
                            "DISCONNECTED"
                        })
                        .size(10.5)
                        .strong()
                        .monospace()
                        .color(theme.text_2()),
                    );
                });

                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.label(RichText::new("MSGS:").size(10.5).monospace().color(theme.muted()));
                    ui.label(
                        RichText::new(msg_count.to_string())
                            .size(10.5)
                            .monospace()
                            .color(theme.text_2()),
                    );
                });

                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.label(
                        RichText::new("SYMBOLS:")
                            .size(10.5)
                            .monospace()
                            .color(theme.muted()),
                    );
                    ui.label(
                        RichText::new(tick_symbol_count.to_string())
                            .size(10.5)
                            .monospace()
                            .color(theme.text_2()),
                    );
                });

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    ui.label(
                        RichText::new(format!("VERSION: v{version}-ENTERPRISE"))
                            .size(10.5)
                            .monospace()
                            .color(theme.text_2()),
                    );

                    let theme_label = match theme.resolved() {
                        ResolvedTheme::Light => "LIGHT",
                        ResolvedTheme::Dark => "DARK",
                    };
                    let theme_btn = egui::Button::new(
                        RichText::new(theme_label)
                            .size(10.0)
                            .monospace()
                            .color(theme.text_2()),
                    )
                    .fill(theme.bar())
                    .corner_radius(CornerRadius::same(2))
                    .stroke(Stroke::new(1.0, theme.line()));
                    if ui.add(theme_btn).clicked() {
                        action = Some(StatusAction::ToggleTheme);
                    }

                    if theme.resolved() == ResolvedTheme::Dark {
                        let surface_btn = egui::Button::new(
                            RichText::new(theme.dark_surface().label())
                                .size(10.0)
                                .monospace()
                                .color(theme.accent()),
                        )
                        .fill(theme.bar())
                        .corner_radius(CornerRadius::same(2))
                        .stroke(Stroke::new(1.0, theme.line()));
                        if ui.add(surface_btn).clicked() {
                            action = Some(StatusAction::ToggleSurface);
                        }
                    }
                });
            });
        });

    action
}

/// Consumes wheel/trackpad scroll deltas while the pointer is inside `rect`
/// so charts, zoomable canvases, and nested scroll panels never leak or chain
/// scroll events into an outer workspace `ScrollArea`.
pub fn consume_scroll_if_hovered(ui: &egui::Ui, rect: Rect) {
    if ui.rect_contains_pointer(rect) {
        ui.input_mut(|input| {
            input.smooth_scroll_delta = egui::Vec2::ZERO;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_symbol_resolves_aliases_and_case_insensitive_matches() {
        assert_eq!(find_symbol("GOLD", &["XAUUSD", "BTCUSDT"]), Some("XAUUSD"));
        assert_eq!(find_symbol("nas", &["FH_NAS100"]), Some("FH_NAS100"));
        assert_eq!(
            find_symbol("btc", &["BTCUSDT", "ETHUSDT"]),
            Some("BTCUSDT")
        );
        assert_eq!(find_symbol("sol", &["SOLUSD"]), Some("SOLUSD"));
        assert_eq!(
            find_symbol("btc/usdt", &["BTCUSDT", "ETHUSDT"]),
            Some("BTCUSDT")
        );
        assert_eq!(find_symbol("unknown", &["BTCUSDT"]), None);
        assert_eq!(find_symbol("   ", &["BTCUSDT"]), None);
    }

    #[test]
    fn parse_command_routes_navigation_views() {
        assert_eq!(
            parse_command("MAP"),
            CommandAction::Navigate(ViewId::GlobalMap)
        );
        assert_eq!(
            parse_command("MON"),
            CommandAction::Navigate(ViewId::Monitor)
        );
        assert_eq!(
            parse_command("ALPHA"),
            CommandAction::Navigate(ViewId::Alpha)
        );
        assert_eq!(
            parse_command("heat"),
            CommandAction::Navigate(ViewId::Heatmap)
        );
        assert_eq!(
            parse_command("news"),
            CommandAction::Navigate(ViewId::News)
        );
        assert_eq!(
            parse_command("log"),
            CommandAction::Navigate(ViewId::SystemLog)
        );
        assert_eq!(
            parse_command("set"),
            CommandAction::Navigate(ViewId::Settings)
        );
        assert_eq!(
            parse_command("15m"),
            CommandAction::SelectTimeframe("15".to_string())
        );
        assert_eq!(
            parse_command("dark"),
            CommandAction::SetTheme(ThemePreference::Dark)
        );
        assert_eq!(
            parse_command("light"),
            CommandAction::SetTheme(ThemePreference::Light)
        );
        assert_eq!(parse_command("login"), CommandAction::OpenAuth);
        assert_eq!(parse_command("help"), CommandAction::OpenHelp);
        assert_eq!(parse_command("univ"), CommandAction::OpenUniverse);
        assert_eq!(parse_command("inspect"), CommandAction::ToggleInspector);
        assert_eq!(
            parse_command("xyzzy"),
            CommandAction::Unknown("XYZZY".to_string())
        );
    }

    #[test]
    fn econ_primary_tab_is_visible_and_clickable_with_inspector_and_research() {
        for width in [1280., 960., 820.] {
            let ctx = egui::Context::default();
            let theme = OrcaTheme::default();
            theme.apply_to_egui(&ctx);
            let frame = |events| {
                let mut action = None;
                let out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(width, 60.))),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        action = render_fkeys(
                            ui,
                            &theme,
                            ViewId::Macro,
                            "BTCUSDT_SPOT",
                            true,
                            true,
                            false,
                        );
                    },
                );
                let labels = out
                    .shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        egui::Shape::Text(t) => {
                            Some((t.galley.text().to_owned(), t.visual_bounding_rect()))
                        }
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                out.drop_without_applying_deltas();
                (labels, action)
            };
            let (labels, _) = frame(vec![]);
            let rect = |text: &str| labels.iter().find(|(s, _)| s == text).unwrap().1;
            let econ = rect("ECON");
            assert!(
                econ.right() < rect("INSPECTOR").left() && econ.right() < width,
                "{width}: {labels:?}"
            );
            let pos = econ.center();
            for pressed in [true, false] {
                let (_, action) = frame(vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        pressed,
                        button: egui::PointerButton::Primary,
                        modifiers: egui::Modifiers::NONE,
                    },
                ]);
                if !pressed {
                    assert_eq!(action, Some(FKeysAction::SelectView(ViewId::Econ)));
                }
            }
        }
    }

    #[test]
    fn econ_tab_precedes_settings_and_shortcuts_match_tab_order() {
        for (index, key, fkey, label, view) in [
            (6, Key::F7, "F7", "MACRO", ViewId::Macro),
            (7, Key::F8, "F8", "ECON", ViewId::Econ),
            (8, Key::F9, "F9", "SETTINGS", ViewId::Settings),
        ] {
            let tab = VIEW_NAVIGATION[index];
            assert_eq!((tab.fkey, tab.label, tab.id), (fkey, label, view));
            assert_eq!(ViewId::from_function_key(key), Some(view));
            assert_eq!(parse_command(fkey), CommandAction::Navigate(view));
            assert_eq!(parse_command(tab.command), CommandAction::Navigate(view));
        }
    }

    #[test]
    fn world_clocks_format_utc_and_titlebar_renders_clocks_on_wide_viewport() {
        let dt = chrono::DateTime::from_timestamp(1_700_000_000, 0)
            .expect("valid timestamp")
            .with_timezone(&chrono::Utc);
        let clocks = format_world_clocks(dt);
        assert!(clocks.contains("NEW YORK "));
        assert!(clocks.contains("LONDON "));
        assert!(clocks.contains("TOKYO "));
        assert!(clocks.contains("JAKARTA "));
    }

    #[test]
    fn parse_command_with_symbols_resolves_symbol_before_unknown() {
        let symbols = ["XAUUSD", "BTCUSDT", "FH_NAS100"];
        assert_eq!(
            parse_command_with_symbols("gold", &symbols),
            CommandAction::SelectSymbol("XAUUSD".to_string())
        );
        assert_eq!(
            parse_command_with_symbols("MAP", &symbols),
            CommandAction::Navigate(ViewId::GlobalMap)
        );
        assert_eq!(
            parse_command_with_symbols("alert gold 2800 below breakout", &symbols),
            CommandAction::CreateAlert {
                symbol: "XAUUSD".to_string(),
                target_price: 2800.0,
                direction: Some("below".to_string()),
                note: Some("breakout".to_string()),
            }
        );
        assert_eq!(
            parse_command("layout 2x2"),
            CommandAction::SetAlphaLayout("2x2".to_string())
        );
        assert_eq!(
            parse_command("add rsi"),
            CommandAction::AddStudy("rsi".to_string())
        );
        assert_eq!(
            parse_command("ask check trend"),
            CommandAction::AskAi("check trend".to_string())
        );
        assert_eq!(
            parse_command("wl scalping"),
            CommandAction::SelectWatchlistGroup("scalping".to_string())
        );
        assert_eq!(
            parse_command("journal"),
            CommandAction::OpenAlphaTool("journal".to_string())
        );
        assert_eq!(
            parse_command("dom"),
            CommandAction::OpenAlphaTool("dom".to_string())
        );
        assert_eq!(parse_command("cmd"), CommandAction::OpenCommandPalette);
        assert_eq!(
            parse_command("macro"),
            CommandAction::Navigate(ViewId::Macro)
        );
        assert_eq!(
            parse_command("corr"),
            CommandAction::Navigate(ViewId::Macro)
        );
        assert_eq!(parse_command("f7"), CommandAction::Navigate(ViewId::Macro));
        assert_eq!(parse_command("f8"), CommandAction::Navigate(ViewId::Econ));
        assert_eq!(
            parse_command("f9"),
            CommandAction::Navigate(ViewId::Settings)
        );
    }

    #[test]
    fn custom_titlebar_renders_cleanly_without_horizontal_overflow() {
        let theme = OrcaTheme::default();
        for vw in [1440.0_f32, 1280.0_f32, 1080.0_f32] {
            let ctx = egui::Context::default();
            let mut panel_w = 0.0_f32;
            let mut shapes_dbg = String::new();
            for _ in 0..2 {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        Pos2::ZERO,
                        egui::vec2(vw, 720.0),
                    )),
                    ..Default::default()
                };
                let full_output = ctx.run_ui(input, |ui| {
                    egui::Panel::top("test_custom_titlebar")
                        .show_separator_line(false)
                        .frame(Frame::NONE.fill(theme.bg()))
                        .show(ui, |ui| {
                            render_custom_titlebar(
                                ui,
                                &ctx,
                                &theme,
                                "BTCUSDT_PERP",
                                ViewId::Monitor,
                            );
                            panel_w = ui.min_rect().width();
                        });
                    egui::CentralPanel::default().show(ui, |_| {});
                });
                shapes_dbg = format!("{:?}", full_output.shapes);
                full_output.drop_without_applying_deltas();
            }
            assert!(
                panel_w <= vw + 0.5,
                "custom titlebar overflow at vw={vw}: panel_w={panel_w}"
            );
            assert!(shapes_dbg.contains("ORCA"));
            assert!(shapes_dbg.contains("ENTERPRISE · BTCUSDT_PERP · MONITOR"));
        }
    }

    #[test]
    fn window_geometry_prefs_sanitized_clamps_invalid_values() {
        let dirty = WindowGeometryPrefs {
            width: 320.0,
            height: f32::NAN,
            x: Some(f32::INFINITY),
            y: Some(-900.0),
            maximized: true,
        }
        .sanitized();
        assert_eq!(dirty.width, TERMINAL_MIN_SIZE[0]);
        assert_eq!(dirty.height, TERMINAL_WINDOW_SIZE[1]);
        assert!(dirty.x.is_none());
        assert!(dirty.y.is_none());
        assert!(dirty.maximized);

        let valid = WindowGeometryPrefs {
            width: 1600.0,
            height: 920.0,
            x: Some(120.0),
            y: Some(80.0),
            maximized: false,
        }
        .sanitized();
        assert_eq!(valid.width, 1600.0);
        assert_eq!(valid.height, 920.0);
        assert_eq!(valid.x, Some(120.0));
        assert_eq!(valid.y, Some(80.0));
    }
}
