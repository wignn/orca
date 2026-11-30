import { useEffect, useId, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { getState, useStore } from "../lib/store";
import { correlationForChart, loadCorrelationBenchmark, parsePrivateAnalyticsCommand, queueAnalytics, saveCorrelationBenchmark, type AnalyticsResult } from "../lib/private-analytics-dev";
import "./monitor-analytics.css";

const noSymbols: string[] = [];
const shown = (n: number | null, digits = 2, suffix = "") => n !== null && Number.isFinite(n) ? `${n.toFixed(digits)}${suffix}` : "N/A";

type Readout = { key: string; data?: AnalyticsResult; error?: string };

function useReadout(raw: string | null, revision: number): Readout | undefined {
  const [readout, setReadout] = useState<Readout>();
  const key = `${revision}:${raw}`;
  useEffect(() => {
    if (!raw) return;
    let active = true;
    const user = getState().auth.user;
    const current = () => active && getState().auth.user === user;
    const timer = setTimeout(() => {
      void queueAnalytics(async () => {
        const state = getState();
        const catalog = state.ov?.settings?.symbols ?? [];
        const rows = state.mon?.rows;
        const watchlist = Array.isArray(rows) ? rows.flatMap((row) => typeof row?.symbol === "string" ? [row.symbol] : []) : [];
        const command = parsePrivateAnalyticsCommand(raw, catalog, watchlist);
        if (!command) throw new Error("Invalid analytics request.");
        if ("error" in command) throw new Error(command.error);
        return invoke<AnalyticsResult>("private_analytics_run", command);
      }, current).then((data) => {
        if (current() && data) setReadout({ key, data });
      }).catch((reason: unknown) => {
        if (current()) setReadout({ key, error: typeof reason === "string" ? reason : reason instanceof Error ? reason.message : "Analytics unavailable." });
      });
    }, 250);
    return () => { active = false; clearTimeout(timer); };
  }, [raw, key]);
  return readout?.key === key ? readout : undefined;
}

function WatchlistScan() {
  const heading = useId();
  const ready = useStore((state) => Array.isArray(state.mon?.rows) && state.mon.rows.length > 0);
  const [revision, setRevision] = useState(0);
  const readout = useReadout(ready ? "SCAN" : null, revision);
  const scan = readout?.data?.kind === "scan" ? readout.data : undefined;
  return (
    <section className="pnl a-scan monitor-scan" aria-labelledby={heading}>
      <div className="ph" id={heading}>
        <span className="code" aria-hidden="true">SCAN</span>Watchlist Scan
        <button
          type="button"
          className="kbtn ph-r"
          aria-label="Refresh watchlist scan"
          disabled={!ready || !readout}
          onClick={() => setRevision((value) => value + 1)}
        >
          Refresh
        </button>
      </div>
      <div className="pb monitor-analytics-body">
        {!ready && <p role="status">Waiting for the active watchlist.</p>}
        {ready && !readout && <p role="status">Scanning watchlist…</p>}
        {readout?.error && <p role="alert">{readout.error}</p>}
        {scan && (
          scan.rows.length ? (
            <div className="monitor-scan-scroll" tabIndex={0} aria-label="Watchlist scan results">
              <table className="t" aria-label="Watchlist scan results">
                <thead>
                  <tr>
                    <th scope="col" style={{ width: "36%" }}>Symbol</th>
                    <th scope="col" className="r" style={{ width: "22%" }}>Return</th>
                    <th scope="col" className="r" style={{ width: "22%" }}>Rel. vol</th>
                    <th scope="col" className="r" style={{ width: "20%" }}>Break</th>
                  </tr>
                </thead>
                <tbody>
                  {scan.rows.map((row) => {
                    const pctVal = row.returnPct;
                    const pctClass = pctVal != null && pctVal > 0 ? "up" : pctVal != null && pctVal < 0 ? "dn" : "";
                    return (
                      <tr key={row.symbol}>
                        <th scope="row" style={{ fontWeight: 600 }}>
                          <span className="monitor-scan-identity"><span className="sym">{row.symbol}</span>
                          {row.coverage !== "available" && (
                            <span className="tag flat">
                              {row.coverage}
                            </span>
                          )}
                          </span>
                        </th>
                        <td className={`r ${pctClass}`}>{shown(row.returnPct, 2, "%")}</td>
                        <td className="r">{shown(row.relativeVolume, 2, "×")}</td>
                        <td className="r">
                          {row.breakout === null ? "—" : row.breakout ? <span className="tag long">YES</span> : <span className="tag flat">NO</span>}
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </div>
          ) : (
            <p role="status">No eligible instruments in the watchlist.</p>
          )
        )}
      </div>
    </section>
  );
}

function ChartCorrelation() {
  const heading = useId();
  const symbol = useStore((state) => state.symbol)?.trim().toUpperCase() ?? null;
  const catalog = useStore((state) => (state.ov?.settings?.symbols as string[] | undefined) ?? noSymbols);
  const options = useMemo(() => [...new Set(catalog.map((code) => code.trim().toUpperCase()))].filter(Boolean).sort(), [catalog]);
  const [benchmark, setBenchmark] = useState(loadCorrelationBenchmark);
  const raw = useMemo(() => correlationForChart(symbol, benchmark, options), [symbol, benchmark, options]);
  const [revision, setRevision] = useState(0);
  const readout = useReadout(raw, revision);
  const corr = readout?.data?.kind === "corr" ? readout.data : undefined;
  const pair = corr?.pairs[0];
  const available = options.includes(benchmark);
  const hint = !symbol
    ? "Open a chart to compare returns."
    : !available
    ? `${benchmark} is not in the catalog. Choose another benchmark.`
    : symbol === benchmark
    ? "Choose a benchmark different from the chart."
    : "The chart symbol is not in the catalog.";

  return (
    <section className="pnl a-corr monitor-corr" aria-labelledby={heading}>
      <div className="ph" id={heading}>
        <span className="code" aria-hidden="true">CORR</span>Chart Correlation
        <button
          type="button"
          className="kbtn ph-r"
          aria-label="Refresh chart correlation"
          disabled={!raw || !readout}
          onClick={() => setRevision((value) => value + 1)}
        >
          Refresh
        </button>
      </div>
      <div className="pb monitor-analytics-body">
        <div className="monitor-analytics-pair">
          <span className="monitor-analytics-symbol">
            <span>Chart</span>
            <strong>{symbol || "None"}</strong>
          </span>
          <label>
            <span>Benchmark</span>
            <select
              value={benchmark}
              onChange={(event) => {
                setBenchmark(event.target.value);
                saveCorrelationBenchmark(event.target.value);
              }}
            >
              {!available && <option value={benchmark} disabled>{benchmark} (unavailable)</option>}
              {options.map((code) => (
                <option key={code} value={code} disabled={code === symbol}>
                  {code}
                </option>
              ))}
            </select>
          </label>
        </div>
        {!raw ? <p role="status">{hint}</p> : !readout ? <p role="status">Calculating correlation…</p> : null}
        {readout?.error && <p role="alert">{readout.error}</p>}
        {corr && (
          pair ? (
            <div className="monitor-corr-result">
              <strong>{shown(pair.correlation)}</strong>
              <span>{pair.windowDays ?? corr.windowDays}d · {pair.samples} matched returns</span>
              {pair.correlation === null && <p>{pair.samples < 10 ? "Need at least 10 matching daily returns." : "One series has no return variation."}</p>}
              {corr.series.some((row) => row.coverage !== "available") && (
                <p>
                  {corr.series
                    .filter((row) => row.coverage !== "available")
                    .map((row) => `${row.symbol}: ${row.coverage}`)
                    .join(" · ")}
                </p>
              )}
            </div>
          ) : (
            <p role="status">No matching return intervals.</p>
          )
        )}
      </div>
    </section>
  );
}

export default function MonitorAnalyticsPanel() {
  return <><WatchlistScan /><ChartCorrelation /></>;
}
