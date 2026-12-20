use serde_json::{json, Value};

use crate::EventSink;

use super::{
    analysis::{compute_technical_analysis, compute_technical_analysis_with_recent},
    AgentTurnContext, AiChartCommand,
};
pub fn ai_tool_definitions() -> Vec<Value> {
    let slot_prop = json!({
        "type": "integer",
        "description": "Optional 1-based visible chart pane number (#1..#4). Omit to target the active focused pane."
    });
    vec![
        json!({
            "name": "get_market_snapshot",
            "description": "Read live price, best bid/ask, spread, and orderbook imbalance for a visible chart pane, or pass allPanes=true to inspect all displayed panes.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "symbol": { "type": "string", "description": "Optional ticker symbol matching a visible pane" },
                    "slot": slot_prop.clone(),
                    "allPanes": { "type": "boolean", "description": "True to return live quote snapshots for all visible charts in one call" }
                }
            }
        }),
        json!({
            "name": "compute_technical_analysis",
            "description": "Compute OHLCV technical structure: EMA(20/50/200), RSI(14), ATR(14), Bollinger Bands, VWAP, 3-bar swing highs/lows with exact UNIX timestamps, BOS/CHoCH, Fair Value Gaps (FVG), Order Blocks (OB), EQH/EQL liquidity pools, dealing range Premium/Discount levels, and recent candles. Pass `slot` (#1..#4) for a specific pane or `allPanes: true` to analyze all visible charts in one call.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "lookback": { "type": "integer", "description": "Number of recent bars to analyze (20..500, default 180)" },
                    "slot": slot_prop.clone(),
                    "allPanes": { "type": "boolean", "description": "True to compute technical analysis for every visible chart pane in one call" }
                }
            }
        }),
        json!({
            "name": "get_news_and_macro_context",
            "description": "Read recent market news headlines, Crypto Fear & Greed sentiment, and US net liquidity telemetry currently loaded in the terminal.",
            "inputSchema": {
                "type": "object",
                "properties": {}
            }
        }),
        json!({
            "name": "get_chart_state",
            "description": "Inspect layout mode, active slot, and every visible chart pane's symbol, timeframe, chart type, active indicators, drawings (AI vs user), plus available indicator names.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "slot": slot_prop.clone()
                }
            }
        }),
        json!({
            "name": "clear_ai_drawings",
            "description": "Remove previously plotted ORCA AI drawings on the target visible chart pane (or all visible panes when allPanes=true) while preserving all manual user drawings.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "slot": slot_prop.clone(),
                    "allPanes": { "type": "boolean", "description": "True to clear ORCA AI overlays on every visible chart pane" }
                }
            }
        }),
        json!({
            "name": "draw_horizontal_level",
            "description": "Plot a horizontal Support, Resistance, Pivot, BOS, CHoCH, or Liquidity Pool line on the chart.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "price": { "type": "number", "description": "Price level" },
                    "kind": { "type": "string", "enum": ["support", "resistance", "pivot", "liquidity", "structure"], "description": "Semantic role of the level" },
                    "label": { "type": "string", "description": "Short desk label e.g. 'PDH / BSL' or 'BOS 95,400'" },
                    "timestamp": { "type": "integer", "description": "Anchor UNIX seconds timestamp when ray=true (optional)" },
                    "ray": { "type": "boolean", "description": "True to draw a HorizontalRay rightward from timestamp; false for full-width HorizontalLine" },
                    "color": { "type": "string", "description": "Optional hex #RRGGBB" },
                    "lineStyle": { "type": "string", "enum": ["solid", "dashed", "dotted"], "description": "Line stroke pattern" },
                    "slot": slot_prop.clone()
                },
                "required": ["price", "kind"]
            }
        }),
        json!({
            "name": "draw_trendline",
            "description": "Plot a TrendLine, Ray, or ExtendedLine connecting two exact bar timestamps and prices.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "ts1": { "type": "integer", "description": "Start bar UNIX seconds" },
                    "price1": { "type": "number", "description": "Start anchor price" },
                    "ts2": { "type": "integer", "description": "End bar UNIX seconds (must differ from ts1)" },
                    "price2": { "type": "number", "description": "End anchor price" },
                    "mode": { "type": "string", "enum": ["segment", "ray", "extended"], "description": "Line extension mode" },
                    "label": { "type": "string", "description": "Short label" },
                    "color": { "type": "string", "description": "Optional hex #RRGGBB" },
                    "lineStyle": { "type": "string", "enum": ["solid", "dashed", "dotted"] },
                    "slot": slot_prop.clone()
                },
                "required": ["ts1", "price1", "ts2", "price2"]
            }
        }),
        json!({
            "name": "draw_zone",
            "description": "Plot a translucent institutional box on the chart for Demand, Supply, Order Block (OB), Fair Value Gap (FVG), Breaker, or Dealing Range.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "ts1": { "type": "integer", "description": "Start UNIX seconds" },
                    "price1": { "type": "number", "description": "First price bound" },
                    "ts2": { "type": "integer", "description": "End UNIX seconds (can use suggestedFutureEndTs; must differ from ts1)" },
                    "price2": { "type": "number", "description": "Second price bound" },
                    "kind": { "type": "string", "enum": ["demand", "supply", "order_block_bull", "order_block_bear", "fvg_bull", "fvg_bear", "breaker", "range"] },
                    "label": { "type": "string", "description": "Zone label e.g. '1H Bull OB' or 'Bear FVG'" },
                    "color": { "type": "string", "description": "Optional hex #RRGGBB" },
                    "slot": slot_prop.clone()
                },
                "required": ["ts1", "price1", "ts2", "price2", "kind"]
            }
        }),
        json!({
            "name": "draw_fibonacci",
            "description": "Plot Fibonacci Retracement (2 anchors: swing start to swing end) or Trend-Based Fibonacci Extension (3 anchors).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "kind": { "type": "string", "enum": ["retracement", "extension"] },
                    "ts1": { "type": "integer", "description": "Anchor 1 UNIX seconds" },
                    "price1": { "type": "number", "description": "Anchor 1 price" },
                    "ts2": { "type": "integer", "description": "Anchor 2 UNIX seconds" },
                    "price2": { "type": "number", "description": "Anchor 2 price" },
                    "ts3": { "type": "integer", "description": "Anchor 3 UNIX seconds (required for extension)" },
                    "price3": { "type": "number", "description": "Anchor 3 price (required for extension)" },
                    "label": { "type": "string", "description": "Optional label" },
                    "color": { "type": "string", "description": "Optional hex #RRGGBB" },
                    "slot": slot_prop.clone()
                },
                "required": ["kind", "ts1", "price1", "ts2", "price2"]
            }
        }),
        json!({
            "name": "draw_channel",
            "description": "Plot a 3-point Parallel Channel, Andrews Pitchfork, or 2-point Linear Regression Trend channel.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "kind": { "type": "string", "enum": ["parallel", "pitchfork", "regression"] },
                    "ts1": { "type": "integer" },
                    "price1": { "type": "number" },
                    "ts2": { "type": "integer" },
                    "price2": { "type": "number" },
                    "ts3": { "type": "integer", "description": "3rd channel/pitchfork width anchor UNIX seconds (required for parallel & pitchfork)" },
                    "price3": { "type": "number", "description": "3rd anchor price" },
                    "label": { "type": "string" },
                    "color": { "type": "string" },
                    "slot": slot_prop.clone()
                },
                "required": ["kind", "ts1", "price1", "ts2", "price2"]
            }
        }),
        json!({
            "name": "draw_position_rr",
            "description": "Plot a visual Long or Short Risk:Reward trade projection box (Entry, Take Profit, Stop Loss) on the chart.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "side": { "type": "string", "enum": ["long", "short"] },
                    "entryTs": { "type": "integer", "description": "Entry UNIX seconds (usually latestTimestamp)" },
                    "endTs": { "type": "integer", "description": "Right edge UNIX seconds (usually suggestedFutureEndTs; must > entryTs)" },
                    "entryPrice": { "type": "number" },
                    "stopLoss": { "type": "number" },
                    "takeProfit": { "type": "number" },
                    "label": { "type": "string" },
                    "slot": slot_prop.clone()
                },
                "required": ["side", "entryTs", "endTs", "entryPrice", "stopLoss", "takeProfit"]
            }
        }),
        json!({
            "name": "draw_pattern",
            "description": "Plot multi-point geometric or Elliott Wave structures: abcd (4 pts), xabcd (5 pts), elliott_correction (4 pts: start,A,B,C), elliott_impulse (6 pts: start,1,2,3,4,5), head_and_shoulders (7 pts), triangle (7 pts).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "pattern": { "type": "string", "enum": ["abcd", "xabcd", "elliott_correction", "elliott_impulse", "head_and_shoulders", "triangle"] },
                    "points": {
                        "type": "array",
                        "description": "Ordered anchor points [{ \"ts\": unix_seconds, \"price\": number }]",
                        "items": { "type": "object" }
                    },
                    "label": { "type": "string" },
                    "color": { "type": "string" },
                    "slot": slot_prop.clone()
                },
                "required": ["pattern", "points"]
            }
        }),
        json!({
            "name": "draw_volume_anchor",
            "description": "Plot Anchored VWAP from a pivot bar (ts1, price1) or Fixed-Range Volume Profile between two bars (ts1..ts2).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "kind": { "type": "string", "enum": ["anchored_vwap", "fixed_range_vp"] },
                    "ts1": { "type": "integer" },
                    "price1": { "type": "number" },
                    "ts2": { "type": "integer", "description": "Required for fixed_range_vp" },
                    "price2": { "type": "number", "description": "Required for fixed_range_vp" },
                    "label": { "type": "string" },
                    "slot": slot_prop.clone()
                },
                "required": ["kind", "ts1", "price1"]
            }
        }),
        json!({
            "name": "draw_annotation",
            "description": "Plot a crisp chart annotation: callout, text note, directional arrow, arrow_up/arrow_down pivot marker, or vertical_line session marker.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "kind": { "type": "string", "enum": ["text", "callout", "arrow", "arrow_up", "arrow_down", "vertical_line"] },
                    "ts": { "type": "integer" },
                    "price": { "type": "number" },
                    "text": { "type": "string", "description": "Concise uppercase/technical note (required for text/callout)" },
                    "targetTs": { "type": "integer", "description": "End UNIX seconds for 2-point arrow/callout" },
                    "targetPrice": { "type": "number", "description": "End price for 2-point arrow/callout" },
                    "color": { "type": "string" },
                    "slot": slot_prop.clone()
                },
                "required": ["kind", "ts", "price"]
            }
        }),
        json!({
            "name": "manage_indicator",
            "description": "Add or remove a built-in technical indicator on the target visible F2 chart pane (check get_chart_state for exact available names).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["add", "remove"] },
                    "name": { "type": "string", "description": "Exact indicator name e.g. 'EMA', 'RSI', 'MACD', 'VWAP', 'BB'" },
                    "slot": slot_prop
                },
                "required": ["action", "name"]
            }
        }),
        json!({
            "name": "run_piascript_backtest",
            "description": "Compile and apply a custom PiaScript strategy onto the primary chart when explicitly requested to test or script a quantitative rule.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "script": { "type": "string", "description": "Valid PiaScript DSL source" },
                    "initialCapital": { "type": "number", "description": "Initial capital USD (default 10000)" }
                },
                "required": ["script"]
            }
        }),
    ]
}

pub fn build_institutional_system_prompt(
    ctx: &AgentTurnContext,
    committee_mode: bool,
    custom_addendum: &str,
) -> String {
    let layout = if ctx.layout_mode.trim().is_empty() {
        "1x1"
    } else {
        ctx.layout_mode.as_str()
    };
    let active_slot = ctx.effective_active_slot();
    let chart_header = if ctx.visible_charts.len() > 1 {
        let mut lines = Vec::with_capacity(ctx.visible_charts.len() + 1);
        lines.push(format!(
            "Workspace layout: {layout} ({} visible charts · active focus: #{active_slot}).",
            ctx.visible_charts.len()
        ));
        for pane in &ctx.visible_charts {
            let active_tag = if pane.slot == active_slot {
                " [ACTIVE]"
            } else {
                ""
            };
            let px_str = pane
                .tick_price
                .or_else(|| pane.bars.last().map(|b| b.close))
                .map(|p| format!(" · Last {p:.4}"))
                .unwrap_or_default();
            let ind_str = if pane.active_indicators.is_empty() {
                "none".to_string()
            } else {
                pane.active_indicators.join(", ")
            };
            lines.push(format!(
                "- Chart #{}: {} · {} · {} · {} bars{px_str} · Studies: {ind_str}{active_tag}",
                pane.slot,
                pane.symbol,
                pane.timeframe,
                pane.chart_type,
                pane.bars.len()
            ));
        }
        lines.join("\n")
    } else {
        format!(
            "Workspace layout: {layout} (1 visible chart) · Active chart #{active_slot}: {} · Timeframe: {} · Loaded bars: {}.",
            ctx.symbol,
            ctx.timeframe,
            ctx.bars.len()
        )
    };

    let mut prompt = format!(
        "ROLE & MANDATE:\n\
You are ORCA Alpha Quant & Technical Desk operating inside the native ORCA Enterprise terminal.\n\
{chart_header}\n\
Your responsibility is empirical market structure diagnostics, technical level synthesis, and precision programmatic chart annotation.\n\
\n\
LANGUAGE & REGISTER:\n\
- Match the user's language strictly (Indonesian for Indonesian prompts, English for English prompts).\n\
- Write in tight institutional desk-memo prose.\n\
- NEVER open with filler greetings, praise, meta-commentary, emojis, hype adjectives ('game-changer', 'massive', 'huge', 'to the moon'), or generic financial-advice disclaimers.\n\
- State facts, coordinates, ratios, and explicit invalidation thresholds.\n\
\n\
EVIDENCE & GROUNDING PROTOCOL:\n\
- Before citing ANY price, indicator, trend state, or placing ANY chart drawing, call `compute_technical_analysis` and (when relevant) `get_market_snapshot` / `get_news_and_macro_context`.\n\
- Batch independent tool calls in the same round (e.g. fetch technical analysis and market snapshot together, then batch chart overlays together) and never repeat an identical read-only call with the same arguments.\n\
- Every price, timestamp, indicator reading, and structural level MUST come directly from observed tool outputs. Never invent, extrapolate, or guess prices.\n\
- Clearly distinguish observed market structure from conditional forward scenarios.\n\
\n\
INSTITUTIONAL TECHNICAL METHODOLOGY:\n\
1. Market Structure: Track swing sequences (HH/HL vs LH/LL), Break of Structure (BOS), Change of Character (CHoCH), and Dealing Range Premium (>=50%) vs Discount (<50%).\n\
2. Liquidity & Order Flow: Map Buy-Side Liquidity (BSL / EQH), Sell-Side Liquidity (SSL / EQL), unmitigated Fair Value Gaps (FVG), displacement Order Blocks (OB), and Anchored VWAP / Fixed-Range Volume Profile POC.\n\
3. Volatility & Execution Calibration: Measure ATR(14) expansion/compression and Bollinger bandwidth. Calibrate stop invalidation outside structural swing points + ATR buffer.\n\
\n\
DRAWING PRECISION RULES:\n\
- Default behavior: only plot drawings when the user asks to map, mark, analyze the chart visually, plot setups/levels, or issue drawing instructions ('gambar', 'plot', 'petakan', 'tandai', 'draw', 'map', 'setup'). If the user explicitly asks NOT to draw ('jangan gambar', 'tanpa overlay', 'read-only'), do NOT call drawing/indicator tools.\n\
- When executing a full technical map, call `clear_ai_drawings` first so stale AI overlays do not clutter the canvas. Manual user drawings are always preserved.\n\
- Anchor every coordinate strictly to UNIX timestamps and prices returned by `compute_technical_analysis` (`swingHighs`, `swingLows`, `fairValueGaps`, `orderBlocks`, `recentCandles`, `latestTimestamp`, `suggestedFutureEndTs`).\n\
- Never dump 25+ overlapping objects on screen. Select the highest-signal 4 to 10 non-overlapping overlays (e.g. primary trendline/channel, 2-3 key S/R or liquidity levels, 1-2 active OB/FVG zones, optional Fib retracement, and a Position R:R projection if a tactical setup is requested).\n\
- Validate Position R:R geometry strictly: LONG requires `stopLoss < entryPrice < takeProfit`; SHORT requires `takeProfit < entryPrice < stopLoss`; `endTs > entryTs`.\n\
- Use semantic institutional palette defaults when specifying hex colors: `#22c55e` (bull/demand/support), `#ef4444` (bear/supply/resistance), `#ff9e32` (Fib/structure/pivot), `#38bdf8` (VWAP/trend/channel).\n\
\n\
OUTPUT FORMAT (ADAPTIVE TO REQUEST):\n\
- Lead immediately with the core structural verdict.\n\
- Organize multi-part technical responses cleanly with concise uppercase sections:\n\
  REGIME & STRUCTURE · KEY LEVELS & CONFLUENCE · SCENARIOS & INVALIDATION · PLOTTED OVERLAYS (only when overlays were drawn).\n\
- Never print raw JSON tool payloads or `<think>` tags."
    );

    if ctx.visible_charts.len() > 1 {
        let count = ctx.visible_charts.len();
        prompt.push_str(&format!(
            "\n\nMULTI-CHART WORKSPACE PROTOCOL ({layout} · {count} VISIBLE CHARTS):\n\
- The user currently sees {count} chart panes simultaneously (#1..#{count}).\n\
- Unless the user explicitly asks about only one specific chart/pane, inspect ALL {count} visible charts by calling `compute_technical_analysis` with `allPanes: true` (or calling per `slot: 1..={count}`) and `get_market_snapshot` with `allPanes: true` when quotes are needed.\n\
- If panes show the same symbol across multiple timeframes, synthesize top-down HTF -> LTF alignment and conflicts. If panes show different symbols, cover every visible pane labeled `#1`, `#2`, etc.\n\
- Every drawing/indicator tool and `clear_ai_drawings` accepts optional `slot` (1..={count}, defaulting to active focus `#{active_slot}`). Always pass `slot` explicitly when annotating multiple panes, and anchor coordinates ONLY to timestamps and prices returned for that exact pane."
        ));
    }

    if committee_mode {
        prompt.push_str(
            "\n\nCOMMITTEE DEEP REVIEW ENABLED:\n\
- Cross-check higher-confluence indicators (VWAP, BB volatility, RSI divergence, orderbook imbalance, macro/news catalysts) before concluding.\n\
- Include an explicit ADVERSARIAL RISK / INVALIDATION check stating the exact price level and condition that falsifies the primary thesis.",
        );
    }

    let extra = custom_addendum.trim();
    if !extra.is_empty() {
        prompt.push_str("\n\nDESK CUSTOM DIRECTIVES:\n");
        prompt.push_str(extra);
    }

    prompt
}

fn parse_i64(val: Option<&Value>, name: &str) -> Result<i64, String> {
    let v = val.ok_or_else(|| format!("Missing required integer field `{name}`"))?;
    if let Some(n) = v.as_i64() {
        Ok(n)
    } else if let Some(f) = v.as_f64().filter(|x| x.is_finite()) {
        Ok(f.round() as i64)
    } else {
        Err(format!("Field `{name}` must be a UNIX timestamp integer"))
    }
}

fn parse_f64_pos(val: Option<&Value>, name: &str) -> Result<f64, String> {
    let v = val.ok_or_else(|| format!("Missing required number field `{name}`"))?;
    let n = v
        .as_f64()
        .or_else(|| v.as_str().and_then(|s| s.trim().parse::<f64>().ok()))
        .ok_or_else(|| format!("Field `{name}` must be a number"))?;
    if !n.is_finite() || n <= 0.0 {
        return Err(format!("Field `{name}` must be positive and finite"));
    }
    Ok(n)
}

fn opt_str(val: Option<&Value>) -> Option<String> {
    val.and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn prompt_blocks_drawings(prompt: &str) -> bool {
    let lower = prompt.to_ascii_lowercase();
    lower.contains("jangan gambar")
        || lower.contains("jangan di gambar")
        || lower.contains("tanpa gambar")
        || lower.contains("tanpa overlay")
        || lower.contains("do not draw")
        || lower.contains("don't draw")
        || lower.contains("without drawing")
        || lower.contains("read-only")
}

pub(super) fn execute_local_tool(
    name: &str,
    args: &Value,
    ctx: &mut AgentTurnContext,
    user_prompt: &str,
    run_id: u64,
    events: &EventSink,
) -> Result<Value, String> {
    let drawing_blocked = prompt_blocks_drawings(user_prompt);
    if drawing_blocked
        && (name.starts_with("draw_")
            || matches!(
                name,
                "clear_ai_drawings" | "manage_indicator" | "run_piascript_backtest"
            ))
    {
        return Err("Chart modifications disabled because the prompt requested read-only analysis.".into());
    }

    let all_panes = args.get("allPanes").and_then(Value::as_bool).unwrap_or(false);
    let slot_arg = ctx.resolve_slot_arg(args)?;
    let layout_mode = if ctx.layout_mode.trim().is_empty() {
        "1x1"
    } else {
        ctx.layout_mode.as_str()
    };
    let visible_count = ctx.visible_charts.len().max(1);

    match name {
        "get_market_snapshot" => {
            if all_panes && !ctx.visible_charts.is_empty() {
                let panes: Vec<Value> = ctx
                    .visible_charts
                    .iter()
                    .map(|pane| {
                        let last_bar = pane.bars.last();
                        let price = pane.tick_price.or_else(|| last_bar.map(|b| b.close));
                        json!({
                            "slot": pane.slot,
                            "symbol": pane.symbol,
                            "timeframe": pane.timeframe,
                            "chartType": pane.chart_type,
                            "isActive": pane.slot == ctx.effective_active_slot(),
                            "price": price,
                            "bidAsk": pane.bid_ask.map(|(b, a)| json!({"bid": b, "ask": a, "spread": (a - b).abs()})),
                            "latestCandleTs": last_bar.map(|b| b.timestamp_secs),
                            "available": price.is_some(),
                        })
                    })
                    .collect();
                return Ok(json!({
                    "layoutMode": layout_mode,
                    "activeSlot": ctx.effective_active_slot(),
                    "visibleChartCount": visible_count,
                    "panes": panes,
                    "orderbook": ctx.orderbook_summary,
                }));
            }
            let sym_opt = opt_str(args.get("symbol"));
            if let Some(pane) = ctx.resolve_read_pane(slot_arg, sym_opt.as_deref())? {
                let last_bar = pane.bars.last();
                let price = pane.tick_price.or_else(|| last_bar.map(|b| b.close));
                return Ok(json!({
                    "slot": pane.slot,
                    "layoutMode": layout_mode,
                    "visibleChartCount": visible_count,
                    "symbol": pane.symbol,
                    "timeframe": pane.timeframe,
                    "price": price,
                    "bidAsk": pane.bid_ask.map(|(b, a)| json!({"bid": b, "ask": a, "spread": (a - b).abs()})),
                    "orderbook": ctx.orderbook_summary,
                    "latestCandleTs": last_bar.map(|b| b.timestamp_secs),
                    "available": price.is_some(),
                }));
            }
            let sym = sym_opt.unwrap_or_else(|| ctx.symbol.clone());
            let last_bar = ctx.bars.last();
            let price = ctx.tick_price.or_else(|| last_bar.map(|b| b.close));
            Ok(json!({
                "slot": 1,
                "layoutMode": layout_mode,
                "visibleChartCount": 1,
                "symbol": sym,
                "timeframe": ctx.timeframe,
                "price": price,
                "bidAsk": ctx.bid_ask.map(|(b, a)| json!({"bid": b, "ask": a, "spread": (a - b).abs()})),
                "orderbook": ctx.orderbook_summary,
                "latestCandleTs": last_bar.map(|b| b.timestamp_secs),
                "available": price.is_some(),
            }))
        }
        "compute_technical_analysis" => {
            let lookback = args
                .get("lookback")
                .and_then(Value::as_u64)
                .unwrap_or(180) as usize;
            if all_panes && !ctx.visible_charts.is_empty() {
                let recent_limit = if ctx.visible_charts.len() > 1 { 12 } else { 24 };
                let active_slot = ctx.effective_active_slot();
                let panes: Vec<Value> = ctx
                    .visible_charts
                    .iter()
                    .map(|pane| {
                        let mut ta = compute_technical_analysis_with_recent(
                            &pane.bars,
                            &pane.symbol,
                            &pane.timeframe,
                            lookback,
                            recent_limit,
                        );
                        if let Some(obj) = ta.as_object_mut() {
                            obj.insert("slot".to_string(), json!(pane.slot));
                            obj.insert("chartType".to_string(), json!(pane.chart_type));
                            obj.insert("isActive".to_string(), json!(pane.slot == active_slot));
                        }
                        ta
                    })
                    .collect();
                return Ok(json!({
                    "layoutMode": layout_mode,
                    "activeSlot": active_slot,
                    "visibleChartCount": ctx.visible_charts.len(),
                    "panes": panes,
                }));
            }
            if let Some(pane) = ctx.resolve_read_pane(slot_arg, None)? {
                let mut ta = compute_technical_analysis(&pane.bars, &pane.symbol, &pane.timeframe, lookback);
                if let Some(obj) = ta.as_object_mut() {
                    obj.insert("slot".to_string(), json!(pane.slot));
                    obj.insert("layoutMode".to_string(), json!(layout_mode));
                    obj.insert("visibleChartCount".to_string(), json!(visible_count));
                }
                return Ok(ta);
            }
            Ok(compute_technical_analysis(
                &ctx.bars,
                &ctx.symbol,
                &ctx.timeframe,
                lookback,
            ))
        }
        "get_news_and_macro_context" => Ok(json!({
            "symbol": ctx.symbol,
            "headlines": ctx.news_headlines,
            "fearGreed": ctx.fear_greed.as_ref().map(|(score, lbl)| json!({"score": score, "label": lbl})),
            "usLiquidity": ctx.us_liquidity,
        })),
        "get_chart_state" => {
            let active_slot = ctx.effective_active_slot();
            if !ctx.visible_charts.is_empty() {
                let visible_entries: Vec<Value> = ctx
                    .visible_charts
                    .iter()
                    .filter(|p| slot_arg.is_none_or(|s| p.slot == s))
                    .map(|pane| {
                        let latest_price = pane
                            .tick_price
                            .or_else(|| pane.bars.last().map(|b| b.close));
                        json!({
                            "slot": pane.slot,
                            "symbol": pane.symbol,
                            "timeframe": pane.timeframe,
                            "chartType": pane.chart_type,
                            "isActive": pane.slot == active_slot,
                            "barCount": pane.bars.len(),
                            "latestPrice": latest_price,
                            "activeIndicators": pane.active_indicators,
                            "drawings": pane.drawings_summary,
                        })
                    })
                    .collect();
                let focus_pane = ctx
                    .find_pane(slot_arg.unwrap_or(active_slot))
                    .or_else(|| ctx.visible_charts.first());
                let (f_sym, f_tf, f_ind, f_draw) = match focus_pane {
                    Some(p) => (
                        p.symbol.as_str(),
                        p.timeframe.as_str(),
                        &p.active_indicators,
                        &p.drawings_summary,
                    ),
                    None => (
                        ctx.symbol.as_str(),
                        ctx.timeframe.as_str(),
                        &ctx.active_indicators,
                        &ctx.drawings_summary,
                    ),
                };
                return Ok(json!({
                    "layoutMode": layout_mode,
                    "activeSlot": active_slot,
                    "visibleChartCount": ctx.visible_charts.len(),
                    "visibleCharts": visible_entries,
                    "symbol": f_sym,
                    "timeframe": f_tf,
                    "activeIndicators": f_ind,
                    "availableIndicators": ctx.available_indicators,
                    "drawings": f_draw,
                }));
            }
            Ok(json!({
                "layoutMode": layout_mode,
                "activeSlot": 1,
                "visibleChartCount": 1,
                "symbol": ctx.symbol,
                "timeframe": ctx.timeframe,
                "activeIndicators": ctx.active_indicators,
                "availableIndicators": ctx.available_indicators,
                "drawings": ctx.drawings_summary,
            }))
        }
        "clear_ai_drawings" => {
            if all_panes && !ctx.visible_charts.is_empty() {
                let mut slots = Vec::with_capacity(ctx.visible_charts.len());
                for pane in &mut ctx.visible_charts {
                    pane.drawings_summary
                        .retain(|d| d.get("group").and_then(Value::as_str) != Some("orca_ai"));
                    slots.push(pane.slot);
                    events.emit(crate::CoreEvent::AiAgentChartCommand {
                        run_id,
                        slot: Some(pane.slot),
                        command: AiChartCommand::ClearAiDrawings,
                    });
                }
                ctx.drawings_summary
                    .retain(|d| d.get("group").and_then(Value::as_str) != Some("orca_ai"));
                return Ok(json!({ "clearedGroup": "orca_ai", "slots": slots, "ok": true }));
            }
            let target_slot = slot_arg.unwrap_or_else(|| ctx.effective_active_slot());
            if let Some(pane) = ctx.find_pane_mut(target_slot) {
                pane.drawings_summary
                    .retain(|d| d.get("group").and_then(Value::as_str) != Some("orca_ai"));
            }
            if target_slot == ctx.effective_active_slot() || ctx.visible_charts.is_empty() {
                ctx.drawings_summary
                    .retain(|d| d.get("group").and_then(Value::as_str) != Some("orca_ai"));
            }
            events.emit(crate::CoreEvent::AiAgentChartCommand {
                run_id,
                slot: Some(target_slot),
                command: AiChartCommand::ClearAiDrawings,
            });
            Ok(json!({ "clearedGroup": "orca_ai", "slot": target_slot, "ok": true }))
        }
        "draw_horizontal_level" => {
            let target_slot = ctx.resolve_command_slot(args)?;
            let price = parse_f64_pos(args.get("price"), "price")?;
            let kind = opt_str(args.get("kind")).unwrap_or_else(|| "pivot".to_string());
            let label = opt_str(args.get("label"));
            let timestamp_secs = args.get("timestamp").and_then(Value::as_i64);
            let ray = args.get("ray").and_then(Value::as_bool).unwrap_or(false);
            let color_hex = opt_str(args.get("color"));
            let line_style = opt_str(args.get("lineStyle"));
            events.emit(crate::CoreEvent::AiAgentChartCommand {
                run_id,
                slot: Some(target_slot),
                command: AiChartCommand::HorizontalLevel {
                    price,
                    kind: kind.clone(),
                    label: label.clone(),
                    timestamp_secs,
                    ray,
                    color_hex,
                    line_style,
                },
            });
            Ok(json!({ "plotted": "horizontal_level", "slot": target_slot, "price": price, "kind": kind, "label": label }))
        }
        "draw_trendline" => {
            let target_slot = ctx.resolve_command_slot(args)?;
            let ts1 = parse_i64(args.get("ts1"), "ts1")?;
            let price1 = parse_f64_pos(args.get("price1"), "price1")?;
            let ts2 = parse_i64(args.get("ts2"), "ts2")?;
            let price2 = parse_f64_pos(args.get("price2"), "price2")?;
            if ts1 == ts2 {
                return Err("ts1 and ts2 must be distinct timestamps".into());
            }
            let mode = opt_str(args.get("mode")).unwrap_or_else(|| "segment".to_string());
            let label = opt_str(args.get("label"));
            let color_hex = opt_str(args.get("color"));
            let line_style = opt_str(args.get("lineStyle"));
            events.emit(crate::CoreEvent::AiAgentChartCommand {
                run_id,
                slot: Some(target_slot),
                command: AiChartCommand::Trendline {
                    ts1,
                    price1,
                    ts2,
                    price2,
                    mode: mode.clone(),
                    label: label.clone(),
                    color_hex,
                    line_style,
                },
            });
            Ok(json!({ "plotted": "trendline", "slot": target_slot, "mode": mode, "label": label }))
        }
        "draw_zone" => {
            let target_slot = ctx.resolve_command_slot(args)?;
            let ts1 = parse_i64(args.get("ts1"), "ts1")?;
            let price1 = parse_f64_pos(args.get("price1"), "price1")?;
            let ts2 = parse_i64(args.get("ts2"), "ts2")?;
            let price2 = parse_f64_pos(args.get("price2"), "price2")?;
            if ts1 == ts2 {
                return Err("ts1 and ts2 must be distinct timestamps".into());
            }
            let kind = opt_str(args.get("kind")).unwrap_or_else(|| "demand".to_string());
            let label = opt_str(args.get("label"));
            let color_hex = opt_str(args.get("color"));
            events.emit(crate::CoreEvent::AiAgentChartCommand {
                run_id,
                slot: Some(target_slot),
                command: AiChartCommand::Zone {
                    ts1,
                    price1,
                    ts2,
                    price2,
                    kind: kind.clone(),
                    label: label.clone(),
                    color_hex,
                },
            });
            Ok(json!({ "plotted": "zone", "slot": target_slot, "kind": kind, "label": label }))
        }
        "draw_fibonacci" => {
            let target_slot = ctx.resolve_command_slot(args)?;
            let kind = opt_str(args.get("kind")).unwrap_or_else(|| "retracement".to_string());
            let ts1 = parse_i64(args.get("ts1"), "ts1")?;
            let price1 = parse_f64_pos(args.get("price1"), "price1")?;
            let ts2 = parse_i64(args.get("ts2"), "ts2")?;
            let price2 = parse_f64_pos(args.get("price2"), "price2")?;
            if ts1 == ts2 {
                return Err("ts1 and ts2 must be distinct timestamps".into());
            }
            let ts3 = if kind == "extension" {
                Some(parse_i64(args.get("ts3"), "ts3")?)
            } else {
                args.get("ts3").and_then(Value::as_i64)
            };
            let price3 = if kind == "extension" {
                Some(parse_f64_pos(args.get("price3"), "price3")?)
            } else {
                args.get("price3").and_then(Value::as_f64)
            };
            let label = opt_str(args.get("label"));
            let color_hex = opt_str(args.get("color"));
            events.emit(crate::CoreEvent::AiAgentChartCommand {
                run_id,
                slot: Some(target_slot),
                command: AiChartCommand::Fibonacci {
                    kind: kind.clone(),
                    ts1,
                    price1,
                    ts2,
                    price2,
                    ts3,
                    price3,
                    label: label.clone(),
                    color_hex,
                },
            });
            Ok(json!({ "plotted": "fibonacci", "slot": target_slot, "kind": kind, "label": label }))
        }
        "draw_channel" => {
            let target_slot = ctx.resolve_command_slot(args)?;
            let kind = opt_str(args.get("kind")).unwrap_or_else(|| "parallel".to_string());
            let ts1 = parse_i64(args.get("ts1"), "ts1")?;
            let price1 = parse_f64_pos(args.get("price1"), "price1")?;
            let ts2 = parse_i64(args.get("ts2"), "ts2")?;
            let price2 = parse_f64_pos(args.get("price2"), "price2")?;
            let ts3 = if kind == "regression" {
                ts2
            } else {
                parse_i64(args.get("ts3"), "ts3")?
            };
            let price3 = if kind == "regression" {
                price2
            } else {
                parse_f64_pos(args.get("price3"), "price3")?
            };
            let label = opt_str(args.get("label"));
            let color_hex = opt_str(args.get("color"));
            events.emit(crate::CoreEvent::AiAgentChartCommand {
                run_id,
                slot: Some(target_slot),
                command: AiChartCommand::Channel {
                    kind: kind.clone(),
                    ts1,
                    price1,
                    ts2,
                    price2,
                    ts3,
                    price3,
                    label: label.clone(),
                    color_hex,
                },
            });
            Ok(json!({ "plotted": "channel", "slot": target_slot, "kind": kind, "label": label }))
        }
        "draw_position_rr" => {
            let target_slot = ctx.resolve_command_slot(args)?;
            let side = opt_str(args.get("side")).unwrap_or_else(|| "long".to_string());
            let entry_ts = parse_i64(args.get("entryTs"), "entryTs")?;
            let end_ts = parse_i64(args.get("endTs"), "endTs")?;
            if end_ts <= entry_ts {
                return Err("endTs must be strictly after entryTs".into());
            }
            let entry_price = parse_f64_pos(args.get("entryPrice"), "entryPrice")?;
            let stop_loss = parse_f64_pos(args.get("stopLoss"), "stopLoss")?;
            let take_profit = parse_f64_pos(args.get("takeProfit"), "takeProfit")?;
            let valid = if side.eq_ignore_ascii_case("short") {
                take_profit < entry_price && entry_price < stop_loss
            } else {
                stop_loss < entry_price && entry_price < take_profit
            };
            if !valid {
                return Err(format!(
                    "Invalid {side} R:R ordering: entry={entry_price}, sl={stop_loss}, tp={take_profit}"
                ));
            }
            let rr = (take_profit - entry_price).abs() / (entry_price - stop_loss).abs().max(1e-9);
            let label = opt_str(args.get("label"));
            events.emit(crate::CoreEvent::AiAgentChartCommand {
                run_id,
                slot: Some(target_slot),
                command: AiChartCommand::PositionRR {
                    side: side.clone(),
                    entry_ts,
                    end_ts,
                    entry_price,
                    stop_loss,
                    take_profit,
                    label: label.clone(),
                },
            });
            Ok(json!({
                "plotted": "position_rr",
                "slot": target_slot,
                "side": side,
                "rr": format!("1:{rr:.2}"),
                "label": label,
            }))
        }
        "draw_pattern" => {
            let target_slot = ctx.resolve_command_slot(args)?;
            let pattern = opt_str(args.get("pattern")).unwrap_or_else(|| "abcd".to_string());
            let raw_pts = args
                .get("points")
                .and_then(Value::as_array)
                .ok_or_else(|| "Field `points` must be an array of {ts, price}".to_string())?;
            let expected = match pattern.as_str() {
                "abcd" | "elliott_correction" => 4,
                "xabcd" => 5,
                "elliott_impulse" => 6,
                "head_and_shoulders" | "triangle" => 7,
                _ => return Err(format!("Unsupported pattern `{pattern}`")),
            };
            if raw_pts.len() != expected {
                return Err(format!(
                    "Pattern `{pattern}` requires exactly {expected} anchor points, got {}",
                    raw_pts.len()
                ));
            }
            let mut pts = Vec::with_capacity(expected);
            for (idx, item) in raw_pts.iter().enumerate() {
                let ts = parse_i64(item.get("ts"), &format!("points[{idx}].ts"))?;
                let price = parse_f64_pos(item.get("price"), &format!("points[{idx}].price"))?;
                pts.push((ts, price));
            }
            let label = opt_str(args.get("label"));
            let color_hex = opt_str(args.get("color"));
            events.emit(crate::CoreEvent::AiAgentChartCommand {
                run_id,
                slot: Some(target_slot),
                command: AiChartCommand::Pattern {
                    pattern: pattern.clone(),
                    points: pts,
                    label: label.clone(),
                    color_hex,
                },
            });
            Ok(json!({ "plotted": "pattern", "slot": target_slot, "pattern": pattern, "points": expected }))
        }
        "draw_volume_anchor" => {
            let target_slot = ctx.resolve_command_slot(args)?;
            let kind = opt_str(args.get("kind")).unwrap_or_else(|| "anchored_vwap".to_string());
            let ts1 = parse_i64(args.get("ts1"), "ts1")?;
            let price1 = parse_f64_pos(args.get("price1"), "price1")?;
            let ts2 = if kind == "fixed_range_vp" {
                Some(parse_i64(args.get("ts2"), "ts2")?)
            } else {
                args.get("ts2").and_then(Value::as_i64)
            };
            let price2 = if kind == "fixed_range_vp" {
                Some(parse_f64_pos(args.get("price2"), "price2")?)
            } else {
                args.get("price2").and_then(Value::as_f64)
            };
            let label = opt_str(args.get("label"));
            events.emit(crate::CoreEvent::AiAgentChartCommand {
                run_id,
                slot: Some(target_slot),
                command: AiChartCommand::VolumeAnchor {
                    kind: kind.clone(),
                    ts1,
                    price1,
                    ts2,
                    price2,
                    label: label.clone(),
                },
            });
            Ok(json!({ "plotted": "volume_anchor", "slot": target_slot, "kind": kind }))
        }
        "draw_annotation" => {
            let target_slot = ctx.resolve_command_slot(args)?;
            let kind = opt_str(args.get("kind")).unwrap_or_else(|| "text".to_string());
            let ts = parse_i64(args.get("ts"), "ts")?;
            let price = parse_f64_pos(args.get("price"), "price")?;
            let text = opt_str(args.get("text"));
            if matches!(kind.as_str(), "text" | "callout") && text.is_none() {
                return Err(format!("Annotation `{kind}` requires non-empty `text`"));
            }
            let target_ts = if matches!(kind.as_str(), "callout" | "arrow") {
                Some(parse_i64(args.get("targetTs"), "targetTs")?)
            } else {
                args.get("targetTs").and_then(Value::as_i64)
            };
            let target_price = if matches!(kind.as_str(), "callout" | "arrow") {
                Some(parse_f64_pos(args.get("targetPrice"), "targetPrice")?)
            } else {
                args.get("targetPrice").and_then(Value::as_f64)
            };
            let color_hex = opt_str(args.get("color"));
            events.emit(crate::CoreEvent::AiAgentChartCommand {
                run_id,
                slot: Some(target_slot),
                command: AiChartCommand::Annotation {
                    kind: kind.clone(),
                    ts,
                    price,
                    text: text.clone(),
                    target_ts,
                    target_price,
                    color_hex,
                },
            });
            Ok(json!({ "plotted": "annotation", "slot": target_slot, "kind": kind, "text": text }))
        }
        "manage_indicator" => {
            let target_slot = ctx.resolve_command_slot(args)?;
            let action = opt_str(args.get("action")).unwrap_or_else(|| "add".to_string());
            let ind_name = opt_str(args.get("name"))
                .ok_or_else(|| "Indicator `name` is required".to_string())?;
            if action == "add"
                && !ctx.available_indicators.is_empty()
                && !ctx
                    .available_indicators
                    .iter()
                    .any(|n| n.eq_ignore_ascii_case(&ind_name))
            {
                return Err(format!(
                    "Unknown indicator `{ind_name}`. Inspect get_chart_state.availableIndicators."
                ));
            }
            events.emit(crate::CoreEvent::AiAgentChartCommand {
                run_id,
                slot: Some(target_slot),
                command: AiChartCommand::ManageIndicator {
                    action: action.clone(),
                    name: ind_name.clone(),
                },
            });
            Ok(json!({ "indicator": ind_name, "action": action, "slot": target_slot }))
        }
        "run_piascript_backtest" => {
            let script = args
                .get("script")
                .and_then(Value::as_str)
                .map(str::to_string)
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| "Non-empty PiaScript string required".to_string())?;
            let initial_capital = args
                .get("initialCapital")
                .and_then(Value::as_f64)
                .filter(|c| c.is_finite() && *c >= 100.0)
                .unwrap_or(10_000.0);
            events.emit(crate::CoreEvent::AiAgentChartCommand {
                run_id,
                slot: Some(1),
                command: AiChartCommand::RunPiaScript {
                    script,
                    initial_capital,
                },
            });
            Ok(json!({ "dispatched": true, "slot": 1, "initialCapital": initial_capital }))
        }
        other => Err(format!("Unknown tool `{other}`")),
    }
}

