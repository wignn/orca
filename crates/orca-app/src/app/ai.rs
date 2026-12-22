use super::*;

impl OrcaApp {
    pub(super) fn start_ai_agent_run(&mut self, prompt: String) {
        let trimmed = prompt.trim().to_string();
        if trimmed.is_empty() {
            return;
        }
        if let Some(flag) = self.alpha_ai.cancel_flag.take() {
            flag.store(true, Ordering::SeqCst);
        }

        self.alpha_ai.active_run_id = self.alpha_ai.active_run_id.saturating_add(1);
        let run_id = self.alpha_ai.active_run_id;
        let cancel = Arc::new(AtomicBool::new(false));
        self.alpha_ai.cancel_flag = Some(Arc::clone(&cancel));
        self.alpha_ai.is_busy = true;
        self.alpha_ai.status_line = Some(format!(
            "Connecting to {}…",
            self.settings_state.ai_config.model
        ));

        let history: Vec<(String, String)> = self
            .alpha_ai
            .messages
            .iter()
            .filter(|m| {
                m.id != "welcome"
                    && !m.content.starts_with("[Agent Error]")
                    && (m.role == "user" || m.role == "assistant")
            })
            .rev()
            .take(12)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .map(|m| (m.role.clone(), m.content.clone()))
            .collect();

        self.alpha_ai.messages.push(AgentChatMessage {
            id: format!("user-{run_id}"),
            role: "user".to_string(),
            content: trimmed.clone(),
            thought: None,
            calls: Vec::new(),
            timestamp_ms: Utc::now().timestamp_millis(),
        });

        let visible_charts = self.build_visible_chart_contexts();
        let active_slot = self.alpha_split.effective_active_slot() + 1;
        let focused = visible_charts
            .iter()
            .find(|c| c.slot == active_slot)
            .unwrap_or(&visible_charts[0]);
        let turn_ctx = AgentTurnContext {
            symbol: focused.symbol.clone(),
            timeframe: focused.timeframe.clone(),
            bars: focused.bars.clone(),
            tick_price: focused.tick_price,
            bid_ask: focused.bid_ask,
            orderbook_summary: self.monitor.orderbook.as_ref().map(|ob| {
                let bid_total: f64 = ob.bids.iter().take(10).map(|l| l.size).sum();
                let ask_total: f64 = ob.asks.iter().take(10).map(|l| l.size).sum();
                serde_json::json!({
                    "bestBid": ob.best_bid,
                    "bestAsk": ob.best_ask,
                    "spreadBps": ob.spread_bps,
                    "bidTotal": bid_total,
                    "askTotal": ask_total,
                })
            }),
            news_headlines: self
                .monitor
                .news
                .iter()
                .take(8)
                .map(|n| format!("[{}] {}", n.source, n.title))
                .collect(),
            fear_greed: self
                .monitor
                .fear_greed
                .as_ref()
                .map(|fg| (fg.score, fg.label.clone())),
            us_liquidity: self.monitor.us_liquidity.as_ref().map(|l| {
                serde_json::json!({
                    "score": l.score,
                    "label": l.label,
                    "netLiquidityTrillions": l.net,
                    "trend": l.trend,
                })
            }),
            active_indicators: focused.active_indicators.clone(),
            available_indicators: self.alpha_study_catalog.clone(),
            drawings_summary: focused.drawings_summary.clone(),
            symbols_sample: self.symbols.iter().take(120).cloned().collect(),
            layout_mode: self.alpha_split.mode.short_label().to_string(),
            active_slot,
            visible_charts,
        };

        let config = self.settings_state.ai_config.clone();
        let committee = self.alpha_ai.committee_mode;
        let events = self.core.event_sink();
        self.core.spawn(async move {
            run_agent_turn(
                run_id, config, history, trimmed, turn_ctx, committee, events, cancel,
            )
            .await;
        });
    }

    pub(super) fn build_visible_chart_contexts(&self) -> Vec<ChartPaneContext> {
        let active_idx = self.alpha_split.effective_active_slot();
        let active_sec = self.alpha_split.mode.slot_count().saturating_sub(1);
        let excluded = self.excluded_alpha_series();
        let mut out = Vec::with_capacity(1 + active_sec);

        let primary_tick = self.ticks.get(&self.active_symbol);
        out.push(ChartPaneContext {
            slot: 1,
            symbol: self.active_symbol.clone(),
            timeframe: self.active_tf.clone(),
            chart_type: OrcaChartPanel::chart_type_name(self.chart_panel.chart_type()).to_string(),
            is_active: active_idx == 0,
            bars: Self::bars_snapshot_for(&self.chart_panel),
            tick_price: primary_tick.map(|t| t.p),
            bid_ask: primary_tick.and_then(|t| t.bid.zip(t.ask)),
            active_indicators: self
                .chart_panel
                .removable_studies(&excluded)
                .into_iter()
                .map(|(_, name, _)| name)
                .collect(),
            drawings_summary: self.chart_panel.list_drawings_summary(),
        });

        for (sec_idx, sec) in self
            .alpha_split
            .secondary_slots
            .iter()
            .take(active_sec)
            .enumerate()
        {
            let slot_idx = sec_idx + 1;
            let tick = self.ticks.get(&sec.symbol);
            out.push(ChartPaneContext {
                slot: slot_idx + 1,
                symbol: sec.symbol.clone(),
                timeframe: sec.timeframe.clone(),
                chart_type: OrcaChartPanel::chart_type_name(sec.chart.chart_type()).to_string(),
                is_active: active_idx == slot_idx,
                bars: Self::bars_snapshot_for(&sec.chart),
                tick_price: tick.map(|t| t.p),
                bid_ask: tick.and_then(|t| t.bid.zip(t.ask)),
                active_indicators: sec
                    .chart
                    .removable_studies(&[])
                    .into_iter()
                    .map(|(_, name, _)| name)
                    .collect(),
                drawings_summary: sec.chart.list_drawings_summary(),
            });
        }
        out
    }

    pub(super) fn build_visible_chart_summaries(&self) -> Vec<AiVisibleChartSummary> {
        let active_idx = self.alpha_split.effective_active_slot();
        let active_sec = self.alpha_split.mode.slot_count().saturating_sub(1);
        let mut out = Vec::with_capacity(1 + active_sec);
        out.push(AiVisibleChartSummary {
            slot: 1,
            symbol: self.active_symbol.clone(),
            timeframe: self.active_tf.clone(),
            is_active: active_idx == 0,
        });
        for (sec_idx, sec) in self
            .alpha_split
            .secondary_slots
            .iter()
            .take(active_sec)
            .enumerate()
        {
            let slot_idx = sec_idx + 1;
            out.push(AiVisibleChartSummary {
                slot: slot_idx + 1,
                symbol: sec.symbol.clone(),
                timeframe: sec.timeframe.clone(),
                is_active: active_idx == slot_idx,
            });
        }
        out
    }

    #[cfg(test)]
    pub(super) fn apply_ai_chart_command(&mut self, cmd: AiChartCommand) {
        self.apply_ai_chart_command_for_slot(None, cmd);
    }

    pub(super) fn apply_ai_chart_command_for_slot(
        &mut self,
        slot: Option<usize>,
        cmd: AiChartCommand,
    ) {
        if let AiChartCommand::RunPiaScript {
            script,
            initial_capital,
        } = cmd
        {
            self.run_piascript(script, initial_capital);
            return;
        }

        let target_idx = match slot {
            Some(s) => {
                let max_slots = self.alpha_split.mode.slot_count();
                if s < 1 || s > max_slots {
                    self.push_log(
                        "WARN",
                        format!(
                            "AI command skipped: slot #{s} outside visible range #1..#{max_slots}"
                        ),
                    );
                    return;
                }
                if s >= 2 && self.alpha_split.secondary_slots.get(s - 2).is_none() {
                    self.push_log(
                        "WARN",
                        format!("AI command skipped: secondary slot #{s} is not initialized"),
                    );
                    return;
                }
                s - 1
            }
            None => self.alpha_split.effective_active_slot(),
        };

        let excluded = if target_idx == 0 {
            self.excluded_alpha_series()
        } else {
            Vec::new()
        };

        let (warn_msg, drawings_mutated, studies_mutated) = {
            let target_chart = if target_idx == 0 {
                &mut self.chart_panel
            } else {
                &mut self.alpha_split.secondary_slots[target_idx - 1].chart
            };

            let bars = target_chart.bars();
            let first_ts = bars.first().map(|b| b.time.timestamp()).unwrap_or(0);
            let last_ts = bars
                .last()
                .map(|b| b.time.timestamp())
                .unwrap_or_else(|| Utc::now().timestamp());
            let to_dt = |secs: i64| -> DateTime<Utc> {
                DateTime::from_timestamp(secs, 0).unwrap_or_else(Utc::now)
            };
            let parse_color = |hex: Option<&str>, fallback: [u8; 4]| -> [u8; 4] {
                let Some(raw) = hex.and_then(|h| h.trim().strip_prefix('#')) else {
                    return fallback;
                };
                if raw.len() == 6 {
                    if let (Ok(r), Ok(g), Ok(b)) = (
                        u8::from_str_radix(&raw[0..2], 16),
                        u8::from_str_radix(&raw[2..4], 16),
                        u8::from_str_radix(&raw[4..6], 16),
                    ) {
                        return [r, g, b, 255];
                    }
                }
                fallback
            };
            let parse_style = |raw: Option<&str>| -> Option<LineStyle> {
                match raw?.trim().to_ascii_lowercase().as_str() {
                    "dashed" => Some(LineStyle::Dashed),
                    "dotted" => Some(LineStyle::Dotted),
                    "solid" => Some(LineStyle::Solid),
                    _ => None,
                }
            };
            let ai_group = Some(AI_DRAWING_GROUP.to_string());

            match cmd {
                AiChartCommand::ClearAiDrawings => {
                    target_chart.clear_ai_drawings();
                    (None, true, false)
                }
                AiChartCommand::HorizontalLevel {
                    price,
                    kind,
                    label,
                    timestamp_secs,
                    ray,
                    color_hex,
                    line_style,
                } => {
                    let default_col = match kind.as_str() {
                        "support" => [34, 197, 94, 255],
                        "resistance" => [239, 68, 68, 255],
                        "liquidity" => [56, 189, 248, 255],
                        _ => [255, 158, 50, 255],
                    };
                    let col = parse_color(color_hex.as_deref(), default_col);
                    let tool = if ray {
                        DrawingToolType::HorizontalRay
                    } else {
                        DrawingToolType::HorizontalLine
                    };
                    let ts = timestamp_secs.unwrap_or(first_ts.max(last_ts - 3600));
                    match target_chart.create_styled_drawing(
                        tool,
                        &[(to_dt(ts), price)],
                        Some(col),
                        None,
                        parse_style(line_style.as_deref()).or(Some(LineStyle::Dashed)),
                        Some(1.5),
                        label.clone(),
                        label,
                        ai_group,
                    ) {
                        Ok(_) => (None, true, false),
                        Err(err) => (
                            Some(format!(
                                "AI HorizontalLevel skipped on slot #{}: {err}",
                                target_idx + 1
                            )),
                            false,
                            false,
                        ),
                    }
                }
                AiChartCommand::Trendline {
                    ts1,
                    price1,
                    ts2,
                    price2,
                    mode,
                    label,
                    color_hex,
                    line_style,
                } => {
                    let col = parse_color(color_hex.as_deref(), [56, 189, 248, 255]);
                    let tool = match mode.as_str() {
                        "ray" => DrawingToolType::Ray,
                        "extended" => DrawingToolType::ExtendedLine,
                        _ => DrawingToolType::TrendLine,
                    };
                    match target_chart.create_styled_drawing(
                        tool,
                        &[(to_dt(ts1), price1), (to_dt(ts2), price2)],
                        Some(col),
                        None,
                        parse_style(line_style.as_deref()),
                        Some(1.75),
                        label.clone(),
                        label,
                        ai_group,
                    ) {
                        Ok(_) => (None, true, false),
                        Err(err) => (
                            Some(format!(
                                "AI Trendline skipped on slot #{}: {err}",
                                target_idx + 1
                            )),
                            false,
                            false,
                        ),
                    }
                }
                AiChartCommand::Zone {
                    ts1,
                    price1,
                    ts2,
                    price2,
                    kind,
                    label,
                    color_hex,
                } => {
                    let default_col = if kind.contains("bull") || kind == "demand" {
                        [34, 197, 94, 220]
                    } else if kind.contains("bear") || kind == "supply" {
                        [239, 68, 68, 220]
                    } else if kind == "breaker" {
                        [255, 158, 50, 220]
                    } else {
                        [56, 189, 248, 220]
                    };
                    let col = parse_color(color_hex.as_deref(), default_col);
                    let fill = [col[0], col[1], col[2], 42];
                    match target_chart.create_styled_drawing(
                        DrawingToolType::Rect,
                        &[(to_dt(ts1), price1), (to_dt(ts2), price2)],
                        Some(col),
                        Some(fill),
                        Some(LineStyle::Solid),
                        Some(1.0),
                        label.clone(),
                        label,
                        ai_group,
                    ) {
                        Ok(_) => (None, true, false),
                        Err(err) => (
                            Some(format!(
                                "AI Zone skipped on slot #{}: {err}",
                                target_idx + 1
                            )),
                            false,
                            false,
                        ),
                    }
                }
                AiChartCommand::Fibonacci {
                    kind,
                    ts1,
                    price1,
                    ts2,
                    price2,
                    ts3,
                    price3,
                    label,
                    color_hex,
                } => {
                    let col = parse_color(color_hex.as_deref(), [255, 158, 50, 255]);
                    let (tool, pts) = if kind == "extension" {
                        if let (Some(t3), Some(p3)) = (ts3, price3) {
                            (
                                DrawingToolType::FibonacciExtension,
                                vec![(to_dt(ts1), price1), (to_dt(ts2), price2), (to_dt(t3), p3)],
                            )
                        } else {
                            (
                                DrawingToolType::FibonacciRetracement,
                                vec![(to_dt(ts1), price1), (to_dt(ts2), price2)],
                            )
                        }
                    } else {
                        (
                            DrawingToolType::FibonacciRetracement,
                            vec![(to_dt(ts1), price1), (to_dt(ts2), price2)],
                        )
                    };
                    match target_chart.create_styled_drawing(
                        tool,
                        &pts,
                        Some(col),
                        None,
                        None,
                        Some(1.25),
                        label,
                        None,
                        ai_group,
                    ) {
                        Ok(_) => (None, true, false),
                        Err(err) => (
                            Some(format!(
                                "AI Fibonacci skipped on slot #{}: {err}",
                                target_idx + 1
                            )),
                            false,
                            false,
                        ),
                    }
                }
                AiChartCommand::Channel {
                    kind,
                    ts1,
                    price1,
                    ts2,
                    price2,
                    ts3,
                    price3,
                    label,
                    color_hex,
                } => {
                    let col = parse_color(color_hex.as_deref(), [56, 189, 248, 255]);
                    let (tool, pts) = match kind.as_str() {
                        "regression" => (
                            DrawingToolType::RegressionTrend,
                            vec![(to_dt(ts1), price1), (to_dt(ts2), price2)],
                        ),
                        "pitchfork" => (
                            DrawingToolType::Pitchfork,
                            vec![
                                (to_dt(ts1), price1),
                                (to_dt(ts2), price2),
                                (to_dt(ts3), price3),
                            ],
                        ),
                        _ => (
                            DrawingToolType::ParallelChannel,
                            vec![
                                (to_dt(ts1), price1),
                                (to_dt(ts2), price2),
                                (to_dt(ts3), price3),
                            ],
                        ),
                    };
                    match target_chart.create_styled_drawing(
                        tool,
                        &pts,
                        Some(col),
                        Some([col[0], col[1], col[2], 24]),
                        None,
                        Some(1.25),
                        label,
                        None,
                        ai_group,
                    ) {
                        Ok(_) => (None, true, false),
                        Err(err) => (
                            Some(format!(
                                "AI Channel skipped on slot #{}: {err}",
                                target_idx + 1
                            )),
                            false,
                            false,
                        ),
                    }
                }
                AiChartCommand::PositionRR {
                    side,
                    entry_ts,
                    end_ts,
                    entry_price,
                    stop_loss,
                    take_profit,
                    label,
                } => {
                    let tool = if side.eq_ignore_ascii_case("short") {
                        DrawingToolType::ShortPos
                    } else {
                        DrawingToolType::LongPos
                    };
                    match target_chart.create_styled_drawing(
                        tool,
                        &[
                            (to_dt(entry_ts), entry_price),
                            (to_dt(end_ts), take_profit),
                            (to_dt(end_ts), stop_loss),
                        ],
                        None,
                        None,
                        None,
                        None,
                        label,
                        None,
                        ai_group,
                    ) {
                        Ok(_) => (None, true, false),
                        Err(err) => (
                            Some(format!(
                                "AI PositionRR skipped on slot #{}: {err}",
                                target_idx + 1
                            )),
                            false,
                            false,
                        ),
                    }
                }
                AiChartCommand::Pattern {
                    pattern,
                    points,
                    label,
                    color_hex,
                } => {
                    let col = parse_color(color_hex.as_deref(), [255, 158, 50, 255]);
                    let tool = match pattern.as_str() {
                        "abcd" => DrawingToolType::ABCDPattern,
                        "xabcd" => DrawingToolType::XABCDPattern,
                        "elliott_correction" => DrawingToolType::ElliottCorrection,
                        "elliott_impulse" => DrawingToolType::ElliottImpulse,
                        "head_and_shoulders" => DrawingToolType::HeadAndShoulders,
                        _ => DrawingToolType::TrianglePattern,
                    };
                    let pts: Vec<(DateTime<Utc>, f64)> =
                        points.into_iter().map(|(ts, p)| (to_dt(ts), p)).collect();
                    match target_chart.create_styled_drawing(
                        tool,
                        &pts,
                        Some(col),
                        Some([col[0], col[1], col[2], 26]),
                        None,
                        Some(1.5),
                        label,
                        None,
                        ai_group,
                    ) {
                        Ok(_) => (None, true, false),
                        Err(err) => (
                            Some(format!(
                                "AI Pattern skipped on slot #{}: {err}",
                                target_idx + 1
                            )),
                            false,
                            false,
                        ),
                    }
                }
                AiChartCommand::VolumeAnchor {
                    kind,
                    ts1,
                    price1,
                    ts2,
                    price2,
                    label,
                } => {
                    let (tool, pts) = if kind == "fixed_range_vp" {
                        let t2 = ts2.unwrap_or(last_ts);
                        let p2 = price2.unwrap_or(price1);
                        (
                            DrawingToolType::FixedRangeVolumeProfile,
                            vec![(to_dt(ts1), price1), (to_dt(t2), p2)],
                        )
                    } else {
                        (DrawingToolType::AnchoredVWAP, vec![(to_dt(ts1), price1)])
                    };
                    match target_chart.create_styled_drawing(
                        tool,
                        &pts,
                        Some([56, 189, 248, 255]),
                        None,
                        None,
                        Some(1.5),
                        label,
                        None,
                        ai_group,
                    ) {
                        Ok(_) => (None, true, false),
                        Err(err) => (
                            Some(format!(
                                "AI VolumeAnchor skipped on slot #{}: {err}",
                                target_idx + 1
                            )),
                            false,
                            false,
                        ),
                    }
                }
                AiChartCommand::Annotation {
                    kind,
                    ts,
                    price,
                    text,
                    target_ts,
                    target_price,
                    color_hex,
                } => {
                    let default_col = match kind.as_str() {
                        "arrow_up" => [34, 197, 94, 255],
                        "arrow_down" => [239, 68, 68, 255],
                        _ => [255, 158, 50, 255],
                    };
                    let col = parse_color(color_hex.as_deref(), default_col);
                    let (tool, pts) = match kind.as_str() {
                        "callout" => (
                            DrawingToolType::Callout,
                            vec![
                                (to_dt(ts), price),
                                (
                                    to_dt(target_ts.unwrap_or(ts)),
                                    target_price.unwrap_or(price),
                                ),
                            ],
                        ),
                        "arrow" => (
                            DrawingToolType::Arrow,
                            vec![
                                (to_dt(ts), price),
                                (
                                    to_dt(target_ts.unwrap_or(ts)),
                                    target_price.unwrap_or(price),
                                ),
                            ],
                        ),
                        "arrow_up" => (DrawingToolType::ArrowMarkUp, vec![(to_dt(ts), price)]),
                        "arrow_down" => (DrawingToolType::ArrowMarkDown, vec![(to_dt(ts), price)]),
                        "vertical_line" => {
                            (DrawingToolType::VerticalLine, vec![(to_dt(ts), price)])
                        }
                        _ => (DrawingToolType::TextLabel, vec![(to_dt(ts), price)]),
                    };
                    match target_chart.create_styled_drawing(
                        tool,
                        &pts,
                        Some(col),
                        None,
                        None,
                        Some(1.5),
                        text.clone(),
                        text,
                        ai_group,
                    ) {
                        Ok(_) => (None, true, false),
                        Err(err) => (
                            Some(format!(
                                "AI Annotation skipped on slot #{}: {err}",
                                target_idx + 1
                            )),
                            false,
                            false,
                        ),
                    }
                }
                AiChartCommand::ManageIndicator { action, name } => {
                    if action.eq_ignore_ascii_case("remove") {
                        let matches: Vec<SeriesId> = target_chart
                            .removable_studies(&excluded)
                            .into_iter()
                            .filter(|(_, sname, _)| sname.eq_ignore_ascii_case(&name))
                            .map(|(id, _, _)| id)
                            .collect();
                        for id in matches {
                            target_chart.remove_study(id);
                        }
                        (None, false, true)
                    } else if target_chart.add_study_by_name(&name).is_some() {
                        (None, false, true)
                    } else {
                        (None, false, false)
                    }
                }
                AiChartCommand::RunPiaScript { .. } => (None, false, false),
            }
        };

        if let Some(msg) = warn_msg {
            self.push_log("WARN", msg);
        }
        if target_idx == 0 {
            if drawings_mutated {
                let _ = self.persist_alpha_drawings();
            }
            if studies_mutated {
                self.persist_alpha_chart_prefs();
                let _ = self.persist_alpha_indicators();
                self.alpha_last_layout_fingerprint = self.current_alpha_layout_fingerprint();
            }
        } else if drawings_mutated || studies_mutated {
            self.persist_alpha_split_prefs();
            if studies_mutated {
                self.alpha_last_layout_fingerprint = self.current_alpha_layout_fingerprint();
            }
        }
    }

    pub(super) fn bars_snapshot_for(chart: &OrcaChartPanel) -> Vec<BarSnapshot> {
        chart
            .bars()
            .iter()
            .map(|b| BarSnapshot {
                timestamp_secs: b.time.timestamp(),
                open: b.open,
                high: b.high,
                low: b.low,
                close: b.close,
                volume: b.volume,
            })
            .collect()
    }

    pub(super) fn bars_snapshot(&self) -> Vec<BarSnapshot> {
        Self::bars_snapshot_for(&self.chart_panel)
    }

    pub(super) fn refresh_committee_risk(&mut self) {
        let active_slot = self.alpha_split.effective_active_slot();
        let (bars, sym, tf) = if active_slot > 0 {
            if let Some(sec) = self.alpha_split.secondary_slots.get(active_slot - 1) {
                (
                    Self::bars_snapshot_for(&sec.chart),
                    sec.symbol.clone(),
                    sec.timeframe.clone(),
                )
            } else {
                (
                    self.bars_snapshot(),
                    self.active_symbol.clone(),
                    self.active_tf.clone(),
                )
            }
        } else {
            (
                self.bars_snapshot(),
                self.active_symbol.clone(),
                self.active_tf.clone(),
            )
        };
        let ta = compute_technical_analysis(&bars, &sym, &tf, 120);
        let price = ta
            .get("currentPrice")
            .and_then(serde_json::Value::as_f64)
            .or_else(|| bars.last().map(|b| b.close))
            .unwrap_or(100.0);
        let atr = ta
            .get("indicators")
            .and_then(|i| i.get("atr14"))
            .and_then(serde_json::Value::as_f64)
            .filter(|v| v.is_finite() && *v > 0.0)
            .unwrap_or((price * 0.01).max(1e-4));
        let stop = (price - 1.5 * atr).max(price * 0.25);
        let tp = price + 3.0 * atr;
        let acct = &self.alpha_paper.account;
        self.alpha_ai.latest_risk = Some(compute_committee_risk_assessment(
            acct.equity,
            acct.balance,
            price,
            stop,
            tp,
        ));
    }

    pub(super) fn run_sentinel_scan(&mut self, bypass_cooldown: bool) {
        self.alpha_ai.sentinel_last_scan = Some(Instant::now());
        self.refresh_committee_risk();
        let bars = self.bars_snapshot();
        let now_ms = Utc::now().timestamp_millis();
        let last_ms = if bypass_cooldown {
            None
        } else {
            self.alpha_ai
                .sentinel_last_alert_ms
                .get(&self.active_symbol)
                .copied()
        };
        if let Some(alert) = evaluate_sentinel_confluence(
            &bars,
            &self.active_symbol,
            &self.active_tf,
            &self.alpha_ai.sentinel_config,
            last_ms,
            now_ms,
        ) {
            self.alpha_ai
                .sentinel_last_alert_ms
                .insert(self.active_symbol.clone(), now_ms);
            let msg = format!(
                "Sentinel {}: {} [{}]",
                alert.symbol, alert.direction, alert.score
            );
            self.push_log("INFO", format!("SENTINEL: {}", alert.summary));
            self.set_cmd_hint(msg);
            self.play_alert_sound();
            self.alpha_ai.sentinel_alerts.insert(0, alert);
            self.alpha_ai.sentinel_alerts.truncate(20);
        }
    }

    pub(super) fn poll_alpha_sentinel(&mut self) {
        if !self.alpha_ai.sentinel_config.enabled
            || self.offline_preview
            || cfg!(test)
            || self.core.is_cancelled()
        {
            return;
        }
        let due = self
            .alpha_ai
            .sentinel_last_scan
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(30));
        if due {
            self.run_sentinel_scan(false);
        }
    }
}
