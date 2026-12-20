use std::collections::HashMap;

use chrono::{TimeZone, Utc};
use egui::{Frame, Margin, Pos2, Rect};

use super::analytics::{
    compute_correlation_matrix, compute_market_sessions, compute_normalized_returns,
    format_countdown, next_high_impact_event, pearson_return_correlation, MacroSeries,
};
use super::{render_macro_desk_view, MacroDeskInputs, MacroDeskState};
use crate::theme::{OrcaTheme, ThemePreference};
use crate::views::monitor::models::{
    CalendarImpact, FearGreedView, MacroCalendarItem, UsLiquidityView, WatchlistRow,
};

fn build_synthetic_series(returns: &[f64], start_price: f64, step_secs: i64) -> Vec<(i64, f64)> {
    let base_ts = 1_700_000_000_i64;
    let mut price = start_price;
    let mut pts = vec![(base_ts, price)];
    for (i, r) in returns.iter().enumerate() {
        price *= r.exp();
        pts.push((base_ts + (i as i64 + 1) * step_secs, price));
    }
    pts
}

#[test]
fn pearson_correlation_handles_positive_inverse_and_min_overlap() {
    let rets = [
        0.01, -0.02, 0.015, 0.005, -0.01, 0.02, -0.005, 0.012, -0.018, 0.008,
    ];
    let a = build_synthetic_series(&rets, 100.0, 3_600);
    let b_pos = build_synthetic_series(&rets, 250.0, 3_600);
    let neg_rets: Vec<f64> = rets.iter().map(|r| -r).collect();
    let b_neg = build_synthetic_series(&neg_rets, 50.0, 3_600);

    let (r_pos, n_pos) = pearson_return_correlation(&a, &b_pos, 3_600).expect("positive corr");
    assert!((r_pos - 1.0).abs() < 1e-6);
    assert_eq!(n_pos, rets.len());

    let (r_neg, n_neg) = pearson_return_correlation(&a, &b_neg, 3_600).expect("inverse corr");
    assert!((r_neg + 1.0).abs() < 1e-6);
    assert_eq!(n_neg, rets.len());

    let short = build_synthetic_series(&rets[..5], 100.0, 3_600);
    assert!(pearson_return_correlation(&a, &short, 3_600).is_none());
}

#[test]
fn correlation_matrix_is_symmetric_with_unit_diagonal() {
    let s1 = MacroSeries {
        symbol: "BTCUSDT_PERP".into(),
        short_label: "BTC".into(),
        points: build_synthetic_series(
            &[0.02, -0.01, 0.015, 0.005, -0.02, 0.01, 0.008, -0.006, 0.012],
            90_000.0,
            3_600,
        ),
    };
    let s2 = MacroSeries {
        symbol: "XAUUSD".into(),
        short_label: "XAU".into(),
        points: build_synthetic_series(
            &[-0.01, 0.008, -0.004, 0.002, 0.012, -0.005, -0.003, 0.009, -0.007],
            2_650.0,
            3_600,
        ),
    };
    let mat = compute_correlation_matrix(&[s1, s2], 3_600);
    assert_eq!(mat.cells[0][0].map(|(r, _)| r), Some(1.0));
    assert_eq!(mat.cells[1][1].map(|(r, _)| r), Some(1.0));
    let r01 = mat.cells[0][1].expect("r01").0;
    let r10 = mat.cells[1][0].expect("r10").0;
    assert!((r01 - r10).abs() < 1e-9);
    assert!(r01 < -0.5);
}

#[test]
fn normalized_returns_anchors_to_shared_window() {
    let s1 = MacroSeries {
        symbol: "BTCUSDT_PERP".into(),
        short_label: "BTC".into(),
        points: vec![(100, 50.0), (200, 100.0), (300, 110.0), (400, 120.0)],
    };
    let s2 = MacroSeries {
        symbol: "DXY".into(),
        short_label: "DXY".into(),
        points: vec![(200, 100.0), (300, 99.0), (400, 98.0)],
    };
    let norm = compute_normalized_returns(&[s1, s2], 10, 100);
    assert_eq!(norm.len(), 2);
    assert!(!norm[0].stale);
    assert!(!norm[1].stale);
    assert_eq!(norm[0].points[0].0, 200);
    assert!((norm[0].points[0].1 - 0.0).abs() < 1e-6);
    assert!((norm[0].latest_pct - 20.0).abs() < 1e-6);
    assert!((norm[1].latest_pct + 2.0).abs() < 1e-6);
}

#[test]
fn normalized_returns_marks_stale_series_without_stretching_axis() {
    let now = 1_766_000_000_i64;
    let fresh_a = MacroSeries {
        symbol: "BTCUSDT_PERP".into(),
        short_label: "BTC".into(),
        points: vec![(now - 7_200, 100.0), (now - 3_600, 102.0), (now, 105.0)],
    };
    let fresh_b = MacroSeries {
        symbol: "DXY".into(),
        short_label: "DXY".into(),
        points: vec![(now - 7_200, 100.0), (now - 3_600, 99.5), (now, 99.0)],
    };
    let stale_spx = MacroSeries {
        symbol: "US500".into(),
        short_label: "SPX".into(),
        points: vec![
            (now - 20 * 86_400, 6_000.0),
            (now - 20 * 86_400 + 3_600, 5_940.0),
        ],
    };

    let norm = compute_normalized_returns(&[fresh_a, fresh_b, stale_spx], 48, 3_600);
    assert_eq!(norm.len(), 3);
    assert!(!norm[0].stale);
    assert!(!norm[1].stale);
    assert!(norm[2].stale);
    assert!(norm[2].points.is_empty());
    assert_eq!(norm[0].points[0].0, now - 7_200);
}

#[test]
fn market_sessions_handles_overlap_asia_and_weekend() {
    // Tuesday 14:30 UTC -> London + NY overlap
    let overlap = compute_market_sessions(Utc.with_ymd_and_hms(2026, 12, 15, 14, 30, 0).unwrap());
    assert!(!overlap.is_weekend);
    assert!(overlap.overlap_active);
    assert!(overlap.headline.contains("LONDON + NY"));

    // Wednesday 03:00 UTC -> Asia session (Sydney + Tokyo)
    let asia = compute_market_sessions(Utc.with_ymd_and_hms(2026, 12, 16, 3, 0, 0).unwrap());
    assert!(!asia.is_weekend);
    assert!(!asia.overlap_active);
    assert!(asia.headline.contains("ASIA"));

    // Saturday 10:00 UTC -> Weekend
    let wknd = compute_market_sessions(Utc.with_ymd_and_hms(2026, 12, 19, 10, 0, 0).unwrap());
    assert!(wknd.is_weekend);
    assert!(wknd.headline.contains("WEEKEND"));
    assert!(wknd.next_transition_label.contains("SYDNEY OPEN IN"));
}

#[test]
fn next_high_impact_event_picks_nearest_future_and_formats_countdown() {
    let now_ms = 1_700_000_000_000_i64;
    let items = vec![
        MacroCalendarItem {
            id: Some("past".into()),
            title: "Old CPI".into(),
            country: Some("US".into()),
            currency: Some("USD".into()),
            timestamp_ms: Some(now_ms - 60_000),
            time_label: "Past".into(),
            actual: "3.1%".into(),
            forecast: "3.0%".into(),
            previous: "3.0%".into(),
            impact: CalendarImpact::High,
            source: None,
        },
        MacroCalendarItem {
            id: Some("med".into()),
            title: "Housing Starts".into(),
            country: Some("US".into()),
            currency: Some("USD".into()),
            timestamp_ms: Some(now_ms + 300_000),
            time_label: "Soon".into(),
            actual: "-".into(),
            forecast: "1.4M".into(),
            previous: "1.3M".into(),
            impact: CalendarImpact::Medium,
            source: None,
        },
        MacroCalendarItem {
            id: Some("hi".into()),
            title: "FOMC Rate Decision".into(),
            country: Some("US".into()),
            currency: Some("USD".into()),
            timestamp_ms: Some(now_ms + 5_400_000),
            time_label: "Later".into(),
            actual: "-".into(),
            forecast: "4.50%".into(),
            previous: "4.75%".into(),
            impact: CalendarImpact::High,
            source: None,
        },
    ];
    let (ev, delta) = next_high_impact_event(&items, now_ms).expect("high impact event");
    assert_eq!(ev.id.as_deref(), Some("hi"));
    assert_eq!(delta, 5_400);
    assert_eq!(format_countdown(5_400), "T-01h 30m");
    assert_eq!(format_countdown(125), "T-02m 05s");
    assert_eq!(format_countdown(0), "LIVE");
}

#[test]
fn macro_desk_renders_dark_and_light_without_horizontal_overflow() {
    let now_ms = Utc::now().timestamp_millis();
    let calendar = vec![MacroCalendarItem {
        id: Some("ev1".into()),
        title: "US CPI YoY".into(),
        country: Some("US".into()),
        currency: Some("USD".into()),
        timestamp_ms: Some(now_ms + 7_200_000),
        time_label: "15:30 UTC".into(),
        actual: "-".into(),
        forecast: "2.9%".into(),
        previous: "3.0%".into(),
        impact: CalendarImpact::High,
        source: Some("FRED".into()),
    }];
    let liq = UsLiquidityView {
        source: "FRED".into(),
        as_of: "2026-12-18".into(),
        score: Some(62),
        label: Some("Neutral".into()),
        net: Some(5.95),
        trend: Some(0.04),
        fed: Some(6.88),
        tga: Some(0.73),
        rrp: Some(0.20),
    };
    let fg = FearGreedView {
        score: 64.0,
        label: "Greed".into(),
        timestamp_ms: Some(now_ms),
        components: Vec::new(),
    };
    let treasury = WatchlistRow {
        symbol: "US10Y".into(),
        name: "US 10Y Treasury".into(),
        category: "BONDS".into(),
        last: 4.325,
        bid: None,
        ask: None,
        pct_24h: Some(0.45),
        change_basis: Some("24h".into()),
        high_24h: None,
        low_24h: None,
        volume_24h: None,
        spark: Vec::new(),
        source: Some("TradingView".into()),
        received_at_ms: Some(now_ms),
        stale: false,
    };
    let catalog = vec![
        "BTCUSDT_PERP".into(),
        "XAUUSD".into(),
        "FH_SPX500".into(),
        "FH_NAS100".into(),
        "DXY".into(),
        "EURUSD".into(),
    ];
    let ticks = HashMap::new();

    for pref in [ThemePreference::Dark, ThemePreference::Light] {
        let mut theme = OrcaTheme::default();
        theme.set_preference(pref);
        for (vw, vh) in [
            (1440.0_f32, 900.0_f32),
            (1280.0_f32, 800.0_f32),
            (960.0_f32, 720.0_f32),
        ] {
            let mut state = MacroDeskState::default();
            let ctx = egui::Context::default();
            let mut observed_w = 0.0_f32;
            for _ in 0..2 {
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(vw, vh))),
                    ..Default::default()
                };
                ctx.run_ui(input, |ui| {
                    egui::CentralPanel::default()
                        .frame(
                            Frame::NONE
                                .fill(theme.bg())
                                .inner_margin(Margin::symmetric(10, 6)),
                        )
                        .show(ui, |ui| {
                            let _ = render_macro_desk_view(
                                ui,
                                &mut state,
                                MacroDeskInputs {
                                    theme: &theme,
                                    catalog: &catalog,
                                    ticks: &ticks,
                                    calendar: &calendar,
                                    us_liquidity: Some(&liq),
                                    us_liquidity_error: None,
                                    treasury_row: Some(&treasury),
                                    fear_greed: Some(&fg),
                                    fear_greed_error: None,
                                    offline_preview: true,
                                },
                            );
                            observed_w = ui.min_rect().width();
                        });
                })
                .drop_without_applying_deltas();
            }
            let budget = vw - 20.0;
            assert!(
                observed_w <= budget + 0.5,
                "macro desk overflow in {pref:?} at {vw}x{vh}: min_rect={observed_w} budget={budget}"
            );
        }
    }
}
