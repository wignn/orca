import { useEffect, useId, useState } from 'react';
import { selectSymbol } from '../lib/data';
import { dailyChange, useDailyChangeCache } from '../lib/daily-change';
import { useStore } from '../lib/store';
import { marketNumber, type CatalogEntry, type MarketObservation } from '../lib/market-overview';
import { loadedMarketCategories, marketMovers } from '../lib/market-movers';
import './market-movers.css';

const emptyRows: MarketObservation[] = [];
const emptyCatalog: Record<string, CatalogEntry> = {};
const categoryLabels: Record<string, string> = { forex: 'Forex', crypto: 'Crypto', indices: 'Indices', metals: 'Metals', commodity: 'Commodities', commodities: 'Commodities', stocks: 'Stocks', bonds: 'Bonds', funds: 'Funds', unclassified: 'Unclassified' };
const categoryLabel = (value: string) => categoryLabels[value] ?? value;

export default function MarketMoversPanel({ active = true }: { active?: boolean }) {
  if (!active) return null;
  return <MarketMoversBody />;
}

function MarketMoversBody() {
  const mon = useStore((state) => state.mon);
  const catalog = useStore((state) => state.ov?.settings?.symbolInfo) ?? emptyCatalog;
  const symbol = useStore((state) => state.symbol);
  const rows = (mon?.crossAssetRows ?? mon?.rows ?? emptyRows) as MarketObservation[];
  const categories = loadedMarketCategories(rows, catalog);
  const [selected, setSelected] = useState<string | null>(null);
  const [period, setPeriod] = useState<'auto' | '24h' | 'approx'>('auto');
  useDailyChangeCache();
  const [now, setNow] = useState(Date.now);
  const id = useId();
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 10_000);
    return () => clearInterval(timer);
  }, []);
  const activeCategory = symbol && Object.hasOwn(catalog, symbol) ? catalog[symbol].category?.trim().toLowerCase() : null;
  // Once explicitly selected, never silently swap categories after a partial refresh.
  const category = selected ?? (activeCategory && categories.includes(activeCategory) ? activeCategory : categories[0]) ?? '';
  const currentTime = Math.max(now, Date.now());
  const providerSummary = marketMovers(rows, catalog, category, currentTime);
  const approximateRows = rows.map((row) => {
    const cached = dailyChange(row.symbol, row.last);
    return cached === null ? row : { ...row, pct24h: cached, changeBasis: 'Cached hourly baseline (approx.)' };
  });
  const approximateSummary = marketMovers(approximateRows, catalog, category, currentTime, 'approx');
  const basis = period === 'auto' ? (providerSummary.valid ? '24h' : 'approx') : period;
  const summary = basis === '24h' ? providerSummary : approximateSummary;
  const periodLabel = basis === '24h' ? 'Provider 24h' : 'Approx. baseline';
  const noChanges = summary.valid === 0;
  const sides = [{ title: 'Top gainers', rows: summary.gainers, tone: 'up' }, { title: 'Top decliners', rows: summary.decliners, tone: 'dn' }];
  return <>
    <section className="pnl monitor-scan market-movers" aria-labelledby={`${id}-movers`}>
      <div className="ph" id={`${id}-movers`}><span className="code" aria-hidden="true">MOVE</span>Market Movers<span className="ph-r">{noChanges ? 'Prices only' : periodLabel} · Loaded universe</span></div>
      <div className="movers-toolbar">
        <label htmlFor={`${id}-category`}>Category</label>
        <select id={`${id}-category`} value={category} onChange={(event) => setSelected(event.target.value)}>
          {!categories.length && !category && <option value="">Waiting for snapshots</option>}
          {category && !categories.includes(category) && <option value={category}>{categoryLabel(category)} (not loaded)</option>}
          {categories.map((value) => <option key={value} value={value}>{categoryLabel(value)}</option>)}
        </select>
        <select aria-label="Change basis" value={period} onChange={(event) => setPeriod(event.target.value as typeof period)}>
          <option value="auto">Auto basis</option><option value="24h">Provider 24h</option><option value="approx">Approx. baseline</option>
        </select>
        <span>{summary.valid} valid / {summary.loaded} loaded</span>
      </div>
      {noChanges ? <div className="movers-price-fallback">
        <p className="movers-empty">{basis === '24h' ? 'Provider 24h change is unavailable for this category.' : 'No usable change baseline yet.'} Loaded prices are shown without ranking.</p>
        <div className="movers-scroll" tabIndex={0} aria-label="Loaded prices without ranking">
          <table className="t" aria-label="Loaded prices"><thead><tr><th scope="col">Symbol</th><th scope="col" className="r">Last snapshot</th><th scope="col" className="r">Change</th></tr></thead>
            <tbody>{summary.prices.map((row) => <tr key={row.symbol}>
              <th scope="row"><button type="button" title={row.name} aria-label={`Select ${row.symbol}`} onClick={() => selectSymbol(row.symbol)}>{row.symbol}</button></th>
              <td className="r">{marketNumber(row.last, row.precision ?? 5)}</td><td className="r muted">—</td>
            </tr>)}</tbody>
          </table>
          {!summary.prices.length && <p className="movers-empty">No loaded prices for this category.</p>}
        </div>
      </div> : <div className="movers-tables">
        {sides.map((side) => <div className="movers-side" key={side.title}>
          <h3>{side.title}</h3>
          <div className="movers-scroll" tabIndex={0} aria-label={`${side.title} observations`}>
            <table className="t" aria-label={side.title}>
              <thead><tr><th scope="col">Symbol</th><th scope="col" className="r">Last</th><th scope="col" className="r">{basis === '24h' ? '24h %' : 'Approx. %'}</th></tr></thead>
              <tbody>{side.rows.map((row) => <tr key={row.symbol} className={symbol === row.symbol ? 'sel' : ''}>
                <th scope="row"><button type="button" title={row.name} aria-label={`Select ${row.symbol}`} onClick={() => selectSymbol(row.symbol)}>{row.symbol}</button></th>
                <td className="r">{marketNumber(row.last, row.precision ?? 5)}</td>
                <td className={`r ${side.tone}`}>{row.change > 0 ? '+' : ''}{row.change.toFixed(2)}%</td>
              </tr>)}</tbody>
            </table>
            {!side.rows.length && <p className="movers-empty">{!summary.valid ? 'No comparable 24h observations.' : `No ${side.title === 'Top gainers' ? 'advancing' : 'declining'} instruments.`}</p>}
          </div>
        </div>)}
      </div>}
      <div className="movers-coverage">{basis === 'approx' && !noChanges ? 'Approximate cached baselines; intervals may differ. ' : 'Snapshot · '}{summary.missing} missing change · {summary.stale} old / unverified<span title="Provider 24h and approximate cached baselines are never mixed. Approximate baselines are not synchronized daily or 24h returns. Receipt age does not establish source freshness.">5m receipt limit</span></div>
    </section>
    <section className="pnl monitor-corr market-breadth" aria-labelledby={`${id}-breadth`}>
      <div className="ph" id={`${id}-breadth`}><span className="code" aria-hidden="true">BRDT</span>Market Breadth<span className="ph-r">{noChanges ? 'No change data' : periodLabel}</span></div>
      <div className="pb breadth-body">
        <div className="breadth-heading"><strong>{category ? categoryLabel(category) : 'No category'}</strong><span>Loaded universe</span></div>
        <dl className="breadth-counts">
          <div><dt><i className="breadth-dot up" />Advancing</dt><dd className="up">{summary.valid ? summary.advancing : '—'}</dd></div>
          <div><dt><i className="breadth-dot dn" />Declining</dt><dd className="dn">{summary.valid ? summary.declining : '—'}</dd></div>
          <div><dt><i className="breadth-dot muted" />Unchanged</dt><dd>{summary.valid ? summary.unchanged : '—'}</dd></div>
        </dl>
        <div className="breadth-distribution" role="img" aria-label={summary.valid ? `${summary.advancing} advancing, ${summary.declining} declining, ${summary.unchanged} unchanged` : 'No comparable breadth data'}>
          {summary.valid > 0 && <><span className="breadth-up" style={{ width: `${summary.advancing / summary.valid * 100}%` }} /><span className="breadth-down" style={{ width: `${summary.declining / summary.valid * 100}%` }} /><span className="breadth-flat" style={{ width: `${summary.unchanged / summary.valid * 100}%` }} /></>}
        </div>
        <div className="breadth-ratio"><strong>{summary.advancingPct === null ? '—' : `${summary.advancingPct.toFixed(0)}%`}</strong><span>advancing</span></div>
        <p className="breadth-coverage" title={basis === 'approx' ? 'Approximate baseline comparison, not provider 24h breadth.' : undefined}>
          {summary.valid} valid / {summary.loaded} loaded
          {noChanges
            ? <span> · Prices loaded; change data unavailable.</span>
            : basis === 'approx'
            ? <span> · Approx. baseline</span>
            : <span> · Provider 24h</span>}
        </p>
      </div>
    </section>
  </>;
}
