use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use aws_lc_rs::signature::{UnparsedPublicKey, ED25519};
use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use reqwest::header::ACCEPT;
use semver::Version;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::Url;

pub const ORCA_RELEASE_MANIFEST_URL: &str =
    "https://github.com/wignn/orca-enterprise-releases/releases/latest/download/latest.json";

/// Public minisign key matching `tauri.conf.json` (`plugins.updater.pubkey`).
pub const ORCA_MINISIGN_PUBKEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEVGNkQxRDgxMjcwN0RCRjMKUldUejJ3Y25nUjF0NzFnS3NQMmxrb3MzZndCa01DaGVFRFdYNjNvUFZBSitHWEtlTWJmcUZnQ1cK";

const MAX_MANIFEST_BYTES: usize = 512 * 1024;
const MAX_INSTALLER_BYTES: usize = 250 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateInfo {
    pub version: String,
    pub notes: String,
    pub pub_date: Option<String>,
    pub download_url: String,
    pub signature: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateCheckResult {
    UpToDate {
        current_version: String,
        latest_version: Option<String>,
    },
    Available(UpdateInfo),
}

// RFC 7693 BLAKE2b-512 (unkeyed, 64-byte digest) for Minisign "ED" pre-hashed signatures.
const BLAKE2B_IV: [u64; 8] = [
    0x6a09_e667_f3bc_c908,
    0xbb67_ae85_84ca_a73b,
    0x3c6e_f372_fe94_f82b,
    0xa54f_f53a_5f1d_36f1,
    0x510e_527f_ade6_82d1,
    0x9b05_688c_2b3e_6c1f,
    0x1f83_d9ab_fb41_bd6b,
    0x5be0_cd19_137e_2179,
];

const BLAKE2B_SIGMA: [[usize; 16]; 12] = [
    [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
    [14, 10, 4, 8, 9, 15, 13, 6, 1, 12, 0, 2, 11, 7, 5, 3],
    [11, 8, 12, 0, 5, 2, 15, 13, 10, 14, 3, 6, 7, 1, 9, 4],
    [7, 9, 3, 1, 13, 12, 11, 14, 2, 6, 5, 10, 4, 0, 15, 8],
    [9, 0, 5, 7, 2, 4, 10, 15, 14, 1, 11, 12, 6, 8, 3, 13],
    [2, 12, 6, 10, 0, 11, 8, 3, 4, 13, 7, 5, 15, 14, 1, 9],
    [12, 5, 1, 15, 14, 13, 4, 10, 0, 7, 6, 3, 9, 2, 8, 11],
    [13, 11, 7, 14, 12, 1, 3, 9, 5, 0, 15, 4, 8, 6, 2, 10],
    [6, 15, 14, 9, 11, 3, 0, 8, 12, 2, 13, 7, 1, 4, 10, 5],
    [10, 2, 8, 4, 7, 6, 1, 5, 15, 11, 9, 14, 3, 12, 13, 0],
    [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
    [14, 10, 4, 8, 9, 15, 13, 6, 1, 12, 0, 2, 11, 7, 5, 3],
];

fn blake2b_compress(h: &mut [u64; 8], block: &[u8; 128], t0: u64, t1: u64, last: bool) {
    let mut v = [0u64; 16];
    v[..8].copy_from_slice(h);
    v[8..].copy_from_slice(&BLAKE2B_IV);
    v[12] ^= t0;
    v[13] ^= t1;
    if last {
        v[14] = !v[14];
    }

    let mut m = [0u64; 16];
    for (i, chunk) in block.chunks_exact(8).enumerate() {
        m[i] = u64::from_le_bytes([
            chunk[0], chunk[1], chunk[2], chunk[3], chunk[4], chunk[5], chunk[6], chunk[7],
        ]);
    }

    let mut g = |a: usize, b: usize, c: usize, d: usize, x: u64, y: u64| {
        v[a] = v[a].wrapping_add(v[b]).wrapping_add(x);
        v[d] = (v[d] ^ v[a]).rotate_right(32);
        v[c] = v[c].wrapping_add(v[d]);
        v[b] = (v[b] ^ v[c]).rotate_right(24);
        v[a] = v[a].wrapping_add(v[b]).wrapping_add(y);
        v[d] = (v[d] ^ v[a]).rotate_right(16);
        v[c] = v[c].wrapping_add(v[d]);
        v[b] = (v[b] ^ v[c]).rotate_right(63);
    };

    for s in BLAKE2B_SIGMA {
        g(0, 4, 8, 12, m[s[0]], m[s[1]]);
        g(1, 5, 9, 13, m[s[2]], m[s[3]]);
        g(2, 6, 10, 14, m[s[4]], m[s[5]]);
        g(3, 7, 11, 15, m[s[6]], m[s[7]]);
        g(0, 5, 10, 15, m[s[8]], m[s[9]]);
        g(1, 6, 11, 12, m[s[10]], m[s[11]]);
        g(2, 7, 8, 13, m[s[12]], m[s[13]]);
        g(3, 4, 9, 14, m[s[14]], m[s[15]]);
    }

    for i in 0..8 {
        h[i] ^= v[i] ^ v[i + 8];
    }
}

pub fn blake2b_512(data: &[u8]) -> [u8; 64] {
    let mut h = BLAKE2B_IV;
    h[0] ^= 0x0101_0040; // fanout=1, depth=1, outlen=64

    let mut offset = 0usize;
    while data.len().saturating_sub(offset) > 128 {
        let mut block = [0u8; 128];
        block.copy_from_slice(&data[offset..offset + 128]);
        offset += 128;
        let t0 = offset as u64;
        blake2b_compress(&mut h, &block, t0, 0, false);
    }

    let mut last_block = [0u8; 128];
    let rem = &data[offset..];
    last_block[..rem.len()].copy_from_slice(rem);
    let t0 = data.len() as u64;
    blake2b_compress(&mut h, &last_block, t0, 0, true);

    let mut out = [0u8; 64];
    for (i, word) in h.iter().enumerate() {
        out[i * 8..(i + 1) * 8].copy_from_slice(&word.to_le_bytes());
    }
    out
}

fn extract_minisign_payload(raw_or_b64: &str) -> Result<Vec<u8>, String> {
    let trimmed = raw_or_b64.trim();
    if trimmed.is_empty() {
        return Err("Empty minisign input".to_string());
    }

    // Input may either be a multi-line minisign text block, a base64-encoded minisign file
    // (Tauri convention for updater pubkey/signature), or a direct base64 payload line.
    if trimmed.starts_with("untrusted comment:") {
        let lines: Vec<&str> = trimmed
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        if lines.len() >= 2 {
            return STANDARD
                .decode(lines[1])
                .map_err(|e| format!("Invalid minisign base64 payload line: {e}"));
        }
        return Err("Malformed multi-line minisign block".to_string());
    }

    let decoded_outer = STANDARD
        .decode(trimmed)
        .map_err(|e| format!("Invalid base64 encoding in minisign field: {e}"))?;

    if let Ok(as_utf8) = std::str::from_utf8(&decoded_outer) {
        let lines: Vec<&str> = as_utf8
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        if lines.len() >= 2 && lines[0].starts_with("untrusted comment:") {
            return STANDARD
                .decode(lines[1])
                .map_err(|e| format!("Invalid inner minisign base64 line: {e}"));
        }
    }

    Ok(decoded_outer)
}

pub fn verify_minisign_signature(
    pubkey_b64: &str,
    signature_b64: &str,
    payload: &[u8],
) -> Result<(), String> {
    let pub_raw = extract_minisign_payload(pubkey_b64)?;
    if pub_raw.len() != 42 {
        return Err(format!("Unexpected minisign public key length: {}", pub_raw.len()));
    }
    if &pub_raw[0..2] != b"Ed" {
        return Err("Unsupported minisign public key algorithm".to_string());
    }
    let pub_key_id = &pub_raw[2..10];
    let pk_bytes = &pub_raw[10..42];

    let sig_raw = extract_minisign_payload(signature_b64)?;
    if sig_raw.len() != 74 {
        return Err(format!("Unexpected minisign signature length: {}", sig_raw.len()));
    }
    let sig_alg = &sig_raw[0..2];
    if sig_alg != b"Ed" && sig_alg != b"ED" {
        return Err("Unsupported minisign signature algorithm".to_string());
    }
    let sig_key_id = &sig_raw[2..10];
    if sig_key_id != pub_key_id {
        return Err("Minisign signature key ID mismatch".to_string());
    }
    let ed_sig = &sig_raw[10..74];

    let verifier = UnparsedPublicKey::new(&ED25519, pk_bytes);
    if sig_alg == b"ED" {
        let digest = blake2b_512(payload);
        verifier
            .verify(&digest, ed_sig)
            .map_err(|_| "Minisign signature verification failed (pre-hashed)".to_string())
    } else {
        verifier
            .verify(payload, ed_sig)
            .map_err(|_| "Minisign signature verification failed".to_string())
    }
}

fn current_platform_keys() -> &'static [&'static str] {
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    {
        &["windows-x86_64", "windows-x86_64-nsis"]
    }
    #[cfg(all(target_os = "windows", target_arch = "aarch64"))]
    {
        &["windows-aarch64", "windows-aarch64-nsis", "windows-x86_64"]
    }
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        &["linux-x86_64", "linux-x86_64-appimage"]
    }
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    {
        &["linux-aarch64", "linux-aarch64-appimage"]
    }
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        &["darwin-aarch64", "darwin-universal"]
    }
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    {
        &["darwin-x86_64", "darwin-universal"]
    }
    #[cfg(not(any(
        all(target_os = "windows", any(target_arch = "x86_64", target_arch = "aarch64")),
        all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")),
        all(target_os = "macos", any(target_arch = "x86_64", target_arch = "aarch64")),
    )))]
    {
        &["windows-x86_64", "linux-x86_64"]
    }
}

fn parse_clean_semver(raw: &str) -> Result<Version, String> {
    let cleaned = raw.trim().trim_start_matches(['v', 'V']);
    Version::parse(cleaned).map_err(|e| format!("Invalid version '{raw}': {e}"))
}

pub fn parse_manifest_for_update(
    manifest_json: &Value,
    current_version: &str,
) -> Result<UpdateCheckResult, String> {
    let obj = manifest_json
        .as_object()
        .ok_or_else(|| "Release manifest must be a JSON object".to_string())?;
    let latest_raw = obj
        .get("version")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Release manifest missing version".to_string())?;

    let current = parse_clean_semver(current_version)?;
    let latest = parse_clean_semver(latest_raw)?;

    if latest <= current {
        return Ok(UpdateCheckResult::UpToDate {
            current_version: current.to_string(),
            latest_version: Some(latest.to_string()),
        });
    }

    let platforms = obj
        .get("platforms")
        .and_then(Value::as_object)
        .ok_or_else(|| "Release manifest missing platforms map".to_string())?;

    let mut matched = None;
    for key in current_platform_keys() {
        if let Some(entry) = platforms.get(*key).and_then(Value::as_object) {
            matched = Some(entry);
            break;
        }
    }
    let platform_entry = matched.ok_or_else(|| {
        format!(
            "Release v{latest} has no package entry for current platform ({})",
            current_platform_keys().join(", ")
        )
    })?;

    let download_url = platform_entry
        .get("url")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|u| !u.is_empty())
        .ok_or_else(|| "Platform release entry missing download url".to_string())?
        .to_string();
    let signature = platform_entry
        .get("signature")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Platform release entry missing minisign signature".to_string())?
        .to_string();

    let notes = obj
        .get("notes")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let pub_date = obj
        .get("pub_date")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    Ok(UpdateCheckResult::Available(UpdateInfo {
        version: latest.to_string(),
        notes,
        pub_date,
        download_url,
        signature,
    }))
}

fn updater_http_client() -> Result<&'static reqwest::Client, String> {
    static CLIENT: OnceLock<Result<reqwest::Client, String>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            crate::tls::initialize();
            reqwest::Client::builder()
                .use_rustls_tls()
                .connect_timeout(Duration::from_secs(20))
                .user_agent(concat!("ORCA-Enterprise/", env!("CARGO_PKG_VERSION")))
                .build()
                .map_err(|e| format!("Failed to initialize updater HTTP client: {e}"))
        })
        .as_ref()
        .map_err(Clone::clone)
}

pub async fn check_for_updates(current_version: &str) -> Result<UpdateCheckResult, String> {
    let client = updater_http_client()?;
    let mut response = client
        .get(ORCA_RELEASE_MANIFEST_URL)
        .header(ACCEPT, "application/json")
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .map_err(|e| format!("Failed to fetch release manifest: {e}"))?;

    if !response.status().is_success() {
        return Err(format!(
            "Release check returned HTTP {}",
            response.status().as_u16()
        ));
    }

    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|e| format!("Failed reading release manifest: {e}"))?
    {
        if body.len().saturating_add(chunk.len()) > MAX_MANIFEST_BYTES {
            return Err("Release manifest exceeded size limit".to_string());
        }
        body.extend_from_slice(&chunk);
    }

    let manifest: Value =
        serde_json::from_slice(&body).map_err(|e| format!("Invalid release manifest JSON: {e}"))?;
    parse_manifest_for_update(&manifest, current_version)
}

pub async fn download_and_verify_update_with_progress<F>(
    info: &UpdateInfo,
    dest_dir: &Path,
    mut on_progress: F,
) -> Result<PathBuf, String>
where
    F: FnMut(u64, Option<u64>),
{
    let parsed_url =
        Url::parse(&info.download_url).map_err(|e| format!("Invalid update URL: {e}"))?;
    if !parsed_url.scheme().eq_ignore_ascii_case("https") {
        return Err("Update download URL must use HTTPS".to_string());
    }

    std::fs::create_dir_all(dest_dir)
        .map_err(|e| format!("Failed to create updater directory: {e}"))?;

    let client = updater_http_client()?;
    let mut response = client
        .get(parsed_url.clone())
        .timeout(Duration::from_secs(300))
        .send()
        .await
        .map_err(|e| format!("Failed downloading update package: {e}"))?;

    if !response.status().is_success() {
        return Err(format!(
            "Update download returned HTTP {}",
            response.status().as_u16()
        ));
    }

    let total = response.content_length();
    if let Some(len) = total {
        if len > MAX_INSTALLER_BYTES as u64 {
            return Err(format!(
                "Update installer exceeds {} MiB safety limit",
                MAX_INSTALLER_BYTES / (1024 * 1024)
            ));
        }
    }
    on_progress(0, total);

    let mut bytes = Vec::new();
    let mut last_reported = 0u64;
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|e| format!("Failed reading update package stream: {e}"))?
    {
        if bytes.len().saturating_add(chunk.len()) > MAX_INSTALLER_BYTES {
            return Err("Update installer exceeded size safety limit".to_string());
        }
        bytes.extend_from_slice(&chunk);
        let downloaded = bytes.len() as u64;
        if downloaded.saturating_sub(last_reported) >= 65_536 {
            last_reported = downloaded;
            on_progress(downloaded, total);
        }
    }
    on_progress(bytes.len() as u64, total.or(Some(bytes.len() as u64)));

    verify_minisign_signature(ORCA_MINISIGN_PUBKEY, &info.signature, &bytes)?;

    let raw_name = parsed_url
        .path_segments()
        .and_then(|mut s| s.next_back())
        .filter(|s| !s.is_empty())
        .unwrap_or("orca-update-installer.bin");
    let clean_name: String = raw_name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let out_path = dest_dir.join(format!("v{}-{clean_name}", info.version));
    std::fs::write(&out_path, &bytes)
        .map_err(|e| format!("Failed writing verified installer to {}: {e}", out_path.display()))?;
    Ok(out_path)
}

#[allow(dead_code)] // Convenience wrapper alongside `download_and_verify_update_with_progress`.
pub async fn download_and_verify_update(info: &UpdateInfo, dest_dir: &Path) -> Result<PathBuf, String> {
    download_and_verify_update_with_progress(info, dest_dir, |_, _| {}).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};
    use serde_json::json;

    #[test]
    fn verify_minisign_signature_accepts_valid_ed_and_prehashed_and_rejects_tamper() {
        let key_pair = Ed25519KeyPair::generate().expect("generate ed25519 keypair");
        let pk_bytes = key_pair.public_key().as_ref();
        assert_eq!(pk_bytes.len(), 32);
        let key_id: [u8; 8] = [0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88];

        let mut pub_blob = Vec::with_capacity(42);
        pub_blob.extend_from_slice(b"Ed");
        pub_blob.extend_from_slice(&key_id);
        pub_blob.extend_from_slice(pk_bytes);
        let pub_file = format!(
            "untrusted comment: test pubkey\n{}\n",
            STANDARD.encode(&pub_blob)
        );
        let pub_b64 = STANDARD.encode(pub_file.as_bytes());

        let payload = b"orca-enterprise-native-release-binary-payload";

        // 1. Pre-hashed ("ED") minisign signature over blake2b-512
        let digest = blake2b_512(payload);
        let ed_pre_sig = key_pair.sign(&digest);
        let mut sig_pre_blob = Vec::with_capacity(74);
        sig_pre_blob.extend_from_slice(b"ED");
        sig_pre_blob.extend_from_slice(&key_id);
        sig_pre_blob.extend_from_slice(ed_pre_sig.as_ref());
        let sig_pre_file = format!(
            "untrusted comment: signature\n{}\ntrusted comment: timestamp\nAAAA\n",
            STANDARD.encode(&sig_pre_blob)
        );
        let sig_pre_b64 = STANDARD.encode(sig_pre_file.as_bytes());
        verify_minisign_signature(&pub_b64, &sig_pre_b64, payload)
            .expect("valid ED prehashed signature must pass");
        verify_minisign_signature(&pub_file, &sig_pre_file, payload)
            .expect("raw multi-line minisign text block must also pass");

        // 2. Legacy ("Ed") minisign signature directly over payload
        let ed_raw_sig = key_pair.sign(payload);
        let mut sig_raw_blob = Vec::with_capacity(74);
        sig_raw_blob.extend_from_slice(b"Ed");
        sig_raw_blob.extend_from_slice(&key_id);
        sig_raw_blob.extend_from_slice(ed_raw_sig.as_ref());
        let sig_raw_b64 = STANDARD.encode(&sig_raw_blob);
        verify_minisign_signature(&pub_b64, &sig_raw_b64, payload)
            .expect("valid Ed raw signature must pass");

        // 3. Reject tampered payload
        assert!(verify_minisign_signature(&pub_b64, &sig_pre_b64, b"tampered-payload").is_err());

        // 4. Reject mismatched key ID
        let mut bad_id_sig = sig_pre_blob.clone();
        bad_id_sig[2] ^= 0xff;
        assert!(
            verify_minisign_signature(&pub_b64, &STANDARD.encode(&bad_id_sig), payload).is_err()
        );
    }

    #[test]
    fn parse_manifest_for_update_compares_semver_and_selects_platform() {
        let pkey = current_platform_keys()[0];
        let manifest = json!({
            "version": "v3.1.0",
            "notes": "- Native release\n- Minisign check",
            "pub_date": "2026-12-18T00:00:00Z",
            "platforms": {
                (pkey): {
                    "url": "https://github.com/wignn/orca-enterprise-releases/releases/download/v3.1.0/orca.exe",
                    "signature": "c2ln"
                }
            }
        });

        let avail = parse_manifest_for_update(&manifest, "3.0.2").expect("available update");
        match avail {
            UpdateCheckResult::Available(info) => {
                assert_eq!(info.version, "3.1.0");
                assert!(info.download_url.starts_with("https://"));
                assert_eq!(info.signature, "c2ln");
            }
            UpdateCheckResult::UpToDate { .. } => panic!("expected available update"),
        }

        let up_to_date =
            parse_manifest_for_update(&manifest, "3.1.0").expect("same version should be up-to-date");
        assert!(matches!(up_to_date, UpdateCheckResult::UpToDate { .. }));
    }
}
