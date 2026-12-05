import { AssetCategory } from '../shared/types'

export type MarketSessionState = 'open' | 'closed' | 'pre' | 'post' | 'break'

export interface MarketStatusResult {
  isOpen: boolean
  label: string
  shortLabel: string
  is24_7: boolean
  status: MarketSessionState
  timeZone: string
  sessionName?: string
}

export interface SessionBoundaryParams {
  timeZone: string
  sessionCloseHour: number
}

/**
 * Resolves session timezone and daily close hour boundary for an asset or category.
 * Follows TradingView standards:
 * - Crypto: UTC 00:00 (24h roll)
 * - US Equities / Indices: America/New_York 16:00 ET
 * - Indonesia Equities (IDX): Asia/Jakarta 16:00 WIB
 * - Forex & Metals / Commodities: America/New_York 17:00 ET
 */
export function getMarketSessionParams(symbolOrCategory?: string): SessionBoundaryParams {
  const sym = symbolOrCategory?.trim().toUpperCase() || ''
  const cat = symbolOrCategory?.trim().toLowerCase() || ''

  if (
    cat === 'crypto' ||
    sym.endsWith('USDT') ||
    sym.endsWith('BUSD') ||
    sym.endsWith('USDC') ||
    (sym.endsWith('USD') && (sym.startsWith('BTC') || sym.startsWith('ETH') || sym.startsWith('SOL')))
  ) {
    return { timeZone: 'UTC', sessionCloseHour: 24 }
  }

  if (
    cat === 'stocks_idx' ||
    cat === 'idx' ||
    sym === 'IHSG' ||
    /^(BBCA|BBRI|BMRI|BBNI|TLKM|ASII|UNVR|GOTO|AMMN|BREN|BRIS|ICBP|INDF|KLBF|PGAS|PTBA|SMGR|TPIA|ADRO|ANTM|CPIN|MDKA|MEDC|INCO|INKP|ITMG|UNTR|ACES|AKRA|BUKK|ESSA|HRUM|ISAT|MAPA|MAPI|MIKA|MYOR|PGEO|SCMA|TBIG|TOWR|BYAN|MORA|DCII|EMAS|CASA|PANI|AADI|DNET|DSSA|SRAJ|MPRO|BRPT|EXCL|TKIM|ARTO|BUKA|MBMA|CUAN|PTRO|SMMA|BSDE|CTRA|PWON|SMRA|BBTN|BDMN|BNGA|CMRY|GGRM|HMSP|SILO|HEAL|ENRG|BRMS|BUMI|DOID|INDY)$/.test(sym)
  ) {
    return { timeZone: 'Asia/Jakarta', sessionCloseHour: 16 }
  }

  if (
    cat === 'forex' ||
    cat === 'metals' ||
    cat === 'commodities' ||
    /^(EURUSD|USDJPY|GBPUSD|AUDUSD|USDCAD|USDCHF|NZDUSD|XAUUSD|XAGUSD|XTIUSD|XBRUSD|BRENT|WTI|NAT\.GAS|NATGAS|COPPER)$/.test(sym)
  ) {
    return { timeZone: 'America/New_York', sessionCloseHour: 17 }
  }

  if (sym === 'N225' || sym === 'JP225') {
    return { timeZone: 'Asia/Tokyo', sessionCloseHour: 15.5 }
  }

  if (sym === 'HSI' || sym === 'HK50') {
    return { timeZone: 'Asia/Hong_Kong', sessionCloseHour: 16 }
  }

  if (sym === 'DE30') {
    return { timeZone: 'Europe/Berlin', sessionCloseHour: 17.5 }
  }

  if (sym === 'FTSE' || sym === 'UK100') {
    return { timeZone: 'Europe/London', sessionCloseHour: 16.5 }
  }

  // Default: US equities & global indices (America/New_York 16:00 ET)
  return { timeZone: 'America/New_York', sessionCloseHour: 16 }
}

function getZonedTimeParts(date: Date, timeZone: string) {
  const parts = new Intl.DateTimeFormat('en-US', {
    timeZone,
    weekday: 'short',
    hour: 'numeric',
    minute: 'numeric',
    hour12: false
  }).formatToParts(date)

  let weekday = 'Mon'
  let hour = 0
  let minute = 0
  for (const p of parts) {
    if (p.type === 'weekday') weekday = p.value
    else if (p.type === 'hour') hour = parseInt(p.value, 10)
    else if (p.type === 'minute') minute = parseInt(p.value, 10)
  }

  const isWeekend = weekday === 'Sat' || weekday === 'Sun'
  const minutes = hour * 60 + minute

  return { weekday, hour, minute, minutes, isWeekend }
}

/**
 * Determines whether the market session is currently open, closed, or in extended hours
 * following TradingView exchange schedules.
 */
export function getMarketSessionStatus(
  category?: AssetCategory | string,
  symbol?: string,
  date: Date = new Date()
): MarketStatusResult {
  const sym = symbol?.trim().toUpperCase() || ''
  const cat = category?.toString().toLowerCase() || ''

  // 1. Crypto: Continuous 24/7/365 trading
  const isCrypto =
    cat === 'crypto' ||
    sym.endsWith('USDT') ||
    sym.endsWith('BUSD') ||
    sym.endsWith('USDC') ||
    (sym.endsWith('USD') && (sym.startsWith('BTC') || sym.startsWith('ETH') || sym.startsWith('SOL')))

  if (isCrypto) {
    return {
      isOpen: true,
      status: 'open',
      label: 'Market Open (24/7)',
      shortLabel: '24/7',
      is24_7: true,
      timeZone: 'UTC',
      sessionName: 'Continuous'
    }
  }

  // 2. Indonesia Equities (IDX)
  const isIdx =
    cat === 'stocks_idx' ||
    cat === 'idx' ||
    sym === 'IHSG' ||
    /^(BBCA|BBRI|BMRI|BBNI|TLKM|ASII|UNVR|GOTO|AMMN|BREN|BRIS|ICBP|INDF|KLBF|PGAS|PTBA|SMGR|TPIA|ADRO|ANTM|CPIN|MDKA|MEDC|INCO|INKP|ITMG|UNTR|ACES|AKRA|BUKK|ESSA|HRUM|ISAT|MAPA|MAPI|MIKA|MYOR|PGEO|SCMA|TBIG|TOWR|BYAN|MORA|DCII|EMAS|CASA|PANI|AADI|DNET|DSSA|SRAJ|MPRO|BRPT|EXCL|TKIM|ARTO|BUKA|MBMA|CUAN|PTRO|SMMA|BSDE|CTRA|PWON|SMRA|BBTN|BDMN|BNGA|CMRY|GGRM|HMSP|SILO|HEAL|ENRG|BRMS|BUMI|DOID|INDY)$/.test(sym)

  if (isIdx) {
    const { weekday, minutes, isWeekend } = getZonedTimeParts(date, 'Asia/Jakarta')
    if (isWeekend) {
      return {
        isOpen: false,
        status: 'closed',
        label: 'Market Closed (Weekend)',
        shortLabel: 'CLSD',
        is24_7: false,
        timeZone: 'Asia/Jakarta',
        sessionName: 'IDX'
      }
    }

    const isFriday = weekday === 'Fri'
    // Pre-opening: 08:45 - 09:00 WIB
    if (minutes >= 8 * 60 + 45 && minutes < 9 * 60) {
      return {
        isOpen: false,
        status: 'pre',
        label: 'Pre-Opening (08:45-09:00 WIB)',
        shortLabel: 'PRE',
        is24_7: false,
        timeZone: 'Asia/Jakarta',
        sessionName: 'IDX Pre-Open'
      }
    }

    // Session 1: 09:00 - 12:00 (Fri 09:00 - 11:30)
    const session1End = isFriday ? 11 * 60 + 30 : 12 * 60
    if (minutes >= 9 * 60 && minutes < session1End) {
      return {
        isOpen: true,
        status: 'open',
        label: `Market Open (Session 1 to ${isFriday ? '11:30' : '12:00'} WIB)`,
        shortLabel: 'OPEN',
        is24_7: false,
        timeZone: 'Asia/Jakarta',
        sessionName: 'IDX Session 1'
      }
    }

    // Break: 12:00 - 13:30 (Fri 11:30 - 14:00)
    const session2Start = isFriday ? 14 * 60 : 13 * 60 + 30
    if (minutes >= session1End && minutes < session2Start) {
      return {
        isOpen: false,
        status: 'break',
        label: isFriday ? 'Friday Break (to 14:00 WIB)' : 'Lunch Break (to 13:30 WIB)',
        shortLabel: 'BREAK',
        is24_7: false,
        timeZone: 'Asia/Jakarta',
        sessionName: 'IDX Midday Break'
      }
    }

    // Session 2: 13:30/14:00 - 15:49 WIB
    if (minutes >= session2Start && minutes < 15 * 60 + 49) {
      return {
        isOpen: true,
        status: 'open',
        label: 'Market Open (Session 2 to 15:50 WIB)',
        shortLabel: 'OPEN',
        is24_7: false,
        timeZone: 'Asia/Jakarta',
        sessionName: 'IDX Session 2'
      }
    }

    // Pre-Closing & Post-Trading: 15:50 - 16:15 WIB
    if (minutes >= 15 * 60 + 49 && minutes < 16 * 60 + 15) {
      return {
        isOpen: false,
        status: 'post',
        label: 'Pre-Closing / Post-Trading',
        shortLabel: 'POST',
        is24_7: false,
        timeZone: 'Asia/Jakarta',
        sessionName: 'IDX Post-Trading'
      }
    }

    return {
      isOpen: false,
      status: 'closed',
      label: 'Market Closed (Opens 09:00 WIB)',
      shortLabel: 'CLSD',
      is24_7: false,
      timeZone: 'Asia/Jakarta',
      sessionName: 'IDX'
    }
  }

  // 3. Forex & Metals / Commodities
  const isForex = cat === 'forex' || /^(EURUSD|USDJPY|GBPUSD|AUDUSD|USDCAD|USDCHF|NZDUSD)$/.test(sym)
  const isMetals = cat === 'metals' || cat === 'commodities' || /^(XAUUSD|XAGUSD|XTIUSD|XBRUSD|BRENT|WTI|NAT\.GAS|NATGAS|COPPER)$/.test(sym)

  if (isForex || isMetals) {
    const { weekday, minutes } = getZonedTimeParts(date, 'America/New_York')

    // Forex closes Friday 17:00 ET and reopens Sunday 17:00 ET
    const isWeekend =
      weekday === 'Sat' ||
      (weekday === 'Fri' && minutes >= 17 * 60) ||
      (weekday === 'Sun' && minutes < 17 * 60)

    if (isWeekend) {
      return {
        isOpen: false,
        status: 'closed',
        label: 'Market Closed (Weekend)',
        shortLabel: 'CLSD',
        is24_7: false,
        timeZone: 'America/New_York',
        sessionName: isForex ? 'Forex' : 'Commodities'
      }
    }

    // Daily 1-hour maintenance break for metals/commodities between 17:00 - 18:00 ET
    if (isMetals && minutes >= 17 * 60 && minutes < 18 * 60) {
      return {
        isOpen: false,
        status: 'break',
        label: 'Daily Roll Break (17:00-18:00 ET)',
        shortLabel: 'BREAK',
        is24_7: false,
        timeZone: 'America/New_York',
        sessionName: 'Metals Maintenance'
      }
    }

    return {
      isOpen: true,
      status: 'open',
      label: 'Market Open (24/5)',
      shortLabel: 'OPEN',
      is24_7: false,
      timeZone: 'America/New_York',
      sessionName: isForex ? 'Forex' : 'Metals'
    }
  }

  // 4. US Equities & US Indices (Standard NYSE/NASDAQ hours)
  const { weekday, minutes, isWeekend } = getZonedTimeParts(date, 'America/New_York')

  if (isWeekend) {
    return {
      isOpen: false,
      status: 'closed',
      label: 'Market Closed (Weekend)',
      shortLabel: 'CLSD',
      is24_7: false,
      timeZone: 'America/New_York',
      sessionName: 'US Regular Trading'
    }
  }

  // Pre-Market: 04:00 - 09:30 ET
  if (minutes >= 4 * 60 && minutes < 9 * 60 + 30) {
    return {
      isOpen: false,
      status: 'pre',
      label: 'Pre-Market (04:00-09:30 ET)',
      shortLabel: 'PRE',
      is24_7: false,
      timeZone: 'America/New_York',
      sessionName: 'US Pre-Market'
    }
  }

  // Regular Trading Hours (RTH): 09:30 - 16:00 ET
  if (minutes >= 9 * 60 + 30 && minutes < 16 * 60) {
    return {
      isOpen: true,
      status: 'open',
      label: 'Market Open (09:30-16:00 ET)',
      shortLabel: 'OPEN',
      is24_7: false,
      timeZone: 'America/New_York',
      sessionName: 'US Regular Trading'
    }
  }

  // Post-Market / After-Hours: 16:00 - 20:00 ET
  if (minutes >= 16 * 60 && minutes < 20 * 60) {
    return {
      isOpen: false,
      status: 'post',
      label: 'Post-Market (16:00-20:00 ET)',
      shortLabel: 'POST',
      is24_7: false,
      timeZone: 'America/New_York',
      sessionName: 'US Post-Market'
    }
  }

  return {
    isOpen: false,
    status: 'closed',
    label: 'Market Closed (Opens 09:30 ET)',
    shortLabel: 'CLSD',
    is24_7: false,
    timeZone: 'America/New_York',
    sessionName: 'US Regular Trading'
  }
}

/**
 * Returns the current market session status for a heatmap universe selector preset.
 */
export function getUniverseSessionStatus(universe: string, date: Date = new Date()): MarketStatusResult {
  if (universe === 'crypto') {
    return getMarketSessionStatus('crypto', 'BTCUSDT', date)
  }
  if (universe === 'idx') {
    return getMarketSessionStatus('stocks_idx', 'BBCA', date)
  }
  if (universe === 'forex') {
    return getMarketSessionStatus('forex', 'EURUSD', date)
  }
  if (universe === 'indices') {
    return getMarketSessionStatus('indices', 'SPX', date)
  }
  // Default to US Tech & S&P
  return getMarketSessionStatus('stocks_us', 'NVDA', date)
}
