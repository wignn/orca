use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use sha2::{Digest, Sha256};

use crate::paths::AppPaths;

const YTDLP_RELEASE_BASE: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download";
const MAX_SUMS_BYTES: usize = 1024 * 1024;
const MAX_YTDLP_BYTES: usize = 80 * 1024 * 1024;

/// Returns the managed per-user `yt-dlp` binary path inside `<app_data_dir>/bin`.
pub fn managed_ytdlp_path(paths: &AppPaths) -> PathBuf {
    let bin_name = if cfg!(windows) {
        "yt-dlp.exe"
    } else {
        "yt-dlp"
    };
    paths.app_data_dir().join("bin").join(bin_name)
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
    for line in sums_text.lines() {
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
        if hash.len() == 64
            && hash.chars().all(|c| c.is_ascii_hexdigit())
            && file.trim_start_matches('*') == asset_name
        {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

/// Verifies `bytes` against an expected 64-char hex SHA-256 digest.
pub fn verify_sha256_hex(bytes: &[u8], expected_hex: &str) -> bool {
    let expected = expected_hex.trim();
    if expected.len() != 64 || !expected.chars().all(|c| c.is_ascii_hexdigit()) {
        return false;
    }
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(64);
    for byte in digest {
        let _ = write!(&mut hex, "{byte:02x}");
    }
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

/// Downloads the official standalone `yt-dlp` release binary, verifies its SHA-256 digest against
/// `SHA2-256SUMS`, sets executable permissions, and atomically installs it under `<app_data_dir>/bin`.
pub async fn download_official_ytdlp_with_cancel(
    paths: &AppPaths,
    cancel: &AtomicBool,
) -> Result<PathBuf, String> {
    if cancel.load(Ordering::SeqCst) {
        return Err("Cancelled".to_string());
    }
    let asset = official_asset_name()?;

    crate::tls::initialize();
    let client = reqwest::Client::builder()
        .use_rustls_tls()
        .timeout(Duration::from_secs(90))
        .user_agent("ORCA-Enterprise/2.0 (YtDlpInstaller)")
        .build()
        .map_err(|e| format!("Failed to initialize HTTP client: {e}"))?;

    let sums_url = format!("{YTDLP_RELEASE_BASE}/SHA2-256SUMS");
    let sums_bytes = fetch_bytes_with_cancel(&client, &sums_url, MAX_SUMS_BYTES, cancel).await?;
    let sums_text = String::from_utf8_lossy(&sums_bytes);
    let expected_sha = parse_sha256_for_asset(&sums_text, asset)
        .ok_or_else(|| format!("Official SHA2-256SUMS missing entry for {asset}"))?;

    let bin_url = format!("{YTDLP_RELEASE_BASE}/{asset}");
    let bin_bytes = fetch_bytes_with_cancel(&client, &bin_url, MAX_YTDLP_BYTES, cancel).await?;

    if cancel.load(Ordering::SeqCst) {
        return Err("Cancelled".to_string());
    }
    if !verify_sha256_hex(&bin_bytes, &expected_sha) {
        return Err("Downloaded yt-dlp failed SHA-256 verification".to_string());
    }

    let target_path = managed_ytdlp_path(paths);
    if let Some(parent) = target_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create bin directory {}: {e}", parent.display()))?;
    }
    let tmp_path = target_path.with_file_name(format!("yt-dlp.tmp.{}", std::process::id()));

    let write_res = (|| -> Result<(), String> {
        std::fs::write(&tmp_path, &bin_bytes)
            .map_err(|e| format!("Failed writing temp yt-dlp binary: {e}"))?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let perms = std::fs::Permissions::from_mode(0o755);
            std::fs::set_permissions(&tmp_path, perms)
                .map_err(|e| format!("Failed setting executable bit on yt-dlp: {e}"))?;
        }

        if cancel.load(Ordering::SeqCst) {
            return Err("Cancelled".to_string());
        }

        std::fs::rename(&tmp_path, &target_path)
            .map_err(|e| format!("Failed installing yt-dlp binary: {e}"))?;
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(err);
    }

    Ok(target_path)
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
}
