import { useEffect, useRef, useState } from "react";
import {
  createChart,
  type IChartApi,
  type ISeriesApi,
  type UTCTimestamp,
} from "lightweight-charts";
import { getState, setState, setBarSink, useStore, type Bar } from "../lib/store";
import { cssVar, decimalsOf, fx, SERIES_C, sg, short, ud } from "../lib/format";
import { loadOlderCandles, selectSymbol, selectTf } from "../lib/data";

type Candle = { time: number; open: number; high: number; low: number; close: number; volume: number };

function ema(vals: number[], p: number) {
  const k = 2 / (p + 1);
  const out: (number | null)[] = [];
  let e: number | null = null;
  vals.forEach((v, i) => {
    e = e === null ? v : v * k + e * (1 - k);
    out.push(i >= p - 1 ? e : null);
  });
  return out;
}

const baseOpts = () => ({
  autoSize: true,
  layout: {
    background: { color: cssVar("--panel") || "#101215" },
    textColor: cssVar("--muted") || "#939699",
    fontFamily: cssVar("--mono") || "monospace",
    fontSize: 11,
    attributionLogo: false,
  },
  grid: { vertLines: { color: cssVar("--line-2") || "#25292e" }, horzLines: { color: cssVar("--line-2") || "#25292e" } },
  timeScale: { timeVisible: true, secondsVisible: false, borderColor: cssVar("--line") || "#34383e", rightOffset: 4 },
  rightPriceScale: { borderColor: cssVar("--line") || "#34383e" },
  crosshair: {
    mode: 0,
    vertLine: { color: cssVar("--muted") || "#939699", labelBackgroundColor: cssVar("--bar") || "#1b1e22" },
    horzLine: { color: cssVar("--muted") || "#939699", labelBackgroundColor: cssVar("--bar") || "#1b1e22" },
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
  const [ohlc, setOhlc] = useState<Candle | null>(null);
  const mkt = useStore((s) => s.mkt);
  const tf = useStore((s) => s.tf);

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
    const f = (vals: (number | null)[]) =>
      b
        .map((x, i) => {
          const v = vals[i];
          if (v === null || v === undefined || Number.isNaN(v) || !Number.isFinite(v)) return null;
          return { time: x.time as UTCTimestamp, value: Number(v) };
        })
        .filter((pt): pt is { time: UTCTimestamp; value: number } => pt !== null);
    try {
      a.e20.setData(f(ema(closes, 20)));
      a.e50.setData(f(ema(closes, 50)));
    } catch (e) {
      console.warn("EMA setData error:", e);
    }
  };

  const updateEmas = (bar: Candle) => {
    const a = apiRef.current;
    if (!a) return;
    const b = bars.current;
    if (b.length < 20) return;
    const closes = b.map((x) => x.close);
    const e20Vals = ema(closes, 20);
    const e50Vals = ema(closes, 50);
    const v20 = e20Vals[e20Vals.length - 1];
    const v50 = e50Vals[e50Vals.length - 1];
    if (v20 !== null && v20 !== undefined && !Number.isNaN(v20) && Number.isFinite(v20)) {
      a.e20.update({ time: bar.time as UTCTimestamp, value: v20 });
    }
    if (v50 !== null && v50 !== undefined && !Number.isNaN(v50) && Number.isFinite(v50)) {
      a.e50.update({ time: bar.time as UTCTimestamp, value: v50 });
    }
  };

  const volPoint = (x: Candle) => ({
    time: x.time as UTCTimestamp,
    value: x.volume,
    color: x.close >= x.open ? "rgba(83,211,145,.35)" : "rgba(242,109,109,.35)",
  });

  useEffect(() => {
    if (!host.current) return;
    const chart = createChart(host.current, baseOpts() as any);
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
      loadingHistory.current = true;
      void loadOlderCandles(history.symbol, history.tf, history.before).finally(() => {
        loadingHistory.current = false;
      });
    };
    chart.timeScale().subscribeVisibleLogicalRangeChange(onRangeChange);

    apiRef.current = { chart, candles, e20, e50, vol };

    // Register active bar sink for 60fps tick ingestion
    setBarSink((bar: Bar) => {
      const activeSym = (getState().symbol || "").toUpperCase().replace(/[/\\-_]/g, "");
      const activeTf = getState().tf || "5";
      const bSym = bar.symbol.toUpperCase().replace(/[/\\-_]/g, "");
      if (bSym !== activeSym || bar.tf !== activeTf || !apiRef.current) return;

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
        if (arr.length > 500) arr.shift();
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
    });

    return () => {
      chart.timeScale().unsubscribeVisibleLogicalRangeChange(onRangeChange);
      setBarSink(null);
      chart.remove();
      apiRef.current = null;
    };
  }, []);

  useEffect(() => {
    const a = apiRef.current;
    if (!a) return;
    if (!mkt?.bars?.length) {
      a.candles.setData([]);
      a.vol.setData([]);
      a.e20.setData([]);
      a.e50.setData([]);
      bars.current = [];
      byTime.current.clear();
      key.current = "";
      setOhlc(null);
      return;
    }
    const k = `${mkt.symbol}:${mkt.tf}`;
    const reset = k !== key.current;

    // If symbol and timeframe have not changed, do not overwrite live ticking canvas
    if (!reset && bars.current.length > 0 && mkt.bars.length === bars.current.length) {
      return;
    }
    key.current = k;

    const d = Math.min(Math.max(decimalsOf(mkt.ticker?.lastPrice), 2), 6);
    const pf = { type: "price" as const, precision: d, minMove: Math.pow(10, -d) };
    a.candles.applyOptions({ priceFormat: pf });
    a.e20.applyOptions({ priceFormat: pf });
    a.e50.applyOptions({ priceFormat: pf });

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

    const oldFirst = bars.current[0]?.time;
    const oldRange = !reset ? a.chart.timeScale().getVisibleLogicalRange() : null;
    const prepended = oldFirst == null ? 0 : b.findIndex((x) => x.time === oldFirst);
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

      if (reset) {
        a.chart.timeScale().fitContent();
        a.chart.priceScale("right").applyOptions({ autoScale: true });
      } else if (oldRange && prepended > 0) {
        a.chart.timeScale().setVisibleLogicalRange({ from: oldRange.from + prepended, to: oldRange.to + prepended });
      }
      setOhlc(b[b.length - 1]);
    } catch (err) {
      console.warn("Chart setData error:", err);
    } finally {
      restoringRange.current = false;
    }
  }, [mkt]);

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
      <div ref={host} className="chart-host" />
      {!ohlc && <div className="empty" style={{ position: "absolute", inset: 0, display: "grid", placeItems: "center", pointerEvents: "none" }}>No candle history available.</div>}
    </div>
  );
}

export function ChartHeader() {
  const symbol = useStore((s) => s.symbol);
  const tf = useStore((s) => s.tf);
  const available = useStore((s) => s.ov?.settings?.symbols ?? []);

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
      <span className="ph-r hide-compact">L2 REALTIME TICK CANVAS</span>
    </div>
  );
}
