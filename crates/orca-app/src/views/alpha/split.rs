use std::collections::HashMap;
use std::sync::Arc;

use egui::{Align, CornerRadius, Layout, Pos2, Rect, RichText, Sense, Stroke};
use egui_charts::config::DrawingToolType;
use egui_charts::ui::drawing_toolbar::{categories::cursors::CursorType, MagnetType};
use egui_charts::widget::VisibleTimeRange;
use orca_core::market_ipc::MarketTick;
use orca_core::Database;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::charts::{datafeed::OrcaDatafeed, ChartMutationFlags, ChartViewLayout, OrcaChartPanel};
use crate::shell::format_price;
use crate::theme::OrcaTheme;

pub const ALPHA_SPLIT_LAYOUT_KEY: &str = "orca_alpha_split_layout_v1";

const DEFAULT_SECONDARY_TFS: [&str; 3] = ["60", "240", "5"];
const SLOT_QUICK_TFS: [(&str, &str); 5] = [
    ("1m", "1"),
    ("5m", "5"),
    ("15m", "15"),
    ("1h", "60"),
    ("4h", "240"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SplitGridMode {
    #[default]
    Single,
    Split2H,
    Split2V,
    Grid2x2,
}

impl SplitGridMode {
    pub const ALL: [Self; 4] = [Self::Single, Self::Split2H, Self::Split2V, Self::Grid2x2];

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Single => "1x1",
            Self::Split2H => "2x1",
            Self::Split2V => "1x2",
            Self::Grid2x2 => "2x2",
        }
    }

    pub fn menu_label(self) -> &'static str {
        match self {
            Self::Single => "1x1 Single",
            Self::Split2H => "2x1 Side-by-Side",
            Self::Split2V => "1x2 Stacked",
            Self::Grid2x2 => "2x2 Quad Grid",
        }
    }

    pub fn slot_count(self) -> usize {
        match self {
            Self::Single => 1,
            Self::Split2H | Self::Split2V => 2,
            Self::Grid2x2 => 4,
        }
    }

    pub fn parse_mode(raw: &str) -> Option<Self> {
        let clean = raw.trim().to_ascii_lowercase().replace('×', "x");
        match clean.as_str() {
            "1x1" | "1" | "single" | "solo" => Some(Self::Single),
            "2x1" | "2h" | "dual" | "cols" => Some(Self::Split2H),
            "1x2" | "2v" | "rows" | "stack" | "stacked" => Some(Self::Split2V),
            "2x2" | "4" | "quad" | "grid" => Some(Self::Grid2x2),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitSyncField {
    Symbol,
    Crosshair,
    TimeRange,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SplitSyncConfig {
    pub sync_symbol: bool,
    pub sync_crosshair: bool,
    pub sync_time_range: bool,
}

impl Default for SplitSyncConfig {
    fn default() -> Self {
        Self {
            sync_symbol: true,
            sync_crosshair: true,
            sync_time_range: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SplitSlotConfig {
    pub symbol: String,
    pub timeframe: String,
    #[serde(default)]
    pub layout: Option<ChartViewLayout>,
    #[serde(default)]
    pub drawings_json: Option<String>,
}

impl Default for SplitSlotConfig {
    fn default() -> Self {
        Self {
            symbol: "BTCUSDT_PERP".to_string(),
            timeframe: "60".to_string(),
            layout: None,
            drawings_json: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SplitLayoutPrefs {
    pub mode: SplitGridMode,
    pub sync: SplitSyncConfig,
    pub slots: Vec<SplitSlotConfig>,
    pub col_ratio: f32,
    pub row_ratio: f32,
}

impl Default for SplitLayoutPrefs {
    fn default() -> Self {
        Self {
            mode: SplitGridMode::Single,
            sync: SplitSyncConfig::default(),
            slots: Vec::new(),
            col_ratio: 0.5,
            row_ratio: 0.5,
        }
    }
}

impl SplitLayoutPrefs {
    pub fn load_from_db(db: &Database) -> Self {
        db.get_setting(ALPHA_SPLIT_LAYOUT_KEY)
            .ok()
            .flatten()
            .and_then(|raw| serde_json::from_str::<Self>(&raw).ok())
            .unwrap_or_default()
    }

    pub fn save_to_db(&self, db: &Database) -> Result<(), String> {
        let json = serde_json::to_string(self)
            .map_err(|e| format!("Failed to serialize Alpha split layout: {e}"))?;
        db.set_setting(ALPHA_SPLIT_LAYOUT_KEY, &json)
    }
}

pub fn compute_split_rects_with_ratios(
    total: Rect,
    mode: SplitGridMode,
    gap: f32,
    col_ratio: f32,
    row_ratio: f32,
) -> Vec<Rect> {
    let w = total.width().max(40.0);
    let h = total.height().max(40.0);
    let cr = if col_ratio.is_finite() {
        col_ratio.clamp(0.2, 0.8)
    } else {
        0.5
    };
    let rr = if row_ratio.is_finite() {
        row_ratio.clamp(0.2, 0.8)
    } else {
        0.5
    };
    match mode {
        SplitGridMode::Single => vec![total],
        SplitGridMode::Split2H => {
            let cell_w = ((w - gap) * cr).floor().max(20.0);
            let left = Rect::from_min_size(total.min, egui::vec2(cell_w, h));
            let right = Rect::from_min_size(
                Pos2::new(left.right() + gap, total.top()),
                egui::vec2((total.right() - left.right() - gap).max(20.0), h),
            );
            vec![left, right]
        }
        SplitGridMode::Split2V => {
            let cell_h = ((h - gap) * rr).floor().max(20.0);
            let top = Rect::from_min_size(total.min, egui::vec2(w, cell_h));
            let bottom = Rect::from_min_size(
                Pos2::new(total.left(), top.bottom() + gap),
                egui::vec2(w, (total.bottom() - top.bottom() - gap).max(20.0)),
            );
            vec![top, bottom]
        }
        SplitGridMode::Grid2x2 => {
            let cell_w = ((w - gap) * cr).floor().max(20.0);
            let cell_h = ((h - gap) * rr).floor().max(20.0);
            let right_w = (w - cell_w - gap).max(20.0);
            let bot_h = (h - cell_h - gap).max(20.0);
            vec![
                Rect::from_min_size(total.min, egui::vec2(cell_w, cell_h)),
                Rect::from_min_size(
                    Pos2::new(total.left() + cell_w + gap, total.top()),
                    egui::vec2(right_w, cell_h),
                ),
                Rect::from_min_size(
                    Pos2::new(total.left(), total.top() + cell_h + gap),
                    egui::vec2(cell_w, bot_h),
                ),
                Rect::from_min_size(
                    Pos2::new(total.left() + cell_w + gap, total.top() + cell_h + gap),
                    egui::vec2(right_w, bot_h),
                ),
            ]
        }
    }
}

pub fn compute_split_rects(total: Rect, mode: SplitGridMode, gap: f32) -> Vec<Rect> {
    compute_split_rects_with_ratios(total, mode, gap, 0.5, 0.5)
}

pub struct SplitPaneSlot {
    pub symbol: String,
    pub timeframe: String,
    pub chart: OrcaChartPanel,
    pub status: Option<String>,
    pub last_visible_range: Option<VisibleTimeRange>,
}

impl SplitPaneSlot {
    fn new(
        symbol: String,
        timeframe: String,
        theme: &OrcaTheme,
        feed: Option<Arc<OrcaDatafeed>>,
        template_layout: Option<&ChartViewLayout>,
        drawings_json: Option<&str>,
    ) -> Self {
        let mut chart = match feed {
            Some(df) => OrcaChartPanel::new_with_feed(&symbol, &timeframe, theme, df),
            None => OrcaChartPanel::new(&symbol, &timeframe, theme),
        };
        if let Some(layout) = template_layout {
            chart.set_alpha_preset(layout.alpha_preset);
            chart.set_dismissed_alpha_preset_studies(layout.dismissed_preset_studies.clone());
        }
        chart.set_alpha_workspace(true);
        chart.load_sample_bars();
        if let Some(layout) = template_layout {
            chart.apply_view_layout(layout, true);
        }
        if let Some(raw) = drawings_json {
            let _ = chart.import_drawings_json(raw);
        }
        Self {
            symbol,
            timeframe,
            chart,
            status: Some("SAMPLE".to_string()),
            last_visible_range: None,
        }
    }
}

pub struct AlphaSplitState {
    pub mode: SplitGridMode,
    pub sync: SplitSyncConfig,
    pub active_slot: usize,
    pub slot_configs: Vec<SplitSlotConfig>,
    pub secondary_slots: Vec<SplitPaneSlot>,
    pub primary_last_range: Option<VisibleTimeRange>,
    pub col_ratio: f32,
    pub row_ratio: f32,
}

impl Default for AlphaSplitState {
    fn default() -> Self {
        Self {
            mode: SplitGridMode::Single,
            sync: SplitSyncConfig::default(),
            active_slot: 0,
            slot_configs: Vec::new(),
            secondary_slots: Vec::new(),
            primary_last_range: None,
            col_ratio: 0.5,
            row_ratio: 0.5,
        }
    }
}

impl AlphaSplitState {
    pub fn from_prefs(
        prefs: SplitLayoutPrefs,
        primary_sym: &str,
        theme: &OrcaTheme,
        feed: Option<Arc<OrcaDatafeed>>,
        primary_layout: Option<&ChartViewLayout>,
    ) -> Self {
        let mut state = Self {
            mode: prefs.mode,
            sync: prefs.sync,
            active_slot: 0,
            slot_configs: prefs.slots,
            secondary_slots: Vec::new(),
            primary_last_range: None,
            col_ratio: if prefs.col_ratio.is_finite() {
                prefs.col_ratio.clamp(0.2, 0.8)
            } else {
                0.5
            },
            row_ratio: if prefs.row_ratio.is_finite() {
                prefs.row_ratio.clamp(0.2, 0.8)
            } else {
                0.5
            },
        };
        let _ = state.ensure_secondary_slots(primary_sym, theme, feed, primary_layout);
        state
    }

    pub fn to_prefs(&self) -> SplitLayoutPrefs {
        let mut configs = self.slot_configs.clone();
        let target_len = 3.max(self.secondary_slots.len());
        if configs.len() < target_len {
            configs.resize(target_len, SplitSlotConfig::default());
        }
        for (idx, slot) in self.secondary_slots.iter().enumerate() {
            if idx < configs.len() {
                configs[idx] = SplitSlotConfig {
                    symbol: slot.symbol.clone(),
                    timeframe: slot.timeframe.clone(),
                    layout: Some(slot.chart.capture_view_layout(&[])),
                    drawings_json: slot.chart.export_drawings_json().ok(),
                };
            }
        }
        SplitLayoutPrefs {
            mode: self.mode,
            sync: self.sync.clone(),
            slots: configs,
            col_ratio: self.col_ratio.clamp(0.2, 0.8),
            row_ratio: self.row_ratio.clamp(0.2, 0.8),
        }
    }

    pub fn ensure_secondary_slots(
        &mut self,
        primary_sym: &str,
        theme: &OrcaTheme,
        feed: Option<Arc<OrcaDatafeed>>,
        primary_layout: Option<&ChartViewLayout>,
    ) -> Vec<(String, String)> {
        let needed_secondary = self.mode.slot_count().saturating_sub(1);
        let mut to_fetch = Vec::new();
        while self.secondary_slots.len() < needed_secondary {
            let sec_idx = self.secondary_slots.len();
            let saved = self.slot_configs.get(sec_idx);
            let sym = if self.sync.sync_symbol {
                primary_sym.to_string()
            } else {
                saved
                    .map(|c| c.symbol.trim().to_ascii_uppercase())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| primary_sym.to_string())
            };
            let tf = saved
                .map(|c| c.timeframe.clone())
                .filter(|t| !t.trim().is_empty())
                .unwrap_or_else(|| {
                    DEFAULT_SECONDARY_TFS[sec_idx % DEFAULT_SECONDARY_TFS.len()].to_string()
                });
            let slot_layout = saved.and_then(|c| c.layout.as_ref()).or(primary_layout);
            let slot_drawings = saved.and_then(|c| c.drawings_json.as_deref());
            to_fetch.push((sym.clone(), tf.clone()));
            self.secondary_slots.push(SplitPaneSlot::new(
                sym,
                tf,
                theme,
                feed.clone(),
                slot_layout,
                slot_drawings,
            ));
        }
        if self.active_slot >= self.mode.slot_count() {
            self.active_slot = 0;
        }
        to_fetch
    }

    pub fn set_mode(
        &mut self,
        mode: SplitGridMode,
        primary_sym: &str,
        theme: &OrcaTheme,
        feed: Option<Arc<OrcaDatafeed>>,
        primary_layout: Option<&ChartViewLayout>,
    ) -> Vec<(String, String)> {
        self.mode = mode;
        if self.active_slot >= mode.slot_count() {
            self.active_slot = 0;
        }
        self.ensure_secondary_slots(primary_sym, theme, feed, primary_layout)
    }

    pub fn effective_active_slot(&self) -> usize {
        if self.mode == SplitGridMode::Single {
            0
        } else {
            self.active_slot
                .min(self.mode.slot_count().saturating_sub(1))
        }
    }

    pub fn layout_fingerprint(&self) -> String {
        let active_sec = self.mode.slot_count().saturating_sub(1);
        let mut out = format!(
            "{}|{:.3}|{:.3}",
            self.mode.short_label(),
            self.col_ratio,
            self.row_ratio
        );
        for slot in self.secondary_slots.iter().take(active_sec) {
            out.push('#');
            out.push_str(&slot.symbol);
            out.push(':');
            out.push_str(&slot.timeframe);
            out.push(':');
            out.push_str(&slot.chart.view_layout_fingerprint(&[]));
        }
        out
    }

    pub fn sync_primary_symbol(&mut self, symbol: &str) -> Vec<(String, String)> {
        if !self.sync.sync_symbol {
            return Vec::new();
        }
        let clean = symbol.trim().to_ascii_uppercase();
        if clean.is_empty() {
            return Vec::new();
        }
        let mut fetches = Vec::new();
        let active_count = self.mode.slot_count().saturating_sub(1);
        for (idx, slot) in self.secondary_slots.iter_mut().enumerate() {
            if !slot.symbol.eq_ignore_ascii_case(&clean) {
                slot.symbol = clean.clone();
                slot.chart.set_symbol_and_timeframe(&clean, &slot.timeframe);
                slot.chart.load_sample_bars();
                slot.status = Some("SYNCING…".to_string());
                if idx < active_count {
                    fetches.push((clean.clone(), slot.timeframe.clone()));
                }
            }
        }
        fetches
    }

    pub fn set_slot_symbol_and_tf(
        &mut self,
        slot: usize,
        symbol: Option<String>,
        timeframe: Option<String>,
    ) -> Option<(String, String)> {
        let sec_idx = slot.checked_sub(1)?;
        let pane = self.secondary_slots.get_mut(sec_idx)?;
        let prev_symbol = pane.symbol.clone();
        let mut symbol_changed = false;
        if let Some(sym) = symbol {
            let clean = sym.trim().to_ascii_uppercase();
            if !clean.is_empty() {
                symbol_changed = !clean.eq_ignore_ascii_case(&prev_symbol);
                pane.symbol = clean;
            }
        }
        if let Some(tf) = timeframe {
            if !tf.trim().is_empty() {
                pane.timeframe = tf;
            }
        }
        pane.chart
            .set_symbol_and_timeframe(&pane.symbol, &pane.timeframe);
        pane.chart.load_sample_bars();
        pane.status = Some("LOADING…".to_string());
        if self.slot_configs.len() <= sec_idx {
            self.slot_configs
                .resize(sec_idx + 1, SplitSlotConfig::default());
        }
        let existing_drawings = self
            .slot_configs
            .get(sec_idx)
            .and_then(|c| c.drawings_json.clone());
        let drawings_json = if symbol_changed {
            existing_drawings
        } else {
            pane.chart.export_drawings_json().ok().or(existing_drawings)
        };
        self.slot_configs[sec_idx] = SplitSlotConfig {
            symbol: pane.symbol.clone(),
            timeframe: pane.timeframe.clone(),
            layout: Some(pane.chart.capture_view_layout(&[])),
            drawings_json,
        };
        Some((pane.symbol.clone(), pane.timeframe.clone()))
    }

    pub fn apply_tick(&mut self, tick: &MarketTick) {
        let active_count = self.mode.slot_count().saturating_sub(1);
        for slot in self.secondary_slots.iter_mut().take(active_count) {
            if slot.symbol.eq_ignore_ascii_case(tick.s.trim()) && !slot.chart.is_sample_data() {
                slot.chart.apply_tick(tick);
            }
        }
    }

    pub fn hydrate_from_candle_cache(&mut self, db: &Database, online_loading: bool) {
        for sec_idx in 0..self.secondary_slots.len() {
            self.hydrate_slot_from_cache(sec_idx + 1, db, online_loading);
        }
    }

    pub fn hydrate_slot_from_cache(&mut self, slot: usize, db: &Database, online_loading: bool) {
        let Some(sec_idx) = slot.checked_sub(1) else {
            return;
        };
        let Some(pane) = self.secondary_slots.get_mut(sec_idx) else {
            return;
        };
        if let Ok(Some(cached)) = db.load_candle_cache(&pane.symbol, &pane.timeframe) {
            if !cached.bars.is_empty() {
                pane.chart.set_bars(&cached.bars);
                pane.status = Some(format!("{} [CACHE]", pane.chart.bars().len()));
                return;
            }
        }
        if online_loading {
            pane.chart.clear_bars();
            pane.status = Some("LOADING…".to_string());
        } else if pane.chart.bars().is_empty() {
            pane.chart.load_sample_bars();
            pane.status = Some("SAMPLE".to_string());
        }
    }

    pub fn prepare_online_loading(&mut self, db: &Database) {
        for pane in &mut self.secondary_slots {
            if pane.chart.is_sample_data() || pane.chart.bars().is_empty() {
                if let Ok(Some(cached)) = db.load_candle_cache(&pane.symbol, &pane.timeframe) {
                    if !cached.bars.is_empty() {
                        pane.chart.set_bars(&cached.bars);
                        pane.status = Some(format!("{} [CACHE]", pane.chart.bars().len()));
                        continue;
                    }
                }
                pane.chart.clear_bars();
                pane.status = Some("LOADING…".to_string());
            }
        }
    }

    pub fn visible_fetch_requests(&self) -> Vec<(String, String)> {
        let active_count = self.mode.slot_count().saturating_sub(1);
        self.secondary_slots
            .iter()
            .take(active_count)
            .map(|slot| (slot.symbol.clone(), slot.timeframe.clone()))
            .collect()
    }

    pub fn visible_unloaded_fetch_requests(&self) -> Vec<(String, String)> {
        let active_count = self.mode.slot_count().saturating_sub(1);
        self.secondary_slots
            .iter()
            .take(active_count)
            .filter(|slot| {
                slot.chart.is_sample_data()
                    || slot.chart.bars().is_empty()
                    || slot.status.as_deref().is_some_and(|s| {
                        s.contains("CACHE") || s.contains("LOADING") || s.contains("SYNCING")
                    })
            })
            .map(|slot| (slot.symbol.clone(), slot.timeframe.clone()))
            .collect()
    }

    pub fn apply_candles(&mut self, symbol: &str, tf: &str, bars: &[Value], source: &str) -> bool {
        let mut matched = false;
        let active_count = self.mode.slot_count().saturating_sub(1);
        for slot in self.secondary_slots.iter_mut().take(active_count) {
            if slot.symbol.eq_ignore_ascii_case(symbol) && slot.timeframe == tf {
                matched = true;
                if bars.is_empty() {
                    if slot.chart.bars().is_empty() {
                        slot.status = Some("NO DATA".to_string());
                    } else if !slot.chart.is_sample_data() {
                        slot.status = Some(format!("{} [CACHE]", slot.chart.bars().len()));
                    }
                } else {
                    slot.chart.set_bars(bars);
                    slot.status = Some(format!("{} [{source}]", slot.chart.bars().len()));
                }
            }
        }
        matched
    }

    pub fn apply_theme(&mut self, theme: &OrcaTheme) {
        for slot in &mut self.secondary_slots {
            slot.chart.set_theme(theme);
        }
    }

    pub fn set_drawing_tool_all(&mut self, tool: Option<DrawingToolType>) {
        for slot in &mut self.secondary_slots {
            slot.chart.set_drawing_tool(tool);
        }
    }

    pub fn start_glyph_insertion_all(&mut self, icon_name: &str, size: Option<f32>) {
        for slot in &mut self.secondary_slots {
            slot.chart.start_glyph_insertion(icon_name, size);
        }
    }

    pub fn set_cursor_type_all(&mut self, cursor: CursorType) {
        for slot in &mut self.secondary_slots {
            slot.chart.set_cursor_type(cursor);
        }
    }

    pub fn set_eraser_mode_all(&mut self, enabled: bool) {
        for slot in &mut self.secondary_slots {
            slot.chart.set_eraser_mode(enabled);
        }
    }

    pub fn set_magnet_options_all(&mut self, enabled: bool, strong: bool) {
        for slot in &mut self.secondary_slots {
            slot.chart.set_magnet_options(enabled, strong);
        }
    }

    pub fn set_snap_to_indicators_all(&mut self, enabled: bool) {
        for slot in &mut self.secondary_slots {
            slot.chart.set_snap_to_indicators(enabled);
        }
    }

    pub fn set_stay_in_drawing_mode_all(&mut self, enabled: bool) {
        for slot in &mut self.secondary_slots {
            slot.chart.set_stay_in_drawing_mode(enabled);
        }
    }

    pub fn set_default_drawing_color_all(&mut self, rgba: [u8; 4]) {
        for slot in &mut self.secondary_slots {
            slot.chart.set_default_drawing_color(rgba);
        }
    }

    pub fn set_tooltip_enabled_all(&mut self, enabled: bool) {
        for slot in &mut self.secondary_slots {
            slot.chart.set_tooltip_enabled(enabled);
        }
    }

    pub fn set_crosshair_snapping_all(&mut self, close_only: bool) {
        for slot in &mut self.secondary_slots {
            slot.chart.set_crosshair_snapping(close_only);
        }
    }

    pub fn set_zoom_mode_all(&mut self, active: bool) {
        for slot in &mut self.secondary_slots {
            slot.chart.set_zoom_mode(active);
        }
    }

    pub fn sync_drawing_settings_from(&mut self, primary: &OrcaChartPanel) {
        let domain = primary.drawing_toolbar_domain_state();
        let close_snap = primary.crosshair_close_snap();
        let tooltip = primary.values_tooltip_enabled();
        let strong = domain.magnet_type != MagnetType::Weak;
        self.set_cursor_type_all(domain.current_cursor_type);
        self.set_magnet_options_all(domain.magnet_mode, strong);
        self.set_snap_to_indicators_all(domain.snap_to_indicators);
        self.set_stay_in_drawing_mode_all(domain.stay_in_drawing_mode);
        self.set_default_drawing_color_all(domain.drawing_color);
        self.set_crosshair_snapping_all(close_snap);
        self.set_tooltip_enabled_all(tooltip);
        if domain.eraser_mode_enabled {
            self.set_eraser_mode_all(true);
        } else {
            self.set_drawing_tool_all(domain.sel_tool);
        }
        self.set_zoom_mode_all(primary.is_zoom_mode_active());
    }

    pub fn sync_crosshair_and_range(&mut self, primary: &mut OrcaChartPanel) {
        let active_sec = self.mode.slot_count().saturating_sub(1);
        if active_sec == 0 {
            return;
        }

        if self.sync.sync_crosshair {
            let mut src_slot = None;
            let mut hover_dt = None;
            if let Some(t) = primary.hover_time() {
                src_slot = Some(0);
                hover_dt = Some(t);
            } else {
                for (idx, slot) in self.secondary_slots.iter().take(active_sec).enumerate() {
                    if let Some(t) = slot.chart.hover_time() {
                        src_slot = Some(idx + 1);
                        hover_dt = Some(t);
                        break;
                    }
                }
            }

            if src_slot != Some(0) {
                primary.set_synced_crosshair_time(hover_dt);
            }
            for (idx, slot) in self.secondary_slots.iter_mut().take(active_sec).enumerate() {
                if src_slot != Some(idx + 1) {
                    slot.chart.set_synced_crosshair_time(hover_dt);
                }
            }
        }

        if self.sync.sync_time_range {
            let leader = self.active_slot.min(active_sec);
            let current_range = if leader == 0 {
                primary.visible_time_range()
            } else {
                self.secondary_slots
                    .get(leader - 1)
                    .and_then(|s| s.chart.visible_time_range())
            };
            let prev_range = if leader == 0 {
                self.primary_last_range
            } else {
                self.secondary_slots
                    .get(leader - 1)
                    .and_then(|s| s.last_visible_range)
            };

            if let Some(range) = current_range {
                if Some(range) != prev_range {
                    if leader == 0 {
                        self.primary_last_range = Some(range);
                    } else if let Some(s) = self.secondary_slots.get_mut(leader - 1) {
                        s.last_visible_range = Some(range);
                    }
                    if leader != 0 {
                        primary.set_synced_visible_time_range(range);
                        self.primary_last_range = Some(range);
                    }
                    for (idx, slot) in self.secondary_slots.iter_mut().take(active_sec).enumerate()
                    {
                        if idx + 1 != leader {
                            slot.chart.set_synced_visible_time_range(range);
                            slot.last_visible_range = Some(range);
                        }
                    }
                }
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SplitPaneAction {
    ActivateSlot(usize),
    OpenSymbolPickerForSlot(usize),
    ChangeSlotTimeframe {
        slot: usize,
        timeframe: String,
    },
    MaximizeSlot(usize),
    SecondaryChartMutated {
        slot: usize,
        studies_changed: bool,
        drawings_changed: bool,
    },
    RatiosChanged,
}

fn format_short_tf(tf: &str) -> &str {
    match tf {
        "1" => "1m",
        "3" => "3m",
        "5" => "5m",
        "15" => "15m",
        "30" => "30m",
        "60" => "1h",
        "120" => "2h",
        "240" => "4h",
        _ => tf,
    }
}

fn render_slot_pane_header(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    slot_idx: usize,
    symbol: &str,
    timeframe: &str,
    is_active: bool,
    last_price: Option<f64>,
    status: Option<&str>,
    actions: &mut Vec<SplitPaneAction>,
) {
    let hdr_h = 22.0;
    let w = ui.available_width().max(1.0);
    let (hdr_rect, _) = ui.allocate_exact_size(egui::vec2(w, hdr_h), Sense::hover());
    ui.painter().rect_filled(
        hdr_rect,
        CornerRadius::ZERO,
        if is_active {
            theme.bar()
        } else {
            theme.bar_2()
        },
    );
    ui.painter().line_segment(
        [hdr_rect.left_bottom(), hdr_rect.right_bottom()],
        Stroke::new(1.0, theme.line()),
    );

    let mut row_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(("split_pane_hdr", slot_idx))
            .max_rect(hdr_rect.shrink2(egui::vec2(6.0, 1.0)))
            .layout(Layout::left_to_right(Align::Center)),
    );
    row_ui.set_clip_rect(hdr_rect.intersect(ui.clip_rect()));
    row_ui.spacing_mut().item_spacing.x = 4.0;

    if row_ui
        .add(crate::views::alpha::workspace::terminal_button(
            theme,
            &format!("#{}", slot_idx + 1),
            is_active,
        ))
        .clicked()
    {
        actions.push(SplitPaneAction::ActivateSlot(slot_idx));
    }

    if row_ui
        .add(crate::views::alpha::workspace::terminal_button(
            theme, symbol, false,
        ))
        .on_hover_text("Click to change instrument for this pane")
        .clicked()
    {
        actions.push(SplitPaneAction::ActivateSlot(slot_idx));
        actions.push(SplitPaneAction::OpenSymbolPickerForSlot(slot_idx));
    }

    if let Some(px) = last_price.filter(|p| p.is_finite() && *p > 0.0) {
        row_ui.label(
            RichText::new(format_price(px))
                .size(10.0)
                .monospace()
                .color(theme.text()),
        );
    }

    for &(lbl, code) in SLOT_QUICK_TFS.iter() {
        let active_tf = timeframe == code;
        if row_ui
            .add(crate::views::alpha::workspace::terminal_button(
                theme, lbl, active_tf,
            ))
            .clicked()
        {
            actions.push(SplitPaneAction::ActivateSlot(slot_idx));
            actions.push(SplitPaneAction::ChangeSlotTimeframe {
                slot: slot_idx,
                timeframe: code.to_string(),
            });
        }
    }

    row_ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        if ui
            .add(crate::views::alpha::workspace::terminal_button(
                theme, "MAX", false,
            ))
            .on_hover_text("Expand this pane to 1x1 Single")
            .clicked()
        {
            actions.push(SplitPaneAction::MaximizeSlot(slot_idx));
        }
        ui.label(
            RichText::new(format_short_tf(timeframe))
                .size(9.5)
                .monospace()
                .color(theme.muted()),
        );
        if let Some(badge) = status.and_then(|s| {
            if s.contains("LOADING") {
                Some("LOADING…")
            } else if s.contains("SYNCING") {
                Some("SYNCING…")
            } else if s.contains("NO DATA") {
                Some("NO DATA")
            } else if s.contains("CACHE") {
                Some("CACHE")
            } else {
                None
            }
        }) {
            ui.label(
                RichText::new(badge)
                    .size(9.0)
                    .monospace()
                    .color(theme.muted()),
            );
        }
    });
}

pub fn render_split_grid(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    primary: &mut OrcaChartPanel,
    split: &mut AlphaSplitState,
    ticks: &HashMap<String, MarketTick>,
) -> (ChartMutationFlags, Vec<SplitPaneAction>) {
    if split.mode == SplitGridMode::Single {
        return (primary.show(ui), Vec::new());
    }

    let mut primary_flags = ChartMutationFlags::default();
    let mut actions = Vec::new();
    let total = ui.available_rect_before_wrap();
    let rects =
        compute_split_rects_with_ratios(total, split.mode, 4.0, split.col_ratio, split.row_ratio);
    let active_count = rects.len();

    for (slot_idx, cell_rect) in rects.iter().copied().enumerate() {
        let is_active = split.active_slot == slot_idx;
        ui.painter()
            .rect_filled(cell_rect, CornerRadius::ZERO, theme.bg());

        let hdr_h = 22.0;
        let inner_rect = cell_rect.shrink(1.0);
        let hdr_rect = Rect::from_min_size(inner_rect.min, egui::vec2(inner_rect.width(), hdr_h));
        let body_rect = Rect::from_min_max(
            Pos2::new(inner_rect.left(), hdr_rect.bottom()),
            inner_rect.max,
        );

        let (slot_sym, slot_tf, slot_status) = if slot_idx == 0 {
            (
                primary.symbol().to_string(),
                primary.timeframe().to_string(),
                None,
            )
        } else if let Some(sec) = split.secondary_slots.get(slot_idx - 1) {
            (
                sec.symbol.clone(),
                sec.timeframe.clone(),
                sec.status.clone(),
            )
        } else {
            continue;
        };
        let last_px = ticks.get(&slot_sym).map(|t| t.p);

        let mut hdr_child = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(("alpha_split_hdr_wrap", slot_idx))
                .max_rect(hdr_rect)
                .layout(Layout::top_down(Align::Min)),
        );
        render_slot_pane_header(
            &mut hdr_child,
            theme,
            slot_idx,
            &slot_sym,
            &slot_tf,
            is_active,
            last_px,
            slot_status.as_deref(),
            &mut actions,
        );

        let mut body_child = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(("alpha_split_body", slot_idx))
                .max_rect(body_rect)
                .layout(Layout::top_down(Align::Min)),
        );
        body_child.set_clip_rect(body_rect.intersect(ui.clip_rect()));

        if body_child.input(|i| {
            i.pointer.any_pressed()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|p| cell_rect.contains(p))
        }) {
            actions.push(SplitPaneAction::ActivateSlot(slot_idx));
        }

        if slot_idx == 0 {
            primary_flags = primary.show(&mut body_child);
        } else if let Some(sec) = split.secondary_slots.get_mut(slot_idx - 1) {
            sec.chart.set_alpha_workspace(true);
            let sec_flags = sec.chart.show(&mut body_child);
            if sec.chart.bars().is_empty() {
                let msg = if sec.status.as_deref().is_some_and(|s| s.contains("NO DATA")) {
                    format!(
                        "No candle data for {slot_sym} ({})",
                        format_short_tf(&slot_tf)
                    )
                } else {
                    format!("Loading {slot_sym} ({})…", format_short_tf(&slot_tf))
                };
                body_child.painter().text(
                    body_rect.center(),
                    egui::Align2::CENTER_CENTER,
                    msg,
                    egui::FontId::monospace(11.0),
                    theme.muted(),
                );
            }
            if sec_flags.studies_changed || sec_flags.drawings_changed {
                actions.push(SplitPaneAction::SecondaryChartMutated {
                    slot: slot_idx,
                    studies_changed: sec_flags.studies_changed,
                    drawings_changed: sec_flags.drawings_changed,
                });
            }
        }

        ui.painter().rect_stroke(
            cell_rect,
            CornerRadius::ZERO,
            Stroke::new(1.0, theme.line()),
            egui::StrokeKind::Inside,
        );
    }

    if matches!(split.mode, SplitGridMode::Split2H | SplitGridMode::Grid2x2) && rects.len() >= 2 {
        let mid_x = rects[0].right() + 2.0;
        let v_rect = Rect::from_min_max(
            Pos2::new(mid_x - 3.0, total.top()),
            Pos2::new(mid_x + 3.0, total.bottom()),
        );
        let resp = ui.interact(
            v_rect,
            ui.scope_id().with("alpha_split_v_div"),
            Sense::click_and_drag(),
        );
        if resp.hovered() || resp.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
        let color = if resp.hovered() || resp.dragged() {
            theme.accent()
        } else {
            theme.line()
        };
        ui.painter().line_segment(
            [
                Pos2::new(mid_x, total.top()),
                Pos2::new(mid_x, total.bottom()),
            ],
            Stroke::new(1.5, color),
        );
        if resp.double_clicked() {
            split.col_ratio = 0.5;
            actions.push(SplitPaneAction::RatiosChanged);
        } else if resp.dragged() {
            if let Some(ptr) = ui.input(|i| i.pointer.interact_pos()) {
                split.col_ratio = ((ptr.x - total.left()) / total.width().max(1.0)).clamp(0.2, 0.8);
            }
        }
        if resp.drag_stopped() {
            actions.push(SplitPaneAction::RatiosChanged);
        }
    }
    if matches!(split.mode, SplitGridMode::Split2V | SplitGridMode::Grid2x2) {
        let bot_idx = if split.mode == SplitGridMode::Grid2x2 {
            2
        } else {
            1
        };
        if rects.len() > bot_idx {
            let mid_y = rects[0].bottom() + 2.0;
            let h_rect = Rect::from_min_max(
                Pos2::new(total.left(), mid_y - 3.0),
                Pos2::new(total.right(), mid_y + 3.0),
            );
            let resp = ui.interact(
                h_rect,
                ui.scope_id().with("alpha_split_h_div"),
                Sense::click_and_drag(),
            );
            if resp.hovered() || resp.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
            }
            let color = if resp.hovered() || resp.dragged() {
                theme.accent()
            } else {
                theme.line()
            };
            ui.painter().line_segment(
                [
                    Pos2::new(total.left(), mid_y),
                    Pos2::new(total.right(), mid_y),
                ],
                Stroke::new(1.5, color),
            );
            if resp.double_clicked() {
                split.row_ratio = 0.5;
                actions.push(SplitPaneAction::RatiosChanged);
            } else if resp.dragged() {
                if let Some(ptr) = ui.input(|i| i.pointer.interact_pos()) {
                    split.row_ratio =
                        ((ptr.y - total.top()) / total.height().max(1.0)).clamp(0.2, 0.8);
                }
            }
            if resp.drag_stopped() {
                actions.push(SplitPaneAction::RatiosChanged);
            }
        }
    }

    // Reserve allocated rect without placing an interactive widget over split panes
    ui.advance_cursor_after_rect(total);

    let _ = active_count;
    split.sync_crosshair_and_range(primary);
    (primary_flags, actions)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::DateTime;
    use orca_core::paths::AppPaths;
    use uuid::Uuid;

    #[test]
    fn compute_split_rects_partitions_without_overlap_for_all_modes() {
        let total = Rect::from_min_size(Pos2::ZERO, egui::vec2(1000.0, 600.0));
        for mode in SplitGridMode::ALL {
            let rects = compute_split_rects(total, mode, 4.0);
            assert_eq!(rects.len(), mode.slot_count());
            for i in 0..rects.len() {
                assert!(rects[i].width() > 20.0 && rects[i].height() > 20.0);
                for j in (i + 1)..rects.len() {
                    let inter = rects[i].intersect(rects[j]);
                    assert!(
                        !inter.is_positive(),
                        "mode {mode:?} rects {i} and {j} overlap"
                    );
                }
            }
        }
    }

    #[test]
    fn split_layout_prefs_roundtrip_sqlite_and_routes_ticks_and_crosshair() {
        let dir = std::env::temp_dir().join(format!("orca-split-{}", Uuid::new_v4()));
        let paths = AppPaths::from_data_dir(dir.clone());
        let db = Database::open_isolated(&paths).expect("db opens");

        let theme = OrcaTheme::default();
        let mut primary = OrcaChartPanel::new("BTCUSDT_PERP", "15", &theme);
        primary.set_alpha_workspace(true);
        primary.load_sample_bars();

        let mut split = AlphaSplitState::from_prefs(
            SplitLayoutPrefs::default(),
            "BTCUSDT_PERP",
            &theme,
            None,
            None,
        );
        let _ = split.set_mode(SplitGridMode::Grid2x2, "BTCUSDT_PERP", &theme, None, None);
        assert_eq!(split.secondary_slots.len(), 3);

        // Save prefs & verify SQLite roundtrip
        let prefs = split.to_prefs();
        prefs.save_to_db(&db).expect("save prefs");
        let restored_prefs = SplitLayoutPrefs::load_from_db(&db);
        assert_eq!(restored_prefs.mode, SplitGridMode::Grid2x2);
        assert_eq!(restored_prefs.slots.len(), 3);

        // Route live tick to secondary slot once out of sample mode
        split.secondary_slots[0].chart.set_bars(&[
            json_bar(1_700_000_000, 90_000.0),
            json_bar(1_700_003_600, 90_500.0),
        ]);
        let before_close = split.secondary_slots[0].chart.bars().last().unwrap().close;
        split.apply_tick(&MarketTick {
            s: "BTCUSDT_PERP".to_string(),
            p: 91_250.0,
            t: 1_700_003_650_000,
            ..Default::default()
        });
        let after_close = split.secondary_slots[0].chart.bars().last().unwrap().close;
        assert_ne!(before_close, after_close);
        assert!((after_close - 91_250.0).abs() < 1e-6);

        // Headless render in Grid2x2 without panicking
        let ctx = egui::Context::default();
        let ticks = HashMap::new();
        let out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1200.0, 720.0))),
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let (_, acts) = render_split_grid(ui, &theme, &mut primary, &mut split, &ticks);
                    assert!(acts.is_empty());
                });
            },
        );
        let dbg = format!("{:?}", out.shapes);
        out.drop_without_applying_deltas();
        assert!(dbg.contains("#1"));
        assert!(dbg.contains("#4"));

        // Verify synced crosshair helper compiles and safely updates secondary charts
        let sync_ts = DateTime::from_timestamp(1_700_000_000, 0).unwrap();
        split.secondary_slots[0]
            .chart
            .set_synced_crosshair_time(Some(sync_ts));

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn split_slots_inherit_primary_layout_and_persist_independent_settings_and_ratios() {
        let dir = std::env::temp_dir().join(format!("orca-split-layout-{}", Uuid::new_v4()));
        let paths = AppPaths::from_data_dir(dir.clone());
        let db = Database::open_isolated(&paths).expect("db opens");
        let theme = OrcaTheme::default();

        let primary_layout = ChartViewLayout {
            chart_type: "Candles".to_string(),
            alpha_preset: false,
            dismissed_preset_studies: Vec::new(),
            studies: Vec::new(),
            pane_stretches: vec![3.0],
            bar_spacing: Some(8.0),
            right_offset: Some(3.0),
            show_volume: Some(true),
            volume_height_fraction: Some(0.20),
            price_scale_mode: Some("Normal".to_string()),
        };

        let mut split = AlphaSplitState::from_prefs(
            SplitLayoutPrefs::default(),
            "XAUUSD",
            &theme,
            None,
            Some(&primary_layout),
        );
        let _ = split.set_mode(
            SplitGridMode::Grid2x2,
            "XAUUSD",
            &theme,
            None,
            Some(&primary_layout),
        );
        assert_eq!(split.secondary_slots.len(), 3);
        for slot in &split.secondary_slots {
            assert!(!slot.chart.alpha_preset());
            assert!(slot.chart.removable_studies(&[]).is_empty());
        }

        // Customize pane #2 independently and set custom draggable split ratios
        split.col_ratio = 0.35;
        split.row_ratio = 0.65;
        let pane2 = &mut split.secondary_slots[0].chart;
        pane2.set_chart_type(egui_charts::model::ChartType::Heikin);
        assert!(pane2.add_study_by_name("RSI").is_some());
        pane2.apply_pane_stretches(&[4.0, 2.0]);
        pane2.set_price_scale_mode(egui_charts::scales::PriceScaleMode::Logarithmic);
        pane2.apply_view_layout(
            &ChartViewLayout {
                bar_spacing: Some(12.0),
                right_offset: Some(5.0),
                ..pane2.capture_view_layout(&[])
            },
            false,
        );

        let total = Rect::from_min_size(Pos2::ZERO, egui::vec2(1000.0, 600.0));
        let rects = compute_split_rects_with_ratios(total, SplitGridMode::Grid2x2, 4.0, 0.35, 0.65);
        assert!((rects[0].width() - 348.0).abs() <= 1.0);
        assert!((rects[0].height() - 387.0).abs() <= 1.0);
        for i in 0..rects.len() {
            for j in (i + 1)..rects.len() {
                assert!(!rects[i].intersect(rects[j]).is_positive());
            }
        }

        split.to_prefs().save_to_db(&db).expect("save prefs");
        let restored_prefs = SplitLayoutPrefs::load_from_db(&db);
        assert!((restored_prefs.col_ratio - 0.35).abs() < 1e-3);
        assert!((restored_prefs.row_ratio - 0.65).abs() < 1e-3);

        let restored = AlphaSplitState::from_prefs(restored_prefs, "XAUUSD", &theme, None, None);
        assert_eq!(restored.secondary_slots.len(), 3);
        let r2 = &restored.secondary_slots[0].chart;
        assert_eq!(r2.chart_type(), egui_charts::model::ChartType::Heikin);
        assert!(!r2.alpha_preset());
        assert!(r2.removable_studies(&[]).iter().any(|(_, n, _)| n == "RSI"));
        assert_eq!(
            r2.price_scale_mode(),
            egui_charts::scales::PriceScaleMode::Logarithmic
        );
        let stretches = r2.pane_stretches();
        assert!((stretches[0] - 4.0).abs() < 1e-3);
        assert!((stretches[1] - 2.0).abs() < 1e-3);
        // Pane #3 stays clean without RSI
        assert!(restored.secondary_slots[1]
            .chart
            .removable_studies(&[])
            .is_empty());

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn pointer_drawing_works_on_panes_two_through_four() {
        let theme = OrcaTheme::default();
        let mut primary = OrcaChartPanel::new("XAUUSD", "15", &theme);
        primary.set_alpha_preset(false);
        primary.set_alpha_workspace(true);
        primary.load_sample_bars();

        let primary_layout = primary.capture_view_layout(&[]);
        let mut split = AlphaSplitState::from_prefs(
            SplitLayoutPrefs::default(),
            "XAUUSD",
            &theme,
            None,
            Some(&primary_layout),
        );
        let _ = split.set_mode(
            SplitGridMode::Grid2x2,
            "XAUUSD",
            &theme,
            None,
            Some(&primary_layout),
        );

        let screen = Rect::from_min_size(Pos2::ZERO, egui::vec2(1200.0, 720.0));
        let rects = compute_split_rects_with_ratios(screen, SplitGridMode::Grid2x2, 4.0, 0.5, 0.5);
        let ticks = HashMap::new();
        let ctx = egui::Context::default();

        let render_frame = |primary: &mut OrcaChartPanel,
                            split: &mut AlphaSplitState,
                            events: Vec<egui::Event>|
         -> Vec<SplitPaneAction> {
            let mut captured = Vec::new();
            let out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ui, |ui| {
                            let (_, acts) = render_split_grid(ui, &theme, primary, split, &ticks);
                            captured = acts;
                        });
                },
            );
            out.drop_without_applying_deltas();
            captured
        };

        // Warm-up layout pass
        let _ = render_frame(&mut primary, &mut split, Vec::new());

        let click_at = |primary: &mut OrcaChartPanel, split: &mut AlphaSplitState, pos: Pos2| {
            let mut acts = Vec::new();
            acts.extend(render_frame(
                primary,
                split,
                vec![egui::Event::PointerMoved(pos)],
            ));
            acts.extend(render_frame(
                primary,
                split,
                vec![egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                }],
            ));
            acts.extend(render_frame(
                primary,
                split,
                vec![egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                }],
            ));
            acts
        };

        let plot_center = |r: Rect| {
            Pos2::new(
                r.left() + r.width() * 0.42,
                r.top() + 22.0 + (r.height() - 56.0) * 0.45,
            )
        };

        // Pane #2: HorizontalLine while active_slot starts at 0 (#1)
        primary.set_drawing_tool(Some(DrawingToolType::HorizontalLine));
        split.set_drawing_tool_all(Some(DrawingToolType::HorizontalLine));
        let p2_acts = click_at(&mut primary, &mut split, plot_center(rects[1]));
        assert_eq!(primary.drawing_count(), 0);
        assert_eq!(split.secondary_slots[0].chart.drawing_count(), 1);
        assert!(p2_acts.iter().any(|a| matches!(
            a,
            SplitPaneAction::SecondaryChartMutated {
                slot: 1,
                drawings_changed: true,
                ..
            }
        )));
        primary.set_drawing_tool(None);
        split.set_drawing_tool_all(None);

        // Pane #3: TrendLine (two clicks inside Pane #3)
        primary.set_drawing_tool(Some(DrawingToolType::TrendLine));
        split.set_drawing_tool_all(Some(DrawingToolType::TrendLine));
        let r3 = rects[2];
        let p3a = Pos2::new(r3.left() + 80.0, r3.top() + 120.0);
        let p3b = Pos2::new(r3.left() + 240.0, r3.top() + 190.0);
        let _ = click_at(&mut primary, &mut split, p3a);
        let _ = click_at(&mut primary, &mut split, p3b);
        assert_eq!(split.secondary_slots[1].chart.drawing_count(), 1);
        primary.set_drawing_tool(None);
        split.set_drawing_tool_all(None);

        // Pane #4: TrendLine (two clicks inside Pane #4)
        primary.set_drawing_tool(Some(DrawingToolType::TrendLine));
        split.set_drawing_tool_all(Some(DrawingToolType::TrendLine));
        let r4 = rects[3];
        let p4a = Pos2::new(r4.left() + 90.0, r4.top() + 110.0);
        let p4b = Pos2::new(r4.left() + 260.0, r4.top() + 170.0);
        let _ = click_at(&mut primary, &mut split, p4a);
        let _ = click_at(&mut primary, &mut split, p4b);
        assert_eq!(split.secondary_slots[2].chart.drawing_count(), 1);
        assert_eq!(primary.drawing_count(), 0);
    }

    #[test]
    fn split_slots_hydrate_from_sqlite_cache_or_show_loading_without_fake_sine_bars() {
        let dir = std::env::temp_dir().join(format!("orca-split-cache-{}", Uuid::new_v4()));
        let paths = AppPaths::from_data_dir(dir.clone());
        let db = Database::open_isolated(&paths).expect("db opens");

        // Cache only XAUUSD 15 (leave US500 and DXY uncached)
        let xau_bars = vec![
            json_bar(1_700_000_000, 3650.0),
            json_bar(1_700_000_900, 3658.5),
        ];
        db.save_candle_cache("XAUUSD", "15", &xau_bars, "PIA")
            .expect("save XAUUSD cache");

        let theme = OrcaTheme::default();
        let prefs = SplitLayoutPrefs {
            mode: SplitGridMode::Grid2x2,
            sync: SplitSyncConfig {
                sync_symbol: false,
                sync_crosshair: true,
                sync_time_range: false,
            },
            slots: vec![
                SplitSlotConfig {
                    symbol: "XAUUSD".to_string(),
                    timeframe: "15".to_string(),
                    layout: None,
                    drawings_json: None,
                },
                SplitSlotConfig {
                    symbol: "US500".to_string(),
                    timeframe: "15".to_string(),
                    layout: None,
                    drawings_json: None,
                },
                SplitSlotConfig {
                    symbol: "DXY".to_string(),
                    timeframe: "15".to_string(),
                    layout: None,
                    drawings_json: None,
                },
            ],
            col_ratio: 0.5,
            row_ratio: 0.5,
        };

        let mut primary = OrcaChartPanel::new("BTCUSDT_PERP", "15", &theme);
        primary.set_alpha_workspace(true);
        primary.load_sample_bars();

        let mut split = AlphaSplitState::from_prefs(prefs, "BTCUSDT_PERP", &theme, None, None);
        split.hydrate_from_candle_cache(&db, true);

        assert!(!split.secondary_slots[0].chart.is_sample_data());
        assert_eq!(split.secondary_slots[0].chart.bars().len(), 2);
        assert!((split.secondary_slots[0].chart.bars()[1].close - 3658.5).abs() < 1e-6);
        assert!(split.secondary_slots[0]
            .status
            .as_deref()
            .is_some_and(|s| s.contains("CACHE")));

        // Uncached online slots must be empty (no fake sine wave bars) and show LOADING
        for idx in [1usize, 2] {
            assert!(!split.secondary_slots[idx].chart.is_sample_data());
            assert!(split.secondary_slots[idx].chart.bars().is_empty());
            assert_eq!(
                split.secondary_slots[idx].status.as_deref(),
                Some("LOADING…")
            );
        }

        // Headless render shows loading status without panic
        let ctx = egui::Context::default();
        let ticks = HashMap::new();
        let out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1200.0, 720.0))),
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = render_split_grid(ui, &theme, &mut primary, &mut split, &ticks);
                });
            },
        );
        let dbg = format!("{:?}", out.shapes);
        out.drop_without_applying_deltas();
        assert!(dbg.contains("Loading US500"));
        assert!(dbg.contains("Loading DXY"));
        assert!(dbg.contains("CACHE"));

        // Empty server reply on cached slot must NOT overwrite cached real candles with fake sample bars
        assert!(split.apply_candles("XAUUSD", "15", &[], "PIA"));
        assert_eq!(split.secondary_slots[0].chart.bars().len(), 2);
        assert!(!split.secondary_slots[0].chart.is_sample_data());

        // Empty server reply on empty slot marks NO DATA cleanly
        assert!(split.apply_candles("US500", "15", &[], "PIA"));
        assert_eq!(split.secondary_slots[1].status.as_deref(), Some("NO DATA"));

        let _ = std::fs::remove_dir_all(dir);
    }

    fn json_bar(time: i64, close: f64) -> Value {
        serde_json::json!({
            "time": time,
            "open": close - 50.0,
            "high": close + 50.0,
            "low": close - 100.0,
            "close": close,
            "volume": 10.0,
        })
    }
}
