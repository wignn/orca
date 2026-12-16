use egui::{
    Align, CornerRadius, Frame, Id, Key, Layout, Margin, Pos2, Rect, RichText, Sense, Stroke,
    TextEdit,
};
use orca_core::AuthProfile;

use crate::theme::{DarkSurface, OrcaTheme, ResolvedTheme, ThemePreference};

pub const COMMAND_BAR_ID_STR: &str = "orca_command_bar";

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
    Research,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ViewNavEntry {
    pub fkey: &'static str,
    pub id: ViewId,
    pub label: &'static str,
    pub command: &'static str,
}

/// Primary `F1`–`F7` navigation items matching `src/lib/view-navigation.ts`.
pub const VIEW_NAVIGATION: [ViewNavEntry; 7] = [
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
            Key::F7 => Some(Self::Settings),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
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
    let clean = raw.trim().to_ascii_uppercase();
    if clean.is_empty() {
        return CommandAction::Empty;
    }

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
        "SET" | "SETTINGS" | "CONFIG" | "PREF" | "F7" => {
            CommandAction::Navigate(ViewId::Settings)
        }
        "RESEARCH" => CommandAction::Navigate(ViewId::Research),
        "DARK" => CommandAction::SetTheme(ThemePreference::Dark),
        "LIGHT" => CommandAction::SetTheme(ThemePreference::Light),
        "THEME AUTO" | "SYSTEM" => CommandAction::SetTheme(ThemePreference::System),
        "PITCHBLACK" | "PITCH-BLACK" | "OLED" => {
            CommandAction::SetDarkSurface(DarkSurface::PitchBlack)
        }
        "OBSIDIAN" => CommandAction::SetDarkSurface(DarkSurface::Obsidian),
        "KEYS" | "LOGIN" => CommandAction::OpenAuth,
        "HELP" | "?" => CommandAction::OpenHelp,
        "UNIV" | "SYMBOLS" => CommandAction::OpenUniverse,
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
    parse_command(raw)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TopBarAction {
    SubmitCommand(String),
    OpenUniverse,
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

fn render_brand_mark(ui: &mut egui::Ui, theme: &OrcaTheme) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), Sense::hover());
    let to_screen = |x: f32, y: f32| {
        Pos2::new(
            rect.left() + (x / 64.0) * rect.width(),
            rect.top() + (y / 64.0) * rect.height(),
        )
    };
    let stroke_w = (5.0 / 64.0) * rect.width();
    let painter = ui.painter();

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

pub fn render_command_bar(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    active_symbol: &str,
    cmd_input: &mut String,
    cmd_hint: Option<&str>,
    auth: Option<&AuthProfile>,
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
                let hint = cmd_hint.unwrap_or("SYMBOL · HELP · LOGIN");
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
                });
            });
        });

    action
}

pub fn render_fkeys(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    active_view: ViewId,
    active_symbol: &str,
    signed_in: bool,
    research_enabled: bool,
) -> Option<ViewId> {
    let mut selected = None;
    Frame::NONE
        .fill(theme.bg())
        .inner_margin(Margin::symmetric(10, 3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for entry in VIEW_NAVIGATION {
                    let is_active = active_view == entry.id;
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
                        entry.label.to_string(),
                        egui::FontId::proportional(11.0),
                        label_fg,
                    );
                    let key_box_w = key_galley.size().x + 8.0;
                    let total_w = 4.0 + key_box_w + 6.0 + lbl_galley.size().x + 10.0;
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
                        selected = Some(entry.id);
                    }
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
                                selected = Some(ViewId::Research);
                            }
                        }

                        if !active_symbol.is_empty() {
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
        assert_eq!(
            parse_command("xyzzy"),
            CommandAction::Unknown("XYZZY".to_string())
        );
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
    }
}
