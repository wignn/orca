use std::collections::HashMap;

use chrono::{Datelike, Timelike, Utc, Weekday};
use egui::{Align, Align2, Color32, CornerRadius, FontId, Layout, Pos2, Rect, RichText, Sense, Stroke};
use orca_core::market_ipc::MarketTick;

use crate::shell::format_price;
use crate::theme::{OrcaTheme, ResolvedTheme};
use crate::views::monitor::{
    logos::{fallback_logo_badge, SymbolLogoCache},
    models::WatchlistRow,
    render_monitor_panel,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HeatmapUniverse {
    #[default]
    UsTech,
    Crypto,
    Forex,
    Indices,
    Idx,
    Feed,
}

impl HeatmapUniverse {
    pub const ALL: [Self; 6] = [
        Self::UsTech,
        Self::Crypto,
        Self::Forex,
        Self::Indices,
        Self::Idx,
        Self::Feed,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::UsTech => "US Tech & S&P",
            Self::Crypto => "Crypto 25",
            Self::Forex => "Forex & Metals",
            Self::Indices => "Global Indices",
            Self::Idx => "Indonesia IDX",
            Self::Feed => "Live Monitor Feed",
        }
    }

    pub fn session_badge(self) -> (&'static str, bool) {
        let now = Utc::now();
        let wd = now.weekday();
        let is_weekend = matches!(wd, Weekday::Sat | Weekday::Sun);
        let hr = now.hour();
        let min = now.minute();
        let mins = hr * 60 + min;

        match self {
            Self::Crypto | Self::Feed => ("24/7 LIVE", true),
            Self::Forex => {
                let open = match wd {
                    Weekday::Sat => false,
                    Weekday::Sun => hr >= 22,
                    Weekday::Fri => hr < 22,
                    _ => true,
                };
                if open { ("24/5 OPEN", true) } else { ("CLOSED", false) }
            }
            Self::UsTech => {
                if !is_weekend && (13 * 60 + 30..=21 * 60).contains(&mins) {
                    ("US OPEN", true)
                } else {
                    ("CLOSED", false)
                }
            }
            Self::Idx => {
                if !is_weekend && (2 * 60..=9 * 60).contains(&mins) {
                    ("IDX OPEN", true)
                } else {
                    ("CLOSED", false)
                }
            }
            Self::Indices => ("GLOBAL", !is_weekend),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct HeatmapItem {
    pub symbol: String,
    pub name: String,
    pub category: String,
    pub value: f64,
    pub price: Option<f64>,
    pub change_pct: Option<f64>,
    pub market_cap: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TreemapNode {
    pub item: HeatmapItem,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeatmapPanelAction {
    SelectSymbol(String),
    OpenFullHeatmap,
}

fn preset_item(
    symbol: &str,
    name: &str,
    category: &str,
    value: f64,
    change_pct: f64,
    price: f64,
    market_cap: Option<f64>,
) -> HeatmapItem {
    HeatmapItem {
        symbol: symbol.to_string(),
        name: name.to_string(),
        category: category.to_string(),
        value,
        price: Some(price),
        change_pct: Some(change_pct),
        market_cap,
    }
}

fn preset_dataset(universe: HeatmapUniverse) -> Vec<HeatmapItem> {
    match universe {
        HeatmapUniverse::UsTech => vec![
            preset_item("NVDA", "NVIDIA Corporation", "stocks_us", 3450.0, 2.85, 142.5, Some(3450.0)),
            preset_item("AAPL", "Apple Inc.", "stocks_us", 3380.0, -0.42, 228.4, Some(3380.0)),
            preset_item("MSFT", "Microsoft Corporation", "stocks_us", 3120.0, 1.15, 425.8, Some(3120.0)),
            preset_item("GOOGL", "Alphabet Inc.", "stocks_us", 2180.0, 1.74, 178.6, Some(2180.0)),
            preset_item("AMZN", "Amazon.com Inc.", "stocks_us", 2140.0, -0.85, 205.2, Some(2140.0)),
            preset_item("META", "Meta Platforms Inc.", "stocks_us", 1450.0, 1.79, 588.5, Some(1450.0)),
            preset_item("TSLA", "Tesla Inc.", "stocks_us", 1120.0, 6.85, 345.2, Some(1120.0)),
            preset_item("BRKB", "Berkshire Hathaway", "stocks_us", 980.0, 0.25, 465.0, Some(980.0)),
            preset_item("TSM", "TSMC ADR", "stocks_us", 920.0, 3.65, 188.0, Some(920.0)),
            preset_item("AVGO", "Broadcom Inc.", "stocks_us", 780.0, 4.12, 168.0, Some(780.0)),
            preset_item("LLY", "Eli Lilly", "stocks_us", 720.0, -1.65, 815.0, Some(720.0)),
            preset_item("WMT", "Walmart Inc.", "stocks_us", 690.0, 0.85, 92.4, Some(690.0)),
            preset_item("JPM", "JPMorgan Chase", "stocks_us", 680.0, 0.95, 242.0, Some(680.0)),
            preset_item("V", "Visa Inc.", "stocks_us", 580.0, 0.45, 312.0, Some(580.0)),
            preset_item("UNH", "UnitedHealth", "stocks_us", 540.0, -1.10, 588.0, Some(540.0)),
            preset_item("MA", "Mastercard", "stocks_us", 490.0, 0.38, 524.0, Some(490.0)),
            preset_item("XOM", "Exxon Mobil", "stocks_us", 480.0, -0.62, 118.2, Some(480.0)),
            preset_item("COST", "Costco", "stocks_us", 420.0, 1.20, 965.0, Some(420.0)),
            preset_item("NFLX", "Netflix Inc.", "stocks_us", 390.0, 3.37, 890.0, Some(390.0)),
            preset_item("ORCL", "Oracle Corp.", "stocks_us", 360.0, 2.55, 188.0, Some(360.0)),
            preset_item("AMD", "AMD", "stocks_us", 230.0, 2.36, 138.5, Some(230.0)),
            preset_item("PLTR", "Palantir", "stocks_us", 155.0, 1.27, 68.5, Some(155.0)),
        ],
        HeatmapUniverse::Crypto => vec![
            preset_item("BTCUSDT", "Bitcoin", "crypto", 1820.0, 4.82, 92450.0, Some(1820.0)),
            preset_item("ETHUSDT", "Ethereum", "crypto", 410.0, 3.15, 3420.0, Some(410.0)),
            preset_item("SOLUSDT", "Solana", "crypto", 115.0, 7.64, 245.0, Some(115.0)),
            preset_item("BNBUSDT", "Binance Coin", "crypto", 96.0, 2.18, 655.0, Some(96.0)),
            preset_item("XRPUSDT", "Ripple", "crypto", 84.0, -1.45, 1.48, Some(84.0)),
            preset_item("DOGEUSDT", "Dogecoin", "crypto", 58.0, 5.92, 0.395, Some(58.0)),
            preset_item("ADAUSDT", "Cardano", "crypto", 36.0, -2.31, 1.02, Some(36.0)),
            preset_item("AVAXUSDT", "Avalanche", "crypto", 24.0, 4.12, 44.5, Some(24.0)),
            preset_item("SUIUSDT", "Sui", "crypto", 21.0, 12.8, 3.85, Some(21.0)),
            preset_item("LINKUSDT", "Chainlink", "crypto", 18.0, 3.40, 22.4, Some(18.0)),
            preset_item("DOTUSDT", "Polkadot", "crypto", 15.0, -0.85, 9.65, Some(15.0)),
            preset_item("NEARUSDT", "Near Protocol", "crypto", 14.0, 6.45, 7.42, Some(14.0)),
            preset_item("APTUSDT", "Aptos", "crypto", 12.0, 1.95, 14.8, Some(12.0)),
            preset_item("PEPEUSDT", "Pepe", "crypto", 11.0, 8.50, 0.000021, Some(11.0)),
            preset_item("TAOUSDT", "Bittensor", "crypto", 9.2, 4.60, 585.0, Some(9.2)),
            preset_item("ARBUSDT", "Arbitrum", "crypto", 7.8, -1.20, 1.15, Some(7.8)),
        ],
        HeatmapUniverse::Forex => vec![
            preset_item("EURUSD", "Euro / US Dollar", "forex", 480.0, -0.32, 1.0542, None),
            preset_item("USDJPY", "US Dollar / Yen", "forex", 390.0, 0.45, 154.28, None),
            preset_item("GBPUSD", "British Pound / USD", "forex", 310.0, -0.18, 1.2685, None),
            preset_item("AUDUSD", "Aussie Dollar / USD", "forex", 240.0, -0.65, 0.6515, None),
            preset_item("USDCAD", "US Dollar / CAD", "forex", 210.0, 0.22, 1.4012, None),
            preset_item("XAUUSD", "Gold / US Dollar", "metals", 210.0, 0.84, 2748.5, None),
            preset_item("USDCHF", "US Dollar / CHF", "forex", 170.0, 0.15, 0.8845, None),
            preset_item("XBRUSD", "Brent Crude", "metals", 160.0, -1.24, 74.2, None),
            preset_item("XTIUSD", "WTI Crude", "metals", 150.0, -1.45, 70.15, None),
            preset_item("NZDUSD", "Kiwi / USD", "forex", 140.0, -0.48, 0.5892, None),
            preset_item("XAGUSD", "Silver / USD", "metals", 95.0, 1.95, 32.18, None),
            preset_item("NAT.GAS", "Natural Gas", "metals", 85.0, 3.42, 2.85, None),
            preset_item("COPPER", "High Grade Copper", "metals", 75.0, 0.62, 4.18, None),
        ],
        HeatmapUniverse::Indices => vec![
            preset_item("SPX", "S&P 500 Index", "indices", 1450.0, 0.72, 5890.25, Some(1450.0)),
            preset_item("NDX", "Nasdaq 100", "indices", 1350.0, 1.12, 20650.8, Some(1350.0)),
            preset_item("DJI", "Dow Jones 30", "indices", 980.0, 0.45, 43820.5, Some(980.0)),
            preset_item("SSEC", "Shanghai Comp", "indices", 920.0, 1.42, 3690.48, Some(920.0)),
            preset_item("N225", "Nikkei 225", "indices", 850.0, 0.95, 62692.9, Some(850.0)),
            preset_item("HSI", "Hang Seng", "indices", 760.0, 2.15, 23093.4, Some(760.0)),
            preset_item("FH_NAS100", "US Tech 100", "indices", 740.0, 1.15, 20650.0, Some(740.0)),
            preset_item("DE30", "DAX 40", "indices", 520.0, 0.35, 25143.7, Some(520.0)),
            preset_item("FTSE", "FTSE 100", "indices", 440.0, -0.15, 8240.5, Some(440.0)),
            preset_item("KOSPI", "KOSPI Composite", "indices", 410.0, 0.65, 2580.4, Some(410.0)),
            preset_item("IHSG", "IHSG IDX", "indices", 340.0, -0.42, 7280.5, Some(340.0)),
            preset_item("VIX", "CBOE VIX", "indices", 250.0, -3.20, 15.4, Some(250.0)),
        ],
        HeatmapUniverse::Idx => vec![
            preset_item("BBCA", "Bank Central Asia", "stocks_idx", 1250.0, -2.33, 9800.0, Some(1250.0)),
            preset_item("BBRI", "Bank Rakyat Indonesia", "stocks_idx", 790.0, -1.95, 4550.0, Some(790.0)),
            preset_item("BMRI", "Bank Mandiri", "stocks_idx", 680.0, -1.28, 6350.0, Some(680.0)),
            preset_item("BYAN", "Bayan Resources", "stocks_idx", 650.0, 0.85, 16900.0, Some(650.0)),
            preset_item("AMMN", "Amman Mineral", "stocks_idx", 610.0, 1.80, 8900.0, Some(610.0)),
            preset_item("BREN", "Barito Renewables", "stocks_idx", 580.0, -3.67, 6800.0, Some(580.0)),
            preset_item("TLKM", "Telkom Indonesia", "stocks_idx", 390.0, -2.03, 2980.0, Some(390.0)),
            preset_item("ASII", "Astra International", "stocks_idx", 235.0, -0.67, 4850.0, Some(235.0)),
            preset_item("BBNI", "Bank BNI", "stocks_idx", 220.0, -1.49, 5100.0, Some(220.0)),
            preset_item("TPIA", "Chandra Asri", "stocks_idx", 205.0, 2.04, 7900.0, Some(205.0)),
            preset_item("ICBP", "Indofood CBP", "stocks_idx", 138.0, 0.47, 11200.0, Some(138.0)),
            preset_item("GOTO", "GoTo Gojek", "stocks_idx", 85.0, -1.21, 68.0, Some(85.0)),
            preset_item("BRIS", "Bank Syariah", "stocks_idx", 72.0, 2.50, 2650.0, Some(72.0)),
            preset_item("ADRO", "Adaro Energy", "stocks_idx", 55.0, -0.80, 3450.0, Some(55.0)),
        ],
        HeatmapUniverse::Feed => Vec::new(),
    }
}

fn find_live_tick<'a>(ticks: &'a HashMap<String, MarketTick>, sym: &str) -> Option<&'a MarketTick> {
    ticks
        .get(sym)
        .or_else(|| ticks.get(&format!("{sym}_PERP")))
        .or_else(|| ticks.get(&format!("{sym}_SPOT")))
        .or_else(|| {
            ticks
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(sym))
                .map(|(_, v)| v)
        })
}

fn build_universe_items(
    universe: HeatmapUniverse,
    watchlist_rows: &[WatchlistRow],
    ticks: &HashMap<String, MarketTick>,
) -> Vec<HeatmapItem> {
    let mut items = if universe == HeatmapUniverse::Feed {
        watchlist_rows
            .iter()
            .filter(|r| r.last.is_finite() && r.last > 0.0)
            .map(|r| HeatmapItem {
                symbol: r.symbol.clone(),
                name: r.name.clone(),
                category: r.category.clone(),
                value: r
                    .volume_24h
                    .filter(|v| v.is_finite() && *v > 0.0)
                    .map(|v| (v / 1e6).max(1.0))
                    .unwrap_or(10.0),
                price: Some(r.last),
                change_pct: r.pct_24h,
                market_cap: None,
            })
            .collect()
    } else {
        preset_dataset(universe)
    };

    for item in &mut items {
        let mon_row = watchlist_rows.iter().find(|r| {
            r.symbol.eq_ignore_ascii_case(&item.symbol)
                || r.symbol.eq_ignore_ascii_case(&format!("{}_PERP", item.symbol))
                || r.symbol.eq_ignore_ascii_case(&format!("{}_SPOT", item.symbol))
        });
        if let Some(tick) = find_live_tick(ticks, &item.symbol) {
            if tick.p.is_finite() && tick.p > 0.0 {
                item.price = Some(tick.p);
            }
            if let Some(chg) = tick.chg24.filter(|c| c.is_finite()) {
                item.change_pct = Some(chg);
            } else if let Some(chg) = mon_row.and_then(|r| r.pct_24h).filter(|c| c.is_finite()) {
                item.change_pct = Some(chg);
            }
        } else if let Some(row) = mon_row {
            if row.last.is_finite() && row.last > 0.0 {
                item.price = Some(row.last);
            }
            if let Some(chg) = row.pct_24h.filter(|c| c.is_finite()) {
                item.change_pct = Some(chg);
            }
        }
    }

    items.sort_by(|a, b| {
        let cap_a = a.market_cap.unwrap_or(a.value);
        let cap_b = b.market_cap.unwrap_or(b.value);
        cap_b
            .partial_cmp(&cap_a)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.symbol.cmp(&b.symbol))
    });
    items
}

pub fn compute_squarified_treemap(
    items: &[HeatmapItem],
    width: f32,
    height: f32,
) -> Vec<TreemapNode> {
    if items.is_empty() || width <= 0.0 || height <= 0.0 {
        return Vec::new();
    }

    let mut scaled: Vec<(HeatmapItem, f64)> = items
        .iter()
        .filter(|it| it.value.is_finite() && it.value > 0.0)
        .take(30)
        .cloned()
        .map(|it| {
            let damped = (it.market_cap.unwrap_or(it.value).max(1.0)).powf(0.62) * 10.0;
            (it, damped)
        })
        .collect();
    if scaled.is_empty() {
        return Vec::new();
    }
    scaled.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));

    let total_val: f64 = scaled.iter().map(|(_, v)| *v).sum();
    let total_area = (width as f64) * (height as f64);
    let areas: Vec<(HeatmapItem, f64)> = scaled
        .into_iter()
        .map(|(it, v)| (it, (v / total_val.max(1e-9)) * total_area))
        .collect();

    #[derive(Clone, Copy)]
    struct WorkRect {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    }

    fn worst_ratio(row: &[(HeatmapItem, f64)], side: f64) -> f64 {
        if row.is_empty() || side <= 0.0 {
            return f64::INFINITY;
        }
        let s: f64 = row.iter().map(|(_, a)| *a).sum();
        if s <= 0.0 {
            return f64::INFINITY;
        }
        let l_sq = side * side;
        let s_sq = s * s;
        let mut worst = 0.0_f64;
        for (_, a) in row {
            let area = a.max(0.0001);
            let r = ((l_sq * area) / s_sq).max(s_sq / (l_sq * area));
            if r > worst {
                worst = r;
            }
        }
        worst
    }

    fn layout_row(
        row: &[(HeatmapItem, f64)],
        rect: WorkRect,
        out: &mut Vec<TreemapNode>,
    ) -> WorkRect {
        if row.is_empty() {
            return rect;
        }
        let is_horizontal = rect.w <= rect.h;
        let s: f64 = row.iter().map(|(_, a)| *a).sum();
        let len = if is_horizontal { rect.w } else { rect.h };
        let thickness = if len > 0.0 { s / len } else { 0.0 };

        if is_horizontal {
            let mut cur_x = rect.x;
            for (i, (item, area)) in row.iter().enumerate() {
                let is_last = i + 1 == row.len();
                let w = if is_last || thickness <= 0.0 {
                    rect.x + rect.w - cur_x
                } else {
                    area / thickness
                };
                out.push(TreemapNode {
                    item: item.clone(),
                    x: cur_x as f32,
                    y: rect.y as f32,
                    width: (w as f32).max(1.0),
                    height: (thickness as f32).max(1.0),
                });
                cur_x += w;
            }
            WorkRect {
                x: rect.x,
                y: rect.y + thickness,
                w: rect.w,
                h: (rect.h - thickness).max(0.0),
            }
        } else {
            let mut cur_y = rect.y;
            for (i, (item, area)) in row.iter().enumerate() {
                let is_last = i + 1 == row.len();
                let h = if is_last || thickness <= 0.0 {
                    rect.y + rect.h - cur_y
                } else {
                    area / thickness
                };
                out.push(TreemapNode {
                    item: item.clone(),
                    x: rect.x as f32,
                    y: cur_y as f32,
                    width: (thickness as f32).max(1.0),
                    height: (h as f32).max(1.0),
                });
                cur_y += h;
            }
            WorkRect {
                x: rect.x + thickness,
                y: rect.y,
                w: (rect.w - thickness).max(0.0),
                h: rect.h,
            }
        }
    }

    let mut nodes = Vec::with_capacity(areas.len());
    let mut remaining = WorkRect {
        x: 0.0,
        y: 0.0,
        w: width as f64,
        h: height as f64,
    };
    let mut current_row: Vec<(HeatmapItem, f64)> = Vec::new();

    for entry in areas {
        let side = remaining.w.min(remaining.h);
        if current_row.is_empty() {
            current_row.push(entry);
        } else {
            let cur_worst = worst_ratio(&current_row, side);
            let mut with_next = current_row.clone();
            with_next.push(entry.clone());
            let next_worst = worst_ratio(&with_next, side);
            if next_worst <= cur_worst {
                current_row = with_next;
            } else {
                remaining = layout_row(&current_row, remaining, &mut nodes);
                current_row = vec![entry];
            }
        }
    }

    if !current_row.is_empty() {
        layout_row(&current_row, remaining, &mut nodes);
    }

    nodes
}

pub fn heatmap_tile_colors(
    change_pct: Option<f64>,
    theme: &OrcaTheme,
) -> (Color32, Color32, Color32) {
    let chg = change_pct.filter(|v| v.is_finite());
    let rgb = |r: u8, g: u8, b: u8| Color32::from_rgb(r, g, b);

    if theme.resolved() == ResolvedTheme::Light {
        let border = rgb(0xf4, 0xf1, 0xea);
        let Some(p) = chg else {
            return (rgb(0xe5, 0xdf, 0xd4), rgb(0x29, 0x25, 0x24), border);
        };
        if p >= 4.0 {
            return (rgb(0x0b, 0x6e, 0x4b), Color32::WHITE, border);
        }
        if p >= 2.0 {
            return (rgb(0x0f, 0x7a, 0x53), Color32::WHITE, border);
        }
        if p >= 1.0 {
            return (rgb(0x16, 0x8a, 0x62), Color32::WHITE, border);
        }
        if p >= 0.3 {
            return (rgb(0x6e, 0xc4, 0xa3), rgb(0x0d, 0x26, 0x1c), border);
        }
        if p > 0.05 {
            return (rgb(0xcb, 0xea, 0xdd), rgb(0x14, 0x38, 0x29), border);
        }
        if p >= -0.05 {
            return (rgb(0xe5, 0xdf, 0xd4), rgb(0x29, 0x25, 0x24), border);
        }
        if p > -0.3 {
            return (rgb(0xf4, 0xd3, 0xd6), rgb(0x4a, 0x12, 0x17), border);
        }
        if p > -1.0 {
            return (rgb(0xe3, 0x94, 0x9c), rgb(0x3d, 0x0c, 0x11), border);
        }
        if p > -2.0 {
            return (rgb(0xc4, 0x2b, 0x38), Color32::WHITE, border);
        }
        if p > -4.0 {
            return (rgb(0xb0, 0x22, 0x2f), Color32::WHITE, border);
        }
        return (rgb(0x99, 0x1b, 0x26), Color32::WHITE, border);
    }

    let Some(p) = chg else {
        return (rgb(0x24, 0x27, 0x31), rgb(0x9b, 0xa1, 0xad), rgb(0x12, 0x14, 0x18));
    };
    if p >= 4.0 {
        (rgb(0x08, 0x99, 0x81), Color32::WHITE, rgb(0x06, 0x4d, 0x40))
    } else if p >= 2.0 {
        (rgb(0x0b, 0x82, 0x6b), Color32::WHITE, rgb(0x06, 0x4d, 0x40))
    } else if p >= 1.0 {
        (rgb(0x0e, 0x6d, 0x58), rgb(0xf0, 0xf3, 0xfa), rgb(0x06, 0x4d, 0x40))
    } else if p >= 0.3 {
        (rgb(0x12, 0x54, 0x45), rgb(0xe0, 0xe3, 0xeb), rgb(0x06, 0x4d, 0x40))
    } else if p > 0.05 {
        (rgb(0x18, 0x3f, 0x36), rgb(0xd1, 0xd4, 0xdc), rgb(0x0e, 0x24, 0x1f))
    } else if p >= -0.05 {
        (rgb(0x2a, 0x2e, 0x39), rgb(0xd1, 0xd4, 0xdc), rgb(0x1e, 0x22, 0x2d))
    } else if p > -0.3 {
        (rgb(0x48, 0x24, 0x28), rgb(0xd1, 0xd4, 0xdc), rgb(0x2a, 0x14, 0x16))
    } else if p > -1.0 {
        (rgb(0x67, 0x24, 0x2a), rgb(0xe0, 0xe3, 0xeb), rgb(0x3b, 0x12, 0x16))
    } else if p > -2.0 {
        (rgb(0x8c, 0x24, 0x2c), rgb(0xf0, 0xf3, 0xfa), rgb(0x4c, 0x12, 0x16))
    } else if p > -4.0 {
        (rgb(0xb2, 0x28, 0x30), Color32::WHITE, rgb(0x60, 0x12, 0x17))
    } else {
        (rgb(0xf2, 0x36, 0x45), Color32::WHITE, rgb(0x70, 0x15, 0x1a))
    }
}

#[allow(clippy::too_many_arguments)]
pub fn render_market_map_panel(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    universe: &mut HeatmapUniverse,
    watchlist_rows: &[WatchlistRow],
    ticks: &HashMap<String, MarketTick>,
    active_symbol: &str,
    logos: &mut SymbolLogoCache,
    width: f32,
    height: f32,
) -> (Option<HeatmapPanelAction>, Vec<String>) {
    let (session_txt, session_open) = universe.session_badge();
    let mut bundle = (universe, logos, Vec::<String>::new());

    let (hdr_action, body_action) = render_monitor_panel(
        ui,
        theme,
        width,
        height,
        "IMAP",
        false,
        false,
        24.0,
        &mut bundle,
        |ui, (universe, _, _)| {
            let mut act = None;
            ui.label(
                RichText::new("GLOBAL MARKET MAP")
                    .size(11.0)
                    .strong()
                    .color(theme.text_2()),
            );
            let badge_color = if session_open {
                theme.up()
            } else {
                theme.muted()
            };
            ui.label(
                RichText::new(session_txt)
                    .size(9.0)
                    .strong()
                    .monospace()
                    .color(badge_color),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let heat_btn = egui::Button::new(
                    RichText::new("HEAT ^")
                        .size(9.5)
                        .strong()
                        .monospace()
                        .color(theme.muted()),
                )
                .fill(theme.bg())
                .stroke(Stroke::new(1.0, theme.line()))
                .corner_radius(CornerRadius::same(2));
                if ui.add(heat_btn).clicked() {
                    act = Some(HeatmapPanelAction::OpenFullHeatmap);
                }

                egui::ComboBox::from_id_salt("f1_imap_universe_combo")
                    .selected_text(
                        RichText::new(universe.label())
                            .size(10.0)
                            .monospace()
                            .color(theme.accent()),
                    )
                    .width(108.0)
                    .show_ui(ui, |ui| {
                        for opt in HeatmapUniverse::ALL {
                            ui.selectable_value(*universe, opt, opt.label());
                        }
                    });
            });
            act
        },
        |ui, (universe, logos, missing_logos), body_h| {
            let mut picked = None;
            let body_w = ui.available_width().max(80.0);
            let (rect, response) =
                ui.allocate_exact_size(egui::vec2(body_w, body_h), Sense::click());
            let items = build_universe_items(**universe, watchlist_rows, ticks);
            let nodes = compute_squarified_treemap(&items, rect.width(), rect.height());

            if nodes.is_empty() {
                ui.painter().text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    "No market items available for this universe",
                    FontId::monospace(10.5),
                    theme.muted(),
                );
                return None;
            }

            let painter = ui.painter_at(rect);
            let pointer_pos = response.hover_pos();
            let clicked = response.clicked();
            let mut hovered_tip: Option<String> = None;
            let mut visible_logo_symbols: Vec<String> = Vec::new();

            for node in &nodes {
                let tile_rect = Rect::from_min_size(
                    Pos2::new(rect.left() + node.x, rect.top() + node.y),
                    egui::vec2(node.width, node.height),
                )
                .intersect(rect);
                if tile_rect.width() <= 1.0 || tile_rect.height() <= 1.0 {
                    continue;
                }

                let (bg, fg, border) = heatmap_tile_colors(node.item.change_pct, theme);
                let is_selected = node.item.symbol.eq_ignore_ascii_case(active_symbol);
                let tile_painter = painter.with_clip_rect(tile_rect);
                tile_painter.rect_filled(tile_rect, CornerRadius::ZERO, bg);
                tile_painter.rect_stroke(
                    tile_rect,
                    CornerRadius::ZERO,
                    Stroke::new(
                        if is_selected { 2.0 } else { 1.0 },
                        if is_selected { theme.accent() } else { border },
                    ),
                    egui::StrokeKind::Inside,
                );

                let min_dim = tile_rect.width().min(tile_rect.height());
                let (sym_sz, pct_sz) = if min_dim >= 85.0 {
                    (12.0, 10.0)
                } else if min_dim >= 55.0 {
                    (10.5, 9.0)
                } else if min_dim >= 38.0 {
                    (9.5, 8.5)
                } else {
                    (8.0, 7.5)
                };

                let disp_sym = if tile_rect.width() < 56.0 {
                    node.item
                        .symbol
                        .strip_suffix("USDT")
                        .unwrap_or(&node.item.symbol)
                } else {
                    node.item.symbol.as_str()
                };

                let show_logo = min_dim >= 44.0 && tile_rect.height() >= 48.0;
                let logo_size = (min_dim * 0.22).floor().clamp(14.0, 22.0);
                let show_pct = tile_rect.height() >= 28.0 && tile_rect.width() >= 32.0;

                if show_logo {
                    visible_logo_symbols.push(node.item.symbol.clone());
                }

                if tile_rect.width() >= 24.0 && tile_rect.height() >= 16.0 {
                    let gap = 2.0_f32;
                    let sym_h = sym_sz * 1.1;
                    let pct_h = if show_pct { pct_sz * 1.1 } else { 0.0 };
                    let total_h = (if show_logo { logo_size + gap } else { 0.0 })
                        + sym_h
                        + (if show_pct { gap + pct_h } else { 0.0 });
                    let mut cur_y = tile_rect.center().y - total_h * 0.5;
                    let cx = tile_rect.center().x;

                    if show_logo {
                        let logo_cy = cur_y + logo_size * 0.5;
                        let r = logo_size * 0.5;
                        tile_painter.circle_filled(
                            Pos2::new(cx, logo_cy + 1.0),
                            r,
                            Color32::from_black_alpha(75),
                        );
                        if let Some(tex) = logos.texture_for(&node.item.symbol) {
                            let logo_rect = Rect::from_center_size(
                                Pos2::new(cx, logo_cy),
                                egui::vec2(logo_size, logo_size),
                            );
                            tile_painter.image(
                                tex.id(),
                                logo_rect,
                                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                Color32::WHITE,
                            );
                        } else {
                            let (badge_bg, initials) = fallback_logo_badge(&node.item.symbol);
                            tile_painter.circle_filled(Pos2::new(cx, logo_cy), r, badge_bg);
                            tile_painter.circle_stroke(
                                Pos2::new(cx, logo_cy),
                                r,
                                Stroke::new(0.8, Color32::from_white_alpha(95)),
                            );
                            tile_painter.text(
                                Pos2::new(cx, logo_cy),
                                Align2::CENTER_CENTER,
                                initials,
                                FontId::proportional((logo_size * 0.45).max(7.5)),
                                Color32::WHITE,
                            );
                        }
                        cur_y += logo_size + gap;
                    }

                    tile_painter.text(
                        Pos2::new(cx, cur_y + sym_h * 0.5),
                        Align2::CENTER_CENTER,
                        disp_sym,
                        FontId::monospace(sym_sz),
                        fg,
                    );
                    cur_y += sym_h + gap;

                    if show_pct {
                        let pct_txt = match node.item.change_pct.filter(|v| v.is_finite()) {
                            Some(p) => format!("{p:+.2}%"),
                            None => "—".to_string(),
                        };
                        tile_painter.text(
                            Pos2::new(cx, cur_y + pct_h * 0.5),
                            Align2::CENTER_CENTER,
                            pct_txt,
                            FontId::monospace(pct_sz),
                            fg,
                        );
                    }
                }

                if let Some(pos) = pointer_pos {
                    if tile_rect.contains(pos) {
                        let price_txt = node
                            .item
                            .price
                            .filter(|v| v.is_finite())
                            .map(format_price)
                            .unwrap_or_else(|| "N/A".to_string());
                        let chg_txt = node
                            .item
                            .change_pct
                            .filter(|v| v.is_finite())
                            .map(|p| format!("{p:+.2}%"))
                            .unwrap_or_else(|| "—".to_string());
                        hovered_tip = Some(format!(
                            "{} ({})\nPrice: {}  ·  24h: {}",
                            node.item.name, node.item.symbol, price_txt, chg_txt
                        ));
                        if clicked {
                            picked = Some(HeatmapPanelAction::SelectSymbol(node.item.symbol.clone()));
                        }
                    }
                }
            }

            *missing_logos = logos.request_missing(visible_logo_symbols.iter().map(String::as_str));

            if let Some(tip) = hovered_tip {
                response.on_hover_text(tip);
            }
            picked
        },
    );

    (body_action.or(hdr_action), bundle.2)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::ThemePreference;

    #[test]
    fn squarified_treemap_partitions_rect_without_overlap_and_maps_colors() {
        let items = vec![
            HeatmapItem {
                symbol: "NVDA".into(),
                name: "NVIDIA".into(),
                category: "stocks_us".into(),
                value: 3450.0,
                price: Some(142.5),
                change_pct: Some(4.5),
                market_cap: Some(3450.0),
            },
            HeatmapItem {
                symbol: "AAPL".into(),
                name: "Apple".into(),
                category: "stocks_us".into(),
                value: 3380.0,
                price: Some(228.4),
                change_pct: Some(-0.42),
                market_cap: Some(3380.0),
            },
            HeatmapItem {
                symbol: "MSFT".into(),
                name: "Microsoft".into(),
                category: "stocks_us".into(),
                value: 3120.0,
                price: Some(425.8),
                change_pct: Some(1.15),
                market_cap: Some(3120.0),
            },
        ];

        let nodes = compute_squarified_treemap(&items, 400.0, 260.0);
        assert_eq!(nodes.len(), 3);
        let mut total_area = 0.0_f32;
        for node in &nodes {
            assert!(node.width > 0.0 && node.height > 0.0);
            assert!(node.x >= 0.0 && node.y >= 0.0);
            assert!(node.x + node.width <= 402.0);
            assert!(node.y + node.height <= 262.0);
            total_area += node.width * node.height;
        }
        assert!(total_area > 95_000.0 && total_area < 110_000.0);

        let dark = OrcaTheme::default();
        let (bull_bg, _, _) = heatmap_tile_colors(Some(4.5), &dark);
        let (bear_bg, _, _) = heatmap_tile_colors(Some(-4.5), &dark);
        let (flat_bg, _, _) = heatmap_tile_colors(None, &dark);
        assert_eq!(bull_bg, Color32::from_rgb(0x08, 0x99, 0x81));
        assert_eq!(bear_bg, Color32::from_rgb(0xf2, 0x36, 0x45));
        assert_eq!(flat_bg, Color32::from_rgb(0x24, 0x27, 0x31));

        let mut light = OrcaTheme::default();
        light.set_preference(ThemePreference::Light);
        let (light_bull, _, _) = heatmap_tile_colors(Some(4.5), &light);
        assert_eq!(light_bull, Color32::from_rgb(0x0b, 0x6e, 0x4b));
    }

    #[test]
    fn render_market_map_panel_renders_logos_and_queues_missing_visible_symbols() {
        let theme = OrcaTheme::default();
        let mut universe = HeatmapUniverse::UsTech;
        let rows = Vec::new();
        let ticks = HashMap::new();
        let mut logos = SymbolLogoCache::with_limits(32, 8);

        let ctx = egui::Context::default();
        // Preload NVDA texture so both texture-backed and fallback monogram tiles render together.
        let tx = logos.sender();
        tx.send((
            "NVDA".to_string(),
            Ok(egui::ColorImage::new([16, 16], vec![Color32::WHITE; 256])),
        ))
        .unwrap();
        logos.poll_uploads(&ctx);

        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(380.0, 290.0))),
            ..Default::default()
        };
        let mut queued_missing = Vec::new();
        let full_output = ctx.run_ui(input, |ui| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ui, |ui| {
                    let (_, missing) = render_market_map_panel(
                        ui,
                        &theme,
                        &mut universe,
                        &rows,
                        &ticks,
                        "NVDA",
                        &mut logos,
                        360.0,
                        270.0,
                    );
                    queued_missing = missing;
                });
        });
        full_output.drop_without_applying_deltas();

        assert!(
            !queued_missing.is_empty(),
            "expected missing visible symbols to be queued for logo fetch"
        );
        assert!(
            !queued_missing.contains(&"NVDA".to_string()),
            "NVDA already uploaded so it must not be re-requested"
        );
    }
}
