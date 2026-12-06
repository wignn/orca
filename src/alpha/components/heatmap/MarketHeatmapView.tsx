/**
 * PIA Terminal - Market Heatmap View
 * Inspired by Marketcalls Highcharts Treemap Heatmap and TradingView institutional terminals.
 * Uses standard Squarified Treemap layout with circular asset icons, centered price/change labels,
 * and high-contrast performance legend scale.
 * ponytail: DOM tile rendering with CSS transforms; upgrade to Canvas/WebGL if node count exceeds 5,000.
 */

import React, { useState, useMemo, useRef, useEffect } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { useStore } from '../../../lib/store'
import { dailyChange, useDailyChanges } from '../../../lib/daily-change'
import {
  Plus,
  Minus,
  Maximize2,
  Search,
  Flame,
  LayoutGrid
} from 'lucide-react'
import { useMarketStore } from '../../stores/useMarketStore'
import { useWatchlistStore } from '../../stores/useWatchlistStore'
import { useTabStore } from '../../stores/useTabStore'
import { useWorkspaceStore } from '../../stores/useWorkspaceStore'
import { THEME_TOKENS } from '../../theme/tokens'
import { SymbolLogo } from '../common/SymbolLogo'
import {
  computeSquarifiedTreemap,
  computeSpiralTreemap,
  getHighchartsHeatmapColor,
  HIGHCHARTS_HEATMAP_COLOR_STOPS,
  type HeatmapItem,
  type TreemapNode
} from '../../utils/spiral-treemap'
import { ALL_HEATMAP_PRESETS } from '../../utils/heatmap-data'
type MarketFilter = 'all' | 'us' | 'china' | 'indices' | 'idx' | 'crypto' | 'forex' | 'watchlist'
type SizingMetric = 'rank' | 'equal' | 'volume24h'
type LayoutMode = 'squarified' | 'spiral'
type MarketGroup = { category: string; label: string; x: number; y: number; width: number; height: number; count: number }

const PRESET_MAP = new Map<string, HeatmapItem>(
  ALL_HEATMAP_PRESETS.map((item) => [item.symbol.toUpperCase(), item])
)

const GROUP_LABELS: Record<string, string> = {
  crypto: 'Crypto', forex: 'Forex', metals: 'Metals', commodities: 'Commodities',
  indices: 'Indices', stocks_idx: 'Indonesia equities', stocks_asia: 'Asia equities',
  stocks_us: 'US equities', bonds: 'Bonds & credit', funds: 'Funds & benchmarks', other: 'Other instruments'
}

type MarketSnapshot = { price: number; volume?: number }

function categoryFor(assetType: string, symbol: string): HeatmapItem['category'] {
  const sym = symbol.toUpperCase()
  const preset = PRESET_MAP.get(sym)
  if (preset) return preset.category

  const type = assetType.toLowerCase()
  if (type.includes('crypto') || /USDT$/.test(sym) || /BTC$/.test(sym) || /ETH$/.test(sym)) return 'crypto'
  if (type.includes('index') || type.includes('indices')) return 'indices'
  if (type.includes('metal')) return 'metals'
  if (type.includes('commodity') || type.includes('energy')) return 'commodities'
  if (type === 'bond' || type === 'credit') return 'bonds'
  if (type === 'fund' || type === 'etf') return 'funds'
  if (type.includes('forex') || type.includes('fx') || type.includes('currency')) return 'forex'
  if (type.includes('idx') || type.includes('indonesia') || /^(BBCA|BBRI|BMRI|BBNI|TLKM|ASII|UNVR|GOTO|AMMN|BREN|BRIS|ICBP|INDF|KLBF|PGAS|PTBA|SMGR|TPIA|ADRO|ANTM|CPIN|MDKA|MEDC|INCO|INKP|ITMG|UNTR|ACES|AKRA|BUKK|ESSA|HRUM|ISAT|MAPA|MAPI|MIKA|MYOR|PGEO|SCMA|TBIG|TOWR)$/.test(sym)) return 'stocks_idx'
  if (type.includes('china') || type.includes('asia') || /^(BABA|PDD|JD|BIDU|NIO|LI|XPEV|TME|FUTU|TCOM|ZTO|YUMC|BEKE|BILI|IQ|VNET|KC|HUYA|DOYU)$/.test(sym)) return 'stocks_asia'
  if (type.includes('equity') || type.includes('stock')) return 'stocks_us'
  return 'other'
}

function formatPrice(price?: number, category?: string): string {
  if (price === undefined || price === null || isNaN(price)) return '-'
  if (category === 'stocks_idx') {
    return price.toLocaleString('id-ID', { maximumFractionDigits: 0 })
  }
  if (price >= 1000) {
    return price.toLocaleString('en-US', { minimumFractionDigits: 2, maximumFractionDigits: 2 })
  }
  if (price >= 1) {
    return price.toFixed(2)
  }
  return price.toFixed(4)
}

function formatLargeNumber(val?: number): string {
  if (!val || isNaN(val)) return '-'
  if (val >= 1e12) return `${(val / 1e12).toFixed(2)}T`
  if (val >= 1e9) return `${(val / 1e9).toFixed(2)}B`
  if (val >= 1e6) return `${(val / 1e6).toFixed(2)}M`
  return val.toLocaleString()
}

export const MarketHeatmapView: React.FC<{ onSelectSymbol?: (symbol: string) => void }> = ({ onSelectSymbol }) => {
  const containerRef = useRef<HTMLDivElement>(null)
  const theme = useWorkspaceStore((state) => state.theme)
  const isLight = theme === 'light'
  const [dimensions, setDimensions] = useState({ width: 1200, height: 750 })
  const [activeFilter, setActiveFilter] = useState<MarketFilter>('all')
  const [focusedGroup, setFocusedGroup] = useState<string | null>(null)
  const [sizingMetric, setSizingMetric] = useState<SizingMetric>('rank')
  const [layoutMode, setLayoutMode] = useState<LayoutMode>('spiral')
  const [searchQuery, setSearchQuery] = useState('')
  const [zoomLevel, setZoomLevel] = useState(1)
  const [panOffset, setPanOffset] = useState({ x: 0, y: 0 })
  const [hoveredNode, setHoveredNode] = useState<TreemapNode | null>(null)
  const [mousePos, setMousePos] = useState({ x: 0, y: 0 })

  const livePrices = useMarketStore((state) => state.prices)
  const storeSymbols = useMarketStore((state) => state.symbols)
  const catalog = useStore((state) => state.ov?.settings?.symbolInfo)
  const ticks = useStore((state) => state.ticks)
  const [snapshot, setSnapshot] = useState<Record<string, MarketSnapshot>>({})
  const [snapshotError, setSnapshotError] = useState<string | null>(null)
  const [loading, setLoading] = useState(true)
  const setSymbol = useMarketStore((state) => state.setSymbol)
  const { watchlists, activeListId } = useWatchlistStore()
  const { tabs, setActiveTabId } = useTabStore()

  const storeSymbolMap = useMemo(() => {
    const map = new Map<string, { name?: string; category?: string }>()
    for (const s of storeSymbols) {
      map.set(s.symbol.toUpperCase(), { name: s.name, category: s.category })
    }
    return map
  }, [storeSymbols])

  useEffect(() => {
    let active = true
    const refresh = async (): Promise<void> => {
      try {
        const response: any = await invoke('pia_get_prices')
        if (!Array.isArray(response?.items)) throw new Error('Invalid price response')
        const next: Record<string, MarketSnapshot> = {}
        for (const row of response.items) {
          const symbol = String(row?.symbol ?? '').trim().toUpperCase()
          const price = Number(row?.price)
          if (!symbol || !Number.isFinite(price) || price <= 0) continue
          const volume = row.volume_24h ?? row.volume24h
          next[symbol] = {
            price,
            ...(volume != null && Number.isFinite(Number(volume)) && Number(volume) > 0 ? { volume: Number(volume) } : {})
          }
        }
        if (active) { setSnapshot((previous) => ({ ...previous, ...next })); setSnapshotError(null) }
      } catch (error) {
        if (active) setSnapshotError(String(error))
      } finally {
        if (active) setLoading(false)
      }
    }
    void refresh()
    const timer = setInterval(() => { if (!document.hidden) void refresh() }, 15_000)
    return () => { active = false; clearInterval(timer) }
  }, [])

  // Track container dimensions with ResizeObserver
  useEffect(() => {
    const el = containerRef.current
    if (!el) return

    const updateSize = (): void => {
      const rect = el.getBoundingClientRect()
      if (rect.width > 0 && rect.height > 0) {
        setDimensions({
          width: Math.floor(rect.width),
          height: Math.floor(rect.height)
        })
      }
    }

    updateSize()
    const observer = new ResizeObserver(updateSize)
    observer.observe(el)
    return () => observer.disconnect()
  }, [])

  // Universe combines presets, known catalog symbols, snapshot, and live streamed prices.
  const processedItems = useMemo((): HeatmapItem[] => {
    const activeList = watchlists.find((list) => list.id === activeListId)
    const watched = new Set(activeList?.symbols ?? [])
    const allSymbols = new Set<string>([
      ...ALL_HEATMAP_PRESETS.map((p) => p.symbol.toUpperCase()),
      ...storeSymbols.map((s) => s.symbol.toUpperCase()),
      ...Object.keys(snapshot),
      ...Object.keys(ticks),
      ...Object.keys(livePrices)
    ])

    const items = [...allSymbols].flatMap((rawSymbol): HeatmapItem[] => {
      const symbol = rawSymbol.trim().toUpperCase()
      if (!symbol) return []

      const preset = PRESET_MAP.get(symbol)
      const storeInfo = storeSymbolMap.get(symbol)
      const info = catalog?.[symbol] ?? storeInfo
      const category = preset?.category ?? categoryFor(String(info?.category ?? ''), symbol)

      const matches = activeFilter === 'all' ||
        (activeFilter === 'watchlist' && watched.has(symbol)) ||
        (activeFilter === 'us' && category === 'stocks_us') ||
        (activeFilter === 'china' && category === 'stocks_asia') ||
        (activeFilter === 'indices' && category === 'indices') ||
        (activeFilter === 'idx' && category === 'stocks_idx') ||
        (activeFilter === 'crypto' && category === 'crypto') ||
        (activeFilter === 'forex' && ['forex', 'metals', 'commodities'].includes(category))
      if (!matches) return []

      const quote = livePrices[symbol]
      const tick = ticks[symbol]
      const last = tick?.last != null ? Number(tick.last) : undefined
      const price = Number.isFinite(last) && last! > 0
        ? last!
        : (quote?.price ?? snapshot[symbol]?.price ?? preset?.price)
      if (!price || !Number.isFinite(price) || price <= 0) return []

      const volume = quote?.volume24h ?? snapshot[symbol]?.volume ?? preset?.volume24h
      const baseValue = preset?.value ?? preset?.marketCap ?? (volume && volume > 0 ? volume / 1e6 : 1)

      return [{
        symbol,
        name: preset?.name || info?.name || symbol,
        category,
        price,
        volume24h: volume,
        value: baseValue,
        marketCap: preset?.marketCap
      }]
    })

    if (sizingMetric === 'equal') return items
    if (sizingMetric === 'volume24h') {
      const volumes = items.map((item) => item.volume24h).filter((value): value is number => value != null && value > 0)
      const fallback = volumes.length ? Math.min(...volumes) : 1
      return items.map((item) => ({ ...item, value: item.volume24h && item.volume24h > 0 ? item.volume24h : fallback }))
    }

    // Rank / Market cap sizing
    const ranks = new Map<string, number>()
    for (const category of new Set(items.map((item) => item.category))) {
      items.filter((item) => item.category === category)
        .sort((a, b) => (b.marketCap ?? b.value ?? b.volume24h ?? -1) - (a.marketCap ?? a.value ?? a.volume24h ?? -1) || a.symbol.localeCompare(b.symbol))
        .forEach((item, index) => ranks.set(item.symbol, index))
    }
    return items.map((item) => ({
      ...item,
      value: (item.marketCap ?? item.value) > 1 ? (item.marketCap ?? item.value) : (1 / Math.pow(1 + (ranks.get(item.symbol) ?? 0), 1.15))
    }))
  }, [activeFilter, activeListId, catalog, livePrices, sizingMetric, snapshot, storeSymbolMap, storeSymbols, ticks, watchlists])

  // Filter items by search query and sort strictly descending by market cap / valuation
  const filteredItems = useMemo((): HeatmapItem[] => {
    const q = searchQuery.trim().toUpperCase()
    const items = processedItems.filter(
      (item) => (!focusedGroup || item.category === focusedGroup) &&
        (!q || item.symbol.toUpperCase().includes(q) || item.name.toUpperCase().includes(q))
    )
    return items.sort((a, b) => (b.marketCap ?? b.value ?? 0) - (a.marketCap ?? a.value ?? 0) || a.symbol.localeCompare(b.symbol))
  }, [processedItems, searchQuery, focusedGroup])

  const visibleSymbolKey = useMemo(
    () => filteredItems.slice(0, 80).map((i) => i.symbol).join(','),
    [filteredItems]
  )
  const visibleSymbols = useMemo(
    () => (visibleSymbolKey ? visibleSymbolKey.split(',') : []),
    [visibleSymbolKey]
  )
  const dailyChangeSymbols = useMemo(() => visibleSymbols.slice(0, 60), [visibleSymbols])

  useDailyChanges(dailyChangeSymbols)

  // Dynamically subscribe to visible instruments for native realtime ticks without flooding on tick updates
  useEffect(() => {
    const isTauri = typeof window !== 'undefined' && Boolean((window as any).__TAURI_INTERNALS__)
    if (!isTauri) return
    invoke('pia_subscribe_symbols', {
      symbols: visibleSymbols,
      scope: 'alpha_heatmap',
      active: false
    }).catch(() => {})
  }, [visibleSymbols])

  useEffect(() => {
    const isTauri = typeof window !== 'undefined' && Boolean((window as any).__TAURI_INTERNALS__)
    if (!isTauri) return
    return () => {
      invoke('pia_subscribe_symbols', {
        symbols: [],
        scope: 'alpha_heatmap',
        active: false
      }).catch(() => {})
    }
  }, [])

  const changeFor = (symbol: string): number | null => {
    const quote = livePrices[symbol]
    if (quote?.change24hPercent !== undefined && Number.isFinite(quote.change24hPercent)) {
      return quote.change24hPercent
    }
    const tick = ticks[symbol]
    const last = Number(tick?.last)
    const price = Number.isFinite(last) && last > 0 ? last : quote?.price ?? snapshot[symbol]?.price
    const computed = dailyChange(symbol, price)
    if (computed !== null && Number.isFinite(computed)) {
      return computed
    }
    if (tick?.pct24h !== undefined && tick.pct24h !== null && Number.isFinite(tick.pct24h)) {
      return tick.pct24h
    }
    return null
  }

  const availableChanges = filteredItems.map((item) => changeFor(item.symbol))
  const advancing = availableChanges.filter((value) => value !== null && value > 0).length
  const declining = availableChanges.filter((value) => value !== null && value < 0).length
  const unavailable = availableChanges.filter((value) => value === null).length

  // Plotly-style root / market / symbol hierarchy. Parent area equals sum of child weights.
  const { treemapNodes, groups } = useMemo((): { treemapNodes: TreemapNode[]; groups: MarketGroup[] } => {
    if (!filteredItems.length) return { treemapNodes: [], groups: [] }
    const byCategory = new Map<string, HeatmapItem[]>()
    for (const item of filteredItems) {
      const entries = byCategory.get(item.category) ?? []
      entries.push(item)
      byCategory.set(item.category, entries)
    }
    const entries = [...byCategory.entries()].sort(([a], [b]) => a.localeCompare(b))
    const parentItems: HeatmapItem[] = entries.map(([category, items]) => ({
      symbol: category, name: GROUP_LABELS[category] ?? category, category,
      value: items.reduce((sum, item) => sum + item.value, 0)
    }))
    const parentRects = computeSquarifiedTreemap(parentItems, dimensions.width, dimensions.height)
    const groups: MarketGroup[] = []
    const treemapNodes: TreemapNode[] = []
    for (const parent of parentRects) {
      const items = byCategory.get(parent.symbol) ?? []
      const inset = 3
      const header = parent.height >= 65 ? 27 : parent.height >= 36 ? 18 : 0
      const width = Math.max(0, parent.width - inset * 2)
      const height = Math.max(0, parent.height - header - inset * 2)
      groups.push({ category: parent.symbol, label: parent.name, x: parent.x, y: parent.y,
        width: parent.width, height: parent.height, count: items.length })
      if (width <= 0 || height <= 0) continue
      const nodes = layoutMode === 'spiral'
        ? computeSpiralTreemap(items, width, height)
        : computeSquarifiedTreemap(items, width, height)
      treemapNodes.push(...nodes.map((node) => ({ ...node,
        x: node.x + parent.x + inset, y: node.y + parent.y + header + inset })))
    }
    return { treemapNodes, groups }
  }, [filteredItems, dimensions.width, dimensions.height, layoutMode])

  // Handle tile click: switch active symbol and return to chart view
  const handleSelectSymbol = (symbol: string): void => {
    setSymbol(symbol)
    if (onSelectSymbol) {
      onSelectSymbol(symbol)
      return
    }
    const chartTab = tabs.find((t) => t.type === 'chart')
    if (chartTab) {
      setActiveTabId(chartTab.id)
    }
  }

  // Zoom handlers
  const handleZoomIn = (): void => setZoomLevel((z) => Math.min(z + 0.25, 3))
  const handleZoomOut = (): void => setZoomLevel((z) => Math.max(z - 0.25, 0.5))
  const handleResetZoom = (): void => {
    setZoomLevel(1)
    setPanOffset({ x: 0, y: 0 })
  }

  return (
    <div
      style={{
        display: 'flex',
        flexDirection: 'column',
        width: '100%',
        height: '100%',
        backgroundColor: THEME_TOKENS.colors.bgApp,
        color: THEME_TOKENS.colors.textPrimary,
        overflow: 'hidden',
        position: 'relative',
        userSelect: 'none'
      }}
      onMouseMove={(e) => {
        setMousePos({ x: e.clientX, y: e.clientY })
      }}
    >
      {/* 1. Header Toolbar */}
      <div
        style={{
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          padding: '8px 16px',
          borderBottom: `1px solid ${THEME_TOKENS.colors.borderSubtle}`,
          backgroundColor: THEME_TOKENS.colors.bgSurface,
          gap: 12,
          flexWrap: 'wrap',
          zIndex: 10
        }}
      >
        {/* Left: Title & Market Filter Pills */}
        <div style={{ display: 'flex', alignItems: 'center', gap: 10, flexWrap: 'wrap' }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 6, marginRight: 8 }}>
            <Flame size={16} color={THEME_TOKENS.colors.accent} />
            <span style={{ fontWeight: 700, fontSize: 13, color: THEME_TOKENS.colors.textBright, letterSpacing: '0.4px' }}>
              MARKET HEATMAP
            </span>
          </div>

          <div
            style={{
              display: 'flex',
              alignItems: 'center',
              backgroundColor: isLight ? THEME_TOKENS.colors.bgApp : 'rgba(255, 255, 255, 0.05)',
              borderRadius: 6,
              padding: 2,
              gap: 2
            }}
          >
            {[
              { id: 'all', label: 'All Markets' },
              { id: 'us', label: 'US Stocks' },
              { id: 'china', label: 'China & Asia' },
              { id: 'indices', label: 'Indices (JP/CN/US)' },
              { id: 'idx', label: 'IDX Stocks' },
              { id: 'crypto', label: 'Crypto' },
              { id: 'forex', label: 'Forex & Metals' },
              { id: 'watchlist', label: 'Watchlist' }
            ].map((f) => {
              const active = activeFilter === f.id
              return (
                <button
                  key={f.id}
                  type="button"
                  onClick={() => {
                    setActiveFilter(f.id as MarketFilter)
                    setFocusedGroup(null)
                    setHoveredNode(null)
                  }}
                  style={{
                    backgroundColor: active ? THEME_TOKENS.colors.accent : 'transparent',
                    color: active ? THEME_TOKENS.colors.onAccent : THEME_TOKENS.colors.textSecondary,
                    border: 'none',
                    borderRadius: 4,
                    padding: '4px 10px',
                    fontSize: 11,
                    fontWeight: active ? 600 : 500,
                    cursor: 'pointer',
                    transition: 'all 0.15s ease'
                  }}
                >
                  {f.label}
                </button>
              )
            })}
          </div>
        </div>

        {/* Right: Layout Toggle, Sizing Metric & Search Bar */}
        <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
            <span style={{ fontSize: 11, color: THEME_TOKENS.colors.textSecondary }}>Layout:</span>
            <select
              value={layoutMode}
              onChange={(e) => setLayoutMode(e.target.value as LayoutMode)}
              style={{
                backgroundColor: isLight ? THEME_TOKENS.colors.bgApp : 'rgba(255, 255, 255, 0.06)',
                color: THEME_TOKENS.colors.textPrimary,
                border: `1px solid ${THEME_TOKENS.colors.borderMedium}`,
                borderRadius: 4,
                padding: '4px 8px',
                fontSize: 11,
                outline: 'none',
                cursor: 'pointer'
              }}
            >
              <option value="squarified">Grouped treemap</option>
              <option value="spiral">Spiral treemap</option>
            </select>
          </div>

          <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
            <span style={{ fontSize: 11, color: THEME_TOKENS.colors.textSecondary }}>Size:</span>
            <select
              value={sizingMetric}
              onChange={(e) => setSizingMetric(e.target.value as SizingMetric)}
              style={{
                backgroundColor: isLight ? THEME_TOKENS.colors.bgApp : 'rgba(255, 255, 255, 0.06)',
                color: THEME_TOKENS.colors.textPrimary,
                border: `1px solid ${THEME_TOKENS.colors.borderMedium}`,
                borderRadius: 4,
                padding: '4px 8px',
                fontSize: 11,
                outline: 'none',
                cursor: 'pointer'
              }}
            >
              <option value="rank">Visual rank (not market cap)</option>
              <option value="equal">Equal size</option>
              <option value="volume24h">Volume (where available)</option>
            </select>
          </div>

          <div
            style={{
              display: 'flex',
              alignItems: 'center',
              backgroundColor: isLight ? THEME_TOKENS.colors.bgApp : 'rgba(255, 255, 255, 0.06)',
              borderRadius: 4,
              border: `1px solid ${THEME_TOKENS.colors.borderMedium}`,
              padding: '2px 8px',
              gap: 6
            }}
          >
            <Search size={13} color={THEME_TOKENS.colors.textSecondary} />
            <input
              type="text"
              placeholder="Search symbol..."
              value={searchQuery}
              onChange={(e) => setSearchQuery(e.target.value)}
              style={{
                backgroundColor: 'transparent',
                border: 'none',
                color: THEME_TOKENS.colors.textPrimary,
                fontSize: 11,
                outline: 'none',
                width: 110
              }}
            />
          </div>
        </div>
      </div>

      {/* 2. Highcharts Style Heatmap Legend Bar */}
      {focusedGroup && <div style={{ padding: '5px 16px', background: THEME_TOKENS.colors.bgSurfaceHover, borderBottom: `1px solid ${THEME_TOKENS.colors.borderMedium}` }}>
        <button type="button" onClick={() => setFocusedGroup(null)} style={{ border: 0, background: 'none', color: THEME_TOKENS.colors.gold, cursor: 'pointer', fontSize: 11 }}>
          All markets / {GROUP_LABELS[focusedGroup] ?? focusedGroup} ×
        </button>
      </div>}
      <div
        style={{
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
          gap: 6,
          padding: '6px 16px',
          backgroundColor: THEME_TOKENS.colors.bgApp,
          borderBottom: `1px solid ${THEME_TOKENS.colors.borderSubtle}`,
          flexWrap: 'wrap'
        }}
      >
        <span style={{ fontSize: 10, color: THEME_TOKENS.colors.textSecondary, marginRight: 4, fontWeight: 500 }}>
          24h Change (rolling):
        </span>
        {HIGHCHARTS_HEATMAP_COLOR_STOPS.map(([val, col], idx) => (
          <span
            key={idx}
            style={{
              backgroundColor: val === 0 && isLight ? '#e5dfd4' : col,
              color: val === 0 ? (isLight ? '#292524' : '#d1d4dc') : '#ffffff',
              fontWeight: 700,
              fontSize: 10,
              padding: '2px 8px',
              borderRadius: 4,
              display: 'inline-flex',
              alignItems: 'center',
              justifyContent: 'center',
              minWidth: 38,
              boxShadow: '0 1px 3px rgba(0, 0, 0, 0.3)'
            }}
          >
            {val > 0 ? `+${val}%` : `${val}%`}
          </span>
        ))}
        <span style={{ backgroundColor: isLight ? '#e5dfd4' : '#2a2e39', color: isLight ? '#292524' : '#d1d4dc', padding: '2px 8px', borderRadius: 4, fontSize: 10 }}>N/A</span>
        <span style={{ fontSize: 10, color: THEME_TOKENS.colors.textSecondary, marginLeft: 10 }}>
          <span style={{ color: THEME_TOKENS.colors.bullish }}>▲ {advancing}</span> · <span style={{ color: THEME_TOKENS.colors.bearish }}>▼ {declining}</span> · N/A {unavailable}
        </span>
      </div>

      {/* 3. Heatmap Canvas / Tiles Area */}
      <div
        ref={containerRef}
        style={{
          flex: 1,
          width: '100%',
          height: '100%',
          position: 'relative',
          overflow: 'hidden',
          backgroundColor: THEME_TOKENS.colors.bgApp
        }}
      >
        {filteredItems.length === 0 && (
          <div style={{ position: 'absolute', inset: 0, display: 'grid', placeItems: 'center', color: THEME_TOKENS.colors.textSecondary, textAlign: 'center', padding: 24 }}>
            {loading ? 'Loading market prices…' : snapshotError ? `Market prices unavailable: ${snapshotError}` : 'No priced instruments in this market. Try All Markets or another filter.'}
          </div>
        )}
        <div
          style={{
            position: 'absolute',
            top: 0,
            left: 0,
            width: dimensions.width,
            height: dimensions.height,
            transform: `scale(${zoomLevel}) translate(${panOffset.x}px, ${panOffset.y}px)`,
            transformOrigin: 'top left',
            transition: 'transform 0.15s cubic-bezier(0.2, 0, 0, 1)'
          }}
        >
          {groups.map((group) => <div key={group.category} style={{ position: 'absolute', left: group.x, top: group.y,
            width: group.width, height: group.height, border: `2px solid ${THEME_TOKENS.colors.borderMedium}`, background: THEME_TOKENS.colors.bgSurface, pointerEvents: 'none' }} />)}
          {groups.map((group) => group.height >= 36 && group.width >= 85 && <button key={`header-${group.category}`}
            type="button" title={`Focus ${group.label}`} onClick={() => setFocusedGroup(group.category)}
            style={{ position: 'absolute', left: group.x + 4, top: group.y + 3, width: Math.max(0, group.width - 8),
              height: group.height >= 65 ? 24 : 15, zIndex: 6, background: THEME_TOKENS.colors.bgSurface, border: 0,
              color: THEME_TOKENS.colors.textBright, cursor: 'pointer', textAlign: 'left', padding: '0 6px',
              font: '600 11px var(--mono)', overflow: 'hidden', whiteSpace: 'nowrap', textOverflow: 'ellipsis' }}>
                        {group.label} <span style={{ color: THEME_TOKENS.colors.textSecondary, fontWeight: 400 }}>({group.count})</span>
          </button>)}
          {treemapNodes.map((node) => {
            const livePrice = node.price
            const change = changeFor(node.symbol)
            const hasChange = typeof change === 'number' && Number.isFinite(change)
            const baseColor = hasChange ? getHighchartsHeatmapColor(change) : { bg: '#2a2e39', text: '#d1d4dc' }
            const { bg, text } = isLight && (!hasChange || change === 0) ? { bg: '#e5dfd4', text: '#292524' } : baseColor
            const isHovered = hoveredNode?.symbol === node.symbol
            const minDimension = Math.min(node.width, node.height)
            const imgSize = Math.min(48, Math.max(16, Math.floor(minDimension * 0.38)))
            const fontSize = Math.max(9, Math.min(14, Math.floor(minDimension / 7)))
            const priceFormatted = formatPrice(livePrice, node.category)
            const changeFormatted = !hasChange ? 'N/A' :
              change > 0
                ? `+${change.toFixed(2)}%`
                : `${change.toFixed(2)}%`

            return (
              <div
                key={node.symbol}
                  onClick={() => handleSelectSymbol(node.symbol)}
                  role="button"
                  tabIndex={0}
                  aria-label={`${node.symbol}, ${changeFormatted} over 24 hours, price ${priceFormatted}`}
                  onKeyDown={(event) => { if (event.key === 'Enter' || event.key === ' ') { event.preventDefault(); handleSelectSymbol(node.symbol) } }}
                onMouseEnter={() => setHoveredNode(node)}
                onMouseLeave={() => setHoveredNode(null)}
                style={{
                  position: 'absolute',
                  left: node.x,
                  top: node.y,
                  width: node.width,
                  height: node.height,
                  backgroundColor: bg,
                  border: `1px solid ${THEME_TOKENS.colors.bgApp}`,
                  boxSizing: 'border-box',
                  cursor: 'pointer',
                  display: 'flex',
                  flexDirection: 'column',
                  alignItems: 'center',
                  justifyContent: 'center',
                  padding: minDimension < 40 ? 1 : 4,
                  overflow: 'hidden',
                  zIndex: isHovered ? 5 : 1,
                  boxShadow: isHovered ? (isLight ? '0 0 12px rgba(28, 25, 23, 0.25)' : '0 0 12px rgba(255, 255, 255, 0.4)') : 'none',
                  filter: isHovered ? 'brightness(1.15)' : 'none',
                  transition: 'filter 0.12s ease'
                }}
              >
                {/* Highcharts style circular icon + symbol + price + change% */}
                {minDimension >= 52 ? (
                  <div
                    style={{
                      width: '100%',
                      height: '100%',
                      display: 'flex',
                      flexDirection: 'column',
                      justifyContent: 'center',
                      alignItems: 'center',
                      overflow: 'hidden',
                      padding: 2,
                      boxSizing: 'border-box'
                    }}
                  >
                    <div
                      style={{
                        borderRadius: '50%',
                        overflow: 'hidden',
                        display: 'flex',
                        alignItems: 'center',
                        justifyContent: 'center',
                        boxShadow: '0 2px 4px rgba(0,0,0,0.3)',
                        marginBottom: 3
                      }}
                    >
                      <SymbolLogo symbol={node.symbol} size={imgSize} />
                    </div>
                    <div
                      style={{
                        fontWeight: 700,
                        fontSize,
                        color: text,
                        whiteSpace: 'nowrap',
                        overflow: 'hidden',
                        textOverflow: 'ellipsis',
                        maxWidth: '100%',
                        textAlign: 'center',
                        lineHeight: 1.2
                      }}
                    >
                      {node.symbol}
                    </div>
                    <div
                      style={{
                        fontSize: Math.max(8, Math.floor(fontSize * 0.88)),
                        color: text,
                        opacity: 0.95,
                        textAlign: 'center',
                        lineHeight: 1.2
                      }}
                    >
                      {priceFormatted}
                    </div>
                    <div
                      style={{
                        fontSize: Math.max(8, Math.floor(fontSize * 0.88)),
                        fontWeight: 700,
                        color: text,
                        textAlign: 'center',
                        lineHeight: 1.2
                      }}
                    >
                      {changeFormatted}
                    </div>
                  </div>
                ) : minDimension >= 36 ? (
                  <div
                    style={{
                      width: '100%',
                      height: '100%',
                      display: 'flex',
                      flexDirection: 'column',
                      justifyContent: 'center',
                      alignItems: 'center',
                      overflow: 'hidden',
                      padding: 1
                    }}
                  >
                    <div
                      style={{
                        borderRadius: '50%',
                        overflow: 'hidden',
                        display: 'flex',
                        alignItems: 'center',
                        justifyContent: 'center',
                        marginBottom: 1
                      }}
                    >
                      <SymbolLogo symbol={node.symbol} size={Math.min(20, minDimension - 14)} />
                    </div>
                    <div
                      style={{
                        fontWeight: 700,
                        fontSize: 10,
                        color: text,
                        textAlign: 'center',
                        lineHeight: 1.1
                      }}
                    >
                      {node.symbol}
                    </div>
                    <div
                      style={{
                        fontSize: 9,
                        fontWeight: 600,
                        color: text,
                        textAlign: 'center',
                        lineHeight: 1.1
                      }}
                    >
                      {changeFormatted}
                    </div>
                  </div>
                ) : minDimension >= 20 ? (
                  <div
                    style={{
                      overflow: 'hidden',
                      width: '100%',
                      textAlign: 'center',
                      color: text,
                      fontSize: 9,
                      fontWeight: 700,
                      whiteSpace: 'nowrap',
                      textOverflow: 'ellipsis'
                    }}
                  >
                    {node.symbol}
                  </div>
                ) : null}
              </div>
            )
          })}
        </div>

        {/* 4. Floating Zoom Controls */}
        <div
          style={{
            position: 'absolute',
            right: 16,
            bottom: 24,
            display: 'flex',
            flexDirection: 'column',
            backgroundColor: isLight ? 'rgba(253, 252, 250, 0.94)' : 'rgba(26, 30, 42, 0.92)',
            backdropFilter: 'blur(8px)',
            border: `1px solid ${THEME_TOKENS.colors.borderMedium}`,
            borderRadius: 6,
            overflow: 'hidden',
            boxShadow: isLight ? '0 4px 16px rgba(28, 25, 23, 0.14)' : '0 4px 16px rgba(0, 0, 0, 0.45)',
            zIndex: 20
          }}
        >
          <button
            type="button"
            title="Zoom In"
            onClick={handleZoomIn}
            style={{
              backgroundColor: 'transparent',
              border: 'none',
              borderBottom: `1px solid ${THEME_TOKENS.colors.borderSubtle}`,
              color: THEME_TOKENS.colors.textPrimary,
              padding: '8px 10px',
              cursor: 'pointer',
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'center'
            }}
          >
            <Plus size={16} />
          </button>
          <button
            type="button"
            title="Zoom Out"
            onClick={handleZoomOut}
            style={{
              backgroundColor: 'transparent',
              border: 'none',
              borderBottom: `1px solid ${THEME_TOKENS.colors.borderSubtle}`,
              color: THEME_TOKENS.colors.textPrimary,
              padding: '8px 10px',
              cursor: 'pointer',
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'center'
            }}
          >
            <Minus size={16} />
          </button>
          <button
            type="button"
            title="Reset View"
            onClick={handleResetZoom}
            style={{
              backgroundColor: 'transparent',
              border: 'none',
              color: THEME_TOKENS.colors.textPrimary,
              padding: '8px 10px',
              cursor: 'pointer',
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'center'
            }}
          >
            <Maximize2 size={15} />
          </button>
        </div>

        {/* 5. Bottom-Left Terminal Indicator */}
        <div
          style={{
            position: 'absolute',
            left: 14,
            bottom: 12,
            display: 'flex',
            alignItems: 'center',
            gap: 6,
            color: isLight ? 'rgba(28, 25, 23, 0.45)' : 'rgba(255, 255, 255, 0.4)',
            fontSize: 11,
            fontWeight: 700,
            letterSpacing: '0.8px',
            pointerEvents: 'none',
            zIndex: 20
          }}
        >
          <div
            style={{
              width: 18,
              height: 18,
              borderRadius: 3,
              backgroundColor: isLight ? 'rgba(28, 25, 23, 0.1)' : 'rgba(255, 255, 255, 0.15)',
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'center',
              fontSize: 10,
              fontWeight: 800,
              color: isLight ? THEME_TOKENS.colors.textBright : '#ffffff'
            }}
          >
            HC
          </div>
           <span>PIA MARKET DATA</span>
        </div>
      </div>

      {/* 6. Rich Highcharts Style Tooltip */}
      {hoveredNode && (
        <div
          style={{
            position: 'fixed',
            left: Math.min(mousePos.x + 16, window.innerWidth - 260),
            top: Math.min(mousePos.y + 16, window.innerHeight - 200),
            backgroundColor: isLight ? 'rgba(253, 252, 250, 0.97)' : 'rgba(20, 24, 35, 0.96)',
            backdropFilter: 'blur(10px)',
            border: `1px solid ${THEME_TOKENS.colors.borderMedium}`,
            borderRadius: 6,
            padding: '10px 14px',
            boxShadow: THEME_TOKENS.colors.modalShadow,
            zIndex: 9999,
            pointerEvents: 'none',
            width: 230
          }}
        >
          <div style={{ display: 'flex', alignItems: 'center', gap: 10, marginBottom: 8 }}>
            <div
              style={{
                borderRadius: '50%',
                overflow: 'hidden',
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'center'
              }}
            >
              <SymbolLogo symbol={hoveredNode.symbol} size={28} />
            </div>
            <div>
              <div style={{ fontWeight: 700, fontSize: 13, color: THEME_TOKENS.colors.textBright }}>
                {hoveredNode.symbol}
              </div>
              <div
                style={{
                  fontSize: 11,
                  color: THEME_TOKENS.colors.textSecondary,
                  maxWidth: 160,
                  overflow: 'hidden',
                  textOverflow: 'ellipsis',
                  whiteSpace: 'nowrap'
                }}
              >
                {hoveredNode.name}
              </div>
            </div>
          </div>

          <div style={{ display: 'flex', flexDirection: 'column', gap: 4, fontSize: 11 }}>
            {(() => {
               const last = Number(ticks[hoveredNode.symbol]?.last)
               const hPrice = Number.isFinite(last) && last > 0 ? last : livePrices[hoveredNode.symbol]?.price ?? snapshot[hoveredNode.symbol]?.price ?? hoveredNode.price
               const hChange = changeFor(hoveredNode.symbol)
              return (
                <>
                  {hPrice !== undefined && (
                    <div style={{ display: 'flex', justifyContent: 'space-between' }}>
                      <span style={{ color: THEME_TOKENS.colors.textSecondary }}>Price:</span>
                      <span style={{ fontWeight: 600, color: THEME_TOKENS.colors.textBright }}>
                        {formatPrice(hPrice, hoveredNode.category)}
                      </span>
                    </div>
                  )}
                  <div style={{ display: 'flex', justifyContent: 'space-between' }}>
                    <span style={{ color: THEME_TOKENS.colors.textSecondary }}>Change:</span>
                    <span
                      style={{
                        fontWeight: 600,
                        color: hChange == null ? THEME_TOKENS.colors.textSecondary : hChange >= 0 ? THEME_TOKENS.colors.bullish : THEME_TOKENS.colors.bearish
                      }}
                    >
                      {hChange == null ? 'N/A' : `${hChange > 0 ? '+' : ''}${hChange.toFixed(2)}%`}
                    </span>
                  </div>
                </>
              )
            })()}
            {hoveredNode.marketCap !== undefined && (
              <div style={{ display: 'flex', justifyContent: 'space-between' }}>
                <span style={{ color: THEME_TOKENS.colors.textSecondary }}>Market Cap:</span>
                <span style={{ color: THEME_TOKENS.colors.textPrimary }}>
                  {formatLargeNumber(hoveredNode.marketCap)}
                </span>
              </div>
            )}
            {hoveredNode.volume24h !== undefined && (
              <div style={{ display: 'flex', justifyContent: 'space-between' }}>
                <span style={{ color: THEME_TOKENS.colors.textSecondary }}>Volume 24h:</span>
                <span style={{ color: THEME_TOKENS.colors.textPrimary }}>
                  {formatLargeNumber(hoveredNode.volume24h)}
                </span>
              </div>
            )}
            <div
              style={{
                marginTop: 6,
                paddingTop: 6,
                borderTop: `1px solid ${THEME_TOKENS.colors.borderSubtle}`,
                color: THEME_TOKENS.colors.accent,
                fontSize: 10,
                textAlign: 'center',
                fontWeight: 600
              }}
            >
              Click to open live chart
            </div>
          </div>
        </div>
      )}
    </div>
  )
}
