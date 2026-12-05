import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { Bar, Book, getState, pushBar, setState, Tick } from "./store";
import { dailyChange, getSparkCloses, pauseDailyChange, request as requestDailyChange } from "./daily-change";
import { log } from "./logger";
import { playTerminalSound } from "./audio";
import { snapshotChange } from "./market-overview";
import { treasuryObservation, type TreasuryQuote } from "./treasury";
import { attachRealtime } from "./realtime-listeners";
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
      const combined = [...unique.values(), ...current.bars].sort((a, b) => a.time - b.time);
      const next = response?.next_before == null ? null : Number(response.next_before);
      const hasMore = response?.has_more === true && Number.isFinite(next) && next! < before && unique.size > 0;
      return { mkt: { ...current, bars: combined, historyCursor: hasMore ? next : null, hasMoreHistory: hasMore } };
    });
  } catch (error) {
    console.warn(`Older candles unavailable for ${symbol} ${tf}:`, error);
  } finally {
    pauseDailyChange(false);
    historyPending.delete(requestKey);
  }
}

export async function loadNews() {
  try {
    const res: any = await invoke("pia_get_news");
    const items: any[] = res?.items || [];

    if (items.length > 0) {
      const headlines = items.map((item: any, idx: number) => ({
        id: item.id || `news-${idx}`,
        title: item.title || item.original_title || "Untitled news item",
        source: item.source_name || item.source || "Unknown source",
        url: item.url || item.original_url || "",
        media_url: item.media_url || item.image || item.image_url || item.thumbnail || null,
        published_at: (() => {
          const raw = item.published_at ?? item.publishedAt ?? item.pub_date ?? item.date;
          if (raw == null || raw === "") return null;
          const millis = typeof raw === "number" || /^\d+$/.test(String(raw))
            ? Number(raw) * (Number(raw) < 1e12 ? 1000 : 1)
            : Date.parse(String(raw));
          return Number.isFinite(millis) ? Math.floor(millis / 1000) : null;
        })(),
        impact: item.impact_level == null ? null : String(item.impact_level).toUpperCase(),
        sentiment: item.sentiment == null ? null : String(item.sentiment).toUpperCase(),
        summary: item.summary || item.content?.slice(0, 180) || "",
      })).sort((a: any, b: any) => (b.published_at ?? -Infinity) - (a.published_at ?? -Infinity)).slice(0, 30);

      setState({
        news: {
          headlines,
          forecasts: [],
        },
      });
      return;
    }
  } catch (err) {
    console.warn("Failed to load news from native Rust SDK:", err);
  }
  setState({ news: { headlines: [], forecasts: [] } });
}

export function selectSymbol(symbol: string) {
  symbol = canonicalInstrument(symbol);
  if (getState().symbol === symbol || !getState().ov?.settings?.symbols?.includes(symbol)) return;
  clearMarketRetry();
  log("SYSTEM", "info", `Active symbol changed to ${symbol}`);
  setState({ symbol, mkt: null, book: null, tape: [], tickHistory: [] });
  saveLastChart();
  // Dynamically subscribe on native background thread
  invoke("pia_subscribe_symbols", { symbols: [symbol] }).catch(() => {});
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
  const initialSymbols = [...new Set([s.symbol, ...(s.ov?.settings?.symbols ?? []).slice(0, 5)].filter((symbol): symbol is string => typeof symbol === "string" && symbol.length > 0))];

  // Register status and data listeners before starting/re-attaching native streaming.
  const statusReady = listen("pia-realtime-status", (event: any) => {
    const payload = event.payload;
    if (payload?.connected !== undefined) {
      log("SYSTEM", payload.connected ? "info" : "warn", `WebSocket Gateway: ${payload.connected ? "CONNECTED" : "DISCONNECTED"}${payload.error ? ` — ${payload.error}` : ""}`);
      setState((st) => ({
        socket: {
          ...st.socket,
          connected: Boolean(payload.connected),
          error: payload.error || null,
        },
      }));
    }
  });

  // 3. Listen for live high-frequency ticks & trades directly from native Rust background thread
  let lastStateFlush = 0;
  let pendingTicks: Record<string, Tick> = {};
  let pendingHistory: Array<{ price: number; receivedAt: number; count: number }> = [];
  let pendingHistorySymbol: string | null = null;
  let flushTimer: ReturnType<typeof setTimeout> | null = null;
  const flushTicks = () => {
    flushTimer = null;
    if (!Object.keys(pendingTicks).length && !pendingHistory.length) return;
    const flush = pendingTicks;
    const history = pendingHistory;
    pendingTicks = {};
    pendingHistory = [];
    lastStateFlush = Date.now();
    const activeHistory = pendingHistorySymbol === getState().symbol ? history : [];
    pendingHistorySymbol = null;
    setState((st) => {
      // Merge buckets across flush boundaries; a busy feed must not evict the
      // entire 30-second trace after only 240 individual trades.
      const tickHistory = st.tickHistory.filter((point) => point.receivedAt >= lastStateFlush - 30_000);
      for (const point of activeHistory) {
        const previous = tickHistory[tickHistory.length - 1];
        if (previous?.receivedAt === point.receivedAt) {
          tickHistory[tickHistory.length - 1] = { ...point, count: (previous.count ?? 1) + point.count };
        } else {
          tickHistory.push(point);
        }
      }
      return {
        socket: { ...st.socket, lastMsg: lastStateFlush, msgs: st.socket.msgs + 1 },
        ticks: { ...st.ticks, ...flush },
        tickHistory: tickHistory.slice(-320),
      };
    });
  };

  const eventReady = listen("pia-realtime-event", (event: any) => {
    try {
      const msg = event.payload;
      if (!msg) return;

      const now = Date.now();

      if (msg.event === "orderbook.snapshot") {
        const snapshot = msg.data?.book;
        const selected = getState().symbol;
        if (!snapshot || String(snapshot.symbol).toUpperCase() !== selected?.toUpperCase()) return;
        const bids: [number, number][] = (snapshot.bids ?? []).map((level: any) =>
          [Number(level.price), Number(level.size)] as [number, number]);
        const asks: [number, number][] = (snapshot.asks ?? []).map((level: any) =>
          [Number(level.price), Number(level.size)] as [number, number]);
        if (snapshot.synthetic || snapshot.is_live !== true || !bids.length || !asks.length ||
            [...bids, ...asks].some(([price, size]) => !Number.isFinite(price) || price <= 0 || !Number.isFinite(size) || size <= 0) ||
            bids[0][0] >= asks[0][0]) return;
        const sourceTimestampMs = Number(snapshot.source_timestamp_ms);
        const receivedAtMs = Number(snapshot.received_at_ms);
        if (!Number.isFinite(sourceTimestampMs) || now - sourceTimestampMs > 10_000 || sourceTimestampMs > now + 5_000 ||
            !Number.isFinite(receivedAtMs) || now - receivedAtMs > 10_000 || receivedAtMs > now + 5_000) return;
        const book: Book = { symbol: selected, bids, asks, ts: sourceTimestampMs,
          sourceTimestampMs, receivedAtMs, venue: snapshot.venue, instrumentId: snapshot.instrument_id,
          sizeUnit: snapshot.size_unit, depthType: snapshot.depth_type, synthetic: false, isLive: true };
        setState((state) => {
          if (state.symbol !== selected || state.book?.sourceTimestampMs && state.book.sourceTimestampMs > sourceTimestampMs) return {};
          return { book };
        });
        return;
      }

      // Handle market.snapshot event if present
      if (msg.event === "market.snapshot" && Array.isArray(msg.data?.items)) {
        if (flushTimer) clearTimeout(flushTimer);
        flushTicks();
        const snapshotTicks: Record<string, Tick> = {};
        const previousTicks = getState().ticks;
        for (const item of msg.data.items) {
          if (!item.symbol || item.price === undefined) continue;
          const s = String(item.symbol).toUpperCase();
          const p = Number(item.price);
          if (!Number.isFinite(p) || p <= 0) continue;
          const rawPct = item.change_24h_pct ?? item.change_24h;
          const pct = typeof rawPct === "number" || (typeof rawPct === "string" && rawPct.trim() !== "")
            ? Number(rawPct) : NaN;
          snapshotTicks[s] = {
            last: String(p),
            mark: String(item.mark ?? p),
            bid: item.bid == null ? undefined : String(item.bid),
            ask: item.ask == null ? undefined : String(item.ask),
            pct24h: Number.isFinite(pct) ? pct : previousTicks[s]?.pct24h ?? null,
            changeBasis: Number.isFinite(pct) ? 'Provider 24h' : undefined,
            source: 'PIA stream snapshot',
            receivedAtMs: now,
            ts: now,
          };
        }
        setState((st) => ({
          ticks: { ...st.ticks, ...snapshotTicks },
        }));
        return;
      }

      const tick = msg.data?.tick || (msg.data?.price !== undefined ? msg.data : null);

      if (tick && tick.symbol && tick.price !== undefined) {
        const sym = String(tick.symbol).toUpperCase();
        const price = Number(tick.price);
        if (!Number.isFinite(price) || price <= 0) return;

        const quantity = Number(tick.quantity ?? tick.volume);

        const currentTicks = getState().ticks;
        const prevTick = currentTicks[sym];

        const calcPct = dailyChange(sym, price);
        pendingTicks[sym] = {
          last: String(price),
          mark: String(tick.mark ?? price),
          bid: tick.bid == null ? undefined : String(tick.bid),
          ask: tick.ask == null ? undefined : String(tick.ask),
          pct24h: calcPct !== null ? calcPct : prevTick?.pct24h ?? null,
          changeBasis: calcPct !== null ? 'Cached hourly baseline (approx.)' : undefined,
          source: 'PIA stream',
          receivedAtMs: now,
          sourceTimestampMs: Number(tick.trade_time_ms || tick.timestamp_ms) > 0 ? Number(tick.trade_time_ms || tick.timestamp_ms) : undefined,
          ts: tick.trade_time_ms || tick.timestamp_ms || now,
        };

        // Active symbol operations: update tape and candlestick chart canvas
        const currentActiveSymbol = getState().symbol;
        const normSym = sym.replace(/[/\\-_]/g, "");
        const normActive = (currentActiveSymbol || "").toUpperCase().replace(/[/\\-_]/g, "");

        if (normSym === normActive) {
          triggerTickAudio();
          if (pendingHistorySymbol !== currentActiveSymbol) pendingHistory = [];
          pendingHistorySymbol = currentActiveSymbol;
           const bucket = Math.floor(now / 100) * 100;
           const lastPoint = pendingHistory[pendingHistory.length - 1];
           if (lastPoint?.receivedAt === bucket) {
             lastPoint.price = price;
             lastPoint.count += 1;
           } else {
             pendingHistory.push({ price, receivedAt: bucket, count: 1 });
           }
          const d = new Date(now);
          const timeStr = `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}:${String(d.getSeconds()).padStart(2, "0")}`;

          const assetType = String(getState().ov?.settings?.symbolInfo?.[currentActiveSymbol || ""]?.category ?? "").toLowerCase();
          const isUsdtPair = assetType === "crypto" && (normActive.endsWith("USDT") || normActive.endsWith("USDTSPOT") || normActive.endsWith("USDTPERP"));
          const id = `${sym}-${now}-${Math.random().toString(36).slice(2, 6)}`;
          if (isUsdtPair) {
            if (Number.isFinite(quantity) && quantity > 0 && typeof tick.is_buyer_maker === "boolean") {
              const trade = { kind: "trade" as const, id, side: tick.is_buyer_maker ? ("SELL" as const) : ("BUY" as const), size: quantity, price, time: timeStr };
              setState((st) => st.symbol === currentActiveSymbol ? { tape: [trade, ...st.tape].slice(0, 30) } : {});
            }
          } else if (assetType) {
            const bid = tick.bid == null ? null : Number(tick.bid);
            const ask = tick.ask == null ? null : Number(tick.ask);
            const quote = {
              kind: "quote" as const, id, price, time: timeStr,
              bid: bid !== null && Number.isFinite(bid) && bid > 0 ? bid : null,
              ask: ask !== null && Number.isFinite(ask) && ask > 0 ? ask : null,
            };
            setState((st) => st.symbol === currentActiveSymbol ? { tape: [quote, ...st.tape].slice(0, 30) } : {});
          }

          // Stream directly into Canvas Bar Sink for 60fps charting
          const selectedMarket = getState().mkt;
          // Keep PIA quotes/tape, but never extend reference OHLC with broker ticks.
          const activeMkt = selectedMarket?.historySource === 'TradingView' ? null : selectedMarket;
          if (activeMkt?.symbol === currentActiveSymbol && activeMkt?.tf === getState().tf && !activeMkt.bars.length) {
            // Only start from a live tick when history genuinely succeeded with 0 candles (not on transient 503).
            if (activeMkt.historyLoaded === true && !activeMkt.historyError) {
              const sourceTimeMs = Number(tick.trade_time_ms ?? tick.timestamp_ms);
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
                  volume: typeof tick.is_buyer_maker === "boolean" && Number.isFinite(quantity) && quantity > 0 ? quantity : 0,
                };
                setState({ mkt: { ...activeMkt, bars: [firstBar], ticker: { ...activeMkt.ticker, lastPrice: String(price) } } });
              }
            }
          } else if (activeMkt?.bars?.length && activeMkt.symbol === currentActiveSymbol && activeMkt.tf === getState().tf) {
            const bars = activeMkt.bars;
            const lastBar = bars[bars.length - 1];
            const intervalSec = tfToSeconds(activeMkt.tf);
            const tradeVolume = typeof tick.is_buyer_maker === "boolean" && Number.isFinite(quantity) && quantity > 0 ? quantity : 0;

            const sourceTimeMs = tick.trade_time_ms ?? tick.timestamp_ms ?? now;
            let tickSec = Math.floor(Number(sourceTimeMs) / 1000);
            if (!Number.isFinite(tickSec) || tickSec <= 0) {
              tickSec = Math.floor(now / 1000);
            }

            const barStartSec = Math.floor(Math.max(tickSec, lastBar.time) / intervalSec) * intervalSec;

            let updatedBar: Bar;

            if (barStartSec === lastBar.time) {
              // Current candle: update high, low, close, volume in-place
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
              // Time advanced to next bucket: create new candle!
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
              // Out of order: safely update last bar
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

            // Immediately send to Lightweight Charts bar sink
            pushBar(updatedBar);
          }
        }
        if (now - lastStateFlush >= 80) flushTicks();
        else if (!flushTimer) flushTimer = setTimeout(flushTicks, 80 - (now - lastStateFlush));
      }
    } catch (e) {
      console.warn("Error processing native realtime event:", e);
    }
  });

  const detach = attachRealtime([statusReady, eventReady],
    () => invoke("pia_start_realtime", { initialSymbols }),
    (error) => {
      console.error("Failed to attach native Rust realtime streamer:", error);
      setState((st) => ({ socket: { ...st.socket, connected: false, error: String(error) } }));
    });

  return () => {
    if (flushTimer) clearTimeout(flushTimer);
    detach();
  };
}
