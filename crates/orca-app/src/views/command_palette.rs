use egui::{
    vec2, Align, Align2, Area, Color32, CornerRadius, Frame, Id, Key, Layout, Margin, Order,
    RichText, Sense, Stroke, TextEdit,
};

use crate::shell::{parse_command_with_symbols, CommandAction};
use crate::theme::OrcaTheme;
use crate::views::watchlist_groups::WatchlistGroupsState;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandPaletteAction {
    ExecuteCommand(String),
    SelectSymbol(String),
    OpenSettings,
    ExportSnapshot,
    ToggleCvd,
    ToggleSessionVp,
}

#[derive(Debug, Default, Clone)]
pub struct CommandPaletteState {
    pub open: bool,
    pub query: String,
    pub selected_idx: usize,
    focus_requested: bool,
}

impl CommandPaletteState {
    pub fn open(&mut self) {
        self.open = true;
        self.selected_idx = 0;
        self.focus_requested = true;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.focus_requested = false;
    }
}

#[derive(Clone)]
struct PaletteEntry {
    badge: String,
    label: String,
    detail: String,
    keywords: String,
    action: CommandPaletteAction,
}

fn describe_command_action(raw: &str, parsed: &CommandAction) -> Option<PaletteEntry> {
    let trimmed = raw.trim();
    let (badge, label, detail) = match parsed {
        CommandAction::SelectSymbol(sym) => (
            "SYMBOL".to_string(),
            format!("Switch symbol -> {sym}"),
            "Select active market instrument".to_string(),
        ),
        CommandAction::SelectTimeframe(tf) => (
            "TF".to_string(),
            format!("Timeframe -> {tf}"),
            "Switch chart candle interval".to_string(),
        ),
        CommandAction::Navigate(view) => (
            "VIEW".to_string(),
            format!("Open {}", view.title()),
            format!("Navigate to {} tab", view.command()),
        ),
        CommandAction::SetTheme(pref) => (
            "THEME".to_string(),
            format!("Theme -> {}", pref.label()),
            "Apply terminal color palette".to_string(),
        ),
        CommandAction::SetDarkSurface(s) => (
            "SURFACE".to_string(),
            format!("Surface -> {}", s.label()),
            "Switch dark surface contrast".to_string(),
        ),
        CommandAction::CreateAlert {
            symbol,
            target_price,
            direction,
            note,
        } => (
            "ALERT".to_string(),
            format!(
                "Create Alert: {symbol} {} {target_price}",
                direction.as_deref().unwrap_or("above").to_ascii_uppercase()
            ),
            note.clone()
                .unwrap_or_else(|| "Persist alert & arm live trigger".to_string()),
        ),
        CommandAction::SetAlphaLayout(mode) => (
            "LAYOUT".to_string(),
            format!("Alpha Split Layout -> {}", mode.to_ascii_uppercase()),
            "Switch F2 Alpha chart grid".to_string(),
        ),
        CommandAction::AddStudy(study) => (
            "STUDY".to_string(),
            format!("Add Study -> {study}"),
            "Attach indicator to active Alpha chart".to_string(),
        ),
        CommandAction::AskAi(prompt) => (
            "AI".to_string(),
            format!("Ask ORCA AI -> {prompt}"),
            "Launch technical analysis run in F2 Alpha".to_string(),
        ),
        CommandAction::OpenAlphaTool(tool) => (
            "ALPHA".to_string(),
            format!("Open {} tool", tool.to_ascii_uppercase()),
            "Switch to F2 Alpha workspace panel".to_string(),
        ),
        CommandAction::SelectWatchlistGroup(grp) => (
            "GROUP".to_string(),
            format!("Watchlist Group -> {grp}"),
            "Filter F1 Monitor & Alpha Watchlist".to_string(),
        ),
        CommandAction::OpenHelp
        | CommandAction::OpenAuth
        | CommandAction::OpenUniverse
        | CommandAction::ToggleInspector
        | CommandAction::OpenCommandPalette => (
            "CMD".to_string(),
            format!("Run \"{trimmed}\""),
            "Execute workspace command".to_string(),
        ),
        CommandAction::Empty | CommandAction::Unknown(_) => return None,
    };

    Some(PaletteEntry {
        badge,
        label,
        detail,
        keywords: trimmed.to_ascii_lowercase(),
        action: CommandPaletteAction::ExecuteCommand(trimmed.to_string()),
    })
}

fn build_palette_entries(
    query: &str,
    symbols: &[String],
    groups: &WatchlistGroupsState,
    active_symbol: &str,
) -> Vec<PaletteEntry> {
    let trimmed = query.trim();
    let q_lower = trimmed.to_ascii_lowercase();
    let mut entries = Vec::new();

    if !trimmed.is_empty() {
        let parsed = parse_command_with_symbols(trimmed, symbols);
        if let Some(direct) = describe_command_action(trimmed, &parsed) {
            entries.push(direct);
        }
    }

    let mut static_entries: Vec<PaletteEntry> = vec![
        PaletteEntry {
            badge: "VIEW".into(),
            label: "Monitor Workspace (F1)".into(),
            detail: "Watchlist, orderbook, live TV, and macro feeds".into(),
            keywords: "f1 mon monitor dashboard".into(),
            action: CommandPaletteAction::ExecuteCommand("MON".into()),
        },
        PaletteEntry {
            badge: "VIEW".into(),
            label: "ORCA Alpha Charts (F2)".into(),
            detail: "Multi-chart workspace, drawings, studies, AI, and replay".into(),
            keywords: "f2 alpha chart trade".into(),
            action: CommandPaletteAction::ExecuteCommand("ALPHA".into()),
        },
        PaletteEntry {
            badge: "VIEW".into(),
            label: "Market Heatmap (F3)".into(),
            detail: "Categorized market performance treemap".into(),
            keywords: "f3 heat heatmap".into(),
            action: CommandPaletteAction::ExecuteCommand("HEATMAP".into()),
        },
        PaletteEntry {
            badge: "VIEW".into(),
            label: "Global Map (F4)".into(),
            detail: "Maritime vessels & flight tracker".into(),
            keywords: "f4 map geoint maritime flights".into(),
            action: CommandPaletteAction::ExecuteCommand("MAP".into()),
        },
        PaletteEntry {
            badge: "VIEW".into(),
            label: "News Wire & X Feed (F5)".into(),
            detail: "Macro headlines, translation reader, and X posts".into(),
            keywords: "f5 news twitter x feed".into(),
            action: CommandPaletteAction::ExecuteCommand("NEWS".into()),
        },
        PaletteEntry {
            badge: "VIEW".into(),
            label: "Macro & Correlation Desk (F7)".into(),
            detail: "Cross-asset correlation matrix, liquidity regime, sessions & calendar".into(),
            keywords: "f7 macro corr correlation calendar liquidity sessions yield".into(),
            action: CommandPaletteAction::ExecuteCommand("MACRO".into()),
        },
        PaletteEntry {
            badge: "VIEW".into(),
            label: "Economic Monitor (F8)".into(),
            detail: "Energy, World Bank indicators, minerals, food and regional data".into(),
            keywords: "f8 econ economy worldbank eia inventory nightlights".into(),
            action: CommandPaletteAction::ExecuteCommand("ECON".into()),
        },
        PaletteEntry {
            badge: "VIEW".into(),
            label: "Settings & Webhooks (F9)".into(),
            detail: "AI provider, Alert toast/webhooks, Discord RPC, updates".into(),
            keywords: "f9 settings config webhooks discord telegram".into(),
            action: CommandPaletteAction::OpenSettings,
        },
        PaletteEntry {
            badge: "LAYOUT".into(),
            label: "Alpha Layout: 1x1 Single".into(),
            detail: "Single full-size primary Alpha chart".into(),
            keywords: "layout 1x1 single chart split".into(),
            action: CommandPaletteAction::ExecuteCommand("layout 1x1".into()),
        },
        PaletteEntry {
            badge: "LAYOUT".into(),
            label: "Alpha Layout: 2x1 Side-by-Side".into(),
            detail: "Two vertical split charts with sync".into(),
            keywords: "layout 2x1 split dual".into(),
            action: CommandPaletteAction::ExecuteCommand("layout 2x1".into()),
        },
        PaletteEntry {
            badge: "LAYOUT".into(),
            label: "Alpha Layout: 1x2 Stacked".into(),
            detail: "Two horizontal split charts".into(),
            keywords: "layout 1x2 stacked split".into(),
            action: CommandPaletteAction::ExecuteCommand("layout 1x2".into()),
        },
        PaletteEntry {
            badge: "LAYOUT".into(),
            label: "Alpha Layout: 2x2 Quad Grid".into(),
            detail: "Four synchronized multi-timeframe or multi-asset charts".into(),
            keywords: "layout 2x2 quad grid split multi".into(),
            action: CommandPaletteAction::ExecuteCommand("layout 2x2".into()),
        },
        PaletteEntry {
            badge: "FLOW".into(),
            label: "Toggle Session Volume Profile (POC / VAH / VAL)".into(),
            detail: "Overlay current session Value Area & Point of Control".into(),
            keywords: "vp volume profile poc vah val session flow".into(),
            action: CommandPaletteAction::ToggleSessionVp,
        },
        PaletteEntry {
            badge: "FLOW".into(),
            label: "Toggle Cumulative Volume Delta (CVD)".into(),
            detail: "Attach or remove live orderflow CVD lower pane".into(),
            keywords: "cvd delta orderflow volume flow".into(),
            action: CommandPaletteAction::ToggleCvd,
        },
        PaletteEntry {
            badge: "ALPHA".into(),
            label: "Open DOM Ladder & Order Entry".into(),
            detail: "Interactive bid/ask ladder & bracket execution".into(),
            keywords: "dom ladder book order".into(),
            action: CommandPaletteAction::ExecuteCommand("dom".into()),
        },
        PaletteEntry {
            badge: "ALPHA".into(),
            label: "Open Trade Journal & Analytics".into(),
            detail: "Equity curve, win rate, session stats, and AI trade review".into(),
            keywords: "journal trade log analytics review".into(),
            action: CommandPaletteAction::ExecuteCommand("journal".into()),
        },
        PaletteEntry {
            badge: "ALPHA".into(),
            label: "Open Price Alerts Panel".into(),
            detail: format!("Manage price & % change alerts for {active_symbol}"),
            keywords: "alerts notification trigger".into(),
            action: CommandPaletteAction::ExecuteCommand("alerts".into()),
        },
        PaletteEntry {
            badge: "STUDY".into(),
            label: "Add Study: RSI".into(),
            detail: "Attach Relative Strength Index indicator".into(),
            keywords: "add rsi indicator study".into(),
            action: CommandPaletteAction::ExecuteCommand("add rsi".into()),
        },
        PaletteEntry {
            badge: "STUDY".into(),
            label: "Add Study: EMA".into(),
            detail: "Attach Exponential Moving Average overlay".into(),
            keywords: "add ema moving average study".into(),
            action: CommandPaletteAction::ExecuteCommand("add ema".into()),
        },
        PaletteEntry {
            badge: "STUDY".into(),
            label: "Add Study: MACD".into(),
            detail: "Attach MACD oscillator pane".into(),
            keywords: "add macd momentum study".into(),
            action: CommandPaletteAction::ExecuteCommand("add macd".into()),
        },
        PaletteEntry {
            badge: "EXPORT".into(),
            label: "Export Active Chart PNG Snapshot".into(),
            detail: "Save high-resolution PNG of current Alpha chart".into(),
            keywords: "snapshot png camera screenshot".into(),
            action: CommandPaletteAction::ExportSnapshot,
        },
        PaletteEntry {
            badge: "THEME".into(),
            label: "Switch Theme: Dark / Light / Obsidian".into(),
            detail: "Toggle dark mode appearance".into(),
            keywords: "theme dark light obsidian pitchblack".into(),
            action: CommandPaletteAction::ExecuteCommand("dark".into()),
        },
        PaletteEntry {
            badge: "GROUP".into(),
            label: "Watchlist Group: ALL".into(),
            detail: "Show all instruments with pinned favorites first".into(),
            keywords: "watchlist group all wl".into(),
            action: CommandPaletteAction::ExecuteCommand("wl all".into()),
        },
        PaletteEntry {
            badge: "GROUP".into(),
            label: "Watchlist Group: ★ Favorites".into(),
            detail: format!("Show {} pinned instruments", groups.favorites.len()),
            keywords: "watchlist group favorites star wl".into(),
            action: CommandPaletteAction::ExecuteCommand("wl fav".into()),
        },
    ];

    for g in &groups.groups {
        static_entries.push(PaletteEntry {
            badge: "GROUP".into(),
            label: format!("Watchlist Group: {}", g.name),
            detail: format!("{} instruments", g.symbols.len()),
            keywords: format!("wl watchlist group {}", g.name.to_ascii_lowercase()),
            action: CommandPaletteAction::ExecuteCommand(format!("wl {}", g.name)),
        });
    }

    for entry in static_entries {
        if q_lower.is_empty()
            || entry.label.to_ascii_lowercase().contains(&q_lower)
            || entry.detail.to_ascii_lowercase().contains(&q_lower)
            || entry.keywords.contains(&q_lower)
            || entry.badge.to_ascii_lowercase().contains(&q_lower)
        {
            entries.push(entry);
        }
    }

    // Add symbol matches at the tail (or top hits when searching tickers).
    let max_syms = if q_lower.is_empty() { 6 } else { 12 };
    let mut added_syms = 0usize;
    for sym in symbols {
        if added_syms >= max_syms {
            break;
        }
        if q_lower.is_empty() || sym.to_ascii_lowercase().contains(&q_lower) {
            entries.push(PaletteEntry {
                badge: "SYM".into(),
                label: sym.clone(),
                detail: "Switch terminal active instrument".into(),
                keywords: sym.to_ascii_lowercase(),
                action: CommandPaletteAction::SelectSymbol(sym.clone()),
            });
            added_syms += 1;
        }
    }

    entries.truncate(18);
    entries
}

/// Renders the Ctrl+Shift+P Universal Command Palette modal.
pub fn render_command_palette(
    ctx: &egui::Context,
    theme: &OrcaTheme,
    state: &mut CommandPaletteState,
    symbols: &[String],
    groups: &WatchlistGroupsState,
    active_symbol: &str,
) -> Option<CommandPaletteAction> {
    if !state.open {
        return None;
    }

    let viewport = ctx.viewport_rect();
    let modal_w = 560.0_f32.min((viewport.width() - 32.0).max(280.0));
    let mut emitted = None;
    let mut close_now = false;

    Area::new(Id::unique("orca_cmd_palette_backdrop"))
        .order(Order::Middle)
        .fade_in(false)
        .default_size(viewport.size())
        .fixed_pos(viewport.min)
        .show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(viewport.size(), Sense::click());
            crate::shell::consume_scroll_if_hovered(ui, rect);
            ui.painter()
                .rect_filled(rect, CornerRadius::ZERO, Color32::from_black_alpha(150));
            if resp.clicked() {
                close_now = true;
            }
        });

    let entries = build_palette_entries(&state.query, symbols, groups, active_symbol);
    if !entries.is_empty() && state.selected_idx >= entries.len() {
        state.selected_idx = entries.len() - 1;
    } else if entries.is_empty() {
        state.selected_idx = 0;
    }

    let (esc, down, up, enter) = ctx.input(|i| {
        (
            i.key_pressed(Key::Escape),
            i.key_pressed(Key::ArrowDown),
            i.key_pressed(Key::ArrowUp),
            i.key_pressed(Key::Enter),
        )
    });

    if esc {
        state.close();
        return None;
    }
    if down && !entries.is_empty() {
        state.selected_idx = (state.selected_idx + 1) % entries.len();
    } else if up && !entries.is_empty() {
        state.selected_idx = state
            .selected_idx
            .checked_sub(1)
            .unwrap_or(entries.len() - 1);
    }

    if enter {
        if let Some(chosen) = entries.get(state.selected_idx) {
            emitted = Some(chosen.action.clone());
            close_now = true;
        }
    }

    Area::new(Id::unique("orca_cmd_palette_modal"))
        .order(Order::Foreground)
        .fade_in(false)
        .default_size(vec2(modal_w, 380.0))
        .anchor(Align2::CENTER_TOP, vec2(0.0, 68.0))
        .show(ctx, |ui| {
            Frame::NONE
                .fill(theme.panel())
                .stroke(Stroke::new(1.0, theme.accent_dim()))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin::same(12))
                .show(ui, |ui| {
                    ui.set_width(modal_w - 24.0);
                    ui.set_max_width(modal_w - 24.0);
                    ui.spacing_mut().item_spacing.y = 6.0;

                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("COMMAND PALETTE")
                                .size(10.5)
                                .strong()
                                .monospace()
                                .color(theme.accent()),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.small_button("ESC").clicked() {
                                close_now = true;
                            }
                            ui.label(
                                RichText::new("alert BTC 95000 · layout 2x2 · add rsi · wl fav · ask ai")
                                    .size(9.5)
                                    .monospace()
                                    .color(theme.muted()),
                            );
                        });
                    });

                    let input_id = Id::unique("orca_command_palette_input");
                    let edit_resp = ui.add(
                        TextEdit::singleline(&mut state.query)
                            .id(input_id)
                            .desired_width(f32::INFINITY)
                            .hint_text("Type a command, layout, study, watchlist group, or symbol…")
                            .font(egui::FontId::monospace(12.0)),
                    );
                    if state.focus_requested {
                        edit_resp.request_focus();
                        state.focus_requested = false;
                    }
                    if edit_resp.changed() {
                        state.selected_idx = 0;
                    }

                    ui.separator();

                    egui::ScrollArea::vertical()
                        .id_salt("orca_cmd_palette_list")
                        .max_height(280.0)
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 3.0;
                            if entries.is_empty() {
                                ui.label(
                                    RichText::new("No matching commands or symbols.")
                                        .size(10.5)
                                        .monospace()
                                        .color(theme.muted()),
                                );
                                return;
                            }

                            for (idx, entry) in entries.iter().enumerate() {
                                let selected = idx == state.selected_idx;
                                let row_resp = Frame::NONE
                                    .fill(if selected { theme.sel() } else { theme.bar_2() })
                                    .stroke(Stroke::new(
                                        1.0,
                                        if selected { theme.accent() } else { theme.line_2() },
                                    ))
                                    .corner_radius(CornerRadius::same(3))
                                    .inner_margin(Margin::symmetric(8, 5))
                                    .show(ui, |ui| {
                                        let row_w = ui.available_width().max(160.0);
                                        ui.set_width(row_w);
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 8.0;
                                            Frame::NONE
                                                .fill(theme.bar())
                                                .stroke(Stroke::new(1.0, theme.line()))
                                                .corner_radius(CornerRadius::same(2))
                                                .inner_margin(Margin::symmetric(5, 1))
                                                .show(ui, |ui| {
                                                    ui.label(
                                                        RichText::new(&entry.badge)
                                                            .size(9.0)
                                                            .strong()
                                                            .monospace()
                                                            .color(theme.accent()),
                                                    );
                                                });
                                            ui.label(
                                                RichText::new(&entry.label)
                                                    .size(11.0)
                                                    .strong()
                                                    .color(theme.text()),
                                            );
                                            ui.with_layout(
                                                Layout::right_to_left(Align::Center),
                                                |ui| {
                                                    ui.label(
                                                        RichText::new(&entry.detail)
                                                            .size(9.5)
                                                            .color(theme.muted()),
                                                    );
                                                },
                                            );
                                        });
                                    })
                                    .response
                                    .interact(Sense::click());
                                if row_resp.hovered() {
                                    state.selected_idx = idx;
                                }
                                if row_resp.clicked() {
                                    emitted = Some(entry.action.clone());
                                    close_now = true;
                                }
                            }
                        });
                });
        });

    if close_now {
        state.close();
    }
    emitted
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Pos2, Rect};

    #[test]
    fn command_palette_filters_renders_direct_commands_and_handles_keyboard_and_esc() {
        let theme = OrcaTheme::default();
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 720.0));
        let symbols = vec![
            "BTCUSDT_PERP".to_string(),
            "XAUUSD".to_string(),
            "EURUSD".to_string(),
        ];
        let groups = WatchlistGroupsState::default();
        let mut state = CommandPaletteState::default();
        state.open();
        state.query = "alert BTCUSDT_PERP 98000 above target".to_string();

        // Frame 0 sizing warmup pass
        let mut frame_t = 0.2;
        ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(frame_t),
                ..Default::default()
            },
            |ui| {
                let _ = render_command_palette(
                    ui.ctx(),
                    &theme,
                    &mut state,
                    &symbols,
                    &groups,
                    "BTCUSDT_PERP",
                );
            },
        )
        .drop_without_applying_deltas();

        // Frame 1 visible pass
        frame_t += 0.2;
        let out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(frame_t),
                ..Default::default()
            },
            |ui| {
                let _ = render_command_palette(
                    ui.ctx(),
                    &theme,
                    &mut state,
                    &symbols,
                    &groups,
                    "BTCUSDT_PERP",
                );
            },
        );
        let dbg = format!("{:?}", out.shapes);
        out.drop_without_applying_deltas();
        assert!(dbg.contains("COMMAND PALETTE"));
        assert!(dbg.contains("Create Alert: BTCUSDT_PERP ABOVE 98000"));

        // Enter selects active top match & closes palette
        frame_t += 0.2;
        let mut executed = None;
        ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(frame_t),
                events: vec![egui::Event::Key {
                    key: Key::Enter,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ui| {
                executed = render_command_palette(
                    ui.ctx(),
                    &theme,
                    &mut state,
                    &symbols,
                    &groups,
                    "BTCUSDT_PERP",
                );
            },
        )
        .drop_without_applying_deltas();
        assert_eq!(
            executed,
            Some(CommandPaletteAction::ExecuteCommand(
                "alert BTCUSDT_PERP 98000 above target".to_string()
            ))
        );
        assert!(!state.open);

        // Escape closes when reopened
        state.open();
        frame_t += 0.2;
        ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(frame_t),
                events: vec![egui::Event::Key {
                    key: Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ui| {
                let _ = render_command_palette(
                    ui.ctx(),
                    &theme,
                    &mut state,
                    &symbols,
                    &groups,
                    "BTCUSDT_PERP",
                );
            },
        )
        .drop_without_applying_deltas();
        assert!(!state.open);
    }
}
