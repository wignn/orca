/**
 * PIA Terminal - Design Tokens & TradingView Theming System
 * Canonical TradingView dark/light styling and exact dimension metrics.
 */

import type { DeepPartial, Styles } from 'klinecharts'

export const THEME_COLORS_DARK = {
  bgApp: '#0b0e14',
  bgSurface: '#11151f',
  bgSurfaceHover: '#181e2b',
  bgActive: '#1e2638',
  borderSubtle: 'rgba(255, 255, 255, 0.07)',
  borderMedium: 'rgba(255, 255, 255, 0.12)',
  borderFocus: '#3b82f6',
  textPrimary: '#d8dce6',
  textSecondary: '#838896',
  textMuted: '#525766',
  textBright: '#f4f6fc',
  bullish: '#10b981',
  bullishBg: 'rgba(16, 185, 129, 0.12)',
  bearish: '#f43f5e',
  bearishBg: 'rgba(244, 63, 94, 0.12)',
  accent: '#3b82f6',
  accentHover: '#2563eb',
  gold: '#f59e0b',
  goldBg: 'rgba(245, 158, 11, 0.12)'
} as const

export const THEME_COLORS_LIGHT = {
  bgApp: '#f4f1ea',
  bgSurface: '#fdfcfa',
  bgSurfaceHover: '#efeae0',
  bgActive: '#e5ddd0',
  borderSubtle: '#e2dcd1',
  borderMedium: '#cdc5b8',
  borderFocus: '#1d5fa8',
  textPrimary: '#1c1917',
  textSecondary: '#524d47',
  textMuted: '#6e675f',
  textBright: '#0c0a09',
  bullish: '#0e754f',
  bullishBg: 'rgba(14, 117, 79, 0.11)',
  bearish: '#bf2633',
  bearishBg: 'rgba(191, 38, 51, 0.11)',
  accent: '#1d5fa8',
  accentHover: '#174c88',
  gold: '#9e4708',
  goldBg: 'rgba(158, 71, 8, 0.11)'
} as const

export const THEME_TOKENS = {
  colors: {
    bgApp: 'var(--bg-app)',
    bgSurface: 'var(--bg-surface)',
    bgSurfaceHover: 'var(--bg-surface-hover)',
    bgActive: 'var(--bg-active)',
    borderSubtle: 'var(--border-subtle)',
    borderMedium: 'var(--border-medium)',
    borderFocus: 'var(--border-focus)',

    textPrimary: 'var(--text-primary)',
    textSecondary: 'var(--text-secondary)',
    textMuted: 'var(--text-muted)',
    textBright: 'var(--text-bright)',

    bullish: 'var(--bullish)',
    bullishBg: 'var(--bullish-bg)',
    bearish: 'var(--bearish)',
    bearishBg: 'var(--bearish-bg)',

    accent: 'var(--accent)',
    accentHover: 'var(--accent-hover)',
    gold: 'var(--gold, #f59e0b)',
    goldBg: 'var(--gold-bg, rgba(245, 158, 11, 0.12))',

    impactHigh: 'var(--bearish)',
    impactMedium: '#f59e0b',
    impactLow: '#10b981',
    impactNone: 'var(--text-muted)',

    modalBackdrop: 'var(--modal-backdrop)',
    modalShadow: 'var(--modal-shadow)'
  },
  dimensions: {
    tabBarHeight: '34px',
    topToolbarHeight: '38px',
    leftToolbarWidth: '44px',
    rightPanelWidth: '320px',
    rightRailWidth: '42px',
    bottomStatusHeight: '26px'
  },
  typography: {
    fontSans: "-apple-system, BlinkMacSystemFont, 'SF Pro Display', 'Inter', 'Segoe UI', system-ui, sans-serif",
    fontMono: "'SF Mono', 'JetBrains Mono', 'Fira Code', 'Consolas', monospace"
  }
} as const

/**
 * Returns concrete KLineChart Styles configuration mapped to dark or light themes.
 * Canvas 2D contexts cannot parse CSS variables, requiring direct hex/rgba definitions.
 */
export function getChartThemeStyles(theme: 'dark' | 'light'): DeepPartial<Styles> {
  const isDark = theme === 'dark'
  const gridColor = isDark ? 'rgba(255, 255, 255, 0.035)' : 'rgba(28, 25, 23, 0.06)'
  const axisColor = isDark ? 'rgba(255, 255, 255, 0.08)' : '#cdc5b8'
  const textMuted = isDark ? '#838896' : '#524d47'
  const bullish = isDark ? '#10b981' : '#0e754f'
  const bearish = isDark ? '#f43f5e' : '#bf2633'
  const areaLine = isDark ? '#3b82f6' : '#1d5fa8'
  const labelBg = isDark ? '#363a45' : '#292524'
  const labelFg = isDark ? '#ffffff' : '#fdfcfa'

  return {
    grid: {
      show: true,
      horizontal: {
        show: true,
        size: 1,
        color: gridColor,
        style: 'dashed',
        dashedValue: [2, 3]
      },
      vertical: {
        show: true,
        size: 1,
        color: gridColor,
        style: 'dashed',
        dashedValue: [2, 3]
      }
    },
    candle: {
      bar: {
        upColor: bullish,
        downColor: bearish,
        noChangeColor: textMuted,
        upBorderColor: bullish,
        downBorderColor: bearish,
        noChangeBorderColor: textMuted,
        upWickColor: bullish,
        downWickColor: bearish,
        noChangeWickColor: textMuted
      },
      area: {
        lineSize: 2,
        lineColor: areaLine,
        value: 'close',
        smooth: true,
        backgroundColor: [
          { offset: 0, color: isDark ? 'rgba(59, 130, 246, 0.22)' : 'rgba(29, 95, 168, 0.18)' },
          { offset: 1, color: isDark ? 'rgba(59, 130, 246, 0.0)' : 'rgba(29, 95, 168, 0.0)' }
        ]
      },
      priceMark: {
        high: {
          show: true,
          color: textMuted
        },
        low: {
          show: true,
          color: textMuted
        },
        last: {
          show: true,
          upColor: bullish,
          downColor: bearish,
          noChangeColor: textMuted,
          line: {
            show: true,
            style: 'dashed',
            dashedValue: [4, 4],
            size: 1
          },
          text: {
            show: true,
            color: labelFg,
            size: 11,
            family: "-apple-system, BlinkMacSystemFont, 'SF Pro Display', 'Inter', sans-serif"
          }
        }
      },
      tooltip: {
        showRule: 'none',
        showType: 'standard',
        offsetTop: 34,
        offsetLeft: 10
      }
    },
    indicator: {
      tooltip: {
        showRule: 'always',
        showType: 'standard',
        offsetTop: 34,
        offsetLeft: 10
      }
    },
    xAxis: {
      show: true,
      size: 'auto',
      axisLine: {
        show: true,
        color: axisColor,
        size: 1
      },
      tickLine: {
        show: true,
        size: 1,
        length: 3,
        color: axisColor
      },
      tickText: {
        show: true,
        color: textMuted,
        family: "-apple-system, BlinkMacSystemFont, 'Trebuchet MS', Roboto, sans-serif",
        size: 11
      }
    },
    yAxis: {
      show: true,
      size: 'auto',
      axisLine: {
        show: true,
        color: axisColor,
        size: 1
      },
      tickLine: {
        show: true,
        size: 1,
        length: 3,
        color: axisColor
      },
      tickText: {
        show: true,
        color: textMuted,
        family: "-apple-system, BlinkMacSystemFont, 'Trebuchet MS', Roboto, sans-serif",
        size: 11
      }
    },
    crosshair: {
      show: true,
      horizontal: {
        show: true,
        line: {
          show: true,
          style: 'dashed',
          dashedValue: [3, 3],
          size: 1,
          color: isDark ? '#787b86' : '#787b86'
        },
        text: {
          show: true,
          color: labelFg,
          size: 11,
          family: "-apple-system, BlinkMacSystemFont, 'Trebuchet MS', Roboto, sans-serif",
          backgroundColor: labelBg,
          borderColor: labelBg,
          borderRadius: 2,
          paddingLeft: 4,
          paddingRight: 4,
          paddingTop: 2,
          paddingBottom: 2
        }
      },
      vertical: {
        show: true,
        line: {
          show: true,
          style: 'dashed',
          dashedValue: [3, 3],
          size: 1,
          color: isDark ? '#787b86' : '#787b86'
        },
        text: {
          show: true,
          color: labelFg,
          size: 11,
          family: "-apple-system, BlinkMacSystemFont, 'Trebuchet MS', Roboto, sans-serif",
          backgroundColor: labelBg,
          borderColor: labelBg,
          borderRadius: 2,
          paddingLeft: 4,
          paddingRight: 4,
          paddingTop: 2,
          paddingBottom: 2
        }
      }
    }
  }
}
