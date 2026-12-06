import { useEffect, useMemo } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { selectSymbol } from '../lib/data';
import { useStore } from '../lib/store';
import { changeReadout, crossAssetGroups, marketNumber, marketObservation, observationTime, positiveMetric } from '../lib/market-overview';
import './market-overview.css';
import { tradingViewReference } from '../lib/instrument-routing';

export default function CrossAssetMonitor() {
  const mon = useStore((s) => s.mon);
  const catalog = useStore((s) => s.ov?.settings?.symbolInfo);
  const ticks = useStore((s) => s.ticks);
  const symbol = useStore((s) => s.symbol);
  const groups = crossAssetGroups(mon?.crossAssetRows ?? mon?.rows ?? [], catalog ?? {});
  const crossSymbolKey = groups
    .flatMap((group) => group.rows.map((row) => String(row.symbol).trim().toUpperCase()))
    .filter(Boolean)
    .join(',');
  const crossSymbols = useMemo(
    () => (crossSymbolKey ? [...new Set(crossSymbolKey.split(','))] : []),
    [crossSymbolKey],
  );

  useEffect(() => {
    if (typeof window === 'undefined' || !(window as any).__TAURI_INTERNALS__) return;
    if (crossSymbols.length > 0) {
      void invoke('pia_subscribe_symbols', {
        symbols: crossSymbols,
        scope: 'monitor_cross_asset',
        active: false,
      }).catch(() => {});
    }
    return () => {
      void invoke('pia_subscribe_symbols', {
        symbols: [],
        scope: 'monitor_cross_asset',
        active: false,
      }).catch(() => {});
    };
  }, [crossSymbols]);

  const treasury = mon?.macro?.find((item: any) => item.sym === 'US10Y');
  let bonds = groups.find((group) => /^bonds?$/i.test(group.category));
  if (treasury && !bonds) {
    bonds = { category: 'bonds', total: 0, rows: [] };
    groups.push(bonds);
    groups.sort((a, b) => a.category.localeCompare(b.category));
  }
  return <div className="cross-asset-monitor" aria-label="Cross-Asset Monitor">
    <p className="cross-asset-note">Up to 3 received instruments per catalog category. Not a synchronized ranking.</p>
    {!groups.length && <p className="cross-asset-note">No snapshots loaded. Select Watchlist to return.</p>}
    {groups.map((group) => <section key={group.category} className="cross-asset-group" aria-label={group.category}>
      <h3>{group.category}<small>{group.rows.length} / {group.total} received{treasury && group === bonds ? ' · +1 yield' : ''}</small></h3>
      {group.rows.map((row) => {
        const quote = marketObservation(row.symbol, [row], ticks);
        const change = changeReadout(quote);
        return <button key={row.symbol} type="button" className="cross-asset-row" aria-pressed={symbol === row.symbol} aria-label={`Select ${row.symbol}`} onClick={() => selectSymbol(row.symbol)}>
          <span className="cross-asset-identity"><strong title={row.symbol}>{row.symbol}</strong><small title={row.name}>{row.name}</small></span>
          <span className="cross-asset-price">{marketNumber(positiveMetric(quote?.last))}<small className={change.value === null ? '' : change.value >= 0 ? 'up' : 'dn'}>{change.value === null ? 'N/A' : `${change.value > 0 ? '+' : ''}${change.value.toFixed(2)}%`}</small></span>
          <span className="cross-asset-provenance">{quote?.source || 'Source not supplied'} · {change.basis}<span>Received: {observationTime(quote?.receivedAtMs)}</span>{quote?.sourceTimestampMs && <span>Event: {observationTime(quote.sourceTimestampMs)}</span>}</span>
          {tradingViewReference(row.symbol) && <span className="cross-asset-provenance">Chart fallback: {tradingViewReference(row.symbol)!.providerSymbol} · reference feed</span>}
        </button>;
      })}
      {treasury && group === bonds && <div className="cross-asset-row" aria-label="US10Y yield observation">
        <span className="cross-asset-identity"><strong>US10Y</strong><small>US 10-Year Yield</small></span>
        <span className="cross-asset-price">{marketNumber(treasury.last, 3)}{treasury.last != null ? '%' : ''}<small>{treasury.error ? 'Unavailable / stale' : treasury.stale || treasury.delayed ? 'Delayed / stale' : 'Snapshot'}</small></span>
      </div>}
    </section>)}
  </div>;
}
