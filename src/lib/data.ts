import { invoke } from "@tauri-apps/api/core";
import { Bar, Book, getState, pushBar, setState, type TapeEntry, Tick } from "./store";
import { decodeNewsEntities, type NewsHeadline } from "./news-reader";
import { dailyChange, getSparkCloses, pauseDailyChange, request as requestDailyChange } from "./daily-change";
import { log } from "./logger";
import { playTerminalSound } from "./audio";
import { snapshotChange } from "./market-overview";
import { treasuryObservation, type TreasuryQuote } from "./treasury";
import { subscribeNativeRealtime, type RealtimePollResponse } from "./native-realtime";
import { canonicalInstrument } from './instrument-routing';
import { tradingViewHistory } from './chart-history';

let lastTickAudioTime = 0;
function triggerTickAudio() {
  const now = performance.now();
  if (now - lastTickAudioTime > 150) {
    lastTickAudioTime = now;
    playTerminalSound("tick");
  }
}

type Benchmark = { sym: string; name: string; last: number | null; pct: number | null; source: string; targetSymbol?: string; stale?: boolean; error?: string; receivedAtMs?: number; sourceTimestampMs?: number; providerSymbol?: string; updateMode?: string; delayed?: boolean | null };
let lastTreasury: Benchmark | null = null;
const BENCHMARKS = [
  { sym: "DXY", name: "US Dollar Index", symbols: ["DXY"] },
  { sym: "SPX", name: "S&P 500 Index Cash CFD", symbols: ["FH_SPX500"] },
  { sym: "WTI", name: "WTI Crude Oil", symbols: ["XTIUSD"] },
  { sym: "XAU", name: "Gold Spot / U.S. Dollar", symbols: ["XAUUSD"] },
  { sym: "NAS100", name: "Nasdaq 100 Index Cash CFD", symbols: ["FH_NAS100"] },
] as const;

async function loadBenchmarks(items: any[]): Promise<Benchmark[]> {
  const piaRows: Benchmark[] = BENCHMARKS.map(({ sym, name, symbols }) => {
    const item = symbols.map((code) => items.find((x) => String(x.symbol).toUpperCase() === code)).find(Boolean);
    const last = Number(item?.price);
    const rawPct = item?.change_24h_pct ?? item?.change_pct ?? item?.pct24h;
    const computed = item?.symbol && Number.isFinite(last) ? dailyChange(item.symbol, last) : null;
    const pct = rawPct != null && Number.isFinite(Number(rawPct)) ? Number(rawPct) : computed;
    return { sym, name, targetSymbol: item?.symbol, last: item && Number.isFinite(last) && last > 0 ? last : null,
      pct: pct !== null && Number.isFinite(pct) ? pct : null, source: "PIA SDK" };
  });
  let treasury: Benchmark = { sym: "US10Y", name: "US 10-Yr Benchmark Yield", last: null, pct: null, source: "TradingView" };
  try {
    const quote = await invoke<TreasuryQuote>("get_treasury_us10y");
    treasury = { ...treasury, ...treasuryObservation(quote) };
    if (treasury.last != null) lastTreasury = treasury;
  } catch (err) {
    console.warn("US10Y unavailable from tradingview-rs:", err);
    treasury = { ...(lastTreasury ?? treasury), stale: true, error: String(err) };
  }
  return [piaRows[0], treasury, ...piaRows.slice(1)];
}

export function tfToSeconds(tf: string): number {
  if (!tf) return 300;
  const t = tf.toUpperCase().trim();
  if (t === "1D" || t === "D") return 86400;
  if (t === "4H" || t === "240") return 14400;
  if (t === "1H" || t === "60") return 3600;
  if (t === "30M" || t === "30") return 1800;
  if (t === "15M" || t === "15") return 900;
  if (t === "5M" || t === "5") return 300;
  if (t === "1M" || t === "1") return 60;
  const n = parseInt(t, 10);
  return Number.isFinite(n) && n > 0 ? n * 60 : 300;
}

const PRIORITY_SYMBOLS = [
  "BTCUSDT_PERP",
  "BTCUSDT_SPOT",
  "ETHUSDT_PERP",
  "ETHUSDT_SPOT",
  "SOLUSDT_PERP",
  "SOLUSDT_SPOT",
  "XAUUSD",
  "FH_NAS100",
  "EURUSD",
  "USDJPY",
  "GBPUSD",
  "BTCUSD",
  "BTCUSD.PERP",
  
  "ETHUSD",
];

type CatalogSymbol = { symbol: string; name: string; asset_type: string; price_precision?: number };

const LAST_CHART_KEY = "orca_last_chart";
const CHART_TIMEFRAMES = new Set(["1", "5", "15", "60", "240"]);

function readLastChart(): { symbol?: string; tf?: string } {
  try {
    const value = JSON.parse(localStorage.getItem(LAST_CHART_KEY) || "null");
    if (!value || typeof value !== "object") return {};
    return {
      symbol: typeof value.symbol === "string" ? value.symbol : undefined,
      tf: typeof value.tf === "string" && CHART_TIMEFRAMES.has(value.tf) ? value.tf : undefined,
    };
  } catch {
    return {};
  }
}

function saveLastChart() {
  const { symbol, tf } = getState();
  if (!symbol) return;
  try {
    localStorage.setItem(LAST_CHART_KEY, JSON.stringify({ symbol, tf }));
  } catch {
    // Storage may be unavailable; chart selection still works for this session.
  }
}

async function fetchSymbolCatalog(): Promise<CatalogSymbol[]> {
  const catalog: CatalogSymbol[] = [];
  const pageSize = 500;
  for (let offset = 0; ; offset += pageSize) {
    const page: any = await invoke("pia_get_symbols", { limit: pageSize, offset });
    if (!Array.isArray(page?.items)) throw new Error("Invalid PIA symbol catalog");
    catalog.push(...page.items.filter((item: any) => typeof item?.symbol === "string" && item.symbol.length > 0));
    if (!page.items.length || catalog.length >= (Number(page.total) || catalog.length)) break;
  }
  return catalog;
}

// Sparklines reuse cached 1h candle closes from daily-change.ts so watchlist rows avoid duplicate history queries.

export async function loadOverview() {
  try {
    const fearGreed: any = await invoke("pia_get_fear_greed").catch(() => null);
    const pricesRes: any = await invoke("pia_get_prices").catch(() => null);
    const items: any[] = pricesRes?.items || [];
    const catalog = (await fetchSymbolCatalog()).filter((item) => canonicalInstrument(item.symbol) === item.symbol);
    const symList = [...new Set(catalog.map((item) => item.symbol))];
    const symbolInfo = Object.fromEntries(catalog.map((item) => [item.symbol, {
      name: item.name || item.symbol, category: item.asset_type || "Instrument", pricePrecision: item.price_precision,
    }]));

    const fgVal = fearGreed?.value == null ? null : Number(fearGreed.value);
    const fgClass = fearGreed?.classification ?? null;

    const ov = {
      settings: {
        symbols: symList,
        symbolInfo,
        decision_tf: "5",
        decision_tf_minutes: 5,
        symbols_count: pricesRes?.total ?? symList.length,
        tf_profiles: {
          "1": { label: "1M (Ultra-Scalp)", required_rph: 720 },
          "5": { label: "5M (Scalp Institutional)", required_rph: 144 },
          "15": { label: "15M (Intraday)", required_rph: 48 },
          "60": { label: "1H (Swing)", required_rph: 12 },
        },
      },
      data: {
        fear_greed: { value: Number.isFinite(fgVal) ? fgVal : null, classification: fgClass },
      },
    };

    const saved = readLastChart();
    if (saved.symbol) saved.symbol = canonicalInstrument(saved.symbol);
    setState((s) => ({
      ov,
      symbol: s.symbol && symList.includes(s.symbol) ? s.symbol :
        saved.symbol && symList.includes(saved.symbol) ? saved.symbol : symList[0] ?? null,
      tf: s.ov ? s.tf : saved.tf ?? "5",
    }));
  } catch (err) {
    console.warn("Failed to load overview from native Rust SDK:", err);
  }
}

let lastWatchlistSubKey = "";
let lastWatchlistSymbols: string[] = [];

function syncWatchlistRealtime(symbols: string[], force = false) {
  const normalized: string[] = [];
  for (const raw of symbols) {
    if (typeof raw !== "string") continue;
    const sym = raw.trim().toUpperCase();
    if (!sym) continue;
    normalized.push(sym);
    const canon = canonicalInstrument(sym);
    if (canon && canon !== sym) normalized.push(canon);
  }
  const unique = [...new Set(normalized)];
  lastWatchlistSymbols = unique;
  const key = unique.join(",");
  if (!force && key === lastWatchlistSubKey) return;
  lastWatchlistSubKey = key;
  if (typeof window === "undefined" || !(window as any).__TAURI_INTERNALS__) return;
  void invoke("pia_subscribe_symbols", {
    symbols: unique,
    scope: "monitor_watchlist",
    active: false,
  }).catch(() => {});
}

export async function loadMonitor() {
  try {
    const pricesRes: any = await invoke("pia_get_prices");
    const items: any[] = (pricesRes?.items || []).filter((item: any) => canonicalInstrument(item.symbol) === item.symbol);
    const receivedAtMs = Date.now();

    if (items.length > 0) {
      // Sort priority symbols first, then by activity/volume
      const sorted = [...items].sort((a, b) => {
        const ia = PRIORITY_SYMBOLS.indexOf(a.symbol);
        const ib = PRIORITY_SYMBOLS.indexOf(b.symbol);
        if (ia !== -1 && ib !== -1) return ia - ib;
        if (ia !== -1) return -1;
        if (ib !== -1) return 1;
        return (Number(b.volume) || 0) - (Number(a.volume) || 0);
      });

      const info = getState().ov?.settings?.symbolInfo ?? {};
      const crossAssetRows = sorted.filter((item: any) => Object.hasOwn(info, item.symbol)).map((item: any) => {
        const p = Number(item.price);
        const validPrice = item.price != null && Number.isFinite(p) && p > 0;
        const spark = getSparkCloses(item.symbol) ?? [];
        const lastStr = validPrice ? String(item.price) : "";
        const calcPct = validPrice ? dailyChange(item.symbol, p) : null;
        const change = snapshotChange(item, calcPct);
        const metric = (value: unknown) => value == null || value === "" || !Number.isFinite(Number(value)) ? null : Number(value);

        return {
          symbol: item.symbol,
          name: info[item.symbol].name,
          category: String(info[item.symbol].category).toUpperCase(),
          last: lastStr,
          mark: item.mark == null ? null : String(item.mark),
          index: item.index == null ? null : String(item.index),
          pct24h: change.value,
          changeBasis: change.basis,
          source: 'PIA SDK snapshot',
          receivedAtMs,
          high24h: metric(item.high_24h ?? item.high24h),
          low24h: metric(item.low_24h ?? item.low24h),
          turnover24h: metric(item.turnover_24h ?? item.turnover24h),
          oi_value: metric(item.open_interest),
          funding_rate: metric(item.funding_rate),
          spark,
          divergence_bp: null,
          testnet_last: null,
        };
      });
      const rows = crossAssetRows.slice(0, 80);

      const activeSymbol = getState().symbol;
      const benchmarkSymbols = BENCHMARKS.flatMap((b) => [...b.symbols]);
      syncWatchlistRealtime([...rows.map((row: any) => row.symbol), ...benchmarkSymbols]);
      const priorityDailySymbols = [
        ...(activeSymbol ? [activeSymbol] : []),
        ...rows.slice(0, 25).map((row: any) => row.symbol),
        ...benchmarkSymbols,
      ];
      requestDailyChange(priorityDailySymbols);

      const mon = {
        rows,
        crossAssetRows,
        macro: await loadBenchmarks(items),
      };

      setState({ mon });
      return;
    }
  } catch (err) {
    console.warn("Failed to load monitor from native Rust SDK:", err);
  }

  setState({
    mon: {
      rows: [],
      crossAssetRows: [],
      macro: await loadBenchmarks([]),
    },
  });
}

const marketRequests = new Set<string>();
let marketRetryTimer: ReturnType<typeof setTimeout> | null = null;
let marketRetryKey = "";
let marketRetryAttempt = 0;

function clearMarketRetry() {
  if (marketRetryTimer !== null) {
    clearTimeout(marketRetryTimer);
    marketRetryTimer = null;
  }
  marketRetryKey = "";
  marketRetryAttempt = 0;
}

function scheduleMarketRetry(symbol: string, tf: string) {
  const key = `${symbol}:${tf}`;
  if (marketRetryKey !== key) {
    clearMarketRetry();
    marketRetryKey = key;
  }
  if (marketRetryAttempt >= 3 || marketRetryTimer !== null) return;
  marketRetryAttempt += 1;
  const delayMs = marketRetryAttempt * 2_000;
  marketRetryTimer = setTimeout(() => {
    marketRetryTimer = null;
    if (getState().symbol === symbol && getState().tf === tf) {
      void loadMarket();
    }
  }, delayMs);
}

export async function loadMarket() {
  const { symbol, tf } = getState();
  if (!symbol) return;
  const requestKey = `${symbol}:${tf}`;
  if (marketRequests.has(requestKey)) return;
  marketRequests.add(requestKey);
  pauseDailyChange(true);

  try {
    // Chart history must not wait for the separate order book request.
    const referenceHistory = getState().mkt?.symbol === symbol && getState().mkt?.historySource === 'TradingView';
    const candlesRes: any = referenceHistory ? await tradingViewHistory(symbol, tf, 180) : await invoke("pia_get_candles", {
      symbol,
      timeframe: tf,
      limit: 180,
    });
    const historyCursor = candlesRes?.next_before == null ? null : Number(candlesRes.next_before);
    const hasMoreHistory = candlesRes?.has_more === true && historyCursor != null && Number.isFinite(historyCursor);

    if (getState().symbol !== symbol || getState().tf !== tf) return;

    const items: any[] = candlesRes?.items ?? candlesRes?.candles ?? [];
    let bars: Bar[] = [];
    if (items.length > 0) {
      const seenTime = new Set<number>();
      bars = items
        .map((c: any) => ({
          symbol,
          tf,
          time: Number(c.time),
          open: Number(c.open),
          high: Number(c.high),
          low: Number(c.low),
          close: Number(c.close),
          volume: Number(c.volume ?? c.tick_count ?? 0),
        }))
        .filter((b: Bar) => {
          if (!Number.isFinite(b.time) || !Number.isFinite(b.open) || !Number.isFinite(b.high)
            || !Number.isFinite(b.low) || !Number.isFinite(b.close) || !Number.isFinite(b.volume)
            || b.time <= 0 || b.open <= 0 || b.high <= 0 || b.low <= 0 || b.close <= 0
            || seenTime.has(b.time)) return false;
          seenTime.add(b.time);
          return true;
        })
        .sort((a: Bar, b: Bar) => a.time - b.time);
    }

    const currentMkt = getState().mkt;
    let finalBars = bars;
    const sameSource = (currentMkt?.historySource ?? 'PIA') === (candlesRes?.source ?? 'PIA') &&
      currentMkt?.providerSymbol === candlesRes?.provider_symbol;

    const normCur = (currentMkt?.symbol || "").toUpperCase().replace(/[/\\-_]/g, "");
    const normReq = (symbol || "").toUpperCase().replace(/[/\\-_]/g, "");

    if (
      currentMkt &&
      sameSource &&
      normCur === normReq &&
      currentMkt.tf === tf &&
      currentMkt.bars?.length > 0
    ) {
      // Keep pages loaded by left-scroll when the newest 180 candles are polled again.
      const fetchedFirst = bars[0]?.time;
      if (fetchedFirst != null) {
        finalBars = [...currentMkt.bars.filter((b) => b.time < fetchedFirst), ...bars];
      } else {
        return; // An empty refresh must not erase a populated chart.
      }
      // Preserve live active forming bars so periodic polling does not wipe tick progress
      const currentLast = currentMkt.bars[currentMkt.bars.length - 1];
      const fetchedLast = bars[bars.length - 1];
      if (candlesRes?.source !== 'TradingView' && currentLast && fetchedLast && currentLast.time >= fetchedLast.time) {
        const historical = finalBars.filter((b) => b.time < currentLast.time);
        const live = currentMkt.bars.filter((b) => b.time >= currentLast.time);
        finalBars = [...historical, ...live];
      }
    }

    clearMarketRetry();
    const lastBar = finalBars[finalBars.length - 1] || bars[bars.length - 1];
    const mkt = {
      symbol,
      tf,
      ticker: {
        lastPrice: lastBar ? String(lastBar.close) : "",
         high24h: finalBars.length ? String(Math.max(...finalBars.map((b) => b.high))) : null,
         low24h: finalBars.length ? String(Math.min(...finalBars.map((b) => b.low))) : null,
         turnover24h: null,
         openInterest: null,
         fundingRate: null,
      },
      bars: finalBars,
      historyCursor: sameSource && currentMkt?.symbol === symbol && currentMkt.tf === tf && currentMkt.bars?.[0]?.time < (bars[0]?.time ?? Infinity)
        ? currentMkt.historyCursor : hasMoreHistory ? historyCursor : null,
      hasMoreHistory: sameSource && currentMkt?.symbol === symbol && currentMkt.tf === tf && currentMkt.bars?.[0]?.time < (bars[0]?.time ?? Infinity)
        ? currentMkt.hasMoreHistory : hasMoreHistory,
      historyLoaded: true,
      historyError: false,
      historySource: candlesRes?.source ?? 'PIA',
      providerSymbol: candlesRes?.provider_symbol,
      historyReference: candlesRes?.reference,
    };

    setState({ mkt });
  } catch (err) {
    console.warn("Failed to load market from native Rust SDK:", err);
    const currentMkt = getState().mkt;
    if (currentMkt && currentMkt.symbol === symbol && currentMkt.tf === tf && currentMkt.bars?.length > 1) {
      return;
    }
    const mkt = {
      symbol,
      tf,
      ticker: {
        lastPrice: currentMkt?.symbol === symbol && currentMkt?.tf === tf ? currentMkt.ticker?.lastPrice ?? "" : "",
        high24h: null,
        low24h: null,
        turnover24h: null,
        openInterest: null,
        fundingRate: null,
      },
      bars: currentMkt?.symbol === symbol && currentMkt?.tf === tf ? (currentMkt.bars ?? []) : ([] as Bar[]),
      historyCursor: null,
      hasMoreHistory: false,
      historyLoaded: false,
      historyError: true,
    };
    if (getState().symbol === symbol && getState().tf === tf) {
      setState({ mkt });
      scheduleMarketRetry(symbol, tf);
    }
  } finally {
    pauseDailyChange(false);
    marketRequests.delete(requestKey);
  }
}

let orderbookRequestInFlight = false;

/** Refresh the active exchange book independently of candle/history requests. */
export async function loadOrderbook() {
  const symbol = getState().symbol;
  if (!symbol || orderbookRequestInFlight) return;
  const current = getState().book;
  const now = Date.now();
  if (current?.symbol === symbol && current.isLive && !current.synthetic &&
      current.depthType === "exchange_l2_snapshot" &&
      (current.receivedAtMs ?? 0) - now <= 5_000 && now - (current.receivedAtMs ?? 0) < 7_000 &&
      (current.sourceTimestampMs ?? 0) - now <= 5_000 && now - (current.sourceTimestampMs ?? 0) < 7_000) return;
  orderbookRequestInFlight = true;
  try {
    const snapshot: any = await invoke("pia_get_orderbook", { symbol });
    if (snapshot?.is_live !== true || snapshot?.synthetic === true || snapshot?.depth_type !== "exchange_l2_snapshot") return;
    const sourceTimestampMs = Number(snapshot.source_timestamp_ms);
    const receivedAtMs = Number(snapshot.received_at_ms);
    const responseTime = Date.now();
    if (!Number.isFinite(sourceTimestampMs) || !Number.isFinite(receivedAtMs) ||
        sourceTimestampMs > responseTime + 5_000 || receivedAtMs > responseTime + 5_000 ||
        responseTime - sourceTimestampMs > 10_000 || responseTime - receivedAtMs > 10_000) return;
    const bids: [number, number][] = (snapshot.bids ?? []).map((level: any) =>
      [Number(level.price), Number(level.size)] as [number, number]);
    const asks: [number, number][] = (snapshot.asks ?? []).map((level: any) =>
      [Number(level.price), Number(level.size)] as [number, number]);
    if (!bids.length || !asks.length || [...bids, ...asks].some(([price, size]) =>
      !Number.isFinite(price) || price <= 0 || !Number.isFinite(size) || size <= 0) ||
      bids[0][0] >= asks[0][0]) return;
    const book: Book = { symbol, bids, asks, ts: sourceTimestampMs, sourceTimestampMs,
      receivedAtMs, venue: snapshot.venue, instrumentId: snapshot.instrument_id,
      sizeUnit: snapshot.size_unit, depthType: snapshot.depth_type, synthetic: false, isLive: true };
    setState((state) => {
      if (state.symbol !== symbol || (state.book?.sourceTimestampMs ?? 0) > sourceTimestampMs) return {};
      return { book };
    });
  } catch (error) {
    console.warn("Order book refresh failed:", error);
  } finally {
    orderbookRequestInFlight = false;
  }
}

const historyPending = new Set<string>();

const MAX_HISTORY_BARS = 5000;

export async function loadOlderCandles(symbol: string, tf: string, before: number): Promise<void> {
  const requestKey = `${symbol}:${tf}:${before}`;
  if (historyPending.has(requestKey)) return;
  historyPending.add(requestKey);
  pauseDailyChange(true);
  try {
    const response: any = getState().mkt?.historySource === 'TradingView'
      ? await tradingViewHistory(symbol, tf, 180, before)
      : await invoke("pia_get_candles", { symbol, timeframe: tf, limit: 180, before });
    const items: any[] = response?.items ?? response?.candles ?? [];
    if (!Array.isArray(items)) throw new Error("Invalid candle history response");
    const older: Bar[] = items.map((c: any) => ({
      symbol, tf, time: Number(c.time), open: Number(c.open), high: Number(c.high),
      low: Number(c.low), close: Number(c.close), volume: Number(c.volume ?? c.tick_count ?? 0),
    })).filter((b: Bar) => Number.isFinite(b.time) && b.time > 0 &&
      [b.open, b.high, b.low, b.close, b.volume].every(Number.isFinite) &&
      b.open > 0 && b.high > 0 && b.low > 0 && b.close > 0);

    setState((state) => {
      const current = state.mkt;
      if (!current || current.symbol !== symbol || current.tf !== tf || current.historyCursor !== before) return {};
      if ((current.historySource ?? 'PIA') !== (response?.source ?? 'PIA') || current.providerSymbol !== response?.provider_symbol) return {};
      const first = current.bars[0]?.time ?? Infinity;
      const unique = new Map<number, Bar>();
      for (const bar of older) if (bar.time < first) unique.set(bar.time, bar);
      const rawCombined = [...unique.values(), ...current.bars].sort((a, b) => a.time - b.time);
      const capped = rawCombined.length >= MAX_HISTORY_BARS;
      const combined = rawCombined.length > MAX_HISTORY_BARS ? rawCombined.slice(-MAX_HISTORY_BARS) : rawCombined;
      const next = response?.next_before == null ? null : Number(response.next_before);
      const hasMore = !capped && response?.has_more === true && Number.isFinite(next) && next! < before && unique.size > 0;
      return { mkt: { ...current, bars: combined, historyCursor: hasMore ? next : null, hasMoreHistory: hasMore } };
    });
  } catch (error) {
    console.warn(`Older candles unavailable for ${symbol} ${tf}:`, error);
  } finally {
    pauseDailyChange(false);
    historyPending.delete(requestKey);
  }
}

export type LoadNewsOptions = {
  q?: string;
  source?: string;
  limit?: number;
  offset?: number;
  append?: boolean;
  silent?: boolean;
};

let latestNewsRequestSeq = 0;

function normalizeNewsItem(item: any, idx: number): NewsHeadline {
  const rawContent =
    typeof item?.content === "string"
      ? decodeNewsEntities(item.content)
      : typeof item?.original_content === "string"
        ? decodeNewsEntities(item.original_content)
        : "";
  const rawSummary = decodeNewsEntities(
    typeof item?.summary === "string" ? item.summary : "",
  );
  const symbols: string[] = Array.isArray(item?.symbols)
    ? item.symbols
        .filter((v: unknown): v is string => typeof v === "string" && Boolean(v.trim()))
        .map((v: string) => v.trim().toUpperCase())
    : typeof item?.currency_pairs === "string"
      ? item.currency_pairs
          .split(",")
          .map((v: string) => v.trim().toUpperCase())
          .filter(Boolean)
      : [];

  return {
    id: String(item?.id || item?.article_id || `news-${idx}`),
    title: decodeNewsEntities(
      item?.title || item?.original_title || "Untitled news item",
    ),
    source: item?.source_name || item?.source || "Unknown source",
    url: item?.url || item?.original_url || "",
    media_url: item?.media_url || item?.image || item?.image_url || item?.thumbnail || null,
    published_at: (() => {
      const raw = item?.published_at ?? item?.publishedAt ?? item?.pub_date ?? item?.date;
      if (raw == null || raw === "") return null;
      const millis = typeof raw === "number" || /^\d+$/.test(String(raw))
        ? Number(raw) * (Number(raw) < 1e12 ? 1000 : 1)
        : Date.parse(String(raw));
      return Number.isFinite(millis) ? Math.floor(millis / 1000) : null;
    })(),
    impact: item?.impact_level == null ? null : String(item.impact_level).toUpperCase(),
    sentiment: item?.sentiment == null ? null : String(item.sentiment).toUpperCase(),
    summary: rawSummary || (rawContent ? rawContent.slice(0, 260) : ""),
    content: rawContent,
    symbols,
    category: typeof item?.category === "string" ? item.category : undefined,
  };
}

function newsItemKey(item: NewsHeadline): string {
  if (item.id && !item.id.startsWith("news-")) return `id:${item.id}`;
  if (item.url) return `url:${item.url}`;
  return `title:${item.source}:${item.title}`.toLowerCase();
}

function mergeUniqueHeadlines(
  existing: NewsHeadline[],
  incoming: NewsHeadline[],
): { items: NewsHeadline[]; addedCount: number } {
  const byKey = new Map<string, NewsHeadline>();
  for (const item of existing) {
    byKey.set(newsItemKey(item), item);
  }
  let addedCount = 0;
  for (const item of incoming) {
    const key = newsItemKey(item);
    const prev = byKey.get(key);
    if (!prev) {
      addedCount += 1;
      byKey.set(key, item);
    } else {
      byKey.set(key, {
        ...prev,
        ...item,
        content: item.content.length >= prev.content.length ? item.content : prev.content,
        summary: item.summary.length >= prev.summary.length ? item.summary : prev.summary,
        symbols: item.symbols.length ? item.symbols : prev.symbols,
      });
    }
  }
  const items = Array.from(byKey.values()).sort(
    (a, b) => (b.published_at ?? -Infinity) - (a.published_at ?? -Infinity),
  );
  return { items, addedCount };
}

function collectSources(existing: string[], items: NewsHeadline[]): string[] {
  const set = new Set(existing);
  for (const item of items) {
    if (item.source && item.source !== "Unknown source") {
      set.add(item.source);
    }
  }
  return Array.from(set).sort((a, b) => a.localeCompare(b));
}

export async function loadNews(rawOptions?: LoadNewsOptions | unknown) {
  const options: LoadNewsOptions =
    rawOptions &&
    typeof rawOptions === "object" &&
    !("nativeEvent" in rawOptions) &&
    !("preventDefault" in rawOptions)
      ? (rawOptions as LoadNewsOptions)
      : {};
  const isBackgroundPoll = !rawOptions;
  const currentNews = getState().news;
  const query = options.q !== undefined ? options.q : currentNews.query;
  const source = options.source !== undefined ? options.source : currentNews.source;
  const limit = Math.min(200, Math.max(1, options.limit ?? 100));
  const offset = Math.max(0, options.offset ?? 0);
  const append = Boolean(options.append);
  const silent = options.silent ?? (isBackgroundPoll && currentNews.headlines.length > 0);
  const seq = ++latestNewsRequestSeq;

  if (!silent) {
    setState((s) => ({
      news: {
        ...s.news,
        loading: !append,
        loadingMore: append,
        query,
        source,
        error: null,
      },
    }));
  } else if (append) {
    setState((s) => ({
      news: { ...s.news, loadingMore: true, error: null },
    }));
  }

  try {
    const res: any = await invoke("pia_get_news", {
      limit,
      offset,
      q: query.trim() || undefined,
      source: source.trim() || undefined,
    });
    if (seq !== latestNewsRequestSeq) return;

    const rawItems: any[] = Array.isArray(res?.items) ? res.items : [];
    const mapped = rawItems
      .map((item, idx) => normalizeNewsItem(item, offset + idx))
      .sort((a, b) => (b.published_at ?? -Infinity) - (a.published_at ?? -Infinity));

    const prevHeadlines = getState().news.headlines;
    const preservePaginatedPool = append || (isBackgroundPoll && prevHeadlines.length > limit);
    const { items: nextHeadlines, addedCount } = preservePaginatedPool
      ? mergeUniqueHeadlines(prevHeadlines, mapped)
      : { items: mapped, addedCount: mapped.length };

    const apiTotal = typeof res?.total === "number" && Number.isFinite(res.total) ? res.total : null;
    const hasExplicitHasMore = typeof res?.has_more === "boolean";
    const cappedHeadlines = nextHeadlines.slice(0, 1000);
    const hasMore = hasExplicitHasMore
      ? Boolean(res.has_more)
      : append
        ? addedCount > 0 && rawItems.length >= limit && cappedHeadlines.length < 1000
        : rawItems.length >= limit;
    const total = hasExplicitHasMore
      ? apiTotal
      : apiTotal != null && apiTotal > cappedHeadlines.length
        ? apiTotal
        : null;

    setState((s) => ({
      news: {
        ...s.news,
        headlines: cappedHeadlines,
        total,
        hasMore,
        loading: false,
        loadingMore: false,
        query,
        source,
        sources: collectSources(s.news.sources, cappedHeadlines),
        error: null,
      },
    }));
    return;
  } catch (err) {
    if (seq !== latestNewsRequestSeq) return;
    console.warn("Failed to load news from native Rust SDK:", err);
    setState((s) => ({
      news: {
        ...s.news,
        loading: false,
        loadingMore: false,
        error: err instanceof Error ? err.message : String(err),
      },
    }));
  }
}

export async function loadMoreNews() {
  const { loading, loadingMore, hasMore, query, source, headlines } = getState().news;
  if (loading || loadingMore || !hasMore) return;
  await loadNews({
    q: query,
    source,
    limit: 100,
    offset: headlines.length,
    append: true,
    silent: true,
  });
}

export async function loadNewsSources() {
  try {
    const res: any = await invoke("pia_get_news_sources");
    const rawItems: any[] = Array.isArray(res?.items) ? res.items : [];
    const fetched = rawItems
      .map((item) => (typeof item?.name === "string" ? item.name.trim() : ""))
      .filter(Boolean);
    if (fetched.length > 0) {
      setState((s) => ({
        news: {
          ...s.news,
          sources: Array.from(new Set([...s.news.sources, ...fetched])).sort((a, b) =>
            a.localeCompare(b),
          ),
        },
      }));
    }
  } catch (err) {
    console.warn("Failed to load news sources:", err);
  }
}

export function openNewsReader(article: NewsHeadline) {
  setState({ modal: { kind: "news-reader", data: article } });
}

export function selectSymbol(symbol: string) {
  symbol = canonicalInstrument(symbol);
  if (getState().symbol === symbol || !getState().ov?.settings?.symbols?.includes(symbol)) return;
  clearMarketRetry();
  log("SYSTEM", "info", `Active symbol changed to ${symbol}`);
  setState({ symbol, mkt: null, book: null, tape: [], tickHistory: [] });
  saveLastChart();
  // Dynamically subscribe on native background thread
  invoke("pia_subscribe_symbols", { symbols: [symbol], active: true }).catch(() => {});
  loadMarket().catch(() => {});
  void loadOrderbook();
}

export function selectTf(tf: string) {
  if (getState().tf === tf) return;
  clearMarketRetry();
  log("SYSTEM", "info", `Chart resolution changed to ${tf}m`);
  setState({ tf, mkt: null });
  saveLastChart();
  loadMarket().catch(() => {});
}

export function connectSocket() {
  const s = getState();
  const initialSymbols = [
    ...new Set(
      [
        s.symbol,
        ...(s.mon?.rows ?? []).map((row: any) => row.symbol),
        ...PRIORITY_SYMBOLS,
        ...BENCHMARKS.flatMap((b) => [...b.symbols]),
      ]
        .filter((symbol): symbol is string => typeof symbol === "string" && symbol.length > 0)
        .map((symbol) => symbol.trim().toUpperCase()),
    ),
  ];

  let lastConnected: boolean | null = null;
  let lastSocketError: string | null = null;

  const unsubscribe = subscribeNativeRealtime((batch: RealtimePollResponse) => {
    try {
      const now = Date.now();
      const st = getState();
      const previousTicks = st.ticks;

      let nextConnected = st.socket.connected;
      let nextSocketError = st.socket.error ?? null;
      let statusChanged = false;

      if (batch.status?.connected !== undefined) {
        const statusConnected = Boolean(batch.status.connected);
        const statusErr = batch.status.error ? String(batch.status.error) : null;
        if (lastConnected !== statusConnected || lastSocketError !== statusErr) {
          if (lastConnected !== statusConnected) {
            if (statusConnected && lastWatchlistSymbols.length > 0) {
              syncWatchlistRealtime(lastWatchlistSymbols, true);
            }
            log(
              "SYSTEM",
              statusConnected ? "info" : "warn",
              `WebSocket Gateway: ${statusConnected ? "CONNECTED" : "DISCONNECTED"}${statusErr ? ` — ${statusErr}` : ""}`,
            );
          }
          lastConnected = statusConnected;
          lastSocketError = statusErr;
          nextConnected = statusConnected;
          nextSocketError = statusErr;
          statusChanged = true;
        }
      }

      const tickPatch: Record<string, Tick> = {};
      let tickCount = 0;
      for (const nt of batch.ticks) {
        if (!nt?.s || !Number.isFinite(nt.p) || nt.p <= 0) continue;
        const sym = nt.s.toUpperCase();
        const prevTick = previousTicks[sym];
        const calcPct = dailyChange(sym, nt.p);
        const isLive = nt.live !== false;
        const pct =
          typeof nt.chg24 === "number" && Number.isFinite(nt.chg24)
            ? nt.chg24
            : calcPct !== null
              ? calcPct
              : prevTick?.pct24h ?? null;
        const basis =
          typeof nt.chg24 === "number" && Number.isFinite(nt.chg24)
            ? "Provider 24h"
            : calcPct !== null
              ? "Cached hourly baseline (approx.)"
              : prevTick?.changeBasis;

        const nextTick: Tick = {
          last: String(nt.p),
          mark: String(nt.p),
          bid: nt.bid == null ? prevTick?.bid : String(nt.bid),
          ask: nt.ask == null ? prevTick?.ask : String(nt.ask),
          pct24h: pct,
          changeBasis: basis,
          source: isLive ? "PIA stream" : "PIA stream snapshot",
          receivedAtMs: now,
          sourceTimestampMs: isLive && nt.t > 0 ? nt.t : undefined,
          ts: nt.t || now,
        };
        tickPatch[sym] = nextTick;
        const canon = canonicalInstrument(sym);
        if (canon !== sym) {
          tickPatch[canon] = nextTick;
        }
        tickCount++;
      }

      let nextBook: Book | undefined;
      if (batch.orderbook) {
        const snapshot = batch.orderbook;
        const selected = st.symbol;
        if (snapshot && selected && String(snapshot.symbol).toUpperCase() === selected.toUpperCase()) {
          const bids: [number, number][] = (snapshot.bids ?? []).map((level: any) =>
            [Number(level.price), Number(level.size)] as [number, number],
          );
          const asks: [number, number][] = (snapshot.asks ?? []).map((level: any) =>
            [Number(level.price), Number(level.size)] as [number, number],
          );
          const sourceTimestampMs = Number(snapshot.source_timestamp_ms);
          const receivedAtMs = Number(snapshot.received_at_ms);
          const validLevels =
            !snapshot.synthetic &&
            snapshot.is_live === true &&
            bids.length > 0 &&
            asks.length > 0 &&
            ![...bids, ...asks].some(([p, sz]) => !Number.isFinite(p) || p <= 0 || !Number.isFinite(sz) || sz <= 0) &&
            bids[0][0] < asks[0][0];
          const validTimes =
            Number.isFinite(sourceTimestampMs) &&
            Number.isFinite(receivedAtMs) &&
            now - sourceTimestampMs <= 10_000 &&
            sourceTimestampMs <= now + 5_000 &&
            now - receivedAtMs <= 10_000 &&
            receivedAtMs <= now + 5_000;
          if (validLevels && validTimes && !(st.book?.sourceTimestampMs && st.book.sourceTimestampMs > sourceTimestampMs)) {
            nextBook = {
              symbol: selected,
              bids,
              asks,
              ts: sourceTimestampMs,
              sourceTimestampMs,
              receivedAtMs,
              venue: snapshot.venue,
              instrumentId: snapshot.instrument_id,
              sizeUnit: snapshot.size_unit,
              depthType: snapshot.depth_type,
              synthetic: false,
              isLive: true,
            };
          }
        }
      }

      const currentActiveSymbol = st.symbol;
      const normActive = (currentActiveSymbol || "").toUpperCase().replace(/[/\\-_]/g, "");
      let activeEvents = normActive
        ? batch.activeTicks.filter(
            (item) =>
              item &&
              typeof item.symbol === "string" &&
              item.symbol.toUpperCase().replace(/[/\\-_]/g, "") === normActive,
          )
        : [];

      // Fallback for detached windows watching another symbol not equal to main's active_symbol.
      if (activeEvents.length === 0 && normActive) {
        const matched = batch.ticks.find(
          (nt) => nt.live !== false && nt.s.toUpperCase().replace(/[/\\-_]/g, "") === normActive,
        );
        if (matched) {
          activeEvents = [
            {
              symbol: matched.s,
              price: matched.p,
              quantity: matched.v,
              is_buyer_maker: matched.d === -1 ? true : matched.d === 1 ? false : undefined,
              bid: matched.bid,
              ask: matched.ask,
              trade_time_ms: matched.t,
            },
          ];
        }
      }

      const newHistoryPoints: Array<{ price: number; receivedAt: number; count: number }> = [];
      const newTapeEntries: TapeEntry[] = [];
      const selectedMarket = st.mkt;
      let activeMkt = selectedMarket?.historySource === "TradingView" ? null : selectedMarket;
      let bootstrapMkt: any = null;
      const assetType = String(st.ov?.settings?.symbolInfo?.[currentActiveSymbol || ""]?.category ?? "").toLowerCase();
      const isUsdtPair =
        assetType === "crypto" &&
        (normActive.endsWith("USDT") || normActive.endsWith("USDTSPOT") || normActive.endsWith("USDTPERP"));

      if (activeEvents.length > 0 && currentActiveSymbol) {
        triggerTickAudio();
        const d = new Date(now);
        const timeStr = `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}:${String(d.getSeconds()).padStart(2, "0")}`;

        for (let i = 0; i < activeEvents.length; i++) {
          const raw = activeEvents[i];
          const price = Number(raw?.price);
          if (!Number.isFinite(price) || price <= 0) continue;
          const quantity = Number(raw?.quantity ?? raw?.volume);
          const bucket = Math.floor(now / 100) * 100;
          const prevBucket = newHistoryPoints[newHistoryPoints.length - 1];
          if (prevBucket?.receivedAt === bucket) {
            prevBucket.price = price;
            prevBucket.count += 1;
          } else {
            newHistoryPoints.push({ price, receivedAt: bucket, count: 1 });
          }

          const id = `${normActive}-${now}-${i}-${Math.random().toString(36).slice(2, 6)}`;
          if (isUsdtPair) {
            if (Number.isFinite(quantity) && quantity > 0 && typeof raw?.is_buyer_maker === "boolean") {
              newTapeEntries.unshift({
                kind: "trade",
                id,
                side: raw.is_buyer_maker ? "SELL" : "BUY",
                size: quantity,
                price,
                time: timeStr,
              });
            }
          } else if (assetType) {
            const bid = raw?.bid == null ? null : Number(raw.bid);
            const ask = raw?.ask == null ? null : Number(raw.ask);
            newTapeEntries.unshift({
              kind: "quote",
              id,
              price,
              time: timeStr,
              bid: bid !== null && Number.isFinite(bid) && bid > 0 ? bid : null,
              ask: ask !== null && Number.isFinite(ask) && ask > 0 ? ask : null,
            });
          }

          if (activeMkt?.symbol === currentActiveSymbol && activeMkt?.tf === st.tf && !activeMkt.bars.length) {
            if (activeMkt.historyLoaded === true && !activeMkt.historyError) {
              const sourceTimeMs = Number(raw?.trade_time_ms ?? raw?.timestamp_ms);
              if (Number.isFinite(sourceTimeMs) && sourceTimeMs > 0 && sourceTimeMs <= now + 5_000) {
                const intervalSec = tfToSeconds(activeMkt.tf);
                const firstBar: Bar = {
                  symbol: currentActiveSymbol,
                  tf: activeMkt.tf,
                  time: Math.floor(sourceTimeMs / 1000 / intervalSec) * intervalSec,
                  open: price,
                  high: price,
                  low: price,
                  close: price,
                  volume:
                    typeof raw?.is_buyer_maker === "boolean" && Number.isFinite(quantity) && quantity > 0 ? quantity : 0,
                };
                activeMkt = { ...activeMkt, bars: [firstBar], ticker: { ...activeMkt.ticker, lastPrice: String(price) } };
                bootstrapMkt = activeMkt;
              }
            }
          } else if (activeMkt?.bars?.length && activeMkt.symbol === currentActiveSymbol && activeMkt.tf === st.tf) {
            const bars = activeMkt.bars;
            const lastBar = bars[bars.length - 1];
            const intervalSec = tfToSeconds(activeMkt.tf);
            const tradeVolume =
              typeof raw?.is_buyer_maker === "boolean" && Number.isFinite(quantity) && quantity > 0 ? quantity : 0;

            const sourceTimeMs = raw?.trade_time_ms ?? raw?.timestamp_ms ?? now;
            let tickSec = Math.floor(Number(sourceTimeMs) / 1000);
            if (!Number.isFinite(tickSec) || tickSec <= 0) {
              tickSec = Math.floor(now / 1000);
            }

            const barStartSec = Math.floor(Math.max(tickSec, lastBar.time) / intervalSec) * intervalSec;
            let updatedBar: Bar;
            if (barStartSec === lastBar.time) {
              updatedBar = {
                ...lastBar,
                symbol: currentActiveSymbol,
                tf: activeMkt.tf,
                high: Math.max(lastBar.high, price),
                low: Math.min(lastBar.low, price),
                close: price,
                volume: Number(((lastBar.volume || 0) + tradeVolume).toFixed(4)),
              };
              bars[bars.length - 1] = updatedBar;
            } else if (barStartSec > lastBar.time) {
              updatedBar = {
                symbol: currentActiveSymbol,
                tf: activeMkt.tf,
                time: barStartSec,
                open: price,
                high: price,
                low: price,
                close: price,
                volume: Number(tradeVolume.toFixed(4)),
              };
              bars.push(updatedBar);
              if (bars.length > 500) bars.shift();
            } else {
              updatedBar = {
                ...lastBar,
                symbol: currentActiveSymbol,
                tf: activeMkt.tf,
                high: Math.max(lastBar.high, price),
                low: Math.min(lastBar.low, price),
                close: price,
                volume: Number(((lastBar.volume || 0) + tradeVolume).toFixed(4)),
              };
              bars[bars.length - 1] = updatedBar;
            }
            pushBar(updatedBar);
          }
        }
      }

      if (
        !statusChanged &&
        tickCount === 0 &&
        !nextBook &&
        newTapeEntries.length === 0 &&
        newHistoryPoints.length === 0 &&
        !bootstrapMkt
      ) {
        return;
      }

      setState((prev) => {
        const patch: Partial<typeof prev> = {};
        if (statusChanged || tickCount > 0 || nextBook) {
          patch.socket = {
            ...prev.socket,
            connected: statusChanged ? nextConnected : prev.socket.connected,
            error: statusChanged ? nextSocketError : prev.socket.error,
            lastMsg: tickCount > 0 || nextBook ? now : prev.socket.lastMsg,
            msgs: tickCount > 0 || nextBook ? prev.socket.msgs + 1 : prev.socket.msgs,
          };
        }
        if (tickCount > 0) {
          patch.ticks = { ...prev.ticks, ...tickPatch };
        }
        if (nextBook) {
          patch.book = nextBook;
        }
        if (bootstrapMkt && prev.symbol === bootstrapMkt.symbol && prev.tf === bootstrapMkt.tf) {
          patch.mkt = bootstrapMkt;
        }
        if (newTapeEntries.length > 0 && prev.symbol === currentActiveSymbol) {
          patch.tape = [...newTapeEntries.slice(0, 30), ...prev.tape].slice(0, 30);
        }
        if (newHistoryPoints.length > 0 && prev.symbol === currentActiveSymbol) {
          const tickHistory = prev.tickHistory.filter((point) => point.receivedAt >= now - 30_000);
          for (const point of newHistoryPoints) {
            const previous = tickHistory[tickHistory.length - 1];
            if (previous?.receivedAt === point.receivedAt) {
              tickHistory[tickHistory.length - 1] = { ...point, count: (previous.count ?? 1) + point.count };
            } else {
              tickHistory.push(point);
            }
          }
          patch.tickHistory = tickHistory.slice(-320);
        }
        return patch;
      });
    } catch (e) {
      console.warn("Error processing native realtime batch:", e);
    }
  });

  void invoke("pia_start_realtime", { initialSymbols })
    .then(() => {
      if (lastWatchlistSymbols.length > 0) {
        syncWatchlistRealtime(lastWatchlistSymbols, true);
      }
    })
    .catch((error) => {
      console.error("Failed to attach native Rust realtime streamer:", error);
      setState((st) => ({ socket: { ...st.socket, connected: false, error: String(error) } }));
    });

  return () => {
    unsubscribe();
  };
}
