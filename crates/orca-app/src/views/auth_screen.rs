use std::time::Duration;

use egui::{
    vec2, Align, Align2, Area, Button, Color32, CornerRadius, CursorIcon, FontId, Frame, Id,
    Layout, Margin, Order, Painter, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, TextureHandle,
    TextureOptions, Ui, Vec2,
};
use orca_core::auth::AuthProfile;

use crate::shell::paint_brand_mark_in_rect;
use crate::theme::{OrcaTheme, ResolvedTheme};
use crate::views::settings::{format_download_progress, UpdaterStatus, UpdaterUiState};

const LOGIN_BG_BYTES: &[u8] = include_bytes!("../../assets/login-bg.jpg");

/// Actions emitted by the login window and centered account profile modal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthScreenAction {
    SignInGoogle,
    CancelSignIn,
    SignOut,
    OpenSettings,
    CloseModal,
}

/// Actions emitted by the TradingView-style startup auto-update splash screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartupUpdateAction {
    InstallAndRestart,
    RetryCheckOrDownload,
    Skip,
}

/// Decodes and uploads the embedded cosmic login wallpaper texture onto `ctx`.
pub fn load_login_bg_texture(ctx: &egui::Context) -> Option<TextureHandle> {
    let reader = image::ImageReader::new(std::io::Cursor::new(LOGIN_BG_BYTES))
        .with_guessed_format()
        .ok()?;
    let decoded = reader.decode().ok()?;
    if decoded.width() == 0 || decoded.height() == 0 {
        return None;
    }
    let rgba = decoded.to_rgba8();
    let image = egui::ColorImage::from_rgba_unmultiplied(
        [rgba.width() as usize, rgba.height() as usize],
        rgba.as_raw(),
    );
    Some(ctx.load_texture("orca-login-bg", image, TextureOptions::LINEAR))
}

/// Computes normalized centered `object-fit: cover` UV coordinates matching `target_size`.
pub fn compute_cover_uv(tex_size: Vec2, target_size: Vec2) -> Rect {
    if tex_size.x <= 0.0 || tex_size.y <= 0.0 || target_size.x <= 0.0 || target_size.y <= 0.0 {
        return Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
    }
    let tex_aspect = tex_size.x / tex_size.y;
    let target_aspect = target_size.x / target_size.y;
    if (tex_aspect - target_aspect).abs() < 1e-4 {
        return Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
    }
    if target_aspect > tex_aspect {
        let visible_h = (tex_aspect / target_aspect).clamp(0.0, 1.0);
        let pad_v = (1.0 - visible_h) * 0.5;
        Rect::from_min_max(Pos2::new(0.0, pad_v), Pos2::new(1.0, 1.0 - pad_v))
    } else {
        let visible_w = (target_aspect / tex_aspect).clamp(0.0, 1.0);
        let pad_u = (1.0 - visible_w) * 0.5;
        Rect::from_min_max(Pos2::new(pad_u, 0.0), Pos2::new(1.0 - pad_u, 1.0))
    }
}

/// Paints the cosmic login wallpaper edge-to-edge onto `painter` behind the login UI.
pub fn paint_login_wallpaper(
    painter: &Painter,
    rect: Rect,
    theme: &OrcaTheme,
    tex: Option<&TextureHandle>,
) {
    painter.rect_filled(rect, CornerRadius::ZERO, theme.bg());

    if let Some(handle) = tex {
        let uv = compute_cover_uv(handle.size_vec2(), rect.size());
        painter.image(handle.id(), rect, uv, Color32::WHITE);
        let scrim = if theme.resolved() == ResolvedTheme::Dark {
            Color32::from_rgba_unmultiplied(5, 6, 10, 40)
        } else {
            Color32::from_rgba_unmultiplied(12, 14, 20, 68)
        };
        painter.rect_filled(rect, CornerRadius::ZERO, scrim);
    }
}

fn render_text_link(ui: &mut Ui, theme: &OrcaTheme, label: &str) -> bool {
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), FontId::proportional(11.5), theme.muted());
    let size = galley.size() + vec2(12.0, 6.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let color = if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        theme.text()
    } else {
        theme.muted()
    };
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(11.5),
        color,
    );
    resp.clicked()
}

fn auth_card_style(theme: &OrcaTheme) -> (bool, Color32, Stroke, Color32) {
    let is_dark = theme.resolved() == ResolvedTheme::Dark;
    if is_dark {
        (
            true,
            Color32::from_rgba_unmultiplied(10, 11, 15, 206),
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 24)),
            Color32::from_rgba_unmultiplied(255, 255, 255, 18),
        )
    } else {
        (
            false,
            Color32::from_rgba_unmultiplied(248, 249, 251, 224),
            Stroke::new(1.0, theme.line()),
            theme.line_2(),
        )
    }
}

fn paint_version_watermark(painter: &Painter, full_rect: Rect, theme: &OrcaTheme, is_dark: bool, version: &str) {
    let ver_color = if is_dark {
        Color32::from_rgba_unmultiplied(255, 255, 255, 72)
    } else {
        theme.muted()
    };
    painter.text(
        full_rect.left_bottom() + vec2(14.0, -10.0),
        Align2::LEFT_BOTTOM,
        format!("v{version}"),
        FontId::monospace(10.0),
        ver_color,
    );
}

fn render_primary_cta(ui: &mut Ui, theme: &OrcaTheme, width: f32, label: &str) -> bool {
    let (cta_rect, cta_resp) = ui.allocate_exact_size(vec2(width, 38.0), Sense::click());
    let fill = if cta_resp.is_pointer_button_down_on() {
        theme.accent().gamma_multiply(0.82)
    } else if cta_resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        theme.accent().gamma_multiply(0.93)
    } else {
        theme.accent()
    };
    ui.painter()
        .rect_filled(cta_rect, CornerRadius::same(6), fill);
    let label_galley = ui.painter().layout_no_wrap(
        label.to_string(),
        FontId::proportional(13.0),
        theme.on_accent(),
    );
    ui.painter().galley(
        Pos2::new(
            cta_rect.center().x - label_galley.size().x * 0.5,
            cta_rect.center().y - label_galley.size().y * 0.5,
        ),
        label_galley,
        theme.on_accent(),
    );
    cta_resp.clicked()
}

fn render_slim_progress_track(
    ui: &mut Ui,
    theme: &OrcaTheme,
    width: f32,
    fraction: Option<f32>,
    is_dark: bool,
) {
    let (track_rect, _) = ui.allocate_exact_size(vec2(width, 4.0), Sense::hover());
    let track_bg = if is_dark {
        Color32::from_rgba_unmultiplied(255, 255, 255, 22)
    } else {
        theme.bar_2()
    };
    ui.painter()
        .rect_filled(track_rect, CornerRadius::same(2), track_bg);

    match fraction {
        Some(frac) => {
            let clamped = frac.clamp(0.0, 1.0);
            if clamped > 0.0 {
                let fill_w = (track_rect.width() * clamped).max(6.0);
                let fill_rect = Rect::from_min_max(
                    track_rect.min,
                    Pos2::new((track_rect.min.x + fill_w).min(track_rect.max.x), track_rect.max.y),
                );
                ui.painter()
                    .rect_filled(fill_rect, CornerRadius::same(2), theme.accent());
            }
        }
        None => {
            let t = ui.input(|i| i.time);
            let cycle = (t * 0.95).fract() as f32;
            let seg_w = (track_rect.width() * 0.34).max(40.0);
            let travel = track_rect.width() + seg_w;
            let raw_start = track_rect.min.x - seg_w + travel * cycle;
            let x0 = raw_start.clamp(track_rect.min.x, track_rect.max.x);
            let x1 = (raw_start + seg_w).clamp(track_rect.min.x, track_rect.max.x);
            if x1 > x0 {
                let seg_rect =
                    Rect::from_min_max(Pos2::new(x0, track_rect.min.y), Pos2::new(x1, track_rect.max.y));
                ui.painter()
                    .rect_filled(seg_rect, CornerRadius::same(2), theme.accent());
            }
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
    }
}

/// Renders a minimal, centered startup auto-update card styled like the login screen.
pub fn render_startup_update_screen(
    ui: &mut Ui,
    theme: &OrcaTheme,
    updater: &UpdaterUiState,
    current_version: &str,
) -> Option<StartupUpdateAction> {
    let mut action = None;
    let full_rect = ui.max_rect();
    let avail = ui.available_size();
    let card_w = 332.0_f32.min((avail.x - 48.0).max(260.0));
    let est_h = match updater.status {
        UpdaterStatus::ReadyToInstall | UpdaterStatus::Error => 258.0,
        _ => 214.0,
    };
    let top_pad = ((avail.y - est_h) * 0.48).max(40.0);
    let (is_dark, card_fill, card_stroke, divider_col) = auth_card_style(theme);

    let subtitle = match updater.status {
        UpdaterStatus::Available | UpdaterStatus::Downloading | UpdaterStatus::ReadyToInstall => {
            if let Some(avail_ver) = updater.available_version.as_deref() {
                format!("v{current_version} -> v{avail_ver}")
            } else {
                format!("v{current_version}")
            }
        }
        _ => format!("v{current_version}"),
    };

    ui.vertical_centered(|ui| {
        ui.add_space(top_pad);
        ui.allocate_ui(vec2(card_w, 0.0), |ui| {
            Frame::NONE
                .fill(card_fill)
                .stroke(card_stroke)
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::symmetric(28, 26))
                .show(ui, |ui| {
                    let inner_w = ui.available_width();
                    ui.vertical_centered(|ui| {
                        let (mark_rect, _) =
                            ui.allocate_exact_size(vec2(32.0, 32.0), Sense::hover());
                        paint_brand_mark_in_rect(ui.painter(), mark_rect, theme);

                        ui.add_space(12.0);
                        ui.label(
                            RichText::new("ORCA Enterprise")
                                .size(17.5)
                                .strong()
                                .color(theme.text()),
                        );
                        ui.add_space(3.0);
                        ui.label(
                            RichText::new(subtitle)
                                .size(11.5)
                                .monospace()
                                .color(theme.muted()),
                        );

                        ui.add_space(20.0);
                        let skip_label = match updater.status {
                            UpdaterStatus::Checking
                            | UpdaterStatus::Idle
                            | UpdaterStatus::UpToDate
                            | UpdaterStatus::Available => {
                                render_slim_progress_track(ui, theme, inner_w, None, is_dark);
                                ui.add_space(10.0);
                                let status_text = if updater.status == UpdaterStatus::Available {
                                    "Preparing update download…"
                                } else {
                                    "Checking for updates…"
                                };
                                ui.label(
                                    RichText::new(status_text)
                                        .size(12.0)
                                        .color(theme.text_2()),
                                );
                                "Skip"
                            }
                            UpdaterStatus::Downloading => {
                                let (fraction, detail) = format_download_progress(
                                    updater.downloaded_bytes,
                                    updater.total_bytes,
                                );
                                let track_fraction =
                                    if matches!(fraction, Some(f) if f >= 1.0) {
                                        None
                                    } else {
                                        fraction
                                    };
                                render_slim_progress_track(
                                    ui,
                                    theme,
                                    inner_w,
                                    track_fraction,
                                    is_dark,
                                );
                                ui.add_space(10.0);
                                let left_text = if matches!(fraction, Some(f) if f >= 1.0) {
                                    "Verifying signature…"
                                } else {
                                    "Downloading update…"
                                };
                                ui.horizontal(|ui| {
                                    ui.set_width(inner_w);
                                    ui.label(
                                        RichText::new(left_text)
                                            .size(11.5)
                                            .color(theme.text_2()),
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.label(
                                            RichText::new(detail)
                                                .size(10.5)
                                                .monospace()
                                                .color(theme.muted()),
                                        );
                                    });
                                });
                                "Skip"
                            }
                            UpdaterStatus::ReadyToInstall => {
                                render_slim_progress_track(ui, theme, inner_w, Some(1.0), is_dark);
                                ui.add_space(10.0);
                                let ver_lbl = updater.available_version.as_deref().unwrap_or("next");
                                ui.label(
                                    RichText::new(format!("Update v{ver_lbl} verified and ready"))
                                        .size(12.0)
                                        .color(theme.up()),
                                );
                                ui.add_space(12.0);
                                if render_primary_cta(ui, theme, inner_w, "Install & Restart") {
                                    action = Some(StartupUpdateAction::InstallAndRestart);
                                }
                                "Continue without updating"
                            }
                            UpdaterStatus::Error => {
                                let err_msg = updater
                                    .error
                                    .as_deref()
                                    .unwrap_or("Could not complete update check.");
                                ui.label(RichText::new(err_msg).size(11.5).color(theme.down()));
                                ui.add_space(12.0);
                                if render_primary_cta(ui, theme, inner_w, "Retry") {
                                    action = Some(StartupUpdateAction::RetryCheckOrDownload);
                                }
                                "Continue to ORCA"
                            }
                        };

                        ui.add_space(14.0);
                        let (rule_rect, _) =
                            ui.allocate_exact_size(vec2(inner_w, 1.0), Sense::hover());
                        ui.painter().hline(
                            rule_rect.x_range(),
                            rule_rect.center().y,
                            Stroke::new(1.0, divider_col),
                        );

                        ui.add_space(10.0);
                        if render_text_link(ui, theme, skip_label) {
                            action = Some(StartupUpdateAction::Skip);
                        }
                    });
                });
        });
    });

    paint_version_watermark(ui.painter(), full_rect, theme, is_dark, current_version);
    action
}

/// Renders a minimal, centered single-column login card over the full-bleed wallpaper.
pub fn render_login_window(
    ui: &mut Ui,
    theme: &OrcaTheme,
    auth_checked: bool,
    auth_busy: bool,
    auth_error: Option<&str>,
    version: &str,
) -> Option<AuthScreenAction> {
    let mut action = None;
    let full_rect = ui.max_rect();
    let avail = ui.available_size();
    let card_w = 332.0_f32.min((avail.x - 48.0).max(260.0));
    let est_h = if auth_busy { 220.0 } else { 192.0 };
    let top_pad = ((avail.y - est_h) * 0.48).max(40.0);
    let (is_dark, card_fill, card_stroke, divider_col) = auth_card_style(theme);

    ui.vertical_centered(|ui| {
        ui.add_space(top_pad);
        ui.allocate_ui(vec2(card_w, 0.0), |ui| {
            Frame::NONE
                .fill(card_fill)
                .stroke(card_stroke)
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::symmetric(28, 26))
                .show(ui, |ui| {
                    let inner_w = ui.available_width();
                    ui.vertical_centered(|ui| {
                        let (mark_rect, _) =
                            ui.allocate_exact_size(vec2(32.0, 32.0), Sense::hover());
                        paint_brand_mark_in_rect(ui.painter(), mark_rect, theme);

                        ui.add_space(12.0);
                        ui.label(
                            RichText::new("ORCA Enterprise")
                                .size(17.5)
                                .strong()
                                .color(theme.text()),
                        );
                        ui.add_space(3.0);
                        ui.label(
                            RichText::new("Sign in to continue")
                                .size(12.0)
                                .color(theme.muted()),
                        );

                        ui.add_space(20.0);
                        if !auth_checked {
                            let (status_rect, _) =
                                ui.allocate_exact_size(vec2(inner_w, 38.0), Sense::hover());
                            let status_bg = if is_dark {
                                Color32::from_rgba_unmultiplied(255, 255, 255, 12)
                            } else {
                                theme.bar_2()
                            };
                            ui.painter()
                                .rect_filled(status_rect, CornerRadius::same(6), status_bg);
                            ui.painter().text(
                                status_rect.center(),
                                Align2::CENTER_CENTER,
                                "Checking session…",
                                FontId::proportional(12.0),
                                theme.muted(),
                            );
                        } else if auth_busy {
                            let (busy_rect, _) =
                                ui.allocate_exact_size(vec2(inner_w, 38.0), Sense::hover());
                            let busy_bg = if is_dark {
                                Color32::from_rgba_unmultiplied(255, 255, 255, 16)
                            } else {
                                theme.bar_2()
                            };
                            ui.painter()
                                .rect_filled(busy_rect, CornerRadius::same(6), busy_bg);
                            ui.painter().rect_stroke(
                                busy_rect,
                                CornerRadius::same(6),
                                Stroke::new(1.0, divider_col),
                                StrokeKind::Inside,
                            );
                            ui.painter().text(
                                busy_rect.center(),
                                Align2::CENTER_CENTER,
                                "Waiting for browser…",
                                FontId::proportional(12.5),
                                theme.text_2(),
                            );

                            ui.add_space(8.0);
                            if render_text_link(ui, theme, "Cancel") {
                                action = Some(AuthScreenAction::CancelSignIn);
                            }
                        } else if render_primary_cta(ui, theme, inner_w, "Continue with Google") {
                            action = Some(AuthScreenAction::SignInGoogle);
                        }

                        if let Some(err) = auth_error {
                            ui.add_space(8.0);
                            ui.label(RichText::new(err).size(11.0).color(theme.down()));
                        }
                    });
                });
        });
    });

    paint_version_watermark(ui.painter(), full_rect, theme, is_dark, version);
    action
}

/// Decodes avatar image bytes into a square `size_px × size_px` RGBA image masked to a smooth circle.
pub fn decode_circular_avatar(bytes: &[u8], size_px: u32) -> Result<egui::ColorImage, String> {
    if size_px == 0 {
        return Err("Avatar target size must be positive".to_string());
    }
    let reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| format!("Failed to inspect avatar image: {e}"))?;
    let decoded = reader
        .decode()
        .map_err(|e| format!("Failed to decode avatar image: {e}"))?;
    let (w, h) = (decoded.width(), decoded.height());
    if w == 0 || h == 0 {
        return Err("Avatar image has zero dimensions".to_string());
    }
    let side = w.min(h);
    let x0 = (w - side) / 2;
    let y0 = (h - side) / 2;
    let cropped = decoded.crop_imm(x0, y0, side, side);
    let resized = cropped.resize_exact(size_px, size_px, image::imageops::FilterType::Triangle);
    let mut rgba = resized.to_rgba8();

    let center = size_px as f32 * 0.5;
    let radius = (center - 0.5).max(0.5);
    for (x, y, pixel) in rgba.enumerate_pixels_mut() {
        let dx = x as f32 + 0.5 - center;
        let dy = y as f32 + 0.5 - center;
        let dist = (dx * dx + dy * dy).sqrt();
        let coverage = (radius - dist + 0.5).clamp(0.0, 1.0);
        pixel[3] = ((pixel[3] as f32) * coverage).round() as u8;
    }

    Ok(egui::ColorImage::from_rgba_unmultiplied(
        [size_px as usize, size_px as usize],
        rgba.as_raw(),
    ))
}

fn render_modal_backdrop(ctx: &egui::Context, id_salt: &'static str, alpha: u8) -> bool {
    let mut clicked = false;
    let viewport = ctx.viewport_rect();
    Area::new(Id::unique(id_salt))
        .order(Order::Middle)
        .fixed_pos(viewport.min)
        .show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(viewport.size(), Sense::click());
            ui.painter()
                .rect_filled(rect, CornerRadius::ZERO, Color32::from_black_alpha(alpha));
            if resp.clicked() {
                clicked = true;
            }
        });
    clicked
}

fn render_modal_close_button(ui: &mut Ui, theme: &OrcaTheme) -> bool {
    let btn = Button::new(RichText::new("✕").size(12.5).color(theme.muted()))
        .fill(Color32::TRANSPARENT)
        .stroke(Stroke::NONE)
        .min_size(vec2(24.0, 24.0));
    ui.add(btn).on_hover_text("Close (Esc)").clicked()
}

/// Renders a minimal, centered account profile modal for signed-in users.
pub fn render_account_modal(
    ctx: &egui::Context,
    theme: &OrcaTheme,
    profile: &AuthProfile,
    avatar_tex: Option<&TextureHandle>,
    ws_connected: bool,
    auth_busy: bool,
) -> Option<AuthScreenAction> {
    let mut action = None;
    let viewport = ctx.viewport_rect();
    let card_w = 340.0_f32.min((viewport.width() - 32.0).max(260.0));

    if render_modal_backdrop(ctx, "orca_account_modal_backdrop", 145) {
        action = Some(AuthScreenAction::CloseModal);
    }

    Area::new(Id::unique("orca_account_modal_card"))
        .order(Order::Foreground)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .show(ctx, |ui| {
            Frame::NONE
                .fill(theme.panel())
                .stroke(Stroke::new(1.0, theme.line()))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::symmetric(24, 20))
                .show(ui, |ui| {
                    let inner_w = (card_w - 48.0).max(210.0);
                    ui.set_width(inner_w);

                    let display_name = profile
                        .name
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .or_else(|| {
                            profile
                                .email
                                .as_deref()
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                        })
                        .unwrap_or("ORCA Member");
                    let initial = display_name
                        .chars()
                        .next()
                        .map(|c| c.to_ascii_uppercase().to_string())
                        .unwrap_or_else(|| "O".to_string());

                    ui.horizontal(|ui| {
                        let (avatar_rect, _) =
                            ui.allocate_exact_size(vec2(44.0, 44.0), Sense::hover());
                        if let Some(tex) = avatar_tex {
                            ui.painter().image(
                                tex.id(),
                                avatar_rect,
                                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                Color32::WHITE,
                            );
                            ui.painter().circle_stroke(
                                avatar_rect.center(),
                                22.0,
                                Stroke::new(1.0, theme.line()),
                            );
                        } else {
                            ui.painter().circle_filled(
                                avatar_rect.center(),
                                22.0,
                                theme.accent(),
                            );
                            ui.painter().text(
                                avatar_rect.center(),
                                Align2::CENTER_CENTER,
                                initial,
                                FontId::proportional(18.0),
                                theme.on_accent(),
                            );
                        }

                        ui.add_space(12.0);
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new(display_name)
                                    .size(15.5)
                                    .strong()
                                    .color(theme.text()),
                            );
                            if let Some(email) = &profile.email {
                                ui.label(
                                    RichText::new(email).size(11.5).color(theme.muted()),
                                );
                            }
                        });

                        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                            if render_modal_close_button(ui, theme) {
                                action = Some(AuthScreenAction::CloseModal);
                            }
                        });
                    });

                    ui.add_space(12.0);
                    let (pill_bg, pill_fg, pill_lbl) = if ws_connected {
                        (theme.up_bg(), theme.up(), "● Live feed connected")
                    } else {
                        (theme.warn_bg(), theme.warn(), "● Feed standby")
                    };
                    Frame::NONE
                        .fill(pill_bg)
                        .corner_radius(CornerRadius::same(4))
                        .inner_margin(Margin::symmetric(8, 3))
                        .show(ui, |ui| {
                            ui.label(RichText::new(pill_lbl).size(11.0).color(pill_fg));
                        });

                    ui.add_space(16.0);
                    let (rule_rect, _) =
                        ui.allocate_exact_size(vec2(inner_w, 1.0), Sense::hover());
                    ui.painter()
                        .hline(rule_rect.x_range(), rule_rect.center().y, Stroke::new(1.0, theme.line_2()));

                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        let settings_btn = Button::new(
                            RichText::new("Settings").size(12.0).color(theme.text_2()),
                        )
                        .fill(theme.bar_2())
                        .stroke(Stroke::new(1.0, theme.line()))
                        .min_size(vec2(88.0, 32.0))
                        .corner_radius(CornerRadius::same(5));
                        if ui
                            .add(settings_btn)
                            .on_hover_text("Open Settings (Ctrl+,)")
                            .clicked()
                        {
                            action = Some(AuthScreenAction::OpenSettings);
                        }

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let sign_out_lbl = if auth_busy {
                                "Signing out…"
                            } else {
                                "Sign Out"
                            };
                            let sign_out_btn = Button::new(
                                RichText::new(sign_out_lbl)
                                    .size(12.0)
                                    .strong()
                                    .color(theme.down()),
                            )
                            .fill(theme.crit_bg())
                            .stroke(Stroke::new(1.0, theme.down()))
                            .min_size(vec2(92.0, 32.0))
                            .corner_radius(CornerRadius::same(5));
                            if ui.add_enabled(!auth_busy, sign_out_btn).clicked() {
                                action = Some(AuthScreenAction::SignOut);
                            }
                        });
                    });
                });
        });

    action
}

/// Renders a centered modal showing terminal shortcuts and command-bar syntax.
pub fn render_help_modal(ctx: &egui::Context, theme: &OrcaTheme) -> bool {
    let mut should_close = render_modal_backdrop(ctx, "orca_help_modal_backdrop", 145);
    let viewport = ctx.viewport_rect();
    let card_w = 480.0_f32.min((viewport.width() - 32.0).max(280.0));

    Area::new(Id::unique("orca_help_modal_card"))
        .order(Order::Foreground)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .show(ctx, |ui| {
            Frame::NONE
                .fill(theme.panel())
                .stroke(Stroke::new(1.0, theme.line()))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::symmetric(24, 20))
                .show(ui, |ui| {
                    let inner_w = (card_w - 48.0).max(220.0);
                    ui.set_width(inner_w);

                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Shortcuts & Commands")
                                .size(15.5)
                                .strong()
                                .color(theme.text()),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if render_modal_close_button(ui, theme) {
                                should_close = true;
                            }
                        });
                    });

                    ui.add_space(12.0);
                    for (heading, rows) in [
                        (
                            "SHORTCUTS",
                            &[
                                ("Ctrl+K", "Open TradingView symbol search"),
                                ("Ctrl+1..8 · F1–F8", "Switch workspace view"),
                                ("Ctrl+,", "Open Settings"),
                                ("/ or `", "Focus command bar"),
                                ("F11", "Toggle fullscreen"),
                                ("Esc", "Close modal or side drawer"),
                            ][..],
                        ),
                        (
                            "COMMANDS",
                            &[
                                ("BTC · GOLD · NAS", "Switch active symbol"),
                                ("1M · 5M · 15M · 1H · 4H", "Change candle timeframe"),
                                ("DARK · LIGHT · OBSIDIAN", "Switch terminal appearance"),
                                ("INSPECT · UNIV · LOGIN", "Inspector, symbol search, or account"),
                            ][..],
                        ),
                    ] {
                        ui.label(
                            RichText::new(heading)
                                .size(9.5)
                                .strong()
                                .monospace()
                                .color(theme.muted()),
                        );
                        ui.add_space(6.0);
                        for &(keys, desc) in rows {
                            ui.horizontal(|ui| {
                                ui.allocate_ui_with_layout(
                                    vec2(175.0, 0.0),
                                    Layout::left_to_right(Align::Center),
                                    |ui| {
                                        ui.label(
                                            RichText::new(keys)
                                                .size(11.0)
                                                .strong()
                                                .monospace()
                                                .color(theme.accent()),
                                        );
                                    },
                                );
                                ui.label(RichText::new(desc).size(11.5).color(theme.text_2()));
                            });
                            ui.add_space(3.0);
                        }
                        ui.add_space(10.0);
                        if heading == "SHORTCUTS" {
                            let (rule, _) =
                                ui.allocate_exact_size(vec2(inner_w, 1.0), Sense::hover());
                            ui.painter().hline(
                                rule.x_range(),
                                rule.center().y,
                                Stroke::new(1.0, theme.line_2()),
                            );
                            ui.add_space(10.0);
                        }
                    }
                });
        });

    should_close
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn login_wallpaper_decodes_and_computes_cover_uv_cleanly() {
        let ctx = egui::Context::default();
        let tex = load_login_bg_texture(&ctx).expect("embedded login-bg.jpg should decode cleanly");
        assert_eq!(tex.size(), [2000, 1125]);

        let uv_exact = compute_cover_uv(tex.size_vec2(), vec2(960.0, 540.0));
        assert!((uv_exact.left() - 0.0).abs() < 1e-3);
        assert!((uv_exact.right() - 1.0).abs() < 1e-3);
        assert!((uv_exact.top() - 0.0).abs() < 1e-3);
        assert!((uv_exact.bottom() - 1.0).abs() < 1e-3);

        let uv_tall = compute_cover_uv(tex.size_vec2(), vec2(600.0, 600.0));
        assert!(uv_tall.left() > 0.0 && uv_tall.right() < 1.0);
        assert!((uv_tall.left() - (1.0 - uv_tall.right())).abs() < 1e-4);
        assert!((uv_tall.top() - 0.0).abs() < 1e-4);
        assert!((uv_tall.bottom() - 1.0).abs() < 1e-4);

        let uv_ultrawide = compute_cover_uv(tex.size_vec2(), vec2(2100.0, 900.0));
        assert!((uv_ultrawide.left() - 0.0).abs() < 1e-4);
        assert!((uv_ultrawide.right() - 1.0).abs() < 1e-4);
        assert!(uv_ultrawide.top() > 0.0 && uv_ultrawide.bottom() < 1.0);
        assert!((uv_ultrawide.top() - (1.0 - uv_ultrawide.bottom())).abs() < 1e-4);
    }

    #[test]
    fn decode_circular_avatar_crops_and_masks_corners_transparent() {
        let img = image::RgbaImage::from_pixel(40, 20, image::Rgba([0x33, 0x88, 0xcc, 0xff]));
        let mut png_bytes = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut std::io::Cursor::new(&mut png_bytes), image::ImageFormat::Png)
            .expect("png encoding succeeds");

        let out = decode_circular_avatar(&png_bytes, 36).expect("avatar should decode cleanly");
        assert_eq!(out.size, [36, 36]);
        assert_eq!(out.pixels[0].a(), 0);
        let center_idx = 18 * 36 + 18;
        assert_eq!(out.pixels[center_idx].a(), 255);
    }

    #[test]
    fn startup_update_screen_renders_checking_downloading_ready_and_error_states() {
        let theme = OrcaTheme::default();
        let ctx = egui::Context::default();
        let vp = Rect::from_min_size(Pos2::ZERO, vec2(960.0, 540.0));

        let render_state = |upd: &UpdaterUiState| {
            let mut emitted = None;
            let out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(vp),
                    ..Default::default()
                },
                |ui| {
                    emitted = render_startup_update_screen(ui, &theme, upd, "3.0.4");
                },
            );
            let dbg = format!("{:?}", out.shapes);
            out.drop_without_applying_deltas();
            (emitted, dbg)
        };

        let mut state = UpdaterUiState {
            current_version: "3.0.4".to_string(),
            status: UpdaterStatus::Checking,
            ..UpdaterUiState::default()
        };
        let (_, checking_dbg) = render_state(&state);
        assert!(checking_dbg.contains("Checking for updates"));
        assert!(checking_dbg.contains("Skip"));

        state.status = UpdaterStatus::Downloading;
        state.available_version = Some("3.0.5".to_string());
        state.downloaded_bytes = 5_242_880;
        state.total_bytes = Some(10_485_760);
        let (_, dl_dbg) = render_state(&state);
        assert!(dl_dbg.contains("Downloading update"));
        assert!(dl_dbg.contains("v3.0.4 -> v3.0.5"));
        assert!(dl_dbg.contains("50%"));

        state.status = UpdaterStatus::ReadyToInstall;
        let (_, ready_dbg) = render_state(&state);
        assert!(ready_dbg.contains("Update v3.0.5 verified and ready"));
        assert!(ready_dbg.contains("Install & Restart"));
        assert!(ready_dbg.contains("Continue without updating"));

        state.status = UpdaterStatus::Error;
        state.error = Some("Network unreachable".to_string());
        let (_, err_dbg) = render_state(&state);
        assert!(err_dbg.contains("Network unreachable"));
        assert!(err_dbg.contains("Retry"));
        assert!(err_dbg.contains("Continue to ORCA"));
    }
}
