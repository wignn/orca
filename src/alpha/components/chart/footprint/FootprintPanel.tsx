import { invoke } from '@tauri-apps/api/core'
import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import { Focus, Minimize2, Minus, Plus, Settings2 } from 'lucide-react'
import {
  ColorType, createChart, CrosshairMode,
  type CustomSeriesWhitespaceData, type IChartApi, type ISeriesApi, type SeriesPartialOptions, type Time, type UTCTimestamp,
} from 'lightweight-charts'
import { footprintMarkets, footprintSlots, formatQuantity, parseFootprint, resolutions, type FootprintSnapshot, type FootprintSymbol, type Resolution } from './footprint-model'
import { FootprintSeries, footprintPalette, makeFootprintBar, profileGutter, SUMMARY_HEIGHT, type FootprintBar, type FootprintMode, type FootprintOptions, type FootprintTheme } from './footprint-series'
import './footprint.css'

const clock = new Intl.DateTimeFormat('en-GB', { hour: '2-digit', minute: '2-digit', timeZone: 'UTC' })
const day = new Intl.DateTimeFormat('en-GB', { day: 'numeric', month: 'short', timeZone: 'UTC' })
const quote = new Intl.NumberFormat('en-US', { maximumFractionDigits: 2 })
const signed = (n: bigint) => `${n > 0n ? '+' : ''}${formatQuantity(n)}`
const RIGHT_OFFSET = .7

export function FootprintPanel({ symbol, resolution, focused, onFocus, theme }: {
  symbol: FootprintSymbol; resolution: Resolution; focused: boolean; onFocus: () => void; theme: FootprintTheme
}) {
  const { base, ticks } = footprintMarkets[symbol]
  const rowSize = ticks / 100
  const [received, setSnapshot] = useState<FootprintSnapshot | null>(null)
  const scope = `${symbol}:${resolution}`
  const [failedScope, setFailedScope] = useState<string | null>(null)
  const snapshot = received?.symbol === symbol && received.resolution === resolution ? received : null
  const [mode, setMode] = useState<FootprintMode>('sides')
  const [profile, setProfile] = useState(true)
  const [summary, setSummary] = useState(true)
  const settings = useRef({ profile, summary })
  const [hover, setHover] = useState<{ start: number; price: number | null } | null>(null)
  const host = useRef<HTMLDivElement>(null)
  const api = useRef<{
    chart: IChartApi
    series: ISeriesApi<'Custom', Time, FootprintBar | CustomSeriesWhitespaceData<Time>, FootprintOptions, SeriesPartialOptions<FootprintOptions>>
  } | null>(null)
  const prior = useRef<{ first: number; last: number; length: number } | null>(null)

  useEffect(() => {
    let active = true
    let timer: ReturnType<typeof setTimeout>
    const poll = async () => {
      try {
        const raw = await invoke('footprint_preview_snapshot', { symbol, resolution })
        if (!active) return
        const next = parseFootprint(raw, symbol, resolution)
        setSnapshot((prev) => next.status === 'Reconnecting' && !next.candles.size && prev?.symbol === symbol && prev.resolution === resolution && prev.candles.size
          ? { ...prev, status: next.status }
          : next)
        setFailedScope(null)
      } catch {
        if (active) setFailedScope(scope)
      } finally {
        if (active) timer = setTimeout(poll, 2000)
      }
    }
    void poll()
    return () => { active = false; clearTimeout(timer) }
  }, [symbol, resolution, scope])

  useLayoutEffect(() => {
    const element = host.current
    if (!element) return
    setHover(null)
    const chart = createChart(element, {
      autoSize: true,
      layout: {
        fontFamily: 'Consolas, monospace', fontSize: 11,
      },
      crosshair: { mode: CrosshairMode.Normal },
      rightPriceScale: { scaleMargins: { top: .04, bottom: .025 } },
      timeScale: {
        timeVisible: true, secondsVisible: false, barSpacing: 136, minBarSpacing: 13, rightOffset: RIGHT_OFFSET,
      },
      localization: { timeFormatter: (t) => typeof t === 'number' ? `${day.format(t * 1000)} ${clock.format(t * 1000)} UTC` : String(t) },
    })
    const series = chart.addCustomSeries(new FootprintSeries(ticks), {
      priceLineVisible: false, lastValueVisible: false,
      priceFormat: { type: 'price', precision: rowSize < 1 ? 1 : 0, minMove: rowSize },
      autoscaleInfoProvider: (base) => {
        const info = base()
        return info && { ...info, margins: { above: 8, below: settings.current.summary ? SUMMARY_HEIGHT + 8 : 8 } }
      },
    })
    const timeScale = chart.timeScale()
    chart.subscribeCrosshairMove(({ time, point }) => {
      const options = settings.current
      const atSummary = !!point && options.summary && point.y >= element.clientHeight - timeScale.height() - SUMMARY_HEIGHT
      const gutter = options.profile || atSummary ? profileGutter(timeScale.width(), options.profile, options.summary) : 0
      if (typeof time !== 'number' || !point || point.x < gutter) {
        setHover(null)
        return
      }
      const price = atSummary ? null : series.coordinateToPrice(point.y)
      const next = { start: time * 1000, price: price === null ? null : Math.round(price * 100 / ticks) * ticks }
      setHover((prev) => prev?.start === next.start && prev.price === next.price ? prev : next)
    })
    api.current = { chart, series }
    return () => {
      api.current = null
      prior.current = null
      chart.remove()
    }
  }, [resolution, rowSize, ticks])

  useLayoutEffect(() => {
    const current = api.current
    if (!current || !snapshot) return
    const { chart, series } = current
    const scale = chart.timeScale()
    const slots = footprintSlots(snapshot)
    const rows = slots.map(({ start, candle }): FootprintBar | CustomSeriesWhitespaceData<Time> => {
      const time = (start / 1000) as UTCTimestamp
      return candle ? makeFootprintBar(time, candle) : { time }
    })
    const before = prior.current
    const oldRange = before && scale.getVisibleLogicalRange()
    series.setData(rows)
    if (!slots.length) { prior.current = null; return }
    const first = slots[0].start, last = slots[slots.length - 1].start
    prior.current = { first, last, length: slots.length }
    if (!oldRange || !before) {
      scale.scrollToPosition(RIGHT_OFFSET, false)
    } else if (before.first !== first || before.last !== last) {
      const follow = oldRange.to >= before.length - 1 - .15
      const shift = follow ? slots.length - before.length : (before.first - first) / resolutions[resolution]
      // Retain the same timestamps while browsing, even when the snapshot drops its oldest slot.
      scale.setVisibleLogicalRange({ from: oldRange.from + shift, to: oldRange.to + shift })
    }
  }, [resolution, snapshot])

  useLayoutEffect(() => {
    settings.current = { profile, summary }
    const current = api.current
    if (!current) return
    const p = footprintPalette(theme)
    current.series.applyOptions({ mode, profile, summary, theme })
    current.chart.applyOptions({
      layout: { background: { type: ColorType.Solid, color: p.chart }, textColor: p.muted },
      grid: { vertLines: { color: p.grid }, horzLines: { color: p.grid } },
      crosshair: {
        vertLine: { color: p.crosshair, labelBackgroundColor: p.label },
        horzLine: { color: p.crosshair, labelBackgroundColor: p.label },
      },
      rightPriceScale: { borderColor: p.line },
      timeScale: { borderColor: p.line },
    })
  }, [mode, profile, summary, theme, resolution, ticks])

  const goLatest = () => {
    const chart = api.current?.chart
    chart?.priceScale('right').applyOptions({ autoScale: true })
    chart?.timeScale().scrollToPosition(RIGHT_OFFSET, false)
    setHover(null)
  }
  const zoomClusters = (wider: boolean) => {
    const scale = api.current?.chart.timeScale()
    const range = scale?.getVisibleLogicalRange()
    if (!scale || !range) return
    const oldSpan = range.to - range.from
    const span = Math.max(1.5, Math.min(38, oldSpan * (wider ? .8 : 1.25)))
    const onLiveEdge = prior.current && range.to >= prior.current.length - 1
    const midpoint = (range.to + range.from) / 2
    scale.setVisibleLogicalRange(onLiveEdge
      ? { from: range.to - span, to: range.to }
      : { from: midpoint - span / 2, to: midpoint + span / 2 })
  }
  const status = failedScope === scope ? 'Reconnecting' : snapshot?.status ?? 'Connecting'
  const hovered = hover ? snapshot?.candles.get(hover.start) : null
  const level = hovered && hover?.price != null ? hovered.levels.get(hover.price) : null
  const latest = snapshot?.lastTrade == null ? null : snapshot.candles.get(Math.floor(snapshot.lastTrade / resolutions[resolution]) * resolutions[resolution])
  const inspected = hover ? hovered : latest

  return <section className="alpha-footprint" aria-label={`${base}USDT Spot Footprint`}>
    <header className="alpha-footprint-toolbar">
      <div className="alpha-footprint-status" data-status={status} role="status" title={status === 'Incomplete' ? 'Recent history contains gaps; reported volumes are observed trades only.' : 'Spot executed-trade feed'}>
        <i aria-hidden="true" />{status}
        {status === 'Reconnecting' && !!snapshot?.candles.size && <span>Last snapshot</span>}
      </div>
      <div className="alpha-footprint-controls">
        <div className="alpha-footprint-segment" role="group" aria-label="Footprint display">
          <button type="button" aria-pressed={mode === 'sides'} onClick={() => setMode('sides')}>Sell × Buy</button>
          <button type="button" aria-pressed={mode === 'delta'} onClick={() => setMode('delta')}>Delta</button>
        </div>
        <div className="alpha-footprint-segment" role="group" aria-label="Cluster width">
          <button type="button" aria-label="Narrower clusters" title="Narrower clusters" onClick={() => zoomClusters(false)}><Minus size={14} /></button>
          <button type="button" aria-label="Wider clusters" title="Wider clusters" onClick={() => zoomClusters(true)}><Plus size={14} /></button>
        </div>
        <details className="alpha-footprint-settings">
          <summary title="Chart layers" aria-label="Chart layers"><Settings2 size={15} /></summary>
          <div className="alpha-footprint-popover">
            <label><input type="checkbox" checked={profile} onChange={(event) => setProfile(event.currentTarget.checked)} /> Volume profile</label>
            <label><input type="checkbox" checked={summary} onChange={(event) => setSummary(event.currentTarget.checked)} /> Candle summary</label>
          </div>
        </details>
        <button type="button" className="alpha-footprint-action" onClick={goLatest} title="Return to the latest candles and restore price autoscale">Latest</button>
        <button type="button" className="alpha-footprint-action" aria-label={focused ? 'Exit focus' : 'Focus'} aria-pressed={focused} onClick={onFocus} title={focused ? 'Restore workspace panels' : 'Hide workspace panels'}>
          {focused ? <Minimize2 size={14} /> : <Focus size={14} />}<span>{focused ? 'Exit focus' : 'Focus'}</span>
        </button>
      </div>
    </header>
    <div className="alpha-footprint-viewport">
      <div className="alpha-footprint-canvas" ref={host} aria-label="Interactive Footprint chart" />
      {!snapshot?.candles.size && <div className="alpha-footprint-empty">
        {status === 'Reconnecting' ? 'Footprint feed temporarily unavailable. Retrying…' : 'Waiting for executed trades…'}
      </div>}
    </div>
    <footer className="alpha-footprint-inspector" aria-label="Footprint inspector">
      <div className="alpha-footprint-values">
        {hover && <strong>{clock.format(hover.start)} UTC{hover.price !== null && ` / ${quote.format(hover.price / 100)}`}</strong>}
        {level ? <>
          <span data-side="sell">Sell <b>{formatQuantity(level.sell)}</b></span>
          <span data-side="buy">Buy <b>{formatQuantity(level.buy)}</b></span>
          <span>Δ <b>{signed(level.buy - level.sell)}</b></span>
          {hover?.price === hovered?.poc && <em>POC</em>}
        </> : inspected ? <><span>Δ <b>{signed(inspected.delta)}</b></span>
          <span>Cum. Δ <b>{inspected.cumulative === null ? '—' : signed(inspected.cumulative)}</b></span>
          <span>Volume <b>{formatQuantity(inspected.volume)}</b></span></> : <span>{hover ? 'No trade data' : 'Hover a price level to inspect trades'}</span>}
        {hovered?.status === 'Incomplete' && <em>Incomplete candle</em>}
      </div>
      <div className="alpha-footprint-key"><span><i /> POC</span><span>{base} / {rowSize} USDT per row</span></div>
    </footer>
  </section>
}
