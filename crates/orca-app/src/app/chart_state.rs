use super::*;

impl OrcaApp {
    pub(super) fn open_symbol_search(&mut self) {
        self.logo_loader_offline
            .store(self.offline_preview, Ordering::Relaxed);
        self.symbol_search.open();
    }

    pub(super) fn reset_to_sample_bars(&mut self, tag: &str) {
        self.chart_panel.load_sample_bars();
        self.last_candles_summary = Some(format!(
            "{} ({}) · {} bars [{tag}]",
            self.active_symbol,
            self.active_tf,
            self.chart_panel.bars().len()
        ));
    }

    pub(super) fn fetch_active_candles(&mut self) {
        self.chart_panel
            .set_symbol_and_timeframe(&self.active_symbol, &self.active_tf);
        if self.auth.is_none() {
            self.reset_to_sample_bars("SAMPLE");
            return;
        }
        if self.chart_panel.has_feed() {
            if self.chart_panel.is_sample_data()
                || !self
                    .chart_panel
                    .symbol()
                    .eq_ignore_ascii_case(&self.active_symbol)
            {
                if let Ok(Some(cached)) = self
                    .core
                    .db()
                    .load_candle_cache(&self.active_symbol, &self.active_tf)
                {
                    if !cached.bars.is_empty() {
                        self.chart_panel.set_bars(&cached.bars);
                    }
                }
            }
            self.chart_panel.resume_feed();
            self.last_candles_summary = Some(format!(
                "{} ({}) · LIVE FEED",
                self.active_symbol, self.active_tf
            ));
            return;
        }
        if self.chart_panel.is_sample_data() || self.chart_panel.bars().is_empty() {
            if let Ok(Some(cached)) = self
                .core
                .db()
                .load_candle_cache(&self.active_symbol, &self.active_tf)
            {
                if !cached.bars.is_empty() {
                    self.chart_panel.set_bars(&cached.bars);
                } else {
                    self.chart_panel.clear_bars();
                }
            } else {
                self.chart_panel.clear_bars();
            }
        }

        let symbol = self.active_symbol.clone();
        let tf = self.active_tf.clone();
        self.last_candles_summary = Some(format!("{symbol} ({tf}) · Loading…"));
        let pia = Arc::clone(self.core.pia());
        let events = self.core.event_sink();
        let cancel = self.core.cancel_flag();
        self.core.spawn(async move {
            if cancel.load(Ordering::SeqCst) {
                return;
            }
            match pia
                .get_candles_with_fallback(&symbol, &tf, Some(300), None)
                .await
            {
                Ok(payload) => {
                    let rows = orca_core::market_ipc::candle_rows(&payload)
                        .map(|s| s.to_vec())
                        .unwrap_or_default();
                    let source = payload
                        .get("source")
                        .and_then(|v| v.as_str())
                        .unwrap_or("PIA")
                        .to_string();
                    events.emit(CoreEvent::CandlesLoaded {
                        symbol,
                        timeframe: tf,
                        bars: rows,
                        source,
                    });
                }
                Err(err) => {
                    if !cancel.load(Ordering::SeqCst) {
                        events.emit(CoreEvent::Error(format!(
                            "Candle load failed for {symbol} ({tf}): {err}"
                        )));
                    }
                }
            }
        });
    }

    pub(super) fn sync_chart_indicators_from_db(&mut self) {
        let stored = self
            .core
            .db()
            .load_symbol_indicators(&self.active_symbol)
            .unwrap_or_default();
        self.chart_panel.sync_indicators_from_stored(&stored);
        self.sync_alpha_cvd_study();
        let excluded = self.excluded_alpha_series();
        self.alpha_last_ind_fingerprint = self.chart_panel.indicators_fingerprint(&excluded);
    }

    pub(super) fn current_alpha_layout_fingerprint(&self) -> String {
        let excluded = self.excluded_alpha_series();
        format!(
            "{}||{}",
            self.chart_panel.view_layout_fingerprint(&excluded),
            self.alpha_split.layout_fingerprint(),
        )
    }

    pub(super) fn persist_alpha_chart_prefs(&self) {
        let excluded = self.excluded_alpha_series();
        let layout = self.chart_panel.capture_view_layout(&excluded);
        let prefs = AlphaChartPrefs {
            chart_type: layout.chart_type,
            alpha_preset: layout.alpha_preset,
            dismissed_preset_studies: layout.dismissed_preset_studies,
            pane_stretches: layout.pane_stretches,
            bar_spacing: layout.bar_spacing,
            right_offset: layout.right_offset,
            show_volume: layout.show_volume,
            volume_height_fraction: layout.volume_height_fraction,
            price_scale_mode: layout.price_scale_mode,
        };
        if let Ok(json) = serde_json::to_string(&prefs) {
            if let Err(err) = self.core.db().set_setting(ALPHA_CHART_PREFS_KEY, &json) {
                self.push_log_warn(&format!("Failed saving chart prefs: {err}"));
            }
        }
    }

    pub(super) fn persist_alpha_indicators(&mut self) -> Result<(), String> {
        let excluded = self.excluded_alpha_series();
        let mut studies = self.chart_panel.stored_user_indicators(&excluded);
        let db = self.core.db();
        let previously_stored = db.load_symbol_indicators(&self.active_symbol)?;
        // Preserve studies hidden on F1 or created by older schema versions if F2 hasn't deleted them explicitly.
        for row in previously_stored {
            let known = self
                .alpha_study_catalog
                .iter()
                .any(|name| name.eq_ignore_ascii_case(&row.name));
            if !known && !studies.iter().any(|study| study.id == row.id) {
                studies.push(row);
            }
        }
        db.save_symbol_indicators(&self.active_symbol, &studies)?;
        self.alpha_last_ind_fingerprint = self.chart_panel.indicators_fingerprint(&excluded);
        Ok(())
    }

    pub(super) fn persist_alpha_drawings(&self) -> Result<(), String> {
        let json = self.chart_panel.export_drawings_json()?;
        self.core
            .db()
            .save_egui_drawings_json(&self.active_symbol, &json)
    }

    pub(super) fn persist_candle_cache(
        &self,
        symbol: &str,
        timeframe: &str,
        bars: Vec<serde_json::Value>,
        source: String,
    ) {
        if bars.is_empty() || source.eq_ignore_ascii_case("SAMPLE") {
            return;
        }
        if cfg!(test) {
            let _ = self
                .core
                .db()
                .save_candle_cache(symbol, timeframe, &bars, &source);
            return;
        }
        let db = Arc::clone(self.core.db());
        let sym = symbol.to_string();
        let tf = timeframe.to_string();
        self.core.spawn_blocking(move || {
            let _ = db.save_candle_cache(&sym, &tf, &bars, &source);
        });
    }

    pub(super) fn persist_visible_candle_caches(&self) {
        if !self.chart_panel.is_sample_data() && !self.chart_panel.bars().is_empty() {
            self.persist_candle_cache(
                &self.active_symbol,
                &self.active_tf,
                self.chart_panel.bars_as_json(),
                "LIVE".to_string(),
            );
        }
        let active_sec = self.alpha_split.mode.slot_count().saturating_sub(1);
        for sec in self.alpha_split.secondary_slots.iter().take(active_sec) {
            if !sec.chart.is_sample_data() && !sec.chart.bars().is_empty() {
                self.persist_candle_cache(
                    &sec.symbol,
                    &sec.timeframe,
                    sec.chart.bars_as_json(),
                    "LIVE".to_string(),
                );
            }
        }
    }

    pub(super) fn flush_alpha_state(&mut self) {
        self.persist_alpha_chart_prefs();
        if self.alpha_loaded_drawings.contains(&self.active_symbol) {
            let _ = self.persist_alpha_drawings();
        }
        let _ = self.persist_alpha_indicators();
        self.persist_alpha_split_prefs();
        self.persist_visible_candle_caches();
        self.alpha_last_layout_fingerprint = self.current_alpha_layout_fingerprint();
    }

    pub(super) fn select_symbol(&mut self, symbol: String) {
        let clean = symbol.trim().to_ascii_uppercase();
        if clean.is_empty() {
            return;
        }
        if self.active_symbol != clean {
            self.play_click_sound();
            self.flush_alpha_state();
            let _ = self.chart_panel.clear_chart_drawings();
            self.alpha_loaded_drawings.remove(&clean);
        }
        self.stop_alpha_replay();
        self.alpha_range = None;
        self.active_symbol = clean.clone();
        self.record_recent_symbol(&clean);
        self.monitor.on_symbol_changed(&clean);
        self.clear_cmd_hint();
        self.push_log("INFO", format!("Active instrument -> {clean}"));
        self.persist_last_chart_async();
        self.sync_chart_indicators_from_db();
        self.fetch_active_candles();
        if self.alpha_footprint_active {
            self.alpha_footprint_snapshot = None;
            self.alpha_footprint_last_poll = None;
            if !cfg!(test) && !self.offline_preview {
                self.spawn_footprint_fetch();
            }
        }

        let source_bars = self.chart_panel.bars().to_vec();
        let source_sample = self.chart_panel.is_sample_data();
        let mut linked_fetches = Vec::new();
        let (next_last, next_pct_24h) = self.symbol_quote(&clean);
        for win in &mut self.detached_charts {
            if win.linked && !win.symbol.eq_ignore_ascii_case(&clean) {
                win.symbol = clean.clone();
                win.chart_panel
                    .set_symbol_and_timeframe(&clean, &win.timeframe);
                win.last_price = next_last;
                win.pct_24h = next_pct_24h;
                if win.timeframe == self.active_tf && !source_bars.is_empty() {
                    win.chart_panel.set_bars_direct(&source_bars, source_sample);
                    win.status = Some(if source_sample {
                        "SAMPLE".to_string()
                    } else {
                        "SYNCED".to_string()
                    });
                } else {
                    win.chart_panel.load_sample_bars();
                    win.status = Some("SYNCING…".to_string());
                    linked_fetches.push((clean.clone(), win.timeframe.clone()));
                }
            }
        }
        if self.auth.is_some() && !cfg!(test) && !self.offline_preview {
            for (sym, tf) in linked_fetches {
                self.spawn_candles_fetch_for(sym, tf);
            }
        }
        let split_fetches = self.alpha_split.sync_primary_symbol(&clean);
        if !split_fetches.is_empty() {
            let online_loading = self.auth.is_some() && !self.offline_preview;
            self.alpha_split
                .hydrate_from_candle_cache(self.core.db(), online_loading);
        }
        self.spawn_split_fetches(split_fetches);

        if self.auth.is_some() {
            let pia = Arc::clone(self.core.pia());
            self.core.spawn(async move {
                let _ = pia.subscribe_symbols(vec![clean], None, Some(true)).await;
            });
            self.enqueue_daily_change_targets();
        }
    }

    pub(super) fn enqueue_daily_change_targets(&mut self) {
        if self.auth.is_none() || self.core.is_cancelled() {
            return;
        }
        let targets = self
            .monitor
            .collect_daily_change_targets(&self.active_symbol);
        self.enqueue_daily_change_symbols(targets);
    }

    pub(super) fn enqueue_daily_change_symbols(
        &mut self,
        symbols: impl IntoIterator<Item = String>,
    ) {
        if self.auth.is_none() || self.core.is_cancelled() {
            return;
        }
        for raw in symbols {
            if self.daily_change_queue.len() >= MAX_DAILY_CHANGE_QUEUE {
                break;
            }
            let sym = raw.trim().to_ascii_uppercase();
            if sym.is_empty()
                || self.daily_change_in_flight.contains(&sym)
                || self.daily_change_queue.iter().any(|queued| queued == &sym)
            {
                continue;
            }
            self.daily_change_queue.push_back(sym);
        }
        self.pump_daily_change_queue();
    }

    pub(super) fn resolve_catalog_symbol(&self, raw: &str) -> String {
        let up = raw.trim().to_ascii_uppercase();
        if let Some(exact) = self.symbols.iter().find(|s| s.eq_ignore_ascii_case(&up)) {
            return exact.clone();
        }
        for suffix in ["_PERP", "_SPOT"] {
            let candidate = format!("{up}{suffix}");
            if let Some(found) = self
                .symbols
                .iter()
                .find(|s| s.eq_ignore_ascii_case(&candidate))
            {
                return found.clone();
            }
        }
        if let CommandAction::SelectSymbol(resolved) =
            parse_command_with_symbols(&up, &self.symbols)
        {
            resolved
        } else {
            up
        }
    }

    pub(super) fn pump_daily_change_queue(&mut self) {
        if self.auth.is_none() || self.core.is_cancelled() {
            return;
        }
        while self.daily_change_in_flight.len() < MAX_CONCURRENT_DAILY_CHANGE {
            let Some(symbol) = self.daily_change_queue.pop_front() else {
                break;
            };
            if !self.daily_change_in_flight.insert(symbol.clone()) {
                continue;
            }
            let pia = Arc::clone(self.core.pia());
            let events = self.core.event_sink();
            let cancel = self.core.cancel_flag();
            let req_sym = symbol.clone();
            let spawned = self.core.spawn(async move {
                if cancel.load(Ordering::SeqCst) {
                    return;
                }
                let result = pia
                    .get_candles_with_fallback(&req_sym, "60", Some(48), None)
                    .await;
                if cancel.load(Ordering::SeqCst) {
                    return;
                }
                match result {
                    Ok(payload) => {
                        let now_ms = Utc::now().timestamp_millis();
                        let computed = orca_core::daily_change::compute_daily_change_from_payload(
                            &req_sym, &payload, now_ms,
                        );
                        let ok =
                            computed.baseline_close.is_some() || computed.spark_closes.len() >= 2;
                        events.emit(CoreEvent::DailyChangeLoaded {
                            symbol: req_sym,
                            baseline_close: computed.baseline_close,
                            spark_closes: computed.spark_closes,
                            ok,
                        });
                    }
                    Err(_) => {
                        events.emit(CoreEvent::DailyChangeLoaded {
                            symbol: req_sym,
                            baseline_close: None,
                            spark_closes: Vec::new(),
                            ok: false,
                        });
                    }
                }
            });
            if spawned.is_none() {
                self.daily_change_in_flight.remove(&symbol);
                break;
            }
        }
    }

    pub(super) fn select_timeframe(&mut self, tf: String) {
        self.stop_alpha_replay();
        self.alpha_range = None;
        self.active_tf = tf.clone();
        self.set_cmd_hint(format!("TF: {tf}"));
        self.push_log("INFO", format!("Timeframe -> {tf}"));
        self.persist_last_chart_async();
        self.fetch_active_candles();
        if self.alpha_footprint_active {
            self.alpha_footprint_snapshot = None;
            self.alpha_footprint_last_poll = None;
            if !cfg!(test) && !self.offline_preview {
                self.spawn_footprint_fetch();
            }
        }
    }

    pub(super) fn persist_last_chart_async(&self) {
        let db = Arc::clone(self.core.db());
        let payload = serde_json::json!({
            "symbol": self.active_symbol,
            "tf": self.active_tf,
        })
        .to_string();
        self.core.spawn_blocking(move || {
            let _ = db.set_setting(LAST_CHART_KEY, &payload);
        });
    }

    pub(super) fn persist_theme_async(&self) {
        let db = Arc::clone(self.core.db());
        let theme = self.theme.clone();
        self.core.spawn_blocking(move || {
            let _ = theme.save_to_db(&db);
        });
    }

    pub(super) fn spawn_candles_fetch_for(&self, symbol: String, tf: String) {
        if self.auth.is_none() || self.core.is_cancelled() {
            return;
        }
        let pia = Arc::clone(self.core.pia());
        let events = self.core.event_sink();
        let cancel = self.core.cancel_flag();
        let sub_sym = symbol.clone();
        self.core.spawn(async move {
            if cancel.load(Ordering::SeqCst) {
                return;
            }
            let _ = pia.subscribe_symbols(vec![sub_sym], None, Some(true)).await;
            match pia
                .get_candles_with_fallback(&symbol, &tf, Some(300), None)
                .await
            {
                Ok(payload) => {
                    let rows = orca_core::market_ipc::candle_rows(&payload)
                        .map(|s| s.to_vec())
                        .unwrap_or_default();
                    let source = payload
                        .get("source")
                        .and_then(|v| v.as_str())
                        .unwrap_or("PIA")
                        .to_string();
                    if !cancel.load(Ordering::SeqCst) {
                        events.emit(CoreEvent::CandlesLoaded {
                            symbol,
                            timeframe: tf,
                            bars: rows,
                            source,
                        });
                    }
                }
                Err(err) => {
                    if !cancel.load(Ordering::SeqCst) {
                        events.emit(CoreEvent::Error(format!(
                            "Detached chart load failed for {symbol} ({tf}): {err}"
                        )));
                    }
                }
            }
        });
    }

    pub(super) fn open_detached_chart(&mut self, symbol: String, timeframe: String) {
        self.open_detached_chart_with_layout(symbol, timeframe, None);
    }

    pub(super) fn open_detached_chart_with_layout(
        &mut self,
        symbol: String,
        timeframe: String,
        layout: Option<ChartViewLayout>,
    ) {
        if self.detached_charts.len() >= MAX_DETACHED_CHARTS {
            self.set_cmd_hint(format!(
                "Maximum {MAX_DETACHED_CHARTS} detached chart windows open"
            ));
            return;
        }
        let clean_sym = symbol.trim().to_ascii_uppercase();
        let clean_sym = if clean_sym.is_empty() {
            self.active_symbol.clone()
        } else {
            clean_sym
        };
        let clean_tf = if timeframe.trim().is_empty() {
            self.active_tf.clone()
        } else {
            timeframe.trim().to_string()
        };

        self.detached_chart_seq = self.detached_chart_seq.saturating_add(1);
        let id = format!("orca-detached-{}-{clean_sym}", self.detached_chart_seq);
        let (last_price, pct_24h) = self.symbol_quote(&clean_sym);
        let mut win = DetachedChartWindow::new_with_layout(
            id,
            clean_sym.clone(),
            clean_tf.clone(),
            &self.theme,
            last_price,
            pct_24h,
            layout.as_ref(),
        );
        if clean_sym.eq_ignore_ascii_case(&self.active_symbol) && clean_tf == self.active_tf {
            let active_bars = self.chart_panel.bars();
            if !active_bars.is_empty() {
                win.chart_panel
                    .set_bars_direct(active_bars, self.chart_panel.is_sample_data());
            }
            win.status = Some(if self.chart_panel.is_sample_data() {
                "SAMPLE".to_string()
            } else {
                "LIVE".to_string()
            });
        } else if self.auth.is_some() && !cfg!(test) && !self.offline_preview {
            win.status = Some("LOADING…".to_string());
            self.spawn_candles_fetch_for(clean_sym.clone(), clean_tf.clone());
        } else {
            win.status = Some("SAMPLE".to_string());
        }
        self.detached_charts.push(win);
        self.set_cmd_hint(format!("Detached chart: {clean_sym} ({clean_tf})"));
        self.push_log(
            "INFO",
            format!("Opened detached chart {clean_sym} tf={clean_tf}"),
        );
    }

    pub(super) fn symbol_quote(&self, symbol: &str) -> (Option<f64>, Option<f64>) {
        let row = self
            .monitor
            .watchlist_rows
            .iter()
            .find(|r| r.symbol.eq_ignore_ascii_case(symbol));
        let last = self
            .ticks
            .get(symbol)
            .map(|t| t.p)
            .or_else(|| row.map(|r| r.last));
        let pct_24h = self
            .ticks
            .get(symbol)
            .and_then(|t| t.chg24)
            .or_else(|| row.and_then(|r| r.pct_24h));
        (last, pct_24h)
    }

    pub(super) fn persist_alpha_split_prefs(&self) {
        if let Err(err) = self.alpha_split.to_prefs().save_to_db(self.core.db()) {
            self.push_log_warn(&format!("Failed saving split layout prefs: {err}"));
        }
    }

    pub(super) fn spawn_split_fetches(&self, fetches: Vec<(String, String)>) {
        if self.auth.is_none() || cfg!(test) || self.offline_preview || fetches.is_empty() {
            return;
        }
        let mut unique_syms = Vec::new();
        for (sym, tf) in fetches {
            if !unique_syms
                .iter()
                .any(|existing: &String| existing.eq_ignore_ascii_case(&sym))
            {
                unique_syms.push(sym.clone());
            }
            self.spawn_candles_fetch_for(sym, tf);
        }
        if !unique_syms.is_empty() && !self.core.is_cancelled() {
            let pia = Arc::clone(self.core.pia());
            self.core.spawn(async move {
                let _ = pia.subscribe_symbols(unique_syms, None, Some(true)).await;
            });
        }
    }

    pub(super) fn set_alpha_drawing_tool_all(&mut self, tool: Option<DrawingToolType>) {
        self.chart_panel.set_drawing_tool(tool);
        self.alpha_split.set_drawing_tool_all(tool);
    }

    pub(super) fn start_alpha_glyph_insertion_all(&mut self, icon_name: &str, size: Option<f32>) {
        self.chart_panel.start_glyph_insertion(icon_name, size);
        self.alpha_split
            .start_glyph_insertion_all(icon_name, size);
    }

    pub(super) fn set_alpha_zoom_mode_all(&mut self, active: bool) {
        self.chart_panel.set_zoom_mode(active);
        self.alpha_split.set_zoom_mode_all(active);
    }

    pub(super) fn any_alpha_drawing_tool_active(&self) -> bool {
        if self.chart_panel.active_drawing_tool().is_some() {
            return true;
        }
        let active_sec = self.alpha_split.mode.slot_count().saturating_sub(1);
        self.alpha_split
            .secondary_slots
            .iter()
            .take(active_sec)
            .any(|s| s.chart.active_drawing_tool().is_some())
    }

    pub(super) fn spawn_visible_split_fetches(&self) {
        self.spawn_split_fetches(self.alpha_split.visible_fetch_requests());
    }

    pub(super) fn set_alpha_split_mode(&mut self, mode: SplitGridMode) {
        let excluded = self.excluded_alpha_series();
        let primary_layout = self.chart_panel.capture_view_layout(&excluded);
        let fetches = self.alpha_split.set_mode(
            mode,
            &self.active_symbol,
            &self.theme,
            None,
            Some(&primary_layout),
        );
        let online_loading = self.auth.is_some() && !self.offline_preview;
        self.alpha_split
            .hydrate_from_candle_cache(self.core.db(), online_loading);
        self.alpha_split
            .sync_drawing_settings_from(&self.chart_panel);
        self.persist_alpha_split_prefs();
        self.alpha_last_layout_fingerprint = self.current_alpha_layout_fingerprint();
        self.spawn_split_fetches(fetches);
        self.set_cmd_hint(format!("Alpha layout: {}", mode.menu_label()));
    }

    pub(super) fn sync_chart_legend_logos(&mut self, ctx: &egui::Context) {
        self.monitor.symbol_logos.poll_uploads(ctx);
        let active_sec = self.alpha_split.mode.slot_count().saturating_sub(1);
        let mut needed_syms: Vec<String> =
            Vec::with_capacity(1 + active_sec + self.detached_charts.len());
        needed_syms.push(self.active_symbol.clone());
        for sec in self.alpha_split.secondary_slots.iter().take(active_sec) {
            needed_syms.push(sec.symbol.clone());
        }
        for win in &self.detached_charts {
            needed_syms.push(win.symbol.clone());
        }
        let missing = self
            .monitor
            .symbol_logos
            .request_missing(needed_syms.iter().map(String::as_str));
        if !missing.is_empty() {
            self.spawn_symbol_logo_fetches(missing);
        }
        self.chart_panel
            .set_legend_logo(self.monitor.symbol_logos.texture_for(&self.active_symbol));
        for sec in self.alpha_split.secondary_slots.iter_mut().take(active_sec) {
            sec.chart
                .set_legend_logo(self.monitor.symbol_logos.texture_for(&sec.symbol));
        }
        for win in &mut self.detached_charts {
            win.chart_panel
                .set_legend_logo(self.monitor.symbol_logos.texture_for(&win.symbol));
        }
    }

    pub(super) fn record_recent_symbol(&mut self, symbol: &str) {
        let clean = symbol.trim().to_ascii_uppercase();
        if clean.is_empty() {
            return;
        }
        self.recent_symbols.retain(|s| s != &clean);
        self.recent_symbols.insert(0, clean);
        self.recent_symbols.truncate(MAX_RECENT_SYMBOLS);
        self.symbol_search
            .set_recent_symbols(self.recent_symbols.clone());
        if let Ok(json) = serde_json::to_string(&self.recent_symbols) {
            let _ = self.core.db().set_setting(RECENT_SYMBOLS_KEY, &json);
        }
    }
}
