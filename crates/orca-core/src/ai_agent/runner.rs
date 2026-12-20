use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::Instant;

use serde_json::{json, Value};

use crate::EventSink;

use super::{
    provider::{redact_secret, send_provider_request, split_thought_and_content},
    tools::{ai_tool_definitions, build_institutional_system_prompt, execute_local_tool},
    AgentProtocol, AgentToolCallTrace, AgentTurnContext, AiAgentConfig,
};
#[allow(clippy::too_many_arguments)]
pub async fn run_agent_turn(
    run_id: u64,
    config: AiAgentConfig,
    history: Vec<(String, String)>,
    user_prompt: String,
    mut turn_ctx: AgentTurnContext,
    committee_mode: bool,
    events: EventSink,
    cancel: Arc<AtomicBool>,
) {
    let outcome = run_agent_turn_inner(
        run_id,
        &config,
        history,
        &user_prompt,
        &mut turn_ctx,
        committee_mode,
        &events,
        &cancel,
    )
    .await;

    if cancel.load(Ordering::SeqCst) {
        return;
    }

    match outcome {
        Ok((content, thought, calls)) => {
            events.emit(crate::CoreEvent::AiAgentCompleted {
                run_id,
                content,
                thought,
                calls,
            });
        }
        Err(err) => {
            events.emit(crate::CoreEvent::AiAgentFailed {
                run_id,
                error: redact_secret(&err, &config.api_key),
            });
        }
    }
}

const MAX_AGENT_ROUNDS: usize = 20;
const MAX_AGENT_TOOL_CALLS: usize = 48;
const MAX_CONSECUTIVE_TOOL_ERRORS: usize = 5;

pub(super) fn build_chat_wire_tools(defs: &[Value]) -> Vec<Value> {
    defs.iter()
        .map(|t| {
            let mut schema = t["inputSchema"].clone();
            schema["additionalProperties"] = json!(false);
            json!({
                "type": "function",
                "function": {
                    "name": t["name"],
                    "description": t["description"],
                    "parameters": schema,
                }
            })
        })
        .collect()
}

pub(super) fn build_responses_wire_tools(defs: &[Value]) -> Vec<Value> {
    defs.iter()
        .map(|t| {
            let mut schema = t["inputSchema"].clone();
            schema["additionalProperties"] = json!(false);
            json!({
                "type": "function",
                "name": t["name"],
                "description": t["description"],
                "parameters": schema,
                "strict": false,
            })
        })
        .collect()
}

pub(super) fn build_chat_request_body(
    config: &AiAgentConfig,
    messages: &[Value],
    wire_tools: &[Value],
    include_tools: bool,
    force_tool_choice_none: bool,
) -> Value {
    let mut body = json!({
        "messages": messages,
        "temperature": config.temperature,
        "stream": false
    });
    if include_tools {
        body["tools"] = Value::Array(wire_tools.to_vec());
        body["tool_choice"] = if force_tool_choice_none {
            json!("none")
        } else {
            json!("auto")
        };
    }
    body
}

pub(super) fn build_responses_request_body(
    config: &AiAgentConfig,
    instructions: &str,
    input: &[Value],
    wire_tools: &[Value],
    include_tools: bool,
    force_tool_choice_none: bool,
) -> Value {
    let mut body = json!({
        "instructions": instructions,
        "input": input,
        "temperature": config.temperature,
        "store": false,
        "stream": false
    });
    if include_tools {
        body["tools"] = Value::Array(wire_tools.to_vec());
        body["tool_choice"] = if force_tool_choice_none {
            json!("none")
        } else {
            json!("auto")
        };
    }
    body
}

pub(super) fn is_missing_tools_history_error(err: &str) -> bool {
    let lower = err.to_ascii_lowercase();
    lower.contains("http 400")
        && lower.contains("tool")
        && (lower.contains("required") || lower.contains("must") || lower.contains("missing"))
}

fn is_read_only_tool(name: &str) -> bool {
    matches!(
        name,
        "compute_technical_analysis"
            | "get_market_snapshot"
            | "get_news_and_macro_context"
            | "get_chart_state"
    )
}

fn canonical_json_key(val: &Value) -> String {
    match val {
        Value::Object(map) => {
            let sorted: std::collections::BTreeMap<&String, String> = map
                .iter()
                .map(|(k, v)| (k, canonical_json_key(v)))
                .collect();
            let parts: Vec<String> = sorted
                .into_iter()
                .map(|(k, v)| format!("{}:{}", json!(k), v))
                .collect();
            format!("{{{}}}", parts.join(","))
        }
        Value::Array(arr) => {
            let parts: Vec<String> = arr.iter().map(canonical_json_key).collect();
            format!("[{}]", parts.join(","))
        }
        _ => val.to_string(),
    }
}

fn looks_indonesian(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    [
        "analisis",
        "analisa",
        "tolong",
        "petakan",
        "gambar",
        "tandai",
        "struktur",
        "harga",
        "sekarang",
        "buatkan",
        "carikan",
        "lihat",
        "pantau",
        "zona",
        "untuk",
        "yang",
        "dan ",
        "di chart",
        "kenapa",
    ]
    .iter()
    .any(|w| lower.contains(w))
}

pub(super) fn synthesize_budget_fallback_report(
    ctx: &AgentTurnContext,
    user_prompt: &str,
    calls: &[AgentToolCallTrace],
) -> String {
    let id_lang = looks_indonesian(user_prompt);
    let ta_val = calls
        .iter()
        .rev()
        .find(|c| !c.is_error && c.name == "compute_technical_analysis")
        .and_then(|c| c.result.as_ref());

    let overlay_labels: Vec<String> = calls
        .iter()
        .filter(|c| {
            !c.is_error
                && (c.name.starts_with("draw_")
                    || matches!(c.name.as_str(), "manage_indicator" | "run_piascript_backtest"))
        })
        .map(|c| {
            if let Some(lbl) = c.args.get("label").and_then(Value::as_str).filter(|s| !s.is_empty()) {
                format!("{} ({lbl})", c.name)
            } else if let Some(nm) = c.args.get("name").and_then(Value::as_str).filter(|s| !s.is_empty()) {
                format!("{} ({nm})", c.name)
            } else {
                c.name.clone()
            }
        })
        .collect();

    let mut sections = Vec::new();
    if let Some(panes) = ta_val
        .and_then(|ta| ta.get("panes"))
        .and_then(Value::as_array)
        .filter(|arr| !arr.is_empty())
    {
        let mut lines = Vec::with_capacity(panes.len());
        for pane in panes {
            let slot = pane.get("slot").and_then(Value::as_u64).unwrap_or(0);
            let sym = pane.get("symbol").and_then(Value::as_str).unwrap_or("n/a");
            let tf = pane.get("timeframe").and_then(Value::as_str).unwrap_or("n/a");
            let price = pane
                .get("currentPrice")
                .and_then(Value::as_f64)
                .map_or_else(|| "n/a".into(), |v| format!("{v:.2}"));
            let trend = pane.get("trend").and_then(Value::as_str).unwrap_or("neutral");
            let zone = pane
                .pointer("/dealingRange/zoneLocation")
                .and_then(Value::as_str)
                .unwrap_or("equilibrium");
            lines.push(format!("#{slot} {sym} ({tf}): {price}, tren `{trend}`, zona `{zone}`."));
        }
        sections.push(format!("REGIME & STRUCTURE\n{}", lines.join("\n")));
    } else if let Some(ta) = ta_val {
        let price = ta.get("currentPrice").and_then(Value::as_f64);
        let trend = ta.get("trend").and_then(Value::as_str).unwrap_or("neutral");
        let ema20 = ta.pointer("/indicators/ema20").and_then(Value::as_f64);
        let ema50 = ta.pointer("/indicators/ema50").and_then(Value::as_f64);
        let rsi14 = ta.pointer("/indicators/rsi14").and_then(Value::as_f64);
        let atr14 = ta.pointer("/indicators/atr14").and_then(Value::as_f64);
        let zone = ta
            .pointer("/dealingRange/zoneLocation")
            .and_then(Value::as_str)
            .unwrap_or("equilibrium");
        let eq50 = ta
            .pointer("/dealingRange/equilibrium50")
            .and_then(Value::as_f64);
        let fvg_n = ta
            .get("fairValueGaps")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        let ob_n = ta
            .get("orderBlocks")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);

        let price_str = price.map_or_else(|| "n/a".into(), |v| format!("{v:.2}"));
        let ema_str = match (ema20, ema50) {
            (Some(e20), Some(e50)) => format!("EMA20 {e20:.2} · EMA50 {e50:.2}"),
            _ => "EMA n/a".into(),
        };
        let osc_str = match (rsi14, atr14) {
            (Some(r), Some(a)) => format!("RSI(14) {r:.1} · ATR(14) {a:.2}"),
            _ => "RSI/ATR n/a".into(),
        };
        let eq_str = eq50.map_or_else(String::new, |e| format!(" · Equilibrium {e:.2}"));

        if id_lang {
            sections.push(format!(
                "REGIME & STRUCTURE\n{} ({}) — Harga terakhir {price_str}, tren `{trend}`, zona dealing range `{zone}`{eq_str}.",
                ctx.symbol, ctx.timeframe
            ));
            sections.push(format!(
                "KEY LEVELS & CONFLUENCE\n{ema_str} · {osc_str} · Zona aktif: {fvg_n} FVG, {ob_n} Order Block."
            ));
        } else {
            sections.push(format!(
                "REGIME & STRUCTURE\n{} ({}) — Last price {price_str}, trend `{trend}`, dealing range zone `{zone}`{eq_str}.",
                ctx.symbol, ctx.timeframe
            ));
            sections.push(format!(
                "KEY LEVELS & CONFLUENCE\n{ema_str} · {osc_str} · Active zones: {fvg_n} FVG, {ob_n} Order Block."
            ));
        }
    } else if id_lang {
        sections.push(format!(
            "REGIME & STRUCTURE\n{} ({}) — {} eksekusi tool telah dikumpulkan.",
            ctx.symbol,
            ctx.timeframe,
            calls.len()
        ));
    } else {
        sections.push(format!(
            "REGIME & STRUCTURE\n{} ({}) — {} tool executions collected.",
            ctx.symbol,
            ctx.timeframe,
            calls.len()
        ));
    }

    if !overlay_labels.is_empty() {
        let heading = if id_lang {
            "PLOTTED OVERLAYS"
        } else {
            "PLOTTED OVERLAYS"
        };
        sections.push(format!(
            "{heading}\n{} overlay diterapkan: {}.",
            overlay_labels.len(),
            overlay_labels.join(", ")
        ));
    }

    if id_lang {
        sections.push(
            "SCENARIOS & INVALIDATION\nBatas keamanan tool per giliran tercapai sebelum model menulis narasi akhir; data analitik dan overlay di chart tetap tersimpan."
                .to_string(),
        );
    } else {
        sections.push(
            "SCENARIOS & INVALIDATION\nPer-turn tool safety budget was reached before model narrative synthesis; collected evidence and chart overlays were preserved."
                .to_string(),
        );
    }

    sections.join("\n\n")
}

async fn request_provider_round(
    config: &AiAgentConfig,
    system_prompt: &str,
    chat_messages: &mut Vec<Value>,
    response_input: &mut Vec<Value>,
    chat_wire_tools: &[Value],
    responses_wire_tools: &[Value],
    include_tools: bool,
    force_tool_choice_none: bool,
) -> Result<(Vec<(String, String, Value)>, String, Option<String>), String> {
    match config.protocol {
        AgentProtocol::Chat => {
            let body = build_chat_request_body(
                config,
                chat_messages,
                chat_wire_tools,
                include_tools,
                force_tool_choice_none,
            );
            let data = send_provider_request(config, body).await?;
            if let Some(err) = data.get("error") {
                let msg = err
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("Provider error");
                return Err(msg.to_string());
            }
            let choice = data
                .pointer("/choices/0")
                .ok_or_else(|| "Provider returned no assistant choice".to_string())?;
            if choice.get("finish_reason").and_then(Value::as_str) == Some("length") {
                return Err("Provider output was truncated at token limit".into());
            }
            let msg = choice
                .get("message")
                .cloned()
                .ok_or_else(|| "Provider returned no assistant message".to_string())?;
            let raw_content = msg
                .get("content")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let raw_reasoning = msg
                .get("reasoning_content")
                .and_then(Value::as_str)
                .map(str::to_string);
            let tool_calls = msg
                .get("tool_calls")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            chat_messages.push(msg);
            let (tag_thought, cleaned) = split_thought_and_content(&raw_content);
            let reqs: Vec<(String, String, Value)> = tool_calls
                .into_iter()
                .map(|tc| {
                    let cid = tc
                        .get("id")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string();
                    let fname = tc
                        .pointer("/function/name")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string();
                    let raw_args = tc
                        .pointer("/function/arguments")
                        .cloned()
                        .unwrap_or(Value::Null);
                    (cid, fname, raw_args)
                })
                .collect();
            Ok((reqs, cleaned, raw_reasoning.or(tag_thought)))
        }
        AgentProtocol::Responses => {
            let body = build_responses_request_body(
                config,
                system_prompt,
                response_input,
                responses_wire_tools,
                include_tools,
                force_tool_choice_none,
            );
            let data = send_provider_request(config, body).await?;
            if let Some(err) = data.get("error") {
                let msg = err
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("Provider error");
                return Err(msg.to_string());
            }
            let status = data
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("completed");
            if status == "failed" || status == "incomplete" {
                let reason = data
                    .pointer("/incomplete_details/reason")
                    .and_then(Value::as_str)
                    .unwrap_or("request failed");
                return Err(format!("Provider response {status}: {reason}"));
            }
            let output = data
                .get("output")
                .and_then(Value::as_array)
                .ok_or_else(|| "Invalid Responses API reply".to_string())?;
            response_input.extend(output.iter().cloned());

            let mut reqs = Vec::new();
            let mut text_parts = Vec::new();
            for item in output {
                match item.get("type").and_then(Value::as_str) {
                    Some("function_call") => {
                        let cid = item
                            .get("call_id")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string();
                        let fname = item
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string();
                        let raw_args = item.get("arguments").cloned().unwrap_or(Value::Null);
                        reqs.push((cid, fname, raw_args));
                    }
                    Some("message") => {
                        if let Some(arr) = item.get("content").and_then(Value::as_array) {
                            for block in arr {
                                if let Some(t) = block.get("text").and_then(Value::as_str) {
                                    text_parts.push(t.to_string());
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            let joined = text_parts.join("\n");
            let (tag_thought, cleaned) = split_thought_and_content(&joined);
            Ok((reqs, cleaned, tag_thought))
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_agent_turn_inner(
    run_id: u64,
    config: &AiAgentConfig,
    history: Vec<(String, String)>,
    user_prompt: &str,
    turn_ctx: &mut AgentTurnContext,
    committee_mode: bool,
    events: &EventSink,
    cancel: &Arc<AtomicBool>,
) -> Result<(String, Option<String>, Vec<AgentToolCallTrace>), String> {
    let system_prompt =
        build_institutional_system_prompt(turn_ctx, committee_mode, &config.custom_system_prompt);
    let defs = ai_tool_definitions();
    let chat_wire_tools = build_chat_wire_tools(&defs);
    let responses_wire_tools = build_responses_wire_tools(&defs);
    let mut calls: Vec<AgentToolCallTrace> = Vec::new();
    let mut seen_read_calls: std::collections::HashSet<(String, String)> =
        std::collections::HashSet::new();
    let mut consecutive_tool_errors = 0usize;
    let mut soft_nudge_sent = false;

    let mut chat_messages = Vec::with_capacity(history.len() + 2);
    chat_messages.push(json!({ "role": "system", "content": system_prompt }));
    for (role, content) in &history {
        chat_messages.push(json!({ "role": role, "content": content }));
    }
    chat_messages.push(json!({ "role": "user", "content": user_prompt }));

    let mut response_input: Vec<Value> = history
        .iter()
        .map(|(role, content)| json!({ "role": role, "content": content }))
        .collect();
    response_input.push(json!({ "role": "user", "content": user_prompt }));

    for round in 0..=MAX_AGENT_ROUNDS {
        if cancel.load(Ordering::SeqCst) {
            return Err("Generation stopped".into());
        }
        let final_round = round == MAX_AGENT_ROUNDS
            || calls.len() >= MAX_AGENT_TOOL_CALLS
            || consecutive_tool_errors >= MAX_CONSECUTIVE_TOOL_ERRORS;

        if !final_round
            && !soft_nudge_sent
            && (round + 2 >= MAX_AGENT_ROUNDS || calls.len() + 6 >= MAX_AGENT_TOOL_CALLS)
        {
            soft_nudge_sent = true;
            let nudge = "[System Notice] Only 1-2 tool rounds remain in this turn's safety budget. Finish any essential chart overlay now and prepare your final synthesis.";
            chat_messages.push(json!({ "role": "user", "content": nudge }));
            response_input.push(json!({ "role": "user", "content": nudge }));
        }

        if final_round {
            let synth_msg = "[System Notice] Tool execution budget reached for this turn. Do NOT call any further tools. Synthesize your final institutional report directly from all tool outputs already collected above, matching the user's language.";
            chat_messages.push(json!({ "role": "user", "content": synth_msg }));
            response_input.push(json!({ "role": "user", "content": synth_msg }));
        }

        events.emit(crate::CoreEvent::AiAgentProgress {
            run_id,
            status: if final_round {
                "Synthesizing desk report…".to_string()
            } else {
                format!("Round {} · evaluating structure & tools…", round + 1)
            },
            calls: calls.clone(),
        });

        let (requested, visible_content, reasoning_trace) = if final_round {
            match request_provider_round(
                config,
                &system_prompt,
                &mut chat_messages,
                &mut response_input,
                &chat_wire_tools,
                &responses_wire_tools,
                false,
                false,
            )
            .await
            {
                Ok(res) => res,
                Err(err) if is_missing_tools_history_error(&err) => {
                    request_provider_round(
                        config,
                        &system_prompt,
                        &mut chat_messages,
                        &mut response_input,
                        &chat_wire_tools,
                        &responses_wire_tools,
                        true,
                        true,
                    )
                    .await?
                }
                Err(err) => return Err(err),
            }
        } else {
            request_provider_round(
                config,
                &system_prompt,
                &mut chat_messages,
                &mut response_input,
                &chat_wire_tools,
                &responses_wire_tools,
                true,
                false,
            )
            .await?
        };

        if final_round {
            let text = if visible_content.is_empty() {
                synthesize_budget_fallback_report(turn_ctx, user_prompt, &calls)
            } else {
                visible_content
            };
            return Ok((text, reasoning_trace, calls));
        }

        if requested.is_empty() {
            if visible_content.is_empty() {
                return Err(
                    "Provider returned an empty reply; verify model tool-calling support".into(),
                );
            }
            return Ok((visible_content, reasoning_trace, calls));
        }

        for (idx, (call_id, tool_name, raw_args)) in requested.into_iter().enumerate() {
            if cancel.load(Ordering::SeqCst) {
                return Err("Generation stopped".into());
            }
            let cid = if call_id.is_empty() {
                format!("call_{round}_{idx}")
            } else {
                call_id
            };
            let parsed_args = match raw_args {
                Value::String(s) => serde_json::from_str::<Value>(if s.trim().is_empty() {
                    "{}"
                } else {
                    &s
                })
                .unwrap_or_else(|_| json!({})),
                Value::Object(map) => Value::Object(map),
                _ => json!({}),
            };

            let read_key = is_read_only_tool(&tool_name)
                .then(|| (tool_name.clone(), canonical_json_key(&parsed_args)));

            let (duration_ms, is_error, result_val) = if let Some(key) = &read_key {
                if seen_read_calls.contains(key) {
                    consecutive_tool_errors = 0;
                    (
                        1,
                        false,
                        json!({
                            "cached": true,
                            "notice": "Already executed with identical arguments in this turn. Reuse the earlier result and proceed to plot overlays or write your final report."
                        }),
                    )
                } else {
                    let start = Instant::now();
                    let exec_res = execute_local_tool(
                        &tool_name,
                        &parsed_args,
                        turn_ctx,
                        user_prompt,
                        run_id,
                        events,
                    );
                    let ms = start.elapsed().as_millis().max(1) as u64;
                    match exec_res {
                        Ok(v) => {
                            seen_read_calls.insert(key.clone());
                            consecutive_tool_errors = 0;
                            (ms, false, v)
                        }
                        Err(e) => {
                            consecutive_tool_errors += 1;
                            (
                                ms,
                                true,
                                json!({
                                    "error": e,
                                    "recoverable": true,
                                    "instruction": "Correct arguments or continue using valid evidence."
                                }),
                            )
                        }
                    }
                }
            } else {
                let start = Instant::now();
                let exec_res = execute_local_tool(
                    &tool_name,
                    &parsed_args,
                    turn_ctx,
                    user_prompt,
                    run_id,
                    events,
                );
                let ms = start.elapsed().as_millis().max(1) as u64;
                match exec_res {
                    Ok(v) => {
                        consecutive_tool_errors = 0;
                        (ms, false, v)
                    }
                    Err(e) => {
                        consecutive_tool_errors += 1;
                        (
                            ms,
                            true,
                            json!({
                                "error": e,
                                "recoverable": true,
                                "instruction": "Correct arguments or continue using valid evidence."
                            }),
                        )
                    }
                }
            };

            calls.push(AgentToolCallTrace {
                id: cid.clone(),
                name: tool_name.clone(),
                args: parsed_args,
                result: Some(result_val.clone()),
                is_error,
                duration_ms,
            });
            let mut out_json = serde_json::to_string(&result_val).unwrap_or_else(|_| "null".into());
            if out_json.len() > 40_000 {
                let preview: String = out_json.chars().take(39_000).collect();
                out_json = json!({ "truncated": true, "preview": preview }).to_string();
            }
            match config.protocol {
                AgentProtocol::Chat => {
                    chat_messages.push(json!({
                        "role": "tool",
                        "tool_call_id": cid,
                        "content": out_json
                    }));
                }
                AgentProtocol::Responses => {
                    response_input.push(json!({
                        "type": "function_call_output",
                        "call_id": cid,
                        "output": out_json
                    }));
                }
            }
            events.emit(crate::CoreEvent::AiAgentProgress {
                run_id,
                status: format!("Executed `{tool_name}`"),
                calls: calls.clone(),
            });
        }
    }

    Ok((
        synthesize_budget_fallback_report(turn_ctx, user_prompt, &calls),
        None,
        calls,
    ))
}

