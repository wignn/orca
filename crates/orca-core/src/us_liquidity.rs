use serde_json::{json, Value};
use std::time::Duration;

const PROVIDER: &str = "https://feargreedchart.com/api/?action=liquidity";
const FRED: &str = "https://fred.stlouisfed.org/graph/fredgraph.csv";
const SERIES: [&str; 3] = ["WALCL", "WTREGEN", "RRPONTSYD"];
const MAX_BODY: usize = 512 * 1024;

fn request_error(error: reqwest::Error) -> String {
    if error.is_timeout() {
        "request timed out".into()
    } else if let Some(status) = error.status() {
        format!("HTTP {status}")
    } else if error.is_connect() {
        "connection failed".into()
    } else {
        "request failed".into()
    }
}

async fn get(
    client: &reqwest::Client,
    url: &str,
    query: &[(&str, &str)],
) -> Result<Vec<u8>, String> {
    let mut response = client
        .get(url)
        .query(query)
        .send()
        .await
        .map_err(request_error)?
        .error_for_status()
        .map_err(request_error)?;
    if !response.status().is_success() {
        return Err(format!("HTTP {}", response.status()));
    }
    if response
        .content_length()
        .is_some_and(|size| size > MAX_BODY as u64)
    {
        return Err("response is too large".into());
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(request_error)? {
        if chunk.len() > MAX_BODY - body.len() {
            return Err("response is too large".into());
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

#[cfg(windows)]
async fn get_fred(client: &reqwest::Client, id: &str) -> Result<Vec<u8>, String> {
    use tokio::io::AsyncReadExt;
    // The Windows inbox curl uses Schannel; some FRED connections stall with rustls.
    let Some(exe) = std::env::var_os("SystemRoot")
        .map(std::path::PathBuf::from)
        .filter(|path| path.is_absolute())
        .map(|path| path.join("System32").join("curl.exe"))
        .filter(|path| path.is_file())
    else {
        return get(client, FRED, &[("id", id)]).await;
    };
    let url = format!("{FRED}?id={id}");
    let mut child = tokio::process::Command::new(exe)
        .args([
            "--disable",
            "--silent",
            "--fail",
            "--proto",
            "=https",
            "--connect-timeout",
            "5",
            "--max-time",
            "9",
            "--",
            &url,
        ])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .creation_flags(0x08000000)
        .spawn()
        .map_err(|_| "cannot start the system HTTP client".to_owned())?;
    let mut output = child
        .stdout
        .take()
        .ok_or("no HTTP response")?
        .take((MAX_BODY + 1) as u64);
    let mut body = Vec::new();
    tokio::time::timeout(Duration::from_secs(10), async {
        output
            .read_to_end(&mut body)
            .await
            .map_err(|_| "could not read HTTP response")?;
        if body.len() > MAX_BODY {
            return Err("response is too large");
        }
        let exit = child
            .wait()
            .await
            .map_err(|_| "system HTTP client failed")?;
        match exit.code() {
            Some(0) => Ok(body),
            Some(28) => Err("request timed out"),
            _ => Err("FRED HTTP request failed"),
        }
    })
    .await
    .map_err(|_| "request timed out")?
    .map_err(str::to_owned)
}

#[cfg(not(windows))]
async fn get_fred(client: &reqwest::Client, id: &str) -> Result<Vec<u8>, String> {
    get(client, FRED, &[("id", id)]).await
}

async fn fred_csv(client: &reqwest::Client, id: &str) -> Result<String, String> {
    let since = (time::OffsetDateTime::now_utc().date() - time::Duration::days(112)).to_string();
    let body = get_fred(client, id)
        .await
        .map_err(|error| format!("{id}: {error}"))?;
    let text = std::str::from_utf8(&body).map_err(|_| format!("{id}: invalid text"))?;
    let mut lines = text.lines();
    let header = lines
        .next()
        .filter(|header| {
            *header == format!("observation_date,{id}") || *header == format!("DATE,{id}")
        })
        .ok_or_else(|| format!("{id}: invalid CSV"))?;
    let mut recent = format!("{header}\n");
    for line in lines {
        if line
            .split_once(',')
            .is_some_and(|(date, _)| date >= since.as_str())
        {
            recent.push_str(line);
            recent.push('\n');
        }
    }
    if recent.len() == header.len() + 1 {
        return Err(format!("{id}: no recent data"));
    }
    Ok(recent)
}

pub async fn get_us_liquidity() -> Result<Value, String> {
    if let Ok(val) = crate::sentiment::fetch_feargreed_via_service("liquidity").await {
        if val["score"].as_u64().is_some() && val["net_liquidity"].is_number() {
            return Ok(json!({"provider": val}));
        }
    }

    crate::tls::initialize();
    let client = reqwest::Client::builder()
        .use_rustls_tls()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|_| "Liquidity source unavailable.")?;
    if let Ok(body) = get(&client, PROVIDER, &[]).await {
        if let Ok(value) = serde_json::from_slice::<Value>(&body) {
            if value["score"].as_u64().is_some_and(|score| score <= 100)
                && value["net_liquidity"].is_number()
                && value["trend"].is_number()
                && value["label"]
                    .as_str()
                    .is_some_and(|label| !label.trim().is_empty())
                && SERIES.iter().all(|id| {
                    value["components"].as_array().is_some_and(|rows| {
                        rows.iter().any(|row| {
                            row["series"].as_str() == Some(*id)
                                && row["unit"] == "T"
                                && row["value"].as_f64().is_some_and(|n| n >= 0.0)
                                && row["date"].is_string()
                        })
                    })
                })
            {
                return Ok(json!({"provider": value}));
            }
        }
    }
    let results = tokio::join!(
        fred_csv(&client, SERIES[0]),
        fred_csv(&client, SERIES[1]),
        fred_csv(&client, SERIES[2])
    );
    let mut csv = serde_json::Map::new();
    let mut issues = Vec::new();
    for (id, result) in SERIES.into_iter().zip([results.0, results.1, results.2]) {
        match result {
            Ok(data) => {
                csv.insert(id.to_owned(), Value::String(data));
            }
            Err(issue) => issues.push(issue),
        }
    }
    if csv.is_empty() {
        return Err(format!("FRED unavailable: {}.", issues.join("; ")));
    }
    Ok(json!({"csv": csv}))
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    #[ignore = "Requires live public liquidity endpoints"]
    async fn live_liquidity_uses_provider_json_or_three_fred_series() {
        let data = super::get_us_liquidity().await.unwrap();
        if data.get("provider").is_none() {
            for id in super::SERIES {
                let csv = data["csv"][id].as_str().unwrap();
                assert!(csv.lines().count() > 5, "Missing history for {id}");
            }
            println!("Source: FRED fallback");
        } else {
            println!("Source: FearGreedChart.com");
        }
    }
}
