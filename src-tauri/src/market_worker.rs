//! Persistent Python worker over line-delimited JSON. Never spawn per request.
use serde_json::{json, Value};
use std::process::Stdio;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::Mutex;

struct Process {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    sequence: u64,
}

pub struct MarketWorker {
    process: Mutex<Option<Process>>,
}

impl MarketWorker {
    pub fn new() -> Self {
        Self { process: Mutex::new(None) }
    }

    async fn start() -> Result<Process, String> {
        let mut command = if cfg!(debug_assertions) {
            let bundled = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("binaries")
                .join(format!("orca-market-worker-{}-pc-windows-msvc.exe", std::env::consts::ARCH));
            if bundled.is_file() {
                Command::new(bundled)
            } else {
            let python = std::env::var("ORCA_PYTHON").unwrap_or_else(|_| "python".into());
            let source = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../python");
            let package_path = std::env::var_os("ORCA_MARKET_PYTHON_PATH")
                .map(std::path::PathBuf::from)
                .unwrap_or(source);
            let mut paths = vec![package_path];
            if let Some(existing) = std::env::var_os("PYTHONPATH") {
                paths.extend(std::env::split_paths(&existing));
            }
            let python_path = std::env::join_paths(paths).map_err(|e| e.to_string())?;
            let mut cmd = Command::new(python);
            cmd.args(["-u", "-m", "orca_market.worker"])
                .env("PYTHONPATH", python_path);
            cmd
            }
        } else {
            let binary = std::env::current_exe()
                .map_err(|e| e.to_string())?
                .with_file_name("orca-market-worker.exe");
            if !binary.is_file() {
                return Err(format!("Bundled Python worker missing: {}", binary.display()));
            }
            Command::new(binary)
        };
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.as_std_mut().creation_flags(0x08000000); // CREATE_NO_WINDOW
        }
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| format!("Python worker failed to start: {e}"))?;
        Ok(Process {
            input: child.stdin.take().ok_or("Missing worker stdin")?,
            output: BufReader::new(child.stdout.take().ok_or("Missing worker stdout")?),
            child,
            sequence: 0,
        })
    }

    pub async fn request(&self, method: &str, params: Value) -> Result<Value, String> {
        const METHODS: &[&str] = &[
            "ping",
            "price",
            "prices",
            "candles",
            "orderbook",
            "tape",
            "fear_greed",
            "macro_indicators",
        ];
        if !METHODS.contains(&method) {
            return Err("Unsupported market method".into());
        }
        let mut guard = self.process.lock().await;
        if guard.is_none() {
            *guard = Some(Self::start().await?);
        }
        let process = guard.as_mut().unwrap();
        process.sequence += 1;
        let id = process.sequence;
        let result = tokio::time::timeout(std::time::Duration::from_secs(20), async {
            let payload = json!({"id": id, "method": method, "params": params}).to_string();
            process.input.write_all(payload.as_bytes()).await.map_err(|e| e.to_string())?;
            process.input.write_all(b"\n").await.map_err(|e| e.to_string())?;
            process.input.flush().await.map_err(|e| e.to_string())?;
            let mut line = String::new();
            if process.output.read_line(&mut line).await.map_err(|e| e.to_string())? == 0 {
                return Err("Python worker closed stdout".into());
            }
            let response: Value = serde_json::from_str(&line).map_err(|e| e.to_string())?;
            if response["id"] != id {
                return Err("Python worker response ID mismatch".into());
            }
            if response["ok"] != true {
                return Err(response["error"].as_str().unwrap_or("Python worker error").into());
            }
            Ok::<Value, String>(response["data"].clone())
        }).await;
        match result {
            Ok(Ok(data)) => Ok(data),
            Ok(Err(error)) => {
                // Provider errors keep worker alive; transport errors restart on the next request.
                if error.contains("stdout") || error.contains("mismatch") || error.contains("Broken pipe") {
                    let _ = process.child.kill().await;
                    *guard = None;
                }
                Err(error)
            }
            Err(_) => {
                let _ = process.child.kill().await;
                *guard = None;
                Err("Python market worker timed out".into())
            }
        }
    }
}
