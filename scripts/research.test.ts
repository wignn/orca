import { expect, test } from 'bun:test';
import { researchCommand, researchNumber, researchUtc } from '../src/lib/research';

test('Research puts benchmark first and keeps active exact instrument ahead of watchlist', () => {
  const catalog = ['DXY', 'BTCUSDT_SPOT', 'BTCUSDT_PERP', 'XAUUSD'];
  expect(researchCommand('BTCUSDT_SPOT', 'DXY', catalog, ['BTCUSDT_PERP', 'XAUUSD', 'BTCUSDT_SPOT', 'BTCUSDT'])).toEqual({
    kind: 'research', symbols: ['DXY', 'BTCUSDT_SPOT', 'BTCUSDT_PERP', 'XAUUSD'], omitted: 0,
  });
  expect(researchCommand('BTCUSDT', 'DXY', catalog, [])).toHaveProperty('error');
  expect(researchCommand('XAUUSD', 'GOLD', catalog, [])).toHaveProperty('error');
  expect(researchCommand(null, 'DXY', catalog, [])).toHaveProperty('error');
});

test('Research limit reports all omitted symbols and reserves active and benchmark slots', () => {
  const symbols = Array.from({ length: 40 }, (_, i) => `S${i}`);
  const command = researchCommand('ACTIVE', 'BENCH', [...symbols, 'ACTIVE', 'BENCH'], symbols);
  expect('symbols' in command && command.symbols).toHaveLength(30);
  expect('symbols' in command && command.symbols.slice(0, 2)).toEqual(['BENCH', 'ACTIVE']);
  expect('omitted' in command && command.omitted).toBe(12);
});

test('Research allows active benchmark only with another valid instrument and rejects unsafe IDs', () => {
  expect(researchCommand('DXY', 'DXY', ['DXY'], ['DXY'])).toHaveProperty('error');
  expect(researchCommand('DXY', 'DXY', ['DXY', 'XAUUSD'], ['XAUUSD'])).toEqual({ kind: 'research', symbols: ['DXY', 'XAUUSD'], omitted: 0 });
  expect(researchCommand('A', '../', ['A', '../'], [])).toHaveProperty('error');
  expect(researchCommand('../', '../', ['../', 'A'], ['A'])).toHaveProperty('error');
});

test('Research missing numeric values never become zero and UTC dates are guarded', () => {
  for (const value of [null, undefined, Infinity, NaN]) expect(researchNumber(value)).toBe('N/A');
  expect(researchNumber(0, '%')).toBe('0.00%');
  expect(researchUtc(null)).toBe('N/A');
  expect(researchUtc(Infinity)).toBe('N/A');
  expect(researchUtc(0)).toBe('1970-01-01 00:00');
});
