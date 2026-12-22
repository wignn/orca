use super::*;

impl OrcaApp {
    pub(super) fn excluded_alpha_series(&self) -> Vec<SeriesId> {
        let mut excluded = self.alpha_script_series.clone();
        if let Some(cvd_id) = self.alpha_cvd_series {
            excluded.push(cvd_id);
        }
        excluded
    }

    pub(super) fn sync_alpha_cvd_study(&mut self) {
        if let Some(id) = self.alpha_cvd_series.take() {
            self.chart_panel.remove_study(id);
        }
        if self.alpha_show_cvd {
            let id = self
                .chart_panel
                .add_custom_indicator(build_cvd_indicator(&self.theme));
            self.alpha_cvd_series = Some(id);
        }
    }

    pub(super) fn toggle_alpha_session_vp(&mut self) {
        self.alpha_show_session_vp = !self.alpha_show_session_vp;
        self.sync_alpha_chart_overlays();
        self.set_cmd_hint(if self.alpha_show_session_vp {
            "Session Volume Profile (POC/VAH/VAL) enabled"
        } else {
            "Session Volume Profile hidden"
        });
    }

    pub(super) fn toggle_alpha_cvd(&mut self) {
        self.alpha_show_cvd = !self.alpha_show_cvd;
        self.sync_alpha_cvd_study();
        self.set_cmd_hint(if self.alpha_show_cvd {
            "Cumulative Volume Delta (CVD) pane enabled"
        } else {
            "Cumulative Volume Delta (CVD) pane hidden"
        });
    }

    pub(super) fn sync_alpha_chart_overlays(&mut self) {
        let symbol = self.active_symbol.clone();
        let theme = self.theme.clone();
        let mut lines: Vec<PriceLine> = self.alpha_alerts.build_alert_price_lines(&symbol, &theme);
        lines.extend(self.alpha_paper.build_chart_price_lines(&symbol, &theme));
        if self.alpha_show_session_vp {
            if let Some(profile) = compute_session_volume_profile(self.chart_panel.bars(), 24) {
                lines.extend(build_session_vp_price_lines(&profile, &theme));
            }
        }
        self.chart_panel.set_price_lines(lines);
    }

    pub(super) fn focus_alpha_symbol(&mut self, symbol: String) {
        self.select_symbol(symbol);
    }

    pub(super) fn save_paper_account(&mut self) {
        match self.alpha_paper.to_json() {
            Ok(payload) => {
                if let Err(err) = self.core.db().save_paper_account("default", &payload) {
                    self.push_log("WARN", format!("Failed to save paper account: {err}"));
                }
            }
            Err(err) => self.push_log("WARN", err),
        }
    }

    pub(super) fn save_trade_journal(&mut self) {
        if let Err(err) = self.alpha_journal.save_to_db(self.core.db()) {
            self.push_log("WARN", err);
        }
    }

    pub(super) fn capture_journal_snapshot(
        &self,
        ctx: &egui::Context,
        pos_id: &str,
        stage: &str,
    ) -> Option<String> {
        if cfg!(test) {
            return None;
        }
        let dir = self
            .core
            .paths()
            .app_data_dir()
            .join("screenshots")
            .join("journal");
        let path = self.chart_panel.export_snapshot_png(ctx, &dir).ok()?;
        let clean_sym: String = self
            .active_symbol
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        let clean_id: String = pos_id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
            .take(12)
            .collect();
        let target = dir.join(format!("{clean_sym}_{clean_id}_{stage}.png"));
        if std::fs::rename(&path, &target).is_ok() {
            Some(target.display().to_string())
        } else {
            Some(path.display().to_string())
        }
    }

    pub(super) fn export_journal_file(&mut self, ext: &str, contents: String) {
        if cfg!(test) {
            self.alpha_journal.last_status = Some(format!("Exported {ext} in memory."));
            return;
        }
        let dir = self.core.paths().app_data_dir().join("exports");
        if let Err(err) = std::fs::create_dir_all(&dir) {
            self.alpha_journal.last_status = Some(format!("Export failed: {err}"));
            return;
        }
        let ts = Utc::now().format("%Y%m%d-%H%M%S");
        let path = dir.join(format!("orca_journal_{ts}.{ext}"));
        match std::fs::write(&path, contents) {
            Ok(()) => {
                let msg = format!("Exported {}", path.display());
                self.alpha_journal.last_status = Some(msg.clone());
                self.set_cmd_hint(msg);
            }
            Err(err) => {
                self.alpha_journal.last_status = Some(format!("Export failed: {err}"));
            }
        }
    }

    pub(super) fn handle_alert_action(&mut self, action: AlertsPanelAction) {
        match action {
            AlertsPanelAction::Upsert(alert) => {
                if let Err(err) = self.core.db().upsert_alert(&alert) {
                    self.push_log("WARN", format!("Failed to save alert: {err}"));
                }
                if let Err(err) = self.alpha_alerts.save_meta_to_db(self.core.db()) {
                    self.push_log("WARN", err);
                }
            }
            AlertsPanelAction::Delete(id) => {
                if let Err(err) = self.core.db().delete_alert(&id) {
                    self.push_log("WARN", format!("Failed to delete alert: {err}"));
                }
                let _ = self.alpha_alerts.save_meta_to_db(self.core.db());
            }
            AlertsPanelAction::Reset(id) => {
                if let Some(alert) = self
                    .alpha_alerts
                    .alerts
                    .iter()
                    .find(|a| a.id == id)
                    .cloned()
                {
                    if let Err(err) = self.core.db().upsert_alert(&alert) {
                        self.push_log("WARN", format!("Failed to re-arm alert: {err}"));
                    }
                }
                let _ = self.alpha_alerts.save_meta_to_db(self.core.db());
            }
            AlertsPanelAction::MetaChanged => {
                if let Err(err) = self.alpha_alerts.save_meta_to_db(self.core.db()) {
                    self.push_log("WARN", err);
                }
            }
            AlertsPanelAction::FocusSymbol(symbol) => self.focus_alpha_symbol(symbol),
        }
        self.sync_alpha_chart_overlays();
    }

    pub(super) fn run_piascript(&mut self, script: String, initial_capital: f64) {
        self.alpha_piascript.running = false;
        let candles = bars_to_pia_candles(self.chart_panel.bars());
        let result = PiaScriptEngine::new(&candles).execute(&script, Some(initial_capital));
        for id in std::mem::take(&mut self.alpha_script_series) {
            self.chart_panel.remove_study(id);
        }
        self.chart_panel.set_markers(Vec::<Marker>::new());
        self.alpha_piascript.overlay_error = result.error.clone();
        if result.success {
            let times = self
                .chart_panel
                .bars()
                .iter()
                .map(|bar| bar.time)
                .collect::<Vec<_>>();
            self.alpha_script_series = result
                .plots
                .iter()
                .map(|plot| {
                    self.chart_panel.add_custom_indicator(pia_plot_to_indicator(
                        plot,
                        &times,
                        self.theme.accent(),
                    ))
                })
                .collect();
            self.chart_panel
                .set_markers(pia_signals_to_markers(&result.signals, &self.theme));
        }
        self.alpha_piascript.last_result = Some(result);
        self.alpha_piascript.script = script;
    }

    pub(super) fn handle_dom_panel_action(&mut self, ctx: &egui::Context, action: DomPanelAction) {
        match action {
            DomPanelAction::PlaceOrder {
                symbol,
                side,
                quantity,
                price,
                stop_loss,
                take_profit,
                label,
            } => {
                match self.alpha_paper.open_market_order(
                    &symbol,
                    side,
                    quantity,
                    price,
                    stop_loss,
                    take_profit,
                ) {
                    Ok(pos_id) => {
                        self.play_order_fill_sound();
                        self.save_paper_account();
                        if let Some(png) = self.capture_journal_snapshot(ctx, &pos_id, "entry") {
                            self.alpha_journal.record_entry_snapshot(&pos_id, png);
                        }
                        self.sync_alpha_chart_overlays();
                        let summary = format!(
                            "{label}: {} {:.2} {symbol} @ {}",
                            side.label(),
                            quantity,
                            crate::shell::format_price(price)
                        );
                        self.alpha_dom.last_status = Some(summary.clone());
                        self.set_cmd_hint(summary);
                    }
                    Err(err) => {
                        self.alpha_dom.last_status = Some(err.clone());
                        self.set_cmd_hint(err);
                    }
                }
            }
            DomPanelAction::ClosePosition {
                position_id,
                exit_price,
            } => {
                if let Some(closed) =
                    self.alpha_paper
                        .close_position(&position_id, exit_price, "DOM")
                {
                    self.play_order_fill_sound();
                    self.save_paper_account();
                    let exit_png = self.capture_journal_snapshot(ctx, &closed.id, "exit");
                    self.alpha_journal
                        .record_closed_trade(&closed, &self.active_tf, exit_png);
                    self.save_trade_journal();
                    self.sync_alpha_chart_overlays();
                    let msg = format!("Closed {} ({:+.2})", closed.symbol, closed.realized_pnl);
                    self.alpha_dom.last_status = Some(msg.clone());
                    self.set_cmd_hint(msg);
                }
            }
            DomPanelAction::CloseAllForSymbol { symbol, exit_price } => {
                let ids: Vec<String> = self
                    .alpha_paper
                    .account
                    .positions
                    .iter()
                    .filter(|p| p.symbol.eq_ignore_ascii_case(&symbol))
                    .map(|p| p.id.clone())
                    .collect();
                let mut closed_count = 0_usize;
                for id in ids {
                    if let Some(closed) =
                        self.alpha_paper.close_position(&id, exit_price, "DOM FLAT")
                    {
                        let exit_png = self.capture_journal_snapshot(ctx, &closed.id, "exit");
                        self.alpha_journal
                            .record_closed_trade(&closed, &self.active_tf, exit_png);
                        closed_count += 1;
                    }
                }
                if closed_count > 0 {
                    self.play_order_fill_sound();
                    self.save_paper_account();
                    self.save_trade_journal();
                    self.sync_alpha_chart_overlays();
                    let msg = format!("Flattened {closed_count} position(s) on {symbol}");
                    self.alpha_dom.last_status = Some(msg.clone());
                    self.set_cmd_hint(msg);
                }
            }
        }
    }

    pub(super) fn handle_alpha_action(&mut self, ctx: &egui::Context, action: AlphaAction) {
        let active_slot = self.alpha_split.effective_active_slot();
        match action {
            AlphaAction::Symbols => {
                if active_slot > 0 && !self.alpha_split.sync.sync_symbol {
                    self.alpha_split_target_slot = Some(active_slot);
                } else {
                    self.alpha_split_target_slot = None;
                }
                self.open_symbol_search();
            }
            AlphaAction::Help => self.show_help_modal = true,
            AlphaAction::OpenSettings => self.set_active_view(ViewId::Settings),
            AlphaAction::Timeframe(tf) => {
                if active_slot > 0 {
                    if let Some(req) = self.alpha_split.set_slot_symbol_and_tf(
                        active_slot,
                        None,
                        Some(tf.to_owned()),
                    ) {
                        self.alpha_split.hydrate_slot_from_cache(
                            active_slot,
                            self.core.db(),
                            self.auth.is_some() && !self.offline_preview,
                        );
                        self.persist_alpha_split_prefs();
                        self.alpha_last_layout_fingerprint =
                            self.current_alpha_layout_fingerprint();
                        self.spawn_split_fetches(vec![req]);
                    }
                } else {
                    self.select_timeframe(tf.to_owned());
                }
            }
            AlphaAction::ChartType(kind) => {
                if active_slot > 0 {
                    if let Some(sec) = self.alpha_split.secondary_slots.get_mut(active_slot - 1) {
                        sec.chart.set_chart_type(kind);
                    }
                    self.persist_alpha_split_prefs();
                } else {
                    self.chart_panel.set_chart_type(kind);
                    self.persist_alpha_chart_prefs();
                }
                self.alpha_last_layout_fingerprint = self.current_alpha_layout_fingerprint();
            }
            AlphaAction::AddStudy(name) => {
                if active_slot > 0 {
                    if let Some(sec) = self.alpha_split.secondary_slots.get_mut(active_slot - 1) {
                        sec.chart.add_study_by_name(&name);
                    }
                    self.persist_alpha_split_prefs();
                } else {
                    self.chart_panel.add_study_by_name(&name);
                    let _ = self.persist_alpha_indicators();
                }
                self.alpha_last_layout_fingerprint = self.current_alpha_layout_fingerprint();
            }
            AlphaAction::RemoveStudy(id) => {
                if active_slot > 0 {
                    if let Some(sec) = self.alpha_split.secondary_slots.get_mut(active_slot - 1) {
                        sec.chart.remove_study(id);
                    }
                    self.persist_alpha_split_prefs();
                } else {
                    self.chart_panel.remove_study(id);
                    self.persist_alpha_chart_prefs();
                    let _ = self.persist_alpha_indicators();
                }
                self.alpha_last_layout_fingerprint = self.current_alpha_layout_fingerprint();
            }
            AlphaAction::RemoveAllStudies => self.remove_active_slot_studies(),
            AlphaAction::Preset(enabled) => {
                if active_slot > 0 {
                    if let Some(sec) = self.alpha_split.secondary_slots.get_mut(active_slot - 1) {
                        sec.chart.set_alpha_preset(enabled);
                    }
                    self.persist_alpha_split_prefs();
                } else {
                    self.chart_panel.set_alpha_preset(enabled);
                    self.persist_alpha_chart_prefs();
                }
                self.alpha_last_layout_fingerprint = self.current_alpha_layout_fingerprint();
            }
            AlphaAction::ToggleSidebar(tab) => {
                self.alpha_sidebar = (self.alpha_sidebar != Some(tab)).then_some(tab);
            }
            AlphaAction::ToggleBottom(tab) => {
                self.alpha_bottom_panel = (self.alpha_bottom_panel != Some(tab)).then_some(tab);
            }
            AlphaAction::CloseBottom => {
                self.alpha_bottom_panel = None;
            }
            AlphaAction::ShowDrawingToolbar => {
                self.alpha_drawing_toolbar.state.preferences.hidden = false;
            }
            AlphaAction::Undo => {
                if active_slot > 0 {
                    if let Some(sec) = self.alpha_split.secondary_slots.get_mut(active_slot - 1) {
                        sec.chart.undo();
                    }
                    self.persist_alpha_split_prefs();
                } else {
                    self.chart_panel.undo();
                    let _ = self.persist_alpha_drawings();
                    let _ = self.persist_alpha_indicators();
                }
                self.alpha_last_layout_fingerprint = self.current_alpha_layout_fingerprint();
            }
            AlphaAction::Redo => {
                if active_slot > 0 {
                    if let Some(sec) = self.alpha_split.secondary_slots.get_mut(active_slot - 1) {
                        sec.chart.redo();
                    }
                    self.persist_alpha_split_prefs();
                } else {
                    self.chart_panel.redo();
                    let _ = self.persist_alpha_drawings();
                    let _ = self.persist_alpha_indicators();
                }
                self.alpha_last_layout_fingerprint = self.current_alpha_layout_fingerprint();
            }
            AlphaAction::Replay if self.alpha_replay.is_active() => self.stop_alpha_replay(),
            AlphaAction::Replay => {
                let bars = self.chart_panel.bars().to_vec();
                let start = (bars.len() / 2).max(1);
                if let Some(slice) = self.alpha_replay.start(bars, start) {
                    self.chart_panel.set_replay_slice(slice);
                    self.alpha_range = None;
                } else {
                    self.set_cmd_hint("Load at least two candles to replay");
                }
            }
            AlphaAction::Save => self.save_alpha_chart(),
            AlphaAction::Snapshot => {
                let directory = self.core.paths().app_data_dir().join("screenshots");
                match self.chart_panel.export_snapshot_png(ctx, &directory) {
                    Ok(path) => self.set_cmd_hint(format!("Saved {}", path.display())),
                    Err(err) => self.set_cmd_hint(err),
                }
            }
            AlphaAction::Fullscreen => {
                let fullscreen = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!fullscreen));
            }
            AlphaAction::ToggleFootprint => {
                self.alpha_footprint_active = !self.alpha_footprint_active;
                if self.alpha_footprint_active {
                    self.alpha_footprint_last_poll = None;
                    if resolve_footprint_symbol(&self.active_symbol).is_none() {
                        self.alpha_footprint_snapshot = None;
                        self.alpha_footprint_status = Some(format!(
                            "Footprint preview supports BTC / ETH / SOL feeds (active: {})",
                            self.active_symbol
                        ));
                    } else if !cfg!(test) && !self.offline_preview {
                        self.spawn_footprint_fetch();
                    }
                }
            }
            AlphaAction::ToggleSessionVp => self.toggle_alpha_session_vp(),
            AlphaAction::ToggleCvd => self.toggle_alpha_cvd(),
            AlphaAction::DetachChart => {
                let (sym, tf, layout) = if active_slot > 0 {
                    if let Some(sec) = self.alpha_split.secondary_slots.get(active_slot - 1) {
                        (
                            sec.symbol.clone(),
                            sec.timeframe.clone(),
                            Some(sec.chart.capture_view_layout(&[])),
                        )
                    } else {
                        let excluded = self.excluded_alpha_series();
                        (
                            self.active_symbol.clone(),
                            self.active_tf.clone(),
                            Some(self.chart_panel.capture_view_layout(&excluded)),
                        )
                    }
                } else {
                    let excluded = self.excluded_alpha_series();
                    (
                        self.active_symbol.clone(),
                        self.active_tf.clone(),
                        Some(self.chart_panel.capture_view_layout(&excluded)),
                    )
                };
                self.open_detached_chart_with_layout(sym, tf, layout);
            }
            AlphaAction::SetSplitMode(mode) => self.set_alpha_split_mode(mode),
            AlphaAction::ToggleSplitSync(field) => {
                match field {
                    SplitSyncField::Symbol => {
                        self.alpha_split.sync.sync_symbol = !self.alpha_split.sync.sync_symbol;
                    }
                    SplitSyncField::Crosshair => {
                        self.alpha_split.sync.sync_crosshair =
                            !self.alpha_split.sync.sync_crosshair;
                    }
                    SplitSyncField::TimeRange => {
                        self.alpha_split.sync.sync_time_range =
                            !self.alpha_split.sync.sync_time_range;
                    }
                }
                self.persist_alpha_split_prefs();
                if field == SplitSyncField::Symbol && self.alpha_split.sync.sync_symbol {
                    let fetches = self.alpha_split.sync_primary_symbol(&self.active_symbol);
                    self.spawn_split_fetches(fetches);
                }
            }
            AlphaAction::Range(range) => self.select_alpha_range(range),
            AlphaAction::GoToDate => self.alpha_date_open = true,
            AlphaAction::Latest => {
                if active_slot > 0 {
                    if let Some(sec) = self.alpha_split.secondary_slots.get_mut(active_slot - 1) {
                        sec.chart.reset_time_scale();
                    }
                    self.persist_alpha_split_prefs();
                } else {
                    self.chart_panel.reset_time_scale();
                    self.persist_alpha_chart_prefs();
                }
                self.alpha_range = None;
                self.alpha_last_layout_fingerprint = self.current_alpha_layout_fingerprint();
            }
        }
    }

    fn remove_active_slot_studies(&mut self) {
        let active_slot = self.alpha_split.effective_active_slot();
        if active_slot > 0 {
            if let Some(sec) = self.alpha_split.secondary_slots.get_mut(active_slot - 1) {
                sec.chart.remove_all_studies(&[]);
            }
            self.persist_alpha_split_prefs();
        } else {
            let excluded = self.excluded_alpha_series();
            self.chart_panel.remove_all_studies(&excluded);
            self.persist_alpha_chart_prefs();
            let _ = self.persist_alpha_indicators();
        }
        self.alpha_last_layout_fingerprint = self.current_alpha_layout_fingerprint();
    }

    pub(super) fn sync_alpha_drawing_toolbar_from_active_slot(&mut self, active_slot: usize) {
        let chart = if active_slot > 0 {
            self.alpha_split
                .secondary_slots
                .get(active_slot - 1)
                .map(|s| &s.chart)
                .unwrap_or(&self.chart_panel)
        } else {
            &self.chart_panel
        };
        let domain = chart.drawing_toolbar_domain_state();
        self.alpha_drawing_toolbar.state.zoom_mode_active = chart.is_zoom_mode_active();
        self.alpha_drawing_toolbar.state.has_zoom_history = chart.has_zoom_history();
        self.alpha_drawing_toolbar.sync_from_domain_state(&domain);
        self.alpha_drawing_toolbar.state.hide_indicators = chart.is_indicators_hidden();
        self.alpha_drawing_toolbar.state.hide_drawings = chart.is_drawings_hidden();
        self.alpha_drawing_toolbar.state.lock_all = chart.is_drawings_locked();
        self.alpha_drawing_toolbar
            .state
            .values_tooltip_on_long_press = chart.values_tooltip_enabled();
        self.alpha_drawing_toolbar.state.crosshair_close_snap = chart.crosshair_close_snap();
    }

    pub(super) fn handle_alpha_drawing_toolbar_action(&mut self, action: DrawingToolbarAction) {
        if action == DrawingToolbarAction::None {
            return;
        }
        let active_slot = self.alpha_split.effective_active_slot();
        let has_locked = if active_slot > 0 {
            self.alpha_split
                .secondary_slots
                .get(active_slot - 1)
                .is_some_and(|s| s.chart.has_locked_user_drawings())
        } else {
            self.chart_panel.has_locked_user_drawings()
        };
        let action = RemoveMenu::request(action, has_locked, &mut self.alpha_drawing_toolbar.state);
        match action {
            DrawingToolbarAction::None => {}
            DrawingToolbarAction::SetToolbarVisible(visible) => {
                self.alpha_drawing_toolbar.state.preferences.hidden = !visible;
            }
            DrawingToolbarAction::SetLockedDrawingRemoval(include) => {
                self.alpha_drawing_toolbar.state.preferences.remove_locked = Some(include);
            }
            DrawingToolbarAction::SelectTool(tool) => {
                self.set_alpha_drawing_tool_all(Some(tool));
                self.set_alpha_zoom_mode_all(false);
            }
            DrawingToolbarAction::InsertGlyph { icon_name, size } => {
                self.start_alpha_glyph_insertion_all(icon_name, Some(size));
                self.set_alpha_zoom_mode_all(false);
            }
            DrawingToolbarAction::InsertEmoji { icon_name } => {
                self.start_alpha_glyph_insertion_all(icon_name, None);
                self.set_alpha_zoom_mode_all(false);
            }
            DrawingToolbarAction::SetCursorType(cursor) => {
                self.chart_panel.set_cursor_type(cursor);
                self.alpha_split.set_cursor_type_all(cursor);
            }
            DrawingToolbarAction::ToggleEraserMode => {
                let active_eraser = if active_slot > 0 {
                    self.alpha_split
                        .secondary_slots
                        .get(active_slot - 1)
                        .is_some_and(|s| s.chart.active_drawing_tool() == Some(DrawingToolType::Eraser))
                } else {
                    self.chart_panel.active_drawing_tool() == Some(DrawingToolType::Eraser)
                };
                let next = !active_eraser;
                self.chart_panel.set_eraser_mode(next);
                self.alpha_split.set_eraser_mode_all(next);
            }
            DrawingToolbarAction::ToggleMagnet => {
                let next = !self.chart_panel.drawing_magnet();
                let strong = self.alpha_drawing_toolbar.state.magnet_type != MagnetType::Weak;
                self.chart_panel.set_magnet_options(next, strong);
                self.alpha_split.set_magnet_options_all(next, strong);
            }
            DrawingToolbarAction::SetMagnetType(kind) => {
                let strong = kind != MagnetType::Weak;
                self.chart_panel.set_magnet_options(true, strong);
                self.alpha_split.set_magnet_options_all(true, strong);
            }
            DrawingToolbarAction::SetSnapToIndicators(enabled) => {
                self.chart_panel.set_snap_to_indicators(enabled);
                self.alpha_split.set_snap_to_indicators_all(enabled);
            }
            DrawingToolbarAction::ToggleStayInDrawingMode => {
                let next = !self
                    .chart_panel
                    .drawing_toolbar_domain_state()
                    .stay_in_drawing_mode;
                self.chart_panel.set_stay_in_drawing_mode(next);
                self.alpha_split.set_stay_in_drawing_mode_all(next);
            }
            DrawingToolbarAction::ColorChanged(rgba) => {
                self.chart_panel.set_default_drawing_color(rgba);
                self.alpha_split.set_default_drawing_color_all(rgba);
            }
            DrawingToolbarAction::ToggleValuesTooltip => {
                let enabled = self
                    .alpha_drawing_toolbar
                    .state
                    .values_tooltip_on_long_press;
                self.chart_panel.set_tooltip_enabled(enabled);
                self.alpha_split.set_tooltip_enabled_all(enabled);
            }
            DrawingToolbarAction::SetCrosshairCloseSnap(on) => {
                self.chart_panel.set_crosshair_snapping(on);
                self.alpha_split.set_crosshair_snapping_all(on);
            }
            DrawingToolbarAction::ZoomIn => {
                let active = self.alpha_drawing_toolbar.state.zoom_mode_active;
                if active_slot > 0 {
                    if let Some(sec) = self.alpha_split.secondary_slots.get_mut(active_slot - 1) {
                        sec.chart.set_zoom_mode(active);
                    }
                } else {
                    self.chart_panel.set_zoom_mode(active);
                }
            }
            DrawingToolbarAction::ZoomOut => {
                if active_slot > 0 {
                    if let Some(sec) = self.alpha_split.secondary_slots.get_mut(active_slot - 1) {
                        sec.chart.zoom_back();
                    }
                    self.persist_alpha_split_prefs();
                } else {
                    self.chart_panel.zoom_back();
                    self.persist_alpha_chart_prefs();
                }
                self.alpha_range = None;
                self.alpha_last_layout_fingerprint = self.current_alpha_layout_fingerprint();
            }
            DrawingToolbarAction::LockAllDrawings => {
                let locked = self.alpha_drawing_toolbar.state.lock_all;
                if active_slot > 0 {
                    if let Some(sec) = self.alpha_split.secondary_slots.get_mut(active_slot - 1) {
                        sec.chart.set_drawings_locked(locked);
                    }
                    self.persist_alpha_split_prefs();
                } else {
                    self.chart_panel.set_drawings_locked(locked);
                    let _ = self.persist_alpha_drawings();
                }
            }
            DrawingToolbarAction::HideAllDrawings => {
                let hidden = self.alpha_drawing_toolbar.state.hide_drawings;
                if active_slot > 0 {
                    if let Some(sec) = self.alpha_split.secondary_slots.get_mut(active_slot - 1) {
                        sec.chart.set_drawings_hidden(hidden);
                    }
                    self.persist_alpha_split_prefs();
                } else {
                    self.chart_panel.set_drawings_hidden(hidden);
                    let _ = self.persist_alpha_drawings();
                }
            }
            DrawingToolbarAction::HideAllIndicators => {
                let hidden = self.alpha_drawing_toolbar.state.hide_indicators;
                if active_slot > 0 {
                    if let Some(sec) = self.alpha_split.secondary_slots.get_mut(active_slot - 1) {
                        sec.chart.set_toolbar_indicators_hidden(hidden);
                    }
                } else {
                    self.chart_panel.set_toolbar_indicators_hidden(hidden);
                }
            }
            DrawingToolbarAction::HideAll => {
                let hide_drawings = self.alpha_drawing_toolbar.state.hide_drawings;
                let hide_indicators = self.alpha_drawing_toolbar.state.hide_indicators;
                if active_slot > 0 {
                    if let Some(sec) = self.alpha_split.secondary_slots.get_mut(active_slot - 1) {
                        sec.chart.set_drawings_hidden(hide_drawings);
                        sec.chart.set_toolbar_indicators_hidden(hide_indicators);
                    }
                    self.persist_alpha_split_prefs();
                } else {
                    self.chart_panel.set_drawings_hidden(hide_drawings);
                    self.chart_panel
                        .set_toolbar_indicators_hidden(hide_indicators);
                    let _ = self.persist_alpha_drawings();
                }
            }
            DrawingToolbarAction::RemoveAllIndicators | DrawingToolbarAction::RemoveAllStudies => {
                self.remove_active_slot_studies();
            }
            DrawingToolbarAction::RemoveDrawings {
                include_locked,
                include_indicators,
            } => {
                if active_slot > 0 {
                    if let Some(sec) = self.alpha_split.secondary_slots.get_mut(active_slot - 1) {
                        sec.chart.clear_all_drawings_with_locked(include_locked);
                    }
                    self.persist_alpha_split_prefs();
                } else {
                    self.chart_panel
                        .clear_all_drawings_with_locked(include_locked);
                    let _ = self.persist_alpha_drawings();
                }
                if include_indicators {
                    self.remove_active_slot_studies();
                }
            }
            DrawingToolbarAction::ClearAllDrawings | DrawingToolbarAction::RemoveAllDrawings => {
                if active_slot > 0 {
                    if let Some(sec) = self.alpha_split.secondary_slots.get_mut(active_slot - 1) {
                        sec.chart.clear_all_drawings_with_locked(false);
                    }
                    self.persist_alpha_split_prefs();
                } else {
                    self.chart_panel.clear_all_drawings_with_locked(false);
                    let _ = self.persist_alpha_drawings();
                }
            }
            _ => {}
        }
    }

    pub(super) fn save_alpha_chart(&mut self) {
        self.persist_alpha_chart_prefs();
        self.persist_alpha_split_prefs();
        let result = self
            .persist_alpha_drawings()
            .and_then(|()| self.persist_alpha_indicators());
        self.alpha_last_layout_fingerprint = self.current_alpha_layout_fingerprint();
        match result {
            Ok(()) => self.set_cmd_hint(format!(
                "Saved layout & chart settings for {} ({})",
                self.active_symbol,
                self.alpha_split.mode.short_label()
            )),
            Err(err) => self.set_cmd_hint(format!("Could not save chart: {err}")),
        }
    }

    pub(super) fn select_alpha_range(&mut self, range: AlphaRange) {
        use chrono::Datelike;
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
        let Some((first, last)) = bars.first().zip(bars.last()) else {
            return;
        };
        let to = last.time;
        let from = match range {
            AlphaRange::Days(days) => to - chrono::TimeDelta::days(days),
            AlphaRange::YearToDate => first.time.max(
                chrono::NaiveDate::from_ymd_opt(to.year(), 1, 1)
                    .unwrap()
                    .and_hms_opt(0, 0, 0)
                    .unwrap()
                    .and_utc(),
            ),
            AlphaRange::All => first.time,
        };
        if from >= first.time && target.set_visible_time_range(from, to) {
            self.alpha_range = Some(range);
            if active_slot > 0 {
                self.persist_alpha_split_prefs();
            } else {
                self.persist_alpha_chart_prefs();
            }
        }
    }

    pub(super) fn stop_alpha_replay(&mut self) {
        if self.alpha_replay.is_active() {
            let bars = self.alpha_replay.stop();
            self.chart_panel.restore_after_replay(bars);
            self.alpha_range = None;
        }
    }
}
