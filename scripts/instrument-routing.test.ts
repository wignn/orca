import { expect, test } from 'bun:test';
import { canonicalInstrument, tradingViewReference } from '../src/lib/instrument-routing';
import { getAllKnownInstruments } from '../src/shared/instruments';
import { referenceBars, referenceSource } from '../src/lib/chart-history';
import { CandleEngine } from '../src/alpha/services/candle-engine';
import { crossAssetGroups } from '../src/lib/market-overview';

test('retired oil symbols resolve to current spot CFDs only', () => {
  for (const value of ['usoil', 'WTI', 'XTI']) expect(canonicalInstrument(value)).toBe('XTIUSD');
  for (const value of ['UKOIL', 'BRENT']) expect(canonicalInstrument(value)).toBe('XBRUSD');
  expect(canonicalInstrument('BTCUSDT_PERP')).toBe('BTCUSDT_PERP');
  expect(canonicalInstrument('CL1!')).toBe('CL1!');
  expect(canonicalInstrument('natgas')).toBe('NAT.GAS');
  expect(canonicalInstrument('NAT.GAS')).toBe('NAT.GAS');
  expect(canonicalInstrument('XNGUSD')).toBe('XNGUSD');
});

test('fallback references are explicit, not inferred from arbitrary names', () => {
  expect(tradingViewReference('USOIL')?.providerSymbol).toBe('PEPPERSTONE:SPOTCRUDE');
  expect(tradingViewReference('XBRUSD')?.providerSymbol).toBe('PEPPERSTONE:SPOTBRENT');
  expect(tradingViewReference('20+ YEAR TREASURY BOND')?.providerSymbol).toBe('NASDAQ:TLT');
  expect(tradingViewReference('BUILD AMERICA BOND')?.providerSymbol).toBe('AMEX:BAB');
  expect(tradingViewReference('SENIOR LOAN')?.providerSymbol).toBe('AMEX:BKLN');
  expect(tradingViewReference('UNKNOWN BOND')).toBeNull();
});

test('initial instrument catalog includes current energy IDs, not retired IDs', () => {
  const symbols = getAllKnownInstruments().map((item) => item.symbol);
  for (const symbol of ['XTIUSD', 'XBRUSD', 'NAT.GAS']) expect(symbols).toContain(symbol);
  for (const symbol of ['USOIL', 'UKOIL', 'WTI', 'BRENT', 'NATGAS']) expect(symbols).not.toContain(symbol);
});

test('cross-asset rows exclude NATGAS even while an old catalog is cached', () => {
  const groups = crossAssetGroups([{ symbol: 'NATGAS', last: 2.784 }, { symbol: 'NAT.GAS', last: 3.1425 }], {
    NATGAS: { category: 'commodity' }, 'NAT.GAS': { category: 'commodity' },
  });
  expect(groups[0].total).toBe(1);
  expect(groups[0].rows.map((row) => row.symbol)).toEqual(['NAT.GAS']);
});

test('reference conversion retains provenance and rejects unusable candles', () => {
  const bars = referenceBars({ provider_symbol: 'NASDAQ:TLT', items: [
    { time: 1700000000, open: 100, high: 102, low: 99, close: 101 },
    { time: 1700000100, open: 0, high: 102, low: 99, close: 101 },
  ] });
  expect(bars).toHaveLength(1);
  expect(bars[0].timestamp).toBe(1700000000000);
  expect(referenceSource(bars)).toBe('tradingview:NASDAQ:TLT');
});

test('reference candles reject PIA ticks and pagination from a different source', async () => {
  const previousWindow = globalThis.window;
  const previousError = console.error;
  const requests: any[] = [];
  const bars = referenceBars({ provider_symbol: 'NASDAQ:TLT', items: [
    { time: 1700000000, open: 100, high: 102, low: 99, close: 101 },
  ] });
  try {
    globalThis.window = { api: { market: { getCandles: async (request: any) => {
      requests.push(request);
      return request.to ? [{ ...bars[0], timestamp: bars[0].timestamp - 86400000, providerSource: 'PIA' }] : bars;
    } } } } as any;
    const engine = new CandleEngine();
    await engine.setSymbolAndTimeframe('20+ YEAR TREASURY BOND', '1d');
    engine.handleTick({ symbol: '20+ YEAR TREASURY BOND', price: 999, timestamp: 1700000100000 } as any);
    expect(engine.getBars()[0].close).toBe(101);
    console.error = () => {};
    const older = await engine.fetchOlderBars(bars[0].timestamp);
    expect(requests.at(-1).providerSource).toBe('tradingview:NASDAQ:TLT');
    expect(older.bars).toEqual([]);
    expect(engine.getBars()).toHaveLength(1);
  } finally {
    console.error = previousError;
    globalThis.window = previousWindow;
  }
});
