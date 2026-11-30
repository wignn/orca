import { expect, test } from 'bun:test'
import { footprintProfile, footprintSlots, formatQuantity, isFootprintSymbol, parseFootprint } from '../src/alpha/components/chart/footprint/footprint-model'
import { FootprintSeries, makeFootprintBar } from '../src/alpha/components/chart/footprint/footprint-series'
import type { UTCTimestamp } from 'lightweight-charts'

const start = Date.UTC(2026, 10, 26)
const btc = 'BTCUSDT_SPOT'
const candle = (start_ms: number, sell: string, buy: string) => ({
  start_ms, levels: [[9_000_000, sell, buy]], poc: 9_000_000,
  delta: String(BigInt(buy) - BigInt(sell)), volume: String(BigInt(sell) + BigInt(buy)),
  cumulative_delta: null, status: 'Incomplete',
})
const snapshot = {
  symbol: 'BTCUSDT_SPOT', resolution: '1m', price_scale: 2, quantity_scale: 8,
  ticks_per_level: 1000, status: 'Incomplete', last_trade_ms: start + 120_100,
  candles: [candle(start, '1000', '1000'), candle(start + 120_000, '3', '1')],
}

test('keeps UTC slots aligned and profiles only visible candles', () => {
  const parsed = parseFootprint(snapshot, btc, '1m')
  const visible = footprintSlots(parsed).slice(-2)
  expect(visible.map(({ start: time }) => time)).toEqual([start + 60_000, start + 120_000])
  expect(visible[0].candle).toBeUndefined()
  expect(visible[1].candle?.cumulative).toBeNull()
  expect(visible[1].candle?.delta).toBe(-2n)
  expect(footprintProfile([visible[1].candle!]).levels.get(9_000_000)).toEqual({ sell: 3n, buy: 1n })
  expect(footprintProfile(parsed.candles.values()).peak).toBe(2004n)
})

test('formats fixed-point quantities without precision loss', () => {
  expect(formatQuantity(9007199254740993n)).toBe('90071992.54740993')
  expect(formatQuantity(-2n)).toBe('−0.00000002')
})

test('rejects other markets and resolutions rather than reusing data', () => {
  expect(() => parseFootprint({ ...snapshot, symbol: 'BTCUSDT_PERP' }, btc, '1m')).toThrow()
  expect(() => parseFootprint(snapshot, 'ETHUSDT_SPOT', '1m')).toThrow()
  expect(() => parseFootprint(snapshot, btc, '5m')).toThrow()
  expect(isFootprintSymbol('SOLUSDT')).toBe(false)
  expect(isFootprintSymbol('SOLUSDT_PERP')).toBe(false)
  expect(isFootprintSymbol('XAUUSD')).toBe(false)
})

test('candle bodies require valid executed-trade OHLC; older snapshots do not invent them', () => {
  const parsed = parseFootprint(snapshot, btc, '1m')
  expect(parsed.candles.get(start)?.ohlc).toBeNull()
  const candles = [{ ...snapshot.candles[0], ohlc: [9_000_000, 9_000_000, 9_000_000, 9_000_000] }]
  expect(parseFootprint({ ...snapshot, candles }, btc, '1m').candles.get(start)?.ohlc).toEqual(candles[0].ohlc)
  expect(() => parseFootprint({ ...snapshot, candles: [{ ...candles[0], ohlc: [9_001_000, 9_000_000, 9_000_000, 9_000_000] }] }, btc, '1m')).toThrow()
})

test('series autoscales to the bucket edges, not just the close; missing slots are whitespace', () => {
  const parsed = parseFootprint(snapshot, btc, '1m')
  const series = new FootprintSeries(1000)
  const time = (start / 1000) as UTCTimestamp
  const bar = makeFootprintBar(time, parsed.candles.get(start)!)
  expect(series.isWhitespace({ time })).toBe(true)
  expect(series.isWhitespace(bar)).toBe(false)
  expect(series.priceValueBuilder(bar)).toEqual([89995, 90005, 90000])
})

test('ETH and SOL use their own grid and autoscale edges', () => {
  for (const [symbol, ticks, price, edges] of [
    ['ETHUSDT_SPOT', 100, 280100, [2800.5, 2801.5, 2801]],
    ['SOLUSDT_SPOT', 10, 14520, [145.15, 145.25, 145.2]],
  ] as const) {
    expect(isFootprintSymbol(symbol)).toBe(true)
    const raw = { ...snapshot, symbol, ticks_per_level: ticks, candles: [{ ...candle(start, '7', '11'), poc: price, levels: [[price, '7', '11']] }] }
    const parsed = parseFootprint(raw, symbol, '1m')
    expect(new FootprintSeries(ticks).priceValueBuilder(makeFootprintBar(0 as UTCTimestamp, parsed.candles.get(start)!))).toEqual([...edges])
    expect(() => parseFootprint({ ...raw, ticks_per_level: 1000 }, symbol, '1m')).toThrow()
    expect(() => parseFootprint({ ...raw, candles: [{ ...raw.candles[0], levels: [[price + 1, '7', '11']] }] }, symbol, '1m')).toThrow()
  }
})
