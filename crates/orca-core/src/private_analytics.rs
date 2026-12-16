use serde_json::{json, Value};
use std::{
    collections::HashSet,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const DAY_MS: u64 = 86_400_000;
const MAX_BARS: usize = 64;
static RUN_SLOT: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);

fn find_worker(local_data: &std::path::Path) -> Option<std::path::PathBuf> {
    let path = local_data
        .join("PIA")
        .join("private-analytics")
        .join("worker.py");
    path.is_file().then_some(path)
}

#[derive(Clone, Debug, PartialEq)]
struct RawBar {
    start_ms: u64,
    high: f64,
    close: f64,
    volume: Option<f64>,
}

fn pearson_correlation(x: &[f64], y: &[f64]) -> Option<f64> {
    if x.len() != y.len() || x.len() < 2 {
        return None;
    }
    let n = x.len() as f64;
    let mean_x = x.iter().sum::<f64>() / n;
    let mean_y = y.iter().sum::<f64>() / n;

    let mut num = 0.0;
    let mut denom_x = 0.0;
    let mut denom_y = 0.0;

    for (&xi, &yi) in x.iter().zip(y.iter()) {
        let dx = xi - mean_x;
        let dy = yi - mean_y;
        num += dx * dy;
        denom_x += dx * dx;
        denom_y += dy * dy;
    }

    let denom = (denom_x * denom_y).sqrt();
    if denom <= 1e-12 || !denom.is_finite() {
        return None;
    }
    let r = num / denom;
    if r.is_finite() {
        Some(r.clamp(-1.0, 1.0))
    } else {
        None
    }
}

pub fn compute_scan_native(as_of_ms: u64, series: &[Value]) -> Result<Value, &'static str> {
    let mut rows = Vec::new();
    for item in series {
        let symbol = item.get("symbol").and_then(Value::as_str).unwrap_or("");
        let partial_flag = item
            .get("partial")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let raw_bars = item.get("bars").and_then(Value::as_array);

        let mut bars: Vec<RawBar> = Vec::new();
        let mut partial = partial_flag;
        if let Some(arr) = raw_bars {
            for b in arr {
                let start = b.get("startMs").and_then(Value::as_u64).unwrap_or(0);
                let high = b.get("high").and_then(Value::as_f64).unwrap_or(0.0);
                let close = b.get("close").and_then(Value::as_f64).unwrap_or(0.0);
                let volume = b.get("volume").and_then(Value::as_f64);
                if start == 0
                    || start + DAY_MS > as_of_ms
                    || high <= 0.0
                    || close <= 0.0
                    || high < close
                {
                    partial = true;
                    continue;
                }
                bars.push(RawBar {
                    start_ms: start,
                    high,
                    close,
                    volume,
                });
            }
        }
        bars.sort_by_key(|b| b.start_ms);
        bars.dedup_by_key(|b| b.start_ms);

        let samples = bars.len();
        let last_close = bars.last().map(|b| b.start_ms + DAY_MS);
        let age_days = last_close.map(|lc| (as_of_ms / DAY_MS).saturating_sub(lc / DAY_MS));

        // Long gap check (over 4 days) in last 21 bars
        let mut long_gap = false;
        if bars.len() >= 21 {
            let window = &bars[bars.len() - 21..];
            for w in window.windows(2) {
                if w[1].start_ms.saturating_sub(w[0].start_ms) > 4 * DAY_MS {
                    long_gap = true;
                    break;
                }
            }
        }

        let coverage = if bars.is_empty() {
            "unavailable"
        } else if age_days.unwrap_or(0) > 3 {
            "stale"
        } else if partial || long_gap || samples < 21 {
            "partial"
        } else {
            "available"
        };

        // returnPct: last close vs previous close
        let return_pct = if bars.len() >= 2 {
            let last = &bars[bars.len() - 1];
            let prev = &bars[bars.len() - 2];
            if last.start_ms.saturating_sub(prev.start_ms) <= 4 * DAY_MS && prev.close > 0.0 {
                Some(100.0 * (last.close / prev.close - 1.0))
            } else {
                None
            }
        } else {
            None
        };

        // breakout & relativeVolume
        let mut breakout = None;
        let mut relative_volume = None;
        if bars.len() >= 21 && !long_gap {
            let recent = &bars[bars.len() - 21..bars.len() - 1];
            let max_high = recent
                .iter()
                .map(|b| b.high)
                .fold(f64::NEG_INFINITY, f64::max);
            let last_close = bars.last().unwrap().close;
            breakout = Some(last_close > max_high);

            let last_vol = bars.last().unwrap().volume;
            if let Some(lv) = last_vol {
                let all_have_vol = recent.iter().all(|b| b.volume.is_some());
                if all_have_vol {
                    let sum_vol: f64 = recent.iter().map(|b| b.volume.unwrap()).sum();
                    let baseline = sum_vol / recent.len() as f64;
                    if baseline > 0.0 {
                        relative_volume = Some(lv / baseline);
                    }
                }
            }
        }

        rows.push(json!({
            "symbol": symbol,
            "samples": samples,
            "lastCloseMs": last_close,
            "coverage": coverage,
            "returnPct": return_pct,
            "relativeVolume": relative_volume,
            "breakout": breakout,
        }));
    }

    // Sort: returnPct is Some first (descending), then None, then symbol alphabetical
    rows.sort_by(|a, b| {
        let ret_a = a.get("returnPct").and_then(Value::as_f64);
        let ret_b = b.get("returnPct").and_then(Value::as_f64);
        match (ret_a, ret_b) {
            (Some(va), Some(vb)) => vb.partial_cmp(&va).unwrap_or(std::cmp::Ordering::Equal),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => {
                let sym_a = a.get("symbol").and_then(Value::as_str).unwrap_or("");
                let sym_b = b.get("symbol").and_then(Value::as_str).unwrap_or("");
                sym_a.cmp(sym_b)
            }
        }
    });

    Ok(json!({
        "kind": "scan",
        "source": "PIA",
        "asOfMs": as_of_ms,
        "rows": rows,
    }))
}

pub fn compute_corr_native(as_of_ms: u64, series: &[Value]) -> Result<Value, &'static str> {
    let end = (as_of_ms / DAY_MS) * DAY_MS;
    let recent_start = end.saturating_sub(30 * DAY_MS);
    let extended_days = 60;
    let extended_start = end.saturating_sub(extended_days * DAY_MS);

    let mut symbol_returns: std::collections::HashMap<
        String,
        std::collections::HashMap<(u64, u64), f64>,
    > = std::collections::HashMap::new();
    let mut coverage_list = Vec::new();
    let mut symbols_order = Vec::new();

    for item in series {
        let symbol = item
            .get("symbol")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let partial_flag = item
            .get("partial")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let raw_bars = item.get("bars").and_then(Value::as_array);

        let mut bars: Vec<RawBar> = Vec::new();
        let mut partial = partial_flag;
        if let Some(arr) = raw_bars {
            for b in arr {
                let start = b.get("startMs").and_then(Value::as_u64).unwrap_or(0);
                let high = b.get("high").and_then(Value::as_f64).unwrap_or(0.0);
                let close = b.get("close").and_then(Value::as_f64).unwrap_or(0.0);
                let volume = b.get("volume").and_then(Value::as_f64);
                if start == 0 || start + DAY_MS > as_of_ms || high <= 0.0 || close <= 0.0 {
                    partial = true;
                    continue;
                }
                bars.push(RawBar {
                    start_ms: start,
                    high,
                    close,
                    volume,
                });
            }
        }
        bars.sort_by_key(|b| b.start_ms);
        bars.dedup_by_key(|b| b.start_ms);

        let mut returns = std::collections::HashMap::new();
        for window in bars.windows(2) {
            let a = &window[0];
            let b = &window[1];
            if a.start_ms + DAY_MS >= extended_start
                && b.start_ms.saturating_sub(a.start_ms) <= 30 * 3600 * 1000
            {
                let day_a = (a.start_ms + 12 * 3600 * 1000) / DAY_MS;
                let day_b = (b.start_ms + 12 * 3600 * 1000) / DAY_MS;
                if a.close > 0.0 {
                    returns.insert((day_a, day_b), b.close / a.close - 1.0);
                }
            }
        }

        let samples = bars.len();
        let last_close = bars.last().map(|b| b.start_ms + DAY_MS);
        let age_days = last_close.map(|lc| (as_of_ms / DAY_MS).saturating_sub(lc / DAY_MS));
        let coverage = if bars.is_empty() {
            "unavailable"
        } else if age_days.unwrap_or(0) > 3 {
            "stale"
        } else if partial || returns.len() < 10 {
            "partial"
        } else {
            "available"
        };

        coverage_list.push(json!({
            "symbol": symbol,
            "samples": samples,
            "lastCloseMs": last_close,
            "coverage": coverage,
        }));
        symbols_order.push(symbol.clone());
        symbol_returns.insert(symbol, returns);
    }

    let recent_day = (recent_start + 12 * 3600 * 1000) / DAY_MS;
    let mut pairs = Vec::new();

    for i in 0..symbols_order.len() {
        for j in (i + 1)..symbols_order.len() {
            let left = &symbols_order[i];
            let right = &symbols_order[j];

            let empty_map = std::collections::HashMap::new();
            let ret_l = symbol_returns.get(left).unwrap_or(&empty_map);
            let ret_r = symbol_returns.get(right).unwrap_or(&empty_map);

            let mut extended_keys: Vec<(u64, u64)> = ret_l
                .keys()
                .filter(|k| ret_r.contains_key(k))
                .copied()
                .collect();
            extended_keys.sort();

            let recent_keys: Vec<(u64, u64)> = extended_keys
                .iter()
                .filter(|(start_day, _)| *start_day >= recent_day.saturating_sub(1))
                .copied()
                .collect();

            let (common, window_days) = if recent_keys.len() < 10 {
                (extended_keys, 60)
            } else {
                (recent_keys, 30)
            };

            let correlation = if common.len() >= 10 {
                let x: Vec<f64> = common.iter().map(|k| ret_l[k]).collect();
                let y: Vec<f64> = common.iter().map(|k| ret_r[k]).collect();
                pearson_correlation(&x, &y)
            } else {
                None
            };

            pairs.push(json!({
                "left": left,
                "right": right,
                "correlation": correlation,
                "samples": common.len(),
                "windowDays": window_days,
            }));
        }
    }

    Ok(json!({
        "kind": "corr",
        "source": "PIA",
        "asOfMs": as_of_ms,
        "windowDays": 30,
        "series": coverage_list,
        "pairs": pairs,
    }))
}

async fn compute_external(
    local_data: &std::path::Path,
    worker: &std::path::Path,
    request: Value,
) -> Result<Value, &'static str> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    const RESPONSE_LIMIT: usize = 128 * 1024;
    let input = serde_json::to_vec(&request).map_err(|_| "Invalid analytics request.")?;
    if input.len() > 1024 * 1024 {
        return Err("Analytics request is too large.");
    }
    let installed = local_data.join("Python").join("bin").join("python.exe");
    let python = if cfg!(windows) && installed.is_file() {
        installed
    } else {
        std::path::PathBuf::from(if cfg!(windows) {
            "python.exe"
        } else {
            "python3"
        })
    };
    let mut cmd = tokio::process::Command::new(python);
    cmd.args(["-I", "-B", "-S"])
        .arg(worker)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x08000000);
    let mut child = cmd.spawn().map_err(|_| {
        "Cannot start the private analytics worker. Check the local Python installation."
    })?;
    let mut stdin = child
        .stdin
        .take()
        .ok_or("Analytics worker input unavailable.")?;
    let mut stdout = child
        .stdout
        .take()
        .ok_or("Analytics worker output unavailable.")?
        .take((RESPONSE_LIMIT + 1) as u64);
    let mut output = Vec::new();
    tokio::time::timeout(Duration::from_secs(8), async {
        tokio::try_join!(
            async move {
                stdin.write_all(&input).await?;
                stdin.shutdown().await
            },
            stdout.read_to_end(&mut output),
        )
        .map_err(|_| "Analytics worker transport failed.")?;
        if output.len() > RESPONSE_LIMIT {
            return Err("Analytics worker output is too large.");
        }
        if !child
            .wait()
            .await
            .map_err(|_| "Analytics worker failed.")?
            .success()
        {
            return Err("Analytics worker rejected the request.");
        }
        serde_json::from_slice(&output).map_err(|_| "Analytics worker returned an invalid result.")
    })
    .await
    .map_err(|_| "Analytics worker timed out.")?
}

fn validate_symbols(kind: &str, symbols: Vec<String>) -> Result<Vec<String>, &'static str> {
    let bounds = match kind {
        "scan" => 1..=30,
        "corr" => 2..=8,
        "research" => 2..=30,
        _ => return Err("Invalid analytics command."),
    };
    if !bounds.contains(&symbols.len()) {
        return Err("Invalid number of symbols.");
    }
    let result: Vec<_> = symbols
        .iter()
        .map(|symbol| symbol.trim().to_ascii_uppercase())
        .collect();
    let mut unique = HashSet::new();
    if !result.iter().all(|symbol| {
        (1..=64).contains(&symbol.len())
            && symbol
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_./:-".contains(&b))
            && !symbol.split('/').any(|part| matches!(part, "." | ".."))
            && unique.insert(symbol)
    }) {
        return Err("Invalid or duplicate symbol.");
    }
    Ok(result)
}

fn rows<'a>(payload: &'a Value, keys: &[&str]) -> Option<&'a Vec<Value>> {
    payload
        .as_array()
        .or_else(|| keys.iter().find_map(|key| payload.get(key)?.as_array()))
        .or_else(|| {
            keys.iter()
                .find_map(|key| payload.get("data")?.get(key)?.as_array())
        })
}

fn normalized_history(payload: &Value, now: u64) -> Option<(Vec<Value>, bool)> {
    let raw = rows(payload, &["items", "candles", "data"])?;
    let mut by_start = std::collections::BTreeMap::new();
    let mut partial = false;
    for item in raw {
        let start = item
            .get("time")
            .or_else(|| item.get("timestamp"))
            .and_then(|ts| ts.as_u64().or_else(|| ts.as_str()?.trim().parse().ok()))
            .and_then(|ts| {
                if ts < 100_000_000_000 {
                    ts.checked_mul(1000)
                } else {
                    Some(ts)
                }
            });
        let Some(start) = start.filter(|start| *start > 0 && start.checked_add(DAY_MS).is_some())
        else {
            partial = true;
            continue;
        };
        if start + DAY_MS > now {
            continue;
        }
        let number = |key: &str| {
            let v = item.get(key)?;
            v.as_f64()
                .or_else(|| v.as_str()?.trim().parse().ok())
                .filter(|n| n.is_finite())
        };
        let row = match (number("high"), number("close")) {
            (Some(high), Some(close))
                if (1e-30..=1e30).contains(&close) && high >= close && high <= 1e30 =>
            {
                let volume = number("volume").filter(|v| (0.0..=1e30).contains(v));
                Some(json!({"startMs": start, "high": high, "close": close, "volume": volume}))
            }
            _ => {
                partial = true;
                None
            }
        };
        by_start
            .entry(start)
            .and_modify(|existing| {
                if *existing != row {
                    *existing = None;
                    partial = true;
                }
            })
            .or_insert(row);
    }
    let mut bars: Vec<_> = by_start.into_values().flatten().collect();
    if bars.len() > MAX_BARS {
        bars.drain(..bars.len() - MAX_BARS);
    }
    Some((bars, partial))
}

fn desktop_session(credentials: crate::auth::StoredCredentials) -> Result<String, &'static str> {
    let token = credentials
        .desktop_credential
        .filter(|token| !token.trim().is_empty())
        .ok_or("Sign in to load analytics.")?;
    if credentials
        .base_url
        .as_deref()
        .unwrap_or(crate::auth::DEFAULT_BASE_URL)
        .trim_end_matches('/')
        != crate::auth::DEFAULT_BASE_URL
    {
        return Err("Internal analytics requires the configured PIA production data endpoint.");
    }
    Ok(token)
}

async fn bounded_json(mut response: reqwest::Response, max: usize) -> Result<Value, ()> {
    if !response.status().is_success()
        || response
            .content_length()
            .is_some_and(|len| len > max as u64)
    {
        return Err(());
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| ())? {
        if chunk.len() > max - body.len() {
            return Err(());
        }
        body.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&body).map_err(|_| ())
}

struct PiaSource {
    client: reqwest::Client,
    base: String,
    token: String,
}

impl PiaSource {
    fn new() -> Result<Self, &'static str> {
        let entry = keyring::Entry::new(crate::auth::CREDENTIAL_SERVICE, "credentials")
            .map_err(|_| "Sign in to load analytics.")?;
        let raw = entry
            .get_password()
            .map_err(|_| "Sign in to load analytics.")?;
        let credentials = serde_json::from_str(&raw).map_err(|_| "Sign in to load analytics.")?;
        let token = desktop_session(credentials)?;
        crate::tls::initialize();
        let client = reqwest::Client::builder()
            .use_rustls_tls()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(7))
            .build()
            .map_err(|_| "PIA client unavailable.")?;
        Ok(Self {
            client,
            base: crate::auth::DEFAULT_BASE_URL.to_owned(),
            token,
        })
    }

    fn get(&self, path: &str) -> reqwest::RequestBuilder {
        self.client
            .get(format!("{}{path}", self.base))
            .bearer_auth(&self.token)
            .header("x-api-key", &self.token)
    }

    async fn validate_catalog(&self, symbols: &[String]) -> Result<(), &'static str> {
        let mut missing: HashSet<&str> = symbols.iter().map(String::as_str).collect();
        for offset in (0..10_000).step_by(500) {
            let response = self
                .get("/api/v1/market/symbols")
                .query(&[("limit", 500), ("offset", offset)])
                .send()
                .await
                .map_err(|_| "PIA catalog unavailable.")?;
            let payload = bounded_json(response, 1024 * 1024)
                .await
                .map_err(|_| "PIA catalog unavailable.")?;
            let page =
                rows(&payload, &["items", "symbols", "data"]).ok_or("Invalid PIA catalog.")?;
            for row in page {
                if let Some(code) = row.get("symbol").and_then(Value::as_str) {
                    missing.remove(code.to_ascii_uppercase().as_str());
                }
            }
            if missing.is_empty() {
                return Ok(());
            }
            if page.is_empty()
                || payload
                    .get("total")
                    .and_then(Value::as_u64)
                    .is_some_and(|total| (offset + page.len()) as u64 >= total)
            {
                break;
            }
        }
        Err("One or more symbols are not in the PIA catalog.")
    }

    async fn history(&self, symbol: &str, now: u64) -> (Vec<Value>, bool) {
        let mut url = match url::Url::parse(&self.base) {
            Ok(url) => url,
            Err(_) => return (Vec::new(), true),
        };
        if let Ok(mut path) = url.path_segments_mut() {
            path.pop_if_empty()
                .extend(["api", "v1", "market", "history", symbol]);
        } else {
            return (Vec::new(), true);
        }
        let response = self
            .client
            .get(url)
            .bearer_auth(&self.token)
            .header("x-api-key", &self.token)
            .query(&[("resolution", "1d"), ("limit", "64")])
            .send()
            .await;
        let payload = match response {
            Ok(response) => bounded_json(response, 256 * 1024).await.ok(),
            Err(_) => None,
        };
        payload
            .and_then(|payload| normalized_history(&payload, now))
            .unwrap_or_else(|| (Vec::new(), true))
    }
}

pub fn private_analytics_enabled() -> bool {
    true
}

// New Research is an explicit local preview, not a customer entitlement.
fn research_opt_in(flag: Option<&str>) -> bool {
    flag == Some("1")
}

pub fn private_research_enabled() -> bool {
    research_opt_in(std::env::var("ORCA_PRIVATE_RESEARCH").ok().as_deref())
}

pub fn compute_research_native(as_of_ms: u64, series: &[Value]) -> Result<Value, &'static str> {
    let scan = compute_scan_native(as_of_ms, series)?;
    let corr = compute_corr_native(as_of_ms, series)?;
    let end = (as_of_ms / DAY_MS) * DAY_MS;
    let start = end.saturating_sub(30 * DAY_MS);
    // Exact source bar boundaries; do not relabel different sessions as the same observation.
    let closes = |item: &Value| -> std::collections::BTreeMap<u64, f64> {
        let mut result = std::collections::BTreeMap::new();
        if let Some(bars) = item.get("bars").and_then(Value::as_array) {
            for bar in bars {
                if let (Some(t), Some(c)) = (bar["startMs"].as_u64(), bar["close"].as_f64()) {
                    if t >= start
                        && t.checked_add(DAY_MS).is_some_and(|close| close <= end)
                        && c.is_finite()
                        && c > 0.0
                    {
                        result.insert(t, c);
                    }
                }
            }
        }
        result
    };
    let benchmark = series.first().ok_or("Research requires a benchmark.")?;
    let benchmark_bars = closes(benchmark);
    let first = benchmark_bars.keys().next().copied();
    let last = benchmark_bars.keys().next_back().copied();
    let benchmark_valid = benchmark_bars.len() >= 11
        && last.is_some_and(|t| end.saturating_sub(t + DAY_MS) <= 3 * DAY_MS)
        && !benchmark["partial"].as_bool().unwrap_or(false);
    let benchmark_return = if benchmark_valid {
        Some(100.0 * (benchmark_bars[&last.unwrap()] / benchmark_bars[&first.unwrap()] - 1.0))
    } else {
        None
    };
    let mut strength = Vec::new();
    for item in series {
        let bars = closes(item);
        let matched = bars
            .keys()
            .filter(|t| benchmark_bars.contains_key(t))
            .count();
        let in_window: Vec<_> = bars
            .iter()
            .filter(|(t, _)| first.zip(last).is_some_and(|(a, b)| **t >= a && **t <= b))
            .collect();
        let comparable = benchmark_valid
            && !item["partial"].as_bool().unwrap_or(false)
            && in_window.len() == benchmark_bars.len()
            && matched == benchmark_bars.len();
        let performance = if comparable {
            Some(100.0 * (bars[&last.unwrap()] / bars[&first.unwrap()] - 1.0))
        } else {
            None
        };
        strength.push(json!({
            "symbol": item["symbol"], "samples": bars.len(), "matchedCloses": matched,
            "firstCloseMs": bars.keys().next().map(|t| t + DAY_MS),
            "lastCloseMs": bars.keys().next_back().map(|t| t + DAY_MS),
            "returnPct": performance,
            "excessPctPoints": performance.zip(benchmark_return).map(|(p, b)| p - b),
            "reason": if !benchmark_valid { "Benchmark needs 11 recent complete closes." }
                else if item["partial"].as_bool().unwrap_or(false) { "History is partial." }
                else if !comparable { "Close boundaries or observations differ from benchmark." }
                else { "Comparable" },
        }));
    }
    strength.sort_by(|a, b| {
        let a = a["excessPctPoints"].as_f64();
        let b = b["excessPctPoints"].as_f64();
        match (a, b) {
            (Some(a), Some(b)) => b.total_cmp(&a),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            _ => std::cmp::Ordering::Equal,
        }
    });
    // Research compares each instrument to the first symbol, not every pair in the watchlist.
    let pairs: Vec<_> = corr["pairs"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|pair| pair["left"] == benchmark["symbol"])
        .cloned()
        .collect();
    Ok(json!({
        "kind": "research", "source": "PIA", "asOfMs": as_of_ms,
        "benchmark": benchmark["symbol"], "windowDays": 30,
        "windowStartCloseMs": first.map(|t| t + DAY_MS),
        "windowEndCloseMs": last.map(|t| t + DAY_MS),
        "benchmarkSamples": benchmark_bars.len(), "benchmarkReturnPct": benchmark_return,
        "scan": scan["rows"], "pairs": pairs, "strength": strength,
    }))
}

pub async fn private_analytics_run(kind: String, symbols: Vec<String>) -> Result<Value, String> {
    if kind == "research" && !private_research_enabled() {
        return Err("Private Research is not enabled on this device.".into());
    }
    let local_data = directories::BaseDirs::new().map(|dirs| dirs.data_local_dir().to_path_buf());
    let symbols = validate_symbols(&kind, symbols)?;
    let _slot = RUN_SLOT
        .try_acquire()
        .map_err(|_| "An analytics request is already running.")?;
    let as_of = u64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| "Invalid system time.")?
            .as_millis(),
    )
    .map_err(|_| "Invalid system time.")?;

    let source = std::sync::Arc::new(PiaSource::new()?);
    let series = tokio::time::timeout(Duration::from_secs(45), async {
        source.validate_catalog(&symbols).await?;
        let mut series = Vec::with_capacity(symbols.len());
        for group in symbols.chunks(4) {
            let mut requests = tokio::task::JoinSet::new();
            for (index, symbol) in group.iter().cloned().enumerate() {
                let source = source.clone();
                requests.spawn(async move {
                    let (bars, partial) = source.history(&symbol, as_of).await;
                    (
                        index,
                        json!({"symbol": symbol, "bars": bars, "partial": partial}),
                    )
                });
            }
            let mut ordered = vec![Value::Null; group.len()];
            while let Some(row) = requests.join_next().await {
                let (index, row) = row.map_err(|_| "PIA history request failed.")?;
                ordered[index] = row;
            }
            series.extend(ordered);
        }
        Ok::<_, &'static str>(series)
    })
    .await
    .map_err(|_| "PIA analytics data request timed out.")??;

    // Check if user has an external worker in AppData, otherwise compute natively in Rust
    let external_worker = local_data.as_deref().and_then(find_worker);
    let result = if kind == "research" {
        compute_research_native(as_of, &series)?
    } else if let (Some(ld), Some(ew)) = (local_data.as_deref(), external_worker) {
        compute_external(
            ld,
            &ew,
            json!({"kind": kind, "asOfMs": as_of, "series": series}),
        )
        .await?
    } else {
        match kind.as_str() {
            "scan" => compute_scan_native(as_of, &series)?,
            "corr" => compute_corr_native(as_of, &series)?,
            _ => return Err("Invalid analytics command.".into()),
        }
    };

    if result.get("kind").and_then(Value::as_str) != Some(kind.as_str())
        || result.get("asOfMs").and_then(Value::as_u64) != Some(as_of)
        || result.get("source").and_then(Value::as_str) != Some("PIA")
    {
        return Err("Analytics result did not match the request.".into());
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn symbols_are_normalized_and_must_be_unique() {
        assert_eq!(
            validate_symbols("corr", vec![" btcusdt_spot ".into(), "XAUUSD".into()]).unwrap(),
            ["BTCUSDT_SPOT", "XAUUSD"]
        );
        assert!(validate_symbols("corr", vec!["A".into(), "a".into()]).is_err());
        assert!(validate_symbols("corr", vec!["A".into(), "../".into()]).is_err());
    }

    #[test]
    fn native_scan_computation_works() {
        let as_of = 1732800000000u64;
        let sample_series = vec![json!({
            "symbol": "BTCUSDT",
            "bars": [
                {"startMs": as_of - 2 * DAY_MS, "high": 95000.0, "close": 94000.0, "volume": 1000.0},
                {"startMs": as_of - DAY_MS, "high": 98000.0, "close": 97000.0, "volume": 1200.0}
            ],
            "partial": false
        })];
        let result = compute_scan_native(as_of, &sample_series).unwrap();
        assert_eq!(result["kind"], "scan");
        assert_eq!(result["rows"][0]["symbol"], "BTCUSDT");
        assert!(result["rows"][0]["returnPct"].as_f64().unwrap() > 3.0);
    }

    fn research_series(symbol: &str, end: u64, growth: f64) -> Value {
        let bars: Vec<_> = (0..21)
            .map(|i| {
                json!({
                    "startMs": end - (21 - i) * DAY_MS,
                    "high": 500.0, "close": 100.0 + i as f64 * growth, "volume": 10.0,
                })
            })
            .collect();
        json!({"symbol": symbol, "partial": false, "bars": bars})
    }

    #[test]
    fn research_is_opt_in_and_validates_symbol_limits() {
        assert!(!research_opt_in(None));
        assert!(!research_opt_in(Some("true")));
        assert!(research_opt_in(Some("1")));
        assert!(validate_symbols("research", vec!["A".into()]).is_err());
        assert!(validate_symbols("research", vec!["A".into(), "B".into()]).is_ok());
        assert!(
            validate_symbols("research", (0..31).map(|i| format!("S{i}")).collect()).is_err()
        );
    }

    #[test]
    fn research_compares_common_complete_window_and_ranks_excess_points() {
        let end = 20_000 * DAY_MS;
        let series = vec![
            research_series("BENCH", end, 1.0),
            research_series("SPOT", end, 2.0),
        ];
        let result = compute_research_native(end, &series).unwrap();
        assert_eq!(result["benchmark"], "BENCH");
        assert_eq!(result["benchmarkSamples"], 21);
        assert_eq!(result["windowStartCloseMs"], end - 20 * DAY_MS);
        assert_eq!(result["windowEndCloseMs"], end);
        assert_eq!(result["strength"][0]["symbol"], "SPOT");
        assert!((result["strength"][0]["excessPctPoints"].as_f64().unwrap() - 20.0).abs() < 1e-9);
        assert_eq!(result["pairs"].as_array().unwrap().len(), 1);
        assert_eq!(result["pairs"][0]["samples"], 20);
    }

    #[test]
    fn research_rejects_missing_shifted_partial_and_stale_histories() {
        let end = 20_000 * DAY_MS;
        let bench = research_series("BENCH", end, 1.0);
        let mut missing = research_series("MISSING", end, 2.0);
        missing["bars"].as_array_mut().unwrap().remove(10);
        let mut partial = research_series("PARTIAL", end, 2.0);
        partial["partial"] = json!(true);
        let shifted = research_series("SHIFTED", end - 3_600_000, 2.0);
        let result = compute_research_native(end, &[bench, missing, partial, shifted]).unwrap();
        for row in result["strength"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["symbol"] != "BENCH")
        {
            assert!(row["excessPctPoints"].is_null());
            assert_ne!(row["reason"], "Comparable");
        }
        let stale =
            compute_research_native(end + 4 * DAY_MS, &[research_series("BENCH", end, 1.0)])
                .unwrap();
        assert!(stale["benchmarkReturnPct"].is_null());
        let short = compute_research_native(end, &[json!({"symbol": "EMPTY", "bars": []})]).unwrap();
        assert!(short["benchmarkReturnPct"].is_null());
    }

    #[test]
    fn research_requires_eleven_closes_and_excludes_open_and_extra_observations() {
        let end = 20_000 * DAY_MS;
        let mut short = research_series("SHORT", end, 1.0);
        short["bars"].as_array_mut().unwrap().drain(..11);
        let result = compute_research_native(end, &[short]).unwrap();
        assert_eq!(result["benchmarkSamples"], 10);
        assert!(result["benchmarkReturnPct"].is_null());

        let mut bench = research_series("BENCH", end, 1.0);
        bench["bars"]
            .as_array_mut()
            .unwrap()
            .push(json!({"startMs": end, "close": 9999.0, "high": 9999.0}));
        let mut extra = research_series("EXTRA", end, 1.0);
        extra["bars"].as_array_mut().unwrap().push(
            json!({"startMs": end - 10 * DAY_MS + 3_600_000, "close": 111.0, "high": 120.0}),
        );
        let result = compute_research_native(end + 3_600_000, &[bench, extra]).unwrap();
        assert_eq!(result["benchmarkSamples"], 21);
        assert!((result["benchmarkReturnPct"].as_f64().unwrap() - 20.0).abs() < 1e-9);
        let row = result["strength"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["symbol"] == "EXTRA")
            .unwrap();
        assert!(row["excessPctPoints"].is_null());
    }
}
