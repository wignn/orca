use std::collections::HashMap;

use chrono::{DateTime, Datelike, FixedOffset, NaiveDate, NaiveTime, TimeZone, Utc, Weekday};
use egui::{Align, CornerRadius, Frame, Id, Key, Layout, Margin, RichText, Stroke, TextEdit};
use orca_core::{market_ipc::MarketTick, AuthProfile};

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
pub struct WorldClockEntry {
    pub code: &'static str,
    pub city: &'static str,
    pub time_str: String,
    pub zone_label: &'static str,
    pub is_utc: bool,
}

fn nth_sunday(year: i32, month: u32, nth: u32) -> NaiveDate {
    let first = NaiveDate::from_ymd_opt(year, month, 1).expect("valid first of month");
    let offset = (7 + Weekday::Sun.num_days_from_monday()
        - first.weekday().num_days_from_monday())
        % 7;
    let day = 1 + offset + (nth - 1) * 7;
    NaiveDate::from_ymd_opt(year, month, day).expect("valid nth sunday")
}

fn last_sunday(year: i32, month: u32) -> NaiveDate {
    let next_month = if month == 12 { 1 } else { month + 1 };
    let next_year = if month == 12 { year + 1 } else { year };
    let last_day = NaiveDate::from_ymd_opt(next_year, next_month, 1)
        .expect("valid next month")
        .pred_opt()
        .expect("valid pred day");
    let back = (7 + last_day.weekday().num_days_from_monday()
        - Weekday::Sun.num_days_from_monday())
        % 7;
    last_day - chrono::Duration::days(i64::from(back))
}

fn utc_datetime(date: NaiveDate, hour: u32) -> DateTime<Utc> {
    let naive = date.and_time(NaiveTime::from_hms_opt(hour, 0, 0).expect("valid hour"));
    Utc.from_utc_datetime(&naive)
}

fn is_us_dst(now: DateTime<Utc>) -> bool {
    let year = now.year();
    let start = utc_datetime(nth_sunday(year, 3, 2), 7);
    let end = utc_datetime(nth_sunday(year, 11, 1), 6);
    now >= start && now < end
}

fn is_uk_dst(now: DateTime<Utc>) -> bool {
    let year = now.year();
    let start = utc_datetime(last_sunday(year, 3), 1);
    let end = utc_datetime(last_sunday(year, 10), 1);
    now >= start && now < end
}

fn is_sydney_dst(now: DateTime<Utc>) -> bool {
    let year = now.year();
    // AEDT ends 1st Sunday in April at 03:00 AEDT = 16:00 UTC on Saturday prior,
    // and starts 1st Sunday in October at 02:00 AEST = 16:00 UTC on Saturday prior.
    let april_end = utc_datetime(nth_sunday(year, 4, 1), 16) - chrono::Duration::days(1);
    let oct_start = utc_datetime(nth_sunday(year, 10, 1), 16) - chrono::Duration::days(1);
    now < april_end || now >= oct_start
}

fn format_clock(
    now: DateTime<Utc>,
    code: &'static str,
    city: &'static str,
    offset_secs: i32,
    zone_label: &'static str,
    is_utc: bool,
) -> WorldClockEntry {
    let offset = FixedOffset::east_opt(offset_secs).expect("valid timezone offset");
    let local = now.with_timezone(&offset);
    WorldClockEntry {
        code,
        city,
        time_str: local.format("%H:%M").to_string(),
        zone_label,
        is_utc,
    }
}

/// Computes formatted times for the 9 global financial hub clocks:
/// `NY`, `LDN`, `DXB`, `BOM`, `SIN`, `HK`, `TYO`, `SYD`, `UTC`.
pub fn world_clock_entries(now: DateTime<Utc>) -> [WorldClockEntry; 9] {
    let (ny_off, ny_tz) = if is_us_dst(now) {
        (-4 * 3600, "EDT")
    } else {
        (-5 * 3600, "EST")
    };
    let (ldn_off, ldn_tz) = if is_uk_dst(now) {
        (3600, "BST")
    } else {
        (0, "GMT")
    };
    let (syd_off, syd_tz) = if is_sydney_dst(now) {
        (11 * 3600, "AEDT")
    } else {
        (10 * 3600, "AEST")
    };

    [
        format_clock(now, "NY", "NEW YORK", ny_off, ny_tz, false),
        format_clock(now, "LDN", "LONDON", ldn_off, ldn_tz, false),
        format_clock(now, "DXB", "DUBAI", 4 * 3600, "GST", false),
        format_clock(now, "BOM", "MUMBAI", 5 * 3600 + 1800, "IST", false),
        format_clock(now, "SIN", "SINGAPORE", 8 * 3600, "SGT", false),
        format_clock(now, "HK", "HONG KONG", 8 * 3600, "HKT", false),
        format_clock(now, "TYO", "TOKYO", 9 * 3600, "JST", false),
        format_clock(now, "SYD", "SYDNEY", syd_off, syd_tz, false),
        format_clock(now, "UTC", "UTC", 0, "UTC", true),
    ]
}

pub fn render_world_clocks(ui: &mut egui::Ui, theme: &OrcaTheme, now: DateTime<Utc>) {
    let entries = world_clock_entries(now);
    Frame::NONE
        .fill(theme.bar_2())
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.columns(entries.len(), |cols| {
                for (col, entry) in cols.iter_mut().zip(entries.iter()) {
                    col.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        let time_color = if entry.is_utc {
                            theme.text()
                        } else {
                            theme.amber()
                        };
                        let city_color = if entry.is_utc {
                            theme.text_2()
                        } else {
                            theme.amber_dim()
                        };
                        ui.label(
                            RichText::new(&entry.time_str)
                                .size(15.0)
                                .strong()
                                .monospace()
                                .color(time_color),
                        );
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            ui.label(
                                RichText::new(entry.code)
                                    .size(10.0)
                                    .strong()
                                    .color(city_color),
                            );
                            ui.label(
                                RichText::new(entry.zone_label)
                                    .size(9.5)
                                    .color(theme.muted()),
                            );
                        });
                    });
                }
            });
        });
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TopBarAction {
    SubmitCommand(String),
    OpenUniverse,
    OpenAuth,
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
                ui.spacing_mut().item_spacing.x = 8.0;

                // Brand mark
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
                            .size(15.0)
                            .color(theme.amber()),
                    );
                });

                // Command input group
                let hint = cmd_hint.unwrap_or("SYMBOL · HELP · LOGIN (/ to focus)");
                let cmd_frame = Frame::NONE
                    .fill(theme.panel())
                    .stroke(Stroke::new(1.0, theme.line()))
                    .corner_radius(CornerRadius::same(3))
                    .inner_margin(Margin::symmetric(6, 3));

                cmd_frame.show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let sec_label = if active_symbol.is_empty() {
                            "—"
                        } else {
                            active_symbol
                        };
                        Frame::NONE
                            .fill(theme.bar())
                            .corner_radius(CornerRadius::same(2))
                            .inner_margin(Margin::symmetric(6, 2))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(sec_label)
                                        .size(12.0)
                                        .strong()
                                        .monospace()
                                        .color(theme.amber()),
                                );
                            });

                        let edit_width = (ui.available_width() - 320.0).max(160.0);
                        let response = ui.add(
                            TextEdit::singleline(cmd_input)
                                .id(cmd_id)
                                .desired_width(edit_width)
                                .frame(Frame::NONE)
                                .hint_text(
                                    RichText::new(hint).size(12.0).color(theme.muted()),
                                )
                                .font(egui::FontId::monospace(12.5)),
                        );

                        let submitted_enter = response.lost_focus()
                            && ui.input(|i| i.key_pressed(Key::Enter));

                        let go_btn = egui::Button::new(
                            RichText::new("GO")
                                .size(11.5)
                                .strong()
                                .color(theme.on_amber()),
                        )
                        .fill(theme.amber())
                        .stroke(Stroke::NONE)
                        .corner_radius(CornerRadius::same(2));

                        if ui.add(go_btn).clicked() || submitted_enter {
                            let submitted = std::mem::take(cmd_input);
                            if !submitted.trim().is_empty() {
                                action = Some(TopBarAction::SubmitCommand(submitted));
                            }
                        }
                    });
                });

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let profile_btn = if let Some(profile) = auth {
                        let label = profile
                            .name
                            .as_deref()
                            .or(profile.email.as_deref())
                            .unwrap_or("ACCOUNT");
                        egui::Button::new(
                            RichText::new(label)
                                .size(11.0)
                                .strong()
                                .color(theme.text()),
                        )
                        .fill(theme.bar())
                        .stroke(Stroke::new(1.0, theme.amber_dim()))
                        .corner_radius(CornerRadius::same(3))
                    } else {
                        egui::Button::new(
                            RichText::new("LOGIN")
                                .size(11.0)
                                .strong()
                                .color(theme.on_amber()),
                        )
                        .fill(theme.amber())
                        .stroke(Stroke::new(1.0, theme.amber()))
                        .corner_radius(CornerRadius::same(3))
                    };

                    if ui.add(profile_btn).clicked() {
                        action = Some(TopBarAction::OpenAuth);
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
        .inner_margin(Margin::symmetric(10, 4))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                for entry in VIEW_NAVIGATION {
                    let is_active = active_view == entry.id;
                    let fill = if is_active {
                        theme.amber()
                    } else {
                        theme.bar()
                    };
                    let key_color = if is_active {
                        theme.on_amber()
                    } else {
                        theme.amber()
                    };
                    let text_color = if is_active {
                        theme.on_amber()
                    } else {
                        theme.text_2()
                    };

                    let mut job = egui::text::LayoutJob::default();
                    job.append(
                        &format!("{} ", entry.fkey),
                        0.0,
                        egui::TextFormat {
                            font_id: egui::FontId::monospace(11.0),
                            color: key_color,
                            ..Default::default()
                        },
                    );
                    job.append(
                        entry.label,
                        0.0,
                        egui::TextFormat {
                            font_id: egui::FontId::proportional(11.5),
                            color: text_color,
                            ..Default::default()
                        },
                    );

                    let btn = egui::Button::new(job)
                        .fill(fill)
                        .stroke(Stroke::new(
                            1.0,
                            if is_active {
                                theme.amber()
                            } else {
                                theme.line_2()
                            },
                        ))
                        .corner_radius(CornerRadius::same(2));
                    if ui
                        .add(btn)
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
                    if signed_in {
                        if research_enabled {
                            let active = active_view == ViewId::Research;
                            let btn = egui::Button::new(
                                RichText::new("RESEARCH")
                                    .size(10.5)
                                    .strong()
                                    .color(if active {
                                        theme.on_amber()
                                    } else {
                                        theme.amber()
                                    }),
                            )
                            .fill(if active {
                                theme.amber()
                            } else {
                                theme.panel()
                            })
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
                                        ui.spacing_mut().item_spacing.x = 4.0;
                                        ui.label(
                                            RichText::new("LINK A")
                                                .size(10.5)
                                                .strong()
                                                .monospace()
                                                .color(theme.amber()),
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

/// Renders the live tick ticker strip across priority & streamed instruments.
pub fn render_tick_ticker_bar(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    ticks: &HashMap<String, MarketTick>,
    active_symbol: &str,
) -> Option<String> {
    let mut clicked_symbol = None;
    let mut display_symbols: Vec<String> = PRIORITY_SYMBOLS
        .iter()
        .map(|s| (*s).to_string())
        .collect();
    for sym in ticks.keys() {
        if !display_symbols.iter().any(|s| s == sym) && display_symbols.len() < 12 {
            display_symbols.push(sym.clone());
        }
    }

    Frame::NONE
        .fill(theme.panel())
        .stroke(Stroke::new(1.0, theme.line_2()))
        .inner_margin(Margin::symmetric(10, 3))
        .show(ui, |ui| {
            egui::ScrollArea::horizontal()
                .id_salt("orca_live_ticker_strip")
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        ui.label(
                            RichText::new("TICKS")
                                .size(10.0)
                                .strong()
                                .monospace()
                                .color(theme.amber()),
                        );
                        for sym in display_symbols {
                            let tick = ticks.get(&sym);
                            let is_active = sym == active_symbol;
                            let (price_str, chg_str, color) = if let Some(t) = tick {
                                let dir_color = if t.d > 0 {
                                    theme.up()
                                } else if t.d < 0 {
                                    theme.down()
                                } else {
                                    theme.text_2()
                                };
                                let chg = t
                                    .chg24
                                    .map(|c| format!(" {c:+.2}%"))
                                    .unwrap_or_default();
                                (format_price(t.p), chg, dir_color)
                            } else {
                                ("—".to_string(), String::new(), theme.muted())
                            };

                            let mut job = egui::text::LayoutJob::default();
                            job.append(
                                &format!("{sym} "),
                                0.0,
                                egui::TextFormat {
                                    font_id: egui::FontId::monospace(10.5),
                                    color: if is_active {
                                        theme.amber()
                                    } else {
                                        theme.text()
                                    },
                                    ..Default::default()
                                },
                            );
                            job.append(
                                &format!("{price_str}{chg_str}"),
                                0.0,
                                egui::TextFormat {
                                    font_id: egui::FontId::monospace(10.5),
                                    color,
                                    ..Default::default()
                                },
                            );

                            let btn = egui::Button::new(job)
                                .fill(if is_active {
                                    theme.sel()
                                } else {
                                    theme.bar_2()
                                })
                                .stroke(Stroke::new(
                                    1.0,
                                    if is_active {
                                        theme.amber()
                                    } else {
                                        theme.line_2()
                                    },
                                ))
                                .corner_radius(CornerRadius::same(2));
                            if ui.add(btn).clicked() {
                                clicked_symbol = Some(sym);
                            }
                        }
                    });
                });
        });

    clicked_symbol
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
        .inner_margin(Margin::symmetric(10, 4))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 14.0;

                // WS Gateway status dot + label
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    let dot_color = if ws_connected {
                        theme.up()
                    } else {
                        theme.warn()
                    };
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                    ui.painter().rect_filled(rect, CornerRadius::same(4), dot_color);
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
                        .color(if ws_connected {
                            theme.up()
                        } else {
                            theme.text_2()
                        }),
                    );
                });

                ui.label(
                    RichText::new(format!("MSGS: {msg_count}"))
                        .size(10.5)
                        .monospace()
                        .color(theme.text_2()),
                );
                ui.label(
                    RichText::new(format!("SYMBOLS LIVE: {tick_symbol_count}"))
                        .size(10.5)
                        .monospace()
                        .color(theme.muted()),
                );

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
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
                    .stroke(Stroke::new(1.0, theme.line()));
                    if ui.add(theme_btn).clicked() {
                        action = Some(StatusAction::ToggleTheme);
                    }

                    if theme.resolved() == ResolvedTheme::Dark {
                        let surface_btn = egui::Button::new(
                            RichText::new(theme.dark_surface().label())
                                .size(10.0)
                                .monospace()
                                .color(theme.amber()),
                        )
                        .fill(theme.bar())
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

    #[test]
    fn world_clock_entries_formats_all_nine_hubs_with_dst() {
        // July 15, 2026 12:00 UTC: US EDT (-4), UK BST (+1), Sydney AEST (+10)
        let july = Utc.with_ymd_and_hms(2026, 7, 15, 12, 0, 0).unwrap();
        let entries = world_clock_entries(july);
        let codes: Vec<&str> = entries.iter().map(|e| e.code).collect();
        assert_eq!(
            codes,
            vec!["NY", "LDN", "DXB", "BOM", "SIN", "HK", "TYO", "SYD", "UTC"]
        );
        assert_eq!(entries[0].time_str, "08:00"); // NY EDT
        assert_eq!(entries[1].time_str, "13:00"); // LDN BST
        assert_eq!(entries[2].time_str, "16:00"); // DXB +4
        assert_eq!(entries[3].time_str, "17:30"); // BOM +5:30
        assert_eq!(entries[4].time_str, "20:00"); // SIN +8
        assert_eq!(entries[5].time_str, "20:00"); // HK +8
        assert_eq!(entries[6].time_str, "21:00"); // TYO +9
        assert_eq!(entries[7].time_str, "22:00"); // SYD AEST +10
        assert_eq!(entries[8].time_str, "12:00"); // UTC
    }
}
