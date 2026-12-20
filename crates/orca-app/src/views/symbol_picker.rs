use std::collections::HashSet;

use egui_charts::model::{Instrument, SymbolType};

use crate::shell::PRIORITY_SYMBOLS;

const ISO_CURRENCIES: &[(&str, &str)] = &[
    ("USD", "US Dollar"),
    ("EUR", "Euro"),
    ("GBP", "British Pound"),
    ("JPY", "Japanese Yen"),
    ("CHF", "Swiss Franc"),
    ("AUD", "Australian Dollar"),
    ("NZD", "New Zealand Dollar"),
    ("CAD", "Canadian Dollar"),
    ("SGD", "Singapore Dollar"),
    ("HKD", "Hong Kong Dollar"),
    ("CNH", "Offshore Chinese Yuan"),
    ("CNY", "Chinese Yuan"),
    ("IDR", "Indonesian Rupiah"),
    ("KRW", "South Korean Won"),
    ("INR", "Indian Rupee"),
    ("MXN", "Mexican Peso"),
    ("ZAR", "South African Rand"),
    ("TRY", "Turkish Lira"),
    ("SEK", "Swedish Krona"),
    ("NOK", "Norwegian Krone"),
    ("DKK", "Danish Krone"),
    ("PLN", "Polish Zloty"),
    ("THB", "Thai Baht"),
    ("MYR", "Malaysian Ringgit"),
    ("PHP", "Philippine Peso"),
    ("BRL", "Brazilian Real"),
    ("HUF", "Hungarian Forint"),
    ("CZK", "Czech Koruna"),
];

const CRYPTO_NAMES: &[(&str, &str)] = &[
    ("BTC", "Bitcoin"),
    ("ETH", "Ethereum"),
    ("SOL", "Solana"),
    ("XRP", "XRP"),
    ("BNB", "BNB"),
    ("DOGE", "Dogecoin"),
    ("ADA", "Cardano"),
    ("AVAX", "Avalanche"),
    ("LINK", "Chainlink"),
    ("DOT", "Polkadot"),
    ("SUI", "Sui"),
    ("TON", "Toncoin"),
    ("ARB", "Arbitrum"),
    ("OP", "Optimism"),
    ("NEAR", "NEAR Protocol"),
    ("LTC", "Litecoin"),
    ("BCH", "Bitcoin Cash"),
    ("TRX", "TRON"),
    ("UNI", "Uniswap"),
    ("AAVE", "Aave"),
    ("APT", "Aptos"),
    ("SEI", "Sei"),
    ("INJ", "Injective"),
    ("TIA", "Celestia"),
    ("HYPE", "Hyperliquid"),
    ("PEPE", "Pepe"),
    ("SHIB", "Shiba Inu"),
    ("WIF", "dogwifhat"),
    ("RENDER", "Render"),
    ("FET", "Fetch.ai"),
    ("MATIC", "Polygon"),
    ("POL", "Polygon"),
    ("ATOM", "Cosmos"),
    ("FIL", "Filecoin"),
    ("ICP", "Internet Computer"),
];

const CRYPTO_USD_BASES: &[&str] = &[
    "BTC", "ETH", "SOL", "XRP", "BNB", "ADA", "DOGE", "LTC", "AVAX", "LINK", "DOT", "SUI", "TON",
];

const EQUITY_NAMES: &[(&str, &str)] = &[
    ("AAPL", "Apple Inc."),
    ("MSFT", "Microsoft Corp."),
    ("NVDA", "NVIDIA Corp."),
    ("AMZN", "Amazon.com Inc."),
    ("GOOGL", "Alphabet Inc."),
    ("GOOG", "Alphabet Inc."),
    ("META", "Meta Platforms Inc."),
    ("TSLA", "Tesla Inc."),
    ("AMD", "Advanced Micro Devices"),
    ("INTC", "Intel Corp."),
    ("NFLX", "Netflix Inc."),
    ("JPM", "JPMorgan Chase & Co."),
    ("BAC", "Bank of America Corp."),
    ("GS", "Goldman Sachs Group"),
    ("V", "Visa Inc."),
    ("MA", "Mastercard Inc."),
    ("DIS", "Walt Disney Co."),
    ("BABA", "Alibaba Group"),
    ("TSM", "Taiwan Semiconductor"),
    ("COIN", "Coinbase Global Inc."),
    ("MSTR", "Strategy (MicroStrategy)"),
    ("PLTR", "Palantir Technologies"),
    ("BBCA", "Bank Central Asia"),
];

fn lookup<'a>(table: &[(&'a str, &'a str)], key: &str) -> Option<&'a str> {
    table
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, value)| *value)
}

fn friendly_crypto_base(base: &str) -> &str {
    lookup(CRYPTO_NAMES, base).unwrap_or(base)
}

fn split_quote_suffix(pair: &str) -> (&str, Option<&'static str>) {
    for suffix in ["USDT", "USDC", "USD"] {
        if let Some(base) = pair.strip_suffix(suffix) {
            if !base.is_empty() {
                return (base, Some(suffix));
            }
        }
    }
    (pair, None)
}

fn classify_commodity(up: &str) -> Option<&'static str> {
    if up.starts_with("XAU") {
        return Some("Spot Gold / US Dollar");
    }
    if up.starts_with("XAG") {
        return Some("Spot Silver / US Dollar");
    }
    if up.starts_with("XPT") {
        return Some("Spot Platinum / US Dollar");
    }
    if up.starts_with("XPD") {
        return Some("Spot Palladium / US Dollar");
    }
    if matches!(up, "XTIUSD" | "WTI" | "USOIL") {
        return Some("WTI Crude Oil");
    }
    if matches!(up, "XBRUSD" | "BRENT" | "UKOIL") {
        return Some("Brent Crude Oil");
    }
    if matches!(up, "NAT.GAS" | "NATGAS" | "NGAS") {
        return Some("Natural Gas");
    }
    if matches!(up, "COPPER" | "XCUUSD") {
        return Some("Copper Futures");
    }
    const KEYWORDS: &[&str] = &[
        "CRUDE", "GOLD", "SILVER", "OIL", "WHEAT", "CORN", "COFFEE", "SUGAR", "COCOA", "COTTON",
    ];
    if KEYWORDS.iter().any(|kw| up.contains(kw)) {
        return Some("Global Commodity");
    }
    None
}

fn classify_index(up: &str) -> Option<&'static str> {
    let specific = match up {
        "FH_NAS100" | "NAS100" | "US100" | "USTEC" => Some("Nasdaq 100 Index"),
        "FH_SPX500" | "SPX500" | "SP500" | "US500" => Some("S&P 500 Index"),
        "FH_US30" | "US30" => Some("Dow Jones 30 Index"),
        "FH_GER40" | "GER40" | "DE40" | "DAX" => Some("DAX 40 Index"),
        "FH_UK100" | "UK100" | "FTSE" => Some("FTSE 100 Index"),
        "FH_JPN225" | "JPN225" | "JP225" | "NIKKEI" => Some("Nikkei 225 Index"),
        "FH_HK50" | "HK50" | "HSI" => Some("Hang Seng 50 Index"),
        "DXY" => Some("US Dollar Index (DXY)"),
        "VIX" => Some("CBOE Volatility Index"),
        "EU50" | "CAC40" | "ASX200" | "NIFTY" | "IHSG" | "JKSE" => Some("Market Index"),
        _ => None,
    };
    if specific.is_some() {
        return specific;
    }
    if up.starts_with("FH_") {
        return Some("Market Index");
    }
    None
}

fn is_bond_symbol(up: &str) -> bool {
    const BOND_KEYWORDS: &[&str] = &["BOND", "TREASURY", "BUND", "GILT", "YIELD", "T-NOTE"];
    if BOND_KEYWORDS.iter().any(|kw| up.contains(kw)) {
        return true;
    }
    matches!(
        up,
        "US10Y" | "US02Y" | "US05Y" | "US30Y" | "DE10Y" | "JP10Y" | "UK10Y"
    )
}

fn classify_symbol(raw: &str) -> (SymbolType, &'static str, String) {
    let up = raw.trim().to_ascii_uppercase();

    if let Some(pair) = up.strip_suffix("_PERP") {
        let (base, _) = split_quote_suffix(pair);
        let name = friendly_crypto_base(base);
        return (
            SymbolType::Crypto,
            "PIA PERP",
            format!("{name} Perpetual Futures"),
        );
    }

    if let Some(pair) = up.strip_suffix("_SPOT") {
        let (base, quote) = split_quote_suffix(pair);
        let name = friendly_crypto_base(base);
        let desc = match quote {
            Some(q) => format!("{name} / {q} Spot"),
            None => format!("{name} Spot"),
        };
        return (SymbolType::Crypto, "PIA SPOT", desc);
    }

    if let Some(desc) = classify_commodity(&up) {
        return (SymbolType::Commodity, "COMMODITIES", desc.to_string());
    }

    if let Some(desc) = classify_index(&up) {
        return (SymbolType::Index, "INDICES", desc.to_string());
    }

    if is_bond_symbol(&up) {
        let desc = if raw.contains(' ') {
            raw.trim().to_string()
        } else {
            "Government Bond / Yield".to_string()
        };
        return (SymbolType::Bond, "BONDS", desc);
    }

    if let Some((base, quote)) = up
        .strip_suffix("USDT")
        .map(|b| (b, "USDT"))
        .or_else(|| up.strip_suffix("USDC").map(|b| (b, "USDC")))
    {
        if !base.is_empty() {
            let name = friendly_crypto_base(base);
            return (SymbolType::Crypto, "PIA SPOT", format!("{name} / {quote}"));
        }
    }

    if let Some(base) = up.strip_suffix("USD") {
        if CRYPTO_USD_BASES.contains(&base) {
            let name = friendly_crypto_base(base);
            return (SymbolType::Crypto, "PIA SPOT", format!("{name} / USD"));
        }
    }

    if up.len() == 6 && up.bytes().all(|b| b.is_ascii_alphabetic()) {
        let (base_code, quote_code) = up.split_at(3);
        if base_code != quote_code {
            if let (Some(base_name), Some(quote_name)) = (
                lookup(ISO_CURRENCIES, base_code),
                lookup(ISO_CURRENCIES, quote_code),
            ) {
                return (
                    SymbolType::Forex,
                    "FOREX",
                    format!("{base_name} / {quote_name}"),
                );
            }
        }
    }

    let desc = lookup(EQUITY_NAMES, &up)
        .unwrap_or("Equity · PIA Catalog")
        .to_string();
    (SymbolType::Stock, "EQUITIES", desc)
}

/// Converts ORCA's loaded catalog symbols into categorized [`Instrument`] metadata
/// for `egui_charts::ui::top_toolbar::components::SymbolSearchDialog`.
pub fn build_instruments(symbols: &[String]) -> Vec<Instrument> {
    let mut seen = HashSet::new();
    let mut ordered = Vec::with_capacity(symbols.len());

    // Priority instruments first (preserving canonical PRIORITY_SYMBOLS order).
    for priority in PRIORITY_SYMBOLS {
        if let Some(matched) = symbols
            .iter()
            .find(|s| s.trim().eq_ignore_ascii_case(priority))
        {
            let clean = matched.trim();
            if !clean.is_empty() && seen.insert(clean.to_ascii_uppercase()) {
                ordered.push(clean.to_string());
            }
        }
    }

    // Remaining instruments sorted lexicographically without duplicates.
    let mut rest = Vec::new();
    for sym in symbols {
        let clean = sym.trim();
        if clean.is_empty() {
            continue;
        }
        if seen.insert(clean.to_ascii_uppercase()) {
            rest.push(clean.to_string());
        }
    }
    rest.sort_by(|a, b| a.to_ascii_uppercase().cmp(&b.to_ascii_uppercase()));
    ordered.extend(rest);

    ordered
        .into_iter()
        .map(|symbol| {
            let (kind, exchange, description) = classify_symbol(&symbol);
            Instrument::new(symbol.clone())
                .with_symbol_type(kind)
                .with_exchange(exchange)
                .with_description(description)
                .with_logo(crate::views::monitor::logos::symbol_logo_uri(&symbol))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_instruments_classifies_all_asset_classes_and_prioritizes_defaults() {
        let input: Vec<String> = vec![
            "AAPL",
            "eurusd",
            "EURUSD",
            "BTCUSDT_PERP",
            "ETHUSDT_SPOT",
            "SOLUSDT",
            "XAUUSD",
            "FH_NAS100",
            "20+ YEAR TREASURY BOND",
            "US10Y",
            "BTCUSDT_PERP",
            "",
        ]
        .into_iter()
        .map(str::to_string)
        .collect();

        let instruments = build_instruments(&input);
        // Priority symbols appear before alphabetical rest, and case-duplicates are dropped.
        assert_eq!(instruments[0].symbol, "BTCUSDT_PERP");
        assert_eq!(instruments[1].symbol, "XAUUSD");
        assert_eq!(instruments[2].symbol, "FH_NAS100");
        assert_eq!(instruments[3].symbol, "eurusd");

        let find = |sym: &str| {
            instruments
                .iter()
                .find(|i| i.symbol.eq_ignore_ascii_case(sym))
                .expect("instrument present")
        };

        let btc = find("BTCUSDT_PERP");
        assert_eq!(btc.symbol_type, Some(SymbolType::Crypto));
        assert_eq!(btc.exchange.as_deref(), Some("PIA PERP"));
        assert_eq!(btc.description.as_deref(), Some("Bitcoin Perpetual Futures"));
        assert_eq!(btc.logo.as_deref(), Some("orca-logo://BTCUSDT_PERP"));

        let eth = find("ETHUSDT_SPOT");
        assert_eq!(eth.symbol_type, Some(SymbolType::Crypto));
        assert_eq!(eth.exchange.as_deref(), Some("PIA SPOT"));
        assert_eq!(eth.description.as_deref(), Some("Ethereum / USDT Spot"));

        let sol = find("SOLUSDT");
        assert_eq!(sol.symbol_type, Some(SymbolType::Crypto));
        assert_eq!(sol.exchange.as_deref(), Some("PIA SPOT"));
        assert_eq!(sol.description.as_deref(), Some("Solana / USDT"));

        let eur = find("EURUSD");
        assert_eq!(eur.symbol_type, Some(SymbolType::Forex));
        assert_eq!(eur.exchange.as_deref(), Some("FOREX"));
        assert_eq!(eur.description.as_deref(), Some("Euro / US Dollar"));

        let nas = find("FH_NAS100");
        assert_eq!(nas.symbol_type, Some(SymbolType::Index));
        assert_eq!(nas.exchange.as_deref(), Some("INDICES"));
        assert_eq!(nas.description.as_deref(), Some("Nasdaq 100 Index"));

        let xau = find("XAUUSD");
        assert_eq!(xau.symbol_type, Some(SymbolType::Commodity));
        assert_eq!(xau.exchange.as_deref(), Some("COMMODITIES"));
        assert_eq!(xau.description.as_deref(), Some("Spot Gold / US Dollar"));
        assert_eq!(xau.logo.as_deref(), Some("orca-logo://XAUUSD"));

        let bond = find("20+ YEAR TREASURY BOND");
        assert_eq!(bond.symbol_type, Some(SymbolType::Bond));
        assert_eq!(bond.exchange.as_deref(), Some("BONDS"));

        let us10y = find("US10Y");
        assert_eq!(us10y.symbol_type, Some(SymbolType::Bond));
        assert_eq!(us10y.exchange.as_deref(), Some("BONDS"));

        let aapl = find("AAPL");
        assert_eq!(aapl.symbol_type, Some(SymbolType::Stock));
        assert_eq!(aapl.exchange.as_deref(), Some("EQUITIES"));
        assert_eq!(aapl.description.as_deref(), Some("Apple Inc."));
    }
}
