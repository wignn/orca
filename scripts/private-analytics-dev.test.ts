import { expect, test } from 'bun:test';
import { correlationForChart, loadCorrelationBenchmark, parsePrivateAnalyticsCommand, saveCorrelationBenchmark } from '../src/lib/private-analytics-dev';

const catalog = ['BTCUSDT_SPOT', 'XAUUSD', 'FH_NAS100', 'ETHUSDT_SPOT'];

test('unrelated commands keep their normal behavior', () => {
  expect(parsePrivateAnalyticsCommand('SCANNER', catalog, [])).toBeNull();
  expect(parsePrivateAnalyticsCommand('BTCUSDT_SPOT', catalog, [])).toBeNull();
});

test('scan selects unique catalogued symbols from the watchlist', () => {
  expect(parsePrivateAnalyticsCommand(' scan ', catalog, [' XAUUSD ', 'unknown', 'xauusd', 'FH_NAS100'])).toEqual({
    kind: 'scan', symbols: ['XAUUSD', 'FH_NAS100'],
  });
  expect(parsePrivateAnalyticsCommand('SCAN', catalog, [])).toHaveProperty('error');
});

test('scan caps the number of watchlist symbols', () => {
  const codes = Array.from({ length: 40 }, (_, i) => `TEST_${i}`);
  expect(parsePrivateAnalyticsCommand('SCAN', codes, codes)).toEqual({ kind: 'scan', symbols: codes.slice(0, 30) });
});

test('chart correlation starts with DXY and follows the open chart', () => {
  const benchmark = loadCorrelationBenchmark({ getItem: () => null });
  expect(benchmark).toBe('DXY');
  expect(correlationForChart('XAUUSD', benchmark, [...catalog, 'DXY'])).toBe('CORR XAUUSD DXY');
  expect(correlationForChart('BTCUSDT_SPOT', benchmark, [...catalog, 'DXY'])).toBe('CORR BTCUSDT_SPOT DXY');
  expect(correlationForChart('DXY', benchmark, [...catalog, 'DXY'])).toBeNull();
  expect(correlationForChart('XAUUSD', benchmark, catalog)).toBeNull();
});

test('last benchmark survives reopening and invalid storage falls back to DXY', () => {
  const memory = new Map<string, string>();
  const storage = { getItem: (key: string) => memory.get(key) ?? null, setItem: (key: string, value: string) => { memory.set(key, value); } };
  saveCorrelationBenchmark('fh_nas100', storage);
  expect(loadCorrelationBenchmark(storage)).toBe('FH_NAS100');
  saveCorrelationBenchmark('../', storage);
  expect(loadCorrelationBenchmark(storage)).toBe('FH_NAS100');
  expect(loadCorrelationBenchmark({ getItem: () => { throw new Error('Blocked'); } })).toBe('DXY');
});

test('correlation requires 2–8 distinct, valid catalog symbols', () => {
  expect(parsePrivateAnalyticsCommand('corr btcusdt_spot xauusd FH_NAS100', catalog, [])).toEqual({
    kind: 'corr', symbols: ['BTCUSDT_SPOT', 'XAUUSD', 'FH_NAS100'],
  });
  for (const invalid of ['CORR', 'CORR XAUUSD xauusd', 'CORR XAUUSD UNKNOWN', 'CORR XAUUSD ../', 'SCAN XAUUSD']) {
    expect(parsePrivateAnalyticsCommand(invalid, catalog, [])).toHaveProperty('error');
  }
  const codes = Array.from({ length: 9 }, (_, i) => `TEST_${i}`);
  expect(parsePrivateAnalyticsCommand(`CORR ${codes.join(' ')}`, codes, [])).toHaveProperty('error');
});
