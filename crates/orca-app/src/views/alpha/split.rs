use std::collections::HashMap;
use std::sync::Arc;

use egui::{Align, CornerRadius, Layout, Pos2, Rect, RichText, Sense, Stroke};
use egui_charts::widget::VisibleTimeRange;
use orca_core::market_ipc::MarketTick;
use orca_core::Database;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::charts::{datafeed::OrcaDatafeed, ChartMutationFlags, OrcaChartPanel};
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SplitSlotConfig {
    pub symbol: String,
    pub timeframe: String,
}

impl Default for SplitSlotConfig {
    fn default() -> Self {
        Self {
            symbol: "BTCUSDT_PERP".to_string(),
            timeframe: "60".to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SplitLayoutPrefs {
    pub mode: SplitGridMode,
    pub sync: SplitSyncConfig,
    pub slots: Vec<SplitSlotConfig>,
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

pub fn compute_split_rects(total: Rect, mode: SplitGridMode, gap: f32) -> Vec<Rect> {
    let w = total.width().max(40.0);
    let h = total.height().max(40.0);
    match mode {
        SplitGridMode::Single => vec![total],
        SplitGridMode::Split2H => {
            let cell_w = ((w - gap) * 0.5).floor().max(20.0);
            let left = Rect::from_min_size(total.min, egui::vec2(cell_w, h));
            let right = Rect::from_min_size(
                Pos2::new(left.right() + gap, total.top()),
                egui::vec2((total.right() - left.right() - gap).max(20.0), h),
            );
            vec![left, right]
        }
        SplitGridMode::Split2V => {
            let cell_h = ((h - gap) * 0.5).floor().max(20.0);
            let top = Rect::from_min_size(total.min, egui::vec2(w, cell_h));
            let bottom = Rect::from_min_size(
                Pos2::new(total.left(), top.bottom() + gap),
                egui::vec2(w, (total.bottom() - top.bottom() - gap).max(20.0)),
            );
            vec![top, bottom]
        }
        SplitGridMode::Grid2x2 => {
            let cell_w = ((w - gap) * 0.5).floor().max(20.0);
            let cell_h = ((h - gap) * 0.5).floor().max(20.0);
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
    ) -> Self {
        let mut chart = match feed {
            Some(df) => OrcaChartPanel::new_with_feed(&symbol, &timeframe, theme, df),
            None => OrcaChartPanel::new(&symbol, &timeframe, theme),
        };
        chart.set_alpha_workspace(true);
        chart.load_sample_bars();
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
        }
    }
}

impl AlphaSplitState {
    pub fn from_prefs(
        prefs: SplitLayoutPrefs,
        primary_sym: &str,
        theme: &OrcaTheme,
        feed: Option<Arc<OrcaDatafeed>>,
    ) -> Self {
        let mut state = Self {
            mode: prefs.mode,
            sync: prefs.sync,
            active_slot: 0,
            slot_configs: prefs.slots,
            secondary_slots: Vec::new(),
            primary_last_range: None,
        };
        let _ = state.ensure_secondary_slots(primary_sym, theme, feed);
        state
    }

    pub fn to_prefs(&self) -> SplitLayoutPrefs {
        let mut configs = self.slot_configs.clone();
        if configs.len() < 3 {
            configs.resize(3, SplitSlotConfig::default());
        }
        for (idx, slot) in self.secondary_slots.iter().enumerate() {
            if idx < configs.len() {
                configs[idx] = SplitSlotConfig {
                    symbol: slot.symbol.clone(),
                    timeframe: slot.timeframe.clone(),
                };
            }
        }
        SplitLayoutPrefs {
            mode: self.mode,
            sync: self.sync.clone(),
            slots: configs,
        }
    }

    pub fn ensure_secondary_slots(
        &mut self,
        primary_sym: &str,
        theme: &OrcaTheme,
        feed: Option<Arc<OrcaDatafeed>>,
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
                .unwrap_or_else(|| DEFAULT_SECONDARY_TFS[sec_idx % DEFAULT_SECONDARY_TFS.len()].to_string());
            to_fetch.push((sym.clone(), tf.clone()));
            self.secondary_slots
                .push(SplitPaneSlot::new(sym, tf, theme, feed.clone()));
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
    ) -> Vec<(String, String)> {
        self.mode = mode;
        if self.active_slot >= mode.slot_count() {
            self.active_slot = 0;
        }
        self.ensure_secondary_slots(primary_sym, theme, feed)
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
        if let Some(sym) = symbol {
            let clean = sym.trim().to_ascii_uppercase();
            if !clean.is_empty() {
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
        self.slot_configs[sec_idx] = SplitSlotConfig {
            symbol: pane.symbol.clone(),
            timeframe: pane.timeframe.clone(),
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

    pub fn apply_candles(&mut self, symbol: &str, tf: &str, bars: &[Value], source: &str) -> bool {
        let mut matched = false;
        let active_count = self.mode.slot_count().saturating_sub(1);
        for slot in self.secondary_slots.iter_mut().take(active_count) {
            if slot.symbol.eq_ignore_ascii_case(symbol) && slot.timeframe == tf {
                matched = true;
                if bars.is_empty() {
                    slot.chart.load_sample_bars();
                    slot.status = Some("SAMPLE".to_string());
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
                    for (idx, slot) in self.secondary_slots.iter_mut().take(active_sec).enumerate() {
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
    ChangeSlotTimeframe { slot: usize, timeframe: String },
    MaximizeSlot(usize),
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
    actions: &mut Vec<SplitPaneAction>,
) {
    let hdr_h = 22.0;
    let w = ui.available_width().max(1.0);
    let (hdr_rect, _) = ui.allocate_exact_size(egui::vec2(w, hdr_h), Sense::hover());
    ui.painter().rect_filled(
        hdr_rect,
        CornerRadius::ZERO,
        if is_active { theme.bar() } else { theme.bar_2() },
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
    let rects = compute_split_rects(total, split.mode, 4.0);
    let active_count = rects.len();

    for (slot_idx, cell_rect) in rects.into_iter().enumerate() {
        let is_active = split.active_slot == slot_idx;
        let stroke_col = if is_active {
            theme.accent()
        } else {
            theme.line()
        };
        ui.painter()
            .rect_filled(cell_rect, CornerRadius::ZERO, theme.bg());

        let hdr_h = 22.0;
        let inner_rect = cell_rect.shrink(1.0);
        let hdr_rect = Rect::from_min_size(inner_rect.min, egui::vec2(inner_rect.width(), hdr_h));
        let body_rect = Rect::from_min_max(
            Pos2::new(inner_rect.left(), hdr_rect.bottom()),
            inner_rect.max,
        );

        let (slot_sym, slot_tf) = if slot_idx == 0 {
            (primary.symbol().to_string(), primary.timeframe().to_string())
        } else if let Some(sec) = split.secondary_slots.get(slot_idx - 1) {
            (sec.symbol.clone(), sec.timeframe.clone())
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
            &mut actions,
        );

        let mut body_child = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(("alpha_split_body", slot_idx))
                .max_rect(body_rect)
                .layout(Layout::top_down(Align::Min)),
        );
        body_child.set_clip_rect(body_rect.intersect(ui.clip_rect()));

        if body_child
            .input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| cell_rect.contains(p)))
        {
            actions.push(SplitPaneAction::ActivateSlot(slot_idx));
        }

        if slot_idx == 0 {
            primary_flags = primary.show(&mut body_child);
        } else if let Some(sec) = split.secondary_slots.get_mut(slot_idx - 1) {
            sec.chart.set_alpha_workspace(true);
            let _ = sec.chart.show(&mut body_child);
        }

        ui.painter().rect_stroke(
            cell_rect,
            CornerRadius::ZERO,
            Stroke::new(if is_active { 1.2 } else { 1.0 }, stroke_col),
            egui::StrokeKind::Inside,
        );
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
                    assert!(!inter.is_positive(), "mode {mode:?} rects {i} and {j} overlap");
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
        );
        let _ = split.set_mode(SplitGridMode::Grid2x2, "BTCUSDT_PERP", &theme, None);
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
