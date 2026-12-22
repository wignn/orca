use super::*;

#[test]
fn alpha_workspace_renders_each_integrated_panel() {
    let (mut app, dir, ctx) = test_app();
    app.active_view = ViewId::Alpha;

    let mut draw = |size: egui::Vec2, sidebar: Option<SidebarTab>, bottom: Option<BottomTab>| {
        app.alpha_sidebar = sidebar;
        app.alpha_bottom_panel = bottom;
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            ..Default::default()
        };
        ctx.run_ui(input, |ui| app.render_alpha_view(ui, &ctx))
            .drop_without_applying_deltas();
        app.chart_panel.chart().get_rendered_price_rect()
    };
    for size in [egui::vec2(1280.0, 720.0), egui::vec2(1080.0, 680.0)] {
        let full = draw(size, None, None);
        assert!(
            (full.left() - workspace::DRAWING_RAIL_WIDTH).abs() < 4.0,
            "{full:?}"
        );
        assert!(
            (full.top() - workspace::TOOLBAR_HEIGHT).abs() < 4.0,
            "{full:?}"
        );
        assert!(full.width() > size.x - 220.0, "{full:?}");
        assert!(full.height() > 410.0, "{full:?}");
        for tab in SidebarTab::ALL.map(|(tab, _)| tab) {
            let side = draw(size, Some(tab), None);
            assert!(
                side.width() < full.width() && side.width() > 300.0,
                "right sidebar {tab:?} should shrink chart width cleanly: {side:?}"
            );
            assert!(
                (side.height() - full.height()).abs() < 8.0,
                "right sidebar {tab:?} must not shrink chart height: {side:?} vs {full:?}"
            );
        }
        for tab in BottomTab::ALL.map(|(tab, _)| tab) {
            let docked = draw(size, None, Some(tab));
            assert!(
                docked.height() < full.height() && docked.height() > 140.0,
                "bottom dock {tab:?} should shrink chart height: {docked:?}"
            );
        }
    }

    app.core.shutdown();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn alpha_view_keeps_orca_shell_chrome_and_healthy_chart_rect() {
    let (mut app, dir, ctx) = test_app();
    app.offline_preview = true;
    app.set_active_view(ViewId::Alpha);

    for size in [egui::vec2(1280.0, 720.0), egui::vec2(1080.0, 680.0)] {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            ..Default::default()
        };
        ctx.run_ui(input, |ui| app.render_shell(ui, &ctx))
            .drop_without_applying_deltas();
        let full = app.chart_panel.chart().get_rendered_price_rect();
        assert!(
            full.top() > workspace::TOOLBAR_HEIGHT + 40.0,
            "chart should sit below shell chrome and alpha toolbar: {full:?}"
        );
        assert!(full.width() > size.x - 200.0, "{full:?}");
        // Screen rect includes the 28px custom frameless titlebar inside the 680px min viewport height.
        assert!(full.height() > 310.0, "{full:?}");
        assert_eq!(
            app.chart_panel.chart().config().background_color,
            app.theme.bg()
        );
    }

    app.core.shutdown();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn alpha_actions_open_tools_save_only_user_studies_and_restore_sample_after_replay() {
    let (mut app, dir, ctx) = test_app();
    app.set_active_view(ViewId::Alpha);
    app.chart_panel.set_alpha_workspace(true);
    app.handle_alpha_action(&ctx, AlphaAction::ToggleSidebar(SidebarTab::AiAgent));
    assert_eq!(app.alpha_sidebar, Some(SidebarTab::AiAgent));
    app.handle_alpha_action(&ctx, AlphaAction::ToggleSidebar(SidebarTab::AiAgent));
    assert_eq!(app.alpha_sidebar, None);

    app.handle_alpha_action(&ctx, AlphaAction::ToggleBottom(BottomTab::PiaScript));
    assert_eq!(app.alpha_bottom_panel, Some(BottomTab::PiaScript));
    app.handle_alpha_action(&ctx, AlphaAction::CloseBottom);
    assert_eq!(app.alpha_bottom_panel, None);

    let before = app.chart_panel.bars().to_vec();
    app.handle_alpha_action(&ctx, AlphaAction::Range(AlphaRange::All));
    assert_eq!(app.alpha_range, Some(AlphaRange::All));
    app.handle_alpha_action(&ctx, AlphaAction::Replay);
    assert!(app.alpha_replay.is_active());
    assert!(app.chart_panel.bars().len() < before.len());
    app.handle_alpha_action(&ctx, AlphaAction::Replay);
    assert!(app.chart_panel.is_sample_data());
    assert_eq!(app.chart_panel.bars(), before);

    app.handle_alpha_action(&ctx, AlphaAction::AddStudy("SMA".to_owned()));
    app.run_piascript("plot(close, title=\"Close\")".to_owned(), 10_000.0);
    app.handle_alpha_action(&ctx, AlphaAction::Save);
    let stored = app
        .core
        .db()
        .load_symbol_indicators(&app.active_symbol)
        .unwrap();
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].name, "SMA");

    app.set_active_view(ViewId::Monitor);
    assert_eq!(
        app.chart_panel.user_studies(&app.alpha_script_series).len(),
        1
    );
    assert!(!app
        .chart_panel
        .active_studies()
        .iter()
        .any(|(_, name)| name == "MA Ribbon"));
    app.core.shutdown();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn piascript_run_updates_chart_indicators_and_markers() {
    let (mut app, dir, _ctx) = test_app();
    let script = "plot(close, title=\"Close\", color=\"#ff9e32\")".to_string();
    app.run_piascript(script, 10_000.0);

    let result = app
        .alpha_piascript
        .last_result
        .as_ref()
        .expect("script result");
    assert!(result.success, "PiaScript failed: {:?}", result.error);
    assert_eq!(result.plots.len(), 1);
    assert_eq!(app.alpha_script_series.len(), 1);

    app.core.shutdown();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn alpha_indicator_and_chart_prefs_auto_persist_across_reopen() {
    let dir = std::env::temp_dir().join(format!(
        "orca-alpha-persist-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    let paths = AppPaths::from_data_dir(dir.clone());
    let ctx = egui::Context::default();
    let core = Arc::new(CoreServices::new(paths.clone(), Arc::new(|| {})).unwrap());
    {
        let mut app = OrcaApp::with_core(Arc::clone(&core), &ctx);
        app.set_active_view(ViewId::Alpha);
        app.chart_panel.set_alpha_workspace(true);
        app.handle_alpha_action(
            &ctx,
            AlphaAction::ChartType(egui_charts::model::ChartType::Heikin),
        );
        app.handle_alpha_action(&ctx, AlphaAction::AddStudy("MACD".to_string()));
        let rsi_id = app
            .chart_panel
            .removable_studies(&app.alpha_script_series)
            .into_iter()
            .find(|(_, name, is_preset)| name == "RSI" && *is_preset)
            .map(|(id, _, _)| id)
            .expect("RSI preset present");
        app.handle_alpha_action(&ctx, AlphaAction::RemoveStudy(rsi_id));
        app.flush_alpha_state();
    }
    core.shutdown();

    let core2 = Arc::new(CoreServices::new(paths, Arc::new(|| {})).unwrap());
    let mut app2 = OrcaApp::with_core(Arc::clone(&core2), &ctx);
    app2.set_active_view(ViewId::Alpha);
    app2.chart_panel.set_alpha_workspace(true);
    assert_eq!(
        app2.chart_panel.chart_type(),
        egui_charts::model::ChartType::Heikin
    );
    let studies2 = app2
        .chart_panel
        .removable_studies(&app2.alpha_script_series);
    assert!(studies2.iter().any(|(_, n, p)| n == "MACD" && !*p));
    assert!(!studies2.iter().any(|(_, n, p)| n == "RSI" && *p));

    core2.shutdown();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn alpha_split_routes_toolbar_actions_to_active_slot_and_persists_all_four_panes() {
    let dir = std::env::temp_dir().join(format!(
        "orca-alpha-split-persist-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    let paths = AppPaths::from_data_dir(dir.clone());
    let ctx = egui::Context::default();
    let core = Arc::new(CoreServices::new(paths.clone(), Arc::new(|| {})).unwrap());
    {
        let mut app = OrcaApp::with_core(Arc::clone(&core), &ctx);
        app.set_active_view(ViewId::Alpha);
        app.chart_panel.set_alpha_workspace(true);
        app.handle_alpha_action(&ctx, AlphaAction::Preset(false));
        app.handle_alpha_action(&ctx, AlphaAction::SetSplitMode(SplitGridMode::Grid2x2));
        assert_eq!(app.alpha_split.secondary_slots.len(), 3);
        // Newly opened secondary slots inherit slot #1's disabled preset
        for sec in &app.alpha_split.secondary_slots {
            assert!(!sec.chart.alpha_preset());
        }

        // Switch focus to slot #2 and modify chart type & indicator independently
        app.alpha_split.active_slot = 1;
        app.handle_alpha_action(
            &ctx,
            AlphaAction::ChartType(egui_charts::model::ChartType::Line),
        );
        app.handle_alpha_action(&ctx, AlphaAction::AddStudy("EMA".to_string()));
        app.flush_alpha_state();
    }
    core.shutdown();

    let core2 = Arc::new(CoreServices::new(paths, Arc::new(|| {})).unwrap());
    let mut app2 = OrcaApp::with_core(Arc::clone(&core2), &ctx);
    app2.set_active_view(ViewId::Alpha);
    app2.chart_panel.set_alpha_workspace(true);
    assert_eq!(app2.alpha_split.mode, SplitGridMode::Grid2x2);
    assert!(!app2.chart_panel.alpha_preset());
    assert_eq!(
        app2.chart_panel.chart_type(),
        egui_charts::model::ChartType::Candles
    );
    assert!(app2
        .chart_panel
        .removable_studies(&app2.alpha_script_series)
        .is_empty());

    let slot2 = &app2.alpha_split.secondary_slots[0].chart;
    assert_eq!(slot2.chart_type(), egui_charts::model::ChartType::Line);
    assert!(!slot2.alpha_preset());
    assert!(slot2
        .removable_studies(&[])
        .iter()
        .any(|(_, name, _)| name == "EMA"));

    core2.shutdown();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn ai_chart_commands_plot_full_technical_drawings_and_auto_save() {
    let (mut app, dir, _ctx) = test_app();
    app.set_active_view(ViewId::Alpha);
    app.chart_panel.set_alpha_workspace(true);
    let bars = app.chart_panel.bars().to_vec();
    let t1 = bars[bars.len() - 25].time.timestamp();
    let t2 = bars[bars.len() - 5].time.timestamp();
    let mid = bars[bars.len() - 10].close;

    app.apply_ai_chart_command(AiChartCommand::HorizontalLevel {
        price: mid * 1.03,
        kind: "resistance".to_string(),
        label: Some("BSL / R1".to_string()),
        timestamp_secs: Some(t1),
        ray: false,
        color_hex: None,
        line_style: Some("dashed".to_string()),
    });
    app.apply_ai_chart_command(AiChartCommand::Trendline {
        ts1: t1,
        price1: mid * 0.97,
        ts2: t2,
        price2: mid,
        mode: "ray".to_string(),
        label: Some("Rising Trend".to_string()),
        color_hex: None,
        line_style: None,
    });
    app.apply_ai_chart_command(AiChartCommand::Zone {
        ts1: t1,
        price1: mid * 0.985,
        ts2: t2 + 3600,
        price2: mid * 0.975,
        kind: "order_block_bull".to_string(),
        label: Some("1H Bull OB".to_string()),
        color_hex: None,
        shape: None,
        ts3: None,
        price3: None,
    });
    app.apply_ai_chart_command(AiChartCommand::Fibonacci {
        kind: "retracement".to_string(),
        ts1: t1,
        price1: mid * 0.95,
        ts2: t2,
        price2: mid * 1.05,
        ts3: None,
        price3: None,
        label: None,
        color_hex: None,
    });
    app.apply_ai_chart_command(AiChartCommand::PositionRR {
        side: "long".to_string(),
        entry_ts: t2,
        end_ts: t2 + 3600,
        entry_price: mid,
        stop_loss: mid * 0.98,
        take_profit: mid * 1.04,
        label: Some("Long 1:2".to_string()),
    });
    assert_eq!(app.chart_panel.drawing_count(), 5);
    let saved = app
        .core
        .db()
        .load_egui_drawings_json(&app.active_symbol)
        .unwrap();
    assert!(saved.is_some());

    app.apply_ai_chart_command(AiChartCommand::ClearAiDrawings);
    assert_eq!(app.chart_panel.drawing_count(), 0);

    app.core.shutdown();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn manual_drawing_syncs_all_split_panes_clears_on_complete_and_escape_and_persists() {
    let (mut app, dir, ctx) = test_app();
    app.offline_preview = true;
    app.set_active_view(ViewId::Alpha);
    app.chart_panel.set_alpha_preset(false);
    app.chart_panel.set_alpha_workspace(true);
    app.set_alpha_split_mode(SplitGridMode::Grid2x2);
    app.alpha_split.active_slot = 0;
    for sec in &mut app.alpha_split.secondary_slots {
        sec.chart.set_alpha_preset(false);
        sec.chart.load_sample_bars();
    }

    // Arm HorizontalLine via drawing toolbar action while slot #1 is active
    app.handle_alpha_drawing_toolbar_action(DrawingToolbarAction::SelectTool(
        DrawingToolType::HorizontalLine,
    ));
    assert_eq!(
        app.chart_panel.active_drawing_tool(),
        Some(DrawingToolType::HorizontalLine)
    );
    for sec in &app.alpha_split.secondary_slots {
        assert_eq!(
            sec.chart.active_drawing_tool(),
            Some(DrawingToolType::HorizontalLine)
        );
    }

    // Escape disarms across all 4 charts without closing Alpha workspace
    app.alpha_sidebar = Some(SidebarTab::AiAgent);
    let esc_in = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1280.0, 800.0),
        )),
        events: vec![egui::Event::Key {
            key: Key::Escape,
            physical_key: Some(Key::Escape),
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
        ..Default::default()
    };
    ctx.run_ui(esc_in, |ui| {
        app.handle_global_shortcuts(&ctx);
        app.render_shell(ui, &ctx);
    })
    .drop_without_applying_deltas();
    assert!(!app.any_alpha_drawing_tool_active());
    assert_eq!(app.alpha_sidebar, Some(SidebarTab::AiAgent));

    // Magnet syncs across all 4 charts
    app.handle_alpha_drawing_toolbar_action(DrawingToolbarAction::ToggleMagnet);
    assert!(app.chart_panel.drawing_magnet());
    for sec in &app.alpha_split.secondary_slots {
        assert!(sec.chart.drawing_magnet());
    }

    // Place drawings on panes #2, #3, #4 via AI slot command and verify SQLite persistence
    for slot in [2usize, 3, 4] {
        app.apply_ai_chart_command_for_slot(
            Some(slot),
            AiChartCommand::HorizontalLevel {
                price: 100.0 + slot as f64,
                kind: "pivot".to_string(),
                label: Some(format!("Slot {slot}")),
                timestamp_secs: None,
                ray: false,
                color_hex: None,
                line_style: None,
            },
        );
    }
    assert_eq!(app.chart_panel.drawing_count(), 0);
    for idx in 0..3 {
        assert_eq!(
            app.alpha_split.secondary_slots[idx].chart.drawing_count(),
            1
        );
    }

    let reloaded_prefs = SplitLayoutPrefs::load_from_db(app.core.db());
    let restored =
        AlphaSplitState::from_prefs(reloaded_prefs, &app.active_symbol, &app.theme, None, None);
    for idx in 0..3 {
        assert_eq!(restored.secondary_slots[idx].chart.drawing_count(), 1);
    }

    app.core.shutdown();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn ai_context_matches_visible_split_count_and_routes_commands_by_slot() {
    let (mut app, dir, _ctx) = test_app();
    app.set_active_view(ViewId::Alpha);
    app.chart_panel.set_alpha_workspace(true);

    app.set_alpha_split_mode(SplitGridMode::Single);
    assert_eq!(app.build_visible_chart_contexts().len(), 1);

    app.set_alpha_split_mode(SplitGridMode::Split2H);
    assert_eq!(app.build_visible_chart_contexts().len(), 2);

    app.set_alpha_split_mode(SplitGridMode::Grid2x2);
    let ctxs = app.build_visible_chart_contexts();
    assert_eq!(ctxs.len(), 4);
    assert_eq!(
        ctxs.iter().map(|c| c.slot).collect::<Vec<_>>(),
        vec![1, 2, 3, 4]
    );

    let before_p2 = app.alpha_split.secondary_slots[0].chart.drawing_count();
    app.apply_ai_chart_command_for_slot(
        Some(2),
        AiChartCommand::HorizontalLevel {
            price: 5000.0,
            kind: "resistance".to_string(),
            label: Some("Pane 2 R1".to_string()),
            timestamp_secs: None,
            ray: false,
            color_hex: None,
            line_style: None,
        },
    );
    app.apply_ai_chart_command_for_slot(
        Some(4),
        AiChartCommand::ManageIndicator {
            action: "add".to_string(),
            name: "RSI".to_string(),
        },
    );

    assert_eq!(app.chart_panel.drawing_count(), 0);
    assert_eq!(
        app.alpha_split.secondary_slots[0].chart.drawing_count(),
        before_p2 + 1
    );
    assert!(app.alpha_split.secondary_slots[2]
        .chart
        .removable_studies(&[])
        .iter()
        .any(|(_, n, _)| n == "RSI"));

    let saved = SplitLayoutPrefs::load_from_db(app.core.db());
    assert!(saved.slots[0].drawings_json.is_some());
    assert!(saved.slots[2]
        .layout
        .as_ref()
        .is_some_and(|l| l.studies.iter().any(|s| s.name == "RSI")));

    app.apply_ai_chart_command_for_slot(Some(2), AiChartCommand::ClearAiDrawings);
    assert_eq!(app.alpha_split.secondary_slots[0].chart.drawing_count(), 0);

    app.core.shutdown();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn alpha_footprint_mode_toggles_and_renders_cluster_view() {
    assert_eq!(
        resolve_footprint_symbol("BTCUSDT_PERP"),
        Some("BTCUSDT_SPOT")
    );
    assert_eq!(resolve_footprint_symbol("ethusd"), Some("ETHUSDT_SPOT"));
    assert_eq!(
        resolve_footprint_symbol("SOLUSDT_SPOT"),
        Some("SOLUSDT_SPOT")
    );
    assert_eq!(resolve_footprint_symbol("XAUUSD"), None);

    let (mut app, dir, ctx) = test_app();
    app.offline_preview = true;
    app.active_symbol = "BTCUSDT_PERP".to_owned();
    app.active_tf = "5".to_owned();
    app.set_active_view(ViewId::Alpha);
    app.handle_alpha_action(&ctx, AlphaAction::ToggleFootprint);
    assert!(app.alpha_footprint_active);

    app.core.emit(CoreEvent::FootprintLoaded {
        symbol: "BTCUSDT_SPOT".to_owned(),
        resolution: "5m".to_owned(),
        payload: serde_json::json!({
            "symbol": "BTCUSDT_SPOT",
            "resolution": "5m",
            "price_scale": 2,
            "quantity_scale": 8,
            "ticks_per_level": 1000,
            "status": "Live",
            "last_trade_ms": 1_700_000_400_000_i64,
            "candles": [{
                "start_ms": 1_700_000_100_000_i64,
                "status": "Complete",
                "levels": [[6_000_000, "100000000", "400000000"]],
                "poc": 6_000_000,
                "ohlc": [6_000_000, 6_000_000, 6_000_000, 6_000_000],
                "delta": "300000000",
                "volume": "500000000",
                "cumulative_delta": "300000000"
            }]
        }),
    });
    app.drain_backend();
    assert!(app.alpha_footprint_snapshot.is_some());

    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1080.0, 680.0),
        )),
        ..Default::default()
    };
    let out = ctx.run_ui(input, |ui| app.render_shell(ui, &ctx));
    let shapes_dbg = format!("{:?}", out.shapes);
    out.drop_without_applying_deltas();
    assert!(shapes_dbg.contains("FOOTPRINT"));
    assert!(shapes_dbg.contains("BTCUSDT_SPOT"));

    app.handle_alpha_action(&ctx, AlphaAction::ToggleFootprint);
    assert!(!app.alpha_footprint_active);

    app.core.shutdown();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn detached_chart_windows_open_sync_linked_symbol_and_close() {
    let (mut app, dir, ctx) = test_app();
    app.offline_preview = true;
    app.active_symbol = "BTCUSDT_PERP".to_owned();
    app.active_tf = "5".to_owned();

    app.handle_alpha_action(&ctx, AlphaAction::DetachChart);
    assert_eq!(app.detached_charts.len(), 1);
    assert_eq!(app.detached_charts[0].symbol, "BTCUSDT_PERP");
    assert!(!app.detached_charts[0].chart_panel.bars().is_empty());

    app.detached_charts[0].linked = true;
    app.select_symbol("ETHUSDT_PERP".to_owned());
    assert_eq!(app.detached_charts[0].symbol, "ETHUSDT_PERP");

    app.detached_charts[0].close_requested = true;
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1080.0, 680.0),
        )),
        ..Default::default()
    };
    ctx.run_ui(input, |ui| app.render_shell(ui, &ctx))
        .drop_without_applying_deltas();
    assert!(app.detached_charts.is_empty());

    app.core.shutdown();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn startup_hydrates_primary_and_all_split_charts_from_sqlite_candle_cache() {
    let dir = std::env::temp_dir().join(format!(
        "orca-app-cache-boot-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    let paths = AppPaths::from_data_dir(dir.clone());
    let ctx = egui::Context::default();
    let ctx_repaint = ctx.clone();
    let core = Arc::new(
        CoreServices::new(paths, Arc::new(move || ctx_repaint.request_repaint()))
            .expect("CoreServices::new"),
    );

    let bar_pair = |close: f64| {
        vec![
            serde_json::json!({
                "time": 1_700_000_000,
                "open": close - 2.0,
                "high": close + 3.0,
                "low": close - 4.0,
                "close": close - 1.0,
                "volume": 20.0,
            }),
            serde_json::json!({
                "time": 1_700_000_900,
                "open": close - 1.0,
                "high": close + 4.0,
                "low": close - 2.0,
                "close": close,
                "volume": 35.0,
            }),
        ]
    };

    let db = core.db();
    db.set_setting(
        LAST_CHART_KEY,
        &serde_json::json!({ "symbol": "BTCUSDT_PERP", "tf": "15" }).to_string(),
    )
    .unwrap();
    db.save_candle_cache("BTCUSDT_PERP", "15", &bar_pair(46468.8), "PIA")
        .unwrap();
    db.save_candle_cache("XAUUSD", "15", &bar_pair(3657.99), "PIA")
        .unwrap();
    db.save_candle_cache("US500", "15", &bar_pair(7430.89), "PIA")
        .unwrap();
    db.save_candle_cache("DXY", "15", &bar_pair(106.44), "PIA")
        .unwrap();

    let split_prefs = SplitLayoutPrefs {
        mode: SplitGridMode::Grid2x2,
        sync: crate::views::alpha::split::SplitSyncConfig {
            sync_symbol: false,
            sync_crosshair: true,
            sync_time_range: false,
        },
        slots: vec![
            crate::views::alpha::split::SplitSlotConfig {
                symbol: "XAUUSD".to_string(),
                timeframe: "15".to_string(),
                layout: None,
                drawings_json: None,
            },
            crate::views::alpha::split::SplitSlotConfig {
                symbol: "US500".to_string(),
                timeframe: "15".to_string(),
                layout: None,
                drawings_json: None,
            },
            crate::views::alpha::split::SplitSlotConfig {
                symbol: "DXY".to_string(),
                timeframe: "15".to_string(),
                layout: None,
                drawings_json: None,
            },
        ],
        col_ratio: 0.5,
        row_ratio: 0.5,
    };
    split_prefs.save_to_db(db).unwrap();

    let app = OrcaApp::with_core(Arc::clone(&core), &ctx);
    assert!(!app.chart_panel.is_sample_data());
    assert!((app.chart_panel.bars().last().unwrap().close - 46468.8).abs() < 1e-4);

    let expected = [3657.99, 7430.89, 106.44];
    for (idx, exp_close) in expected.iter().enumerate() {
        let slot = &app.alpha_split.secondary_slots[idx];
        assert!(
            !slot.chart.is_sample_data(),
            "slot {} stayed on sample data",
            idx + 2
        );
        assert!(
            (slot.chart.bars().last().unwrap().close - exp_close).abs() < 1e-4,
            "slot {} cached price mismatch",
            idx + 2
        );
    }

    app.core.shutdown();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn auth_signin_clears_uncached_sample_bars_and_persists_loaded_split_candles() {
    let (mut app, dir, _ctx) = test_app();
    app.set_active_view(ViewId::Alpha);
    let prefs = SplitLayoutPrefs {
        mode: SplitGridMode::Grid2x2,
        sync: crate::views::alpha::split::SplitSyncConfig {
            sync_symbol: false,
            sync_crosshair: true,
            sync_time_range: false,
        },
        slots: vec![
            crate::views::alpha::split::SplitSlotConfig {
                symbol: "XAUUSD".to_string(),
                timeframe: "15".to_string(),
                layout: None,
                drawings_json: None,
            },
            crate::views::alpha::split::SplitSlotConfig {
                symbol: "US500".to_string(),
                timeframe: "15".to_string(),
                layout: None,
                drawings_json: None,
            },
            crate::views::alpha::split::SplitSlotConfig {
                symbol: "DXY".to_string(),
                timeframe: "15".to_string(),
                layout: None,
                drawings_json: None,
            },
        ],
        col_ratio: 0.5,
        row_ratio: 0.5,
    };
    app.alpha_split =
        AlphaSplitState::from_prefs(prefs, &app.active_symbol, &app.theme, None, None);

    app.core.emit(CoreEvent::AuthChanged(Some(AuthProfile {
        email: Some("desk@example.com".to_string()),
        name: Some("Desk".to_string()),
        avatar_url: None,
    })));
    app.drain_backend();

    assert_eq!(app.alpha_split.visible_fetch_requests().len(), 3);
    for idx in 0..3 {
        let slot = &app.alpha_split.secondary_slots[idx];
        assert!(!slot.chart.is_sample_data());
        assert!(slot.chart.bars().is_empty());
        assert_eq!(slot.status.as_deref(), Some("LOADING…"));
    }

    // Deliver real candles for XAUUSD and confirm it hydrates pane #2 AND writes to SQLite
    app.core.emit(CoreEvent::CandlesLoaded {
        symbol: "XAUUSD".to_string(),
        timeframe: "15".to_string(),
        bars: vec![serde_json::json!({
            "time": 1_700_000_000,
            "open": 3650.0,
            "high": 3660.0,
            "low": 3648.0,
            "close": 3657.99,
            "volume": 50.0,
        })],
        source: "PIA".to_string(),
    });
    app.drain_backend();

    assert_eq!(app.alpha_split.secondary_slots[0].chart.bars().len(), 1);
    assert!(!app.alpha_split.secondary_slots[0].chart.is_sample_data());
    let cached = app
        .core
        .db()
        .load_candle_cache("XAUUSD", "15")
        .unwrap()
        .expect("XAUUSD should be cached in SQLite");
    assert_eq!(cached.bars.len(), 1);
    assert_eq!(cached.source, "PIA");

    app.core.shutdown();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn alpha_drawing_toolbar_exposes_long_short_glyphs_and_hides_unsupported_tools() {
    let (mut app, dir, ctx) = test_app();
    app.set_active_view(ViewId::Alpha);
    app.set_alpha_split_mode(SplitGridMode::Grid2x2);
    for sec in &mut app.alpha_split.secondary_slots {
        sec.chart.load_sample_bars();
    }

    for tool in [DrawingToolType::LongPos, DrawingToolType::ShortPos] {
        let av = app.alpha_drawing_toolbar.registry.availability(tool);
        assert!(av.visible && av.enabled, "{tool:?} should be enabled");
    }
    for tool in [
        DrawingToolType::Tweet,
        DrawingToolType::Idea,
        DrawingToolType::Image,
    ] {
        let av = app.alpha_drawing_toolbar.registry.availability(tool);
        assert!(
            !av.visible && !av.enabled,
            "{tool:?} should be hidden when unsupported"
        );
    }

    // Projection tool: ShortPos arms across all 4 charts
    app.handle_alpha_drawing_toolbar_action(DrawingToolbarAction::SelectTool(
        DrawingToolType::ShortPos,
    ));
    assert_eq!(
        app.chart_panel.active_drawing_tool(),
        Some(DrawingToolType::ShortPos)
    );
    for sec in &app.alpha_split.secondary_slots {
        assert_eq!(
            sec.chart.active_drawing_tool(),
            Some(DrawingToolType::ShortPos)
        );
    }

    // Emoji glyph insertion arms FontIcon with exact icon text and pixel size across all 4 charts
    app.handle_alpha_drawing_toolbar_action(DrawingToolbarAction::InsertGlyph {
        icon_name: "🚀",
        size: 48.0,
    });
    assert_eq!(
        app.chart_panel.active_drawing_tool(),
        Some(DrawingToolType::FontIcon)
    );
    let primary_emoji = app
        .chart_panel
        .chart()
        .drawings()
        .curr_drawing()
        .expect("primary should stage emoji drawing");
    assert_eq!(primary_emoji.text.as_deref(), Some("🚀"));
    assert!((primary_emoji.font_size - 48.0).abs() < f32::EPSILON);
    for sec in &app.alpha_split.secondary_slots {
        let staged = sec
            .chart
            .chart()
            .drawings()
            .curr_drawing()
            .expect("secondary slot should stage emoji drawing");
        assert_eq!(
            sec.chart.active_drawing_tool(),
            Some(DrawingToolType::FontIcon)
        );
        assert_eq!(staged.text.as_deref(), Some("🚀"));
        assert!((staged.font_size - 48.0).abs() < f32::EPSILON);
    }

    // Sticker glyph insertion arms Sticker with exact id and pixel size
    app.handle_alpha_drawing_toolbar_action(DrawingToolbarAction::InsertGlyph {
        icon_name: "sticker:bull",
        size: 96.0,
    });
    assert_eq!(
        app.chart_panel.active_drawing_tool(),
        Some(DrawingToolType::Sticker)
    );
    let primary_sticker = app
        .chart_panel
        .chart()
        .drawings()
        .curr_drawing()
        .expect("primary should stage sticker drawing");
    assert_eq!(primary_sticker.text.as_deref(), Some("sticker:bull"));
    assert!((primary_sticker.font_size - 96.0).abs() < f32::EPSILON);

    // Direct FontIcon fallback uses bundled vector star instead of missing unicode star
    app.chart_panel
        .set_drawing_tool(Some(DrawingToolType::FontIcon));
    let fallback = app
        .chart_panel
        .chart()
        .drawings()
        .curr_drawing()
        .expect("fallback should stage icon drawing");
    assert_eq!(fallback.text.as_deref(), Some("icon:solid-star"));

    // Hiding and restoring the left drawing rail renders cleanly
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1280.0, 720.0),
        )),
        ..Default::default()
    };
    app.handle_alpha_drawing_toolbar_action(DrawingToolbarAction::SetToolbarVisible(false));
    assert!(app.alpha_drawing_toolbar.state.preferences.hidden);
    ctx.run_ui(input.clone(), |ui| app.render_alpha_view(ui, &ctx))
        .drop_without_applying_deltas();
    let hidden_left = app.chart_panel.chart().get_rendered_price_rect().left();
    assert!(
        hidden_left < 8.0,
        "hidden rail should reclaim chart width, got left={hidden_left}"
    );

    app.handle_alpha_drawing_toolbar_action(DrawingToolbarAction::SetToolbarVisible(true));
    assert!(!app.alpha_drawing_toolbar.state.preferences.hidden);
    ctx.run_ui(input, |ui| app.render_alpha_view(ui, &ctx))
        .drop_without_applying_deltas();
    let shown_left = app.chart_panel.chart().get_rendered_price_rect().left();
    assert!((workspace::DRAWING_RAIL_WIDTH - 38.0).abs() < f32::EPSILON);
    assert!(
        (shown_left - workspace::DRAWING_RAIL_WIDTH).abs() < 4.0,
        "restored rail should sit at DRAWING_RAIL_WIDTH, got left={shown_left}"
    );

    // Compact rail renders cleanly in both themes with Projection & Icons/Emojis flyouts open
    for theme in [
        OrcaTheme::new(ThemePreference::Dark, DarkSurface::PitchBlack),
        OrcaTheme::new(ThemePreference::Light, DarkSurface::Obsidian),
    ] {
        app.theme = theme;
        for cat in ["Projection", "Icons/Emojis"] {
            app.alpha_drawing_toolbar.state.expanded_category = Some(cat.to_owned());
            egui::Popup::open_id(&ctx, crate::views::alpha::drawing_rail::flyout_id(cat));
            let flyout_in = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1280.0, 720.0),
                )),
                ..Default::default()
            };
            ctx.run_ui(flyout_in, |ui| app.render_alpha_view(ui, &ctx))
                .drop_without_applying_deltas();
        }
    }
    app.alpha_drawing_toolbar.state.expanded_category = None;

    app.core.shutdown();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn ai_agent_can_plot_every_supported_drawing_tool_on_chart() {
    let (mut app, dir, _ctx) = test_app();
    app.set_active_view(ViewId::Alpha);
    app.chart_panel.load_sample_bars();
    let bars = app.chart_panel.bars().to_vec();
    assert!(bars.len() >= 10);
    let base_idx = bars.len().saturating_sub(10);

    let mut tested = 0usize;
    let mut seen = std::collections::HashSet::new();
    for category in egui_charts::ui::drawing_toolbar::data::CATEGORY_ORDER {
        for (_, tools) in egui_charts::ui::drawing_toolbar::data::get_category_sections(category) {
            for tool in tools {
                if !seen.insert(tool) {
                    continue;
                }
                if tool.is_cursor()
                    || matches!(
                        tool,
                        DrawingToolType::Image | DrawingToolType::Tweet | DrawingToolType::Idea
                    )
                {
                    continue;
                }
                plot_and_assert(&mut app, tool, &bars, base_idx);
                tested += 1;
            }
        }
    }
    if seen.insert(DrawingToolType::Measure) {
        plot_and_assert(&mut app, DrawingToolType::Measure, &bars, base_idx);
        tested += 1;
    }

    assert!(tested >= 80, "expected >=80 drawable tools, tested {tested}");
    assert_eq!(app.chart_panel.drawing_count(), tested);
    let warnings: Vec<_> = app
        .log_lines
        .iter()
        .filter(|l| l.contains("GenericDrawing") && l.contains("skipped"))
        .collect();
    assert!(warnings.is_empty(), "AI skipped drawings: {warnings:?}");

    app.core.shutdown();
    let _ = std::fs::remove_dir_all(dir);
}

fn plot_and_assert(
    app: &mut OrcaApp,
    tool: DrawingToolType,
    bars: &[egui_charts::model::Bar],
    base_idx: usize,
) {
    let before = app.chart_panel.drawing_count();
    let count = match tool {
        DrawingToolType::LongPos
        | DrawingToolType::ShortPos
        | DrawingToolType::Curve
        | DrawingToolType::BarsPattern => 3,
        DrawingToolType::DoubleCurve => 4,
        _ => tool.required_points().unwrap_or(2),
    };
    let points: Vec<(i64, f64)> = if tool == DrawingToolType::LongPos {
        let entry = bars[base_idx].close;
        vec![
            (bars[base_idx].time.timestamp(), entry),
            (bars[base_idx + 2].time.timestamp(), entry * 1.04),
            (bars[base_idx + 2].time.timestamp(), entry * 0.98),
        ]
    } else if tool == DrawingToolType::ShortPos {
        let entry = bars[base_idx].close;
        vec![
            (bars[base_idx].time.timestamp(), entry),
            (bars[base_idx + 2].time.timestamp(), entry * 0.96),
            (bars[base_idx + 2].time.timestamp(), entry * 1.02),
        ]
    } else {
        (0..count)
            .map(|i| {
                let b = &bars[base_idx + i];
                let p = b.close + (i as f64) * 10.0;
                (b.time.timestamp(), p)
            })
            .collect()
    };
    let text = match tool {
        DrawingToolType::FontIcon => Some("🚀".to_string()),
        DrawingToolType::Sticker => Some("sticker:bull".to_string()),
        DrawingToolType::Table => Some("K\tV\nBias\tLong".to_string()),
        _ => Some("AI".to_string()),
    };
    let cmd = AiChartCommand::GenericDrawing {
        tool: format!("{tool:?}"),
        points,
        label: Some(format!("{tool:?}")),
        text,
        color_hex: Some("#38bdf8".to_string()),
        fill_hex: None,
        line_style: None,
        stroke_width: None,
        font_size: None,
        closed: None,
    };
    app.apply_ai_chart_command_for_slot(Some(1), cmd);
    assert_eq!(
        app.chart_panel.drawing_count(),
        before + 1,
        "tool {tool:?} failed to plot via GenericDrawing"
    );
    let last = app
        .chart_panel
        .chart()
        .drawings()
        .drawings
        .last()
        .expect("plotted drawing exists");
    assert_eq!(last.tool_type, tool);
    assert_eq!(last.group.as_deref(), Some(AI_DRAWING_GROUP));
    assert!(!last.locked);
}
