import {
  customSeriesDefaultOptions,
  type CustomData,
  type CustomSeriesOptions,
  type CustomSeriesWhitespaceData,
  type ICustomSeriesPaneRenderer,
  type ICustomSeriesPaneView,
  type PaneRendererCustomData,
  type Time,
} from 'lightweight-charts'
import { footprintProfile, formatQuantity, type Candle } from './footprint-model'
import { THEME_COLORS_DARK, THEME_COLORS_LIGHT, THEME_TOKENS } from '../../../theme/tokens'

export type FootprintMode = 'sides' | 'delta'
export interface FootprintBar extends CustomData<Time> {
  candle: Candle
  min: number
  max: number
  peak: bigint
  peakDelta: bigint
}
export type FootprintTheme = 'dark' | 'light'
export interface FootprintOptions extends CustomSeriesOptions { mode: FootprintMode; profile: boolean; summary: boolean; theme: FootprintTheme }

export const SUMMARY_HEIGHT = 57
export const profileGutter = (width: number, profile: boolean, summary: boolean) => profile || summary
  ? Math.round(Math.min(profile ? 108 : 76, width * .19)) : 0
const ROW = SUMMARY_HEIGHT / 3
const MONO = THEME_TOKENS.typography.fontMono
export const footprintPalette = (theme: FootprintTheme) => {
  const dark = theme === 'dark'
  const base = dark ? THEME_COLORS_DARK : THEME_COLORS_LIGHT
  return {
    chart: dark ? '#0e121b' : '#f8fafc', surface: base.bgSurface, alt: base.bgSurfaceHover,
    line: dark ? '#293346' : '#d4dce7', grid: dark ? '#1b2433' : '#e8edf3',
    muted: dark ? '#9ba9ba' : '#536379', text: base.textPrimary, bright: base.textBright,
    buy: dark ? '#6ddbb8' : '#07664f', sell: dark ? '#f698a7' : '#a52540',
    poc: dark ? '#efc078' : '#8c520d',
    volumeBuy: dark ? '#265c54' : '#aad8ca', volumeSell: dark ? '#724354' : '#edbdc5',
    deltaBuy: dark ? '#255d50' : '#91d0bb', deltaSell: dark ? '#773a4b' : '#efb4c1',
    cellBuy: dark ? '45,145,118' : '47,155,127', cellSell: dark ? '190,78,104' : '201,78,103',
    crosshair: dark ? '#7c8ca6' : '#64748b', label: dark ? '#35445c' : '#475569',
  }
}
const abs = (value: bigint) => value < 0n ? -value : value
const fraction = (value: bigint, max: bigint) => max > 0n ? Number(value * 1000n / max) / 1000 : 0
const compact = (value: bigint) => {
  if (abs(value) > 0n && abs(value) < 10_000n) return value < 0n ? '−<.0001' : '<.0001'
  return formatQuantity(value).replace(/(\.\d{4})\d+$/, '$1').replace(/(\.\d*[1-9])0+$|\.0+$/, '$1')
}
const signed = (value: bigint) => `${value > 0n ? '+' : ''}${compact(value)}`

export function makeFootprintBar(time: Time, candle: Candle): FootprintBar {
  let min = Infinity, max = -Infinity, peak = 0n, peakDelta = 0n
  for (const [level, { sell, buy }] of candle.levels) {
    min = Math.min(min, level)
    max = Math.max(max, level)
    if (sell > peak) peak = sell
    if (buy > peak) peak = buy
    const delta = abs(buy - sell)
    if (delta > peakDelta) peakDelta = delta
  }
  return { time, candle, min, max, peak, peakDelta }
}

export class FootprintSeries implements ICustomSeriesPaneView<Time, FootprintBar, FootprintOptions> {
  private data: PaneRendererCustomData<Time, FootprintBar> | null = null
  private options = this.defaultOptions()

  constructor(private readonly ticks: number) {}

  defaultOptions(): FootprintOptions { return { ...customSeriesDefaultOptions, mode: 'sides', profile: true, summary: true, theme: 'dark' } }

  isWhitespace(row: FootprintBar | CustomSeriesWhitespaceData<Time>): row is CustomSeriesWhitespaceData<Time> {
    return !('candle' in row)
  }

  priceValueBuilder({ min, max, candle }: FootprintBar): number[] {
    return [(min - this.ticks / 2) / 100, (max + this.ticks / 2) / 100, (candle.ohlc?.[3] ?? candle.poc) / 100]
  }

  update(data: PaneRendererCustomData<Time, FootprintBar>, options: FootprintOptions) {
    this.data = data
    this.options = options
  }

  renderer(): ICustomSeriesPaneRenderer {
    return { draw: (target, toCoordinate) => {
      const data = this.data
      if (!data?.visibleRange) return
      const { from, to } = data.visibleRange
      const slot = data.barSpacing
      const { profile, summary, mode, theme } = this.options
      const palette = footprintPalette(theme)
      const y = (cents: number) => toCoordinate(cents / 100)
      const anchor = data.bars[from]?.originalData.min
      if (anchor === undefined) return
      const y0 = y(anchor), y1 = y(anchor + this.ticks)
      if (y0 === null || y1 === null) return
      const pitch = Math.abs(y1 - y0)
      const rowHeight = Math.max(1, pitch - Math.min(2, pitch * .25))

      target.useMediaCoordinateSpace(({ context: ctx, mediaSize: { width, height } }) => {
        const floor = height - (summary ? SUMMARY_HEIGHT : 0)
        if (floor <= 0) return
        const gutter = profileGutter(width, profile, summary)
        const gutterForPrice = profile ? gutter : 0
        const columns = data.bars.slice(from, to).filter(({ x }) => x + slot / 2 > gutterForPrice && x - slot / 2 < width)
        const rect = (color: string, x: number, top: number, w: number, h: number) => {
          ctx.fillStyle = color
          ctx.fillRect(x, top, w, h)
        }

        ctx.save()
        ctx.textBaseline = 'middle'
        ctx.font = `11px ${MONO}`
        ctx.save()
        ctx.beginPath()
        ctx.rect(gutterForPrice, 0, width - gutterForPrice, floor)
        ctx.clip()
        ctx.font = `${Math.min(12, Math.floor(rowHeight + 1))}px ${MONO}`
        for (const { x, originalData: bar } of columns) {
          const { candle } = bar
          const half = Math.max(.5, Math.min(88, slot * .43))
          const spine = x - half + Math.min(3, half * .25)
          const left = x - half + Math.min(9, half * .4)
          const cellWidth = x + half - left
          const center = left + cellWidth / 2
          for (const [price, { sell, buy }] of candle.levels) {
            const mid = y(price)
            if (mid === null || mid + pitch / 2 < 0 || mid - pitch / 2 >= floor) continue
            const top = mid - rowHeight / 2
            const delta = buy - sell
            if (mode === 'sides') {
              const halfCell = cellWidth / 2
              const alpha = (value: bigint, dominant: boolean) => value === 0n ? .07
                : .12 + Math.sqrt(fraction(value, bar.peak)) * (dominant ? .48 : .22)
              const seam = Math.min(1, halfCell * .18)
              rect(`rgba(${palette.cellSell},${alpha(sell, sell > buy)})`, left, top, halfCell - seam, rowHeight)
              rect(`rgba(${palette.cellBuy},${alpha(buy, buy > sell)})`, center + seam, top, halfCell - seam, rowHeight)
              if (rowHeight >= 8) {
                for (const [value, inset, dominant] of [[sell, left, sell > buy], [buy, center, buy > sell]] as const) {
                  const text = compact(value)
                  const textWidth = ctx.measureText(text).width
                  const right = inset + halfCell - 4
                  if (textWidth + 6 > halfCell || right - textWidth < gutterForPrice || right > width) continue
                  ctx.fillStyle = value === 0n ? palette.muted : dominant ? palette.bright : palette.text
                  ctx.textAlign = 'right'
                  ctx.fillText(text, right, mid)
                }
              }
            } else {
              rect(palette.alt, left, top, cellWidth, rowHeight)
              const length = cellWidth / 2 * fraction(abs(delta), bar.peakDelta)
              if (delta !== 0n) rect(delta < 0n ? palette.deltaSell : palette.deltaBuy, delta < 0n ? center - length : center, top, length, rowHeight)
              rect(palette.crosshair, center - .5, top, 1, rowHeight)
              const text = signed(delta)
              const textWidth = ctx.measureText(text).width
              if (rowHeight >= 8 && textWidth + 8 <= cellWidth && center - textWidth / 2 >= gutterForPrice && center + textWidth / 2 <= width) {
                ctx.textAlign = 'center'
                ctx.fillStyle = palette.bright
                ctx.fillText(text, center, mid)
              }
            }
            if (price === candle.poc && cellWidth >= 3 && rowHeight >= 3) {
              ctx.strokeStyle = palette.poc
              ctx.lineWidth = 1
              ctx.strokeRect(left + .5, top + .5, cellWidth - 1, rowHeight - 1)
            }
          }
          if (candle.ohlc) {
            const [open, high, low, close] = candle.ohlc
            const o = y(open), h = y(high), l = y(low), c = y(close)
            if (o !== null && h !== null && l !== null && c !== null) {
              const color = close >= open ? palette.buy : palette.sell
              const body = Math.min(5, half * .56)
              rect(color, spine - .5, h, 1, Math.max(1, l - h))
              rect(color, spine - body / 2, Math.min(o, c), body, Math.max(2, Math.abs(o - c)))
            }
          }
          if (candle.status === 'Incomplete') rect(palette.poc, x - 2, 4, 4, 2)
        }
        ctx.restore()

        if (profile && gutter) {
          rect(palette.surface, 0, 0, gutter, floor)
          ctx.save()
          ctx.beginPath()
          ctx.rect(0, 0, gutter, floor)
          ctx.clip()
          const { levels, peak } = footprintProfile(columns.map(({ originalData }) => originalData.candle))
          for (const [price, { sell, buy }] of levels) {
            const mid = y(price)
            if (mid === null || mid + pitch / 2 < 0 || mid - pitch / 2 >= floor) continue
            const leftWidth = Math.max(0, gutter - 10) * fraction(sell, peak)
            const rightWidth = Math.max(0, gutter - 10) * fraction(buy, peak)
            rect(palette.volumeSell, gutter - 4 - leftWidth - rightWidth, mid - rowHeight / 2, leftWidth, rowHeight)
            rect(palette.volumeBuy, gutter - 4 - rightWidth, mid - rowHeight / 2, rightWidth, rowHeight)
          }
          ctx.restore()
          rect(palette.line, gutter - 1, 0, 1, floor)
        }

        if (!summary) {
          ctx.restore()
          return
        }

        for (let i = 0; i < 3; i++) {
          const top = floor + i * ROW
          rect(i % 2 ? palette.alt : palette.surface, 0, top, width, ROW + 1)
          rect(palette.line, 0, top, width, 1)
        }
        ctx.save()
        ctx.beginPath()
        ctx.rect(gutter, floor, width - gutter, SUMMARY_HEIGHT)
        ctx.clip()
        ctx.font = `11px ${MONO}`
        ctx.textAlign = 'center'
        for (const { x, originalData: { candle } } of columns) {
          const values = [candle.delta, candle.cumulative, candle.volume]
          values.forEach((value, i) => {
            const label = value === null ? '—' : i === 2 ? compact(value) : signed(value)
            const labelWidth = ctx.measureText(label).width
            if (labelWidth + 8 > slot || x - labelWidth / 2 < gutter || x + labelWidth / 2 > width) return
            ctx.fillStyle = value === null || value === 0n ? palette.muted : i === 2 ? palette.text : value < 0n ? palette.sell : palette.buy
            ctx.fillText(label, x, floor + ROW * (i + .5))
          })
        }
        ctx.restore()
        ctx.textAlign = 'left'
        ctx.fillStyle = palette.muted
        for (const [i, label] of ['Delta', 'Cum. Delta', 'Volume'].entries()) {
          ctx.fillText(label, 7, floor + ROW * (i + .5), Math.max(1, gutter - 12))
        }
        ctx.restore()
      })
    } }
  }
}
