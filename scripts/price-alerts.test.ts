import { afterEach, expect, test } from 'bun:test';
import { useAlertsStore } from '../src/alpha/stores/useAlertsStore';
import type { PriceAlert } from '../src/shared/types';

const originalWindow = globalThis.window;
afterEach(() => {
  globalThis.window = originalWindow;
  useAlertsStore.setState({ alerts: [], lastTriggeredAlert: null, isLoading: false });
});

test('local alert persistence keeps the original exact symbol and quote evaluation is instrument-scoped', async () => {
  const saved: PriceAlert[] = [];
  globalThis.window = { alerts: {}, api: { alerts: { save: async (a: PriceAlert) => { saved.push(a); return true; } } } } as any;
  expect(await useAlertsStore.getState().createAlert({ symbol: ' btcusdt_spot ', targetPrice: 100, direction: 'above' })).toBe(true);
  expect(saved[0].symbol).toBe('BTCUSDT_SPOT');
  useAlertsStore.getState().checkPriceAlerts({ symbol: 'BTCUSDT_PERP', price: 101, timestamp: 1 });
  expect(useAlertsStore.getState().alerts[0].triggered).toBe(false);
  useAlertsStore.getState().checkPriceAlerts({ symbol: 'BTCUSDT_SPOT', price: Infinity, timestamp: 2 });
  expect(useAlertsStore.getState().alerts[0].triggered).toBe(false);
  useAlertsStore.getState().checkPriceAlerts({ symbol: 'BTCUSDT_SPOT', price: 101, timestamp: 3 });
  expect(useAlertsStore.getState().lastTriggeredAlert?.symbol).toBe('BTCUSDT_SPOT');
  expect(saved).toHaveLength(2);
  useAlertsStore.getState().checkPriceAlerts({ symbol: 'BTCUSDT_SPOT', price: 102, timestamp: 4 });
  expect(saved).toHaveLength(2);
});

test('invalid and unsuccessful alert saves never add phantom alerts', async () => {
  let saves = 0;
  globalThis.window = { api: { alerts: { save: async () => { saves++; return false; } } } } as any;
  expect(await useAlertsStore.getState().createAlert({ symbol: 'XAUUSD', targetPrice: Infinity, direction: 'above' })).toBe(false);
  expect(saves).toBe(0);
  expect(await useAlertsStore.getState().createAlert({ symbol: 'XAUUSD', targetPrice: 100, direction: 'below' })).toBe(false);
  expect(saves).toBe(1);
  expect(useAlertsStore.getState().alerts).toEqual([]);
});
