export const resolutions = { '1m': 60_000, '5m': 300_000, '15m': 900_000 } as const
export type Resolution = keyof typeof resolutions
export const isFootprintResolution = (value: string): value is Resolution => Object.hasOwn(resolutions, value)
export const footprintMarkets = {
  BTCUSDT_SPOT: { base: 'BTC', ticks: 1000 },
  ETHUSDT_SPOT: { base: 'ETH', ticks: 100 },
  SOLUSDT_SPOT: { base: 'SOL', ticks: 10 },
} as const
export type FootprintSymbol = keyof typeof footprintMarkets
export const isFootprintSymbol = (value: string | null): value is FootprintSymbol => value !== null && Object.hasOwn(footprintMarkets, value)
const SNAPSHOT_LIMIT = 20

export type Level = { sell: bigint; buy: bigint }
export type Candle = {
  start: number
  status: 'Complete' | 'Incomplete'
  levels: Map<number, Level>
  poc: number
  ohlc: number[] | null
  delta: bigint
  volume: bigint
  cumulative: bigint | null
}

const integer = (value: unknown): bigint => {
  if (typeof value !== 'string' || !/^-?\d{1,20}$/.test(value)) throw new Error('Invalid Footprint quantity')
  return BigInt(value)
}
const position = (value: unknown): number => {
  if (typeof value !== 'number' || !Number.isSafeInteger(value) || value < 0) throw new Error('Invalid Footprint coordinate')
  return value
}

export function parseFootprint(input: unknown, symbol: FootprintSymbol, resolution: Resolution) {
  if (typeof input !== 'object' || input === null) throw new Error('Invalid Footprint snapshot')
  const raw = input as Record<string, unknown>
  const { ticks } = footprintMarkets[symbol]
  if (raw.symbol !== symbol || raw.resolution !== resolution || raw.price_scale !== 2 || raw.quantity_scale !== 8
    || raw.ticks_per_level !== ticks || !Array.isArray(raw.candles) || raw.candles.length > SNAPSHOT_LIMIT
    || (raw.status !== 'Live' && raw.status !== 'Incomplete' && raw.status !== 'Reconnecting')) {
    throw new Error('Invalid Footprint snapshot')
  }
  const width = resolutions[resolution]
  const candles = new Map<number, Candle>()
  for (const item of raw.candles) {
    const start = position(item.start_ms)
    if (start % width !== 0 || candles.has(start) || (item.status !== 'Complete' && item.status !== 'Incomplete')
      || !Array.isArray(item.levels) || !item.levels.length) throw new Error('Invalid Footprint candle')
    const levels = new Map<number, Level>()
    for (const row of item.levels) {
      if (!Array.isArray(row) || row.length !== 3) throw new Error('Invalid Footprint level')
      const price = position(row[0])
      const sell = integer(row[1])
      const buy = integer(row[2])
      if (price % ticks !== 0 || sell < 0n || buy < 0n || sell + buy === 0n || levels.has(price)) throw new Error('Invalid Footprint level')
      levels.set(price, { sell, buy })
    }
    const poc = position(item.poc)
    if (!levels.has(poc)) throw new Error('Invalid Footprint POC')
    let ohlc = null
    if (item.ohlc != null) {
      if (!Array.isArray(item.ohlc) || item.ohlc.length !== 4) throw new Error('Invalid Footprint OHLC')
      ohlc = item.ohlc.map(position)
      const [open, high, low, close] = ohlc
      if (high < Math.max(open, close) || low > Math.min(open, close) || !ohlc.every((price) => levels.has(price))) throw new Error('Invalid Footprint OHLC')
    }
    candles.set(start, {
      start, status: item.status, levels, poc, ohlc, delta: integer(item.delta), volume: integer(item.volume),
      cumulative: item.cumulative_delta === null ? null : integer(item.cumulative_delta),
    })
  }
  return {
    candles, symbol, resolution, status: raw.status,
    lastTrade: raw.last_trade_ms === null ? null : position(raw.last_trade_ms),
  }
}

export type FootprintSnapshot = ReturnType<typeof parseFootprint>

// Keep real UTC spacing through gaps; do not scroll cached trades away using the desktop clock.
export function footprintSlots(snapshot: FootprintSnapshot) {
  if (!snapshot.candles.size) return []
  const interval = resolutions[snapshot.resolution]
  const end = Math.floor(Math.max(snapshot.lastTrade ?? 0, ...snapshot.candles.keys()) / interval) * interval
  return Array.from({ length: SNAPSHOT_LIMIT }, (_, index) => {
    const start = end - (SNAPSHOT_LIMIT - 1 - index) * interval
    return { start, candle: snapshot.candles.get(start) }
  })
}

export function footprintProfile(candles: Iterable<Candle>) {
  const levels = new Map<number, Level>()
  let peak = 0n
  for (const candle of candles) {
    for (const [price, level] of candle.levels) {
      const total = levels.get(price) ?? { sell: 0n, buy: 0n }
      total.sell += level.sell
      total.buy += level.buy
      levels.set(price, total)
      if (total.sell + total.buy > peak) peak = total.sell + total.buy
    }
  }
  return { levels, peak }
}

export function formatQuantity(value: bigint): string {
  const absolute = (value < 0n ? -value : value).toString().padStart(9, '0')
  const decimals = absolute.slice(-8).replace(/0+$/, '')
  return `${value < 0n ? '−' : ''}${absolute.slice(0, -8)}${decimals ? `.${decimals}` : ''}`
}
