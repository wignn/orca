use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::Duration;

use egui::{
    vec2, Align, Align2, Button, Color32, CornerRadius, FontId, Frame, Layout, Margin, Pos2, Rect,
    RichText, Sense, Stroke, TextEdit, Vec2,
};
use orca_core::market_ipc::MarketTick;

use crate::theme::{OrcaTheme, ResolvedTheme};
use crate::views::alpha::workspace::render_code_badge;
use crate::views::monitor::logos::{fallback_logo_badge, SymbolLogoCache};
use crate::views::monitor::models::WatchlistRow;
use crate::views::monitor::DailyChangeCacheEntry;

const DAILY_CACHE_TTL: Duration = Duration::from_secs(15 * 60);
const DAILY_CACHE_RETRY_TTL: Duration = Duration::from_secs(5 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HeatmapMarketFilter {
    #[default]
    All,
    Us,
    China,
    Indices,
    Idx,
    Crypto,
    Forex,
    Watchlist,
}

impl HeatmapMarketFilter {
    pub const ALL: [Self; 8] = [
        Self::All,
        Self::Us,
        Self::China,
        Self::Indices,
        Self::Idx,
        Self::Crypto,
        Self::Forex,
        Self::Watchlist,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "All Markets",
            Self::Us => "US Stocks",
            Self::China => "China & Asia",
            Self::Indices => "Indices",
            Self::Idx => "IDX Stocks",
            Self::Crypto => "Crypto",
            Self::Forex => "Forex & Metals",
            Self::Watchlist => "Watchlist",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HeatmapSizingMetric {
    #[default]
    Rank,
    Equal,
    Volume24h,
}

impl HeatmapSizingMetric {
    pub const ALL: [Self; 3] = [Self::Rank, Self::Equal, Self::Volume24h];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Rank => "Visual rank",
            Self::Equal => "Equal size",
            Self::Volume24h => "Volume 24h",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HeatmapLayoutMode {
    #[default]
    Spiral,
    Squarified,
}

impl HeatmapLayoutMode {
    pub const ALL: [Self; 2] = [Self::Spiral, Self::Squarified];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Spiral => "Spiral treemap",
            Self::Squarified => "Grouped treemap",
        }
    }
}

#[derive(Debug, Clone)]
pub struct HeatmapViewState {
    pub filter: HeatmapMarketFilter,
    pub focused_group: Option<String>,
    pub sizing: HeatmapSizingMetric,
    pub layout: HeatmapLayoutMode,
    pub search: String,
    pub zoom: f32,
    pub pan: Vec2,
}

impl Default for HeatmapViewState {
    fn default() -> Self {
        Self {
            filter: HeatmapMarketFilter::All,
            focused_group: None,
            sizing: HeatmapSizingMetric::Rank,
            layout: HeatmapLayoutMode::Spiral,
            search: String::new(),
            zoom: 1.0,
            pan: Vec2::ZERO,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeatmapViewAction {
    SelectSymbol(String),
    FetchSymbolLogos(Vec<String>),
    EnqueueDailyChanges(Vec<String>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct FullHeatmapItem {
    pub symbol: String,
    pub name: String,
    pub category: String,
    pub value: f64,
    pub price: Option<f64>,
    pub change_pct: Option<f64>,
    pub volume_24h: Option<f64>,
    pub market_cap: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FullTreemapNode {
    pub item: FullHeatmapItem,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MarketGroupRect {
    pub category: String,
    pub label: String,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub count: usize,
}

#[derive(Clone, Copy)]
struct PresetSeed {
    symbol: &'static str,
    name: &'static str,
    category: &'static str,
    value: f64,
    price: f64,
    volume_24h: Option<f64>,
    market_cap: Option<f64>,
}

const fn seed(
    symbol: &'static str,
    name: &'static str,
    category: &'static str,
    value: f64,
    price: f64,
    volume_24h: Option<f64>,
    market_cap: Option<f64>,
) -> PresetSeed {
    PresetSeed {
        symbol,
        name,
        category,
        value,
        price,
        volume_24h,
        market_cap,
    }
}

const US_STOCKS_SEEDS: &[PresetSeed] = &[
    seed("NVDA", "NVIDIA Corporation", "stocks_us", 3450.0, 142.5, Some(62e9), Some(3450.0)),
    seed("AAPL", "Apple Inc.", "stocks_us", 3380.0, 228.4, Some(44e9), Some(3380.0)),
    seed("MSFT", "Microsoft Corporation", "stocks_us", 3120.0, 425.8, Some(32e9), Some(3120.0)),
    seed("GOOGL", "Alphabet Inc.", "stocks_us", 2180.0, 178.6, Some(24e9), Some(2180.0)),
    seed("AMZN", "Amazon.com Inc.", "stocks_us", 2140.0, 205.2, Some(27e9), Some(2140.0)),
    seed("META", "Meta Platforms Inc.", "stocks_us", 1450.0, 588.5, Some(19e9), Some(1450.0)),
    seed("TSLA", "Tesla Inc.", "stocks_us", 1120.0, 345.2, Some(38e9), Some(1120.0)),
    seed("BRKB", "Berkshire Hathaway Inc.", "stocks_us", 980.0, 465.0, Some(5.2e9), Some(980.0)),
    seed("TSM", "Taiwan Semiconductor (ADR)", "stocks_us", 920.0, 188.0, Some(14e9), Some(920.0)),
    seed("AVGO", "Broadcom Inc.", "stocks_us", 780.0, 168.0, Some(12e9), Some(780.0)),
    seed("LLY", "Eli Lilly and Company", "stocks_us", 720.0, 815.0, Some(8.1e9), Some(720.0)),
    seed("WMT", "Walmart Inc.", "stocks_us", 690.0, 92.4, Some(7.2e9), Some(690.0)),
    seed("JPM", "JPMorgan Chase & Co.", "stocks_us", 680.0, 242.0, Some(7.5e9), Some(680.0)),
    seed("V", "Visa Inc.", "stocks_us", 580.0, 312.0, Some(4.2e9), Some(580.0)),
    seed("UNH", "UnitedHealth Group Inc.", "stocks_us", 540.0, 588.0, Some(4.6e9), Some(540.0)),
    seed("MA", "Mastercard Inc.", "stocks_us", 490.0, 524.0, Some(3.9e9), Some(490.0)),
    seed("NVO", "Novo Nordisk (ADR)", "stocks_us", 480.0, 108.0, Some(3.9e9), Some(480.0)),
    seed("XOM", "Exxon Mobil Corp.", "stocks_us", 480.0, 118.2, Some(6.8e9), Some(480.0)),
    seed("COST", "Costco Wholesale Corp.", "stocks_us", 420.0, 965.0, Some(3.8e9), Some(420.0)),
    seed("PG", "Procter & Gamble Co.", "stocks_us", 410.0, 172.5, Some(3.1e9), Some(410.0)),
    seed("JNJ", "Johnson & Johnson", "stocks_us", 390.0, 161.4, Some(3.4e9), Some(390.0)),
    seed("NFLX", "Netflix Inc.", "stocks_us", 390.0, 890.0, Some(5.1e9), Some(390.0)),
    seed("HD", "Home Depot Inc.", "stocks_us", 380.0, 395.0, Some(3.8e9), Some(380.0)),
    seed("BAC", "Bank of America Corp.", "stocks_us", 360.0, 46.8, Some(6.1e9), Some(360.0)),
    seed("ORCL", "Oracle Corporation", "stocks_us", 360.0, 188.0, Some(5.2e9), Some(360.0)),
    seed("ABBV", "AbbVie Inc.", "stocks_us", 340.0, 192.5, Some(2.9e9), Some(340.0)),
    seed("CRM", "Salesforce Inc.", "stocks_us", 310.0, 328.0, Some(4.1e9), Some(310.0)),
    seed("ASML", "ASML Holding (ADR)", "stocks_us", 290.0, 720.0, Some(4.2e9), Some(290.0)),
    seed("CVX", "Chevron Corporation", "stocks_us", 290.0, 156.4, Some(3.9e9), Some(290.0)),
    seed("KO", "Coca-Cola Company", "stocks_us", 280.0, 65.2, Some(2.8e9), Some(280.0)),
    seed("TMUS", "T-Mobile US Inc.", "stocks_us", 270.0, 232.0, Some(3.1e9), Some(270.0)),
    seed("CSCO", "Cisco Systems Inc.", "stocks_us", 235.0, 59.2, Some(3.4e9), Some(235.0)),
    seed("AMD", "Advanced Micro Devices", "stocks_us", 230.0, 138.5, Some(9.5e9), Some(230.0)),
    seed("PEP", "PepsiCo Inc.", "stocks_us", 220.0, 162.8, Some(2.6e9), Some(220.0)),
    seed("QCOM", "Qualcomm Inc.", "stocks_us", 215.0, 168.5, Some(4.7e9), Some(215.0)),
    seed("AXP", "American Express Co.", "stocks_us", 210.0, 292.0, Some(2.4e9), Some(210.0)),
    seed("DIS", "Walt Disney Co.", "stocks_us", 210.0, 114.5, Some(4.2e9), Some(210.0)),
    seed("NOW", "ServiceNow Inc.", "stocks_us", 210.0, 1025.0, Some(2.9e9), Some(210.0)),
    seed("IBM", "International Business Machines", "stocks_us", 205.0, 218.0, Some(3.1e9), Some(205.0)),
    seed("MS", "Morgan Stanley", "stocks_us", 195.0, 124.0, Some(3.6e9), Some(195.0)),
    seed("GS", "Goldman Sachs Group", "stocks_us", 185.0, 585.0, Some(3.1e9), Some(185.0)),
    seed("INTU", "Intuit Inc.", "stocks_us", 185.0, 662.0, Some(2.1e9), Some(185.0)),
    seed("AMAT", "Applied Materials Inc.", "stocks_us", 165.0, 198.4, Some(3.8e9), Some(165.0)),
    seed("BLK", "BlackRock Inc.", "stocks_us", 160.0, 1045.0, Some(1.8e9), Some(160.0)),
    seed("SPGI", "S&P Global Inc.", "stocks_us", 160.0, 512.0, Some(2.2e9), Some(160.0)),
    seed("PLTR", "Palantir Technologies", "stocks_us", 155.0, 68.5, Some(8.5e9), Some(155.0)),
    seed("COP", "ConocoPhillips", "stocks_us", 135.0, 108.5, Some(2.9e9), Some(135.0)),
    seed("KKR", "KKR & Co. Inc.", "stocks_us", 130.0, 148.6, Some(2.4e9), Some(130.0)),
    seed("PANW", "Palo Alto Networks", "stocks_us", 130.0, 395.0, Some(2.7e9), Some(130.0)),
    seed("MU", "Micron Technology Inc.", "stocks_us", 125.0, 112.5, Some(5.4e9), Some(125.0)),
    seed("APP", "AppLovin Corp.", "stocks_us", 110.0, 325.0, Some(3.6e9), Some(110.0)),
    seed("INTC", "Intel Corporation", "stocks_us", 110.0, 24.8, Some(5.8e9), Some(110.0)),
    seed("MRVL", "Marvell Technology Inc.", "stocks_us", 85.0, 94.2, Some(3.8e9), Some(85.0)),
    seed("WELL", "Welltower Inc.", "stocks_us", 82.0, 135.0, Some(1.7e9), Some(82.0)),
    seed("FTNT", "Fortinet Inc.", "stocks_us", 75.0, 96.5, Some(1.8e9), Some(75.0)),
    seed("WDC", "Western Digital Corp.", "stocks_us", 75.0, 72.4, Some(2.8e9), Some(75.0)),
    seed("CEG", "Constellation Energy", "stocks_us", 74.0, 235.0, Some(1.8e9), Some(74.0)),
    seed("VRT", "Vertiv Holdings Co.", "stocks_us", 54.0, 138.2, Some(1.9e9), Some(54.0)),
    seed("DDOG", "Datadog Inc.", "stocks_us", 52.0, 142.5, Some(2.1e9), Some(52.0)),
    seed("OXY", "Occidental Petroleum", "stocks_us", 52.0, 54.0, Some(2.1e9), Some(52.0)),
    seed("TEL", "TE Connectivity Ltd.", "stocks_us", 48.0, 154.0, Some(1.4e9), Some(48.0)),
    seed("DAL", "Delta Air Lines Inc.", "stocks_us", 40.0, 62.5, Some(1.9e9), Some(40.0)),
    seed("HOOD", "Robinhood Markets", "stocks_us", 35.0, 36.8, Some(2.8e9), Some(35.0)),
    seed("HPE", "Hewlett Packard Enterprise", "stocks_us", 29.0, 21.8, Some(1.9e9), Some(29.0)),
];

const IDX_STOCKS_SEEDS: &[PresetSeed] = &[
    seed("BBCA", "Bank Central Asia Tbk", "stocks_idx", 1250.0, 9800.0, Some(94e6), Some(1250.0)),
    seed("BBRI", "Bank Rakyat Indonesia Tbk", "stocks_idx", 790.0, 4550.0, Some(165e6), Some(790.0)),
    seed("BMRI", "Bank Mandiri (Persero) Tbk", "stocks_idx", 680.0, 6350.0, Some(82e6), Some(680.0)),
    seed("BYAN", "Bayan Resources Tbk", "stocks_idx", 650.0, 16900.0, Some(12e6), Some(650.0)),
    seed("AMMN", "Amman Mineral Internasional Tbk", "stocks_idx", 610.0, 8900.0, Some(45e6), Some(610.0)),
    seed("BREN", "Barito Renewables Energy Tbk", "stocks_idx", 580.0, 6800.0, Some(53e6), Some(580.0)),
    seed("TLKM", "Telkom Indonesia Tbk", "stocks_idx", 390.0, 2980.0, Some(120e6), Some(390.0)),
    seed("MORA", "Mora Telematika Indonesia Tbk", "stocks_idx", 340.0, 420.0, Some(31e6), Some(340.0)),
    seed("DCII", "DCI Indonesia Tbk", "stocks_idx", 310.0, 41000.0, Some(4.2e6), Some(310.0)),
    seed("ASII", "Astra International Tbk", "stocks_idx", 235.0, 4850.0, Some(68e6), Some(235.0)),
    seed("BBNI", "Bank Negara Indonesia Tbk", "stocks_idx", 220.0, 5100.0, Some(51e6), Some(220.0)),
    seed("TPIA", "Chandra Asri Pacific Tbk", "stocks_idx", 205.0, 7900.0, Some(19e6), Some(205.0)),
    seed("EMAS", "Merdeka Copper Gold Tbk", "stocks_idx", 185.0, 2350.0, Some(42e6), Some(185.0)),
    seed("CASA", "Capital Financial Indonesia Tbk", "stocks_idx", 175.0, 780.0, Some(21e6), Some(175.0)),
    seed("UNTR", "United Tractors Tbk", "stocks_idx", 165.0, 25400.0, Some(15e6), Some(165.0)),
    seed("PANI", "Pantai Indah Kapuk Dua Tbk", "stocks_idx", 155.0, 11400.0, Some(38e6), Some(155.0)),
    seed("AADI", "Adaro Andalan Indonesia Tbk", "stocks_idx", 148.0, 8250.0, Some(29e6), Some(148.0)),
    seed("ICBP", "Indofood CBP Sukses Makmur Tbk", "stocks_idx", 138.0, 11200.0, Some(14e6), Some(138.0)),
    seed("DNET", "Indoritel Makmur Internasional Tbk", "stocks_idx", 125.0, 4200.0, Some(8.9e6), Some(125.0)),
    seed("DSSA", "Dian Swastatika Sentosa Tbk", "stocks_idx", 118.0, 38000.0, Some(7.5e6), Some(118.0)),
    seed("SRAJ", "Sejahteraraya Anugrahjaya Tbk", "stocks_idx", 105.0, 2150.0, Some(18e6), Some(105.0)),
    seed("MPRO", "Maha Properti Indonesia Tbk", "stocks_idx", 98.0, 3450.0, Some(11e6), Some(98.0)),
    seed("BRPT", "Barito Pacific Tbk", "stocks_idx", 92.0, 980.0, Some(88e6), Some(92.0)),
    seed("GOTO", "GoTo Gojek Tokopedia Tbk", "stocks_idx", 85.0, 68.0, Some(420e6), Some(85.0)),
    seed("KLBF", "Kalbe Farma Tbk", "stocks_idx", 82.0, 1540.0, Some(32e6), Some(82.0)),
    seed("UNVR", "Unilever Indonesia Tbk", "stocks_idx", 78.0, 2100.0, Some(28e6), Some(78.0)),
    seed("CPIN", "Charoen Pokphand Indonesia Tbk", "stocks_idx", 75.0, 4800.0, Some(17e6), Some(75.0)),
    seed("BRIS", "Bank Syariah Indonesia Tbk", "stocks_idx", 72.0, 2650.0, Some(44e6), Some(72.0)),
    seed("INDF", "Indofood Sukses Makmur Tbk", "stocks_idx", 68.0, 6850.0, Some(16e6), Some(68.0)),
    seed("ANTM", "Aneka Tambang Tbk", "stocks_idx", 65.0, 1580.0, Some(92e6), Some(65.0)),
    seed("MDKA", "Merdeka Battery Materials Tbk", "stocks_idx", 62.0, 2150.0, Some(58e6), Some(62.0)),
    seed("PGAS", "Perusahaan Gas Negara Tbk", "stocks_idx", 58.0, 1520.0, Some(47e6), Some(58.0)),
    seed("ADRO", "Adaro Energy Indonesia Tbk", "stocks_idx", 55.0, 3450.0, Some(64e6), Some(55.0)),
    seed("PTBA", "Bukit Asam Tbk", "stocks_idx", 52.0, 2750.0, Some(31e6), Some(52.0)),
    seed("MEDC", "Medco Energi Internasional Tbk", "stocks_idx", 48.0, 1280.0, Some(39e6), Some(48.0)),
    seed("ISAT", "Indosat Ooredoo Hutchison Tbk", "stocks_idx", 46.0, 2200.0, Some(22e6), Some(46.0)),
    seed("EXCL", "XL Axiata Tbk", "stocks_idx", 44.0, 2150.0, Some(26e6), Some(44.0)),
    seed("SMGR", "Semen Indonesia (Persero) Tbk", "stocks_idx", 42.0, 3950.0, Some(19e6), Some(42.0)),
    seed("INKP", "Indah Kiat Pulp & Paper Tbk", "stocks_idx", 40.0, 7850.0, Some(14e6), Some(40.0)),
    seed("TKIM", "Pabrik Kertas Tjiwi Kimia Tbk", "stocks_idx", 38.0, 6900.0, Some(12e6), Some(38.0)),
    seed("ARTO", "Bank Jago Tbk", "stocks_idx", 36.0, 2450.0, Some(27e6), Some(36.0)),
    seed("BUKA", "Bukalapak.com Tbk", "stocks_idx", 34.0, 122.0, Some(85e6), Some(34.0)),
    seed("ESSA", "ESSA Industries Indonesia Tbk", "stocks_idx", 32.0, 920.0, Some(31e6), Some(32.0)),
    seed("MBMA", "Merdeka Battery Materials Tbk", "stocks_idx", 30.0, 540.0, Some(42e6), Some(30.0)),
    seed("CUAN", "Petrindo Jaya Kreasi Tbk", "stocks_idx", 29.0, 7100.0, Some(16e6), Some(29.0)),
    seed("PTRO", "Petrosea Tbk", "stocks_idx", 28.0, 14200.0, Some(9.8e6), Some(28.0)),
    seed("PGEO", "Pertamina Geothermal Energy Tbk", "stocks_idx", 27.0, 1100.0, Some(33e6), Some(27.0)),
    seed("SMMA", "Sinarmas Multiartha Tbk", "stocks_idx", 26.0, 12500.0, Some(2.8e6), Some(26.0)),
    seed("TOWR", "Sarana Menara Nusantara Tbk", "stocks_idx", 25.0, 745.0, Some(34e6), Some(25.0)),
    seed("TBIG", "Tower Bersama Infrastructure Tbk", "stocks_idx", 24.0, 1780.0, Some(15e6), Some(24.0)),
    seed("INCO", "Vale Indonesia Tbk", "stocks_idx", 23.0, 3820.0, Some(23e6), Some(23.0)),
    seed("HRUM", "Harum Energy Tbk", "stocks_idx", 22.0, 1290.0, Some(29e6), Some(22.0)),
    seed("AKRA", "AKR Corporindo Tbk", "stocks_idx", 21.0, 1450.0, Some(21e6), Some(21.0)),
    seed("ACES", "Aspirasi Hidup Indonesia Tbk", "stocks_idx", 20.0, 820.0, Some(36e6), Some(20.0)),
    seed("MAPI", "Mitra Adiperkasa Tbk", "stocks_idx", 19.0, 1540.0, Some(18e6), Some(19.0)),
    seed("BSDE", "Bumi Serpong Damai Tbk", "stocks_idx", 18.0, 1080.0, Some(25e6), Some(18.0)),
    seed("CTRA", "Ciputra Development Tbk", "stocks_idx", 17.0, 1220.0, Some(22e6), Some(17.0)),
    seed("PWON", "Pakuwon Jati Tbk", "stocks_idx", 16.0, 430.0, Some(31e6), Some(16.0)),
    seed("SMRA", "Summarecon Agung Tbk", "stocks_idx", 15.0, 590.0, Some(24e6), Some(15.0)),
    seed("BBTN", "Bank Tabungan Negara Tbk", "stocks_idx", 14.5, 1280.0, Some(28e6), Some(14.5)),
    seed("BDMN", "Bank Danamon Indonesia Tbk", "stocks_idx", 14.0, 2750.0, Some(8.2e6), Some(14.0)),
    seed("BNGA", "Bank CIMB Niaga Tbk", "stocks_idx", 13.5, 1910.0, Some(11e6), Some(13.5)),
    seed("MYOR", "Mayora Indah Tbk", "stocks_idx", 13.0, 2480.0, Some(9.5e6), Some(13.0)),
    seed("CMRY", "Cisarua Mountain Dairy Tbk", "stocks_idx", 12.5, 5100.0, Some(6.4e6), Some(12.5)),
    seed("GGRM", "Gudang Garam Tbk", "stocks_idx", 12.0, 14200.0, Some(4.2e6), Some(12.0)),
    seed("HMSP", "HM Sampoerna Tbk", "stocks_idx", 11.5, 680.0, Some(38e6), Some(11.5)),
    seed("SILO", "Siloam International Hospitals Tbk", "stocks_idx", 11.0, 2780.0, Some(5.5e6), Some(11.0)),
    seed("MIKA", "Mitra Keluarga Karyasehat Tbk", "stocks_idx", 10.5, 2850.0, Some(7.8e6), Some(10.5)),
    seed("HEAL", "Medikaloka Hermina Tbk", "stocks_idx", 10.0, 1450.0, Some(8.9e6), Some(10.0)),
    seed("ENRG", "Energi Mega Persada Tbk", "stocks_idx", 9.5, 210.0, Some(44e6), Some(9.5)),
    seed("BRMS", "Bumi Resources Minerals Tbk", "stocks_idx", 9.0, 340.0, Some(125e6), Some(9.0)),
    seed("BUMI", "Bumi Resources Tbk", "stocks_idx", 8.5, 135.0, Some(180e6), Some(8.5)),
    seed("DOID", "Delta Dunia Makmur Tbk", "stocks_idx", 8.0, 620.0, Some(19e6), Some(8.0)),
    seed("INDY", "Indika Energy Tbk", "stocks_idx", 7.5, 1420.0, Some(14e6), Some(7.5)),
    seed("ITMG", "Indo Tambangraya Megah Tbk", "stocks_idx", 7.0, 25800.0, Some(3.1e6), Some(7.0)),
];

const CRYPTO_SEEDS: &[PresetSeed] = &[
    seed("BTCUSDT", "Bitcoin", "crypto", 1820.0, 92450.0, Some(48.5e9), Some(1820.0)),
    seed("ETHUSDT", "Ethereum", "crypto", 410.0, 3420.0, Some(24.1e9), Some(410.0)),
    seed("SOLUSDT", "Solana", "crypto", 115.0, 245.0, Some(9.2e9), Some(115.0)),
    seed("BNBUSDT", "Binance Coin", "crypto", 96.0, 655.0, Some(1.8e9), Some(96.0)),
    seed("XRPUSDT", "Ripple", "crypto", 84.0, 1.48, Some(7.5e9), Some(84.0)),
    seed("DOGEUSDT", "Dogecoin", "crypto", 58.0, 0.395, Some(4.2e9), Some(58.0)),
    seed("ADAUSDT", "Cardano", "crypto", 36.0, 1.02, Some(1.6e9), Some(36.0)),
    seed("AVAXUSDT", "Avalanche", "crypto", 24.0, 44.5, Some(890e6), Some(24.0)),
    seed("SUIUSDT", "Sui", "crypto", 21.0, 3.85, Some(1.95e9), Some(21.0)),
    seed("LINKUSDT", "Chainlink", "crypto", 18.0, 22.4, Some(680e6), Some(18.0)),
    seed("DOTUSDT", "Polkadot", "crypto", 15.0, 9.65, Some(420e6), Some(15.0)),
    seed("NEARUSDT", "Near Protocol", "crypto", 14.0, 7.42, Some(610e6), Some(14.0)),
    seed("APTUSDT", "Aptos", "crypto", 12.0, 14.8, Some(380e6), Some(12.0)),
    seed("PEPEUSDT", "Pepe", "crypto", 11.0, 0.000021, Some(1.8e9), Some(11.0)),
    seed("SHIBUSDT", "Shiba Inu", "crypto", 10.5, 0.000027, Some(920e6), Some(10.5)),
    seed("RENDERUSDT", "Render", "crypto", 9.8, 11.2, Some(490e6), Some(9.8)),
    seed("TAOUSDT", "Bittensor", "crypto", 9.2, 585.0, Some(310e6), Some(9.2)),
    seed("FETUSDT", "Artificial Superintelligence", "crypto", 8.5, 1.85, Some(340e6), Some(8.5)),
    seed("ARBUSDT", "Arbitrum", "crypto", 7.8, 1.15, Some(290e6), Some(7.8)),
    seed("OPUSDT", "Optimism", "crypto", 7.2, 2.45, Some(260e6), Some(7.2)),
    seed("INJUSDT", "Injective", "crypto", 6.8, 32.8, Some(220e6), Some(6.8)),
    seed("TIAUSDT", "Celestia", "crypto", 6.2, 6.45, Some(195e6), Some(6.2)),
    seed("SEIUSDT", "Sei", "crypto", 5.8, 0.68, Some(240e6), Some(5.8)),
    seed("KASUSDT", "Kaspa", "crypto", 5.4, 0.175, Some(95e6), Some(5.4)),
    seed("AAVEUSDT", "Aave", "crypto", 5.0, 215.0, Some(280e6), Some(5.0)),
    seed("UNIUSDT", "Uniswap", "crypto", 4.8, 12.4, Some(190e6), Some(4.8)),
    seed("FTMUSDT", "Sonic (Fantom)", "crypto", 4.5, 1.12, Some(310e6), Some(4.5)),
    seed("RUNEUSDT", "THORChain", "crypto", 4.2, 6.85, Some(175e6), Some(4.2)),
];

const FOREX_METALS_SEEDS: &[PresetSeed] = &[
    seed("EURUSD", "Euro / US Dollar", "forex", 480.0, 1.0542, Some(85e9), None),
    seed("USDJPY", "US Dollar / Japanese Yen", "forex", 390.0, 154.28, Some(72e9), None),
    seed("GBPUSD", "British Pound / US Dollar", "forex", 310.0, 1.2685, Some(58e9), None),
    seed("AUDUSD", "Australian Dollar / US Dollar", "forex", 240.0, 0.6515, Some(41e9), None),
    seed("USDCAD", "US Dollar / Canadian Dollar", "forex", 210.0, 1.4012, Some(38e9), None),
    seed("XAUUSD", "Gold / US Dollar", "metals", 210.0, 2748.5, Some(45e9), None),
    seed("USDCHF", "US Dollar / Swiss Franc", "forex", 170.0, 0.8845, Some(29e9), None),
    seed("XBRUSD", "Brent Crude Oil", "metals", 160.0, 74.2, Some(28e9), None),
    seed("XTIUSD", "WTI Crude Oil", "metals", 150.0, 70.15, Some(26e9), None),
    seed("NZDUSD", "New Zealand Dollar / US Dollar", "forex", 140.0, 0.5892, Some(22e9), None),
    seed("XAGUSD", "Silver / US Dollar", "metals", 95.0, 32.18, Some(16e9), None),
    seed("NAT.GAS", "Natural Gas", "metals", 85.0, 2.85, Some(12e9), None),
    seed("COPPER", "High Grade Copper", "metals", 75.0, 4.18, Some(11e9), None),
];

const CHINA_ADR_SEEDS: &[PresetSeed] = &[
    seed("BABA", "Alibaba Group Holding", "stocks_asia", 245.0, 99.8, Some(8.9e9), Some(245.0)),
    seed("PDD", "PDD Holdings (Temu/Pinduoduo)", "stocks_asia", 165.0, 79.0, Some(6.2e9), Some(165.0)),
    seed("NTES", "NetEase Inc.", "stocks_asia", 78.0, 118.8, Some(1.8e9), Some(78.0)),
    seed("JD", "JD.com Inc.", "stocks_asia", 52.0, 25.4, Some(2.9e9), Some(52.0)),
    seed("BIDU", "Baidu Inc.", "stocks_asia", 38.0, 77.2, Some(2.1e9), Some(38.0)),
    seed("LI", "Li Auto Inc.", "stocks_asia", 26.0, 11.4, Some(1.9e9), Some(26.0)),
    seed("BEKE", "KE Holdings Inc.", "stocks_asia", 24.0, 17.1, Some(920e6), Some(24.0)),
    seed("TME", "Tencent Music Entertainment", "stocks_asia", 22.0, 8.5, Some(850e6), Some(22.0)),
    seed("ZTO", "ZTO Express Inc.", "stocks_asia", 18.0, 20.0, Some(640e6), Some(18.0)),
    seed("YUMC", "Yum China Holdings", "stocks_asia", 17.0, 44.6, Some(780e6), Some(17.0)),
    seed("FUTU", "Futu Holdings Ltd.", "stocks_asia", 14.0, 99.6, Some(1.2e9), Some(14.0)),
    seed("XPEV", "XPeng Inc.", "stocks_asia", 11.0, 9.2, Some(1.1e9), Some(11.0)),
    seed("EDU", "New Oriental Education", "stocks_asia", 10.0, 58.4, Some(520e6), Some(10.0)),
    seed("NIO", "NIO Inc.", "stocks_asia", 9.0, 3.3, Some(1.4e9), Some(9.0)),
    seed("BILI", "Bilibili Inc.", "stocks_asia", 8.0, 13.5, Some(890e6), Some(8.0)),
    seed("TAL", "TAL Education Group", "stocks_asia", 7.0, 10.2, Some(410e6), Some(7.0)),
    seed("VIPS", "Vipshop Holdings Ltd.", "stocks_asia", 7.0, 12.6, Some(450e6), Some(7.0)),
];

const INDICES_SEEDS: &[PresetSeed] = &[
    seed("SPX", "S&P 500 Index (US)", "indices", 1450.0, 5890.25, Some(75e9), Some(1450.0)),
    seed("NDX", "Nasdaq 100 Index (US)", "indices", 1350.0, 20650.8, Some(82e9), Some(1350.0)),
    seed("DJI", "Dow Jones Industrial (US)", "indices", 980.0, 43820.5, Some(35e9), Some(980.0)),
    seed("SSEC", "Shanghai Composite (China)", "indices", 920.0, 3690.48, Some(58e9), Some(920.0)),
    seed("N225", "Nikkei 225 (Japan)", "indices", 850.0, 62692.94, Some(42e9), Some(850.0)),
    seed("HSI", "Hang Seng Index (Hong Kong)", "indices", 760.0, 23093.37, Some(38e9), Some(760.0)),
    seed("USTEC", "US Tech 100 CFD", "indices", 740.0, 29017.47, Some(52e9), Some(740.0)),
    seed("US30", "Wall Street 30 CFD", "indices", 720.0, 52296.95, Some(45e9), Some(720.0)),
    seed("US500", "US 500 CFD", "indices", 680.0, 7640.77, Some(48e9), Some(680.0)),
    seed("JP225", "Nikkei 225 CFD (Japan)", "indices", 550.0, 62547.45, Some(31e9), Some(550.0)),
    seed("DE30", "Germany 40 DAX CFD", "indices", 520.0, 25143.75, Some(26e9), Some(520.0)),
    seed("HK50", "Hong Kong 50 CFD", "indices", 480.0, 23074.0, Some(24e9), Some(480.0)),
    seed("NIFTY50", "Nifty 50 (India)", "indices", 460.0, 24450.0, Some(28e9), Some(460.0)),
    seed("FTSE", "FTSE 100 Index (UK)", "indices", 440.0, 8240.5, Some(19e9), Some(440.0)),
    seed("KOSPI", "KOSPI Composite (Korea)", "indices", 410.0, 2580.4, Some(21e9), Some(410.0)),
    seed("FCHI", "CAC 40 (France)", "indices", 390.0, 7540.2, Some(17e9), Some(390.0)),
    seed("UK100", "UK 100 CFD", "indices", 380.0, 10693.1, Some(16e9), Some(380.0)),
    seed("ASX200", "ASX 200 (Australia)", "indices", 360.0, 8420.0, Some(14e9), Some(360.0)),
    seed("IHSG", "IHSG Composite (Indonesia)", "indices", 340.0, 7280.5, Some(12e9), Some(340.0)),
    seed("STI", "Straits Times (Singapore)", "indices", 290.0, 3740.1, Some(9.5e9), Some(290.0)),
    seed("VIX", "CBOE Volatility Index", "indices", 250.0, 15.4, Some(18e9), Some(250.0)),
];

fn all_preset_seeds() -> impl Iterator<Item = &'static PresetSeed> {
    IDX_STOCKS_SEEDS
        .iter()
        .chain(CRYPTO_SEEDS.iter())
        .chain(FOREX_METALS_SEEDS.iter())
        .chain(US_STOCKS_SEEDS.iter())
        .chain(CHINA_ADR_SEEDS.iter())
        .chain(INDICES_SEEDS.iter())
}

pub fn infer_category(raw_cat: &str, symbol: &str) -> &'static str {
    let sym = symbol.trim().to_ascii_uppercase();
    if let Some(found) = all_preset_seeds().find(|s| s.symbol == sym) {
        return found.category;
    }
    let bare = sym
        .strip_suffix("_PERP")
        .or_else(|| sym.strip_suffix("_SPOT"))
        .or_else(|| sym.strip_suffix(".PERP"))
        .unwrap_or(sym.as_str());
    if let Some(found) = all_preset_seeds().find(|s| s.symbol == bare) {
        return found.category;
    }

    let t = raw_cat.trim().to_ascii_lowercase();
    if t.contains("crypto")
        || bare.ends_with("USDT")
        || bare.ends_with("BTC")
        || bare.ends_with("ETH")
    {
        return "crypto";
    }
    if t.contains("index") || t.contains("indices") || bare.starts_with("FH_") {
        return "indices";
    }
    if t.contains("metal") {
        return "metals";
    }
    if t.contains("commodity") || t.contains("energy") {
        return "commodities";
    }
    if t == "bond" || t == "credit" {
        return "bonds";
    }
    if t == "fund" || t == "etf" {
        return "funds";
    }
    if t.contains("forex") || t.contains("fx") || t.contains("currency") {
        return "forex";
    }
    if t.contains("idx") || t.contains("indonesia") {
        return "stocks_idx";
    }
    if t.contains("china") || t.contains("asia") {
        return "stocks_asia";
    }
    if t.contains("equity") || t.contains("stock") {
        return "stocks_us";
    }
    "other"
}

pub fn group_label(category: &str) -> &'static str {
    match category {
        "crypto" => "Crypto",
        "forex" => "Forex",
        "metals" => "Metals",
        "commodities" => "Commodities",
        "indices" => "Indices",
        "stocks_idx" => "Indonesia equities",
        "stocks_asia" => "Asia equities",
        "stocks_us" => "US equities",
        "bonds" => "Bonds & credit",
        "funds" => "Funds & benchmarks",
        _ => "Other instruments",
    }
}

fn find_preset_seed(sym: &str) -> Option<&'static PresetSeed> {
    all_preset_seeds().find(|s| s.symbol.eq_ignore_ascii_case(sym))
}

fn symbol_lookup_keys(sym: &str) -> [String; 3] {
    let up = sym.trim().to_ascii_uppercase();
    [up.clone(), format!("{up}_PERP"), format!("{up}_SPOT")]
}

fn find_tick<'a>(ticks: &'a HashMap<String, MarketTick>, sym: &str) -> Option<&'a MarketTick> {
    for key in symbol_lookup_keys(sym) {
        if let Some(t) = ticks.get(&key) {
            return Some(t);
        }
    }
    ticks
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(sym))
        .map(|(_, v)| v)
}

fn find_row<'a>(rows: &'a [WatchlistRow], sym: &str) -> Option<&'a WatchlistRow> {
    let keys = symbol_lookup_keys(sym);
    rows.iter()
        .find(|r| keys.iter().any(|k| r.symbol.eq_ignore_ascii_case(k)))
}

fn find_daily_entry<'a>(
    daily_cache: &'a HashMap<String, DailyChangeCacheEntry>,
    sym: &str,
) -> Option<&'a DailyChangeCacheEntry> {
    for key in symbol_lookup_keys(sym) {
        if let Some(e) = daily_cache.get(&key) {
            return Some(e);
        }
    }
    None
}

fn filter_matches_category(filter: HeatmapMarketFilter, category: &str, in_watchlist: bool) -> bool {
    match filter {
        HeatmapMarketFilter::All => true,
        HeatmapMarketFilter::Watchlist => in_watchlist,
        HeatmapMarketFilter::Us => category == "stocks_us",
        HeatmapMarketFilter::China => category == "stocks_asia",
        HeatmapMarketFilter::Indices => category == "indices",
        HeatmapMarketFilter::Idx => category == "stocks_idx",
        HeatmapMarketFilter::Crypto => category == "crypto",
        HeatmapMarketFilter::Forex => {
            matches!(category, "forex" | "metals" | "commodities")
        }
    }
}

pub fn build_heatmap_items(
    state: &HeatmapViewState,
    watchlist_rows: &[WatchlistRow],
    daily_cache: &HashMap<String, DailyChangeCacheEntry>,
    ticks: &HashMap<String, MarketTick>,
    catalog_symbols: &[String],
    active_symbol: &str,
) -> Vec<FullHeatmapItem> {
    let mut watched_syms: HashSet<String> = watchlist_rows
        .iter()
        .map(|r| r.symbol.trim().to_ascii_uppercase())
        .collect();
    if watched_syms.is_empty() {
        for &sym in crate::shell::PRIORITY_SYMBOLS {
            watched_syms.insert(sym.trim().to_ascii_uppercase());
        }
    }
    if !active_symbol.trim().is_empty() {
        watched_syms.insert(active_symbol.trim().to_ascii_uppercase());
    }

    let mut all_symbols: BTreeMap<String, String> = BTreeMap::new();
    for seed in all_preset_seeds() {
        all_symbols
            .entry(seed.symbol.to_string())
            .or_insert_with(|| seed.symbol.to_string());
    }
    for row in watchlist_rows {
        let up = row.symbol.trim().to_ascii_uppercase();
        if !up.is_empty() {
            all_symbols.entry(up.clone()).or_insert(up);
        }
    }
    for sym in ticks.keys() {
        let up = sym.trim().to_ascii_uppercase();
        if !up.is_empty() {
            all_symbols.entry(up.clone()).or_insert(up);
        }
    }
    for sym in catalog_symbols {
        let up = sym.trim().to_ascii_uppercase();
        if !up.is_empty() {
            all_symbols.entry(up.clone()).or_insert(up);
        }
    }

    let q = state.search.trim().to_ascii_uppercase();
    let mut items = Vec::new();
    let mut seen_base = HashSet::new();

    for sym in all_symbols.into_keys() {
        // Avoid duplicating e.g. BTCUSDT_PERP alongside preset BTCUSDT unless it's distinct.
        let bare = sym
            .strip_suffix("_PERP")
            .or_else(|| sym.strip_suffix("_SPOT"))
            .unwrap_or(&sym);
        if bare != sym && find_preset_seed(bare).is_some() {
            continue;
        }
        if !seen_base.insert(sym.clone()) {
            continue;
        }

        let seed = find_preset_seed(&sym);
        let row = find_row(watchlist_rows, &sym);
        let tick = find_tick(ticks, &sym);

        let category = seed
            .map(|s| s.category)
            .unwrap_or_else(|| infer_category(row.map(|r| r.category.as_str()).unwrap_or(""), &sym));

        if let Some(focused) = state.focused_group.as_deref() {
            if category != focused {
                continue;
            }
        }

        let in_watchlist = symbol_lookup_keys(&sym)
            .iter()
            .any(|k| watched_syms.contains(k));
        if !filter_matches_category(state.filter, category, in_watchlist) {
            continue;
        }

        let name = seed
            .map(|s| s.name.to_string())
            .or_else(|| row.map(|r| r.name.clone()).filter(|n| !n.is_empty()))
            .unwrap_or_else(|| sym.clone());

        if !q.is_empty() && !sym.contains(&q) && !name.to_ascii_uppercase().contains(&q) {
            continue;
        }

        let price = tick
            .map(|t| t.p)
            .filter(|p| p.is_finite() && *p > 0.0)
            .or_else(|| row.map(|r| r.last).filter(|p| p.is_finite() && *p > 0.0))
            .or_else(|| seed.map(|s| s.price));

        let Some(valid_price) = price.filter(|p| p.is_finite() && *p > 0.0) else {
            continue;
        };

        let daily_chg = find_daily_entry(daily_cache, &sym)
            .and_then(|entry| entry.baseline_close)
            .and_then(|base| orca_core::daily_change::pct_change_from_baseline(valid_price, base));

        let change_pct = tick
            .and_then(|t| t.chg24)
            .filter(|c| c.is_finite())
            .or_else(|| daily_chg.filter(|c| c.is_finite()))
            .or_else(|| row.and_then(|r| r.pct_24h).filter(|c| c.is_finite()));

        let volume_24h = row
            .and_then(|r| r.volume_24h)
            .filter(|v| v.is_finite() && *v > 0.0)
            .or_else(|| seed.and_then(|s| s.volume_24h));
        let market_cap = seed.and_then(|s| s.market_cap);
        let base_val = seed
            .map(|s| s.value)
            .or_else(|| volume_24h.map(|v| (v / 1e6).max(1.0)))
            .unwrap_or(1.0);

        items.push(FullHeatmapItem {
            symbol: sym,
            name,
            category: category.to_string(),
            value: base_val,
            price: Some(valid_price),
            change_pct,
            volume_24h,
            market_cap,
        });
    }

    match state.sizing {
        HeatmapSizingMetric::Equal => {
            for it in &mut items {
                it.value = 1.0;
            }
        }
        HeatmapSizingMetric::Volume24h => {
            let min_vol = items
                .iter()
                .filter_map(|it| it.volume_24h.filter(|v| v.is_finite() && *v > 0.0))
                .fold(f64::INFINITY, f64::min);
            let fallback = if min_vol.is_finite() { min_vol } else { 1.0 };
            for it in &mut items {
                it.value = it
                    .volume_24h
                    .filter(|v| v.is_finite() && *v > 0.0)
                    .unwrap_or(fallback);
            }
        }
        HeatmapSizingMetric::Rank => {
            let mut ranks: HashMap<String, usize> = HashMap::new();
            let mut by_cat: BTreeMap<String, Vec<(String, f64)>> = BTreeMap::new();
            for it in &items {
                let score = it
                    .market_cap
                    .unwrap_or_else(|| it.volume_24h.unwrap_or(it.value));
                by_cat
                    .entry(it.category.clone())
                    .or_default()
                    .push((it.symbol.clone(), score));
            }
            for list in by_cat.values_mut() {
                list.sort_by(|a, b| {
                    b.1.partial_cmp(&a.1)
                        .unwrap_or(std::cmp::Ordering::Equal)
                        .then_with(|| a.0.cmp(&b.0))
                });
                for (idx, (sym, _)) in list.iter().enumerate() {
                    ranks.insert(sym.clone(), idx);
                }
            }
            for it in &mut items {
                let raw = it.market_cap.unwrap_or(it.value);
                if raw > 1.0 {
                    it.value = raw.powf(0.62);
                } else {
                    let rank = *ranks.get(&it.symbol).unwrap_or(&0) as f64;
                    it.value = 1.0 / (1.0 + rank).powf(1.15);
                }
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

pub fn compute_squarified_treemap_raw(
    items: &[FullHeatmapItem],
    width: f32,
    height: f32,
) -> Vec<FullTreemapNode> {
    if items.is_empty() || width <= 0.0 || height <= 0.0 {
        return Vec::new();
    }

    let mut sorted: Vec<FullHeatmapItem> = items
        .iter()
        .filter(|it| it.value.is_finite() && it.value > 0.0)
        .cloned()
        .collect();
    if sorted.is_empty() {
        return Vec::new();
    }
    sorted.sort_by(|a, b| {
        b.value
            .partial_cmp(&a.value)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.symbol.cmp(&b.symbol))
    });

    let total_val: f64 = sorted.iter().map(|it| it.value).sum();
    let total_area = (width as f64) * (height as f64);
    let areas: Vec<(FullHeatmapItem, f64)> = sorted
        .into_iter()
        .map(|it| {
            let area = (it.value / total_val.max(1e-9)) * total_area;
            (it, area)
        })
        .collect();

    #[derive(Clone, Copy)]
    struct WorkRect {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    }

    fn worst_ratio(row: &[(FullHeatmapItem, f64)], side: f64) -> f64 {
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
        row: &[(FullHeatmapItem, f64)],
        rect: WorkRect,
        out: &mut Vec<FullTreemapNode>,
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
                    (rect.x + rect.w - cur_x).max(0.0)
                } else {
                    area / thickness
                };
                out.push(FullTreemapNode {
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
                    (rect.y + rect.h - cur_y).max(0.0)
                } else {
                    area / thickness
                };
                out.push(FullTreemapNode {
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
    let mut current_row: Vec<(FullHeatmapItem, f64)> = Vec::new();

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

pub fn compute_spiral_treemap(
    items: &[FullHeatmapItem],
    width: f32,
    height: f32,
) -> Vec<FullTreemapNode> {
    if items.is_empty() || width <= 0.0 || height <= 0.0 {
        return Vec::new();
    }
    let mut sorted: Vec<FullHeatmapItem> = items
        .iter()
        .filter(|it| it.value.is_finite() && it.value > 0.0)
        .cloned()
        .collect();
    if sorted.is_empty() {
        return Vec::new();
    }
    sorted.sort_by(|a, b| {
        b.value
            .partial_cmp(&a.value)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.symbol.cmp(&b.symbol))
    });

    let mut nodes = Vec::with_capacity(sorted.len());
    let mut rx = 0.0_f32;
    let mut ry = 0.0_f32;
    let mut rw = width;
    let mut rh = height;
    let mut index = 0usize;
    let mut turn = 0usize;

    while index < sorted.len() && rw > 0.0 && rh > 0.0 {
        if sorted.len() - index <= 8 || rw.min(rh) < 48.0 {
            for mut tail_node in compute_squarified_treemap_raw(&sorted[index..], rw, rh) {
                tail_node.x += rx;
                tail_node.y += ry;
                nodes.push(tail_node);
            }
            break;
        }

        let vertical = turn % 2 == 0;
        let span = if vertical { rh } else { rw };
        let remaining_weight: f64 = sorted[index..].iter().map(|it| it.value).sum();
        let mut count = 1usize;
        while count < 6 && index + count < sorted.len().saturating_sub(8) {
            let weight: f64 = sorted[index..index + count].iter().map(|it| it.value).sum();
            let thickness =
                (weight / remaining_weight.max(1e-9)) * (if vertical { rw } else { rh }) as f64;
            if (span as f64) * (sorted[index + count - 1].value / weight.max(1e-9))
                <= thickness * 1.5
            {
                break;
            }
            count += 1;
        }

        let strip = &sorted[index..index + count];
        let weight: f64 = strip.iter().map(|it| it.value).sum();
        let thickness = ((weight / remaining_weight.max(1e-9))
            * (if vertical { rw } else { rh }) as f64) as f32;
        let mut offset = 0.0_f32;

        for (i, item) in strip.iter().enumerate() {
            let length = if i + 1 == strip.len() {
                (span - offset).max(0.0)
            } else {
                span * ((item.value / weight.max(1e-9)) as f32)
            };
            let x = match turn % 4 {
                0 => rx,
                2 => rx + rw - thickness,
                1 => rx + offset,
                _ => rx + rw - offset - length,
            };
            let y = match turn % 4 {
                1 => ry,
                3 => ry + rh - thickness,
                0 => ry + offset,
                _ => ry + rh - offset - length,
            };
            nodes.push(FullTreemapNode {
                item: item.clone(),
                x,
                y,
                width: (if vertical { thickness } else { length }).max(1.0),
                height: (if vertical { length } else { thickness }).max(1.0),
            });
            offset += length;
        }

        match turn % 4 {
            0 => {
                rx += thickness;
                rw = (rw - thickness).max(0.0);
            }
            1 => {
                ry += thickness;
                rh = (rh - thickness).max(0.0);
            }
            2 => {
                rw = (rw - thickness).max(0.0);
            }
            _ => {
                rh = (rh - thickness).max(0.0);
            }
        }
        index += count;
        turn += 1;
    }

    nodes
}

pub fn compute_grouped_heatmap_layout(
    items: &[FullHeatmapItem],
    width: f32,
    height: f32,
    mode: HeatmapLayoutMode,
) -> (Vec<MarketGroupRect>, Vec<FullTreemapNode>) {
    if items.is_empty() || width <= 0.0 || height <= 0.0 {
        return (Vec::new(), Vec::new());
    }

    let mut by_category: BTreeMap<String, Vec<FullHeatmapItem>> = BTreeMap::new();
    for item in items {
        by_category
            .entry(item.category.clone())
            .or_default()
            .push(item.clone());
    }

    let parent_items: Vec<FullHeatmapItem> = by_category
        .iter()
        .map(|(cat, list)| FullHeatmapItem {
            symbol: cat.clone(),
            name: group_label(cat).to_string(),
            category: cat.clone(),
            value: list
                .iter()
                .map(|it| it.value)
                .filter(|v| v.is_finite() && *v > 0.0)
                .sum::<f64>()
                .max(1e-6),
            price: None,
            change_pct: None,
            volume_24h: None,
            market_cap: None,
        })
        .collect();

    let parent_rects = compute_squarified_treemap_raw(&parent_items, width, height);
    let mut groups = Vec::with_capacity(parent_rects.len());
    let mut nodes = Vec::with_capacity(items.len());

    for parent in parent_rects {
        let Some(cat_items) = by_category.get(&parent.item.symbol) else {
            continue;
        };
        let inset = 3.0_f32;
        let header = if parent.height >= 62.0 {
            24.0
        } else if parent.height >= 34.0 {
            16.0
        } else {
            0.0
        };
        let inner_w = (parent.width - inset * 2.0).max(0.0);
        let inner_h = (parent.height - header - inset * 2.0).max(0.0);

        groups.push(MarketGroupRect {
            category: parent.item.symbol.clone(),
            label: parent.item.name.clone(),
            x: parent.x,
            y: parent.y,
            width: parent.width,
            height: parent.height,
            count: cat_items.len(),
        });

        if inner_w <= 1.0 || inner_h <= 1.0 {
            continue;
        }

        let inner_nodes = match mode {
            HeatmapLayoutMode::Spiral => compute_spiral_treemap(cat_items, inner_w, inner_h),
            HeatmapLayoutMode::Squarified => {
                compute_squarified_treemap_raw(cat_items, inner_w, inner_h)
            }
        };
        for mut n in inner_nodes {
            n.x += parent.x + inset;
            n.y += parent.y + header + inset;
            nodes.push(n);
        }
    }

    (groups, nodes)
}

pub fn highcharts_tile_colors(change_pct: Option<f64>, theme: &OrcaTheme) -> (Color32, Color32) {
    let rgb = |r: u8, g: u8, b: u8| Color32::from_rgb(r, g, b);
    let is_light = theme.resolved() == ResolvedTheme::Light;
    let Some(p) = change_pct.filter(|v| v.is_finite()) else {
        return if is_light {
            (rgb(0xe5, 0xdf, 0xd4), rgb(0x29, 0x25, 0x24))
        } else {
            (rgb(0x2a, 0x2e, 0x39), rgb(0xd1, 0xd4, 0xdc))
        };
    };
    if p == 0.0 {
        return if is_light {
            (rgb(0xe5, 0xdf, 0xd4), rgb(0x29, 0x25, 0x24))
        } else {
            (rgb(0x2a, 0x2e, 0x39), rgb(0xd1, 0xd4, 0xdc))
        };
    }
    if p <= -3.5 {
        (rgb(0x99, 0x00, 0x00), Color32::WHITE)
    } else if p <= -2.5 {
        (rgb(0xb3, 0x00, 0x00), Color32::WHITE)
    } else if p <= -1.5 {
        (rgb(0xd6, 0x16, 0x16), Color32::WHITE)
    } else if p <= -0.5 {
        (rgb(0xe5, 0x2b, 0x2b), Color32::WHITE)
    } else if p < 0.0 {
        (rgb(0x9b, 0x33, 0x33), Color32::WHITE)
    } else if p < 0.5 {
        (rgb(0x27, 0x6d, 0x42), Color32::WHITE)
    } else if p < 1.5 {
        (rgb(0x2a, 0x9e, 0x48), Color32::WHITE)
    } else if p < 2.5 {
        (rgb(0x23, 0x8b, 0x3c), Color32::WHITE)
    } else {
        (rgb(0x29, 0xa3, 0x29), Color32::WHITE)
    }
}

const LEGEND_STOPS: [(f64, Color32); 11] = [
    (-4.0, Color32::from_rgb(0x99, 0x00, 0x00)),
    (-3.0, Color32::from_rgb(0xb3, 0x00, 0x00)),
    (-2.0, Color32::from_rgb(0xd6, 0x16, 0x16)),
    (-1.0, Color32::from_rgb(0xe5, 0x2b, 0x2b)),
    (-0.1, Color32::from_rgb(0x9b, 0x33, 0x33)),
    (0.0, Color32::from_rgb(0x2a, 0x2e, 0x39)),
    (0.1, Color32::from_rgb(0x27, 0x6d, 0x42)),
    (1.0, Color32::from_rgb(0x2a, 0x9e, 0x48)),
    (2.0, Color32::from_rgb(0x23, 0x8b, 0x3c)),
    (3.0, Color32::from_rgb(0x29, 0xa3, 0x29)),
    (4.0, Color32::from_rgb(0x29, 0xa3, 0x29)),
];

fn format_tile_price(price: f64, category: &str) -> String {
    if category == "stocks_idx" {
        return format!("{:.0}", price.round());
    }
    crate::shell::format_price(price)
}

fn format_compact_cap(val: f64) -> String {
    if !val.is_finite() || val <= 0.0 {
        return "—".to_string();
    }
    if val >= 1e12 {
        format!("{:.2}T", val / 1e12)
    } else if val >= 1e9 {
        format!("{:.2}B", val / 1e9)
    } else if val >= 1e6 {
        format!("{:.2}M", val / 1e6)
    } else if val >= 1e3 {
        format!("{:.1}K", val / 1e3)
    } else {
        format!("{val:.2}")
    }
}

fn heat_pill_btn<'a>(theme: &OrcaTheme, label: &'a str, active: bool) -> Button<'a> {
    let (fg, bg, border) = if active {
        (theme.on_accent(), theme.accent(), theme.accent())
    } else {
        (theme.text_2(), theme.bar(), theme.line())
    };
    Button::new(
        RichText::new(label)
            .size(10.0)
            .monospace()
            .strong()
            .color(fg),
    )
    .fill(bg)
    .stroke(Stroke::new(1.0, border))
    .corner_radius(CornerRadius::same(2))
    .min_size(vec2(30.0, 20.0))
}

#[allow(clippy::too_many_arguments)]
pub fn render_heatmap_view(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    state: &mut HeatmapViewState,
    watchlist_rows: &[WatchlistRow],
    daily_cache: &HashMap<String, DailyChangeCacheEntry>,
    ticks: &HashMap<String, MarketTick>,
    catalog_symbols: &[String],
    active_symbol: &str,
    logos: &mut SymbolLogoCache,
) -> Vec<HeatmapViewAction> {
    let mut actions = Vec::new();
    let items = build_heatmap_items(
        state,
        watchlist_rows,
        daily_cache,
        ticks,
        catalog_symbols,
        active_symbol,
    );

    let mut advancing = 0usize;
    let mut declining = 0usize;
    let mut unavailable = 0usize;
    for item in &items {
        match item.change_pct.filter(|c| c.is_finite()) {
            Some(c) if c > 0.0 => advancing += 1,
            Some(c) if c < 0.0 => declining += 1,
            _ => unavailable += 1,
        }
    }

    // Row 1: Top Toolbar
    let bar_h = 30.0;
    let bar_w = ui.available_width().max(1.0);
    let (bar_rect, _) = ui.allocate_exact_size(vec2(bar_w, bar_h), Sense::hover());
    ui.painter()
        .rect_filled(bar_rect, CornerRadius::ZERO, theme.bar());
    ui.painter().line_segment(
        [bar_rect.left_bottom(), bar_rect.right_bottom()],
        Stroke::new(1.0, theme.line()),
    );

    let mut bar_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("f3_heatmap_toolbar")
            .max_rect(bar_rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    bar_ui.set_clip_rect(bar_rect.intersect(ui.clip_rect()));
    bar_ui.spacing_mut().item_spacing.x = 8.0;
    bar_ui.add_space(6.0);
    render_code_badge(&mut bar_ui, theme, "HEAT", 22.0, theme.accent());
    bar_ui.label(
        RichText::new("MARKET HEATMAP")
            .size(11.5)
            .strong()
            .monospace()
            .color(theme.text()),
    );
    bar_ui.label(
        RichText::new(format!("▲ {advancing}"))
            .size(10.0)
            .strong()
            .monospace()
            .color(theme.up()),
    );
    bar_ui.label(
        RichText::new(format!("▼ {declining}"))
            .size(10.0)
            .strong()
            .monospace()
            .color(theme.down()),
    );
    bar_ui.label(
        RichText::new(format!("N/A {unavailable}"))
            .size(10.0)
            .monospace()
            .color(theme.muted()),
    );

    bar_ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.add_space(8.0);
        ui.spacing_mut().item_spacing.x = 6.0;

        Frame::NONE
            .fill(theme.bg())
            .stroke(Stroke::new(1.0, theme.line()))
            .corner_radius(CornerRadius::same(2))
            .inner_margin(Margin::symmetric(5, 2))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if !state.search.is_empty()
                        && ui
                            .add(
                                Button::new(
                                    RichText::new("×")
                                        .size(10.5)
                                        .monospace()
                                        .color(theme.muted()),
                                )
                                .fill(Color32::TRANSPARENT)
                                .stroke(Stroke::NONE),
                            )
                            .clicked()
                    {
                        state.search.clear();
                    }
                    ui.add(
                        TextEdit::singleline(&mut state.search)
                            .frame(Frame::NONE)
                            .desired_width(115.0)
                            .hint_text("Search symbol…")
                            .font(FontId::monospace(10.0)),
                    );
                });
            });

        egui::ComboBox::from_id_salt("f3_heatmap_sizing_combo")
            .selected_text(RichText::new(state.sizing.label()).size(10.0).monospace())
            .width(98.0)
            .show_ui(ui, |ui| {
                for opt in HeatmapSizingMetric::ALL {
                    ui.selectable_value(&mut state.sizing, opt, opt.label());
                }
            });

        egui::ComboBox::from_id_salt("f3_heatmap_layout_combo")
            .selected_text(RichText::new(state.layout.label()).size(10.0).monospace())
            .width(116.0)
            .show_ui(ui, |ui| {
                for opt in HeatmapLayoutMode::ALL {
                    ui.selectable_value(&mut state.layout, opt, opt.label());
                }
            });
    });

    // Row 2: Filter Pills & Color Legend Strip
    Frame::NONE
        .fill(theme.bar_2())
        .stroke(Stroke::new(1.0, theme.line()))
        .inner_margin(Margin::symmetric(10, 5))
        .show(ui, |ui| {
            let strip_w = ui.available_width().max(1.0);
            ui.set_width(strip_w);
            ui.set_max_width(strip_w);
            ui.spacing_mut().item_spacing.y = 4.0;

            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(5.0, 4.0);
                for filter in HeatmapMarketFilter::ALL {
                    let active = state.filter == filter;
                    if ui.add(heat_pill_btn(theme, filter.label(), active)).clicked() {
                        state.filter = filter;
                        state.focused_group = None;
                        state.zoom = 1.0;
                        state.pan = Vec2::ZERO;
                    }
                }
                if let Some(focused) = state.focused_group.clone() {
                    let lbl = format!("All markets / {} ×", group_label(&focused));
                    if ui.add(heat_pill_btn(theme, &lbl, true)).clicked() {
                        state.focused_group = None;
                        state.zoom = 1.0;
                        state.pan = Vec2::ZERO;
                    }
                }
            });

            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 3.0);
                ui.label(
                    RichText::new("24h Change:")
                        .size(9.5)
                        .monospace()
                        .color(theme.muted()),
                );
                let is_light = theme.resolved() == ResolvedTheme::Light;
                for (val, col) in LEGEND_STOPS {
                    let bg = if val == 0.0 && is_light {
                        Color32::from_rgb(0xe5, 0xdf, 0xd4)
                    } else {
                        col
                    };
                    let fg = if val == 0.0 {
                        if is_light {
                            Color32::from_rgb(0x29, 0x25, 0x24)
                        } else {
                            Color32::from_rgb(0xd1, 0xd4, 0xdc)
                        }
                    } else {
                        Color32::WHITE
                    };
                    let txt = if val > 0.0 {
                        format!("+{val}%")
                    } else {
                        format!("{val}%")
                    };
                    Frame::NONE
                        .fill(bg)
                        .corner_radius(CornerRadius::same(2))
                        .inner_margin(Margin::symmetric(5, 1))
                        .show(ui, |ui| {
                            ui.label(RichText::new(txt).size(9.0).strong().monospace().color(fg));
                        });
                }
                let (na_bg, na_fg) = highcharts_tile_colors(None, theme);
                Frame::NONE
                    .fill(na_bg)
                    .corner_radius(CornerRadius::same(2))
                    .inner_margin(Margin::symmetric(5, 1))
                    .show(ui, |ui| {
                        ui.label(RichText::new("N/A").size(9.0).monospace().color(na_fg));
                    });
            });
        });

    ui.add_space(4.0);

    // Row 3: Treemap Canvas
    let canvas_w = ui.available_width().floor().max(240.0);
    let canvas_h = ui.available_height().floor().max(220.0);
    let (canvas_rect, response) =
        ui.allocate_exact_size(vec2(canvas_w, canvas_h), Sense::click_and_drag());
    ui.painter()
        .rect_filled(canvas_rect, CornerRadius::ZERO, theme.bg());

    if items.is_empty() {
        ui.painter().text(
            canvas_rect.center(),
            Align2::CENTER_CENTER,
            "No instruments match the active market filter or search query.",
            FontId::monospace(11.5),
            theme.muted(),
        );
        return actions;
    }

    let zoom_rect = Rect::from_min_size(
        Pos2::new(
            (canvas_rect.right() - 44.0).max(canvas_rect.left() + 4.0),
            (canvas_rect.bottom() - 122.0).max(canvas_rect.top() + 4.0),
        ),
        vec2(34.0, 110.0),
    );
    let pointer_pos = response.hover_pos();
    let over_zoom = pointer_pos.is_some_and(|p| zoom_rect.contains(p));

    if response.hovered() && !over_zoom {
        let scroll_y = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll_y.abs() > 0.1 {
            state.zoom = (state.zoom * (1.0 + scroll_y * 0.002)).clamp(0.5, 3.0);
        }
        crate::shell::consume_scroll_if_hovered(ui, canvas_rect);
    }
    if response.dragged() && state.zoom > 1.0 && !over_zoom {
        state.pan += response.drag_delta();
    }
    if state.zoom <= 1.0 {
        state.pan = Vec2::ZERO;
    } else {
        let max_pan_x = (canvas_w * (state.zoom - 1.0)).max(0.0);
        let max_pan_y = (canvas_h * (state.zoom - 1.0)).max(0.0);
        state.pan.x = state.pan.x.clamp(-max_pan_x, 0.0);
        state.pan.y = state.pan.y.clamp(-max_pan_y, 0.0);
    }

    let (groups, nodes) = compute_grouped_heatmap_layout(&items, canvas_w, canvas_h, state.layout);
    let painter = ui.painter_at(canvas_rect);

    let transform_rect = |x: f32, y: f32, w: f32, h: f32| -> Rect {
        Rect::from_min_size(
            canvas_rect.min + vec2(x, y) * state.zoom + state.pan,
            vec2(w, h) * state.zoom,
        )
    };

    // Draw group boundaries and reserve clickable group header rects
    let mut clicked_group: Option<String> = None;
    let mut header_hit_rects: Vec<Rect> = Vec::new();
    let clicked = response.clicked() && !over_zoom;

    for group in &groups {
        let grect = transform_rect(group.x, group.y, group.width, group.height);
        if !grect.intersects(canvas_rect) {
            continue;
        }
        let clipped_group = grect.intersect(canvas_rect);
        let gp = painter.with_clip_rect(clipped_group);
        gp.rect_filled(grect, CornerRadius::ZERO, theme.panel());
        gp.rect_stroke(
            grect,
            CornerRadius::ZERO,
            Stroke::new(1.5, theme.line()),
            egui::StrokeKind::Inside,
        );

        let raw_hdr_h = if group.height >= 62.0 {
            24.0
        } else if group.height >= 34.0 {
            16.0
        } else {
            0.0
        };
        if raw_hdr_h > 0.0 && grect.width() >= 72.0 {
            let hdr_h = (raw_hdr_h * state.zoom).clamp(14.0, 28.0);
            let hdr_rect = Rect::from_min_size(
                Pos2::new(grect.left() + 3.0, grect.top() + 2.0),
                vec2((grect.width() - 6.0).max(1.0), hdr_h),
            )
            .intersect(canvas_rect);
            if hdr_rect.width() > 20.0 && hdr_rect.height() > 10.0 {
                let hdr_hovered =
                    !over_zoom && pointer_pos.is_some_and(|p| hdr_rect.contains(p));
                if hdr_hovered {
                    painter.rect_filled(hdr_rect, CornerRadius::same(2), theme.bar());
                    if clicked {
                        clicked_group = Some(group.category.clone());
                    }
                }
                let lbl = format!("{} ({})", group.label, group.count);
                painter.with_clip_rect(hdr_rect).text(
                    Pos2::new(hdr_rect.left() + 4.0, hdr_rect.center().y),
                    Align2::LEFT_CENTER,
                    lbl,
                    FontId::monospace((10.5 * state.zoom).clamp(9.0, 12.5)),
                    if hdr_hovered {
                        theme.accent()
                    } else {
                        theme.text()
                    },
                );
                header_hit_rects.push(hdr_rect);
            }
        }
    }

    let over_group_header = pointer_pos.is_some_and(|p| header_hit_rects.iter().any(|r| r.contains(p)));
    let mut hovered_node: Option<FullHeatmapItem> = None;
    let mut visible_logo_symbols: Vec<String> = Vec::new();
    let mut stale_daily_symbols: Vec<String> = Vec::new();

    for node in &nodes {
        let raw_rect = transform_rect(node.x, node.y, node.width, node.height);
        if !raw_rect.intersects(canvas_rect) {
            continue;
        }
        let tile_rect = raw_rect.intersect(canvas_rect);
        if tile_rect.width() <= 1.0 || tile_rect.height() <= 1.0 {
            continue;
        }

        if stale_daily_symbols.len() < 60 {
            let needs_daily = match find_daily_entry(daily_cache, &node.item.symbol) {
                None => true,
                Some(entry) => {
                    let ttl = if entry.ok {
                        DAILY_CACHE_TTL
                    } else {
                        DAILY_CACHE_RETRY_TTL
                    };
                    entry.fetched_at.elapsed() >= ttl
                }
            };
            if needs_daily {
                stale_daily_symbols.push(node.item.symbol.clone());
            }
        }

        let is_hovered = !over_zoom
            && !over_group_header
            && pointer_pos.is_some_and(|p| tile_rect.contains(p));
        let is_selected = node.item.symbol.eq_ignore_ascii_case(active_symbol);
        let (base_bg, fg) = highcharts_tile_colors(node.item.change_pct, theme);
        let bg = if is_hovered {
            Color32::from_rgb(
                base_bg.r().saturating_add(24),
                base_bg.g().saturating_add(24),
                base_bg.b().saturating_add(24),
            )
        } else {
            base_bg
        };

        let tp = painter.with_clip_rect(tile_rect);
        tp.rect_filled(tile_rect, CornerRadius::ZERO, bg);
        tp.rect_stroke(
            tile_rect,
            CornerRadius::ZERO,
            Stroke::new(
                if is_hovered || is_selected { 2.0 } else { 1.0 },
                if is_hovered || is_selected {
                    theme.accent()
                } else {
                    theme.bg()
                },
            ),
            egui::StrokeKind::Inside,
        );

        let min_dim = tile_rect.width().min(tile_rect.height());
        let disp_sym = if tile_rect.width() < 56.0 {
            node.item
                .symbol
                .strip_suffix("USDT")
                .unwrap_or(&node.item.symbol)
        } else {
            node.item.symbol.as_str()
        };

        if min_dim >= 36.0 {
            let show_logo = min_dim >= 46.0;
            let logo_sz = if min_dim >= 52.0 {
                (min_dim * 0.28).floor().clamp(16.0, 34.0)
            } else {
                (min_dim - 18.0).clamp(14.0, 20.0)
            };
            if show_logo {
                visible_logo_symbols.push(node.item.symbol.clone());
            }

            let sym_sz = (min_dim / 6.5).clamp(9.0, 14.0);
            let sub_sz = (sym_sz * 0.85).clamp(8.0, 11.5);
            let show_price = min_dim >= 56.0 && node.item.price.is_some();
            let gap = 2.0_f32;
            let total_h = (if show_logo { logo_sz + gap } else { 0.0 })
                + sym_sz * 1.15
                + (if show_price { sub_sz * 1.1 + gap } else { 0.0 })
                + sub_sz * 1.1
                + gap;

            let mut cur_y = tile_rect.center().y - total_h * 0.5;
            let cx = tile_rect.center().x;

            if show_logo {
                let logo_cy = cur_y + logo_sz * 0.5;
                let r = logo_sz * 0.5;
                tp.circle_filled(Pos2::new(cx, logo_cy + 1.0), r, Color32::from_black_alpha(70));
                if let Some(tex) = logos.texture_for(&node.item.symbol) {
                    let logo_rect = Rect::from_center_size(Pos2::new(cx, logo_cy), vec2(logo_sz, logo_sz));
                    tp.image(
                        tex.id(),
                        logo_rect,
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                } else {
                    let (badge_bg, initials) = fallback_logo_badge(&node.item.symbol);
                    tp.circle_filled(Pos2::new(cx, logo_cy), r, badge_bg);
                    tp.circle_stroke(
                        Pos2::new(cx, logo_cy),
                        r,
                        Stroke::new(0.8, Color32::from_white_alpha(95)),
                    );
                    tp.text(
                        Pos2::new(cx, logo_cy),
                        Align2::CENTER_CENTER,
                        initials,
                        FontId::proportional((logo_sz * 0.45).max(7.5)),
                        Color32::WHITE,
                    );
                }
                cur_y += logo_sz + gap;
            }

            tp.text(
                Pos2::new(cx, cur_y + sym_sz * 0.55),
                Align2::CENTER_CENTER,
                disp_sym,
                FontId::monospace(sym_sz),
                fg,
            );
            cur_y += sym_sz * 1.15 + gap;

            if show_price {
                if let Some(price) = node.item.price {
                    tp.text(
                        Pos2::new(cx, cur_y + sub_sz * 0.55),
                        Align2::CENTER_CENTER,
                        format_tile_price(price, &node.item.category),
                        FontId::monospace(sub_sz),
                        fg,
                    );
                    cur_y += sub_sz * 1.1 + gap;
                }
            }

            let chg_txt = match node.item.change_pct.filter(|c| c.is_finite()) {
                Some(c) => format!("{c:+.2}%"),
                None => "N/A".to_string(),
            };
            tp.text(
                Pos2::new(cx, cur_y + sub_sz * 0.55),
                Align2::CENTER_CENTER,
                chg_txt,
                FontId::monospace(sub_sz),
                fg,
            );
        } else if tile_rect.width() >= 20.0 && tile_rect.height() >= 14.0 {
            tp.text(
                tile_rect.center(),
                Align2::CENTER_CENTER,
                disp_sym,
                FontId::monospace(8.5),
                fg,
            );
        }

        if is_hovered {
            hovered_node = Some(node.item.clone());
            if clicked {
                actions.push(HeatmapViewAction::SelectSymbol(node.item.symbol.clone()));
            }
        }
    }

    if let Some(cat) = clicked_group {
        state.focused_group = Some(cat);
        state.zoom = 1.0;
        state.pan = Vec2::ZERO;
    }

    let missing_logos = logos.request_missing(visible_logo_symbols.iter().map(String::as_str));
    if !missing_logos.is_empty() {
        actions.push(HeatmapViewAction::FetchSymbolLogos(missing_logos));
    }
    if !stale_daily_symbols.is_empty() {
        actions.push(HeatmapViewAction::EnqueueDailyChanges(stale_daily_symbols));
    }

    if let Some(item) = hovered_node {
        response.on_hover_ui_at_pointer(|ui| {
            ui.set_max_width(240.0);
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.label(
                RichText::new(format!("{} · {}", item.symbol, item.name))
                    .size(11.0)
                    .strong()
                    .color(theme.text()),
            );
            ui.separator();
            if let Some(p) = item.price {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Price:").size(10.0).color(theme.muted()));
                    ui.label(
                        RichText::new(format_tile_price(p, &item.category))
                            .size(10.5)
                            .strong()
                            .monospace()
                            .color(theme.text()),
                    );
                });
            }
            ui.horizontal(|ui| {
                ui.label(RichText::new("24h Change:").size(10.0).color(theme.muted()));
                let (txt, col) = match item.change_pct.filter(|c| c.is_finite()) {
                    Some(c) if c > 0.0 => (format!("{c:+.2}%"), theme.up()),
                    Some(c) if c < 0.0 => (format!("{c:+.2}%"), theme.down()),
                    Some(c) => (format!("{c:+.2}%"), theme.text_2()),
                    None => ("N/A".to_string(), theme.muted()),
                };
                ui.label(RichText::new(txt).size(10.5).strong().monospace().color(col));
            });
            if let Some(cap) = item.market_cap {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Market Cap:").size(10.0).color(theme.muted()));
                    let unit = if item.category == "stocks_idx" {
                        "T IDR"
                    } else {
                        "B USD"
                    };
                    ui.label(
                        RichText::new(format!("{cap:.1}{unit}"))
                            .size(10.0)
                            .monospace()
                            .color(theme.text_2()),
                    );
                });
            }
            if let Some(vol) = item.volume_24h {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Volume 24h:").size(10.0).color(theme.muted()));
                    ui.label(
                        RichText::new(format_compact_cap(vol))
                            .size(10.0)
                            .monospace()
                            .color(theme.text_2()),
                    );
                });
            }
            ui.label(
                RichText::new("Click to open live chart (F2)")
                    .size(9.5)
                    .monospace()
                    .color(theme.accent()),
            );
        });
    }

    // Floating Zoom Controls (bottom-right)
    let mut zoom_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("f3_heatmap_zoom")
            .max_rect(zoom_rect)
            .layout(Layout::top_down(Align::Center)),
    );
    zoom_ui.set_clip_rect(zoom_rect.intersect(ui.clip_rect()));
    Frame::NONE
        .fill(theme.bar())
        .stroke(Stroke::new(1.0, theme.line()))
        .corner_radius(CornerRadius::same(3))
        .inner_margin(Margin::same(3))
        .show(&mut zoom_ui, |ui| {
            ui.spacing_mut().item_spacing.y = 3.0;
            let z_btn = |lbl: &str| {
                Button::new(
                    RichText::new(lbl)
                        .size(10.0)
                        .monospace()
                        .strong()
                        .color(theme.text()),
                )
                .fill(theme.panel())
                .stroke(Stroke::new(1.0, theme.line_2()))
                .corner_radius(CornerRadius::same(2))
                .min_size(vec2(26.0, 22.0))
            };
            if ui.add(z_btn("+")).on_hover_text("Zoom in").clicked() {
                state.zoom = (state.zoom + 0.25).min(3.0);
            }
            ui.label(
                RichText::new(format!("{:.0}%", state.zoom * 100.0))
                    .size(8.5)
                    .monospace()
                    .color(theme.muted()),
            );
            if ui.add(z_btn("-")).on_hover_text("Zoom out").clicked() {
                state.zoom = (state.zoom - 0.25).max(0.5);
            }
            if ui.add(z_btn("RST")).on_hover_text("Reset view").clicked() {
                state.zoom = 1.0;
                state.pan = Vec2::ZERO;
            }
        });

    actions
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push_shape_texts(shape: &egui::epaint::Shape, out: &mut Vec<(String, Rect)>) {
        match shape {
            egui::epaint::Shape::Vec(list) => {
                for child in list {
                    push_shape_texts(child, out);
                }
            }
            egui::epaint::Shape::Text(t) => {
                out.push((t.galley.text().to_string(), t.visual_bounding_rect()));
            }
            _ => {}
        }
    }

    fn collect_text_rects(shapes: &[egui::epaint::ClippedShape]) -> Vec<(String, Rect)> {
        let mut out = Vec::new();
        for clipped in shapes {
            push_shape_texts(&clipped.shape, &mut out);
        }
        out
    }

    #[test]
    fn spiral_and_grouped_treemap_partition_without_overlap_or_nan() {
        let state = HeatmapViewState::default();
        let items = build_heatmap_items(&state, &[], &HashMap::new(), &HashMap::new(), &[], "");
        assert!(items.len() > 100);

        for mode in [HeatmapLayoutMode::Spiral, HeatmapLayoutMode::Squarified] {
            let (groups, nodes) = compute_grouped_heatmap_layout(&items, 1200.0, 720.0, mode);
            assert!(!groups.is_empty(), "groups should not be empty for {mode:?}");
            assert!(!nodes.is_empty(), "nodes should not be empty for {mode:?}");

            for g in &groups {
                assert!(g.x.is_finite() && g.y.is_finite());
                assert!(g.width > 0.0 && g.height > 0.0);
                assert!(g.x >= -0.5 && g.y >= -0.5);
                assert!(g.x + g.width <= 1200.5 && g.y + g.height <= 720.5);
            }
            for n in &nodes {
                assert!(n.x.is_finite() && n.y.is_finite());
                assert!(n.width > 0.0 && n.height > 0.0);
                assert!(n.x >= -0.5 && n.y >= -0.5);
                assert!(n.x + n.width <= 1200.5 && n.y + n.height <= 720.5);
            }
        }
    }

    #[test]
    fn heatmap_view_renders_cleanly_without_horizontal_overflow() {
        let theme = OrcaTheme::default();
        let mut logos = SymbolLogoCache::new();
        let mut ticks = HashMap::new();
        ticks.insert(
            "NVDA".to_string(),
            MarketTick {
                s: "NVDA".to_string(),
                p: 145.25,
                chg24: Some(3.45),
                t: 1_700_000_000_000,
                ..Default::default()
            },
        );
        ticks.insert(
            "BTCUSDT".to_string(),
            MarketTick {
                s: "BTCUSDT".to_string(),
                p: 95_000.0,
                chg24: Some(-1.8),
                t: 1_700_000_000_000,
                ..Default::default()
            },
        );

        let configs = [
            (HeatmapMarketFilter::All, None),
            (HeatmapMarketFilter::Crypto, None),
            (HeatmapMarketFilter::Idx, None),
            (HeatmapMarketFilter::All, Some("stocks_us".to_string())),
        ];

        for (filter, focused) in configs {
            for vw in [1440.0_f32, 1280.0_f32, 960.0_f32, 760.0_f32] {
                let mut state = HeatmapViewState {
                    filter,
                    focused_group: focused.clone(),
                    ..Default::default()
                };
                let ctx = egui::Context::default();
                let mut inner_w_observed = 0.0_f32;
                let mut texts = Vec::new();
                for _ in 0..2 {
                    let input = egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            Pos2::ZERO,
                            vec2(vw, 820.0),
                        )),
                        ..Default::default()
                    };
                    let full_output = ctx.run_ui(input, |ui| {
                        egui::CentralPanel::default()
                            .frame(Frame::NONE.inner_margin(Margin::symmetric(10, 6)))
                            .show(ui, |ui| {
                                let _ = render_heatmap_view(
                                    ui,
                                    &theme,
                                    &mut state,
                                    &[],
                                    &HashMap::new(),
                                    &ticks,
                                    &[],
                                    "BTCUSDT",
                                    &mut logos,
                                );
                                inner_w_observed = ui.min_rect().width();
                            });
                    });
                    texts = collect_text_rects(&full_output.shapes);
                    full_output.drop_without_applying_deltas();
                }

                let budget = vw - 20.0;
                assert!(
                    inner_w_observed <= budget + 0.5,
                    "heatmap overflow at vw={vw}, filter={filter:?}: inner_w={inner_w_observed}, budget={budget}"
                );
                assert!(
                    texts.iter().any(|(t, _)| t.contains("MARKET HEATMAP")),
                    "missing MARKET HEATMAP header at vw={vw}"
                );
                if filter == HeatmapMarketFilter::All && focused.is_none() && vw >= 1280.0 {
                    assert!(texts.iter().any(|(t, _)| t.contains("US equities")));
                    assert!(texts.iter().any(|(t, _)| t.contains("Crypto")));
                    assert!(texts.iter().any(|(t, _)| t.contains("NVDA")));
                }
            }
        }
    }
}
