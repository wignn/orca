import { finiteMetric, positiveMetric, type CatalogEntry, type MarketObservation } from './market-overview';

export const MOVERS_MAX_AGE_MS = 5 * 60_000;

export function loadedMarketCategories(rows: MarketObservation[], catalog: Record<string, CatalogEntry>) {
  return [...new Set(rows.flatMap((row) => Object.hasOwn(catalog, row.symbol)
    ? [catalog[row.symbol].category?.trim().toLowerCase() || 'unclassified'] : []))].sort();
}

/** Never mix provider 24h changes with approximate cached-baseline observations. */
export function marketMovers(rows: MarketObservation[], catalog: Record<string, CatalogEntry>, category: string, now: number, basis: '24h' | 'approx' = '24h') {
  const seen = new Set<string>();
  const loaded = rows.filter((row) => {
    if (!Object.hasOwn(catalog, row.symbol) || seen.has(row.symbol)) return false;
    seen.add(row.symbol);
    return (catalog[row.symbol].category?.trim().toLowerCase() || 'unclassified') === category;
  });
  let missing = 0;
  let stale = 0;
  const prices = loaded.flatMap((row) => {
    const last = positiveMetric(row.last);
    return last === null ? [] : [{ symbol: row.symbol, name: catalog[row.symbol].name || row.symbol,
      precision: catalog[row.symbol].pricePrecision, last }];
  });
  const valid = loaded.flatMap((row) => {
    const change = finiteMetric(row.pct24h);
    const last = positiveMetric(row.last);
    const requiredBasis = basis === '24h' ? 'Provider 24h' : 'Cached hourly baseline (approx.)';
    if (row.changeBasis !== requiredBasis || change === null || last === null) { missing++; return []; }
    const received = positiveMetric(row.receivedAtMs);
    if (received === null || now - received > MOVERS_MAX_AGE_MS || received > now + 1000) { stale++; return []; }
    return [{ symbol: row.symbol, name: catalog[row.symbol].name || row.symbol,
      precision: catalog[row.symbol].pricePrecision, last, change }];
  });
  const advancing = valid.filter((row) => row.change > 0).length;
  const declining = valid.filter((row) => row.change < 0).length;
  const unchanged = valid.length - advancing - declining;
  const tie = (a: { symbol: string }, b: { symbol: string }) => a.symbol.localeCompare(b.symbol);
  return { loaded: loaded.length, valid: valid.length, missing, stale, advancing, declining, unchanged, prices,
    advancingPct: valid.length ? advancing / valid.length * 100 : null,
    gainers: valid.filter((row) => row.change > 0).sort((a, b) => b.change - a.change || tie(a, b)).slice(0, 5),
    decliners: valid.filter((row) => row.change < 0).sort((a, b) => a.change - b.change || tie(a, b)).slice(0, 5) };
}
