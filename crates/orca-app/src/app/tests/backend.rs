use super::*;

    #[test]
    fn theme_resolved_dark_surface_matches_clear_color() {
        let mut theme = OrcaTheme::default();
        assert_eq!(
            theme.bg().to_normalized_gamma_f32(),
            Color32::from_gray(0x0a).to_normalized_gamma_f32()
        );
        theme.set_dark_surface(DarkSurface::PitchBlack);
        assert_eq!(
            theme.bg().to_normalized_gamma_f32(),
            Color32::from_rgb(0x00, 0x00, 0x00).to_normalized_gamma_f32()
        );
        theme.set_preference(ThemePreference::Light);
        assert_eq!(theme.resolved(), ResolvedTheme::Light);
    }

    #[test]
    fn drain_backend_updates_connection_symbols_ticks_and_logs() {
        let (mut app, dir, _ctx) = test_app();
        app.core.emit(CoreEvent::RealtimeConnected(true));
        app.core.emit(CoreEvent::SymbolsLoaded(vec![
            "XAUUSD".to_string(),
            "BTCUSDT_PERP".to_string(),
        ]));
        app.core.ticks().push(MarketTick {
            s: "BTCUSDT_PERP".to_string(),
            p: 98_500.0,
            t: 1_700_000_000_000,
            v: 2.5,
            d: 1,
            chg24: Some(1.75),
            ..Default::default()
        });

        app.drain_backend();

        assert!(app.ws_connected);
        assert_eq!(app.symbols, vec!["XAUUSD", "BTCUSDT_PERP"]);
        assert_eq!(app.tick_msg_count, 1);
        assert_eq!(app.ticks.get("BTCUSDT_PERP").map(|t| t.p), Some(98_500.0));
        assert!(!app.log_lines.is_empty());

        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn execute_command_updates_view_symbol_tf_and_theme() {
        let (mut app, dir, ctx) = test_app();
        app.symbols = vec!["XAUUSD".to_string(), "FH_NAS100".to_string()];

        app.execute_command(&ctx, "MAP");
        assert_eq!(app.active_view, ViewId::GlobalMap);

        app.execute_command(&ctx, "gold");
        assert_eq!(app.active_symbol, "XAUUSD");

        app.execute_command(&ctx, "15m");
        assert_eq!(app.active_tf, "15");

        app.execute_command(&ctx, "light");
        assert_eq!(app.theme.resolved(), ResolvedTheme::Light);

        app.execute_command(&ctx, "pitchblack");
        app.execute_command(&ctx, "dark");
        assert_eq!(app.theme.dark_surface(), DarkSurface::PitchBlack);
        assert_eq!(app.theme.bg(), Color32::from_rgb(0x00, 0x00, 0x00));

        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn load_last_chart_restores_persisted_symbol_and_timeframe() {
        let dir = std::env::temp_dir().join(format!(
            "orca-last-chart-test-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let paths = AppPaths::from_data_dir(dir.clone());
        let ctx = egui::Context::default();
        let core = Arc::new(
            CoreServices::new(paths, Arc::new(|| {})).expect("CoreServices::new should succeed"),
        );
        core.db()
            .set_setting(LAST_CHART_KEY, r#"{"symbol":"XAUUSD","tf":"60"}"#)
            .expect("persist last chart");

        let app = OrcaApp::with_core(core, &ctx);
        assert_eq!(app.active_symbol, "XAUUSD");
        assert_eq!(app.active_tf, "60");

        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn drain_backend_candles_loaded_and_ticks_update_chart_panel() {
        let (mut app, dir, _ctx) = test_app();
        app.core.emit(CoreEvent::CandlesLoaded {
            symbol: "BTCUSDT_PERP".to_string(),
            timeframe: "5".to_string(),
            bars: vec![
                serde_json::json!({"time": 1_699_999_800, "open": 95_000.0, "high": 95_100.0, "low": 94_900.0, "close": 95_050.0, "volume": 10.0}),
                serde_json::json!({"time": 1_700_000_100, "open": 95_050.0, "high": 95_200.0, "low": 95_000.0, "close": 95_150.0, "volume": 12.0}),
            ],
            source: "PIA".to_string(),
        });
        // Stale event for another symbol should be ignored.
        app.core.emit(CoreEvent::CandlesLoaded {
            symbol: "XAUUSD".to_string(),
            timeframe: "5".to_string(),
            bars: vec![
                serde_json::json!({"time": 1_700_000_100, "open": 2_600.0, "high": 2_610.0, "low": 2_590.0, "close": 2_605.0}),
            ],
            source: "PIA".to_string(),
        });
        app.drain_backend();

        assert!(!app.chart_panel.is_sample_data());
        assert_eq!(app.chart_panel.bars().len(), 2);

        app.core.ticks().push(MarketTick {
            s: "BTCUSDT_PERP".to_string(),
            p: 95_325.0,
            t: 1_700_000_250_000,
            v: 3.0,
            d: 1,
            ..Default::default()
        });
        app.drain_backend();

        let last = app.chart_panel.bars().last().expect("last chart bar");
        assert_eq!(last.high, 95_325.0);
        assert_eq!(last.close, 95_325.0);
        assert_eq!(last.volume, 15.0);

        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn drain_backend_does_not_splice_live_ticks_onto_sample_bars() {
        let (mut app, dir, _ctx) = test_app();
        assert!(app.chart_panel.is_sample_data());
        let before_bars = app.chart_panel.bars().to_vec();
        let active_symbol = app.active_symbol.clone();
        let future_ts_ms = Utc::now().timestamp_millis() + 60_000;

        app.core.ticks().push(MarketTick {
            s: active_symbol.clone(),
            p: 199_999.5,
            t: future_ts_ms,
            v: 42.0,
            d: 1,
            ..Default::default()
        });
        app.drain_backend();

        assert!(app.chart_panel.is_sample_data());
        assert_eq!(app.tick_msg_count, 1);
        assert_eq!(app.ticks.get(&active_symbol).map(|t| t.p), Some(199_999.5));
        assert_eq!(app.chart_panel.bars(), before_bars.as_slice());

        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn trigger_sign_out_failure_keeps_realtime_running_and_preserves_auth_state() {
        let (mut app, dir, _ctx) = test_app();
        app.auth = Some(AuthProfile {
            name: Some("Tester".to_string()),
            email: Some("tester@example.com".to_string()),
            avatar_url: None,
        });
        app.auth_checked = true;
        app.realtime_started = true;
        app.ws_connected = true;
        app.core
            .block_on(
                app.core
                    .pia()
                    .start_realtime(vec!["BTCUSDT_PERP".to_string()]),
            )
            .expect("core runtime should be active")
            .expect("start_realtime");
        assert!(app.core.pia().is_realtime_running());

        app.trigger_sign_out_with(|| Err("keyring locked".to_string()));
        assert!(app.auth_busy);

        let deadline = Instant::now() + Duration::from_secs(2);
        while app.auth_busy {
            assert!(Instant::now() < deadline, "sign-out task timed out");
            std::thread::sleep(Duration::from_millis(5));
            app.drain_backend();
        }

        assert!(app.auth.is_some());
        assert!(app.realtime_started);
        assert!(app.core.pia().is_realtime_running());
        assert_eq!(
            app.runtime_error.as_deref(),
            Some("Sign-out failed: keyring locked")
        );

        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn trigger_sign_out_success_stops_realtime_and_clears_auth_state() {
        let (mut app, dir, _ctx) = test_app();
        app.auth = Some(AuthProfile {
            name: Some("Tester".to_string()),
            email: Some("tester@example.com".to_string()),
            avatar_url: None,
        });
        app.auth_checked = true;
        app.realtime_started = true;
        app.ws_connected = true;
        app.core
            .block_on(
                app.core
                    .pia()
                    .start_realtime(vec!["BTCUSDT_PERP".to_string()]),
            )
            .expect("core runtime should be active")
            .expect("start_realtime");
        assert!(app.core.pia().is_realtime_running());

        app.trigger_sign_out_with(|| Ok(()));
        let deadline = Instant::now() + Duration::from_secs(2);
        while app.auth_busy {
            assert!(Instant::now() < deadline, "sign-out task timed out");
            std::thread::sleep(Duration::from_millis(5));
            app.drain_backend();
        }

        assert!(app.auth.is_none());
        assert!(!app.realtime_started);
        assert!(!app.ws_connected);
        assert!(!app.core.pia().is_realtime_running());
        assert!(app.chart_panel.is_sample_data());

        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn drain_backend_populates_monitor_orderbook_news_calendar_liquidity_and_fear_greed() {
        let (mut app, dir, _ctx) = test_app();

        app.core.emit(CoreEvent::PricesLoaded(serde_json::json!({
            "items": [
                {
                    "symbol": "BTCUSDT_PERP",
                    "name": "Bitcoin Perp",
                    "category": "Crypto",
                    "price": 95_100.0,
                    "change_24h_pct": 2.4,
                    "received_at_ms": 1_700_000_000_000_i64
                }
            ]
        })));
        app.core.emit(CoreEvent::OrderbookLoaded {
            symbol: "BTCUSDT_PERP".to_string(),
            payload: serde_json::json!({
                "symbol": "BTCUSDT_PERP",
                "is_live": true,
                "bids": [[95_090.0, 2.0]],
                "asks": [[95_110.0, 3.0]]
            }),
        });
        app.core.emit(CoreEvent::NewsLoaded(serde_json::json!({
            "items": [
                {
                    "id": "news-1",
                    "title": "Bitcoin Liquidity Expands",
                    "source_name": "Reuters",
                    "published_at": 1_700_000_000
                }
            ]
        })));
        app.core.emit(CoreEvent::CalendarLoaded(serde_json::json!({
            "data": {
                "timezone": "UTC",
                "events": [
                    {
                        "id": "cal-1",
                        "title": "FOMC Rate Decision",
                        "country": "US",
                        "date": "2026-12-16",
                        "time": "19:00",
                        "impact": "high"
                    }
                ]
            }
        })));
        app.core
            .emit(CoreEvent::UsLiquidityLoaded(serde_json::json!({
                "provider": {
                    "score": 68,
                    "label": "Expanding",
                    "net_liquidity": 6.18,
                    "trend": 1.25,
                    "components": [
                        { "series": "WALCL", "unit": "T", "value": 7.05, "date": "2026-12-16" },
                        { "series": "WTREGEN", "unit": "T", "value": 0.72, "date": "2026-12-16" },
                        { "series": "RRPONTSYD", "unit": "T", "value": 0.15, "date": "2026-12-16" }
                    ]
                }
            })));
        app.core.emit(CoreEvent::FearGreedLoaded(serde_json::json!({
            "score": 71.0,
            "label": "Greed",
            "components": [
                { "name": "Momentum", "val": 75.0 }
            ]
        })));
        let mut quote = orca_core::treasury::TreasuryQuote::default();
        quote.last = 4.32;
        quote.pct = Some(0.55);
        quote.received_at = "2026-12-16T12:00:00Z".to_string();
        app.core.emit(CoreEvent::TreasuryLoaded(quote));

        app.drain_backend();

        assert_eq!(app.monitor.watchlist_rows.len(), 1);
        assert_eq!(app.monitor.watchlist_rows[0].symbol, "BTCUSDT_PERP");
        assert_eq!(
            app.monitor.orderbook.as_ref().map(|b| b.symbol.as_str()),
            Some("BTCUSDT_PERP")
        );
        assert_eq!(app.monitor.news.len(), 1);
        assert_eq!(app.monitor.news[0].id, "news-1");
        assert_eq!(app.monitor.calendar.len(), 1);
        assert_eq!(app.monitor.calendar[0].title, "FOMC Rate Decision");
        assert_eq!(
            app.monitor.us_liquidity.as_ref().and_then(|l| l.score),
            Some(68)
        );
        assert_eq!(
            app.monitor.fear_greed.as_ref().map(|fg| fg.label.as_str()),
            Some("Greed")
        );
        assert_eq!(
            app.monitor.treasury_row.as_ref().map(|r| r.symbol.as_str()),
            Some("US10Y")
        );

        app.monitor.live_tv.shutdown();
        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn daily_change_enriches_watchlist_rows_and_survives_price_refresh_and_ticks() {
        let (mut app, dir, _ctx) = test_app();

        // Snapshot without spark or change_24h_pct (matching live PIA /prices payload).
        app.core.emit(CoreEvent::PricesLoaded(serde_json::json!({
            "items": [
                {
                    "symbol": "BTCUSDT_PERP",
                    "name": "Bitcoin Perp",
                    "category": "Crypto",
                    "price": 105.0,
                    "received_at_ms": 1_700_000_000_000_i64
                }
            ]
        })));
        app.core.emit(CoreEvent::DailyChangeLoaded {
            symbol: "BTCUSDT_PERP".to_string(),
            baseline_close: Some(100.0),
            spark_closes: vec![98.0, 100.0, 102.0, 105.0],
            ok: true,
        });
        app.drain_backend();

        assert_eq!(app.monitor.watchlist_rows.len(), 1);
        let row = &app.monitor.watchlist_rows[0];
        assert_eq!(row.spark, vec![98.0, 100.0, 102.0, 105.0]);
        assert!((row.pct_24h.unwrap() - 5.0).abs() < 1e-9);

        // Subsequent PricesLoaded refresh without 24h/spark still preserves cached spark & 24h.
        app.core.emit(CoreEvent::PricesLoaded(serde_json::json!({
            "items": [
                {
                    "symbol": "BTCUSDT_PERP",
                    "name": "Bitcoin Perp",
                    "category": "Crypto",
                    "price": 110.0,
                    "received_at_ms": 1_700_000_030_000_i64
                }
            ]
        })));
        app.drain_backend();
        let row_after_refresh = &app.monitor.watchlist_rows[0];
        assert_eq!(row_after_refresh.spark, vec![98.0, 100.0, 102.0, 105.0]);
        assert!((row_after_refresh.pct_24h.unwrap() - 10.0).abs() < 1e-9);

        // Live tick without chg24 recomputes pct_24h from cached baseline.
        app.core.ticks().push(MarketTick {
            s: "BTCUSDT_PERP".to_string(),
            p: 112.0,
            t: 1_700_000_040_000,
            v: 1.0,
            d: 1,
            chg24: None,
            ..Default::default()
        });
        app.drain_backend();
        let row_after_tick = &app.monitor.watchlist_rows[0];
        assert!((row_after_tick.pct_24h.unwrap() - 12.0).abs() < 1e-9);

        app.monitor.live_tv.shutdown();
        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn media_runtime_ready_updates_live_tv_paths_and_logs() {
        let (mut app, dir, _ctx) = test_app();
        let bin_dir = dir.join("bin");
        std::fs::create_dir_all(&bin_dir).unwrap();
        let ffmpeg = bin_dir.join("ffmpeg.exe");
        let ffplay = bin_dir.join("ffplay.exe");
        let ytdlp = bin_dir.join("yt-dlp.exe");

        app.core.emit(CoreEvent::MediaRuntimeReady {
            ffmpeg: Some(ffmpeg),
            ffplay: Some(ffplay),
            ytdlp: Some(ytdlp),
            error: None,
        });
        app.drain_backend();
        assert!(app
            .log_lines
            .iter()
            .any(|line| line.contains("LiveTV media runtime ready")));

        app.core.emit(CoreEvent::MediaRuntimeReady {
            ffmpeg: None,
            ffplay: None,
            ytdlp: None,
            error: Some("offline".to_string()),
        });
        app.drain_backend();
        assert!(app
            .log_lines
            .iter()
            .any(|line| line.contains("Background media runtime setup partial: offline")));

        app.monitor.live_tv.shutdown();
        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]

    fn settings_view_renders_legacy_two_column_matrix_without_panic() {
        let (mut app, dir, ctx) = test_app();
        app.offline_preview = true;
        app.set_active_view(ViewId::Settings);
        for size in [egui::vec2(1280.0, 820.0), egui::vec2(900.0, 720.0)] {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            };
            ctx.run_ui(input, |ui| app.render_shell(ui, &ctx))
                .drop_without_applying_deltas();
        }
        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn news_view_and_reader_modal_fetch_translate_and_escape_work() {
        let (mut app, dir, ctx) = test_app();
        app.offline_preview = true;
        app.monitor.news.push(NewsWireItem {
            id: "n-1".to_string(),
            title: "Bitcoin ETFs see strong institutional inflow".to_string(),
            source: "Reuters".to_string(),
            url: "https://example.com/btc-etf".to_string(),
            media_url: None,
            published_at: Some(1_700_000_000),
            impact: Some("High".to_string()),
            sentiment: Some("Bullish".to_string()),
            summary: "Institutional demand expanded during US hours.".to_string(),
            content: String::new(),
            symbols: vec!["BTCUSDT_PERP".to_string()],
            category: Some("Crypto".to_string()),
        });
        app.set_active_view(ViewId::News);

        let item = app.monitor.news[0].clone();
        app.open_news_reader(item);
        assert!(app.news_reader.as_ref().is_some_and(|r| r.resolving));

        app.core.emit(CoreEvent::NewsArticleFetched {
            article_id: "n-1".to_string(),
            result: Ok(orca_core::news_reader::FetchedArticle {
                ok: true,
                blocked: false,
                reason: None,
                title: None,
                content: Some(
                    "First full paragraph from publisher wire.\n\nSecond detailed paragraph."
                        .to_string(),
                ),
                description: None,
            }),
        });
        app.core.emit(CoreEvent::NewsArticleTranslated {
            article_id: "n-1".to_string(),
            target_lang: "id".to_string(),
            title: Ok(orca_core::news_reader::TranslateResponse {
                translated_text: "ETF Bitcoin mencatat arus masuk institusional kuat".to_string(),
                detected_source_lang: Some("en".to_string()),
                target_lang: "id".to_string(),
                provider: "google".to_string(),
            }),
            body: Ok(orca_core::news_reader::TranslateResponse {
                translated_text: "Paragraf penuh pertama.\n\nParagraf detail kedua.".to_string(),
                detected_source_lang: Some("en".to_string()),
                target_lang: "id".to_string(),
                provider: "google".to_string(),
            }),
        });
        app.drain_backend();

        let reader = app.news_reader.as_ref().expect("reader stays open");
        assert!(!reader.resolving);
        assert!(reader.show_translated);
        assert_eq!(reader.paragraphs().len(), 2);
        assert_eq!(
            reader.active_translation().map(|t| t.paragraphs.len()),
            Some(2)
        );

        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 820.0),
            )),
            ..Default::default()
        };
        ctx.run_ui(input, |ui| app.render_shell(ui, &ctx))
            .drop_without_applying_deltas();

        // Escape closes News Reader modal cleanly
        let esc_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 820.0),
            )),
            events: vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        ctx.run_ui(esc_input, |ui| {
            app.handle_global_shortcuts(&ctx);
            app.render_shell(ui, &ctx);
        })
        .drop_without_applying_deltas();
        assert!(app.news_reader.is_none());

        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn social_posts_event_populates_news_view_and_alpha_sidebar() {
        let (mut app, dir, ctx) = test_app();
        app.offline_preview = true;
        app.core.emit(CoreEvent::SocialPostsLoaded(serde_json::json!({
            "items": [
                {
                    "id": "p-1",
                    "platform": "x",
                    "author_display_name": "Watcher",
                    "author_username": "WatcherGuru",
                    "text": "BTC liquidity expanding",
                    "url": "https://x.com/WatcherGuru/status/1",
                    "media_urls": ["https://pbs.twimg.com/media/sample_btc.png"],
                    "created_at": 1_700_000_000
                },
                {
                    "id": "p-2",
                    "platform": "reddit",
                    "text": "ignored"
                }
            ]
        })));
        app.drain_backend();
        assert_eq!(app.monitor.social_posts.len(), 1);
        assert_eq!(app.monitor.social_posts[0].author_username, "WatcherGuru");
        assert_eq!(
            app.monitor.social_posts[0].media_urls,
            vec!["https://pbs.twimg.com/media/sample_btc.png".to_string()]
        );

        app.set_active_view(ViewId::News);
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 820.0),
            )),
            ..Default::default()
        };
        ctx.run_ui(input, |ui| app.render_shell(ui, &ctx))
            .drop_without_applying_deltas();
        assert!(app
            .monitor
            .social_media
            .is_in_flight("https://pbs.twimg.com/media/sample_btc.png"));

        let tex_img = egui::ColorImage::new([640, 320], vec![egui::Color32::LIGHT_GREEN; 640 * 320]);
        app.monitor
            .social_media
            .sender()
            .send((
                "https://pbs.twimg.com/media/sample_btc.png".to_string(),
                Ok(tex_img),
            ))
            .unwrap();

        app.set_active_view(ViewId::Alpha);
        app.alpha_sidebar = Some(SidebarTab::News);
        app.alpha_news_show_social = true;
        let alpha_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 820.0),
            )),
            ..Default::default()
        };
        let alpha_out = ctx.run_ui(alpha_input, |ui| app.render_shell(ui, &ctx));
        let alpha_shapes = format!("{:?}", alpha_out.shapes);
        alpha_out.drop_without_applying_deltas();
        assert!(alpha_shapes.contains("texture_id"));

        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn heatmap_view_renders_in_shell_and_symbol_resolution_navigates_to_alpha() {
        let (mut app, dir, ctx) = test_app();
        app.offline_preview = true;
        app.set_active_view(ViewId::Heatmap);

        for size in [egui::vec2(1280.0, 820.0), egui::vec2(900.0, 720.0)] {
            let mut shapes_dbg = String::new();
            for _ in 0..2 {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    ..Default::default()
                };
                let out = ctx.run_ui(input, |ui| app.render_shell(ui, &ctx));
                shapes_dbg = format!("{:?}", out.shapes);
                out.drop_without_applying_deltas();
            }
            assert!(shapes_dbg.contains("MARKET HEATMAP"));
            assert!(!shapes_dbg.contains("GLOBAL MARKET HEATMAP (M4)"));
        }

        let resolved = app.resolve_catalog_symbol("BTCUSDT");
        assert_eq!(resolved, "BTCUSDT_PERP");
        app.select_symbol(resolved);
        app.set_active_view(ViewId::Alpha);
        assert_eq!(app.active_symbol, "BTCUSDT_PERP");
        assert_eq!(app.active_view, ViewId::Alpha);

        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn global_map_view_renders_in_shell_and_receives_maritime_and_flight_events() {
        let (mut app, dir, ctx) = test_app();
        app.offline_preview = true;
        app.core.emit(CoreEvent::MaritimeLoaded(Ok(serde_json::json!({
            "version": 1,
            "source": "AIS Stream",
            "status": "connected",
            "generated_at_ms": 1_700_000_000_000_i64,
            "stale_after_ms": 300_000_i64,
            "expires_after_ms": 600_000_i64,
            "coverage": [[-180.0, -85.0, 180.0, 85.0]],
            "vessels": [{
                "mmsi": 525001234,
                "lat": 1.25,
                "lon": 103.8,
                "position_at_ms": 1_699_999_990_000_i64,
                "position_time_source": "provider",
                "name": "ORCA VESSEL",
                "sog": 12.5,
                "type_code": 70
            }]
        }))));
        app.core.emit(CoreEvent::FlightsLoaded(Ok(serde_json::json!({
            "flights": [{
                "icao24": "8a04c1",
                "callsign": "GIA820",
                "country": "B773",
                "lon": 104.5,
                "lat": 1.8,
                "altitudeM": 9753.0,
                "velocityKnots": 430.0,
                "heading": 340.0,
                "onGround": false
            }]
        }))));
        app.drain_backend();

        assert_eq!(app.global_map.ais_status, AisFeedStatus::Polling);
        assert_eq!(app.global_map.flights.len(), 1);
        assert_eq!(app.global_map.filtered_vessels().len(), 1);

        app.set_active_view(ViewId::GlobalMap);
        for size in [egui::vec2(1280.0, 820.0), egui::vec2(900.0, 720.0)] {
            let mut shapes_dbg = String::new();
            for _ in 0..2 {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    ..Default::default()
                };
                let out = ctx.run_ui(input, |ui| app.render_shell(ui, &ctx));
                shapes_dbg = format!("{:?}", out.shapes);
                out.drop_without_applying_deltas();
            }
            assert!(shapes_dbg.contains("GLOBAL GEOPOLITICAL & LOGISTICS RADAR"));
            assert!(!shapes_dbg.contains("UNIFIED GLOBAL GEOINT MAP (M4)"));
        }

        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]

    fn research_view_renders_in_shell_and_decodes_events() {
        let (mut app, dir, ctx) = test_app();
        app.offline_preview = true;
        app.research_enabled = true;
        app.set_active_view(ViewId::Research);

        app.research_view.last_request_key = Some("r-test".to_owned());
        app.core.emit(CoreEvent::ResearchLoaded {
            request_key: "r-test".to_owned(),
            result: Ok(serde_json::json!({
                "kind": "research",
                "source": "PIA",
                "asOfMs": 1_700_000_000_000_u64,
                "benchmark": "BTCUSDT_PERP",
                "windowDays": 30,
                "benchmarkSamples": 21,
                "benchmarkReturnPct": 4.2,
                "scan": [{
                    "symbol": "SOLUSDT_PERP",
                    "samples": 21,
                    "coverage": "available",
                    "returnPct": 11.5,
                    "relativeVolume": 1.8,
                    "breakout": true
                }],
                "strength": [{
                    "symbol": "SOLUSDT_PERP",
                    "samples": 21,
                    "matchedCloses": 21,
                    "returnPct": 11.5,
                    "excessPctPoints": 7.3,
                    "reason": "Comparable"
                }],
                "pairs": [{
                    "left": "BTCUSDT_PERP",
                    "right": "SOLUSDT_PERP",
                    "correlation": 0.78,
                    "samples": 20,
                    "windowDays": 30
                }]
            })),
        });
        app.drain_backend();
        assert!(app.research_view.report.is_some());

        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1080.0, 680.0))),
            ..Default::default()
        };
        let out = ctx.run_ui(input, |ui| app.render_shell(ui, &ctx));
        let shapes_dbg = format!("{:?}", out.shapes);
        out.drop_without_applying_deltas();
        assert!(shapes_dbg.contains("PRIVATE RESEARCH & RELATIVE STRENGTH"));
        assert!(!shapes_dbg.contains("PRIVATE RESEARCH WORKSPACE (M5)"));

        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn instrument_inspector_drawer_toggles_and_renders_cleanly() {
        let (mut app, dir, ctx) = test_app();
        app.offline_preview = true;
        app.active_symbol = "BTCUSDT_PERP".to_owned();
        app.execute_command(&ctx, "inspect");
        assert!(app.show_inspector);

        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 720.0))),
            ..Default::default()
        };
        let out = ctx.run_ui(input, |ui| app.render_shell(ui, &ctx));
        let shapes_dbg = format!("{:?}", out.shapes);
        out.drop_without_applying_deltas();
        assert!(shapes_dbg.contains("LIVE QUOTE"));
        assert!(shapes_dbg.contains("INSTRUMENT PROFILE"));

        app.execute_command(&ctx, "inspect");
        assert!(!app.show_inspector);

        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn updater_events_and_sentinel_risk_drive_ui_state() {
        let (mut app, dir, ctx) = test_app();
        app.offline_preview = true;
        app.active_symbol = "BTCUSDT_PERP".to_owned();
        app.alpha_ai.sentinel_config.min_score = 40;
        app.alpha_ai.committee_mode = true;
        app.run_sentinel_scan(true);
        assert!(app.alpha_ai.latest_risk.is_some());

        app.core.emit(CoreEvent::UpdateChecked {
            silent: false,
            result: Ok(UpdateCheckResult::Available(UpdateInfo {
                version: "9.9.9".to_owned(),
                notes: "- Native updater banner\n- Signed NSIS package".to_owned(),
                pub_date: None,
                download_url: "https://github.com/wignn/orca/releases/download/v9.9.9/orca.exe".to_owned(),
                signature: "sig".to_owned(),
            })),
        });
        app.drain_backend();
        assert_eq!(
            app.settings_state.updater.status,
            UpdaterStatus::Available
        );
        assert_eq!(
            app.settings_state.updater.available_version.as_deref(),
            Some("9.9.9")
        );

        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 720.0))),
            ..Default::default()
        };
        let out = ctx.run_ui(input, |ui| app.render_shell(ui, &ctx));
        let shapes_dbg = format!("{:?}", out.shapes);
        out.drop_without_applying_deltas();
        assert!(shapes_dbg.contains("ORCA UPDATE v9.9.9"));
        assert!(shapes_dbg.contains("DOWNLOAD & VERIFY"));

        app.core.emit(CoreEvent::UpdateDownloadProgress {
            downloaded: 5_242_880,
            total: Some(10_485_760),
        });
        app.drain_backend();
        assert_eq!(
            app.settings_state.updater.status,
            UpdaterStatus::Downloading
        );
        assert_eq!(app.settings_state.updater.downloaded_bytes, 5_242_880);
        let prog_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 720.0),
            )),
            ..Default::default()
        };
        let prog_out = ctx.run_ui(prog_input, |ui| app.render_shell(ui, &ctx));
        let prog_shapes = format!("{:?}", prog_out.shapes);
        prog_out.drop_without_applying_deltas();
        assert!(prog_shapes.contains("50%"));

        let fake_pkg = dir.join("orca-setup.exe");
        app.core.emit(CoreEvent::UpdateDownloadFinished(Ok(fake_pkg.clone())));
        app.drain_backend();
        assert_eq!(
            app.settings_state.updater.status,
            UpdaterStatus::ReadyToInstall
        );
        assert_eq!(
            app.settings_state.updater.downloaded_path.as_deref(),
            Some(fake_pkg.as_path())
        );
        let ready_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 720.0),
            )),
            ..Default::default()
        };
        let ready_out = ctx.run_ui(ready_input, |ui| app.render_shell(ui, &ctx));
        let ready_shapes = format!("{:?}", ready_out.shapes);
        ready_out.drop_without_applying_deltas();
        assert!(ready_shapes.contains("INSTALL & RESTART"));

        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn signed_out_renders_discord_style_login_only_window_without_terminal_chrome() {
        let (mut app, dir, ctx) = test_app();
        app.auth = None;
        app.offline_preview = false;
        app.auth_checked = true;
        assert!(app.is_login_only_mode());

        // Renders cleanly inside the compact standalone LOGIN_WINDOW_SIZE (960x540) in idle state.
        let login_size = egui::vec2(LOGIN_WINDOW_SIZE[0], LOGIN_WINDOW_SIZE[1]);
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, login_size)),
            ..Default::default()
        };
        let out = ctx.run_ui(input, |ui| {
            app.handle_global_shortcuts(&ctx);
            app.render_shell(ui, &ctx);
        });
        let shapes_dbg = format!("{:?}", out.shapes);
        let tex_id = app
            .login_bg_tex
            .as_ref()
            .expect("login_bg_tex should load")
            .id();
        let tex_needle = format!("{tex_id:?}");
        let wallpaper_idx = out
            .shapes
            .iter()
            .position(|s| format!("{s:?}").contains(&tex_needle))
            .expect("wallpaper texture shape missing");
        let title_idx = out
            .shapes
            .iter()
            .position(|s| format!("{s:?}").contains("ORCA Enterprise"))
            .expect("brand title shape missing");
        let cta_idx = out
            .shapes
            .iter()
            .position(|s| format!("{s:?}").contains("Continue with Google"))
            .expect("CTA button shape missing");
        assert!(
            wallpaper_idx < title_idx && wallpaper_idx < cta_idx,
            "wallpaper (idx {wallpaper_idx}) must draw before title ({title_idx}) and cta ({cta_idx})"
        );
        out.drop_without_applying_deltas();
        assert_eq!(app.window_login_mode, Some(true));
        assert!(app.login_bg_tex.is_some());
        assert!(shapes_dbg.contains("ORCA Enterprise"));
        assert!(shapes_dbg.contains("Sign in to continue"));
        assert!(shapes_dbg.contains("Continue with Google"));
        assert!(!shapes_dbg.contains("Continue offline"));
        assert!(!shapes_dbg.contains("AUTHENTICATION"));
        assert!(!shapes_dbg.contains("READY"));
        assert!(!shapes_dbg.contains("ENTERPRISE · SIGN IN"));
        assert!(!shapes_dbg.contains("HEATMAP"));
        assert!(!shapes_dbg.contains("WS GATEWAY"));

        // Busy + inline error state also renders inside 960x540 with clear cancel link.
        app.auth_busy = true;
        app.auth_error = Some("Browser closed before callback".to_string());
        let busy_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, login_size)),
            ..Default::default()
        };
        let busy_out = ctx.run_ui(busy_input, |ui| {
            app.render_shell(ui, &ctx);
        });
        let busy_dbg = format!("{:?}", busy_out.shapes);
        busy_out.drop_without_applying_deltas();
        assert!(busy_dbg.contains("Waiting for browser…"));
        assert!(busy_dbg.contains("Cancel"));
        assert!(busy_dbg.contains("Browser closed before callback"));
        app.auth_busy = false;
        app.auth_error = None;

        // Function-key terminal navigation must remain blocked in login-only mode.
        let initial_view = app.active_view;
        let f2_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, login_size)),
            events: vec![egui::Event::Key {
                key: Key::F2,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        ctx.run_ui(f2_input, |ui| {
            app.handle_global_shortcuts(&ctx);
            app.render_shell(ui, &ctx);
        })
        .drop_without_applying_deltas();
        assert_eq!(app.active_view, initial_view);
        assert!(!app.show_auth_modal);

        // Switching to offline preview transitions window_login_mode -> Some(false) and drops login wallpaper.
        app.offline_preview = true;
        let preview_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 720.0),
            )),
            ..Default::default()
        };
        ctx.run_ui(preview_input, |ui| {
            app.render_shell(ui, &ctx);
        })
        .drop_without_applying_deltas();
        assert_eq!(app.window_login_mode, Some(false));
        assert!(app.login_bg_tex.is_none());

        app.offline_preview = false;
        let back_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, login_size)),
            ..Default::default()
        };
        ctx.run_ui(back_input, |ui| {
            app.render_shell(ui, &ctx);
        })
        .drop_without_applying_deltas();
        assert_eq!(app.window_login_mode, Some(true));

        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn symbol_search_dialog_opens_filters_and_closes_cleanly() {
        use egui_charts::model::SymbolType;

        let (mut app, dir, ctx) = test_app();
        app.offline_preview = true;
        app.auth_checked = true;
        app.core.emit(CoreEvent::SymbolsLoaded(vec![
            "AAPL".to_string(),
            "EURUSD".to_string(),
            "BTCUSDT_PERP".to_string(),
            "XAUUSD".to_string(),
            "FH_NAS100".to_string(),
            "US10Y".to_string(),
        ]));
        app.drain_backend();

        assert_eq!(app.symbol_instruments[0].symbol, "BTCUSDT_PERP");
        for kind in [
            SymbolType::Crypto,
            SymbolType::Forex,
            SymbolType::Index,
            SymbolType::Commodity,
            SymbolType::Bond,
            SymbolType::Stock,
        ] {
            assert!(
                app.symbol_instruments
                    .iter()
                    .any(|inst| inst.symbol_type == Some(kind)),
                "missing classified SymbolType {kind:?}"
            );
        }

        // First frame ensures Monitor chart initializes egui-charts icon loader.
        let warmup = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 720.0),
            )),
            ..Default::default()
        };
        ctx.run_ui(warmup, |ui| app.render_shell(ui, &ctx))
            .drop_without_applying_deltas();

        app.open_symbol_search();
        assert!(app.symbol_search.is_open());

        // Settle egui::Modal's first-frame invisible centering sizing pass.
        let settle = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 720.0),
            )),
            ..Default::default()
        };
        ctx.run_ui(settle, |ui| app.render_shell(ui, &ctx))
            .drop_without_applying_deltas();

        for size in [egui::vec2(1280.0, 720.0), egui::vec2(1080.0, 680.0)] {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            };
            let out = ctx.run_ui(input, |ui| app.render_shell(ui, &ctx));
            let shapes_dbg = format!("{:?}", out.shapes);
            let has_logo_rect = out.shapes.iter().any(|clipped| {
                matches!(
                    &clipped.shape,
                    egui::Shape::Rect(rect)
                        if matches!(rect.fill_texture_id(), egui::TextureId::Managed(id) if id > 0)
                )
            });
            out.drop_without_applying_deltas();
            assert!(app.symbol_search.is_open());
            assert!(shapes_dbg.contains("Navigate"));
            assert!(shapes_dbg.contains("BTCUSDT_PERP"));
            assert!(
                has_logo_rect,
                "expected SymbolSearchDialog rows to render real logo textures"
            );
        }

        let esc_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 720.0),
            )),
            events: vec![egui::Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        ctx.run_ui(esc_input, |ui| {
            app.handle_global_shortcuts(&ctx);
            app.render_shell(ui, &ctx);
        })
        .drop_without_applying_deltas();
        assert!(!app.symbol_search.is_open());

        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn signed_in_account_modal_renders_centered_and_closes_on_escape() {
        let (mut app, dir, ctx) = test_app();
        app.auth = Some(AuthProfile {
            name: Some("Othinus".to_string()),
            email: Some("othinus@example.com".to_string()),
            avatar_url: None,
        });
        app.auth_checked = true;
        app.show_auth_modal = true;
        assert!(!app.is_login_only_mode());

        for size in [egui::vec2(1280.0, 720.0), egui::vec2(1080.0, 680.0)] {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            };
            let out = ctx.run_ui(input, |ui| {
                app.handle_global_shortcuts(&ctx);
                app.render_shell(ui, &ctx);
            });
            let shapes_dbg = format!("{:?}", out.shapes);
            out.drop_without_applying_deltas();
            assert!(app.show_auth_modal);
            assert!(shapes_dbg.contains("Othinus"));
            assert!(shapes_dbg.contains("othinus@example.com"));
            assert!(shapes_dbg.contains("Feed standby"));
            assert!(shapes_dbg.contains("Settings"));
            assert!(shapes_dbg.contains("Sign Out"));
            assert!(!shapes_dbg.contains("OS KEYRING"));
            assert!(!shapes_dbg.contains("ORCA ACCOUNT"));
        }

        let esc_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 720.0),
            )),
            events: vec![egui::Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        ctx.run_ui(esc_input, |ui| {
            app.handle_global_shortcuts(&ctx);
            app.render_shell(ui, &ctx);
        })
        .drop_without_applying_deltas();
        assert!(!app.show_auth_modal);

        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn laptop_shortcuts_and_recent_symbols_persist_to_sqlite() {
        let (mut app, dir, ctx) = test_app();
        app.auth = Some(AuthProfile {
            name: Some("Tester".to_string()),
            email: Some("tester@example.com".to_string()),
            avatar_url: None,
        });
        app.auth_checked = true;

        for (key, expected_view) in [
            (Key::Num2, ViewId::Alpha),
            (Key::Num4, ViewId::GlobalMap),
            (Key::Num8, ViewId::Econ),
            (Key::Num9, ViewId::Settings),
            (Key::Comma, ViewId::Settings),
            (Key::Num1, ViewId::Monitor),
        ] {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1080.0, 680.0),
                )),
                events: vec![
                    egui::Event::ModifiersChanged(egui::Modifiers::COMMAND),
                    egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::COMMAND,
                    },
                ],
                ..Default::default()
            };
            ctx.run_ui(input, |ui| {
                app.handle_global_shortcuts(&ctx);
                app.render_shell(ui, &ctx);
            })
            .drop_without_applying_deltas();
            assert_eq!(app.active_view, expected_view);

            let release = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1080.0, 680.0),
                )),
                events: vec![
                    egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed: false,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                    egui::Event::ModifiersChanged(egui::Modifiers::NONE),
                ],
                ..Default::default()
            };
            ctx.run_ui(release, |ui| app.render_shell(ui, &ctx))
                .drop_without_applying_deltas();
        }

        app.select_symbol("ETHUSDT_PERP".to_string());
        app.select_symbol("XAUUSD".to_string());
        assert_eq!(app.recent_symbols[0], "XAUUSD");
        assert_eq!(app.recent_symbols[1], "ETHUSDT_PERP");

        app.core.shutdown();
        drop(app);

        let paths2 = AppPaths::from_data_dir(dir.clone());
        let ctx2 = egui::Context::default();
        let ctx2_repaint = ctx2.clone();
        let core2 = Arc::new(
            CoreServices::new(paths2, Arc::new(move || ctx2_repaint.request_repaint()))
                .expect("CoreServices::new should reopen test directory"),
        );
        let app2 = OrcaApp::with_core(core2, &ctx2);
        assert_eq!(app2.recent_symbols[0], "XAUUSD");
        assert_eq!(app2.recent_symbols[1], "ETHUSDT_PERP");

        app2.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn help_modal_and_social_lightbox_render_centered_and_close_on_escape() {
        let (mut app, dir, ctx) = test_app();
        app.auth = Some(AuthProfile {
            name: Some("Tester".to_string()),
            email: Some("tester@example.com".to_string()),
            avatar_url: None,
        });
        app.auth_checked = true;
        app.show_help_modal = true;

        let help_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1080.0, 680.0),
            )),
            ..Default::default()
        };
        let help_out = ctx.run_ui(help_input, |ui| {
            app.handle_global_shortcuts(&ctx);
            app.render_shell(ui, &ctx);
        });
        let help_shapes = format!("{:?}", help_out.shapes);
        help_out.drop_without_applying_deltas();
        assert!(help_shapes.contains("Shortcuts & Commands"));
        assert!(help_shapes.contains("Ctrl+K"));

        let esc_help = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1080.0, 680.0),
            )),
            events: vec![egui::Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        ctx.run_ui(esc_help, |ui| {
            app.handle_global_shortcuts(&ctx);
            app.render_shell(ui, &ctx);
        })
        .drop_without_applying_deltas();
        assert!(!app.show_help_modal);

        app.social_lightbox = Some(SocialLightboxState {
            urls: vec![
                "https://example.com/a.jpg".to_string(),
                "https://example.com/b.jpg".to_string(),
            ],
            index: 0,
            author: "Analyst (@macro)".to_string(),
            caption: "Liquidity sweep".to_string(),
            post_url: Some("https://x.com/macro/status/1".to_string()),
        });

        let lb_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1080.0, 680.0),
            )),
            ..Default::default()
        };
        ctx.run_ui(lb_input.clone(), |ui| {
            app.handle_global_shortcuts(&ctx);
            app.render_shell(ui, &ctx);
        })
        .drop_without_applying_deltas();
        let lb_out = ctx.run_ui(lb_input, |ui| {
            app.handle_global_shortcuts(&ctx);
            app.render_shell(ui, &ctx);
        });
        let lb_shapes = format!("{:?}", lb_out.shapes);
        lb_out.drop_without_applying_deltas();
        assert!(lb_shapes.contains("Analyst (@macro)"));
        assert!(lb_shapes.contains("1 / 2"));
        assert!(lb_shapes.contains("Open"));

        let right_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1080.0, 680.0),
            )),
            events: vec![egui::Event::Key {
                key: Key::ArrowRight,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        ctx.run_ui(right_input, |ui| {
            app.handle_global_shortcuts(&ctx);
            app.render_shell(ui, &ctx);
        })
        .drop_without_applying_deltas();
        assert_eq!(app.social_lightbox.as_ref().map(|lb| lb.index), Some(1));

        let esc_lb = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1080.0, 680.0),
            )),
            events: vec![egui::Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        ctx.run_ui(esc_lb, |ui| {
            app.handle_global_shortcuts(&ctx);
            app.render_shell(ui, &ctx);
        })
        .drop_without_applying_deltas();
        assert!(app.social_lightbox.is_none());

        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn light_mode_renders_all_primary_views_at_compact_viewport() {
        let (mut app, dir, ctx) = test_app();
        app.auth = Some(AuthProfile {
            name: Some("Tester".to_string()),
            email: Some("tester@example.com".to_string()),
            avatar_url: None,
        });
        app.auth_checked = true;
        app.theme.set_preference(ThemePreference::Light);
        sync_theme_to_egui(&ctx, &app.theme);
        app.chart_panel.set_theme(&app.theme);

        for view in [
            ViewId::Monitor,
            ViewId::Alpha,
            ViewId::Heatmap,
            ViewId::GlobalMap,
            ViewId::News,
            ViewId::Settings,
            ViewId::Macro,
        ] {
            app.active_view = view;
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1080.0, 680.0),
                )),
                ..Default::default()
            };
            let out = ctx.run_ui(input, |ui| app.render_shell(ui, &ctx));
            assert!(
                !out.shapes.is_empty(),
                "expected non-empty rendered shapes for {view:?} in light mode"
            );
            out.drop_without_applying_deltas();
        }

        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn startup_update_gate_auto_downloads_on_available_and_clears_on_up_to_date_or_skip() {
        let (mut app, dir, ctx) = test_app();
        app.auth = Some(AuthProfile {
            name: Some("Tester".to_string()),
            email: Some("tester@example.com".to_string()),
            avatar_url: None,
        });
        app.auth_checked = true;
        app.offline_preview = false;
        app.startup_update_gate = StartupUpdateGate::Checking {
            started_at: Instant::now(),
        };
        app.settings_state.updater.status = UpdaterStatus::Checking;
        assert!(app.is_startup_update_splash_active());
        assert!(app.is_compact_window_mode());

        // Renders startup update splash over login-bg.jpg without terminal bars, and F2 stays blocked.
        let compact = egui::vec2(LOGIN_WINDOW_SIZE[0], LOGIN_WINDOW_SIZE[1]);
        let initial_view = app.active_view;
        let out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, compact)),
                events: vec![egui::Event::Key {
                    key: Key::F2,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ui| {
                app.handle_global_shortcuts(&ctx);
                app.render_shell(ui, &ctx);
            },
        );
        let dbg = format!("{:?}", out.shapes);
        out.drop_without_applying_deltas();
        assert_eq!(app.active_view, initial_view);
        assert!(app.login_bg_tex.is_some());
        assert!(dbg.contains("Checking for updates"));
        assert!(!dbg.contains("WS GATEWAY"));

        // Available update immediately enters Updating and triggers download.
        app.core.emit(CoreEvent::UpdateChecked {
            silent: true,
            result: Ok(UpdateCheckResult::Available(UpdateInfo {
                version: "9.9.9".to_owned(),
                notes: "Release note".to_owned(),
                pub_date: None,
                download_url: "invalid://no-host/orca-setup.exe".to_owned(),
                signature: "sig".to_owned(),
            })),
        });
        app.drain_backend();
        assert_eq!(app.startup_update_gate, StartupUpdateGate::Updating);
        assert_eq!(app.settings_state.updater.status, UpdaterStatus::Downloading);
        assert!(app.is_startup_update_splash_active());

        // UpToDate clears the startup gate and exits compact splash mode for signed-in users.
        app.core.emit(CoreEvent::UpdateChecked {
            silent: true,
            result: Ok(UpdateCheckResult::UpToDate {
                current_version: "3.0.4".to_owned(),
                latest_version: Some("3.0.4".to_owned()),
            }),
        });
        app.drain_backend();
        assert_eq!(app.startup_update_gate, StartupUpdateGate::Done);
        assert!(!app.is_startup_update_splash_active());
        assert!(!app.is_compact_window_mode());

        // Timed-out initial check also clears startup gate automatically.
        app.startup_update_gate = StartupUpdateGate::Checking {
            started_at: Instant::now() - Duration::from_secs(10),
        };
        app.drain_backend();
        assert_eq!(app.startup_update_gate, StartupUpdateGate::Done);

        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn drain_backend_drains_active_tick_stream_without_duplicates() {
        let (mut app, dir, _ctx) = test_app();
        app.active_symbol = "BTCUSDT_PERP".to_string();

        app.core.ticks().push_batch_with_active(
            vec![MarketTick {
                s: "BTCUSDT_PERP".to_string(),
                p: 95_200.0,
                t: 1_700_000_000_200,
                v: 0.4,
                d: 1,
                live: Some(true),
                ..Default::default()
            }],
            vec![
                MarketTick {
                    s: "BTCUSDT_PERP".to_string(),
                    p: 95_100.0,
                    t: 1_700_000_000_100,
                    v: 0.3,
                    d: -1,
                    live: Some(true),
                    ..Default::default()
                },
                MarketTick {
                    s: "BTCUSDT_PERP".to_string(),
                    p: 95_200.0,
                    t: 1_700_000_000_200,
                    v: 0.4,
                    d: 1,
                    live: Some(true),
                    ..Default::default()
                },
            ],
        );

        app.drain_backend();
        // Two active ticks -> counted once (no duplicate count from latest map).
        assert_eq!(app.tick_msg_count, 2);
        assert_eq!(app.monitor.trade_tape.len(), 2);
        assert_eq!(app.monitor.trade_tape[0].price, 95_200.0);
        assert_eq!(app.monitor.trade_tape[1].price, 95_100.0);
        assert_eq!(app.ticks.get("BTCUSDT_PERP").map(|t| t.p), Some(95_200.0));

        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn macro_desk_shortcut_renders_and_loads_quad_into_alpha() {
        let (mut app, dir, ctx) = test_app();
        app.auth = Some(AuthProfile {
            name: Some("Tester".to_string()),
            email: Some("tester@example.com".to_string()),
            avatar_url: None,
        });
        app.auth_checked = true;
        app.symbols = vec![
            "BTCUSDT_PERP".to_string(),
            "XAUUSD".to_string(),
            "FH_SPX500".to_string(),
            "FH_NAS100".to_string(),
            "DXY".to_string(),
            "EURUSD".to_string(),
        ];

        // F7 switches to ViewId::Macro
        let out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1440.0, 900.0),
                )),
                events: vec![egui::Event::Key {
                    key: Key::F7,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ui| {
                app.handle_global_shortcuts(&ctx);
                app.render_shell(ui, &ctx);
            },
        );
        assert!(!out.shapes.is_empty());
        out.drop_without_applying_deltas();
        assert_eq!(app.active_view, ViewId::Macro);

        // F8 opens the independent ECON dashboard.
        ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1440.0, 900.0),
                )),
                events: vec![egui::Event::Key {
                    key: Key::F8,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ui| {
                app.handle_global_shortcuts(&ctx);
                app.render_shell(ui, &ctx);
            },
        )
        .drop_without_applying_deltas();
        assert_eq!(app.active_view, ViewId::Econ);

        ctx.run_ui(
            egui::RawInput {
                events: vec![egui::Event::Key {
                    key: Key::F9,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |_| app.handle_global_shortcuts(&ctx),
        )
        .drop_without_applying_deltas();
        assert_eq!(app.active_view, ViewId::Settings);
        for alias in ["ECON", "F8", "ECONOMY", "WORLDBANK", "CONTAGION"] {
            app.execute_command(&ctx, "CORR");
            assert_eq!(app.active_view, ViewId::Macro);
            app.execute_command(&ctx, alias);
            assert_eq!(app.active_view.command(), "ECON");
        }
        app.execute_command(&ctx, "CORR");

        // Command aliases MACRO / CORR navigate to ViewId::Macro
        assert_eq!(
            parse_command_with_symbols("MACRO", &app.symbols),
            CommandAction::Navigate(ViewId::Macro)
        );
        assert_eq!(
            parse_command_with_symbols("CORR", &app.symbols),
            CommandAction::Navigate(ViewId::Macro)
        );

        // CandlesLoaded ingests real bars into macro_desk cache
        let base_ts = 1_700_000_000_i64;
        let sample_bars: Vec<serde_json::Value> = (0..16)
            .map(|i| {
                let p = 90_000.0 + i as f64 * 120.0;
                serde_json::json!({
                    "time": base_ts + i * 3600,
                    "open": p - 10.0,
                    "high": p + 25.0,
                    "low": p - 25.0,
                    "close": p,
                    "volume": 100.0
                })
            })
            .collect();
        app.core.emit(CoreEvent::CandlesLoaded {
            symbol: "BTCUSDT_PERP".to_string(),
            timeframe: "60".to_string(),
            bars: sample_bars,
            source: "PIA".to_string(),
        });
        app.drain_backend();
        let series = app.macro_desk.build_series(&app.symbols, &app.ticks, false);
        let btc = series
            .iter()
            .find(|s| s.symbol == "BTCUSDT_PERP")
            .expect("BTC series present");
        assert_eq!(btc.points.len(), 16);

        // Render compact viewport in Macro view without panics
        let out_compact = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1080.0, 680.0),
                )),
                ..Default::default()
            },
            |ui| app.render_shell(ui, &ctx),
        );
        assert!(!out_compact.shapes.is_empty());
        out_compact.drop_without_applying_deltas();

        // Simulate LoadBasketIntoAlphaQuad flow (click button or apply directly)
        let basket: Vec<String> = app
            .macro_desk
            .resolved_basket_symbols(&app.symbols)
            .into_iter()
            .take(4)
            .collect();
        assert_eq!(basket.len(), 4);
        app.alpha_split.sync.sync_symbol = false;
        app.select_symbol(basket[0].clone());
        app.select_timeframe("60".to_string());
        app.set_alpha_split_mode(SplitGridMode::Grid2x2);
        for (slot, sym) in basket.iter().enumerate().skip(1).take(3) {
            let _ = app
                .alpha_split
                .set_slot_symbol_and_tf(slot, Some(sym.clone()), Some("60".to_string()));
        }
        assert_eq!(app.alpha_split.mode, SplitGridMode::Grid2x2);
        assert_eq!(app.alpha_split.secondary_slots[0].symbol, "XAUUSD");
        assert_eq!(app.alpha_split.secondary_slots[1].symbol, "FH_SPX500");
        assert_eq!(app.alpha_split.secondary_slots[2].symbol, "FH_NAS100");

        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }
