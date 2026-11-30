import { expect, test } from 'bun:test';
import { linkSymbols, type SymbolPort } from '../src/lib/linked-symbol';
import { newsMatchesSymbol } from '../src/lib/news-context';
import { retainInstrumentSelection } from '../src/lib/catalog-selection';

function port(initial: string | null) {
  let symbol = initial;
  let writes = 0;
  const listeners = new Set<() => void>();
  const state: SymbolPort & { writes: () => number; listenerCount: () => number } = {
    read: () => symbol,
    write: (next) => { writes++; symbol = next; listeners.forEach((fn) => fn()); },
    subscribe: (fn) => { listeners.add(fn); return () => { listeners.delete(fn); }; },
    writes: () => writes,
    listenerCount: () => listeners.size,
  };
  return state;
}

test('entering Alpha adopts Monitor and both directions remain linked without loops', () => {
  const monitor = port('XAUUSD');
  const alpha = port('EURUSD');
  const stop = linkSymbols(monitor, alpha, () => true);
  expect(alpha.read()).toBe('XAUUSD');
  monitor.write('BTCUSDT_SPOT');
  expect(alpha.read()).toBe('BTCUSDT_SPOT');
  alpha.write('BTCUSDT_PERP');
  expect(monitor.read()).toBe('BTCUSDT_PERP');
  expect(monitor.writes()).toBe(2);
  expect(alpha.writes()).toBe(3);
  stop();
  expect(monitor.listenerCount()).toBe(0);
  expect(alpha.listenerCount()).toBe(0);
  alpha.write('EURUSD');
  expect(monitor.read()).toBe('BTCUSDT_PERP');
});

test('unknown instruments and empty values never overwrite shared context', () => {
  const monitor = port('XAUUSD');
  const alpha = port(null);
  const stop = linkSymbols(monitor, alpha, (symbol) => ['XAUUSD', 'BTCUSDT_SPOT'].includes(symbol));
  alpha.write('BTCUSDT');
  expect(monitor.read()).toBe('XAUUSD');
  monitor.write('BTCUSDT_SPOT');
  expect(alpha.read()).toBe('BTCUSDT_SPOT');
  stop();
});

test('re-entering Alpha adopts the latest Monitor without mutating other state', () => {
  const monitor = port('XAUUSD');
  const alpha = port('EURUSD');
  linkSymbols(monitor, alpha, () => true)();
  monitor.write('EURUSD');
  const stop = linkSymbols(monitor, alpha, () => true);
  expect(alpha.read()).toBe('EURUSD');
  stop();
});

test('late partial Alpha catalog does not replace the linked Monitor instrument', async () => {
  const monitor = port('BTCUSDT_PERP');
  const alpha = port('XAUUSD');
  const stop = linkSymbols(monitor, alpha, () => true);
  await Promise.resolve();
  const selected = retainInstrumentSelection(alpha.read(), [{ symbol: 'XAUUSD' }]);
  if (selected !== alpha.read() && selected) alpha.write(selected);
  expect(monitor.read()).toBe('BTCUSDT_PERP');
  expect(alpha.read()).toBe('BTCUSDT_PERP');
  expect(alpha.writes()).toBe(1);
  expect(monitor.writes()).toBe(0);
  stop();
});

test('news relevance uses exact tags or bounded text, never substring ticker matches', () => {
  expect(newsMatchesSymbol({ title: 'Bitcoin ETF flows rise' }, 'BTCUSDT_SPOT')).toBe(true);
  expect(newsMatchesSymbol({ title: 'Gold demand rises' }, 'XAUUSD')).toBe(true);
  expect(newsMatchesSymbol({ title: 'Euro weakens' }, 'EURUSD')).toBe(true);
  expect(newsMatchesSymbol({ title: 'Solid performance' }, 'SOLUSDT')).toBe(false);
  expect(newsMatchesSymbol({ title: 'BTCUSDT_PERP funding changes' }, 'BTCUSDT_PERP')).toBe(true);
  expect(newsMatchesSymbol({ symbols: ['FH_NAS100'] }, 'FH_NAS100')).toBe(true);
  expect(newsMatchesSymbol({ symbols: ['BTCUSDT_PERP'], title: '' }, 'BTCUSDT_SPOT')).toBe(false);
  expect(newsMatchesSymbol({ title: 'Gold outlook' }, null)).toBe(false);
  expect(newsMatchesSymbol({ title: 'USDJPY2' }, 'USDJPY')).toBe(false);
  expect(newsMatchesSymbol({ title: 'AB+CD outlook' }, 'AB+CD')).toBe(true);
});
