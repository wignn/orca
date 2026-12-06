import { useEffect, useRef, useState } from 'react';
import { openNewsReader } from '../lib/data';
import { getState, setState, subscribe, useStore } from '../lib/store';
import { newsMatchesSymbol } from '../lib/news-context';
import { alertsForSymbol } from '../lib/instrument-context';
import { ensureTauriApi } from '../alpha/services/tauri-bridge';
import { useAlertsStore } from '../alpha/stores/useAlertsStore';
import { useMarketStore } from '../alpha/stores/useMarketStore';
import { AlertsPanel } from '../alpha/components/panels/AlertsPanel';
import { changeReadout, marketNumber, marketObservation, observationTime, positiveMetric } from '../lib/market-overview';
import './instrument-inspector.css';

function MonitorAlertEvaluation() {
  useEffect(() => {
    // Reuse received Monitor ticks. No polling, provider changes or implicit subscriptions.
    let ticks = getState().ticks;
    return subscribe(() => {
      const next = getState().ticks;
      if (next === ticks) return;
      const previous = ticks;
      ticks = next;
      if (['eval', 'heatmap'].includes(getState().view)) return; // Alpha evaluates its own quote stream.
      for (const [symbol, tick] of Object.entries(next)) {
        if (tick === previous[symbol]) continue;
        // Quotes and marks are not exchange trade prices; do not silently substitute them.
        const price = Number(tick.last);
        if (Number.isFinite(price) && price > 0) useAlertsStore.getState().checkPriceAlerts({ symbol, price, timestamp: tick.ts });
      }
    });
  }, []);
  return null;
}

export default function InstrumentInspector() {
  const open = useStore((s) => s.inspectorOpen);
  const symbol = useStore((s) => s.symbol);
  const auth = useStore((s) => s.auth.user);
  const view = useStore((s) => s.view);
  const tf = useStore((s) => s.tf);
  const book = useStore((s) => s.book);
  const mkt = useStore((s) => s.mkt);
  const headlines = useStore((s) => s.news.headlines);
  const alphaSymbol = useMarketStore((s) => s.symbol);
  const alphaTf = useMarketStore((s) => s.timeframe);
  const [status, setStatus] = useState<'loading' | 'ready' | 'error'>('loading');
  const [attempt, setAttempt] = useState(0);
  const close = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    let active = true;
    setStatus('loading');
    void ensureTauriApi().then(() => { if (active) setStatus('ready'); }).catch(() => { if (active) setStatus('error'); });
    return () => { active = false; };
  }, [attempt]);
  useEffect(() => {
    if (!open) return;
    const previous = document.activeElement as HTMLElement | null;
    close.current?.focus();
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') { e.preventDefault(); setState({ inspectorOpen: false }); }
    };
    document.addEventListener('keydown', onKey);
    return () => { document.removeEventListener('keydown', onKey); if (previous?.isConnected) previous.focus(); };
  }, [open]);
  // Once initialized, keep evaluating only ticks already received while the authenticated shell lives.
  if (!auth) return null;
  return <>
    {status === 'ready' && <MonitorAlertEvaluation />}
    {open && <aside id="instrument-inspector" className="instrument-inspector" role="region" aria-labelledby="inspector-title">
      <header className="inspector-heading"><div><span>Instrument Overview · LINK A</span><h2 id="inspector-title">{symbol ?? 'No active symbol'}</h2></div><button ref={close} type="button" className="kbtn" aria-label="Close instrument inspector" onClick={() => setState({ inspectorOpen: false })}>Close</button></header>
      <div className="inspector-scroll">
        <InstrumentOverview symbol={symbol} />
        <dl className="inspector-facts">
          <div><dt>Instrument ID</dt><dd>{symbol ?? 'Unavailable'} · exact ID</dd></div>
          <div><dt>Timeframe</dt><dd>{view === 'eval' ? `${alphaTf} · Alpha: ${alphaSymbol ?? 'none'}` : `${tf} min · Monitor`}</dd></div>
          <div><dt>Chart history</dt><dd>{mkt?.symbol === symbol && mkt.tf === tf ? `${Array.isArray(mkt.bars) ? mkt.bars.length : 0} loaded bars · ${mkt.tf} min · Monitor${mkt.historyError ? ' · history request failed' : ''}` : 'No matching Monitor history loaded'}</dd></div>
          <div><dt>Orderbook source</dt><dd>{book?.symbol === symbol ? book.venue || 'Source not supplied' : 'No matching snapshot loaded'}</dd></div>
          <div><dt>Orderbook event time</dt><dd>{book?.symbol === symbol ? observationTime(book.sourceTimestampMs) : 'Not supplied'}</dd></div>
        </dl>
        <section className="inspector-news" aria-label="Related loaded headlines"><h3>Related headlines</h3><p>Text matches in loaded headlines, not exhaustive coverage.</p>{!headlines.some((item) => newsMatchesSymbol(item, symbol)) && <p>No matching headlines loaded.</p>}{headlines.filter((item) => newsMatchesSymbol(item, symbol)).slice(0, 3).map((item, i) => <button type="button" key={`${item.id}-${i}`} className="inspector-news-item" onClick={() => openNewsReader(item)}>{item.title}<small>{item.source}</small></button>)}<button type="button" className="kbtn" disabled={!symbol} onClick={() => setState({ newsScope: 'symbol', view: 'news', inspectorOpen: false })}>Open symbol news</button></section>
        {status === 'loading' && <p className="inspector-message" role="status">Initializing local alert storage…</p>}
        {status === 'error' && <div className="inspector-message" role="alert">Local alert storage unavailable. Existing alerts have not been replaced.<button type="button" className="kbtn" onClick={() => setAttempt((n) => n + 1)}>Retry</button></div>}
        {status === 'ready' && <InspectorAlerts key={auth.email ?? auth.name ?? 'local'} symbol={symbol} />}
      </div>
    </aside>}
  </>;
}

function InstrumentOverview({ symbol }: { symbol: string | null }) {
  const catalog = useStore((s) => s.ov?.settings?.symbolInfo);
  const mon = useStore((s) => s.mon);
  const ticks = useStore((s) => s.ticks);
  const info = symbol && catalog && Object.hasOwn(catalog, symbol) ? catalog[symbol] : null;
  const observation = symbol ? marketObservation(symbol, mon?.crossAssetRows ?? mon?.rows ?? [], ticks) : null;
  const change = changeReadout(observation);
  const bid = positiveMetric(observation?.bid);
  const ask = positiveMetric(observation?.ask);
  const spread = bid !== null && ask !== null && ask >= bid ? ask - bid : null;
  return <section className="instrument-overview" aria-label="Instrument overview">
    <p className="overview-name">{info?.name || 'Catalog identity unavailable'}</p>
    <div className="overview-quote"><span>Last received price</span><strong>{marketNumber(positiveMetric(observation?.last), info?.pricePrecision ?? 5)}</strong><small>{change.value === null ? 'N/A' : `${change.value > 0 ? '+' : ''}${change.value.toFixed(2)}%`} · {change.basis}</small></div>
    <dl className="overview-quote-grid">
      <div><dt>Bid</dt><dd>{marketNumber(bid)}</dd></div><div><dt>Ask</dt><dd>{marketNumber(ask)}</dd></div><div><dt>Spread</dt><dd>{marketNumber(spread)}</dd></div>
    </dl>
    <dl className="overview-metadata">
      <div><dt>Catalog category</dt><dd>{info?.category || 'Not supplied'}</dd></div>
      <div><dt>Price precision</dt><dd>{Number.isInteger(info?.pricePrecision) && info.pricePrecision >= 0 ? `${info.pricePrecision} decimals · catalog` : 'Not supplied'}</dd></div>
      <div><dt>Contract / venue</dt><dd>Not supplied by Monitor catalog</dd></div>
      <div><dt>Quote currency / session</dt><dd>Not supplied; not inferred from ID</dd></div>
      <div><dt>Price source</dt><dd>{observation?.source || 'Not supplied'}</dd></div>
      <div><dt>Received locally</dt><dd>{observationTime(observation?.receivedAtMs)}</dd></div>
      <div><dt>Source event time</dt><dd>{observationTime(observation?.sourceTimestampMs)}</dd></div>
    </dl>
    <p className="overview-coverage">{info ? 'Exact catalog match.' : 'No exact catalog match.'} {positiveMetric(observation?.last) !== null ? 'Received price available; freshness unverified.' : 'No received price.'} Receipt time does not establish market freshness. No new subscriptions.</p>
  </section>;
}

function InspectorAlerts({ symbol }: { symbol: string | null }) {
  const alerts = useAlertsStore((s) => s.alerts);
  const triggered = useAlertsStore((s) => s.lastTriggeredAlert);
  const active = alertsForSymbol(alerts, symbol).filter((alert) => !alert.triggered).length;
  return <section className="inspector-alerts" aria-label="Instrument price alerts"><div className="inspector-alert-summary">{active} active alerts for {symbol ?? 'no instrument'}</div>{triggered && <div className="inspector-trigger" role="status">Alert triggered: {triggered.symbol} · {triggered.targetPrice}<button type="button" className="kbtn" onClick={() => useAlertsStore.getState().dismissBanner()}>Dismiss</button></div>}<AlertsPanel contextSymbol={symbol} /></section>;
}
