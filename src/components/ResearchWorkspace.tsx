import { useEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { getState, setState, useStore, type AuthProfile } from '../lib/store';
import { selectSymbol } from '../lib/data';
import { loadCorrelationBenchmark, queueAnalytics, saveCorrelationBenchmark } from '../lib/private-analytics-dev';
import { researchCommand, researchNumber as number, researchUtc as utc, type ResearchResult } from '../lib/research';
import './research-workspace.css';

const noSymbols: string[] = [];
export default function ResearchWorkspace({ user }: { user: AuthProfile }) {
  const symbol = useStore((s) => s.symbol);
  const catalog = useStore((s) => s.ov?.settings?.symbols as string[] | undefined) ?? noSymbols;
  const rows = useStore((s) => s.mon?.rows);
  const watchlist = Array.isArray(rows) ? rows.flatMap((row) => typeof row?.symbol === 'string' ? [row.symbol] : []) : [];
  const [benchmark, setBenchmark] = useState(loadCorrelationBenchmark);
  const [revision, setRevision] = useState(0);
  const [tab, setTab] = useState<'scan' | 'strength' | 'corr' | 'coverage'>('scan');
  const [readout, setReadout] = useState<{ key: string; user: AuthProfile; data?: ResearchResult; error?: string }>();
  const command = researchCommand(symbol, benchmark, catalog, watchlist);
  const key = JSON.stringify([symbol, benchmark, command, revision]);
  const focus = useRef<HTMLHeadingElement>(null);
  useEffect(() => { focus.current?.focus(); }, []);
  useEffect(() => {
    if ('error' in command) return;
    let active = true;
    const current = () => active && getState().auth.user === user && getState().view === 'research';
    const timer = setTimeout(() => {
      void queueAnalytics(async () => {
        if (!await invoke<boolean>('private_research_enabled')) throw new Error('Private Research is not enabled on this device.');
        if (!current()) return;
        const result = await invoke<ResearchResult>('private_analytics_run', { kind: command.kind, symbols: command.symbols });
        if (result.kind !== 'research' || result.benchmark !== benchmark) throw new Error('Research result did not match the request.');
        return result;
      }, current).then((data) => {
        if (current() && data) setReadout({ key, user, data });
      }).catch((error: unknown) => {
        if (current()) setReadout({ key, user, error: typeof error === 'string' ? error : error instanceof Error ? error.message : 'Research unavailable.' });
      });
    }, 250);
    return () => { active = false; clearTimeout(timer); };
  }, [key, user]);
  const current = readout?.key === key && readout.user === user ? readout : undefined;
  const result = current?.data;
  const openAlpha = (code: string) => {
    if (getState().auth.user !== user || !catalog.includes(code)) return;
    selectSymbol(code);
    setState({ view: 'eval' });
  };
  const instrument = (code: string) => <button type="button" className="research-symbol" disabled={!catalog.includes(code)} onClick={() => openAlpha(code)} aria-label={`Open ${code} in Alpha`}>{code}</button>;
  return <main className="research-workspace" aria-labelledby="research-heading">
    <header className="research-header"><div><h1 id="research-heading" tabIndex={-1} ref={focus}>Research <small>Private preview</small></h1><p>Linked instrument <strong>{symbol ?? 'None'}</strong>. Select a result to open its exact instrument in Alpha.</p></div><button className="kbtn" type="button" onClick={() => setState({ view: 'mon' })}>Back to Monitor</button></header>
    <div className="research-controls"><label>Benchmark <select value={benchmark} onChange={(event) => { setBenchmark(event.target.value); saveCorrelationBenchmark(event.target.value); }}>{!catalog.includes(benchmark) && <option value={benchmark} disabled>{benchmark} (unavailable)</option>}{[...new Set(catalog)].sort().map((code) => <option key={code}>{code}</option>)}</select></label><span>Active watchlist + linked instrument + benchmark · up to 30 exact IDs</span><button type="button" className="kbtn" disabled={'error' in command || !current} onClick={() => setRevision((n) => n + 1)}>Refresh research</button></div>
    {'omitted' in command && command.omitted > 0 && <p role="status">{command.omitted} instruments omitted by the 30-symbol limit.</p>}
    <div className="research-tabs" role="group" aria-label="Research section">{([{ id: 'scan', label: 'Watchlist scan' }, { id: 'strength', label: 'Relative strength' }, { id: 'corr', label: 'Correlation' }, { id: 'coverage', label: 'Coverage' }] as const).map((item) => <button type="button" className={`kbtn ${tab === item.id ? 'on' : ''}`} aria-pressed={tab === item.id} key={item.id} onClick={() => setTab(item.id)}>{item.label}</button>)}</div>
    <div className="research-content">
      {'error' in command ? <p role="status">{command.error}</p> : !current ? <p role="status">Loading closed daily history…</p> : null}
      {current?.error && <p role="alert">{current.error} Use Refresh research to retry.</p>}
      {result && <>
        <p className="research-source">{result.source} · snapshot {utc(result.asOfMs)} UTC · not live signals</p>
        {tab === 'scan' && <><h2>Watchlist scan</h2><p>Latest closed daily candle versus prior close; these dates can differ by instrument. Relative volume and breakout use the previous 20 bars. Volume basis is not certified here; N/A is not zero.</p><div className="research-table" tabIndex={0}><table className="t" aria-label="Research watchlist scan"><thead><tr><th>Exact instrument</th><th>Close return</th><th>Rel. vol</th><th>Breakout</th><th>Samples</th><th>Last close UTC</th><th>Coverage</th></tr></thead><tbody>{result.scan.map((row) => <tr key={row.symbol}><th scope="row">{instrument(row.symbol)}</th><td>{number(row.returnPct, '%')}</td><td>{number(row.relativeVolume, '×')}</td><td>{row.breakout === null ? 'N/A' : row.breakout ? 'Yes' : 'No'}</td><td>{row.samples}</td><td>{utc(row.lastCloseMs)}</td><td>{row.coverage}</td></tr>)}</tbody></table></div></>}
        {tab === 'strength' && <><h2>Relative strength versus {result.benchmark}</h2><p>Price return difference in percentage points, not a ratio or currency-adjusted total return. Same exact close boundaries and observation set required. Partial or mismatched histories are excluded.</p><p className="research-window">Common window: {utc(result.windowStartCloseMs)} to {utc(result.windowEndCloseMs)} UTC · {result.benchmarkSamples} benchmark closes · benchmark {number(result.benchmarkReturnPct, '%')} · last 30 calendar days</p><div className="research-table" tabIndex={0}><table className="t" aria-label="Research relative strength"><thead><tr><th>Exact instrument</th><th>Window return</th><th>Excess (pp)</th><th>Matched closes</th><th>Comparability</th></tr></thead><tbody>{result.strength.map((row) => <tr key={row.symbol}><th scope="row">{instrument(row.symbol)}</th><td>{number(row.returnPct, '%')}</td><td className={row.excessPctPoints > 0 ? 'up' : row.excessPctPoints < 0 ? 'dn' : ''}>{number(row.excessPctPoints)}</td><td>{row.matchedCloses}/{result.benchmarkSamples}</td><td>{row.reason}</td></tr>)}</tbody></table></div></>}
        {tab === 'corr' && <><h2>Correlation with {result.benchmark}</h2><p>Pearson correlation of date-matched daily return intervals, not price levels. Source sessions can differ. Minimum 10 matched returns; each pair uses 30 days or a 60-day fallback. Pair windows can differ; correlation does not establish causation.</p><div className="research-table" tabIndex={0}><table className="t" aria-label="Research correlation"><thead><tr><th>Exact instrument</th><th>Correlation</th><th>Matched returns</th><th>Lookback</th></tr></thead><tbody>{result.pairs.map((pair) => <tr key={pair.right}><th scope="row">{instrument(pair.right)}</th><td>{number(pair.correlation)}</td><td>{pair.samples}</td><td>{pair.windowDays} days</td></tr>)}</tbody></table></div></>}
        {tab === 'coverage' && <><h2>Data coverage</h2><p>Loaded closed daily bars, not guaranteed continuous history. Source session boundaries are retained. N/A values remain missing; no interpolated closes or inferred symbol aliases.</p><div className="research-table" tabIndex={0}><table className="t" aria-label="Research coverage"><thead><tr><th>Exact instrument</th><th>Scan coverage</th><th>Loaded bars</th><th>30d closes</th><th>First 30d close UTC</th><th>Last 30d close UTC</th></tr></thead><tbody>{result.strength.map((row) => { const scan = result.scan.find((s) => s.symbol === row.symbol); return <tr key={row.symbol}><th scope="row">{instrument(row.symbol)}</th><td>{scan?.coverage ?? 'unavailable'}</td><td>{scan?.samples ?? 0}</td><td>{row.samples}</td><td>{utc(row.firstCloseMs)}</td><td>{utc(row.lastCloseMs)}</td></tr>; })}</tbody></table></div></>}
      </>}
    </div><footer>Descriptive research only. No buy/sell recommendation and no order creation. Spot, perpetual and broker instruments remain separate.</footer>
  </main>;
}
