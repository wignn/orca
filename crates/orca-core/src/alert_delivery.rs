use std::time::Duration;

use serde::{Deserialize, Serialize};
use url::Url;

use crate::auth::shared_http_client;
use crate::db::Database;

/// Key in SQLite `chart_settings` storing alert delivery preferences and webhooks.
pub const ALERT_DELIVERY_KEY: &str = "orca_alert_delivery_v1";

const DISCORD_WEBHOOK_HOSTS: &[&str] = &[
    "discord.com",
    "discordapp.com",
    "ptb.discord.com",
    "canary.discord.com",
];

/// Persistent configuration for Alert Engine Pro delivery channels.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AlertDeliveryConfig {
    pub desktop_toast: bool,
    pub audio_chime: bool,
    pub discord_webhook_url: String,
    pub telegram_bot_token: String,
    pub telegram_chat_id: String,
    pub background_keep_alive: bool,
}

impl Default for AlertDeliveryConfig {
    fn default() -> Self {
        Self {
            desktop_toast: true,
            audio_chime: true,
            discord_webhook_url: String::new(),
            telegram_bot_token: String::new(),
            telegram_chat_id: String::new(),
            background_keep_alive: true,
        }
    }
}

impl AlertDeliveryConfig {
    /// Loads [`AlertDeliveryConfig`] from `chart_settings`, returning defaults if unset or invalid.
    pub fn load_from_db(db: &Database) -> Self {
        db.get_setting(ALERT_DELIVERY_KEY)
            .ok()
            .flatten()
            .and_then(|raw| serde_json::from_str::<Self>(&raw).ok())
            .unwrap_or_default()
    }

    /// Saves this [`AlertDeliveryConfig`] into `chart_settings`.
    pub fn save_to_db(&self, db: &Database) -> Result<(), String> {
        let json = serde_json::to_string(self)
            .map_err(|e| format!("Failed to serialize alert delivery config: {e}"))?;
        db.set_setting(ALERT_DELIVERY_KEY, &json)
    }

    /// Returns `true` when either Discord or Telegram delivery is filled in.
    pub fn has_remote_channels(&self) -> bool {
        !self.discord_webhook_url.trim().is_empty()
            || !self.telegram_bot_token.trim().is_empty()
            || !self.telegram_chat_id.trim().is_empty()
    }
}

/// Structured notification payload sent across local and remote alert channels.
#[derive(Debug, Clone, PartialEq)]
pub struct AlertNotificationPayload {
    pub title: String,
    pub symbol: String,
    pub direction_label: String,
    pub target_desc: String,
    pub triggered_price: f64,
    pub note: Option<String>,
    pub timestamp_iso: String,
}

/// Result report produced after dispatching a triggered alert across enabled channels.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AlertDeliveryReport {
    pub toast_attempted: bool,
    pub audio_attempted: bool,
    pub discord_result: Option<Result<(), String>>,
    pub telegram_result: Option<Result<(), String>>,
}

impl AlertDeliveryReport {
    /// Summarizes local and remote channel outcomes as `(message, all_ok)`.
    pub fn summary(&self) -> (String, bool) {
        let mut parts = Vec::new();
        let mut ok = true;

        if self.audio_attempted {
            parts.push("Chime played".to_string());
        }
        if self.toast_attempted {
            parts.push("Toast sent".to_string());
        }
        if let Some(res) = &self.discord_result {
            match res {
                Ok(()) => parts.push("Discord OK".to_string()),
                Err(err) => {
                    ok = false;
                    parts.push(format!("Discord err: {err}"));
                }
            }
        }
        if let Some(res) = &self.telegram_result {
            match res {
                Ok(()) => parts.push("Telegram OK".to_string()),
                Err(err) => {
                    ok = false;
                    parts.push(format!("Telegram err: {err}"));
                }
            }
        }

        if parts.is_empty() {
            ("No alert delivery channels enabled.".to_string(), false)
        } else {
            (parts.join(" · "), ok)
        }
    }
}

/// Validates that `raw` is a safe HTTPS Discord webhook URL without embedded credentials.
pub fn validate_discord_webhook_url(raw: &str) -> Result<Url, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Discord webhook URL cannot be empty.".into());
    }
    let parsed = Url::parse(trimmed).map_err(|e| format!("Invalid Discord webhook URL: {e}"))?;
    if !parsed.scheme().eq_ignore_ascii_case("https") {
        return Err("Discord webhook URL must use HTTPS.".into());
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("Discord webhook URL must not contain embedded credentials.".into());
    }
    let host = parsed
        .host_str()
        .map(|h| h.to_ascii_lowercase())
        .unwrap_or_default();
    if !DISCORD_WEBHOOK_HOSTS.contains(&host.as_str()) {
        return Err("Discord webhook URL host must be discord.com or discordapp.com.".into());
    }
    let rest = parsed
        .path()
        .strip_prefix("/api/webhooks/")
        .ok_or_else(|| "Discord webhook path must start with /api/webhooks/.".to_string())?;
    let mut segments = rest.split('/').filter(|s| !s.is_empty());
    let webhook_id = segments.next().unwrap_or("");
    let webhook_token = segments.next().unwrap_or("");
    if webhook_id.is_empty()
        || !webhook_id.bytes().all(|b| b.is_ascii_digit())
        || webhook_token.is_empty()
    {
        return Err("Discord webhook URL must include numeric id and token.".into());
    }
    Ok(parsed)
}

/// Validates Telegram bot token and chat ID before calling the Telegram Bot API.
pub fn validate_telegram_config(token: &str, chat_id: &str) -> Result<(String, String), String> {
    let clean_token = token.trim();
    let clean_chat = chat_id.trim();
    if clean_token.is_empty() {
        return Err("Telegram bot token cannot be empty.".into());
    }
    if clean_chat.is_empty() {
        return Err("Telegram chat ID cannot be empty.".into());
    }
    if clean_token.chars().any(|c| {
        c.is_whitespace() || c.is_control() || matches!(c, '/' | '?' | '#' | '@' | '\\')
    }) {
        return Err("Telegram bot token contains invalid URL characters.".into());
    }
    let Some((bot_id, secret)) = clean_token.split_once(':') else {
        return Err("Telegram bot token must use <bot_id>:<secret> format.".into());
    };
    if bot_id.is_empty() || !bot_id.bytes().all(|b| b.is_ascii_digit()) || secret.is_empty() {
        return Err("Telegram bot token prefix before ':' must be digits.".into());
    }
    if clean_chat
        .chars()
        .any(|c| c.is_whitespace() || c.is_control())
    {
        return Err("Telegram chat ID cannot contain whitespace or control characters.".into());
    }
    Ok((clean_token.to_string(), clean_chat.to_string()))
}

/// Escapes special XML characters for safe insertion inside Windows Toast XML templates.
pub fn escape_xml_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 8);
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if c.is_control() && !matches!(c, '\n' | '\r' | '\t') => {}
            c => out.push(c),
        }
    }
    out
}

fn escape_ps_single_quoted(raw: &str) -> String {
    raw.replace('\'', "''")
}

/// Builds a self-contained PowerShell WinRT toast notification command.
pub fn build_windows_toast_script(title: &str, body: &str) -> String {
    let safe_title = escape_xml_text(title).replace(['\r', '\n'], " ");
    let safe_body = escape_xml_text(body).replace(['\r', '\n'], " ");
    let xml = format!(
        "<toast><visual><binding template=\"ToastText02\"><text id=\"1\">{safe_title}</text><text id=\"2\">{safe_body}</text></binding></visual></toast>"
    );
    let ps_xml = escape_ps_single_quoted(&xml);
    format!(
        "[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] | Out-Null; \
         [Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom.XmlDocument, ContentType = WindowsRuntime] | Out-Null; \
         $doc = New-Object Windows.Data.Xml.Dom.XmlDocument; \
         $doc.LoadXml('{ps_xml}'); \
         $toast = [Windows.UI.Notifications.ToastNotification]::new($doc); \
         [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('ORCA Enterprise').Show($toast)"
    )
}

/// Synthesizes a gentle two-tone 16-bit mono 22,050 Hz PCM WAV alert chime in memory.
pub fn synthesize_chime_wav(volume: f32) -> Vec<u8> {
    const SAMPLE_RATE: u32 = 22_050;
    const NUM_CHANNELS: u16 = 1;
    const BITS_PER_SAMPLE: u16 = 16;
    const NOTE_SAMPLES: usize = 2_646; // ~120ms per note -> ~240ms total
    let total_samples = NOTE_SAMPLES * 2;
    let data_bytes = (total_samples * 2) as u32;
    let gain = volume.clamp(0.0, 1.0);

    let mut wav = Vec::with_capacity(44 + data_bytes as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&NUM_CHANNELS.to_le_bytes());
    wav.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    let byte_rate = SAMPLE_RATE * u32::from(NUM_CHANNELS) * u32::from(BITS_PER_SAMPLE) / 8;
    wav.extend_from_slice(&byte_rate.to_le_bytes());
    let block_align = NUM_CHANNELS * BITS_PER_SAMPLE / 8;
    wav.extend_from_slice(&block_align.to_le_bytes());
    wav.extend_from_slice(&BITS_PER_SAMPLE.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());

    for idx in 0..total_samples {
        let (freq, local_idx) = if idx < NOTE_SAMPLES {
            (880.0_f32, idx)
        } else {
            (1318.5_f32, idx - NOTE_SAMPLES)
        };
        let t_note = local_idx as f32 / SAMPLE_RATE as f32;
        let phase = 2.0 * std::f32::consts::PI * freq * t_note;
        let attack = (local_idx as f32 / 140.0).min(1.0);
        let decay = (-t_note * 14.0).exp();
        let tail = ((NOTE_SAMPLES - 1 - local_idx) as f32 / 180.0).clamp(0.0, 1.0);
        let amp = attack * decay * tail * gain * 0.42;
        let sample = (phase.sin() * amp * f32::from(i16::MAX))
            .clamp(f32::from(i16::MIN), f32::from(i16::MAX)) as i16;
        wav.extend_from_slice(&sample.to_le_bytes());
    }

    wav
}

/// Plays the alert chime without blocking the UI thread (no-op in tests and non-Windows hosts).
pub fn play_alert_chime(volume: f32) {
    if cfg!(test) || volume <= 0.0 || !volume.is_finite() {
        return;
    }

    #[cfg(all(target_os = "windows", not(test)))]
    {
        let wav = synthesize_chime_wav(volume);
        let _ = std::thread::Builder::new()
            .name("orca-alert-chime".to_string())
            .spawn(move || {
                #[link(name = "winmm")]
                extern "system" {
                    fn PlaySoundA(
                        psz_sound: *const u8,
                        hmod: *mut std::ffi::c_void,
                        fdw_sound: u32,
                    ) -> i32;
                }
                const SND_NODEFAULT: u32 = 0x0002;
                const SND_MEMORY: u32 = 0x0004;
                // SAFETY: `wav` stays alive on this thread for the synchronous `PlaySoundA` call.
                unsafe {
                    PlaySoundA(wav.as_ptr(), std::ptr::null_mut(), SND_MEMORY | SND_NODEFAULT);
                }
            });
    }
}

/// Sends a native OS desktop toast notification asynchronously (no-op in tests).
pub fn send_desktop_toast(title: &str, body: &str) {
    let _ = (title, body);
    if cfg!(test) {
        return;
    }

    #[cfg(all(target_os = "windows", not(test)))]
    {
        use std::os::windows::process::CommandExt;

        let script = build_windows_toast_script(title, body);
        let _ = std::thread::Builder::new()
            .name("orca-win-toast".to_string())
            .spawn(move || {
                const CREATE_NO_WINDOW: u32 = 0x0800_0000;
                let _ = std::process::Command::new("powershell.exe")
                    .args([
                        "-NoProfile",
                        "-NonInteractive",
                        "-WindowStyle",
                        "Hidden",
                        "-Command",
                        &script,
                    ])
                    .creation_flags(CREATE_NO_WINDOW)
                    .spawn();
            });
    }

    #[cfg(all(target_os = "linux", not(test)))]
    {
        let title_owned = title.to_string();
        let body_owned = body.to_string();
        let _ = std::process::Command::new("notify-send")
            .arg("--app-name=ORCA Enterprise")
            .arg(&title_owned)
            .arg(&body_owned)
            .spawn();
    }

    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        // No desktop toast backend available on this target.
    }
}

/// Dispatches an alert payload across configured local (chime/toast) and remote (Discord/Telegram) channels.
pub async fn deliver_alert(
    cfg: &AlertDeliveryConfig,
    volume: f32,
    payload: &AlertNotificationPayload,
) -> AlertDeliveryReport {
    let mut report = AlertDeliveryReport::default();

    let body_line = match &payload.note {
        Some(n) if !n.trim().is_empty() => format!(
            "{} {} {} (Last: {:.4}) · {}",
            payload.symbol,
            payload.direction_label,
            payload.target_desc,
            payload.triggered_price,
            n.trim()
        ),
        _ => format!(
            "{} {} {} (Last: {:.4})",
            payload.symbol, payload.direction_label, payload.target_desc, payload.triggered_price
        ),
    };

    if cfg.audio_chime {
        report.audio_attempted = true;
        play_alert_chime(volume);
    }

    if cfg.desktop_toast {
        report.toast_attempted = true;
        send_desktop_toast(&payload.title, &body_line);
    }

    let discord_raw = cfg.discord_webhook_url.trim();
    if !discord_raw.is_empty() {
        report.discord_result = Some(send_discord_alert(discord_raw, payload).await);
    }

    let tg_token = cfg.telegram_bot_token.trim();
    let tg_chat = cfg.telegram_chat_id.trim();
    if !tg_token.is_empty() || !tg_chat.is_empty() {
        report.telegram_result = Some(send_telegram_alert(tg_token, tg_chat, payload).await);
    }

    report
}

async fn send_discord_alert(raw_url: &str, payload: &AlertNotificationPayload) -> Result<(), String> {
    let url = validate_discord_webhook_url(raw_url)?;
    if cfg!(test) {
        return Err("Network dispatch disabled in unit tests.".into());
    }
    let client = shared_http_client()?;
    let mut fields = vec![
        serde_json::json!({ "name": "Instrument", "value": payload.symbol, "inline": true }),
        serde_json::json!({ "name": "Condition", "value": format!("{} {}", payload.direction_label, payload.target_desc), "inline": true }),
        serde_json::json!({ "name": "Triggered Price", "value": format!("{:.4}", payload.triggered_price), "inline": true }),
    ];
    if let Some(note) = payload.note.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        fields.push(serde_json::json!({ "name": "Note", "value": note, "inline": false }));
    }
    let body = serde_json::json!({
        "username": "ORCA Enterprise",
        "embeds": [{
            "title": payload.title,
            "color": 16752178u32,
            "fields": fields,
            "timestamp": payload.timestamp_iso,
            "footer": { "text": "ORCA Enterprise Alert Engine" }
        }]
    });
    let resp = client
        .post(url)
        .timeout(Duration::from_secs(8))
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("Request failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status().as_u16()));
    }
    Ok(())
}

async fn send_telegram_alert(
    token: &str,
    chat_id: &str,
    payload: &AlertNotificationPayload,
) -> Result<(), String> {
    let (clean_token, clean_chat) = validate_telegram_config(token, chat_id)?;
    if cfg!(test) {
        return Err("Network dispatch disabled in unit tests.".into());
    }
    let client = shared_http_client()?;
    let endpoint = format!("https://api.telegram.org/bot{clean_token}/sendMessage");
    let mut lines = vec![
        format!("🔔 {}", payload.title),
        format!(
            "{} · {} {} (Last: {:.4})",
            payload.symbol, payload.direction_label, payload.target_desc, payload.triggered_price
        ),
    ];
    if let Some(note) = payload.note.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        lines.push(format!("Note: {note}"));
    }
    lines.push(payload.timestamp_iso.clone());

    let resp = client
        .post(&endpoint)
        .timeout(Duration::from_secs(8))
        .json(&serde_json::json!({
            "chat_id": clean_chat,
            "text": lines.join("\n"),
            "disable_web_page_preview": true
        }))
        .send()
        .await
        .map_err(|e| format!("Request failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status().as_u16()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::AppPaths;

    #[test]
    fn discord_webhook_validation_enforces_https_and_allowed_hosts() {
        assert!(validate_discord_webhook_url(
            "https://discord.com/api/webhooks/123456789012345678/abcDEF-token123"
        )
        .is_ok());
        assert!(validate_discord_webhook_url(
            "https://ptb.discord.com/api/webhooks/987654321/xyz_token"
        )
        .is_ok());

        assert!(validate_discord_webhook_url(
            "http://discord.com/api/webhooks/123/abc"
        )
        .is_err());
        assert!(validate_discord_webhook_url(
            "https://169.254.169.254/api/webhooks/123/abc"
        )
        .is_err());
        assert!(validate_discord_webhook_url(
            "https://user:pass@discord.com/api/webhooks/123/abc"
        )
        .is_err());
        assert!(validate_discord_webhook_url("https://discord.com/api/webhooks/notdigits/abc").is_err());
        assert!(validate_discord_webhook_url("").is_err());
    }

    #[test]
    fn telegram_validation_requires_bot_id_colon_secret_and_safe_chat_id() {
        assert_eq!(
            validate_telegram_config("123456:AAH_token-xyz", "-10099887766").unwrap(),
            ("123456:AAH_token-xyz".to_string(), "-10099887766".to_string())
        );
        assert!(validate_telegram_config("missing_colon", "123").is_err());
        assert!(validate_telegram_config("abc:secret", "123").is_err());
        assert!(validate_telegram_config("123:secret/path", "123").is_err());
        assert!(validate_telegram_config("123:secret", "bad chat id").is_err());
    }

    #[test]
    fn windows_toast_script_escapes_xml_and_powershell_quotes() {
        let script = build_windows_toast_script(
            "BTC & ETH <Alert>",
            "Hit 'breakout' target > $100k \"now\"",
        );
        assert!(script.contains("BTC &amp; ETH &lt;Alert&gt;"));
        assert!(script.contains("Hit &apos;breakout&apos; target &gt; $100k &quot;now&quot;"));
        assert!(!script.contains("ToastNotification'>"));
    }

    #[test]
    fn synthesize_chime_wav_produces_valid_pcm_header_and_scaled_samples() {
        let silent = synthesize_chime_wav(0.0);
        let loud = synthesize_chime_wav(0.8);
        assert_eq!(silent.len(), loud.len());
        assert_eq!(&loud[0..4], b"RIFF");
        assert_eq!(&loud[8..12], b"WAVE");
        assert_eq!(&loud[12..16], b"fmt ");
        assert_eq!(&loud[36..40], b"data");
        assert_eq!(loud.len(), 44 + 2646 * 2 * 2);

        let silent_peak = silent[44..]
            .chunks_exact(2)
            .map(|c| i16::from_le_bytes([c[0], c[1]]).unsigned_abs())
            .max()
            .unwrap_or(0);
        let loud_peak = loud[44..]
            .chunks_exact(2)
            .map(|c| i16::from_le_bytes([c[0], c[1]]).unsigned_abs())
            .max()
            .unwrap_or(0);
        assert_eq!(silent_peak, 0);
        assert!(loud_peak > 2_000, "expected audible chime peak, got {loud_peak}");
    }

    #[test]
    fn alert_delivery_config_roundtrips_through_sqlite() {
        let dir = std::env::temp_dir().join(format!("orca-alert-cfg-{}", uuid::Uuid::new_v4()));
        let paths = AppPaths::from_data_dir(dir.clone());
        let db = Database::open_isolated(&paths).expect("db opens");

        let cfg = AlertDeliveryConfig {
            desktop_toast: false,
            audio_chime: true,
            discord_webhook_url: "https://discord.com/api/webhooks/123456/tok".to_string(),
            telegram_bot_token: "12345:secret".to_string(),
            telegram_chat_id: "-100123".to_string(),
            background_keep_alive: false,
        };
        cfg.save_to_db(&db).expect("save succeeds");
        assert_eq!(AlertDeliveryConfig::load_from_db(&db), cfg);

        let _ = std::fs::remove_dir_all(dir);
    }
}
