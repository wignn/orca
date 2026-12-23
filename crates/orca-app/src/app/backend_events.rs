use super::*;

impl OrcaApp {
    pub(super) fn start_realtime_and_catalog(&mut self) {
        if self.realtime_started {
            return;
        }
        self.realtime_started = true;
        self.research_enabled = private_analytics::private_research_enabled();

        let mut initial_symbols: Vec<String> =
            PRIORITY_SYMBOLS.iter().map(|s| (*s).to_string()).collect();
        if !self.active_symbol.is_empty() && !initial_symbols.contains(&self.active_symbol) {
            initial_symbols.insert(0, self.active_symbol.clone());
        }
        for (sym, _) in self.alpha_split.visible_fetch_requests() {
            if !sym.is_empty()
                && !initial_symbols
                    .iter()
                    .any(|existing| existing.eq_ignore_ascii_case(&sym))
            {
                initial_symbols.push(sym);
            }
        }

        self.push_log(
            "INFO",
            "Starting PIA realtime WebSocket and loading symbols...",
        );
        let pia = Arc::clone(self.core.pia());
        let ticks = Arc::clone(self.core.ticks());
        let events = self.core.event_sink();
        let cancel = self.core.cancel_flag();
        self.core.spawn(async move {
            if cancel.load(Ordering::SeqCst) {
                return;
            }
            if let Err(err) = pia.start_realtime(initial_symbols).await {
                if !cancel.load(Ordering::SeqCst) {
                    events.emit(CoreEvent::Error(format!(
                        "PIA realtime start failed: {err}"
                    )));
                }
            }

            if cancel.load(Ordering::SeqCst) {
                return;
            }
            if let Ok(prices) = pia.get_prices().await {
                if let Some(items) = prices.get("items").and_then(|v| v.as_array()) {
                    let snapshot_ticks: Vec<MarketTick> = items
                        .iter()
                        .filter_map(|item| {
                            orca_core::market_ipc::market_tick_from_json(item, false)
                        })
                        .collect();
                    if !snapshot_ticks.is_empty() {
                        ticks.push_snapshot(snapshot_ticks);
                    }
                }
                if !cancel.load(Ordering::SeqCst) {
                    events.emit(CoreEvent::PricesLoaded(prices));
                }
            }

            if cancel.load(Ordering::SeqCst) {
                return;
            }
            match load_all_symbols(&pia).await {
                Ok(syms) if !syms.is_empty() => events.emit(CoreEvent::SymbolsLoaded(syms)),
                Ok(_) => {}
                Err(err) => {
                    if !cancel.load(Ordering::SeqCst) {
                        events.emit(CoreEvent::Error(format!(
                            "Symbol catalog load failed: {err}"
                        )));
                    }
                }
            }
        });
    }

    pub fn drain_backend(&mut self) {
        for event in self.core.drain_events() {
            match event {
                CoreEvent::AuthChanged(profile) => {
                    self.core.econ().set_offline(false);
                    self.econ_desk = Default::default();
                    self.stop_alpha_replay();
                    self.auth_checked = true;
                    self.auth_busy = false;
                    self.auth_login_cancel = None;
                    self.auth_error = None;
                    let next_avatar_url = profile
                        .as_ref()
                        .and_then(|p| p.avatar_url.as_deref())
                        .map(str::trim)
                        .filter(|u| !u.is_empty())
                        .map(str::to_string);
                    let signed_in = profile.is_some();
                    self.auth = profile;
                    if signed_in {
                        self.sync_auth_avatar(next_avatar_url);
                        self.offline_preview = false;
                        self.show_auth_modal = false;
                        self.ws_notice = None;
                        self.runtime_error = None;
                        let feed = match &self.datafeed {
                            Some(existing) => Arc::clone(existing),
                            None => {
                                let created = Arc::new(OrcaDatafeed::new(
                                    self.core.runtime_handle(),
                                    Arc::clone(self.core.pia()),
                                    Arc::clone(&self.repaint),
                                ));
                                self.datafeed = Some(Arc::clone(&created));
                                created
                            }
                        };
                        self.chart_panel.attach_feed(feed);
                        self.sync_chart_indicators_from_db();
                        self.monitor.poll_timers.reset();
                        self.push_log("INFO", "Authenticated with ORCA Enterprise");
                        self.start_realtime_and_catalog();
                        self.fetch_active_candles();
                        self.alpha_split.prepare_online_loading(self.core.db());
                        self.spawn_visible_split_fetches();
                        if self.active_view == ViewId::Macro {
                            self.spawn_macro_desk_fetches(false);
                        }
                        self.enqueue_daily_change_targets();
                    } else {
                        self.auth_avatar_url = None;
                        self.auth_avatar_tex = None;
                        while self.auth_avatar_rx.try_recv().is_ok() {}
                        self.ws_connected = false;
                        self.realtime_started = false;
                        self.research_enabled = false;
                        self.ws_notice = None;
                        self.runtime_error = None;
                        self.daily_change_queue.clear();
                        self.daily_change_in_flight.clear();
                        self.monitor.clear_daily_cache();
                        self.monitor.live_tv.stop();
                        self.monitor.poll_timers.reset();
                        self.reset_to_sample_bars("SAMPLE");
                        self.push_log("INFO", "Signed out of ORCA Enterprise");
                    }
                }
                CoreEvent::RealtimeConnected(connected) => {
                    self.ws_connected = connected;
                    self.ws_notice = if connected {
                        None
                    } else if self.realtime_started {
                        Some(
                            "PIA realtime feed disconnected — reconnecting in background"
                                .to_string(),
                        )
                    } else {
                        None
                    };
                    self.push_log(
                        if connected { "INFO" } else { "WARN" },
                        if connected {
                            "PIA realtime WebSocket connected"
                        } else {
                            "PIA realtime WebSocket disconnected"
                        },
                    );
                }
                CoreEvent::TicksUpdated => {}
                CoreEvent::CandlesLoaded {
                    symbol,
                    timeframe,
                    bars,
                    source,
                } => {
                    if !bars.is_empty() && !source.eq_ignore_ascii_case("SAMPLE") {
                        self.persist_candle_cache(
                            &symbol,
                            &timeframe,
                            bars.clone(),
                            source.clone(),
                        );
                    }
                    if !self.alpha_replay.is_active()
                        && symbol.eq_ignore_ascii_case(&self.active_symbol)
                        && timeframe == self.active_tf
                    {
                        if bars.is_empty() {
                            if self.chart_panel.bars().is_empty() && self.auth.is_none() {
                                self.reset_to_sample_bars("SAMPLE FALLBACK");
                            }
                        } else {
                            self.chart_panel.set_bars(&bars);
                            let loaded_count = self.chart_panel.bars().len();
                            self.last_candles_summary = Some(format!(
                                "{symbol} ({timeframe}) · {loaded_count} bars [{source}]"
                            ));
                        }
                    }
                    for win in &mut self.detached_charts {
                        if win.symbol.eq_ignore_ascii_case(&symbol) && win.timeframe == timeframe {
                            if bars.is_empty() {
                                win.chart_panel.load_sample_bars();
                                win.status = Some("SAMPLE".to_string());
                            } else {
                                win.chart_panel.set_bars(&bars);
                                win.status = Some(format!(
                                    "{} bars [{source}]",
                                    win.chart_panel.bars().len()
                                ));
                            }
                        }
                    }
                    let _ = self
                        .alpha_split
                        .apply_candles(&symbol, &timeframe, &bars, &source);
                    self.macro_desk.ingest_candles(&symbol, &timeframe, &bars);
                    self.push_log(
                        "INFO",
                        format!(
                            "Loaded {} bars for {symbol} tf={timeframe} ({source})",
                            bars.len()
                        ),
                    );
                }
                CoreEvent::SymbolsLoaded(syms) => {
                    let count = syms.len();
                    let previous_symbol = self.active_symbol.clone();
                    self.symbols = syms;
                    self.symbol_instruments = build_instruments(&self.symbols);
                    if (self.active_symbol.is_empty()
                        || !self.symbols.iter().any(|s| s == &self.active_symbol))
                        && !self.symbols.is_empty()
                    {
                        if let Some(first_priority) = PRIORITY_SYMBOLS
                            .iter()
                            .find(|p| self.symbols.iter().any(|s| s == *p))
                        {
                            self.active_symbol = (*first_priority).to_string();
                        } else {
                            self.active_symbol = self.symbols[0].clone();
                        }
                    }
                    if self.active_symbol != previous_symbol {
                        self.fetch_active_candles();
                    }
                    self.macro_desk
                        .hydrate_from_db(self.core.db(), &self.symbols);
                    if self.active_view == ViewId::Macro {
                        self.spawn_macro_desk_fetches(false);
                    }
                    self.push_log(
                        "INFO",
                        format!("Loaded {count} instruments from PIA catalog"),
                    );
                    self.enqueue_daily_change_targets();
                }
                CoreEvent::Error(err) => {
                    self.auth_busy = false;
                    self.auth_login_cancel = None;
                    if self.auth.is_none() {
                        self.auth_error = Some(err.clone());
                    } else {
                        self.runtime_error = Some(err.clone());
                    }
                    self.set_cmd_hint(err.clone());
                    self.push_log("ERROR", err);
                }
                CoreEvent::PricesLoaded(payload) => {
                    self.monitor.on_prices_loaded(&payload);
                    self.enqueue_daily_change_targets();
                }
                CoreEvent::OrderbookLoaded { symbol, payload } => {
                    self.monitor
                        .on_orderbook_loaded(&symbol, &self.active_symbol, &payload);
                }
                CoreEvent::NewsLoaded(payload) => {
                    if let Some(err) = payload.get("error").and_then(serde_json::Value::as_str) {
                        self.push_log("WARN", format!("News wire fetch error: {err}"));
                    }
                    self.monitor.on_news_loaded(&payload);
                }
                CoreEvent::SocialPostsLoaded(payload) => {
                    if let Some(err) = payload
                        .get("error")
                        .or_else(|| payload.get("data").and_then(|d| d.get("error")))
                        .and_then(serde_json::Value::as_str)
                    {
                        self.push_log("WARN", format!("Social X feed fetch error: {err}"));
                    }
                    self.monitor.on_social_posts_loaded(&payload);
                }
                CoreEvent::CalendarLoaded(payload) => {
                    self.monitor.on_calendar_loaded(&payload);
                }
                CoreEvent::UsLiquidityLoaded(payload) => {
                    self.monitor.on_us_liquidity_loaded(&payload);
                }
                CoreEvent::FearGreedLoaded(payload) => {
                    self.monitor.on_fear_greed_loaded(&payload);
                }
                CoreEvent::TreasuryLoaded(quote) => {
                    self.monitor.on_treasury_loaded(&quote);
                }
                CoreEvent::MaritimeLoaded(res) => {
                    if let Err(err) = &res {
                        self.push_log("WARN", format!("AIS maritime feed: {err}"));
                    }
                    self.global_map.on_maritime_loaded(res);
                }
                CoreEvent::FlightsLoaded(res) => {
                    if let Err(err) = &res {
                        self.push_log("WARN", format!("ADS-B flights feed: {err}"));
                    }
                    self.global_map.on_flights_loaded(res);
                }
                CoreEvent::FootprintLoaded {
                    symbol,
                    resolution,
                    payload,
                } => {
                    self.alpha_footprint_fetching = false;
                    if let Some(err) = payload.get("error").and_then(serde_json::Value::as_str) {
                        self.alpha_footprint_status = Some(err.to_string());
                    } else if resolve_footprint_symbol(&self.active_symbol) == Some(symbol.as_str())
                        && crate::charts::footprint::normalize_footprint_resolution(&self.active_tf)
                            == resolution
                    {
                        match crate::charts::footprint::parse_footprint_snapshot(
                            &payload,
                            &symbol,
                            &resolution,
                        ) {
                            Ok(snap) => {
                                let count = snap.candles.len();
                                self.alpha_footprint_snapshot = Some(snap);
                                self.alpha_footprint_status = Some(format!(
                                    "{symbol} ({resolution}) · {count} cluster candles"
                                ));
                            }
                            Err(err) => {
                                self.alpha_footprint_status = Some(err);
                            }
                        }
                    }
                }
                CoreEvent::DailyChangeLoaded {
                    symbol,
                    baseline_close,
                    spark_closes,
                    ok,
                } => {
                    let key = symbol.trim().to_ascii_uppercase();
                    self.daily_change_in_flight.remove(&key);
                    self.monitor
                        .on_daily_change_loaded(&key, baseline_close, spark_closes, ok);
                    self.pump_daily_change_queue();
                }
                CoreEvent::MediaRuntimeReady {
                    ffmpeg,
                    ffplay,
                    ytdlp,
                    error,
                } => {
                    let has_any = ffmpeg.is_some() || ffplay.is_some() || ytdlp.is_some();
                    self.monitor
                        .live_tv
                        .apply_runtime_paths(ffmpeg, ffplay, ytdlp);
                    if let Some(err) = error {
                        self.push_log(
                            "WARN",
                            format!("Background media runtime setup partial: {err}"),
                        );
                    } else if has_any {
                        self.push_log("INFO", "LiveTV media runtime ready");
                    }
                }
                CoreEvent::LocaleDetected(locale) => {
                    self.settings_state.detecting_ip = false;
                    self.settings_state.detected_locale = Some(locale);
                }
                CoreEvent::NewsArticleFetched { article_id, result } => {
                    let mut should_auto_translate = false;
                    if let Some(reader) = self.news_reader.as_mut() {
                        if reader.article.id == article_id {
                            reader.resolving = false;
                            match result {
                                Ok(fetched) => {
                                    if let Some(title) = fetched
                                        .title
                                        .as_deref()
                                        .map(str::trim)
                                        .filter(|t| !t.is_empty())
                                    {
                                        if reader.article.title.trim().is_empty() {
                                            reader.article.title = title.to_string();
                                        }
                                    }
                                    reader.fetched = Some(fetched);
                                    reader.fetch_error = None;
                                }
                                Err(err) => {
                                    reader.fetch_error = Some(err);
                                }
                            }
                            should_auto_translate = self.settings_state.news_locale.auto_translate
                                && !reader.translating;
                        }
                    }
                    if should_auto_translate {
                        self.trigger_news_reader_translate(None);
                    }
                }
                CoreEvent::NewsArticleTranslated {
                    article_id,
                    target_lang,
                    title,
                    body,
                } => {
                    if let Some(reader) = self.news_reader.as_mut() {
                        if reader.article.id == article_id {
                            reader.translating = false;
                            match (title, body) {
                                (Ok(tr_title), Ok(tr_body)) => {
                                    let detected = tr_body
                                        .detected_source_lang
                                        .or(tr_title.detected_source_lang);
                                    let provider = Some(tr_body.provider);
                                    let paragraphs: Vec<String> = tr_body
                                        .translated_text
                                        .split("\n\n")
                                        .map(str::trim)
                                        .filter(|s| !s.is_empty())
                                        .map(str::to_string)
                                        .collect();
                                    reader.translations.insert(
                                        target_lang.clone(),
                                        CachedTranslation {
                                            title: tr_title.translated_text,
                                            paragraphs,
                                            detected_source_lang: detected,
                                            provider,
                                        },
                                    );
                                    reader.active_target_lang = Some(target_lang);
                                    reader.show_translated = true;
                                    reader.translation_error = None;
                                }
                                (Err(err), _) | (_, Err(err)) => {
                                    reader.translation_error = Some(err);
                                }
                            }
                        }
                    }
                }
                CoreEvent::DiscordStatusUpdated(status) => {
                    self.settings_state.refreshing_discord = false;
                    self.settings_state.discord_status = Some(status);
                }
                CoreEvent::AiConnectionTested {
                    ok,
                    latency_ms: _,
                    message,
                } => {
                    self.settings_state.ai_testing = false;
                    self.settings_state.ai_status = Some((message, !ok));
                }
                CoreEvent::AiAgentProgress {
                    run_id,
                    status,
                    calls: _,
                } => {
                    if run_id == self.alpha_ai.active_run_id && self.alpha_ai.is_busy {
                        self.alpha_ai.status_line = Some(status);
                    }
                }
                CoreEvent::AiAgentChartCommand {
                    run_id,
                    slot,
                    command,
                } => {
                    if run_id == self.alpha_ai.active_run_id {
                        self.apply_ai_chart_command_for_slot(slot, command);
                    }
                }
                CoreEvent::AiAgentCompleted {
                    run_id,
                    content,
                    thought,
                    calls,
                } => {
                    if run_id == self.alpha_ai.active_run_id {
                        self.alpha_ai.is_busy = false;
                        self.alpha_ai.status_line = None;
                        self.alpha_ai.cancel_flag = None;
                        self.alpha_ai.messages.push(AgentChatMessage {
                            id: format!("ai-{run_id}"),
                            role: "assistant".to_string(),
                            content,
                            thought,
                            calls,
                            timestamp_ms: Utc::now().timestamp_millis(),
                        });
                    }
                }
                CoreEvent::AiAgentFailed { run_id, error } => {
                    if run_id == self.alpha_ai.active_run_id {
                        self.alpha_ai.is_busy = false;
                        self.alpha_ai.status_line = None;
                        self.alpha_ai.cancel_flag = None;
                        let hint = if should_show_agent_settings_hint(&error) {
                            format!(
                                "[Agent Error] {error}\nVerify Base URL, Model ID, API key, and protocol in F9 > Settings."
                            )
                        } else {
                            format!("[Agent Error] {error}")
                        };
                        self.alpha_ai.messages.push(AgentChatMessage {
                            id: format!("ai-err-{run_id}"),
                            role: "assistant".to_string(),
                            content: hint,
                            thought: None,
                            calls: Vec::new(),
                            timestamp_ms: Utc::now().timestamp_millis(),
                        });
                    }
                }
                CoreEvent::ResearchLoaded {
                    request_key,
                    result,
                } => {
                    if let Err(err) = &result {
                        self.push_log("WARN", format!("Private Research failed: {err}"));
                    }
                    self.research_view.on_research_loaded(request_key, result);
                }
                CoreEvent::UpdateChecked { silent, result } => {
                    let mut trigger_startup_download = false;
                    {
                        let upd = &mut self.settings_state.updater;
                        match result {
                            Ok(UpdateCheckResult::UpToDate { latest_version, .. }) => {
                                upd.status = UpdaterStatus::UpToDate;
                                upd.available_version = latest_version;
                                upd.error = None;
                                if matches!(
                                    self.startup_update_gate,
                                    StartupUpdateGate::Checking { .. }
                                        | StartupUpdateGate::Updating
                                ) {
                                    self.startup_update_gate = StartupUpdateGate::Done;
                                }
                                if !silent {
                                    self.set_cmd_hint("ORCA Enterprise is up to date".to_string());
                                }
                            }
                            Ok(UpdateCheckResult::Available(info)) => {
                                let ver = info.version.clone();
                                upd.status = UpdaterStatus::Available;
                                upd.available_version = Some(ver.clone());
                                upd.release_notes = info.notes;
                                upd.download_url = Some(info.download_url);
                                upd.signature = Some(info.signature);
                                upd.pub_date = info.pub_date;
                                upd.downloaded_path = None;
                                upd.error = None;
                                upd.dismissed = false;
                                if matches!(
                                    self.startup_update_gate,
                                    StartupUpdateGate::Checking { .. }
                                ) {
                                    self.startup_update_gate = StartupUpdateGate::Updating;
                                    trigger_startup_download = true;
                                }
                                self.push_log("INFO", format!("Update available: v{ver}"));
                                if !silent {
                                    self.set_cmd_hint(format!("Update available: v{ver}"));
                                }
                            }
                            Err(err) => {
                                if silent {
                                    if upd.status == UpdaterStatus::Checking {
                                        upd.status = UpdaterStatus::Idle;
                                    }
                                    if matches!(
                                        self.startup_update_gate,
                                        StartupUpdateGate::Checking { .. }
                                    ) {
                                        self.startup_update_gate = StartupUpdateGate::Done;
                                    }
                                } else {
                                    upd.status = UpdaterStatus::Error;
                                    upd.error = Some(err.clone());
                                    if matches!(
                                        self.startup_update_gate,
                                        StartupUpdateGate::Checking { .. }
                                    ) {
                                        self.startup_update_gate = StartupUpdateGate::Updating;
                                    }
                                    self.push_log("WARN", format!("Update check failed: {err}"));
                                }
                            }
                        }
                    }
                    if trigger_startup_download {
                        self.spawn_update_download();
                    }
                }
                CoreEvent::UpdateDownloadProgress { downloaded, total } => {
                    let upd = &mut self.settings_state.updater;
                    upd.status = UpdaterStatus::Downloading;
                    upd.downloaded_bytes = downloaded;
                    upd.total_bytes = total;
                }
                CoreEvent::UpdateDownloadFinished(result) => {
                    let upd = &mut self.settings_state.updater;
                    match result {
                        Ok(path) => {
                            let msg = format!("Verified update saved to {}", path.display());
                            upd.status = UpdaterStatus::ReadyToInstall;
                            if let Some(total) = upd.total_bytes {
                                upd.downloaded_bytes = total;
                            }
                            upd.downloaded_path = Some(path);
                            upd.error = None;
                            self.set_cmd_hint(msg.clone());
                            self.push_log("INFO", msg);
                        }
                        Err(err) => {
                            upd.status = UpdaterStatus::Error;
                            upd.error = Some(err.clone());
                            self.set_cmd_hint(format!("Update failed: {err}"));
                            self.push_log("ERROR", format!("Update verification failed: {err}"));
                        }
                    }
                }
                CoreEvent::AlertDeliveryFinished { summary, ok } => {
                    self.settings_state.testing_alert_delivery = false;
                    self.settings_state.alert_test_status = Some((summary.clone(), ok));
                    self.push_log(
                        if ok { "INFO" } else { "WARN" },
                        format!("Alert delivery: {summary}"),
                    );
                }
                CoreEvent::EconSeriesUpdated { request, .. }
                    if !self.core.econ().current_series_request(request) =>
                {
                    continue
                }
                CoreEvent::EconSeriesUpdated { event: ev, .. } | CoreEvent::EconUpdated(ev) => {
                    use orca_core::econ::EconEvent;
                    match ev {
                        EconEvent::Feed(update) => {
                            if self.core.econ().current_feed_request(update.request) {
                                self.econ_desk.apply_feed(update);
                            }
                        }
                        EconEvent::SeriesLoaded {
                            observations,
                            freshness,
                            source_note,
                            dataset_id,
                            indicator,
                        } => {
                            if dataset_id != self.econ_desk.selected_dataset
                                || indicator != self.econ_desk.selected_indicator
                            {
                                continue;
                            }
                            self.econ_desk.apply_series_update(
                                observations,
                                freshness,
                                source_note,
                            );
                        }
                        EconEvent::ProvidersLoaded(providers) => {
                            self.econ_desk.providers = providers;
                        }
                        EconEvent::DatasetsLoaded(_) => {}
                        EconEvent::SyncError { message, .. } => {
                            self.econ_desk.status_note = message;
                        }
                    }
                }
            }
        }

        if let StartupUpdateGate::Checking { started_at } = self.startup_update_gate {
            if started_at.elapsed() >= STARTUP_UPDATE_CHECK_TIMEOUT {
                self.startup_update_gate = StartupUpdateGate::Done;
            }
        }

        if let Some(until) = self.cmd_hint_until {
            if Instant::now() >= until {
                self.cmd_hint = None;
                self.cmd_hint_until = None;
            }
        }

        let drained_ticks = self.core.ticks().drain();
        let drained_active = self.core.ticks().drain_active();
        let had_new_ticks = !drained_ticks.is_empty() || !drained_active.is_empty();
        let active_stream_handled = !drained_active.is_empty();
        let mut active_tick_dir = 0_i8;

        if !drained_active.is_empty() {
            for tick in drained_active {
                self.monitor.on_active_tick(&tick, &self.active_symbol);
                if !self.alpha_replay.is_active()
                    && !self.chart_panel.is_sample_data()
                    && !self.chart_panel.has_feed()
                    && !tick.s.trim().is_empty()
                    && tick.s.trim().eq_ignore_ascii_case(&self.active_symbol)
                {
                    self.chart_panel.apply_tick(&tick);
                }
                let tick_sym = tick.s.trim();
                if !tick_sym.is_empty() {
                    if tick_sym.eq_ignore_ascii_case(&self.active_symbol) && tick.d != 0 {
                        active_tick_dir = tick.d;
                    }
                    self.alpha_split.apply_tick(&tick);
                    for win in &mut self.detached_charts {
                        if win.symbol.eq_ignore_ascii_case(tick_sym) {
                            win.last_price = Some(tick.p);
                            if !win.chart_panel.is_sample_data() {
                                win.chart_panel.apply_tick(&tick);
                            }
                        }
                    }
                }
                self.ticks.insert(tick.s.clone(), tick);
                self.tick_msg_count = self.tick_msg_count.saturating_add(1);
            }
        }

        if !drained_ticks.is_empty() {
            for tick in drained_ticks {
                let tick_sym = tick.s.trim();
                let matches_active =
                    !tick_sym.is_empty() && tick_sym.eq_ignore_ascii_case(&self.active_symbol);
                if active_stream_handled && matches_active {
                    self.monitor.on_tick_watchlist_only(&tick);
                } else {
                    if matches_active && tick.d != 0 {
                        active_tick_dir = tick.d;
                    }
                    self.monitor.on_tick(&tick, &self.active_symbol);
                    if !self.alpha_replay.is_active()
                        && !self.chart_panel.is_sample_data()
                        && !self.chart_panel.has_feed()
                        && matches_active
                    {
                        self.chart_panel.apply_tick(&tick);
                    }
                    if !tick_sym.is_empty() {
                        self.alpha_split.apply_tick(&tick);
                        for win in &mut self.detached_charts {
                            if win.symbol.eq_ignore_ascii_case(tick_sym) {
                                win.last_price = Some(tick.p);
                                if !win.chart_panel.is_sample_data() {
                                    win.chart_panel.apply_tick(&tick);
                                }
                            }
                        }
                    }
                    self.tick_msg_count = self.tick_msg_count.saturating_add(1);
                }
                self.ticks.insert(tick.s.clone(), tick);
            }
        }

        if active_tick_dir != 0 {
            self.play_tick_sound(active_tick_dir);
        }

        if had_new_ticks && !self.ticks.is_empty() {
            let closed = self.alpha_paper.update_marks(&self.ticks);
            if !closed.is_empty() {
                self.play_order_fill_sound();
                for trade in &closed {
                    self.alpha_journal
                        .record_closed_trade(trade, &self.active_tf, None);
                    self.push_log(
                        "INFO",
                        format!(
                            "Paper position {} closed at {} ({})",
                            trade.symbol,
                            crate::shell::format_price(trade.exit_price),
                            trade.exit_reason
                        ),
                    );
                }
                self.save_paper_account();
                self.save_trade_journal();
            }
            let now_ms = Utc::now().timestamp_millis();
            let triggered = self.alpha_alerts.evaluate_ticks(&self.ticks, now_ms);
            for alert in &triggered {
                self.persist_triggered_alert(alert);
            }
            if !triggered.is_empty() {
                let _ = self.alpha_alerts.save_meta_to_db(self.core.db());
                self.alpha_alerts.alerts = self
                    .core
                    .db()
                    .list_alerts()
                    .unwrap_or_else(|_| self.alpha_alerts.alerts.clone());
            }
            if !closed.is_empty() || !triggered.is_empty() {
                self.sync_alpha_chart_overlays();
            }
        }
    }

    pub(super) fn push_alert_toast(&mut self, symbol: &str, title: String, detail: String) {
        self.alert_toasts.push_front(AlertToastBanner {
            id: uuid::Uuid::new_v4().to_string(),
            symbol: symbol.to_string(),
            title,
            detail,
            expires_at: Instant::now() + Duration::from_secs(10),
        });
        while self.alert_toasts.len() > 4 {
            self.alert_toasts.pop_back();
        }
    }

    pub(super) fn persist_triggered_alert(&mut self, triggered: &TriggeredAlert) {
        if triggered.recurring {
            if let Some(existing) = self
                .alpha_alerts
                .alerts
                .iter()
                .find(|a| a.id == triggered.id)
                .cloned()
            {
                if let Err(err) = self.core.db().upsert_alert(&existing) {
                    self.push_log("WARN", format!("Failed to persist recurring alert: {err}"));
                }
            }
        } else if let Err(err) = self
            .core
            .db()
            .mark_alert_triggered(&triggered.id, Utc::now().timestamp_millis())
        {
            self.push_log("WARN", format!("Failed to persist triggered alert: {err}"));
        }

        let dir_lbl = triggered.direction.short_label();
        let price_str = crate::shell::format_price(triggered.triggered_price);
        let log_msg = format!(
            "PRICE ALERT {} {} {} @ {}",
            triggered.symbol, dir_lbl, triggered.target_desc, price_str
        );
        self.push_log("WARN", &log_msg);

        let title = format!("ALERT · {} {dir_lbl}", triggered.symbol);
        let detail = match &triggered.note {
            Some(note) if !note.trim().is_empty() => {
                format!("{} @ {price_str} · {}", triggered.target_desc, note.trim())
            }
            _ => format!("Target {} @ {price_str}", triggered.target_desc),
        };
        self.push_alert_toast(&triggered.symbol, title.clone(), detail);

        if !cfg!(test) && !self.core.is_cancelled() {
            let cfg = self.settings_state.alert_delivery.clone();
            let volume = if self.settings_state.audio.enabled && self.settings_state.audio.alerts {
                self.settings_state.audio.volume
            } else {
                0.0
            };
            let payload = AlertNotificationPayload {
                title,
                symbol: triggered.symbol.clone(),
                direction_label: dir_lbl.to_string(),
                target_desc: triggered.target_desc.clone(),
                triggered_price: triggered.triggered_price,
                note: triggered.note.clone(),
                timestamp_iso: Utc::now().to_rfc3339(),
            };
            let events = self.core.event_sink();
            let has_remote = cfg.has_remote_channels();
            self.core.spawn(async move {
                let report = deliver_alert(&cfg, volume, &payload).await;
                let (summary, ok) = report.summary();
                if has_remote || !ok {
                    events.emit(CoreEvent::AlertDeliveryFinished { summary, ok });
                }
            });
        }
    }
}
