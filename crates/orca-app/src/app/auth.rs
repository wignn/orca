use super::*;

impl OrcaApp {
    pub(super) fn spawn_media_runtime_bootstrap(&mut self) {
        let (need_ffmpeg, need_ytdlp) = self.monitor.live_tv.missing_media_tools();
        if !need_ffmpeg && !need_ytdlp {
            return;
        }
        self.push_log("INFO", "Auto-bundling LiveTV media runtime in background...");
        let paths = self.core.paths().clone();
        let events = self.core.event_sink();
        let cancel = self.core.cancel_flag();
        self.core.spawn(async move {
            if cancel.load(Ordering::SeqCst) {
                return;
            }
            let mut ffmpeg_path = None;
            let mut ffplay_path = None;
            let mut ytdlp_path = None;
            let mut errors = Vec::new();

            if need_ytdlp {
                match orca_core::ytdlp::ensure_ytdlp_with_progress(&paths, &cancel, |_| {}).await {
                    Ok(path) => ytdlp_path = Some(path),
                    Err(err) => {
                        if !cancel.load(Ordering::SeqCst) {
                            errors.push(format!("yt-dlp: {err}"));
                        }
                    }
                }
            }

            if need_ffmpeg && !cancel.load(Ordering::SeqCst) {
                match orca_core::ffmpeg::ensure_ffmpeg_with_progress(&paths, &cancel, |_| {}).await
                {
                    Ok(installed) => {
                        ffmpeg_path = Some(installed.ffmpeg);
                        ffplay_path = installed.ffplay;
                    }
                    Err(err) => {
                        if !cancel.load(Ordering::SeqCst) {
                            errors.push(format!("ffmpeg: {err}"));
                        }
                    }
                }
            }

            if !cancel.load(Ordering::SeqCst) {
                events.emit(CoreEvent::MediaRuntimeReady {
                    ffmpeg: ffmpeg_path,
                    ffplay: ffplay_path,
                    ytdlp: ytdlp_path,
                    error: (!errors.is_empty()).then(|| errors.join("; ")),
                });
            }
        });
    }

    pub(super) fn spawn_auth_check(&self) {
        let events = self.core.event_sink();
        let cancel = self.core.cancel_flag();
        self.core.spawn_blocking(move || {
            if cancel.load(Ordering::SeqCst) {
                return;
            }
            let profile = core_auth::auth_status();
            if !cancel.load(Ordering::SeqCst) {
                events.emit(CoreEvent::AuthChanged(profile));
            }
        });
    }

    pub(super) fn is_startup_update_splash_active(&self) -> bool {
        !self.offline_preview && self.startup_update_gate != StartupUpdateGate::Done
    }

    pub(super) fn is_login_only_mode(&self) -> bool {
        self.auth.is_none() && !self.offline_preview
    }

    pub(super) fn is_compact_window_mode(&self) -> bool {
        !self.offline_preview && (self.is_startup_update_splash_active() || self.auth.is_none())
    }


    pub(super) fn cancel_google_login(&mut self) {
        if let Some(flag) = self.auth_login_cancel.take() {
            flag.store(true, Ordering::SeqCst);
        }
        self.auth_busy = false;
        self.push_log("INFO", "Google OAuth sign-in cancelled.");
    }

    pub(super) fn trigger_google_login(&mut self) {
        if self.auth_busy {
            return;
        }
        self.auth_busy = true;
        self.auth_error = None;
        let login_cancel = Arc::new(AtomicBool::new(false));
        self.auth_login_cancel = Some(Arc::clone(&login_cancel));
        self.push_log("INFO", "Launching Google OAuth desktop sign-in...");
        let events = self.core.event_sink();
        let cancel = self.core.cancel_flag();
        if self
            .core
            .spawn(async move {
                match core_auth::google_login_with_cancel(&login_cancel).await {
                    Ok(profile) => events.emit(CoreEvent::AuthChanged(Some(profile))),
                    Err(err) => {
                        if !login_cancel.load(Ordering::SeqCst) && !cancel.load(Ordering::SeqCst) {
                            events.emit(CoreEvent::Error(format!("Google sign-in failed: {err}")));
                        }
                    }
                }
            })
            .is_none()
        {
            self.auth_login_cancel = None;
            self.auth_busy = false;
        }
    }

    pub(super) fn trigger_sign_out(&mut self) {
        self.trigger_sign_out_with(core_auth::clear_credentials);
    }

    pub(super) fn trigger_sign_out_with<F>(&mut self, clear_credentials: F)
    where
        F: FnOnce() -> Result<(), String> + Send + 'static,
    {
        if self.auth_busy {
            return;
        }
        self.auth_busy = true;
        self.auth_error = None;
        self.push_log("INFO", "Clearing session credentials...");
        let pia = Arc::clone(self.core.pia());
        let events = self.core.event_sink();
        if self
            .core
            .spawn_blocking(move || match clear_credentials() {
                Ok(()) => {
                    pia.shutdown();
                    events.emit(CoreEvent::AuthChanged(None));
                }
                Err(err) => events.emit(CoreEvent::Error(format!("Sign-out failed: {err}"))),
            })
            .is_none()
        {
            self.auth_busy = false;
        }
    }


    pub(super) fn spawn_update_check(&mut self, silent: bool) {
        if self.settings_state.updater.status == UpdaterStatus::Checking || self.core.is_cancelled()
        {
            return;
        }
        self.settings_state.updater.status = UpdaterStatus::Checking;
        if !silent {
            self.settings_state.updater.error = None;
        }
        let events = self.core.event_sink();
        let cancel = self.core.cancel_flag();
        self.core.spawn(async move {
            if cancel.load(Ordering::SeqCst) {
                return;
            }
            let res = check_for_updates(env!("CARGO_PKG_VERSION")).await;
            if !cancel.load(Ordering::SeqCst) {
                events.emit(CoreEvent::UpdateChecked {
                    silent,
                    result: res,
                });
            }
        });
    }

    pub(super) fn spawn_update_download(&mut self) {
        let upd = &mut self.settings_state.updater;
        let (Some(version), Some(url), Some(signature)) = (
            upd.available_version.clone(),
            upd.download_url.clone(),
            upd.signature.clone(),
        ) else {
            return;
        };
        if upd.status == UpdaterStatus::Downloading || self.core.is_cancelled() {
            return;
        }
        upd.status = UpdaterStatus::Downloading;
        upd.downloaded_bytes = 0;
        upd.total_bytes = None;
        upd.error = None;

        let info = UpdateInfo {
            version,
            notes: upd.release_notes.clone(),
            pub_date: upd.pub_date.clone(),
            download_url: url,
            signature,
        };
        let dest_dir = self.core.paths().app_data_dir().join("updates");
        let events = self.core.event_sink();
        let cancel = self.core.cancel_flag();
        self.core.spawn(async move {
            if cancel.load(Ordering::SeqCst) {
                return;
            }
            let progress_events = events.clone();
            let progress_cancel = Arc::clone(&cancel);
            let res = download_and_verify_update_with_progress(
                &info,
                &dest_dir,
                move |downloaded, total| {
                    if !progress_cancel.load(Ordering::SeqCst) {
                        progress_events.emit(CoreEvent::UpdateDownloadProgress { downloaded, total });
                    }
                },
            )
            .await;
            if !cancel.load(Ordering::SeqCst) {
                events.emit(CoreEvent::UpdateDownloadFinished(res));
            }
        });
    }

    pub(super) fn launch_verified_installer(&mut self, ctx: &egui::Context) {
        let Some(path) = self.settings_state.updater.downloaded_path.clone() else {
            return;
        };
        if !path.is_file() {
            self.set_cmd_hint(format!("Installer not found at {}", path.display()));
            return;
        }
        match open::that(&path) {
            Ok(()) => {
                self.persist_terminal_geometry_if_needed();
                self.flush_alpha_state();
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Err(err) => {
                self.set_cmd_hint(format!("Could not launch installer: {err}"));
            }
        }
    }


    pub(super) fn sync_auth_avatar(&mut self, next_url: Option<String>) {
        if self.auth_avatar_url == next_url {
            return;
        }
        self.auth_avatar_url = next_url.clone();
        self.auth_avatar_tex = None;
        if let Some(url) = next_url {
            let tx = self.auth_avatar_tx.clone();
            self.spawn_image_fetches(vec![url], tx, |bytes| decode_circular_avatar(bytes, 88));
        }
    }

    pub(super) fn poll_auth_avatar(&mut self, ctx: &egui::Context) {
        while let Ok((url, outcome)) = self.auth_avatar_rx.try_recv() {
            if self.auth_avatar_url.as_deref() != Some(url.as_str()) {
                continue;
            }
            if let Ok(img) = outcome {
                let tex = ctx.load_texture(
                    format!("orca_auth_avatar_{url}"),
                    img,
                    egui::TextureOptions::LINEAR,
                );
                self.auth_avatar_tex = Some(tex);
            }
        }
    }

}
