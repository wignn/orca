// ponytail: PiaScript recursive descent parser handles single expressions and basic if-blocks.
// Upgrade path: full AST compiler with bytecode VM if user scripts require arbitrary loops or user-defined functions.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PiaCandle {
    pub timestamp: i64,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PiaPlot {
    pub title: String,
    pub color: String,
    pub values: Vec<Option<f64>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PiaSignal {
    pub index: usize,
    pub timestamp: i64,
    pub action: String,
    pub price: f64,
    pub comment: Option<String>,
    #[serde(default)]
    pub stop_loss: Option<f64>,
    #[serde(default)]
    pub take_profit: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PiaTrade {
    pub entry_time: i64,
    pub exit_time: i64,
    pub action: String,
    pub entry_price: f64,
    pub exit_price: f64,
    pub pnl: f64,
    pub pnl_percent: f64,
    #[serde(default)]
    pub exit_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PiaBacktestSummary {
    pub initial_capital: f64,
    pub final_equity: f64,
    pub net_profit: f64,
    pub net_profit_percent: f64,
    pub total_trades: usize,
    pub win_trades: usize,
    pub loss_trades: usize,
    pub win_rate: f64,
    pub profit_factor: f64,
    pub max_drawdown: f64,
    pub max_drawdown_percent: f64,
    #[serde(default)]
    pub sharpe_ratio: f64,
    #[serde(default)]
    pub sortino_ratio: f64,
    #[serde(default)]
    pub expectancy: f64,
    #[serde(default)]
    pub avg_win: f64,
    #[serde(default)]
    pub avg_loss: f64,
    #[serde(default)]
    pub max_consecutive_wins: usize,
    #[serde(default)]
    pub max_consecutive_losses: usize,
    #[serde(default)]
    pub commission_paid: f64,
    pub trades: Vec<PiaTrade>,
    pub equity_curve: Vec<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PiaScriptResult {
    pub success: bool,
    pub error: Option<String>,
    pub plots: Vec<PiaPlot>,
    pub signals: Vec<PiaSignal>,
    pub backtest: Option<PiaBacktestSummary>,
}

#[derive(Clone, Debug)]
enum SeriesValue {
    NumSeries(Vec<f64>),
    BoolSeries(Vec<bool>),
}

pub struct PiaScriptEngine<'a> {
    candles: &'a [PiaCandle],
    variables: HashMap<String, SeriesValue>,
    plots: Vec<PiaPlot>,
    signals: Vec<PiaSignal>,
}

impl<'a> PiaScriptEngine<'a> {
    pub fn new(candles: &'a [PiaCandle]) -> Self {
        let n = candles.len();
        let mut variables = HashMap::new();
        let mut open = Vec::with_capacity(n);
        let mut high = Vec::with_capacity(n);
        let mut low = Vec::with_capacity(n);
        let mut close = Vec::with_capacity(n);
        let mut volume = Vec::with_capacity(n);
        let mut hl2 = Vec::with_capacity(n);
        let mut hlc3 = Vec::with_capacity(n);

        for c in candles {
            open.push(c.open);
            high.push(c.high);
            low.push(c.low);
            close.push(c.close);
            volume.push(c.volume.unwrap_or(0.0));
            hl2.push((c.high + c.low) / 2.0);
            hlc3.push((c.high + c.low + c.close) / 3.0);
        }

        variables.insert("open".to_string(), SeriesValue::NumSeries(open));
        variables.insert("high".to_string(), SeriesValue::NumSeries(high));
        variables.insert("low".to_string(), SeriesValue::NumSeries(low));
        variables.insert("close".to_string(), SeriesValue::NumSeries(close));
        variables.insert("volume".to_string(), SeriesValue::NumSeries(volume));
        variables.insert("hl2".to_string(), SeriesValue::NumSeries(hl2));
        variables.insert("hlc3".to_string(), SeriesValue::NumSeries(hlc3));

        Self {
            candles,
            variables,
            plots: Vec::new(),
            signals: Vec::new(),
        }
    }

    pub fn execute(&mut self, script: &str, initial_capital: Option<f64>) -> PiaScriptResult {
        if self.candles.is_empty() {
            return PiaScriptResult {
                success: false,
                error: Some("No candle data available to execute script".to_string()),
                plots: Vec::new(),
                signals: Vec::new(),
                backtest: None,
            };
        }

        let lines: Vec<&str> = script.lines().collect();
        let mut i = 0;

        while i < lines.len() {
            let raw_line = lines[i];
            let clean = clean_line(raw_line);
            if clean.is_empty() {
                i += 1;
                continue;
            }

            if let Some(stripped) = clean.strip_prefix("if ") {
                let base_indent = get_indent(raw_line);
                // If statement: e.g. "if crossover(fast, slow):"
                let cond_str = stripped.trim().trim_end_matches(':').trim();
                let cond_eval = match self.eval_bool_expr(cond_str) {
                    Ok(b) => b,
                    Err(e) => {
                        return PiaScriptResult {
                            success: false,
                            error: Some(format!("Line {}: {}", i + 1, e)),
                            plots: Vec::new(),
                            signals: Vec::new(),
                            backtest: None,
                        }
                    }
                };

                // Gather indented child lines
                let mut body_lines = Vec::new();
                i += 1;
                while i < lines.len() {
                    let next_line = lines[i];
                    let next_clean = clean_line(next_line);
                    if next_clean.is_empty() {
                        i += 1;
                        continue;
                    }
                    if get_indent(next_line) > base_indent {
                        body_lines.push(next_clean);
                        i += 1;
                    } else {
                        break;
                    }
                }

                for body in body_lines {
                    if let Err(e) = self.execute_conditional_action(body, &cond_eval) {
                        return PiaScriptResult {
                            success: false,
                            error: Some(format!("Inside if-block: {}", e)),
                            plots: Vec::new(),
                            signals: Vec::new(),
                            backtest: None,
                        };
                    }
                }
                continue;
            }

            // Normal statement (assignment, plot, action)
            if let Err(e) = self.execute_statement(clean) {
                return PiaScriptResult {
                    success: false,
                    error: Some(format!("Line {}: {}", i + 1, e)),
                    plots: Vec::new(),
                    signals: Vec::new(),
                    backtest: None,
                };
            }
            i += 1;
        }

        // Run backtest simulation based on collected signals
        let backtest = self.run_backtest(initial_capital.unwrap_or(10_000.0));

        PiaScriptResult {
            success: true,
            error: None,
            plots: self.plots.clone(),
            signals: self.signals.clone(),
            backtest: Some(backtest),
        }
    }

    fn execute_statement(&mut self, line: &str) -> Result<(), String> {
        if line.starts_with("plot(") && line.ends_with(')') {
            return self.handle_plot(line);
        }

        if let Some((var_name, expr_str)) = line.split_once('=') {
            let var = var_name.trim();
            if var.is_empty() {
                return Err("Missing variable name".to_string());
            }
            let val = self.eval_expr(expr_str.trim())?;
            self.variables.insert(var.to_string(), val);
            return Ok(());
        }

        // Direct action without if (e.g. buy())
        if line.starts_with("buy") || line.starts_with("sell") || line.starts_with("close") {
            let n = self.candles.len();
            let all_true = vec![true; n];
            return self.execute_conditional_action(line, &all_true);
        }

        Err(format!("Unrecognized statement: '{}'", line))
    }

    fn handle_plot(&mut self, line: &str) -> Result<(), String> {
        let inner = &line[5..line.len() - 1].trim();
        let args = split_arguments(inner);
        if args.is_empty() {
            return Err("plot() requires an expression".to_string());
        }

        let series = match self.eval_expr(&args[0])? {
            SeriesValue::NumSeries(s) => s,
            SeriesValue::BoolSeries(b) => b.into_iter().map(|v| if v { 1.0 } else { 0.0 }).collect(),
        };

        let mut color = "#2962ff".to_string();
        let mut title = args[0].clone();

        for arg in &args[1..] {
            if let Some((k, v)) = arg.split_once('=') {
                let key = k.trim();
                let val = v.trim().trim_matches('"').trim_matches('\'');
                match key {
                    "color" => color = val.to_string(),
                    "title" => title = val.to_string(),
                    _ => {}
                }
            }
        }

        let values = series.into_iter().map(|v| if v.is_nan() { None } else { Some(v) }).collect();
        self.plots.push(PiaPlot { title, color, values });
        Ok(())
    }

    fn execute_conditional_action(&mut self, action_line: &str, cond: &[bool]) -> Result<(), String> {
        let clean = action_line.trim();
        let lower = clean.to_lowercase();
        let action = if lower.starts_with("buy") || lower.contains("strategy.long") || lower.contains("\"buy\"") || lower.contains("'buy'") {
            "BUY"
        } else if lower.starts_with("sell") || lower.contains("strategy.short") || lower.contains("\"sell\"") || lower.contains("'sell'") {
            "SELL"
        } else if lower.starts_with("close") || lower.contains("strategy.close") || lower.contains("\"close\"") || lower.contains("'close'") {
            "CLOSE"
        } else {
            return Err(format!("Unknown action in condition: {}", clean));
        };

        let mut sl_series: Option<Vec<f64>> = None;
        let mut tp_series: Option<Vec<f64>> = None;

        if (action == "BUY" || action == "SELL") && clean.contains('(') && clean.ends_with(')') {
            if let Some(open_paren) = clean.find('(') {
                let inner = clean[open_paren + 1..clean.len() - 1].trim();
                let args = split_arguments(inner);
                for (arg_idx, arg) in args.iter().enumerate() {
                    if let Some((k, v)) = arg.split_once('=') {
                        let key = k.trim().to_lowercase();
                        let val = v.trim();
                        match key.as_str() {
                            "sl" | "stop_loss" => {
                                sl_series = Some(self.eval_num_series(val)?);
                            }
                            "tp" | "take_profit" => {
                                tp_series = Some(self.eval_num_series(val)?);
                            }
                            _ => {}
                        }
                    } else if arg_idx == 1 {
                        sl_series = Some(self.eval_num_series(arg)?);
                    } else if arg_idx == 2 {
                        tp_series = Some(self.eval_num_series(arg)?);
                    }
                }
            }
        }

        for (idx, &is_triggered) in cond.iter().enumerate() {
            if is_triggered && idx < self.candles.len() {
                let stop_loss = sl_series.as_ref().and_then(|s| s.get(idx).copied()).filter(|v| !v.is_nan() && *v > 0.0);
                let take_profit = tp_series.as_ref().and_then(|s| s.get(idx).copied()).filter(|v| !v.is_nan() && *v > 0.0);

                self.signals.push(PiaSignal {
                    index: idx,
                    timestamp: self.candles[idx].timestamp,
                    action: action.to_string(),
                    price: self.candles[idx].close,
                    comment: Some(format!("Signal at Bar {}", idx)),
                    stop_loss,
                    take_profit,
                });
            }
        }
        Ok(())
    }

    fn eval_bool_expr(&self, expr: &str) -> Result<Vec<bool>, String> {
        match self.eval_expr(expr)? {
            SeriesValue::BoolSeries(b) => Ok(b),
            SeriesValue::NumSeries(n) => Ok(n.into_iter().map(|v| v != 0.0 && !v.is_nan()).collect()),
        }
    }

    fn eval_expr(&self, expr: &str) -> Result<SeriesValue, String> {
        let expr = expr.trim();
        let n = self.candles.len();

        // Logical operators: or, and
        if let Some((left, right)) = split_binary_op(expr, " or ") {
            let l = self.eval_bool_expr(left)?;
            let r = self.eval_bool_expr(right)?;
            let res = l.iter().zip(r.iter()).map(|(&a, &b)| a || b).collect();
            return Ok(SeriesValue::BoolSeries(res));
        }

        if let Some((left, right)) = split_binary_op(expr, " and ") {
            let l = self.eval_bool_expr(left)?;
            let r = self.eval_bool_expr(right)?;
            let res = l.iter().zip(r.iter()).map(|(&a, &b)| a && b).collect();
            return Ok(SeriesValue::BoolSeries(res));
        }

        // Comparisons: >=, <=, ==, !=, >, <
        for op in &[">=", "<=", "==", "!=", ">", "<"] {
            if let Some((left, right)) = split_comparison(expr, op) {
                let l_series = self.eval_num_series(left)?;
                let r_series = self.eval_num_series(right)?;
                let mut res = Vec::with_capacity(n);
                for (&a, &b) in l_series.iter().zip(r_series.iter()) {
                    let matched = match *op {
                        ">=" => a >= b,
                        "<=" => a <= b,
                        "==" => (a - b).abs() < f64::EPSILON,
                        "!=" => (a - b).abs() >= f64::EPSILON,
                        ">" => a > b,
                        "<" => a < b,
                        _ => false,
                    };
                    res.push(matched);
                }
                return Ok(SeriesValue::BoolSeries(res));
            }
        }

        // Arithmetic: +, -
        if let Some((left, right, is_sub)) = split_add_sub(expr) {
            let l_series = self.eval_num_series(left)?;
            let r_series = self.eval_num_series(right)?;
            let res = l_series
                .iter()
                .zip(r_series.iter())
                .map(|(&a, &b)| if is_sub { a - b } else { a + b })
                .collect();
            return Ok(SeriesValue::NumSeries(res));
        }

        // Arithmetic: *, /
        if let Some((left, right, is_div)) = split_mul_div(expr) {
            let l_series = self.eval_num_series(left)?;
            let r_series = self.eval_num_series(right)?;
            let res = l_series
                .iter()
                .zip(r_series.iter())
                .map(|(&a, &b)| if is_div { if b == 0.0 { f64::NAN } else { a / b } } else { a * b })
                .collect();
            return Ok(SeriesValue::NumSeries(res));
        }

        // Builtin functions: ema, sma, rsi, crossover, crossunder, highest, lowest
        if let Some((func, args_str)) = split_func_call(expr) {
            let args = split_arguments(&args_str);
            match func.as_str() {
                "crossover" | "ta.crossover" => {
                    if args.len() < 2 {
                        return Err("crossover(a, b) requires 2 arguments".to_string());
                    }
                    let a = self.eval_num_series(&args[0])?;
                    let b = self.eval_num_series(&args[1])?;
                    let mut res = vec![false; n];
                    for k in 1..n {
                        if a[k] > b[k] && a[k - 1] <= b[k - 1] {
                            res[k] = true;
                        }
                    }
                    return Ok(SeriesValue::BoolSeries(res));
                }
                "crossunder" | "ta.crossunder" => {
                    if args.len() < 2 {
                        return Err("crossunder(a, b) requires 2 arguments".to_string());
                    }
                    let a = self.eval_num_series(&args[0])?;
                    let b = self.eval_num_series(&args[1])?;
                    let mut res = vec![false; n];
                    for k in 1..n {
                        if a[k] < b[k] && a[k - 1] >= b[k - 1] {
                            res[k] = true;
                        }
                    }
                    return Ok(SeriesValue::BoolSeries(res));
                }
                "sma" | "ta.sma" => {
                    let src = self.eval_num_series(args.first().ok_or("sma() requires source")?)?;
                    let period = args.get(1).and_then(|p| p.parse::<usize>().ok()).unwrap_or(14);
                    return Ok(SeriesValue::NumSeries(calc_sma(&src, period)));
                }
                "ema" | "ta.ema" => {
                    let src = self.eval_num_series(args.first().ok_or("ema() requires source")?)?;
                    let period = args.get(1).and_then(|p| p.parse::<usize>().ok()).unwrap_or(14);
                    return Ok(SeriesValue::NumSeries(calc_ema(&src, period)));
                }
                "rsi" | "ta.rsi" => {
                    let src = self.eval_num_series(args.first().ok_or("rsi() requires source")?)?;
                    let period = args.get(1).and_then(|p| p.parse::<usize>().ok()).unwrap_or(14);
                    return Ok(SeriesValue::NumSeries(calc_rsi(&src, period)));
                }
                "highest" | "ta.highest" => {
                    let src = self.eval_num_series(args.first().ok_or("highest() requires source")?)?;
                    let period = args.get(1).and_then(|p| p.parse::<usize>().ok()).unwrap_or(14);
                    return Ok(SeriesValue::NumSeries(calc_highest(&src, period)));
                }
                "lowest" | "ta.lowest" => {
                    let src = self.eval_num_series(args.first().ok_or("lowest() requires source")?)?;
                    let period = args.get(1).and_then(|p| p.parse::<usize>().ok()).unwrap_or(14);
                    return Ok(SeriesValue::NumSeries(calc_lowest(&src, period)));
                }
                "atr" | "ta.atr" => {
                    let period = args.first().and_then(|p| p.parse::<usize>().ok()).unwrap_or(14);
                    return Ok(SeriesValue::NumSeries(calc_atr(self.candles, period)));
                }
                "macd" | "ta.macd" => {
                    let src = self.eval_num_series(args.first().ok_or("macd() requires source")?)?;
                    let fast = args.get(1).and_then(|p| p.parse::<usize>().ok()).unwrap_or(12);
                    let slow = args.get(2).and_then(|p| p.parse::<usize>().ok()).unwrap_or(26);
                    let signal = args.get(3).and_then(|p| p.parse::<usize>().ok()).unwrap_or(9);
                    let (line, _, _) = calc_macd(&src, fast, slow, signal);
                    return Ok(SeriesValue::NumSeries(line));
                }
                "macd_signal" | "ta.macd_signal" => {
                    let src = self.eval_num_series(args.first().ok_or("macd_signal() requires source")?)?;
                    let fast = args.get(1).and_then(|p| p.parse::<usize>().ok()).unwrap_or(12);
                    let slow = args.get(2).and_then(|p| p.parse::<usize>().ok()).unwrap_or(26);
                    let signal = args.get(3).and_then(|p| p.parse::<usize>().ok()).unwrap_or(9);
                    let (_, sig, _) = calc_macd(&src, fast, slow, signal);
                    return Ok(SeriesValue::NumSeries(sig));
                }
                "macd_hist" | "ta.macd_hist" => {
                    let src = self.eval_num_series(args.first().ok_or("macd_hist() requires source")?)?;
                    let fast = args.get(1).and_then(|p| p.parse::<usize>().ok()).unwrap_or(12);
                    let slow = args.get(2).and_then(|p| p.parse::<usize>().ok()).unwrap_or(26);
                    let signal = args.get(3).and_then(|p| p.parse::<usize>().ok()).unwrap_or(9);
                    let (_, _, hist) = calc_macd(&src, fast, slow, signal);
                    return Ok(SeriesValue::NumSeries(hist));
                }
                "bb_upper" | "ta.bb_upper" => {
                    let src = self.eval_num_series(args.first().ok_or("bb_upper() requires source")?)?;
                    let period = args.get(1).and_then(|p| p.parse::<usize>().ok()).unwrap_or(20);
                    let mult = args.get(2).and_then(|p| p.parse::<f64>().ok()).unwrap_or(2.0);
                    let (_, upper, _) = calc_bb(&src, period, mult);
                    return Ok(SeriesValue::NumSeries(upper));
                }
                "bb_lower" | "ta.bb_lower" => {
                    let src = self.eval_num_series(args.first().ok_or("bb_lower() requires source")?)?;
                    let period = args.get(1).and_then(|p| p.parse::<usize>().ok()).unwrap_or(20);
                    let mult = args.get(2).and_then(|p| p.parse::<f64>().ok()).unwrap_or(2.0);
                    let (_, _, lower) = calc_bb(&src, period, mult);
                    return Ok(SeriesValue::NumSeries(lower));
                }
                "bb_basis" | "ta.bb_basis" => {
                    let src = self.eval_num_series(args.first().ok_or("bb_basis() requires source")?)?;
                    let period = args.get(1).and_then(|p| p.parse::<usize>().ok()).unwrap_or(20);
                    return Ok(SeriesValue::NumSeries(calc_sma(&src, period)));
                }
                "stdev" | "ta.stdev" => {
                    let src = self.eval_num_series(args.first().ok_or("stdev() requires source")?)?;
                    let period = args.get(1).and_then(|p| p.parse::<usize>().ok()).unwrap_or(20);
                    return Ok(SeriesValue::NumSeries(calc_stdev(&src, period)));
                }
                "input" => {
                    let default_expr = args.first().ok_or("input() requires a default value")?;
                    return self.eval_expr(default_expr);
                }
                "abs" => {
                    let src = self.eval_num_series(args.first().ok_or("abs() requires source")?)?;
                    return Ok(SeriesValue::NumSeries(src.into_iter().map(|v| v.abs()).collect()));
                }
                "max" => {
                    let a = self.eval_num_series(args.first().ok_or("max() requires 2 arguments")?)?;
                    let b = self.eval_num_series(args.get(1).ok_or("max() requires 2 arguments")?)?;
                    return Ok(SeriesValue::NumSeries(a.into_iter().zip(b).map(|(x, y)| x.max(y)).collect()));
                }
                "min" => {
                    let a = self.eval_num_series(args.first().ok_or("min() requires 2 arguments")?)?;
                    let b = self.eval_num_series(args.get(1).ok_or("min() requires 2 arguments")?)?;
                    return Ok(SeriesValue::NumSeries(a.into_iter().zip(b).map(|(x, y)| x.min(y)).collect()));
                }
                _ => return Err(format!("Unknown function: {}", func)),
            }
        }

        // Index access: e.g. close[1]
        if let Some((v, idx_str)) = expr.split_once('[') {
            if expr.ends_with(']') {
                let var = v.trim();
                let shift: usize = idx_str.trim_end_matches(']').trim().parse().map_err(|_| "Invalid index")?;
                let src = self.eval_num_series(var)?;
                let mut shifted = vec![f64::NAN; n];
                if shift < n {
                    shifted[shift..n].copy_from_slice(&src[..(n - shift)]);
                }
                return Ok(SeriesValue::NumSeries(shifted));
            }
        }

        // Variable lookup
        if let Some(val) = self.variables.get(expr) {
            return Ok(val.clone());
        }

        // Scalar number literal
        if let Ok(num) = expr.parse::<f64>() {
            return Ok(SeriesValue::NumSeries(vec![num; n]));
        }

        Err(format!("Cannot evaluate expression: '{}'", expr))
    }

    fn eval_num_series(&self, expr: &str) -> Result<Vec<f64>, String> {
        match self.eval_expr(expr)? {
            SeriesValue::NumSeries(s) => Ok(s),
            SeriesValue::BoolSeries(b) => Ok(b.into_iter().map(|v| if v { 1.0 } else { 0.0 }).collect()),
        }
    }

    fn run_backtest(&self, initial_capital: f64) -> PiaBacktestSummary {
        let n = self.candles.len();
        if n == 0 || self.signals.is_empty() {
            return PiaBacktestSummary {
                initial_capital,
                final_equity: initial_capital,
                net_profit: 0.0,
                net_profit_percent: 0.0,
                total_trades: 0,
                win_trades: 0,
                loss_trades: 0,
                win_rate: 0.0,
                profit_factor: 1.0,
                max_drawdown: 0.0,
                max_drawdown_percent: 0.0,
                sharpe_ratio: 0.0,
                sortino_ratio: 0.0,
                expectancy: 0.0,
                avg_win: 0.0,
                avg_loss: 0.0,
                max_consecutive_wins: 0,
                max_consecutive_losses: 0,
                commission_paid: 0.0,
                trades: Vec::new(),
                equity_curve: vec![initial_capital; n],
            };
        }

        // Sort signals by index
        let mut signals = self.signals.clone();
        signals.sort_by_key(|s| s.index);

        struct OpenPos {
            action: String,
            entry_price: f64,
            entry_time: i64,
            entry_bar: usize,
            stop_loss: Option<f64>,
            take_profit: Option<f64>,
        }

        let mut current_pos: Option<OpenPos> = None;
        let mut equity = initial_capital;
        let mut peak_equity = initial_capital;
        let mut max_dd = 0.0;
        let mut max_dd_pct = 0.0;
        let mut trades = Vec::new();
        let mut gross_profit = 0.0;
        let mut gross_loss = 0.0;
        let mut commission_paid = 0.0;
        let mut equity_curve = Vec::with_capacity(n);

        let mut sig_idx = 0;

        for (bar_idx, candle) in self.candles.iter().enumerate().take(n) {

            // 1. Intra-bar SL / TP evaluation for positions opened on earlier bars
            if let Some(pos) = current_pos.take() {
                let mut closed = false;

                if bar_idx > pos.entry_bar {
                    if pos.action == "BUY" {
                        // Check Stop Loss first (conservative risk modeling)
                        if let Some(sl) = pos.stop_loss {
                            if candle.low <= sl {
                                let exit_price = sl.min(candle.open);
                                let (pnl, pnl_pct, fee) = calc_trade_pnl(&pos.action, pos.entry_price, exit_price);
                                equity += pnl;
                                commission_paid += fee;
                                if pnl > 0.0 { gross_profit += pnl; } else { gross_loss += pnl.abs(); }
                                trades.push(PiaTrade {
                                    entry_time: pos.entry_time,
                                    exit_time: candle.timestamp,
                                    action: pos.action.clone(),
                                    entry_price: pos.entry_price,
                                    exit_price,
                                    pnl,
                                    pnl_percent: pnl_pct,
                                    exit_reason: Some("Stop Loss Hit".to_string()),
                                });
                                closed = true;
                            }
                        }

                        if !closed {
                            if let Some(tp) = pos.take_profit {
                                if candle.high >= tp {
                                    let exit_price = tp.max(candle.open);
                                    let (pnl, pnl_pct, fee) = calc_trade_pnl(&pos.action, pos.entry_price, exit_price);
                                    equity += pnl;
                                    commission_paid += fee;
                                    if pnl > 0.0 { gross_profit += pnl; } else { gross_loss += pnl.abs(); }
                                    trades.push(PiaTrade {
                                        entry_time: pos.entry_time,
                                        exit_time: candle.timestamp,
                                        action: pos.action.clone(),
                                        entry_price: pos.entry_price,
                                        exit_price,
                                        pnl,
                                        pnl_percent: pnl_pct,
                                        exit_reason: Some("Take Profit Hit".to_string()),
                                    });
                                    closed = true;
                                }
                            }
                        }
                    } else if pos.action == "SELL" {
                        // Check Stop Loss first (candle high reaches or exceeds SL)
                        if let Some(sl) = pos.stop_loss {
                            if candle.high >= sl {
                                let exit_price = sl.max(candle.open);
                                let (pnl, pnl_pct, fee) = calc_trade_pnl(&pos.action, pos.entry_price, exit_price);
                                equity += pnl;
                                commission_paid += fee;
                                if pnl > 0.0 { gross_profit += pnl; } else { gross_loss += pnl.abs(); }
                                trades.push(PiaTrade {
                                    entry_time: pos.entry_time,
                                    exit_time: candle.timestamp,
                                    action: pos.action.clone(),
                                    entry_price: pos.entry_price,
                                    exit_price,
                                    pnl,
                                    pnl_percent: pnl_pct,
                                    exit_reason: Some("Stop Loss Hit".to_string()),
                                });
                                closed = true;
                            }
                        }

                        if !closed {
                            if let Some(tp) = pos.take_profit {
                                if candle.low <= tp {
                                    let exit_price = tp.min(candle.open);
                                    let (pnl, pnl_pct, fee) = calc_trade_pnl(&pos.action, pos.entry_price, exit_price);
                                    equity += pnl;
                                    commission_paid += fee;
                                    if pnl > 0.0 { gross_profit += pnl; } else { gross_loss += pnl.abs(); }
                                    trades.push(PiaTrade {
                                        entry_time: pos.entry_time,
                                        exit_time: candle.timestamp,
                                        action: pos.action.clone(),
                                        entry_price: pos.entry_price,
                                        exit_price,
                                        pnl,
                                        pnl_percent: pnl_pct,
                                        exit_reason: Some("Take Profit Hit".to_string()),
                                    });
                                    closed = true;
                                }
                            }
                        }
                    }
                }

                if !closed {
                    current_pos = Some(pos);
                }
            }

            // 2. Incoming signal execution at this bar
            while sig_idx < signals.len() && signals[sig_idx].index == bar_idx {
                let sig = &signals[sig_idx];
                sig_idx += 1;

                if sig.action == "CLOSE" {
                    if let Some(pos) = current_pos.take() {
                        let (pnl, pnl_pct, fee) = calc_trade_pnl(&pos.action, pos.entry_price, candle.close);
                        equity += pnl;
                        commission_paid += fee;
                        if pnl > 0.0 { gross_profit += pnl; } else { gross_loss += pnl.abs(); }
                        trades.push(PiaTrade {
                            entry_time: pos.entry_time,
                            exit_time: candle.timestamp,
                            action: pos.action,
                            entry_price: pos.entry_price,
                            exit_price: candle.close,
                            pnl,
                            pnl_percent: pnl_pct,
                            exit_reason: Some("Close Signal".to_string()),
                        });
                    }
                } else if sig.action == "BUY" {
                    // If short open, close it first
                    if let Some(pos) = current_pos.take() {
                        if pos.action == "SELL" {
                            let (pnl, pnl_pct, fee) = calc_trade_pnl(&pos.action, pos.entry_price, candle.close);
                            equity += pnl;
                            commission_paid += fee;
                            if pnl > 0.0 { gross_profit += pnl; } else { gross_loss += pnl.abs(); }
                            trades.push(PiaTrade {
                                entry_time: pos.entry_time,
                                exit_time: candle.timestamp,
                                action: pos.action,
                                entry_price: pos.entry_price,
                                exit_price: candle.close,
                                pnl,
                                pnl_percent: pnl_pct,
                                exit_reason: Some("Reverse to Buy".to_string()),
                            });
                        } else {
                            current_pos = Some(pos); // keep existing long
                        }
                    }
                    if current_pos.is_none() {
                        current_pos = Some(OpenPos {
                            action: "BUY".to_string(),
                            entry_price: candle.close,
                            entry_time: candle.timestamp,
                            entry_bar: bar_idx,
                            stop_loss: sig.stop_loss,
                            take_profit: sig.take_profit,
                        });
                    }
                } else if sig.action == "SELL" {
                    // If long open, close it first
                    if let Some(pos) = current_pos.take() {
                        if pos.action == "BUY" {
                            let (pnl, pnl_pct, fee) = calc_trade_pnl(&pos.action, pos.entry_price, candle.close);
                            equity += pnl;
                            commission_paid += fee;
                            if pnl > 0.0 { gross_profit += pnl; } else { gross_loss += pnl.abs(); }
                            trades.push(PiaTrade {
                                entry_time: pos.entry_time,
                                exit_time: candle.timestamp,
                                action: pos.action,
                                entry_price: pos.entry_price,
                                exit_price: candle.close,
                                pnl,
                                pnl_percent: pnl_pct,
                                exit_reason: Some("Reverse to Sell".to_string()),
                            });
                        } else {
                            current_pos = Some(pos);
                        }
                    }
                    if current_pos.is_none() {
                        current_pos = Some(OpenPos {
                            action: "SELL".to_string(),
                            entry_price: candle.close,
                            entry_time: candle.timestamp,
                            entry_bar: bar_idx,
                            stop_loss: sig.stop_loss,
                            take_profit: sig.take_profit,
                        });
                    }
                }
            }

            if equity > peak_equity {
                peak_equity = equity;
            }
            let dd = peak_equity - equity;
            let dd_pct = if peak_equity > 0.0 { (dd / peak_equity) * 100.0 } else { 0.0 };
            if dd > max_dd { max_dd = dd; }
            if dd_pct > max_dd_pct { max_dd_pct = dd_pct; }

            equity_curve.push(equity);
        }

        let total_trades = trades.len();
        let win_trades = trades.iter().filter(|t| t.pnl > 0.0).count();
        let loss_trades = trades.iter().filter(|t| t.pnl <= 0.0).count();
        let win_rate_fraction = if total_trades > 0 { win_trades as f64 / total_trades as f64 } else { 0.0 };
        let win_rate = win_rate_fraction * 100.0;
        let profit_factor = if gross_loss > 0.0 { gross_profit / gross_loss } else if gross_profit > 0.0 { 99.9 } else { 1.0 };
        let net_profit = equity - initial_capital;
        let net_profit_percent = if initial_capital > 0.0 { (net_profit / initial_capital) * 100.0 } else { 0.0 };

        let avg_win = if win_trades > 0 { gross_profit / win_trades as f64 } else { 0.0 };
        let avg_loss = if loss_trades > 0 { gross_loss / loss_trades as f64 } else { 0.0 };
        let expectancy = if total_trades > 0 {
            (win_rate_fraction * avg_win) - ((1.0 - win_rate_fraction) * avg_loss)
        } else {
            0.0
        };

        let mut max_consecutive_wins = 0usize;
        let mut max_consecutive_losses = 0usize;
        let mut cur_wins = 0usize;
        let mut cur_losses = 0usize;
        for t in &trades {
            if t.pnl > 0.0 {
                cur_wins += 1;
                cur_losses = 0;
                if cur_wins > max_consecutive_wins {
                    max_consecutive_wins = cur_wins;
                }
            } else {
                cur_losses += 1;
                cur_wins = 0;
                if cur_losses > max_consecutive_losses {
                    max_consecutive_losses = cur_losses;
                }
            }
        }

        let (sharpe_ratio, sortino_ratio) = if total_trades >= 2 {
            let n_f = total_trades as f64;
            let mean_ret: f64 = trades.iter().map(|t| t.pnl_percent).sum::<f64>() / n_f;
            let variance: f64 = trades
                .iter()
                .map(|t| (t.pnl_percent - mean_ret).powi(2))
                .sum::<f64>()
                / (n_f - 1.0);
            let std_dev = variance.sqrt();
            let sharpe = if std_dev > 1e-9 {
                ((mean_ret / std_dev) * n_f.sqrt()).clamp(-99.99, 99.99)
            } else {
                0.0
            };

            let downside_sq: f64 = trades
                .iter()
                .map(|t| t.pnl_percent.min(0.0).powi(2))
                .sum::<f64>()
                / n_f;
            let downside_dev = downside_sq.sqrt();
            let sortino = if downside_dev > 1e-9 {
                ((mean_ret / downside_dev) * n_f.sqrt()).clamp(-99.99, 99.99)
            } else if mean_ret > 0.0 {
                99.99
            } else {
                0.0
            };
            (sharpe, sortino)
        } else {
            (0.0, 0.0)
        };

        PiaBacktestSummary {
            initial_capital,
            final_equity: equity,
            net_profit,
            net_profit_percent,
            total_trades,
            win_trades,
            loss_trades,
            win_rate,
            profit_factor,
            max_drawdown: max_dd,
            max_drawdown_percent: max_dd_pct,
            sharpe_ratio,
            sortino_ratio,
            expectancy,
            avg_win,
            avg_loss,
            max_consecutive_wins,
            max_consecutive_losses,
            commission_paid,
            trades,
            equity_curve,
        }
    }
}

fn calc_trade_pnl(action: &str, entry: f64, exit: f64) -> (f64, f64, f64) {
    if entry <= 0.0 {
        return (0.0, 0.0, 0.0);
    }
    let fee = entry * 0.0005;
    // Using standard unit size 1.0
    if action == "BUY" {
        let raw_pnl = exit - entry;
        let pnl = raw_pnl - fee;
        let pct = (pnl / entry) * 100.0;
        (pnl, pct, fee)
    } else {
        let raw_pnl = entry - exit;
        let pnl = raw_pnl - fee;
        let pct = (pnl / entry) * 100.0;
        (pnl, pct, fee)
    }
}

// Technical indicator calculations (pure Rust, stdlib only)
fn calc_sma(src: &[f64], period: usize) -> Vec<f64> {
    let n = src.len();
    let mut out = vec![f64::NAN; n];
    if period == 0 || n < period {
        return out;
    }
    let mut sum = 0.0;
    for &val in src.iter().take(period) {
        sum += val;
    }
    out[period - 1] = sum / period as f64;
    for i in period..n {
        sum += src[i] - src[i - period];
        out[i] = sum / period as f64;
    }
    out
}

fn calc_ema(src: &[f64], period: usize) -> Vec<f64> {
    let n = src.len();
    let mut out = vec![f64::NAN; n];
    if period == 0 || n < period {
        return out;
    }
    let k = 2.0 / (period as f64 + 1.0);
    // Initial SMA
    let mut sum = 0.0;
    for &val in src.iter().take(period) {
        sum += val;
    }
    let mut prev = sum / period as f64;
    out[period - 1] = prev;

    for i in period..n {
        prev = (src[i] * k) + (prev * (1.0 - k));
        out[i] = prev;
    }
    out
}

fn calc_rsi(src: &[f64], period: usize) -> Vec<f64> {
    let n = src.len();
    let mut out = vec![f64::NAN; n];
    if period == 0 || n <= period {
        return out;
    }

    let mut gains = 0.0;
    let mut losses = 0.0;

    for i in 1..=period {
        let diff = src[i] - src[i - 1];
        if diff >= 0.0 { gains += diff; } else { losses += diff.abs(); }
    }

    let mut avg_gain = gains / period as f64;
    let mut avg_loss = losses / period as f64;

    if avg_loss == 0.0 {
        out[period] = 100.0;
    } else {
        let rs = avg_gain / avg_loss;
        out[period] = 100.0 - (100.0 / (1.0 + rs));
    }

    for i in (period + 1)..n {
        let diff = src[i] - src[i - 1];
        let gain = if diff > 0.0 { diff } else { 0.0 };
        let loss = if diff < 0.0 { diff.abs() } else { 0.0 };

        avg_gain = (avg_gain * (period as f64 - 1.0) + gain) / period as f64;
        avg_loss = (avg_loss * (period as f64 - 1.0) + loss) / period as f64;

        if avg_loss == 0.0 {
            out[i] = 100.0;
        } else {
            let rs = avg_gain / avg_loss;
            out[i] = 100.0 - (100.0 / (1.0 + rs));
        }
    }

    out
}

fn calc_highest(src: &[f64], period: usize) -> Vec<f64> {
    let n = src.len();
    let mut out = vec![f64::NAN; n];
    if period == 0 || n < period { return out; }
    for i in (period - 1)..n {
        let mut m = f64::NEG_INFINITY;
        for j in 0..period {
            let v = src[i - j];
            if v > m { m = v; }
        }
        out[i] = m;
    }
    out
}

fn calc_lowest(src: &[f64], period: usize) -> Vec<f64> {
    let n = src.len();
    let mut out = vec![f64::NAN; n];
    if period == 0 || n < period { return out; }
    for i in (period - 1)..n {
        let mut m = f64::INFINITY;
        for j in 0..period {
            let v = src[i - j];
            if v < m { m = v; }
        }
        out[i] = m;
    }
    out
}

fn calc_atr(candles: &[PiaCandle], period: usize) -> Vec<f64> {
    let n = candles.len();
    let mut out = vec![f64::NAN; n];
    if period == 0 || n == 0 {
        return out;
    }
    let p = period.max(1);
    let mut tr = Vec::with_capacity(n);
    tr.push(candles[0].high - candles[0].low);
    for i in 1..n {
        let hl = candles[i].high - candles[i].low;
        let hc = (candles[i].high - candles[i - 1].close).abs();
        let lc = (candles[i].low - candles[i - 1].close).abs();
        tr.push(hl.max(hc).max(lc));
    }
    if n < p {
        return tr;
    }
    let first_sum: f64 = tr[..p].iter().sum();
    let mut prev = first_sum / p as f64;
    out[p - 1] = prev;
    let alpha = 1.0 / p as f64;
    for i in p..n {
        prev = tr[i] * alpha + prev * (1.0 - alpha);
        out[i] = prev;
    }
    out
}

fn calc_stdev(src: &[f64], period: usize) -> Vec<f64> {
    let n = src.len();
    let mut out = vec![f64::NAN; n];
    if period == 0 || n < period {
        return out;
    }
    let sma = calc_sma(src, period);
    for i in (period - 1)..n {
        let mean = sma[i];
        if mean.is_nan() { continue; }
        let mut sum_sq = 0.0;
        for k in 0..period {
            let diff = src[i - k] - mean;
            sum_sq += diff * diff;
        }
        out[i] = (sum_sq / period as f64).sqrt();
    }
    out
}

fn calc_bb(src: &[f64], period: usize, mult: f64) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
    let sma = calc_sma(src, period);
    let dev = calc_stdev(src, period);
    let n = src.len();
    let mut upper = vec![f64::NAN; n];
    let mut lower = vec![f64::NAN; n];
    for i in 0..n {
        if !sma[i].is_nan() && !dev[i].is_nan() {
            upper[i] = sma[i] + mult * dev[i];
            lower[i] = sma[i] - mult * dev[i];
        }
    }
    (sma, upper, lower)
}

fn calc_macd(src: &[f64], fast: usize, slow: usize, signal: usize) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
    let fast_ema = calc_ema(src, fast);
    let slow_ema = calc_ema(src, slow);
    let n = src.len();
    let mut macd_line = vec![f64::NAN; n];
    for i in 0..n {
        if !fast_ema[i].is_nan() && !slow_ema[i].is_nan() {
            macd_line[i] = fast_ema[i] - slow_ema[i];
        }
    }
    let signal_line = calc_ema(&macd_line, signal);
    let mut hist = vec![f64::NAN; n];
    for i in 0..n {
        if !macd_line[i].is_nan() && !signal_line[i].is_nan() {
            hist[i] = macd_line[i] - signal_line[i];
        }
    }
    (macd_line, signal_line, hist)
}

// Parsing Helpers
fn get_indent(s: &str) -> usize {
    s.chars().take_while(|c| *c == ' ' || *c == '\t').count()
}

fn clean_line(s: &str) -> &str {
    let mut in_quote: Option<u8> = None;
    let bytes = s.as_bytes();
    for i in 0..bytes.len() {
        let b = bytes[i];
        if let Some(q) = in_quote {
            if b == q {
                in_quote = None;
            }
        } else if b == b'"' || b == b'\'' {
            in_quote = Some(b);
        } else if b == b'#' || (b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/') {
            return s[..i].trim();
        }
    }
    s.trim()
}

fn split_arguments(s: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut depth = 0;
    let mut in_quote: Option<char> = None;

    for c in s.chars() {
        match c {
            '"' | '\'' => {
                if in_quote == Some(c) {
                    in_quote = None;
                } else if in_quote.is_none() {
                    in_quote = Some(c);
                }
                current.push(c);
            }
            '(' | '[' => {
                if in_quote.is_none() {
                    depth += 1;
                }
                current.push(c);
            }
            ')' | ']' => {
                if in_quote.is_none() {
                    depth -= 1;
                }
                current.push(c);
            }
            ',' if depth == 0 && in_quote.is_none() => {
                args.push(current.trim().to_string());
                current.clear();
            }
            _ => current.push(c),
        }
    }
    if !current.trim().is_empty() {
        args.push(current.trim().to_string());
    }
    args
}

fn split_binary_op<'a>(s: &'a str, op: &str) -> Option<(&'a str, &'a str)> {
    s.split_once(op)
}

fn split_comparison<'a>(s: &'a str, op: &str) -> Option<(&'a str, &'a str)> {
    // Only match outside parentheses
    let mut depth = 0;
    let bytes = s.as_bytes();
    let op_bytes = op.as_bytes();

    for i in 0..bytes.len() {
        if bytes[i] == b'(' { depth += 1; }
        else if bytes[i] == b')' { depth -= 1; }
        else if depth == 0 && i + op_bytes.len() <= bytes.len() && &bytes[i..i + op_bytes.len()] == op_bytes {
            let left = std::str::from_utf8(&bytes[..i]).ok()?.trim();
            let right = std::str::from_utf8(&bytes[i + op_bytes.len()..]).ok()?.trim();
            return Some((left, right));
        }
    }
    None
}

fn split_add_sub(s: &str) -> Option<(&str, &str, bool)> {
    let mut depth = 0;
    let bytes = s.as_bytes();
    for i in (0..bytes.len()).rev() {
        if bytes[i] == b')' { depth += 1; }
        else if bytes[i] == b'(' { depth -= 1; }
        else if depth == 0 {
            if bytes[i] == b'+' {
                let left = std::str::from_utf8(&bytes[..i]).ok()?.trim();
                let right = std::str::from_utf8(&bytes[i + 1..]).ok()?.trim();
                return Some((left, right, false));
            } else if bytes[i] == b'-' && i > 0 && !b"+-*/,".contains(&bytes[i - 1]) {
                let left = std::str::from_utf8(&bytes[..i]).ok()?.trim();
                let right = std::str::from_utf8(&bytes[i + 1..]).ok()?.trim();
                return Some((left, right, true));
            }
        }
    }
    None
}

fn split_mul_div(s: &str) -> Option<(&str, &str, bool)> {
    let mut depth = 0;
    let bytes = s.as_bytes();
    for i in (0..bytes.len()).rev() {
        if bytes[i] == b')' { depth += 1; }
        else if bytes[i] == b'(' { depth -= 1; }
        else if depth == 0 {
            if bytes[i] == b'*' {
                let left = std::str::from_utf8(&bytes[..i]).ok()?.trim();
                let right = std::str::from_utf8(&bytes[i + 1..]).ok()?.trim();
                return Some((left, right, false));
            } else if bytes[i] == b'/' {
                let left = std::str::from_utf8(&bytes[..i]).ok()?.trim();
                let right = std::str::from_utf8(&bytes[i + 1..]).ok()?.trim();
                return Some((left, right, true));
            }
        }
    }
    None
}

fn split_func_call(s: &str) -> Option<(String, String)> {
    if let Some((func, rest)) = s.split_once('(') {
        if let Some(inner) = rest.strip_suffix(')') {
            let func_name = func.trim().to_string();
            let args_str = inner.trim().to_string();
            return Some((func_name, args_str));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_piascript_ema_cross_strategy() {
        let mut candles = Vec::new();
        // Generate 30 fake candles
        for i in 0..30 {
            let price = if i < 15 { 100.0 + i as f64 } else { 130.0 - i as f64 };
            candles.push(PiaCandle {
                timestamp: 1_700_000_000 + (i * 900),
                open: price,
                high: price + 1.0,
                low: price - 1.0,
                close: price,
                volume: Some(100.0),
            });
        }

        let script = r##"
            # Header comment
            fast = ema(close, 5) // inline comment
            slow = ema(close, 10)
            plot(fast, color="#00bcd4", title="Fast EMA")
            plot(slow, color="#ff9800", title="Slow EMA")

            if crossover(fast, slow):
                buy(1)

            if crossunder(fast, slow):
                close()
        "##;

        let mut engine = PiaScriptEngine::new(&candles);
        let res = engine.execute(script, Some(10_000.0));

        assert!(res.success, "Execution failed: {:?}", res.error);
        assert_eq!(res.plots.len(), 2, "Expected 2 plots");
        assert_eq!(res.plots[0].title, "Fast EMA");
        assert_eq!(res.plots[0].color, "#00bcd4");
        assert_eq!(res.plots[1].color, "#ff9800");
        assert!(res.backtest.is_some(), "Expected backtest result");

        let bt = res.backtest.unwrap();
        assert_eq!(bt.initial_capital, 10_000.0);
        assert!(!bt.equity_curve.is_empty());
    }

    #[test]
    fn test_piascript_expert_advisor_brackets() {
        let mut candles = Vec::new();
        // Generate 40 candles: start at 100, rise to 120, then drop to 80
        for i in 0..40 {
            let price = if i < 20 { 100.0 + i as f64 } else { 120.0 - (i - 20) as f64 * 2.0 };
            candles.push(PiaCandle {
                timestamp: 1_700_000_000 + (i * 900),
                open: price,
                high: price + 1.5,
                low: price - 1.5,
                close: price,
                volume: Some(100.0),
            });
        }

        let script = r##"
            my_atr = atr(14)
            upper = bb_upper(close, 20, 2.0)
            macd_line = macd(close, 12, 26)

            plot(my_atr, color="#2962ff", title="ATR")
            plot(upper, color="#e91e63", title="BB Upper")

            // Enter long with fixed stop loss and take profit brackets
            if crossover(close, 105):
                buy(1, sl=102.0, tp=115.0)
        "##;

        let mut engine = PiaScriptEngine::new(&candles);
        let res = engine.execute(script, Some(10_000.0));

        assert!(res.success, "EA Execution failed: {:?}", res.error);
        assert_eq!(res.plots.len(), 2);
        assert!(res.backtest.is_some());

        let bt = res.backtest.unwrap();
        assert!(!bt.trades.is_empty(), "Expected EA trades generated");
        // Check that at least one trade was closed by TP or SL
        let has_bracket_exit = bt.trades.iter().any(|t| {
            t.exit_reason == Some("Take Profit Hit".to_string()) || t.exit_reason == Some("Stop Loss Hit".to_string())
        });
        assert!(has_bracket_exit, "Expected trade to be closed via TP or SL bracket");
    }

    #[test]
    fn test_piascript_advanced_multi_indicator_ea() {
        let mut candles = Vec::new();
        for i in 0..60 {
            let price = 100.0 + (i as f64 * 0.8).sin() * 15.0 + i as f64 * 0.5;
            candles.push(PiaCandle {
                timestamp: 1_700_000_000 + (i * 900),
                open: price - 0.5,
                high: price + 2.0,
                low: price - 2.0,
                close: price,
                volume: Some(150.0),
            });
        }

        let script = r##"
            # Volatility Breakout & Trend Confirmation EA
            atr_val = atr(14)
            upper_band = bb_upper(close, 20, 2.0)
            lower_band = bb_lower(close, 20, 2.0)
            trend_filter = ema(close, 10)
            macd_val = macd(close, 12, 26)
            macd_sig = macd_signal(close, 12, 26, 9)

            plot(upper_band, color="#e91e63", title="BB Upper")
            plot(lower_band, color="#00bcd4", title="BB Lower")
            plot(trend_filter, color="#ffeb3b", title="EMA Trend")

            # Dynamic Volatility Long Entry with 2x ATR Stop Loss & 3x ATR Take Profit
            if crossover(close, upper_band) and close > trend_filter:
                buy(1, sl=close - 2.0 * atr_val, tp=close + 3.0 * atr_val)

            # Dynamic Volatility Short Entry
            if crossunder(close, lower_band) and close < trend_filter:
                sell(1, sl=close + 2.0 * atr_val, tp=close - 3.0 * atr_val)

            # Signal exit when momentum reverses
            if crossunder(macd_val, macd_sig):
                close()
        "##;

        let mut engine = PiaScriptEngine::new(&candles);
        let res = engine.execute(script, Some(25_000.0));

        assert!(res.success, "Advanced EA failed: {:?}", res.error);
        assert_eq!(res.plots.len(), 3);
        assert!(res.backtest.is_some());
        let bt = res.backtest.unwrap();
        assert_eq!(bt.initial_capital, 25_000.0);
    }

    fn sample_wave_candles() -> Vec<PiaCandle> {
        let prices = [
            100.0, 99.0, 98.0, 97.0, 99.0, 102.0, 106.0, 110.0, 108.0, 104.0,
            100.0, 96.0, 95.0, 98.0, 103.0, 109.0, 114.0, 118.0, 115.0, 110.0,
            104.0, 99.0, 97.0, 101.0, 107.0, 113.0, 119.0, 124.0, 118.0, 108.0,
            98.0, 94.0,
        ];
        prices
            .iter()
            .enumerate()
            .map(|(i, &p)| PiaCandle {
                timestamp: 1_700_000_000_000 + (i as i64) * 60_000,
                open: p - 0.5,
                high: p + 1.5,
                low: p - 1.5,
                close: p,
                volume: Some(1000.0),
            })
            .collect()
    }

    #[test]
    fn computes_institutional_backtest_metrics_and_commissions() {
        let candles = sample_wave_candles();
        let script = r#"
fast = ema(close, 3)
slow = ema(close, 6)
if crossover(fast, slow):
    buy(1)
if crossunder(fast, slow):
    close()
"#;
        let mut engine = PiaScriptEngine::new(&candles);
        let res = engine.execute(script, Some(10_000.0));
        assert!(res.success);
        let bt = res.backtest.expect("backtest summary present");
        assert!(bt.total_trades >= 2);
        assert!(bt.commission_paid > 0.0);
        assert!(bt.sharpe_ratio.is_finite());
        assert!(bt.sortino_ratio.is_finite());
        assert!(bt.expectancy.is_finite());
        assert!(bt.avg_win >= 0.0);
        assert!(bt.avg_loss >= 0.0);
        assert!(bt.max_consecutive_wins >= 1 || bt.max_consecutive_losses >= 1);
    }

    #[test]
    fn handles_zero_and_single_trade_without_nan_ratios() {
        let candles = sample_wave_candles();
        let mut engine = PiaScriptEngine::new(&candles);
        let empty_res = engine.execute("fast = ema(close, 5)\nplot(fast)", Some(10_000.0));
        let empty_bt = empty_res.backtest.unwrap();
        assert_eq!(empty_bt.total_trades, 0);
        assert_eq!(empty_bt.sharpe_ratio, 0.0);
        assert_eq!(empty_bt.sortino_ratio, 0.0);
        assert_eq!(empty_bt.expectancy, 0.0);
        assert_eq!(empty_bt.commission_paid, 0.0);

        // Single closed trade: sharpe & sortino must be 0.0 (never NaN/Inf)
        let mut engine_one = PiaScriptEngine::new(&candles[0..8]);
        let one_res = engine_one.execute(
            "if close < 98.0:\n    buy(1)\nif close > 108.0:\n    close()",
            Some(10_000.0),
        );
        let one_bt = one_res.backtest.unwrap();
        assert_eq!(one_bt.total_trades, 1);
        assert_eq!(one_bt.sharpe_ratio, 0.0);
        assert_eq!(one_bt.sortino_ratio, 0.0);

        // All-winning multi-trade backtest: sortino clamps to 99.99 when downside deviation is 0
        let mut engine_wins = PiaScriptEngine::new(&candles);
        let win_res = engine_wins.execute(
            "if close <= 97.0:\n    buy(1)\nif close >= 110.0:\n    close()",
            Some(10_000.0),
        );
        let win_bt = win_res.backtest.unwrap();
        assert!(win_bt.total_trades >= 2);
        assert_eq!(win_bt.loss_trades, 0);
        assert_eq!(win_bt.sortino_ratio, 99.99);
    }
}
