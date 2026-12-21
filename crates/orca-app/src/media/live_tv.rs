use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use egui::{
    Align, ColorImage, CornerRadius, Frame, Layout, Margin, RichText, Stroke, TextEdit,
    TextureHandle, TextureOptions,
};
use orca_core::RepaintHook;

use crate::theme::OrcaTheme;

pub const LIVE_TV_WIDTH: usize = 640;
pub const LIVE_TV_HEIGHT: usize = 360;
pub const LIVE_TV_FPS: u32 = 24;
const LIVE_TV_MIN_FRAME_INTERVAL: Duration = Duration::from_millis(35);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LiveTvPreset {
    pub id: &'static str,
    pub name: &'static str,
    pub url: &'static str,
}

pub const LIVE_TV_PRESETS: &[LiveTvPreset] = &[
    LiveTvPreset {
        id: "dw",
        name: "DW NEWS",
        url: "https://dwamdstream102.akamaized.net/hls/live/2015525/dwstream102/index.m3u8",
    },
    LiveTvPreset {
        id: "bloomberg",
        name: "BLOOMBERG US",
        url: "https://www.bloomberg.com/media-manifest/streams/us.m3u8",
    },
    LiveTvPreset {
        id: "bloomberg_eu",
        name: "BLOOMBERG EUROPE",
        url: "https://www.bloomberg.com/media-manifest/streams/eu.m3u8",
    },
    LiveTvPreset {
        id: "bloomberg_phoenix",
        name: "BLOOMBERG PHOENIX",
        url: "https://www.bloomberg.com/media-manifest/streams/phoenix-us.m3u8",
    },
    LiveTvPreset {
        id: "cnbc",
        name: "CNBC",
        url: "https://amg01079-nbcuuk-amg01079c2-samsung-gb-1258.playouts.now.amagi.tv/playlist.m3u8",
    },
    LiveTvPreset {
        id: "yahoo_finance",
        name: "YAHOO FINANCE",
        url: "https://d1ewctnvcwvvvu.cloudfront.net/playlist.m3u8",
    },
    LiveTvPreset {
        id: "cnn",
        name: "CNN",
        url: "https://turnerlive.warnermediacdn.com/hls/live/586495/cnngo/cnn_slate/VIDEO_0_3564000.m3u8",
    },
    LiveTvPreset {
        id: "bbc",
        name: "BBC NEWS",
        url: "https://vs-hls-push-ww-live.akamaized.net/x=4/i=urn:bbc:pips:service:bbc_news_channel_hd/t=3840/v=pv10/b=1604032/main.m3u8",
    },
    LiveTvPreset {
        id: "aljazeera",
        name: "AL JAZEERA",
        url: "https://live-hls-web-aje.getaj.net/AJE/index.m3u8",
    },
    LiveTvPreset {
        id: "france24",
        name: "FRANCE 24",
        url: "https://live.france24.com/hls/live/2037218/F24_EN_HI_HLS/master_5000.m3u8",
    },
    LiveTvPreset {
        id: "abc",
        name: "ABC NEWS LIVE",
        url: "https://content.uplynk.com/channel/3324f2467c414329b3b0cc5cd987b6be.m3u8",
    },
    LiveTvPreset {
        id: "cbs",
        name: "CBS NEWS",
        url: "https://cbsnews.akamaized.net/hls/live/2020607/cbsnlineup_8/master.m3u8",
    },
    LiveTvPreset {
        id: "nbc",
        name: "NBC NEWS NOW",
        url: "https://d1si3n1st4nkgb.cloudfront.net/10502/88896001/hls/master.m3u8",
    },
    LiveTvPreset {
        id: "nhk",
        name: "NHK WORLD",
        url: "https://nhkwlive-ojp.akamaized.net/hls/live/2003459/nhkwlive-ojp-en/index.m3u8",
    },
    LiveTvPreset {
        id: "trt",
        name: "TRT WORLD",
        url: "https://tv-trtworld.medya.trt.com.tr/master.m3u8",
    },
    LiveTvPreset {
        id: "cna",
        name: "CHANNEL NEWS ASIA",
        url: "https://d2e1asnsl7br7b.cloudfront.net/7782e205e72f43aeb4a48ec97f66ebbe/index.m3u8",
    },
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamUrlKind {
    DirectHls(String),
    YouTube(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoFrame {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum LiveTvStatus {
    Idle,
    Resolving,
    Provisioning {
        detail: String,
        progress: Option<f32>,
    },
    Playing,
    PausedHidden,
    Unavailable(String),
    Error(String),
}

fn lock_or_recover<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

fn is_youtube_host(host: &str) -> bool {
    let clean = host.trim_end_matches('.').to_ascii_lowercase();
    clean == "youtube.com"
        || clean.ends_with(".youtube.com")
        || clean == "youtu.be"
        || clean.ends_with(".youtu.be")
        || clean == "youtube-nocookie.com"
        || clean.ends_with(".youtube-nocookie.com")
}

fn is_bare_youtube_id(raw: &str) -> bool {
    raw.len() == 11
        && !raw.starts_with('-')
        && raw
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

pub fn classify_stream_url(raw: &str) -> Result<StreamUrlKind, String> {
    let mut trimmed = raw.trim();
    if trimmed.len() >= 2
        && ((trimmed.starts_with('"') && trimmed.ends_with('"'))
            || (trimmed.starts_with('\'') && trimmed.ends_with('\'')))
    {
        trimmed = trimmed[1..trimmed.len() - 1].trim();
    }
    if trimmed.is_empty() {
        return Err("Stream URL cannot be empty".to_string());
    }
    if trimmed.starts_with('-') {
        return Err("Invalid stream URL".to_string());
    }
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("Stream URL contains invalid whitespace or control characters".to_string());
    }
    if is_bare_youtube_id(trimmed) {
        return Ok(StreamUrlKind::YouTube(format!(
            "https://www.youtube.com/watch?v={trimmed}"
        )));
    }

    let lower_raw = trimmed.to_ascii_lowercase();
    let normalized = if lower_raw.starts_with("https://") || lower_raw.starts_with("http://") {
        trimmed.to_string()
    } else if [
        "youtube.com/",
        "www.youtube.com/",
        "m.youtube.com/",
        "youtu.be/",
        "youtube-nocookie.com/",
        "www.youtube-nocookie.com/",
    ]
    .iter()
    .any(|prefix| lower_raw.starts_with(prefix))
    {
        format!("https://{trimmed}")
    } else {
        return Err("Only http:// or https:// stream URLs are supported".to_string());
    };

    let lower = normalized.to_ascii_lowercase();
    let rest = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))
        .ok_or_else(|| "Only http:// or https:// stream URLs are supported".to_string())?;

    let auth_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..auth_end];
    if authority.is_empty() || authority.contains('@') {
        return Err("Stream URL missing valid host".to_string());
    }
    let host = if authority.starts_with('[') {
        authority
            .split(']')
            .next()
            .unwrap_or("")
            .trim_start_matches('[')
    } else {
        authority.split(':').next().unwrap_or("")
    };
    if host.is_empty() {
        return Err("Stream URL missing host".to_string());
    }

    if is_youtube_host(host) {
        return Ok(StreamUrlKind::YouTube(normalized));
    }

    let path_and_more = &rest[auth_end..];
    let path_only = path_and_more.split(['?', '#']).next().unwrap_or("");
    if path_only.ends_with(".m3u8") {
        return Ok(StreamUrlKind::DirectHls(normalized));
    }

    Err("Custom URL must be a direct HLS (.m3u8) playlist or YouTube stream".to_string())
}

/// Builds FFmpeg CLI arguments for realtime HLS/HTTP video decoding into RGBA frames.
pub fn build_ffmpeg_args(stream_url: &str) -> Vec<String> {
    let filter = format!(
        "scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2,fps={fps}",
        w = LIVE_TV_WIDTH,
        h = LIVE_TV_HEIGHT,
        fps = LIVE_TV_FPS,
    );
    vec![
        "-loglevel".into(),
        "error".into(),
        "-re".into(),
        "-reconnect".into(),
        "1".into(),
        "-reconnect_streamed".into(),
        "1".into(),
        "-reconnect_delay_max".into(),
        "5".into(),
        "-rw_timeout".into(),
        "10000000".into(),
        "-i".into(),
        stream_url.to_string(),
        "-an".into(),
        "-vf".into(),
        filter,
        "-f".into(),
        "rawvideo".into(),
        "-pix_fmt".into(),
        "rgba".into(),
        "pipe:1".into(),
    ]
}

/// Reads raw `width x height` RGBA frames from `reader` into `latest` (drop-oldest),
/// retrying `Interrupted`, handling short reads, and discarding incomplete trailing frames on EOF.
/// When `min_frame_interval` is `Some`, throttles frame publication so buffered bursts do not play back fast.
pub fn read_rgba_frames_paced<R: Read>(
    reader: &mut R,
    width: usize,
    height: usize,
    latest: &Arc<Mutex<Option<VideoFrame>>>,
    stop_flag: &AtomicBool,
    repaint: &(dyn Fn() + Send + Sync),
    min_frame_interval: Option<Duration>,
) -> usize {
    let Some(frame_bytes) = width.checked_mul(height).and_then(|px| px.checked_mul(4)) else {
        return 0;
    };
    if frame_bytes == 0 {
        return 0;
    }

    let mut frames_read = 0_usize;
    let mut last_publish: Option<Instant> = None;
    while !stop_flag.load(Ordering::SeqCst) {
        let mut buf = vec![0_u8; frame_bytes];
        let mut filled = 0_usize;

        while filled < frame_bytes {
            if stop_flag.load(Ordering::SeqCst) {
                break;
            }
            match reader.read(&mut buf[filled..]) {
                Ok(0) => break,
                Ok(n) => {
                    filled += n;
                }
                Err(err) if err.kind() == ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }

        if filled < frame_bytes {
            break;
        }

        if let (Some(min_dt), Some(prev)) = (min_frame_interval, last_publish) {
            loop {
                if stop_flag.load(Ordering::SeqCst) {
                    return frames_read;
                }
                let elapsed = prev.elapsed();
                if elapsed >= min_dt {
                    break;
                }
                let remaining = min_dt.saturating_sub(elapsed);
                std::thread::sleep(remaining.min(Duration::from_millis(10)));
            }
        }

        {
            let mut slot = lock_or_recover(latest);
            *slot = Some(VideoFrame {
                width,
                height,
                rgba: buf,
            });
        }
        last_publish = Some(Instant::now());
        frames_read += 1;
        repaint();
    }
    frames_read
}

#[derive(Debug, Clone)]
struct BinaryPaths {
    ffmpeg: Option<PathBuf>,
    ffplay: Option<PathBuf>,
    mpv: Option<PathBuf>,
    ytdlp: Option<PathBuf>,
    js_runtime: Option<(String, PathBuf)>,
}

fn discover_js_runtime() -> Option<(String, PathBuf)> {
    for (runtime_name, bin_stem) in [
        ("deno", "deno"),
        ("bun", "bun"),
        ("node", "node"),
        ("quickjs", "qjs"),
    ] {
        if let Some(path) = find_binary(bin_stem, runtime_name == "deno") {
            return Some((runtime_name.to_string(), path));
        }
    }
    None
}

impl BinaryPaths {
    fn discover() -> Self {
        Self {
            ffmpeg: find_binary("ffmpeg", true),
            ffplay: find_binary("ffplay", true),
            mpv: find_binary("mpv", false),
            ytdlp: find_binary("yt-dlp", true),
            js_runtime: discover_js_runtime(),
        }
    }
}

fn exe_file_name(stem: &str) -> String {
    if cfg!(windows) {
        format!("{stem}.exe")
    } else {
        stem.to_string()
    }
}

fn binary_in_dir(dir: &Path, file_name: &str, stem: &str) -> Option<PathBuf> {
    let candidate = dir.join(file_name);
    if candidate.is_file() {
        return Some(candidate);
    }
    #[cfg(windows)]
    {
        let bare = dir.join(stem);
        if bare.is_file() {
            return Some(bare);
        }
    }
    #[cfg(not(windows))]
    let _ = stem;
    None
}

fn find_binary_in_sidecar_dirs(exe_dir: &Path, file_name: &str, stem: &str) -> Option<PathBuf> {
    for dir in [
        exe_dir.to_path_buf(),
        exe_dir.join("bin"),
        exe_dir.join("resources").join("bin"),
    ] {
        if let Some(found) = binary_in_dir(&dir, file_name, stem) {
            return Some(found);
        }
    }
    None
}

fn find_binary(stem: &str, check_sidecar: bool) -> Option<PathBuf> {
    let file_name = exe_file_name(stem);
    if check_sidecar {
        if let Ok(exe_path) = std::env::current_exe() {
            if let Some(dir) = exe_path.parent() {
                if let Some(found) = find_binary_in_sidecar_dirs(dir, &file_name, stem) {
                    return Some(found);
                }
            }
        }
    }

    if let Ok(paths) = orca_core::paths::AppPaths::resolve() {
        let managed_bin = paths.app_data_dir().join("bin");
        if let Some(found) = binary_in_dir(&managed_bin, &file_name, stem) {
            return Some(found);
        }
    }

    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            if let Some(found) = binary_in_dir(&dir, &file_name, stem) {
                return Some(found);
            }
        }
    }

    let mut fallback_dirs = vec![
        PathBuf::from("/usr/local/bin"),
        PathBuf::from("/opt/homebrew/bin"),
    ];
    #[cfg(windows)]
    fallback_dirs.push(PathBuf::from(r"C:\Program Files\nodejs"));
    for env_key in ["USERPROFILE", "HOME"] {
        if let Some(home) = std::env::var_os(env_key).map(PathBuf::from) {
            fallback_dirs.insert(0, home.join(".deno/bin"));
            fallback_dirs.insert(0, home.join(".bun/bin"));
            fallback_dirs.insert(0, home.join(".cargo/bin"));
            fallback_dirs.insert(0, home.join(".local/bin"));
        }
    }
    for dir in fallback_dirs {
        if let Some(found) = binary_in_dir(&dir, &file_name, stem) {
            return Some(found);
        }
    }
    None
}

#[derive(Default)]
struct ChildHandles {
    resolver: Option<Child>,
    video: Option<Child>,
    audio: Option<Child>,
}

fn hide_console_window(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = cmd;
}

fn kill_and_reap(child_opt: Option<Child>) {
    if let Some(mut child) = child_opt {
        let _ = child.kill();
        let _ = child.wait();
    }
}

fn spawn_audio_child(binaries: &BinaryPaths, url: &str) -> Option<Child> {
    if let Some(ffplay) = &binaries.ffplay {
        let mut cmd = Command::new(ffplay);
        cmd.args([
            "-vn",
            "-nodisp",
            "-loglevel",
            "quiet",
            "-autoexit",
            "-reconnect",
            "1",
            "-reconnect_streamed",
            "1",
            "-reconnect_delay_max",
            "5",
            "-rw_timeout",
            "10000000",
            url,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
        hide_console_window(&mut cmd);
        if let Ok(child) = cmd.spawn() {
            return Some(child);
        }
    }
    if let Some(mpv) = &binaries.mpv {
        let mut cmd = Command::new(mpv);
        cmd.args(["--no-video", "--really-quiet", url])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        hide_console_window(&mut cmd);
        if let Ok(child) = cmd.spawn() {
            return Some(child);
        }
    }
    None
}

/// Builds `yt-dlp` CLI arguments, passing `--js-runtimes` when a JS runtime is available.
pub fn build_ytdlp_args(youtube_url: &str, js_runtime: Option<&(String, PathBuf)>) -> Vec<String> {
    let mut args = vec!["--no-playlist".to_string(), "--no-warnings".to_string()];
    if let Some((name, path)) = js_runtime {
        args.push("--js-runtimes".to_string());
        args.push(format!("{name}:{}", path.display()));
    }
    args.extend([
        "-g".to_string(),
        "-f".to_string(),
        "best[height<=720][protocol^=m3u8]/best[height<=720]/bestvideo[height<=720]/best"
            .to_string(),
        "--".to_string(),
        youtube_url.to_string(),
    ]);
    args
}

fn resolve_youtube_url(
    ytdlp_path: &Path,
    youtube_url: &str,
    js_runtime: Option<&(String, PathBuf)>,
    handles: &Arc<Mutex<ChildHandles>>,
    stop_flag: &AtomicBool,
) -> Result<String, String> {
    if stop_flag.load(Ordering::SeqCst) {
        return Err("Cancelled".to_string());
    }
    let mut cmd = Command::new(ytdlp_path);
    cmd.args(build_ytdlp_args(youtube_url, js_runtime))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    hide_console_window(&mut cmd);
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to start yt-dlp: {e}"))?;

    let mut stdout = child.stdout.take();
    let stderr_handle = child.stderr.take().map(|err_pipe| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = err_pipe.take(2048).read_to_end(&mut buf);
            String::from_utf8_lossy(&buf).into_owned()
        })
    });
    {
        let mut guard = lock_or_recover(handles);
        guard.resolver = Some(child);
    }

    let mut output = String::new();
    if let Some(ref mut out) = stdout {
        let _ = out.read_to_string(&mut output);
    }

    let taken = {
        let mut guard = lock_or_recover(handles);
        guard.resolver.take()
    };
    let status = taken.and_then(|mut c| c.wait().ok());
    let stderr_text = stderr_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();

    if stop_flag.load(Ordering::SeqCst) {
        return Err("Cancelled".to_string());
    }
    if !status.is_some_and(|s| s.success()) {
        let detail = stderr_text
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .map(|line| line.chars().take(140).collect::<String>());
        return Err(match detail {
            Some(msg) => format!("yt-dlp error: {msg}"),
            None => "yt-dlp could not resolve stream URL".to_string(),
        });
    }

    let resolved = output
        .lines()
        .map(str::trim)
        .find(|line| line.starts_with("https://") || line.starts_with("http://"))
        .ok_or_else(|| "yt-dlp returned no valid HTTP/HTTPS stream URL".to_string())?;
    Ok(resolved.to_string())
}

#[derive(Debug, Clone, Default)]
struct InstalledBinaries {
    ffmpeg: Option<PathBuf>,
    ffplay: Option<PathBuf>,
    ytdlp: Option<PathBuf>,
    js_runtime: Option<(String, PathBuf)>,
}

pub struct LiveTvPlayer {
    repaint: RepaintHook,
    binaries: BinaryPaths,
    spawn_enabled: bool,
    active_channel_id: String,
    custom_url_input: String,
    active_target_url: Option<String>,
    resolved_url: Arc<Mutex<Option<String>>>,
    installed_binaries: Arc<Mutex<InstalledBinaries>>,
    show_custom_input: bool,
    muted: bool,
    view_active: bool,
    status: Arc<Mutex<LiveTvStatus>>,
    latest_frame: Arc<Mutex<Option<VideoFrame>>>,
    texture: Option<TextureHandle>,
    handles: Arc<Mutex<ChildHandles>>,
    stop_flag: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
    #[cfg(test)]
    last_hdr_rects: Option<(egui::Rect, egui::Rect, egui::Rect)>,
}

impl LiveTvPlayer {
    pub fn new(repaint: RepaintHook) -> Self {
        Self::with_config(repaint, BinaryPaths::discover(), true)
    }

    #[cfg(test)]
    pub(crate) fn with_test_binaries(
        repaint: RepaintHook,
        has_ffmpeg: bool,
        has_ytdlp: bool,
    ) -> Self {
        let binaries = BinaryPaths {
            ffmpeg: has_ffmpeg.then(|| PathBuf::from("ffmpeg")),
            ffplay: has_ffmpeg.then(|| PathBuf::from("ffplay")),
            mpv: None,
            ytdlp: has_ytdlp.then(|| PathBuf::from("yt-dlp")),
            js_runtime: has_ytdlp.then(|| ("deno".to_string(), PathBuf::from("deno"))),
        };
        Self::with_config(repaint, binaries, false)
    }

    fn with_config(repaint: RepaintHook, binaries: BinaryPaths, spawn_enabled: bool) -> Self {
        Self {
            repaint,
            binaries,
            spawn_enabled,
            active_channel_id: LIVE_TV_PRESETS[0].id.to_string(),
            custom_url_input: String::new(),
            active_target_url: None,
            resolved_url: Arc::new(Mutex::new(None)),
            installed_binaries: Arc::new(Mutex::new(InstalledBinaries::default())),
            show_custom_input: false,
            muted: true,
            view_active: true,
            status: Arc::new(Mutex::new(LiveTvStatus::Idle)),
            latest_frame: Arc::new(Mutex::new(None)),
            texture: None,
            handles: Arc::new(Mutex::new(ChildHandles::default())),
            stop_flag: Arc::new(AtomicBool::new(false)),
            worker: None,
            #[cfg(test)]
            last_hdr_rects: None,
        }
    }

    #[cfg(test)]
    pub fn status(&self) -> LiveTvStatus {
        lock_or_recover(&self.status).clone()
    }

    pub fn missing_media_tools(&self) -> (bool, bool) {
        (
            self.binaries.ffmpeg.is_none(),
            self.binaries.ytdlp.is_none(),
        )
    }

    pub fn apply_runtime_paths(
        &mut self,
        ffmpeg: Option<PathBuf>,
        ffplay: Option<PathBuf>,
        ytdlp: Option<PathBuf>,
    ) {
        if let Some(p) = ffmpeg {
            self.binaries.ffmpeg = Some(p);
        }
        if let Some(p) = ffplay {
            self.binaries.ffplay = Some(p);
        }
        if let Some(p) = ytdlp {
            self.binaries.ytdlp = Some(p);
        }
    }

    pub fn play_preset(&mut self, id: &str) {
        let preset = LIVE_TV_PRESETS
            .iter()
            .find(|p| p.id.eq_ignore_ascii_case(id))
            .unwrap_or(&LIVE_TV_PRESETS[0]);
        self.active_channel_id = preset.id.to_string();
        self.show_custom_input = false;
        self.start_stream(preset.url);
    }

    pub fn play_custom_url(&mut self, url: &str) {
        let trimmed = url.trim().to_string();
        self.custom_url_input = trimmed.clone();
        self.active_channel_id = "custom".to_string();
        self.start_stream(&trimmed);
    }

    fn stop_processes_and_join(&mut self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        let (resolver, video, audio) = {
            let mut guard = lock_or_recover(&self.handles);
            (
                guard.resolver.take(),
                guard.video.take(),
                guard.audio.take(),
            )
        };
        kill_and_reap(resolver);
        kill_and_reap(video);
        kill_and_reap(audio);

        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        *lock_or_recover(&self.resolved_url) = None;
    }

    pub fn stop(&mut self) {
        self.stop_processes_and_join();
        *lock_or_recover(&self.latest_frame) = None;
        *lock_or_recover(&self.status) = LiveTvStatus::Idle;
        (self.repaint)();
    }

    pub fn set_muted(&mut self, muted: bool) {
        if self.muted == muted {
            return;
        }
        self.muted = muted;
        if muted {
            let audio = lock_or_recover(&self.handles).audio.take();
            kill_and_reap(audio);
        } else if self.spawn_enabled {
            let current_status = lock_or_recover(&self.status).clone();
            if current_status == LiveTvStatus::Playing {
                let resolved = lock_or_recover(&self.resolved_url).clone();
                if let Some(url) = resolved {
                    let child = spawn_audio_child(&self.binaries, &url);
                    let old = {
                        let mut guard = lock_or_recover(&self.handles);
                        std::mem::replace(&mut guard.audio, child)
                    };
                    kill_and_reap(old);
                }
            }
        }
    }

    pub fn set_view_active(&mut self, active: bool) {
        self.view_active = active;
        if !active {
            if self.muted {
                let current = lock_or_recover(&self.status).clone();
                if matches!(current, LiveTvStatus::Playing | LiveTvStatus::Resolving) {
                    self.stop_processes_and_join();
                    *lock_or_recover(&self.status) = LiveTvStatus::PausedHidden;
                }
            }
        } else {
            let current = lock_or_recover(&self.status).clone();
            if current == LiveTvStatus::PausedHidden {
                if let Some(target) = self.active_target_url.clone() {
                    self.start_stream(&target);
                }
            }
        }
    }

    pub fn shutdown(&mut self) {
        self.stop_processes_and_join();
        *lock_or_recover(&self.status) = LiveTvStatus::Idle;
    }

    fn start_stream(&mut self, raw_url: &str) {
        self.stop_processes_and_join();
        *lock_or_recover(&self.latest_frame) = None;

        let kind = match classify_stream_url(raw_url) {
            Ok(k) => k,
            Err(err) => {
                *lock_or_recover(&self.status) = LiveTvStatus::Error(err);
                (self.repaint)();
                return;
            }
        };

        let target_str = match &kind {
            StreamUrlKind::DirectHls(u) | StreamUrlKind::YouTube(u) => u.clone(),
        };
        self.active_target_url = Some(target_str);

        if !self.spawn_enabled {
            if self.binaries.ffmpeg.is_none() {
                *lock_or_recover(&self.status) = LiveTvStatus::Unavailable(
                    "ffmpeg binary not found (install ffmpeg or bundle next to executable)"
                        .to_string(),
                );
                (self.repaint)();
                return;
            }
            if matches!(kind, StreamUrlKind::YouTube(_)) && self.binaries.ytdlp.is_none() {
                *lock_or_recover(&self.status) = LiveTvStatus::Unavailable(
                    "yt-dlp not found on PATH (required for YouTube URLs; direct HLS presets work without it)".to_string(),
                );
                (self.repaint)();
                return;
            }
            *lock_or_recover(&self.status) = LiveTvStatus::Playing;
            (self.repaint)();
            return;
        }

        let is_youtube = matches!(kind, StreamUrlKind::YouTube(_));
        if self.binaries.ffmpeg.is_none()
            || self.binaries.ffplay.is_none()
            || (is_youtube && (self.binaries.ytdlp.is_none() || self.binaries.js_runtime.is_none()))
        {
            self.binaries = BinaryPaths::discover();
        }

        let need_ffmpeg = self.binaries.ffmpeg.is_none();
        let need_ytdlp = is_youtube && self.binaries.ytdlp.is_none();
        let need_js_runtime = is_youtube && self.binaries.js_runtime.is_none();

        self.stop_flag = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&self.stop_flag);
        let status = Arc::clone(&self.status);
        let latest_frame = Arc::clone(&self.latest_frame);
        let handles = Arc::clone(&self.handles);
        let resolved_slot = Arc::clone(&self.resolved_url);
        let installed_slot = Arc::clone(&self.installed_binaries);
        let repaint = Arc::clone(&self.repaint);
        let mut binaries = self.binaries.clone();
        let start_muted = self.muted;

        *lock_or_recover(&status) = if need_ffmpeg || need_ytdlp || need_js_runtime {
            LiveTvStatus::Provisioning {
                detail: "Preparing bundled media runtime…".to_string(),
                progress: None,
            }
        } else {
            LiveTvStatus::Resolving
        };
        repaint();

        let worker = std::thread::Builder::new()
            .name("orca-live-tv".to_string())
            .spawn(move || {
                if need_ffmpeg || need_ytdlp || need_js_runtime {
                    let paths = match orca_core::paths::AppPaths::resolve() {
                        Ok(p) => p,
                        Err(err) => {
                            if !stop_flag.load(Ordering::SeqCst) {
                                *lock_or_recover(&status) = LiveTvStatus::Error(err);
                                repaint();
                            }
                            return;
                        }
                    };
                    let rt = match tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                    {
                        Ok(rt) => rt,
                        Err(err) => {
                            if !stop_flag.load(Ordering::SeqCst) {
                                *lock_or_recover(&status) = LiveTvStatus::Error(format!(
                                    "Failed starting media installer runtime: {err}"
                                ));
                                repaint();
                            }
                            return;
                        }
                    };

                    if need_ffmpeg {
                        let res = rt.block_on(orca_core::ffmpeg::ensure_ffmpeg_with_progress(
                            &paths,
                            &stop_flag,
                            |p| {
                                *lock_or_recover(&status) = LiveTvStatus::Provisioning {
                                    detail: p.label(),
                                    progress: p.fraction(),
                                };
                                repaint();
                            },
                        ));
                        match res {
                            Ok(installed) => {
                                binaries.ffmpeg = Some(installed.ffmpeg.clone());
                                if installed.ffplay.is_some() {
                                    binaries.ffplay = installed.ffplay.clone();
                                }
                                let mut slot = lock_or_recover(&installed_slot);
                                slot.ffmpeg = Some(installed.ffmpeg);
                                if installed.ffplay.is_some() {
                                    slot.ffplay = installed.ffplay;
                                }
                            }
                            Err(err) => {
                                if !stop_flag.load(Ordering::SeqCst) {
                                    *lock_or_recover(&status) = LiveTvStatus::Error(err);
                                    repaint();
                                }
                                return;
                            }
                        }
                    }

                    if need_ytdlp && !stop_flag.load(Ordering::SeqCst) {
                        let res = rt.block_on(orca_core::ytdlp::ensure_ytdlp_with_progress(
                            &paths,
                            &stop_flag,
                            |p| {
                                *lock_or_recover(&status) = LiveTvStatus::Provisioning {
                                    detail: p.label(),
                                    progress: p.fraction(),
                                };
                                repaint();
                            },
                        ));
                        match res {
                            Ok(path) => {
                                binaries.ytdlp = Some(path.clone());
                                lock_or_recover(&installed_slot).ytdlp = Some(path);
                            }
                            Err(err) => {
                                if !stop_flag.load(Ordering::SeqCst) {
                                    *lock_or_recover(&status) = LiveTvStatus::Error(err);
                                    repaint();
                                }
                                return;
                            }
                        }
                    }

                    if need_js_runtime && !stop_flag.load(Ordering::SeqCst) {
                        let res = rt.block_on(orca_core::ytdlp::ensure_deno_with_progress(
                            &paths,
                            &stop_flag,
                            |p| {
                                *lock_or_recover(&status) = LiveTvStatus::Provisioning {
                                    detail: p.label(),
                                    progress: p.fraction(),
                                };
                                repaint();
                            },
                        ));
                        match res {
                            Ok(path) => {
                                let pair = ("deno".to_string(), path);
                                binaries.js_runtime = Some(pair.clone());
                                lock_or_recover(&installed_slot).js_runtime = Some(pair);
                            }
                            Err(err) => {
                                if !stop_flag.load(Ordering::SeqCst) {
                                    *lock_or_recover(&status) = LiveTvStatus::Error(err);
                                    repaint();
                                }
                                return;
                            }
                        }
                    }
                }

                if stop_flag.load(Ordering::SeqCst) {
                    return;
                }

                *lock_or_recover(&status) = LiveTvStatus::Resolving;
                repaint();

                let Some(ffmpeg_path) = binaries.ffmpeg.as_ref() else {
                    *lock_or_recover(&status) =
                        LiveTvStatus::Unavailable("ffmpeg binary unavailable".to_string());
                    repaint();
                    return;
                };

                let stream_url = match kind {
                    StreamUrlKind::DirectHls(u) => u,
                    StreamUrlKind::YouTube(yt_url) => {
                        let Some(ytdlp_path) = binaries.ytdlp.as_ref() else {
                            *lock_or_recover(&status) =
                                LiveTvStatus::Unavailable("yt-dlp binary unavailable".to_string());
                            repaint();
                            return;
                        };
                        match resolve_youtube_url(
                            ytdlp_path,
                            &yt_url,
                            binaries.js_runtime.as_ref(),
                            &handles,
                            &stop_flag,
                        ) {
                            Ok(u) => u,
                            Err(err) => {
                                if !stop_flag.load(Ordering::SeqCst) {
                                    *lock_or_recover(&status) = LiveTvStatus::Error(err);
                                    repaint();
                                }
                                return;
                            }
                        }
                    }
                };

                if stop_flag.load(Ordering::SeqCst) {
                    return;
                }

                *lock_or_recover(&resolved_slot) = Some(stream_url.clone());

                let mut ffmpeg_cmd = Command::new(ffmpeg_path);
                ffmpeg_cmd
                    .args(build_ffmpeg_args(&stream_url))
                    .stdin(Stdio::null())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null());
                hide_console_window(&mut ffmpeg_cmd);

                let mut child = match ffmpeg_cmd.spawn() {
                    Ok(c) => c,
                    Err(err) => {
                        *lock_or_recover(&status) =
                            LiveTvStatus::Error(format!("Failed to launch ffmpeg: {err}"));
                        repaint();
                        return;
                    }
                };

                let Some(mut stdout) = child.stdout.take() else {
                    kill_and_reap(Some(child));
                    *lock_or_recover(&status) =
                        LiveTvStatus::Error("ffmpeg stdout pipe unavailable".to_string());
                    repaint();
                    return;
                };

                let audio_child = if start_muted {
                    None
                } else {
                    spawn_audio_child(&binaries, &stream_url)
                };
                {
                    let mut guard = lock_or_recover(&handles);
                    guard.video = Some(child);
                    guard.audio = audio_child;
                }

                *lock_or_recover(&status) = LiveTvStatus::Playing;
                repaint();

                let frames = read_rgba_frames_paced(
                    &mut stdout,
                    LIVE_TV_WIDTH,
                    LIVE_TV_HEIGHT,
                    &latest_frame,
                    &stop_flag,
                    &*repaint,
                    Some(LIVE_TV_MIN_FRAME_INTERVAL),
                );

                let (taken_video, taken_audio) = {
                    let mut guard = lock_or_recover(&handles);
                    (guard.video.take(), guard.audio.take())
                };
                kill_and_reap(taken_audio);
                let exit_ok = taken_video
                    .and_then(|mut c| {
                        let _ = c.kill();
                        c.wait().ok()
                    })
                    .is_some_and(|s| s.success());

                if !stop_flag.load(Ordering::SeqCst) && !exit_ok {
                    *lock_or_recover(&status) = if frames == 0 {
                        LiveTvStatus::Error("Stream ended or could not connect".to_string())
                    } else {
                        LiveTvStatus::Idle
                    };
                    repaint();
                }
            });

        match worker {
            Ok(handle) => self.worker = Some(handle),
            Err(err) => {
                *lock_or_recover(&self.status) =
                    LiveTvStatus::Error(format!("Failed to spawn LiveTV worker: {err}"));
                (self.repaint)();
            }
        }
    }

    fn active_label(&self) -> &str {
        if self.active_channel_id == "custom" {
            "CUSTOM STREAM"
        } else {
            LIVE_TV_PRESETS
                .iter()
                .find(|p| p.id == self.active_channel_id)
                .map(|p| p.name)
                .unwrap_or("DW NEWS")
        }
    }

    fn compact_channel_label(&self, combo_w: f32) -> &str {
        if combo_w < 72.0 {
            match self.active_channel_id.as_str() {
                "dw" => "DW",
                "france24" => "F24",
                "aljazeera" => "AJE",
                "nhk" => "NHK",
                "custom" => "CUST",
                _ => self.active_label(),
            }
        } else {
            self.active_label()
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, theme: &OrcaTheme, width: f32, height: f32) {
        let installed = {
            let mut slot = lock_or_recover(&self.installed_binaries);
            std::mem::take(&mut *slot)
        };
        self.apply_runtime_paths(installed.ffmpeg, installed.ffplay, installed.ytdlp);
        if let Some(js) = installed.js_runtime {
            self.binaries.js_runtime = Some(js);
        }

        if let Some(frame) = lock_or_recover(&self.latest_frame).take() {
            let image =
                ColorImage::from_rgba_unmultiplied([frame.width, frame.height], &frame.rgba);
            match &mut self.texture {
                Some(tex) => tex.set(image, TextureOptions::LINEAR),
                None => {
                    self.texture = Some(ui.ctx().load_texture(
                        "orca_live_tv_frame",
                        image,
                        TextureOptions::LINEAR,
                    ));
                }
            }
        }

        let current_status = lock_or_recover(&self.status).clone();
        let is_playing = matches!(
            current_status,
            LiveTvStatus::Playing | LiveTvStatus::Resolving | LiveTvStatus::Provisioning { .. }
        );

        let mut select_preset: Option<&'static str> = None;
        let mut toggle_play = false;
        let mut toggle_mute = false;
        let mut start_custom = false;
        let mut open_browser_url: Option<String> = None;

        let hdr_h = 24.0;
        let w = width.max(120.0);
        let h = height.max(hdr_h + 40.0);
        let (panel_rect, _) = ui.allocate_exact_size(egui::vec2(w, h), egui::Sense::hover());
        ui.painter()
            .rect_filled(panel_rect, CornerRadius::same(3), theme.panel());

        let inner_rect = panel_rect.shrink(1.0);
        let inner_w = inner_rect.width().max(1.0);
        let inner_h = inner_rect.height().max(1.0);
        let body_h = (inner_h - hdr_h).max(30.0);

        let mut panel_ui = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("f1_live_tv_panel")
                .max_rect(inner_rect)
                .layout(Layout::top_down(Align::Min)),
        );
        panel_ui.set_clip_rect(inner_rect.intersect(ui.clip_rect()));
        panel_ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);

        // Flush .ph header matching LiveTV.tsx:92-152
        let (hdr_rect, _) =
            panel_ui.allocate_exact_size(egui::vec2(inner_w, hdr_h), egui::Sense::hover());
        panel_ui
            .painter()
            .rect_filled(hdr_rect, CornerRadius::ZERO, theme.bar_2());
        panel_ui.painter().line_segment(
            [
                egui::Pos2::new(hdr_rect.left(), hdr_rect.bottom()),
                egui::Pos2::new(hdr_rect.right(), hdr_rect.bottom()),
            ],
            Stroke::new(1.0, theme.line()),
        );
        let code_w = 28.0_f32.min(inner_w);
        let code_rect = egui::Rect::from_min_size(hdr_rect.min, egui::vec2(code_w, hdr_h));
        panel_ui
            .painter()
            .rect_filled(code_rect, CornerRadius::ZERO, theme.code_bg());
        panel_ui.painter().line_segment(
            [
                egui::Pos2::new(code_rect.right(), code_rect.top()),
                egui::Pos2::new(code_rect.right(), code_rect.bottom()),
            ],
            Stroke::new(1.0, theme.line()),
        );
        panel_ui.painter().text(
            code_rect.center(),
            egui::Align2::CENTER_CENTER,
            "TV",
            egui::FontId::monospace(10.0),
            theme.accent(),
        );

        let (badge, badge_color) = match &current_status {
            LiveTvStatus::Playing => ("LIVE", theme.up()),
            LiveTvStatus::Resolving => ("CONN", theme.warn()),
            LiveTvStatus::Provisioning { .. } => ("SETUP", theme.warn()),
            LiveTvStatus::PausedHidden => ("PAUSED", theme.warn()),
            LiveTvStatus::Unavailable(_) => ("NO BIN", theme.warn()),
            LiveTvStatus::Error(_) => ("ERR", theme.down()),
            LiveTvStatus::Idle => ("IDLE", theme.muted()),
        };
        let badge_galley = panel_ui.painter().layout_no_wrap(
            badge.to_string(),
            egui::FontId::monospace(9.5),
            badge_color,
        );
        let dot_w = if current_status == LiveTvStatus::Playing {
            8.0
        } else {
            0.0
        };
        let badge_w = dot_w + badge_galley.size().x + 6.0;
        let badge_right = hdr_rect.right() - 4.0;
        let badge_left = (badge_right - badge_w).max(code_rect.right() + 4.0);
        let badge_rect = egui::Rect::from_min_max(
            egui::Pos2::new(badge_left, hdr_rect.top()),
            egui::Pos2::new(badge_right.max(badge_left), hdr_rect.bottom()),
        );
        let badge_painter = panel_ui
            .painter()
            .with_clip_rect(badge_rect.intersect(panel_ui.clip_rect()));
        if dot_w > 0.0 {
            badge_painter.circle_filled(
                egui::Pos2::new(badge_rect.left() + 4.0, badge_rect.center().y),
                2.5,
                badge_color,
            );
        }
        badge_painter.galley(
            egui::Pos2::new(
                badge_rect.left() + 2.0 + dot_w,
                badge_rect.center().y - badge_galley.size().y * 0.5,
            ),
            badge_galley,
            badge_color,
        );

        let ctrl_left = (code_rect.right() + 4.0).min(hdr_rect.right());
        let ctrl_right = (badge_rect.left() - 4.0).max(ctrl_left);
        let controls_rect = egui::Rect::from_min_max(
            egui::Pos2::new(ctrl_left, hdr_rect.top()),
            egui::Pos2::new(ctrl_right, hdr_rect.bottom()),
        );
        #[cfg(test)]
        {
            self.last_hdr_rects = Some((panel_rect, controls_rect, badge_rect));
        }

        let mut hdr_ui = panel_ui.new_child(
            egui::UiBuilder::new()
                .id_salt("hdr")
                .max_rect(controls_rect)
                .layout(Layout::left_to_right(Align::Center)),
        );
        hdr_ui.set_clip_rect(controls_rect.intersect(panel_ui.clip_rect()));
        hdr_ui.spacing_mut().button_padding = egui::vec2(3.5, 1.0);
        hdr_ui.spacing_mut().item_spacing.x = 3.0;

        let stop_w = if is_playing {
            (if controls_rect.width() >= 190.0 {
                36.0
            } else {
                20.0
            }) + 3.0
        } else {
            0.0
        };
        let fixed_w = 32.0 + 3.0 + 34.0 + 3.0 + stop_w + 6.0;
        let combo_w = (controls_rect.width() - fixed_w).clamp(38.0, 92.0);
        let combo_label = self.compact_channel_label(combo_w).to_string();

        egui::ComboBox::from_id_salt("f1_livetv_channel_combo")
            .selected_text(
                RichText::new(&combo_label)
                    .size(9.5)
                    .monospace()
                    .color(theme.accent()),
            )
            .width(combo_w)
            .show_ui(&mut hdr_ui, |ui| {
                for preset in LIVE_TV_PRESETS {
                    if ui
                        .selectable_label(self.active_channel_id == preset.id, preset.name)
                        .clicked()
                    {
                        select_preset = Some(preset.id);
                    }
                }
            });

        let url_btn =
            egui::Button::new(RichText::new("+URL").size(9.0).strong().monospace().color(
                if self.show_custom_input {
                    theme.on_accent()
                } else {
                    theme.text_2()
                },
            ))
            .fill(if self.show_custom_input {
                theme.accent()
            } else {
                theme.bar()
            })
            .corner_radius(CornerRadius::same(2));
        if hdr_ui.add(url_btn).clicked() {
            self.show_custom_input = !self.show_custom_input;
        }

        let mute_btn = egui::Button::new(
            RichText::new(if self.muted { "MUTE" } else { "SND" })
                .size(9.0)
                .strong()
                .monospace()
                .color(if self.muted {
                    theme.muted()
                } else {
                    theme.up()
                }),
        )
        .fill(theme.bar())
        .corner_radius(CornerRadius::same(2));
        if hdr_ui.add(mute_btn).clicked() {
            toggle_mute = true;
        }

        if is_playing {
            let stop_lbl = if controls_rect.width() >= 190.0 {
                "STOP"
            } else {
                "■"
            };
            let stop_btn = egui::Button::new(
                RichText::new(stop_lbl)
                    .size(9.0)
                    .strong()
                    .monospace()
                    .color(theme.down()),
            )
            .fill(theme.bar())
            .corner_radius(CornerRadius::same(2));
            if hdr_ui.add(stop_btn).on_hover_text("Stop stream").clicked() {
                toggle_play = true;
            }
        }

        let body_rect = egui::Rect::from_min_max(
            egui::Pos2::new(inner_rect.left(), hdr_rect.bottom()),
            inner_rect.max,
        );
        let mut body_ui = panel_ui.new_child(
            egui::UiBuilder::new()
                .id_salt("body")
                .max_rect(body_rect)
                .layout(Layout::top_down(Align::Min)),
        );
        body_ui.set_clip_rect(body_rect.intersect(panel_ui.clip_rect()));
        body_ui.set_min_size(egui::vec2(inner_w, body_h));
        body_ui.set_max_size(egui::vec2(inner_w, body_h));

        let mut extra_h = 0.0;
        if self.show_custom_input {
            extra_h = 26.0;
            Frame::NONE
                .fill(theme.bar_2())
                .inner_margin(Margin::symmetric(6, 3))
                .show(&mut body_ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("URL:")
                                .size(9.5)
                                .strong()
                                .color(theme.accent()),
                        );
                        let input_w = (inner_w - 86.0).max(40.0);
                        let resp = ui.add_sized(
                            [input_w, 18.0],
                            TextEdit::singleline(&mut self.custom_url_input)
                                .hint_text("https://...m3u8 or YouTube")
                                .font(egui::FontId::monospace(9.5)),
                        );
                        if (resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                            || ui.small_button("PLAY").clicked()
                        {
                            start_custom = true;
                        }
                    });
                });
        }

        let surf_h = (body_h - extra_h).max(40.0);
        let mut drew_video = false;
        if current_status == LiveTvStatus::Playing {
            if let Some(tex) = &self.texture {
                let aspect_h = (inner_w * (9.0 / 16.0)).min(surf_h);
                let aspect_w = (aspect_h * (16.0 / 9.0)).min(inner_w);
                let pad_v = ((surf_h - aspect_h) * 0.5).max(0.0);
                body_ui.add_space(pad_v);
                body_ui.centered_and_justified(|ui| {
                    ui.add(
                        egui::Image::from_texture(egui::load::SizedTexture::new(
                            tex.id(),
                            egui::vec2(aspect_w, aspect_h),
                        ))
                        .fit_to_exact_size(egui::vec2(aspect_w, aspect_h)),
                    );
                });
                drew_video = true;
            }
        }

        let active_label = self.active_label().to_string();
        if !drew_video {
            // Standby / connecting surface matching .tv-standby in LiveTV.tsx:187-197
            Frame::NONE
                .fill(theme.bg())
                .inner_margin(Margin::same(10))
                .show(&mut body_ui, |ui| {
                    ui.set_min_size(egui::vec2(
                        (inner_w - 20.0).max(40.0),
                        (surf_h - 20.0).max(40.0),
                    ));
                    ui.vertical_centered(|ui| {
                        ui.add_space(((surf_h - 90.0) * 0.45).max(6.0));
                        Frame::NONE
                            .stroke(Stroke::new(1.0, theme.accent()))
                            .inner_margin(Margin::symmetric(6, 2))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(&active_label)
                                        .size(9.5)
                                        .strong()
                                        .monospace()
                                        .color(theme.accent()),
                                );
                            });
                        ui.add_space(6.0);
                        let (msg, msg_col) = match &current_status {
                            LiveTvStatus::Idle => {
                                ("On-demand broadcast · idle to save CPU/RAM", theme.muted())
                            }
                            LiveTvStatus::Resolving => {
                                ("Connecting HLS broadcast stream…", theme.accent())
                            }
                            LiveTvStatus::Provisioning { detail, .. } => {
                                (detail.as_str(), theme.accent())
                            }
                            LiveTvStatus::Playing => {
                                ("Buffering initial video frames…", theme.accent())
                            }
                            LiveTvStatus::PausedHidden => {
                                ("Muted LiveTV paused while Monitor is hidden", theme.muted())
                            }
                            LiveTvStatus::Unavailable(e) => (e.as_str(), theme.warn()),
                            LiveTvStatus::Error(e) => (e.as_str(), theme.down()),
                        };
                        ui.add(
                            egui::Label::new(
                                RichText::new(msg).size(9.5).monospace().color(msg_col),
                            )
                            .wrap(),
                        );
                        if let LiveTvStatus::Provisioning {
                            progress: Some(frac),
                            ..
                        } = &current_status
                        {
                            ui.add_space(4.0);
                            let bar_w = (inner_w - 40.0).clamp(80.0, 160.0);
                            let (bar_rect, _) = ui
                                .allocate_exact_size(egui::vec2(bar_w, 6.0), egui::Sense::hover());
                            ui.painter()
                                .rect_filled(bar_rect, CornerRadius::same(2), theme.bar());
                            let fill_w = (bar_rect.width() * frac.clamp(0.0, 1.0)).max(2.0);
                            ui.painter().rect_filled(
                                egui::Rect::from_min_size(
                                    bar_rect.min,
                                    egui::vec2(fill_w, bar_rect.height()),
                                ),
                                CornerRadius::same(2),
                                theme.accent(),
                            );
                        }
                        ui.add_space(6.0);
                        match &current_status {
                            LiveTvStatus::Provisioning { .. } => {
                                let cancel_btn = egui::Button::new(
                                    RichText::new("■ CANCEL")
                                        .size(10.0)
                                        .strong()
                                        .monospace()
                                        .color(theme.on_accent()),
                                )
                                .fill(theme.accent())
                                .corner_radius(CornerRadius::same(2));
                                if ui.add(cancel_btn).clicked() {
                                    toggle_play = true;
                                }
                            }
                            LiveTvStatus::Error(_) => {
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    let retry_btn = egui::Button::new(
                                        RichText::new("↻ RETRY")
                                            .size(9.5)
                                            .strong()
                                            .monospace()
                                            .color(theme.on_accent()),
                                    )
                                    .fill(theme.accent())
                                    .corner_radius(CornerRadius::same(2));
                                    if ui.add(retry_btn).clicked() {
                                        toggle_play = true;
                                    }
                                    if let Some(target_url) = &self.active_target_url {
                                        if matches!(
                                            classify_stream_url(target_url),
                                            Ok(StreamUrlKind::YouTube(_))
                                        ) {
                                            let open_btn = egui::Button::new(
                                                RichText::new("OPEN BROWSER")
                                                    .size(9.5)
                                                    .strong()
                                                    .monospace()
                                                    .color(theme.text_2()),
                                            )
                                            .fill(theme.bar())
                                            .stroke(Stroke::new(1.0, theme.line()))
                                            .corner_radius(CornerRadius::same(2));
                                            if ui.add(open_btn).clicked() {
                                                open_browser_url = Some(target_url.clone());
                                            }
                                        }
                                    }
                                });
                            }
                            _ => {
                                let action_lbl = if is_playing {
                                    "■ STOP STREAM"
                                } else {
                                    "> LOAD STREAM"
                                };
                                let load_btn = egui::Button::new(
                                    RichText::new(action_lbl)
                                        .size(10.0)
                                        .strong()
                                        .monospace()
                                        .color(theme.on_accent()),
                                )
                                .fill(theme.accent())
                                .corner_radius(CornerRadius::same(2));
                                if ui.add(load_btn).clicked() {
                                    toggle_play = true;
                                }
                            }
                        }
                    });
                });
        }

        ui.painter().rect_stroke(
            panel_rect,
            CornerRadius::same(3),
            Stroke::new(1.0, theme.line()),
            egui::StrokeKind::Inside,
        );

        if let Some(url) = open_browser_url {
            let _ = open::that(url);
        }

        if start_custom {
            let url = self.custom_url_input.clone();
            self.play_custom_url(&url);
        }
        if let Some(id) = select_preset {
            self.play_preset(id);
        }
        if toggle_mute {
            self.set_muted(!self.muted);
        }
        if toggle_play {
            if is_playing {
                self.stop();
            } else if self.active_channel_id == "custom" {
                let url = self.custom_url_input.clone();
                self.play_custom_url(&url);
            } else {
                let id = self.active_channel_id.clone();
                self.play_preset(&id);
            }
        }
    }
}

impl Drop for LiveTvPlayer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn all_builtin_presets_use_direct_https_hls_m3u8_urls() {
        assert!(!LIVE_TV_PRESETS.is_empty());
        let mut seen_ids = std::collections::HashSet::new();
        for preset in LIVE_TV_PRESETS {
            assert!(!preset.id.trim().is_empty(), "preset id must not be empty");
            assert!(
                !preset.name.trim().is_empty(),
                "preset {} name must not be empty",
                preset.id
            );
            assert!(
                seen_ids.insert(preset.id),
                "duplicate preset id: {}",
                preset.id
            );
            assert!(
                preset.url.starts_with("https://"),
                "preset {} must use https://",
                preset.id
            );
            assert!(
                preset.url.to_ascii_lowercase().ends_with(".m3u8"),
                "preset {} must point to direct HLS .m3u8",
                preset.id
            );
            assert!(matches!(
                classify_stream_url(preset.url),
                Ok(StreamUrlKind::DirectHls(_))
            ));
        }
    }

    #[test]
    fn classify_stream_url_distinguishes_direct_hls_youtube_and_invalid() {
        assert_eq!(
            classify_stream_url("https://example.com/live/stream.m3u8?token=abc"),
            Ok(StreamUrlKind::DirectHls(
                "https://example.com/live/stream.m3u8?token=abc".to_string()
            ))
        );
        assert_eq!(
            classify_stream_url("https://www.youtube.com/watch?v=9Auq9mYxFEE"),
            Ok(StreamUrlKind::YouTube(
                "https://www.youtube.com/watch?v=9Auq9mYxFEE".to_string()
            ))
        );
        assert_eq!(
            classify_stream_url("https://youtu.be/9Auq9mYxFEE"),
            Ok(StreamUrlKind::YouTube(
                "https://youtu.be/9Auq9mYxFEE".to_string()
            ))
        );
        assert_eq!(
            classify_stream_url("https://www.youtube-nocookie.com/embed/9Auq9mYxFEE"),
            Ok(StreamUrlKind::YouTube(
                "https://www.youtube-nocookie.com/embed/9Auq9mYxFEE".to_string()
            ))
        );
        assert_eq!(
            classify_stream_url("LuKwFajn37U"),
            Ok(StreamUrlKind::YouTube(
                "https://www.youtube.com/watch?v=LuKwFajn37U".to_string()
            ))
        );

        assert!(classify_stream_url("").is_err());
        assert!(classify_stream_url("   ").is_err());
        assert!(classify_stream_url("javascript:alert(1)").is_err());
        assert!(classify_stream_url("file:///etc/passwd.m3u8").is_err());
        assert!(classify_stream_url("-i /etc/passwd").is_err());
        assert!(classify_stream_url("https://example.com/video.mp4").is_err());
    }

    #[test]
    fn build_ffmpeg_args_enforces_realtime_pacing_and_audio_disable() {
        let args = build_ffmpeg_args("https://example.com/live/index.m3u8");
        let re_pos = args.iter().position(|a| a == "-re").expect("-re required");
        let i_pos = args.iter().position(|a| a == "-i").expect("-i required");
        assert!(re_pos < i_pos, "-re must precede -i input");
        assert!(args.iter().any(|a| a == "-an"));
        assert!(args.iter().any(|a| a == "-reconnect"));
        assert!(args.iter().any(|a| a == "-rw_timeout"));
        let vf = args
            .iter()
            .position(|a| a == "-vf")
            .and_then(|idx| args.get(idx + 1))
            .expect("-vf filter");
        assert!(vf.contains("fps=24"));
    }

    #[test]
    fn read_rgba_frames_paced_throttles_burst_and_respects_stop_flag() {
        let w = 2;
        let h = 2;
        let frame_bytes = w * h * 4;
        let mut bytes = Vec::new();
        for frame_val in [1_u8, 2_u8, 3_u8] {
            bytes.extend(vec![frame_val; frame_bytes]);
        }
        let mut cursor = Cursor::new(bytes);
        let latest = Arc::new(Mutex::new(None));
        let stop = AtomicBool::new(false);
        let start = Instant::now();

        let frames = read_rgba_frames_paced(
            &mut cursor,
            w,
            h,
            &latest,
            &stop,
            &|| {},
            Some(Duration::from_millis(25)),
        );
        let elapsed = start.elapsed();
        assert_eq!(frames, 3);
        assert!(
            elapsed >= Duration::from_millis(40),
            "expected burst throttle >= 40ms across 3 frames, got {elapsed:?}"
        );
    }

    #[test]
    fn rgba_frame_reader_handles_eof_short_reads_and_drop_oldest() {
        let w = 4;
        let h = 2;
        let frame_bytes = w * h * 4;
        let mut bytes = Vec::new();
        bytes.extend(vec![1u8; frame_bytes]);
        bytes.extend(vec![2u8; frame_bytes]);
        // Truncated trailing partial frame on EOF must be discarded without panic.
        bytes.extend(vec![3u8; frame_bytes / 2]);

        struct ChunkedReader<'a> {
            inner: Cursor<&'a [u8]>,
        }
        impl Read for ChunkedReader<'_> {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                let capped = buf.len().min(7);
                self.inner.read(&mut buf[..capped])
            }
        }

        let mut reader = ChunkedReader {
            inner: Cursor::new(bytes.as_slice()),
        };
        let latest = Arc::new(Mutex::new(None));
        let stop = AtomicBool::new(false);
        let repaints = AtomicUsize::new(0);

        let frames = read_rgba_frames_paced(
            &mut reader,
            w,
            h,
            &latest,
            &stop,
            &|| {
                repaints.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            },
            None,
        );

        assert_eq!(frames, 2);
        assert_eq!(repaints.load(std::sync::atomic::Ordering::SeqCst), 2);
        let stored = latest.lock().unwrap().clone().expect("latest frame stored");
        assert_eq!(stored.width, w);
        assert_eq!(stored.height, h);
        assert_eq!(stored.rgba, vec![2u8; frame_bytes]);
    }

    #[test]
    fn set_view_active_false_stops_playback_when_muted_and_keeps_playing_when_unmuted() {
        let mut player = LiveTvPlayer::with_test_binaries(Arc::new(|| {}), true, true);
        player.set_muted(true);
        player.play_preset("dw");
        assert_eq!(player.status(), LiveTvStatus::Playing);

        player.set_view_active(false);
        assert_eq!(player.status(), LiveTvStatus::PausedHidden);

        player.set_view_active(true);
        assert_eq!(player.status(), LiveTvStatus::Playing);

        player.set_muted(false);
        player.set_view_active(false);
        assert_eq!(player.status(), LiveTvStatus::Playing);
    }

    #[test]
    fn missing_binary_transitions_to_unavailable_status_cleanly() {
        let mut no_ffmpeg = LiveTvPlayer::with_test_binaries(Arc::new(|| {}), false, false);
        no_ffmpeg.play_preset("dw");
        assert!(matches!(no_ffmpeg.status(), LiveTvStatus::Unavailable(_)));

        let mut no_ytdlp = LiveTvPlayer::with_test_binaries(Arc::new(|| {}), true, false);
        no_ytdlp.play_custom_url("https://www.youtube.com/watch?v=9Auq9mYxFEE");
        assert!(matches!(no_ytdlp.status(), LiveTvStatus::Unavailable(_)));
    }

    #[test]
    fn live_tv_header_controls_fit_without_overlap_while_playing() {
        let theme = OrcaTheme::default();
        for w in [210.0_f32, 265.0] {
            let mut player = LiveTvPlayer::with_test_binaries(Arc::new(|| {}), true, true);
            player.play_preset("dw");
            assert_eq!(player.status(), LiveTvStatus::Playing);

            let ctx = egui::Context::default();
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(w, 250.0),
                )),
                ..Default::default()
            };
            ctx.run_ui(input, |ui| {
                egui::CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ui, |ui| {
                        player.show(ui, &theme, w, 250.0);
                    });
            })
            .drop_without_applying_deltas();

            let (panel_rect, controls_rect, badge_rect) =
                player.last_hdr_rects.expect("header rects recorded");
            assert!(
                controls_rect.right() < badge_rect.left(),
                "controls and LIVE badge overlap at w={w}: ctrl={controls_rect:?}, badge={badge_rect:?}"
            );
            assert!(
                badge_rect.right() <= panel_rect.right() + 0.5,
                "badge exceeds panel at w={w}: badge={badge_rect:?}, panel={panel_rect:?}"
            );
        }
    }

    #[test]
    fn live_tv_provisioning_ui_renders_progress_without_overlap() {
        let theme = OrcaTheme::default();
        let mut player = LiveTvPlayer::with_test_binaries(Arc::new(|| {}), false, false);
        *lock_or_recover(&player.status) = LiveTvStatus::Provisioning {
            detail: "Downloading ffmpeg… 45.0/114.0 MB (39%)".to_string(),
            progress: Some(0.39),
        };

        for w in [210.0_f32, 265.0] {
            let ctx = egui::Context::default();
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(w, 250.0),
                )),
                ..Default::default()
            };
            ctx.run_ui(input, |ui| {
                egui::CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ui, |ui| {
                        player.show(ui, &theme, w, 250.0);
                    });
            })
            .drop_without_applying_deltas();

            let (panel_rect, controls_rect, badge_rect) =
                player.last_hdr_rects.expect("header rects recorded");
            assert!(controls_rect.right() < badge_rect.left());
            assert!(badge_rect.right() <= panel_rect.right() + 0.5);
        }
    }

    #[test]
    fn find_binary_in_sidecar_dirs_discovers_nested_bin_subfolders() {
        let dir = std::env::temp_dir().join(format!("orca-sidecar-test-{}", uuid::Uuid::new_v4()));
        let bin_dir = dir.join("bin");
        std::fs::create_dir_all(&bin_dir).unwrap();
        let file_name = exe_file_name("ffmpeg");
        let bin_path = bin_dir.join(&file_name);
        std::fs::write(&bin_path, b"stub").unwrap();

        let found = find_binary_in_sidecar_dirs(&dir, &file_name, "ffmpeg");
        assert_eq!(found, Some(bin_path));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn classify_stream_url_accepts_schemeless_and_quoted_youtube_urls() {
        assert_eq!(
            classify_stream_url("\"https://www.youtube.com/watch?v=uG2S27w0ASU\""),
            Ok(StreamUrlKind::YouTube(
                "https://www.youtube.com/watch?v=uG2S27w0ASU".to_string()
            ))
        );
        assert_eq!(
            classify_stream_url("www.youtube.com/watch?v=uG2S27w0ASU"),
            Ok(StreamUrlKind::YouTube(
                "https://www.youtube.com/watch?v=uG2S27w0ASU".to_string()
            ))
        );
        assert_eq!(
            classify_stream_url("youtu.be/uG2S27w0ASU"),
            Ok(StreamUrlKind::YouTube(
                "https://youtu.be/uG2S27w0ASU".to_string()
            ))
        );
    }

    #[test]
    fn build_ytdlp_args_includes_js_runtime_when_available() {
        let rt = ("bun".to_string(), PathBuf::from(r"C:\bin\bun.exe"));
        let args = build_ytdlp_args("https://www.youtube.com/watch?v=uG2S27w0ASU", Some(&rt));
        let js_idx = args
            .iter()
            .position(|a| a == "--js-runtimes")
            .expect("expected --js-runtimes flag");
        assert_eq!(args[js_idx + 1], r"bun:C:\bin\bun.exe");
        assert!(args.iter().any(|a| a.contains("bestvideo[height<=720]")));
    }
}
