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
            "description": "Plot a TrendLine, Ray, ExtendedLine, InfoLine, TrendAngle, or CrossLine anchored to bar timestamps and prices.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "ts1": { "type": "integer", "description": "Start bar UNIX seconds" },
                    "price1": { "type": "number", "description": "Start anchor price" },
                    "ts2": { "type": "integer", "description": "End bar UNIX seconds (required for all modes except cross_line; must differ from ts1)" },
                    "price2": { "type": "number", "description": "End anchor price" },
                    "mode": { "type": "string", "enum": ["segment", "ray", "extended", "info_line", "trend_angle", "cross_line"], "description": "Line type / extension mode" },
                    "label": { "type": "string", "description": "Short label" },
                    "color": { "type": "string", "description": "Optional hex #RRGGBB or #RRGGBBAA" },
                    "lineStyle": { "type": "string", "enum": ["solid", "dashed", "dotted"] },
                    "slot": slot_prop.clone()
                },
                "required": ["ts1", "price1", "ts2", "price2"]
            }
        }),
        json!({
            "name": "draw_zone",
            "description": "Plot a translucent institutional box, circle, ellipse, rotated rectangle, or range highlight for Demand, Supply, OB, FVG, Breaker, or Dealing Range.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "ts1": { "type": "integer", "description": "Start UNIX seconds" },
                    "price1": { "type": "number", "description": "First price bound" },
                    "ts2": { "type": "integer", "description": "End UNIX seconds (can use suggestedFutureEndTs; must differ from ts1)" },
                    "price2": { "type": "number", "description": "Second price bound" },
                    "kind": { "type": "string", "enum": ["demand", "supply", "order_block_bull", "order_block_bear", "fvg_bull", "fvg_bear", "breaker", "range"] },
                    "shape": { "type": "string", "enum": ["rect", "rotated_rect", "circle", "ellipse", "price_range", "date_range", "date_and_price_range"], "description": "Optional geometry override (default rect)" },
                    "ts3": { "type": "integer", "description": "3rd anchor UNIX seconds (required when shape=rotated_rect)" },
                    "price3": { "type": "number", "description": "3rd anchor price (required when shape=rotated_rect)" },
                    "label": { "type": "string", "description": "Zone label e.g. '1H Bull OB' or 'Bear FVG'" },
                    "color": { "type": "string", "description": "Optional hex #RRGGBB or #RRGGBBAA" },
                    "slot": slot_prop.clone()
                },
                "required": ["ts1", "price1", "ts2", "price2", "kind"]
            }
        }),
        json!({
            "name": "draw_fibonacci",
            "description": "Plot any Fibonacci or Gann tool: Retracement, Extension, Channel, Time Zones, Speed Fan, Trend-Based Fib Time, Circles, Spiral, Arcs, Wedge, Pitchfan, Gann Box, Gann Fixed, Gann Square, or Gann Fan.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "kind": { "type": "string", "enum": ["retracement", "extension", "channel", "time_zones", "speed_fan", "trend_time", "circles", "spiral", "arcs", "wedge", "pitchfan", "gann_box", "gann_fixed", "gann_square", "gann_fan"] },
                    "ts1": { "type": "integer", "description": "Anchor 1 UNIX seconds" },
                    "price1": { "type": "number", "description": "Anchor 1 price" },
                    "ts2": { "type": "integer", "description": "Anchor 2 UNIX seconds" },
                    "price2": { "type": "number", "description": "Anchor 2 price" },
                    "ts3": { "type": "integer", "description": "Anchor 3 UNIX seconds (required for extension, channel, trend_time, wedge, pitchfan)" },
                    "price3": { "type": "number", "description": "Anchor 3 price (required for extension, channel, trend_time, wedge, pitchfan)" },
                    "label": { "type": "string", "description": "Optional label" },
                    "color": { "type": "string", "description": "Optional hex #RRGGBB or #RRGGBBAA" },
                    "slot": slot_prop.clone()
                },
                "required": ["kind", "ts1", "price1", "ts2", "price2"]
            }
        }),
        json!({
            "name": "draw_channel",
            "description": "Plot any Channel or Pitchfork: Parallel, Linear Regression (2 pts), Flat Top/Bottom, Disjoint, Andrews Pitchfork, Schiff, Modified Schiff, or Inside Pitchfork.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "kind": { "type": "string", "enum": ["parallel", "regression", "flat_top_bottom", "disjoint", "pitchfork", "schiff_pitchfork", "modified_schiff_pitchfork", "inside_pitchfork"] },
                    "ts1": { "type": "integer" },
                    "price1": { "type": "number" },
                    "ts2": { "type": "integer" },
                    "price2": { "type": "number" },
                    "ts3": { "type": "integer", "description": "3rd anchor UNIX seconds (required for all kinds except regression)" },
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
            "description": "Plot harmonic, chart, Elliott Wave, or cycle patterns: cyclic_lines/time_cycles/sine_line (2 pts), abcd/triangle/elliott_correction/elliott_double_combo (4 pts), xabcd/cypher (5 pts), elliott_impulse/elliott_triangle/elliott_triple_combo (6 pts), head_and_shoulders/three_drives (7 pts).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "pattern": { "type": "string", "enum": ["abcd", "xabcd", "cypher", "head_and_shoulders", "triangle", "three_drives", "elliott_impulse", "elliott_correction", "elliott_triangle", "elliott_double_combo", "elliott_triple_combo", "cyclic_lines", "time_cycles", "sine_line"] },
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
            "description": "Plot Anchored VWAP (1 pt), Anchored Volume Profile (1 pt), or Fixed-Range Volume Profile (2 pts: ts1..ts2).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "kind": { "type": "string", "enum": ["anchored_vwap", "fixed_range_vp", "anchored_vp"] },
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
            "description": "Plot any annotation, arrow mark, table, vector icon, emoji, or trading sticker on the chart.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "kind": { "type": "string", "enum": ["text", "anchored_text", "callout", "note", "price_note", "pin", "table", "comment", "price_label", "signpost", "flag", "arrow", "arrow_marker", "arrow_up", "arrow_down", "arrow_left", "arrow_right", "vertical_line", "icon", "sticker"] },
                    "ts": { "type": "integer" },
                    "price": { "type": "number" },
                    "text": { "type": "string", "description": "Concise text note, TSV table rows, icon id ('icon:solid-star'), Unicode emoji, or sticker id ('sticker:bull'|'sticker:bear'|'sticker:rocket'|'sticker:idea')" },
                    "targetTs": { "type": "integer", "description": "End UNIX seconds for 2-point callout/note/price_note/signpost/arrow/arrow_marker" },
                    "targetPrice": { "type": "number", "description": "End price for 2-point callout/note/price_note/signpost/arrow/arrow_marker" },
                    "color": { "type": "string" },
                    "fontSize": { "type": "number", "description": "Optional font/glyph size in px (8..160)" },
                    "slot": slot_prop.clone()
                },
                "required": ["kind", "ts", "price"]
            }
        }),
        json!({
            "name": "draw_shape_or_tool",
            "description": "Universal precision drawing tool covering every built-in ORCA chart drawing tool (lines, channels, pitchforks, Fib/Gann, harmonics, Elliott, cycles, Long/Short Position, forecast, bars_pattern [3 pts], ghost_feed [2+ pts], projection_tool [3 pts], volume profiles, measure/ranges, brush/highlighter/path/polyline [2+ pts], arrows, rect/rotated_rect [3]/circle/ellipse/triangle [3]/arc [3]/sector [3]/curve [3]/double_curve [4], annotations, table, font_icon, sticker). Cursors and host media (image/tweet/idea) are rejected.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "tool": { "type": "string", "description": "Canonical snake_case tool name e.g. 'forecast', 'bars_pattern', 'ghost_feed', 'projection_tool', 'price_range', 'date_range', 'date_and_price_range', 'measure', 'brush', 'highlighter', 'polyline', 'path', 'rotated_rect', 'triangle', 'arc', 'sector', 'curve', 'double_curve', 'circle', 'ellipse', 'table', 'font_icon', 'sticker'" },
                    "points": {
                        "type": "array",
                        "description": "Ordered anchor points [{ \"ts\": unix_seconds, \"price\": number }] matching the tool's required anchor count.",
                        "items": { "type": "object" }
                    },
                    "label": { "type": "string" },
                    "text": { "type": "string", "description": "Text, TSV table rows, icon id, emoji, or sticker id when required by tool." },
                    "color": { "type": "string", "description": "Optional hex #RRGGBB or #RRGGBBAA" },
                    "fillColor": { "type": "string", "description": "Optional fill hex #RRGGBB or #RRGGBBAA" },
                    "lineStyle": { "type": "string", "enum": ["solid", "dashed", "dotted"] },
                    "strokeWidth": { "type": "number", "description": "Optional stroke width (0.5..12)" },
                    "fontSize": { "type": "number", "description": "Optional text/glyph size in px (8..160)" },
                    "closed": { "type": "boolean", "description": "Optional for polyline: close loop back to first anchor." },
                    "slot": slot_prop.clone()
                },
                "required": ["tool", "points"]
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

pub use super::prompt::build_institutional_system_prompt;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AnchorRequirement {
    Exact(usize),
    AtLeast(usize),
}

fn resolve_generic_drawing_tool(raw: &str) -> Result<(&'static str, AnchorRequirement), String> {
    let key = raw
        .trim()
        .to_ascii_lowercase()
        .replace(['-', ' '], "_");
    use AnchorRequirement::{AtLeast, Exact};
    match key.as_str() {
        // Rejected cursors and host-only media
        "cross_cursor" | "crosscursor" | "crosshair" | "dot_cursor" | "dotcursor"
        | "arrow_cursor" | "arrowcursor" | "eraser" | "erase" => {
            Err(format!("Cursor tool `{raw}` cannot be plotted as a drawing"))
        }
        "image" | "img" | "tweet" | "twitter" | "idea" => Err(format!(
            "Host media tool `{raw}` is unavailable for AI plotting"
        )),

        // Single-point tools (19)
        "horizontal_line" | "horizontalline" | "hline" => Ok(("horizontal_line", Exact(1))),
        "horizontal_ray" | "horizontalray" | "hray" => Ok(("horizontal_ray", Exact(1))),
        "vertical_line" | "verticalline" | "vline" => Ok(("vertical_line", Exact(1))),
        "cross_line" | "crossline" => Ok(("cross_line", Exact(1))),
        "anchored_vwap" | "anchoredvwap" | "avwap" => Ok(("anchored_vwap", Exact(1))),
        "anchored_volume_profile" | "anchoredvolumeprofile" | "anchored_vp" => {
            Ok(("anchored_volume_profile", Exact(1)))
        }
        "arrow_mark_up" | "arrowmarkup" | "arrow_up" => Ok(("arrow_mark_up", Exact(1))),
        "arrow_mark_down" | "arrowmarkdown" | "arrow_down" => Ok(("arrow_mark_down", Exact(1))),
        "arrow_mark_left" | "arrowmarkleft" | "arrow_left" => Ok(("arrow_mark_left", Exact(1))),
        "arrow_mark_right" | "arrowmarkright" | "arrow_right" => Ok(("arrow_mark_right", Exact(1))),
        "text_label" | "textlabel" | "text" | "label" => Ok(("text_label", Exact(1))),
        "anchored_text" | "anchoredtext" => Ok(("anchored_text", Exact(1))),
        "anchored_note" | "anchorednote" | "pin" => Ok(("anchored_note", Exact(1))),
        "table" => Ok(("table", Exact(1))),
        "comment" => Ok(("comment", Exact(1))),
        "price_label" | "pricelabel" => Ok(("price_label", Exact(1))),
        "flag_note" | "flagnote" | "flag" | "flagmark" => Ok(("flag_note", Exact(1))),
        "font_icon" | "fonticon" | "icon" | "emoji" => Ok(("font_icon", Exact(1))),
        "sticker" => Ok(("sticker", Exact(1))),

        // Two-point tools (34)
        "trend_line" | "trendline" | "trend" => Ok(("trend_line", Exact(2))),
        "ray" => Ok(("ray", Exact(2))),
        "info_line" | "infoline" | "info" => Ok(("info_line", Exact(2))),
        "extended_line" | "extendedline" | "extended" => Ok(("extended_line", Exact(2))),
        "trend_angle" | "trendangle" | "angle" => Ok(("trend_angle", Exact(2))),
        "regression_trend" | "regressiontrend" | "regression" | "linear_regression" => {
            Ok(("regression_trend", Exact(2)))
        }
        "fibonacci_retracement" | "fibonacciretracement" | "fib_retracement" | "fib" => {
            Ok(("fibonacci_retracement", Exact(2)))
        }
        "fibonacci_time_zones" | "fibonaccitimezones" | "fib_time_zones" => {
            Ok(("fibonacci_time_zones", Exact(2)))
        }
        "fibonacci_speed_fan" | "fibonaccispeedfan" | "fib_speed_fan" | "speed_fan" => {
            Ok(("fibonacci_speed_fan", Exact(2)))
        }
        "fibonacci_circles" | "fibonaccicircles" | "fib_circles" => {
            Ok(("fibonacci_circles", Exact(2)))
        }
        "fibonacci_spiral" | "fibonaccispiral" | "fib_spiral" | "spiral" => {
            Ok(("fibonacci_spiral", Exact(2)))
        }
        "fibonacci_speed_resistance_arcs"
        | "fibonaccispeedresistancearcs"
        | "fib_arcs"
        | "arcs" => Ok(("fibonacci_speed_resistance_arcs", Exact(2))),
        "gann_box" | "gannbox" => Ok(("gann_box", Exact(2))),
        "gann_square" | "gannsquare" => Ok(("gann_square", Exact(2))),
        "gann_fixed" | "gannfixed" => Ok(("gann_fixed", Exact(2))),
        "gann_fan" | "gannfan" | "gann" => Ok(("gann_fan", Exact(2))),
        "cyclic_lines" | "cycliclines" | "cyclic" => Ok(("cyclic_lines", Exact(2))),
        "time_cycles" | "timecycles" => Ok(("time_cycles", Exact(2))),
        "sine_line" | "sineline" | "sine" => Ok(("sine_line", Exact(2))),
        "forecast" | "prediction" => Ok(("forecast", Exact(2))),
        "fixed_range_volume_profile" | "fixedrangevolumeprofile" | "fixed_range_vp" => {
            Ok(("fixed_range_volume_profile", Exact(2)))
        }
        "measure" | "ruler" => Ok(("measure", Exact(2))),
        "price_range" | "pricerange" => Ok(("price_range", Exact(2))),
        "date_range" | "daterange" | "time_range" => Ok(("date_range", Exact(2))),
        "date_and_price_range" | "dateandpricerange" => Ok(("date_and_price_range", Exact(2))),
        "arrow_marker" | "arrowmarker" => Ok(("arrow_marker", Exact(2))),
        "arrow" => Ok(("arrow", Exact(2))),
        "rect" | "rectangle" => Ok(("rect", Exact(2))),
        "circle" => Ok(("circle", Exact(2))),
        "ellipse" | "oval" => Ok(("ellipse", Exact(2))),
        "note" | "text_note" | "textnote" => Ok(("note", Exact(2))),
        "price_note" | "pricenote" => Ok(("price_note", Exact(2))),
        "callout" => Ok(("callout", Exact(2))),
        "signpost" => Ok(("signpost", Exact(2))),

        // Three-point tools (21)
        "parallel_channel" | "parallelchannel" | "channel" => Ok(("parallel_channel", Exact(3))),
        "flat_top_bottom" | "flattopbottom" | "flat_channel" => Ok(("flat_top_bottom", Exact(3))),
        "disjoint_channel" | "disjointchannel" => Ok(("disjoint_channel", Exact(3))),
        "pitchfork" | "andrews_pitchfork" | "andrews" => Ok(("pitchfork", Exact(3))),
        "schiff_pitchfork" | "schiffpitchfork" | "schiff" => Ok(("schiff_pitchfork", Exact(3))),
        "modified_schiff_pitchfork" | "modifiedschiffpitchfork" | "modified_schiff" => {
            Ok(("modified_schiff_pitchfork", Exact(3)))
        }
        "inside_pitchfork" | "insidepitchfork" => Ok(("inside_pitchfork", Exact(3))),
        "fibonacci_extension" | "fibonacciextension" | "fib_extension" | "fib_ext" => {
            Ok(("fibonacci_extension", Exact(3)))
        }
        "fibonacci_channel" | "fibonaccichannel" | "fib_channel" => {
            Ok(("fibonacci_channel", Exact(3)))
        }
        "trend_based_fib_time" | "trendbasedfibtime" | "fib_trend_time" => {
            Ok(("trend_based_fib_time", Exact(3)))
        }
        "fibonacci_wedge" | "fibonacciwedge" | "fib_wedge" => Ok(("fibonacci_wedge", Exact(3))),
        "pitchfan" | "pitch_fan" => Ok(("pitchfan", Exact(3))),
        "long_pos" | "longpos" | "long_position" | "longposition" | "long" => {
            Ok(("long_pos", Exact(3)))
        }
        "short_pos" | "shortpos" | "short_position" | "shortposition" | "short" => {
            Ok(("short_pos", Exact(3)))
        }
        "bars_pattern" | "barspattern" => Ok(("bars_pattern", Exact(3))),
        "projection_tool" | "projectiontool" | "projection" => Ok(("projection_tool", Exact(3))),
        "rotated_rect" | "rotatedrect" => Ok(("rotated_rect", Exact(3))),
        "triangle" => Ok(("triangle", Exact(3))),
        "arc" => Ok(("arc", Exact(3))),
        "sector" => Ok(("sector", Exact(3))),
        "curve" | "bezier_quadro" => Ok(("curve", Exact(3))),

        // Four-point tools (5)
        "abcd_pattern" | "abcdpattern" | "abcd" => Ok(("abcd_pattern", Exact(4))),
        "triangle_pattern" | "trianglepattern" => Ok(("triangle_pattern", Exact(4))),
        "elliott_correction" | "elliottcorrection" | "abc" => Ok(("elliott_correction", Exact(4))),
        "elliott_double_combo" | "elliottdoublecombo" | "wxy" => {
            Ok(("elliott_double_combo", Exact(4)))
        }
        "double_curve" | "doublecurve" | "bezier_cubic" => Ok(("double_curve", Exact(4))),

        // Five-point tools (2)
        "xabcd_pattern" | "xabcdpattern" | "xabcd" => Ok(("xabcd_pattern", Exact(5))),
        "cypher_pattern" | "cypherpattern" | "cypher" => Ok(("cypher_pattern", Exact(5))),

        // Six-point tools (3)
        "elliott_impulse" | "elliottimpulse" | "impulse_wave" => Ok(("elliott_impulse", Exact(6))),
        "elliott_triangle" | "elliotttriangle" => Ok(("elliott_triangle", Exact(6))),
        "elliott_triple_combo" | "elliotttriplecombo" | "wxyxz" => {
            Ok(("elliott_triple_combo", Exact(6)))
        }

        // Seven-point tools (2)
        "head_and_shoulders" | "headandshoulders" | "h&s" => Ok(("head_and_shoulders", Exact(7))),
        "three_drives_pattern" | "threedrivespattern" | "three_drives" => {
            Ok(("three_drives_pattern", Exact(7)))
        }

        // Variable multi-point tools (5)
        "ghost_feed" | "ghostfeed" => Ok(("ghost_feed", AtLeast(2))),
        "brush" | "freehand" | "paintbrush" => Ok(("brush", AtLeast(2))),
        "highlighter" | "highlight" => Ok(("highlighter", AtLeast(2))),
        "path" | "multipath" => Ok(("path", AtLeast(2))),
        "polyline" | "poly_line" | "multiline" => Ok(("polyline", AtLeast(2))),

        _ => Err(format!("Unsupported drawing tool `{raw}`")),
    }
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
        return Err(
            "Chart modifications disabled because the prompt requested read-only analysis.".into(),
        );
    }

    let all_panes = args
        .get("allPanes")
        .and_then(Value::as_bool)
        .unwrap_or(false);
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
            let lookback = args.get("lookback").and_then(Value::as_u64).unwrap_or(180) as usize;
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
                let mut ta =
                    compute_technical_analysis(&pane.bars, &pane.symbol, &pane.timeframe, lookback);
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
            Ok(
                json!({ "plotted": "horizontal_level", "slot": target_slot, "price": price, "kind": kind, "label": label }),
            )
        }
        "draw_trendline" => {
            let target_slot = ctx.resolve_command_slot(args)?;
            let ts1 = parse_i64(args.get("ts1"), "ts1")?;
            let price1 = parse_f64_pos(args.get("price1"), "price1")?;
            let ts2 = parse_i64(args.get("ts2"), "ts2")?;
            let price2 = parse_f64_pos(args.get("price2"), "price2")?;
            let mode = opt_str(args.get("mode")).unwrap_or_else(|| "segment".to_string());
            if mode != "cross_line" && ts1 == ts2 {
                return Err("ts1 and ts2 must be distinct timestamps".into());
            }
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
            let shape = opt_str(args.get("shape"));
            let (ts3, price3) = if shape.as_deref() == Some("rotated_rect") {
                (
                    Some(parse_i64(args.get("ts3"), "ts3")?),
                    Some(parse_f64_pos(args.get("price3"), "price3")?),
                )
            } else {
                (
                    args.get("ts3").and_then(Value::as_i64),
                    args.get("price3").and_then(Value::as_f64),
                )
            };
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
                    shape,
                    ts3,
                    price3,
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
            let needs_three = matches!(
                kind.as_str(),
                "extension" | "channel" | "trend_time" | "wedge" | "pitchfan"
            );
            let ts3 = if needs_three {
                Some(parse_i64(args.get("ts3"), "ts3")?)
            } else {
                args.get("ts3").and_then(Value::as_i64)
            };
            let price3 = if needs_three {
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
                "cyclic_lines" | "time_cycles" | "sine_line" => 2,
                "abcd" | "triangle" | "elliott_correction" | "elliott_double_combo" => 4,
                "xabcd" | "cypher" => 5,
                "elliott_impulse" | "elliott_triangle" | "elliott_triple_combo" => 6,
                "head_and_shoulders" | "three_drives" => 7,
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
            Ok(
                json!({ "plotted": "pattern", "slot": target_slot, "pattern": pattern, "points": expected }),
            )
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
            if matches!(
                kind.as_str(),
                "text"
                    | "anchored_text"
                    | "callout"
                    | "note"
                    | "pin"
                    | "table"
                    | "comment"
                    | "signpost"
                    | "icon"
                    | "sticker"
            ) && text.is_none()
            {
                return Err(format!("Annotation `{kind}` requires non-empty `text`"));
            }
            if kind == "sticker" {
                let s = text.as_deref().unwrap_or_default();
                if !matches!(
                    s,
                    "sticker:bull" | "sticker:bear" | "sticker:rocket" | "sticker:idea"
                ) {
                    return Err(format!(
                        "Sticker `text` must be one of sticker:bull, sticker:bear, sticker:rocket, sticker:idea (got `{s}`)"
                    ));
                }
            }
            let needs_target = matches!(
                kind.as_str(),
                "callout" | "note" | "price_note" | "signpost" | "arrow" | "arrow_marker"
            );
            let target_ts = if needs_target {
                Some(parse_i64(args.get("targetTs"), "targetTs")?)
            } else {
                args.get("targetTs").and_then(Value::as_i64)
            };
            let target_price = if needs_target {
                Some(parse_f64_pos(args.get("targetPrice"), "targetPrice")?)
            } else {
                args.get("targetPrice").and_then(Value::as_f64)
            };
            let font_size = args
                .get("fontSize")
                .and_then(Value::as_f64)
                .filter(|v| v.is_finite() && (8.0..=160.0).contains(v))
                .map(|v| v as f32);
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
                    font_size,
                },
            });
            Ok(json!({ "plotted": "annotation", "slot": target_slot, "kind": kind, "text": text }))
        }
        "draw_shape_or_tool" => {
            let target_slot = ctx.resolve_command_slot(args)?;
            let raw_tool = opt_str(args.get("tool"))
                .ok_or_else(|| "Field `tool` is required".to_string())?;
            let (canonical, req) = resolve_generic_drawing_tool(&raw_tool)?;
            let raw_pts = args
                .get("points")
                .and_then(Value::as_array)
                .ok_or_else(|| "Field `points` must be an array of {ts, price}".to_string())?;
            match req {
                AnchorRequirement::Exact(n) if raw_pts.len() != n => {
                    return Err(format!(
                        "Tool `{canonical}` requires exactly {n} anchor point(s), got {}",
                        raw_pts.len()
                    ));
                }
                AnchorRequirement::AtLeast(n) if raw_pts.len() < n => {
                    return Err(format!(
                        "Tool `{canonical}` requires at least {n} anchor point(s), got {}",
                        raw_pts.len()
                    ));
                }
                _ => {}
            }
            let mut pts = Vec::with_capacity(raw_pts.len());
            for (idx, item) in raw_pts.iter().enumerate() {
                let ts = parse_i64(item.get("ts"), &format!("points[{idx}].ts"))?;
                let price = parse_f64_pos(item.get("price"), &format!("points[{idx}].price"))?;
                pts.push((ts, price));
            }
            if matches!(canonical, "long_pos" | "short_pos") {
                let entry_p = pts[0].1;
                let tp_p = pts[1].1;
                let sl_p = pts[2].1;
                let valid = if canonical == "short_pos" {
                    tp_p < entry_p && entry_p < sl_p
                } else {
                    sl_p < entry_p && entry_p < tp_p
                };
                if !valid {
                    return Err(format!(
                        "Invalid {canonical} ordering: expected [entry, takeProfit, stopLoss], got entry={entry_p}, tp={tp_p}, sl={sl_p}"
                    ));
                }
            }
            let label = opt_str(args.get("label"));
            let text = opt_str(args.get("text"));
            let color_hex = opt_str(args.get("color"));
            let fill_hex = opt_str(args.get("fillColor"));
            let line_style = opt_str(args.get("lineStyle"));
            let stroke_width = args
                .get("strokeWidth")
                .and_then(Value::as_f64)
                .filter(|v| v.is_finite() && (0.5..=12.0).contains(v))
                .map(|v| v as f32);
            let font_size = args
                .get("fontSize")
                .and_then(Value::as_f64)
                .filter(|v| v.is_finite() && (8.0..=160.0).contains(v))
                .map(|v| v as f32);
            let closed = args.get("closed").and_then(Value::as_bool);
            events.emit(crate::CoreEvent::AiAgentChartCommand {
                run_id,
                slot: Some(target_slot),
                command: AiChartCommand::GenericDrawing {
                    tool: canonical.to_string(),
                    points: pts.clone(),
                    label: label.clone(),
                    text,
                    color_hex,
                    fill_hex,
                    line_style,
                    stroke_width,
                    font_size,
                    closed,
                },
            });
            Ok(json!({
                "plotted": canonical,
                "slot": target_slot,
                "points": pts.len(),
                "label": label
            }))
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
