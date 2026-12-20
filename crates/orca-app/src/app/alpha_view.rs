use super::*;

impl OrcaApp {
    pub(super) fn render_alpha_view(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        self.chart_panel.set_alpha_workspace(true);
        self.sync_chart_legend_logos(ctx);
        if self
            .alpha_loaded_drawings
            .insert(self.active_symbol.clone())
        {
            let stored = self.core.db().load_egui_drawings_json(&self.active_symbol);
            if let Err(err) = stored.and_then(|json| {
                json.map(|json| self.chart_panel.import_drawings_json(&json))
                    .transpose()
            }) {
                self.set_cmd_hint(format!("Could not restore drawings: {err}"));
            }
        }
        self.sync_alpha_chart_overlays();
        if !cfg!(test)
            && self.auth.is_some()
            && self.alpha_last_candle_cache_save.elapsed() >= Duration::from_secs(30)
        {
            self.alpha_last_candle_cache_save = Instant::now();
            self.persist_visible_candle_caches();
        }
        let active_slot = self.alpha_split.effective_active_slot();
        let theme = self.theme.clone();
        let mut actions = Vec::new();
        Panel::top("alpha_toolbar")
            .exact_size(workspace::TOOLBAR_HEIGHT)
            .show_separator_line(true)
            .frame(Frame::NONE.fill(theme.bar()))
            .show(ui, |ui| {
                let excluded = self.excluded_alpha_series();
                let (slot_symbol, slot_tf, slot_chart_type, active_studies, slot_preset) =
                    if active_slot > 0 {
                        if let Some(sec) = self.alpha_split.secondary_slots.get(active_slot - 1) {
                            (
                                sec.symbol.clone(),
                                sec.timeframe.clone(),
                                sec.chart.chart_type(),
                                sec.chart.removable_studies(&[]),
                                sec.chart.alpha_preset(),
                            )
                        } else {
                            (
                                self.active_symbol.clone(),
                                self.active_tf.clone(),
                                self.chart_panel.chart_type(),
                                self.chart_panel.removable_studies(&excluded),
                                self.chart_panel.alpha_preset(),
                            )
                        }
                    } else {
                        (
                            self.active_symbol.clone(),
                            self.active_tf.clone(),
                            self.chart_panel.chart_type(),
                            self.chart_panel.removable_studies(&excluded),
                            self.chart_panel.alpha_preset(),
                        )
                    };
                let (last_price, pct_24h) = self.symbol_quote(&slot_symbol);
                actions.extend(workspace::toolbar(
                    ui,
                    &theme,
                    workspace::Toolbar {
                        symbol: &slot_symbol,
                        timeframe: &slot_tf,
                        last_price,
                        pct_24h,
                        chart_type: slot_chart_type,
                        active_studies: &active_studies,
                        available_studies: &self.alpha_study_catalog,
                        study_filter: &mut self.alpha_study_filter,
                        preset: slot_preset,
                        replay: self.alpha_replay.is_active(),
                        footprint_active: self.alpha_footprint_active,
                        footprint_supported: resolve_footprint_symbol(&slot_symbol).is_some(),
                        show_session_vp: self.alpha_show_session_vp,
                        show_cvd: self.alpha_show_cvd,
                        split_mode: self.alpha_split.mode,
                        split_sync: self.alpha_split.sync.clone(),
                    },
                ));
            });
        let rail_frame = Frame::NONE.fill(theme.panel());
        let bar_frame = Frame::NONE.fill(theme.bar());
        Panel::left("alpha_drawing_rail")
            .exact_size(workspace::DRAWING_RAIL_WIDTH)
            .frame(rail_frame)
            .show_separator_line(true)
            .show(ui, |ui| {
                let (tool, magnet, locked, hidden) = if active_slot > 0 {
                    self.alpha_split
                        .secondary_slots
                        .get(active_slot - 1)
                        .map(|s| s.chart.drawing_toolbar_state())
                        .unwrap_or_else(|| self.chart_panel.drawing_toolbar_state())
                } else {
                    self.chart_panel.drawing_toolbar_state()
                };
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        actions.extend(workspace::drawing_rail(
                            ui, &theme, tool, magnet, locked, hidden,
                        ));
                    });
            });
        Panel::right("alpha_tools_rail")
            .exact_size(workspace::TOOLS_RAIL_WIDTH)
            .frame(rail_frame)
            .show_separator_line(true)
            .show(ui, |ui| {
                actions.extend(workspace::tools_rail(
                    ui,
                    &theme,
                    self.alpha_sidebar,
                    self.alpha_ai.is_busy,
                ));
            });
        if let Some(tab) = self.alpha_sidebar {
            Panel::right("alpha_right_sidebar")
                .resizable(true)
                .default_size(310.0)
                .size_range(240.0..=480.0)
                .show_separator_line(true)
                .frame(Frame::NONE.fill(theme.panel()))
                .show(ui, |ui| self.render_alpha_right_sidebar(ui, tab));
        }
        if let Some(bottom_tab) = self.alpha_bottom_panel {
            let dock_height = (ui.available_height() * 0.34).clamp(150.0, 290.0);
            Panel::bottom("alpha_bottom_dock")
                .resizable(true)
                .default_size(dock_height)
                .size_range(130.0..=360.0)
                .show_separator_line(true)
                .frame(Frame::NONE.fill(theme.panel()))
                .show(ui, |ui| {
                    actions.extend(workspace::bottom_dock_strip(ui, &theme, Some(bottom_tab)));
                    self.render_alpha_bottom_dock(ui, ctx, bottom_tab);
                });
        } else {
            Panel::bottom("alpha_bottom_strip")
                .exact_size(workspace::BOTTOM_STRIP_HEIGHT)
                .show_separator_line(true)
                .frame(Frame::NONE.fill(theme.bar_2()))
                .show(ui, |ui| {
                    actions.extend(workspace::bottom_dock_strip(ui, &theme, None));
                });
        }
        Panel::bottom("alpha_range_bar")
            .exact_size(workspace::RANGE_HEIGHT)
            .show_separator_line(true)
            .frame(bar_frame)
            .show(ui, |ui| {
                let bars = if active_slot > 0 {
                    self.alpha_split
                        .secondary_slots
                        .get(active_slot - 1)
                        .map(|s| s.chart.bars())
                        .unwrap_or_else(|| self.chart_panel.bars())
                } else {
                    self.chart_panel.bars()
                };
                let span = bars
                    .first()
                    .zip(bars.last())
                    .map_or(0, |(first, last)| (last.time - first.time).num_seconds());
                let is_sample = if active_slot > 0 {
                    self.alpha_split
                        .secondary_slots
                        .get(active_slot - 1)
                        .is_some_and(|s| s.chart.is_sample_data())
                } else {
                    self.chart_panel.is_sample_data()
                };
                let status = if self.alpha_replay.is_active() {
                    "REPLAY"
                } else if is_sample {
                    "SAMPLE"
                } else if self.ws_connected {
                    "LIVE"
                } else {
                    "HISTORY"
                };
                actions.extend(workspace::range_bar(
                    ui,
                    &theme,
                    self.alpha_range,
                    span,
                    status,
                    self.cmd_hint.as_deref(),
                ));
            });
        if self.alpha_replay.is_active() {
            Panel::bottom("alpha_replay_controls")
                .exact_size(28.0)
                .show_separator_line(true)
                .frame(bar_frame)
                .show(ui, |ui| self.render_alpha_replay(ui, ctx));
        }
        let mut chart_flags = crate::charts::ChartMutationFlags::default();
        let mut split_actions = Vec::new();
        if self.alpha_footprint_active {
            CentralPanel::default()
                .frame(Frame::NONE.fill(theme.bg()))
                .show(ui, |ui| {
                    let mapped_sym = resolve_footprint_symbol(&self.active_symbol);
                    let active_res =
                        crate::charts::footprint::normalize_footprint_resolution(&self.active_tf);
                    let mut next_tf: Option<&'static str> = None;
                    let mut do_refresh = false;
                    let mut exit_fp = false;

                    Frame::NONE
                        .fill(theme.panel())
                        .stroke(Stroke::new(1.0, theme.line()))
                        .inner_margin(Margin::symmetric(8, 3))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                workspace::render_code_badge(
                                    ui,
                                    &theme,
                                    "FOOTPRINT",
                                    20.0,
                                    theme.accent(),
                                );
                                ui.label(
                                    RichText::new(
                                        mapped_sym.unwrap_or("UNSUPPORTED INSTRUMENT"),
                                    )
                                    .size(11.0)
                                    .strong()
                                    .monospace()
                                    .color(if mapped_sym.is_some() {
                                        theme.text()
                                    } else {
                                        theme.warn()
                                    }),
                                );
                                for (res_label, tf_code) in
                                    [("1m", "1"), ("5m", "5"), ("15m", "15")]
                                {
                                    let active = active_res == res_label;
                                    if ui
                                        .add(workspace::terminal_button(&theme, res_label, active))
                                        .clicked()
                                    {
                                        next_tf = Some(tf_code);
                                    }
                                }
                                if ui
                                    .add(workspace::terminal_button(
                                        &theme,
                                        "PROFILE",
                                        self.alpha_footprint_show_profile,
                                    ))
                                    .on_hover_text("Toggle aggregate volume profile pane")
                                    .clicked()
                                {
                                    self.alpha_footprint_show_profile =
                                        !self.alpha_footprint_show_profile;
                                }
                                if ui
                                    .add_enabled(
                                        !self.alpha_footprint_fetching,
                                        workspace::terminal_button(
                                            &theme,
                                            if self.alpha_footprint_fetching {
                                                "SYNC…"
                                            } else {
                                                "REFRESH"
                                            },
                                            false,
                                        ),
                                    )
                                    .clicked()
                                {
                                    do_refresh = true;
                                }

                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui
                                        .add(workspace::terminal_button(&theme, "EXIT FP", false))
                                        .clicked()
                                    {
                                        exit_fp = true;
                                    }
                                    if let Some(note) = self.alpha_footprint_status.as_deref() {
                                        ui.label(
                                            RichText::new(note)
                                                .size(10.0)
                                                .monospace()
                                                .color(theme.muted()),
                                        );
                                    }
                                });
                            });
                        });

                    if exit_fp {
                        self.alpha_footprint_active = false;
                    } else {
                        if let Some(tf_code) = next_tf {
                            self.select_timeframe(tf_code.to_string());
                        } else if do_refresh && !cfg!(test) && !self.offline_preview {
                            self.spawn_footprint_fetch();
                        }
                        crate::charts::footprint::render_footprint_canvas(
                            ui,
                            &theme,
                            self.alpha_footprint_snapshot.as_ref(),
                            self.alpha_footprint_status.as_deref(),
                            self.alpha_footprint_show_profile,
                        );
                    }
                });
        } else {
            CentralPanel::default()
                .frame(Frame::NONE.fill(theme.bg()))
                .show(ui, |ui| {
                    let (flags, pane_actions) = render_split_grid(
                        ui,
                        &theme,
                        &mut self.chart_panel,
                        &mut self.alpha_split,
                        &self.ticks,
                    );
                    chart_flags = flags;
                    split_actions = pane_actions;
                });
        }
        let mut drawing_tool_completed = false;
        for pane_action in split_actions {
            match pane_action {
                SplitPaneAction::ActivateSlot(slot) => {
                    self.alpha_split.active_slot = slot;
                }
                SplitPaneAction::OpenSymbolPickerForSlot(slot) => {
                    self.alpha_split_target_slot = if slot == 0 { None } else { Some(slot) };
                    self.open_symbol_search();
                }
                SplitPaneAction::ChangeSlotTimeframe { slot, timeframe } => {
                    if slot == 0 {
                        self.select_timeframe(timeframe);
                    } else if let Some(req) =
                        self.alpha_split
                            .set_slot_symbol_and_tf(slot, None, Some(timeframe))
                    {
                        self.alpha_split.hydrate_slot_from_cache(
                            slot,
                            self.core.db(),
                            self.auth.is_some() && !self.offline_preview,
                        );
                        self.persist_alpha_split_prefs();
                        self.spawn_split_fetches(vec![req]);
                    }
                }
                SplitPaneAction::MaximizeSlot(slot) => {
                    if slot > 0 {
                        if let Some(sec) = self.alpha_split.secondary_slots.get(slot - 1) {
                            let sym = sec.symbol.clone();
                            let tf = sec.timeframe.clone();
                            if !self.active_symbol.eq_ignore_ascii_case(&sym) {
                                self.select_symbol(sym);
                            }
                            if self.active_tf != tf {
                                self.select_timeframe(tf);
                            }
                        }
                    }
                    self.set_alpha_split_mode(SplitGridMode::Single);
                }
                SplitPaneAction::SecondaryChartMutated {
                    slot,
                    studies_changed,
                    drawings_changed,
                } => {
                    self.persist_alpha_split_prefs();
                    if studies_changed {
                        self.alpha_last_layout_fingerprint =
                            self.current_alpha_layout_fingerprint();
                    }
                    if drawings_changed
                        && slot > 0
                        && self
                            .alpha_split
                            .secondary_slots
                            .get(slot - 1)
                            .is_some_and(|s| s.chart.active_drawing_tool().is_none())
                    {
                        drawing_tool_completed = true;
                    }
                }
                SplitPaneAction::RatiosChanged => {
                    self.persist_alpha_split_prefs();
                    self.alpha_last_layout_fingerprint = self.current_alpha_layout_fingerprint();
                }
            }
        }
        if chart_flags.studies_changed {
            let _ = self.persist_alpha_indicators();
            self.persist_alpha_chart_prefs();
            self.alpha_last_layout_fingerprint = self.current_alpha_layout_fingerprint();
        }
        if chart_flags.drawings_changed {
            let _ = self.persist_alpha_drawings();
            if self.chart_panel.active_drawing_tool().is_none() {
                drawing_tool_completed = true;
            }
        }
        if drawing_tool_completed {
            self.set_alpha_drawing_tool_all(None);
        }
        if self.alpha_last_ind_check.elapsed() >= Duration::from_millis(1200) {
            self.alpha_last_ind_check = Instant::now();
            let excluded = self.excluded_alpha_series();
            let current_fp = self.chart_panel.indicators_fingerprint(&excluded);
            if current_fp != self.alpha_last_ind_fingerprint {
                let _ = self.persist_alpha_indicators();
            }
            let current_layout_fp = self.current_alpha_layout_fingerprint();
            if current_layout_fp != self.alpha_last_layout_fingerprint {
                self.persist_alpha_chart_prefs();
                self.persist_alpha_split_prefs();
                self.alpha_last_layout_fingerprint = current_layout_fp;
            }
        }
        for action in actions {
            self.handle_alpha_action(ctx, action);
        }
        self.render_alpha_date_picker(ctx);
    }

    pub(super) fn render_alpha_right_sidebar(&mut self, ui: &mut egui::Ui, tab: SidebarTab) {
        let theme = self.theme.clone();
        let hdr_h = 24.0;
        let hdr_w = ui.available_width().max(1.0);
        let (hdr_rect, _) = ui.allocate_exact_size(egui::vec2(hdr_w, hdr_h), egui::Sense::hover());
        ui.painter()
            .rect_filled(hdr_rect, CornerRadius::ZERO, theme.bar_2());
        ui.painter().line_segment(
            [hdr_rect.left_bottom(), hdr_rect.right_bottom()],
            Stroke::new(1.0, theme.line()),
        );

        let tabs_rect = egui::Rect::from_min_max(
            hdr_rect.min,
            egui::Pos2::new((hdr_rect.right() - 28.0).max(hdr_rect.left()), hdr_rect.bottom()),
        );
        let mut hdr_ui = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("alpha_sidebar_hdr")
                .max_rect(tabs_rect)
                .layout(Layout::left_to_right(Align::Center)),
        );
        hdr_ui.set_clip_rect(tabs_rect.intersect(ui.clip_rect()));
        hdr_ui.spacing_mut().item_spacing.x = 4.0;
        hdr_ui.add_space(6.0);
        for (entry, lbl) in SidebarTab::ALL {
            let active = entry == tab;
            let mut text = RichText::new(lbl).size(10.0).monospace();
            text = if active {
                text.strong().color(theme.accent())
            } else {
                text.color(theme.muted())
            };
            let btn = egui::Button::new(text)
                .frame_when_inactive(false)
                .corner_radius(CornerRadius::ZERO)
                .min_size(egui::vec2(28.0, hdr_h - 1.0));
            if hdr_ui.add(btn).clicked() {
                self.alpha_sidebar = Some(entry);
            }
        }
        let close_rect = egui::Rect::from_min_max(
            egui::Pos2::new((hdr_rect.right() - 28.0).max(hdr_rect.left()), hdr_rect.top()),
            hdr_rect.max,
        );
        let mut close_ui = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("alpha_sidebar_hdr_close")
                .max_rect(close_rect)
                .layout(Layout::right_to_left(Align::Center)),
        );
        close_ui.add_space(4.0);
        if workspace::icon_button(
            &mut close_ui,
            &theme,
            icons::CLOSE,
            "Close sidebar",
            false,
            egui::vec2(20.0, 18.0),
        )
        .clicked()
        {
            self.alpha_sidebar = None;
        }

        Frame::NONE
            .inner_margin(Margin::symmetric(8, 6))
            .show(ui, |ui| match tab {
                SidebarTab::AiAgent => {
                    if self.alpha_ai.committee_mode && self.alpha_ai.latest_risk.is_none() {
                        self.refresh_committee_risk();
                    }
                    let cfg = self.settings_state.ai_config.clone();
                    let visible_summaries = self.build_visible_chart_summaries();
                    let layout_label = self.alpha_split.mode.short_label();
                    let (active_sym, active_tf) = visible_summaries
                        .iter()
                        .find(|s| s.is_active)
                        .map(|s| (s.symbol.clone(), s.timeframe.clone()))
                        .unwrap_or_else(|| (self.active_symbol.clone(), self.active_tf.clone()));
                    if let Some(action) = render_ai_agent_panel(
                        ui,
                        &self.theme,
                        &mut self.alpha_ai,
                        &cfg,
                        &active_sym,
                        &active_tf,
                        layout_label,
                        &visible_summaries,
                    ) {
                        match action {
                            AiAgentPanelAction::SendPrompt(prompt) => {
                                self.refresh_committee_risk();
                                self.start_ai_agent_run(prompt);
                            }
                            AiAgentPanelAction::Stop => {
                                if let Some(flag) = self.alpha_ai.cancel_flag.take() {
                                    flag.store(true, Ordering::SeqCst);
                                }
                                self.alpha_ai.is_busy = false;
                                self.alpha_ai.status_line = None;
                            }
                            AiAgentPanelAction::ClearChat => {
                                if let Some(flag) = self.alpha_ai.cancel_flag.take() {
                                    flag.store(true, Ordering::SeqCst);
                                }
                                let keep_committee = self.alpha_ai.committee_mode;
                                let keep_sentinel_cfg = self.alpha_ai.sentinel_config.clone();
                                let keep_sentinel_alerts = self.alpha_ai.sentinel_alerts.clone();
                                let keep_sentinel_map = self.alpha_ai.sentinel_last_alert_ms.clone();
                                let keep_risk = self.alpha_ai.latest_risk.clone();
                                self.alpha_ai = AiAgentPanelState {
                                    committee_mode: keep_committee,
                                    sentinel_config: keep_sentinel_cfg,
                                    sentinel_alerts: keep_sentinel_alerts,
                                    sentinel_last_alert_ms: keep_sentinel_map,
                                    latest_risk: keep_risk,
                                    ..AiAgentPanelState::default()
                                };
                            }
                            AiAgentPanelAction::ClearAiDrawings => {
                                let primary_removed = self.chart_panel.clear_ai_drawings();
                                if primary_removed > 0 {
                                    let _ = self.persist_alpha_drawings();
                                }
                                let active_sec = self.alpha_split.mode.slot_count().saturating_sub(1);
                                let mut sec_removed = 0usize;
                                for sec in self.alpha_split.secondary_slots.iter_mut().take(active_sec) {
                                    sec_removed += sec.chart.clear_ai_drawings();
                                }
                                if sec_removed > 0 {
                                    self.persist_alpha_split_prefs();
                                }
                                let total_removed = primary_removed + sec_removed;
                                self.set_cmd_hint(format!("Cleared {total_removed} AI overlays"));
                            }
                            AiAgentPanelAction::OpenSettings => {
                                self.set_active_view(ViewId::Settings);
                            }
                            AiAgentPanelAction::RunSentinelNow => {
                                self.run_sentinel_scan(true);
                            }
                        }
                    }
                }
                SidebarTab::Watchlist => {
                    let mut groups_changed = false;
                    egui::ScrollArea::horizontal()
                        .id_salt("alpha_sidebar_wl_groups")
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.x = 3.0;
                            let mut pill = |lbl: &str, selected: bool| {
                                ui.add(crate::views::alpha::workspace::terminal_button(
                                    &theme, lbl, selected,
                                ))
                                .clicked()
                            };
                            if pill("ALL", self.monitor.watchlist_groups.active_group_id == GROUP_ALL_ID) {
                                self.monitor.watchlist_groups.active_group_id = GROUP_ALL_ID.to_string();
                                groups_changed = true;
                            }
                            if pill(
                                &format!("★{}", self.monitor.watchlist_groups.favorites.len()),
                                self.monitor.watchlist_groups.active_group_id == GROUP_FAVORITES_ID,
                            ) {
                                self.monitor.watchlist_groups.active_group_id = GROUP_FAVORITES_ID.to_string();
                                groups_changed = true;
                            }
                            let group_list: Vec<(String, String)> = self
                                .monitor
                                .watchlist_groups
                                .groups
                                .iter()
                                .map(|g| (g.id.clone(), g.name.clone()))
                                .collect();
                            for (gid, gname) in group_list {
                                if pill(
                                    &gname,
                                    self.monitor.watchlist_groups.active_group_id == gid,
                                ) {
                                    self.monitor.watchlist_groups.active_group_id = gid;
                                    groups_changed = true;
                                }
                            }
                        });
                    if let Some(cid) = self
                        .monitor
                        .watchlist_groups
                        .active_custom_group_id()
                        .map(str::to_string)
                    {
                        if ui
                            .small_button(format!("+ Add {} to group", self.active_symbol))
                            .clicked()
                            && self
                                .monitor
                                .watchlist_groups
                                .add_symbol_to_group(&cid, &self.active_symbol)
                        {
                            groups_changed = true;
                        }
                    }
                    ui.add_space(3.0);
                    ui.add(
                        egui::TextEdit::singleline(&mut self.alpha_watchlist_filter)
                            .desired_width(f32::INFINITY)
                            .hint_text("Filter watchlist…")
                            .font(egui::FontId::monospace(10.5)),
                    );
                    ui.add_space(4.0);
                    let q = self.alpha_watchlist_filter.trim().to_ascii_lowercase();
                    let mut focus_sym = None;
                    let mut fav_toggle_sym: Option<String> = None;
                    let filtered_rows = self
                        .monitor
                        .watchlist_groups
                        .filter_rows(&self.monitor.watchlist_rows);
                    egui::ScrollArea::vertical()
                        .id_salt("alpha_sidebar_wl")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            for row in filtered_rows {
                                if !q.is_empty()
                                    && !row.symbol.to_ascii_lowercase().contains(&q)
                                    && !row.name.to_ascii_lowercase().contains(&q)
                                {
                                    continue;
                                }
                                let active = row.symbol.eq_ignore_ascii_case(&self.active_symbol);
                                let is_fav = self.monitor.watchlist_groups.is_favorite(&row.symbol);
                                let resp = Frame::NONE
                                    .fill(if active { theme.sel() } else { theme.bg() })
                                    .stroke(Stroke::new(
                                        1.0,
                                        if active { theme.accent_dim() } else { theme.line_2() },
                                    ))
                                    .corner_radius(CornerRadius::same(2))
                                    .inner_margin(Margin::symmetric(6, 4))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            if ui
                                                .add(
                                                    egui::Button::new(
                                                        RichText::new(if is_fav { "★" } else { "☆" })
                                                            .size(10.0)
                                                            .color(if is_fav {
                                                                theme.warn()
                                                            } else {
                                                                theme.muted()
                                                            }),
                                                    )
                                                    .frame_when_inactive(false),
                                                )
                                                .clicked()
                                            {
                                                fav_toggle_sym = Some(row.symbol.clone());
                                            }
                                            ui.label(
                                                RichText::new(&row.symbol)
                                                    .size(10.5)
                                                    .strong()
                                                    .monospace()
                                                    .color(if active {
                                                        theme.accent()
                                                    } else {
                                                        theme.text()
                                                    }),
                                            );
                                            ui.with_layout(
                                                Layout::right_to_left(Align::Center),
                                                |ui| {
                                                    if let Some(pct) = row.pct_24h {
                                                        let col = if pct >= 0.0 {
                                                            theme.up()
                                                        } else {
                                                            theme.down()
                                                        };
                                                        ui.label(
                                                            RichText::new(format!("{pct:+.2}%"))
                                                                .size(10.0)
                                                                .monospace()
                                                                .color(col),
                                                        );
                                                    }
                                                    ui.label(
                                                        RichText::new(crate::shell::format_price(
                                                            row.last,
                                                        ))
                                                        .size(10.5)
                                                        .monospace()
                                                        .color(theme.text()),
                                                    );
                                                },
                                            );
                                        });
                                    })
                                    .response
                                    .interact(egui::Sense::click());
                                if resp.clicked() {
                                    focus_sym = Some(row.symbol.clone());
                                }
                            }
                        });
                    if let Some(sym) = fav_toggle_sym {
                        self.monitor.watchlist_groups.toggle_favorite(&sym);
                        groups_changed = true;
                    }
                    if groups_changed {
                        let _ = self.monitor.watchlist_groups.save_to_db(self.core.db());
                    }
                    if let Some(sym) = focus_sym {
                        self.focus_alpha_symbol(sym);
                    }
                }
                SidebarTab::News => {
                    let mut open_article: Option<NewsWireItem> = None;
                    let mut open_ext: Option<String> = None;
                    let mut open_lightbox: Option<SocialLightboxState> = None;
                    let mut refresh_social = false;

                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let wire_lbl = format!("WIRE ({})", self.monitor.news.len());
                        let x_lbl = format!("X POSTS ({})", self.monitor.social_posts.len());
                        if ui
                            .selectable_label(!self.alpha_news_show_social, wire_lbl)
                            .clicked()
                        {
                            self.alpha_news_show_social = false;
                        }
                        if ui
                            .selectable_label(self.alpha_news_show_social, x_lbl)
                            .clicked()
                        {
                            self.alpha_news_show_social = true;
                            if self.auth.is_some()
                                && self.monitor.social_posts.is_empty()
                                && !self.monitor.social_syncing
                            {
                                refresh_social = true;
                            }
                        }
                        if self.alpha_news_show_social {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui
                                    .add_enabled(
                                        !self.monitor.social_syncing,
                                        egui::Button::new("↻").small(),
                                    )
                                    .on_hover_text("Refresh X posts")
                                    .clicked()
                                {
                                    refresh_social = true;
                                }
                            });
                        }
                    });
                    ui.separator();

                    if refresh_social {
                        self.monitor.social_syncing = true;
                        self.monitor.social_media.clear_failed();
                        self.monitor.poll_timers.mark_social_dispatched(Instant::now());
                        self.spawn_social_posts_fetch();
                    }

                    if !self.alpha_news_show_social {
                        egui::ScrollArea::vertical()
                            .id_salt("alpha_sidebar_news")
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 6.0;
                                if self.monitor.news.is_empty() {
                                    ui.label(
                                        RichText::new("No live headlines loaded yet.")
                                            .size(10.5)
                                            .color(theme.muted()),
                                    );
                                }
                                for item in self.monitor.news.iter().take(40) {
                                    let resp = Frame::NONE
                                        .fill(theme.bg())
                                        .stroke(Stroke::new(1.0, theme.line_2()))
                                        .corner_radius(CornerRadius::same(2))
                                        .inner_margin(Margin::symmetric(6, 5))
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    RichText::new(&item.source)
                                                        .size(9.5)
                                                        .strong()
                                                        .monospace()
                                                        .color(theme.accent()),
                                                );
                                                if !item.url.trim().is_empty() {
                                                    ui.with_layout(
                                                        Layout::right_to_left(Align::Center),
                                                        |ui| {
                                                            if ui
                                                                .small_button("↗")
                                                                .on_hover_text("Open external source")
                                                                .clicked()
                                                            {
                                                                open_ext = Some(item.url.clone());
                                                            }
                                                        },
                                                    );
                                                }
                                            });
                                            ui.label(
                                                RichText::new(&item.title)
                                                    .size(10.5)
                                                    .color(theme.text()),
                                            );
                                        })
                                        .response
                                        .interact(egui::Sense::click());
                                    if resp.clicked() {
                                        open_article = Some(item.clone());
                                    }
                                }
                            });
                    } else {
                        self.monitor.social_media.poll_uploads(ui.ctx());
                        let queued_media = self.monitor.social_media.request_missing(
                            self.monitor
                                .social_posts
                                .iter()
                                .take(25)
                                .flat_map(|p| p.media_urls.iter().take(4).map(String::as_str)),
                        );
                        if !queued_media.is_empty() {
                            self.spawn_social_media_fetches(queued_media);
                        }
                        let social_posts = &self.monitor.social_posts;
                        let social_syncing = self.monitor.social_syncing;
                        let social_error = self.monitor.social_error.as_deref();
                        let social_media = &mut self.monitor.social_media;

                        egui::ScrollArea::vertical()
                            .id_salt("alpha_sidebar_social")
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 6.0;
                                if social_syncing && social_posts.is_empty() {
                                    ui.label(
                                        RichText::new("Loading X / Twitter posts…")
                                            .size(10.5)
                                            .color(theme.muted()),
                                    );
                                } else if let Some(err) =
                                    social_error.filter(|_| social_posts.is_empty())
                                {
                                    ui.label(
                                        RichText::new(format!("X feed unavailable: {err}"))
                                            .size(10.0)
                                            .color(theme.warn()),
                                    );
                                } else if social_posts.is_empty() {
                                    ui.label(
                                        RichText::new("No X posts loaded yet.")
                                            .size(10.5)
                                            .color(theme.muted()),
                                    );
                                }
                                for post in social_posts.iter().take(25) {
                                    Frame::NONE
                                        .fill(theme.bg())
                                        .stroke(Stroke::new(1.0, theme.line_2()))
                                        .corner_radius(CornerRadius::same(2))
                                        .inner_margin(Margin::symmetric(6, 5))
                                        .show(ui, |ui| {
                                            let card_w = ui.available_width().max(120.0);
                                            ui.set_width(card_w);
                                            ui.set_max_width(card_w);
                                            ui.spacing_mut().item_spacing.y = 4.0;
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    RichText::new(&post.author_display_name)
                                                        .size(10.0)
                                                        .strong()
                                                        .color(theme.text()),
                                                );
                                                if !post.author_username.is_empty() {
                                                    ui.label(
                                                        RichText::new(format!(
                                                            "@{}",
                                                            post.author_username
                                                        ))
                                                        .size(9.0)
                                                        .monospace()
                                                        .color(theme.accent()),
                                                    );
                                                }
                                                if let Some(url) = &post.url {
                                                    ui.with_layout(
                                                        Layout::right_to_left(Align::Center),
                                                        |ui| {
                                                            if ui
                                                                .small_button("VIEW ON X ↗")
                                                                .clicked()
                                                            {
                                                                open_ext = Some(url.clone());
                                                            }
                                                        },
                                                    );
                                                }
                                            });
                                            let body_txt = if post.text.trim().is_empty() {
                                                "Post text unavailable"
                                            } else {
                                                post.text.as_str()
                                            };
                                            ui.label(
                                                RichText::new(body_txt)
                                                    .size(10.0)
                                                    .color(theme.text_2()),
                                            );
                                            if let Some(img_url) = render_social_media_gallery(
                                                ui,
                                                &theme,
                                                &post.media_urls,
                                                social_media,
                                                card_w,
                                                175.0,
                                            ) {
                                                let idx = post
                                                    .media_urls
                                                    .iter()
                                                    .position(|u| u == &img_url)
                                                    .unwrap_or(0);
                                                let author = if post.author_username.is_empty() {
                                                    post.author_display_name.clone()
                                                } else {
                                                    format!(
                                                        "{} (@{})",
                                                        post.author_display_name,
                                                        post.author_username
                                                    )
                                                };
                                                open_lightbox = Some(SocialLightboxState {
                                                    urls: post.media_urls.clone(),
                                                    index: idx,
                                                    author,
                                                    caption: post.text.clone(),
                                                    post_url: post.url.clone(),
                                                });
                                            }
                                        });
                                }
                            });
                    }
                    if let Some(lightbox) = open_lightbox {
                        self.social_lightbox = Some(lightbox);
                    } else if let Some(url) = open_ext {
                        self.open_external_url(&url);
                    } else if let Some(article) = open_article {
                        self.open_news_reader(article);
                    }
                }
                SidebarTab::Alerts => {
                    egui::ScrollArea::vertical()
                        .id_salt("alpha_sidebar_alerts")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            let price = self.ticks.get(&self.active_symbol).map(|tick| tick.p);
                            if let Some(action) = render_alerts_panel(
                                ui,
                                &self.theme,
                                &mut self.alpha_alerts,
                                &self.active_symbol,
                                price,
                            ) {
                                self.handle_alert_action(action);
                            }
                        });
                }
                SidebarTab::Dom => {
                    let dom_ctx = ui.ctx().clone();
                    let live_book = self
                        .monitor
                        .orderbook
                        .as_ref()
                        .filter(|book| book.symbol.eq_ignore_ascii_case(&self.active_symbol));
                    let last_price = self
                        .ticks
                        .get(&self.active_symbol)
                        .map(|tick| tick.p)
                        .or_else(|| self.chart_panel.bars().last().map(|b| b.close));
                    let session_vp =
                        compute_session_volume_profile(self.chart_panel.bars(), 24);
                    let latest_cvd =
                        compute_cvd_series(self.chart_panel.bars()).last().copied();
                    if let Some(action) = render_dom_ladder_panel(
                        ui,
                        &self.theme,
                        &mut self.alpha_dom,
                        &self.active_symbol,
                        live_book,
                        last_price,
                        &self.alpha_paper,
                        session_vp.as_ref(),
                        latest_cvd,
                    ) {
                        self.handle_dom_panel_action(&dom_ctx, action);
                    }
                }
            });
    }


    pub(super) fn render_alpha_bottom_dock(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, tab: BottomTab) {
        Frame::NONE
            .inner_margin(Margin::symmetric(8, 6))
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(("alpha_bottom", tab as u8))
                    .auto_shrink([false, false])
                    .show(ui, |ui| match tab {
                        BottomTab::PiaScript => {
                            if let Some(action) =
                                render_piascript_panel(ui, &self.theme, &mut self.alpha_piascript)
                            {
                                match action {
                                    PiaScriptPanelAction::Run {
                                        script,
                                        initial_capital,
                                    } => {
                                        self.run_piascript(script, initial_capital);
                                    }
                                    PiaScriptPanelAction::ClearOverlays => {
                                        for id in std::mem::take(&mut self.alpha_script_series) {
                                            self.chart_panel.remove_study(id);
                                        }
                                        self.chart_panel.set_markers(Vec::new());
                                        self.alpha_piascript.last_result = None;
                                        self.alpha_piascript.overlay_error = None;
                                    }
                                }
                            }
                        }
                        BottomTab::Screener => {
                            if let Some(symbol) = render_screener_panel(
                                ui,
                                &self.theme,
                                &self.monitor.watchlist_rows,
                                &mut self.alpha_screener,
                                &self.active_symbol,
                            ) {
                                self.focus_alpha_symbol(symbol);
                            }
                        }
                        BottomTab::Paper => {
                            let price = self.ticks.get(&self.active_symbol).map(|tick| tick.p);
                            if let Some(action) = render_paper_trading_panel(
                                ui,
                                &self.theme,
                                &mut self.alpha_paper,
                                &self.active_symbol,
                                price,
                            ) {
                                match action {
                                    PaperPanelAction::Changed => self.save_paper_account(),
                                    PaperPanelAction::Opened(pos_id) => {
                                        self.save_paper_account();
                                        if let Some(png) =
                                            self.capture_journal_snapshot(ctx, &pos_id, "entry")
                                        {
                                            self.alpha_journal.record_entry_snapshot(&pos_id, png);
                                        }
                                        self.sync_alpha_chart_overlays();
                                    }
                                    PaperPanelAction::Closed(closed) => {
                                        self.save_paper_account();
                                        let exit_png = self
                                            .capture_journal_snapshot(ctx, &closed.id, "exit");
                                        self.alpha_journal.record_closed_trade(
                                            &closed,
                                            &self.active_tf,
                                            exit_png,
                                        );
                                        self.save_trade_journal();
                                        self.sync_alpha_chart_overlays();
                                    }
                                    PaperPanelAction::FocusSymbol(symbol) => {
                                        self.focus_alpha_symbol(symbol)
                                    }
                                }
                            }
                            if render_import_export_modal(ctx, &self.theme, &mut self.alpha_paper) {
                                self.save_paper_account();
                            }
                        }
                        BottomTab::Journal => {
                            if let Some(action) = render_journal_panel(
                                ui,
                                &self.theme,
                                &mut self.alpha_journal,
                            ) {
                                match action {
                                    JournalPanelAction::Changed => self.save_trade_journal(),
                                    JournalPanelAction::ExportCsv => {
                                        let csv = self.alpha_journal.export_csv();
                                        self.export_journal_file("csv", csv);
                                    }
                                    JournalPanelAction::ExportMarkdown => {
                                        let md = self.alpha_journal.export_markdown();
                                        self.export_journal_file("md", md);
                                    }
                                    JournalPanelAction::ReviewWithAi(prompt) => {
                                        self.alpha_sidebar = Some(SidebarTab::AiAgent);
                                        self.refresh_committee_risk();
                                        self.start_ai_agent_run(prompt);
                                    }
                                    JournalPanelAction::FocusSymbol(symbol) => {
                                        self.focus_alpha_symbol(symbol);
                                    }
                                    JournalPanelAction::OpenSnapshot(path) => {
                                        if !cfg!(test) {
                                            let _ = open::that_detached(&path);
                                        }
                                    }
                                }
                            }
                        }
                    });
            });
    }


    pub(super) fn render_alpha_date_picker(&mut self, ctx: &egui::Context) {
        if !self.alpha_date_open {
            return;
        }
        let mut open = true;
        let mut jump = false;
        egui::Window::new("Go to date")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                let response = ui.add(
                    egui::TextEdit::singleline(&mut self.alpha_date_input).hint_text("YYYY-MM-DD"),
                );
                jump = ui.button("Go to date (UTC)").clicked()
                    || (response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)));
            });
        if jump {
            let date = chrono::NaiveDate::parse_from_str(self.alpha_date_input.trim(), "%Y-%m-%d");
            if let Ok(date) = date {
                let active_slot = self.alpha_split.effective_active_slot();
                let target = if active_slot > 0 {
                    self.alpha_split
                        .secondary_slots
                        .get_mut(active_slot - 1)
                        .map(|s| &mut s.chart)
                        .unwrap_or(&mut self.chart_panel)
                } else {
                    &mut self.chart_panel
                };
                let bars = target.bars();
                let start = bars.partition_point(|bar| bar.time.date_naive() < date);
                if let Some(bar) = bars.get(start).filter(|bar| bar.time.date_naive() == date) {
                    let before = bars[start.saturating_sub(35)].time;
                    let after = bars[(start + 35).min(bars.len() - 1)].time;
                    if target.set_visible_time_range(before.min(bar.time), after) {
                        self.alpha_range = None;
                        open = false;
                    }
                }
                if open {
                    self.set_cmd_hint("No candles loaded for that date");
                }
            } else {
                self.set_cmd_hint("Enter a date as YYYY-MM-DD");
            }
        }
        self.alpha_date_open = open;
    }


    pub(super) fn render_alpha_replay(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let theme = self.theme.clone();
        let mut recall = false;
        let btn_size = egui::vec2(24.0, 22.0);
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            workspace::render_code_badge(ui, &theme, "REPLAY", 27.0, theme.warn());
            ui.add_space(2.0);
            if workspace::icon_button(
                ui,
                &theme,
                icons::MEDIA_SKIP_BACK,
                "Previous candle",
                false,
                btn_size,
            )
            .clicked()
            {
                if let Some(slice) = self.alpha_replay.step_back() {
                    self.chart_panel.set_replay_slice(slice);
                }
            }
            let playing = self.alpha_replay.is_playing();
            let (icon, label) = if playing {
                (icons::MEDIA_PAUSE, "Pause replay")
            } else {
                (icons::MEDIA_PLAY, "Play replay")
            };
            if workspace::icon_button(ui, &theme, icon, label, playing, btn_size).clicked() {
                self.alpha_replay.set_playing(!playing);
            }
            if workspace::icon_button(
                ui,
                &theme,
                icons::MEDIA_SKIP_FORWARD,
                "Next candle",
                false,
                btn_size,
            )
            .clicked()
            {
                if let Some(slice) = self.alpha_replay.step_forward() {
                    self.chart_panel.set_replay_slice(slice);
                }
            }
            recall = workspace::icon_button(
                ui,
                &theme,
                icons::MEDIA_STOP,
                "Exit replay",
                false,
                btn_size,
            )
            .clicked();
            let (mut cursor, total) = self.alpha_replay.progress();
            if ui
                .add(egui::Slider::new(&mut cursor, 1..=total).show_value(false))
                .changed()
            {
                if let Some(slice) = self.alpha_replay.seek(cursor) {
                    self.chart_panel.set_replay_slice(slice);
                }
            }
            ui.label(
                RichText::new(format!("{cursor} / {total}"))
                    .size(10.5)
                    .monospace()
                    .color(theme.text_2()),
            );
        });
        if recall {
            self.stop_alpha_replay();
        }
        if let Some(slice) = self.alpha_replay.tick(Instant::now()) {
            self.chart_panel.set_replay_slice(slice);
        }
        if self.alpha_replay.is_playing() {
            ctx.request_repaint_after(Duration::from_millis(35));
        }
    }

}
