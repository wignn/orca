use std::sync::Arc;

use serde_json::{json, Value};

use super::{
    analysis::compute_technical_analysis,
    provider::{parse_provider_body, provider_endpoint, split_thought_and_content},
    runner::{
        build_chat_request_body, build_chat_wire_tools, build_responses_request_body,
        build_responses_wire_tools, is_missing_tools_history_error,
        synthesize_budget_fallback_report,
    },
    tools::{ai_tool_definitions, build_institutional_system_prompt, execute_local_tool},
    AgentProtocol, AgentToolCallTrace, AgentTurnContext, AiAgentConfig, AiChartCommand,
    BarSnapshot, ChartPaneContext,
};

#[test]
fn provider_endpoint_enforces_https_and_rejects_embedded_credentials() {
    assert_eq!(
        provider_endpoint("https://api.openai.com/v1", AgentProtocol::Chat, None).unwrap(),
        "https://api.openai.com/v1/chat/completions"
    );
    assert_eq!(
        provider_endpoint(
            "https://api.openai.com/v1/responses/",
            AgentProtocol::Responses,
            None
        )
        .unwrap(),
        "https://api.openai.com/v1/responses"
    );
    assert!(provider_endpoint("http://localhost:11434/v1", AgentProtocol::Chat, None).is_ok());
    assert!(provider_endpoint("http://192.168.1.5:8080/v1", AgentProtocol::Chat, None).is_err());
    assert!(provider_endpoint(
        "http://192.168.1.5:8080/v1",
        AgentProtocol::Chat,
        Some("http://192.168.1.5:8080")
    )
    .is_ok());
    assert!(provider_endpoint(
        "https://user:pass@api.openai.com/v1",
        AgentProtocol::Chat,
        None
    )
    .is_err());
    assert!(provider_endpoint(
        "https://api.openai.com/v1?key=abc",
        AgentProtocol::Chat,
        None
    )
    .is_err());
}

#[test]
fn parse_provider_body_supports_json_and_sse_tool_calls() {
    let sse = "\
data: {\"choices\":[{\"delta\":{\"content\":\"<think>plan</think>\",\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"function\":{\"name\":\"compute_\",\"arguments\":\"{\\\"look\"}}]}}]}\n\
data: {\"choices\":[{\"finish_reason\":\"tool_calls\",\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"name\":\"technical_analysis\",\"arguments\":\"back\\\":60}\"}}]}}]}\n\
data: [DONE]\n";
    let parsed = parse_provider_body(sse).expect("SSE parses");
    let msg = parsed.pointer("/choices/0/message").unwrap();
    assert_eq!(
        msg.pointer("/tool_calls/0/function/name")
            .and_then(Value::as_str),
        Some("compute_technical_analysis")
    );
    assert_eq!(
        msg.pointer("/tool_calls/0/function/arguments")
            .and_then(Value::as_str),
        Some("{\"lookback\":60}")
    );
    let (thought, visible) = split_thought_and_content(msg["content"].as_str().unwrap());
    assert_eq!(thought.as_deref(), Some("plan"));
    assert!(visible.is_empty());
}

#[test]
fn compute_technical_analysis_detects_swings_fvg_ob_and_indicators() {
    let mut bars = Vec::new();
    let base_ts = 1_700_000_000_i64;
    // Construct 60 bars with clear swings, an opposite bar followed by displacement up (OB + FVG)
    for i in 0..60 {
        let phase = (i % 12) as f64;
        let wave = if phase <= 6.0 { phase } else { 12.0 - phase };
        let o = 100.0 + (i as f64) * 0.25 + wave;
        let c = o + if i == 54 {
            -0.8
        } else if i == 55 {
            4.5
        } else if i == 56 {
            3.5
        } else {
            0.4
        };
        let h = o.max(c) + 0.6;
        let l = o.min(c) - 0.6;
        bars.push(BarSnapshot {
            timestamp_secs: base_ts + (i as i64) * 300,
            open: o,
            high: h,
            low: l,
            close: c,
            volume: 150.0 + (i as f64) * 3.0,
        });
    }
    // Create explicit wide bullish FVG between bar 54 and bar 56
    bars[54].high = 114.0;
    bars[55].open = 113.8;
    bars[55].close = 119.5;
    bars[55].low = 113.5;
    bars[55].high = 119.8;
    bars[56].low = 116.5;
    bars[56].high = 122.0;
    bars[56].close = 121.0;

    let out = compute_technical_analysis(&bars, "BTCUSDT_PERP", "5", 100);
    assert_eq!(out["available"], json!(true));
    assert!(out["indicators"]["rsi14"].as_f64().is_some());
    assert!(out["indicators"]["atr14"].as_f64().unwrap() > 0.0);
    assert!(!out["swingHighs"].as_array().unwrap().is_empty());
    assert!(!out["swingLows"].as_array().unwrap().is_empty());
    assert!(!out["fairValueGaps"].as_array().unwrap().is_empty());
}

#[test]
fn institutional_system_prompt_is_grounded_and_free_of_slop() {
    let ctx = AgentTurnContext {
        symbol: "BTCUSDT_PERP".to_string(),
        timeframe: "5".to_string(),
        bars: Vec::new(),
        tick_price: None,
        bid_ask: None,
        orderbook_summary: Some(json!({ "bestBid": 95000.0, "bestAsk": 95001.0 })),
        news_headlines: vec!["[Reuters] Fed holds rates steady".to_string()],
        fear_greed: Some((62.0, "Greed".to_string())),
        us_liquidity: Some(json!({ "score": 58.0, "label": "Neutral" })),
        active_indicators: Vec::new(),
        available_indicators: Vec::new(),
        drawings_summary: Vec::new(),
        symbols_sample: Vec::new(),
        layout_mode: "1x1".to_string(),
        active_slot: 1,
        visible_charts: Vec::new(),
    };
    let prompt = build_institutional_system_prompt(&ctx, true, "Focus on NY session sweeps.");
    for needle in [
        "compute_technical_analysis",
        "orderbook=loaded",
        "news=1",
        "fearGreed=loaded",
        "usLiquidity=loaded",
        "dealingRange",
        "fairValueGaps",
        "orderBlocks",
        "suggestedFutureEndTs",
        "WAIT / NO-TRADE",
        "ATR buffer",
        "R:R >= 1.5",
        "ta.ema",
        "plot(",
        "buy(sl=..., tp=...)",
        "sell(sl=..., tp=...)",
        "COMMITTEE DEEP REVIEW",
        "ADVERSARIAL RISK / INVALIDATION",
        "Focus on NY session sweeps.",
    ] {
        assert!(prompt.contains(needle), "missing `{needle}` in prompt");
    }
    assert!(!prompt.contains("🚀"));
    assert!(!prompt.contains('—'));
}

#[test]
fn final_round_payload_omits_tools_for_chat_and_responses() {
    let cfg = AiAgentConfig::default();
    let defs = ai_tool_definitions();
    let chat_tools = build_chat_wire_tools(&defs);
    let resp_tools = build_responses_wire_tools(&defs);
    let msgs = vec![json!({ "role": "user", "content": "Analyze" })];

    let chat_normal = build_chat_request_body(&cfg, &msgs, &chat_tools, true, false);
    assert!(chat_normal.get("tools").is_some());
    assert_eq!(chat_normal["tool_choice"], json!("auto"));

    let chat_final = build_chat_request_body(&cfg, &msgs, &chat_tools, false, false);
    assert!(chat_final.get("tools").is_none());
    assert!(chat_final.get("tool_choice").is_none());

    let chat_fallback = build_chat_request_body(&cfg, &msgs, &chat_tools, true, true);
    assert!(chat_fallback.get("tools").is_some());
    assert_eq!(chat_fallback["tool_choice"], json!("none"));

    let resp_final = build_responses_request_body(&cfg, "sys", &msgs, &resp_tools, false, false);
    assert!(resp_final.get("tools").is_none());
    assert!(resp_final.get("tool_choice").is_none());

    assert!(is_missing_tools_history_error(
        "HTTP 400 Invalid parameter: `tools` is required when `tool` messages are present"
    ));
    assert!(!is_missing_tools_history_error("HTTP 429 rate limited"));
}

#[test]
fn budget_fallback_report_summarizes_ta_and_plotted_overlays() {
    let ctx = AgentTurnContext {
        symbol: "BTCUSDT_PERP".to_string(),
        timeframe: "5".to_string(),
        bars: Vec::new(),
        tick_price: None,
        bid_ask: None,
        orderbook_summary: None,
        news_headlines: Vec::new(),
        fear_greed: None,
        us_liquidity: None,
        active_indicators: Vec::new(),
        available_indicators: Vec::new(),
        drawings_summary: Vec::new(),
        symbols_sample: Vec::new(),
        layout_mode: "1x1".to_string(),
        active_slot: 1,
        visible_charts: Vec::new(),
    };
    let calls = vec![
        AgentToolCallTrace {
            id: "c1".into(),
            name: "compute_technical_analysis".into(),
            args: json!({ "lookback": 180 }),
            result: Some(json!({
                "currentPrice": 95120.5,
                "trend": "bullish",
                "indicators": { "ema20": 94800.0, "ema50": 93900.0, "rsi14": 61.4, "atr14": 310.2 },
                "dealingRange": { "zoneLocation": "premium", "equilibrium50": 94000.0 },
                "fairValueGaps": [{}],
                "orderBlocks": [{}, {}]
            })),
            is_error: false,
            duration_ms: 4,
        },
        AgentToolCallTrace {
            id: "c2".into(),
            name: "draw_horizontal_level".into(),
            args: json!({ "price": 95500.0, "kind": "resistance", "label": "BSL" }),
            result: Some(json!({ "plotted": "horizontal_level" })),
            is_error: false,
            duration_ms: 2,
        },
    ];

    let id_report =
        synthesize_budget_fallback_report(&ctx, "Tolong petakan struktur BTC sekarang", &calls);
    assert!(id_report.contains("BTCUSDT_PERP (5)"));
    assert!(id_report.contains("95120.50"));
    assert!(id_report.contains("draw_horizontal_level (BSL)"));
    assert!(id_report.contains("Batas keamanan tool per giliran tercapai"));

    let en_report = synthesize_budget_fallback_report(&ctx, "Map key levels and structure", &calls);
    assert!(en_report.contains("Per-turn tool safety budget was reached"));
    assert!(en_report.contains("draw_horizontal_level (BSL)"));
}

fn make_bars(start_price: f64, step: f64, base_ts: i64, count: usize) -> Vec<BarSnapshot> {
    (0..count)
        .map(|i| {
            let p = start_price + (i as f64) * step;
            BarSnapshot {
                timestamp_secs: base_ts + (i as i64) * 300,
                open: p - 0.5,
                high: p + 1.5,
                low: p - 1.2,
                close: p + 0.4,
                volume: 100.0 + (i as f64) * 2.0,
            }
        })
        .collect()
}

#[test]
fn multi_chart_context_prompts_and_tools_cover_all_four_visible_panes() {
    let panes = vec![
        ChartPaneContext {
            slot: 1,
            symbol: "XAUUSD".to_string(),
            timeframe: "15".to_string(),
            chart_type: "Candles".to_string(),
            is_active: false,
            bars: make_bars(2600.0, 1.0, 1_700_000_000, 40),
            tick_price: Some(2645.0),
            bid_ask: Some((2644.8, 2645.2)),
            active_indicators: vec!["EMA".to_string()],
            drawings_summary: vec![json!({"id": 1, "group": "orca_ai", "label": "Old XAU"})],
        },
        ChartPaneContext {
            slot: 2,
            symbol: "BTCUSDT_PERP".to_string(),
            timeframe: "60".to_string(),
            chart_type: "Heikin".to_string(),
            is_active: true,
            bars: make_bars(90_000.0, 50.0, 1_700_000_000, 40),
            tick_price: Some(92_100.0),
            bid_ask: Some((92_099.0, 92_101.0)),
            active_indicators: vec!["RSI".to_string()],
            drawings_summary: vec![json!({"id": 2, "group": "orca_ai", "label": "Old BTC"})],
        },
        ChartPaneContext {
            slot: 3,
            symbol: "ETHUSDT_PERP".to_string(),
            timeframe: "240".to_string(),
            chart_type: "Candles".to_string(),
            is_active: false,
            bars: make_bars(3100.0, 4.0, 1_700_000_000, 40),
            tick_price: Some(3265.0),
            bid_ask: Some((3264.5, 3265.5)),
            active_indicators: vec!["MACD".to_string()],
            drawings_summary: vec![json!({"id": 3, "group": "user", "label": "Manual ETH"})],
        },
        ChartPaneContext {
            slot: 4,
            symbol: "SOLUSDT_PERP".to_string(),
            timeframe: "5".to_string(),
            chart_type: "Line".to_string(),
            is_active: false,
            bars: make_bars(180.0, 0.5, 1_700_000_000, 40),
            tick_price: Some(201.5),
            bid_ask: Some((201.4, 201.6)),
            active_indicators: vec!["VWAP".to_string()],
            drawings_summary: Vec::new(),
        },
    ];

    let mut ctx = AgentTurnContext {
        symbol: "BTCUSDT_PERP".to_string(),
        timeframe: "60".to_string(),
        bars: panes[1].bars.clone(),
        tick_price: panes[1].tick_price,
        bid_ask: panes[1].bid_ask,
        orderbook_summary: None,
        news_headlines: Vec::new(),
        fear_greed: None,
        us_liquidity: None,
        active_indicators: panes[1].active_indicators.clone(),
        available_indicators: vec!["RSI".to_string(), "EMA".to_string()],
        drawings_summary: panes[1].drawings_summary.clone(),
        symbols_sample: Vec::new(),
        layout_mode: "2x2".to_string(),
        active_slot: 2,
        visible_charts: panes,
    };

    let prompt = build_institutional_system_prompt(&ctx, false, "");
    assert!(prompt.contains("2x2"));
    assert!(prompt.contains("4 visible charts"));
    for needle in [
        "Chart #1: XAUUSD",
        "Chart #2: BTCUSDT_PERP",
        "Chart #3: ETHUSDT_PERP",
        "Chart #4: SOLUSDT_PERP",
        "[ACTIVE]",
        "allPanes: true",
        "Same-symbol multi-timeframe layout",
        "Multi-asset layout",
        "NEVER mix timestamps or prices",
    ] {
        assert!(prompt.contains(needle), "missing `{needle}` in prompt");
    }

    let events = crate::EventSink::new(Arc::new(|| {}));

    let all_ta = execute_local_tool(
        "compute_technical_analysis",
        &json!({ "allPanes": true, "lookback": 40 }),
        &mut ctx,
        "Analisa semua chart",
        7,
        &events,
    )
    .expect("allPanes TA succeeds");
    assert_eq!(all_ta["visibleChartCount"], json!(4));
    let ta_panes = all_ta["panes"].as_array().expect("panes array");
    assert_eq!(ta_panes.len(), 4);
    assert_eq!(ta_panes[0]["slot"], json!(1));
    assert_eq!(ta_panes[0]["symbol"], json!("XAUUSD"));
    assert_eq!(ta_panes[2]["slot"], json!(3));
    assert_eq!(ta_panes[2]["symbol"], json!("ETHUSDT_PERP"));
    assert!(ta_panes[3]["currentPrice"].as_f64().unwrap() < 250.0);

    let pane3_ta = execute_local_tool(
        "compute_technical_analysis",
        &json!({ "slot": 3, "lookback": 40 }),
        &mut ctx,
        "Cek chart 3",
        7,
        &events,
    )
    .expect("slot 3 TA succeeds");
    assert_eq!(pane3_ta["slot"], json!(3));
    assert_eq!(pane3_ta["symbol"], json!("ETHUSDT_PERP"));

    let bad_slot = execute_local_tool(
        "compute_technical_analysis",
        &json!({ "slot": 5 }),
        &mut ctx,
        "Cek chart 5",
        7,
        &events,
    );
    assert!(bad_slot.is_err());

    let state = execute_local_tool(
        "get_chart_state",
        &json!({}),
        &mut ctx,
        "status",
        7,
        &events,
    )
    .expect("get_chart_state succeeds");
    assert_eq!(state["visibleChartCount"], json!(4));
    let vis = state["visibleCharts"].as_array().expect("visibleCharts");
    assert_eq!(vis.len(), 4);
    assert_eq!(vis[2]["activeIndicators"], json!(["MACD"]));
    assert_eq!(vis[2]["drawings"][0]["label"], json!("Manual ETH"));

    let snap = execute_local_tool(
        "get_market_snapshot",
        &json!({ "allPanes": true }),
        &mut ctx,
        "quotes",
        7,
        &events,
    )
    .expect("allPanes market snapshot succeeds");
    assert_eq!(snap["panes"].as_array().unwrap().len(), 4);
    assert_eq!(snap["panes"][0]["price"], json!(2645.0));

    let draw_res = execute_local_tool(
        "draw_horizontal_level",
        &json!({ "price": 3200.0, "kind": "resistance", "slot": 3 }),
        &mut ctx,
        "gambar level di chart 3",
        7,
        &events,
    )
    .expect("draw on slot 3 succeeds");
    assert_eq!(draw_res["slot"], json!(3));

    let clear_res = execute_local_tool(
        "clear_ai_drawings",
        &json!({ "allPanes": true }),
        &mut ctx,
        "bersihkan overlay AI",
        7,
        &events,
    )
    .expect("clear allPanes succeeds");
    assert_eq!(clear_res["slots"], json!([1, 2, 3, 4]));
    assert_eq!(ctx.visible_charts[0].drawings_summary.len(), 0);
    assert_eq!(ctx.visible_charts[2].drawings_summary.len(), 1);

    let drained = events.drain();
    let mut draw_slots = Vec::new();
    let mut clear_slots = Vec::new();
    for ev in drained {
        if let crate::CoreEvent::AiAgentChartCommand { slot, command, .. } = ev {
            match command {
                AiChartCommand::HorizontalLevel { .. } => draw_slots.push(slot),
                AiChartCommand::ClearAiDrawings => clear_slots.push(slot),
                _ => {}
            }
        }
    }
    assert_eq!(draw_slots, vec![Some(3)]);
    assert_eq!(clear_slots, vec![Some(1), Some(2), Some(3), Some(4)]);
}

#[test]
fn enhanced_ai_drawing_tools_and_system_prompt_cover_full_toolkit() {
    let mut ctx = AgentTurnContext {
        symbol: "BTCUSDT_PERP".to_string(),
        timeframe: "15".to_string(),
        bars: make_bars(90_000.0, 20.0, 1_700_000_000, 40),
        tick_price: Some(90_800.0),
        bid_ask: None,
        orderbook_summary: None,
        news_headlines: Vec::new(),
        fear_greed: None,
        us_liquidity: None,
        active_indicators: Vec::new(),
        available_indicators: vec!["EMA".to_string()],
        drawings_summary: Vec::new(),
        symbols_sample: Vec::new(),
        layout_mode: "1x1".to_string(),
        active_slot: 1,
        visible_charts: Vec::new(),
    };
    let prompt = build_institutional_system_prompt(&ctx, false, "");
    for needle in [
        "COMPLETE VISUAL TOOLKIT MATRIX",
        "draw_shape_or_tool",
        "draw_position_rr",
        "Short",
        "Long",
        "orca_ai",
    ] {
        assert!(prompt.contains(needle), "missing `{needle}` in prompt");
    }
    assert!(!prompt.contains("🚀"));

    let events = crate::EventSink::new(Arc::new(|| {}));
    let t0 = 1_700_000_000_i64;

    // Expanded Fibonacci / Gann (3-pt channel + 2-pt gann_box)
    execute_local_tool(
        "draw_fibonacci",
        &json!({
            "kind": "channel",
            "ts1": t0, "price1": 90000.0,
            "ts2": t0 + 300, "price2": 90500.0,
            "ts3": t0 + 600, "price3": 90200.0,
        }),
        &mut ctx,
        "gambar fib channel",
        1,
        &events,
    )
    .expect("fib channel works");
    assert!(execute_local_tool(
        "draw_fibonacci",
        &json!({ "kind": "wedge", "ts1": t0, "price1": 90000.0, "ts2": t0 + 300, "price2": 90500.0 }),
        &mut ctx,
        "gambar fib wedge",
        1,
        &events,
    )
    .is_err());

    // Expanded Channel / Pitchfork
    execute_local_tool(
        "draw_channel",
        &json!({
            "kind": "schiff_pitchfork",
            "ts1": t0, "price1": 90000.0,
            "ts2": t0 + 300, "price2": 90500.0,
            "ts3": t0 + 600, "price3": 90100.0,
        }),
        &mut ctx,
        "gambar schiff pitchfork",
        1,
        &events,
    )
    .expect("schiff pitchfork works");

    // Pattern triangle now expects 4 points (matching egui-charts)
    let pts4 = json!([
        {"ts": t0, "price": 90000.0},
        {"ts": t0 + 300, "price": 90500.0},
        {"ts": t0 + 600, "price": 90100.0},
        {"ts": t0 + 900, "price": 90400.0},
    ]);
    execute_local_tool(
        "draw_pattern",
        &json!({ "pattern": "triangle", "points": pts4 }),
        &mut ctx,
        "gambar triangle pattern",
        1,
        &events,
    )
    .expect("4-pt triangle pattern works");

    // Volume anchor anchored_vp
    execute_local_tool(
        "draw_volume_anchor",
        &json!({ "kind": "anchored_vp", "ts1": t0, "price1": 90000.0 }),
        &mut ctx,
        "gambar anchored vp",
        1,
        &events,
    )
    .expect("anchored_vp works");

    // Annotations: table, icon, sticker, note, price_note
    execute_local_tool(
        "draw_annotation",
        &json!({ "kind": "table", "ts": t0, "price": 90100.0, "text": "Key\tVal\nBias\tBull" }),
        &mut ctx,
        "plot table",
        1,
        &events,
    )
    .expect("table annotation works");
    execute_local_tool(
        "draw_annotation",
        &json!({ "kind": "sticker", "ts": t0, "price": 90100.0, "text": "sticker:bull", "fontSize": 72 }),
        &mut ctx,
        "plot sticker",
        1,
        &events,
    )
    .expect("sticker annotation works");
    assert!(execute_local_tool(
        "draw_annotation",
        &json!({ "kind": "sticker", "ts": t0, "price": 90100.0, "text": "invalid" }),
        &mut ctx,
        "plot sticker",
        1,
        &events,
    )
    .is_err());
    execute_local_tool(
        "draw_annotation",
        &json!({ "kind": "note", "ts": t0, "price": 90000.0, "targetTs": t0 + 600, "targetPrice": 90200.0, "text": "OB Sweep" }),
        &mut ctx,
        "plot note",
        1,
        &events,
    )
    .expect("2-pt note works");

    // Universal draw_shape_or_tool across tricky anchor counts
    for (tool, pts) in [
        (
            "forecast",
            json!([{"ts": t0, "price": 90000.0}, {"ts": t0 + 600, "price": 91000.0}]),
        ),
        (
            "bars_pattern",
            json!([{"ts": t0, "price": 90000.0}, {"ts": t0 + 300, "price": 90500.0}, {"ts": t0 + 600, "price": 90200.0}]),
        ),
        (
            "curve",
            json!([{"ts": t0, "price": 90000.0}, {"ts": t0 + 300, "price": 90400.0}, {"ts": t0 + 600, "price": 90200.0}]),
        ),
        (
            "double_curve",
            json!([{"ts": t0, "price": 90000.0}, {"ts": t0 + 300, "price": 90500.0}, {"ts": t0 + 600, "price": 90100.0}, {"ts": t0 + 900, "price": 90600.0}]),
        ),
        (
            "price_range",
            json!([{"ts": t0, "price": 90000.0}, {"ts": t0 + 600, "price": 90800.0}]),
        ),
        (
            "polyline",
            json!([{"ts": t0, "price": 90000.0}, {"ts": t0 + 300, "price": 90200.0}, {"ts": t0 + 600, "price": 90100.0}]),
        ),
    ] {
        execute_local_tool(
            "draw_shape_or_tool",
            &json!({ "tool": tool, "points": pts }),
            &mut ctx,
            "gambar shape",
            1,
            &events,
        )
        .unwrap_or_else(|err| panic!("{tool} failed: {err}"));
    }

    // Reject cursors and host media
    for rejected in ["eraser", "cross_cursor", "image", "tweet", "idea"] {
        let res = execute_local_tool(
            "draw_shape_or_tool",
            &json!({ "tool": rejected, "points": [{"ts": t0, "price": 90000.0}] }),
            &mut ctx,
            "gambar",
            1,
            &events,
        );
        assert!(res.is_err(), "{rejected} should be rejected");
    }

    // Reject inverted Short Position ordering in draw_shape_or_tool
    let bad_short = execute_local_tool(
        "draw_shape_or_tool",
        &json!({
            "tool": "short_pos",
            "points": [
                {"ts": t0, "price": 90000.0},
                {"ts": t0 + 600, "price": 91000.0},
                {"ts": t0 + 600, "price": 89000.0},
            ]
        }),
        &mut ctx,
        "plot short",
        1,
        &events,
    );
    assert!(bad_short.is_err());

    let emitted = events.drain();
    assert!(emitted.iter().any(|ev| matches!(
        ev,
        crate::CoreEvent::AiAgentChartCommand {
            command: AiChartCommand::GenericDrawing { tool, .. },
            ..
        } if tool == "bars_pattern"
    )));
}
