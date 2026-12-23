use egui::Context;

use super::{render_econ_intelligence_view, EconDeskState};
use crate::theme::{OrcaTheme, ThemePreference};

#[test]
fn econ_refresh_is_not_repeated_on_every_frame() {
    let mut desk = EconDeskState::default();
    let now = std::time::Instant::now();
    assert!(desk.feeds_due(now));
    desk.last_feed_refresh = Some(now);
    assert!(!desk.feeds_due(now));
    let later = now + std::time::Duration::from_secs(901);
    assert!(desk.feeds_due(later));
    desk.offline_mode = true;
    assert!(!desk.feeds_due(later));
}

#[test]
fn econ_failed_refresh_does_not_clear_cached_regions() {
    use orca_core::econ::feeds::{Feed, FeedData, FeedUpdate, RegionalLight};
    let mut desk = EconDeskState::default();
    desk.apply_feed(FeedUpdate {
        feed: Feed::Lights,
        request: 1,
        cached: true,
        at: Some(chrono::Utc::now()),
        error: None,
        data: Some(FeedData::Lights {
            cells: vec![],
            regions: vec![RegionalLight {
                country_iso3: "IDN".into(),
                adm2: "IDN001".into(),
                name: "Bandung".into(),
                period: "2025".into(),
                frequency: "annual".into(),
                mean_radiance: None,
            }],
        }),
    });
    desk.apply_feed(FeedUpdate {
        feed: Feed::Lights,
        request: 1,
        cached: false,
        at: None,
        error: Some("HTTP 503".into()),
        data: None,
    });
    assert_eq!(desk.regions.len(), 1);
    assert!(desk.feed_note(Feed::Lights).contains("503"));
    assert!(desk.nightlights.is_empty());
}

fn inventory(id: &str, week: u64, value: f64) -> super::EnergyRecord {
    super::EnergyRecord {
        record_id: format!("{id}-{week}"),
        series_id: id.into(),
        region: "US".into(),
        category: "inventory".into(),
        unit: "kbbl".into(),
        frequency: super::Frequency::Weekly,
        observation_date: chrono::NaiveDate::from_ymd_opt(2025, 1, 3).unwrap()
            + chrono::Days::new(week * 7),
        value: Some(value),
        source_attribution: "Test fixture".into(),
    }
}

fn snapshot(rows: Vec<super::EnergyRecord>) -> EconDeskState {
    use orca_core::econ::feeds::{Feed, FeedData, FeedUpdate};
    let mut state = EconDeskState::default();
    state.apply_feed(FeedUpdate {
        feed: Feed::Inventory,
        request: 1,
        at: Some(chrono::Utc::now()),
        cached: false,
        error: None,
        data: Some(FeedData::Energy(rows)),
    });
    state
}

fn frame(
    ctx: &Context,
    state: &mut EconDeskState,
    theme: &OrcaTheme,
    width: f32,
    events: Vec<egui::Event>,
) -> Vec<(String, egui::Rect)> {
    let raw = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(width, 900.),
        )),
        events,
        ..Default::default()
    };
    let out = ctx.run_ui(raw, |ui| {
        egui::CentralPanel::default().show(ui, |ui| {
            let _ = render_econ_intelligence_view(ui, theme, state);
        });
    });
    let labels = out
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(t) => Some((t.galley.text().to_owned(), t.visual_bounding_rect())),
            _ => None,
        })
        .collect();
    out.drop_without_applying_deltas();
    labels
}

#[test]
fn econ_overview_includes_later_series_and_latest_week_in_bounds() {
    let mut rows: Vec<_> = (0..14)
        .rev()
        .map(|i| inventory("WCESTUS1", i, 400000. + i as f64 * 1000.))
        .collect();
    rows.push(inventory("WCSSTUS1", 13, 100000.));
    let mut state = snapshot(rows);
    state.seed_test_observations();
    for width in [1280., 960., 820., 390.] {
        let ctx = Context::default();
        let theme = OrcaTheme::default();
        let labels = frame(&ctx, &mut state, &theme, width, vec![]);
        for (label, rect) in &labels {
            assert!(
                rect.left() >= -1. && rect.right() <= width + 1.,
                "{width}: {label} {rect:?}"
            );
        }
        let text = labels
            .iter()
            .map(|(s, _)| s.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        for expected in ["WCSSTUS1", "413.000", "+1.000", "401.000", "407.000"] {
            assert!(
                text.contains(expected),
                "{width}: missing {expected}: {text}"
            );
        }
        if width >= 960. {
            let x = |label: &str| labels.iter().find(|(s, _)| s == label).unwrap().1.left();
            assert!(x("DETAIL SERI") > x("WCSSTUS1") + 300.);
            assert!(text.contains("IDN"));
        } else {
            assert!(text.contains("IDN"));
            let y = |label: &str| labels.iter().find(|(s, _)| s == label).unwrap().1.top();
            assert!(y("DETAIL SERI") > y("IDN"));
        }
    }
}

fn click(
    ctx: &Context,
    state: &mut EconDeskState,
    theme: &OrcaTheme,
    width: f32,
    label: &str,
) -> String {
    let labels = frame(ctx, state, theme, width, vec![]);
    let pos = labels
        .iter()
        .find(|(s, _)| s == label)
        .unwrap_or_else(|| panic!("Missing {label}: {labels:?}"))
        .1
        .center();
    for pressed in [true, false] {
        frame(
            ctx,
            state,
            theme,
            width,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
    }
    frame(ctx, state, theme, width, vec![])
        .into_iter()
        .map(|(s, _)| s)
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn econ_monitor_clicks_switch_history_and_scope_without_losing_selection() {
    use crate::theme::DarkSurface;
    for (pref, surface, width) in [
        (ThemePreference::Dark, DarkSurface::Obsidian, 1280.),
        (ThemePreference::Light, DarkSurface::Obsidian, 960.),
        (ThemePreference::Dark, DarkSurface::PitchBlack, 390.),
    ] {
        let mut theme = OrcaTheme::default();
        theme.set_dark_surface(surface);
        theme.set_preference(pref);
        let ctx = Context::default();
        let mut state = snapshot(vec![
            inventory("WCESTUS1", 0, 400000.),
            inventory("WCESTUS1", 1, 410000.),
            inventory("WCRSTUS1", 1, 500000.),
            inventory("WCSSTUS1", 1, 90000.),
        ]);
        state.seed_test_observations();
        let mut tap = |label| click(&ctx, &mut state, &theme, width, label);
        assert!(tap("TABEL").contains("2025-01-03"));
        assert!(tap("GRAFIK").contains("DELTA 1W"));
        tap("AVG");
        assert!(tap("SPR 18.0%").contains("Cadangan strategis SPR"));
        assert!(tap("Non-SPR 82.0%").contains("Minyak mentah AS, non-SPR"));
        assert!(tap("WCRSTUS1").contains("Minyak mentah AS, total"));
        tap("IDN");
        assert!(state.hidden_countries.contains("USA"));
        assert!(!state.hidden_countries.contains("IDN"));
    }
}

#[test]
fn econ_history_does_not_invent_missing_weeks_or_zero_base_percentages() {
    let mut state = snapshot(vec![
        inventory("WCESTUS1", 0, 0.),
        inventory("WCESTUS1", 1, 3000.),
        inventory("WCESTUS1", 3, 9000.),
        inventory("WCSSTUS1", 2, 1000.),
        inventory("WCRSTUS1", 3, 10000.),
    ]);
    let text = click(
        &Context::default(),
        &mut state,
        &OrcaTheme::default(),
        1280.,
        "TABEL",
    );
    assert!(text.contains("+3.000"));
    assert!(!text.contains("+6.000") && !text.contains("inf%") && !text.contains("SPR 10.0%"));
}

#[test]
fn econ_dashboard_renders_all_sections_in_one_scroll_without_navigation() {
    let mut state = snapshot(
        (0..13)
            .map(|week| inventory("WCESTUS1", week, 400000. + week as f64))
            .collect(),
    );
    state.regions = (0..15)
        .map(|i| orca_core::econ::feeds::RegionalLight {
            country_iso3: "IDN".into(),
            adm2: format!("REGION{i}"),
            name: format!("District {i}"),
            period: "2025".into(),
            frequency: "annual".into(),
            mean_radiance: Some(i as f64),
        })
        .collect();
    state.seed_test_observations();
    for width in [1280., 820., 390.] {
        let ctx = Context::default();
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width, 6500.),
            )),
            ..Default::default()
        };
        let out = ctx.run_ui(raw, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                render_econ_intelligence_view(ui, &OrcaTheme::default(), &mut state);
            });
        });
        let mut text = String::new();
        let shapes = out.shapes.clone();
        out.drop_without_applying_deltas();
        for shape in &shapes {
            if let egui::Shape::Text(t) = &shape.shape {
                let rect = t.visual_bounding_rect();
                assert!(
                    rect.left() >= -1. && rect.right() <= width + 1.,
                    "{width}: {} {rect:?}",
                    t.galley.text()
                );
                text.push_str(t.galley.text());
            }
        }
        for name in [
            "WCESTUS1",
            "REGION14",
            "400012",
            "SMA(3)",
            "STRATEGIC MINERALS",
            "CORPORATE INTELLIGENCE",
            "INDONESIA MARKET PRICES",
            "ANOMALY DETECTION",
            "CONTAGION SIMULATOR",
            "BLACK MARBLE",
            "WORLD BANK PPI",
            "DATA PROVIDERS",
        ] {
            assert!(text.contains(name), "missing {name} at {width}");
        }
    }
}

#[test]
fn econ_wheel_over_native_chart_reaches_last_observation_on_page() {
    let mut state = snapshot(
        (0..13)
            .map(|week| inventory("WCESTUS1", week, 400000. + week as f64))
            .collect(),
    );
    state.seed_test_observations();
    let theme = OrcaTheme::default();
    let ctx = Context::default();
    theme.apply_to_egui(&ctx);
    let pos = egui::pos2(940., 350.);
    let mut labels = frame(
        &ctx,
        &mut state,
        &theme,
        1280.,
        vec![egui::Event::PointerMoved(pos)],
    );
    let last = |labels: &[(String, egui::Rect)]| {
        labels
            .iter()
            .any(|(s, r)| s.contains("400012") && r.bottom() < 900. && r.top() > 0.)
    };
    assert!(!last(&labels));
    for _ in 0..12 {
        labels = frame(
            &ctx,
            &mut state,
            &theme,
            1280.,
            vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0., -240.),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        if last(&labels) {
            break;
        }
    }
    assert!(last(&labels), "bottom EIA row unreachable");
    assert!(labels.iter().any(|(s, r)| s == "SYNC" && r.top() > 0.));
}

#[test]
fn econ_raw_stats_use_elapsed_years_for_sparse_history_and_label_the_basis() {
    let mut state = EconDeskState::default();
    state.seed_test_observations();
    let mut start = state.observations[0].clone();
    start.value = Some(100.);
    let mut end = state.observations[2].clone();
    end.value = Some(121.);
    state.observations = std::sync::Arc::new(vec![start, end]);
    state.transform = super::SeriesTransform::Rebase100;
    let ctx = Context::default();
    let out = ctx.run_ui(egui::RawInput::default(), |ui| {
        super::series_chart::render(ui, &OrcaTheme::default(), &mut state, &mut vec![]);
    });
    let labels = out
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(t) => Some(t.galley.text()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join(" ");
    out.drop_without_applying_deltas();
    assert!(labels.contains("CAGR +10.0%"), "{labels}");
    assert!(labels.contains("RAW"));
    assert!(labels.contains("Raw latest"));
}

#[test]
fn econ_dashboard_renders_cleanly_dark_and_light() {
    for pref in [ThemePreference::Dark, ThemePreference::Light] {
        let mut theme = OrcaTheme::default();
        theme.set_preference(pref);
        for (w, h) in [(1440.0_f32, 900.0_f32), (960.0_f32, 680.0_f32)] {
            let mut state = EconDeskState::default();
            state.seed_test_observations();
            for offline in [true, false] {
                state.offline_mode = offline;
                let ctx = Context::default();
                let mut raw = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(w, h),
                    )),
                    ..Default::default()
                };
                let _ = &mut raw;
                let out = ctx.run_ui(raw, |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        let _ = render_econ_intelligence_view(ui, &theme, &mut state);
                    });
                });
                let mut textures = out.textures_delta;
                textures.clear();
                assert!(
                    !out.shapes.is_empty(),
                    "empty frame for {pref:?}, offline={offline}"
                );
            }
        }
    }
}
