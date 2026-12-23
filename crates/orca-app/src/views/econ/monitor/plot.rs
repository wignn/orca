use egui::{pos2, vec2, Align2, Color32, FontId, Painter, Rect, Sense, Stroke, Ui};

use super::{amber, mono, OrcaTheme, Series};

pub(super) fn delta(s: &Series, i: usize) -> String {
    match s.change(i) {
        Some((v, Some(p))) => format!("{v:+.3}  {p:+.2}%"),
        Some((v, None)) => format!("{v:+.3}"),
        None => "N/A".into(),
    }
}

fn x(s: &Series, r: Rect, i: usize) -> f32 {
    let start = s.points[0].0;
    let days = (s.latest().0 - start).num_days();
    if days == 0 {
        return r.center().x;
    }
    r.left() + r.width() * (s.points[i].0 - start).num_days() as f32 / days as f32
}

fn line(p: &Painter, s: &Series, r: Rect, ink: Color32, small: bool) {
    let mut prev = None;
    for (i, &(_, v)) in s.points.iter().enumerate() {
        let point = pos2(x(s, r, i), r.bottom() - r.height() * s.position(v));
        if let Some(start) = prev {
            if s.change(i).is_some() {
                p.line_segment(
                    [start, point],
                    Stroke::new(if small { 1.3 } else { 2. }, ink),
                );
            }
        }
        let last = i + 1 == s.points.len();
        if last || !small || s.change(i).is_none() {
            p.circle_filled(
                point,
                if small {
                    1.8
                } else if last {
                    4.
                } else {
                    2.5
                },
                ink,
            );
        }
        prev = Some(point);
    }
}

fn cell(p: &Painter, rect: Rect, align: Align2, text: &str, ink: Color32, size: f32) {
    let at = align.pos_in_rect(&rect);
    p.with_clip_rect(p.clip_rect().intersect(rect)).text(
        at,
        align,
        text,
        FontId::monospace(size),
        ink,
    );
}

fn columns(r: Rect) -> [Rect; 5] {
    let stops = if r.width() >= 440. {
        [0., 0.25, 0.43, 0.62, 0.80, 1.]
    } else {
        [0., 0.31, 0.56, 0.81, 1., 1.]
    };
    std::array::from_fn(|i| {
        Rect::from_min_max(
            pos2(r.left() + stops[i] * r.width(), r.top()),
            pos2(r.left() + stops[i + 1] * r.width(), r.bottom()),
        )
    })
}

pub(super) fn ledger_header(ui: &mut Ui, t: &OrcaTheme) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 18.), Sense::hover());
    let cols = columns(r.shrink2(vec2(4., 0.)));
    for (i, label) in ["SERI", "TERAKHIR", "DELTA", "TREN", "RENTANG"]
        .iter()
        .enumerate()
    {
        let align = match i {
            0 => Align2::LEFT_CENTER,
            1 | 2 => Align2::RIGHT_CENTER,
            _ => Align2::CENTER_CENTER,
        };
        if cols[i].width() > 0. {
            cell(ui.painter(), cols[i], align, label, t.text_2(), 10.);
        }
    }
}

pub(super) fn row(ui: &mut Ui, t: &OrcaTheme, s: &Series, active: bool) -> bool {
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 44.), Sense::click());
    let p = ui.painter();
    p.rect_filled(
        r,
        0.,
        if active {
            t.warn_bg()
        } else if response.hovered() {
            t.sel()
        } else {
            t.bar_2()
        },
    );
    if response.has_focus() {
        p.rect_stroke(r, 0., Stroke::new(1., t.warn()), egui::StrokeKind::Inside);
    }
    let [id, value, change, spark, range] = columns(r.shrink2(vec2(4., 0.)));
    let top = |r: Rect| Rect::from_min_max(r.min, r.right_center());
    let bottom = |r: Rect| Rect::from_min_max(r.left_center(), r.max);
    let color = if active { t.warn() } else { t.text() };
    cell(p, top(id), Align2::LEFT_CENTER, &s.key.id, color, 11.5);
    let cadence = if s.weekly {
        "1W"
    } else {
        s.key.frequency.as_str()
    };
    cell(
        p,
        bottom(id),
        Align2::LEFT_CENTER,
        &format!("{} · {cadence}", s.key.region),
        t.text_2(),
        10.,
    );
    cell(
        p,
        top(value),
        Align2::RIGHT_CENTER,
        &format!("{:.3}", s.latest().1),
        t.text(),
        11.5,
    );
    cell(
        p,
        bottom(value),
        Align2::RIGHT_CENTER,
        &s.key.unit,
        t.text_2(),
        10.,
    );
    let i = s.points.len() - 1;
    if let Some((v, pct)) = s.change(i) {
        cell(
            p,
            top(change),
            Align2::RIGHT_CENTER,
            &format!("{v:+.3}"),
            t.text(),
            11.,
        );
        if let Some(pct) = pct {
            cell(
                p,
                bottom(change),
                Align2::RIGHT_CENTER,
                &format!("{pct:+.2}%"),
                t.text_2(),
                10.,
            );
        }
    } else {
        cell(p, change, Align2::RIGHT_CENTER, "N/A", t.text_2(), 10.);
    }
    line(
        p,
        s,
        spark.shrink2(vec2(9., 10.)),
        if active { amber(t) } else { t.text_2() },
        true,
    );
    if range.width() > 0. {
        let track = top(range).shrink2(vec2(7., 0.));
        let fraction = s.position(s.latest().1);
        p.line_segment(
            [track.left_center(), track.right_center()],
            Stroke::new(2., t.muted()),
        );
        p.circle_filled(
            pos2(track.left() + fraction * track.width(), track.center().y),
            3.5,
            color,
        );
        cell(
            p,
            bottom(range),
            Align2::CENTER_CENTER,
            &format!("{:.0}%", fraction * 100.),
            t.text_2(),
            10.,
        );
    }
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(format!(
            "{} · {:?} · {}\n{}  {:.3} {}\n{}   {:.3} .. {:.3}",
            s.name(),
            s.key.feed,
            s.key.region,
            s.latest().0,
            s.latest().1,
            s.key.unit,
            delta(s, i),
            s.low,
            s.high
        ))
        .clicked()
}

pub(super) fn statistics(ui: &mut Ui, t: &OrcaTheme, s: &Series) {
    let last = s.latest().1;
    let first = s.points[0].1;
    let change = if s.points.len() > 1 {
        format!("{:+.3}", last - first)
    } else {
        "N/A".into()
    };
    for row in [
        [
            ("TERTINGGI", format!("{:.3}", s.high)),
            ("TERENDAH", format!("{:.3}", s.low)),
            ("RATA-RATA", format!("{:.3}", s.mean)),
        ],
        [
            ("POSISI", format!("{:.1}%", s.position(last) * 100.)),
            ("AWAL", format!("{first:.3}")),
            ("PERUBAHAN", change),
        ],
    ] {
        ui.columns(3, |cols| {
            for (col, (name, v)) in cols.iter_mut().zip(row) {
                col.label(mono(name, 10., t.text_2()));
                col.add(egui::Label::new(mono(&v, 12., t.text())).truncate())
                    .on_hover_text(v);
            }
        });
    }
}

pub(super) fn table(ui: &mut Ui, t: &OrcaTheme, s: &Series) {
    ui.label(mono("TANGGAL      NILAI       DELTA", 10., t.text_2()));
    for (i, &(date, value)) in s.points.iter().enumerate().rev() {
        ui.label(mono(
            format!("{date}  {value:>10.3}   {}", delta(s, i)),
            11.,
            t.text(),
        ));
    }
}

use egui_charts::{
    config::{ChartConfig, NavigationButtons},
    model::{Bar, ChartType, LineStyle, PriceLine, Timeframe},
    widget::SeriesId,
    Chart, ChartBuilder,
};

#[derive(Default)]
pub(super) struct LevelChart {
    widget: Option<Box<Chart>>,
    key: Option<super::Key>,
    points: Vec<(chrono::NaiveDate, f64)>,
    surface: Color32,
    average: bool,
}

impl std::fmt::Debug for LevelChart {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LevelChart")
            .field("key", &self.key)
            .finish_non_exhaustive()
    }
}

impl LevelChart {
    fn build(t: &OrcaTheme, s: &Series) -> Chart {
        let theme = crate::charts::to_egui_charts_theme(t);
        let mut cfg = ChartConfig::default().with_theme(&theme);
        cfg.show_volume = false;
        cfg.show_ohlc_info = false;
        cfg.show_ohlc_change = false;
        cfg.show_ohlc_change_percent = false;
        cfg.show_quote_boxes = false;
        cfg.show_countdown = false;
        cfg.show_watermark = false;
        cfg.show_market_status = false;
        cfg.show_plus_button = false;
        cfg.show_scale_mode_buttons = false;
        cfg.show_realtime_btn = false;
        cfg.show_symbol_labels = false;
        cfg.show_currency = false;
        cfg.navigation_buttons = NavigationButtons::Never;
        cfg.pane_buttons = NavigationButtons::Never;
        cfg.grid_color = t.line_2();
        cfg.right_axis_width = 68.;
        let tf = if s.weekly {
            Timeframe::Week1
        } else {
            match s.key.frequency {
                orca_econ::models::Frequency::Monthly => Timeframe::Month1,
                orca_econ::models::Frequency::Quarterly => {
                    Timeframe::Custom(std::num::NonZeroU64::new(90 * 86400).unwrap())
                }
                orca_econ::models::Frequency::Annual => {
                    Timeframe::Custom(std::num::NonZeroU64::new(365 * 86400).unwrap())
                }
                _ => Timeframe::Day1,
            }
        };
        let mut chart = ChartBuilder::new()
            .with_symbol(&s.key.id)
            .with_timeframe(tf)
            .with_theme(theme)
            .with_chart_type(ChartType::Line)
            .with_visible_candles(s.points.len() + 1)
            .with_config(cfg)
            .build();
        chart.set_settings_buttons_visible(false);
        chart.set_watermark(None);
        chart.drawings_mut().set_locked(true);
        let mut options = chart.chart_options().clone();
        options.handle_scroll.mouse_wheel = false;
        options.handle_scale.mouse_wheel = false;
        options.time_scale.right_offset = 0.5;
        options.time_scale.lock_visible_time_range_on_resize = true;
        chart.set_chart_options(options);
        // Line mode reads only the close. Do not synthesize intra-period ranges or volume.
        chart.set_data(
            SeriesId::MAIN,
            s.points
                .iter()
                .map(|&(date, v)| {
                    Bar::new(date.and_hms_opt(0, 0, 0).unwrap().and_utc(), v, v, v, v, 0.)
                })
                .collect(),
        );
        chart
    }

    pub(super) fn show(&mut self, ui: &mut Ui, t: &OrcaTheme, s: &Series, average: bool) {
        if s.points.len() < 2 {
            ui.label("Satu observasi. Tren membutuhkan dua tanggal berbeda.");
            return;
        }
        let changed = self.key.as_ref() != Some(&s.key)
            || self.points != s.points
            || self.surface != t.panel();
        if changed {
            self.widget = Some(Box::new(Self::build(t, s)));
            self.points.clone_from(&s.points);
            self.key = Some(s.key.clone());
            self.surface = t.panel();
        }
        let chart = self.widget.as_mut().unwrap();
        if changed || self.average != average {
            self.average = average;
            let lines = if average {
                vec![PriceLine::new(s.mean, t.warn())
                    .with_style(LineStyle::Dashed)
                    .with_title("AVG")]
            } else {
                vec![]
            };
            chart.set_price_lines(SeriesId::MAIN, lines);
        }
        if s.weekly
            && s.points
                .windows(2)
                .any(|w| (w[1].0 - w[0].0).num_days() != 7)
        {
            ui.small("Ada pekan tanpa data. Grafik hanya menunjukkan tanggal yang dilaporkan.");
        }
        ui.allocate_ui(vec2(ui.available_width(), 182.), |ui| {
            chart.show(ui);
        });
        chart.drain_events().for_each(drop);
        changes(ui, t, s);
    }
}

fn changes(ui: &mut Ui, t: &OrcaTheme, s: &Series) {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 101.), Sense::hover());
    let p = ui.painter_at(r);
    let plot = Rect::from_min_max(r.min + vec2(10., 12.), r.right_bottom() - vec2(73., 12.));
    let font = FontId::monospace(10.);
    let base = r.top() + 49.;
    let max = (1..s.points.len())
        .filter_map(|i| s.change(i))
        .map(|(v, _)| v.abs())
        .fold(0., f64::max);
    p.text(
        pos2(plot.left(), base - 42.),
        Align2::LEFT_CENTER,
        if s.weekly { "DELTA 1W" } else { "DELTA / OBS" },
        font.clone(),
        t.text_2(),
    );
    p.line_segment(
        [pos2(plot.left(), base), pos2(plot.right(), base)],
        Stroke::new(1., t.muted()),
    );
    p.text(
        pos2(r.right(), base),
        Align2::RIGHT_CENTER,
        "0",
        font.clone(),
        t.text_2(),
    );
    if max > 0. {
        p.text(
            pos2(r.right(), base - 30.),
            Align2::RIGHT_CENTER,
            format!("+{max:.3}"),
            font.clone(),
            t.text_2(),
        );
        p.text(
            pos2(r.right(), base + 30.),
            Align2::RIGHT_CENTER,
            format!("-{max:.3}"),
            font.clone(),
            t.text_2(),
        );
        for i in 1..s.points.len() {
            let Some((v, _)) = s.change(i) else { continue };
            let cx = x(s, plot, i);
            let half = ((cx - x(s, plot, i - 1)) * 0.32).clamp(0.5, 8.);
            let bar = Rect::from_two_pos(
                pos2(cx - half, base),
                pos2(cx + half, base - 30. * (v / max) as f32),
            );
            p.rect_filled(bar, 0., if v > 0. { t.up() } else { t.down() });
        }
    }
    p.text(
        r.left_bottom(),
        Align2::LEFT_BOTTOM,
        s.points[0].0.to_string(),
        font.clone(),
        t.text_2(),
    );
    p.text(
        r.right_bottom(),
        Align2::RIGHT_BOTTOM,
        s.latest().0.to_string(),
        font,
        t.text_2(),
    );
    if let Some(pos) = resp.hover_pos() {
        let i = (0..s.points.len())
            .min_by(|&a, &b| {
                (x(s, plot, a) - pos.x)
                    .abs()
                    .total_cmp(&(x(s, plot, b) - pos.x).abs())
            })
            .unwrap();
        let cx = x(s, plot, i);
        p.line_segment(
            [pos2(cx, plot.top()), pos2(cx, base + 32.)],
            Stroke::new(1., t.text_2()),
        );
        let (date, v) = s.points[i];
        resp.on_hover_text(format!(
            "{date}  {v:.3} {}\nDelta: {}",
            s.key.unit,
            delta(s, i)
        ));
    }
}
