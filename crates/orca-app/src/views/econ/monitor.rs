mod history;
mod plot;

use super::panel::panel;
use egui::{vec2, Align, Button, Color32, Layout, RichText, Stroke, Ui};
use history::{Key, Series};

use super::{EconDeskState, EnergyRecord, Feed};
use crate::theme::{OrcaTheme, ResolvedTheme};

#[derive(Debug, Default)]
pub(super) struct Monitor {
    series: Vec<Series>,
    selected: Option<Key>,
    table: bool,
    average: bool,
    chart: plot::LevelChart,
}

impl Monitor {
    pub(super) fn replace_energy(&mut self, feed: Feed, rows: &[EnergyRecord]) {
        self.series.retain(|s| s.key.feed != feed);
        self.series.extend(history::group(feed, rows));
        self.series.sort_by_key(|s| match s.key.feed {
            Feed::Inventory => 0,
            Feed::Production => 1,
            _ => 2,
        });
        if self
            .selected
            .as_ref()
            .is_some_and(|key| !self.series.iter().any(|s| &s.key == key))
        {
            self.selected = None;
        }
    }
}

fn amber(t: &OrcaTheme) -> Color32 {
    if t.resolved() == ResolvedTheme::Dark {
        Color32::from_rgb(0xcf, 0x8b, 0x30)
    } else {
        t.warn()
    }
}

fn mono(text: impl Into<String>, size: f32, ink: Color32) -> RichText {
    RichText::new(text).monospace().size(size).color(ink)
}

fn toggle(ui: &mut Ui, t: &OrcaTheme, label: &str, active: bool) -> bool {
    let (fg, bg) = if active {
        (t.on_accent(), t.accent())
    } else {
        (t.text_2(), t.bar_2())
    };
    ui.add(
        Button::new(mono(label, 10.5, fg))
            .corner_radius(1)
            .fill(bg)
            .stroke(Stroke::new(1., t.line())),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
    .clicked()
}

pub(super) fn ledger(ui: &mut Ui, t: &OrcaTheme, state: &mut EconDeskState) {
    panel(ui, t, "EIA", "ENERGY & REAL ECONOMY", |ui| {
        if state.monitor.series.is_empty() {
            ui.small(if state.preview || state.offline_mode {
                "Tidak ada seri energi di cache offline."
            } else {
                "Seri energi belum tersedia. Gunakan SYNC saat terhubung."
            });
            for (feed, name) in [
                (Feed::Inventory, "Inventory"),
                (Feed::Production, "Production"),
                (Feed::Prices, "Prices"),
            ] {
                ui.small(format!("{name}: {}", state.feed_note(feed)));
            }
        } else {
            let m = &mut state.monitor;
            plot::ledger_header(ui, t);
            let selected = m.selected.as_ref().unwrap_or(&m.series[0].key).clone();
            super::panel::rows(ui, "series", &m.series, |ui, s| {
                if plot::row(ui, t, s, selected == s.key) {
                    m.selected = Some(s.key.clone());
                }
            });
            if let Some((a, b, total)) = history::composition(&m.series) {
                ui.separator();
                ui.label(mono(
                    format!("Minyak mentah AS  {total:.3} {}", a.key.unit),
                    11.,
                    t.text(),
                ));
                let fraction = a.latest().1 / total;
                let (rect, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 7.), egui::Sense::hover());
                let x = rect.left() + rect.width() * fraction as f32;
                let mut part = rect;
                part.max.x = x;
                ui.painter().rect_filled(part, 0., amber(t));
                part.min.x = (x + 2.).min(rect.right());
                part.max.x = rect.right();
                ui.painter().rect_filled(part, 0., t.muted());
                ui.horizontal_wrapped(|ui| {
                    for (s, name) in [(a, "Non-SPR"), (b, "SPR")] {
                        let label = format!("{name} {:.1}%", 100. * s.latest().1 / total);
                        if toggle(
                            ui,
                            t,
                            &label,
                            m.selected.as_ref().unwrap_or(&m.series[0].key) == &s.key,
                        ) {
                            m.selected = Some(s.key.clone());
                        }
                    }
                });
            }
        }
    });
    panel(ui, t, "WB", "MACRO MATRIX / WORLD BANK", |ui| {
        ui.horizontal_wrapped(|ui| {
            if toggle(ui, t, "INDICATOR", false) {
                state.scroll_to_chart = true;
            }
            ui.label(mono(&state.selected_indicator, 11., t.text_2()));
        });
        for code in &state.selected_countries {
            let obs = state
                .observations
                .iter()
                .filter(|o| {
                    o.indicator_code == state.selected_indicator
                        && o.country_iso3 == *code
                        && o.value.is_some_and(f64::is_finite)
                })
                .max_by_key(|o| o.observation_date);
            ui.horizontal(|ui| {
                let focused =
                    !state.hidden_countries.is_empty() && !state.hidden_countries.contains(code);
                if toggle(ui, t, code, focused) {
                    state.hidden_countries.clear();
                    if !focused {
                        state.hidden_countries.extend(
                            state
                                .selected_countries
                                .iter()
                                .filter(|c| *c != code)
                                .cloned(),
                        );
                    }
                    state.scroll_to_chart = true;
                }
                if let Some(o) = obs {
                    let value = o.value.unwrap();
                    let formatted = match o.unit {
                        orca_econ::models::Unit::Usd if value.abs() >= 1e12 => {
                            format!("{:.2} T USD", value / 1e12)
                        }
                        orca_econ::models::Unit::UsdBillions if value.abs() >= 1000. => {
                            format!("{:.2} T USD", value / 1000.)
                        }
                        _ => format!("{value:.2} {}", o.unit.as_str()),
                    };
                    ui.label(mono(o.observation_date.to_string(), 10., t.text_2()));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add(egui::Label::new(mono(&formatted, 12., t.text())).truncate())
                            .on_hover_text(format!("{formatted}\n{}", o.source_attribution));
                    });
                } else {
                    ui.small("Belum dimuat");
                }
            });
        }
    });
}

pub(super) fn coverage(ui: &mut Ui, t: &OrcaTheme, state: &EconDeskState) {
    panel(ui, t, "DATA", "DATASET & PROVIDER COVERAGE", |ui| {
        ui.small(format!("Katalog: {}", state.feed_note(Feed::Datasets)));
        for ds in &state.datasets {
            ui.horizontal_wrapped(|ui| {
                ui.label(mono(&ds.title, 10.5, t.text()))
                    .on_hover_text(&ds.description);
                ui.small(format!(
                    "v{} · {} observasi",
                    ds.dataset_version, ds.observation_count
                ));
            });
        }
        for (name, feed) in [
            ("Produksi", Feed::Production),
            ("Persediaan", Feed::Inventory),
            ("Harga energi", Feed::Prices),
            ("Mineral", Feed::Minerals),
            ("Pangan", Feed::Food),
            ("Nightlights", Feed::Lights),
            ("Entitas", Feed::Entities),
            ("Relasi", Feed::Relationships),
        ] {
            let text = format!("{name}    {}", state.feed_note(feed));
            ui.add(egui::Label::new(mono(&text, 10., t.text_2())).truncate())
                .on_hover_text(text);
        }
    });
}

pub(super) fn inspector(ui: &mut Ui, t: &OrcaTheme, state: &mut EconDeskState) {
    let series = &state.monitor.series;
    let selected = series
        .iter()
        .find(|s| Some(&s.key) == state.monitor.selected.as_ref())
        .or_else(|| series.first());
    let Some(s) = selected else {
        return;
    };
    let note = state.feed_note(s.key.feed);
    let table = &mut state.monitor.table;
    let average = &mut state.monitor.average;
    let chart = &mut state.monitor.chart;
    panel(ui, t, "CHART", "DETAIL SERI", |ui| {
        ui.horizontal_wrapped(|ui| {
            if toggle(ui, t, "GRAFIK", !*table) {
                *table = false;
            }
            if toggle(ui, t, "TABEL", *table) {
                *table = true;
            }
            if !*table && toggle(ui, t, "AVG", *average) {
                *average ^= true;
            }
        });
        ui.separator();
        ui.label(RichText::new(s.name()).size(15.).color(t.text()).strong());
        let (date, value) = s.latest();
        ui.label(mono(
            format!("{} · {} · {date}", s.key.id, s.key.region),
            10.5,
            t.text_2(),
        ));
        ui.horizontal_wrapped(|ui| {
            ui.label(mono(format!("{value:.3}"), 24., t.text()).strong());
            ui.label(mono(&s.key.unit, 11., t.text_2()));
            ui.label(mono(plot::delta(s, s.points.len() - 1), 11., t.text()));
        });
        ui.small(format!(
            "{} observasi · {} · {}",
            s.points.len(),
            if s.weekly {
                "weekly"
            } else {
                s.key.frequency.as_str()
            },
            note
        ));
        ui.separator();
        plot::statistics(ui, t, s);
        ui.separator();
        if *table {
            plot::table(ui, t, s);
        } else {
            chart.show(ui, t, s, *average);
        }
        ui.small(&s.source);
    });
}
