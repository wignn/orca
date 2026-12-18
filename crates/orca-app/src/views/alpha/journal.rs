use std::collections::HashMap;

use chrono::{DateTime, Timelike, Utc};
use egui::{Align, CornerRadius, Frame, Layout, Margin, Pos2, RichText, Sense, Stroke, TextEdit};
use orca_core::Database;
use serde::{Deserialize, Serialize};

use crate::shell::format_price;
use crate::theme::OrcaTheme;
use crate::views::alpha::paper::{ClosedPaperTrade, PositionSide};

pub const TRADE_JOURNAL_KEY: &str = "orca_trade_journal_v1";
const MAX_JOURNAL_ENTRIES: usize = 500;

const SETUP_TAG_PRESETS: &[&str] = &["Breakout", "Pullback", "SMC OB", "Sweep", "Range"];
const EMOTION_TAG_PRESETS: &[&str] = &["Disciplined", "FOMO", "Revenge", "Hesitant"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TradingSession {
    Asia,
    London,
    Overlap,
    NewYork,
}

impl TradingSession {
    pub const ALL: [Self; 4] = [Self::Asia, Self::London, Self::Overlap, Self::NewYork];

    pub fn from_utc_ms(ts_ms: i64) -> Self {
        let dt = DateTime::<Utc>::from_timestamp_millis(ts_ms).unwrap_or_else(Utc::now);
        match dt.hour() {
            0..=6 => Self::Asia,
            7..=11 => Self::London,
            12..=15 => Self::Overlap,
            16..=20 => Self::NewYork,
            _ => Self::Asia,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Asia => "Asia",
            Self::London => "London",
            Self::Overlap => "LDN/NY",
            Self::NewYork => "New York",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct JournalEntry {
    pub id: String,
    pub symbol: String,
    pub side: PositionSide,
    pub size: f64,
    pub entry_price: f64,
    pub exit_price: f64,
    pub stop_loss: Option<f64>,
    pub take_profit: Option<f64>,
    pub realized_pnl: f64,
    pub r_multiple: Option<f64>,
    pub timeframe: String,
    pub opened_at_ms: i64,
    pub closed_at_ms: i64,
    pub duration_secs: i64,
    pub session: TradingSession,
    pub exit_reason: String,
    pub setup_tag: String,
    pub emotion_tag: String,
    pub notes: String,
    pub entry_snapshot: Option<String>,
    pub exit_snapshot: Option<String>,
}

impl Default for JournalEntry {
    fn default() -> Self {
        Self {
            id: String::new(),
            symbol: String::new(),
            side: PositionSide::Buy,
            size: 0.0,
            entry_price: 0.0,
            exit_price: 0.0,
            stop_loss: None,
            take_profit: None,
            realized_pnl: 0.0,
            r_multiple: None,
            timeframe: "15".to_string(),
            opened_at_ms: 0,
            closed_at_ms: 0,
            duration_secs: 0,
            session: TradingSession::London,
            exit_reason: "MANUAL".to_string(),
            setup_tag: String::new(),
            emotion_tag: String::new(),
            notes: String::new(),
            entry_snapshot: None,
            exit_snapshot: None,
        }
    }
}

pub fn compute_r_multiple(
    side: PositionSide,
    entry: f64,
    exit: f64,
    stop_loss: Option<f64>,
) -> Option<f64> {
    let sl = stop_loss.filter(|v| v.is_finite() && *v > 0.0)?;
    if !entry.is_finite() || !exit.is_finite() || entry <= 0.0 || exit <= 0.0 {
        return None;
    }
    let risk = match side {
        PositionSide::Buy => entry - sl,
        PositionSide::Sell => sl - entry,
    };
    if !risk.is_finite() || risk <= f64::EPSILON {
        return None;
    }
    let reward = match side {
        PositionSide::Buy => exit - entry,
        PositionSide::Sell => entry - exit,
    };
    Some(reward / risk)
}

#[derive(Debug, Clone, PartialEq)]
pub struct JournalBucketStat {
    pub label: String,
    pub trades: usize,
    pub wins: usize,
    pub net_pnl: f64,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct JournalAnalytics {
    pub total_trades: usize,
    pub wins: usize,
    pub losses: usize,
    pub breakevens: usize,
    pub win_rate_pct: f64,
    pub total_pnl: f64,
    pub profit_factor: Option<f64>,
    pub avg_win: Option<f64>,
    pub avg_loss: Option<f64>,
    pub avg_r: Option<f64>,
    pub max_drawdown: f64,
    pub best_trade: Option<f64>,
    pub worst_trade: Option<f64>,
    pub equity_curve: Vec<f64>,
    pub by_symbol: Vec<JournalBucketStat>,
    pub by_session: Vec<JournalBucketStat>,
}

pub fn compute_analytics(entries: &[JournalEntry]) -> JournalAnalytics {
    let mut out = JournalAnalytics::default();
    if entries.is_empty() {
        return out;
    }

    let mut chronological: Vec<&JournalEntry> = entries.iter().collect();
    chronological.sort_by_key(|e| (e.closed_at_ms, e.opened_at_ms));

    let mut gross_profit = 0.0_f64;
    let mut gross_loss = 0.0_f64;
    let mut r_sum = 0.0_f64;
    let mut r_count = 0usize;
    let mut cum_pnl = 0.0_f64;
    let mut peak = 0.0_f64;
    let mut sym_map: HashMap<String, (usize, usize, f64)> = HashMap::new();
    let mut ses_map: HashMap<TradingSession, (usize, usize, f64)> = HashMap::new();

    for entry in chronological {
        let pnl = if entry.realized_pnl.is_finite() {
            entry.realized_pnl
        } else {
            0.0
        };
        out.total_trades += 1;
        out.total_pnl += pnl;
        out.best_trade = Some(out.best_trade.map_or(pnl, |b| b.max(pnl)));
        out.worst_trade = Some(out.worst_trade.map_or(pnl, |w| w.min(pnl)));

        if pnl > 1e-9 {
            out.wins += 1;
            gross_profit += pnl;
        } else if pnl < -1e-9 {
            out.losses += 1;
            gross_loss += pnl.abs();
        } else {
            out.breakevens += 1;
        }

        if let Some(r) = entry.r_multiple.filter(|r| r.is_finite()) {
            r_sum += r;
            r_count += 1;
        }

        cum_pnl += pnl;
        peak = peak.max(cum_pnl);
        out.max_drawdown = out.max_drawdown.max(peak - cum_pnl);
        out.equity_curve.push(cum_pnl);

        let sym_key = entry.symbol.trim().to_ascii_uppercase();
        let sym_stat = sym_map.entry(sym_key).or_insert((0, 0, 0.0));
        sym_stat.0 += 1;
        if pnl > 1e-9 {
            sym_stat.1 += 1;
        }
        sym_stat.2 += pnl;

        let ses_stat = ses_map.entry(entry.session).or_insert((0, 0, 0.0));
        ses_stat.0 += 1;
        if pnl > 1e-9 {
            ses_stat.1 += 1;
        }
        ses_stat.2 += pnl;
    }

    if out.total_trades > 0 {
        out.win_rate_pct = (out.wins as f64 / out.total_trades as f64) * 100.0;
    }
    if out.wins > 0 {
        out.avg_win = Some(gross_profit / out.wins as f64);
    }
    if out.losses > 0 {
        out.avg_loss = Some(gross_loss / out.losses as f64);
    }
    if gross_loss > 1e-9 {
        out.profit_factor = Some(gross_profit / gross_loss);
    }
    if r_count > 0 {
        out.avg_r = Some(r_sum / r_count as f64);
    }

    let mut by_symbol: Vec<JournalBucketStat> = sym_map
        .into_iter()
        .map(|(label, (trades, wins, net_pnl))| JournalBucketStat {
            label,
            trades,
            wins,
            net_pnl,
        })
        .collect();
    by_symbol.sort_by(|a, b| {
        b.trades
            .cmp(&a.trades)
            .then_with(|| b.net_pnl.total_cmp(&a.net_pnl))
    });
    out.by_symbol = by_symbol;

    out.by_session = TradingSession::ALL
        .iter()
        .filter_map(|ses| {
            ses_map.get(ses).map(|&(trades, wins, net_pnl)| JournalBucketStat {
                label: ses.label().to_string(),
                trades,
                wins,
                net_pnl,
            })
        })
        .collect();

    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JournalPanelAction {
    Changed,
    ExportCsv,
    ExportMarkdown,
    ReviewWithAi(String),
    FocusSymbol(String),
    OpenSnapshot(String),
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TradeJournalState {
    pub entries: Vec<JournalEntry>,
    pub selected_id: Option<String>,
    pub filter_symbol: String,
    pub filter_tag: String,
    #[serde(skip)]
    pub pending_entry_snapshots: HashMap<String, String>,
    #[serde(skip)]
    pub last_status: Option<String>,
}

impl TradeJournalState {
    pub fn load_from_db(db: &Database) -> Self {
        let mut state = db
            .get_setting(TRADE_JOURNAL_KEY)
            .ok()
            .flatten()
            .and_then(|raw| serde_json::from_str::<Self>(&raw).ok())
            .unwrap_or_default();
        if state.selected_id.is_none() {
            state.selected_id = state.entries.first().map(|e| e.id.clone());
        }
        state
    }

    pub fn save_to_db(&self, db: &Database) -> Result<(), String> {
        let json = serde_json::to_string(self)
            .map_err(|e| format!("Failed to serialize trade journal: {e}"))?;
        db.set_setting(TRADE_JOURNAL_KEY, &json)
    }

    pub fn record_entry_snapshot(&mut self, pos_id: &str, path: String) {
        if !pos_id.trim().is_empty() && !path.trim().is_empty() {
            self.pending_entry_snapshots.insert(pos_id.to_string(), path);
        }
    }

    pub fn record_closed_trade(
        &mut self,
        trade: &ClosedPaperTrade,
        timeframe: &str,
        exit_snapshot: Option<String>,
    ) {
        if self.entries.iter().any(|e| e.id == trade.id) {
            return;
        }
        let opened_at = if trade.opened_at_ms > 0 {
            trade.opened_at_ms
        } else {
            trade.closed_at_ms
        };
        let duration_secs = ((trade.closed_at_ms - opened_at) / 1000).max(0);
        let session = TradingSession::from_utc_ms(opened_at);
        let r_multiple = compute_r_multiple(
            trade.side,
            trade.entry_price,
            trade.exit_price,
            trade.stop_loss,
        );
        let entry_snapshot = self.pending_entry_snapshots.remove(&trade.id);
        let entry = JournalEntry {
            id: trade.id.clone(),
            symbol: trade.symbol.clone(),
            side: trade.side,
            size: trade.size,
            entry_price: trade.entry_price,
            exit_price: trade.exit_price,
            stop_loss: trade.stop_loss,
            take_profit: trade.take_profit,
            realized_pnl: trade.realized_pnl,
            r_multiple,
            timeframe: timeframe.to_string(),
            opened_at_ms: opened_at,
            closed_at_ms: trade.closed_at_ms,
            duration_secs,
            session,
            exit_reason: trade.exit_reason.clone(),
            setup_tag: String::new(),
            emotion_tag: String::new(),
            notes: String::new(),
            entry_snapshot,
            exit_snapshot,
        };
        self.entries.insert(0, entry);
        if self.entries.len() > MAX_JOURNAL_ENTRIES {
            self.entries.truncate(MAX_JOURNAL_ENTRIES);
        }
        self.selected_id = Some(trade.id.clone());
    }

    pub fn delete_entry(&mut self, id: &str) -> bool {
        let before = self.entries.len();
        self.entries.retain(|e| e.id != id);
        if self.selected_id.as_deref() == Some(id) {
            self.selected_id = self.entries.first().map(|e| e.id.clone());
        }
        self.entries.len() < before
    }

    pub fn export_csv(&self) -> String {
        let mut lines = vec![
            "ID,Symbol,Side,Size,Entry,Exit,StopLoss,TakeProfit,RealizedPnL,RMultiple,Timeframe,Session,DurationSecs,ExitReason,SetupTag,EmotionTag,ClosedAt"
                .to_string(),
        ];
        for e in &self.entries {
            let sl = e.stop_loss.map(|v| v.to_string()).unwrap_or_default();
            let tp = e.take_profit.map(|v| v.to_string()).unwrap_or_default();
            let r = e.r_multiple.map(|v| format!("{v:.2}")).unwrap_or_default();
            let closed = DateTime::<Utc>::from_timestamp_millis(e.closed_at_ms)
                .unwrap_or_else(Utc::now)
                .to_rfc3339();
            lines.push(format!(
                "{},{},{},{},{},{},{},{},{:.2},{},{},{},{},{},{},{},{}",
                e.id,
                e.symbol,
                e.side.label(),
                e.size,
                e.entry_price,
                e.exit_price,
                sl,
                tp,
                e.realized_pnl,
                r,
                e.timeframe,
                e.session.label(),
                e.duration_secs,
                e.exit_reason.replace(',', ";"),
                e.setup_tag.replace(',', ";"),
                e.emotion_tag.replace(',', ";"),
                closed
            ));
        }
        lines.join("\n")
    }

    pub fn export_markdown(&self) -> String {
        let stats = compute_analytics(&self.entries);
        let mut out = vec![
            "# ORCA Enterprise Trading Journal".to_string(),
            String::new(),
            format!(
                "- Total Trades: {} ({}W / {}L / {}BE)",
                stats.total_trades, stats.wins, stats.losses, stats.breakevens
            ),
            format!("- Win Rate: {:.1}%", stats.win_rate_pct),
            format!("- Net Realized P&L: ${:+.2}", stats.total_pnl),
            format!(
                "- Profit Factor: {}",
                stats
                    .profit_factor
                    .map(|pf| format!("{pf:.2}"))
                    .unwrap_or_else(|| "n/a".to_string())
            ),
            format!(
                "- Average R: {}",
                stats
                    .avg_r
                    .map(|r| format!("{r:+.2}R"))
                    .unwrap_or_else(|| "n/a".to_string())
            ),
            format!("- Max Drawdown: ${:.2}", stats.max_drawdown),
            String::new(),
            "## Trade Log".to_string(),
            String::new(),
            "| Symbol | Side | Size | Entry | Exit | P&L | R | Session | Setup | Emotion | Reason |"
                .to_string(),
            "| --- | --- | ---: | ---: | ---: | ---: | ---: | --- | --- | --- | --- |"
                .to_string(),
        ];

        for e in &self.entries {
            let r_str = e
                .r_multiple
                .map(|v| format!("{v:+.2}R"))
                .unwrap_or_else(|| "--".to_string());
            out.push(format!(
                "| {} | {} | {} | {} | {} | ${:+.2} | {} | {} | {} | {} | {} |",
                e.symbol,
                e.side.label(),
                e.size,
                format_price(e.entry_price),
                format_price(e.exit_price),
                e.realized_pnl,
                r_str,
                e.session.label(),
                if e.setup_tag.is_empty() { "--" } else { &e.setup_tag },
                if e.emotion_tag.is_empty() { "--" } else { &e.emotion_tag },
                e.exit_reason,
            ));
        }

        out.join("\n")
    }

    pub fn build_ai_review_prompt(&self) -> String {
        let stats = compute_analytics(&self.entries);
        let mut lines = vec![
            "Review my trading journal performance and identify concrete edge leaks, session biases, emotional mistakes, and top 3 actionable rules to improve consistency:".to_string(),
            format!(
                "Summary: {} trades | WinRate {:.1}% | NetPnL ${:+.2} | PF {} | AvgR {} | MaxDD ${:.2}",
                stats.total_trades,
                stats.win_rate_pct,
                stats.total_pnl,
                stats
                    .profit_factor
                    .map(|pf| format!("{pf:.2}"))
                    .unwrap_or_else(|| "n/a".to_string()),
                stats
                    .avg_r
                    .map(|r| format!("{r:+.2}R"))
                    .unwrap_or_else(|| "n/a".to_string()),
                stats.max_drawdown,
            ),
        ];

        if !stats.by_session.is_empty() {
            let ses_summary: Vec<String> = stats
                .by_session
                .iter()
                .map(|s| format!("{}: {} trades (${:+.2})", s.label, s.trades, s.net_pnl))
                .collect();
            lines.push(format!("By Session: {}", ses_summary.join(" | ")));
        }

        lines.push("Recent trades (newest first):".to_string());
        for (idx, e) in self.entries.iter().take(20).enumerate() {
            lines.push(format!(
                "{}. {} {} qty={} entry={} exit={} pnl=${:+.2} r={} session={} setup=\"{}\" emotion=\"{}\" reason={} note=\"{}\"",
                idx + 1,
                e.symbol,
                e.side.label(),
                e.size,
                format_price(e.entry_price),
                format_price(e.exit_price),
                e.realized_pnl,
                e.r_multiple.map(|r| format!("{r:+.2}R")).unwrap_or_else(|| "n/a".to_string()),
                e.session.label(),
                e.setup_tag,
                e.emotion_tag,
                e.exit_reason,
                e.notes.replace('\n', " "),
            ));
        }
        lines.join("\n")
    }
}

fn format_duration(secs: i64) -> String {
    let s = secs.max(0);
    if s >= 3600 {
        format!("{}h {}m", s / 3600, (s % 3600) / 60)
    } else if s >= 60 {
        format!("{}m {}s", s / 60, s % 60)
    } else {
        format!("{s}s")
    }
}

fn draw_equity_curve(ui: &mut egui::Ui, theme: &OrcaTheme, curve: &[f64]) {
    let w = ui.available_width().max(120.0);
    let h = 44.0;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(w, h), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(2), theme.bg());
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(2),
        Stroke::new(1.0, theme.line_2()),
        egui::StrokeKind::Inside,
    );

    if curve.is_empty() {
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "Close paper trades to populate equity curve",
            egui::FontId::monospace(9.5),
            theme.muted(),
        );
        return;
    }

    let mut min_v = 0.0_f64;
    let mut max_v = 0.0_f64;
    for &v in curve {
        if v.is_finite() {
            min_v = min_v.min(v);
            max_v = max_v.max(v);
        }
    }
    let span = (max_v - min_v).max(1.0);
    let pad = 4.0;
    let iw = (rect.width() - pad * 2.0).max(1.0);
    let ih = (rect.height() - pad * 2.0).max(1.0);

    // Zero baseline
    let zero_y = rect.bottom() - pad - (((0.0 - min_v) / span) as f32).clamp(0.0, 1.0) * ih;
    ui.painter().line_segment(
        [Pos2::new(rect.left() + pad, zero_y), Pos2::new(rect.right() - pad, zero_y)],
        Stroke::new(0.8, theme.line_2()),
    );

    let mut pts = Vec::with_capacity(curve.len() + 1);
    pts.push(Pos2::new(rect.left() + pad, zero_y));
    let denom = curve.len().max(1) as f32;
    for (idx, &v) in curve.iter().enumerate() {
        let x = rect.left() + pad + ((idx + 1) as f32 / denom) * iw;
        let ny = (((v - min_v) / span) as f32).clamp(0.0, 1.0);
        let y = rect.bottom() - pad - ny * ih;
        pts.push(Pos2::new(x, y));
    }
    let col = if curve.last().copied().unwrap_or(0.0) >= 0.0 {
        theme.up()
    } else {
        theme.down()
    };
    ui.painter().add(egui::Shape::line(pts, Stroke::new(1.5, col)));
}

pub fn render_journal_panel(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    state: &mut TradeJournalState,
) -> Option<JournalPanelAction> {
    let mut action = None;
    let stats = compute_analytics(&state.entries);

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(7.0, 4.0);
        ui.label(
            RichText::new("TRADE JOURNAL")
                .size(11.0)
                .strong()
                .monospace()
                .color(theme.accent()),
        );
        ui.label(
            RichText::new(format!("{} TRADES", stats.total_trades))
                .size(10.0)
                .monospace()
                .color(theme.text()),
        );
        ui.label(
            RichText::new(format!("WIN {:.1}%", stats.win_rate_pct))
                .size(10.0)
                .monospace()
                .color(if stats.win_rate_pct >= 50.0 {
                    theme.up()
                } else {
                    theme.text_2()
                }),
        );
        let pf_lbl = stats
            .profit_factor
            .map(|pf| format!("PF {pf:.2}"))
            .unwrap_or_else(|| "PF n/a".to_string());
        ui.label(
            RichText::new(pf_lbl)
                .size(10.0)
                .monospace()
                .color(theme.text_2()),
        );
        ui.label(
            RichText::new(format!("NET ${:+.2}", stats.total_pnl))
                .size(10.0)
                .strong()
                .monospace()
                .color(if stats.total_pnl >= 0.0 {
                    theme.up()
                } else {
                    theme.down()
                }),
        );
        if let Some(avg_r) = stats.avg_r {
            ui.label(
                RichText::new(format!("AVG {avg_r:+.2}R"))
                    .size(10.0)
                    .monospace()
                    .color(if avg_r >= 0.0 { theme.up() } else { theme.down() }),
            );
        }
        ui.label(
            RichText::new(format!("DD ${:.2}", stats.max_drawdown))
                .size(10.0)
                .monospace()
                .color(theme.muted()),
        );

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let can_review = !state.entries.is_empty();
            if ui
                .add_enabled(
                    can_review,
                    egui::Button::new(
                        RichText::new("REVIEW WITH AI")
                            .size(9.5)
                            .strong()
                            .monospace()
                            .color(theme.on_accent()),
                    )
                    .fill(theme.accent())
                    .corner_radius(CornerRadius::same(2)),
                )
                .clicked()
            {
                action = Some(JournalPanelAction::ReviewWithAi(state.build_ai_review_prompt()));
            }
            if ui.small_button("MD").on_hover_text("Export Markdown report").clicked() {
                action = Some(JournalPanelAction::ExportMarkdown);
            }
            if ui.small_button("CSV").on_hover_text("Export trades CSV").clicked() {
                action = Some(JournalPanelAction::ExportCsv);
            }
        });
    });

    if let Some(status) = &state.last_status {
        ui.label(RichText::new(status).size(9.5).monospace().color(theme.accent()));
    }

    ui.add_space(4.0);
    let total_w = ui.available_width().max(300.0);
    let gap = 8.0;
    let left_w = ((total_w - gap) * 0.48).floor().max(140.0);
    let right_w = (total_w - gap - left_w).max(140.0);

    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = gap;

        // Left column: Equity Curve + Session Breakdown + Filterable Entry List
        ui.allocate_ui_with_layout(
            egui::vec2(left_w, 0.0),
            Layout::top_down(Align::Min),
            |ui| {
                ui.set_width(left_w);
                ui.set_max_width(left_w);
                ui.spacing_mut().item_spacing.y = 4.0;

                draw_equity_curve(ui, theme, &stats.equity_curve);

                if !stats.by_session.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(6.0, 2.0);
                        for s in &stats.by_session {
                            ui.label(
                                RichText::new(format!("{}: ${:+.0} ({})", s.label, s.net_pnl, s.trades))
                                    .size(9.5)
                                    .monospace()
                                    .color(if s.net_pnl >= 0.0 {
                                        theme.up()
                                    } else {
                                        theme.down()
                                    }),
                            );
                        }
                    });
                }

                ui.horizontal(|ui| {
                    let half = ((left_w - 6.0) * 0.5).max(60.0);
                    ui.add_sized(
                        [half, 20.0],
                        TextEdit::singleline(&mut state.filter_symbol)
                            .hint_text("Filter sym…")
                            .font(egui::FontId::monospace(10.0)),
                    );
                    ui.add_sized(
                        [half, 20.0],
                        TextEdit::singleline(&mut state.filter_tag)
                            .hint_text("Filter tag…")
                            .font(egui::FontId::monospace(10.0)),
                    );
                });

                let sym_q = state.filter_symbol.trim().to_ascii_lowercase();
                let tag_q = state.filter_tag.trim().to_ascii_lowercase();
                egui::ScrollArea::vertical()
                    .id_salt("alpha_journal_entries_scroll")
                    .max_height(135.0)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        let mut empty = true;
                        for entry in &state.entries {
                            if !sym_q.is_empty()
                                && !entry.symbol.to_ascii_lowercase().contains(&sym_q)
                            {
                                continue;
                            }
                            if !tag_q.is_empty()
                                && !entry.setup_tag.to_ascii_lowercase().contains(&tag_q)
                                && !entry.emotion_tag.to_ascii_lowercase().contains(&tag_q)
                                && !entry.notes.to_ascii_lowercase().contains(&tag_q)
                            {
                                continue;
                            }
                            empty = false;
                            let selected = state.selected_id.as_deref() == Some(entry.id.as_str());
                            let resp = Frame::NONE
                                .fill(if selected { theme.sel() } else { theme.bar_2() })
                                .stroke(Stroke::new(
                                    1.0,
                                    if selected { theme.accent() } else { theme.line_2() },
                                ))
                                .corner_radius(CornerRadius::same(2))
                                .inner_margin(Margin::symmetric(6, 3))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(entry.symbol.as_str())
                                                .size(10.0)
                                                .strong()
                                                .monospace()
                                                .color(theme.accent()),
                                        );
                                        ui.label(
                                            RichText::new(entry.side.label())
                                                .size(9.5)
                                                .monospace()
                                                .color(match entry.side {
                                                    PositionSide::Buy => theme.up(),
                                                    PositionSide::Sell => theme.down(),
                                                }),
                                        );
                                        if !entry.setup_tag.is_empty() {
                                            ui.label(
                                                RichText::new(format!("[{}]", entry.setup_tag))
                                                    .size(9.0)
                                                    .monospace()
                                                    .color(theme.text_2()),
                                            );
                                        }
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                ui.label(
                                                    RichText::new(format!("${:+.2}", entry.realized_pnl))
                                                        .size(10.0)
                                                        .strong()
                                                        .monospace()
                                                        .color(if entry.realized_pnl >= 0.0 {
                                                            theme.up()
                                                        } else {
                                                            theme.down()
                                                        }),
                                                );
                                                if let Some(r) = entry.r_multiple {
                                                    ui.label(
                                                        RichText::new(format!("{r:+.1}R"))
                                                            .size(9.5)
                                                            .monospace()
                                                            .color(theme.muted()),
                                                    );
                                                }
                                            },
                                        );
                                    });
                                })
                                .response
                                .interact(Sense::click());
                            if resp.clicked() {
                                state.selected_id = Some(entry.id.clone());
                            }
                        }
                        if empty {
                            ui.label(
                                RichText::new("No matching journal trades.")
                                    .size(10.0)
                                    .monospace()
                                    .color(theme.muted()),
                            );
                        }
                    });
            },
        );

        // Right column: Selected Entry Tagging & Notes
        ui.allocate_ui_with_layout(
            egui::vec2(right_w, 0.0),
            Layout::top_down(Align::Min),
            |ui| {
                ui.set_width(right_w);
                ui.set_max_width(right_w);
                ui.spacing_mut().item_spacing.y = 4.0;

                let sel_id = state.selected_id.clone();
                let mut delete_target = None;
                let mut modified = false;

                if let Some(entry) = sel_id
                    .as_deref()
                    .and_then(|id| state.entries.iter_mut().find(|e| e.id == id))
                {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(6.0, 2.0);
                        if ui
                            .selectable_label(
                                false,
                                RichText::new(&entry.symbol)
                                    .size(10.5)
                                    .strong()
                                    .monospace()
                                    .color(theme.accent()),
                            )
                            .clicked()
                        {
                            action = Some(JournalPanelAction::FocusSymbol(entry.symbol.clone()));
                        }
                        ui.label(
                            RichText::new(format!(
                                "{} {} {} -> {} · {} · {} · {}",
                                entry.side.label(),
                                entry.size,
                                format_price(entry.entry_price),
                                format_price(entry.exit_price),
                                entry.exit_reason,
                                entry.session.label(),
                                format_duration(entry.duration_secs),
                            ))
                            .size(9.5)
                            .monospace()
                            .color(theme.text_2()),
                        );
                    });

                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(4.0, 3.0);
                        ui.label(RichText::new("SETUP:").size(9.5).monospace().color(theme.muted()));
                        for &tag in SETUP_TAG_PRESETS {
                            let active = entry.setup_tag.eq_ignore_ascii_case(tag);
                            if ui.selectable_label(active, tag).clicked() {
                                entry.setup_tag = if active {
                                    String::new()
                                } else {
                                    tag.to_string()
                                };
                                modified = true;
                            }
                        }
                    });

                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(4.0, 3.0);
                        ui.label(RichText::new("STATE:").size(9.5).monospace().color(theme.muted()));
                        for &emo in EMOTION_TAG_PRESETS {
                            let active = entry.emotion_tag.eq_ignore_ascii_case(emo);
                            if ui.selectable_label(active, emo).clicked() {
                                entry.emotion_tag = if active {
                                    String::new()
                                } else {
                                    emo.to_string()
                                };
                                modified = true;
                            }
                        }
                    });

                    let note_resp = ui.add_sized(
                        [(right_w - 6.0).max(120.0), 54.0],
                        TextEdit::multiline(&mut entry.notes)
                            .hint_text("Trade thesis, execution lessons, mistake check…")
                            .font(egui::FontId::monospace(10.0)),
                    );
                    if note_resp.changed() {
                        modified = true;
                    }

                    ui.horizontal(|ui| {
                        if let Some(p) = &entry.entry_snapshot {
                            if ui.small_button("ENTRY PNG").clicked() {
                                action = Some(JournalPanelAction::OpenSnapshot(p.clone()));
                            }
                        }
                        if let Some(p) = &entry.exit_snapshot {
                            if ui.small_button("EXIT PNG").clicked() {
                                action = Some(JournalPanelAction::OpenSnapshot(p.clone()));
                            }
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.small_button("DELETE").clicked() {
                                delete_target = Some(entry.id.clone());
                            }
                        });
                    });
                } else {
                    ui.label(
                        RichText::new("Select a closed trade on the left to tag setup, emotion, and notes.")
                            .size(10.0)
                            .color(theme.muted()),
                    );
                }

                if let Some(id) = delete_target {
                    if state.delete_entry(&id) {
                        action = Some(JournalPanelAction::Changed);
                    }
                } else if modified {
                    action = Some(JournalPanelAction::Changed);
                }
            },
        );
    });

    action
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Rect;
    use orca_core::paths::AppPaths;
    use uuid::Uuid;

    fn sample_closed(
        id: &str,
        symbol: &str,
        side: PositionSide,
        entry: f64,
        exit: f64,
        sl: Option<f64>,
        pnl: f64,
        closed_at_ms: i64,
    ) -> ClosedPaperTrade {
        ClosedPaperTrade {
            id: id.to_string(),
            symbol: symbol.to_string(),
            side,
            size: 1.0,
            entry_price: entry,
            exit_price: exit,
            realized_pnl: pnl,
            exit_reason: "TP".to_string(),
            stop_loss: sl,
            take_profit: None,
            opened_at_ms: closed_at_ms - 180_000,
            closed_at_ms,
        }
    }

    #[test]
    fn journal_analytics_computes_win_rate_pf_r_multiple_and_drawdown() {
        let mut state = TradeJournalState::default();
        state.record_entry_snapshot("t1", "entry1.png".to_string());
        // Win: risk 100, reward 200 -> +2.0R, +200 PnL
        state.record_closed_trade(
            &sample_closed("t1", "BTCUSDT", PositionSide::Buy, 1000.0, 1200.0, Some(900.0), 200.0, 1_700_030_000_000),
            "15",
            Some("exit1.png".to_string()),
        );
        // Loss: risk 100, reward -100 -> -1.0R, -100 PnL
        state.record_closed_trade(
            &sample_closed("t2", "XAUUSD", PositionSide::Sell, 2000.0, 2100.0, Some(2100.0), -100.0, 1_700_040_000_000),
            "15",
            None,
        );
        // Win: +50 PnL
        state.record_closed_trade(
            &sample_closed("t3", "BTCUSDT", PositionSide::Buy, 1000.0, 1050.0, None, 50.0, 1_700_050_000_000),
            "60",
            None,
        );

        let stats = compute_analytics(&state.entries);
        assert_eq!(stats.total_trades, 3);
        assert_eq!(stats.wins, 2);
        assert_eq!(stats.losses, 1);
        assert!((stats.win_rate_pct - 66.66666).abs() < 1e-2);
        assert!((stats.total_pnl - 150.0).abs() < 1e-6);
        assert!((stats.profit_factor.unwrap() - 2.5).abs() < 1e-6);
        assert!((stats.max_drawdown - 100.0).abs() < 1e-6);
        assert!((stats.avg_r.unwrap() - 0.5).abs() < 1e-6);
        assert_eq!(stats.equity_curve, vec![200.0, 100.0, 150.0]);
        assert_eq!(state.entries.last().and_then(|e| e.entry_snapshot.as_deref()), Some("entry1.png"));

        let csv = state.export_csv();
        assert!(csv.contains("BTCUSDT"));
        let md = state.export_markdown();
        assert!(md.contains("Profit Factor: 2.50"));
        let prompt = state.build_ai_review_prompt();
        assert!(prompt.contains("Review my trading journal performance"));
    }

    #[test]
    fn journal_roundtrips_sqlite_and_renders_headlessly() {
        let dir = std::env::temp_dir().join(format!("orca-journal-{}", Uuid::new_v4()));
        let paths = AppPaths::from_data_dir(dir.clone());
        let db = Database::open_isolated(&paths).expect("db opens");

        let mut state = TradeJournalState::default();
        state.record_closed_trade(
            &sample_closed("j1", "BTCUSDT", PositionSide::Buy, 90_000.0, 91_000.0, Some(89_500.0), 100.0, 1_700_050_000_000),
            "15",
            None,
        );
        state.entries[0].setup_tag = "Breakout".to_string();
        state.entries[0].emotion_tag = "Disciplined".to_string();
        state.save_to_db(&db).expect("save succeeds");

        let mut restored = TradeJournalState::load_from_db(&db);
        assert_eq!(restored.entries.len(), 1);
        assert_eq!(restored.entries[0].setup_tag, "Breakout");

        let theme = OrcaTheme::default();
        let ctx = egui::Context::default();
        let out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1040.0, 260.0))),
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = render_journal_panel(ui, &theme, &mut restored);
                });
            },
        );
        let dbg = format!("{:?}", out.shapes);
        out.drop_without_applying_deltas();
        assert!(dbg.contains("TRADE JOURNAL"));
        assert!(dbg.contains("REVIEW WITH AI"));

        let _ = std::fs::remove_dir_all(dir);
    }
}
