use egui::{Color32, CornerRadius, Stroke, Visuals};
use orca_core::Database;

pub const THEME_STORAGE_KEY: &str = "orca_theme";
pub const LEGACY_THEME_STORAGE_KEY: &str = "pia-theme";
pub const DARK_SURFACE_STORAGE_KEY: &str = "orca_pitch_black";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemePreference {
    #[default]
    Dark,
    Light,
    System,
}

impl ThemePreference {
    pub fn parse(raw: Option<&str>, legacy: Option<&str>) -> Self {
        match raw.map(str::trim) {
            Some("dark") => return Self::Dark,
            Some("light") => return Self::Light,
            Some("system") => return Self::System,
            _ => {}
        }
        match legacy.map(str::trim) {
            Some("light") => Self::Light,
            Some("dark") => Self::Dark,
            _ => Self::Dark,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
            Self::System => "system",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Dark => "DARK",
            Self::Light => "LIGHT",
            Self::System => "SYSTEM",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DarkSurface {
    #[default]
    Obsidian,
    PitchBlack,
}

impl DarkSurface {
    pub fn parse(raw: Option<&str>) -> Self {
        match raw.map(str::trim) {
            Some("1" | "true" | "pitch-black" | "pitch_black") => Self::PitchBlack,
            _ => Self::Obsidian,
        }
    }

    pub const fn as_storage_str(self) -> &'static str {
        match self {
            Self::Obsidian => "0",
            Self::PitchBlack => "1",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Obsidian => "OBSIDIAN",
            Self::PitchBlack => "PITCH-BLACK",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolvedTheme {
    Dark,
    Light,
}

/// Terminal surfaces and semantic colours shared by all native workspaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemeTokens {
    pub bg: Color32,
    pub panel: Color32,
    pub bar: Color32,
    pub bar_2: Color32,
    pub line: Color32,
    pub line_2: Color32,
    pub accent: Color32,
    pub accent_dim: Color32,
    pub on_accent: Color32,
    pub code_bg: Color32,
    pub text: Color32,
    pub text_2: Color32,
    pub muted: Color32,
    pub up: Color32,
    pub down: Color32,
    pub warn: Color32,
    pub warn_bg: Color32,
    pub crit_bg: Color32,
    pub sel: Color32,
    pub log_bg: Color32,
    pub s1: Color32,
    pub up_bg: [u8; 4],
    pub down_bg: [u8; 4],
    pub badge_perp_fg: Color32,
    pub badge_perp_bg: [u8; 4],
    pub badge_perp_border: [u8; 4],
    pub badge_spot_fg: Color32,
    pub badge_spot_bg: [u8; 4],
    pub badge_spot_border: [u8; 4],
}

impl ThemeTokens {
    pub const OBSIDIAN: Self = Self {
        bg: Color32::from_rgb(0x0a, 0x0a, 0x0a),
        panel: Color32::from_rgb(0x13, 0x13, 0x13),
        bar: Color32::from_rgb(0x1b, 0x1b, 0x1b),
        bar_2: Color32::from_rgb(0x16, 0x16, 0x16),
        line: Color32::from_rgb(0x38, 0x38, 0x38),
        line_2: Color32::from_rgb(0x29, 0x29, 0x29),
        accent: Color32::from_rgb(0xe6, 0xe6, 0xe6),
        accent_dim: Color32::from_rgb(0xa6, 0xa6, 0xa6),
        on_accent: Color32::from_rgb(0x0a, 0x0a, 0x0a),
        code_bg: Color32::from_rgb(0x1a, 0x1a, 0x1a),
        text: Color32::from_rgb(0xe6, 0xe6, 0xe6),
        text_2: Color32::from_rgb(0xc8, 0xc9, 0xc7),
        muted: Color32::from_rgb(0x93, 0x96, 0x99),
        up: Color32::from_rgb(0x1f, 0x99, 0x82),
        down: Color32::from_rgb(0xe4, 0x4a, 0x55),
        warn: Color32::from_rgb(0xf4, 0xc1, 0x6b),
        warn_bg: Color32::from_rgb(0x2a, 0x21, 0x16),
        crit_bg: Color32::from_rgb(0x29, 0x1a, 0x1c),
        sel: Color32::from_gray(0x31),
        log_bg: Color32::BLACK,
        s1: Color32::from_rgb(0x77, 0xae, 0xf5),
        up_bg: [31, 153, 130, 41],
        down_bg: [228, 74, 85, 41],
        badge_perp_fg: Color32::from_rgb(0xff, 0xb1, 0x56),
        badge_perp_bg: [255, 158, 50, 31],
        badge_perp_border: [255, 158, 50, 97],
        badge_spot_fg: Color32::from_rgb(0x67, 0xb8, 0xf7),
        badge_spot_bg: [103, 184, 247, 31],
        badge_spot_border: [103, 184, 247, 97],
    };

    pub const PITCH_BLACK: Self = Self {
        bg: Color32::from_rgb(0x00, 0x00, 0x00),
        panel: Color32::from_rgb(0x05, 0x05, 0x05),
        ..Self::OBSIDIAN
    };

    pub const LIGHT: Self = Self {
        bg: Color32::from_gray(0xf5),
        panel: Color32::WHITE,
        bar: Color32::from_gray(0xeb),
        bar_2: Color32::from_gray(0xf0),
        line: Color32::from_gray(0xc8),
        line_2: Color32::from_gray(0xe2),
        accent: Color32::from_gray(0x19),
        accent_dim: Color32::from_gray(0x55),
        on_accent: Color32::WHITE,
        code_bg: Color32::from_gray(0xe9),
        text: Color32::from_gray(0x19),
        text_2: Color32::from_gray(0x43),
        muted: Color32::from_gray(0x59),
        up: Color32::from_rgb(0x09, 0x70, 0x60),
        down: Color32::from_rgb(0xbf, 0x26, 0x33),
        warn: Color32::from_rgb(0x8f, 0x51, 0x06),
        warn_bg: Color32::from_rgb(0xfb, 0xf2, 0xdd),
        crit_bg: Color32::from_rgb(0xfb, 0xea, 0xea),
        sel: Color32::from_gray(0xde),
        log_bg: Color32::from_gray(0xfa),
        s1: Color32::from_rgb(0x1d, 0x5f, 0xa8),
        up_bg: [9, 112, 96, 31],
        down_bg: [191, 38, 51, 31],
        badge_perp_fg: Color32::from_rgb(0x9a, 0x44, 0x06),
        badge_perp_bg: [158, 71, 8, 26],
        badge_perp_border: [158, 71, 8, 87],
        badge_spot_fg: Color32::from_rgb(0x14, 0x53, 0x96),
        badge_spot_bg: [29, 95, 168, 26],
        badge_spot_border: [29, 95, 168, 87],
    };
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrcaTheme {
    preference: ThemePreference,
    dark_surface: DarkSurface,
    system_dark: bool,
    tokens: ThemeTokens,
}

impl Default for OrcaTheme {
    fn default() -> Self {
        Self::new(ThemePreference::Dark, DarkSurface::Obsidian)
    }
}

impl OrcaTheme {
    pub fn new(preference: ThemePreference, dark_surface: DarkSurface) -> Self {
        let mut theme = Self {
            preference,
            dark_surface,
            system_dark: true,
            tokens: ThemeTokens::OBSIDIAN,
        };
        theme.recompute_tokens();
        theme
    }

    pub fn load_from_db(db: &Database) -> Self {
        let raw_pref = db
            .get_setting(THEME_STORAGE_KEY)
            .ok()
            .flatten()
            .map(|v| decode_setting_string(&v));
        let raw_legacy = db
            .get_setting(LEGACY_THEME_STORAGE_KEY)
            .ok()
            .flatten()
            .map(|v| decode_setting_string(&v));
        let raw_surface = db
            .get_setting(DARK_SURFACE_STORAGE_KEY)
            .ok()
            .flatten()
            .map(|v| decode_setting_string(&v));

        let preference = ThemePreference::parse(raw_pref.as_deref(), raw_legacy.as_deref());
        let dark_surface = DarkSurface::parse(raw_surface.as_deref());
        Self::new(preference, dark_surface)
    }

    pub fn save_to_db(&self, db: &Database) -> Result<(), String> {
        let pref_json = serde_json::to_string(self.preference.as_str())
            .map_err(|e| format!("failed to serialize theme preference: {e}"))?;
        let surface_json = serde_json::to_string(self.dark_surface.as_storage_str())
            .map_err(|e| format!("failed to serialize dark surface: {e}"))?;
        db.set_setting(THEME_STORAGE_KEY, &pref_json)?;
        db.set_setting(DARK_SURFACE_STORAGE_KEY, &surface_json)?;
        Ok(())
    }

    pub const fn preference(&self) -> ThemePreference {
        self.preference
    }

    pub const fn dark_surface(&self) -> DarkSurface {
        self.dark_surface
    }

    pub const fn resolved(&self) -> ResolvedTheme {
        match self.preference {
            ThemePreference::Dark => ResolvedTheme::Dark,
            ThemePreference::Light => ResolvedTheme::Light,
            ThemePreference::System => {
                if self.system_dark {
                    ResolvedTheme::Dark
                } else {
                    ResolvedTheme::Light
                }
            }
        }
    }

    pub const fn tokens(&self) -> &ThemeTokens {
        &self.tokens
    }

    pub const fn bg(&self) -> Color32 {
        self.tokens.bg
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub const fn canvas(&self) -> Color32 {
        match self.resolved() {
            ResolvedTheme::Dark => Color32::BLACK,
            ResolvedTheme::Light => self.tokens.panel,
        }
    }

    pub const fn panel(&self) -> Color32 {
        self.tokens.panel
    }

    pub const fn bar(&self) -> Color32 {
        self.tokens.bar
    }

    pub const fn bar_2(&self) -> Color32 {
        self.tokens.bar_2
    }

    pub const fn line(&self) -> Color32 {
        self.tokens.line
    }

    pub const fn line_2(&self) -> Color32 {
        self.tokens.line_2
    }

    pub const fn accent(&self) -> Color32 {
        self.tokens.accent
    }

    pub const fn accent_dim(&self) -> Color32 {
        self.tokens.accent_dim
    }

    pub const fn on_accent(&self) -> Color32 {
        self.tokens.on_accent
    }

    pub const fn code_bg(&self) -> Color32 {
        self.tokens.code_bg
    }

    pub const fn text(&self) -> Color32 {
        self.tokens.text
    }

    pub const fn text_2(&self) -> Color32 {
        self.tokens.text_2
    }

    pub const fn muted(&self) -> Color32 {
        self.tokens.muted
    }

    pub const fn up(&self) -> Color32 {
        self.tokens.up
    }

    pub const fn down(&self) -> Color32 {
        self.tokens.down
    }

    pub const fn warn(&self) -> Color32 {
        self.tokens.warn
    }

    pub const fn warn_bg(&self) -> Color32 {
        self.tokens.warn_bg
    }

    pub const fn crit_bg(&self) -> Color32 {
        self.tokens.crit_bg
    }

    pub const fn sel(&self) -> Color32 {
        self.tokens.sel
    }

    pub const fn log_bg(&self) -> Color32 {
        self.tokens.log_bg
    }

    pub const fn s1(&self) -> Color32 {
        self.tokens.s1
    }

    pub fn up_bg(&self) -> Color32 {
        let [r, g, b, a] = self.tokens.up_bg;
        Color32::from_rgba_unmultiplied(r, g, b, a)
    }

    pub fn down_bg(&self) -> Color32 {
        let [r, g, b, a] = self.tokens.down_bg;
        Color32::from_rgba_unmultiplied(r, g, b, a)
    }

    pub const fn badge_perp_fg(&self) -> Color32 {
        self.tokens.badge_perp_fg
    }

    pub fn badge_perp_bg(&self) -> Color32 {
        let [r, g, b, a] = self.tokens.badge_perp_bg;
        Color32::from_rgba_unmultiplied(r, g, b, a)
    }

    pub fn badge_perp_border(&self) -> Color32 {
        let [r, g, b, a] = self.tokens.badge_perp_border;
        Color32::from_rgba_unmultiplied(r, g, b, a)
    }

    pub const fn badge_spot_fg(&self) -> Color32 {
        self.tokens.badge_spot_fg
    }

    pub fn badge_spot_bg(&self) -> Color32 {
        let [r, g, b, a] = self.tokens.badge_spot_bg;
        Color32::from_rgba_unmultiplied(r, g, b, a)
    }

    pub fn badge_spot_border(&self) -> Color32 {
        let [r, g, b, a] = self.tokens.badge_spot_border;
        Color32::from_rgba_unmultiplied(r, g, b, a)
    }

    pub fn set_preference(&mut self, preference: ThemePreference) {
        self.preference = preference;
        self.recompute_tokens();
    }

    pub fn set_dark_surface(&mut self, dark_surface: DarkSurface) {
        self.dark_surface = dark_surface;
        self.recompute_tokens();
    }

    pub fn toggle_light_dark(&mut self) {
        let next = match self.resolved() {
            ResolvedTheme::Dark => ThemePreference::Light,
            ResolvedTheme::Light => ThemePreference::Dark,
        };
        self.set_preference(next);
    }

    pub fn sync_system_theme(&mut self, system_theme: Option<egui::Theme>) -> bool {
        let next_system_dark = !matches!(system_theme, Some(egui::Theme::Light));
        if next_system_dark == self.system_dark {
            return false;
        }
        let prev = self.resolved();
        self.system_dark = next_system_dark;
        self.recompute_tokens();
        prev != self.resolved()
    }

    fn recompute_tokens(&mut self) {
        self.tokens = match self.resolved() {
            ResolvedTheme::Light => ThemeTokens::LIGHT,
            ResolvedTheme::Dark => match self.dark_surface {
                DarkSurface::Obsidian => ThemeTokens::OBSIDIAN,
                DarkSurface::PitchBlack => ThemeTokens::PITCH_BLACK,
            },
        };
    }

    pub fn to_visuals(&self) -> Visuals {
        visuals_for_tokens(self.resolved() == ResolvedTheme::Dark, &self.tokens)
    }

    pub fn apply_to_egui(&self, ctx: &egui::Context) {
        let dark_tokens = match self.dark_surface {
            DarkSurface::Obsidian => ThemeTokens::OBSIDIAN,
            DarkSurface::PitchBlack => ThemeTokens::PITCH_BLACK,
        };
        ctx.set_visuals_of(egui::Theme::Dark, visuals_for_tokens(true, &dark_tokens));
        ctx.set_visuals_of(
            egui::Theme::Light,
            visuals_for_tokens(false, &ThemeTokens::LIGHT),
        );
        ctx.set_theme(match self.preference {
            ThemePreference::Dark => egui::ThemePreference::Dark,
            ThemePreference::Light => egui::ThemePreference::Light,
            ThemePreference::System => egui::ThemePreference::System,
        });
        ctx.set_visuals(self.to_visuals());
    }
}

fn decode_setting_string(raw: &str) -> String {
    if let Ok(s) = serde_json::from_str::<String>(raw) {
        return s;
    }
    if let Ok(b) = serde_json::from_str::<bool>(raw) {
        return if b { "1" } else { "0" }.to_string();
    }
    raw.trim().trim_matches('"').to_string()
}

fn visuals_for_tokens(dark_mode: bool, tokens: &ThemeTokens) -> Visuals {
    let mut visuals = if dark_mode {
        Visuals::dark()
    } else {
        Visuals::light()
    };

    visuals.dark_mode = dark_mode;
    visuals.panel_fill = tokens.bg;
    visuals.window_fill = tokens.panel;
    visuals.extreme_bg_color = tokens.panel;
    visuals.text_edit_bg_color = Some(tokens.panel);
    visuals.faint_bg_color = tokens.bar_2;
    visuals.code_bg_color = tokens.code_bg;
    visuals.hyperlink_color = tokens.accent;
    visuals.warn_fg_color = tokens.warn;
    visuals.error_fg_color = tokens.down;
    visuals.window_corner_radius = CornerRadius::same(3);
    visuals.menu_corner_radius = CornerRadius::same(3);
    visuals.window_stroke = Stroke::new(1.0, tokens.line);
    visuals.selection.bg_fill = tokens.sel;
    visuals.selection.stroke = Stroke::new(1.0, tokens.accent);
    visuals.text_cursor.stroke = Stroke::new(1.5, tokens.accent);

    visuals.widgets.noninteractive.weak_bg_fill = tokens.panel;
    visuals.widgets.noninteractive.bg_fill = tokens.panel;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, tokens.line);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, tokens.text);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(3);

    visuals.widgets.inactive.weak_bg_fill = tokens.bar;
    visuals.widgets.inactive.bg_fill = tokens.bar_2;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, tokens.line);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, tokens.text_2);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(3);

    visuals.widgets.hovered.weak_bg_fill = tokens.bar;
    visuals.widgets.hovered.bg_fill = tokens.bar;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, tokens.muted);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, tokens.text);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(3);

    visuals.widgets.active.weak_bg_fill = tokens.sel;
    visuals.widgets.active.bg_fill = tokens.sel;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, tokens.accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.5, tokens.accent);
    visuals.widgets.active.corner_radius = CornerRadius::same(3);

    visuals.widgets.open.weak_bg_fill = tokens.bar;
    visuals.widgets.open.bg_fill = tokens.panel;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0, tokens.line);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0, tokens.text);
    visuals.widgets.open.corner_radius = CornerRadius::same(3);

    visuals
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Color32;
    use orca_core::AppPaths;

    #[test]
    fn default_theme_is_obsidian_dark_and_pitch_black_switches_bg() {
        let mut theme = OrcaTheme::default();
        assert_eq!(theme.preference(), ThemePreference::Dark);
        assert_eq!(theme.dark_surface(), DarkSurface::Obsidian);
        assert_eq!(theme.bg(), Color32::from_rgb(0x0a, 0x0a, 0x0a));
        assert_eq!(theme.panel(), Color32::from_rgb(0x13, 0x13, 0x13));
        assert_eq!(theme.accent(), Color32::from_gray(0xe6));
        assert_eq!(theme.canvas(), Color32::BLACK);
        assert_eq!(theme.up(), Color32::from_rgb(0x1f, 0x99, 0x82));
        assert_eq!(theme.down(), Color32::from_rgb(0xe4, 0x4a, 0x55));
        assert_eq!(theme.on_accent(), Color32::from_gray(0x0a));

        theme.set_dark_surface(DarkSurface::PitchBlack);
        assert_eq!(theme.dark_surface(), DarkSurface::PitchBlack);
        assert_eq!(theme.bg(), Color32::from_rgb(0x00, 0x00, 0x00));
        assert_eq!(theme.panel(), Color32::from_rgb(0x05, 0x05, 0x05));
    }

    #[test]
    fn light_and_system_themes_resolve_exact_tokens() {
        let mut theme = OrcaTheme::default();
        theme.set_preference(ThemePreference::Light);
        assert_eq!(theme.resolved(), ResolvedTheme::Light);
        assert_eq!(theme.bg(), Color32::from_gray(0xf5));
        assert_eq!(theme.panel(), Color32::WHITE);
        assert_eq!(theme.accent(), Color32::from_gray(0x19));

        theme.set_preference(ThemePreference::System);
        assert!(!theme.sync_system_theme(Some(egui::Theme::Dark)));
        assert_eq!(theme.resolved(), ResolvedTheme::Dark);
        assert!(theme.sync_system_theme(Some(egui::Theme::Light)));
        assert_eq!(theme.resolved(), ResolvedTheme::Light);
        assert_eq!(theme.bg(), Color32::from_gray(0xf5));
    }

    #[test]
    fn theme_preferences_persist_to_and_restore_from_db() {
        let dir = std::env::temp_dir().join(format!(
            "orca-theme-test-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let paths = AppPaths::from_data_dir(dir.clone());
        let db = Database::open_isolated(&paths).expect("open temp db");

        let default_loaded = OrcaTheme::load_from_db(&db);
        assert_eq!(default_loaded.preference(), ThemePreference::Dark);
        assert_eq!(default_loaded.dark_surface(), DarkSurface::Obsidian);

        let mut updated = OrcaTheme::default();
        updated.set_preference(ThemePreference::Light);
        updated.set_dark_surface(DarkSurface::PitchBlack);
        updated.save_to_db(&db).expect("save theme to db");

        let restored = OrcaTheme::load_from_db(&db);
        assert_eq!(restored.preference(), ThemePreference::Light);
        assert_eq!(restored.dark_surface(), DarkSurface::PitchBlack);
        assert_eq!(restored.bg(), Color32::from_gray(0xf5));

        restored.save_to_db(&db).ok();
        let ctx = egui::Context::default();
        restored.apply_to_egui(&ctx);
        assert_eq!(ctx.theme(), egui::Theme::Light);

        let _ = std::fs::remove_dir_all(dir);
    }
}
