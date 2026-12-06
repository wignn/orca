import React, { useEffect, useId, useMemo, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { selectSymbol } from '../lib/data';
import { setState, useStore } from '../lib/store';
import { dailyChange, useDailyChanges } from '../lib/daily-change';
import { px, sg } from '../lib/format';
import { useWatchlistStore } from '../alpha/stores/useWatchlistStore';
import { SymbolLogo } from '../alpha/components/common/SymbolLogo';
import {
  computeSquarifiedTreemap,
  type HeatmapItem,
  type TreemapNode
} from '../alpha/utils/spiral-treemap';
import {
  ALL_HEATMAP_PRESETS,
  CRYPTO_HEATMAP_DATASET,
  FOREX_METALS_DATASET,
  IDX_STOCKS_DATASET,
  INDICES_DATASET,
  US_STOCKS_DATASET
} from '../alpha/utils/heatmap-data';
import { getUniverseSessionStatus } from '../alpha/utils/market-session';
import { useTheme } from '../lib/theme';
import './global-market-heatmap.css';

const UNIVERSE_STORAGE_KEY = 'orca_market_map_universe';

/** TradingView-authentic color scaling: rich green for bullish, crimson for bearish, slate/stone for neutral */
export function getTradingViewHeatmapColor(
  changePercent: number | null | undefined,
  theme: 'dark' | 'light' = 'dark'
): {
  bg: string;
  text: string;
  border: string;
} {
  if (theme === 'light') {
    if (changePercent == null || !Number.isFinite(changePercent)) {
      return { bg: '#e5dfd4', text: '#292524', border: '#f4f1ea' };
    }
    if (changePercent >= 4.0) return { bg: '#0b6e4b', text: '#ffffff', border: '#f4f1ea' };
    if (changePercent >= 2.0) return { bg: '#0f7a53', text: '#ffffff', border: '#f4f1ea' };
    if (changePercent >= 1.0) return { bg: '#168a62', text: '#ffffff', border: '#f4f1ea' };
    if (changePercent >= 0.3) return { bg: '#6ec4a3', text: '#0d261c', border: '#f4f1ea' };
    if (changePercent > 0.05) return { bg: '#cbeadd', text: '#143829', border: '#f4f1ea' };
    if (changePercent >= -0.05) return { bg: '#e5dfd4', text: '#292524', border: '#f4f1ea' };
    if (changePercent > -0.3) return { bg: '#f4d3d6', text: '#4a1217', border: '#f4f1ea' };
    if (changePercent > -1.0) return { bg: '#e3949c', text: '#3d0c11', border: '#f4f1ea' };
    if (changePercent > -2.0) return { bg: '#c42b38', text: '#ffffff', border: '#f4f1ea' };
    if (changePercent > -4.0) return { bg: '#b0222f', text: '#ffffff', border: '#f4f1ea' };
    return { bg: '#991b26', text: '#ffffff', border: '#f4f1ea' };
  }

  if (changePercent == null || !Number.isFinite(changePercent)) {
    return { bg: '#242731', text: '#9ba1ad', border: '#121418' };
  }
  if (changePercent >= 4.0) return { bg: '#089981', text: '#ffffff', border: '#064d40' };
  if (changePercent >= 2.0) return { bg: '#0b826b', text: '#ffffff', border: '#064d40' };
  if (changePercent >= 1.0) return { bg: '#0e6d58', text: '#f0f3fa', border: '#064d40' };
  if (changePercent >= 0.3) return { bg: '#125445', text: '#e0e3eb', border: '#064d40' };
  if (changePercent > 0.05) return { bg: '#183f36', text: '#d1d4dc', border: '#0e241f' };
  if (changePercent >= -0.05) return { bg: '#2a2e39', text: '#d1d4dc', border: '#1e222d' };
  if (changePercent > -0.3) return { bg: '#482428', text: '#d1d4dc', border: '#2a1416' };
  if (changePercent > -1.0) return { bg: '#67242a', text: '#e0e3eb', border: '#3b1216' };
  if (changePercent > -2.0) return { bg: '#8c242c', text: '#f0f3fa', border: '#4c1216' };
  if (changePercent > -4.0) return { bg: '#b22830', text: '#ffffff', border: '#601217' };
  return { bg: '#f23645', text: '#ffffff', border: '#70151a' };
}

const PRESET_MAP = new Map<string, HeatmapItem>(
  ALL_HEATMAP_PRESETS.map((item) => [item.symbol.toUpperCase(), item])
);

export function GlobalMarketHeatmap({ active = true }: { active?: boolean }) {
  if (!active) return null;
  return <GlobalMarketHeatmapBody />;
}

function GlobalMarketHeatmapBody() {
  const containerRef = useRef<HTMLDivElement>(null);
  const { resolved: theme } = useTheme();
  const [dimensions, setDimensions] = useState({ width: 380, height: 260 });
  const [universe, setUniverse] = useState<string>(() => {
    try {
      return localStorage.getItem(UNIVERSE_STORAGE_KEY) || 'us_tech';
    } catch {
      return 'us_tech';
    }
  });

  const mon = useStore((s) => s.mon);
  const ticks = useStore((s) => s.ticks);
  const selectedSymbol = useStore((s) => s.symbol);
  const catalog = useStore((s) => s.ov?.settings?.symbolInfo);
  const watchlists = useWatchlistStore((state) => state.watchlists);

  const handleUniverseChange = (next: string) => {
    setUniverse(next);
    try {
      localStorage.setItem(UNIVERSE_STORAGE_KEY, next);
    } catch {
      // Ignore in restricted environments
    }
  };

  // Measure container size dynamically
  useEffect(() => {
    const el = containerRef.current;
    if (!el) return;

    const updateSize = () => {
      const rect = el.getBoundingClientRect();
      if (rect.width > 0 && rect.height > 0) {
        const width = Math.floor(rect.width);
        const height = Math.floor(rect.height);
        setDimensions((previous) => previous.width === width && previous.height === height ? previous : { width, height });
      }
    };

    updateSize();
    const observer = new ResizeObserver(updateSize);
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  // Assemble the universe items based on selection
  // Assemble the universe items based on selection and sort strictly by market capitalization descending
  const rawItems = useMemo((): HeatmapItem[] => {
    let items: HeatmapItem[] = US_STOCKS_DATASET;
    if (universe === 'us_tech') {
      items = US_STOCKS_DATASET;
    } else if (universe === 'crypto') {
      items = CRYPTO_HEATMAP_DATASET;
    } else if (universe === 'forex') {
      items = FOREX_METALS_DATASET;
    } else if (universe === 'indices') {
      items = INDICES_DATASET;
    } else if (universe === 'idx') {
      items = IDX_STOCKS_DATASET;
    } else if (universe === 'feed') {
      const feedRows = (mon?.rows || mon?.crossAssetRows || []) as any[];
      items = feedRows.filter((r) => r.last != null && Number(r.last) > 0).map((r) => ({
        symbol: r.symbol,
        name: r.name || catalog?.[r.symbol]?.name || r.symbol,
        category: catalog?.[r.symbol]?.category || 'crypto',
        price: Number(r.last),
        value: Number(r.turnover24h) > 0 ? Number(r.turnover24h) / 1e6 : 10,
        change24hPercent: r.pct24h != null ? Number(r.pct24h) : undefined
      }));
    } else if (universe.startsWith('wl:')) {
      const wlId = universe.slice(3);
      const targetWl = watchlists.find((w) => w.id === wlId);
      if (targetWl && targetWl.symbols.length > 0) {
        items = targetWl.symbols.map((sym) => {
          const clean = sym.trim().toUpperCase();
          const preset = PRESET_MAP.get(clean);
          return {
            symbol: clean,
            name: preset?.name || catalog?.[clean]?.name || clean,
            category: preset?.category || catalog?.[clean]?.category || 'other',
            price: preset?.price ?? 1,
            value: preset?.value || preset?.marketCap || 10,
            marketCap: preset?.marketCap,
            change24hPercent: preset?.change24hPercent
          };
        });
      }
    }

    // Sort strictly descending by market cap / valuation
    return [...items].sort((a, b) => {
      const capA = a.marketCap ?? a.value ?? 0;
      const capB = b.marketCap ?? b.value ?? 0;
      if (capB !== capA) return capB - capA;
      return a.symbol.localeCompare(b.symbol);
    });
  }, [universe, mon, catalog, watchlists]);

  // Current market session status for active universe (TradingView standard)
  const sessionStatus = useMemo(() => getUniverseSessionStatus(universe), [universe]);

  // Subscribe visible symbols for live updates
  const visibleSymbolKey = rawItems.slice(0, 40).map((item) => item.symbol).join(',');
  const visibleSymbols = useMemo(() => visibleSymbolKey ? visibleSymbolKey.split(',') : [], [visibleSymbolKey]);
  useDailyChanges(visibleSymbols);

  useEffect(() => {
    if (typeof window === 'undefined' || !Boolean((window as any).__TAURI_INTERNALS__)) return;
    if (visibleSymbols.length > 0) {
      invoke('pia_subscribe_symbols', { symbols: visibleSymbols, scope: 'monitor_heatmap', active: false }).catch(() => {});
    }
  }, [visibleSymbols]);

  useEffect(() => {
    if (typeof window === 'undefined' || !Boolean((window as any).__TAURI_INTERNALS__)) return;
    return () => {
      invoke('pia_subscribe_symbols', { symbols: [], scope: 'monitor_heatmap', active: false }).catch(() => {});
    };
  }, []);

  const monitorRowsBySymbol = useMemo(() => new Map<string, any>(
    (mon?.rows || []).map((row: any) => [row.symbol, row])
  ), [mon]);

  // Compute live prices and changes without scanning every monitor row per tile.
  const processedItems = useMemo((): HeatmapItem[] => {
    return rawItems.map((item) => {
      const sym = item.symbol;
      const tick = ticks[sym];
      const monRow = monitorRowsBySymbol.get(sym);
      const liveLast = tick?.last != null && Number(tick.last) > 0 ? Number(tick.last) : (monRow?.last != null ? Number(monRow.last) : undefined);
      const price = liveLast ?? item.price;

      // Determine 24h change: tick -> dailyChange cache -> feed row -> preset
      let change = tick?.pct24h;
      if (change == null && price != null) {
        const computed = dailyChange(sym, price);
        if (computed != null && Number.isFinite(computed)) {
          change = computed;
        }
      }
      if (change == null && monRow?.pct24h != null) {
        change = Number(monRow.pct24h);
      }
      if (change == null && item.change24hPercent != null) {
        change = item.change24hPercent;
      }

      return {
        ...item,
        price,
        change24hPercent: change != null && Number.isFinite(change) ? change : undefined
      };
    });
  }, [rawItems, ticks, monitorRowsBySymbol]);

  // Calculate squarified treemap layout with power damping to keep smaller items legible,
  // strictly ordered descending by market capitalization
  const nodes = useMemo((): TreemapNode[] => {
    if (!rawItems.length || dimensions.width <= 0 || dimensions.height <= 0) {
      return [];
    }
    // Strictly sort descending by market capitalization prior to slicing top items
    // Limit to top 30 items
    const subset = rawItems.slice(0, 30);
    // Apply power damping to compress extreme valuation/volume disparity so tiles stay readable
    const damped = subset.map((it) => ({
      ...it,
      value: Math.round(Math.pow(Math.max(1, it.marketCap || it.value || 10), 0.62) * 10)
    }));
    return computeSquarifiedTreemap(damped, dimensions.width, dimensions.height);
  }, [rawItems, dimensions]);
  const liveItemsBySymbol = useMemo(() => new Map(processedItems.map((item) => [item.symbol, item])), [processedItems]);

  return (
    <div className="market-heatmap-panel">
      {/* IMAP Bloomberg Panel Header with Watchlist Selector and Session Status */}
      <div className="ph map-header" aria-label="Global Market Map">
        <span className="code">IMAP</span>
        <span className="map-header-title" title="Global Market Map">
          <span className="map-title-full">Global Market Map</span>
          <span className="map-title-short">Market Map</span>
        </span>
        <span
          className={`map-session-tag status-${sessionStatus.status}`}
          title={`${sessionStatus.label} · Timezone: ${sessionStatus.timeZone}`}
          aria-label={`${sessionStatus.label} · Timezone: ${sessionStatus.timeZone}`}
        >
          <span className="session-status-dot" aria-hidden="true" />
          <span className="session-status-text">{sessionStatus.shortLabel}</span>
        </span>
        <div className="ph-r map-header-controls">
          <select
            aria-label="Select heatmap watchlist"
            value={universe}
            onChange={(e) => handleUniverseChange(e.target.value)}
            className="map-select"
          >
            <optgroup label="Popular Universes">
              <option value="us_tech">US Tech & S&P</option>
              <option value="crypto">Crypto 25</option>
              <option value="forex">Forex & Metals</option>
              <option value="indices">Global Indices</option>
              <option value="idx">Indonesia IDX</option>
            </optgroup>
            <optgroup label="Terminal Feeds">
              <option value="feed">Live Monitor Feed</option>
              {watchlists.map((wl) => (
                <option key={wl.id} value={`wl:${wl.id}`}>{wl.name}</option>
              ))}
            </optgroup>
          </select>
          <button
            type="button"
            className="map-expand-btn"
            title="Open full Heatmap workspace (F3)"
            aria-label="Open full Heatmap workspace (F3)"
            onClick={() => setState({ view: 'heatmap' })}
          >
            <span className="map-expand-label">HEAT</span>
            <span aria-hidden="true">↗</span>
          </button>
        </div>
      </div>

      {/* Treemap Tiles Canvas */}
      <div className="map-treemap-container" ref={containerRef}>
        {nodes.length === 0 ? (
          <div className="map-empty-state">
            <span>No market items available for this watchlist</span>
          </div>
        ) : (
          nodes.map((node) => {
            const liveItem = liveItemsBySymbol.get(node.symbol) ?? node;
            const change = liveItem.change24hPercent;
            const hasChange = change != null && Number.isFinite(change);
            const { bg, text } = getTradingViewHeatmapColor(change, theme);
            const isSelected = selectedSymbol === node.symbol;
            const minDim = Math.min(node.width, node.height);

            // Responsive element sizing matching TradingView aesthetics
            const showLogo = minDim >= 44 && node.height >= 48;
            const logoSize = Math.min(20, Math.max(14, Math.floor(minDim * 0.22)));

            // Clean, proportional font scale (TradingView style - not oversized)
            let symbolFontSize = 10;
            let changeFontSize = 9;

            if (minDim >= 85) {
              symbolFontSize = 12.5;
              changeFontSize = 10.5;
            } else if (minDim >= 60) {
              symbolFontSize = 11;
              changeFontSize = 9.5;
            } else if (minDim >= 42) {
              symbolFontSize = 10;
              changeFontSize = 9;
            } else if (minDim >= 30) {
              symbolFontSize = 9;
              changeFontSize = 8;
            } else {
              symbolFontSize = 8;
              changeFontSize = 7.5;
            }

            // In narrow/short tiles, hide change percentage to prevent cramped truncation
            const hideChange = node.height < 28 || node.width < 32;

            // Clean display symbol: strip USDT suffix on smaller tiles so coins like SOL, BNB, ADA fit cleanly
            const displaySymbol =
              node.symbol.endsWith('USDT') && (node.width < 58 || minDim < 45)
                ? node.symbol.replace(/USDT$/, '')
                : node.symbol;

            const changeText = hasChange ? `${change > 0 ? '+' : ''}${change.toFixed(2)}%` : '—';
            const priceText = liveItem.price != null && liveItem.price > 0 ? px(liveItem.price) : '';

            return (
              <div
                key={node.symbol}
                className={`map-tile ${isSelected ? 'selected' : ''}`}
                style={{
                  left: node.x,
                  top: node.y,
                  width: node.width,
                  height: node.height,
                  backgroundColor: bg
                }}
                role="button"
                tabIndex={0}
                onClick={() => selectSymbol(node.symbol)}
                onKeyDown={(e) => {
                  if (e.key === 'Enter' || e.key === ' ') {
                    e.preventDefault();
                    selectSymbol(node.symbol);
                  }
                }}
                title={`${node.name || node.symbol} (${node.symbol})\nPrice: ${priceText || 'N/A'}\nChange: ${changeText} (vs Prior Session Close)\nMarket Cap: ${node.marketCap ? node.marketCap + (universe === 'idx' ? 'T IDR' : 'B USD') : (node.value ? node.value + 'B' : 'N/A')}`}
              >
                {/* Circular Asset Logo (TradingView style) */}
                {showLogo && (
                  <div
                    className="map-tile-logo-wrapper"
                    style={{ width: logoSize, height: logoSize }}
                  >
                    <SymbolLogo symbol={node.symbol} size={logoSize} />
                  </div>
                )}

                {/* Symbol Ticker */}
                <div
                  className="map-tile-symbol"
                  style={{ fontSize: symbolFontSize, color: text }}
                >
                  {displaySymbol}
                </div>

                {/* Percentage Change */}
                {!hideChange && (
                  <div
                    className="map-tile-change"
                    style={{ fontSize: changeFontSize, color: text, opacity: 0.85 }}
                  >
                    {changeText}
                  </div>
                )}
              </div>
            );
          })
        )}
      </div>
    </div>
  );
}

export default GlobalMarketHeatmap;
