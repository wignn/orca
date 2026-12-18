use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use crate::paths::AppPaths;

const MAX_SUMS_BYTES: usize = 1024 * 1024;
const MAX_ARCHIVE_BYTES: usize = 260 * 1024 * 1024;
const PROGRESS_STEP_BYTES: u64 = 256 * 1024;
const PROGRESS_STEP_INTERVAL: Duration = Duration::from_millis(100);

static FFMPEG_INSTALL_LOCK: LazyLock<tokio::sync::Mutex<()>> =
    LazyLock::new(|| tokio::sync::Mutex::new(()));
static CURRENT_FFMPEG_PROGRESS: LazyLock<Mutex<Option<DownloadProgress>>> =
    LazyLock::new(|| Mutex::new(None));

#[derive(Debug, Clone, PartialEq)]
pub struct DownloadProgress {
    pub tool: &'static str,
    pub stage: &'static str,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
}

impl DownloadProgress {
    pub fn fraction(&self) -> Option<f32> {
        self.total_bytes
            .filter(|t| *t > 0)
            .map(|t| (self.downloaded_bytes as f32 / t as f32).clamp(0.0, 1.0))
    }

    pub fn label(&self) -> String {
        let dl_mb = self.downloaded_bytes as f64 / (1024.0 * 1024.0);
        match self.stage {
            "downloading" => {
                if let Some(total) = self.total_bytes.filter(|t| *t > 0) {
                    let tot_mb = total as f64 / (1024.0 * 1024.0);
                    let pct = ((self.downloaded_bytes as f64 / total as f64) * 100.0)
                        .clamp(0.0, 100.0);
                    format!(
                        "Downloading {}… {dl_mb:.1}/{tot_mb:.1} MB ({pct:.0}%)",
                        self.tool
                    )
                } else {
                    format!("Downloading {}… {dl_mb:.1} MB", self.tool)
                }
            }
            "verifying" => format!("Verifying {} SHA-256…", self.tool),
            "extracting" => format!("Extracting {} runtime…", self.tool),
            other => format!("Setting up {} ({other})…", self.tool),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledFfmpeg {
    pub ffmpeg: PathBuf,
    pub ffplay: Option<PathBuf>,
}

struct TempFileGuard(PathBuf);

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

struct ProgressResetGuard;

impl Drop for ProgressResetGuard {
    fn drop(&mut self) {
        set_current_ffmpeg_progress(None);
    }
}

fn set_current_ffmpeg_progress(progress: Option<DownloadProgress>) {
    let mut guard = match CURRENT_FFMPEG_PROGRESS.lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    };
    *guard = progress;
}

/// Returns the current in-progress FFmpeg download/install status, if any.
pub fn current_ffmpeg_progress() -> Option<DownloadProgress> {
    let guard = match CURRENT_FFMPEG_PROGRESS.lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    };
    guard.clone()
}

/// Returns the managed per-user binary directory `<app_data_dir>/bin`.
pub fn managed_bin_dir(paths: &AppPaths) -> PathBuf {
    paths.app_data_dir().join("bin")
}

fn bin_name(stem: &str) -> String {
    if cfg!(windows) {
        format!("{stem}.exe")
    } else {
        stem.to_string()
    }
}

/// Returns the managed per-user `ffmpeg` binary path inside `<app_data_dir>/bin`.
pub fn managed_ffmpeg_path(paths: &AppPaths) -> PathBuf {
    managed_bin_dir(paths).join(bin_name("ffmpeg"))
}

/// Returns the managed per-user `ffplay` binary path inside `<app_data_dir>/bin`.
pub fn managed_ffplay_path(paths: &AppPaths) -> PathBuf {
    managed_bin_dir(paths).join(bin_name("ffplay"))
}

fn is_hex64(s: &str) -> bool {
    s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit())
}

/// Parses a SHA-256 checksum file.
///
/// When `asset_name` is `Some`, searches for `<hash>  [*]<asset_name>`.
/// When `asset_name` is `None`, accepts a single-hash file (`<hash>` or `<hash>  [*]<filename>`).
pub fn parse_sha256_sum(text: &str, asset_name: Option<&str>) -> Option<String> {
    match asset_name {
        Some(target) => {
            for line in text.lines() {
                let mut parts = line.split_whitespace();
                let Some(hash) = parts.next() else {
                    continue;
                };
                let Some(file) = parts.next() else {
                    continue;
                };
                if parts.next().is_some() {
                    continue;
                }
                if is_hex64(hash) && file.trim_start_matches('*') == target {
                    return Some(hash.to_ascii_lowercase());
                }
            }
            None
        }
        None => {
            for line in text.lines() {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let mut parts = trimmed.split_whitespace();
                let Some(hash) = parts.next() else {
                    return None;
                };
                let second = parts.next();
                if parts.next().is_some() {
                    return None;
                }
                if is_hex64(hash) {
                    let _ = second;
                    return Some(hash.to_ascii_lowercase());
                }
                return None;
            }
            None
        }
    }
}

pub(crate) fn digest_to_hex(digest: impl AsRef<[u8]>) -> String {
    let mut hex = String::with_capacity(64);
    for byte in digest.as_ref() {
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

/// Sets executable permissions on Unix and atomically replaces `target_path` from `tmp_path`.
pub(crate) fn install_file_atomically(tmp_path: &Path, target_path: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let perms = std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(tmp_path, perms)
            .map_err(|e| format!("Failed setting executable bit on {}: {e}", target_path.display()))?;
    }

    #[cfg(windows)]
    if target_path.exists() {
        std::fs::remove_file(target_path)
            .map_err(|e| format!("Failed replacing {}: {e}", target_path.display()))?;
    }

    std::fs::rename(tmp_path, target_path)
        .map_err(|e| format!("Failed installing {}: {e}", target_path.display()))?;
    Ok(())
}

/// Extracts matching binary filenames from a `.zip` archive into `dest_dir` atomically.
pub fn extract_binaries_from_zip(
    zip_path: &Path,
    dest_dir: &Path,
    target_names: &[&str],
    cancel: &AtomicBool,
) -> Result<HashMap<String, PathBuf>, String> {
    if cancel.load(Ordering::SeqCst) {
        return Err("Cancelled".to_string());
    }
    std::fs::create_dir_all(dest_dir)
        .map_err(|e| format!("Failed to create bin directory {}: {e}", dest_dir.display()))?;

    let file = std::fs::File::open(zip_path)
        .map_err(|e| format!("Failed opening downloaded FFmpeg archive: {e}"))?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| format!("Failed reading downloaded FFmpeg zip archive: {e}"))?;

    let mut extracted = HashMap::new();
    for idx in 0..archive.len() {
        if cancel.load(Ordering::SeqCst) {
            return Err("Cancelled".to_string());
        }
        let mut entry = archive
            .by_index(idx)
            .map_err(|e| format!("Failed reading zip entry: {e}"))?;
        if entry.is_dir() {
            continue;
        }
        let Some(enclosed) = entry.enclosed_name() else {
            continue;
        };
        let Some(file_name) = enclosed.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let Some(&matched_name) = target_names.iter().find(|&&target| {
            if cfg!(windows) {
                file_name.eq_ignore_ascii_case(target)
            } else {
                file_name == target
            }
        }) else {
            continue;
        };

        if entry.size() > MAX_ARCHIVE_BYTES as u64 {
            return Err(format!("Zip entry {matched_name} exceeds size limit"));
        }

        let target_path = dest_dir.join(matched_name);
        let tmp_path = dest_dir.join(format!(".{matched_name}.tmp.{}", std::process::id()));
        let _tmp_guard = TempFileGuard(tmp_path.clone());

        {
            let mut out = std::fs::File::create(&tmp_path)
                .map_err(|e| format!("Failed creating temp file {}: {e}", tmp_path.display()))?;
            let mut buf = [0_u8; 64 * 1024];
            let mut total_written = 0_usize;
            loop {
                if cancel.load(Ordering::SeqCst) {
                    return Err("Cancelled".to_string());
                }
                let n = entry
                    .read(&mut buf)
                    .map_err(|e| format!("Failed extracting {matched_name}: {e}"))?;
                if n == 0 {
                    break;
                }
                total_written = total_written.saturating_add(n);
                if total_written > MAX_ARCHIVE_BYTES {
                    return Err(format!("Extracted {matched_name} exceeds size limit"));
                }
                std::io::Write::write_all(&mut out, &buf[..n])
                    .map_err(|e| format!("Failed writing {matched_name}: {e}"))?;
            }
        }

        install_file_atomically(&tmp_path, &target_path)?;
        extracted.insert(matched_name.to_string(), target_path);

        if extracted.len() == target_names.len() {
            break;
        }
    }

    if extracted.is_empty() {
        return Err("FFmpeg archive did not contain expected binary".to_string());
    }
    Ok(extracted)
}

async fn fetch_small_text(
    client: &reqwest::Client,
    url: &str,
    cancel: &AtomicBool,
) -> Result<String, String> {
    if cancel.load(Ordering::SeqCst) {
        return Err("Cancelled".to_string());
    }
    let mut response = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Failed fetching checksum from {url}: {e}"))?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("Checksum endpoint returned HTTP {}", status.as_u16()));
    }
    if let Some(len) = response.content_length() {
        if len > MAX_SUMS_BYTES as u64 {
            return Err("Checksum file exceeds size limit".to_string());
        }
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|e| format!("Failed reading checksum stream: {e}"))?
    {
        if cancel.load(Ordering::SeqCst) {
            return Err("Cancelled".to_string());
        }
        if bytes.len().saturating_add(chunk.len()) > MAX_SUMS_BYTES {
            return Err("Checksum file exceeds size limit".to_string());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

async fn download_stream_to_file<F>(
    client: &reqwest::Client,
    url: &str,
    dest_file: &Path,
    tool: &'static str,
    cancel: &AtomicBool,
    on_progress: &mut F,
) -> Result<(String, String), String>
where
    F: FnMut(&DownloadProgress),
{
    if cancel.load(Ordering::SeqCst) {
        return Err("Cancelled".to_string());
    }
    let mut response = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Failed to reach {tool} mirror: {e}"))?;
    let final_url = response.url().to_string();
    let status = response.status();
    if !status.is_success() {
        return Err(format!("{tool} mirror returned HTTP {}", status.as_u16()));
    }
    let total_bytes = response.content_length();
    if let Some(len) = total_bytes {
        if len > MAX_ARCHIVE_BYTES as u64 {
            return Err(format!("{tool} download exceeds {MAX_ARCHIVE_BYTES} byte limit"));
        }
    }

    let mut out = std::fs::File::create(dest_file)
        .map_err(|e| format!("Failed creating temp archive {}: {e}", dest_file.display()))?;
    let mut hasher = Sha256::new();
    let mut downloaded = 0_u64;
    let mut last_reported_bytes = 0_u64;
    let mut last_reported_at = Instant::now();

    let initial = DownloadProgress {
        tool,
        stage: "downloading",
        downloaded_bytes: 0,
        total_bytes,
    };
    set_current_ffmpeg_progress(Some(initial.clone()));
    on_progress(&initial);

    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|e| format!("Failed reading {tool} download stream: {e}"))?
    {
        if cancel.load(Ordering::SeqCst) {
            return Err("Cancelled".to_string());
        }
        let next_total = downloaded.saturating_add(chunk.len() as u64);
        if next_total > MAX_ARCHIVE_BYTES as u64 {
            return Err(format!("{tool} download exceeds {MAX_ARCHIVE_BYTES} byte limit"));
        }
        std::io::Write::write_all(&mut out, &chunk)
            .map_err(|e| format!("Failed writing temp {tool} download: {e}"))?;
        hasher.update(&chunk);
        downloaded = next_total;

        if downloaded.saturating_sub(last_reported_bytes) >= PROGRESS_STEP_BYTES
            || last_reported_at.elapsed() >= PROGRESS_STEP_INTERVAL
        {
            let p = DownloadProgress {
                tool,
                stage: "downloading",
                downloaded_bytes: downloaded,
                total_bytes,
            };
            set_current_ffmpeg_progress(Some(p.clone()));
            on_progress(&p);
            last_reported_bytes = downloaded;
            last_reported_at = Instant::now();
        }
    }

    if downloaded == 0 {
        return Err(format!("Downloaded {tool} archive was empty"));
    }

    let actual_sha = digest_to_hex(hasher.finalize());
    Ok((final_url, actual_sha))
}

async fn download_verify_and_extract_zip<F>(
    client: &reqwest::Client,
    zip_url: &str,
    checksum_url: Option<&str>,
    checksum_asset_name: Option<&str>,
    bin_dir: &Path,
    target_names: &[&str],
    cancel: &AtomicBool,
    on_progress: &mut F,
) -> Result<HashMap<String, PathBuf>, String>
where
    F: FnMut(&DownloadProgress),
{
    std::fs::create_dir_all(bin_dir)
        .map_err(|e| format!("Failed to create bin directory {}: {e}", bin_dir.display()))?;
    let tmp_zip = bin_dir.join(format!(".ffmpeg-download-{}.zip", std::process::id()));
    let _zip_guard = TempFileGuard(tmp_zip.clone());

    let (final_url, actual_sha) =
        download_stream_to_file(client, zip_url, &tmp_zip, "ffmpeg", cancel, on_progress).await?;

    let verify_p = DownloadProgress {
        tool: "ffmpeg",
        stage: "verifying",
        downloaded_bytes: 0,
        total_bytes: None,
    };
    set_current_ffmpeg_progress(Some(verify_p.clone()));
    on_progress(&verify_p);

    let resolved_sum_url = match checksum_url {
        Some(u) => u.to_string(),
        None => format!("{final_url}.sha256"),
    };
    let sums_text = fetch_small_text(client, &resolved_sum_url, cancel).await?;
    let expected_sha = parse_sha256_sum(&sums_text, checksum_asset_name)
        .ok_or_else(|| format!("SHA-256 checksum missing for {zip_url}"))?;
    if !actual_sha.eq_ignore_ascii_case(&expected_sha) {
        return Err("Downloaded FFmpeg failed SHA-256 verification".to_string());
    }

    let extract_p = DownloadProgress {
        tool: "ffmpeg",
        stage: "extracting",
        downloaded_bytes: 0,
        total_bytes: None,
    };
    set_current_ffmpeg_progress(Some(extract_p.clone()));
    on_progress(&extract_p);

    let zip_path_owned = tmp_zip.clone();
    let bin_dir_owned = bin_dir.to_path_buf();
    let targets_owned: Vec<String> = target_names.iter().map(|s| (*s).to_string()).collect();
    let cancel_flag = AtomicBool::new(cancel.load(Ordering::SeqCst));
    // Propagate cancellation synchronously isn't shared with AtomicBool::new; check before/after + extract quickly.
    if cancel.load(Ordering::SeqCst) {
        return Err("Cancelled".to_string());
    }
    let result = tokio::task::spawn_blocking(move || {
        let refs: Vec<&str> = targets_owned.iter().map(String::as_str).collect();
        extract_binaries_from_zip(&zip_path_owned, &bin_dir_owned, &refs, &cancel_flag)
    })
    .await
    .map_err(|e| format!("FFmpeg extraction task failed: {e}"))??;

    if cancel.load(Ordering::SeqCst) {
        return Err("Cancelled".to_string());
    }
    Ok(result)
}

async fn install_ffmpeg_platform<F>(
    client: &reqwest::Client,
    bin_dir: &Path,
    cancel: &AtomicBool,
    on_progress: &mut F,
) -> Result<InstalledFfmpeg, String>
where
    F: FnMut(&DownloadProgress),
{
    let os = std::env::consts::OS;
    let arch = std::env::consts::ARCH;

    match (os, arch) {
        ("windows", "x86_64") => {
            let primary = download_verify_and_extract_zip(
                client,
                "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip",
                Some("https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip.sha256"),
                None,
                bin_dir,
                &["ffmpeg.exe", "ffplay.exe"],
                cancel,
                on_progress,
            )
            .await;

            let map = match primary {
                Ok(m) => m,
                Err(err) if !cancel.load(Ordering::SeqCst) => download_verify_and_extract_zip(
                    client,
                    "https://github.com/yt-dlp/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl.zip",
                    Some("https://github.com/yt-dlp/FFmpeg-Builds/releases/download/latest/checksums.sha256"),
                    Some("ffmpeg-master-latest-win64-gpl.zip"),
                    bin_dir,
                    &["ffmpeg.exe", "ffplay.exe"],
                    cancel,
                    on_progress,
                )
                .await
                .map_err(|fallback_err| format!("{err}; fallback failed: {fallback_err}"))?,
                Err(err) => return Err(err),
            };

            let ffmpeg = map
                .get("ffmpeg.exe")
                .cloned()
                .ok_or_else(|| "FFmpeg archive missing ffmpeg.exe".to_string())?;
            Ok(InstalledFfmpeg {
                ffmpeg,
                ffplay: map.get("ffplay.exe").cloned(),
            })
        }
        ("windows", "aarch64") => {
            let map = download_verify_and_extract_zip(
                client,
                "https://github.com/yt-dlp/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-winarm64-gpl.zip",
                Some("https://github.com/yt-dlp/FFmpeg-Builds/releases/download/latest/checksums.sha256"),
                Some("ffmpeg-master-latest-winarm64-gpl.zip"),
                bin_dir,
                &["ffmpeg.exe", "ffplay.exe"],
                cancel,
                on_progress,
            )
            .await?;
            let ffmpeg = map
                .get("ffmpeg.exe")
                .cloned()
                .ok_or_else(|| "FFmpeg archive missing ffmpeg.exe".to_string())?;
            Ok(InstalledFfmpeg {
                ffmpeg,
                ffplay: map.get("ffplay.exe").cloned(),
            })
        }
        ("macos", "aarch64" | "x86_64") | ("linux", "x86_64" | "aarch64") => {
            let arch_slug = if arch == "aarch64" { "arm64" } else { "amd64" };
            let ffmpeg_url =
                format!("https://ffmpeg.martin-riedl.de/redirect/latest/{os}/{arch_slug}/release/ffmpeg.zip");
            let map = download_verify_and_extract_zip(
                client,
                &ffmpeg_url,
                None,
                None,
                bin_dir,
                &["ffmpeg"],
                cancel,
                on_progress,
            )
            .await?;
            let ffmpeg = map
                .get("ffmpeg")
                .cloned()
                .ok_or_else(|| "FFmpeg archive missing ffmpeg".to_string())?;

            let ffplay = if !cancel.load(Ordering::SeqCst) {
                let ffplay_url = format!(
                    "https://ffmpeg.martin-riedl.de/redirect/latest/{os}/{arch_slug}/release/ffplay.zip"
                );
                download_verify_and_extract_zip(
                    client,
                    &ffplay_url,
                    None,
                    None,
                    bin_dir,
                    &["ffplay"],
                    cancel,
                    on_progress,
                )
                .await
                .ok()
                .and_then(|m| m.get("ffplay").cloned())
            } else {
                None
            };

            Ok(InstalledFfmpeg { ffmpeg, ffplay })
        }
        _ => Err(format!(
            "Unsupported platform for automatic FFmpeg download: {os}/{arch}"
        )),
    }
}

/// Ensures `ffmpeg` (and `ffplay` where available) is installed under `<app_data_dir>/bin`.
///
/// Uses a single-flight async lock with a 50ms cancel-aware polling loop so concurrent
/// callers (e.g., startup bootstrap + LiveTV playback) share a single download without blocking cancel.
pub async fn ensure_ffmpeg_with_progress<F>(
    paths: &AppPaths,
    cancel: &AtomicBool,
    mut on_progress: F,
) -> Result<InstalledFfmpeg, String>
where
    F: FnMut(&DownloadProgress),
{
    let ffmpeg_target = managed_ffmpeg_path(paths);
    let ffplay_target = managed_ffplay_path(paths);
    if ffmpeg_target.is_file() {
        return Ok(InstalledFfmpeg {
            ffmpeg: ffmpeg_target,
            ffplay: ffplay_target.is_file().then_some(ffplay_target),
        });
    }

    let _lock = loop {
        if cancel.load(Ordering::SeqCst) {
            return Err("Cancelled".to_string());
        }
        if let Ok(guard) = FFMPEG_INSTALL_LOCK.try_lock() {
            break guard;
        }
        if let Some(progress) = current_ffmpeg_progress() {
            on_progress(&progress);
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    };

    if cancel.load(Ordering::SeqCst) {
        return Err("Cancelled".to_string());
    }
    if ffmpeg_target.is_file() {
        return Ok(InstalledFfmpeg {
            ffmpeg: ffmpeg_target,
            ffplay: ffplay_target.is_file().then_some(ffplay_target),
        });
    }

    let _progress_reset = ProgressResetGuard;
    crate::tls::initialize();
    let client = reqwest::Client::builder()
        .use_rustls_tls()
        .connect_timeout(Duration::from_secs(20))
        .timeout(Duration::from_secs(600))
        .user_agent("ORCA-Enterprise/2.0 (FfmpegInstaller)")
        .build()
        .map_err(|e| format!("Failed to initialize HTTP client: {e}"))?;

    install_ffmpeg_platform(&client, &managed_bin_dir(paths), cancel, &mut on_progress).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    #[test]
    fn parse_sha256_sum_handles_bare_hash_and_multiline_checksums() {
        let bare = "B9BBBB3ACECE000CBEEC994F856649354E52C773807841E78908374B24D658FD\n";
        assert_eq!(
            parse_sha256_sum(bare, None).as_deref(),
            Some("b9bbbb3acece000cbeec994f856649354e52c773807841e78908374b24d658fd")
        );

        let single_with_name =
            "1f66e9a690a7f1c9e60b012379f8869c11818d1797f45b21dbb2f2564ba61ae1  ffmpeg.zip\n";
        assert_eq!(
            parse_sha256_sum(single_with_name, None).as_deref(),
            Some("1f66e9a690a7f1c9e60b012379f8869c11818d1797f45b21dbb2f2564ba61ae1")
        );

        let multi = "\
38340170a79eac733adf3f26262b640ee8437fdf73ea714b43976a2e2b4aaf01  ffmpeg-master-latest-win32-gpl-shared.zip
e9d8a548362a830e2560427219fe67946c3700aad0b44e92ad050366f2dc14a5 *ffmpeg-master-latest-win64-gpl.zip
badhash  ffmpeg-master-latest-linux64-gpl.tar.xz
";
        assert_eq!(
            parse_sha256_sum(multi, Some("ffmpeg-master-latest-win64-gpl.zip")).as_deref(),
            Some("e9d8a548362a830e2560427219fe67946c3700aad0b44e92ad050366f2dc14a5")
        );
        assert_eq!(
            parse_sha256_sum(multi, Some("ffmpeg-master-latest-linux64-gpl.tar.xz")),
            None
        );
        assert_eq!(parse_sha256_sum("not-a-hash\n", None), None);
    }

    #[test]
    fn extract_binaries_from_zip_extracts_nested_bins_and_ignores_unrelated_files() {
        let dir = std::env::temp_dir().join(format!("orca-ffmpeg-zip-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let zip_path = dir.join("sample.zip");
        let dest_dir = dir.join("bin");

        {
            let file = std::fs::File::create(&zip_path).unwrap();
            let mut writer = zip::ZipWriter::new(file);
            let options = zip::write::SimpleFileOptions::default();

            writer.start_file("ffmpeg-7.1/README.txt", options).unwrap();
            writer.write_all(b"readme").unwrap();

            writer
                .start_file("ffmpeg-7.1/bin/ffmpeg.exe", options)
                .unwrap();
            writer.write_all(b"FAKE-FFMPEG-BIN").unwrap();

            writer
                .start_file("ffmpeg-7.1/bin/ffplay.exe", options)
                .unwrap();
            writer.write_all(b"FAKE-FFPLAY-BIN").unwrap();

            writer.finish().unwrap();
        }

        let cancel = AtomicBool::new(false);
        let extracted =
            extract_binaries_from_zip(&zip_path, &dest_dir, &["ffmpeg.exe", "ffplay.exe"], &cancel)
                .expect("zip extraction should succeed");

        assert_eq!(extracted.len(), 2);
        assert_eq!(
            std::fs::read(extracted.get("ffmpeg.exe").unwrap()).unwrap(),
            b"FAKE-FFMPEG-BIN"
        );
        assert_eq!(
            std::fs::read(extracted.get("ffplay.exe").unwrap()).unwrap(),
            b"FAKE-FFPLAY-BIN"
        );
        assert!(!dest_dir.join("README.txt").exists());

        // Missing target binary should return an error.
        let missing = extract_binaries_from_zip(&zip_path, &dest_dir, &["nonexistent"], &cancel);
        assert!(missing.is_err());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn managed_ffmpeg_and_ffplay_paths_resolve_inside_bin_dir() {
        let base = PathBuf::from("/tmp/orca-ffmpeg-paths");
        let paths = AppPaths::from_data_dir(base.clone());
        let expected_ffmpeg = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };
        let expected_ffplay = if cfg!(windows) { "ffplay.exe" } else { "ffplay" };
        assert_eq!(
            managed_ffmpeg_path(&paths),
            base.join("bin").join(expected_ffmpeg)
        );
        assert_eq!(
            managed_ffplay_path(&paths),
            base.join("bin").join(expected_ffplay)
        );
    }
}
