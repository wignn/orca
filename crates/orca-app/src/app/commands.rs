use super::*;

impl OrcaApp {
    pub(super) fn handle_global_shortcuts(&mut self, ctx: &egui::Context) {
        if self.is_startup_update_splash_active() {
            return;
        }
        if self.is_login_only_mode() {
            let mut escape_pressed = false;
            ctx.input(|input| {
                if input.key_pressed(Key::Escape) {
                    escape_pressed = true;
                }
            });
            if escape_pressed && self.auth_busy {
                self.cancel_google_login();
            }
            return;
        }

        let mut target_view = None;
        let mut escape_pressed = false;
        let mut focus_cmd = false;
        let mut open_symbol_picker = false;
        let mut open_command_palette = false;
        let mut toggle_fullscreen = None;

        let any_modal_open = self.social_lightbox.is_some()
            || self.news_reader.is_some()
            || self.show_help_modal
            || self.symbol_search.is_open()
            || self.command_palette.open
            || self.show_auth_modal;
        let typing_active = ctx.text_edit_focused();

        ctx.input(|input| {
            for key in [
                Key::F1,
                Key::F2,
                Key::F3,
                Key::F4,
                Key::F5,
                Key::F6,
                Key::F7,
                Key::F8,
                Key::F9,
            ] {
                if input.key_pressed(key) {
                    target_view = ViewId::from_function_key(key);
                    break;
                }
            }

            if target_view.is_none()
                && !typing_active
                && !any_modal_open
                && input.modifiers.command
                && !input.modifiers.alt
            {
                for (key, view) in [
                    (Key::Num1, ViewId::Monitor),
                    (Key::Num2, ViewId::Alpha),
                    (Key::Num3, ViewId::Heatmap),
                    (Key::Num4, ViewId::GlobalMap),
                    (Key::Num5, ViewId::News),
                    (Key::Num6, ViewId::SystemLog),
                    (Key::Num7, ViewId::Macro),
                    (Key::Num8, ViewId::Econ),
                    (Key::Num9, ViewId::Settings),
                    (Key::Comma, ViewId::Settings),
                ] {
                    if input.key_pressed(key) {
                        target_view = Some(view);
                        break;
                    }
                }
            }

            if input.key_pressed(Key::F11) {
                toggle_fullscreen = Some(!input.viewport().fullscreen.unwrap_or(false));
            }

            if input.key_pressed(Key::Escape) {
                escape_pressed = true;
            }

            if !typing_active
                && !any_modal_open
                && input.modifiers.command
                && input.key_pressed(Key::K)
            {
                open_symbol_picker = true;
            }

            if !typing_active
                && !any_modal_open
                && input.modifiers.command
                && input.modifiers.shift
                && input.key_pressed(Key::P)
            {
                open_command_palette = true;
            }

            if !typing_active
                && !any_modal_open
                && (input.key_pressed(Key::Slash) || input.key_pressed(Key::Backtick))
            {
                focus_cmd = true;
            }
        });

        if let Some(next_fs) = toggle_fullscreen {
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(next_fs));
        }

        if open_symbol_picker {
            self.open_symbol_search();
        }

        if open_command_palette {
            self.command_palette.open();
        }

        if let Some(view) = target_view {
            self.set_active_view(view);
        }

        if escape_pressed {
            if self.command_palette.open {
                self.command_palette.close();
            } else if self.social_lightbox.is_some() {
                self.social_lightbox = None;
            } else if self.news_reader.is_some() {
                self.news_reader = None;
            } else if self.symbol_search.is_open() {
                self.symbol_search.close();
            } else if self.show_auth_modal {
                self.show_auth_modal = false;
            } else if self.show_help_modal {
                self.show_help_modal = false;
            } else {
                self.show_inspector = false;
                if self.alpha_date_open {
                    self.alpha_date_open = false;
                } else if !any_modal_open && self.active_view == ViewId::Alpha {
                    let toolbar_overlay_open = self
                        .alpha_drawing_toolbar
                        .state
                        .expanded_category
                        .is_some()
                        || self.alpha_drawing_toolbar.state.search_open
                        || self.alpha_drawing_toolbar.state.show_color_picker;
                    let any_zoom_active = self.chart_panel.is_zoom_mode_active()
                        || self
                            .alpha_split
                            .secondary_slots
                            .iter()
                            .take(self.alpha_split.mode.slot_count().saturating_sub(1))
                            .any(|s| s.chart.is_zoom_mode_active());
                    if toolbar_overlay_open {
                        if let Some(cat) = self.alpha_drawing_toolbar.state.expanded_category.take()
                        {
                            egui::Popup::close_id(
                                ctx,
                                crate::views::alpha::drawing_rail::flyout_id(&cat),
                            );
                        }
                        self.alpha_drawing_toolbar.state.search_open = false;
                        self.alpha_drawing_toolbar.state.search_query.clear();
                        self.alpha_drawing_toolbar.state.show_color_picker = false;
                    } else if self.any_alpha_drawing_tool_active() || any_zoom_active {
                        self.set_alpha_drawing_tool_all(None);
                        self.set_alpha_zoom_mode_all(false);
                        self.alpha_drawing_toolbar.clear_selection();
                        self.alpha_drawing_toolbar.state.zoom_mode_active = false;
                    } else {
                        self.alpha_sidebar = None;
                        self.alpha_bottom_panel = None;
                    }
                }
            }
        }

        if let Some(lightbox) = self.social_lightbox.as_mut() {
            if lightbox.urls.len() > 1 {
                let (prev, next) = ctx.input_mut(|i| {
                    (
                        i.consume_key(egui::Modifiers::NONE, Key::ArrowLeft),
                        i.consume_key(egui::Modifiers::NONE, Key::ArrowRight),
                    )
                });
                if prev {
                    lightbox.index =
                        (lightbox.index + lightbox.urls.len() - 1) % lightbox.urls.len();
                } else if next {
                    lightbox.index = (lightbox.index + 1) % lightbox.urls.len();
                }
            }
        }

        if focus_cmd {
            self.focus_cmd_requested = true;
            ctx.memory_mut(|mem| mem.request_focus(command_bar_id()));
            ctx.input_mut(|input| {
                input.consume_key(egui::Modifiers::NONE, Key::Slash);
                input.events.retain(
                    |ev| !matches!(ev, egui::Event::Text(text) if text == "/" || text == "`"),
                );
            });
        }
    }

    pub(super) fn execute_command(&mut self, ctx: &egui::Context, raw: &str) {
        let parsed = parse_command_with_symbols(raw, &self.symbols);
        if !matches!(parsed, CommandAction::Empty) {
            self.play_click_sound();
        }
        match parsed {
            CommandAction::Empty => {}
            CommandAction::SelectSymbol(sym) => self.select_symbol(sym),
            CommandAction::SelectTimeframe(tf) => self.select_timeframe(tf),
            CommandAction::Navigate(view) => {
                self.clear_cmd_hint();
                self.set_active_view(view);
            }
            CommandAction::SetTheme(pref) => {
                self.theme.set_preference(pref);
                self.apply_theme_and_persist(ctx);
                self.set_cmd_hint(format!("THEME: {}", pref.label()));
                self.push_log("INFO", format!("Theme -> {}", pref.label()));
            }
            CommandAction::SetDarkSurface(surface) => {
                self.theme.set_dark_surface(surface);
                self.apply_theme_and_persist(ctx);
                self.set_cmd_hint(format!("SURFACE: {}", surface.label()));
                self.push_log("INFO", format!("Dark surface -> {}", surface.label()));
            }
            CommandAction::OpenAuth => {
                if self.auth.is_some() {
                    self.show_auth_modal = true;
                } else {
                    self.offline_preview = false;
                    self.show_auth_modal = false;
                }
            }
            CommandAction::OpenHelp => self.show_help_modal = true,
            CommandAction::OpenUniverse => self.open_symbol_search(),
            CommandAction::OpenCommandPalette => self.command_palette.open(),
            CommandAction::ToggleInspector => self.show_inspector = !self.show_inspector,
            CommandAction::CreateAlert {
                symbol,
                target_price,
                direction,
                note,
            } => {
                let dir = direction
                    .as_deref()
                    .map(AlertDirection::parse)
                    .unwrap_or(AlertDirection::Above);
                let baseline = self.ticks.get(&symbol).map(|t| t.p);
                let now_ms = Utc::now().timestamp_millis();
                match self.alpha_alerts.add_alert_with_meta(
                    &symbol,
                    target_price,
                    dir,
                    note,
                    now_ms,
                    false,
                    300,
                    baseline,
                ) {
                    Ok(created) => {
                        self.handle_alert_action(AlertsPanelAction::Upsert(created));
                        self.set_cmd_hint(format!(
                            "Alert armed: {symbol} {} {}",
                            dir.short_label(),
                            crate::shell::format_price(target_price)
                        ));
                    }
                    Err(err) => self.set_cmd_hint(err),
                }
            }
            CommandAction::SetAlphaLayout(mode) => {
                if let Some(grid) = SplitGridMode::parse_mode(&mode) {
                    self.set_active_view(ViewId::Alpha);
                    self.set_alpha_split_mode(grid);
                } else {
                    self.set_cmd_hint(format!(
                        "Unknown layout \"{mode}\" (use 1x1, 2x1, 1x2, 2x2)"
                    ));
                }
            }
            CommandAction::AddStudy(query) => {
                let q = query.trim().to_ascii_lowercase();
                if matches!(q.as_str(), "vp" | "svp" | "volume profile" | "session vp") {
                    self.set_active_view(ViewId::Alpha);
                    self.toggle_alpha_session_vp();
                } else if matches!(q.as_str(), "cvd" | "orderflow" | "delta") {
                    self.set_active_view(ViewId::Alpha);
                    self.toggle_alpha_cvd();
                } else {
                    let found = self
                        .alpha_study_catalog
                        .iter()
                        .find(|n| n.eq_ignore_ascii_case(query.trim()))
                        .or_else(|| {
                            self.alpha_study_catalog
                                .iter()
                                .find(|n| n.to_ascii_lowercase().contains(&q))
                        })
                        .cloned();
                    if let Some(study_name) = found {
                        self.set_active_view(ViewId::Alpha);
                        if self.chart_panel.add_study_by_name(&study_name).is_some() {
                            let _ = self.persist_alpha_indicators();
                            self.persist_alpha_chart_prefs();
                            self.set_cmd_hint(format!("Added study: {study_name}"));
                        }
                    } else {
                        self.set_cmd_hint(format!("Study \"{query}\" not found"));
                    }
                }
            }
            CommandAction::AskAi(prompt) => {
                self.set_active_view(ViewId::Alpha);
                self.alpha_sidebar = Some(SidebarTab::AiAgent);
                self.refresh_committee_risk();
                self.start_ai_agent_run(prompt);
            }
            CommandAction::OpenAlphaTool(tool) => {
                self.set_active_view(ViewId::Alpha);
                match tool.as_str() {
                    "alerts" => self.alpha_sidebar = Some(SidebarTab::Alerts),
                    "dom" => self.alpha_sidebar = Some(SidebarTab::Dom),
                    "paper" => self.alpha_bottom_panel = Some(BottomTab::Paper),
                    "journal" => self.alpha_bottom_panel = Some(BottomTab::Journal),
                    "screener" => self.alpha_bottom_panel = Some(BottomTab::Screener),
                    "piascript" => self.alpha_bottom_panel = Some(BottomTab::PiaScript),
                    _ => self.set_cmd_hint(format!("Alpha tool -> {}", tool.to_ascii_uppercase())),
                }
            }
            CommandAction::SelectWatchlistGroup(query) => {
                if self
                    .monitor
                    .watchlist_groups
                    .select_group_by_name_or_id(&query)
                {
                    let _ = self.monitor.watchlist_groups.save_to_db(self.core.db());
                    self.set_cmd_hint(format!(
                        "Watchlist -> {}",
                        self.monitor.watchlist_groups.active_group_label()
                    ));
                } else {
                    self.set_cmd_hint(format!("Watchlist group \"{query}\" not found"));
                }
            }
            CommandAction::Unknown(cmd) => {
                let msg = format!("UNKNOWN COMMAND \"{cmd}\" · TYPE HELP");
                self.set_cmd_hint(msg.clone());
                self.push_log("WARN", msg);
            }
        }
    }
}
