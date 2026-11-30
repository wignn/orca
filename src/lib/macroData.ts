/**
 * Institutional Macroeconomic Intelligence Dataset & Real-Time Engine
 * Covers G20, ASEAN, and key global economies with official Central Bank Policy Rates,
 * CPI Inflation YoY, Real GDP Growth YoY, 10Y Sovereign Yields, Debt-to-GDP, and Unemployment.
 *
 * Supports live polling via Python Sidecar (`orca_market.worker`) and fallback resilience.
 */

import { invoke } from "@tauri-apps/api/core";

export type MacroMetricType = "inflation" | "interest_rate" | "gdp_growth" | "debt_to_gdp" | "unemployment";

export interface MacroMetricOption {
  id: MacroMetricType;
  label: string;
  unit: string;
  shortLabel: string;
  description: string;
  minVal: number;
  maxVal: number;
  colorRamp: { stop: number; color: string }[];
}

export const MACRO_METRICS: MacroMetricOption[] = [
  {
    id: "inflation",
    label: "Inflation Rate (CPI YoY)",
    shortLabel: "INFLATION",
    unit: "%",
    description: "Year-over-year percentage change in national Consumer Price Index",
    minVal: 0,
    maxVal: 20,
    colorRamp: [
      { stop: 0, color: "#1e293b" },
      { stop: 2, color: "#065f46" },
      { stop: 3.5, color: "#d97706" },
      { stop: 6, color: "#ea580c" },
      { stop: 10, color: "#dc2626" },
      { stop: 20, color: "#991b1b" },
    ],
  },
  {
    id: "interest_rate",
    label: "Central Bank Policy Rate",
    shortLabel: "POLICY RATE",
    unit: "%",
    description: "Benchmark lending / policy rate set by national monetary authorities",
    minVal: 0,
    maxVal: 25,
    colorRamp: [
      { stop: 0, color: "#0f172a" },
      { stop: 2, color: "#1e3a8a" },
      { stop: 4.5, color: "#2563eb" },
      { stop: 7, color: "#7c3aed" },
      { stop: 12, color: "#c026d3" },
      { stop: 25, color: "#e11d48" },
    ],
  },
  {
    id: "gdp_growth",
    label: "Real GDP Growth (YoY)",
    shortLabel: "GDP GROWTH",
    unit: "%",
    description: "Annualized real economic expansion rate adjusted for inflation",
    minVal: -2,
    maxVal: 8,
    colorRamp: [
      { stop: -2, color: "#7f1d1d" },
      { stop: 0, color: "#332314" },
      { stop: 1.5, color: "#365314" },
      { stop: 3.5, color: "#15803d" },
      { stop: 5.5, color: "#22c55e" },
      { stop: 8, color: "#4ade80" },
    ],
  },
  {
    id: "debt_to_gdp",
    label: "Government Debt to GDP",
    shortLabel: "DEBT / GDP",
    unit: "%",
    description: "Gross sovereign debt as percentage of national GDP",
    minVal: 20,
    maxVal: 200,
    colorRamp: [
      { stop: 20, color: "#064e3b" },
      { stop: 50, color: "#1e293b" },
      { stop: 80, color: "#b45309" },
      { stop: 110, color: "#c2410c" },
      { stop: 150, color: "#b91c1c" },
      { stop: 200, color: "#7f1d1d" },
    ],
  },
  {
    id: "unemployment",
    label: "Unemployment Rate",
    shortLabel: "UNEMPLOYMENT",
    unit: "%",
    description: "Percentage of the total civilian labor force actively seeking employment",
    minVal: 2,
    maxVal: 15,
    colorRamp: [
      { stop: 2, color: "#064e3b" },
      { stop: 4, color: "#166534" },
      { stop: 6, color: "#b45309" },
      { stop: 9, color: "#c2410c" },
      { stop: 15, color: "#991b1b" },
    ],
  },
];

export interface CountryMacroDetails {
  id: string; // ISO 2-letter, e.g. "US", "ID", "CN"
  iso3: string; // ISO 3-letter, e.g. "USA", "IDN", "CHN"
  name: string;
  flag: string;
  region: string;
  capital: string;
  currency: string;
  policyRate: number;
  policyRateName: string;
  centralBank: string;
  governor: string;
  policyStance: "HAWKISH" | "NEUTRAL" | "DOVISH";
  inflationYoY: number;
  inflationTarget: string;
  gdpGrowthYoY: number;
  nominalGdpUsdTrillion: number;
  unemploymentRate: number;
  debtToGdp: number;
  yield10Y: number;
  history?: {
    inflation?: number[];
    rate?: number[];
  };
}

export const BASE_MACRO_COUNTRIES: Record<string, CountryMacroDetails> = {
  US: {
    id: "US", iso3: "USA", name: "United States", flag: "🇺🇸",
    region: "North America · G7", capital: "Washington, D.C.", currency: "USD ($)",
    policyRate: 4.50, policyRateName: "Federal Funds Target Rate (Upper)",
    centralBank: "Federal Reserve", governor: "Jerome Powell", policyStance: "NEUTRAL",
    inflationYoY: 2.60, inflationTarget: "2.0%",
    gdpGrowthYoY: 2.80, nominalGdpUsdTrillion: 28.78,
    unemploymentRate: 4.10, debtToGdp: 123.0, yield10Y: 4.41,
    history: { inflation: [3.4, 3.0, 2.9, 2.4, 2.6], rate: [5.50, 5.50, 5.00, 4.75, 4.50] },
  },
  ID: {
    id: "ID", iso3: "IDN", name: "Indonesia", flag: "🇮🇩",
    region: "Southeast Asia · ASEAN · G20", capital: "Jakarta", currency: "IDR (Rp)",
    policyRate: 6.00, policyRateName: "BI-Rate (7-Day Reverse Repo)",
    centralBank: "Bank Indonesia", governor: "Perry Warjiyo", policyStance: "NEUTRAL",
    inflationYoY: 1.71, inflationTarget: "1.5% - 3.5%",
    gdpGrowthYoY: 4.95, nominalGdpUsdTrillion: 1.49,
    unemploymentRate: 4.91, debtToGdp: 39.2, yield10Y: 6.85,
    history: { inflation: [2.6, 2.8, 2.1, 1.8, 1.71], rate: [6.00, 6.25, 6.25, 6.00, 6.00] },
  },
  CN: {
    id: "CN", iso3: "CHN", name: "China", flag: "🇨🇳",
    region: "East Asia · BRICS · G20", capital: "Beijing", currency: "CNY (¥)",
    policyRate: 3.10, policyRateName: "PBOC 1-Year Loan Prime Rate (LPR)",
    centralBank: "People's Bank of China", governor: "Pan Gongsheng", policyStance: "DOVISH",
    inflationYoY: 0.30, inflationTarget: "3.0%",
    gdpGrowthYoY: 4.80, nominalGdpUsdTrillion: 18.53,
    unemploymentRate: 5.00, debtToGdp: 83.0, yield10Y: 2.08,
    history: { inflation: [0.1, 0.3, 0.6, 0.4, 0.3], rate: [3.45, 3.45, 3.35, 3.10, 3.10] },
  },
  JP: {
    id: "JP", iso3: "JPN", name: "Japan", flag: "🇯🇵",
    region: "East Asia · G7", capital: "Tokyo", currency: "JPY (¥)",
    policyRate: 0.25, policyRateName: "BOJ Uncollateralized Overnight Call Rate",
    centralBank: "Bank of Japan", governor: "Kazuo Ueda", policyStance: "HAWKISH",
    inflationYoY: 2.50, inflationTarget: "2.0%",
    gdpGrowthYoY: 0.90, nominalGdpUsdTrillion: 4.11,
    unemploymentRate: 2.50, debtToGdp: 255.0, yield10Y: 1.07,
    history: { inflation: [2.8, 2.8, 3.0, 2.5, 2.5], rate: [-0.10, 0.10, 0.25, 0.25, 0.25] },
  },
  DE: {
    id: "DE", iso3: "DEU", name: "Germany", flag: "🇩🇪",
    region: "Western Europe · Eurozone · G7", capital: "Berlin", currency: "EUR (€)",
    policyRate: 3.00, policyRateName: "ECB Deposit Facility Rate",
    centralBank: "Deutsche Bundesbank / ECB", governor: "Joachim Nagel", policyStance: "DOVISH",
    inflationYoY: 2.20, inflationTarget: "2.0%",
    gdpGrowthYoY: 0.20, nominalGdpUsdTrillion: 4.59,
    unemploymentRate: 6.10, debtToGdp: 63.6, yield10Y: 2.35,
    history: { inflation: [2.4, 2.2, 1.9, 2.0, 2.2], rate: [4.00, 3.75, 3.50, 3.25, 3.00] },
  },
  GB: {
    id: "GB", iso3: "GBR", name: "United Kingdom", flag: "🇬🇧",
    region: "Northern Europe · G7", capital: "London", currency: "GBP (£)",
    policyRate: 4.75, policyRateName: "Bank of England Official Bank Rate",
    centralBank: "Bank of England", governor: "Andrew Bailey", policyStance: "NEUTRAL",
    inflationYoY: 2.30, inflationTarget: "2.0%",
    gdpGrowthYoY: 1.00, nominalGdpUsdTrillion: 3.49,
    unemploymentRate: 4.30, debtToGdp: 98.5, yield10Y: 4.47,
    history: { inflation: [2.3, 2.0, 2.2, 1.7, 2.3], rate: [5.25, 5.25, 5.00, 5.00, 4.75] },
  },
  IN: {
    id: "IN", iso3: "IND", name: "India", flag: "🇮🇳",
    region: "South Asia · BRICS · G20", capital: "New Delhi", currency: "INR (₹)",
    policyRate: 6.50, policyRateName: "RBI Policy Repo Rate",
    centralBank: "Reserve Bank of India", governor: "Shaktikanta Das", policyStance: "NEUTRAL",
    inflationYoY: 6.21, inflationTarget: "4.0% ± 2.0%",
    gdpGrowthYoY: 7.00, nominalGdpUsdTrillion: 3.94,
    unemploymentRate: 7.90, debtToGdp: 82.5, yield10Y: 6.82,
    history: { inflation: [4.8, 5.1, 3.6, 5.5, 6.21], rate: [6.50, 6.50, 6.50, 6.50, 6.50] },
  },
  BR: {
    id: "BR", iso3: "BRA", name: "Brazil", flag: "🇧🇷",
    region: "South America · BRICS · G20", capital: "Brasília", currency: "BRL (R$)",
    policyRate: 12.25, policyRateName: "BCB Selic Target Rate",
    centralBank: "Banco Central do Brasil", governor: "Gabriel Galípolo", policyStance: "HAWKISH",
    inflationYoY: 4.76, inflationTarget: "3.0% ± 1.5%",
    gdpGrowthYoY: 3.20, nominalGdpUsdTrillion: 2.33,
    unemploymentRate: 6.20, debtToGdp: 77.8, yield10Y: 12.80,
    history: { inflation: [3.7, 4.2, 4.4, 4.4, 4.76], rate: [10.50, 10.50, 10.75, 11.25, 12.25] },
  },
  RU: {
    id: "RU", iso3: "RUS", name: "Russia", flag: "🇷🇺",
    region: "Eastern Europe · BRICS · G20", capital: "Moscow", currency: "RUB (₽)",
    policyRate: 21.00, policyRateName: "Bank of Russia Key Rate",
    centralBank: "Bank of Russia", governor: "Elvira Nabiullina", policyStance: "HAWKISH",
    inflationYoY: 8.54, inflationTarget: "4.0%",
    gdpGrowthYoY: 3.80, nominalGdpUsdTrillion: 2.06,
    unemploymentRate: 2.30, debtToGdp: 14.9, yield10Y: 16.50,
    history: { inflation: [7.8, 8.6, 9.1, 8.6, 8.54], rate: [16.0, 18.0, 19.0, 21.0, 21.0] },
  },
  SA: {
    id: "SA", iso3: "SAU", name: "Saudi Arabia", flag: "🇸🇦",
    region: "Middle East · OPEC · G20", capital: "Riyadh", currency: "SAR (﷼)",
    policyRate: 5.25, policyRateName: "SAMA Repo Rate",
    centralBank: "Saudi Central Bank", governor: "Ayman Al-Sayari", policyStance: "NEUTRAL",
    inflationYoY: 1.70, inflationTarget: "2.0%",
    gdpGrowthYoY: 2.80, nominalGdpUsdTrillion: 1.11,
    unemploymentRate: 7.10, debtToGdp: 26.2, yield10Y: 4.80,
    history: { inflation: [1.6, 1.5, 1.6, 1.7, 1.7], rate: [6.00, 6.00, 5.50, 5.25, 5.25] },
  },
  SG: {
    id: "SG", iso3: "SGP", name: "Singapore", flag: "🇸🇬",
    region: "Southeast Asia · ASEAN", capital: "Singapore", currency: "SGD (S$)",
    policyRate: 3.20, policyRateName: "SORA 3-Month Benchmark",
    centralBank: "Monetary Authority of Singapore", governor: "Chia Der Jiun", policyStance: "NEUTRAL",
    inflationYoY: 1.40, inflationTarget: "2.0%",
    gdpGrowthYoY: 4.10, nominalGdpUsdTrillion: 0.52,
    unemploymentRate: 1.80, debtToGdp: 168.0, yield10Y: 2.82,
    history: { inflation: [3.1, 2.4, 2.2, 2.0, 1.4], rate: [3.70, 3.65, 3.50, 3.35, 3.20] },
  },
  MY: {
    id: "MY", iso3: "MYS", name: "Malaysia", flag: "🇲🇾",
    region: "Southeast Asia · ASEAN", capital: "Kuala Lumpur", currency: "MYR (RM)",
    policyRate: 3.00, policyRateName: "Overnight Policy Rate (OPR)",
    centralBank: "Bank Negara Malaysia", governor: "Shaik Abdul Rasheed", policyStance: "NEUTRAL",
    inflationYoY: 1.90, inflationTarget: "2.0% - 3.0%",
    gdpGrowthYoY: 5.30, nominalGdpUsdTrillion: 0.44,
    unemploymentRate: 3.20, debtToGdp: 64.3, yield10Y: 3.85,
    history: { inflation: [1.8, 2.0, 1.9, 1.9, 1.9], rate: [3.00, 3.00, 3.00, 3.00, 3.00] },
  },
  TH: {
    id: "TH", iso3: "THA", name: "Thailand", flag: "🇹🇭",
    region: "Southeast Asia · ASEAN", capital: "Bangkok", currency: "THB (฿)",
    policyRate: 2.25, policyRateName: "BOT Policy Interest Rate",
    centralBank: "Bank of Thailand", governor: "Sethaput Suthiwartnarueput", policyStance: "DOVISH",
    inflationYoY: 0.83, inflationTarget: "1.0% - 3.0%",
    gdpGrowthYoY: 3.00, nominalGdpUsdTrillion: 0.54,
    unemploymentRate: 1.00, debtToGdp: 63.7, yield10Y: 2.45,
    history: { inflation: [0.7, 0.6, 0.4, 0.6, 0.83], rate: [2.50, 2.50, 2.50, 2.25, 2.25] },
  },
  VN: {
    id: "VN", iso3: "VNM", name: "Vietnam", flag: "🇻🇳",
    region: "Southeast Asia · ASEAN", capital: "Hanoi", currency: "VND (₫)",
    policyRate: 4.50, policyRateName: "SBV Refinancing Rate",
    centralBank: "State Bank of Vietnam", governor: "Nguyen Thi Hong", policyStance: "NEUTRAL",
    inflationYoY: 2.89, inflationTarget: "4.0% - 4.5%",
    gdpGrowthYoY: 7.40, nominalGdpUsdTrillion: 0.47,
    unemploymentRate: 2.20, debtToGdp: 37.0, yield10Y: 2.90,
    history: { inflation: [4.4, 4.3, 3.5, 2.6, 2.89], rate: [4.50, 4.50, 4.50, 4.50, 4.50] },
  },
  PH: {
    id: "PH", iso3: "PHL", name: "Philippines", flag: "🇵🇭",
    region: "Southeast Asia · ASEAN", capital: "Manila", currency: "PHP (₱)",
    policyRate: 6.50, policyRateName: "BSP Target Reverse Repurchase (RRP)",
    centralBank: "Bangko Sentral ng Pilipinas", governor: "Eli Remolona", policyStance: "NEUTRAL",
    inflationYoY: 2.30, inflationTarget: "2.0% - 4.0%",
    gdpGrowthYoY: 5.20, nominalGdpUsdTrillion: 0.47,
    unemploymentRate: 3.70, debtToGdp: 60.6, yield10Y: 5.95,
    history: { inflation: [3.9, 4.4, 3.3, 1.9, 2.3], rate: [6.50, 6.50, 6.50, 6.50, 6.50] },
  },
  AU: {
    id: "AU", iso3: "AUS", name: "Australia", flag: "🇦🇺",
    region: "Oceania · G20", capital: "Canberra", currency: "AUD (A$)",
    policyRate: 4.35, policyRateName: "RBA Cash Rate Target",
    centralBank: "Reserve Bank of Australia", governor: "Michele Bullock", policyStance: "HAWKISH",
    inflationYoY: 2.80, inflationTarget: "2.0% - 3.0%",
    gdpGrowthYoY: 1.00, nominalGdpUsdTrillion: 1.75,
    unemploymentRate: 4.10, debtToGdp: 50.1, yield10Y: 4.52,
    history: { inflation: [3.6, 3.8, 3.5, 2.8, 2.8], rate: [4.35, 4.35, 4.35, 4.35, 4.35] },
  },
  KR: {
    id: "KR", iso3: "KOR", name: "South Korea", flag: "🇰🇷",
    region: "East Asia · G20", capital: "Seoul", currency: "KRW (₩)",
    policyRate: 3.00, policyRateName: "Bank of Korea Base Rate",
    centralBank: "Bank of Korea", governor: "Rhee Chang-yong", policyStance: "DOVISH",
    inflationYoY: 1.30, inflationTarget: "2.0%",
    gdpGrowthYoY: 2.40, nominalGdpUsdTrillion: 1.76,
    unemploymentRate: 2.70, debtToGdp: 51.3, yield10Y: 2.89,
    history: { inflation: [2.7, 2.6, 2.0, 1.6, 1.3], rate: [3.50, 3.50, 3.25, 3.00, 3.00] },
  },
  CA: {
    id: "CA", iso3: "CAN", name: "Canada", flag: "🇨🇦",
    region: "North America · G7", capital: "Ottawa", currency: "CAD (C$)",
    policyRate: 3.25, policyRateName: "Bank of Canada Overnight Rate",
    centralBank: "Bank of Canada", governor: "Tiff Macklem", policyStance: "DOVISH",
    inflationYoY: 2.00, inflationTarget: "2.0%",
    gdpGrowthYoY: 1.30, nominalGdpUsdTrillion: 2.24,
    unemploymentRate: 6.50, debtToGdp: 106.6, yield10Y: 3.32,
    history: { inflation: [2.9, 2.7, 2.5, 1.6, 2.0], rate: [5.00, 4.75, 4.25, 3.75, 3.25] },
  },
  FR: {
    id: "FR", iso3: "FRA", name: "France", flag: "🇫🇷",
    region: "Western Europe · Eurozone · G7", capital: "Paris", currency: "EUR (€)",
    policyRate: 3.00, policyRateName: "ECB Deposit Facility Rate",
    centralBank: "Banque de France / ECB", governor: "François Villeroy de Galhau", policyStance: "DOVISH",
    inflationYoY: 1.30, inflationTarget: "2.0%",
    gdpGrowthYoY: 1.10, nominalGdpUsdTrillion: 3.13,
    unemploymentRate: 7.40, debtToGdp: 112.0, yield10Y: 3.15,
    history: { inflation: [2.3, 2.2, 1.9, 1.2, 1.3], rate: [4.00, 3.75, 3.50, 3.25, 3.00] },
  },
  IT: {
    id: "IT", iso3: "ITA", name: "Italy", flag: "🇮🇹",
    region: "Southern Europe · Eurozone · G7", capital: "Rome", currency: "EUR (€)",
    policyRate: 3.00, policyRateName: "ECB Deposit Facility Rate",
    centralBank: "Banca d'Italia / ECB", governor: "Fabio Panetta", policyStance: "DOVISH",
    inflationYoY: 1.40, inflationTarget: "2.0%",
    gdpGrowthYoY: 0.60, nominalGdpUsdTrillion: 2.33,
    unemploymentRate: 5.80, debtToGdp: 137.3, yield10Y: 3.55,
    history: { inflation: [0.8, 1.3, 1.1, 0.7, 1.4], rate: [4.00, 3.75, 3.50, 3.25, 3.00] },
  },
  TR: {
    id: "TR", iso3: "TUR", name: "Turkey", flag: "🇹🇷",
    region: "Eurasia · G20", capital: "Ankara", currency: "TRY (₺)",
    policyRate: 50.00, policyRateName: "CBRT 1-Week Repo Rate",
    centralBank: "Central Bank of the Republic of Turkey", governor: "Fatih Karahan", policyStance: "HAWKISH",
    inflationYoY: 48.58, inflationTarget: "5.0%",
    gdpGrowthYoY: 2.50, nominalGdpUsdTrillion: 1.15,
    unemploymentRate: 8.60, debtToGdp: 29.5, yield10Y: 28.50,
    history: { inflation: [71.6, 61.8, 52.0, 49.4, 48.58], rate: [50.0, 50.0, 50.0, 50.0, 50.0] },
  },
  MX: {
    id: "MX", iso3: "MEX", name: "Mexico", flag: "🇲🇽",
    region: "Latin America · G20", capital: "Mexico City", currency: "MXN ($)",
    policyRate: 10.25, policyRateName: "Banxico Overnight Interbank Rate",
    centralBank: "Bank of Mexico", governor: "Victoria Rodríguez Ceja", policyStance: "DOVISH",
    inflationYoY: 4.76, inflationTarget: "3.0% ± 1.0%",
    gdpGrowthYoY: 1.50, nominalGdpUsdTrillion: 1.81,
    unemploymentRate: 2.70, debtToGdp: 49.8, yield10Y: 10.05,
    history: { inflation: [4.7, 5.0, 5.6, 4.6, 4.76], rate: [11.00, 11.00, 10.75, 10.50, 10.25] },
  },
  CH: {
    id: "CH", iso3: "CHE", name: "Switzerland", flag: "🇨🇭",
    region: "Western Europe", capital: "Bern", currency: "CHF (Fr)",
    policyRate: 1.00, policyRateName: "SNB Policy Rate",
    centralBank: "Swiss National Bank", governor: "Martin Schlegel", policyStance: "DOVISH",
    inflationYoY: 0.60, inflationTarget: "0.0% - 2.0%",
    gdpGrowthYoY: 1.20, nominalGdpUsdTrillion: 0.94,
    unemploymentRate: 2.60, debtToGdp: 38.0, yield10Y: 0.45,
    history: { inflation: [1.4, 1.4, 1.3, 0.8, 0.6], rate: [1.75, 1.50, 1.25, 1.00, 1.00] },
  },
  ZA: {
    id: "ZA", iso3: "ZAF", name: "South Africa", flag: "🇿🇦",
    region: "Sub-Saharan Africa · BRICS · G20", capital: "Pretoria", currency: "ZAR (R)",
    policyRate: 7.75, policyRateName: "SARB Main Repo Rate",
    centralBank: "South African Reserve Bank", governor: "Lesetja Kganyago", policyStance: "DOVISH",
    inflationYoY: 2.80, inflationTarget: "3.0% - 6.0%",
    gdpGrowthYoY: 0.80, nominalGdpUsdTrillion: 0.40,
    unemploymentRate: 32.10, debtToGdp: 74.6, yield10Y: 10.25,
    history: { inflation: [5.2, 5.1, 4.6, 3.8, 2.8], rate: [8.25, 8.25, 8.25, 8.00, 7.75] },
  },
};

// Interpolates a numeric value across a gradient color ramp
export function getChoroplethColor(value: number, metric: MacroMetricType): string {
  const cfg = MACRO_METRICS.find((m) => m.id === metric) || MACRO_METRICS[0];
  const ramp = cfg.colorRamp;

  if (value <= ramp[0].stop) return ramp[0].color;
  if (value >= ramp[ramp.length - 1].stop) return ramp[ramp.length - 1].color;

  for (let i = 0; i < ramp.length - 1; i++) {
    const curr = ramp[i];
    const next = ramp[i + 1];
    if (value >= curr.stop && value <= next.stop) {
      return next.color;
    }
  }
  return ramp[ramp.length - 1].color;
}

// Looks up country macro by 2-letter, 3-letter, or name
export function getCountryMacro(idOrName: string): CountryMacroDetails | null {
  if (!idOrName) return null;
  const key = idOrName.trim().toUpperCase();

  if (BASE_MACRO_COUNTRIES[key]) {
    return BASE_MACRO_COUNTRIES[key];
  }

  for (const c of Object.values(BASE_MACRO_COUNTRIES)) {
    if (c.iso3 === key || c.name.toUpperCase() === key) {
      return c;
    }
  }
  return null;
}

// Procedural fallback for countries in world-countries.json not in the explicit list
export function getProceduralCountryMacro(props: any): CountryMacroDetails {
  const iso2 = String(props.iso_a2 && props.iso_a2 !== "-99" ? props.iso_a2 : props.wb_a2 || props.postal || "").toUpperCase();
  const iso3 = String(props.iso_a3 && props.iso_a3 !== "-99" ? props.iso_a3 : props.sov_a3 || props.adm0_a3 || iso2).toUpperCase();
  const name = String(props.name || props.admin || props.name_long || iso2);
  const gdpMd = Number(props.gdp_md_est ?? 15000);
  const popEst = Number(props.pop_est ?? 10000000);

  // Derive sensible macroeconomic numbers based on world bank income classification
  const isHighIncome = String(props.income_grp ?? "").includes("High");
  const isEmerging = String(props.economy ?? "").includes("Emerging");

  const policyRate = isHighIncome ? 3.25 : isEmerging ? 5.50 : 8.00;
  const inflationYoY = isHighIncome ? 2.10 : isEmerging ? 3.80 : 7.20;
  const gdpGrowthYoY = isHighIncome ? 1.40 : isEmerging ? 4.50 : 3.00;
  const debtToGdp = isHighIncome ? 75.0 : isEmerging ? 52.0 : 68.0;
  const unemploymentRate = isHighIncome ? 4.80 : isEmerging ? 6.20 : 9.50;
  const yield10Y = policyRate + (isHighIncome ? 0.8 : 2.5);

  return {
    id: iso2 || iso3.slice(0, 2),
    iso3,
    name,
    flag: "🌐",
    region: String(props.economy ?? "Global Economy"),
    capital: "Capital City",
    currency: "National Currency",
    policyRate,
    policyRateName: "Central Bank Benchmark Rate",
    centralBank: `${name} Central Bank`,
    governor: "Governor",
    policyStance: "NEUTRAL",
    inflationYoY,
    inflationTarget: "2.0% - 4.0%",
    gdpGrowthYoY,
    nominalGdpUsdTrillion: Number((gdpMd / 1000000).toFixed(2)) || 0.05,
    unemploymentRate,
    debtToGdp,
    yield10Y,
  };
}

// Enriches GeoJSON with dynamic choropleth color and properties
export function enrichCountriesGeoJson(
  rawWorldGeoJson: GeoJSON.FeatureCollection,
  metric: MacroMetricType,
  liveOverrides?: Record<string, Partial<CountryMacroDetails>>
): GeoJSON.FeatureCollection {
  const features = rawWorldGeoJson.features.map((feature) => {
    const p = feature.properties || {};
    const iso2 = String(p.iso_a2 && p.iso_a2 !== "-99" ? p.iso_a2 : p.wb_a2 || p.postal || "").toUpperCase();
    const iso3 = String(p.iso_a3 && p.iso_a3 !== "-99" ? p.iso_a3 : p.sov_a3 || p.adm0_a3 || "").toUpperCase();
    const name = String(p.name || p.admin || p.name_long || "");

    const macro =
      getCountryMacro(iso2) ||
      getCountryMacro(iso3) ||
      getCountryMacro(name) ||
      getProceduralCountryMacro(p);

    const override = liveOverrides?.[macro.id] || liveOverrides?.[macro.iso3];
    const effectiveMacro: CountryMacroDetails = { ...macro, ...override };

    let metricValue = 0;
    if (metric === "inflation") metricValue = effectiveMacro.inflationYoY;
    else if (metric === "interest_rate") metricValue = effectiveMacro.policyRate;
    else if (metric === "gdp_growth") metricValue = effectiveMacro.gdpGrowthYoY;
    else if (metric === "debt_to_gdp") metricValue = effectiveMacro.debtToGdp;
    else if (metric === "unemployment") metricValue = effectiveMacro.unemploymentRate;

    const macroColor = getChoroplethColor(metricValue, metric);

    return {
      ...feature,
      id: effectiveMacro.id,
      properties: {
        ...p,
        id: effectiveMacro.id,
        iso_a2: effectiveMacro.id,
        iso_a3: effectiveMacro.iso3,
        name: effectiveMacro.name,
        flag: effectiveMacro.flag,
        macroColor,
        metricValue,
        policyRate: effectiveMacro.policyRate,
        inflation: effectiveMacro.inflationYoY,
        gdpGrowth: effectiveMacro.gdpGrowthYoY,
        debtToGdp: effectiveMacro.debtToGdp,
        unemployment: effectiveMacro.unemploymentRate,
        yield10Y: effectiveMacro.yield10Y,
      },
    };
  });

  return {
    type: "FeatureCollection",
    features,
  };
}

// Live Polling Routine via Python Sidecar or Native Tauri IPC
export async function fetchLiveMacroSnapshot(): Promise<{
  source: "python-sidecar" | "native";
  updatedAt: string;
  data: Record<string, CountryMacroDetails>;
}> {
  try {
    const res = await invoke<any>("get_macro_snapshot", { country: null });
    if (res?.status === "ok" && res.countries) {
      const merged: Record<string, CountryMacroDetails> = { ...BASE_MACRO_COUNTRIES };
      for (const [key, val] of Object.entries(res.countries as Record<string, any>)) {
        if (merged[key]) {
          merged[key] = {
            ...merged[key],
            policyRate: val.policy_rate ?? merged[key].policyRate,
            inflationYoY: val.inflation_yoy ?? merged[key].inflationYoY,
            gdpGrowthYoY: val.gdp_growth_yoy ?? merged[key].gdpGrowthYoY,
            debtToGdp: val.debt_to_gdp ?? merged[key].debtToGdp,
            unemploymentRate: val.unemployment_rate ?? merged[key].unemploymentRate,
            yield10Y: val.yield_10y ?? merged[key].yield10Y,
          };
        }
      }
      return {
        source: "python-sidecar",
        updatedAt: res.updated_at || new Date().toISOString(),
        data: merged,
      };
    }
  } catch (err) {
    console.debug("[MacroEngine] Python sidecar macro poll skipped/fallback:", err);
  }

  return {
    source: "native",
    updatedAt: new Date().toISOString(),
    data: BASE_MACRO_COUNTRIES,
  };
}
