import { expect, test } from 'bun:test';
import { retainInstrumentSelection } from '../src/lib/catalog-selection';

test('partial and empty catalogs never replace an exact selected instrument', () => {
  expect(retainInstrumentSelection('BTCUSDT_PERP', [{ symbol: 'BTCUSDT_SPOT' }])).toBe('BTCUSDT_PERP');
  expect(retainInstrumentSelection('FH_NAS100', [{ symbol: 'NAS100' }])).toBe('FH_NAS100');
  expect(retainInstrumentSelection('BTCUSDT_PERP', [])).toBe('BTCUSDT_PERP');
  expect(retainInstrumentSelection('BINANCE:BTCUSDT', [{ symbol: 'BTCUSDT' }])).toBe('BINANCE:BTCUSDT');
});

test('only an empty selection initializes from a supplied catalog', () => {
  expect(retainInstrumentSelection(null, [{ symbol: 'XAUUSD' }])).toBe('XAUUSD');
  expect(retainInstrumentSelection(null, [])).toBeNull();
});
