use std::path::Path;
use std::process::ExitCode;

use orca_core::updater::{
    parse_manifest_for_update, verify_minisign_signature, UpdateCheckResult, ORCA_MINISIGN_PUBKEY,
};
use serde_json::Value;

fn print_usage() {
    eprintln!(
        "Usage:\n  orca-release-verify sig <artifact-path> <sig-path> [--pubkey <b64>]\n  orca-release-verify manifest <latest.json> <baseline-version>"
    );
}

fn verify_sig(args: &[String]) -> Result<String, String> {
    if args.len() < 2 {
        return Err("Missing <artifact-path> and <sig-path>".to_string());
    }
    let artifact_path = Path::new(&args[0]);
    let sig_path = Path::new(&args[1]);
    let mut pubkey = ORCA_MINISIGN_PUBKEY.to_string();

    let mut i = 2usize;
    while i < args.len() {
        if args[i] == "--pubkey" {
            let Some(val) = args.get(i + 1) else {
                return Err("--pubkey requires a value".to_string());
            };
            pubkey = val.clone();
            i += 2;
        } else {
            return Err(format!("Unexpected argument: {}", args[i]));
        }
    }

    let payload = std::fs::read(artifact_path)
        .map_err(|e| format!("Failed reading artifact {}: {e}", artifact_path.display()))?;
    let signature = std::fs::read_to_string(sig_path)
        .map_err(|e| format!("Failed reading signature {}: {e}", sig_path.display()))?;

    verify_minisign_signature(&pubkey, &signature, &payload)?;
    Ok(format!(
        "Verified signature for {} ({} bytes)",
        artifact_path.display(),
        payload.len()
    ))
}

fn verify_manifest(args: &[String]) -> Result<String, String> {
    if args.len() != 2 {
        return Err("Expected <latest.json> <baseline-version>".to_string());
    }
    let manifest_path = Path::new(&args[0]);
    let baseline = &args[1];

    let raw = std::fs::read_to_string(manifest_path)
        .map_err(|e| format!("Failed reading manifest {}: {e}", manifest_path.display()))?;
    let json: Value = serde_json::from_str(&raw)
        .map_err(|e| format!("Invalid manifest JSON {}: {e}", manifest_path.display()))?;

    match parse_manifest_for_update(&json, baseline)? {
        UpdateCheckResult::Available(info) => Ok(format!(
            "Verified manifest v{} for current platform -> {}",
            info.version, info.download_url
        )),
        UpdateCheckResult::UpToDate {
            current_version,
            latest_version,
        } => Err(format!(
            "Manifest version {:?} is not newer than baseline {}",
            latest_version, current_version
        )),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        print_usage();
        return ExitCode::from(2);
    }

    let result = match args[0].as_str() {
        "sig" => verify_sig(&args[1..]),
        "manifest" => verify_manifest(&args[1..]),
        "--help" | "-h" | "help" => {
            print_usage();
            return ExitCode::SUCCESS;
        }
        other => Err(format!("Unknown subcommand '{other}'")),
    };

    match result {
        Ok(msg) => {
            println!("{msg}");
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}
