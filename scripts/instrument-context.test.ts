import { expect, test } from 'bun:test';
import { alertsForSymbol, validateAlertInput } from '../src/lib/instrument-context';
import type { PriceAlert } from '../src/shared/types';

const alert = (symbol: string, triggered = false): PriceAlert => ({
  id: symbol, symbol, triggered, targetPrice: 100, direction: 'above', createdAt: 1,
});

test('inspector alert scope preserves exact instrument IDs and does not mutate stored alerts', () => {
  const alerts = [alert('BTCUSDT_SPOT'), alert('BTCUSDT_PERP'), alert('XAUUSD', true)];
  expect(alertsForSymbol(alerts, 'BTCUSDT_SPOT').map((a) => a.id)).toEqual(['BTCUSDT_SPOT']);
  expect(alertsForSymbol(alerts, 'BTCUSDT')).toEqual([]);
  expect(alertsForSymbol(alerts, null)).toEqual([]);
  expect(alertsForSymbol(alerts, 'XAUUSD')[0].triggered).toBe(true);
  expect(alerts.map((a) => a.symbol)).toEqual(['BTCUSDT_SPOT', 'BTCUSDT_PERP', 'XAUUSD']);
});

test('alert validation rejects non-finite targets, empty symbols and unknown conditions', () => {
  for (const n of [0, -1, NaN, Infinity, -Infinity]) expect(validateAlertInput('XAUUSD', n, 'above')).toBe(false);
  expect(validateAlertInput('  ', 1, 'above')).toBe(false);
  expect(validateAlertInput('XAUUSD', 1, 'BUY')).toBe(false);
  for (const direction of ['above', 'below', 'cross']) expect(validateAlertInput('XAUUSD', 1, direction)).toBe(true);
});
