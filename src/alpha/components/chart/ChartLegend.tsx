import React from 'react'
import { useMarketStore } from '../../stores/useMarketStore'
import { useChartStore } from '../../stores/useChartStore'
import { useWorkspaceStore } from '../../stores/useWorkspaceStore'
import { candleEngine } from '../../services/candle-engine'
import { getCachedKronosRollout, retryKronos, useKronosStore } from '../../services/kronos-client'
import { THEME_TOKENS } from '../../theme/tokens'
import { getSymbolPrecision } from '@shared/market-utils'
import { SymbolLogo } from '../common/SymbolLogo'

export const ChartLegend: React.FC = () => {
  const symbol = useMarketStore((state) => state.symbol)
  const timeframe = useMarketStore((state) => state.timeframe)
  const theme = useWorkspaceStore((state) => state.theme)
  const selectedBar = useMarketStore((state) => state.selectedBar)
  const latestBar = useMarketStore((state) => state.latestBar)
  const isKronosActive = useChartStore((state) =>
    state.activeIndicators.some((ind) => ind.name === 'KRONOS')
  )
  const livePrice = useMarketStore((state) =>
    state.symbol ? state.prices[state.symbol]?.price : undefined
  )
  const symInfo = useMarketStore((state) =>
    state.symbol ? state.symbols.find((item) => item.symbol === state.symbol) : undefined
  )

  const precision = getSymbolPrecision(symbol ?? '', symInfo?.category, livePrice)

  const formatPrice = (val?: number): string => {
    if (val === undefined || isNaN(val)) return '--'
    return val.toLocaleString(undefined, {
      minimumFractionDigits: precision.pricePrecision,
      maximumFractionDigits: precision.pricePrecision
    })
  }

  const formatVol = (val?: number): string => {
    if (val === undefined || isNaN(val)) return '--'
    if (val >= 1e9) return (val / 1e9).toFixed(2) + 'B'
    if (val >= 1e6) return (val / 1e6).toFixed(2) + 'M'
    if (val >= 1e3) return (val / 1e3).toFixed(2) + 'K'
    return val.toFixed(2)
  }

  const formatUtcOrigin = (ts: number): string =>
    ts > 0 ? `${new Date(ts).toISOString().slice(0, 16).replace('T', ' ')} UTC` : '--'

  const displayBar = selectedBar ?? latestBar
  const open = displayBar?.open
  const high = displayBar?.high
  const low = displayBar?.low
  const close = displayBar?.close ?? livePrice
  const volume = displayBar?.volume

  const change = open !== undefined && close !== undefined ? close - open : 0
  const changePercent =
    open !== undefined && open > 0 && close !== undefined ? (change / open) * 100 : 0
  const isUp = change >= 0
  const kronos = useKronosStore()
  const sameChart = Boolean(symbol && kronos.identity?.symbol === symbol && kronos.identity?.timeframe === timeframe)
  const kronosTail = isKronosActive && sameChart && symbol
    ? getCachedKronosRollout({ symbol, timeframe }, candleEngine.getActiveBars(), 12).at(-1)
    : undefined
  const kronosMessage = kronos.status === 'downloading'
    ? `Downloading local model${kronos.totalBytes ? ` ${Math.floor((kronos.downloadedBytes ?? 0) / kronos.totalBytes * 100)}%` : '…'}`
    : kronos.status === 'loading' ? 'Loading local CPU model…'
    : kronos.status === 'computing' ? 'Computing local CPU forecast…'
    : kronos.status === 'error' ? kronos.error
    : 'Waiting for chart history (12 closed candles minimum)'
  const activeStatusNote = kronos.status === 'computing' || kronos.status === 'loading'
    ? 'Updating forecast for new closed candle… (showing prior origin)'
    : kronos.status === 'error'
    ? `Replacement failed (${kronos.error}); showing prior origin`
    : ''

  return (
    <div
      style={{
        position: 'absolute',
        top: 8,
        left: 10,
        right: 70,
        minWidth: 0,
        maxHeight: 'calc(100% - 16px)',
        overflowY: 'auto',
        zIndex: 10,
        pointerEvents: 'none',
        display: 'flex',
        flexDirection: 'column',
        gap: 3,
        fontSize: 11,
        fontFamily: THEME_TOKENS.typography?.fontSans || 'sans-serif',
        userSelect: 'none'
      }}
    >
      {/* 1. Main Symbol Info & OHLC Status Bar with Frosted Capsule */}
      {typeof displayBar?.providerSource === 'string' && displayBar.providerSource.startsWith('tradingview:') && <span style={{ color: THEME_TOKENS.colors.gold }}>TradingView · {displayBar.providerSource.slice('tradingview:'.length)} · reference history (not PIA live)</span>}
      <div
        style={{
          display: 'inline-flex',
          alignItems: 'center',
          flexWrap: 'wrap',
          gap: 8,
          lineHeight: '20px',
          whiteSpace: 'nowrap',
          backgroundColor: theme === 'dark' ? 'rgba(11, 14, 20, 0.72)' : 'rgba(253, 252, 250, 0.88)',
          backdropFilter: 'blur(10px)',
          WebkitBackdropFilter: 'blur(10px)',
          border: `1px solid ${THEME_TOKENS.colors.borderSubtle}`,
          boxShadow: theme === 'dark' ? '0 4px 12px rgba(0, 0, 0, 0.35)' : '0 4px 12px rgba(28, 25, 23, 0.08)',
          borderRadius: 6,
          padding: '2px 8px',
          alignSelf: 'flex-start',
          pointerEvents: 'auto',
          maxWidth: '100%',
          boxSizing: 'border-box'
        }}
      >
        {/* Symbol & Timeframe & Exchange badge */}
        <div style={{ display: 'flex', alignItems: 'center', gap: 5 }}>
          <SymbolLogo symbol={symbol} size={16} />
          <span style={{ fontWeight: 700, color: THEME_TOKENS.colors.textBright, fontSize: 13, letterSpacing: '0.02em' }}>
            {symbol}
          </span>
          <span style={{ color: THEME_TOKENS.colors.textMuted }}>•</span>
          <span
            style={{
              color: THEME_TOKENS.colors.textSecondary,
              fontSize: 11,
              fontWeight: 600
            }}
          >
            {timeframe.toUpperCase()}
          </span>
          <span style={{ color: THEME_TOKENS.colors.textMuted }}>•</span>
          <span
            style={{
              fontSize: 9,
              color: THEME_TOKENS.colors.gold,
              backgroundColor: THEME_TOKENS.colors.goldBg,
              border: '1px solid rgba(245, 158, 11, 0.22)',
              borderRadius: 3,
              padding: '0 4px',
              textTransform: 'uppercase',
              fontWeight: 700,
              letterSpacing: '0.04em'
            }}
          >
            {symInfo?.category || 'FOREX'}
          </span>
        </div>

        {/* OHLC and Net Change */}
        {close !== undefined && (
          <div
            style={{
              display: 'flex',
              alignItems: 'center',
              gap: 7,
              flexWrap: 'wrap',
              color: THEME_TOKENS.colors.textSecondary,
              fontFamily: THEME_TOKENS.typography?.fontMono,
              fontVariantNumeric: 'tabular-nums'
            }}
          >
            {open !== undefined && (
              <span>
                O <span style={{ color: isUp ? THEME_TOKENS.colors.bullish : THEME_TOKENS.colors.bearish, fontWeight: 500 }}>{formatPrice(open)}</span>
              </span>
            )}
            {high !== undefined && (
              <span>
                H <span style={{ color: isUp ? THEME_TOKENS.colors.bullish : THEME_TOKENS.colors.bearish, fontWeight: 500 }}>{formatPrice(high)}</span>
              </span>
            )}
            {low !== undefined && (
              <span>
                L <span style={{ color: isUp ? THEME_TOKENS.colors.bullish : THEME_TOKENS.colors.bearish, fontWeight: 500 }}>{formatPrice(low)}</span>
              </span>
            )}
            <span>
              C{' '}
              <span
                style={{
                  color: isUp ? THEME_TOKENS.colors.bullish : THEME_TOKENS.colors.bearish,
                  fontWeight: 600
                }}
              >
                {formatPrice(close)}
              </span>
            </span>
            {open !== undefined && (
              <span
                style={{
                  color: isUp ? THEME_TOKENS.colors.bullish : THEME_TOKENS.colors.bearish,
                  fontWeight: 600
                }}
              >
                {isUp ? '+' : ''}
                {formatPrice(change)} ({isUp ? '+' : ''}
                {changePercent.toFixed(2)}%)
              </span>
            )}
            {volume !== undefined && (
              <span style={{ marginLeft: 2 }}>
                Vol{' '}
                <span style={{ color: THEME_TOKENS.colors.textPrimary }}>{formatVol(volume)}</span>
              </span>
            )}
          </div>
        )}
      </div>

      {isKronosActive && (
        <>
        <details
          style={{
            alignSelf: 'flex-start',
            pointerEvents: 'auto',
            maxWidth: '100%',
            boxSizing: 'border-box',
            overflowWrap: 'anywhere',
            lineHeight: '18px',
            backgroundColor: theme === 'dark' ? 'rgba(11, 14, 20, 0.72)' : 'rgba(253, 252, 250, 0.88)',
            backdropFilter: 'blur(10px)',
            WebkitBackdropFilter: 'blur(10px)',
            border: '1px solid rgba(234, 88, 12, 0.35)',
            borderRadius: 6,
            padding: '2px 8px',
            fontFamily: THEME_TOKENS.typography?.fontMono,
            fontVariantNumeric: 'tabular-nums'
          }}
        >
          <summary style={{ cursor: 'pointer', color: THEME_TOKENS.colors.textPrimary }}>
            <span aria-hidden="true" style={{ display: 'inline-block', width: 6, height: 6, marginRight: 5, borderRadius: '50%', backgroundColor: '#ea580c' }} />
            <strong>Kronos</strong> · +12 bars
            {kronosTail && <> · Median <strong>{formatPrice(kronosTail.q50)}</strong></>}
            <span style={{ marginLeft: 8, color: THEME_TOKENS.colors.textMuted }}>Detail</span>
          </summary>
          {kronosTail && (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 3, padding: '4px 0', color: THEME_TOKENS.colors.textSecondary }}>
              <span>Local CPU · 6 sampled rollouts</span>
              <span
                style={{ color: THEME_TOKENS.colors.textSecondary }}
                title="Median close trajectory across 6 sampled rollouts; neither median line nor scenario candles is observed future OHLC."
              >
                Median line (q50) <strong style={{ color: THEME_TOKENS.colors.textPrimary }}>{formatPrice(kronosTail.q50)}</strong>
              </span>
              <span
                style={{ color: THEME_TOKENS.colors.textSecondary }}
                title="One complete sampled trajectory nearest the ensemble median; neither scenario candles nor median line is observed future OHLC."
              >
                Scenario candles <strong style={{ color: THEME_TOKENS.colors.textPrimary }}>{formatPrice(kronosTail.close)}</strong>
              </span>
              <span
                style={{ color: THEME_TOKENS.colors.textSecondary }}
                title="Pooled raw ensemble envelope across 6 sampled trajectories (closes and decoded high/low bounds), not a calibrated 80% probability interval."
              >
                Ensemble range (q10–q90) [{formatPrice(kronosTail.q10)} – {formatPrice(kronosTail.q90)}]
              </span>
              <span style={{ color: THEME_TOKENS.colors.textSecondary }}>
                {kronos.contextBars} closed bars • Origin {formatUtcOrigin(kronos.originTimestamp)}
                {kronos.quality.gapCount > 0 ? ` • ${kronos.quality.gapCount} ${kronos.quality.gapCount === 1 ? 'gap' : 'gaps'} (nominal steps)` : ''}
                {kronos.quality.missingVolumeCount > 0 ? ` • ${kronos.quality.missingVolumeCount} missing-vol` : ''}
              </span>
            </div>
          )}
        </details>
        {(kronosTail ? activeStatusNote : kronosMessage) && (
          <div role="status" style={{ color: THEME_TOKENS.colors.textSecondary, overflowWrap: 'anywhere', pointerEvents: 'auto' }}>
            {kronosTail ? activeStatusNote : kronosMessage}
            {kronos.status === 'error' && <button type="button" onClick={retryKronos}>Retry Kronos</button>}
          </div>
        )}
        </>
      )}
    </div>
  )
}
