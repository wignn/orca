import { useEffect, useId, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { queueAnalytics, type AnalyticsResult as Result, type PrivateAnalyticsCommand } from "../lib/private-analytics-dev";
import { getState, type AuthProfile } from "../lib/store";

const value = (n: number | null, suffix = "") => Number.isFinite(n) ? `${n!.toFixed(2)}${suffix}` : "N/A";
const utc = (n: number | null) => n === null ? "N/A" : new Date(n).toISOString().slice(0, 10);

export default function PrivateAnalyticsPreview({ command, user, onClose }: { command: PrivateAnalyticsCommand; user: AuthProfile; onClose: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const pending = useRef<Promise<Result> | null>(null);
  const heading = useId();
  const [result, setResult] = useState<Result>();
  const [error, setError] = useState<string>();
  useEffect(() => {
    const element = dialog.current!;
    if (!element.open) element.showModal();
  }, []);
  useEffect(() => {
    let active = true;
    pending.current ??= queueAnalytics(() => invoke<Result>("private_analytics_run", command), () => !!dialog.current?.open && getState().auth.user === user).then((data) => {
      if (!data) throw new Error("Analytics request did not return a result.");
      return data;
    });
    pending.current.then(
      (data) => { if (active) setResult(data); },
      (reason: unknown) => { if (active) setError(typeof reason === "string" ? reason : "Analytics request failed."); },
    );
    return () => { active = false; };
  }, [command, user]);
  return <dialog ref={dialog} className="keys" aria-labelledby={heading} onClose={onClose}>
    <form method="dialog"><button className="kbtn close" aria-label="Close analytics">ESC</button></form>
    <h2 id={heading} className="ph">{command.kind === "scan" ? "Watchlist scan" : "Cross-asset correlation"} · Internal preview</h2>
    {!result && !error && <p className="empty" role="status">Loading PIA history…</p>}
    {error && <p className="empty" role="alert">{error}</p>}
    {result && <div className="scroll" style={{ maxHeight: "65vh", overflow: "auto" }}>
      <p className="fg-source">Source: {result.source} · Calculated {new Date(result.asOfMs).toLocaleString()}</p>
      {result.kind === "scan" ? <table className="t">
        <caption>Latest closed candle versus prior close. Volume and breakout use the prior 20 bars.</caption>
        <thead><tr><th>Symbol</th><th>Return</th><th>Rel. volume</th><th>Breakout</th><th>Bars</th><th>Close UTC</th><th>Coverage</th></tr></thead>
        <tbody>{result.rows.map((row) => <tr key={row.symbol}><th scope="row">{row.symbol}</th><td>{value(row.returnPct, "%")}</td><td>{value(row.relativeVolume, "×")}</td><td>{row.breakout === null ? "N/A" : row.breakout ? "Yes" : "No"}</td><td>{row.samples}</td><td>{utc(row.lastCloseMs)}</td><td>{row.coverage}</td></tr>)}</tbody>
      </table> : <>
        <table className="t">
          <caption>Correlation of matching daily returns. Minimum 10 samples per pair.</caption>
          <thead><tr><th>Asset A</th><th>Asset B</th><th>Correlation</th><th>Window</th><th>Samples</th></tr></thead>
          <tbody>{result.pairs.map((pair) => <tr key={`${pair.left} ${pair.right}`}><td>{pair.left}</td><td>{pair.right}</td><td>{value(pair.correlation)}</td><td>{pair.windowDays ?? result.windowDays} days</td><td>{pair.samples}</td></tr>)}</tbody>
        </table>
        <p className="fg-source">Coverage (latest close UTC)</p>
        <ul>{result.series.map((row) => <li key={row.symbol}>{row.symbol}: {row.coverage}, {row.samples} bars, {utc(row.lastCloseMs)}</li>)}</ul>
      </>}
    </div>}
  </dialog>;
}
