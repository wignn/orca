use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;

use egui::{
    Align, ColorImage, CornerRadius, Frame, Layout, Margin, RichText, Stroke, TextEdit,
    TextureHandle, TextureOptions,
};
use orca_core::RepaintHook;

use crate::theme::OrcaTheme;

pub const LIVE_TV_WIDTH: usize = 640;
pub const LIVE_TV_HEIGHT: usize = 360;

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
        id: "france24",
        name: "FRANCE 24",
        url: "https://live.france24.com/hls/live/2037218-b/F24_EN_HI_HLS/master_5000.m3u8",
    },
    LiveTvPreset {
        id: "aljazeera",
        name: "AL JAZEERA",
        url: "https://live-hls-web-aje.getaj.net/AJE/index.m3u8",
    },
    LiveTvPreset {
        id: "nhk",
        name: "NHK WORLD",
        url: "https://nhkwlive-ojp.akamaized.net/hls/live/2003459/nhkwlive-ojp-en/index.m3u8",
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LiveTvStatus {
    Idle,
    Resolving,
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
    clean == "youtube.com" || clean.ends_with(".youtube.com") || clean == "youtu.be"
}

pub fn classify_stream_url(raw: &str) -> Result<StreamUrlKind, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Stream URL cannot be empty".to_string());
    }
    if trimmed.starts_with('-') {
        return Err("Invalid stream URL".to_string());
    }
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("Stream URL contains invalid whitespace or control characters".to_string());
    }

    let lower = trimmed.to_ascii_lowercase();
    let rest = if let Some(r) = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))
    {
        r
    } else {
        return Err("Only http:// or https:// stream URLs are supported".to_string());
    };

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
        return Ok(StreamUrlKind::YouTube(trimmed.to_string()));
    }

    let path_and_more = &rest[auth_end..];
    let path_only = path_and_more
        .split(['?', '#'])
        .next()
        .unwrap_or("");
    if path_only.ends_with(".m3u8") {
        return Ok(StreamUrlKind::DirectHls(trimmed.to_string()));
    }

    Err("Custom URL must be a direct HLS (.m3u8) playlist or YouTube stream".to_string())
}

/// Reads raw `width x height` RGBA frames from `reader` into `latest` (drop-oldest),
/// retrying `Interrupted`, handling short reads, and discarding incomplete trailing frames on EOF.
pub fn read_rgba_frames<R: Read>(
    reader: &mut R,
    width: usize,
    height: usize,
    latest: &Arc<Mutex<Option<VideoFrame>>>,
    stop_flag: &AtomicBool,
    repaint: &(dyn Fn() + Send + Sync),
) -> usize {
    let Some(frame_bytes) = width.checked_mul(height).and_then(|px| px.checked_mul(4)) else {
        return 0;
    };
    if frame_bytes == 0 {
        return 0;
    }

    let mut frames_read = 0_usize;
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

        {
            let mut slot = lock_or_recover(latest);
            *slot = Some(VideoFrame {
                width,
                height,
                rgba: buf,
            });
        }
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
}

impl BinaryPaths {
    fn discover() -> Self {
        Self {
            ffmpeg: find_binary("ffmpeg", true),
            ffplay: find_binary("ffplay", true),
            mpv: find_binary("mpv", false),
            ytdlp: find_binary("yt-dlp", false),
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

fn find_binary(stem: &str, check_sidecar: bool) -> Option<PathBuf> {
    let file_name = exe_file_name(stem);
    if check_sidecar {
        if let Ok(exe_path) = std::env::current_exe() {
            if let Some(dir) = exe_path.parent() {
                let candidate = dir.join(&file_name);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }

    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(&file_name);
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
    }
    None
}

#[derive(Default)]
struct ChildHandles {
    resolver: Option<Child>,
    video: Option<Child>,
    audio: Option<Child>,
}

fn kill_and_reap(child_opt: Option<Child>) {
    if let Some(mut child) = child_opt {
        let _ = child.kill();
        let _ = child.wait();
    }
}

fn spawn_audio_child(binaries: &BinaryPaths, url: &str) -> Option<Child> {
    if let Some(ffplay) = &binaries.ffplay {
        if let Ok(child) = Command::new(ffplay)
            .args(["-nodisp", "-loglevel", "quiet", "-autoexit", url])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            return Some(child);
        }
    }
    if let Some(mpv) = &binaries.mpv {
        if let Ok(child) = Command::new(mpv)
            .args(["--no-video", "--really-quiet", url])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            return Some(child);
        }
    }
    None
}

fn resolve_youtube_url(
    ytdlp_path: &Path,
    youtube_url: &str,
    handles: &Arc<Mutex<ChildHandles>>,
    stop_flag: &AtomicBool,
) -> Result<String, String> {
    if stop_flag.load(Ordering::SeqCst) {
        return Err("Cancelled".to_string());
    }
    let mut child = Command::new(ytdlp_path)
        .args(["-g", "-f", "best", "--", youtube_url])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Failed to start yt-dlp: {e}"))?;

    let mut stdout = child.stdout.take();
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

    if stop_flag.load(Ordering::SeqCst) {
        return Err("Cancelled".to_string());
    }
    if !status.is_some_and(|s| s.success()) {
        return Err("yt-dlp could not resolve stream URL".to_string());
    }

    let resolved = output
        .lines()
        .map(str::trim)
        .find(|line| line.starts_with("https://") || line.starts_with("http://"))
        .ok_or_else(|| "yt-dlp returned no valid HTTP/HTTPS stream URL".to_string())?;
    Ok(resolved.to_string())
}

pub struct LiveTvPlayer {
    repaint: RepaintHook,
    binaries: BinaryPaths,
    spawn_enabled: bool,
    active_channel_id: String,
    custom_url_input: String,
    active_target_url: Option<String>,
    resolved_url: Arc<Mutex<Option<String>>>,
    show_custom_input: bool,
    muted: bool,
    view_active: bool,
    status: Arc<Mutex<LiveTvStatus>>,
    latest_frame: Arc<Mutex<Option<VideoFrame>>>,
    texture: Option<TextureHandle>,
    handles: Arc<Mutex<ChildHandles>>,
    stop_flag: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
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
            show_custom_input: false,
            muted: true,
            view_active: true,
            status: Arc::new(Mutex::new(LiveTvStatus::Idle)),
            latest_frame: Arc::new(Mutex::new(None)),
            texture: None,
            handles: Arc::new(Mutex::new(ChildHandles::default())),
            stop_flag: Arc::new(AtomicBool::new(false)),
            worker: None,
        }
    }

    #[cfg(test)]
    pub fn status(&self) -> LiveTvStatus {
        lock_or_recover(&self.status).clone()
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

        if self.binaries.ffmpeg.is_none() {
            *lock_or_recover(&self.status) = LiveTvStatus::Unavailable(
                "ffmpeg binary not found (install ffmpeg or bundle next to executable)".to_string(),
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

        if !self.spawn_enabled {
            *lock_or_recover(&self.status) = LiveTvStatus::Playing;
            (self.repaint)();
            return;
        }

        self.stop_flag = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&self.stop_flag);
        let status = Arc::clone(&self.status);
        let latest_frame = Arc::clone(&self.latest_frame);
        let handles = Arc::clone(&self.handles);
        let resolved_slot = Arc::clone(&self.resolved_url);
        let repaint = Arc::clone(&self.repaint);
        let binaries = self.binaries.clone();
        let start_muted = self.muted;

        *lock_or_recover(&status) = LiveTvStatus::Resolving;
        repaint();

        let worker = std::thread::Builder::new()
            .name("orca-live-tv".to_string())
            .spawn(move || {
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
                        match resolve_youtube_url(ytdlp_path, &yt_url, &handles, &stop_flag) {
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

                let filter = format!(
                    "scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2",
                    w = LIVE_TV_WIDTH,
                    h = LIVE_TV_HEIGHT
                );
                let mut child = match Command::new(ffmpeg_path)
                    .args([
                        "-loglevel",
                        "error",
                        "-reconnect",
                        "1",
                        "-reconnect_streamed",
                        "1",
                        "-reconnect_delay_max",
                        "5",
                        "-i",
                        &stream_url,
                        "-vf",
                        &filter,
                        "-r",
                        "24",
                        "-f",
                        "rawvideo",
                        "-pix_fmt",
                        "rgba",
                        "pipe:1",
                    ])
                    .stdin(Stdio::null())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null())
                    .spawn()
                {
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

                let frames = read_rgba_frames(
                    &mut stdout,
                    LIVE_TV_WIDTH,
                    LIVE_TV_HEIGHT,
                    &latest_frame,
                    &stop_flag,
                    &*repaint,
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

    pub fn show(&mut self, ui: &mut egui::Ui, theme: &OrcaTheme, width: f32, height: f32) {
        if let Some(frame) = lock_or_recover(&self.latest_frame).take() {
            let image = ColorImage::from_rgba_unmultiplied([frame.width, frame.height], &frame.rgba);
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
            LiveTvStatus::Playing | LiveTvStatus::Resolving
        );
        let active_label = self.active_label().to_string();

        let mut select_preset: Option<&'static str> = None;
        let mut toggle_play = false;
        let mut toggle_mute = false;
        let mut start_custom = false;

        let hdr_h = 24.0;
        let w = width.max(120.0);
        let h = height.max(hdr_h + 40.0);
        let body_h = (h - hdr_h - 2.0).max(30.0);

        ui.allocate_ui_with_layout(egui::vec2(w, h), Layout::top_down(Align::Min), |ui| {
            ui.set_min_size(egui::vec2(w, h));
            ui.set_max_size(egui::vec2(w, h));

            Frame::NONE
                .fill(theme.panel())
                .stroke(Stroke::new(1.0, theme.line()))
                .corner_radius(CornerRadius::same(3))
                .inner_margin(Margin::ZERO)
                .show(ui, |ui| {
                    ui.set_min_size(egui::vec2(w, h));
                    ui.set_max_size(egui::vec2(w, h));
                    ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);

                    // Flush .ph header matching LiveTV.tsx:92-152
                    let (hdr_rect, _) =
                        ui.allocate_exact_size(egui::vec2(w, hdr_h), egui::Sense::hover());
                    ui.painter()
                        .rect_filled(hdr_rect, CornerRadius::ZERO, theme.bar_2());
                    ui.painter().line_segment(
                        [
                            egui::Pos2::new(hdr_rect.left(), hdr_rect.bottom()),
                            egui::Pos2::new(hdr_rect.right(), hdr_rect.bottom()),
                        ],
                        Stroke::new(1.0, theme.line()),
                    );
                    let code_rect =
                        egui::Rect::from_min_size(hdr_rect.min, egui::vec2(40.0, hdr_h));
                    ui.painter()
                        .rect_filled(code_rect, CornerRadius::ZERO, theme.code_bg());
                    ui.painter().line_segment(
                        [
                            egui::Pos2::new(code_rect.right(), code_rect.top()),
                            egui::Pos2::new(code_rect.right(), code_rect.bottom()),
                        ],
                        Stroke::new(1.0, theme.line()),
                    );
                    ui.painter().text(
                        code_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "TV",
                        egui::FontId::monospace(10.5),
                        theme.amber(),
                    );

                    let inner_hdr = egui::Rect::from_min_max(
                        egui::Pos2::new(code_rect.right() + 5.0, hdr_rect.top()),
                        egui::Pos2::new(
                            (hdr_rect.right() - 6.0).max(code_rect.right() + 20.0),
                            hdr_rect.bottom(),
                        ),
                    );
                    ui.scope_builder(egui::UiBuilder::new().max_rect(inner_hdr), |ui| {
                        ui.horizontal_centered(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            egui::ComboBox::from_id_salt("f1_livetv_channel_combo")
                                .selected_text(
                                    RichText::new(&active_label)
                                        .size(9.5)
                                        .monospace()
                                        .color(theme.amber()),
                                )
                                .width(84.0)
                                .show_ui(ui, |ui| {
                                    for preset in LIVE_TV_PRESETS {
                                        if ui
                                            .selectable_label(
                                                self.active_channel_id == preset.id,
                                                preset.name,
                                            )
                                            .clicked()
                                        {
                                            select_preset = Some(preset.id);
                                        }
                                    }
                                });

                            let url_btn = egui::Button::new(
                                RichText::new("+URL")
                                    .size(9.0)
                                    .strong()
                                    .monospace()
                                    .color(if self.show_custom_input {
                                        theme.on_amber()
                                    } else {
                                        theme.text_2()
                                    }),
                            )
                            .fill(if self.show_custom_input {
                                theme.amber()
                            } else {
                                theme.bar()
                            })
                            .corner_radius(CornerRadius::same(2));
                            if ui.add(url_btn).clicked() {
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
                            if ui.add(mute_btn).clicked() {
                                toggle_mute = true;
                            }

                            if is_playing {
                                let stop_btn = egui::Button::new(
                                    RichText::new("STOP")
                                        .size(9.0)
                                        .strong()
                                        .monospace()
                                        .color(theme.down()),
                                )
                                .fill(theme.bar())
                                .corner_radius(CornerRadius::same(2));
                                if ui.add(stop_btn).clicked() {
                                    toggle_play = true;
                                }
                            }

                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let (badge, badge_color) = match &current_status {
                                    LiveTvStatus::Playing => ("LIVE", theme.up()),
                                    LiveTvStatus::Resolving => ("CONN", theme.amber()),
                                    LiveTvStatus::PausedHidden => ("PAUSED", theme.warn()),
                                    LiveTvStatus::Unavailable(_) => ("NO BIN", theme.warn()),
                                    LiveTvStatus::Error(_) => ("ERR", theme.down()),
                                    LiveTvStatus::Idle => ("STANDBY", theme.muted()),
                                };
                                ui.label(
                                    RichText::new(badge)
                                        .size(9.5)
                                        .strong()
                                        .monospace()
                                        .color(badge_color),
                                );
                            });
                        });
                    });

                    ui.allocate_ui_with_layout(
                        egui::vec2(w, body_h),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_min_size(egui::vec2(w, body_h));
                            ui.set_max_size(egui::vec2(w, body_h));

                            let mut extra_h = 0.0;
                            if self.show_custom_input {
                                extra_h = 26.0;
                                Frame::NONE
                                    .fill(theme.bar_2())
                                    .inner_margin(Margin::symmetric(6, 3))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new("URL:")
                                                    .size(9.5)
                                                    .strong()
                                                    .color(theme.amber()),
                                            );
                                            let input_w = (w - 86.0).max(80.0);
                                            let resp = ui.add_sized(
                                                [input_w, 18.0],
                                                TextEdit::singleline(&mut self.custom_url_input)
                                                    .hint_text("https://...m3u8 or YouTube")
                                                    .font(egui::FontId::monospace(9.5)),
                                            );
                                            if (resp.lost_focus()
                                                && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                                                || ui.small_button("PLAY").clicked()
                                            {
                                                start_custom = true;
                                            }
                                        });
                                    });
                            }

                            let surf_h = (body_h - extra_h).max(40.0);
                            if current_status == LiveTvStatus::Playing {
                                if let Some(tex) = &self.texture {
                                    let aspect_h = (w * (9.0 / 16.0)).min(surf_h);
                                    let aspect_w = (aspect_h * (16.0 / 9.0)).min(w);
                                    let pad_v = ((surf_h - aspect_h) * 0.5).max(0.0);
                                    ui.add_space(pad_v);
                                    ui.centered_and_justified(|ui| {
                                        ui.add(
                                            egui::Image::from_texture(
                                                egui::load::SizedTexture::new(
                                                    tex.id(),
                                                    egui::vec2(aspect_w, aspect_h),
                                                ),
                                            )
                                            .fit_to_exact_size(egui::vec2(aspect_w, aspect_h)),
                                        );
                                    });
                                    return;
                                }
                            }

                            // Standby / connecting surface matching .tv-standby in LiveTV.tsx:187-197
                            Frame::NONE
                                .fill(theme.bg())
                                .inner_margin(Margin::same(10))
                                .show(ui, |ui| {
                                    ui.set_min_size(egui::vec2(
                                        (w - 20.0).max(80.0),
                                        (surf_h - 20.0).max(40.0),
                                    ));
                                    ui.vertical_centered(|ui| {
                                        ui.add_space(((surf_h - 90.0) * 0.45).max(6.0));
                                        Frame::NONE
                                            .stroke(Stroke::new(1.0, theme.amber()))
                                            .inner_margin(Margin::symmetric(6, 2))
                                            .show(ui, |ui| {
                                                ui.label(
                                                    RichText::new(&active_label)
                                                        .size(9.5)
                                                        .strong()
                                                        .monospace()
                                                        .color(theme.amber()),
                                                );
                                            });
                                        ui.add_space(6.0);
                                        let (msg, msg_col) = match &current_status {
                                            LiveTvStatus::Idle => (
                                                "On-demand broadcast · idle to save CPU/RAM",
                                                theme.muted(),
                                            ),
                                            LiveTvStatus::Resolving => (
                                                "Connecting HLS broadcast stream…",
                                                theme.amber(),
                                            ),
                                            LiveTvStatus::Playing => (
                                                "Buffering initial video frames…",
                                                theme.amber(),
                                            ),
                                            LiveTvStatus::PausedHidden => (
                                                "Muted LiveTV paused while Monitor is hidden",
                                                theme.muted(),
                                            ),
                                            LiveTvStatus::Unavailable(e) => {
                                                (e.as_str(), theme.warn())
                                            }
                                            LiveTvStatus::Error(e) => (e.as_str(), theme.down()),
                                        };
                                        ui.label(
                                            RichText::new(msg).size(9.5).monospace().color(msg_col),
                                        );
                                        ui.add_space(6.0);
                                        let load_btn = egui::Button::new(
                                            RichText::new(if is_playing {
                                                "■ STOP STREAM"
                                            } else {
                                                "> LOAD STREAM"
                                            })
                                            .size(10.0)
                                            .strong()
                                            .monospace()
                                            .color(theme.on_amber()),
                                        )
                                        .fill(theme.amber())
                                        .corner_radius(CornerRadius::same(2));
                                        if ui.add(load_btn).clicked() {
                                            toggle_play = true;
                                        }
                                    });
                                });
                        },
                    );
                });
        });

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
        assert_eq!(LIVE_TV_PRESETS.len(), 4);
        for preset in LIVE_TV_PRESETS {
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

        assert!(classify_stream_url("").is_err());
        assert!(classify_stream_url("   ").is_err());
        assert!(classify_stream_url("javascript:alert(1)").is_err());
        assert!(classify_stream_url("file:///etc/passwd.m3u8").is_err());
        assert!(classify_stream_url("-i /etc/passwd").is_err());
        assert!(classify_stream_url("https://example.com/video.mp4").is_err());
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

        let frames = read_rgba_frames(&mut reader, w, h, &latest, &stop, &|| {
            repaints.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        });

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
}
