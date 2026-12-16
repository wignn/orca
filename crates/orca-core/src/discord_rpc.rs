use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::{self, Read, Write};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const DEFAULT_DISCORD_APP_ID: &str = "1578958246461579345";
const DEFAULT_LARGE_IMAGE_URL: &str =
    "https://cdn.discordapp.com/app-icons/1578958246461579345/41e1cd4c4feecdc3b4f19d221cd222a3.png?size=512";
const LARGE_IMAGE_TEXT: &str = "ORCA Enterprise";
const MIN_UPDATE_INTERVAL: Duration = Duration::from_secs(5);
const RECONNECT_INTERVAL: Duration = Duration::from_secs(30);
const ICON_SYNC_INTERVAL: Duration = Duration::from_secs(300);
const MAX_FRAME_LEN: usize = 1024 * 1024;

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DiscordPresenceUpdate {
    pub enabled: bool,
    pub details: Option<String>,
    pub state: Option<String>,
    #[serde(default)]
    pub small_image: Option<String>,
    #[serde(default)]
    pub small_text: Option<String>,
    #[serde(default)]
    pub force: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DiscordRpcStatus {
    pub enabled: bool,
    pub connected: bool,
    pub status: String,
}

impl Default for DiscordRpcStatus {
    fn default() -> Self {
        Self {
            enabled: true,
            connected: false,
            status: "not_detected".to_string(),
        }
    }
}

enum RpcCommand {
    Update(DiscordPresenceUpdate),
    Shutdown,
}

/// Manages background Discord Rich Presence updates over Discord's local IPC pipe.
pub struct DiscordRpc {
    tx: Mutex<Option<mpsc::Sender<RpcCommand>>>,
    status: Arc<Mutex<DiscordRpcStatus>>,
}

impl Default for DiscordRpc {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for DiscordRpc {
    fn drop(&mut self) {
        self.shutdown();
    }
}

impl DiscordRpc {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel::<RpcCommand>();
        let status = Arc::new(Mutex::new(DiscordRpcStatus::default()));
        let status_bg = Arc::clone(&status);

        let _ = std::thread::Builder::new()
            .name("orca-discord-rpc".to_string())
            .spawn(move || run_worker(rx, status_bg));

        Self {
            tx: Mutex::new(Some(tx)),
            status,
        }
    }

    pub fn update(&self, payload: DiscordPresenceUpdate) -> DiscordRpcStatus {
        let snapshot = {
            let mut guard = match self.status.lock() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            if !payload.enabled {
                guard.enabled = false;
                guard.connected = false;
                guard.status = "disabled".to_string();
            } else {
                guard.enabled = true;
                if guard.status == "disabled" {
                    guard.status = "not_detected".to_string();
                }
            }
            guard.clone()
        };

        if let Ok(guard) = self.tx.lock() {
            if let Some(tx) = guard.as_ref() {
                let _ = tx.send(RpcCommand::Update(payload));
            }
        }
        snapshot
    }

    pub fn status(&self) -> DiscordRpcStatus {
        match self.status.lock() {
            Ok(g) => g.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    pub fn shutdown(&self) {
        if let Ok(mut guard) = self.tx.lock() {
            if let Some(tx) = guard.take() {
                let _ = tx.send(RpcCommand::Shutdown);
            }
        }
        set_status(&self.status, false, false, "disabled");
    }
}

fn set_status(status: &Arc<Mutex<DiscordRpcStatus>>, enabled: bool, connected: bool, label: &str) {
    let mut guard = match status.lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    };
    guard.enabled = enabled;
    guard.connected = connected;
    guard.status = label.to_string();
}

pub fn resolve_app_id() -> String {
    std::env::var("ORCA_DISCORD_APP_ID")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEFAULT_DISCORD_APP_ID.to_string())
}

pub fn resolve_large_image(app_id: &str) -> Option<String> {
    if let Ok(val) = std::env::var("ORCA_DISCORD_LARGE_IMAGE") {
        let trimmed = val.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    (app_id == DEFAULT_DISCORD_APP_ID).then(|| DEFAULT_LARGE_IMAGE_URL.to_string())
}

pub fn parse_discord_app_icon_url(app_id: &str, body: &serde_json::Value) -> Option<String> {
    let trimmed_id = app_id.trim();
    if trimmed_id.is_empty() || !trimmed_id.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let icon = body
        .get("icon")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    if !icon
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return None;
    }
    Some(format!(
        "https://cdn.discordapp.com/app-icons/{trimmed_id}/{icon}.png?size=512"
    ))
}

async fn fetch_app_icon_url(app_id: &str) -> Option<String> {
    let trimmed_id = app_id.trim();
    if trimmed_id.is_empty() || !trimmed_id.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let client = crate::auth::shared_http_client().ok()?;
    let url = format!("https://discord.com/api/v10/applications/{trimmed_id}/rpc");
    let resp = client
        .get(&url)
        .header(reqwest::header::ACCEPT, "application/json")
        .timeout(std::time::Duration::from_secs(4))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let body = resp.json::<serde_json::Value>().await.ok()?;
    parse_discord_app_icon_url(trimmed_id, &body)
}

pub(crate) fn encode_frame(opcode: u32, payload: &[u8]) -> Vec<u8> {
    let mut buf = Vec::with_capacity(8 + payload.len());
    buf.extend_from_slice(&opcode.to_le_bytes());
    buf.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    buf.extend_from_slice(payload);
    buf
}

pub(crate) fn read_frame<R: Read>(reader: &mut R) -> io::Result<(u32, Vec<u8>)> {
    let mut header = [0u8; 8];
    reader.read_exact(&mut header)?;
    let opcode = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
    let len = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
    if len > MAX_FRAME_LEN {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("Discord IPC frame too large: {len} bytes"),
        ));
    }
    let mut body = vec![0u8; len];
    reader.read_exact(&mut body)?;
    Ok((opcode, body))
}

pub(crate) fn sanitize_field(raw: Option<&str>) -> Option<String> {
    let trimmed = raw?.trim();
    let cleaned: String = trimmed
        .chars()
        .filter(|c| !c.is_control())
        .take(128)
        .collect();
    let final_str = cleaned.trim();
    if final_str.chars().count() < 2 {
        return None;
    }
    Some(final_str.to_string())
}

pub(crate) fn sanitize_url(raw: Option<&str>) -> Option<String> {
    let trimmed = raw?.trim();
    if trimmed.is_empty()
        || !trimmed.starts_with("https://")
        || trimmed.len() > 512
        || trimmed.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return None;
    }
    Some(trimmed.to_string())
}

pub(crate) fn build_handshake_payload(client_id: &str) -> Value {
    json!({
        "v": 1,
        "client_id": client_id,
    })
}

#[derive(Clone, Copy, Default)]
pub(crate) struct ActivityAssets<'a> {
    pub large_image: Option<&'a str>,
    pub small_image: Option<&'a str>,
    pub small_text: Option<&'a str>,
}

#[derive(Clone, PartialEq, Eq)]
struct ActivityTarget {
    details: Option<String>,
    state: Option<String>,
    large_image: Option<String>,
    small_image: Option<String>,
    small_text: Option<String>,
}

pub(crate) fn build_set_activity_payload(
    pid: u32,
    start_ts: u64,
    details: Option<&str>,
    state: Option<&str>,
    assets_spec: ActivityAssets<'_>,
    nonce: &str,
) -> Value {
    let mut activity = serde_json::Map::new();
    // Type 0 = Playing ("Playing Orca")
    activity.insert("type".to_string(), json!(0));
    activity.insert("timestamps".to_string(), json!({ "start": start_ts }));

    let mut assets = serde_json::Map::new();
    if let Some(img) = sanitize_url(assets_spec.large_image) {
        assets.insert("large_image".to_string(), Value::String(img));
        assets.insert(
            "large_text".to_string(),
            Value::String(LARGE_IMAGE_TEXT.to_string()),
        );
    }
    if let Some(s_img) = sanitize_url(assets_spec.small_image) {
        assets.insert("small_image".to_string(), Value::String(s_img));
        if let Some(s_txt) = sanitize_field(assets_spec.small_text) {
            assets.insert("small_text".to_string(), Value::String(s_txt));
        }
    }
    if !assets.is_empty() {
        activity.insert("assets".to_string(), Value::Object(assets));
    }
    if let Some(d) = sanitize_field(details) {
        activity.insert("details".to_string(), Value::String(d));
    }
    if let Some(s) = sanitize_field(state) {
        activity.insert("state".to_string(), Value::String(s));
    }

    json!({
        "cmd": "SET_ACTIVITY",
        "args": {
            "pid": pid,
            "activity": Value::Object(activity),
        },
        "nonce": nonce,
    })
}

pub(crate) fn build_clear_activity_payload(pid: u32, nonce: &str) -> Value {
    json!({
        "cmd": "SET_ACTIVITY",
        "args": {
            "pid": pid,
        },
        "nonce": nonce,
    })
}

struct IpcTransport {
    #[cfg(windows)]
    stream: std::fs::File,
    #[cfg(unix)]
    stream: std::os::unix::net::UnixStream,
}

impl IpcTransport {
    #[cfg(windows)]
    fn open_first() -> io::Result<Self> {
        use std::fs::OpenOptions;
        let mut last_err = io::Error::new(io::ErrorKind::NotFound, "Discord IPC pipe not found");
        for i in 0..10 {
            let path = format!(r"\\.\pipe\discord-ipc-{i}");
            match OpenOptions::new().read(true).write(true).open(&path) {
                Ok(stream) => return Ok(Self { stream }),
                Err(err) => last_err = err,
            }
        }
        Err(last_err)
    }

    #[cfg(unix)]
    fn open_first() -> io::Result<Self> {
        use std::os::unix::net::UnixStream;
        use std::path::PathBuf;

        let mut dirs: Vec<PathBuf> = Vec::new();
        for key in ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"] {
            if let Ok(val) = std::env::var(key) {
                let p = PathBuf::from(val);
                dirs.push(p.clone());
                dirs.push(p.join("app/com.discordapp.Discord"));
                dirs.push(p.join("snap.discord"));
            }
        }
        dirs.push(PathBuf::from("/tmp"));

        let mut last_err = io::Error::new(io::ErrorKind::NotFound, "Discord IPC socket not found");
        for dir in dirs {
            for i in 0..10 {
                let path = dir.join(format!("discord-ipc-{i}"));
                match UnixStream::connect(&path) {
                    Ok(stream) => {
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
                        let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));
                        return Ok(Self { stream });
                    }
                    Err(err) => last_err = err,
                }
            }
        }
        Err(last_err)
    }

    fn write_frame(&mut self, opcode: u32, payload: &[u8]) -> io::Result<()> {
        let frame = encode_frame(opcode, payload);
        self.stream.write_all(&frame)?;
        self.stream.flush()
    }

    fn read_response(&mut self) -> io::Result<(u32, Vec<u8>)> {
        for _ in 0..4 {
            let (opcode, body) = read_frame(&mut self.stream)?;
            if opcode == 3 {
                // Discord PING -> reply with PONG preserving payload
                self.write_frame(4, &body)?;
                continue;
            }
            if opcode == 2 {
                return Err(io::Error::new(
                    io::ErrorKind::ConnectionReset,
                    "Discord IPC closed connection",
                ));
            }
            return Ok((opcode, body));
        }
        Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "Exceeded control frames waiting for Discord IPC response",
        ))
    }

    fn connect_and_handshake(client_id: &str) -> io::Result<Self> {
        let mut transport = Self::open_first()?;
        let handshake = serde_json::to_vec(&build_handshake_payload(client_id))
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
        transport.write_frame(0, &handshake)?;
        let (opcode, body) = transport.read_response()?;
        if opcode != 1 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("Unexpected handshake opcode: {opcode}"),
            ));
        }
        let val: Value = serde_json::from_slice(&body)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        if val.get("evt").and_then(Value::as_str) == Some("ERROR") {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "Discord IPC handshake rejected",
            ));
        }
        Ok(transport)
    }

    fn send_command(&mut self, payload: &Value) -> io::Result<()> {
        let encoded = serde_json::to_vec(payload)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
        self.write_frame(1, &encoded)?;
        let (_opcode, _body) = self.read_response()?;
        Ok(())
    }

    fn send_target(
        &mut self,
        pid: u32,
        start_ts: u64,
        target: &ActivityTarget,
        nonce: &str,
    ) -> io::Result<()> {
        let payload = build_set_activity_payload(
            pid,
            start_ts,
            target.details.as_deref(),
            target.state.as_deref(),
            ActivityAssets {
                large_image: target.large_image.as_deref(),
                small_image: target.small_image.as_deref(),
                small_text: target.small_text.as_deref(),
            },
            nonce,
        );
        self.send_command(&payload)
    }

    fn close_gracefully(mut self, pid: u32, nonce: &str) {
        let clear = build_clear_activity_payload(pid, nonce);
        if let Ok(encoded) = serde_json::to_vec(&clear) {
            let _ = self.write_frame(1, &encoded);
            let _ = self.read_response();
        }
        let _ = self.write_frame(2, b"{}");
    }
}

fn run_worker(rx: mpsc::Receiver<RpcCommand>, status: Arc<Mutex<DiscordRpcStatus>>) {
    let start_ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs().max(1))
        .unwrap_or(1);
    let pid = std::process::id();
    let app_id = resolve_app_id();
    let has_custom_large_image = std::env::var("ORCA_DISCORD_LARGE_IMAGE")
        .ok()
        .is_some_and(|s| !s.trim().is_empty());
    let mut large_image = resolve_large_image(&app_id);
    let mut last_icon_sync: Option<Instant> = None;
    let mut icon_rt: Option<tokio::runtime::Runtime> = None;

    let mut conn: Option<IpcTransport> = None;
    let mut desired: Option<DiscordPresenceUpdate> = None;
    let mut last_sent: Option<ActivityTarget> = None;
    let mut last_sent_at: Option<Instant> = None;
    let mut last_connect_attempt: Option<Instant> = None;
    let mut pending_flush = false;
    let mut was_disabled = false;
    let mut nonce_seq: u64 = 0;

    loop {
        let wait_timeout = if let Some(ref upd) = desired {
            if upd.enabled {
                if conn.is_some() && pending_flush {
                    last_sent_at
                        .map(|t| MIN_UPDATE_INTERVAL.saturating_sub(t.elapsed()))
                        .unwrap_or_else(|| Duration::from_millis(50))
                        .max(Duration::from_millis(50))
                } else if conn.is_none() {
                    last_connect_attempt
                        .map(|t| RECONNECT_INTERVAL.saturating_sub(t.elapsed()))
                        .unwrap_or(RECONNECT_INTERVAL)
                        .max(Duration::from_millis(100))
                } else {
                    Duration::from_secs(60)
                }
            } else {
                Duration::from_secs(60)
            }
        } else {
            Duration::from_secs(60)
        };

        let mut latest_update: Option<DiscordPresenceUpdate> = None;
        let mut force_reconnect = false;
        let mut should_shutdown = false;

        match rx.recv_timeout(wait_timeout) {
            Ok(RpcCommand::Shutdown) => should_shutdown = true,
            Ok(RpcCommand::Update(upd)) => {
                force_reconnect |= upd.force;
                latest_update = Some(upd);
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => should_shutdown = true,
        }

        // Drain burst updates so only the latest state is dispatched.
        while let Ok(cmd) = rx.try_recv() {
            match cmd {
                RpcCommand::Shutdown => should_shutdown = true,
                RpcCommand::Update(upd) => {
                    force_reconnect |= upd.force;
                    latest_update = Some(upd);
                }
            }
        }

        if should_shutdown {
            if let Some(transport) = conn.take() {
                nonce_seq = nonce_seq.saturating_add(1);
                transport.close_gracefully(pid, &format!("orca-clear-{pid}-{nonce_seq}"));
            }
            set_status(&status, false, false, "disabled");
            break;
        }

        let mut transitioned_enable = false;
        if let Some(upd) = latest_update {
            transitioned_enable = was_disabled && upd.enabled;
            was_disabled = !upd.enabled;
            desired = Some(upd);
        }

        let Some(ref upd) = desired else {
            continue;
        };

        if !upd.enabled {
            if let Some(transport) = conn.take() {
                nonce_seq = nonce_seq.saturating_add(1);
                transport.close_gracefully(pid, &format!("orca-clear-{pid}-{nonce_seq}"));
            }
            last_sent = None;
            last_sent_at = None;
            pending_flush = false;
            set_status(&status, false, false, "disabled");
            continue;
        }

        let mut freshly_connected = false;
        if conn.is_none()
            && (force_reconnect
                || transitioned_enable
                || last_connect_attempt.is_none_or(|t| t.elapsed() >= RECONNECT_INTERVAL))
        {
            last_connect_attempt = Some(Instant::now());
            match IpcTransport::connect_and_handshake(&app_id) {
                Ok(transport) => {
                    conn = Some(transport);
                    last_sent = None;
                    freshly_connected = true;
                }
                Err(_) => {
                    set_status(&status, true, false, "not_detected");
                }
            }
        }

        if let Some(transport) = conn.as_mut() {
            set_status(&status, true, true, "connected");
            if !has_custom_large_image
                && (force_reconnect
                    || last_icon_sync.is_none_or(|t| t.elapsed() >= ICON_SYNC_INTERVAL))
            {
                last_icon_sync = Some(Instant::now());
                if icon_rt.is_none() {
                    icon_rt = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .ok();
                }
                if let Some(rt) = icon_rt.as_ref() {
                    if let Some(fetched) = rt.block_on(fetch_app_icon_url(&app_id)) {
                        large_image = Some(fetched);
                    }
                }
            }
            let target = ActivityTarget {
                details: sanitize_field(upd.details.as_deref()),
                state: sanitize_field(upd.state.as_deref()),
                large_image: large_image.clone(),
                small_image: sanitize_url(upd.small_image.as_deref()),
                small_text: sanitize_field(upd.small_text.as_deref()),
            };
            if last_sent.as_ref() != Some(&target) {
                let can_send = force_reconnect
                    || last_sent_at.is_none_or(|t| t.elapsed() >= MIN_UPDATE_INTERVAL);
                if can_send {
                    nonce_seq = nonce_seq.saturating_add(1);
                    let nonce = format!("orca-{pid}-{nonce_seq}");
                    match transport.send_target(pid, start_ts, &target, &nonce) {
                        Ok(()) => {
                            last_sent = Some(target);
                            last_sent_at = Some(Instant::now());
                            pending_flush = false;
                        }
                        Err(_) => {
                            conn = None;
                            last_sent = None;
                            pending_flush = true;
                            set_status(&status, true, false, "not_detected");
                            // If pipe broke mid-session (e.g., Discord restarted), attempt one immediate reconnect.
                            if !freshly_connected {
                                last_connect_attempt = Some(Instant::now());
                                if let Ok(mut retry_conn) =
                                    IpcTransport::connect_and_handshake(&app_id)
                                {
                                    nonce_seq = nonce_seq.saturating_add(1);
                                    let retry_nonce = format!("orca-{pid}-{nonce_seq}");
                                    if retry_conn
                                        .send_target(pid, start_ts, &target, &retry_nonce)
                                        .is_ok()
                                    {
                                        conn = Some(retry_conn);
                                        last_sent = Some(target);
                                        last_sent_at = Some(Instant::now());
                                        pending_flush = false;
                                        set_status(&status, true, true, "connected");
                                    }
                                }
                            }
                        }
                    }
                } else {
                    pending_flush = true;
                }
            } else {
                pending_flush = false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_encode_and_decode_round_trip() {
        let body = br#"{"cmd":"SET_ACTIVITY","nonce":"1"}"#;
        let frame = encode_frame(1, body);
        assert_eq!(&frame[..4], &1u32.to_le_bytes());
        assert_eq!(&frame[4..8], &(body.len() as u32).to_le_bytes());

        let mut cursor = io::Cursor::new(frame);
        let (opcode, decoded) = read_frame(&mut cursor).expect("valid frame");
        assert_eq!(opcode, 1);
        assert_eq!(decoded, body);

        let mut oversized = Vec::new();
        oversized.extend_from_slice(&1u32.to_le_bytes());
        oversized.extend_from_slice(&((MAX_FRAME_LEN as u32) + 1).to_le_bytes());
        let mut bad_cursor = io::Cursor::new(oversized);
        assert!(read_frame(&mut bad_cursor).is_err());
    }

    #[test]
    fn sanitize_field_trims_enforces_min_two_chars_and_truncates_utf8() {
        assert_eq!(sanitize_field(None), None);
        assert_eq!(sanitize_field(Some("   ")), None);
        assert_eq!(sanitize_field(Some(" X ")), None);
        assert_eq!(
            sanitize_field(Some("  BTC PERP · 5M\n\t  ")),
            Some("BTC PERP · 5M".to_string())
        );

        let long_multibyte = "é".repeat(140);
        let sanitized = sanitize_field(Some(&long_multibyte)).expect("valid long utf8");
        assert_eq!(sanitized.chars().count(), 128);
    }

    #[test]
    fn activity_and_clear_payloads_match_discord_ipc_contract() {
        let handshake = build_handshake_payload(DEFAULT_DISCORD_APP_ID);
        assert_eq!(handshake["v"], 1);
        assert_eq!(handshake["client_id"], "1578958246461579345");

        let activity_cmd = build_set_activity_payload(
            4242,
            1_700_000_000,
            Some("BTC PERP · 5M"),
            Some("$95,000.00 (+2.45%) · Monitor"),
            ActivityAssets {
                large_image: Some(DEFAULT_LARGE_IMAGE_URL),
                small_image: Some("https://cdn.jsdelivr.net/gh/nvstly/icons@main/crypto_icons/BTC.png"),
                small_text: Some("BTC PERP · LIVE"),
            },
            "orca-1",
        );
        assert_eq!(activity_cmd["cmd"], "SET_ACTIVITY");
        assert_eq!(activity_cmd["args"]["pid"], 4242);
        assert_eq!(activity_cmd["nonce"], "orca-1");
        assert_eq!(activity_cmd["args"]["activity"]["type"], 0);
        assert_eq!(activity_cmd["args"]["activity"]["details"], "BTC PERP · 5M");
        assert_eq!(
            activity_cmd["args"]["activity"]["state"],
            "$95,000.00 (+2.45%) · Monitor"
        );
        assert_eq!(
            activity_cmd["args"]["activity"]["timestamps"]["start"],
            1_700_000_000
        );
        assert_eq!(
            activity_cmd["args"]["activity"]["assets"]["large_image"],
            DEFAULT_LARGE_IMAGE_URL
        );
        assert_eq!(
            activity_cmd["args"]["activity"]["assets"]["large_text"],
            "ORCA Enterprise"
        );
        assert_eq!(
            activity_cmd["args"]["activity"]["assets"]["small_image"],
            "https://cdn.jsdelivr.net/gh/nvstly/icons@main/crypto_icons/BTC.png"
        );
        assert_eq!(
            activity_cmd["args"]["activity"]["assets"]["small_text"],
            "BTC PERP · LIVE"
        );

        let hidden = build_set_activity_payload(
            4242,
            1_700_000_000,
            Some("Map"),
            None,
            ActivityAssets {
                large_image: None,
                small_image: Some("http://insecure.example/icon.png"),
                small_text: Some("Ignored"),
            },
            "orca-2",
        );
        assert_eq!(hidden["args"]["activity"]["type"], 0);
        assert_eq!(hidden["args"]["activity"]["details"], "Map");
        assert!(hidden["args"]["activity"].get("state").is_none());
        assert!(hidden["args"]["activity"].get("assets").is_none());

        let clear = build_clear_activity_payload(4242, "orca-clear-1");
        assert_eq!(clear["cmd"], "SET_ACTIVITY");
        assert_eq!(clear["args"]["pid"], 4242);
        assert!(clear["args"].get("activity").is_none());
    }

    #[test]
    fn parses_discord_app_icon_hash_from_rpc_metadata() {
        let body = serde_json::json!({
            "id": "1578958246461579345",
            "name": "Orca",
            "icon": "41e1cd4c4feecdc3b4f19d221cd222a3",
        });
        assert_eq!(
            parse_discord_app_icon_url("1578958246461579345", &body).as_deref(),
            Some(
                "https://cdn.discordapp.com/app-icons/1578958246461579345/41e1cd4c4feecdc3b4f19d221cd222a3.png?size=512"
            )
        );
        assert_eq!(
            parse_discord_app_icon_url(
                "1578958246461579345",
                &serde_json::json!({ "icon": null })
            ),
            None
        );
        assert_eq!(parse_discord_app_icon_url("bad/id", &body), None);
        assert_eq!(
            parse_discord_app_icon_url(
                "1578958246461579345",
                &serde_json::json!({ "icon": "../evil" })
            ),
            None
        );
    }
}
