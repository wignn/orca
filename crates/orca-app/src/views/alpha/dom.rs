use egui::{Align, CornerRadius, Frame, Layout, Margin, Rect, RichText, Sense, Stroke};

use crate::charts::orderflow::SessionVolumeProfile;
use crate::shell::format_price;
use crate::theme::OrcaTheme;
use crate::views::alpha::paper::{PaperTradingState, PositionSide};
use crate::views::monitor::models::{OrderBookLevelView, OrderBookView};

#[derive(Debug, Clone, PartialEq)]
pub enum DomPanelAction {
    PlaceOrder {
        symbol: String,
        side: PositionSide,
        quantity: f64,
        price: f64,
        stop_loss: Option<f64>,
        take_profit: Option<f64>,
        label: String,
    },
    ClosePosition {
        position_id: String,
        exit_price: f64,
    },
    CloseAllForSymbol {
        symbol: String,
        exit_price: f64,
    },
}

#[derive(Debug, Clone)]
pub struct DomLadderState {
    pub quantity_input: String,
    pub auto_bracket: bool,
    pub sl_pct_input: String,
    pub tp_pct_input: String,
    pub depth_levels: usize,
    pub last_status: Option<String>,
}

impl Default for DomLadderState {
    fn default() -> Self {
        Self {
            quantity_input: "0.1".to_string(),
            auto_bracket: true,
            sl_pct_input: "1.0".to_string(),
            tp_pct_input: "2.0".to_string(),
            depth_levels: 10,
            last_status: None,
        }
    }
}

pub fn compute_auto_brackets(
    side: PositionSide,
    entry: f64,
    sl_pct: Option<f64>,
    tp_pct: Option<f64>,
) -> (Option<f64>, Option<f64>) {
    if !entry.is_finite() || entry <= 0.0 {
        return (None, None);
    }
    let clean_sl = sl_pct.filter(|v| v.is_finite() && *v > 0.0 && *v < 100.0);
    let clean_tp = tp_pct.filter(|v| v.is_finite() && *v > 0.0 && *v < 1000.0);
    match side {
        PositionSide::Buy => (
            clean_sl.map(|pct| entry * (1.0 - pct / 100.0)),
            clean_tp.map(|pct| entry * (1.0 + pct / 100.0)),
        ),
        PositionSide::Sell => (
            clean_sl.map(|pct| entry * (1.0 + pct / 100.0)),
            clean_tp.map(|pct| entry * (1.0 - pct / 100.0)),
        ),
    }
}

fn synthetic_tick_step(mid: f64) -> f64 {
    if !mid.is_finite() || mid <= 0.0 {
        return 0.01;
    }
    if mid >= 10_000.0 {
        (mid * 0.0002).max(1.0)
    } else if mid >= 100.0 {
        (mid * 0.0003).max(0.05)
    } else if mid >= 1.0 {
        (mid * 0.0005).max(0.001)
    } else {
        (mid * 0.0008).max(0.00001)
    }
}

pub fn build_synthetic_book(symbol: &str, mid: f64, levels: usize) -> OrderBookView {
    let clean_mid = if mid.is_finite() && mid > 0.0 {
        mid
    } else {
        100.0
    };
    let count = levels.clamp(3, 25);
    let step = synthetic_tick_step(clean_mid);
    let half_spread = 0.5 * step;

    let mut bids = Vec::with_capacity(count);
    let mut asks = Vec::with_capacity(count);
    let mut cum_bid = 0.0_f64;
    let mut cum_ask = 0.0_f64;
    let mut max_lvl = 0.0_f64;

    for i in 0..count {
        let lvl_f = (i + 1) as f64;
        let bid_size = 0.35 + (i % 3) as f64 * 0.45 + if i == 3 { 1.8 } else { 0.0 };
        let ask_size = 0.30 + ((i + 1) % 3) as f64 * 0.42 + if i == 4 { 1.6 } else { 0.0 };
        cum_bid += bid_size;
        cum_ask += ask_size;
        max_lvl = max_lvl.max(bid_size).max(ask_size);

        bids.push(OrderBookLevelView {
            price: (clean_mid - half_spread - (i as f64) * step).max(0.000001),
            size: bid_size,
            cumulative: cum_bid,
            is_wall: i == 3,
        });
        asks.push(OrderBookLevelView {
            price: clean_mid + half_spread + (i as f64) * step * (1.0 + 0.0 * lvl_f),
            size: ask_size,
            cumulative: cum_ask,
            is_wall: i == 4,
        });
    }

    let best_bid = bids.first().map(|l| l.price).unwrap_or(clean_mid);
    let best_ask = asks.first().map(|l| l.price).unwrap_or(clean_mid);
    let spread = (best_ask - best_bid).max(0.0);
    let spread_bps = (clean_mid > 0.0).then_some((spread / clean_mid) * 10_000.0);

    OrderBookView {
        symbol: symbol.to_ascii_uppercase(),
        bids,
        asks,
        best_bid,
        best_ask,
        spread,
        spread_bps,
        mid: clean_mid,
        wall_threshold: max_lvl * 0.85,
        max_level_size: max_lvl.max(1e-9),
        max_cumulative: cum_bid.max(cum_ask).max(1e-9),
        venue: Some("SYNTH".to_string()),
        instrument_id: None,
        size_unit: None,
        depth_type: Some("SYNTHETIC".to_string()),
        source_timestamp_ms: None,
        received_at_ms: None,
        is_live: false,
    }
}

pub fn compute_imbalance_pct(book: &OrderBookView, levels: usize) -> f32 {
    let take = levels.max(1);
    let bid_vol: f64 = book
        .bids
        .iter()
        .take(take)
        .map(|l| l.size.max(0.0))
        .filter(|v| v.is_finite())
        .sum();
    let ask_vol: f64 = book
        .asks
        .iter()
        .take(take)
        .map(|l| l.size.max(0.0))
        .filter(|v| v.is_finite())
        .sum();
    let total = bid_vol + ask_vol;
    if total <= 1e-12 || !total.is_finite() {
        0.5
    } else {
        (bid_vol / total).clamp(0.0, 1.0) as f32
    }
}

fn parse_pos_f64(raw: &str) -> Option<f64> {
    raw.trim()
        .replace(',', "")
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && *v > 0.0)
}

fn format_compact_qty(val: f64) -> String {
    if !val.is_finite() {
        return "-".to_string();
    }
    if val >= 1000.0 {
        format!("{val:.1}")
    } else if val >= 10.0 {
        format!("{val:.2}")
    } else {
        format!("{val:.3}")
    }
}

fn format_compact_signed(val: f64) -> String {
    if !val.is_finite() {
        return "-".to_string();
    }
    let sign = if val >= 0.0 { "+" } else { "-" };
    let abs = val.abs();
    if abs >= 1_000_000.0 {
        format!("{sign}{:.2}M", abs / 1_000_000.0)
    } else if abs >= 1_000.0 {
        format!("{sign}{:.1}K", abs / 1_000.0)
    } else {
        format!("{sign}{abs:.1}")
    }
}

fn format_spread(spread: f64, mid: f64) -> String {
    if !spread.is_finite() || spread < 0.0 {
        return "-".to_string();
    }
    if mid >= 100.0 {
        format!("{spread:.2}")
    } else if mid >= 1.0 {
        format!("{spread:.4}")
    } else {
        format!("{spread:.5}")
    }
}

fn resolve_level_tag(
    price: f64,
    step: f64,
    positions: &[&crate::views::alpha::paper::PaperPosition],
    poc: Option<f64>,
) -> Option<&'static str> {
    let tol = (step * 0.55).max(price * 0.00025);
    for pos in positions {
        if (pos.entry_price - price).abs() <= tol {
            return Some("ENT");
        }
        if pos
            .stop_loss
            .is_some_and(|sl| (sl - price).abs() <= tol)
        {
            return Some("SL");
        }
        if pos
            .take_profit
            .is_some_and(|tp| (tp - price).abs() <= tol)
        {
            return Some("TP");
        }
    }
    if poc.is_some_and(|p| (p - price).abs() <= tol) {
        return Some("POC");
    }
    None
}

#[allow(clippy::too_many_arguments)]
pub fn render_dom_ladder_panel(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    state: &mut DomLadderState,
    symbol: &str,
    live_book: Option<&OrderBookView>,
    last_price: Option<f64>,
    paper: &PaperTradingState,
    session_vp: Option<&SessionVolumeProfile>,
    latest_cvd: Option<f64>,
) -> Option<DomPanelAction> {
    let mut action: Option<DomPanelAction> = None;
    let width = ui.available_width().max(180.0);
    let inner_frame_w = (width - 12.0).max(160.0);

    let synth_book = if live_book.is_none() {
        let seed_mid = last_price.filter(|v| v.is_finite() && *v > 0.0).unwrap_or(100.0);
        Some(build_synthetic_book(symbol, seed_mid, state.depth_levels))
    } else {
        None
    };
    let book = live_book.or(synth_book.as_ref()).expect("book available");
    let mid_px = if book.mid.is_finite() && book.mid > 0.0 {
        book.mid
    } else {
        last_price.unwrap_or(100.0)
    };
    let step_est = if book.asks.len() >= 2 {
        (book.asks[1].price - book.asks[0].price).abs().max(1e-8)
    } else {
        synthetic_tick_step(mid_px)
    };

    // Header row: Symbol + Live/Synth + Spread
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        ui.label(
            RichText::new("DOM")
                .size(10.5)
                .strong()
                .monospace()
                .color(theme.accent()),
        );
        ui.label(
            RichText::new(symbol)
                .size(10.0)
                .strong()
                .monospace()
                .color(theme.text()),
        );
        let (feed_lbl, feed_col) = if book.is_live {
            ("LIVE", theme.up())
        } else {
            ("SYNTH", theme.warn())
        };
        Frame::NONE
            .fill(theme.bar_2())
            .stroke(Stroke::new(1.0, feed_col.gamma_multiply(0.55)))
            .corner_radius(CornerRadius::same(2))
            .inner_margin(Margin::symmetric(4, 1))
            .show(ui, |ui| {
                ui.label(RichText::new(feed_lbl).size(8.5).strong().monospace().color(feed_col));
            });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let bps_txt = book
                .spread_bps
                .map(|b| format!("{b:.1}bp"))
                .unwrap_or_else(|| format_price(book.spread));
            ui.label(
                RichText::new(bps_txt)
                    .size(9.5)
                    .monospace()
                    .color(theme.muted()),
            );
        });
    });

    // Orderflow telemetry strip (POC / VAH / VAL + compact CVD)
    if session_vp.is_some() || latest_cvd.is_some() {
        ui.add_space(3.0);
        Frame::NONE
            .fill(theme.bar_2())
            .stroke(Stroke::new(1.0, theme.line_2()))
            .corner_radius(CornerRadius::same(2))
            .inner_margin(Margin::symmetric(6, 4))
            .show(ui, |ui| {
                ui.set_min_width(inner_frame_w);
                ui.set_max_width(inner_frame_w);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(6.0, 2.0);
                    if let Some(vp) = session_vp {
                        ui.label(
                            RichText::new(format!("POC {}", format_price(vp.poc)))
                                .size(9.0)
                                .strong()
                                .monospace()
                                .color(theme.warn()),
                        );
                        ui.label(
                            RichText::new(format!(
                                "VA {}-{}",
                                format_price(vp.val),
                                format_price(vp.vah)
                            ))
                            .size(9.0)
                            .monospace()
                            .color(theme.text_2()),
                        );
                    }
                    if let Some(cvd) = latest_cvd {
                        let cvd_col = if cvd >= 0.0 { theme.up() } else { theme.down() };
                        ui.label(
                            RichText::new(format!("CVD {}", format_compact_signed(cvd)))
                                .size(9.0)
                                .strong()
                                .monospace()
                                .color(cvd_col),
                        );
                    }
                });
            });
    }

    ui.add_space(4.0);

    // Full-width Order Ticket controls
    Frame::NONE
        .fill(theme.bg())
        .stroke(Stroke::new(1.0, theme.line_2()))
        .corner_radius(CornerRadius::same(2))
        .inner_margin(Margin::symmetric(6, 5))
        .show(ui, |ui| {
            ui.set_min_width(inner_frame_w);
            ui.set_max_width(inner_frame_w);
            ui.spacing_mut().item_spacing.y = 4.0;

            let ticket_w = inner_frame_w;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                ui.label(RichText::new("QTY").size(9.0).monospace().color(theme.muted()));
                ui.add_sized(
                    [46.0, 20.0],
                    egui::TextEdit::singleline(&mut state.quantity_input)
                        .font(egui::FontId::monospace(10.0)),
                );
                let rem = (ticket_w - 24.0 - 46.0 - 15.0).max(80.0);
                let preset_w = (rem / 4.0).floor().max(20.0);
                for preset in ["0.05", "0.1", "0.5", "1"] {
                    let active = state.quantity_input.trim() == preset;
                    let btn = egui::Button::new(
                        RichText::new(preset)
                            .size(9.0)
                            .monospace()
                            .strong()
                            .color(if active { theme.accent() } else { theme.text_2() }),
                    )
                    .fill(if active { theme.sel() } else { theme.bar_2() })
                    .stroke(Stroke::new(
                        1.0,
                        if active { theme.accent_dim() } else { theme.line_2() },
                    ))
                    .corner_radius(CornerRadius::same(2))
                    .min_size(egui::vec2(preset_w, 20.0));
                    if ui.add(btn).clicked() {
                        state.quantity_input = preset.to_string();
                    }
                }
            });

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.checkbox(
                    &mut state.auto_bracket,
                    RichText::new("BRKT").size(9.0).monospace(),
                );
                ui.add_enabled_ui(state.auto_bracket, |ui| {
                    ui.label(RichText::new("SL%").size(9.0).monospace().color(theme.down()));
                    ui.add_sized(
                        [46.0, 20.0],
                        egui::TextEdit::singleline(&mut state.sl_pct_input)
                            .font(egui::FontId::monospace(9.5)),
                    );
                    ui.label(RichText::new("TP%").size(9.0).monospace().color(theme.up()));
                    ui.add_sized(
                        [46.0, 20.0],
                        egui::TextEdit::singleline(&mut state.tp_pct_input)
                            .font(egui::FontId::monospace(9.5)),
                    );
                });
            });

            let qty_ok = parse_pos_f64(&state.quantity_input);
            let sl_pct = state
                .auto_bracket
                .then(|| parse_pos_f64(&state.sl_pct_input))
                .flatten();
            let tp_pct = state
                .auto_bracket
                .then(|| parse_pos_f64(&state.tp_pct_input))
                .flatten();

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let btn_area = (ticket_w - 8.0).max(120.0);
                let buy_w = (btn_area * 0.38).floor().max(48.0);
                let sell_w = (btn_area * 0.38).floor().max(48.0);
                let flat_w = (btn_area - buy_w - sell_w).max(36.0);

                let buy_btn = egui::Button::new(
                    RichText::new("BUY MKT")
                        .size(9.5)
                        .strong()
                        .monospace()
                        .color(theme.bg()),
                )
                .fill(theme.up())
                .corner_radius(CornerRadius::same(2))
                .min_size(egui::vec2(buy_w, 24.0));
                if ui.add_enabled(qty_ok.is_some(), buy_btn).clicked() {
                    if let Some(qty) = qty_ok {
                        let px = book.best_ask.max(mid_px);
                        let (stop_loss, take_profit) =
                            compute_auto_brackets(PositionSide::Buy, px, sl_pct, tp_pct);
                        action = Some(DomPanelAction::PlaceOrder {
                            symbol: symbol.to_string(),
                            side: PositionSide::Buy,
                            quantity: qty,
                            price: px,
                            stop_loss,
                            take_profit,
                            label: "DOM MKT".to_string(),
                        });
                    }
                }

                let sell_btn = egui::Button::new(
                    RichText::new("SELL MKT")
                        .size(9.5)
                        .strong()
                        .monospace()
                        .color(theme.bg()),
                )
                .fill(theme.down())
                .corner_radius(CornerRadius::same(2))
                .min_size(egui::vec2(sell_w, 24.0));
                if ui.add_enabled(qty_ok.is_some(), sell_btn).clicked() {
                    if let Some(qty) = qty_ok {
                        let px = book.best_bid.max(mid_px);
                        let (stop_loss, take_profit) =
                            compute_auto_brackets(PositionSide::Sell, px, sl_pct, tp_pct);
                        action = Some(DomPanelAction::PlaceOrder {
                            symbol: symbol.to_string(),
                            side: PositionSide::Sell,
                            quantity: qty,
                            price: px,
                            stop_loss,
                            take_profit,
                            label: "DOM MKT".to_string(),
                        });
                    }
                }

                let sym_open_count = paper
                    .account
                    .positions
                    .iter()
                    .filter(|p| p.symbol.eq_ignore_ascii_case(symbol))
                    .count();
                let flat_btn = egui::Button::new(
                    RichText::new("FLAT")
                        .size(9.5)
                        .strong()
                        .monospace()
                        .color(if sym_open_count > 0 {
                            theme.text()
                        } else {
                            theme.muted()
                        }),
                )
                .fill(theme.bar_2())
                .stroke(Stroke::new(1.0, theme.line()))
                .corner_radius(CornerRadius::same(2))
                .min_size(egui::vec2(flat_w, 24.0));
                if ui
                    .add_enabled(sym_open_count > 0, flat_btn)
                    .on_hover_text("Close all open paper positions for active symbol")
                    .clicked()
                {
                    action = Some(DomPanelAction::CloseAllForSymbol {
                        symbol: symbol.to_string(),
                        exit_price: mid_px,
                    });
                }
            });
        });

    if let Some(msg) = state.last_status.as_deref() {
        ui.add_space(2.0);
        ui.label(
            RichText::new(msg)
                .size(9.0)
                .monospace()
                .color(theme.accent()),
        );
    }

    // Imbalance bar
    ui.add_space(4.0);
    let bid_ratio = compute_imbalance_pct(book, state.depth_levels);
    let bid_pct = (bid_ratio * 100.0).round() as u32;
    let ask_pct = 100_u32.saturating_sub(bid_pct);
    let bar_w = ui.available_width().max(60.0);
    let (bar_rect, _) = ui.allocate_exact_size(egui::vec2(bar_w, 12.0), Sense::hover());
    let split_x = bar_rect.left() + bar_rect.width() * bid_ratio;
    ui.painter().rect_filled(
        Rect::from_min_max(bar_rect.min, egui::pos2(split_x, bar_rect.bottom())),
        CornerRadius::ZERO,
        theme.up().gamma_multiply(0.32),
    );
    ui.painter().rect_filled(
        Rect::from_min_max(egui::pos2(split_x, bar_rect.top()), bar_rect.max),
        CornerRadius::ZERO,
        theme.down().gamma_multiply(0.32),
    );
    ui.painter().text(
        bar_rect.left_center() + egui::vec2(4.0, 0.0),
        egui::Align2::LEFT_CENTER,
        format!("BID {bid_pct}%"),
        egui::FontId::monospace(8.5),
        theme.up(),
    );
    ui.painter().text(
        bar_rect.right_center() - egui::vec2(4.0, 0.0),
        egui::Align2::RIGHT_CENTER,
        format!("ASK {ask_pct}%"),
        egui::FontId::monospace(8.5),
        theme.down(),
    );

    ui.add_space(3.0);

    // Open positions on active symbol for badges & footer
    let sym_positions: Vec<&crate::views::alpha::paper::PaperPosition> = paper
        .account
        .positions
        .iter()
        .filter(|p| p.symbol.eq_ignore_ascii_case(symbol))
        .collect();
    let poc_px = session_vp.map(|v| v.poc);
    let qty_parsed = parse_pos_f64(&state.quantity_input);
    let sl_pct = state.auto_bracket.then(|| parse_pos_f64(&state.sl_pct_input)).flatten();
    let tp_pct = state.auto_bracket.then(|| parse_pos_f64(&state.tp_pct_input)).flatten();
    let max_lvl = book.max_level_size.max(1e-9);
    let take_n = state.depth_levels.clamp(3, 25);

    // 3-Column Header Strip: BID | PRICE | ASK
    let ladder_w = ui.available_width().max(120.0);
    let col_bid_w = (ladder_w * 0.32).floor();
    let col_price_w = (ladder_w * 0.36).floor();
    let (hdr_rect, _) = ui.allocate_exact_size(egui::vec2(ladder_w, 18.0), Sense::hover());
    ui.painter()
        .rect_filled(hdr_rect, CornerRadius::ZERO, theme.bar_2());
    ui.painter().text(
        egui::pos2(hdr_rect.left() + 5.0, hdr_rect.center().y),
        egui::Align2::LEFT_CENTER,
        "BID",
        egui::FontId::monospace(8.5),
        theme.up(),
    );
    ui.painter().text(
        egui::pos2(hdr_rect.left() + col_bid_w + col_price_w * 0.5, hdr_rect.center().y),
        egui::Align2::CENTER_CENTER,
        "PRICE",
        egui::FontId::monospace(8.5),
        theme.muted(),
    );
    ui.painter().text(
        egui::pos2(hdr_rect.right() - 5.0, hdr_rect.center().y),
        egui::Align2::RIGHT_CENTER,
        "ASK",
        egui::FontId::monospace(8.5),
        theme.down(),
    );
    ui.painter().line_segment(
        [hdr_rect.left_bottom(), hdr_rect.right_bottom()],
        Stroke::new(1.0, theme.line_2()),
    );

    // Scrollable 3-Column Institutional SuperDOM Ladder
    let footer_reserve = if sym_positions.is_empty() { 4.0 } else { 88.0 };
    let ladder_h = (ui.available_height() - footer_reserve).max(150.0);
    egui::ScrollArea::vertical()
        .id_salt(("alpha_dom_ladder", symbol))
        .max_height(ladder_h)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            let row_w = ui.available_width().max(120.0);
            let bid_w = (row_w * 0.32).floor();
            let price_w = (row_w * 0.36).floor();
            let ask_left = bid_w + price_w;
            let ask_w = (row_w - ask_left).max(10.0);

            // Asks: highest at top -> best ask closest to mid
            let asks_desc: Vec<&OrderBookLevelView> =
                book.asks.iter().take(take_n).collect::<Vec<_>>().into_iter().rev().collect();
            for lvl in asks_desc {
                let (rect, resp) = ui.allocate_exact_size(egui::vec2(row_w, 18.0), Sense::click());
                let fill_frac = (lvl.size / max_lvl).clamp(0.0, 1.0) as f32;
                let heat_w = ask_w * fill_frac;
                let heat_rect = Rect::from_min_max(
                    egui::pos2(rect.right() - heat_w, rect.top()),
                    rect.max,
                );
                let base_bg = if resp.hovered() {
                    theme.sel()
                } else if lvl.is_wall {
                    theme.bar_2()
                } else {
                    theme.bg()
                };
                ui.painter().rect_filled(rect, CornerRadius::ZERO, base_bg);
                ui.painter()
                    .rect_filled(heat_rect, CornerRadius::ZERO, theme.down().gamma_multiply(0.28));

                if let Some(tag) = resolve_level_tag(lvl.price, step_est, &sym_positions, poc_px) {
                    let tag_col = if tag == "POC" { theme.warn() } else { theme.accent() };
                    ui.painter().text(
                        egui::pos2(rect.left() + 5.0, rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        format!("[{tag}]"),
                        egui::FontId::monospace(8.5),
                        tag_col,
                    );
                }
                ui.painter().text(
                    egui::pos2(rect.left() + bid_w + price_w * 0.5, rect.center().y),
                    egui::Align2::CENTER_CENTER,
                    format_price(lvl.price),
                    egui::FontId::monospace(9.5),
                    theme.down(),
                );
                ui.painter().text(
                    egui::pos2(rect.right() - 5.0, rect.center().y),
                    egui::Align2::RIGHT_CENTER,
                    format_compact_qty(lvl.size),
                    egui::FontId::monospace(9.5),
                    theme.text_2(),
                );
                let tip = format!("Click Ask to Sell @ {}", format_price(lvl.price));
                if resp.on_hover_text(tip).clicked() {
                    if let Some(qty) = qty_parsed {
                        let (stop_loss, take_profit) =
                            compute_auto_brackets(PositionSide::Sell, lvl.price, sl_pct, tp_pct);
                        action = Some(DomPanelAction::PlaceOrder {
                            symbol: symbol.to_string(),
                            side: PositionSide::Sell,
                            quantity: qty,
                            price: lvl.price,
                            stop_loss,
                            take_profit,
                            label: "DOM ASK".to_string(),
                        });
                    }
                }
            }

            // Mid divider strip
            let (mid_rect, _) = ui.allocate_exact_size(egui::vec2(row_w, 20.0), Sense::hover());
            ui.painter()
                .rect_filled(mid_rect, CornerRadius::ZERO, theme.bar_2());
            ui.painter().line_segment(
                [mid_rect.left_top(), mid_rect.right_top()],
                Stroke::new(1.0, theme.line()),
            );
            ui.painter().line_segment(
                [mid_rect.left_bottom(), mid_rect.right_bottom()],
                Stroke::new(1.0, theme.line()),
            );
            let bps_txt = book
                .spread_bps
                .map(|b| format!(" ({b:.1}bp)"))
                .unwrap_or_default();
            ui.painter().text(
                mid_rect.center(),
                egui::Align2::CENTER_CENTER,
                format!(
                    "MID {} · SPRD {}{bps_txt}",
                    format_price(mid_px),
                    format_spread(book.spread, mid_px)
                ),
                egui::FontId::monospace(9.0),
                theme.text(),
            );

            // Bids: best bid at top -> lower bids below
            for lvl in book.bids.iter().take(take_n) {
                let (rect, resp) = ui.allocate_exact_size(egui::vec2(row_w, 18.0), Sense::click());
                let fill_frac = (lvl.size / max_lvl).clamp(0.0, 1.0) as f32;
                let heat_w = bid_w * fill_frac;
                let heat_rect = Rect::from_min_max(
                    rect.min,
                    egui::pos2(rect.left() + heat_w, rect.bottom()),
                );
                let base_bg = if resp.hovered() {
                    theme.sel()
                } else if lvl.is_wall {
                    theme.bar_2()
                } else {
                    theme.bg()
                };
                ui.painter().rect_filled(rect, CornerRadius::ZERO, base_bg);
                ui.painter()
                    .rect_filled(heat_rect, CornerRadius::ZERO, theme.up().gamma_multiply(0.28));

                ui.painter().text(
                    egui::pos2(rect.left() + 5.0, rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    format_compact_qty(lvl.size),
                    egui::FontId::monospace(9.5),
                    theme.text_2(),
                );
                ui.painter().text(
                    egui::pos2(rect.left() + bid_w + price_w * 0.5, rect.center().y),
                    egui::Align2::CENTER_CENTER,
                    format_price(lvl.price),
                    egui::FontId::monospace(9.5),
                    theme.up(),
                );
                if let Some(tag) = resolve_level_tag(lvl.price, step_est, &sym_positions, poc_px) {
                    let tag_col = if tag == "POC" { theme.warn() } else { theme.accent() };
                    ui.painter().text(
                        egui::pos2(rect.right() - 5.0, rect.center().y),
                        egui::Align2::RIGHT_CENTER,
                        format!("[{tag}]"),
                        egui::FontId::monospace(8.5),
                        tag_col,
                    );
                }
                let tip = format!("Click Bid to Buy @ {}", format_price(lvl.price));
                if resp.on_hover_text(tip).clicked() {
                    if let Some(qty) = qty_parsed {
                        let (stop_loss, take_profit) =
                            compute_auto_brackets(PositionSide::Buy, lvl.price, sl_pct, tp_pct);
                        action = Some(DomPanelAction::PlaceOrder {
                            symbol: symbol.to_string(),
                            side: PositionSide::Buy,
                            quantity: qty,
                            price: lvl.price,
                            stop_loss,
                            take_profit,
                            label: "DOM BID".to_string(),
                        });
                    }
                }
            }
            let _ = ask_w;
        });

    if !sym_positions.is_empty() {
        ui.add_space(4.0);
        Frame::NONE
            .fill(theme.bar_2())
            .stroke(Stroke::new(1.0, theme.line()))
            .corner_radius(CornerRadius::same(2))
            .inner_margin(Margin::symmetric(5, 4))
            .show(ui, |ui| {
                ui.set_max_width(inner_frame_w);
                ui.label(
                    RichText::new(format!("OPEN POSITIONS ({})", sym_positions.len()))
                        .size(9.0)
                        .strong()
                        .monospace()
                        .color(theme.muted()),
                );
                for pos in sym_positions.iter().take(4) {
                    ui.horizontal(|ui| {
                        let side_col = match pos.side {
                            PositionSide::Buy => theme.up(),
                            PositionSide::Sell => theme.down(),
                        };
                        let pnl_col = if pos.unrealized_pnl >= 0.0 {
                            theme.up()
                        } else {
                            theme.down()
                        };
                        ui.label(
                            RichText::new(format!("{} {:.2}", pos.side.label(), pos.size))
                                .size(9.5)
                                .strong()
                                .monospace()
                                .color(side_col),
                        );
                        ui.label(
                            RichText::new(format!("{:+.2}", pos.unrealized_pnl))
                                .size(9.5)
                                .monospace()
                                .color(pnl_col),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.small_button("×").clicked() {
                                action = Some(DomPanelAction::ClosePosition {
                                    position_id: pos.id.clone(),
                                    exit_price: mid_px,
                                });
                            }
                        });
                    });
                }
            });
    }

    action
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::charts::orderflow::VolumeProfileBin;

    #[test]
    fn auto_brackets_and_synthetic_book_imbalance_behave_cleanly() {
        let (sl_b, tp_b) = compute_auto_brackets(PositionSide::Buy, 100.0, Some(2.0), Some(4.0));
        assert!((sl_b.unwrap() - 98.0).abs() < 1e-6);
        assert!((tp_b.unwrap() - 104.0).abs() < 1e-6);

        let (sl_s, tp_s) =
            compute_auto_brackets(PositionSide::Sell, 100.0, Some(1.5), Some(3.0));
        assert!((sl_s.unwrap() - 101.5).abs() < 1e-6);
        assert!((tp_s.unwrap() - 97.0).abs() < 1e-6);

        let (bad_sl, bad_tp) =
            compute_auto_brackets(PositionSide::Buy, 100.0, Some(-1.0), Some(0.0));
        assert!(bad_sl.is_none() && bad_tp.is_none());

        let book = build_synthetic_book("btcusdt_perp", 68_500.0, 8);
        assert_eq!(book.symbol, "BTCUSDT_PERP");
        assert_eq!(book.bids.len(), 8);
        assert_eq!(book.asks.len(), 8);
        assert!(!book.is_live);
        assert!(book.best_ask > book.best_bid);

        let imb = compute_imbalance_pct(&book, 8);
        assert!((0.0..=1.0).contains(&imb));
    }

    #[test]
    fn dom_panel_renders_within_narrow_sidebar_without_horizontal_overflow() {
        let ctx = egui::Context::default();
        let theme = OrcaTheme::default();
        let mut paper = PaperTradingState::default();
        let _ = paper.open_market_order(
            "BTCUSDT_PERP",
            PositionSide::Buy,
            0.25,
            68_495.0,
            Some(67_800.0),
            Some(69_900.0),
        );
        let vp = SessionVolumeProfile {
            poc: 68_510.0,
            vah: 68_800.0,
            val: 68_200.0,
            total_volume: 1000.0,
            bins: vec![VolumeProfileBin {
                price_low: 68_200.0,
                price_high: 68_800.0,
                mid_price: 68_510.0,
                volume: 1000.0,
            }],
        };

        for width in [260.0_f32, 310.0] {
            let mut state = DomLadderState::default();
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 640.0),
                )),
                ..Default::default()
            };
            let out = ctx.run_ui(raw, |ui| {
                egui::Panel::right("dom_test_sidebar")
                    .exact_size(width)
                    .show(ui, |ui| {
                        let _ = render_dom_ladder_panel(
                            ui,
                            &theme,
                            &mut state,
                            "BTCUSDT_PERP",
                            None,
                            Some(68_500.0),
                            &paper,
                            Some(&vp),
                            Some(142.5),
                        );
                    });
            });
            let shape_rights: Vec<f32> = out
                .shapes
                .iter()
                .filter_map(|clipped| {
                    let b = clipped.shape.visual_bounding_rect();
                    b.is_positive().then_some(b.right())
                })
                .collect();
            out.drop_without_applying_deltas();
            for right in shape_rights {
                assert!(
                    right <= width + 2.0,
                    "DOM panel shape overflowed right edge {right} > {width} at width {width}",
                );
            }
        }
    }
}
