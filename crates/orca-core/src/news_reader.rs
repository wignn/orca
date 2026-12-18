use reqwest::header::{ACCEPT, ACCEPT_LANGUAGE, CONTENT_TYPE, LOCATION};
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use std::net::{IpAddr, Ipv4Addr};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};
use url::{form_urlencoded, Url};

const LOCALE_CACHE_TTL: Duration = Duration::from_secs(30 * 60);
const MAX_ARTICLE_BYTES: usize = 2 * 1024 * 1024;
const MAX_IMAGE_BYTES: usize = 8 * 1024 * 1024;
const MAX_REDIRECTS: usize = 5;

static LOCALE_CACHE: LazyLock<Mutex<Option<(DetectedLocale, Instant)>>> =
    LazyLock::new(|| Mutex::new(None));
static IMAGE_HTTP_CLIENT: LazyLock<Result<reqwest::Client, String>> = LazyLock::new(|| {
    crate::tls::initialize();
    reqwest::Client::builder()
        .use_rustls_tls()
        .timeout(Duration::from_secs(12))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("ORCA-Enterprise/2.0 (ImageLoader)")
        .build()
        .map_err(|e| e.to_string())
});

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DetectedLocale {
    pub country_code: String,
    pub country_name: String,
    pub region: String,
    pub city: String,
    pub timezone: String,
    pub language_code: String,
    pub language_name: String,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TranslateResponse {
    pub translated_text: String,
    pub detected_source_lang: Option<String>,
    pub target_lang: String,
    pub provider: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FetchedArticle {
    pub ok: bool,
    pub blocked: bool,
    pub reason: Option<String>,
    pub title: Option<String>,
    pub content: Option<String>,
    pub description: Option<String>,
}

pub fn country_to_language(code: &str) -> (&'static str, &'static str) {
    match code.trim().to_ascii_uppercase().as_str() {
        "ID" => ("id", "Bahasa Indonesia"),
        "MY" | "BN" => ("ms", "Bahasa Melayu"),
        "JP" => ("ja", "Japanese (日本語)"),
        "KR" => ("ko", "Korean (한국어)"),
        "CN" | "SG" => ("zh-CN", "Chinese Simplified (简体中文)"),
        "TW" | "HK" | "MO" => ("zh-TW", "Chinese Traditional (繁體中文)"),
        "TH" => ("th", "Thai (ไทย)"),
        "VN" => ("vi", "Vietnamese (Tiếng Việt)"),
        "PH" => ("tl", "Filipino (Tagalog)"),
        "IN" => ("hi", "Hindi (हिन्दी)"),
        "DE" | "AT" | "CH" => ("de", "Deutsch"),
        "FR" | "BE" | "LU" => ("fr", "Français"),
        "ES" | "MX" | "AR" | "CO" | "CL" | "PE" => ("es", "Español"),
        "PT" | "BR" => ("pt", "Português"),
        "IT" => ("it", "Italiano"),
        "NL" => ("nl", "Nederlands"),
        "RU" => ("ru", "Russian (Русский)"),
        "TR" => ("tr", "Türkçe"),
        "SA" | "AE" | "EG" | "QA" | "KW" | "BH" | "OM" | "JO" => ("ar", "Arabic (العربية)"),
        _ => ("en", "English"),
    }
}

fn build_locale(
    country_code: &str,
    country_name: &str,
    region: &str,
    city: &str,
    timezone: &str,
) -> Option<DetectedLocale> {
    let code = country_code.trim().to_ascii_uppercase();
    if code.len() != 2 || !code.chars().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    let (language_code, language_name) = country_to_language(&code);
    Some(DetectedLocale {
        country_code: code,
        country_name: country_name.trim().to_string(),
        region: region.trim().to_string(),
        city: city.trim().to_string(),
        timezone: timezone.trim().to_string(),
        language_code: language_code.to_string(),
        language_name: language_name.to_string(),
        source: "ip".to_string(),
    })
}

async fn fetch_json_with_timeout(
    client: &reqwest::Client,
    url: &str,
) -> Result<serde_json::Value, String> {
    let resp = client.get(url).send().await.map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    resp.json::<serde_json::Value>()
        .await
        .map_err(|e| e.to_string())
}

pub async fn news_detect_locale(force_refresh: Option<bool>) -> Result<DetectedLocale, String> {
    let force = force_refresh.unwrap_or(false);
    if !force {
        if let Ok(guard) = LOCALE_CACHE.lock() {
            if let Some((cached, at)) = guard.as_ref() {
                if at.elapsed() < LOCALE_CACHE_TTL {
                    return Ok(cached.clone());
                }
            }
        }
    }

    crate::tls::initialize();
    let client = reqwest::Client::builder()
        .use_rustls_tls()
        .timeout(Duration::from_secs(4))
        .user_agent("ORCA-Enterprise/2.0")
        .build()
        .map_err(|e| e.to_string())?;

    let mut detected: Option<DetectedLocale> = None;

    if let Ok(v) = fetch_json_with_timeout(&client, "https://ipwho.is/").await {
        if v["success"].as_bool() == Some(true) {
            let tz = v["timezone"]["id"]
                .as_str()
                .or_else(|| v["timezone"].as_str())
                .unwrap_or("");
            detected = build_locale(
                v["country_code"].as_str().unwrap_or(""),
                v["country"].as_str().unwrap_or(""),
                v["region"].as_str().unwrap_or(""),
                v["city"].as_str().unwrap_or(""),
                tz,
            );
        }
    }

    if detected.is_none() {
        if let Ok(v) = fetch_json_with_timeout(&client, "https://ipapi.co/json/").await {
            if v["error"].as_bool() != Some(true) {
                detected = build_locale(
                    v["country_code"].as_str().unwrap_or(""),
                    v["country_name"].as_str().unwrap_or(""),
                    v["region"].as_str().unwrap_or(""),
                    v["city"].as_str().unwrap_or(""),
                    v["timezone"].as_str().unwrap_or(""),
                );
            }
        }
    }

    if detected.is_none() {
        if let Ok(v) = fetch_json_with_timeout(&client, "https://get.geojs.io/v1/ip/geo.json").await
        {
            detected = build_locale(
                v["country_code"].as_str().unwrap_or(""),
                v["country"].as_str().unwrap_or(""),
                v["region"].as_str().unwrap_or(""),
                v["city"].as_str().unwrap_or(""),
                v["timezone"].as_str().unwrap_or(""),
            );
        }
    }

    let locale =
        detected.ok_or_else(|| "Unable to detect region via IP geolocation".to_string())?;
    if let Ok(mut guard) = LOCALE_CACHE.lock() {
        *guard = Some((locale.clone(), Instant::now()));
    }
    Ok(locale)
}

fn validate_lang_tag(tag: &str) -> Result<String, String> {
    let trimmed = tag.trim();
    if trimmed.is_empty()
        || trimmed.len() > 10
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return Err("Invalid language code".to_string());
    }
    Ok(trimmed.to_string())
}

pub fn chunk_text_for_translation(text: &str, max_chars: usize) -> Vec<String> {
    let max_chars = max_chars.max(120);
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }

    let mut chunks: Vec<String> = Vec::new();
    let mut current = String::new();

    for paragraph in trimmed.split("\n\n") {
        let p = paragraph.trim();
        if p.is_empty() {
            continue;
        }
        if p.chars().count() <= max_chars {
            let extra = if current.is_empty() { 0 } else { 2 };
            if current.chars().count() + extra + p.chars().count() <= max_chars {
                if !current.is_empty() {
                    current.push_str("\n\n");
                }
                current.push_str(p);
            } else {
                if !current.is_empty() {
                    chunks.push(std::mem::take(&mut current));
                }
                current.push_str(p);
            }
            continue;
        }

        if !current.is_empty() {
            chunks.push(std::mem::take(&mut current));
        }
        let mut piece = String::new();
        for word in p.split_whitespace() {
            let word_len = word.chars().count();
            let piece_len = piece.chars().count();
            let sep = if piece.is_empty() { 0 } else { 1 };
            if piece_len + sep + word_len <= max_chars {
                if !piece.is_empty() {
                    piece.push(' ');
                }
                piece.push_str(word);
            } else {
                if !piece.is_empty() {
                    chunks.push(std::mem::take(&mut piece));
                }
                if word_len <= max_chars {
                    piece.push_str(word);
                } else {
                    let mut buf = String::new();
                    for ch in word.chars() {
                        if buf.chars().count() >= max_chars {
                            chunks.push(std::mem::take(&mut buf));
                        }
                        buf.push(ch);
                    }
                    piece = buf;
                }
            }
        }
        if !piece.is_empty() {
            chunks.push(piece);
        }
    }

    if !current.is_empty() {
        chunks.push(current);
    }
    chunks
}

pub async fn news_translate_text(
    text: String,
    target_lang: String,
    source_lang: Option<String>,
) -> Result<TranslateResponse, String> {
    let tl = validate_lang_tag(&target_lang)?;
    if text.trim().is_empty() {
        return Ok(TranslateResponse {
            translated_text: String::new(),
            detected_source_lang: source_lang,
            target_lang: tl,
            provider: "none".to_string(),
        });
    }

    let sl = match source_lang.as_deref() {
        Some(raw) if !raw.trim().is_empty() => validate_lang_tag(raw)?,
        _ => "auto".to_string(),
    };

    crate::tls::initialize();
    let client = reqwest::Client::builder()
        .use_rustls_tls()
        .timeout(Duration::from_secs(12))
        .user_agent("ORCA-Enterprise/2.0")
        .build()
        .map_err(|e| e.to_string())?;

    let g_chunks = chunk_text_for_translation(&text, 1400);
    let mut g_parts: Vec<String> = Vec::with_capacity(g_chunks.len());
    let mut detected_source: Option<String> = None;
    let mut google_ok = !g_chunks.is_empty();

    for chunk in g_chunks {
        let query_url = Url::parse_with_params(
            "https://translate.googleapis.com/translate_a/single",
            &[
                ("client", "gtx"),
                ("sl", sl.as_str()),
                ("tl", tl.as_str()),
                ("dt", "t"),
            ],
        )
        .map_err(|e| e.to_string())?;
        let encoded_body = form_urlencoded::Serializer::new(String::new())
            .append_pair("q", &chunk)
            .finish();

        let resp = client
            .post(query_url)
            .header(
                CONTENT_TYPE,
                "application/x-www-form-urlencoded;charset=utf-8",
            )
            .body(encoded_body)
            .send()
            .await;

        let Ok(response) = resp else {
            google_ok = false;
            break;
        };
        if !response.status().is_success() {
            google_ok = false;
            break;
        }
        let Ok(json) = response.json::<serde_json::Value>().await else {
            google_ok = false;
            break;
        };

        if detected_source.is_none() {
            detected_source = json.get(2).and_then(|v| v.as_str()).map(str::to_string);
        }

        let Some(segments) = json.get(0).and_then(|v| v.as_array()) else {
            google_ok = false;
            break;
        };
        let mut out = String::new();
        for seg in segments {
            if let Some(piece) = seg.get(0).and_then(|v| v.as_str()) {
                out.push_str(piece);
            }
        }
        g_parts.push(out);
    }

    if google_ok {
        return Ok(TranslateResponse {
            translated_text: g_parts.join("\n\n"),
            detected_source_lang: detected_source,
            target_lang: tl,
            provider: "google-gtx".to_string(),
        });
    }

    let mm_sl = if sl.eq_ignore_ascii_case("auto") {
        "en".to_string()
    } else {
        sl
    };
    let mm_chunks = chunk_text_for_translation(&text, 450);
    let mut mm_parts: Vec<String> = Vec::with_capacity(mm_chunks.len());
    let langpair = format!("{mm_sl}|{tl}");

    for chunk in mm_chunks {
        let query_url = Url::parse_with_params(
            "https://api.mymemory.translated.net/get",
            &[("q", chunk.as_str()), ("langpair", langpair.as_str())],
        )
        .map_err(|e| e.to_string())?;
        let response = client
            .get(query_url)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if !response.status().is_success() {
            return Err(format!(
                "Translation unavailable (HTTP {})",
                response.status()
            ));
        }
        let json: serde_json::Value = response.json().await.map_err(|e| e.to_string())?;
        let status_code = json["responseStatus"].as_i64().unwrap_or(500);
        if status_code != 200 {
            let details = json["responseDetails"]
                .as_str()
                .unwrap_or("Translation provider error");
            return Err(details.to_string());
        }
        let piece = json["responseData"]["translatedText"]
            .as_str()
            .ok_or_else(|| "Unexpected translation response".to_string())?;
        mm_parts.push(piece.to_string());
    }

    Ok(TranslateResponse {
        translated_text: mm_parts.join("\n\n"),
        detected_source_lang: detected_source.or(Some(mm_sl)),
        target_lang: tl,
        provider: "mymemory".to_string(),
    })
}

fn is_restricted_ipv4(v4: Ipv4Addr) -> bool {
    let [a, b, ..] = v4.octets();
    let is_cgnat = a == 100 && (64..=127).contains(&b);
    v4.is_loopback()
        || v4.is_private()
        || v4.is_link_local()
        || v4.is_broadcast()
        || v4.is_unspecified()
        || v4.is_multicast()
        || is_cgnat
}

pub fn is_restricted_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_restricted_ipv4(v4),
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_restricted_ipv4(mapped);
            }
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (v6.segments()[0] & 0xfe00) == 0xfc00
                || (v6.segments()[0] & 0xffc0) == 0xfe80
        }
    }
}

pub fn validate_safe_host(raw_host: &str) -> Result<String, String> {
    let host = raw_host
        .trim()
        .trim_matches(|c| c == '[' || c == ']')
        .trim_end_matches('.')
        .to_ascii_lowercase();
    if host.is_empty() {
        return Err("Article URL host is empty".to_string());
    }
    if host == "localhost"
        || host == "ip6-localhost"
        || host.ends_with(".localhost")
        || host.ends_with(".local")
        || host.ends_with(".internal")
    {
        return Err("Internal or loopback hosts are not allowed".to_string());
    }
    if let Ok(ip) = host.parse::<IpAddr>() {
        if is_restricted_ip(ip) {
            return Err("Restricted IP addresses are not allowed".to_string());
        }
        return Ok(host);
    }
    if !host.contains('.') {
        return Err("Single-label hosts are not allowed".to_string());
    }
    Ok(host)
}

async fn validate_safe_url(raw_url: &str) -> Result<Url, String> {
    let parsed = Url::parse(raw_url.trim()).map_err(|e| format!("Invalid article URL: {e}"))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err("Only http and https article URLs are supported".to_string());
    }
    let host = validate_safe_host(parsed.host_str().unwrap_or(""))?;
    let port = parsed
        .port_or_known_default()
        .ok_or_else(|| "Missing port".to_string())?;
    let addrs = tokio::net::lookup_host((host.as_str(), port))
        .await
        .map_err(|e| format!("Failed to resolve article host: {e}"))?;
    let mut resolved = false;
    for addr in addrs {
        resolved = true;
        if is_restricted_ip(addr.ip()) {
            return Err("Target host resolves to a restricted network address".to_string());
        }
    }
    if !resolved {
        return Err("Target host resolved to no addresses".to_string());
    }
    Ok(parsed)
}

pub fn detect_bot_challenge(html: &str) -> bool {
    let sample_end = html
        .char_indices()
        .nth(24_000)
        .map(|(idx, _)| idx)
        .unwrap_or(html.len());
    let lower = html[..sample_end].to_ascii_lowercase();
    [
        "cf-challenge",
        "challenge-platform",
        "g-recaptcha",
        "h-captcha",
        "cf-turnstile",
        "verify you are human",
        "attention required! | cloudflare",
        "just a moment...",
        "access denied",
        "enable javascript and cookies to continue",
    ]
    .iter()
    .any(|marker| lower.contains(marker))
}

fn find_ascii_ci(haystack: &str, needle: &str) -> Option<usize> {
    let lower = haystack.to_ascii_lowercase();
    lower.find(needle)
}

fn strip_tag_containers(html: &str, tag: &str) -> String {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let mut out = String::with_capacity(html.len());
    let mut rest = html;

    while let Some(start) = find_ascii_ci(rest, &open) {
        out.push_str(&rest[..start]);
        let after_open = &rest[start + open.len()..];
        let next_char = after_open.chars().next();
        if !matches!(next_char, Some('>' | ' ' | '\t' | '\n' | '\r' | '/')) {
            out.push_str(&rest[start..start + open.len()]);
            rest = after_open;
            continue;
        }
        if let Some(end) = find_ascii_ci(after_open, &close) {
            rest = &after_open[end + close.len()..];
        } else {
            rest = "";
            break;
        }
    }
    out.push_str(rest);
    out
}

fn extract_meta_tag_content(html: &str, keys: &[&str]) -> Option<String> {
    let mut rest = html;
    while let Some(start) = find_ascii_ci(rest, "<meta") {
        let after = &rest[start..];
        let Some(end) = after.find('>') else {
            break;
        };
        let tag = &after[..=end];
        let lower_tag = tag.to_ascii_lowercase();
        let matched = keys.iter().any(|k| {
            lower_tag.contains(&format!("name=\"{k}\""))
                || lower_tag.contains(&format!("name='{k}'"))
                || lower_tag.contains(&format!("property=\"{k}\""))
                || lower_tag.contains(&format!("property='{k}'"))
        });
        if matched {
            if let Some(val) = extract_attr(tag, "content") {
                let decoded = decode_basic_entities(&val).trim().to_string();
                if !decoded.is_empty() {
                    return Some(decoded);
                }
            }
        }
        rest = &after[end + 1..];
    }
    None
}

fn extract_attr(tag: &str, attr: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    for quote in ['"', '\''] {
        let pat = format!("{attr}={quote}");
        if let Some(idx) = lower.find(&pat) {
            let start = idx + pat.len();
            if let Some(end) = tag[start..].find(quote) {
                return Some(tag[start..start + end].to_string());
            }
        }
    }
    None
}

fn extract_inner_container<'a>(html: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let start = find_ascii_ci(html, &open)?;
    let gt = html[start..].find('>')? + start + 1;
    let end = find_ascii_ci(&html[gt..], &close)? + gt;
    Some(&html[gt..end])
}

fn strip_inline_tags(fragment: &str) -> String {
    let mut out = String::with_capacity(fragment.len());
    let mut in_tag = false;
    for ch in fragment.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => {
                in_tag = false;
                out.push(' ');
            }
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    decode_basic_entities(&out)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn decode_basic_entities(raw: &str) -> String {
    let replaced = raw
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&#8217;", "’")
        .replace("&#8216;", "‘")
        .replace("&#8220;", "“")
        .replace("&#8221;", "”")
        .replace("&#8211;", "–")
        .replace("&#8212;", "—")
        .replace("&#8230;", "…")
        .replace("&rsquo;", "’")
        .replace("&lsquo;", "‘")
        .replace("&rdquo;", "”")
        .replace("&ldquo;", "“")
        .replace("&ndash;", "–")
        .replace("&mdash;", "—")
        .replace("&hellip;", "…");

    let mut out = String::with_capacity(replaced.len());
    let mut rest = replaced.as_str();
    while let Some(idx) = rest.find("&#") {
        out.push_str(&rest[..idx]);
        let after = &rest[idx + 2..];
        if let Some(semi) = after.find(';') {
            let code = &after[..semi];
            if code.len() <= 8 {
                let parsed =
                    if let Some(hex) = code.strip_prefix('x').or_else(|| code.strip_prefix('X')) {
                        u32::from_str_radix(hex, 16).ok()
                    } else {
                        code.parse::<u32>().ok()
                    };
                if let Some(ch) = parsed.and_then(char::from_u32) {
                    out.push(ch);
                    rest = &after[semi + 1..];
                    continue;
                }
            }
        }
        out.push_str("&#");
        rest = after;
    }
    out.push_str(rest);
    out
}

fn extract_blocks(html_slice: &str) -> Vec<String> {
    let mut blocks: Vec<String> = Vec::new();
    let lower = html_slice.to_ascii_lowercase();
    let tags = ["p", "h1", "h2", "h3", "h4", "li", "blockquote"];
    let mut pos = 0usize;

    while pos < lower.len() {
        let Some(rel_lt) = lower[pos..].find('<') else {
            break;
        };
        let lt = pos + rel_lt;
        let after_lt = &lower[lt + 1..];
        let matched = tags.iter().find(|&&tag| {
            after_lt.starts_with(tag)
                && matches!(
                    after_lt[tag.len()..].chars().next(),
                    Some('>' | ' ' | '\t' | '\n' | '\r')
                )
        });
        let Some(&tag) = matched else {
            pos = lt + 1;
            continue;
        };
        let Some(rel_gt) = html_slice[lt..].find('>') else {
            break;
        };
        let content_start = lt + rel_gt + 1;
        let close = format!("</{tag}>");
        let Some(rel_end) = lower[content_start..].find(&close) else {
            pos = content_start;
            continue;
        };
        let content_end = content_start + rel_end;
        let text = strip_inline_tags(&html_slice[content_start..content_end]);
        let min_len = if tag.starts_with('h') { 12 } else { 25 };
        let lower_text = text.to_ascii_lowercase();
        let boilerplate = lower_text.contains("all rights reserved")
            || lower_text.contains("cookie policy")
            || lower_text.contains("privacy policy")
            || lower_text.contains("subscribe to our newsletter")
            || lower_text.contains("terms of use")
            || lower_text.contains("sign up for free");
        if text.chars().count() >= min_len
            && !boilerplate
            && blocks.last().is_none_or(|prev| prev != &text)
        {
            blocks.push(text);
        }
        pos = content_end + close.len();
    }
    blocks
}

pub fn extract_readable_article(html: &str) -> (Option<String>, Option<String>, Option<String>) {
    let title = extract_meta_tag_content(html, &["og:title", "twitter:title"])
        .or_else(|| extract_inner_container(html, "title").map(strip_inline_tags))
        .filter(|t| !t.is_empty());
    let description =
        extract_meta_tag_content(html, &["og:description", "description", "twitter:description"]);

    let mut cleaned = html.to_string();
    for tag in [
        "script", "style", "noscript", "svg", "nav", "header", "footer", "aside", "iframe",
        "form", "template",
    ] {
        cleaned = strip_tag_containers(&cleaned, tag);
    }

    let article_blocks = extract_inner_container(&cleaned, "article")
        .map(extract_blocks)
        .unwrap_or_default();
    let article_len: usize = article_blocks.iter().map(|b| b.len()).sum();

    let blocks = if article_len >= 200 {
        article_blocks
    } else {
        let main_blocks = extract_inner_container(&cleaned, "main")
            .map(extract_blocks)
            .unwrap_or_default();
        let main_len: usize = main_blocks.iter().map(|b| b.len()).sum();
        if main_len >= 200 {
            main_blocks
        } else {
            extract_blocks(&cleaned)
        }
    };

    let content = (!blocks.is_empty()).then(|| blocks.join("\n\n"));
    (title, description, content)
}

async fn resolve_redirect_url(
    current_url: &Url,
    response: &reqwest::Response,
) -> Result<Option<Url>, String> {
    if !matches!(
        response.status(),
        StatusCode::MOVED_PERMANENTLY
            | StatusCode::FOUND
            | StatusCode::SEE_OTHER
            | StatusCode::TEMPORARY_REDIRECT
            | StatusCode::PERMANENT_REDIRECT
    ) {
        return Ok(None);
    }
    let loc = response
        .headers()
        .get(LOCATION)
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| "Redirect missing Location header".to_string())?;
    let next = current_url
        .join(loc)
        .map_err(|e| format!("Invalid redirect target: {e}"))?;
    Ok(Some(validate_safe_url(next.as_str()).await?))
}

pub async fn news_fetch_article(url: String) -> Result<FetchedArticle, String> {
    let mut current_url = validate_safe_url(&url).await?;
    crate::tls::initialize();
    let client = reqwest::Client::builder()
        .use_rustls_tls()
        .timeout(Duration::from_secs(12))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("ORCA-Enterprise/2.0 (ArticleReader)")
        .build()
        .map_err(|e| e.to_string())?;

    for _hop in 0..=MAX_REDIRECTS {
        let mut response = client
            .get(current_url.clone())
            .header(
                ACCEPT,
                "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
            )
            .header(ACCEPT_LANGUAGE, "en-US,en;q=0.9,id;q=0.8")
            .send()
            .await
            .map_err(|e| format!("Failed to reach article source: {e}"))?;

        if let Some(next) = resolve_redirect_url(&current_url, &response).await? {
            current_url = next;
            continue;
        }
        let status = response.status();

        if matches!(
            status,
            StatusCode::UNAUTHORIZED
                | StatusCode::PAYMENT_REQUIRED
                | StatusCode::FORBIDDEN
                | StatusCode::TOO_MANY_REQUESTS
                | StatusCode::UNAVAILABLE_FOR_LEGAL_REASONS
                | StatusCode::SERVICE_UNAVAILABLE
        ) {
            return Ok(FetchedArticle {
                ok: false,
                blocked: true,
                reason: Some(format!(
                    "Publisher restricts automated access (HTTP {}). Open the original article in your browser.",
                    status.as_u16()
                )),
                title: None,
                content: None,
                description: None,
            });
        }

        if !status.is_success() {
            return Ok(FetchedArticle {
                ok: false,
                blocked: false,
                reason: Some(format!("Source returned HTTP {}", status.as_u16())),
                title: None,
                content: None,
                description: None,
            });
        }

        let mut bytes: Vec<u8> = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
            if bytes.len().saturating_add(chunk.len()) > MAX_ARTICLE_BYTES {
                let remaining = MAX_ARTICLE_BYTES - bytes.len();
                bytes.extend_from_slice(&chunk[..remaining]);
                break;
            }
            bytes.extend_from_slice(&chunk);
        }
        let html = String::from_utf8_lossy(&bytes).into_owned();

        if detect_bot_challenge(&html) {
            return Ok(FetchedArticle {
                ok: false,
                blocked: true,
                reason: Some(
                    "Publisher requires interactive browser verification. Open the original article link to read."
                        .to_string(),
                ),
                title: None,
                content: None,
                description: None,
            });
        }

        let (title, description, content) = extract_readable_article(&html);
        let ok = content.as_deref().is_some_and(|c| c.len() >= 120);
        return Ok(FetchedArticle {
            ok,
            blocked: false,
            reason: (!ok)
                .then(|| "Publisher only exposes a short preview without full article body.".to_string()),
            title,
            content,
            description,
        });
    }

    Ok(FetchedArticle {
        ok: false,
        blocked: false,
        reason: Some("Too many redirects while loading article".to_string()),
        title: None,
        content: None,
        description: None,
    })
}

pub async fn fetch_image_bytes(raw_url: &str) -> Result<Vec<u8>, String> {
    let mut current_url = validate_safe_url(raw_url).await?;
    let client = IMAGE_HTTP_CLIENT.as_ref().map_err(Clone::clone)?;

    for _hop in 0..=MAX_REDIRECTS {
        let mut response = client
            .get(current_url.clone())
            .header(
                ACCEPT,
                "image/webp,image/png,image/jpeg,image/gif,*/*;q=0.8",
            )
            .send()
            .await
            .map_err(|e| format!("Failed to reach image source: {e}"))?;

        if let Some(next_url) = resolve_redirect_url(&current_url, &response).await? {
            current_url = next_url;
            continue;
        }

        let status = response.status();
        if !status.is_success() {
            return Err(format!("Image source returned HTTP {}", status.as_u16()));
        }

        if let Some(len) = response.content_length() {
            if len > MAX_IMAGE_BYTES as u64 {
                return Err(format!("Image exceeds {MAX_IMAGE_BYTES} byte limit"));
            }
        }

        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
            if bytes.len().saturating_add(chunk.len()) > MAX_IMAGE_BYTES {
                return Err(format!("Image exceeds {MAX_IMAGE_BYTES} byte limit"));
            }
            bytes.extend_from_slice(&chunk);
        }
        if bytes.is_empty() {
            return Err("Image response body was empty".to_string());
        }
        return Ok(bytes);
    }

    Err("Too many redirects while loading image".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn country_to_language_maps_supported_regions_and_defaults_to_english() {
        assert_eq!(country_to_language("id").0, "id");
        assert_eq!(country_to_language("JP").0, "ja");
        assert_eq!(country_to_language("TW").0, "zh-TW");
        assert_eq!(country_to_language("BR").0, "pt");
        assert_eq!(country_to_language("US").0, "en");
        assert_eq!(country_to_language("XX").0, "en");
    }

    #[test]
    fn validate_safe_host_rejects_local_and_private_targets() {
        for bad in [
            "",
            "localhost",
            "127.0.0.1",
            "10.0.0.5",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "[::1]",
            "service.internal",
            "intranet",
        ] {
            assert!(validate_safe_host(bad).is_err(), "expected reject for {bad}");
        }
        assert!(validate_safe_host("www.fxstreet.com").is_ok());
        assert!(validate_safe_host("93.184.216.34").is_ok());
    }

    #[test]
    fn chunk_text_preserves_paragraphs_and_multibyte_utf8() {
        let para_a = "First paragraph about EUR/USD and gold rally across European sessions.";
        let para_b = "Second paragraph with Unicode: Indonesia — Rupiah menguat tajam terhadap Dolar AS seiring masuknya aliran modal asing ke pasar obligasi.";
        let combined = format!("{para_a}\n\n{para_b}");
        let chunks = chunk_text_for_translation(&combined, 140);
        assert_eq!(chunks.len(), 2);
        assert_eq!(chunks[0], para_a);
        assert_eq!(chunks[1], para_b);

        let long_unicode = "Halo Dunia — ".repeat(40);
        let split = chunk_text_for_translation(&long_unicode, 150);
        assert!(split.len() > 2);
        assert!(split.iter().all(|s| s.chars().count() <= 150));
    }

    #[test]
    fn detect_bot_challenge_flags_verification_gates() {
        assert!(detect_bot_challenge(
            "<html><title>Just a moment...</title><div class='cf-challenge'></div></html>"
        ));
        assert!(detect_bot_challenge("<div class='g-recaptcha'></div>"));
        assert!(!detect_bot_challenge(
            "<html><body><article><p>Gold prices climbed on Friday after soft US payrolls.</p></article></body></html>"
        ));
    }

    #[test]
    fn extract_readable_article_isolates_article_and_decodes_entities() {
        let html = r#"
        <html>
          <head>
            <title>USD/JPY Outlook | Wire</title>
            <meta property="og:title" content="USD/JPY Weekly Outlook" />
            <meta name="description" content="Dollar yen consolidates near highs." />
          </head>
          <body>
            <nav><a href="/">Home Menu Navigation Item Here</a></nav>
            <article>
              <h1>USD/JPY&#8217;s rally cools near 161.46</h1>
              <p>USD/JPY drifted lower on Friday after US labor data showed slower payroll growth across major sectors.</p>
              <p>Support stands near 158.65 while resistance remains capped around the recent intervention threshold at 162.00.</p>
              <p>Subscribe to our newsletter for daily alerts!</p>
            </article>
            <footer><p>Copyright Example Corp All Rights Reserved.</p></footer>
          </body>
        </html>"#;

        let (title, desc, content) = extract_readable_article(html);
        assert_eq!(title.as_deref(), Some("USD/JPY Weekly Outlook"));
        assert_eq!(desc.as_deref(), Some("Dollar yen consolidates near highs."));
        let body = content.expect("expected article body");
        assert!(body.contains("USD/JPY’s rally cools near 161.46"));
        assert!(body.contains("Support stands near 158.65"));
        assert!(!body.contains("Home Menu Navigation"));
        assert!(!body.contains("Subscribe to our newsletter"));
        assert!(!body.contains("All Rights Reserved"));
    }

    #[tokio::test]
    async fn fetch_image_bytes_rejects_local_and_non_http_urls() {
        for bad in [
            "",
            "file:///etc/passwd",
            "ftp://example.com/a.png",
            "http://127.0.0.1/a.png",
            "http://localhost/a.png",
            "https://169.254.169.254/latest/a.png",
            "http://192.168.1.10/a.png",
            "https://service.internal/a.png",
        ] {
            let err = fetch_image_bytes(bad)
                .await
                .expect_err("expected unsafe or non-http url rejection");
            assert!(!err.is_empty());
        }
    }
}
