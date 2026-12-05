import type { Tick } from './store';
import { canonicalInstrument } from './instrument-routing';

export type CatalogEntry = { name?: string; category?: string; pricePrecision?: number };
export type MarketObservation = {
  symbol: string; name?: string; category?: string; last?: unknown;
  bid?: unknown; ask?: unknown; pct24h?: unknown; changeBasis?: string;
  source?: string; receivedAtMs?: number; sourceTimestampMs?: number;
  high24h?: unknown; low24h?: unknown;
};

export function finiteMetric(value: unknown): number | null {
  if (value == null || typeof value === 'boolean' || (typeof value === 'string' && !value.trim())) return null;
  if (typeof value !== 'number' && typeof value !== 'string') return null;
  const n = Number(value);
  return Number.isFinite(n) ? n : null;
}

export function positiveMetric(value: unknown): number | null {
  const n = finiteMetric(value);
  return n !== null && n > 0 ? n : null;
}

export function marketObservation(symbol: string, rows: MarketObservation[], ticks: Record<string, Tick>): MarketObservation | null {
  const row = rows.find((item) => item.symbol === symbol);
  const tick = ticks[symbol];
  if (row?.receivedAtMs && tick?.receivedAtMs && row.receivedAtMs > tick.receivedAtMs && positiveMetric(row.last) !== null) return row;
  if (tick && positiveMetric(tick.last) !== null) {
    // Never attach a previous snapshot's change or timestamp to a newer price.
    return { symbol, last: tick.last, bid: tick.bid, ask: tick.ask,
      pct24h: tick.changeBasis ? tick.pct24h : null, changeBasis: tick.changeBasis,
      source: tick.source, receivedAtMs: tick.receivedAtMs, sourceTimestampMs: tick.sourceTimestampMs };
  }
  return row ?? null;
}

export function observationTime(value: unknown): string {
  const n = positiveMetric(value);
  if (n === null || n > 8.64e15) return 'Not supplied';
  return new Date(n).toISOString().replace('T', ' ').replace(/\.\d{3}Z$/, ' UTC');
}

export function marketNumber(value: unknown, precision = 5): string {
  const n = finiteMetric(value);
  if (n === null) return 'N/A';
  const digits = Number.isInteger(precision) ? Math.min(10, Math.max(0, precision)) : 5;
  return n.toLocaleString('en-US', { maximumFractionDigits: digits });
}

export function snapshotChange(item: Record<string, unknown>, approximate: number | null) {
  for (const [key, basis] of [['change_24h_pct', 'Provider 24h'], ['change_pct', 'Provider period unspecified'], ['pct24h', 'Provider 24h']]) {
    const value = finiteMetric(item[key]);
    if (value !== null) return { value, basis };
  }
  return { value: approximate, basis: approximate === null ? undefined : 'Cached hourly baseline (approx.)' };
}

export function changeReadout(observation: MarketObservation | null): { value: number | null; basis: string } {
  const value = observation?.changeBasis ? finiteMetric(observation.pct24h) : null;
  return { value, basis: observation?.changeBasis ?? 'Period not supplied' };
}

export function crossAssetGroups(rows: MarketObservation[], catalog: Record<string, CatalogEntry>, perGroup = 3) {
  const groups = new Map<string, MarketObservation[]>();
  const seen = new Set<string>();
  for (const row of rows) {
    if (canonicalInstrument(row.symbol) !== row.symbol) continue;
    // Exact catalog membership only. No symbol parsing, aliases or synthetic representatives.
    if (!Object.hasOwn(catalog, row.symbol) || seen.has(row.symbol)) continue;
    seen.add(row.symbol);
    const info = catalog[row.symbol];
    const category = info.category?.trim() || 'Unclassified';
    const group = groups.get(category) ?? [];
    group.push({ ...row, name: info.name || row.symbol, category });
    groups.set(category, group);
  }
  return [...groups].sort(([a], [b]) => a.localeCompare(b)).map(([category, items]) => ({
    category, total: items.length, rows: items.slice(0, Math.max(0, perGroup)),
  }));
}
