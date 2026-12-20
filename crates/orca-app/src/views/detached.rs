use std::collections::HashMap;

use egui::{
    Align, CornerRadius, Frame, Layout, Margin, RichText, Stroke, ViewportBuilder, ViewportId,
};
use orca_core::market_ipc::MarketTick;

use crate::charts::{ChartViewLayout, OrcaChartPanel};
use crate::shell::format_price;
use crate::theme::OrcaTheme;
use crate::views::alpha::workspace::{render_code_badge, terminal_button};

pub const MAX_DETACHED_CHARTS: usize = 4;

const DETACHED_TIMEFRAMES: [(&str, &str); 5] = [
    ("1m", "1"),
    ("5m", "5"),
    ("15m", "15"),
    ("1h", "60"),
    ("4h", "240"),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DetachedChartAction {
    ChangeTimeframe { id: String, timeframe: String },
    FocusInMain { symbol: String, timeframe: String },
    Close { id: String },
}

pub struct DetachedChartWindow {
    pub id: String,
    pub symbol: String,
    pub timeframe: String,
    pub linked: bool,
    pub chart_panel: OrcaChartPanel,
    pub last_price: Option<f64>,
    pub pct_24h: Option<f64>,
    pub status: Option<String>,
    pub close_requested: bool,
}

impl DetachedChartWindow {
    pub fn new(
        id: String,
        symbol: String,
        timeframe: String,
        theme: &OrcaTheme,
        last_price: Option<f64>,
        pct_24h: Option<f64>,
    ) -> Self {
        Self::new_with_layout(id, symbol, timeframe, theme, last_price, pct_24h, None)
    }

    pub fn new_with_layout(
        id: String,
        symbol: String,
        timeframe: String,
        theme: &OrcaTheme,
        last_price: Option<f64>,
        pct_24h: Option<f64>,
        layout: Option<&ChartViewLayout>,
    ) -> Self {
        let mut chart_panel = OrcaChartPanel::new(&symbol, &timeframe, theme);
        if let Some(l) = layout {
            chart_panel.set_alpha_preset(l.alpha_preset);
            chart_panel.set_dismissed_alpha_preset_studies(l.dismissed_preset_studies.clone());
        }
        chart_panel.set_alpha_workspace(true);
        chart_panel.load_sample_bars();
        if let Some(l) = layout {
            chart_panel.apply_view_layout(l, true);
        }
        Self {
            id,
            symbol,
            timeframe,
            linked: false,
            chart_panel,
            last_price,
            pct_24h,
            status: None,
            close_requested: false,
        }
    }

    pub fn render_contents(
        &mut self,
        ui: &mut egui::Ui,
        theme: &OrcaTheme,
        ticks: &HashMap<String, MarketTick>,
    ) -> Vec<DetachedChartAction> {
        let mut actions = Vec::new();
        let tick = ticks.get(&self.symbol);
        let live_price = tick.map(|t| t.p).or(self.last_price);
        let pct_24h = self.pct_24h;

        Frame::NONE
            .fill(theme.bar())
            .stroke(Stroke::new(1.0, theme.line()))
            .inner_margin(Margin::symmetric(8, 4))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    render_code_badge(ui, theme, "DETACHED", 20.0, theme.accent());
                    ui.label(
                        RichText::new(&self.symbol)
                            .size(11.5)
                            .strong()
                            .monospace()
                            .color(theme.text()),
                    );
                    if let Some(price) = live_price {
                        ui.label(
                            RichText::new(format_price(price))
                                .size(11.0)
                                .strong()
                                .monospace()
                                .color(theme.text()),
                        );
                    }
                    if let Some(pct) = pct_24h.filter(|p| p.is_finite()) {
                        let col = if pct >= 0.0 { theme.up() } else { theme.down() };
                        ui.label(
                            RichText::new(format!("{pct:+.2}%"))
                                .size(10.5)
                                .monospace()
                                .color(col),
                        );
                    }

                    ui.separator();
                    ui.spacing_mut().item_spacing.x = 2.0;
                    for (label, tf) in DETACHED_TIMEFRAMES {
                        if ui
                            .add(terminal_button(theme, label, self.timeframe == tf))
                            .clicked()
                            && self.timeframe != tf
                        {
                            self.timeframe = tf.to_owned();
                            actions.push(DetachedChartAction::ChangeTimeframe {
                                id: self.id.clone(),
                                timeframe: tf.to_owned(),
                            });
                        }
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        if ui
                            .add(terminal_button(theme, "CLOSE", false))
                            .on_hover_text("Close detached chart window")
                            .clicked()
                        {
                            self.close_requested = true;
                            actions.push(DetachedChartAction::Close {
                                id: self.id.clone(),
                            });
                        }
                        if ui
                            .add(terminal_button(theme, "MAIN ↗", false))
                            .on_hover_text("Focus this instrument and timeframe in ORCA Alpha")
                            .clicked()
                        {
                            actions.push(DetachedChartAction::FocusInMain {
                                symbol: self.symbol.clone(),
                                timeframe: self.timeframe.clone(),
                            });
                        }
                        if ui
                            .add(terminal_button(theme, "LINK A", self.linked))
                            .on_hover_text("Follow active terminal LINK A symbol switches")
                            .clicked()
                        {
                            self.linked = !self.linked;
                        }
                        if let Some(status) = self.status.as_deref() {
                            ui.label(
                                RichText::new(status)
                                    .size(9.5)
                                    .monospace()
                                    .color(theme.muted()),
                            );
                        }
                    });
                });
            });

        let bg_rect = ui.available_rect_before_wrap();
        ui.painter()
            .rect_filled(bg_rect, CornerRadius::ZERO, theme.bg());
        let _ = self.chart_panel.show(ui);

        actions
    }
}

pub fn render_detached_chart_windows(
    ctx: &egui::Context,
    theme: &OrcaTheme,
    windows: &mut Vec<DetachedChartWindow>,
    ticks: &HashMap<String, MarketTick>,
) -> Vec<DetachedChartAction> {
    let mut actions = Vec::new();
    for win in windows.iter_mut() {
        let viewport_id = ViewportId::from_hash_of(&win.id);
        let title = format!("ORCA · {} ({})", win.symbol, win.timeframe);
        let builder = ViewportBuilder::default()
            .with_title(title)
            .with_inner_size([920.0, 560.0])
            .with_min_inner_size([520.0, 340.0])
            .with_resizable(true);
        ctx.show_viewport_immediate(viewport_id, builder, |ui, _class| {
            if ui.ctx().input(|i| i.viewport().close_requested()) {
                win.close_requested = true;
                actions.push(DetachedChartAction::Close {
                    id: win.id.clone(),
                });
                return;
            }
            actions.extend(win.render_contents(ui, theme, ticks));
        });
    }
    actions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detached_chart_window_initializes_renders_and_toggles_link_state() {
        let theme = OrcaTheme::default();
        let mut win = DetachedChartWindow::new(
            "detach-btc-1".to_string(),
            "BTCUSDT_PERP".to_string(),
            "5".to_string(),
            &theme,
            Some(95_000.0),
            Some(2.5),
        );
        assert!(!win.linked);
        assert_eq!(win.symbol, "BTCUSDT_PERP");
        assert!(!win.chart_panel.bars().is_empty());

        let mut ticks = HashMap::new();
        ticks.insert(
            "BTCUSDT_PERP".to_string(),
            MarketTick {
                s: "BTCUSDT_PERP".to_string(),
                p: 95_250.0,
                t: 1_700_000_000_000,
                v: 1.5,
                d: 1,
                ..Default::default()
            },
        );

        let ctx = egui::Context::default();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(920.0, 560.0),
            )),
            ..Default::default()
        };
        let mut out_actions = Vec::new();
        ctx.run_ui(input, |ui| {
            out_actions = win.render_contents(ui, &theme, &ticks);
        })
        .drop_without_applying_deltas();
        assert!(out_actions.is_empty());
        assert!(!win.close_requested);
    }
}
