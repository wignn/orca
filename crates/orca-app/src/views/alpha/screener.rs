use std::cmp::Ordering;

use egui::{CornerRadius, Frame, Margin, RichText, Stroke};

use crate::shell::format_price;
use crate::theme::OrcaTheme;
use crate::views::monitor::{models::WatchlistRow, render_filter_chip};

const SCREENER_CATEGORIES: &[&str] = &[
    "ALL",
    "CRYPTO",
    "FOREX",
    "INDICES",
    "COMMODITIES",
    "EQUITIES",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ScreenerDirection {
    #[default]
    All,
    Gainers,
    Losers,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ScreenerSort {
    #[default]
    PctDesc,
    PctAsc,
    VolumeDesc,
    SymbolAsc,
}

#[derive(Debug, Clone)]
pub struct ScreenerFilter {
    pub category: String,
    pub direction: ScreenerDirection,
    pub query: String,
    pub sort: ScreenerSort,
}

impl Default for ScreenerFilter {
    fn default() -> Self {
        Self {
            category: "ALL".to_string(),
            direction: ScreenerDirection::All,
            query: String::new(),
            sort: ScreenerSort::PctDesc,
        }
    }
}

pub fn filter_screener_rows<'a>(
    rows: &'a [WatchlistRow],
    filter: &ScreenerFilter,
) -> Vec<&'a WatchlistRow> {
    let cat = filter.category.trim().to_ascii_uppercase();
    let query = filter.query.trim().to_ascii_lowercase();

    let mut matched: Vec<&WatchlistRow> = rows
        .iter()
        .filter(|row| {
            if !cat.is_empty() && cat != "ALL" && !row.category.eq_ignore_ascii_case(&cat) {
                return false;
            }
            match filter.direction {
                ScreenerDirection::All => {}
                ScreenerDirection::Gainers => {
                    if !row.pct_24h.is_some_and(|p| p.is_finite() && p > 0.0) {
                        return false;
                    }
                }
                ScreenerDirection::Losers => {
                    if !row.pct_24h.is_some_and(|p| p.is_finite() && p < 0.0) {
                        return false;
                    }
                }
            }
            if !query.is_empty() {
                let sym_match = row.symbol.to_ascii_lowercase().contains(&query);
                let name_match = row.name.to_ascii_lowercase().contains(&query);
                let cat_match = row.category.to_ascii_lowercase().contains(&query);
                if !sym_match && !name_match && !cat_match {
                    return false;
                }
            }
            true
        })
        .collect();

    matched.sort_by(|a, b| match filter.sort {
        ScreenerSort::PctDesc => compare_opt_desc(a.pct_24h, b.pct_24h)
            .then_with(|| a.symbol.cmp(&b.symbol)),
        ScreenerSort::PctAsc => compare_opt_asc(a.pct_24h, b.pct_24h)
            .then_with(|| a.symbol.cmp(&b.symbol)),
        ScreenerSort::VolumeDesc => compare_opt_desc(a.volume_24h, b.volume_24h)
            .then_with(|| a.symbol.cmp(&b.symbol)),
        ScreenerSort::SymbolAsc => a.symbol.cmp(&b.symbol),
    });

    matched
}

fn compare_opt_desc(a: Option<f64>, b: Option<f64>) -> Ordering {
    match (a.filter(|v| v.is_finite()), b.filter(|v| v.is_finite())) {
        (Some(va), Some(vb)) => vb.partial_cmp(&va).unwrap_or(Ordering::Equal),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

fn compare_opt_asc(a: Option<f64>, b: Option<f64>) -> Ordering {
    match (a.filter(|v| v.is_finite()), b.filter(|v| v.is_finite())) {
        (Some(va), Some(vb)) => va.partial_cmp(&vb).unwrap_or(Ordering::Equal),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

fn format_compact_volume(vol: Option<f64>) -> String {
    let Some(v) = vol.filter(|v| v.is_finite() && *v >= 0.0) else {
        return "—".to_string();
    };
    if v >= 1_000_000_000.0 {
        format!("{:.2}B", v / 1_000_000_000.0)
    } else if v >= 1_000_000.0 {
        format!("{:.2}M", v / 1_000_000.0)
    } else if v >= 1_000.0 {
        format!("{:.1}K", v / 1_000.0)
    } else {
        format!("{v:.0}")
    }
}

pub fn render_screener_panel(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    rows: &[WatchlistRow],
    filter: &mut ScreenerFilter,
    active_symbol: &str,
) -> Option<String> {
    let mut picked = None;

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 3.0);
        for &cat in SCREENER_CATEGORIES {
            let active = filter.category.eq_ignore_ascii_case(cat);
            if render_filter_chip(ui, theme, cat, active).clicked() {
                filter.category = cat.to_string();
            }
        }
        ui.separator();
        for (dir, label) in [
            (ScreenerDirection::All, "ALL"),
            (ScreenerDirection::Gainers, "GAINERS"),
            (ScreenerDirection::Losers, "LOSERS"),
        ] {
            if render_filter_chip(ui, theme, label, filter.direction == dir).clicked() {
                filter.direction = dir;
            }
        }
        ui.separator();
        ui.label(RichText::new("FILTER:").size(10.0).color(theme.muted()));
        ui.add_sized(
            [120.0, 20.0],
            egui::TextEdit::singleline(&mut filter.query).hint_text("symbol / name"),
        );
        ui.separator();
        for (sort, label) in [
            (ScreenerSort::PctDesc, "% v"),
            (ScreenerSort::PctAsc, "% ^"),
            (ScreenerSort::VolumeDesc, "VOL"),
            (ScreenerSort::SymbolAsc, "SYM"),
        ] {
            if render_filter_chip(ui, theme, label, filter.sort == sort).clicked() {
                filter.sort = sort;
            }
        }
    });

    ui.add_space(4.0);
    let filtered = filter_screener_rows(rows, filter);

    Frame::NONE
        .fill(theme.bar_2())
        .stroke(Stroke::new(1.0, theme.line()))
        .inner_margin(Margin::symmetric(6, 3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("SCREENER ({} INSTRUMENTS)", filtered.len()))
                        .size(10.0)
                        .strong()
                        .monospace()
                        .color(theme.accent()),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new("Click instrument to focus Alpha chart")
                            .size(9.5)
                            .color(theme.muted()),
                    );
                });
            });
        });

    egui::ScrollArea::vertical()
        .id_salt("alpha_screener_rows")
        .max_height((ui.available_height() - 4.0).max(80.0))
        .show(ui, |ui| {
            if filtered.is_empty() {
                ui.add_space(10.0);
                ui.label(
                    RichText::new("No screener instruments match current filter.")
                        .size(11.0)
                        .color(theme.muted()),
                );
                return;
            }
            for row in filtered.into_iter().take(120) {
                let is_active = row.symbol.eq_ignore_ascii_case(active_symbol);
                let fill = if is_active { theme.sel() } else { theme.panel() };
                let stroke_color = if is_active { theme.accent() } else { theme.line() };
                let resp = Frame::NONE
                    .fill(fill)
                    .stroke(Stroke::new(0.8, stroke_color))
                    .corner_radius(CornerRadius::same(2))
                    .inner_margin(Margin::symmetric(6, 3))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("{:<14}", row.symbol))
                                    .size(10.5)
                                    .strong()
                                    .monospace()
                                    .color(if is_active { theme.accent() } else { theme.text() }),
                            );
                            ui.label(
                                RichText::new(format!("{:<11}", row.category))
                                    .size(10.0)
                                    .monospace()
                                    .color(theme.muted()),
                            );
                            ui.label(
                                RichText::new(&row.name)
                                    .size(10.0)
                                    .color(theme.text_2()),
                            );
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let vol_txt = format_compact_volume(row.volume_24h);
                                ui.label(
                                    RichText::new(format!("VOL {vol_txt}"))
                                        .size(10.0)
                                        .monospace()
                                        .color(theme.muted()),
                                );
                                let (pct_txt, pct_color) = match row.pct_24h.filter(|v| v.is_finite()) {
                                    Some(p) if p > 0.0 => (format!("{p:+.2}%"), theme.up()),
                                    Some(p) if p < 0.0 => (format!("{p:+.2}%"), theme.down()),
                                    Some(p) => (format!("{p:+.2}%"), theme.muted()),
                                    None => ("—".to_string(), theme.muted()),
                                };
                                ui.label(
                                    RichText::new(format!("{pct_txt:>8}"))
                                        .size(10.5)
                                        .strong()
                                        .monospace()
                                        .color(pct_color),
                                );
                                ui.label(
                                    RichText::new(format_price(row.last))
                                        .size(10.5)
                                        .monospace()
                                        .color(theme.text()),
                                );
                            });
                        });
                    })
                    .response
                    .interact(egui::Sense::click());
                if resp.clicked() {
                    picked = Some(row.symbol.clone());
                }
            }
        });

    picked
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(sym: &str, name: &str, cat: &str, last: f64, pct: Option<f64>, vol: Option<f64>) -> WatchlistRow {
        WatchlistRow {
            symbol: sym.to_string(),
            name: name.to_string(),
            category: cat.to_string(),
            last,
            bid: None,
            ask: None,
            pct_24h: pct,
            change_basis: None,
            high_24h: None,
            low_24h: None,
            volume_24h: vol,
            spark: Vec::new(),
            source: None,
            received_at_ms: None,
            stale: false,
        }
    }

    #[test]
    fn screener_filters_by_category_direction_query_and_sorts() {
        let rows = vec![
            row("BTCUSDT_PERP", "Bitcoin Perp", "CRYPTO", 95_000.0, Some(3.2), Some(5_000_000.0)),
            row("ETHUSDT_PERP", "Ethereum Perp", "CRYPTO", 3_200.0, Some(-1.4), Some(2_500_000.0)),
            row("SOLUSDT_PERP", "Solana Perp", "CRYPTO", 180.0, Some(6.8), Some(1_200_000.0)),
            row("XAUUSD", "Gold Spot", "COMMODITIES", 2_650.0, Some(0.9), Some(900_000.0)),
        ];

        let filter = ScreenerFilter {
            category: "CRYPTO".to_string(),
            direction: ScreenerDirection::Gainers,
            query: "perp".to_string(),
            sort: ScreenerSort::PctDesc,
        };
        let filtered = filter_screener_rows(&rows, &filter);
        assert_eq!(filtered.len(), 2);
        assert_eq!(filtered[0].symbol, "SOLUSDT_PERP");
        assert_eq!(filtered[1].symbol, "BTCUSDT_PERP");

        let vol_filter = ScreenerFilter {
            category: "ALL".to_string(),
            direction: ScreenerDirection::All,
            query: String::new(),
            sort: ScreenerSort::VolumeDesc,
        };
        let by_vol = filter_screener_rows(&rows, &vol_filter);
        assert_eq!(by_vol[0].symbol, "BTCUSDT_PERP");
        assert_eq!(by_vol[3].symbol, "XAUUSD");
    }
}
