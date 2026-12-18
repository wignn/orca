use std::collections::HashMap;

use chrono::{DateTime, Utc};
use egui::{Align, CornerRadius, Frame, Layout, Margin, RichText, Stroke, TextEdit};
use egui_charts::model::{LineStyle, PriceLine};
use orca_core::market_ipc::MarketTick;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::shell::format_price;
use crate::theme::OrcaTheme;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum AccountType {
    #[default]
    Standard,
    Cent,
}

impl AccountType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Cent => "cent",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PositionSide {
    Buy,
    Sell,
}

impl PositionSide {
    pub fn label(self) -> &'static str {
        match self {
            Self::Buy => "BUY",
            Self::Sell => "SELL",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedPositionCandidate {
    pub symbol: String,
    pub side: PositionSide,
    pub size: f64,
    pub entry_price: f64,
    pub stop_loss: Option<f64>,
    pub take_profit: Option<f64>,
    pub ticket: Option<String>,
    pub account_type: AccountType,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ParsePositionsResult {
    pub positions: Vec<ParsedPositionCandidate>,
    pub errors: Vec<String>,
    pub total_parsed: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PaperPosition {
    pub id: String,
    pub symbol: String,
    pub side: PositionSide,
    pub size: f64,
    pub entry_price: f64,
    pub mark_price: f64,
    pub stop_loss: Option<f64>,
    pub take_profit: Option<f64>,
    pub unrealized_pnl: f64,
    pub ticket: Option<String>,
    pub account_type: AccountType,
    pub opened_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClosedPaperTrade {
    pub id: String,
    pub symbol: String,
    pub side: PositionSide,
    pub size: f64,
    pub entry_price: f64,
    pub exit_price: f64,
    pub realized_pnl: f64,
    pub exit_reason: String,
    #[serde(default)]
    pub stop_loss: Option<f64>,
    #[serde(default)]
    pub take_profit: Option<f64>,
    #[serde(default)]
    pub opened_at_ms: i64,
    pub closed_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PaperAccountData {
    pub balance: f64,
    pub equity: f64,
    pub positions: Vec<PaperPosition>,
    pub history: Vec<ClosedPaperTrade>,
}

impl Default for PaperAccountData {
    fn default() -> Self {
        Self {
            balance: 100_000.0,
            equity: 100_000.0,
            positions: Vec::new(),
            history: Vec::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct PaperTradingState {
    pub account: PaperAccountData,
    pub order_qty_input: String,
    pub sl_input: String,
    pub tp_input: String,
    pub show_import_modal: bool,
    pub import_text: String,
    pub import_default_account: AccountType,
    pub last_import_errors: Vec<String>,
    pub last_status: Option<String>,
}

impl Default for PaperTradingState {
    fn default() -> Self {
        Self {
            account: PaperAccountData::default(),
            order_qty_input: "0.10".to_string(),
            sl_input: String::new(),
            tp_input: String::new(),
            show_import_modal: false,
            import_text: String::new(),
            import_default_account: AccountType::Standard,
            last_import_errors: Vec::new(),
            last_status: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum PaperPanelAction {
    Changed,
    Opened(String),
    Closed(ClosedPaperTrade),
    FocusSymbol(String),
}

const HEADER_KEYWORDS: &[&str] = &[
    "symbol",
    "ticket",
    "lots",
    "volume",
    "price",
    "s/l",
    "t/p",
    "accounttype",
    "open price",
    "side",
    "entryprice",
];

fn detect_delimiter(line: &str) -> Option<char> {
    if line.contains('\t') {
        Some('\t')
    } else if line.contains(',') {
        Some(',')
    } else if line.contains(';') {
        Some(';')
    } else {
        None
    }
}

fn has_decimal_price(line: &str) -> bool {
    let bytes = line.as_bytes();
    for i in 1..bytes.len().saturating_sub(1) {
        if bytes[i] == b'.' && bytes[i - 1].is_ascii_digit() && bytes[i + 1].is_ascii_digit() {
            return true;
        }
    }
    false
}

fn is_header_row(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    let matched = HEADER_KEYWORDS
        .iter()
        .filter(|kw| lower.contains(*kw))
        .count();
    matched >= 2 && !has_decimal_price(line)
}

fn parse_header_row(line: &str) -> Option<HashMap<&'static str, usize>> {
    let delim = detect_delimiter(line)?;
    let mut map = HashMap::new();
    for (idx, raw_col) in line.split(delim).enumerate() {
        let col = raw_col
            .trim()
            .trim_matches(|c| c == '"' || c == '\'')
            .to_ascii_lowercase();
        match col.as_str() {
            "ticket" | "position" | "order" | "id" => {
                map.insert("ticket", idx);
            }
            "symbol" | "item" | "pair" | "asset" => {
                map.insert("symbol", idx);
            }
            "side" | "type" | "action" | "direction" => {
                map.insert("side", idx);
            }
            "lots" | "size" | "volume" | "qty" | "quantity" => {
                map.insert("size", idx);
            }
            "entryprice" | "price" | "openprice" | "open price" | "open" => {
                map.insert("entry_price", idx);
            }
            "stoploss" | "sl" | "s/l" | "stop loss" => {
                map.insert("stop_loss", idx);
            }
            "takeprofit" | "tp" | "t/p" | "take profit" => {
                map.insert("take_profit", idx);
            }
            "accounttype" | "account type" | "account" => {
                map.insert("account_type", idx);
            }
            _ => {}
        }
    }
    if map.contains_key("symbol")
        && (map.contains_key("side")
            || map.contains_key("size")
            || map.contains_key("entry_price"))
    {
        Some(map)
    } else {
        None
    }
}

fn parse_pos_num(raw: &str) -> Option<f64> {
    raw.trim()
        .replace(',', "")
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && *v > 0.0)
}

fn parse_side_token(raw: &str) -> Option<PositionSide> {
    match raw.trim().to_ascii_uppercase().as_str() {
        "BUY" | "LONG" => Some(PositionSide::Buy),
        "SELL" | "SHORT" => Some(PositionSide::Sell),
        _ => None,
    }
}

fn is_valid_symbol_token(tok: &str) -> bool {
    let mut chars = tok.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    first.is_ascii_alphabetic()
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '/' | '-'))
}

fn extract_tagged_number(after_at: &str, tags: &[&str]) -> Option<f64> {
    let tokens: Vec<&str> = after_at.split_whitespace().collect();
    for (idx, tok) in tokens.iter().enumerate() {
        let upper = tok.to_ascii_uppercase();
        for tag in tags {
            if upper == *tag {
                if let Some(next) = tokens.get(idx + 1) {
                    return parse_pos_num(next);
                }
            }
            let prefix_eq = format!("{tag}=");
            let prefix_colon = format!("{tag}:");
            if let Some(rest) = upper
                .strip_prefix(&prefix_eq)
                .or_else(|| upper.strip_prefix(&prefix_colon))
            {
                return parse_pos_num(rest);
            }
        }
    }
    None
}

fn parse_shorthand_line(
    line: &str,
    default_account: AccountType,
) -> Option<ParsedPositionCandidate> {
    let at_idx = line.find('@')?;
    let before_at = line[..at_idx].trim();
    let after_at = line[at_idx + 1..].trim();

    let price_tok = after_at.split_whitespace().next()?;
    let entry_price = parse_pos_num(price_tok)?;
    let stop_loss = extract_tagged_number(after_at, &["SL", "S/L"]);
    let take_profit = extract_tagged_number(after_at, &["TP", "T/P"]);

    let mut account_type = default_account;
    let mut ticket = None;
    let mut side = None;
    let mut size = None;
    let mut symbol = None;

    for raw_tok in before_at.split(|c: char| c.is_whitespace() || c == ',') {
        let tok = raw_tok.trim();
        if tok.is_empty() {
            continue;
        }
        if tok.eq_ignore_ascii_case("cent") {
            account_type = AccountType::Cent;
            continue;
        }
        if tok.eq_ignore_ascii_case("standard") {
            account_type = AccountType::Standard;
            continue;
        }
        if let Some(stripped) = tok.strip_prefix('#') {
            if !stripped.is_empty() {
                ticket = Some(stripped.to_string());
            }
            continue;
        }
        if side.is_none() {
            if let Some(parsed_side) = parse_side_token(tok) {
                side = Some(parsed_side);
                continue;
            }
        }
        if let Ok(num) = tok.parse::<f64>() {
            if num <= 0.0 || !num.is_finite() {
                return None;
            }
            if size.is_none() {
                size = Some(num);
            }
        } else if symbol.is_none() && is_valid_symbol_token(tok) {
            symbol = Some(tok.to_ascii_uppercase());
        }
    }

    Some(ParsedPositionCandidate {
        symbol: symbol?,
        side: side?,
        size: size?,
        entry_price,
        stop_loss,
        take_profit,
        ticket,
        account_type,
    })
}

fn parse_mapped_row(
    cols: &[&str],
    map: &HashMap<&'static str, usize>,
    default_account: AccountType,
) -> Option<ParsedPositionCandidate> {
    let get_col = |key: &str| -> String {
        map.get(key)
            .and_then(|idx| cols.get(*idx))
            .map(|s| s.trim().trim_matches(|c| c == '"' || c == '\'').to_string())
            .unwrap_or_default()
    };

    let symbol = get_col("symbol");
    let side = parse_side_token(&get_col("side"))?;
    let size = parse_pos_num(&get_col("size"))?;
    let entry_price = parse_pos_num(&get_col("entry_price"))?;
    let stop_loss = parse_pos_num(&get_col("stop_loss"));
    let take_profit = parse_pos_num(&get_col("take_profit"));
    let raw_ticket = get_col("ticket");
    let ticket = (!raw_ticket.is_empty()).then_some(raw_ticket);
    let raw_acc = get_col("account_type").to_ascii_lowercase();
    let account_type = match raw_acc.as_str() {
        "cent" => AccountType::Cent,
        "standard" => AccountType::Standard,
        _ => default_account,
    };

    if symbol.is_empty() {
        return None;
    }

    Some(ParsedPositionCandidate {
        symbol: symbol.to_ascii_uppercase(),
        side,
        size,
        entry_price,
        stop_loss,
        take_profit,
        ticket,
        account_type,
    })
}

fn parse_freeform_tokens(
    tokens: &[&str],
    default_account: AccountType,
) -> Option<ParsedPositionCandidate> {
    let cleaned: Vec<String> = tokens
        .iter()
        .map(|t| t.trim().trim_matches(|c| c == '"' || c == '\'').to_string())
        .filter(|t| !t.is_empty())
        .collect();
    if cleaned.len() < 3 {
        return None;
    }

    let mut side = None;
    let mut side_idx = None;
    for (idx, tok) in cleaned.iter().enumerate() {
        if let Some(s) = parse_side_token(tok) {
            side = Some(s);
            side_idx = Some(idx);
            break;
        }
    }
    let side = side?;

    let mut account_type = default_account;
    let mut ticket = None;
    let mut symbol = None;
    let mut nums = Vec::new();

    for (idx, tok) in cleaned.iter().enumerate() {
        if Some(idx) == side_idx {
            continue;
        }
        if tok.eq_ignore_ascii_case("cent") {
            account_type = AccountType::Cent;
            continue;
        }
        if tok.eq_ignore_ascii_case("standard") {
            account_type = AccountType::Standard;
            continue;
        }
        if tok.contains(':') || (tok.len() >= 8 && tok.contains('T')) {
            continue;
        }
        if let Some(stripped) = tok.strip_prefix('#') {
            if !stripped.is_empty() {
                ticket = Some(stripped.to_string());
            }
            continue;
        }
        if matches!(tok.as_str(), "-" | "--" | "null") {
            nums.push(0.0);
            continue;
        }
        let no_comma = tok.replace(',', "");
        let is_pure_int_ticket =
            tok.len() >= 4 && tok.bytes().all(|b| b.is_ascii_digit()) && idx == 0 && ticket.is_none() && symbol.is_none();
        if is_pure_int_ticket {
            ticket = Some(tok.clone());
        } else if let Ok(n) = no_comma.parse::<f64>() {
            if !n.is_finite() {
                return None;
            }
            nums.push(n);
        } else if symbol.is_none() && is_valid_symbol_token(tok) {
            symbol = Some(tok.to_ascii_uppercase());
        }
    }

    let symbol = symbol?;
    if nums.len() < 2 {
        return None;
    }
    let size = nums[0];
    let entry_price = nums[1];
    if !size.is_finite() || !entry_price.is_finite() || size <= 0.0 || entry_price <= 0.0 {
        return None;
    }
    let stop_loss = nums.get(2).copied().filter(|v| v.is_finite() && *v > 0.0);
    let take_profit = nums.get(3).copied().filter(|v| v.is_finite() && *v > 0.0);

    Some(ParsedPositionCandidate {
        symbol,
        side,
        size,
        entry_price,
        stop_loss,
        take_profit,
        ticket,
        account_type,
    })
}

pub fn parse_positions_text(input: &str, default_account_type: AccountType) -> ParsePositionsResult {
    let mut positions = Vec::new();
    let mut errors = Vec::new();
    let mut header_map: Option<HashMap<&'static str, usize>> = None;

    for (idx, raw_line) in input.lines().enumerate() {
        let line_num = idx + 1;
        let trimmed = raw_line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with("//")
            || (trimmed.starts_with('#')
                && !trimmed[1..]
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_digit()))
        {
            continue;
        }

        if is_header_row(trimmed) {
            if let Some(parsed_map) = parse_header_row(trimmed) {
                header_map = Some(parsed_map);
            }
            continue;
        }

        let mut parsed = None;
        if trimmed.contains('@') {
            parsed = parse_shorthand_line(trimmed, default_account_type);
        }
        if parsed.is_none() {
            if let Some(map) = &header_map {
                if let Some(delim) = detect_delimiter(trimmed) {
                    let cols: Vec<&str> = trimmed.split(delim).collect();
                    parsed = parse_mapped_row(&cols, map, default_account_type);
                }
            }
        }
        if parsed.is_none() && !trimmed.contains('@') {
            let tokens: Vec<&str> = match detect_delimiter(trimmed) {
                Some(delim) => trimmed.split(delim).collect(),
                None => trimmed.split_whitespace().collect(),
            };
            parsed = parse_freeform_tokens(&tokens, default_account_type);
        }

        if let Some(pos) = parsed {
            positions.push(pos);
        } else {
            errors.push(format!(
                "Line {line_num}: Unable to parse trade position from \"{trimmed}\""
            ));
        }
    }

    let total_parsed = positions.len();
    ParsePositionsResult {
        positions,
        errors,
        total_parsed,
    }
}

pub fn export_positions_csv(positions: &[PaperPosition]) -> String {
    let mut lines = vec![
        "Ticket,Symbol,Side,Lots,AccountType,EntryPrice,StopLoss,TakeProfit,OpenTime".to_string(),
    ];
    for pos in positions {
        let ticket = pos.ticket.as_deref().unwrap_or("");
        let sl = pos
            .stop_loss
            .filter(|v| v.is_finite() && *v > 0.0)
            .map(|v| v.to_string())
            .unwrap_or_default();
        let tp = pos
            .take_profit
            .filter(|v| v.is_finite() && *v > 0.0)
            .map(|v| v.to_string())
            .unwrap_or_default();
        let ts = DateTime::<Utc>::from_timestamp_millis(pos.opened_at_ms)
            .unwrap_or_else(Utc::now)
            .to_rfc3339();
        lines.push(format!(
            "{},{},{},{},{},{},{},{},{}",
            ticket,
            pos.symbol.to_ascii_uppercase(),
            pos.side.label(),
            pos.size,
            pos.account_type.as_str(),
            pos.entry_price,
            sl,
            tp,
            ts
        ));
    }
    lines.join("\n")
}

fn position_unrealized_pnl(pos: &PaperPosition, mark_price: f64) -> f64 {
    if !mark_price.is_finite() || mark_price <= 0.0 {
        return 0.0;
    }
    match pos.side {
        PositionSide::Buy => (mark_price - pos.entry_price) * pos.size,
        PositionSide::Sell => (pos.entry_price - mark_price) * pos.size,
    }
}

impl PaperTradingState {
    fn recompute_equity(&mut self) {
        let total_unrealized: f64 = self
            .account
            .positions
            .iter()
            .map(|p| p.unrealized_pnl)
            .filter(|v| v.is_finite())
            .sum();
        self.account.equity = self.account.balance + total_unrealized;
    }

    pub fn open_market_order(
        &mut self,
        symbol: &str,
        side: PositionSide,
        size: f64,
        price: f64,
        sl: Option<f64>,
        tp: Option<f64>,
    ) -> Result<String, String> {
        let clean_sym = symbol.trim().to_ascii_uppercase();
        if clean_sym.is_empty() {
            return Err("Symbol cannot be empty".to_string());
        }
        if !size.is_finite() || size <= 0.0 {
            return Err("Order size must be positive".to_string());
        }
        if !price.is_finite() || price <= 0.0 {
            return Err("Market price unavailable".to_string());
        }

        let id = Uuid::new_v4().to_string();
        let pos = PaperPosition {
            id: id.clone(),
            symbol: clean_sym,
            side,
            size,
            entry_price: price,
            mark_price: price,
            stop_loss: sl.filter(|v| v.is_finite() && *v > 0.0),
            take_profit: tp.filter(|v| v.is_finite() && *v > 0.0),
            unrealized_pnl: 0.0,
            ticket: None,
            account_type: self.import_default_account,
            opened_at_ms: Utc::now().timestamp_millis(),
        };
        self.account.positions.push(pos);
        self.recompute_equity();
        Ok(id)
    }

    pub fn close_position(
        &mut self,
        id: &str,
        exit_price: f64,
        reason: &str,
    ) -> Option<ClosedPaperTrade> {
        let idx = self.account.positions.iter().position(|p| p.id == id)?;
        let pos = self.account.positions.remove(idx);
        let close_price = if exit_price.is_finite() && exit_price > 0.0 {
            exit_price
        } else {
            pos.mark_price
        };
        let realized_pnl = position_unrealized_pnl(&pos, close_price);
        self.account.balance += realized_pnl;
        let closed = ClosedPaperTrade {
            id: pos.id,
            symbol: pos.symbol,
            side: pos.side,
            size: pos.size,
            entry_price: pos.entry_price,
            exit_price: close_price,
            realized_pnl,
            exit_reason: reason.to_string(),
            stop_loss: pos.stop_loss,
            take_profit: pos.take_profit,
            opened_at_ms: pos.opened_at_ms,
            closed_at_ms: Utc::now().timestamp_millis(),
        };
        self.account.history.push(closed.clone());
        if self.account.history.len() > 200 {
            let drain = self.account.history.len() - 200;
            self.account.history.drain(..drain);
        }
        self.recompute_equity();
        Some(closed)
    }

    pub fn import_candidates(&mut self, candidates: Vec<ParsedPositionCandidate>) -> usize {
        let mut count = 0;
        let now_ms = Utc::now().timestamp_millis();
        for cand in candidates {
            self.account.positions.push(PaperPosition {
                id: Uuid::new_v4().to_string(),
                symbol: cand.symbol,
                side: cand.side,
                size: cand.size,
                entry_price: cand.entry_price,
                mark_price: cand.entry_price,
                stop_loss: cand.stop_loss,
                take_profit: cand.take_profit,
                unrealized_pnl: 0.0,
                ticket: cand.ticket,
                account_type: cand.account_type,
                opened_at_ms: now_ms,
            });
            count += 1;
        }
        if count > 0 {
            self.recompute_equity();
        }
        count
    }

    pub fn update_marks(&mut self, ticks: &HashMap<String, MarketTick>) -> Vec<ClosedPaperTrade> {
        let mut to_close: Vec<(String, f64, &'static str)> = Vec::new();
        for pos in &mut self.account.positions {
            let tick = ticks.get(&pos.symbol).or_else(|| {
                ticks
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case(&pos.symbol))
                    .map(|(_, v)| v)
            });
            let Some(tick) = tick else {
                continue;
            };
            if !tick.p.is_finite() || tick.p <= 0.0 {
                continue;
            }
            pos.mark_price = tick.p;
            pos.unrealized_pnl = position_unrealized_pnl(pos, tick.p);

            let hit = match pos.side {
                PositionSide::Buy => {
                    if pos.stop_loss.is_some_and(|sl| tick.p <= sl) {
                        Some("SL")
                    } else if pos.take_profit.is_some_and(|tp| tick.p >= tp) {
                        Some("TP")
                    } else {
                        None
                    }
                }
                PositionSide::Sell => {
                    if pos.stop_loss.is_some_and(|sl| tick.p >= sl) {
                        Some("SL")
                    } else if pos.take_profit.is_some_and(|tp| tick.p <= tp) {
                        Some("TP")
                    } else {
                        None
                    }
                }
            };
            if let Some(reason) = hit {
                to_close.push((pos.id.clone(), tick.p, reason));
            }
        }

        let mut closed_trades = Vec::with_capacity(to_close.len());
        for (id, price, reason) in to_close {
            if let Some(trade) = self.close_position(&id, price, reason) {
                closed_trades.push(trade);
            }
        }
        self.recompute_equity();
        closed_trades
    }

    pub fn build_chart_price_lines(&self, symbol: &str, theme: &OrcaTheme) -> Vec<PriceLine> {
        let mut lines = Vec::new();
        for pos in &self.account.positions {
            if !pos.symbol.eq_ignore_ascii_case(symbol) {
                continue;
            }
            let side_color = match pos.side {
                PositionSide::Buy => theme.up(),
                PositionSide::Sell => theme.down(),
            };
            lines.push(
                PriceLine::new(pos.entry_price, side_color)
                    .with_style(LineStyle::Solid)
                    .with_width(1.5)
                    .with_title(format!(
                        "{} {:.2} ({:+.2})",
                        pos.side.label(),
                        pos.size,
                        pos.unrealized_pnl
                    )),
            );
            if let Some(sl) = pos.stop_loss.filter(|v| v.is_finite() && *v > 0.0) {
                lines.push(
                    PriceLine::new(sl, theme.down())
                        .with_style(LineStyle::Dashed)
                        .with_width(1.0)
                        .with_title("SL"),
                );
            }
            if let Some(tp) = pos.take_profit.filter(|v| v.is_finite() && *v > 0.0) {
                lines.push(
                    PriceLine::new(tp, theme.up())
                        .with_style(LineStyle::Dashed)
                        .with_width(1.0)
                        .with_title("TP"),
                );
            }
        }
        lines
    }

    pub fn to_json(&self) -> Result<String, String> {
        serde_json::to_string(&self.account)
            .map_err(|e| format!("failed to serialize paper account: {e}"))
    }

    pub fn from_json(raw: &str) -> Result<Self, String> {
        let account: PaperAccountData = serde_json::from_str(raw)
            .map_err(|e| format!("failed to deserialize paper account: {e}"))?;
        let mut state = Self {
            account,
            ..Self::default()
        };
        state.recompute_equity();
        Ok(state)
    }
}

pub fn render_paper_trading_panel(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    state: &mut PaperTradingState,
    active_symbol: &str,
    active_price: Option<f64>,
) -> Option<PaperPanelAction> {
    let mut action = None;

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label(
            RichText::new("PAPER ACCOUNT")
                .size(11.0)
                .strong()
                .monospace()
                .color(theme.accent()),
        );
        ui.label(
            RichText::new(format!(
                "BAL ${:.2}  EQ ${:.2}",
                state.account.balance, state.account.equity
            ))
            .size(10.5)
            .monospace()
            .color(theme.text()),
        );
        let open_pnl = state.account.equity - state.account.balance;
        ui.label(
            RichText::new(format!("uPnL {:+.2}", open_pnl))
                .size(10.5)
                .strong()
                .monospace()
                .color(if open_pnl >= 0.0 {
                    theme.up()
                } else {
                    theme.down()
                }),
        );

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.small_button("RESET").clicked() {
                state.account = PaperAccountData::default();
                state.last_status = Some("Paper account reset to $100,000".to_string());
                action = Some(PaperPanelAction::Changed);
            }
            if ui.small_button("IMPORT / EXPORT").clicked() {
                state.import_text = export_positions_csv(&state.account.positions);
                state.last_import_errors.clear();
                state.show_import_modal = true;
            }
        });
    });

    ui.add_space(4.0);

    // Order ticket bar
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(5.0, 4.0);
        ui.label(RichText::new("QTY").size(10.0).monospace().color(theme.muted()));
        ui.add_sized(
            [62.0, 20.0],
            TextEdit::singleline(&mut state.order_qty_input).font(egui::TextStyle::Monospace),
        );
        ui.label(RichText::new("SL").size(10.0).monospace().color(theme.muted()));
        ui.add_sized(
            [72.0, 20.0],
            TextEdit::singleline(&mut state.sl_input)
                .hint_text("opt")
                .font(egui::TextStyle::Monospace),
        );
        ui.label(RichText::new("TP").size(10.0).monospace().color(theme.muted()));
        ui.add_sized(
            [72.0, 20.0],
            TextEdit::singleline(&mut state.tp_input)
                .hint_text("opt")
                .font(egui::TextStyle::Monospace),
        );

        let qty = parse_pos_num(&state.order_qty_input);
        let sl = parse_pos_num(&state.sl_input);
        let tp = parse_pos_num(&state.tp_input);
        let can_trade = qty.is_some() && active_price.is_some_and(|p| p.is_finite() && p > 0.0);

        let buy_btn = egui::Button::new(
            RichText::new("BUY MKT")
                .size(10.0)
                .strong()
                .monospace()
                .color(theme.on_accent()),
        )
        .fill(theme.up())
        .corner_radius(CornerRadius::same(2));
        if ui.add_enabled(can_trade, buy_btn).clicked() {
            if let (Some(q), Some(px)) = (qty, active_price) {
                match state.open_market_order(active_symbol, PositionSide::Buy, q, px, sl, tp) {
                    Ok(pos_id) => {
                        state.last_status =
                            Some(format!("Opened BUY {q} {active_symbol} @ {}", format_price(px)));
                        action = Some(PaperPanelAction::Opened(pos_id));
                    }
                    Err(e) => state.last_status = Some(e),
                }
            }
        }

        let sell_btn = egui::Button::new(
            RichText::new("SELL MKT")
                .size(10.0)
                .strong()
                .monospace()
                .color(theme.on_accent()),
        )
        .fill(theme.down())
        .corner_radius(CornerRadius::same(2));
        if ui.add_enabled(can_trade, sell_btn).clicked() {
            if let (Some(q), Some(px)) = (qty, active_price) {
                match state.open_market_order(active_symbol, PositionSide::Sell, q, px, sl, tp) {
                    Ok(pos_id) => {
                        state.last_status =
                            Some(format!("Opened SELL {q} {active_symbol} @ {}", format_price(px)));
                        action = Some(PaperPanelAction::Opened(pos_id));
                    }
                    Err(e) => state.last_status = Some(e),
                }
            }
        }

        if let Some(status) = &state.last_status {
            ui.label(RichText::new(status).size(10.0).monospace().color(theme.muted()));
        }
    });

    ui.add_space(4.0);
    egui::ScrollArea::vertical()
        .id_salt("alpha_paper_positions_scroll")
        .max_height(110.0)
        .show(ui, |ui| {
            if state.account.positions.is_empty() {
                ui.label(
                    RichText::new("No open paper positions.")
                        .size(10.5)
                        .monospace()
                        .color(theme.muted()),
                );
                return;
            }
            let mut close_req: Option<(String, f64)> = None;
            for pos in &state.account.positions {
                let side_color = match pos.side {
                    PositionSide::Buy => theme.up(),
                    PositionSide::Sell => theme.down(),
                };
                let pnl_color = if pos.unrealized_pnl >= 0.0 {
                    theme.up()
                } else {
                    theme.down()
                };
                Frame::NONE
                    .fill(theme.bar_2())
                    .stroke(Stroke::new(1.0, theme.line_2()))
                    .corner_radius(CornerRadius::same(2))
                    .inner_margin(Margin::symmetric(6, 3))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            if ui
                                .selectable_label(false, RichText::new(&pos.symbol).size(10.5).strong().monospace().color(theme.accent()))
                                .clicked()
                            {
                                action = Some(PaperPanelAction::FocusSymbol(pos.symbol.clone()));
                            }
                            ui.label(RichText::new(pos.side.label()).size(10.0).strong().monospace().color(side_color));
                            ui.label(
                                RichText::new(format!(
                                    "{} @ {}  MARK {}",
                                    pos.size,
                                    format_price(pos.entry_price),
                                    format_price(pos.mark_price)
                                ))
                                .size(10.0)
                                .monospace()
                                .color(theme.text_2()),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.small_button("CLOSE").clicked() {
                                    close_req = Some((pos.id.clone(), pos.mark_price));
                                }
                                ui.label(
                                    RichText::new(format!("{:+.2}", pos.unrealized_pnl))
                                        .size(10.5)
                                        .strong()
                                        .monospace()
                                        .color(pnl_color),
                                );
                            });
                        });
                    });
                ui.add_space(2.0);
            }
            if let Some((id, px)) = close_req {
                if let Some(closed) = state.close_position(&id, px, "MANUAL") {
                    action = Some(PaperPanelAction::Closed(closed));
                }
            }
        });

    action
}

pub fn render_import_export_modal(
    ctx: &egui::Context,
    theme: &OrcaTheme,
    state: &mut PaperTradingState,
) -> bool {
    if !state.show_import_modal {
        return false;
    }
    let mut open = true;
    let mut changed = false;

    egui::Window::new("PAPER POSITIONS · Import / Export")
        .open(&mut open)
        .collapsible(false)
        .default_size([560.0, 380.0])
        .show(ctx, |ui| {
            ui.label(
                RichText::new("Paste CSV/TSV or shorthand (e.g. BUY BTCUSDT_PERP 0.5 @ 95000 SL 93000 TP 99000):")
                    .size(11.0)
                    .color(theme.text_2()),
            );
            ui.add_space(4.0);
            egui::ScrollArea::vertical()
                .id_salt("paper_import_text_scroll")
                .max_height(180.0)
                .show(ui, |ui| {
                    ui.add_sized(
                        [ui.available_width().max(420.0), 175.0],
                        TextEdit::multiline(&mut state.import_text)
                            .font(egui::TextStyle::Monospace),
                    );
                });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button("PARSE & IMPORT").clicked() {
                    let parsed =
                        parse_positions_text(&state.import_text, state.import_default_account);
                    state.last_import_errors = parsed.errors;
                    let added = state.import_candidates(parsed.positions);
                    if added > 0 {
                        state.last_status = Some(format!("Imported {added} paper position(s)"));
                        changed = true;
                    }
                }
                if ui.button("EXPORT OPEN CSV").clicked() {
                    let csv = export_positions_csv(&state.account.positions);
                    state.import_text = csv.clone();
                    ctx.copy_text(csv);
                    state.last_status = Some("Copied open positions CSV to clipboard".to_string());
                }
            });

            if !state.last_import_errors.is_empty() {
                ui.add_space(4.0);
                for err in state.last_import_errors.iter().take(5) {
                    ui.label(RichText::new(err).size(10.0).monospace().color(theme.down()));
                }
            }
        });

    if !open {
        state.show_import_modal = false;
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_positions_text_handles_csv_headers_shorthand_and_invalid_rows() {
        let input = "\
Ticket,Symbol,Side,Lots,AccountType,EntryPrice,StopLoss,TakeProfit
1001,BTCUSDT_PERP,BUY,0.5,standard,95000,93000,99000
SELL XAUUSD 2.0 @ 2650 SL 2670 TP 2610
BUY BROKEN -5 @ 100
";
        let res = parse_positions_text(input, AccountType::Standard);
        assert_eq!(res.total_parsed, 2);
        assert_eq!(res.positions.len(), 2);
        assert_eq!(res.errors.len(), 1);

        assert_eq!(res.positions[0].symbol, "BTCUSDT_PERP");
        assert_eq!(res.positions[0].side, PositionSide::Buy);
        assert_eq!(res.positions[0].size, 0.5);
        assert_eq!(res.positions[0].entry_price, 95_000.0);
        assert_eq!(res.positions[0].stop_loss, Some(93_000.0));
        assert_eq!(res.positions[0].take_profit, Some(99_000.0));

        assert_eq!(res.positions[1].symbol, "XAUUSD");
        assert_eq!(res.positions[1].side, PositionSide::Sell);
        assert_eq!(res.positions[1].size, 2.0);
        assert_eq!(res.positions[1].entry_price, 2650.0);
        assert_eq!(res.positions[1].stop_loss, Some(2670.0));
        assert_eq!(res.positions[1].take_profit, Some(2610.0));
    }

    #[test]
    fn paper_account_tracks_pnl_triggers_sl_tp_and_builds_price_lines() {
        let theme = OrcaTheme::default();
        let mut state = PaperTradingState::default();
        let pos_id = state
            .open_market_order(
                "BTCUSDT_PERP",
                PositionSide::Buy,
                0.5,
                95_000.0,
                Some(94_000.0),
                Some(97_000.0),
            )
            .expect("open order should succeed");

        let lines = state.build_chart_price_lines("BTCUSDT_PERP", &theme);
        assert_eq!(lines.len(), 3, "Entry + SL + TP price lines expected");

        let mut ticks = HashMap::new();
        ticks.insert(
            "BTCUSDT_PERP".to_string(),
            MarketTick {
                s: "BTCUSDT_PERP".to_string(),
                p: 96_000.0,
                t: 1_700_000_000_000,
                ..Default::default()
            },
        );
        let closed = state.update_marks(&ticks);
        assert!(closed.is_empty());
        assert!((state.account.positions[0].unrealized_pnl - 500.0).abs() < 1e-6);
        assert!((state.account.equity - 100_500.0).abs() < 1e-6);

        // Hit Take Profit
        ticks.get_mut("BTCUSDT_PERP").unwrap().p = 97_200.0;
        let closed = state.update_marks(&ticks);
        assert_eq!(closed.len(), 1);
        assert_eq!(closed[0].id, pos_id);
        assert_eq!(closed[0].exit_reason, "TP");
        assert!(state.account.positions.is_empty());
        assert!((state.account.balance - 101_100.0).abs() < 1e-6);

        let json = state.to_json().expect("serialize");
        let restored = PaperTradingState::from_json(&json).expect("deserialize");
        assert!((restored.account.balance - 101_100.0).abs() < 1e-6);
    }
}
