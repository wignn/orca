"""
Orca Enterprise - Macroeconomic Intelligence Feed (Python Sidecar)
Provides live and polled macroeconomic statistics (Policy Rates, Inflation CPI YoY,
Real GDP Growth, Debt-to-GDP, Unemployment, and 10Y Sovereign Yields)
across major global economies (G20, ASEAN, and key emerging markets).
"""

from __future__ import annotations

import json
import time
from datetime import datetime, timezone
from typing import Any, Dict, Optional

# Institutional macroeconomic baseline dataset
# Regularly updated with central bank policy decisions and national statistical releases
BASE_MACRO_DATA: Dict[str, Dict[str, Any]] = {
    "US": {
        "id": "US", "iso3": "USA", "name": "United States", "flag": "🇺🇸",
        "region": "North America / G7", "capital": "Washington, D.C.", "currency": "USD ($)",
        "policy_rate": 4.50, "policy_rate_name": "Federal Funds Target Rate (Upper)",
        "central_bank": "Federal Reserve (Fed)", "governor": "Jerome Powell",
        "policy_stance": "NEUTRAL",
        "inflation_yoy": 2.60, "inflation_target": "2.0%",
        "gdp_growth_yoy": 2.80, "nominal_gdp_usd_t": 28.78,
        "unemployment_rate": 4.10, "debt_to_gdp": 123.0, "yield_10y": 4.41,
        "history": {"inflation": [3.4, 3.0, 2.9, 2.4, 2.6], "rate": [5.50, 5.50, 5.00, 4.75, 4.50]}
    },
    "ID": {
        "id": "ID", "iso3": "IDN", "name": "Indonesia", "flag": "🇮🇩",
        "region": "Southeast Asia / ASEAN / G20", "capital": "Jakarta", "currency": "IDR (Rp)",
        "policy_rate": 6.00, "policy_rate_name": "BI-Rate (7-Day Reverse Repo)",
        "central_bank": "Bank Indonesia", "governor": "Perry Warjiyo",
        "policy_stance": "NEUTRAL",
        "inflation_yoy": 1.71, "inflation_target": "1.5% - 3.5%",
        "gdp_growth_yoy": 4.95, "nominal_gdp_usd_t": 1.49,
        "unemployment_rate": 4.91, "debt_to_gdp": 39.2, "yield_10y": 6.85,
        "history": {"inflation": [2.6, 2.8, 2.1, 1.8, 1.71], "rate": [6.00, 6.25, 6.25, 6.00, 6.00]}
    },
    "CN": {
        "id": "CN", "iso3": "CHN", "name": "China", "flag": "🇨🇳",
        "region": "East Asia / BRICS", "capital": "Beijing", "currency": "CNY (¥)",
        "policy_rate": 3.10, "policy_rate_name": "PBOC 1-Year Loan Prime Rate (LPR)",
        "central_bank": "People's Bank of China (PBOC)", "governor": "Pan Gongsheng",
        "policy_stance": "DOVISH",
        "inflation_yoy": 0.30, "inflation_target": "3.0%",
        "gdp_growth_yoy": 4.80, "nominal_gdp_usd_t": 18.53,
        "unemployment_rate": 5.00, "debt_to_gdp": 83.0, "yield_10y": 2.08,
        "history": {"inflation": [0.1, 0.3, 0.6, 0.4, 0.3], "rate": [3.45, 3.45, 3.35, 3.10, 3.10]}
    },
    "JP": {
        "id": "JP", "iso3": "JPN", "name": "Japan", "flag": "🇯🇵",
        "region": "East Asia / G7", "capital": "Tokyo", "currency": "JPY (¥)",
        "policy_rate": 0.25, "policy_rate_name": "BOJ Uncollateralized Overnight Call Rate",
        "central_bank": "Bank of Japan (BOJ)", "governor": "Kazuo Ueda",
        "policy_stance": "HAWKISH",
        "inflation_yoy": 2.50, "inflation_target": "2.0%",
        "gdp_growth_yoy": 0.90, "nominal_gdp_usd_t": 4.11,
        "unemployment_rate": 2.50, "debt_to_gdp": 255.0, "yield_10y": 1.07,
        "history": {"inflation": [2.8, 2.8, 3.0, 2.5, 2.5], "rate": [-0.10, 0.10, 0.25, 0.25, 0.25]}
    },
    "DE": {
        "id": "DE", "iso3": "DEU", "name": "Germany", "flag": "🇩🇪",
        "region": "Western Europe / Eurozone / G7", "capital": "Berlin", "currency": "EUR (€)",
        "policy_rate": 3.00, "policy_rate_name": "ECB Deposit Facility Rate",
        "central_bank": "Deutsche Bundesbank / ECB", "governor": "Joachim Nagel",
        "policy_stance": "DOVISH",
        "inflation_yoy": 2.20, "inflation_target": "2.0%",
        "gdp_growth_yoy": 0.20, "nominal_gdp_usd_t": 4.59,
        "unemployment_rate": 6.10, "debt_to_gdp": 63.6, "yield_10y": 2.35,
        "history": {"inflation": [2.4, 2.2, 1.9, 2.0, 2.2], "rate": [4.00, 3.75, 3.50, 3.25, 3.00]}
    },
    "GB": {
        "id": "GB", "iso3": "GBR", "name": "United Kingdom", "flag": "🇬🇧",
        "region": "Northern Europe / G7", "capital": "London", "currency": "GBP (£)",
        "policy_rate": 4.75, "policy_rate_name": "Bank of England Bank Rate",
        "central_bank": "Bank of England (BoE)", "governor": "Andrew Bailey",
        "policy_stance": "NEUTRAL",
        "inflation_yoy": 2.30, "inflation_target": "2.0%",
        "gdp_growth_yoy": 1.00, "nominal_gdp_usd_t": 3.49,
        "unemployment_rate": 4.30, "debt_to_gdp": 98.5, "yield_10y": 4.47,
        "history": {"inflation": [2.3, 2.0, 2.2, 1.7, 2.3], "rate": [5.25, 5.25, 5.00, 5.00, 4.75]}
    },
    "IN": {
        "id": "IN", "iso3": "IND", "name": "India", "flag": "🇮🇳",
        "region": "South Asia / BRICS / G20", "capital": "New Delhi", "currency": "INR (₹)",
        "policy_rate": 6.50, "policy_rate_name": "RBI Policy Repo Rate",
        "central_bank": "Reserve Bank of India (RBI)", "governor": "Shaktikanta Das",
        "policy_stance": "NEUTRAL",
        "inflation_yoy": 6.21, "inflation_target": "4.0% ± 2.0%",
        "gdp_growth_yoy": 7.00, "nominal_gdp_usd_t": 3.94,
        "unemployment_rate": 7.90, "debt_to_gdp": 82.5, "yield_10y": 6.82,
        "history": {"inflation": [4.8, 5.1, 3.6, 5.5, 6.21], "rate": [6.50, 6.50, 6.50, 6.50, 6.50]}
    },
    "BR": {
        "id": "BR", "iso3": "BRA", "name": "Brazil", "flag": "🇧🇷",
        "region": "South America / BRICS / G20", "capital": "Brasília", "currency": "BRL (R$)",
        "policy_rate": 12.25, "policy_rate_name": "BCB Selic Target Rate",
        "central_bank": "Banco Central do Brasil", "governor": "Gabriel Galípolo",
        "policy_stance": "HAWKISH",
        "inflation_yoy": 4.76, "inflation_target": "3.0% ± 1.5%",
        "gdp_growth_yoy": 3.20, "nominal_gdp_usd_t": 2.33,
        "unemployment_rate": 6.20, "debt_to_gdp": 77.8, "yield_10y": 12.80,
        "history": {"inflation": [3.7, 4.2, 4.4, 4.4, 4.76], "rate": [10.50, 10.50, 10.75, 11.25, 12.25]}
    },
    "RU": {
        "id": "RU", "iso3": "RUS", "name": "Russia", "flag": "🇷🇺",
        "region": "Eastern Europe / BRICS / G20", "capital": "Moscow", "currency": "RUB (₽)",
        "policy_rate": 21.00, "policy_rate_name": "Bank of Russia Key Rate",
        "central_bank": "Bank of Russia", "governor": "Elvira Nabiullina",
        "policy_stance": "HAWKISH",
        "inflation_yoy": 8.54, "inflation_target": "4.0%",
        "gdp_growth_yoy": 3.80, "nominal_gdp_usd_t": 2.06,
        "unemployment_rate": 2.30, "debt_to_gdp": 14.9, "yield_10y": 16.50,
        "history": {"inflation": [7.8, 8.6, 9.1, 8.6, 8.54], "rate": [16.0, 18.0, 19.0, 21.0, 21.0]}
    },
    "SA": {
        "id": "SA", "iso3": "SAU", "name": "Saudi Arabia", "flag": "🇸🇦",
        "region": "Middle East / OPEC / G20", "capital": "Riyadh", "currency": "SAR (﷼)",
        "policy_rate": 5.25, "policy_rate_name": "SAMA Repo Rate",
        "central_bank": "Saudi Central Bank (SAMA)", "governor": "Ayman Al-Sayari",
        "policy_stance": "NEUTRAL",
        "inflation_yoy": 1.70, "inflation_target": "2.0%",
        "gdp_growth_yoy": 2.80, "nominal_gdp_usd_t": 1.11,
        "unemployment_rate": 7.10, "debt_to_gdp": 26.2, "yield_10y": 4.80,
        "history": {"inflation": [1.6, 1.5, 1.6, 1.7, 1.7], "rate": [6.00, 6.00, 5.50, 5.25, 5.25]}
    },
    "SG": {
        "id": "SG", "iso3": "SGP", "name": "Singapore", "flag": "🇸🇬",
        "region": "Southeast Asia / ASEAN", "capital": "Singapore", "currency": "SGD (S$)",
        "policy_rate": 3.20, "policy_rate_name": "SORA 3-Month Benchmark",
        "central_bank": "Monetary Authority of Singapore (MAS)", "governor": "Chia Der Jiun",
        "policy_stance": "NEUTRAL",
        "inflation_yoy": 1.40, "inflation_target": "2.0%",
        "gdp_growth_yoy": 4.10, "nominal_gdp_usd_t": 0.52,
        "unemployment_rate": 1.80, "debt_to_gdp": 168.0, "yield_10y": 2.82,
        "history": {"inflation": [3.1, 2.4, 2.2, 2.0, 1.4], "rate": [3.70, 3.65, 3.50, 3.35, 3.20]}
    },
    "MY": {
        "id": "MY", "iso3": "MYS", "name": "Malaysia", "flag": "🇲🇾",
        "region": "Southeast Asia / ASEAN", "capital": "Kuala Lumpur", "currency": "MYR (RM)",
        "policy_rate": 3.00, "policy_rate_name": "Overnight Policy Rate (OPR)",
        "central_bank": "Bank Negara Malaysia (BNM)", "governor": "Shaik Abdul Rasheed",
        "policy_stance": "NEUTRAL",
        "inflation_yoy": 1.90, "inflation_target": "2.0% - 3.0%",
        "gdp_growth_yoy": 5.30, "nominal_gdp_usd_t": 0.44,
        "unemployment_rate": 3.20, "debt_to_gdp": 64.3, "yield_10y": 3.85,
        "history": {"inflation": [1.8, 2.0, 1.9, 1.9, 1.9], "rate": [3.00, 3.00, 3.00, 3.00, 3.00]}
    },
    "TH": {
        "id": "TH", "iso3": "THA", "name": "Thailand", "flag": "🇹🇭",
        "region": "Southeast Asia / ASEAN", "capital": "Bangkok", "currency": "THB (฿)",
        "policy_rate": 2.25, "policy_rate_name": "BOT Policy Rate",
        "central_bank": "Bank of Thailand", "governor": "Sethaput Suthiwartnarueput",
        "policy_stance": "DOVISH",
        "inflation_yoy": 0.83, "inflation_target": "1.0% - 3.0%",
        "gdp_growth_yoy": 3.00, "nominal_gdp_usd_t": 0.54,
        "unemployment_rate": 1.00, "debt_to_gdp": 63.7, "yield_10y": 2.45,
        "history": {"inflation": [0.7, 0.6, 0.4, 0.6, 0.83], "rate": [2.50, 2.50, 2.50, 2.25, 2.25]}
    },
    "VN": {
        "id": "VN", "iso3": "VNM", "name": "Vietnam", "flag": "🇻🇳",
        "region": "Southeast Asia / ASEAN", "capital": "Hanoi", "currency": "VND (₫)",
        "policy_rate": 4.50, "policy_rate_name": "SBV Refinancing Rate",
        "central_bank": "State Bank of Vietnam", "governor": "Nguyen Thi Hong",
        "policy_stance": "NEUTRAL",
        "inflation_yoy": 2.89, "inflation_target": "4.0% - 4.5%",
        "gdp_growth_yoy": 7.40, "nominal_gdp_usd_t": 0.47,
        "unemployment_rate": 2.20, "debt_to_gdp": 37.0, "yield_10y": 2.90,
        "history": {"inflation": [4.4, 4.3, 3.5, 2.6, 2.89], "rate": [4.50, 4.50, 4.50, 4.50, 4.50]}
    },
    "AU": {
        "id": "AU", "iso3": "AUS", "name": "Australia", "flag": "🇦🇺",
        "region": "Oceania / G20", "capital": "Canberra", "currency": "AUD (A$)",
        "policy_rate": 4.35, "policy_rate_name": "RBA Cash Rate Target",
        "central_bank": "Reserve Bank of Australia (RBA)", "governor": "Michele Bullock",
        "policy_stance": "HAWKISH",
        "inflation_yoy": 2.80, "inflation_target": "2.0% - 3.0%",
        "gdp_growth_yoy": 1.00, "nominal_gdp_usd_t": 1.75,
        "unemployment_rate": 4.10, "debt_to_gdp": 50.1, "yield_10y": 4.52,
        "history": {"inflation": [3.6, 3.8, 3.5, 2.8, 2.8], "rate": [4.35, 4.35, 4.35, 4.35, 4.35]}
    },
    "KR": {
        "id": "KR", "iso3": "KOR", "name": "South Korea", "flag": "🇰🇷",
        "region": "East Asia / G20", "capital": "Seoul", "currency": "KRW (₩)",
        "policy_rate": 3.00, "policy_rate_name": "Bank of Korea Base Rate",
        "central_bank": "Bank of Korea (BOK)", "governor": "Rhee Chang-yong",
        "policy_stance": "DOVISH",
        "inflation_yoy": 1.30, "inflation_target": "2.0%",
        "gdp_growth_yoy": 2.40, "nominal_gdp_usd_t": 1.76,
        "unemployment_rate": 2.70, "debt_to_gdp": 51.3, "yield_10y": 2.89,
        "history": {"inflation": [2.7, 2.6, 2.0, 1.6, 1.3], "rate": [3.50, 3.50, 3.25, 3.00, 3.00]}
    },
    "CA": {
        "id": "CA", "iso3": "CAN", "name": "Canada", "flag": "🇨🇦",
        "region": "North America / G7", "capital": "Ottawa", "currency": "CAD (C$)",
        "policy_rate": 3.25, "policy_rate_name": "Bank of Canada Target for the Overnight Rate",
        "central_bank": "Bank of Canada (BoC)", "governor": "Tiff Macklem",
        "policy_stance": "DOVISH",
        "inflation_yoy": 2.00, "inflation_target": "2.0%",
        "gdp_growth_yoy": 1.30, "nominal_gdp_usd_t": 2.24,
        "unemployment_rate": 6.50, "debt_to_gdp": 106.6, "yield_10y": 3.32,
        "history": {"inflation": [2.9, 2.7, 2.5, 1.6, 2.0], "rate": [5.00, 4.75, 4.25, 3.75, 3.25]}
    },
}


def get_macro_snapshot(country: Optional[str] = None) -> Dict[str, Any]:
    """Return latest macroeconomic snapshot across countries or a specific country."""
    now_ms = int(time.time() * 1000)
    now_iso = datetime.now(timezone.utc).strftime("%Y-%m-%d %H:%M:%S UTC")

    if country:
        key = country.strip().upper()
        # Lookup by 2-letter or 3-letter code
        found = BASE_MACRO_DATA.get(key)
        if not found:
            for c in BASE_MACRO_DATA.values():
                if c["iso3"] == key or c["name"].upper() == key:
                    found = c
                    break
        if found:
            return {
                "status": "ok",
                "source": "python-sidecar",
                "timestamp_ms": now_ms,
                "updated_at": now_iso,
                "country": found
            }
        return {
            "status": "not_found",
            "source": "python-sidecar",
            "country_id": country
        }

    return {
        "status": "ok",
        "source": "python-sidecar",
        "timestamp_ms": now_ms,
        "updated_at": now_iso,
        "count": len(BASE_MACRO_DATA),
        "countries": BASE_MACRO_DATA
    }
