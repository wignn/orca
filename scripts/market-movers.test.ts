import { expect, test } from 'bun:test';
import { loadedMarketCategories, marketMovers } from '../src/lib/market-movers';
import type { MarketObservation } from '../src/lib/market-overview';

const now = 1_800_000_000_000;
const catalog = { BTCUSDT_SPOT: { category: 'Crypto' }, BTCUSDT_PERP: { category: 'crypto' }, ETHUSDT: { category: 'crypto' }, XAUUSD: { category: 'metals' } };
const row = (symbol: string, pct24h: unknown, extra: Partial<MarketObservation> = {}): MarketObservation => ({ symbol, last: 100, pct24h, changeBasis: 'Provider 24h', receivedAtMs: now, ...extra });

test('movers and breadth share exact-category valid observations without spot/perp aliases', () => {
  const rows = [row('BTCUSDT_SPOT', 5), row('BTCUSDT_PERP', -3), row('ETHUSDT', 0), row('XAUUSD', 99), row('UNKNOWN', 100), row('BTCUSDT_SPOT', 999)];
  const result = marketMovers(rows, catalog, 'crypto', now);
  expect(result).toMatchObject({ loaded: 3, valid: 3, advancing: 1, declining: 1, unchanged: 1 });
  expect(result.gainers.map((item) => item.symbol)).toEqual(['BTCUSDT_SPOT']);
  expect(result.decliners.map((item) => item.symbol)).toEqual(['BTCUSDT_PERP']);
  expect(result.advancingPct).toBeCloseTo(100 / 3);
  expect(loadedMarketCategories(rows, catalog)).toEqual(['crypto', 'metals']);
});

test('approximate, unknown-period and invalid changes are excluded, not unchanged', () => {
  for (const extra of [{ pct24h: null }, { pct24h: true }, { pct24h: '' }, { pct24h: Infinity }, { last: 0 }, { changeBasis: undefined }, { changeBasis: 'Provider period unspecified' }, { changeBasis: 'Cached hourly baseline (approx.)' }]) {
    expect(marketMovers([row('BTCUSDT_SPOT', 1, extra)], catalog, 'crypto', now)).toMatchObject({ valid: 0, missing: 1, unchanged: 0, advancingPct: null });
  }
});

test('old, missing and future receipt times cannot imply current breadth', () => {
  for (const receivedAtMs of [now - 300_001, undefined, now + 1001]) {
    expect(marketMovers([row('BTCUSDT_SPOT', 1, { receivedAtMs })], catalog, 'crypto', now)).toMatchObject({ loaded: 1, valid: 0, stale: 1 });
  }
  expect(marketMovers([row('BTCUSDT_SPOT', 1, { receivedAtMs: now - 300_000 })], catalog, 'crypto', now).valid).toBe(1);
});

test('gainers and decliners sort independently, cap at five and exclude zero', () => {
  const info = Object.fromEntries(Array.from({ length: 20 }, (_, index) => [`S${index}`, { category: 'forex' }]));
  const rows = Object.keys(info).map((symbol, index) => row(symbol, index - 10));
  const result = marketMovers(rows, info, 'forex', now);
  expect(result.gainers.map((item) => item.change)).toEqual([9, 8, 7, 6, 5]);
  expect(result.decliners.map((item) => item.change)).toEqual([-10, -9, -8, -7, -6]);
  expect(result.unchanged).toBe(1);
  expect(marketMovers([], info, 'forex', now)).toMatchObject({ valid: 0, loaded: 0, advancingPct: null });
});

test('approximate baseline mode is separate from provider 24h and retains price-only coverage', () => {
  const rows = [row('BTCUSDT_SPOT', 2), row('BTCUSDT_PERP', -3, { changeBasis: 'Cached hourly baseline (approx.)' }), row('ETHUSDT', null)];
  const provider = marketMovers(rows, catalog, 'crypto', now);
  const approximate = marketMovers(rows, catalog, 'crypto', now, 'approx');
  expect(provider.gainers.map((item) => item.symbol)).toEqual(['BTCUSDT_SPOT']);
  expect(approximate).toMatchObject({ valid: 1, missing: 2, declining: 1, advancing: 0 });
  expect(approximate.decliners.map((item) => item.symbol)).toEqual(['BTCUSDT_PERP']);
  expect(approximate.prices.map((item) => item.symbol)).toEqual(['BTCUSDT_SPOT', 'BTCUSDT_PERP', 'ETHUSDT']);
});

test('prices remain visible without inventing rankings, including snapshots outside receipt limit', () => {
  const result = marketMovers([row('BTCUSDT_SPOT', null), row('BTCUSDT_PERP', 2, { receivedAtMs: now - 400_000 }), row('ETHUSDT', 3, { last: null })], catalog, 'crypto', now);
  expect(result).toMatchObject({ valid: 0, missing: 2, stale: 1, advancingPct: null });
  expect(result.prices.map((item) => item.symbol)).toEqual(['BTCUSDT_SPOT', 'BTCUSDT_PERP']);
  expect(result.gainers).toEqual([]);
  expect(result.decliners).toEqual([]);
});
