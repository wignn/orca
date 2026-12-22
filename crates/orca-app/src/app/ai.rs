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
                parse_rgba_hex(hex, fallback)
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
                    let (tool, pts) = match mode.as_str() {
                        "ray" => (
                            DrawingToolType::Ray,
                            vec![(to_dt(ts1), price1), (to_dt(ts2), price2)],
                        ),
                        "extended" => (
                            DrawingToolType::ExtendedLine,
                            vec![(to_dt(ts1), price1), (to_dt(ts2), price2)],
                        ),
                        "info_line" => (
                            DrawingToolType::InfoLine,
                            vec![(to_dt(ts1), price1), (to_dt(ts2), price2)],
                        ),
                        "trend_angle" => (
                            DrawingToolType::TrendAngle,
                            vec![(to_dt(ts1), price1), (to_dt(ts2), price2)],
                        ),
                        "cross_line" => (DrawingToolType::CrossLine, vec![(to_dt(ts1), price1)]),
                        _ => (
                            DrawingToolType::TrendLine,
                            vec![(to_dt(ts1), price1), (to_dt(ts2), price2)],
                        ),
                    };
                    match target_chart.create_styled_drawing(
                        tool,
                        &pts,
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
                    shape,
                    ts3,
                    price3,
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
                    let tool = match shape.as_deref().unwrap_or("rect") {
                        "rotated_rect" => DrawingToolType::RotatedRect,
                        "circle" => DrawingToolType::Circle,
                        "ellipse" => DrawingToolType::Ellipse,
                        "price_range" => DrawingToolType::PriceRange,
                        "date_range" => DrawingToolType::DateRange,
                        "date_and_price_range" => DrawingToolType::DateAndPriceRange,
                        _ => DrawingToolType::Rect,
                    };
                    let mut pts = vec![(to_dt(ts1), price1), (to_dt(ts2), price2)];
                    if tool == DrawingToolType::RotatedRect {
                        if let (Some(t3), Some(p3)) = (ts3, price3) {
                            pts.push((to_dt(t3), p3));
                        }
                    }
                    match target_chart.create_styled_drawing(
                        tool,
                        &pts,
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
                    let two_pts = vec![(to_dt(ts1), price1), (to_dt(ts2), price2)];
                    let three_pts = |two: Vec<(DateTime<Utc>, f64)>| {
                        if let (Some(t3), Some(p3)) = (ts3, price3) {
                            vec![(to_dt(ts1), price1), (to_dt(ts2), price2), (to_dt(t3), p3)]
                        } else {
                            two
                        }
                    };
                    let (tool, pts) = match kind.as_str() {
                        "extension" => (DrawingToolType::FibonacciExtension, three_pts(two_pts)),
                        "channel" => (DrawingToolType::FibonacciChannel, three_pts(two_pts)),
                        "time_zones" => (DrawingToolType::FibonacciTimeZones, two_pts),
                        "speed_fan" => (DrawingToolType::FibonacciSpeedFan, two_pts),
                        "trend_time" => (DrawingToolType::TrendBasedFibTime, three_pts(two_pts)),
                        "circles" => (DrawingToolType::FibonacciCircles, two_pts),
                        "spiral" => (DrawingToolType::FibonacciSpiral, two_pts),
                        "arcs" => (DrawingToolType::FibonacciSpeedResistanceArcs, two_pts),
                        "wedge" => (DrawingToolType::FibonacciWedge, three_pts(two_pts)),
                        "pitchfan" => (DrawingToolType::Pitchfan, three_pts(two_pts)),
                        "gann_box" => (DrawingToolType::GannBox, two_pts),
                        "gann_fixed" => (DrawingToolType::GannFixed, two_pts),
                        "gann_square" => (DrawingToolType::GannSquare, two_pts),
                        "gann_fan" => (DrawingToolType::GannFan, two_pts),
                        _ => (DrawingToolType::FibonacciRetracement, two_pts),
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
                    let three_pts = vec![
                        (to_dt(ts1), price1),
                        (to_dt(ts2), price2),
                        (to_dt(ts3), price3),
                    ];
                    let (tool, pts) = match kind.as_str() {
                        "regression" => (
                            DrawingToolType::RegressionTrend,
                            vec![(to_dt(ts1), price1), (to_dt(ts2), price2)],
                        ),
                        "flat_top_bottom" => (DrawingToolType::FlatTopBottom, three_pts),
                        "disjoint" => (DrawingToolType::DisjointChannel, three_pts),
                        "pitchfork" => (DrawingToolType::Pitchfork, three_pts),
                        "schiff_pitchfork" => (DrawingToolType::SchiffPitchfork, three_pts),
                        "modified_schiff_pitchfork" => {
                            (DrawingToolType::ModifiedSchiffPitchfork, three_pts)
                        }
                        "inside_pitchfork" => (DrawingToolType::InsidePitchfork, three_pts),
                        _ => (DrawingToolType::ParallelChannel, three_pts),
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
                        "cypher" => DrawingToolType::CypherPattern,
                        "head_and_shoulders" => DrawingToolType::HeadAndShoulders,
                        "three_drives" => DrawingToolType::ThreeDrivesPattern,
                        "elliott_correction" => DrawingToolType::ElliottCorrection,
                        "elliott_impulse" => DrawingToolType::ElliottImpulse,
                        "elliott_triangle" => DrawingToolType::ElliottTriangle,
                        "elliott_double_combo" => DrawingToolType::ElliottDoubleCombo,
                        "elliott_triple_combo" => DrawingToolType::ElliottTripleCombo,
                        "cyclic_lines" => DrawingToolType::CyclicLines,
                        "time_cycles" => DrawingToolType::TimeCycles,
                        "sine_line" => DrawingToolType::SineLine,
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
                    let (tool, pts) = match kind.as_str() {
                        "fixed_range_vp" => {
                            let t2 = ts2.unwrap_or(last_ts);
                            let p2 = price2.unwrap_or(price1);
                            (
                                DrawingToolType::FixedRangeVolumeProfile,
                                vec![(to_dt(ts1), price1), (to_dt(t2), p2)],
                            )
                        }
                        "anchored_vp" => (
                            DrawingToolType::AnchoredVolumeProfile,
                            vec![(to_dt(ts1), price1)],
                        ),
                        _ => (DrawingToolType::AnchoredVWAP, vec![(to_dt(ts1), price1)]),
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
                    font_size,
                } => {
                    let default_col = match kind.as_str() {
                        "arrow_up" => [34, 197, 94, 255],
                        "arrow_down" => [239, 68, 68, 255],
                        _ => [255, 158, 50, 255],
                    };
                    let col = parse_color(color_hex.as_deref(), default_col);
                    let two_pt = vec![
                        (to_dt(ts), price),
                        (
                            to_dt(target_ts.unwrap_or(ts)),
                            target_price.unwrap_or(price),
                        ),
                    ];
                    let (tool, pts) = match kind.as_str() {
                        "callout" => (DrawingToolType::Callout, two_pt),
                        "note" => (DrawingToolType::Note, two_pt),
                        "price_note" => (DrawingToolType::PriceNote, two_pt),
                        "signpost" => (DrawingToolType::Signpost, two_pt),
                        "arrow" => (DrawingToolType::Arrow, two_pt),
                        "arrow_marker" => (DrawingToolType::ArrowMarker, two_pt),
                        "arrow_up" => (DrawingToolType::ArrowMarkUp, vec![(to_dt(ts), price)]),
                        "arrow_down" => (DrawingToolType::ArrowMarkDown, vec![(to_dt(ts), price)]),
                        "arrow_left" => (DrawingToolType::ArrowMarkLeft, vec![(to_dt(ts), price)]),
                        "arrow_right" => {
                            (DrawingToolType::ArrowMarkRight, vec![(to_dt(ts), price)])
                        }
                        "anchored_text" => {
                            (DrawingToolType::AnchoredText, vec![(to_dt(ts), price)])
                        }
                        "pin" => (DrawingToolType::AnchoredNote, vec![(to_dt(ts), price)]),
                        "table" => (DrawingToolType::Table, vec![(to_dt(ts), price)]),
                        "comment" => (DrawingToolType::Comment, vec![(to_dt(ts), price)]),
                        "price_label" => (DrawingToolType::PriceLabel, vec![(to_dt(ts), price)]),
                        "flag" => (DrawingToolType::FlagNote, vec![(to_dt(ts), price)]),
                        "vertical_line" => {
                            (DrawingToolType::VerticalLine, vec![(to_dt(ts), price)])
                        }
                        "icon" => (DrawingToolType::FontIcon, vec![(to_dt(ts), price)]),
                        "sticker" => (DrawingToolType::Sticker, vec![(to_dt(ts), price)]),
                        _ => (DrawingToolType::TextLabel, vec![(to_dt(ts), price)]),
                    };
                    let style = crate::charts::DrawingStyleSpec {
                        color: Some(col),
                        stroke_width: Some(1.5),
                        font_size,
                        label: text.clone(),
                        text,
                        group: ai_group,
                        ..Default::default()
                    };
                    match target_chart.create_drawing_with_style(tool, &pts, style) {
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
                AiChartCommand::GenericDrawing {
                    tool,
                    points,
                    label,
                    text,
                    color_hex,
                    fill_hex,
                    line_style,
                    stroke_width,
                    font_size,
                    closed,
                } => {
                    let Some(resolved) = resolve_ai_drawing_tool(&tool) else {
                        return;
                    };
                    let pts: Vec<(DateTime<Utc>, f64)> =
                        points.into_iter().map(|(ts, p)| (to_dt(ts), p)).collect();
                    let style = crate::charts::DrawingStyleSpec {
                        color: color_hex
                            .as_deref()
                            .map(|h| parse_rgba_hex(Some(h), [56, 189, 248, 255])),
                        fill_color: fill_hex
                            .as_deref()
                            .map(|h| parse_rgba_hex(Some(h), [56, 189, 248, 42])),
                        line_style: parse_style(line_style.as_deref()),
                        stroke_width,
                        font_size,
                        closed,
                        label,
                        text,
                        group: ai_group,
                    };
                    match target_chart.create_drawing_with_style(resolved, &pts, style) {
                        Ok(_) => (None, true, false),
                        Err(err) => (
                            Some(format!(
                                "AI GenericDrawing ({tool}) skipped on slot #{}: {err}",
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

fn parse_rgba_hex(hex: Option<&str>, fallback: [u8; 4]) -> [u8; 4] {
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
    } else if raw.len() == 8 {
        if let (Ok(r), Ok(g), Ok(b), Ok(a)) = (
            u8::from_str_radix(&raw[0..2], 16),
            u8::from_str_radix(&raw[2..4], 16),
            u8::from_str_radix(&raw[4..6], 16),
            u8::from_str_radix(&raw[6..8], 16),
        ) {
            return [r, g, b, a];
        }
    }
    fallback
}

fn resolve_ai_drawing_tool(raw: &str) -> Option<DrawingToolType> {
    let key = raw.trim().to_ascii_lowercase().replace(['-', ' '], "_");
    let tool = match key.as_str() {
        "horizontal_line" | "horizontalline" | "hline" => DrawingToolType::HorizontalLine,
        "horizontal_ray" | "horizontalray" | "hray" => DrawingToolType::HorizontalRay,
        "vertical_line" | "verticalline" | "vline" => DrawingToolType::VerticalLine,
        "cross_line" | "crossline" => DrawingToolType::CrossLine,
        "trend_line" | "trendline" | "trend" => DrawingToolType::TrendLine,
        "ray" => DrawingToolType::Ray,
        "info_line" | "infoline" | "info" => DrawingToolType::InfoLine,
        "extended_line" | "extendedline" | "extended" => DrawingToolType::ExtendedLine,
        "trend_angle" | "trendangle" | "angle" => DrawingToolType::TrendAngle,
        "parallel_channel" | "parallelchannel" | "channel" => DrawingToolType::ParallelChannel,
        "regression_trend" | "regressiontrend" | "regression" | "linear_regression" => {
            DrawingToolType::RegressionTrend
        }
        "flat_top_bottom" | "flattopbottom" | "flat_channel" => DrawingToolType::FlatTopBottom,
        "disjoint_channel" | "disjointchannel" => DrawingToolType::DisjointChannel,
        "pitchfork" | "andrews_pitchfork" | "andrews" => DrawingToolType::Pitchfork,
        "schiff_pitchfork" | "schiffpitchfork" | "schiff" => DrawingToolType::SchiffPitchfork,
        "modified_schiff_pitchfork" | "modifiedschiffpitchfork" | "modified_schiff" => {
            DrawingToolType::ModifiedSchiffPitchfork
        }
        "inside_pitchfork" | "insidepitchfork" => DrawingToolType::InsidePitchfork,
        "fibonacci_retracement" | "fibonacciretracement" | "fib_retracement" | "fib" => {
            DrawingToolType::FibonacciRetracement
        }
        "fibonacci_extension" | "fibonacciextension" | "fib_extension" | "fib_ext" => {
            DrawingToolType::FibonacciExtension
        }
        "fibonacci_channel" | "fibonaccichannel" | "fib_channel" => {
            DrawingToolType::FibonacciChannel
        }
        "fibonacci_time_zones" | "fibonaccitimezones" | "fib_time_zones" => {
            DrawingToolType::FibonacciTimeZones
        }
        "fibonacci_speed_fan" | "fibonaccispeedfan" | "fib_speed_fan" | "speed_fan" => {
            DrawingToolType::FibonacciSpeedFan
        }
        "trend_based_fib_time" | "trendbasedfibtime" | "fib_trend_time" => {
            DrawingToolType::TrendBasedFibTime
        }
        "fibonacci_circles" | "fibonaccicircles" | "fib_circles" => {
            DrawingToolType::FibonacciCircles
        }
        "fibonacci_spiral" | "fibonaccispiral" | "fib_spiral" | "spiral" => {
            DrawingToolType::FibonacciSpiral
        }
        "fibonacci_speed_resistance_arcs"
        | "fibonaccispeedresistancearcs"
        | "fib_arcs"
        | "arcs" => DrawingToolType::FibonacciSpeedResistanceArcs,
        "fibonacci_wedge" | "fibonacciwedge" | "fib_wedge" => DrawingToolType::FibonacciWedge,
        "pitchfan" | "pitch_fan" => DrawingToolType::Pitchfan,
        "gann_box" | "gannbox" => DrawingToolType::GannBox,
        "gann_square" | "gannsquare" => DrawingToolType::GannSquare,
        "gann_fixed" | "gannfixed" => DrawingToolType::GannFixed,
        "gann_fan" | "gannfan" | "gann" => DrawingToolType::GannFan,
        "xabcd_pattern" | "xabcdpattern" | "xabcd" => DrawingToolType::XABCDPattern,
        "cypher_pattern" | "cypherpattern" | "cypher" => DrawingToolType::CypherPattern,
        "head_and_shoulders" | "headandshoulders" | "h&s" => DrawingToolType::HeadAndShoulders,
        "abcd_pattern" | "abcdpattern" | "abcd" => DrawingToolType::ABCDPattern,
        "triangle_pattern" | "trianglepattern" => DrawingToolType::TrianglePattern,
        "three_drives_pattern" | "threedrivespattern" | "three_drives" => {
            DrawingToolType::ThreeDrivesPattern
        }
        "elliott_impulse" | "elliottimpulse" | "impulse_wave" => DrawingToolType::ElliottImpulse,
        "elliott_correction" | "elliottcorrection" | "abc" => DrawingToolType::ElliottCorrection,
        "elliott_triangle" | "elliotttriangle" => DrawingToolType::ElliottTriangle,
        "elliott_double_combo" | "elliottdoublecombo" | "wxy" => {
            DrawingToolType::ElliottDoubleCombo
        }
        "elliott_triple_combo" | "elliotttriplecombo" | "wxyxz" => {
            DrawingToolType::ElliottTripleCombo
        }
        "cyclic_lines" | "cycliclines" | "cyclic" => DrawingToolType::CyclicLines,
        "time_cycles" | "timecycles" => DrawingToolType::TimeCycles,
        "sine_line" | "sineline" | "sine" => DrawingToolType::SineLine,
        "long_pos" | "longpos" | "long_position" | "longposition" | "long" => {
            DrawingToolType::LongPos
        }
        "short_pos" | "shortpos" | "short_position" | "shortposition" | "short" => {
            DrawingToolType::ShortPos
        }
        "forecast" | "prediction" => DrawingToolType::Forecast,
        "bars_pattern" | "barspattern" => DrawingToolType::BarsPattern,
        "ghost_feed" | "ghostfeed" => DrawingToolType::GhostFeed,
        "projection_tool" | "projectiontool" | "projection" => DrawingToolType::ProjectionTool,
        "anchored_vwap" | "anchoredvwap" | "avwap" => DrawingToolType::AnchoredVWAP,
        "fixed_range_volume_profile" | "fixedrangevolumeprofile" | "fixed_range_vp" => {
            DrawingToolType::FixedRangeVolumeProfile
        }
        "anchored_volume_profile" | "anchoredvolumeprofile" | "anchored_vp" => {
            DrawingToolType::AnchoredVolumeProfile
        }
        "measure" | "ruler" => DrawingToolType::Measure,
        "price_range" | "pricerange" => DrawingToolType::PriceRange,
        "date_range" | "daterange" | "time_range" => DrawingToolType::DateRange,
        "date_and_price_range" | "dateandpricerange" => DrawingToolType::DateAndPriceRange,
        "brush" | "freehand" | "paintbrush" => DrawingToolType::Brush,
        "highlighter" | "highlight" => DrawingToolType::Highlighter,
        "arrow_marker" | "arrowmarker" => DrawingToolType::ArrowMarker,
        "arrow" => DrawingToolType::Arrow,
        "arrow_mark_up" | "arrowmarkup" | "arrow_up" => DrawingToolType::ArrowMarkUp,
        "arrow_mark_down" | "arrowmarkdown" | "arrow_down" => DrawingToolType::ArrowMarkDown,
        "arrow_mark_left" | "arrowmarkleft" | "arrow_left" => DrawingToolType::ArrowMarkLeft,
        "arrow_mark_right" | "arrowmarkright" | "arrow_right" => DrawingToolType::ArrowMarkRight,
        "rect" | "rectangle" => DrawingToolType::Rect,
        "rotated_rect" | "rotatedrect" => DrawingToolType::RotatedRect,
        "path" | "multipath" => DrawingToolType::Path,
        "circle" => DrawingToolType::Circle,
        "ellipse" | "oval" => DrawingToolType::Ellipse,
        "polyline" | "poly_line" | "multiline" => DrawingToolType::Polyline,
        "triangle" => DrawingToolType::Triangle,
        "arc" => DrawingToolType::Arc,
        "sector" => DrawingToolType::Sector,
        "curve" | "bezier_quadro" => DrawingToolType::Curve,
        "double_curve" | "doublecurve" | "bezier_cubic" => DrawingToolType::DoubleCurve,
        "text_label" | "textlabel" | "text" | "label" => DrawingToolType::TextLabel,
        "anchored_text" | "anchoredtext" => DrawingToolType::AnchoredText,
        "note" | "text_note" | "textnote" => DrawingToolType::Note,
        "price_note" | "pricenote" => DrawingToolType::PriceNote,
        "anchored_note" | "anchorednote" | "pin" => DrawingToolType::AnchoredNote,
        "table" => DrawingToolType::Table,
        "callout" => DrawingToolType::Callout,
        "comment" => DrawingToolType::Comment,
        "price_label" | "pricelabel" => DrawingToolType::PriceLabel,
        "signpost" => DrawingToolType::Signpost,
        "flag_note" | "flagnote" | "flag" | "flagmark" => DrawingToolType::FlagNote,
        "font_icon" | "fonticon" | "icon" | "emoji" => DrawingToolType::FontIcon,
        "sticker" => DrawingToolType::Sticker,
        _ => return None,
    };
    Some(tool)
}
