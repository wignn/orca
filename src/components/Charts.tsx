import { useEffect, useRef, useState } from "react";
import {
  createChart,
  type IChartApi,
  type ISeriesApi,
  type UTCTimestamp,
} from "lightweight-charts";
import { getState, setState, setBarSink, useStore, type Bar } from "../lib/store";
import { cssVar, decimalsOf, fx, SERIES_C, sg, short, ud } from "../lib/format";
import { computeEmaSeries, stepIncrementalEma } from "../lib/ema";
import { loadOlderCandles, selectSymbol, selectTf } from "../lib/data";
import { useTheme } from "../lib/theme";

type Candle = { time: number; open: number; high: number; low: number; close: number; volume: number };

const baseOpts = () => ({
  autoSize: false,
  layout: {
    background: { color: cssVar("--panel") || "#101215" },
    textColor: cssVar("--muted") || "#939699",
    fontFamily: cssVar("--mono") || "monospace",
    fontSize: 11,
    attributionLogo: false,
  },
  grid: { vertLines: { color: cssVar("--line-2") || "#25292e" }, horzLines: { color: cssVar("--line-2") || "#25292e" } },
  timeScale: { timeVisible: true, secondsVisible: false, borderColor: cssVar("--line") || "#34383e", rightOffset: 4, lockVisibleTimeRangeOnResize: true },
  rightPriceScale: { borderColor: cssVar("--line") || "#34383e" },
  crosshair: {
    mode: 0,
    vertLine: { color: cssVar("--muted") || "#939699", labelBackgroundColor: cssVar("--chart-badge-bg") || "#1b1e22" },
    horzLine: { color: cssVar("--muted") || "#939699", labelBackgroundColor: cssVar("--chart-badge-bg") || "#1b1e22" },
  },
  localization: {
    timeFormatter: (t: number) =>
      new Date(t * 1000).toLocaleString("en-GB", {
        day: "2-digit",
        month: "short",
        hour: "2-digit",
        minute: "2-digit",
      }),
  },
});

export function PriceChart() {
  const host = useRef<HTMLDivElement>(null);
  const apiRef = useRef<{
    chart: IChartApi;
    candles: ISeriesApi<"Candlestick">;
    e20: ISeriesApi<"Line">;
    e50: ISeriesApi<"Line">;
    vol: ISeriesApi<"Histogram">;
  } | null>(null);
  const bars = useRef<Candle[]>([]);
  const byTime = useRef<Map<number, Candle>>(new Map());
  const key = useRef("");
  const loadingHistory = useRef(false);
  const restoringRange = useRef(false);
  const historyRef = useRef<{ symbol: string; tf: string; before: number } | null>(null);
  const lastLegendUpdate = useRef(0);
  const emaState = useRef<{
    lastTime: number | null;
    prev20: number | null;
    cur20: number | null;
    prev50: number | null;
    cur50: number | null;
  }>({ lastTime: null, prev20: null, cur20: null, prev50: null, cur50: null });
  const [ohlc, setOhlc] = useState<Candle | null>(null);
  const mkt = useStore((s) => s.mkt);
  const tf = useStore((s) => s.tf);
  const symbol = useStore((s) => s.symbol);
  const { resolved: theme, darkSurface } = useTheme();
  const themeRef = useRef(theme);
  themeRef.current = theme;

  useEffect(() => {
    const cursor = mkt?.historyCursor;
    historyRef.current = mkt?.bars?.length && mkt.hasMoreHistory && Number.isFinite(cursor)
      ? { symbol: mkt.symbol, tf: mkt.tf, before: cursor } : null;
  }, [mkt]);

  const drawEmas = () => {
    const a = apiRef.current;
    if (!a) return;
    const b = bars.current;
    const closes = b.map((x) => x.close);
    const e20Vals = computeEmaSeries(closes, 20);
    const e50Vals = computeEmaSeries(closes, 50);
    const n = b.length;
    emaState.current = {
      lastTime: n > 0 ? b[n - 1].time : null,
      prev20: n >= 2 ? e20Vals[n - 2] : null,
      cur20: n >= 1 ? e20Vals[n - 1] : null,
      prev50: n >= 2 ? e50Vals[n - 2] : null,
      cur50: n >= 1 ? e50Vals[n - 1] : null,
    };
    const f = (vals: (number | null)[]) =>
      b
        .map((x, i) => {
          const v = vals[i];
          if (v === null || v === undefined || Number.isNaN(v) || !Number.isFinite(v)) return null;
          return { time: x.time as UTCTimestamp, value: Number(v) };
        })
        .filter((pt): pt is { time: UTCTimestamp; value: number } => pt !== null);
    try {
      a.e20.setData(f(e20Vals));
      a.e50.setData(f(e50Vals));
    } catch (e) {
      console.warn("EMA setData error:", e);
    }
  };

  const updateEmas = (bar: Candle) => {
    const a = apiRef.current;
    if (!a) return;
    const b = bars.current;
    if (b.length < 20) return;

    const st = emaState.current;
    if (st.lastTime === null || st.cur20 === null) {
      drawEmas();
      return;
    }

    if (bar.time === st.lastTime) {
      if (st.prev20 === null || (b.length >= 50 && st.prev50 === null)) {
        drawEmas();
        return;
      }
      const v20 = stepIncrementalEma(st.prev20, bar.close, 20);
      st.cur20 = v20;
      if (Number.isFinite(v20)) {
        a.e20.update({ time: bar.time as UTCTimestamp, value: v20 });
      }
      if (b.length >= 50 && st.prev50 !== null) {
        const v50 = stepIncrementalEma(st.prev50, bar.close, 50);
        st.cur50 = v50;
        if (Number.isFinite(v50)) {
          a.e50.update({ time: bar.time as UTCTimestamp, value: v50 });
        }
      }
      return;
    }

    if (bar.time > st.lastTime) {
      st.lastTime = bar.time;
      st.prev20 = st.cur20;
      const v20 = stepIncrementalEma(st.prev20, bar.close, 20);
      st.cur20 = v20;
      if (Number.isFinite(v20)) {
        a.e20.update({ time: bar.time as UTCTimestamp, value: v20 });
      }

      if (b.length >= 50) {
        st.prev50 = st.cur50;
        if (st.prev50 === null) {
          drawEmas();
          return;
        }
        const v50 = stepIncrementalEma(st.prev50, bar.close, 50);
        st.cur50 = v50;
        if (Number.isFinite(v50)) {
          a.e50.update({ time: bar.time as UTCTimestamp, value: v50 });
        }
      }
    }
  };

  const volPoint = (x: Candle) => {
    const isLight = themeRef.current === "light";
    return {
      time: x.time as UTCTimestamp,
      value: x.volume,
      color:
        x.close >= x.open
          ? isLight
            ? "rgba(14,117,79,.28)"
            : "rgba(83,211,145,.35)"
          : isLight
            ? "rgba(191,38,51,.28)"
            : "rgba(242,109,109,.35)",
    };
  };

  useEffect(() => {
    const element = host.current;
    if (!element) return;
    let width = element.clientWidth;
    let height = element.clientHeight;
    const chart = createChart(element, { ...baseOpts(), width, height });
    let resizeFrame = 0;
    const observer = new ResizeObserver(() => {
      if (resizeFrame) return;
      resizeFrame = requestAnimationFrame(() => {
        resizeFrame = 0;
        const nextWidth = element.clientWidth;
        const nextHeight = element.clientHeight;
        if (!nextWidth || !nextHeight || (nextWidth === width && nextHeight === height)) return;
        width = nextWidth;
        height = nextHeight;
        chart.resize(width, height, true);
      });
    });
    observer.observe(element);
    const up = cssVar("--up") || "#53d391";
    const dn = cssVar("--down") || "#f26d6d";
    const amber = cssVar("--amber") || "#ff9e32";
    const s1 = cssVar("--s1") || "#77aef5";

    const candles = chart.addCandlestickSeries({
      upColor: up,
      downColor: dn,
      borderVisible: false,
      wickUpColor: up,
      wickDownColor: dn,
      priceLineColor: amber,
    });

    const lineOpts = {
      lineWidth: 1 as const,
      priceLineVisible: false,
      lastValueVisible: false,
      crosshairMarkerVisible: false,
    };
    const e20 = chart.addLineSeries({ color: amber, ...lineOpts });
    const e50 = chart.addLineSeries({ color: s1, ...lineOpts });
    const vol = chart.addHistogramSeries({
      priceScaleId: "vol",
      priceFormat: { type: "volume" },
      lastValueVisible: false,
      priceLineVisible: false,
    });
    chart.priceScale("vol").applyOptions({ scaleMargins: { top: 0.84, bottom: 0 } });

    chart.subscribeCrosshairMove((p) => {
      const b = p?.time ? byTime.current.get(p.time as number) : null;
      setOhlc(b || bars.current[bars.current.length - 1] || null);
    });

    const onRangeChange = (range: { from: number; to: number } | null) => {
      const history = historyRef.current;
      if (!range || !history || loadingHistory.current || restoringRange.current || range.from > 35) return;
      if (key.current !== `${history.symbol}:${history.tf}`) return;
      loadingHistory.current = true;
      void loadOlderCandles(history.symbol, history.tf, history.before).finally(() => {
        loadingHistory.current = false;
      });
    };
    chart.timeScale().subscribeVisibleLogicalRangeChange(onRangeChange);

    apiRef.current = { chart, candles, e20, e50, vol };

    const updateBar = (bar: Bar) => {
      const active = getState();
      if (bar.symbol !== active.symbol || bar.tf !== active.tf ||
          key.current !== `${bar.symbol}:${bar.tf}` || !apiRef.current) return;

      const arr = bars.current;
      const last = arr[arr.length - 1];
      if (last && bar.time < last.time) return;

      const candle: Candle = {
        time: bar.time,
        open: bar.open,
        high: bar.high,
        low: bar.low,
        close: bar.close,
        volume: bar.volume,
      };

      if (last && bar.time === last.time) {
        arr[arr.length - 1] = candle;
      } else {
        arr.push(candle);
        if (arr.length > 500) {
          const removed = arr.shift();
          if (removed) byTime.current.delete(removed.time);
        }
      }
      byTime.current.set(bar.time, candle);

      apiRef.current.candles.update({
        time: candle.time as UTCTimestamp,
        open: candle.open,
        high: candle.high,
        low: candle.low,
        close: candle.close,
      });
      apiRef.current.vol.update(volPoint(candle));
      updateEmas(candle);

      const now = performance.now();
      if (now - lastLegendUpdate.current > 60) {
        lastLegendUpdate.current = now;
        setOhlc(candle);
      }
    };

    // The feed aggregates every tick; paint only the newest update per candle per frame.
    const pending = new Map<number, Bar>();
    let pendingKey = "";
    let tickFrame = 0;
    setBarSink((bar) => {
      const nextKey = `${bar.symbol}:${bar.tf}`;
      if (nextKey !== pendingKey) pending.clear();
      pendingKey = nextKey;
      pending.set(bar.time, bar);
      if (tickFrame) return;
      tickFrame = requestAnimationFrame(() => {
        tickFrame = 0;
        const market = getState().mkt;
        const latest = `${market?.symbol}:${market?.tf}` === pendingKey ? market.bars?.at(-1) : undefined;
        for (const bar of pending.values()) {
          // A history refresh may already have painted a newer version of this bar.
          if (latest?.time === bar.time) updateBar(latest);
          else updateBar(bar);
        }
        pending.clear();
      });
    });

    return () => {
      observer.disconnect();
      cancelAnimationFrame(resizeFrame);
      cancelAnimationFrame(tickFrame);
      chart.timeScale().unsubscribeVisibleLogicalRangeChange(onRangeChange);
      setBarSink(null);
      chart.remove();
      apiRef.current = null;
      bars.current = [];
      byTime.current.clear();
      emaState.current = { lastTime: null, prev20: null, cur20: null, prev50: null, cur50: null };
      key.current = "";
    };
  }, []);

  useEffect(() => {
    const a = apiRef.current;
    if (!a) return;
    const up = cssVar("--up") || (theme === "light" ? "#0e754f" : "#53d391");
    const dn = cssVar("--down") || (theme === "light" ? "#bf2633" : "#f26d6d");
    const amber = cssVar("--amber") || (theme === "light" ? "#9e4708" : "#ff9e32");
    const s1 = cssVar("--s1") || (theme === "light" ? "#1d5fa8" : "#77aef5");

    a.chart.applyOptions(baseOpts());
    a.candles.applyOptions({
      upColor: up,
      downColor: dn,
      wickUpColor: up,
      wickDownColor: dn,
      priceLineColor: amber,
    });
    a.e20.applyOptions({ color: amber });
    a.e50.applyOptions({ color: s1 });
    if (bars.current.length > 0) {
      try {
        a.vol.setData(bars.current.map(volPoint));
      } catch {}
    }
  }, [theme, darkSurface]);

  useEffect(() => {
    const a = apiRef.current;
    if (!a) return;
    if (mkt?.symbol !== symbol || mkt?.tf !== tf || !mkt?.bars?.length) {
      if (!key.current) return;
      a.candles.setData([]);
      a.vol.setData([]);
      a.e20.setData([]);
      a.e50.setData([]);
      bars.current = [];
      byTime.current.clear();
      emaState.current = { lastTime: null, prev20: null, cur20: null, prev50: null, cur50: null };
      key.current = "";
      setOhlc(null);
      return;
    }
    const k = `${mkt.symbol}:${mkt.tf}`;
    const reset = k !== key.current;

    // Deduplicate and ensure strict monotonic ascending order for Lightweight Charts
    const seen = new Set<number>();
    const b: Candle[] = [];
    for (const x of mkt.bars) {
      const t = Math.floor(Number(x.time));
      if (!seen.has(t) && t > 0) {
        seen.add(t);
        b.push({
          time: t,
          open: Number(x.open),
          high: Number(x.high),
          low: Number(x.low),
          close: Number(x.close),
          volume: Number(x.volume || 0),
        });
      }
    }
    b.sort((p, q) => p.time - q.time);
    if (!reset && b.length === bars.current.length && b.every((next, i) => {
      const prev = bars.current[i];
      return next.time === prev.time && next.open === prev.open && next.high === prev.high &&
        next.low === prev.low && next.close === prev.close && next.volume === prev.volume;
    })) return;
    key.current = k;

    const d = Math.min(Math.max(decimalsOf(mkt.ticker?.lastPrice), 2), 6);
    const pf = { type: "price" as const, precision: d, minMove: Math.pow(10, -d) };
    a.candles.applyOptions({ priceFormat: pf });
    a.e20.applyOptions({ priceFormat: pf });
    a.e50.applyOptions({ priceFormat: pf });

    const oldCount = bars.current.length;
    const oldFirst = bars.current[0]?.time;
    const previousLast = bars.current[bars.current.length - 1]?.time;
    const oldRange = !reset ? a.chart.timeScale().getVisibleLogicalRange() : null;
    const prepended = oldFirst == null ? 0 : b.findIndex((x) => x.time === oldFirst);
    const expandedFromBootstrap = !reset && oldCount <= 2 && b.length > 5;
    restoringRange.current = true;
    bars.current = b;
    byTime.current = new Map(b.map((x) => [x.time, x]));

    try {
      a.candles.setData(
        b.map((x) => ({
          time: x.time as UTCTimestamp,
          open: x.open,
          high: x.high,
          low: x.low,
          close: x.close,
        }))
      );
      a.vol.setData(b.map(volPoint));
      drawEmas();

      if (reset || expandedFromBootstrap) {
        a.chart.timeScale().fitContent();
        a.chart.priceScale("right").applyOptions({ autoScale: true });
      } else if (oldRange && prepended >= 0 && b[b.length - 1]?.time === previousLast) {
        a.chart.timeScale().setVisibleLogicalRange({ from: oldRange.from + prepended, to: oldRange.to + prepended });
      }
      setOhlc(b[b.length - 1]);
    } catch (err) {
      console.warn("Chart setData error:", err);
    } finally {
      restoringRange.current = false;
    }
  }, [mkt, symbol, tf]);

  return (
    <div className="pb chart-wrap">
      {ohlc && (
        <div className="ohlc">
          <b>O</b> {fx(ohlc.open, 2)}
          <b>H</b> {fx(ohlc.high, 2)}
          <b>L</b> {fx(ohlc.low, 2)}
          <b>C</b> {fx(ohlc.close, 2)}
          <b>V</b> {ohlc.volume.toLocaleString()}
        </div>
      )}
      {mkt?.historySource === 'TradingView' && <div style={{ position: 'absolute', bottom: 4, left: 8, zIndex: 4, fontSize: 10, color: 'var(--amber)' }}>TradingView · {mkt.providerSymbol} · reference history, not PIA live ticks</div>}
      <div ref={host} className="chart-host" />
      {!ohlc && <div className="empty" style={{ position: "absolute", inset: 0, zIndex: 3, display: "grid", placeItems: "center", pointerEvents: "none" }}>
        {symbol && (mkt?.symbol !== symbol || mkt?.tf !== tf)
          ? "Loading candles…"
          : mkt?.historyError
            ? "Candle history temporarily unavailable — retrying…"
            : "No candle history available."}
      </div>}
    </div>
  );
}

const EMPTY_SYMBOLS: string[] = [];

export function ChartHeader() {
  const symbol = useStore((s) => s.symbol);
  const tf = useStore((s) => s.tf);
  const available = useStore((s) => s.ov?.settings?.symbols) ?? EMPTY_SYMBOLS;

  const quickSymbols = ["BTCUSDT", "ETHUSDT", "SOLUSDT", "XAUUSD"].filter((s) => available.includes(s));

  return (
    <div className="ph">
      <span className="code">CHART</span>
      <div className="seg sym-seg" style={{ marginRight: 4, flexShrink: 0 }}>
        {quickSymbols.map((s) => (
          <button
            key={s}
            className={symbol === s ? "on" : ""}
            onClick={() => selectSymbol(s)}
            title={`Switch chart to ${s}`}
          >
            {s === "XAUUSD" ? "GOLD" : short(s)}
          </button>
        ))}
        <button
          className="kbtn"
          onClick={() => setState({ modal: { kind: "universe" } })}
          title="Open Universe (UNIV)"
          style={{ padding: "0 5px" }}
        >
          ▾ UNIV
        </button>
      </div>
      <div className="seg" style={{ flexShrink: 0 }}>
        {["1", "5", "15", "60", "240"].map((t) => (
          <button
            key={t}
            className={tf === t ? "on" : ""}
            onClick={() => selectTf(t)}
          >
            {t === "60" ? "1H" : t === "240" ? "4H" : `${t}M`}
          </button>
        ))}
      </div>
      <span className="legend" style={{ flexShrink: 0 }}>
        <i style={{ ["--c" as any]: "var(--amber)" }} /> EMA20
        <i style={{ ["--c" as any]: "var(--s1)" }} /> EMA50
      </span>
      <div className="ph-r" style={{ marginLeft: "auto", display: "flex", gap: 6, alignItems: "center" }}>
        <button
          type="button"
          className="kbtn mini"
          onClick={async () => {
            if (!symbol) return;
            try {
              const { invoke } = await import("@tauri-apps/api/core");
              await invoke("detach_chart_window", { symbol, title: `Orca Chart — ${symbol}` });
            } catch (err) {
              console.warn("Detach failed:", err);
            }
          }}
          title="Detach chart into independent native window (Multi-Monitor)"
          style={{ cursor: "pointer", display: "inline-flex", alignItems: "center", gap: 3 }}
        >
          ⧉ DETACH
        </button>
        <span className="hide-compact">L2 REALTIME</span>
      </div>
    </div>
  );
}
