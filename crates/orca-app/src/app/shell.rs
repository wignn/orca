use super::*;

impl OrcaApp {
    pub(super) fn render_alert_banner(&mut self, ui: &mut egui::Ui) {
        let tokens = *self.theme.tokens();
        let crit_bg = self.theme.crit_bg();
        let warn_bg = self.theme.warn_bg();
        if let Some(err) = self.runtime_error.clone() {
            let mut dismiss = false;
            Panel::top("orca_crit_alert_panel")
                .show_separator_line(false)
                .frame(
                    Frame::NONE
                        .fill(crit_bg)
                        .stroke(Stroke::new(1.0, tokens.down))
                        .inner_margin(Margin::symmetric(10, 4)),
                )
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("ERROR:")
                                .size(11.0)
                                .strong()
                                .color(tokens.down),
                        );
                        ui.label(RichText::new(&err).size(11.0).color(tokens.text));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.small_button("DISMISS").clicked() {
                                dismiss = true;
                            }
                        });
                    });
                });
            if dismiss {
                self.runtime_error = None;
            }
        } else if let Some(notice) = &self.ws_notice {
            Panel::top("orca_warn_alert_panel")
                .show_separator_line(false)
                .frame(
                    Frame::NONE
                        .fill(warn_bg)
                        .stroke(Stroke::new(1.0, tokens.warn))
                        .inner_margin(Margin::symmetric(10, 4)),
                )
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("NOTICE:")
                                .size(11.0)
                                .strong()
                                .color(tokens.warn),
                        );
                        ui.label(RichText::new(notice).size(11.0).color(tokens.text));
                    });
                });
        }
    }


    pub(super) fn render_modals(&mut self, ctx: &egui::Context) {
        if self.show_help_modal && render_help_modal(ctx, &self.theme) {
            self.show_help_modal = false;
        }

        if self.symbol_search.is_open() {
            if let Some(selected) = self.symbol_search.show(ctx, &self.symbol_instruments) {
                self.symbol_search.record_symbol(&selected);
                if let Some(slot) = self.alpha_split_target_slot.take() {
                    if let Some(req) = self.alpha_split.set_slot_symbol_and_tf(
                        slot,
                        Some(selected.symbol),
                        None,
                    ) {
                        self.alpha_split.hydrate_slot_from_cache(
                            slot,
                            self.core.db(),
                            self.auth.is_some() && !self.offline_preview,
                        );
                        self.persist_alpha_split_prefs();
                        self.spawn_split_fetches(vec![req]);
                    }
                } else {
                    self.select_symbol(selected.symbol);
                }
            }
        }
        if !self.symbol_search.is_open() {
            self.alpha_split_target_slot = None;
        }

        if self.show_auth_modal {
            if let Some(profile) = self.auth.clone() {
                if let Some(action) = render_account_modal(
                    ctx,
                    &self.theme,
                    &profile,
                    self.auth_avatar_tex.as_ref(),
                    self.ws_connected,
                    self.auth_busy,
                ) {
                    match action {
                        AuthScreenAction::SignOut => self.trigger_sign_out(),
                        AuthScreenAction::OpenSettings => {
                            self.show_auth_modal = false;
                            self.set_active_view(ViewId::Settings);
                        }
                        AuthScreenAction::CloseModal => {
                            self.show_auth_modal = false;
                        }
                        _ => {}
                    }
                }
            } else {
                self.show_auth_modal = false;
            }
        }

        if self.social_lightbox.is_some() {
            self.monitor.social_media.poll_uploads(ctx);
            if let Some(active_url) = self
                .social_lightbox
                .as_ref()
                .and_then(|lb| lb.urls.get(lb.index))
            {
                let queued = self
                    .monitor
                    .social_media
                    .request_missing([active_url.as_str()]);
                if !queued.is_empty() {
                    self.spawn_social_media_fetches(queued);
                }
            }
            let action = if let Some(lightbox) = self.social_lightbox.as_mut() {
                render_social_lightbox_modal(
                    ctx,
                    &self.theme,
                    lightbox,
                    &mut self.monitor.social_media,
                )
            } else {
                None
            };
            match action {
                Some(SocialLightboxAction::Close) => self.social_lightbox = None,
                Some(SocialLightboxAction::OpenExternalUrl(url)) => self.open_external_url(&url),
                None => {}
            }
        }

        if self.news_reader.is_some() {
            self.monitor.news_thumbs.poll_uploads(ctx);
            self.render_news_reader_modal(ctx);
        }

        if self.command_palette.open {
            if let Some(action) = render_command_palette(
                ctx,
                &self.theme,
                &mut self.command_palette,
                &self.symbols,
                &self.monitor.watchlist_groups,
                &self.active_symbol,
            ) {
                match action {
                    CommandPaletteAction::ExecuteCommand(cmd) => self.execute_command(ctx, &cmd),
                    CommandPaletteAction::SelectSymbol(sym) => self.select_symbol(sym),
                    CommandPaletteAction::OpenSettings => self.set_active_view(ViewId::Settings),
                    CommandPaletteAction::ExportSnapshot => {
                        let directory = self.core.paths().app_data_dir().join("screenshots");
                        match self.chart_panel.export_snapshot_png(ctx, &directory) {
                            Ok(path) => self.set_cmd_hint(format!("Saved {}", path.display())),
                            Err(err) => self.set_cmd_hint(err),
                        }
                    }
                    CommandPaletteAction::ToggleCvd => {
                        self.set_active_view(ViewId::Alpha);
                        self.toggle_alpha_cvd();
                    }
                    CommandPaletteAction::ToggleSessionVp => {
                        self.set_active_view(ViewId::Alpha);
                        self.toggle_alpha_session_vp();
                    }
                }
            }
        }

        self.render_alert_toasts(ctx);
        self.render_update_banner(ctx);
    }

    pub(super) fn render_alert_toasts(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        self.alert_toasts.retain(|t| t.expires_at > now);
        if self.alert_toasts.is_empty() {
            return;
        }
        let mut dismiss_id: Option<String> = None;
        let mut focus_sym: Option<String> = None;
        let items: Vec<AlertToastBanner> = self.alert_toasts.iter().cloned().collect();
        egui::Area::new(egui::Id::unique("orca_alert_toast_stack"))
            .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-14.0, 66.0))
            .order(egui::Order::Foreground)
            .fade_in(false)
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                for toast in &items {
                    Frame::NONE
                        .fill(self.theme.panel())
                        .stroke(Stroke::new(1.0, self.theme.warn()))
                        .corner_radius(CornerRadius::same(3))
                        .inner_margin(Margin::symmetric(10, 7))
                        .show(ui, |ui| {
                            ui.set_max_width(310.0);
                            ui.horizontal(|ui| {
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(&toast.title)
                                                .size(10.5)
                                                .strong()
                                                .monospace()
                                                .color(self.theme.warn()),
                                        )
                                        .frame_when_inactive(false),
                                    )
                                    .clicked()
                                {
                                    focus_sym = Some(toast.symbol.clone());
                                    dismiss_id = Some(toast.id.clone());
                                }
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui.small_button("×").clicked() {
                                        dismiss_id = Some(toast.id.clone());
                                    }
                                });
                            });
                            ui.label(
                                RichText::new(&toast.detail)
                                    .size(10.0)
                                    .monospace()
                                    .color(self.theme.text_2()),
                            );
                        });
                }
            });
        if let Some(id) = dismiss_id {
            self.alert_toasts.retain(|t| t.id != id);
        }
        if let Some(sym) = focus_sym {
            self.select_symbol(sym);
            self.set_active_view(ViewId::Alpha);
        }
    }

    pub(super) fn render_update_banner(&mut self, ctx: &egui::Context) {
        let show_banner = !self.is_startup_update_splash_active()
            && !self.settings_state.updater.dismissed
            && matches!(
                self.settings_state.updater.status,
                UpdaterStatus::Available | UpdaterStatus::Downloading | UpdaterStatus::ReadyToInstall
            );
        if show_banner {
            let mut trig_download = false;
            let mut trig_open = false;
            let mut trig_dismiss = false;
            let upd = &self.settings_state.updater;
            let version_lbl = upd.available_version.as_deref().unwrap_or("next");
            let notes_preview = format_notes_preview(&upd.release_notes, 3);
            let status = upd.status;
            let downloaded_bytes = upd.downloaded_bytes;
            let total_bytes = upd.total_bytes;

            egui::Area::new(egui::Id::unique("orca_update_banner"))
                .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-14.0, -34.0))
                .order(egui::Order::Foreground)
                .show(ctx, |ui| {
                    Frame::NONE
                        .fill(self.theme.bar())
                        .stroke(Stroke::new(1.0, self.theme.accent()))
                        .corner_radius(CornerRadius::same(3))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.set_max_width(340.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!("ORCA UPDATE v{version_lbl}"))
                                        .size(11.0)
                                        .strong()
                                        .monospace()
                                        .color(self.theme.accent()),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui
                                        .add(crate::views::alpha::workspace::terminal_button(
                                            &self.theme,
                                            "DISMISS",
                                            false,
                                        ))
                                        .clicked()
                                    {
                                        trig_dismiss = true;
                                    }
                                });
                            });
                            if !notes_preview.is_empty() {
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new(notes_preview)
                                        .size(10.0)
                                        .color(self.theme.text_2()),
                                );
                            }
                            ui.add_space(6.0);
                            match status {
                                UpdaterStatus::Available => {
                                    if ui
                                        .add(crate::views::alpha::workspace::terminal_button(
                                            &self.theme,
                                            "DOWNLOAD & VERIFY",
                                            true,
                                        ))
                                        .clicked()
                                    {
                                        trig_download = true;
                                    }
                                }
                                UpdaterStatus::Downloading => {
                                    let (fraction, progress_label) =
                                        format_download_progress(downloaded_bytes, total_bytes);
                                    render_progress_bar(
                                        ui,
                                        &self.theme,
                                        fraction,
                                        &progress_label,
                                    );
                                }
                                UpdaterStatus::ReadyToInstall => {
                                    if ui
                                        .add(crate::views::alpha::workspace::terminal_button(
                                            &self.theme,
                                            "INSTALL & RESTART",
                                            true,
                                        ))
                                        .clicked()
                                    {
                                        trig_open = true;
                                    }
                                }
                                _ => {}
                            }
                        });
                });

            if trig_dismiss {
                self.settings_state.updater.dismissed = true;
            }
            if trig_download {
                self.spawn_update_download();
            }
            if trig_open {
                self.launch_verified_installer(ctx);
            }
        }
    }


    pub(super) fn sync_viewport_window_mode(&mut self, ctx: &egui::Context) {
        if !self.is_startup_update_splash_active() && !self.auth_checked && !self.offline_preview {
            return;
        }
        let compact_mode = self.is_compact_window_mode();
        if self.window_login_mode == Some(compact_mode) {
            return;
        }
        self.window_login_mode = Some(compact_mode);
        if cfg!(test) {
            return;
        }

        let monitor_size = ctx.input(|i| i.viewport().monitor_size);
        if compact_mode {
            let size = egui::vec2(LOGIN_WINDOW_SIZE[0], LOGIN_WINDOW_SIZE[1]);
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(size));
            ctx.send_viewport_cmd(egui::ViewportCommand::MaxInnerSize(size));
            ctx.send_viewport_cmd(egui::ViewportCommand::Resizable(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
            if let Some(mon) = monitor_size {
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::Pos2::new(
                    ((mon.x - size.x) * 0.5).max(16.0),
                    ((mon.y - size.y) * 0.5).max(16.0),
                )));
            }
        } else if !self.offline_preview {
            if let Some(saved) = self.terminal_geometry.clone().map(|g| g.sanitized()) {
                let (target_w, target_h) = match monitor_size {
                    Some(mon) => (
                        saved.width.min((mon.x - 40.0).max(TERMINAL_MIN_SIZE[0])),
                        saved.height.min((mon.y - 60.0).max(TERMINAL_MIN_SIZE[1])),
                    ),
                    None => (saved.width, saved.height),
                };
                let target = egui::vec2(target_w, target_h);
                ctx.send_viewport_cmd(egui::ViewportCommand::MaxInnerSize(egui::Vec2::INFINITY));
                ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(egui::vec2(
                    TERMINAL_MIN_SIZE[0],
                    TERMINAL_MIN_SIZE[1],
                )));
                ctx.send_viewport_cmd(egui::ViewportCommand::Resizable(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(target));
                if let (Some(x), Some(y)) = (saved.x, saved.y) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::Pos2::new(
                        x, y,
                    )));
                } else if let Some(mon) = monitor_size {
                    ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::Pos2::new(
                        ((mon.x - target_w) * 0.5).max(16.0),
                        ((mon.y - target_h) * 0.5).max(16.0),
                    )));
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(saved.maximized));
            } else {
                let (target_w, target_h) = match monitor_size {
                    Some(mon) => (
                        TERMINAL_WINDOW_SIZE[0].min((mon.x - 40.0).max(TERMINAL_MIN_SIZE[0])),
                        TERMINAL_WINDOW_SIZE[1].min((mon.y - 60.0).max(TERMINAL_MIN_SIZE[1])),
                    ),
                    None => (TERMINAL_WINDOW_SIZE[0], TERMINAL_WINDOW_SIZE[1]),
                };
                let target = egui::vec2(target_w, target_h);
                ctx.send_viewport_cmd(egui::ViewportCommand::MaxInnerSize(egui::Vec2::INFINITY));
                ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(egui::vec2(
                    TERMINAL_MIN_SIZE[0],
                    TERMINAL_MIN_SIZE[1],
                )));
                ctx.send_viewport_cmd(egui::ViewportCommand::Resizable(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(target));
                if let Some(mon) = monitor_size {
                    ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::Pos2::new(
                        ((mon.x - target_w) * 0.5).max(16.0),
                        ((mon.y - target_h) * 0.5).max(16.0),
                    )));
                }
            }
        } else {
            let base = OFFLINE_WINDOW_SIZE;
            let (target_w, target_h) = match monitor_size {
                Some(mon) => (
                    base[0].min((mon.x - 40.0).max(TERMINAL_MIN_SIZE[0])),
                    base[1].min((mon.y - 60.0).max(TERMINAL_MIN_SIZE[1])),
                ),
                None => (base[0], base[1]),
            };
            let target = egui::vec2(target_w, target_h);
            ctx.send_viewport_cmd(egui::ViewportCommand::MaxInnerSize(egui::Vec2::INFINITY));
            ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(egui::vec2(
                TERMINAL_MIN_SIZE[0],
                TERMINAL_MIN_SIZE[1],
            )));
            ctx.send_viewport_cmd(egui::ViewportCommand::Resizable(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(target));
            if let Some(mon) = monitor_size {
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::Pos2::new(
                    ((mon.x - target_w) * 0.5).max(16.0),
                    ((mon.y - target_h) * 0.5).max(16.0),
                )));
            }
        }
    }


    pub(super) fn capture_terminal_geometry(&mut self, ctx: &egui::Context) {
        if cfg!(test) || self.is_compact_window_mode() || self.offline_preview {
            return;
        }
        let (minimized, fullscreen, maximized, inner_rect, outer_rect) = ctx.input(|i| {
            let vp = i.viewport();
            (
                vp.minimized.unwrap_or(false),
                vp.fullscreen.unwrap_or(false),
                vp.maximized.unwrap_or(false),
                vp.inner_rect,
                vp.outer_rect,
            )
        });
        if minimized || fullscreen {
            return;
        }
        let mut next = self.terminal_geometry.clone().unwrap_or(WindowGeometryPrefs {
            width: TERMINAL_WINDOW_SIZE[0],
            height: TERMINAL_WINDOW_SIZE[1],
            x: None,
            y: None,
            maximized: false,
        });
        next.maximized = maximized;
        if !maximized {
            if let Some(inner) = inner_rect {
                if inner.width() >= TERMINAL_MIN_SIZE[0] && inner.height() >= TERMINAL_MIN_SIZE[1] {
                    next.width = inner.width().round();
                    next.height = inner.height().round();
                }
            }
            if let Some(outer) = outer_rect {
                next.x = Some(outer.min.x.round());
                next.y = Some(outer.min.y.round());
            }
        }
        let next = next.sanitized();
        if self.terminal_geometry.as_ref() != Some(&next) {
            self.terminal_geometry = Some(next);
            self.terminal_geometry_dirty = true;
        }
        if self.terminal_geometry_dirty && self.last_geometry_sync.elapsed() >= Duration::from_secs(2)
        {
            self.persist_terminal_geometry_if_needed();
        }
    }

    pub(super) fn persist_terminal_geometry_if_needed(&mut self) {
        if cfg!(test) || !self.terminal_geometry_dirty {
            return;
        }
        if let Some(geom) = &self.terminal_geometry {
            let _ = geom.save_to_db(self.core.db());
            self.terminal_geometry_dirty = false;
            self.last_geometry_sync = Instant::now();
        }
    }

    pub(super) fn render_shell(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        self.sync_viewport_window_mode(ctx);

        if self.is_startup_update_splash_active() {
            if self.login_bg_tex.is_none() {
                self.login_bg_tex = load_login_bg_texture(ctx);
            }
            paint_login_wallpaper(
                ui.painter(),
                ctx.content_rect(),
                &self.theme,
                self.login_bg_tex.as_ref(),
            );

            let mut update_action = None;
            CentralPanel::default()
                .frame(Frame::NONE.fill(egui::Color32::TRANSPARENT))
                .show(ui, |ui| {
                    update_action = render_startup_update_screen(
                        ui,
                        &self.theme,
                        &self.settings_state.updater,
                        env!("CARGO_PKG_VERSION"),
                    );
                    render_login_overlay_chrome(ui, ctx, &self.theme);
                });

            match update_action {
                Some(StartupUpdateAction::InstallAndRestart) => {
                    self.launch_verified_installer(ctx);
                }
                Some(StartupUpdateAction::RetryCheckOrDownload) => {
                    let has_download = self.settings_state.updater.available_version.is_some()
                        && self.settings_state.updater.download_url.is_some()
                        && self.settings_state.updater.signature.is_some();
                    if has_download {
                        self.startup_update_gate = StartupUpdateGate::Updating;
                        self.spawn_update_download();
                    } else {
                        self.settings_state.updater.status = UpdaterStatus::Idle;
                        self.startup_update_gate = StartupUpdateGate::Checking {
                            started_at: Instant::now(),
                        };
                        self.spawn_update_check(false);
                    }
                }
                Some(StartupUpdateAction::Skip) => {
                    self.startup_update_gate = StartupUpdateGate::Done;
                    self.settings_state.updater.dismissed = true;
                }
                None => {}
            }

            paint_frameless_window_border(ctx, &self.theme);
            return;
        }

        if self.is_login_only_mode() {
            if self.login_bg_tex.is_none() {
                self.login_bg_tex = load_login_bg_texture(ctx);
            }
            paint_login_wallpaper(
                ui.painter(),
                ctx.content_rect(),
                &self.theme,
                self.login_bg_tex.as_ref(),
            );

            let mut login_action = None;
            CentralPanel::default()
                .frame(Frame::NONE.fill(egui::Color32::TRANSPARENT))
                .show(ui, |ui| {
                    login_action = render_login_window(
                        ui,
                        &self.theme,
                        self.auth_checked,
                        self.auth_busy,
                        self.auth_error.as_deref(),
                        env!("CARGO_PKG_VERSION"),
                    );
                    render_login_overlay_chrome(ui, ctx, &self.theme);
                });

            match login_action {
                Some(AuthScreenAction::SignInGoogle) => self.trigger_google_login(),
                Some(AuthScreenAction::CancelSignIn) => self.cancel_google_login(),
                _ => {}
            }

            self.render_update_banner(ctx);
            paint_frameless_window_border(ctx, &self.theme);
            return;
        }
        self.login_bg_tex = None;
        self.poll_auth_avatar(ctx);
        self.capture_terminal_geometry(ctx);

        Panel::top("orca_custom_titlebar_panel")
            .show_separator_line(false)
            .frame(Frame::NONE.fill(self.theme.bg()))
            .show(ui, |ui| {
                render_custom_titlebar(
                    ui,
                    ctx,
                    &self.theme,
                    &self.active_symbol,
                    self.active_view,
                );
            });

        let mut pending_topbar_action = None;
        Panel::top("orca_command_bar_panel")
            .show_separator_line(true)
            .frame(Frame::NONE.fill(self.theme.bar_2()))
            .show(ui, |ui| {
                pending_topbar_action = render_command_bar(
                    ui,
                    &self.theme,
                    &self.active_symbol,
                    &mut self.cmd_input,
                    self.cmd_hint.as_deref(),
                    self.auth.as_ref(),
                    self.auth_avatar_tex.as_ref(),
                    &mut self.focus_cmd_requested,
                );
            });

        if let Some(topbar_action) = pending_topbar_action {
            match topbar_action {
                TopBarAction::SubmitCommand(cmd) => self.execute_command(ctx, &cmd),
                TopBarAction::OpenUniverse => self.open_symbol_search(),
                TopBarAction::OpenCommandPalette => self.command_palette.open(),
                TopBarAction::OpenAuth => {
                    if self.auth.is_some() {
                        self.show_auth_modal = true;
                    } else {
                        self.offline_preview = false;
                        self.show_auth_modal = false;
                    }
                }
            }
        }

        let mut fkeys_action = None;
        Panel::top("orca_fkeys_panel")
            .show_separator_line(true)
            .frame(Frame::NONE.fill(self.theme.bg()))
            .show(ui, |ui| {
                fkeys_action = render_fkeys(
                    ui,
                    &self.theme,
                    self.active_view,
                    &self.active_symbol,
                    self.auth.is_some() || self.offline_preview,
                    self.research_enabled,
                    self.show_inspector,
                );
            });
        match fkeys_action {
            Some(FKeysAction::SelectView(view)) => self.set_active_view(view),
            Some(FKeysAction::ToggleInspector) => self.show_inspector = !self.show_inspector,
            None => {}
        }

        self.render_alert_banner(ui);

        let mut status_action = None;
        Panel::bottom("orca_status_line_panel")
            .show_separator_line(true)
            .frame(Frame::NONE.fill(self.theme.bar_2()))
            .show(ui, |ui| {
                status_action = render_status_line(
                    ui,
                    &self.theme,
                    self.ws_connected,
                    self.tick_msg_count,
                    self.ticks.len(),
                    env!("CARGO_PKG_VERSION"),
                );
            });
        if let Some(action) = status_action {
            match action {
                StatusAction::ToggleTheme => {
                    self.theme.toggle_light_dark();
                    self.apply_theme_and_persist(ctx);
                }
                StatusAction::ToggleSurface => {
                    let next = match self.theme.dark_surface() {
                        DarkSurface::Obsidian => DarkSurface::PitchBlack,
                        DarkSurface::PitchBlack => DarkSurface::Obsidian,
                    };
                    self.theme.set_dark_surface(next);
                    self.apply_theme_and_persist(ctx);
                }
            }
        }

        if self.show_inspector && (self.auth.is_some() || self.offline_preview) {
            let mut inspector_actions = Vec::new();
            let (last_price, pct_24h) = self.symbol_quote(&self.active_symbol);
            let tick = self.ticks.get(&self.active_symbol).cloned();
            Panel::right("orca_instrument_inspector_panel")
                .exact_size(300.0)
                .show_separator_line(true)
                .frame(Frame::NONE.fill(self.theme.panel()))
                .show(ui, |ui| {
                    inspector_actions = render_instrument_inspector(
                        ui,
                        &self.theme,
                        &mut self.inspector_state,
                        &self.active_symbol,
                        tick.as_ref(),
                        last_price,
                        pct_24h,
                        &self.monitor.news,
                        &self.alpha_alerts.alerts,
                    );
                });
            for action in inspector_actions {
                match action {
                    InspectorAction::Close => self.show_inspector = false,
                    InspectorAction::OpenAlpha(sym) => {
                        self.select_symbol(sym);
                        self.set_active_view(ViewId::Alpha);
                    }
                    InspectorAction::OpenSymbolNews(sym) => {
                        self.select_symbol(sym);
                        self.news_view.symbol_only = true;
                        self.set_active_view(ViewId::News);
                    }
                    InspectorAction::OpenArticle(item) => {
                        self.open_news_reader(item);
                    }
                    InspectorAction::CreateAlert {
                        symbol,
                        price,
                        direction,
                    } => {
                        let now_ms = Utc::now().timestamp_millis();
                        if let Ok(alert) =
                            self.alpha_alerts
                                .add_alert(&symbol, price, direction, None, now_ms)
                        {
                            self.handle_alert_action(AlertsPanelAction::Upsert(alert));
                            self.set_cmd_hint(format!(
                                "Alert added: {symbol} {} {}",
                                direction.as_str().to_ascii_uppercase(),
                                crate::shell::format_price(price)
                            ));
                        }
                    }
                    InspectorAction::DeleteAlert(id) => {
                        if self.alpha_alerts.delete_alert(&id) {
                            self.handle_alert_action(AlertsPanelAction::Delete(id));
                        }
                    }
                }
            }
        }

        if self.active_view == ViewId::Alpha && (self.auth.is_some() || self.offline_preview) {
            self.render_alpha_view(ui, ctx);
        } else {
            CentralPanel::default()
                .frame(
                    Frame::NONE
                        .fill(self.theme.bg())
                        .inner_margin(Margin::symmetric(10, 6)),
                )
                .show(ui, |ui| {
                    self.render_active_view(ui, ctx);
                });
        }

        self.render_modals(ctx);
        if !self.detached_charts.is_empty() {
            self.sync_chart_legend_logos(ctx);
            let actions = render_detached_chart_windows(
                ctx,
                &self.theme,
                &mut self.detached_charts,
                &self.ticks,
            );
            for action in actions {
                match action {
                    DetachedChartAction::ChangeTimeframe { id, timeframe } => {
                        let mut target_sym = None;
                        if let Some(win) = self.detached_charts.iter_mut().find(|w| w.id == id) {
                            win.chart_panel
                                .set_symbol_and_timeframe(&win.symbol, &timeframe);
                            win.chart_panel.load_sample_bars();
                            if self.auth.is_some() && !cfg!(test) && !self.offline_preview {
                                win.status = Some("LOADING…".to_string());
                                target_sym = Some(win.symbol.clone());
                            } else {
                                win.status = Some("SAMPLE".to_string());
                            }
                        }
                        if let Some(sym) = target_sym {
                            self.spawn_candles_fetch_for(sym, timeframe);
                        }
                    }
                    DetachedChartAction::FocusInMain { symbol, timeframe } => {
                        self.select_symbol(symbol);
                        self.select_timeframe(timeframe);
                        self.set_active_view(ViewId::Alpha);
                    }
                    DetachedChartAction::Close { .. } => {}
                }
            }
            self.detached_charts.retain(|w| !w.close_requested);
        }
        handle_frameless_window_chrome(ctx, &self.theme);
    }
}
