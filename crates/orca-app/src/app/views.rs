use super::*;

impl OrcaApp {
    pub(super) fn render_monitor_view(&mut self, ui: &mut egui::Ui) {
        self.chart_panel.set_monitor_readonly(true);
        let actions = self.monitor.show(
            ui,
            &self.theme,
            &mut self.chart_panel,
            &self.ticks,
            &self.symbols,
            &self.active_symbol,
            &self.active_tf,
            self.ws_connected,
            self.auth.is_some(),
            self.tick_msg_count,
            self.last_candles_summary.as_deref(),
        );
        for action in actions {
            match action {
                MonitorAction::SelectSymbol(sym) => self.select_symbol(sym),
                MonitorAction::SelectTimeframe(tf) => self.select_timeframe(tf),
                MonitorAction::RefreshNews => {
                    self.monitor.news_syncing = true;
                    self.monitor.news_thumbs.clear_failed();
                    self.monitor
                        .poll_timers
                        .mark_news_dispatched(Instant::now());
                    self.spawn_news_fetch();
                }
                MonitorAction::RefreshCalendar => {
                    self.monitor
                        .poll_timers
                        .mark_calendar_dispatched(Instant::now());
                    self.spawn_calendar_fetch();
                }
                MonitorAction::OpenArticle(item) => {
                    self.open_news_reader(item);
                }
                MonitorAction::DetachChart { symbol, timeframe } => {
                    self.open_detached_chart(symbol, timeframe);
                }
                MonitorAction::OpenUniverse => {
                    self.open_symbol_search();
                }
                MonitorAction::OpenHeatmap => {
                    self.set_active_view(ViewId::Heatmap);
                }
                MonitorAction::WatchlistGroupsChanged => {
                    if let Err(err) = self.monitor.watchlist_groups.save_to_db(self.core.db()) {
                        self.push_log("WARN", err);
                    }
                }
                MonitorAction::FetchNewsThumbnails(urls) => {
                    self.spawn_news_thumbnail_fetches(urls);
                }
                MonitorAction::FetchSymbolLogos(symbols) => {
                    self.spawn_symbol_logo_fetches(symbols);
                }
            }
        }
    }

    pub(super) fn render_log_view(&mut self, ui: &mut egui::Ui) {
        Frame::NONE
            .fill(self.theme.panel())
            .stroke(Stroke::new(1.0, self.theme.line()))
            .corner_radius(CornerRadius::same(3))
            .inner_margin(Margin::same(10))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("SYSTEM LOG")
                            .size(13.0)
                            .strong()
                            .color(self.theme.accent()),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("CLEAR").clicked() {
                            self.log_lines.clear();
                        }
                        if ui.button("COPY ALL").clicked() {
                            let all = self
                                .log_lines
                                .iter()
                                .cloned()
                                .collect::<Vec<_>>()
                                .join("\n");
                            ui.ctx().copy_text(all);
                        }
                    });
                });
                ui.separator();
                Frame::NONE
                    .fill(self.theme.log_bg())
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt("orca_system_log_scroll")
                            .stick_to_bottom(true)
                            .show(ui, |ui| {
                                for line in &self.log_lines {
                                    let color = if line.contains("[ERROR]") {
                                        self.theme.down()
                                    } else if line.contains("[WARN]") {
                                        self.theme.warn()
                                    } else {
                                        self.theme.text_2()
                                    };
                                    ui.label(
                                        RichText::new(line).size(11.0).monospace().color(color),
                                    );
                                }
                            });
                    });
            });
    }

    pub(super) fn render_settings_view(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let chart_type_label = OrcaChartPanel::chart_type_name(self.chart_panel.chart_type());
        let excluded = self.excluded_alpha_series();
        let ind_count = self.chart_panel.removable_studies(&excluded).len();
        let draw_count = self.chart_panel.drawing_count();
        let telemetry = SettingsTelemetry {
            active_symbol: &self.active_symbol,
            active_tf: &self.active_tf,
            auth: self.auth.as_ref(),
            auth_busy: self.auth_busy,
            ws_connected: self.ws_connected,
            tick_msg_count: self.tick_msg_count,
            chart_type_label,
            alpha_preset: self.chart_panel.alpha_preset(),
            active_indicator_count: ind_count,
            active_drawing_count: draw_count,
        };
        let actions =
            render_legacy_settings_matrix(ui, &self.theme, &mut self.settings_state, telemetry);
        for action in actions {
            match action {
                SettingsAction::SaveAiConfig(cfg) => {
                    if let Err(err) = serialize_config_without_secret(&cfg)
                        .and_then(|json| self.core.db().set_setting(AI_AGENT_CONFIG_KEY, &json))
                    {
                        self.settings_state.ai_status = Some((err, true));
                    } else if let Err(err) =
                        persist_keyring_credentials(&cfg.base_url, &cfg.api_key)
                    {
                        self.settings_state.ai_config = cfg;
                        self.settings_state.credential_error = Some(err);
                        self.settings_state.ai_status = Some((
                            "Settings saved to DB (active for session; keyring write failed)."
                                .to_string(),
                            true,
                        ));
                    } else {
                        self.settings_state.ai_config = cfg;
                        self.settings_state.credential_error = None;
                        self.settings_state.ai_status =
                            Some(("Configuration applied & saved.".to_string(), false));
                    }
                }
                SettingsAction::TestAiConnection(cfg) => {
                    let events = self.core.event_sink();
                    self.core.spawn(async move {
                        match test_ai_connection(cfg).await {
                            Ok(ms) => events.emit(CoreEvent::AiConnectionTested {
                                ok: true,
                                latency_ms: ms,
                                message: format!("Connection & tool calling verified ({ms} ms)."),
                            }),
                            Err(err) => events.emit(CoreEvent::AiConnectionTested {
                                ok: false,
                                latency_ms: 0,
                                message: err,
                            }),
                        }
                    });
                }
                SettingsAction::RetryKeyring => {
                    match ai_credentials::load_ai_provider_credentials() {
                        Ok(Some(raw)) => {
                            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) {
                                if let Some(k) = v.get("apiKey").and_then(|x| x.as_str()) {
                                    self.settings_state.ai_config.api_key = k.to_string();
                                    self.settings_state.ai_draft.api_key = k.to_string();
                                }
                            }
                            self.settings_state.credential_error = None;
                            self.settings_state.ai_status =
                                Some(("Keyring credentials restored.".to_string(), false));
                        }
                        Ok(None) => {
                            self.settings_state.credential_error = None;
                        }
                        Err(err) => {
                            self.settings_state.credential_error = Some(err);
                        }
                    }
                }
                SettingsAction::AudioChanged => {
                    if let Ok(json) = serde_json::to_string(&self.settings_state.audio) {
                        let _ = self.core.db().set_setting(AUDIO_CONFIG_KEY, &json);
                    }
                }
                SettingsAction::TestAudio(sound) => {
                    if self.settings_state.audio.enabled {
                        orca_core::audio::play_sound(sound, self.settings_state.audio.volume);
                    }
                }
                SettingsAction::SetTheme(pref) => {
                    self.theme.set_preference(pref);
                    self.apply_theme_and_persist(ctx);
                }
                SettingsAction::SetDarkSurface(surface) => {
                    self.theme.set_dark_surface(surface);
                    self.apply_theme_and_persist(ctx);
                }
                SettingsAction::SetTimeframe(tf) => {
                    self.select_timeframe(tf);
                }
                SettingsAction::SetAlphaPreset(enabled) => {
                    self.chart_panel.set_alpha_preset(enabled);
                    self.persist_alpha_chart_prefs();
                }
                SettingsAction::RestoreAlphaPresets => {
                    self.chart_panel.restore_alpha_preset_studies();
                    self.persist_alpha_chart_prefs();
                    let _ = self.persist_alpha_indicators();
                }
                SettingsAction::ResetActiveIndicators => {
                    let excluded = self.excluded_alpha_series();
                    self.chart_panel.remove_all_studies(&excluded);
                    self.persist_alpha_chart_prefs();
                    let _ = self.persist_alpha_indicators();
                }
                SettingsAction::ResetActiveDrawings => {
                    self.chart_panel.clear_chart_drawings();
                    let _ = self.persist_alpha_drawings();
                }
                SettingsAction::OpenUniverse => self.open_symbol_search(),
                SettingsAction::SignIn => self.trigger_google_login(),
                SettingsAction::SignOut => self.trigger_sign_out(),
                SettingsAction::DetectIpLocale => {
                    self.spawn_detect_ip_locale(true);
                }
                SettingsAction::NewsLocaleChanged => {
                    self.persist_news_locale();
                }
                SettingsAction::DiscordPrefsChanged | SettingsAction::RefreshDiscordRpc => {
                    if let Ok(json) = serde_json::to_string(&self.settings_state.discord_prefs) {
                        let _ = self.core.db().set_setting(DISCORD_RPC_KEY, &json);
                    }
                    let discord = Arc::clone(self.core.discord());
                    let events = self.core.event_sink();
                    let prefs = self.settings_state.discord_prefs.clone();
                    let tick = self.ticks.get(&self.active_symbol);
                    let details = if !prefs.enabled {
                        None
                    } else if prefs.hide_symbol {
                        Some(format!("ORCA Enterprise · {}", self.active_view.title()))
                    } else if let Some(t) = tick {
                        Some(format!(
                            "{} ({}) · {}",
                            self.active_symbol,
                            self.active_tf,
                            crate::shell::format_price(t.p)
                        ))
                    } else {
                        Some(format!("{} ({})", self.active_symbol, self.active_tf))
                    };
                    let state = prefs.enabled.then(|| {
                        if self.ws_connected {
                            "LIVE STREAM".to_string()
                        } else {
                            "WORKSPACE READY".to_string()
                        }
                    });
                    let update = DiscordPresenceUpdate {
                        enabled: prefs.enabled,
                        details,
                        state,
                        small_image: None,
                        small_text: None,
                        force: true,
                    };
                    self.core.spawn_blocking(move || {
                        let status = discord.update(update);
                        events.emit(CoreEvent::DiscordStatusUpdated(status));
                    });
                }
                SettingsAction::AlertDeliveryChanged => {
                    if let Err(err) = self
                        .settings_state
                        .alert_delivery
                        .save_to_db(self.core.db())
                    {
                        self.push_log("WARN", err);
                    }
                }
                SettingsAction::TestAlertDelivery => {
                    let cfg = self.settings_state.alert_delivery.clone();
                    let volume =
                        if self.settings_state.audio.enabled && self.settings_state.audio.alerts {
                            self.settings_state.audio.volume
                        } else {
                            0.0
                        };
                    let sym = self.active_symbol.clone();
                    let price = self.ticks.get(&sym).map(|t| t.p).unwrap_or(0.0);
                    let title = format!("ORCA Test Alert · {sym}");
                    let detail = format!("Test delivery @ {}", crate::shell::format_price(price));
                    self.push_alert_toast(&sym, title.clone(), detail);

                    if cfg!(test) {
                        self.settings_state.testing_alert_delivery = false;
                        self.settings_state.alert_test_status =
                            Some(("Test alert simulated cleanly.".to_string(), true));
                    } else {
                        let payload = AlertNotificationPayload {
                            title,
                            symbol: sym,
                            direction_label: "TEST".to_string(),
                            target_desc: "Channel verification".to_string(),
                            triggered_price: price,
                            note: Some("Sent from F9 Settings Diagnostics".to_string()),
                            timestamp_iso: Utc::now().to_rfc3339(),
                        };
                        let events = self.core.event_sink();
                        self.core.spawn(async move {
                            let report = deliver_alert(&cfg, volume, &payload).await;
                            let (summary, ok) = report.summary();
                            events.emit(CoreEvent::AlertDeliveryFinished { summary, ok });
                        });
                    }
                }
                SettingsAction::CheckForUpdates => self.spawn_update_check(false),
                SettingsAction::DownloadUpdate => self.spawn_update_download(),
                SettingsAction::OpenDownloadedInstaller => {
                    self.launch_verified_installer(ctx);
                }
            }
        }
    }

    pub(super) fn render_active_view(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        match self.active_view {
            ViewId::Monitor => self.render_monitor_view(ui),
            ViewId::Alpha => self.render_alpha_view(ui, ctx),
            ViewId::Heatmap => self.render_heatmap_view(ui, ctx),
            ViewId::GlobalMap => self.render_global_map_view(ui, ctx),
            ViewId::News => self.render_news_view(ui, ctx),
            ViewId::SystemLog => self.render_log_view(ui),
            ViewId::Settings => self.render_settings_view(ui, ctx),
            ViewId::Macro => self.render_macro_desk_view(ui),
            ViewId::Econ => self.render_econ_view(ui),
            ViewId::Research => self.render_research_view(ui),
        }
    }

    pub(super) fn render_macro_desk_view(&mut self, ui: &mut egui::Ui) {
        let offline_preview = self.auth.is_none() || self.offline_preview;
        let actions = render_macro_desk_view(
            ui,
            &mut self.macro_desk,
            MacroDeskInputs {
                theme: &self.theme,
                catalog: &self.symbols,
                ticks: &self.ticks,
                calendar: &self.monitor.calendar,
                us_liquidity: self.monitor.us_liquidity.as_ref(),
                us_liquidity_error: self.monitor.us_liquidity_error.as_deref(),
                treasury_row: self.monitor.treasury_row.as_ref(),
                fear_greed: self.monitor.fear_greed.as_ref(),
                fear_greed_error: self.monitor.fear_greed_error.as_deref(),
                offline_preview,
            },
        );

        for action in actions {
            match action {
                MacroDeskAction::OpenSymbolInAlpha(sym) => {
                    self.select_symbol(sym);
                    self.set_active_view(ViewId::Alpha);
                }
                MacroDeskAction::LoadBasketIntoAlphaQuad(syms) => {
                    if syms.is_empty() {
                        continue;
                    }
                    let tf = self.macro_desk.horizon.timeframe().to_string();
                    self.alpha_split.sync.sync_symbol = false;
                    self.select_symbol(syms[0].clone());
                    self.select_timeframe(tf.clone());
                    self.set_alpha_split_mode(SplitGridMode::Grid2x2);
                    let online_loading = self.auth.is_some() && !self.offline_preview;
                    let mut fetches = Vec::new();
                    for (slot, sym) in syms.iter().enumerate().skip(1).take(3) {
                        if let Some(req) = self.alpha_split.set_slot_symbol_and_tf(
                            slot,
                            Some(sym.clone()),
                            Some(tf.clone()),
                        ) {
                            self.alpha_split.hydrate_slot_from_cache(
                                slot,
                                self.core.db(),
                                online_loading,
                            );
                            fetches.push(req);
                        }
                    }
                    self.persist_alpha_split_prefs();
                    self.alpha_last_layout_fingerprint = self.current_alpha_layout_fingerprint();
                    self.spawn_split_fetches(fetches);
                    self.set_active_view(ViewId::Alpha);
                    self.set_cmd_hint(format!(
                        "Loaded {} basket into Alpha 2x2 ({})",
                        self.macro_desk.preset.label(),
                        self.macro_desk.horizon.label()
                    ));
                }
                MacroDeskAction::FetchSeries(reqs) => {
                    self.macro_desk
                        .hydrate_from_db(self.core.db(), &self.symbols);
                    if self.auth.is_some() && !self.offline_preview && !cfg!(test) {
                        for (sym, tf) in reqs {
                            self.spawn_candles_fetch_for(sym, tf);
                        }
                    }
                }
                MacroDeskAction::RefreshAll => {
                    self.monitor.poll_timers.mark_macro_stale();
                    self.spawn_macro_desk_fetches(true);
                    if self.auth.is_some() && !self.offline_preview && !cfg!(test) {
                        self.poll_f1_feeds();
                    }
                }
                MacroDeskAction::RefreshCalendar => {
                    self.monitor
                        .poll_timers
                        .mark_calendar_dispatched(Instant::now());
                    if self.auth.is_some() && !self.offline_preview && !cfg!(test) {
                        self.spawn_calendar_fetch();
                    }
                }
            }
        }
    }

    fn render_econ_view(&mut self, ui: &mut egui::Ui) {
        use crate::views::econ::{render_econ_intelligence_view, EconDeskAction};
        let offline_preview = self.auth.is_none() || self.offline_preview;
        if self.econ_desk.preview != offline_preview {
            self.econ_desk.preview = offline_preview;
            self.econ_desk.initialized = false;
        }
        for econ_act in render_econ_intelligence_view(ui, &self.theme, &mut self.econ_desk) {
            let econ = Arc::clone(self.core.econ());
            let scope = orca_core::econ_store::account_scope_for_email(
                self.auth.as_ref().and_then(|p| p.email.as_deref()),
            );
            let online = !offline_preview && !cfg!(test) && !self.econ_desk.offline_mode;
            let base = econ.base_url();
            self.econ_desk.backend_url = base.clone();
            match econ_act {
                EconDeskAction::RefreshFeeds => {
                    let request = econ.begin_feed_refresh();
                    let sink = self.core.event_sink();
                    self.core.spawn(async move {
                        econ.refresh_feeds(request, base, scope, online, sink).await;
                    });
                }
                EconDeskAction::LoadLocal {
                    dataset_id,
                    countries,
                    indicator,
                } => {
                    let request = econ.begin_series_request();
                    let sink = self.core.event_sink();
                    self.core.spawn(async move {
                        if let Ok(event) = econ.read_local_series(
                            &scope,
                            &dataset_id,
                            &countries,
                            (!indicator.is_empty()).then_some(indicator.as_str()),
                        ) {
                            sink.emit(CoreEvent::EconSeriesUpdated { request, event });
                        }
                        if online && econ.current_series_request(request) {
                            let event = econ
                                .sync_series(
                                    base, scope, dataset_id, countries, indicator, false, request,
                                )
                                .await;
                            sink.emit(CoreEvent::EconSeriesUpdated { request, event });
                        }
                    });
                }
                EconDeskAction::SyncRemote {
                    dataset_id,
                    countries,
                    indicator,
                    force_full,
                } => {
                    if online {
                        let sink = self.core.event_sink();
                        let request = econ.begin_series_request();
                        self.core.spawn(async move {
                            let event = econ
                                .sync_series(
                                    base, scope, dataset_id, countries, indicator, force_full,
                                    request,
                                )
                                .await;
                            sink.emit(CoreEvent::EconSeriesUpdated { request, event });
                        });
                    }
                }
                EconDeskAction::TogglePin { dataset_id, pinned } => {
                    let _ = econ.toggle_pin(&dataset_id, pinned);
                }
                EconDeskAction::SetOffline(off) => {
                    econ.set_offline(off);
                }
            }
        }
    }

    pub(super) fn render_research_view(&mut self, ui: &mut egui::Ui) {
        let actions = render_research_view(
            ui,
            &self.theme,
            &mut self.research_view,
            &self.symbols,
            self.research_enabled,
        );
        for action in actions {
            match action {
                ResearchAction::RunResearch { benchmark, symbols } => {
                    self.research_view.benchmark = benchmark;
                    self.spawn_research_run(symbols);
                }
                ResearchAction::OpenSymbol(sym) => {
                    self.select_symbol(sym);
                    self.set_active_view(ViewId::Alpha);
                }
            }
        }
    }

    pub(super) fn render_global_map_view(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        while let Ok((key, decoded)) = self.map_tile_rx.try_recv() {
            if let Some(img) = decoded {
                self.global_map.tile_cache.insert_decoded(ctx, key, img);
            } else {
                self.global_map.tile_cache.mark_failed(key);
            }
        }
        if let Some(action) = render_global_map_view(ui, &self.theme, &mut self.global_map) {
            match action {
                GlobalMapAction::RefreshAll => {
                    self.spawn_flights_fetch();
                    if self.auth.is_some() {
                        self.spawn_maritime_fetch();
                    } else {
                        self.global_map.ais_status = AisFeedStatus::Disabled;
                    }
                }
            }
        }
        if !cfg!(test) && !self.offline_preview {
            self.spawn_map_tile_fetches();
        }
    }

    pub(super) fn persist_news_locale(&self) {
        if let Ok(json) = serde_json::to_string(&self.settings_state.news_locale) {
            let _ = self.core.db().set_setting(NEWS_LOCALE_KEY, &json);
        }
    }

    pub(super) fn open_news_reader(&mut self, item: NewsWireItem) {
        if self.settings_state.detected_locale.is_none() && !self.settings_state.detecting_ip {
            self.spawn_detect_ip_locale(false);
        }
        let mut reader = NewsReaderState::new(item.clone());
        let needs_fetch = item.content.trim().chars().count() < 260
            && (item.url.trim().starts_with("https://") || item.url.trim().starts_with("http://"));
        if needs_fetch {
            reader.resolving = true;
            let article_id = item.id.clone();
            let url = item.url.trim().to_string();
            let events = self.core.event_sink();
            let cancel = self.core.cancel_flag();
            self.news_reader = Some(reader);
            self.core.spawn(async move {
                if cancel.load(Ordering::SeqCst) {
                    return;
                }
                let result = orca_core::news_reader::news_fetch_article(url).await;
                if !cancel.load(Ordering::SeqCst) {
                    events.emit(CoreEvent::NewsArticleFetched { article_id, result });
                }
            });
        } else {
            self.news_reader = Some(reader);
            if self.settings_state.news_locale.auto_translate {
                self.trigger_news_reader_translate(None);
            }
        }
    }

    pub(super) fn trigger_news_reader_translate(&mut self, target_lang_override: Option<String>) {
        let Some(reader) = self.news_reader.as_mut() else {
            return;
        };
        let target_lang = target_lang_override.unwrap_or_else(|| {
            effective_news_target_lang(
                &self.settings_state.news_locale.locale_pref,
                self.settings_state.detected_locale.as_ref(),
            )
        });
        if reader.translations.contains_key(&target_lang) {
            reader.active_target_lang = Some(target_lang);
            reader.show_translated = true;
            reader.translation_error = None;
            return;
        }
        reader.translating = true;
        reader.translation_error = None;
        let article_id = reader.article.id.clone();
        let title = reader.article.title.clone();
        let body = reader.paragraphs().join("\n\n");
        let events = self.core.event_sink();
        let cancel = self.core.cancel_flag();
        self.core.spawn(async move {
            if cancel.load(Ordering::SeqCst) {
                return;
            }
            let lang_for_title = target_lang.clone();
            let lang_for_body = target_lang.clone();
            let (title_res, body_res) = tokio::join!(
                orca_core::news_reader::news_translate_text(title, lang_for_title, None),
                orca_core::news_reader::news_translate_text(body, lang_for_body, None),
            );
            if !cancel.load(Ordering::SeqCst) {
                events.emit(CoreEvent::NewsArticleTranslated {
                    article_id,
                    target_lang,
                    title: title_res,
                    body: body_res,
                });
            }
        });
    }

    pub(super) fn render_heatmap_view(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        self.monitor.symbol_logos.poll_uploads(ctx);
        let actions = render_heatmap_view(
            ui,
            &self.theme,
            &mut self.heatmap_view,
            &self.monitor.watchlist_rows,
            &self.monitor.daily_cache,
            &self.ticks,
            &self.symbols,
            &self.active_symbol,
            &mut self.monitor.symbol_logos,
        );
        for action in actions {
            match action {
                HeatmapViewAction::SelectSymbol(sym) => {
                    let resolved = self.resolve_catalog_symbol(&sym);
                    self.select_symbol(resolved);
                    self.set_active_view(ViewId::Alpha);
                }
                HeatmapViewAction::FetchSymbolLogos(syms) => {
                    self.spawn_symbol_logo_fetches(syms);
                }
                HeatmapViewAction::EnqueueDailyChanges(syms) => {
                    self.enqueue_daily_change_symbols(syms);
                }
            }
        }
    }

    pub(super) fn render_news_view(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        self.monitor.news_thumbs.poll_uploads(ctx);
        self.monitor.social_media.poll_uploads(ctx);
        let actions = render_news_view(
            ui,
            &self.theme,
            &mut self.news_view,
            &self.settings_state,
            &self.monitor.news,
            &self.monitor.social_posts,
            &mut self.monitor.news_thumbs,
            &mut self.monitor.social_media,
            &self.active_symbol,
            self.monitor.news_syncing,
            self.monitor.social_syncing,
            self.monitor.social_error.as_deref(),
        );
        for action in actions {
            match action {
                NewsViewAction::Sync => {
                    let now = Instant::now();
                    self.monitor.news_syncing = true;
                    self.monitor.news_thumbs.clear_failed();
                    self.monitor.poll_timers.mark_news_dispatched(now);
                    self.spawn_news_fetch();

                    self.monitor.social_syncing = true;
                    self.monitor.social_media.clear_failed();
                    self.monitor.poll_timers.mark_social_dispatched(now);
                    self.spawn_social_posts_fetch();
                }
                NewsViewAction::SyncSocial => {
                    self.monitor.social_syncing = true;
                    self.monitor.social_media.clear_failed();
                    self.monitor
                        .poll_timers
                        .mark_social_dispatched(Instant::now());
                    self.spawn_social_posts_fetch();
                }
                NewsViewAction::OpenArticle(item) => self.open_news_reader(item),
                NewsViewAction::OpenExternalUrl(url) => self.open_external_url(&url),
                NewsViewAction::OpenMediaLightbox {
                    urls,
                    index,
                    author,
                    caption,
                    post_url,
                } => {
                    self.social_lightbox = Some(SocialLightboxState {
                        urls,
                        index,
                        author,
                        caption,
                        post_url,
                    });
                }
                NewsViewAction::FetchThumbnails(urls) => self.spawn_news_thumbnail_fetches(urls),
                NewsViewAction::FetchSocialMedia(urls) => self.spawn_social_media_fetches(urls),
                NewsViewAction::SelectSymbol(sym) => {
                    let resolved = self.resolve_catalog_symbol(&sym);
                    self.select_symbol(resolved);
                }
                NewsViewAction::ChangeLocalePref(code) => {
                    self.settings_state.news_locale.locale_pref = code;
                    self.persist_news_locale();
                }
                NewsViewAction::ToggleAutoTranslate(enabled) => {
                    self.settings_state.news_locale.auto_translate = enabled;
                    self.persist_news_locale();
                }
            }
        }
    }

    pub(super) fn render_news_reader_modal(&mut self, ctx: &egui::Context) {
        let actions = {
            let Some(reader) = self.news_reader.as_mut() else {
                return;
            };
            render_news_reader_modal(
                ctx,
                &self.theme,
                reader,
                &self.settings_state,
                &mut self.monitor.news_thumbs,
                Instant::now(),
            )
        };
        for action in actions {
            match action {
                NewsReaderAction::Close => {
                    self.news_reader = None;
                }
                NewsReaderAction::RequestTranslate { target_lang, .. } => {
                    self.trigger_news_reader_translate(Some(target_lang));
                }
                NewsReaderAction::ChangeLocalePref(code) => {
                    self.settings_state.news_locale.locale_pref = code;
                    self.persist_news_locale();
                    let keep_translated =
                        self.news_reader.as_ref().is_some_and(|r| r.show_translated);
                    if keep_translated {
                        self.trigger_news_reader_translate(None);
                    }
                }
                NewsReaderAction::ToggleAutoTranslate(enabled) => {
                    self.settings_state.news_locale.auto_translate = enabled;
                    self.persist_news_locale();
                    if enabled {
                        let should_tr = self
                            .news_reader
                            .as_ref()
                            .is_some_and(|r| !r.show_translated && !r.translating && !r.resolving);
                        if should_tr {
                            self.trigger_news_reader_translate(None);
                        }
                    }
                }
                NewsReaderAction::DetectIpLocale => {
                    self.spawn_detect_ip_locale(true);
                }
                NewsReaderAction::OpenExternalUrl(url) => self.open_external_url(&url),
                NewsReaderAction::SelectSymbol(sym) => {
                    self.news_reader = None;
                    if let CommandAction::SelectSymbol(resolved) =
                        parse_command_with_symbols(&sym, &self.symbols)
                    {
                        self.select_symbol(resolved);
                    } else {
                        self.select_symbol(sym);
                    }
                }
            }
        }
    }

    pub(super) fn play_click_sound(&self) {
        if self.settings_state.audio.enabled && self.settings_state.audio.clicks {
            orca_core::audio::play_sound(
                orca_core::audio::SynthSound::CommandClick,
                self.settings_state.audio.volume,
            );
        }
    }

    pub(super) fn play_tick_sound(&self, dir: i8) {
        if self.settings_state.audio.enabled && self.settings_state.audio.ticks && dir != 0 {
            let sound = if dir > 0 {
                orca_core::audio::SynthSound::TickUp
            } else {
                orca_core::audio::SynthSound::TickDown
            };
            orca_core::audio::play_sound(sound, self.settings_state.audio.volume);
        }
    }

    pub(super) fn play_order_fill_sound(&self) {
        if self.settings_state.audio.enabled && self.settings_state.audio.alerts {
            orca_core::audio::play_sound(
                orca_core::audio::SynthSound::OrderFill,
                self.settings_state.audio.volume,
            );
        }
    }

    pub(super) fn play_alert_sound(&self) {
        if self.settings_state.audio.enabled && self.settings_state.audio.alerts {
            orca_core::audio::play_sound(
                orca_core::audio::SynthSound::AlertChime,
                self.settings_state.audio.volume,
            );
        }
    }
}
