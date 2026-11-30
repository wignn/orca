import { expect, test } from 'bun:test';
import { changeReadout, crossAssetGroups, finiteMetric, marketNumber, marketObservation, observationTime, positiveMetric, snapshotChange } from '../src/lib/market-overview';

test('overview rejects missing and non-finite values instead of displaying a phantom zero', () => {
  for (const value of [null, undefined, '', ' ', NaN, Infinity, true, [], {}]) expect(finiteMetric(value)).toBeNull();
  expect(finiteMetric('0')).toBe(0);
  expect(positiveMetric(0)).toBeNull();
  expect(marketNumber(null)).toBe('N/A');
  expect(marketNumber('1.234567', 3)).toBe('1.235');
  expect(marketNumber(1, NaN)).toBe('1');
});

test('cross-asset groups use exact catalog identities and never infer an asset class', () => {
  const catalog = { BTCUSDT_SPOT: { category: 'crypto' }, BTCUSDT_PERP: { category: 'crypto' }, XAUUSD: { name: 'Gold', category: 'metals' }, ODD: {} };
  const groups = crossAssetGroups(['BTCUSDT_SPOT', 'BTCUSDT_PERP', 'BTCUSDT', 'XAUUSD', 'ODD', 'XAUUSD', 'toString'].map((symbol) => ({ symbol })), catalog);
  expect(groups.map((g) => g.category)).toEqual(['crypto', 'metals', 'Unclassified']);
  expect(groups[0].rows.map((r) => r.symbol)).toEqual(['BTCUSDT_SPOT', 'BTCUSDT_PERP']);
  expect(groups[1].total).toBe(1);
  expect(crossAssetGroups(groups[0].rows, catalog, 1)[0].total).toBe(2);
  expect(crossAssetGroups(groups[0].rows, catalog, 1)[0].rows).toHaveLength(1);
});

test('tick observations do not borrow another instrument or previous snapshot provenance', () => {
  const rows = [{ symbol: 'BTCUSDT_SPOT', last: 10, pct24h: 5, changeBasis: 'Provider 24h', receivedAtMs: 123, source: 'snapshot' }];
  const ticks = { BTCUSDT_SPOT: { last: '11', pct24h: 5, ts: 456 }, BTCUSDT_PERP: { last: '99', ts: 789 } };
  const quote = marketObservation('BTCUSDT_SPOT', rows, ticks);
  expect(quote?.last).toBe('11');
  expect(quote?.receivedAtMs).toBeUndefined();
  expect(quote?.sourceTimestampMs).toBeUndefined();
  expect(changeReadout(quote).value).toBeNull();
  expect(marketObservation('BTCUSDT', rows, ticks)).toBeNull();
  expect(marketObservation('BTCUSDT_SPOT', rows, {})?.receivedAtMs).toBe(123);
  expect(marketObservation('BTCUSDT_SPOT', rows, { BTCUSDT_SPOT: { last: '9', ts: 100, receivedAtMs: 100 } })?.last).toBe(10);
});

test('change basis follows the actual numeric field, including zero and approximate fallback', () => {
  expect(snapshotChange({ change_24h_pct: '' }, 2)).toEqual({ value: 2, basis: 'Cached hourly baseline (approx.)' });
  expect(snapshotChange({ change_24h_pct: null, change_pct: 0 }, 2)).toEqual({ value: 0, basis: 'Provider period unspecified' });
  expect(snapshotChange({ change_24h_pct: '3.2' }, 2)).toEqual({ value: 3.2, basis: 'Provider 24h' });
  expect(changeReadout({ symbol: 'X', pct24h: 5 }).value).toBeNull();
  expect(changeReadout({ symbol: 'X', pct24h: 0, changeBasis: 'Provider 24h' }).value).toBe(0);
});

test('timestamps are UTC with explicit missing states and no invented event time', () => {
  expect(observationTime(1795996800000)).toBe('2026-11-30 00:00:00 UTC');
  for (const value of [null, 0, NaN, Infinity, 9e15]) expect(observationTime(value)).toBe('Not supplied');
});
