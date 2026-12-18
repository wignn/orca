use std::io::Write as _;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use crate::ffmpeg::{
    digest_to_hex, extract_binaries_from_zip, install_file_atomically, parse_sha256_sum,
    DownloadProgress,
};
use crate::paths::AppPaths;

const YTDLP_RELEASE_BASE: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download";
const DENO_RELEASE_BASE: &str = "https://github.com/denoland/deno/releases/latest/download";
const MAX_SUMS_BYTES: usize = 1024 * 1024;
const MAX_YTDLP_BYTES: usize = 80 * 1024 * 1024;
const MAX_DENO_ARCHIVE_BYTES: usize = 120 * 1024 * 1024;
const PROGRESS_STEP_BYTES: u64 = 128 * 1024;
const PROGRESS_STEP_INTERVAL: Duration = Duration::from_millis(100);

static YTDLP_INSTALL_LOCK: LazyLock<tokio::sync::Mutex<()>> =
    LazyLock::new(|| tokio::sync::Mutex::new(()));
static CURRENT_YTDLP_PROGRESS: LazyLock<Mutex<Option<DownloadProgress>>> =
    LazyLock::new(|| Mutex::new(None));
static DENO_INSTALL_LOCK: LazyLock<tokio::sync::Mutex<()>> =
    LazyLock::new(|| tokio::sync::Mutex::new(()));
static CURRENT_DENO_PROGRESS: LazyLock<Mutex<Option<DownloadProgress>>> =
    LazyLock::new(|| Mutex::new(None));

struct TempFileGuard(PathBuf);

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

struct ProgressResetGuard;

impl Drop for ProgressResetGuard {
    fn drop(&mut self) {
        set_current_ytdlp_progress(None);
    }
}

fn set_current_ytdlp_progress(progress: Option<DownloadProgress>) {
    let mut guard = match CURRENT_YTDLP_PROGRESS.lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    };
    *guard = progress;
}

/// Returns the current in-progress `yt-dlp` download/install status, if any.
pub fn current_ytdlp_progress() -> Option<DownloadProgress> {
    let guard = match CURRENT_YTDLP_PROGRESS.lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    };
    guard.clone()
}

/// Returns the managed per-user `yt-dlp` binary path inside `<app_data_dir>/bin`.
pub fn managed_ytdlp_path(paths: &AppPaths) -> PathBuf {
    let bin_name = if cfg!(windows) {
        "yt-dlp.exe"
    } else {
        "yt-dlp"
    };
    paths.app_data_dir().join("bin").join(bin_name)
}

/// Returns the managed per-user `deno` binary path inside `<app_data_dir>/bin`.
pub fn managed_deno_path(paths: &AppPaths) -> PathBuf {
    let bin_name = if cfg!(windows) { "deno.exe" } else { "deno" };
    paths.app_data_dir().join("bin").join(bin_name)
}

/// Maps host OS/architecture to the official `deno` release archive filename.
pub fn official_deno_asset_name() -> Result<&'static str, String> {
    let os = std::env::consts::OS;
    let arch = std::env::consts::ARCH;
    match (os, arch) {
        ("windows", "x86_64") => Ok("deno-x86_64-pc-windows-msvc.zip"),
        ("macos", "aarch64") => Ok("deno-aarch64-apple-darwin.zip"),
        ("macos", "x86_64") => Ok("deno-x86_64-apple-darwin.zip"),
        ("linux", "x86_64") => Ok("deno-x86_64-unknown-linux-gnu.zip"),
        ("linux", "aarch64") => Ok("deno-aarch64-unknown-linux-gnu.zip"),
        _ => Err(format!(
            "Unsupported platform for automatic deno download: {os}/{arch}"
        )),
    }
}

/// Parses a `deno` `.sha256sum` file supporting both PowerShell `Format-List` (`Hash : <hex>`)
/// and Unix `<hex>  <filename>` / bare `<hex>` formats.
pub fn parse_deno_sha256sum(text: &str) -> Option<String> {
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some((key, val)) = trimmed.split_once(':') {
            if key.trim().eq_ignore_ascii_case("hash") {
                let candidate = val.trim();
                if candidate.len() == 64 && candidate.chars().all(|c| c.is_ascii_hexdigit()) {
                    return Some(candidate.to_ascii_lowercase());
                }
            }
        }
    }
    parse_sha256_sum(text, None)
}

/// Maps host OS/architecture to the standalone official `yt-dlp` release filename.
pub fn official_asset_name() -> Result<&'static str, String> {
    let os = std::env::consts::OS;
    let arch = std::env::consts::ARCH;
    match (os, arch) {
        ("linux", "x86_64") => Ok("yt-dlp_linux"),
        ("linux", "aarch64") => Ok("yt-dlp_linux_aarch64"),
        ("macos", _) => Ok("yt-dlp_macos"),
        ("windows", "x86_64") => Ok("yt-dlp.exe"),
        ("windows", "aarch64") => Ok("yt-dlp_arm64.exe"),
        _ => Err(format!(
            "Unsupported platform for automatic yt-dlp download: {os}/{arch}"
        )),
    }
}

/// Parses an entry from `SHA2-256SUMS` matching `asset_name` exactly.
pub fn parse_sha256_for_asset(sums_text: &str, asset_name: &str) -> Option<String> {
    parse_sha256_sum(sums_text, Some(asset_name))
}

/// Verifies `bytes` against an expected 64-char hex SHA-256 digest.
pub fn verify_sha256_hex(bytes: &[u8], expected_hex: &str) -> bool {
    let expected = expected_hex.trim();
    if expected.len() != 64 || !expected.chars().all(|c| c.is_ascii_hexdigit()) {
        return false;
    }
    let hex = digest_to_hex(Sha256::digest(bytes));
    hex.eq_ignore_ascii_case(expected)
}

async fn fetch_bytes_with_cancel(
    client: &reqwest::Client,
    url: &str,
    max_bytes: usize,
    cancel: &AtomicBool,
) -> Result<Vec<u8>, String> {
    if cancel.load(Ordering::SeqCst) {
        return Err("Cancelled".to_string());
    }
    let mut response = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Failed to reach yt-dlp release mirror: {e}"))?;

    let status = response.status();
    if !status.is_success() {
        return Err(format!("yt-dlp mirror returned HTTP {}", status.as_u16()));
    }
    if let Some(len) = response.content_length() {
        if len > max_bytes as u64 {
            return Err(format!("Download exceeds {max_bytes} byte limit"));
        }
    }

    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|e| format!("Failed reading yt-dlp download stream: {e}"))?
    {
        if cancel.load(Ordering::SeqCst) {
            return Err("Cancelled".to_string());
        }
        if bytes.len().saturating_add(chunk.len()) > max_bytes {
            return Err(format!("Download exceeds {max_bytes} byte limit"));
        }
        bytes.extend_from_slice(&chunk);
    }
    if bytes.is_empty() {
        return Err("Downloaded payload was empty".to_string());
    }
    Ok(bytes)
}

/// Downloads the official standalone `yt-dlp` release binary with live progress callbacks,
/// verifies its SHA-256 digest against `SHA2-256SUMS`, sets executable permissions, and
/// atomically installs it under `<app_data_dir>/bin`.
pub async fn download_official_ytdlp_with_progress<F>(
    paths: &AppPaths,
    cancel: &AtomicBool,
    mut on_progress: F,
) -> Result<PathBuf, String>
where
    F: FnMut(&DownloadProgress),
{
    if cancel.load(Ordering::SeqCst) {
        return Err("Cancelled".to_string());
    }
    let asset = official_asset_name()?;

    crate::tls::initialize();
    let client = reqwest::Client::builder()
        .use_rustls_tls()
        .connect_timeout(Duration::from_secs(20))
        .timeout(Duration::from_secs(120))
        .user_agent("ORCA-Enterprise/2.0 (YtDlpInstaller)")
        .build()
        .map_err(|e| format!("Failed to initialize HTTP client: {e}"))?;

    let sums_url = format!("{YTDLP_RELEASE_BASE}/SHA2-256SUMS");
    let sums_bytes = fetch_bytes_with_cancel(&client, &sums_url, MAX_SUMS_BYTES, cancel).await?;
    let sums_text = String::from_utf8_lossy(&sums_bytes);
    let expected_sha = parse_sha256_for_asset(&sums_text, asset)
        .ok_or_else(|| format!("Official SHA2-256SUMS missing entry for {asset}"))?;

    let target_path = managed_ytdlp_path(paths);
    if let Some(parent) = target_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create bin directory {}: {e}", parent.display()))?;
    }
    let tmp_path = target_path.with_file_name(format!("yt-dlp.tmp.{}", std::process::id()));
    let _tmp_guard = TempFileGuard(tmp_path.clone());

    let bin_url = format!("{YTDLP_RELEASE_BASE}/{asset}");
    let mut response = client
        .get(&bin_url)
        .send()
        .await
        .map_err(|e| format!("Failed to reach yt-dlp release mirror: {e}"))?;

    let status = response.status();
    if !status.is_success() {
        return Err(format!("yt-dlp mirror returned HTTP {}", status.as_u16()));
    }
    let total_bytes = response.content_length();
    if let Some(len) = total_bytes {
        if len > MAX_YTDLP_BYTES as u64 {
            return Err(format!("Download exceeds {MAX_YTDLP_BYTES} byte limit"));
        }
    }

    let mut out = std::fs::File::create(&tmp_path)
        .map_err(|e| format!("Failed creating temp yt-dlp binary: {e}"))?;
    let mut hasher = Sha256::new();
    let mut downloaded = 0_u64;
    let mut last_reported_bytes = 0_u64;
    let mut last_reported_at = Instant::now();

    let initial = DownloadProgress {
        tool: "yt-dlp",
        stage: "downloading",
        downloaded_bytes: 0,
        total_bytes,
    };
    set_current_ytdlp_progress(Some(initial.clone()));
    on_progress(&initial);

    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|e| format!("Failed reading yt-dlp download stream: {e}"))?
    {
        if cancel.load(Ordering::SeqCst) {
            return Err("Cancelled".to_string());
        }
        let next_total = downloaded.saturating_add(chunk.len() as u64);
        if next_total > MAX_YTDLP_BYTES as u64 {
            return Err(format!("Download exceeds {MAX_YTDLP_BYTES} byte limit"));
        }
        out.write_all(&chunk)
            .map_err(|e| format!("Failed writing temp yt-dlp binary: {e}"))?;
        hasher.update(&chunk);
        downloaded = next_total;

        if downloaded.saturating_sub(last_reported_bytes) >= PROGRESS_STEP_BYTES
            || last_reported_at.elapsed() >= PROGRESS_STEP_INTERVAL
        {
            let p = DownloadProgress {
                tool: "yt-dlp",
                stage: "downloading",
                downloaded_bytes: downloaded,
                total_bytes,
            };
            set_current_ytdlp_progress(Some(p.clone()));
            on_progress(&p);
            last_reported_bytes = downloaded;
            last_reported_at = Instant::now();
        }
    }
    drop(out);

    if downloaded == 0 {
        return Err("Downloaded yt-dlp payload was empty".to_string());
    }
    if cancel.load(Ordering::SeqCst) {
        return Err("Cancelled".to_string());
    }

    let verify_p = DownloadProgress {
        tool: "yt-dlp",
        stage: "verifying",
        downloaded_bytes: downloaded,
        total_bytes,
    };
    set_current_ytdlp_progress(Some(verify_p.clone()));
    on_progress(&verify_p);

    let actual_sha = digest_to_hex(hasher.finalize());
    if !actual_sha.eq_ignore_ascii_case(&expected_sha) {
        return Err("Downloaded yt-dlp failed SHA-256 verification".to_string());
    }

    if cancel.load(Ordering::SeqCst) {
        return Err("Cancelled".to_string());
    }

    install_file_atomically(&tmp_path, &target_path)?;
    Ok(target_path)
}

/// Ensures `yt-dlp` is installed under `<app_data_dir>/bin` using a single-flight async lock
/// and a 50ms cancel-aware polling loop.
pub async fn ensure_ytdlp_with_progress<F>(
    paths: &AppPaths,
    cancel: &AtomicBool,
    mut on_progress: F,
) -> Result<PathBuf, String>
where
    F: FnMut(&DownloadProgress),
{
    let target = managed_ytdlp_path(paths);
    if target.is_file() {
        return Ok(target);
    }

    let _lock = loop {
        if cancel.load(Ordering::SeqCst) {
            return Err("Cancelled".to_string());
        }
        if let Ok(guard) = YTDLP_INSTALL_LOCK.try_lock() {
            break guard;
        }
        if let Some(progress) = current_ytdlp_progress() {
            on_progress(&progress);
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    };

    if cancel.load(Ordering::SeqCst) {
        return Err("Cancelled".to_string());
    }
    if target.is_file() {
        return Ok(target);
    }

    let _progress_reset = ProgressResetGuard;
    download_official_ytdlp_with_progress(paths, cancel, on_progress).await
}

/// Downloads the official standalone `yt-dlp` release binary, verifies its SHA-256 digest against
/// `SHA2-256SUMS`, sets executable permissions, and atomically installs it under `<app_data_dir>/bin`.
pub async fn download_official_ytdlp_with_cancel(
    paths: &AppPaths,
    cancel: &AtomicBool,
) -> Result<PathBuf, String> {
    download_official_ytdlp_with_progress(paths, cancel, |_| {}).await
}

struct DenoProgressResetGuard;

impl Drop for DenoProgressResetGuard {
    fn drop(&mut self) {
        set_current_deno_progress(None);
    }
}

fn set_current_deno_progress(progress: Option<DownloadProgress>) {
    let mut guard = match CURRENT_DENO_PROGRESS.lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    };
    *guard = progress;
}

/// Returns the current in-progress `deno` download/install status, if any.
pub fn current_deno_progress() -> Option<DownloadProgress> {
    let guard = match CURRENT_DENO_PROGRESS.lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    };
    guard.clone()
}

/// Ensures `deno` JS runtime is installed under `<app_data_dir>/bin` using a single-flight
/// async lock and a 50ms cancel-aware polling loop.
pub async fn ensure_deno_with_progress<F>(
    paths: &AppPaths,
    cancel: &AtomicBool,
    mut on_progress: F,
) -> Result<PathBuf, String>
where
    F: FnMut(&DownloadProgress),
{
    let target = managed_deno_path(paths);
    if target.is_file() {
        return Ok(target);
    }

    let _lock = loop {
        if cancel.load(Ordering::SeqCst) {
            return Err("Cancelled".to_string());
        }
        if let Ok(guard) = DENO_INSTALL_LOCK.try_lock() {
            break guard;
        }
        if let Some(progress) = current_deno_progress() {
            on_progress(&progress);
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    };

    if cancel.load(Ordering::SeqCst) {
        return Err("Cancelled".to_string());
    }
    if target.is_file() {
        return Ok(target);
    }

    let _progress_reset = DenoProgressResetGuard;
    let asset = official_deno_asset_name()?;

    crate::tls::initialize();
    let client = reqwest::Client::builder()
        .use_rustls_tls()
        .connect_timeout(Duration::from_secs(20))
        .timeout(Duration::from_secs(300))
        .user_agent("ORCA-Enterprise/2.0 (DenoInstaller)")
        .build()
        .map_err(|e| format!("Failed to initialize HTTP client: {e}"))?;

    let sum_url = format!("{DENO_RELEASE_BASE}/{asset}.sha256sum");
    let sum_bytes = fetch_bytes_with_cancel(&client, &sum_url, MAX_SUMS_BYTES, cancel).await?;
    let sum_text = String::from_utf8_lossy(&sum_bytes);
    let expected_sha = parse_deno_sha256sum(&sum_text)
        .ok_or_else(|| format!("Deno sha256sum missing valid hash for {asset}"))?;

    let bin_dir = paths.app_data_dir().join("bin");
    std::fs::create_dir_all(&bin_dir)
        .map_err(|e| format!("Failed to create bin directory {}: {e}", bin_dir.display()))?;
    let tmp_zip = bin_dir.join(format!(".deno-download-{}.zip", std::process::id()));
    let _zip_guard = TempFileGuard(tmp_zip.clone());

    let zip_url = format!("{DENO_RELEASE_BASE}/{asset}");
    let mut response = client
        .get(&zip_url)
        .send()
        .await
        .map_err(|e| format!("Failed to reach deno release mirror: {e}"))?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("deno mirror returned HTTP {}", status.as_u16()));
    }
    let total_bytes = response.content_length();
    if let Some(len) = total_bytes {
        if len > MAX_DENO_ARCHIVE_BYTES as u64 {
            return Err(format!("Download exceeds {MAX_DENO_ARCHIVE_BYTES} byte limit"));
        }
    }

    let mut out = std::fs::File::create(&tmp_zip)
        .map_err(|e| format!("Failed creating temp deno archive: {e}"))?;
    let mut hasher = Sha256::new();
    let mut downloaded = 0_u64;
    let mut last_reported_bytes = 0_u64;
    let mut last_reported_at = Instant::now();

    let initial = DownloadProgress {
        tool: "deno",
        stage: "downloading",
        downloaded_bytes: 0,
        total_bytes,
    };
    set_current_deno_progress(Some(initial.clone()));
    on_progress(&initial);

    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|e| format!("Failed reading deno download stream: {e}"))?
    {
        if cancel.load(Ordering::SeqCst) {
            return Err("Cancelled".to_string());
        }
        let next_total = downloaded.saturating_add(chunk.len() as u64);
        if next_total > MAX_DENO_ARCHIVE_BYTES as u64 {
            return Err(format!("Download exceeds {MAX_DENO_ARCHIVE_BYTES} byte limit"));
        }
        out.write_all(&chunk)
            .map_err(|e| format!("Failed writing temp deno archive: {e}"))?;
        hasher.update(&chunk);
        downloaded = next_total;

        if downloaded.saturating_sub(last_reported_bytes) >= PROGRESS_STEP_BYTES
            || last_reported_at.elapsed() >= PROGRESS_STEP_INTERVAL
        {
            let p = DownloadProgress {
                tool: "deno",
                stage: "downloading",
                downloaded_bytes: downloaded,
                total_bytes,
            };
            set_current_deno_progress(Some(p.clone()));
            on_progress(&p);
            last_reported_bytes = downloaded;
            last_reported_at = Instant::now();
        }
    }
    drop(out);

    if downloaded == 0 {
        return Err("Downloaded deno archive was empty".to_string());
    }
    if cancel.load(Ordering::SeqCst) {
        return Err("Cancelled".to_string());
    }

    let verify_p = DownloadProgress {
        tool: "deno",
        stage: "verifying",
        downloaded_bytes: downloaded,
        total_bytes,
    };
    set_current_deno_progress(Some(verify_p.clone()));
    on_progress(&verify_p);

    let actual_sha = digest_to_hex(hasher.finalize());
    if !actual_sha.eq_ignore_ascii_case(&expected_sha) {
        return Err("Downloaded deno failed SHA-256 verification".to_string());
    }

    let extract_p = DownloadProgress {
        tool: "deno",
        stage: "extracting",
        downloaded_bytes: downloaded,
        total_bytes,
    };
    set_current_deno_progress(Some(extract_p.clone()));
    on_progress(&extract_p);

    let target_name = if cfg!(windows) { "deno.exe" } else { "deno" };
    let zip_owned = tmp_zip.clone();
    let dir_owned = bin_dir.clone();
    let cancel_flag = AtomicBool::new(cancel.load(Ordering::SeqCst));
    let map = tokio::task::spawn_blocking(move || {
        extract_binaries_from_zip(&zip_owned, &dir_owned, &[target_name], &cancel_flag)
    })
    .await
    .map_err(|e| format!("Deno extraction task failed: {e}"))??;

    map.get(target_name)
        .cloned()
        .ok_or_else(|| format!("Deno archive missing {target_name}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_sha256_for_asset_matches_exact_filename_and_rejects_partial_or_malformed() {
        let sample = "\
64dc23fcd1838b1c085d20b4e60c63add7d8847f93348f58f28dc91ddf9a07cf  yt-dlp
57fb976d662123be366065e364f0f4a8924007c2988c7b1ca3b309201333cc7a  yt-dlp_linux
37490532c844b62736f0625b355ef7af7f9006ffc7a7fcb51a4a0edd07294367  yt-dlp_linux.zip
nothexhashnothexhashnothexhashnothexhashnothexhashnothexhashnoth  yt-dlp_macos
short  yt-dlp_linux_aarch64
";
        assert_eq!(
            parse_sha256_for_asset(sample, "yt-dlp_linux").as_deref(),
            Some("57fb976d662123be366065e364f0f4a8924007c2988c7b1ca3b309201333cc7a")
        );
        assert_eq!(
            parse_sha256_for_asset(sample, "yt-dlp").as_deref(),
            Some("64dc23fcd1838b1c085d20b4e60c63add7d8847f93348f58f28dc91ddf9a07cf")
        );
        assert_eq!(parse_sha256_for_asset(sample, "yt-dlp_macos"), None);
        assert_eq!(parse_sha256_for_asset(sample, "yt-dlp_linux_aarch64"), None);
        assert_eq!(parse_sha256_for_asset(sample, "yt-dlp.exe"), None);
    }

    #[test]
    fn verify_sha256_hex_validates_known_digest_and_rejects_mismatch() {
        // SHA-256("abc") = ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad
        let expected = "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD";
        assert!(verify_sha256_hex(b"abc", expected));
        assert!(!verify_sha256_hex(b"abcd", expected));
        assert!(!verify_sha256_hex(b"abc", "too-short"));
    }

    #[test]
    fn managed_ytdlp_path_resolves_inside_app_data_bin_dir() {
        let base = PathBuf::from("/tmp/orca-ytdlp-test");
        let paths = AppPaths::from_data_dir(base.clone());
        let expected_name = if cfg!(windows) {
            "yt-dlp.exe"
        } else {
            "yt-dlp"
        };
        assert_eq!(
            managed_ytdlp_path(&paths),
            base.join("bin").join(expected_name)
        );
    }

    #[test]
    fn parse_deno_sha256sum_parses_powershell_and_unix_formats() {
        let ps = "\r\nAlgorithm : SHA256\r\nHash      : EFDEB5D780FABA02B4AF2DDDAAAE6B360C188F97F0E43774DF56E0240B7AEADE\r\nPath      : C:\\a\\deno\\deno\\target\\release\\deno-x86_64-pc-windows-msvc.zip\r\n";
        assert_eq!(
            parse_deno_sha256sum(ps).as_deref(),
            Some("efdeb5d780faba02b4af2dddaaae6b360c188f97f0e43774df56e0240b7aeade")
        );

        let unix = "efdeb5d780faba02b4af2dddaaae6b360c188f97f0e43774df56e0240b7aeade  deno-x86_64-unknown-linux-gnu.zip\n";
        assert_eq!(
            parse_deno_sha256sum(unix).as_deref(),
            Some("efdeb5d780faba02b4af2dddaaae6b360c188f97f0e43774df56e0240b7aeade")
        );

        assert_eq!(parse_deno_sha256sum("Hash : invalid"), None);
    }

    #[test]
    fn managed_deno_path_resolves_inside_app_data_bin_dir() {
        let base = PathBuf::from("/tmp/orca-deno-test");
        let paths = AppPaths::from_data_dir(base.clone());
        let expected_name = if cfg!(windows) { "deno.exe" } else { "deno" };
        assert_eq!(
            managed_deno_path(&paths),
            base.join("bin").join(expected_name)
        );
    }
}
