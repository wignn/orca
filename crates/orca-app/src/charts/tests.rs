use super::candles::*;
use super::*;
use crate::theme::{DarkSurface, ThemePreference};
use egui_charts::studies::InputValue;
use serde_json::json;

#[test]
fn converts_pia_candle_json_to_egui_charts_bars_and_ignores_non_finite() {
    let theme = OrcaTheme::default();
    let mut panel = OrcaChartPanel::new("BTCUSDT_PERP", "5", &theme);

    // 3 valid unsorted PIA candle JSON rows + 1 row with null/NaN close.
    let rows = vec![
        json!({
            "time": 1_700_000_400,
            "open": 95_100.0,
            "high": 95_250.0,
            "low": 95_050.0,
            "close": 95_200.0,
            "volume": 12.5
        }),
        json!({
            "time": 1_700_000_100_000_i64,
            "open": "94900.0",
            "high": "95150.0",
            "low": "94850.0",
            "close": "95100.0",
            "volume": "8.0"
        }),
        json!({
            "time": 1_700_000_700,
            "open": 95_200.0,
            "high": 95_300.0,
            "low": 95_150.0,
            "close": serde_json::Value::Null,
            "volume": 4.0
        }),
        json!({
            "time": 1_700_001_000,
            "open": 95_200.0,
            "high": 95_400.0,
            "low": 95_100.0,
            "close": 95_350.0,
            "volume": 15.0
        }),
    ];

    panel.set_bars(&rows);

    let bars = panel.bars();
    assert_eq!(
        bars.len(),
        3,
        "expected 3 valid bars after filtering non-finite row"
    );
    assert!(bars[0].time < bars[1].time && bars[1].time < bars[2].time);
    assert_eq!(bars[0].time.timestamp(), 1_700_000_100);
    assert_eq!(bars[0].open, 94_900.0);
    assert_eq!(bars[1].time.timestamp(), 1_700_000_400);
    assert_eq!(bars[1].close, 95_200.0);
    assert_eq!(bars[2].time.timestamp(), 1_700_001_000);
    assert_eq!(bars[2].volume, 15.0);

    // Also ensure string "NaN" close rows are dropped cleanly.
    let mut with_nan = rows;
    with_nan.push(json!({
        "time": 1_700_001_300,
        "open": 95_350.0,
        "high": 95_450.0,
        "low": 95_300.0,
        "close": "NaN",
        "volume": 9.0
    }));
    panel.set_bars(&with_nan);
    assert_eq!(panel.bars().len(), 3);
}

#[test]
fn apply_tick_updates_last_bar_high_low_close() {
    let theme = OrcaTheme::default();
    let mut panel = OrcaChartPanel::new("BTCUSDT_PERP", "5", &theme);

    // Two 5m-aligned bars: 22:10:00Z (1_699_999_800) and 22:15:00Z (1_700_000_100).
    let rows = vec![
        json!({
            "time": 1_699_999_800,
            "open": 99.0,
            "high": 101.0,
            "low": 98.5,
            "close": 100.0,
            "volume": 5.0
        }),
        json!({
            "time": 1_700_000_100,
            "open": 100.0,
            "high": 105.0,
            "low": 98.0,
            "close": 102.0,
            "volume": 10.0
        }),
    ];
    panel.set_bars(&rows);
    assert_eq!(panel.bars().len(), 2);

    // Tick inside 22:15:00Z..22:20:00Z pushing a new high.
    panel.apply_tick(&MarketTick {
        s: "BTCUSDT_PERP".to_string(),
        p: 108.5,
        t: 1_700_000_220_000,
        v: 2.5,
        d: 1,
        ..Default::default()
    });
    assert_eq!(panel.bars().len(), 2);
    let last = panel.bars().last().expect("last bar");
    assert_eq!(last.open, 100.0);
    assert_eq!(last.high, 108.5);
    assert_eq!(last.low, 98.0);
    assert_eq!(last.close, 108.5);
    assert_eq!(last.volume, 12.5);

    // Second tick inside same 5m bucket breaking the bar's low.
    panel.apply_tick(&MarketTick {
        s: "BTCUSDT_PERP".to_string(),
        p: 96.25,
        t: 1_700_000_290_000,
        v: 1.5,
        d: -1,
        ..Default::default()
    });
    assert_eq!(panel.bars().len(), 2);
    let last = panel.bars().last().expect("last bar");
    assert_eq!(last.open, 100.0);
    assert_eq!(last.high, 108.5);
    assert_eq!(last.low, 96.25);
    assert_eq!(last.close, 96.25);
    assert_eq!(last.volume, 14.0);
}

#[test]
fn theme_sync_updates_chart_config_without_mutating_global_style() {
    let mut theme = OrcaTheme::new(ThemePreference::Dark, DarkSurface::Obsidian);
    let mut panel = OrcaChartPanel::new("XAUUSD", "60", &theme);
    assert_eq!(panel.chart().config().background_color, theme.bg());
    assert_eq!(panel.chart().config().bullish_color, theme.up());
    assert_eq!(panel.chart().config().bearish_color, theme.down());

    theme.set_dark_surface(DarkSurface::PitchBlack);
    panel.set_theme(&theme);
    assert_eq!(panel.chart().config().background_color, theme.bg());

    theme.set_preference(ThemePreference::Light);
    panel.set_theme(&theme);
    assert_eq!(panel.chart().config().background_color, theme.bg());
    assert_eq!(panel.chart().config().bullish_color, theme.up());
    assert_eq!(panel.chart().config().bearish_color, theme.down());
}

#[test]
fn sample_bars_populate_valid_ascending_candles() {
    let theme = OrcaTheme::default();
    let mut panel = OrcaChartPanel::new("FH_NAS100", "15", &theme);
    panel.load_sample_bars();
    assert!(panel.is_sample_data());
    assert_eq!(panel.bars().len(), 120);
    assert!(panel.bars().windows(2).all(|w| w[0].time < w[1].time));
}

#[test]
fn apply_tick_ignores_empty_whitespace_and_mismatched_symbols() {
    let theme = OrcaTheme::default();
    let mut panel = OrcaChartPanel::new("BTCUSDT_PERP", "5", &theme);
    panel.set_bars(&[json!({
        "time": 1_700_000_100,
        "open": 95_000.0,
        "high": 95_100.0,
        "low": 94_900.0,
        "close": 95_050.0,
        "volume": 10.0
    })]);
    let before = panel.bars().to_vec();

    for bad_sym in ["", "   ", "ETHUSDT_PERP"] {
        panel.apply_tick(&MarketTick {
            s: bad_sym.to_string(),
            p: 99_999.0,
            t: 1_700_000_200_000,
            v: 5.0,
            d: 1,
            ..Default::default()
        });
        assert_eq!(
            panel.bars(),
            before.as_slice(),
            "tick with symbol {bad_sym:?} must not mutate chart bars"
        );
    }
}

#[test]
fn parse_timeframe_maps_custom_and_shorthand_resolutions() {
    assert_eq!(parse_timeframe("1"), Timeframe::Min1);
    assert_eq!(parse_timeframe("3m"), Timeframe::Custom(THREE_MIN_SECS));
    assert_eq!(parse_timeframe("3"), Timeframe::Custom(THREE_MIN_SECS));
    assert_eq!(parse_timeframe("5m"), Timeframe::Min5);
    assert_eq!(parse_timeframe("15"), Timeframe::Min15);
    assert_eq!(parse_timeframe("60"), Timeframe::Hour1);
    assert_eq!(parse_timeframe("2h"), Timeframe::Custom(TWO_HOUR_SECS));
    assert_eq!(parse_timeframe("120"), Timeframe::Custom(TWO_HOUR_SECS));
    assert_eq!(parse_timeframe("240"), Timeframe::Hour4);
    assert_eq!(parse_timeframe("d"), Timeframe::Day1);
    assert_eq!(parse_timeframe("D"), Timeframe::Day1);
    assert_eq!(parse_timeframe("1d"), Timeframe::Day1);
    assert_eq!(parse_timeframe("w"), Timeframe::Week1);
    assert_eq!(parse_timeframe("W"), Timeframe::Week1);
    assert_eq!(parse_timeframe("1w"), Timeframe::Week1);
}

#[test]
fn monitor_quick_chart_attaches_ema20_and_ema50_indicators() {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("build runtime");
    let pia = Arc::new(orca_core::PiaService::default());
    let feed = Arc::new(OrcaDatafeed::new(rt.handle().clone(), pia, Arc::new(|| {})));
    let mut theme = OrcaTheme::default();

    let mut panel = OrcaChartPanel::new_with_feed("BTCUSDT_PERP", "5", &theme, feed);
    assert!(panel.has_feed());
    assert!(!panel.is_sample_data());

    panel.enable_default_monitor_studies();
    // Calling twice must be idempotent without duplicating EMA or Volume studies.
    panel.enable_default_monitor_studies();

    assert!(panel.chart().config().show_volume);
    assert_eq!(
        panel
            .chart()
            .indicators()
            .filter(|(_, s)| s.is_volume())
            .count(),
        1
    );

    let emas: Vec<_> = panel
        .chart()
        .indicators()
        .filter(|(_, s)| s.name() == "EMA")
        .collect();
    assert_eq!(emas.len(), 2, "expected EMA20 and EMA50 overlays");
    assert!(emas.iter().all(|(_, s)| s.is_overlay()));
    assert!(emas.iter().any(|(_, s)| {
        s.line_names().first().map(String::as_str) == Some("EMA(20)")
            && s.colors().first() == Some(&theme.accent())
    }));
    assert!(emas.iter().any(|(_, s)| {
        s.line_names().first().map(String::as_str) == Some("EMA(50)")
            && s.colors().first() == Some(&theme.s1())
    }));

    panel.set_symbol_and_timeframe("ETHUSDT_PERP", "15");
    assert_eq!(panel.symbol(), "ETHUSDT_PERP");
    assert_eq!(panel.timeframe(), "15");
    assert_eq!(panel.chart().symbol(), "ETHUSDT_PERP");
    assert_eq!(panel.chart().timeframe(), Some(Timeframe::Min15));

    theme.set_preference(ThemePreference::Light);
    panel.set_theme(&theme);
    assert_eq!(panel.chart().config().background_color, theme.bg());
    assert!(panel
        .chart()
        .indicators()
        .any(|(_, s)| { is_ema_period(s, 20) && s.colors().first() == Some(&theme.accent()) }));
    assert!(panel
        .chart()
        .indicators()
        .any(|(_, s)| { is_ema_period(s, 50) && s.colors().first() == Some(&theme.s1()) }));

    // Verify attaching a feed to a sample-mode panel and rendering with studies succeeds.
    let pia2 = Arc::new(orca_core::PiaService::default());
    let feed2 = Arc::new(OrcaDatafeed::new(
        rt.handle().clone(),
        pia2,
        Arc::new(|| {}),
    ));
    let mut offline_panel = OrcaChartPanel::new("XAUUSD", "15", &theme);
    offline_panel.load_sample_bars();
    offline_panel.enable_default_monitor_studies();
    let ctx = egui::Context::default();
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(800.0, 480.0),
        )),
        ..Default::default()
    };
    ctx.run_ui(input, |ui| {
        offline_panel.show(ui);
    })
    .drop_without_applying_deltas();
    assert!(!offline_panel.has_feed());
    offline_panel.attach_feed(feed2);
    assert!(offline_panel.has_feed());
    assert!(!offline_panel.is_sample_data());
    assert!(!offline_panel.is_feed_paused());
}

#[test]
fn set_symbol_and_timeframe_while_feed_paused_preserves_sample_mode() {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("build runtime");
    let pia = Arc::new(orca_core::PiaService::default());
    let feed = Arc::new(OrcaDatafeed::new(rt.handle().clone(), pia, Arc::new(|| {})));
    let theme = OrcaTheme::default();

    let mut panel = OrcaChartPanel::new_with_feed("BTCUSDT_PERP", "5", &theme, feed);
    assert!(panel.has_feed());
    assert!(!panel.is_feed_paused());
    assert!(!panel.is_sample_data());

    panel.load_sample_bars();
    assert!(panel.is_feed_paused());
    assert!(panel.is_sample_data());

    panel.set_symbol_and_timeframe("ETHUSDT_PERP", "15");
    assert_eq!(panel.symbol(), "ETHUSDT_PERP");
    assert_eq!(panel.timeframe(), "15");
    assert!(panel.is_feed_paused());
    assert!(panel.is_sample_data());

    panel.resume_feed();
    assert!(!panel.is_feed_paused());
    assert!(!panel.is_sample_data());

    panel.load_sample_bars();
    assert!(panel.is_feed_paused());
    assert!(panel.is_sample_data());

    panel.set_bars(&[json!({
        "time": 1_700_000_100,
        "open": 3_000.0,
        "high": 3_050.0,
        "low": 2_980.0,
        "close": 3_020.0,
        "volume": 12.0
    })]);
    assert!(!panel.is_feed_paused());
    assert!(!panel.is_sample_data());
}

#[test]
fn chart_panel_supports_types_studies_drawings_persistence_markers_and_price_lines() {
    let theme = OrcaTheme::default();
    let mut panel = OrcaChartPanel::new("BTCUSDT_PERP", "5", &theme);
    panel.load_sample_bars();

    assert_eq!(panel.chart_type(), ChartType::Candles);
    panel.set_chart_type(ChartType::Heikin);
    assert_eq!(panel.chart_type(), ChartType::Heikin);

    let studies = OrcaChartPanel::available_studies();
    assert!(
        studies.len() > 50,
        "expected built-in study catalogue, got {}",
        studies.len()
    );
    let rsi_id = panel
        .add_study_by_name("RSI")
        .expect("RSI study should exist");
    assert!(panel
        .active_studies()
        .iter()
        .any(|(id, name)| *id == rsi_id && name == "RSI"));
    assert!(panel.remove_study(rsi_id));
    assert!(!panel.active_studies().iter().any(|(id, _)| *id == rsi_id));

    panel.set_drawing_tool(Some(DrawingToolType::TrendLine));
    assert_eq!(
        panel.active_drawing_tool(),
        Some(DrawingToolType::TrendLine)
    );
    panel.set_drawing_tool(None);
    assert_eq!(panel.active_drawing_tool(), None);

    let bar_time = panel.bars().last().expect("sample bars").time;
    panel
        .create_drawing(DrawingToolType::HorizontalLine, &[(bar_time, 95_000.0)])
        .expect("create_drawing should succeed");
    assert_eq!(panel.drawing_count(), 1);

    let exported = panel.export_drawings_json().expect("export drawings json");
    assert_eq!(panel.clear_chart_drawings(), 1);
    assert_eq!(panel.drawing_count(), 0);
    let _skipped = panel
        .import_drawings_json(&exported)
        .expect("import drawings json");
    assert_eq!(panel.drawing_count(), 1);

    panel.set_markers(vec![Marker::new(bar_time)]);
    panel.set_price_lines(vec![PriceLine::new(95_500.0, theme.accent())]);
}

#[test]
fn monitor_readonly_mode_disables_watermark_and_overlays_and_locks_drawings() {
    let theme = OrcaTheme::default();
    let mut panel = OrcaChartPanel::new("BTCUSDT_PERP", "5", &theme);
    panel.load_sample_bars();
    assert!(!panel.chart().config().show_watermark);
    assert!(!panel.chart().config().show_ohlc_info);
    assert!(!panel.chart().config().show_realtime_btn);
    assert_eq!(
        panel.chart().config().navigation_buttons,
        NavigationButtons::Never
    );

    let bar_time = panel.bars().last().expect("sample bars").time;
    panel.set_monitor_readonly(false);
    assert!(panel.chart().config().show_ohlc_info);
    assert_eq!(
        panel.chart().config().navigation_buttons,
        NavigationButtons::OnHover
    );

    panel
        .create_drawing(DrawingToolType::HorizontalLine, &[(bar_time, 95_000.0)])
        .expect("create_drawing");
    panel.set_drawing_tool(Some(DrawingToolType::TrendLine));
    assert!(!panel.chart().drawings().drawings[0].locked);

    panel.set_monitor_readonly(true);
    assert!(panel.active_drawing_tool().is_none());
    assert!(panel.chart().drawings().is_locked());
    assert!(!panel
        .chart()
        .drawings()
        .accepts_user_edits(&panel.chart().drawings().drawings[0]));
    assert!(
        !panel.chart().drawings().drawings[0].locked,
        "readonly mode must not mutate per-drawing locked flag"
    );

    panel.set_monitor_readonly(false);
    assert!(!panel.chart().drawings().is_locked());
    assert!(panel
        .chart()
        .drawings()
        .accepts_user_edits(&panel.chart().drawings().drawings[0]));
}

#[test]
fn sync_indicators_from_stored_loads_visible_f2_studies_and_clears_when_empty() {
    let theme = OrcaTheme::default();
    let mut panel = OrcaChartPanel::new("BTCUSDT_PERP", "5", &theme);
    assert!(panel.non_volume_study_badges().is_empty());

    let stored = vec![
        StoredIndicator {
            id: "ind-ema".to_string(),
            symbol: "BTCUSDT_PERP".to_string(),
            name: "EMA".to_string(),
            pane_id: "main".to_string(),
            calc_params_json: "[21]".to_string(),
            visible: true,
            styles_json: Some(r##"{"color":"#ffaa00"}"##.to_string()),
        },
        StoredIndicator {
            id: "ind-hidden".to_string(),
            symbol: "BTCUSDT_PERP".to_string(),
            name: "RSI".to_string(),
            pane_id: "sub".to_string(),
            calc_params_json: "[14]".to_string(),
            visible: false,
            styles_json: None,
        },
    ];
    panel.sync_indicators_from_stored(&stored);
    let badges = panel.non_volume_study_badges();
    assert_eq!(badges.len(), 1);
    assert_eq!(badges[0].0, "EMA(21)");

    panel.sync_indicators_from_stored(&[]);
    assert!(panel.non_volume_study_badges().is_empty());
}

#[test]
fn extract_and_sync_indicators_roundtrip_preserves_params_and_colors() {
    let theme = OrcaTheme::default();
    let mut f2_chart = ChartBuilder::new()
        .with_symbol("BTCUSDT_PERP")
        .with_timeframe(Timeframe::Min5)
        .with_theme(to_egui_charts_theme(&theme))
        .build();
    f2_chart.set_data(
        SeriesId::MAIN,
        sample_bars_for_symbol("BTCUSDT_PERP", "5", 60),
    );

    let factory = IndicatorFactory::new();
    let mut ema = factory.create("EMA").expect("EMA");
    let _ = ema.set_input("period", InputValue::Length(34));
    let custom_color = egui::Color32::from_rgb(0x12, 0xab, 0xef);
    ema.set_colors(vec![custom_color]);
    f2_chart.add_indicator(ema);

    let mut bb = factory.create("BB").expect("Bollinger Bands (BB)");
    let _ = bb.set_input("period", InputValue::Length(14));
    let bb_colors = vec![
        egui::Color32::from_rgb(0xff, 0x00, 0x66),
        egui::Color32::from_rgb(0xff, 0x99, 0x00),
        egui::Color32::from_rgb(0x00, 0xcc, 0xff),
    ];
    bb.set_colors(bb_colors.clone());
    f2_chart.add_indicator(bb);

    let mut rsi = factory.create("RSI").expect("RSI");
    let _ = rsi.set_input("period", InputValue::Length(9));
    f2_chart.add_indicator(rsi);

    let mut hidden_sma = factory.create("SMA").expect("SMA");
    hidden_sma.set_visible(false);
    f2_chart.add_indicator(hidden_sma);

    let extracted = extract_stored_indicators(&f2_chart, "BTCUSDT_PERP");
    assert_eq!(extracted.len(), 4);
    assert!(extracted.iter().any(|s| s.name == "EMA" && s.visible));
    assert!(extracted.iter().any(|s| s.name == "BB" && s.visible));
    assert!(extracted.iter().any(|s| s.name == "RSI" && s.visible));
    assert!(extracted.iter().any(|s| s.name == "SMA" && !s.visible));

    let mut f1_panel = OrcaChartPanel::new("BTCUSDT_PERP", "5", &theme);
    f1_panel.sync_indicators_from_stored(&extracted);
    let badges = f1_panel.non_volume_study_badges();
    assert_eq!(
        badges.len(),
        3,
        "hidden study must be omitted on F1 Monitor"
    );
    assert!(badges
        .iter()
        .any(|(name, col)| name == "EMA(34)" && *col == custom_color));

    let bb_on_f1 = f1_panel
        .chart()
        .indicators()
        .find(|(_, s)| {
            s.registered_name() == "BB" || s.name() == "BB" || s.name().contains("Bollinger")
        })
        .map(|(_, s)| s)
        .expect("Bollinger Bands (BB) synced to F1");
    assert_eq!(&bb_on_f1.colors()[..3], bb_colors.as_slice());
}

#[test]
fn alpha_preset_studies_are_user_removable_and_persist_dismissal() {
    let theme = OrcaTheme::default();
    let mut panel = OrcaChartPanel::new("BTCUSDT_PERP", "5", &theme);
    panel.load_sample_bars();
    panel.set_alpha_workspace(true);

    let before = panel.removable_studies(&[]);
    assert_eq!(before.len(), 4);
    assert!(before.iter().all(|(_, _, is_preset)| *is_preset));

    let (rsi_id, rsi_name, _) = before
        .iter()
        .find(|(_, name, _)| name == "RSI")
        .cloned()
        .expect("RSI preset present");
    assert!(panel.remove_study(rsi_id));
    assert_eq!(panel.removable_studies(&[]).len(), 3);
    assert!(panel.dismissed_alpha_preset_studies().contains(&rsi_name));

    // Re-syncing from DB keeps the dismissed preset removed
    panel.sync_indicators_from_stored(&[]);
    assert_eq!(panel.removable_studies(&[]).len(), 3);

    // Restoring presets brings all 4 back
    panel.restore_alpha_preset_studies();
    assert_eq!(panel.removable_studies(&[]).len(), 4);
    assert!(panel.dismissed_alpha_preset_studies().is_empty());
}

#[test]
fn create_styled_drawing_and_clear_ai_drawings_preserve_user_drawings() {
    let theme = OrcaTheme::default();
    let mut panel = OrcaChartPanel::new("BTCUSDT_PERP", "5", &theme);
    panel.load_sample_bars();
    let bars = panel.bars().to_vec();
    let t1 = bars[bars.len() - 20].time;
    let t2 = bars[bars.len() - 2].time;

    panel
        .create_drawing(DrawingToolType::HorizontalLine, &[(t1, 95_000.0)])
        .expect("manual user drawing");
    panel
        .create_styled_drawing(
            DrawingToolType::TrendLine,
            &[(t1, 94_000.0), (t2, 96_000.0)],
            Some([56, 189, 248, 255]),
            None,
            Some(LineStyle::Dashed),
            Some(1.5),
            Some("AI Trend".to_string()),
            Some("AI Trend".to_string()),
            Some(AI_DRAWING_GROUP.to_string()),
        )
        .expect("AI drawing");
    assert_eq!(panel.drawing_count(), 2);

    let cleared = panel.clear_ai_drawings();
    assert_eq!(cleared, 1);
    assert_eq!(panel.drawing_count(), 1);
}

#[test]
fn ai_drawings_stay_unlocked_in_readonly_and_auto_heal_legacy_locked_json() {
    let theme = OrcaTheme::default();
    let mut panel = OrcaChartPanel::new("XAUUSD", "15", &theme);
    panel.load_sample_bars();
    panel.set_alpha_workspace(true);
    let t1 = panel.bars()[panel.bars().len() - 10].time;

    panel
        .create_styled_drawing(
            DrawingToolType::HorizontalLine,
            &[(t1, 3_650.0)],
            Some([255, 158, 50, 255]),
            None,
            Some(LineStyle::Dashed),
            Some(1.5),
            Some("AI Level".to_string()),
            Some("AI Level".to_string()),
            Some(AI_DRAWING_GROUP.to_string()),
        )
        .expect("create AI drawing");

    // Exporting while in monitor readonly must preserve locked: false.
    panel.set_monitor_readonly(true);
    let exported = panel.export_drawings_json().expect("export drawings");
    let mut doc: Value = serde_json::from_str(&exported).expect("parse exported drawings");
    assert_eq!(
        doc["drawings"][0]["drawing"]["locked"].as_bool(),
        Some(false),
        "readonly export must not persist locked:true"
    );

    // Simulate legacy corrupted JSON where monitor_readonly wrote locked:true on AI drawings.
    doc["drawings"][0]["drawing"]["locked"] = Value::Bool(true);
    let corrupted = serde_json::to_string(&doc).expect("serialize corrupted drawings");
    assert!(corrupted.contains("\"locked\":true"));

    let mut restored = OrcaChartPanel::new("XAUUSD", "15", &theme);
    restored.load_sample_bars();
    restored.set_alpha_workspace(true);
    let (_, healed) = restored
        .import_drawings_json_and_heal(&corrupted)
        .expect("import corrupted drawings");
    assert_eq!(healed, 1);
    let d = &restored.chart().drawings().drawings[0];
    assert!(!d.locked);
    assert!(restored.chart().drawings().accepts_user_edits(d));

    // Selecting and deleting via delete_selected_drawings works.
    let id = d.id;
    restored.chart.drawings_mut().select(id);
    restored.delete_selected_drawings();
    assert_eq!(restored.drawing_count(), 0);

    // Even if an AI drawing is locked directly in memory, clear_ai_drawings still removes it.
    let locked_id = restored
        .create_styled_drawing(
            DrawingToolType::HorizontalLine,
            &[(t1, 3_660.0)],
            None,
            None,
            None,
            None,
            None,
            None,
            Some(AI_DRAWING_GROUP.to_string()),
        )
        .expect("create locked AI drawing");
    restored.chart.drawings_mut().drawings[0].locked = true;
    assert_eq!(restored.chart().drawings().drawings[0].id, locked_id);
    assert_eq!(restored.clear_ai_drawings(), 1);
    assert_eq!(restored.drawing_count(), 0);
}

#[test]
fn view_layout_captures_and_restores_studies_pane_stretches_zoom_and_scale_mode() {
    let theme = OrcaTheme::default();
    let mut panel = OrcaChartPanel::new("XAUUSD", "15", &theme);
    panel.load_sample_bars();
    panel.set_alpha_workspace(true);
    panel.set_chart_type(ChartType::Heikin);
    let rsi_id = panel
        .removable_studies(&[])
        .into_iter()
        .find(|(_, name, is_preset)| name == "RSI" && *is_preset)
        .map(|(id, _, _)| id)
        .expect("RSI preset present");
    assert!(panel.remove_study(rsi_id));
    assert!(panel.add_study_by_name("MACD").is_some());
    panel.apply_pane_stretches(&[4.25, 1.75]);
    panel.chart.apply_synced_time_scale(11.5, 6.25);
    panel.chart.config_mut().show_volume = false;
    panel.chart.config_mut().volume_height_fraction = 0.16;
    panel.set_price_scale_mode(PriceScaleMode::Logarithmic);

    let captured = panel.capture_view_layout(&[]);
    assert_eq!(captured.chart_type, "Heikin");
    assert!(captured.alpha_preset);
    assert!(captured
        .dismissed_preset_studies
        .contains(&"RSI".to_string()));
    assert!(captured.studies.iter().any(|s| s.name == "MACD"));
    assert_eq!(captured.show_volume, Some(false));
    assert_eq!(captured.price_scale_mode.as_deref(), Some("Logarithmic"));
    assert!((captured.bar_spacing.unwrap_or(0.0) - 11.5).abs() < 1e-3);
    assert!((captured.right_offset.unwrap_or(0.0) - 6.25).abs() < 1e-3);
    assert!((captured.volume_height_fraction.unwrap_or(0.0) - 0.16).abs() < 1e-3);
    assert!((captured.pane_stretches[0] - 4.25).abs() < 1e-3);
    assert!((captured.pane_stretches[1] - 1.75).abs() < 1e-3);

    let mut restored = OrcaChartPanel::new("XAUUSD", "15", &theme);
    restored.set_alpha_workspace(true);
    restored.load_sample_bars();
    restored.apply_view_layout(&captured, true);

    assert_eq!(restored.chart_type(), ChartType::Heikin);
    assert!(restored.alpha_preset());
    let studies = restored.removable_studies(&[]);
    assert!(studies.iter().any(|(_, n, p)| n == "MACD" && !*p));
    assert!(!studies.iter().any(|(_, n, p)| n == "RSI" && *p));
    assert!(!restored.chart.config().show_volume);
    assert!((restored.chart.config().volume_height_fraction - 0.16).abs() < 1e-3);
    assert_eq!(restored.price_scale_mode(), PriceScaleMode::Logarithmic);
    let stretches = restored.pane_stretches();
    assert!((stretches[0] - 4.25).abs() < 1e-3);
    assert!((stretches[1] - 1.75).abs() < 1e-3);
    let (bs, ro) = restored.chart.get_time_scale_state();
    assert!((bs - 11.5).abs() < 1e-3);
    assert!((ro - 6.25).abs() < 1e-3);
}

#[test]
fn legend_logo_texture_replaces_initial_disc_in_alpha_chart() {
    let bytes = crate::views::monitor::logos::load_local_logo_bytes("XAUUSD", None)
        .expect("bundled XAUUSD.png available");
    let color_image = crate::views::monitor::logos::decode_circular_logo(
        &bytes,
        crate::views::monitor::logos::LOGO_DECODE_SIZE,
    )
    .expect("decode XAUUSD logo");

    let ctx = egui::Context::default();
    let tex = ctx.load_texture("xauusd-logo", color_image, egui::TextureOptions::LINEAR);
    let theme = OrcaTheme::default();
    let mut panel = OrcaChartPanel::new("XAUUSD", "15", &theme);
    panel.load_sample_bars();
    panel.set_alpha_workspace(true);
    panel.set_legend_logo(Some(&tex));

    let out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(960.0, 540.0),
            )),
            ..Default::default()
        },
        |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let _ = panel.show(ui);
            });
        },
    );
    let shapes_dbg = format!("{:?}", out.shapes);
    let tex_id_dbg = format!("{:?}", tex.id());
    out.drop_without_applying_deltas();
    assert!(
        shapes_dbg.contains(&tex_id_dbg),
        "expected legend shapes to draw texture {tex_id_dbg}"
    );
}

#[test]
fn egui_charts_theme_disables_sticky_focus_ring() {
    let mut theme = OrcaTheme::default();
    assert_eq!(
        to_egui_charts_theme(&theme).ui.focus,
        egui::Color32::TRANSPARENT
    );
    theme.set_preference(ThemePreference::Light);
    assert_eq!(
        to_egui_charts_theme(&theme).ui.focus,
        egui::Color32::TRANSPARENT
    );
}
