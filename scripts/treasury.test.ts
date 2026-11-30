import { expect, test } from 'bun:test';
import { treasuryObservation, type TreasuryQuote } from '../src/lib/treasury';

const quote: TreasuryQuote = {
  symbol: 'US10Y', provider_symbol: 'TVC:US10Y', source: 'TradingView', last: 4.1, pct: 0,
  delayed: null, stale: false, received_at: '2026-11-29T12:00:00+00:00',
  exchange_at: '2026-11-29T11:59:00+00:00', update_mode: null, error: null,
};

test('native treasury preserves provider timestamps and percentage zero', () => {
  const row = treasuryObservation(quote);
  expect(row.receivedAtMs).toBe(Date.parse(quote.received_at));
  expect(row.sourceTimestampMs).toBe(Date.parse(quote.exchange_at!));
  expect(row.pct).toBe(0);
  expect(row.providerSymbol).toBe('TVC:US10Y');
  expect(row.delayed).toBeNull();
  expect(treasuryObservation(quote).receivedAtMs).toBe(row.receivedAtMs);
});

test('missing event time stays missing; delayed, stale and retained errors remain explicit', () => {
  const row = treasuryObservation({ ...quote, exchange_at: null, delayed: true, error: 'disconnected' });
  expect(row.sourceTimestampMs).toBeUndefined();
  expect(row.stale).toBe(true);
  expect(row.error).toBe('disconnected');
  expect(treasuryObservation({ ...quote, received_at: '2026-11-29T12:00:00' }).receivedAtMs).toBeUndefined();
  expect(treasuryObservation({ ...quote, stale: true }).stale).toBe(true);
});

test('treasury rejects invalid identities and prices without inventing aliases or values', () => {
  for (const patch of [{ symbol: 'US10' }, { provider_symbol: 'TVC:US10' }, { source: 'PIA' }, { last: null }, { last: NaN }]) {
    expect(() => treasuryObservation({ ...quote, ...patch } as TreasuryQuote)).toThrow();
  }
  expect(treasuryObservation({ ...quote, last: 0 }).last).toBe(0);
  expect(treasuryObservation({ ...quote, last: -0.1 }).last).toBe(-0.1);
});
