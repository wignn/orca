/**
 * PIA Terminal - CandleEngine Service
 * Generation-tracked candle data pipeline with timestamp normalization,
 * deduplication, and tick buffer reconciliation during asynchronous loading.
 */

import type { CandleBar, PriceQuote, Timeframe } from '@shared/types'
import type { KLineData } from 'klinecharts'
import { auditKronosHistory } from './kronos-input'
import { referenceSource } from '../../lib/chart-history'

export interface CandleEngineListener {
  onHistoryLoaded: (generationId: number, bars: KLineData[]) => void
  onBarUpdate: (generationId: number, bar: KLineData) => void
}

export class CandleEngine {
  private currentSymbol = ''
  private currentTimeframe: Timeframe = '1h'
  private generationId = 0
  private isLoading = false
  private tickBuffer: PriceQuote[] = []
  private lastTickTimestamp = 0
  private activeBars: KLineData[] = []
  private listeners = new Set<CandleEngineListener>()
  private inFlightKey = ''
  private inFlightPromise: Promise<KLineData[]> | null = null
  private lastLoadError: unknown = null
  private kronosInputError: string | null = null

  public getKronosInputState(): { cutoffTimestamp: number; error: string | null } {
    return { cutoffTimestamp: this.isReplayMode ? (this.activeBars.at(-1)?.timestamp ?? 0) : Date.now(),
      error: this.kronosInputError }
  }

  private auditKronosBars(bars: readonly CandleBar[], replace = false): void {
    const error = auditKronosHistory(bars.map((bar) => ({ ...bar,
      timestamp: bar.timestamp < 1e11 ? bar.timestamp * 1000 : bar.timestamp })), this.currentTimeframe).error
    if (replace || error) this.kronosInputError = error
  }

  // ponytail: retain only one recent chart snapshot; expand to a small LRU if users need multi-pair cold-start hydration.
  private readonly snapshotKey = 'pia_chart_snapshot_v1'
  private readonly snapshotBarLimit = 300
  private snapshotStorageUnavailable = false

  // Replay mode state
  private isReplayMode = false
  private replayBars: KLineData[] = []
  private replayIndex = 0

  constructor(initialSymbol = '', initialTimeframe: Timeframe = '1h') {
    this.currentSymbol = initialSymbol
    this.currentTimeframe = initialTimeframe
  }

  public addListener(listener: CandleEngineListener): () => void {
    this.listeners.add(listener)
    return () => {
      this.listeners.delete(listener)
    }
  }

  public getGenerationId(): number {
    return this.generationId
  }

  public getSymbol(): string {
    return this.currentSymbol
  }

  public getTimeframe(): Timeframe {
    return this.currentTimeframe
  }

  public getBars(): KLineData[] {
    return [...this.activeBars]
  }

  public getLastLoadError(): unknown {
    return this.lastLoadError
  }

  private readSnapshot(symbol: string, timeframe: Timeframe): KLineData[] {
    if (this.snapshotStorageUnavailable || typeof localStorage === 'undefined') return []
    let raw: string | null
    try {
      raw = localStorage.getItem(this.snapshotKey)
    } catch {
      this.snapshotStorageUnavailable = true
      return []
    }
    if (!raw || raw.length > 200_000) return []

    try {
      const snapshot = JSON.parse(raw) as {
        symbol?: unknown
        timeframe?: unknown
        bars?: unknown
      } | null
      if (
        !snapshot ||
        snapshot.symbol !== symbol ||
        snapshot.timeframe !== timeframe ||
        !Array.isArray(snapshot.bars) ||
        snapshot.bars.length === 0 ||
        snapshot.bars.length > this.snapshotBarLimit
      ) {
        return []
      }

      const bars = snapshot.bars as CandleBar[]
      if (
        bars.some(
          (bar) =>
            !bar ||
            !Number.isFinite(bar.timestamp) ||
            !Number.isFinite(bar.open) ||
            !Number.isFinite(bar.high) ||
            !Number.isFinite(bar.low) ||
            !Number.isFinite(bar.close)
        )
      ) {
        return []
      }
      this.auditKronosBars(bars)
      return this.normalizeAndSortBars(bars)
    } catch {
      return []
    }
  }

  private writeSnapshot(symbol: string, timeframe: Timeframe, bars: KLineData[]): void {
    if (this.snapshotStorageUnavailable || typeof localStorage === 'undefined') return
    try {
      const snapshot = {
        symbol,
        timeframe,
        bars: bars.slice(-this.snapshotBarLimit).map((bar) => ({
          timestamp: bar.timestamp,
          open: bar.open,
          high: bar.high,
          low: bar.low,
          close: bar.close,
          volume: bar.volume,
          tickCount: bar.tickCount,
          volumeBasis: bar.volumeBasis,
          activityBasis: bar.activityBasis,
          activityComplete: bar.activityComplete,
          providerSource: bar.providerSource
        }))
      }
      const serialized = JSON.stringify(snapshot)
      if (serialized.length <= 200_000) localStorage.setItem(this.snapshotKey, serialized)
    } catch {
      this.snapshotStorageUnavailable = true
      // Cache is optional; storage quota or privacy settings must not block chart loading.
    }
  }

  /**
   * Switch active symbol and timeframe, incrementing generation ID to discard
   * in-flight requests from prior view states.
   */
  public async setSymbolAndTimeframe(
    symbol: string,
    timeframe: Timeframe,
    limit = 300,
    onCachedBars?: (bars: KLineData[]) => void
  ): Promise<KLineData[]> {
    // ponytail: cap 15m and 1h limits to 300 to prevent ClickHouse rollup timeout / 502 Bad Gateway
    const effectiveLimit =
      timeframe === '15m' || timeframe === '1h' ? Math.min(limit, 300) : Math.min(limit, 500)
    const reqKey = `${symbol}:${timeframe}:${effectiveLimit}`
    if (this.inFlightPromise && this.inFlightKey === reqKey) {
      return this.inFlightPromise
    }

    this.inFlightKey = reqKey
    const execute = async (): Promise<KLineData[]> => {
      this.generationId++
      const activeGen = this.generationId
      const isNewSymbol = this.currentSymbol !== symbol || this.currentTimeframe !== timeframe
      this.currentSymbol = symbol
      this.currentTimeframe = timeframe
      this.isLoading = true
      this.lastLoadError = null
      this.tickBuffer = []
      if (isNewSymbol) {
        this.kronosInputError = null
        this.activeBars = []
        this.lastTickTimestamp = 0
      }
      this.isReplayMode = false
      this.replayBars = []
      this.replayIndex = 0

      const cachedBars = this.readSnapshot(symbol, timeframe)
      if (cachedBars.length > 0) {
        this.activeBars = cachedBars
        onCachedBars?.([...cachedBars])
      }

      let normalizedBars: KLineData[] = []
      let lastError: unknown

      const RETRY_BACKOFF_MS = 250
      const sleep = (ms: number): Promise<void> => new Promise((resolve) => setTimeout(resolve, ms))

      // Retry once on transient network failure before reporting error
      for (let attempt = 0; attempt < 2; attempt++) {
        try {
          const rawBars = await window.api.market.getCandles({
            symbol,
            timeframe,
            limit: effectiveLimit,
            providerSource: referenceSource(this.activeBars)
          })

          // If user switched symbol or timeframe while request was in-flight, discard.
          if (this.generationId !== activeGen) return []

          this.auditKronosBars(rawBars, true)
          normalizedBars = this.normalizeAndSortBars(rawBars)
          if (normalizedBars.length === 0 && attempt === 0) {
            console.warn(
              `[CandleEngine] Empty candle response for ${symbol} [${timeframe}], retrying once...`
            )
            await sleep(RETRY_BACKOFF_MS)
            if (this.generationId !== activeGen) return []
            continue
          }
          break
        } catch (err) {
          lastError = err
          if (attempt === 1) break
          await sleep(RETRY_BACKOFF_MS)
          if (this.generationId !== activeGen) return []
        }
      }

      if (this.generationId !== activeGen) return []

      if (normalizedBars.length === 0) {
        this.isLoading = false
        this.lastLoadError = lastError ?? null
        this.tickBuffer = []
        if (cachedBars.length > 0) return cachedBars
        if (lastError) {
          console.error(
            `[CandleEngine] Failed to load candles for ${symbol} [${timeframe}]:`,
            lastError
          )
        } else {
          console.warn(`[CandleEngine] No historical candles returned for ${symbol} [${timeframe}]`)
        }
        this.tickBuffer = []
        for (const listener of this.listeners) listener.onHistoryLoaded(activeGen, [])
        return []
      }

      const cachedLatestTimestamp = cachedBars.length > 0 ? cachedBars[cachedBars.length - 1].timestamp : 0
      this.activeBars = normalizedBars
      this.lastLoadError = null

      // Reconcile buffered ticks only after a valid historical series exists.
      for (const tick of this.tickBuffer) {
        if (tick.symbol === this.currentSymbol) this.reconcileTick(tick, false)
      }
      this.tickBuffer = []
      if (cachedBars.length > 0 && referenceSource(cachedBars) === referenceSource(this.activeBars)) {
        const refreshedBars = this.activeBars.filter((bar) => bar.timestamp >= cachedLatestTimestamp)
        if (refreshedBars.length > 0 && refreshedBars[0].timestamp <= cachedLatestTimestamp) {
          for (const bar of refreshedBars) {
            for (const listener of this.listeners) listener.onBarUpdate(activeGen, bar)
          }
        }
      }

      this.isLoading = false
      const targetLimit = Math.min(limit, 361)
      if (targetLimit > effectiveLimit && this.activeBars.length >= effectiveLimit && this.activeBars.length < targetLimit) {
        // Publish recent history before waiting for optional forecast context.
        onCachedBars?.([...this.activeBars])
        for (const listener of this.listeners) listener.onHistoryLoaded(activeGen, [...this.activeBars])
        try {
          const oldest = this.activeBars[0].timestamp
          const older = await window.api.market.getCandles({ symbol, timeframe, to: oldest, limit: targetLimit - this.activeBars.length, providerSource: referenceSource(this.activeBars) })
          if (this.generationId !== activeGen) return []
          if (older.length && referenceSource(older) !== referenceSource(this.activeBars)) throw new Error('History source changed during pagination')
          this.auditKronosBars(older)
          const olderOnly = older.filter((bar) =>
            (bar.timestamp < 1e11 ? bar.timestamp * 1000 : bar.timestamp) < oldest)
          this.auditKronosBars([...olderOnly, ...this.activeBars])
          this.activeBars = this.normalizeAndSortBars([...olderOnly, ...this.activeBars])
        } catch {
          // Keep recent history and live updates if optional context fails.
        }
      }
      if (this.generationId !== activeGen) return []
      const result = [...this.activeBars]
      this.writeSnapshot(symbol, timeframe, result)
      for (const listener of this.listeners) listener.onHistoryLoaded(activeGen, result)
      return result
    }

    this.inFlightPromise = execute().finally(() => {
      if (this.inFlightKey === reqKey) {
        this.inFlightPromise = null
        this.inFlightKey = ''
      }
    })

    return this.inFlightPromise
  }

  /**
   * Fetch older historical bars for infinite scroll / left pan pagination.
   * Bars are strictly older than `toTimestamp`.
   */
  public async fetchOlderBars(
    toTimestamp: number,
    limit = 300
  ): Promise<{ bars: KLineData[]; hasMore: boolean }> {
    if (this.isReplayMode || this.isLoading) {
      return { bars: [], hasMore: false }
    }

    const activeGen = this.generationId
    try {
      const rawBars = await window.api.market.getCandles({
        symbol: this.currentSymbol,
        timeframe: this.currentTimeframe,
        to: toTimestamp,
        limit,
        providerSource: referenceSource(this.activeBars)
      })

      // If user switched symbol or timeframe during fetch, discard
      if (this.generationId !== activeGen) {
        return { bars: [], hasMore: false }
      }
      if (rawBars.length && referenceSource(rawBars) !== referenceSource(this.activeBars)) throw new Error('History source changed during pagination')

      // Audit each response before normalization; overlap across requests is not a conflicting source row.
      this.auditKronosBars(rawBars)
      const existingTimestamps = new Set(this.activeBars.map((b) => b.timestamp))
      const uniqueRawBars = rawBars.filter((bar) => {
        const timestamp = bar.timestamp < 1e11 ? bar.timestamp * 1000 : bar.timestamp
        return timestamp < toTimestamp && !existingTimestamps.has(timestamp)
      })
      this.auditKronosBars([...uniqueRawBars, ...this.activeBars])
      const normalized = this.normalizeAndSortBars(uniqueRawBars)
      const olderBars = normalized.filter((b) => b.timestamp < toTimestamp)

      if (olderBars.length === 0) {
        return { bars: [], hasMore: false }
      }

      // Avoid any duplicate timestamps with current active bars
      const uniqueOlderBars = olderBars.filter((b) => !existingTimestamps.has(b.timestamp))

      if (uniqueOlderBars.length === 0) {
        return { bars: [], hasMore: false }
      }

      // Prepend to active bars with bounded sliding window to keep RAM steady on deep scroll
      const MAX_HISTORY_BARS = 5000
      const combined = [...uniqueOlderBars, ...this.activeBars]
      if (combined.length >= MAX_HISTORY_BARS) {
        const excess = combined.length - MAX_HISTORY_BARS
        this.activeBars = excess > 0 ? combined.slice(excess) : combined
        return {
          bars: excess >= uniqueOlderBars.length ? [] : uniqueOlderBars.slice(excess),
          hasMore: false
        }
      }
      this.activeBars = combined

      return {
        bars: uniqueOlderBars,
        hasMore: uniqueOlderBars.length >= Math.floor(limit * 0.7)
      }
    } catch (err) {
      console.error(`[CandleEngine] Failed to fetch older bars for ${this.currentSymbol}:`, err)
      return { bars: [], hasMore: false }
    }
  }

  /**
   * Handle incoming realtime price tick from WebSocket
   */
  public handleTick(quote: PriceQuote): void {
    if (!quote || !quote.symbol) return
    const quoteSym = quote.symbol.trim().toUpperCase().replace(/[/\\-_]/g, '')
    const curSym = this.currentSymbol.trim().toUpperCase().replace(/[/\\-_]/g, '')
    if (quoteSym !== curSym) {
      return
    }

    if (this.isReplayMode) {
      // Suspend live ticks during historical replay simulation
      return
    }

    if (this.isLoading) {
      // Buffer ticks during historical fetch
      this.tickBuffer.push(quote)
      if (this.tickBuffer.length > 200) {
        this.tickBuffer.shift()
      }
      return
    }

    this.reconcileTick(quote, true)
  }

  /**
   * Reconcile a price tick into the candle series
   */
  private reconcileTick(quote: PriceQuote, notify: boolean): void {
    const intervalMs = this.timeframeToMs(this.currentTimeframe)
    let ts = quote.timestamp
    if (ts < 1e11) ts *= 1000

    const price = quote.price
    const isEstimated = Boolean(quote.timestampEstimated) && quote.timestampBasis !== 'receipt'
    if (!Number.isFinite(price) || price <= 0 || !Number.isSafeInteger(ts)) return
    if (!isEstimated && ts < this.lastTickTimestamp) return
    const currentGen = this.generationId

    // History is expected before live reconciliation. Never turn a delayed
    // initial response into a misleading one-candle chart.
    if (this.activeBars.length === 0) {
      return
    }

    const lastBarIndex = this.activeBars.length - 1
    const lastBar = this.activeBars[lastBarIndex]
    // Reference history is a separate feed: PIA broker ticks cannot extend its OHLC.
    if (typeof lastBar.providerSource === 'string' && lastBar.providerSource.startsWith('tradingview:') && lastBar.providerSource !== quote.providerSource) return

    if (!isEstimated && ts < lastBar.timestamp - 5000) return
    if (!isEstimated) {
      this.lastTickTimestamp = ts
    }
    const barStartTimestamp = Math.floor(Math.max(ts, lastBar.timestamp) / intervalMs) * intervalMs

    if (barStartTimestamp === lastBar.timestamp || isEstimated) {
      // Update current active bar
      const sameSource = !lastBar.providerSource || !quote.providerSource || lastBar.providerSource === quote.providerSource
      const sameMeasurement = !lastBar.volumeBasis || (quote.volumeType === 'exchange' && lastBar.volumeBasis === 'trade')
      const compatible = sameSource && sameMeasurement
      const updatedBar: KLineData = {
        ...lastBar,
        high: Math.max(lastBar.high, price),
        low: Math.min(lastBar.low, price),
        close: price,
        volume: compatible && quote.volumeType === 'exchange' && quote.volumeAvailable
          ? (lastBar.volume ?? 0) + (quote.volume24h ?? 0)
          : lastBar.volume,
        volumeBasis: quote.volumeType === 'exchange' && quote.volumeAvailable
          ? 'trade'
          : (compatible ? (lastBar.volumeBasis ?? 'unavailable') : 'unavailable'),
        providerSource: compatible ? (lastBar.providerSource ?? quote.providerSource) : undefined,
        tickCount: quote.providerSource === 'ctrader_fix' ? ((typeof lastBar.tickCount === 'number' ? lastBar.tickCount : 0) + 1) : undefined,
        activityBasis: quote.providerSource === 'ctrader_fix' ? 'received_feed_updates' : 'unavailable',
        activityComplete: compatible && lastBar.activityComplete === true ? true : false
      }
      this.activeBars[lastBarIndex] = updatedBar
      if (notify) {
        for (const listener of this.listeners) {
          listener.onBarUpdate(currentGen, updatedBar)
        }
      }
      return
    } else if (barStartTimestamp > lastBar.timestamp) {
      // New bar formed (timestamp progressed to next interval)
      const newBar: KLineData = {
        timestamp: barStartTimestamp,
        open: price,
        high: price,
        low: price,
        close: price,
        volume: quote.volumeType === 'exchange' && quote.volumeAvailable ? quote.volume24h : undefined,
        volumeBasis: quote.volumeType === 'exchange' && quote.volumeAvailable ? 'trade' : 'unavailable',
        activityBasis: quote.providerSource === 'ctrader_fix' ? 'received_feed_updates' : 'unavailable',
        activityComplete: false,
        tickCount: quote.providerSource === 'ctrader_fix' ? 1 : undefined,
        providerSource: quote.providerSource
      }
      this.activeBars.push(newBar)
      if (notify) {
        for (const listener of this.listeners) {
          listener.onBarUpdate(currentGen, newBar)
        }
      }
    }
  }

  /**
   * Ensure strict ascending order, remove duplicate timestamps, and filter valid numbers.
   */
  private normalizeAndSortBars(rawBars: CandleBar[]): KLineData[] {
    const map = new Map<number, KLineData>()

    for (const b of rawBars) {
      let ts = b.timestamp
      if (ts < 1e11) ts *= 1000

      if (
        ts > 0 &&
        !isNaN(b.open) &&
        !isNaN(b.high) &&
        !isNaN(b.low) &&
        !isNaN(b.close) &&
        b.open > 0 &&
        b.high > 0 &&
        b.low > 0 &&
        b.close > 0
      ) {
        map.set(ts, {
          ...b,
          timestamp: ts,
          open: b.open,
          high: Math.max(b.high, b.open, b.close),
          low: Math.min(b.low, b.open, b.close),
          close: b.close,
          volume: b.volume !== undefined && !isNaN(b.volume) ? b.volume : undefined,
          tickCount: b.tickCount,
          volumeBasis: b.volumeBasis,
          activityBasis: b.activityBasis,
          activityComplete: b.activityComplete,
          providerSource: b.providerSource
        })
      }
    }

    const result = Array.from(map.values())
    result.sort((a, b) => a.timestamp - b.timestamp)
    return result
  }

  public getActiveBars(): KLineData[] {
    return this.activeBars
  }

  /**
   * Replay Engine controls
   */
  public getReplayState(): { isReplayMode: boolean; currentIndex: number; totalBars: number } {
    return {
      isReplayMode: this.isReplayMode,
      currentIndex: this.replayIndex,
      totalBars: this.replayBars.length > 0 ? this.replayBars.length : this.activeBars.length
    }
  }

  public startReplay(
    fromIndex?: number,
    backCount = 50
  ): { currentIndex: number; totalBars: number } {
    if (!this.isReplayMode) {
      this.replayBars = [...this.activeBars]
    }
    if (this.replayBars.length === 0) {
      return { currentIndex: 0, totalBars: 0 }
    }

    const startIndex =
      typeof fromIndex === 'number'
        ? Math.max(1, Math.min(this.replayBars.length, fromIndex))
        : Math.max(1, this.replayBars.length - backCount)

    this.isReplayMode = true
    this.replayIndex = startIndex
    this.activeBars = this.replayBars.slice(0, this.replayIndex)

    const currentGen = this.generationId
    for (const listener of this.listeners) {
      listener.onHistoryLoaded(currentGen, [...this.activeBars])
    }

    return {
      currentIndex: this.replayIndex,
      totalBars: this.replayBars.length
    }
  }

  public stepReplayForward(): { bar: KLineData | null; currentIndex: number; totalBars: number } {
    if (!this.isReplayMode || this.replayIndex >= this.replayBars.length) {
      return {
        bar: null,
        currentIndex: this.replayIndex,
        totalBars: this.replayBars.length
      }
    }

    const nextBar = this.replayBars[this.replayIndex]
    this.replayIndex++
    this.activeBars.push(nextBar)

    const currentGen = this.generationId
    for (const listener of this.listeners) {
      listener.onBarUpdate(currentGen, nextBar)
    }

    return {
      bar: nextBar,
      currentIndex: this.replayIndex,
      totalBars: this.replayBars.length
    }
  }

  public jumpReplayTo(targetIndex: number): { currentIndex: number; totalBars: number } {
    if (!this.isReplayMode || this.replayBars.length === 0) {
      return { currentIndex: 0, totalBars: 0 }
    }

    const clamped = Math.max(1, Math.min(this.replayBars.length, targetIndex))
    this.replayIndex = clamped
    this.activeBars = this.replayBars.slice(0, this.replayIndex)

    const currentGen = this.generationId
    for (const listener of this.listeners) {
      listener.onHistoryLoaded(currentGen, [...this.activeBars])
    }

    return {
      currentIndex: this.replayIndex,
      totalBars: this.replayBars.length
    }
  }

  public stopReplay(): void {
    if (!this.isReplayMode) return
    this.isReplayMode = false
    this.activeBars = [...this.replayBars]
    this.replayBars = []
    this.replayIndex = 0

    const currentGen = this.generationId
    for (const listener of this.listeners) {
      listener.onHistoryLoaded(currentGen, [...this.activeBars])
    }
  }

  public timeframeToMs(tf: Timeframe): number {
    switch (tf) {
      case '1m':
        return 60 * 1000
      case '5m':
        return 5 * 60 * 1000
      case '15m':
        return 15 * 60 * 1000
      case '30m':
        return 30 * 60 * 1000
      case '1h':
        return 60 * 60 * 1000
      case '4h':
        return 4 * 60 * 60 * 1000
      case '1d':
        return 24 * 60 * 60 * 1000
      case '1w':
        return 7 * 24 * 60 * 60 * 1000
      default:
        return 60 * 1000
    }
  }
}

const candleEngines = new Set<CandleEngine>()

export function registerCandleEngine(engine: CandleEngine): () => void {
  candleEngines.add(engine)
  return () => {
    candleEngines.delete(engine)
  }
}

export function dispatchCandleTick(quote: PriceQuote): void {
  for (const engine of candleEngines) {
    engine.handleTick(quote)
  }
}

// Export singleton instance for the main terminal chart and replay controls.
export const candleEngine = new CandleEngine()
registerCandleEngine(candleEngine)
