/**
 * PIA Terminal - SQLite Database Service via sql.js (WebAssembly)
 * Handles structured local persistence with schema migrations and debounced writebacks.
 */

import { invoke } from '@tauri-apps/api/core'
import initSqlJs, { type Database as SqlJsDatabase } from 'sql.js'
import type {
  DrawingItem,
  IndicatorConfig,
  WatchlistGroup,
  PriceAlert,
  PaperAccount,
  ChartLayoutData,
  Timeframe,
  ChartType,
  UserProfile
} from '@shared/types'

export interface MarketRegimeFeatureInput {
  price?: number
  rsi14?: number
  atr14?: number
  ema20?: number
  ema50?: number
  orderbookImbalance?: number
  newsScore?: number
  kronosExpectedReturnPercent?: number
  trendDirection?: 'BULLISH' | 'BEARISH' | 'NEUTRAL' | 'LONG' | 'SHORT' | string
}

export interface MarketMemoryEpisode {
  id: string
  symbol: string
  timeframe: string
  source: 'paper_trade' | 'committee_snapshot'
  side: 'LONG' | 'SHORT' | 'NEUTRAL'
  entryPrice: number
  exitPrice?: number
  stopLoss?: number
  takeProfit?: number
  size?: number
  realizedPnl?: number
  realizedR?: number
  outcome: 'WIN' | 'LOSS' | 'BREAKEVEN' | 'OPEN'
  featureVector: number[]
  metadata: Record<string, unknown>
  createdAt: number
}

function clampNorm(value: number, min = -1, max = 1): number {
  if (!Number.isFinite(value)) return 0
  return Number(Math.min(max, Math.max(min, value)).toFixed(4))
}

export function encodeMarketRegimeVector(input: MarketRegimeFeatureInput): number[] {
  const safePrice = typeof input.price === 'number' && Number.isFinite(input.price) && input.price > 0 ? input.price : 0

  const rsiNorm =
    typeof input.rsi14 === 'number' && Number.isFinite(input.rsi14)
      ? clampNorm((input.rsi14 - 50) / 50, -1, 1)
      : 0

  const atrPctNorm =
    safePrice > 0 && typeof input.atr14 === 'number' && Number.isFinite(input.atr14) && input.atr14 >= 0
      ? clampNorm(((input.atr14 / safePrice) * 100) / 2.5, 0, 1)
      : 0

  const emaSpreadNorm =
    safePrice > 0 &&
    typeof input.ema20 === 'number' &&
    Number.isFinite(input.ema20) &&
    typeof input.ema50 === 'number' &&
    Number.isFinite(input.ema50)
      ? clampNorm((((input.ema20 - input.ema50) / safePrice) * 100) / 1.5, -1, 1)
      : 0

  const obImbalanceNorm =
    typeof input.orderbookImbalance === 'number' && Number.isFinite(input.orderbookImbalance)
      ? clampNorm((input.orderbookImbalance - 1) / 1.5, -1, 1)
      : 0

  const sentimentNorm =
    typeof input.newsScore === 'number' && Number.isFinite(input.newsScore)
      ? clampNorm(input.newsScore / 100, -1, 1)
      : 0

  const kronosReturnNorm =
    typeof input.kronosExpectedReturnPercent === 'number' && Number.isFinite(input.kronosExpectedReturnPercent)
      ? clampNorm(input.kronosExpectedReturnPercent / 2.0, -1, 1)
      : 0

  const dirUpper = String(input.trendDirection || '').toUpperCase()
  const trendDirectionNorm =
    dirUpper === 'BULLISH' || dirUpper === 'LONG'
      ? 1
      : dirUpper === 'BEARISH' || dirUpper === 'SHORT'
        ? -1
        : 0

  return [
    rsiNorm,
    atrPctNorm,
    emaSpreadNorm,
    obImbalanceNorm,
    sentimentNorm,
    kronosReturnNorm,
    trendDirectionNorm
  ]
}

export function computeCosineSimilarity(a: number[], b: number[]): number {
  const len = Math.min(a?.length || 0, b?.length || 0)
  if (len === 0) return 0

  let dot = 0
  let normA = 0
  let normB = 0
  for (let i = 0; i < len; i++) {
    const va = Number.isFinite(a[i]) ? a[i] : 0
    const vb = Number.isFinite(b[i]) ? b[i] : 0
    dot += va * vb
    normA += va * va
    normB += vb * vb
  }

  const denom = Math.sqrt(normA) * Math.sqrt(normB)
  if (!Number.isFinite(denom) || denom <= 1e-12) return 0
  return clampNorm(dot / denom, -1, 1)
}

export class DatabaseService {
  private db: SqlJsDatabase | null = null
  private saveTimeout: ReturnType<typeof setTimeout> | null = null
  private pendingSave: Promise<void> | null = null
  private isInitialized = false
  private memoryEpisodes: MarketMemoryEpisode[] = []

  constructor() {}

  public async initialize(): Promise<void> {
    if (this.isInitialized) return

    const SQL = await initSqlJs({
      locateFile: () => '/sql-wasm.wasm'
    } as any)

    try {
      const raw = await invoke<ArrayBuffer | number[]>('load_db')
      const byteLen = raw instanceof ArrayBuffer ? raw.byteLength : Array.isArray(raw) ? raw.length : 0
      if (raw && byteLen > 0) {
        const fileBuffer = new Uint8Array(raw)
        this.db = new SQL.Database(fileBuffer)
      } else {
        this.db = new SQL.Database()
      }
    } catch (err) {
      console.warn('Failed to load existing SQLite database, creating fresh one:', err)
      this.db = new SQL.Database()
    }

    this.runMigrations()
    this.isInitialized = true
  }

  private runMigrations(): void {
    if (!this.db) return

    this.db.run(`
      CREATE TABLE IF NOT EXISTS schema_version (
        version INTEGER PRIMARY KEY
      );
    `)

    const res = this.db.exec('SELECT version FROM schema_version LIMIT 1')
    const currentVersion =
      res.length > 0 && res[0].values.length > 0 ? (res[0].values[0][0] as number) : 0

    if (currentVersion < 1) {
      this.db.run(`
        CREATE TABLE IF NOT EXISTS drawings (
          id TEXT PRIMARY KEY,
          type TEXT NOT NULL,
          symbol TEXT NOT NULL,
          timeframe TEXT,
          points_json TEXT NOT NULL,
          style_json TEXT NOT NULL,
          lock INTEGER DEFAULT 0,
          visible INTEGER DEFAULT 1,
          created_at INTEGER NOT NULL,
          updated_at INTEGER NOT NULL
        );

        CREATE INDEX IF NOT EXISTS idx_drawings_symbol ON drawings (symbol);

        CREATE TABLE IF NOT EXISTS indicators (
          id TEXT PRIMARY KEY,
          symbol TEXT NOT NULL,
          name TEXT NOT NULL,
          pane_id TEXT NOT NULL,
          calc_params_json TEXT NOT NULL,
          visible INTEGER DEFAULT 1,
          styles_json TEXT
        );

        CREATE INDEX IF NOT EXISTS idx_indicators_symbol ON indicators (symbol);

        CREATE TABLE IF NOT EXISTS watchlists (
          id TEXT PRIMARY KEY,
          name TEXT NOT NULL,
          symbols_json TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS chart_settings (
          key TEXT PRIMARY KEY,
          value_json TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS alerts (
          id TEXT PRIMARY KEY,
          symbol TEXT NOT NULL,
          target_price REAL NOT NULL,
          direction TEXT NOT NULL,
          triggered INTEGER DEFAULT 0,
          note TEXT,
          created_at INTEGER NOT NULL,
          triggered_at INTEGER
        );

        CREATE TABLE IF NOT EXISTS paper_accounts (
          id TEXT PRIMARY KEY,
          data_json TEXT NOT NULL
        );

        INSERT OR REPLACE INTO schema_version (version) VALUES (1);
      `)

      // Keep the initial watchlist empty until live symbols are supplied by PIA.
      const wlCount = this.db.exec('SELECT count(*) FROM watchlists')
      if (wlCount.length > 0 && Number(wlCount[0].values[0][0]) === 0) {
        this.db.run('INSERT INTO watchlists (id, name, symbols_json) VALUES (?, ?, ?)', [
          'default',
          'My Watchlist',
          JSON.stringify([])
        ])
      }

      this.scheduleDiskWrite(0)
    }

    if (currentVersion < 2) {
      this.db.run(`
        CREATE TABLE IF NOT EXISTS chart_layouts (
          id TEXT PRIMARY KEY,
          name TEXT NOT NULL,
          symbol TEXT NOT NULL,
          timeframe TEXT NOT NULL,
          chart_type TEXT NOT NULL,
          indicators_json TEXT NOT NULL,
          active_panel TEXT,
          is_favorite INTEGER DEFAULT 0,
          description TEXT,
          created_at INTEGER NOT NULL,
          updated_at INTEGER NOT NULL
        );

        CREATE INDEX IF NOT EXISTS idx_chart_layouts_updated ON chart_layouts (updated_at DESC);

        INSERT OR REPLACE INTO schema_version (version) VALUES (2);
      `)

      // Seed starter layouts if empty
      const layoutCount = this.db.exec('SELECT count(*) FROM chart_layouts')
      if (layoutCount.length > 0 && Number(layoutCount[0].values[0][0]) === 0) {
        const now = Date.now()
        const defaultIndicators = JSON.stringify([
          {
            id: 'default_ema_20',
            name: 'EMA',
            paneId: 'candle_pane',
            calcParams: [20],
            visible: true
          },
          {
            id: 'default_rsi_14',
            name: 'RSI',
            paneId: 'pane_rsi',
            calcParams: [14],
            visible: true
          }
        ])

        this.db.run(
          `INSERT INTO chart_layouts (id, name, symbol, timeframe, chart_type, indicators_json, active_panel, is_favorite, description, created_at, updated_at)
           VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`,
          [
            'layout_live_main',
            'Live Chart Setup',
            '',
            '1h',
            'candle_solid',
            defaultIndicators,
            'watchlist',
            1,
            'Live provider chart with EMA and RSI',
            now,
            now
          ]
        )
      }

      this.scheduleDiskWrite(0)
    }

    if (currentVersion < 3) {
      this.db.run(`
        CREATE TABLE IF NOT EXISTS user_profile (
          id TEXT PRIMARY KEY,
          email TEXT,
          name TEXT,
          avatar_url TEXT,
          plan TEXT DEFAULT 'enterprise',
          updated_at INTEGER NOT NULL
        );

        INSERT OR REPLACE INTO schema_version (version) VALUES (3);
      `)

      this.scheduleDiskWrite(0)
    }

    if (currentVersion < 4) {
      try {
        this.db.run(`ALTER TABLE user_profile ADD COLUMN plan TEXT DEFAULT 'enterprise';`)
      } catch {}
      this.db.run(`INSERT OR REPLACE INTO schema_version (version) VALUES (4);`)
      this.scheduleDiskWrite(0)
    }

    if (currentVersion < 5) {
      this.db.run(`
        CREATE TABLE IF NOT EXISTS market_memory_episodes (
          id TEXT PRIMARY KEY,
          symbol TEXT NOT NULL,
          timeframe TEXT NOT NULL,
          source TEXT NOT NULL,
          side TEXT NOT NULL,
          entry_price REAL NOT NULL,
          exit_price REAL,
          stop_loss REAL,
          take_profit REAL,
          size REAL,
          realized_pnl REAL,
          realized_r REAL,
          outcome TEXT NOT NULL,
          feature_vector_json TEXT NOT NULL,
          metadata_json TEXT NOT NULL,
          created_at INTEGER NOT NULL
        );

        CREATE INDEX IF NOT EXISTS idx_market_memory_symbol ON market_memory_episodes (symbol, created_at DESC);
        INSERT OR REPLACE INTO schema_version (version) VALUES (5);
      `)
      this.scheduleDiskWrite(0)
    }
  }

  private scheduleDiskWrite(delayMs = 1500): void {
    if (this.saveTimeout) clearTimeout(this.saveTimeout)
    this.saveTimeout = setTimeout(() => {
      this.saveTimeout = null
      void this.flushSync().catch((err) => {
        console.error('Failed to flush SQLite database to disk:', err)
      })
    }, delayMs)
  }

  public async flushSync(): Promise<void> {
    if (this.saveTimeout) {
      clearTimeout(this.saveTimeout)
      this.saveTimeout = null
    }
    if (this.pendingSave) await this.pendingSave
    if (!this.db) return

    const data = this.db.export()
    const previousSave = this.pendingSave
    const save = (previousSave ? previousSave.catch(() => undefined) : Promise.resolve())
      .then(() => invoke('save_db', data))
      .then(() => undefined)
    this.pendingSave = save
    try {
      await save
    } finally {
      if (this.pendingSave === save) this.pendingSave = null
    }
  }

  // --- Drawings API ---

  public getDrawings(symbol: string, timeframe?: string): DrawingItem[] {
    if (!this.db) return []
    let query =
      'SELECT id, type, symbol, timeframe, points_json, style_json, lock, visible, created_at, updated_at FROM drawings WHERE symbol = ?'
    const params: (string | number)[] = [symbol]

    if (timeframe) {
      query += ' AND (timeframe IS NULL OR timeframe = ?)'
      params.push(timeframe)
    }

    const stmt = this.db.prepare(query)
    stmt.bind(params)
    const drawings: DrawingItem[] = []

    while (stmt.step()) {
      const row = stmt.getAsObject()
      drawings.push({
        id: row.id as string,
        type: row.type as string,
        symbol: row.symbol as string,
        timeframe: (row.timeframe as string) || undefined,
        points: JSON.parse(row.points_json as string),
        style: JSON.parse(row.style_json as string),
        lock: Boolean(row.lock),
        visible: Boolean(row.visible),
        createdAt: Number(row.created_at),
        updatedAt: Number(row.updated_at)
      })
    }
    stmt.free()
    return drawings
  }

  public saveDrawing(drawing: DrawingItem): boolean {
    if (!this.db) return false
    try {
      this.db.run(
        `INSERT OR REPLACE INTO drawings (
          id, type, symbol, timeframe, points_json, style_json, lock, visible, created_at, updated_at
        ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`,
        [
          drawing.id,
          drawing.type,
          drawing.symbol,
          drawing.timeframe || null,
          JSON.stringify(drawing.points),
          JSON.stringify(drawing.style),
          drawing.lock ? 1 : 0,
          drawing.visible !== false ? 1 : 0,
          drawing.createdAt,
          drawing.updatedAt
        ]
      )
      this.scheduleDiskWrite()
      return true
    } catch (err) {
      console.error('Error saving drawing:', err)
      return false
    }
  }

  public deleteDrawing(id: string): boolean {
    if (!this.db) return false
    try {
      this.db.run('DELETE FROM drawings WHERE id = ?', [id])
      this.scheduleDiskWrite()
      return true
    } catch (err) {
      console.error('Error deleting drawing:', err)
      return false
    }
  }

  public clearDrawings(symbol?: string): boolean {
    if (!this.db) return false
    try {
      if (symbol) {
        this.db.run('DELETE FROM drawings WHERE symbol = ?', [symbol])
      } else {
        this.db.run('DELETE FROM drawings')
      }
      this.scheduleDiskWrite()
      return true
    } catch (err) {
      console.error('Error clearing drawings:', err)
      return false
    }
  }

  // --- Indicators API ---

  public getIndicators(symbol: string): IndicatorConfig[] {
    if (!this.db) return []
    const stmt = this.db.prepare(
      'SELECT id, symbol, name, pane_id, calc_params_json, visible, styles_json FROM indicators WHERE symbol = ?'
    )
    stmt.bind([symbol])
    const indicators: IndicatorConfig[] = []

    while (stmt.step()) {
      const row = stmt.getAsObject()
      indicators.push({
        id: row.id as string,
        name: row.name as string,
        paneId: row.pane_id as string,
        calcParams: JSON.parse(row.calc_params_json as string),
        visible: Boolean(row.visible),
        styles: row.styles_json ? JSON.parse(row.styles_json as string) : undefined
      })
    }
    stmt.free()
    return indicators
  }

  public saveIndicators(symbol: string, indicators: IndicatorConfig[]): boolean {
    if (!this.db) return false
    try {
      this.db.run('BEGIN TRANSACTION;')
      this.db.run('DELETE FROM indicators WHERE symbol = ?', [symbol])

      for (const ind of indicators) {
        this.db.run(
          'INSERT INTO indicators (id, symbol, name, pane_id, calc_params_json, visible, styles_json) VALUES (?, ?, ?, ?, ?, ?, ?)',
          [
            ind.id,
            symbol,
            ind.name,
            ind.paneId,
            JSON.stringify(ind.calcParams),
            ind.visible ? 1 : 0,
            ind.styles ? JSON.stringify(ind.styles) : null
          ]
        )
      }

      this.db.run('COMMIT;')
      this.scheduleDiskWrite()
      return true
    } catch (err) {
      this.db.run('ROLLBACK;')
      console.error('Error saving indicators:', err)
      return false
    }
  }

  // --- Watchlists API ---

  public getWatchlists(): WatchlistGroup[] {
    if (!this.db) return []
    const res = this.db.exec('SELECT id, name, symbols_json FROM watchlists')
    if (res.length === 0) return []

    return res[0].values.map((row) => ({
      id: row[0] as string,
      name: row[1] as string,
      symbols: JSON.parse(row[2] as string)
    }))
  }

  public saveWatchlist(watchlist: WatchlistGroup): boolean {
    if (!this.db) return false
    try {
      this.db.run('INSERT OR REPLACE INTO watchlists (id, name, symbols_json) VALUES (?, ?, ?)', [
        watchlist.id,
        watchlist.name,
        JSON.stringify(watchlist.symbols)
      ])
      this.scheduleDiskWrite()
      return true
    } catch (err) {
      console.error('Error saving watchlist:', err)
      return false
    }
  }

  public deleteWatchlist(id: string): boolean {
    if (!this.db) return false
    try {
      this.db.run('DELETE FROM watchlists WHERE id = ?', [id])
      this.scheduleDiskWrite()
      return true
    } catch (err) {
      console.error('Error deleting watchlist:', err)
      return false
    }
  }

  // --- Alerts API ---

  public getAlerts(): PriceAlert[] {
    if (!this.db) return []
    const stmt = this.db.prepare(
      'SELECT id, symbol, target_price, direction, triggered, note, created_at, triggered_at FROM alerts ORDER BY created_at DESC'
    )
    const alerts: PriceAlert[] = []

    while (stmt.step()) {
      const row = stmt.getAsObject()
      alerts.push({
        id: row.id as string,
        symbol: row.symbol as string,
        targetPrice: Number(row.target_price),
        direction: row.direction as 'above' | 'below' | 'cross',
        triggered: Boolean(row.triggered),
        note: (row.note as string) || undefined,
        createdAt: Number(row.created_at),
        triggeredAt: row.triggered_at ? Number(row.triggered_at) : undefined
      })
    }
    stmt.free()
    return alerts
  }

  public saveAlert(alert: PriceAlert): boolean {
    if (!this.db) return false
    try {
      this.db.run(
        `INSERT OR REPLACE INTO alerts (
          id, symbol, target_price, direction, triggered, note, created_at, triggered_at
        ) VALUES (?, ?, ?, ?, ?, ?, ?, ?)`,
        [
          alert.id,
          alert.symbol,
          alert.targetPrice,
          alert.direction,
          alert.triggered ? 1 : 0,
          alert.note || null,
          alert.createdAt,
          alert.triggeredAt || null
        ]
      )
      this.scheduleDiskWrite()
      return true
    } catch (err) {
      console.error('Error saving alert:', err)
      return false
    }
  }

  public deleteAlert(id: string): boolean {
    if (!this.db) return false
    try {
      this.db.run('DELETE FROM alerts WHERE id = ?', [id])
      this.scheduleDiskWrite()
      return true
    } catch (err) {
      console.error('Error deleting alert:', err)
      return false
    }
  }

  // --- Paper Accounts API ---

  public getPaperAccount(): PaperAccount {
    const defaultAccount: PaperAccount = {
      balance: 100000,
      initialBalance: 100000,
      currency: 'USD',
      positions: [],
      updatedAt: Date.now()
    }
    if (!this.db) return defaultAccount

    const res = this.db.exec('SELECT data_json FROM paper_accounts WHERE id = "default" LIMIT 1')
    if (res.length > 0 && res[0].values.length > 0) {
      try {
        return JSON.parse(res[0].values[0][0] as string)
      } catch (err) {
        console.error('Failed to parse paper account json:', err)
      }
    }
    return defaultAccount
  }

  public savePaperAccount(account: PaperAccount): boolean {
    if (!this.db) return false
    try {
      this.db.run('INSERT OR REPLACE INTO paper_accounts (id, data_json) VALUES (?, ?)', [
        'default',
        JSON.stringify(account)
      ])
      this.scheduleDiskWrite()
      return true
    } catch (err) {
      console.error('Error saving paper account:', err)
      return false
    }
  }

  // --- Chart Layouts API ---

  public getLayouts(): ChartLayoutData[] {
    if (!this.db) return []
    try {
      const res = this.db.exec(
        'SELECT id, name, symbol, timeframe, chart_type, indicators_json, active_panel, is_favorite, description, created_at, updated_at FROM chart_layouts ORDER BY is_favorite DESC, updated_at DESC'
      )
      if (res.length === 0) return []

      return res[0].values.map((row) => ({
        id: row[0] as string,
        name: row[1] as string,
        symbol: row[2] as string,
        timeframe: row[3] as Timeframe,
        chartType: row[4] as ChartType,
        indicators: JSON.parse((row[5] as string) || '[]'),
        activePanel: (row[6] as string) || undefined,
        isFavorite: Boolean(row[7]),
        description: (row[8] as string) || undefined,
        createdAt: Number(row[9]),
        updatedAt: Number(row[10])
      }))
    } catch (err) {
      console.error('Error fetching chart layouts:', err)
      return []
    }
  }

  public getLayout(id: string): ChartLayoutData | null {
    if (!this.db) return null
    try {
      const stmt = this.db.prepare(
        'SELECT id, name, symbol, timeframe, chart_type, indicators_json, active_panel, is_favorite, description, created_at, updated_at FROM chart_layouts WHERE id = ? LIMIT 1'
      )
      stmt.bind([id])
      if (stmt.step()) {
        const row = stmt.getAsObject()
        stmt.free()
        return {
          id: row.id as string,
          name: row.name as string,
          symbol: row.symbol as string,
          timeframe: row.timeframe as Timeframe,
          chartType: row.chart_type as ChartType,
          indicators: JSON.parse((row.indicators_json as string) || '[]'),
          activePanel: (row.active_panel as string) || undefined,
          isFavorite: Boolean(row.is_favorite),
          description: (row.description as string) || undefined,
          createdAt: Number(row.created_at),
          updatedAt: Number(row.updated_at)
        }
      }
      stmt.free()
      return null
    } catch (err) {
      console.error('Error fetching layout by id:', err)
      return null
    }
  }

  public saveLayout(layout: ChartLayoutData): boolean {
    if (!this.db) return false
    try {
      this.db.run(
        `INSERT OR REPLACE INTO chart_layouts (id, name, symbol, timeframe, chart_type, indicators_json, active_panel, is_favorite, description, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`,
        [
          layout.id,
          layout.name,
          layout.symbol,
          layout.timeframe,
          layout.chartType,
          JSON.stringify(layout.indicators || []),
          layout.activePanel || null,
          layout.isFavorite ? 1 : 0,
          layout.description || null,
          layout.createdAt || Date.now(),
          layout.updatedAt || Date.now()
        ]
      )
      this.scheduleDiskWrite()
      return true
    } catch (err) {
      console.error('Error saving chart layout:', err)
      return false
    }
  }

  public deleteLayout(id: string): boolean {
    if (!this.db) return false
    try {
      this.db.run('DELETE FROM chart_layouts WHERE id = ?', [id])
      this.scheduleDiskWrite()
      return true
    } catch (err) {
      console.error('Error deleting chart layout:', err)
      return false
    }
  }

  // --- User Profile API (SQLite Local Cache) ---

  public getUserProfile(): UserProfile | null {
    if (!this.db) return null
    try {
      const res = this.db.exec(
        'SELECT id, email, name, avatar_url, updated_at, plan FROM user_profile LIMIT 1'
      )
      if (res.length === 0 || res[0].values.length === 0) return null
      const row = res[0].values[0]
      return {
        id: (row[0] as string) || undefined,
        email: (row[1] as string) || undefined,
        name: (row[2] as string) || undefined,
        avatarUrl: (row[3] as string) || undefined,
        updatedAt: Number(row[4]) || Date.now(),
        plan: (row[5] as string) || 'enterprise'
      }
    } catch (err) {
      console.error('Error fetching user profile from SQLite:', err)
      return null
    }
  }

  public saveUserProfile(profile: { id?: string; email?: string; name?: string; avatarUrl?: string; plan?: string }): boolean {
    if (!this.db) return false
    try {
      const id = profile.id || 'default_user'
      const email = profile.email || null
      const name = profile.name || null
      const avatarUrl = profile.avatarUrl || null
      const plan = profile.plan || 'enterprise'
      const updatedAt = Date.now()

      this.db.run(
        `INSERT OR REPLACE INTO user_profile (id, email, name, avatar_url, plan, updated_at)
         VALUES (?, ?, ?, ?, ?, ?)`,
        [id, email, name, avatarUrl, plan, updatedAt]
      )
      this.scheduleDiskWrite(0)
      return true
    } catch (err) {
      console.error('Error saving user profile to SQLite:', err)
      return false
    }
  }

  public clearUserProfile(): boolean {
    if (!this.db) return false
    try {
      this.db.run('DELETE FROM user_profile')
      this.scheduleDiskWrite(0)
      return true
    } catch (err) {
      console.error('Error clearing user profile from SQLite:', err)
      return false
    }
  }

  // --- Market Memory & Smart Trading Journal RAG API ---

  public saveMarketMemoryEpisode(episode: MarketMemoryEpisode): boolean {
    const normalized: MarketMemoryEpisode = {
      ...episode,
      symbol: episode.symbol.toUpperCase(),
      featureVector: Array.isArray(episode.featureVector)
        ? episode.featureVector.map((v) => (Number.isFinite(v) ? Number(v.toFixed(4)) : 0))
        : [0, 0, 0, 0, 0, 0, 0],
      metadata: episode.metadata || {},
      createdAt: episode.createdAt || Date.now()
    }

    this.memoryEpisodes = [
      normalized,
      ...this.memoryEpisodes.filter((e) => e.id !== normalized.id)
    ]
      .sort((a, b) => b.createdAt - a.createdAt)
      .slice(0, 500)

    if (!this.db) return true

    try {
      this.db.run(
        `INSERT OR REPLACE INTO market_memory_episodes (
          id, symbol, timeframe, source, side, entry_price, exit_price,
          stop_loss, take_profit, size, realized_pnl, realized_r,
          outcome, feature_vector_json, metadata_json, created_at
        ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`,
        [
          normalized.id,
          normalized.symbol,
          normalized.timeframe,
          normalized.source,
          normalized.side,
          normalized.entryPrice,
          normalized.exitPrice ?? null,
          normalized.stopLoss ?? null,
          normalized.takeProfit ?? null,
          normalized.size ?? null,
          normalized.realizedPnl ?? null,
          normalized.realizedR ?? null,
          normalized.outcome,
          JSON.stringify(normalized.featureVector),
          JSON.stringify(normalized.metadata),
          normalized.createdAt
        ]
      )
      this.scheduleDiskWrite()
      return true
    } catch (err) {
      console.error('Error saving market memory episode:', err)
      return true
    }
  }

  public getMarketMemoryEpisodes(symbol?: string, limit = 200): MarketMemoryEpisode[] {
    const cleanSymbol = symbol?.trim().toUpperCase()
    const safeLimit = Math.max(1, Math.min(500, limit))

    if (this.db && typeof (this.db as any).prepare === 'function') {
      try {
        const query = cleanSymbol
          ? 'SELECT id, symbol, timeframe, source, side, entry_price, exit_price, stop_loss, take_profit, size, realized_pnl, realized_r, outcome, feature_vector_json, metadata_json, created_at FROM market_memory_episodes WHERE symbol = ? ORDER BY created_at DESC LIMIT ?'
          : 'SELECT id, symbol, timeframe, source, side, entry_price, exit_price, stop_loss, take_profit, size, realized_pnl, realized_r, outcome, feature_vector_json, metadata_json, created_at FROM market_memory_episodes ORDER BY created_at DESC LIMIT ?'
        const stmt = this.db.prepare(query)
        stmt.bind(cleanSymbol ? [cleanSymbol, safeLimit] : [safeLimit])
        const rows: MarketMemoryEpisode[] = []
        while (stmt.step()) {
          const row = stmt.getAsObject()
          rows.push({
            id: String(row.id),
            symbol: String(row.symbol),
            timeframe: String(row.timeframe),
            source: (row.source as 'paper_trade' | 'committee_snapshot') || 'paper_trade',
            side: (row.side as 'LONG' | 'SHORT' | 'NEUTRAL') || 'NEUTRAL',
            entryPrice: Number(row.entry_price),
            exitPrice: row.exit_price !== null && row.exit_price !== undefined ? Number(row.exit_price) : undefined,
            stopLoss: row.stop_loss !== null && row.stop_loss !== undefined ? Number(row.stop_loss) : undefined,
            takeProfit: row.take_profit !== null && row.take_profit !== undefined ? Number(row.take_profit) : undefined,
            size: row.size !== null && row.size !== undefined ? Number(row.size) : undefined,
            realizedPnl: row.realized_pnl !== null && row.realized_pnl !== undefined ? Number(row.realized_pnl) : undefined,
            realizedR: row.realized_r !== null && row.realized_r !== undefined ? Number(row.realized_r) : undefined,
            outcome: (row.outcome as 'WIN' | 'LOSS' | 'BREAKEVEN' | 'OPEN') || 'OPEN',
            featureVector: JSON.parse(String(row.feature_vector_json || '[]')),
            metadata: JSON.parse(String(row.metadata_json || '{}')),
            createdAt: Number(row.created_at)
          })
        }
        stmt.free()
        if (rows.length > 0) return rows
      } catch (err) {
        console.error('Error querying market_memory_episodes:', err)
      }
    }

    const filtered = cleanSymbol
      ? this.memoryEpisodes.filter((e) => e.symbol === cleanSymbol)
      : this.memoryEpisodes
    return [...filtered].sort((a, b) => b.createdAt - a.createdAt).slice(0, safeLimit)
  }

  public clearMarketMemoryEpisodes(symbol?: string): boolean {
    const cleanSymbol = symbol?.trim().toUpperCase()
    if (cleanSymbol) {
      this.memoryEpisodes = this.memoryEpisodes.filter((e) => e.symbol !== cleanSymbol)
    } else {
      this.memoryEpisodes = []
    }

    if (this.db && typeof (this.db as any).run === 'function') {
      try {
        if (cleanSymbol) {
          this.db.run('DELETE FROM market_memory_episodes WHERE symbol = ?', [cleanSymbol])
        } else {
          this.db.run('DELETE FROM market_memory_episodes')
        }
        this.scheduleDiskWrite()
      } catch (err) {
        console.error('Error clearing market_memory_episodes:', err)
      }
    }
    return true
  }
}

export const sharedDbService = new DatabaseService()
