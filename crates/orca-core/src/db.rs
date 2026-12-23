use std::io::Read;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use rusqlite::{params, Connection, OptionalExtension};

use crate::paths::AppPaths;

/// Standard 16-byte SQLite database file header magic.
pub const SQLITE_MAGIC: &[u8; 16] = b"SQLite format 3\0";

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct StoredIndicator {
    pub id: String,
    pub symbol: String,
    pub name: String,
    pub pane_id: String,
    pub calc_params_json: String,
    pub visible: bool,
    pub styles_json: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StoredAlert {
    pub id: String,
    pub symbol: String,
    pub target_price: f64,
    pub direction: String,
    pub triggered: bool,
    pub note: Option<String>,
    pub created_at: i64,
    pub triggered_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StoredChartLayout {
    pub id: String,
    pub name: String,
    pub symbol: String,
    pub timeframe: String,
    pub chart_type: String,
    pub indicators_json: String,
    pub active_panel: Option<String>,
    pub is_favorite: bool,
    pub description: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CachedCandles {
    pub symbol: String,
    pub timeframe: String,
    pub bars: Vec<serde_json::Value>,
    pub source: String,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigratedLegacyDrawing {
    pub id: String,
    pub egui_tool: String,
    pub symbol: String,
    pub points_json: String,
    pub locked: bool,
    pub visible: bool,
}

/// Thread-safe handle to the local SQLite database.
pub struct Database {
    conn: Mutex<Connection>,
}

impl Database {
    /// Opens the isolated development database (`pia-terminal-egui.db`), safely
    /// cloning a valid legacy `pia-terminal.db` on first run without modifying
    /// the legacy database file.
    pub fn open_isolated(paths: &AppPaths) -> Result<Self, String> {
        paths.ensure_dirs()?;

        let dev_path = paths.dev_db_path();
        let legacy_path = paths.legacy_db_path();

        if !dev_path.exists() && legacy_path.exists() {
            try_clone_valid_legacy(&legacy_path, &dev_path);
        }

        Self::open_at(&dev_path)
    }

    /// Directly takes over `pia-terminal.db` for production cutover, creating a one-time
    /// `.pre-egui.bak` backup of any valid legacy database before running schema migrations.
    pub fn takeover_legacy_with_backup(paths: &AppPaths) -> Result<Self, String> {
        paths.ensure_dirs()?;
        let legacy_path = paths.legacy_db_path();
        if legacy_path.is_file() {
            let backup_path = legacy_path.with_extension("db.pre-egui.bak");
            if !backup_path.exists() {
                try_clone_valid_legacy(&legacy_path, &backup_path);
            }
        }
        Self::open_at(&legacy_path)
    }

    /// Opens or creates a SQLite database at `path` with WAL mode and v1-v5 schema migrations.
    pub fn open_at(path: &Path) -> Result<Self, String> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|e| {
                    format!("failed to create database directory {}: {e}", parent.display())
                })?;
            }
        }

        let mut conn = Connection::open(path)
            .map_err(|e| format!("failed to open SQLite database {}: {e}", path.display()))?;

        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA foreign_keys = ON;
             PRAGMA busy_timeout = 5000;",
        )
        .map_err(|e| format!("failed to configure SQLite pragmas: {e}"))?;

        run_migrations(&mut conn)?;

        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    /// Returns the current schema version recorded in `schema_version`.
    pub fn schema_version(&self) -> Result<i64, String> {
        let conn = self.lock_conn()?;
        conn.query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_version",
            [],
            |row| row.get(0),
        )
        .map_err(|e| format!("failed to query schema_version: {e}"))
    }

    /// Reads a JSON-encoded setting from `chart_settings` by key.
    pub fn get_setting(&self, key: &str) -> Result<Option<String>, String> {
        let conn = self.lock_conn()?;
        conn.query_row(
            "SELECT value_json FROM chart_settings WHERE key = ?1",
            params![key],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| format!("failed to read setting '{key}': {e}"))
    }

    /// Inserts or updates a JSON-encoded setting in `chart_settings`.
    pub fn set_setting(&self, key: &str, value_json: &str) -> Result<(), String> {
        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT OR REPLACE INTO chart_settings (key, value_json) VALUES (?1, ?2)",
            params![key, value_json],
        )
        .map_err(|e| format!("failed to write setting '{key}': {e}"))?;
        Ok(())
    }

    /// Lists all non-internal SQLite table names sorted alphabetically.
    pub fn list_tables(&self) -> Result<Vec<String>, String> {
        let conn = self.lock_conn()?;
        let mut stmt = conn
            .prepare(
                "SELECT name FROM sqlite_master
                 WHERE type = 'table' AND name NOT LIKE 'sqlite_%'
                 ORDER BY name",
            )
            .map_err(|e| format!("failed to prepare list_tables query: {e}"))?;

        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|e| format!("failed to query sqlite_master: {e}"))?;

        let mut tables = Vec::new();
        for row in rows {
            tables.push(row.map_err(|e| format!("failed to read table name: {e}"))?);
        }
        Ok(tables)
    }

    pub fn save_egui_drawings_json(&self, symbol: &str, json: &str) -> Result<(), String> {
        let sym = symbol.trim().to_ascii_uppercase();
        if sym.is_empty() {
            return Err("symbol cannot be empty".to_string());
        }
        let id = format!("egui_doc::{sym}");
        let now_ms = chrono::Utc::now().timestamp_millis();
        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT INTO drawings (
                id, type, symbol, timeframe, points_json, style_json,
                lock, visible, created_at, updated_at
             ) VALUES (?1, 'egui_charts_doc', ?2, NULL, ?3, '{}', 0, 1, ?4, ?4)
             ON CONFLICT(id) DO UPDATE SET
                symbol = excluded.symbol,
                points_json = excluded.points_json,
                visible = 1,
                updated_at = excluded.updated_at",
            params![id, sym, json, now_ms],
        )
        .map_err(|e| format!("failed to save egui drawings for '{sym}': {e}"))?;
        Ok(())
    }

    pub fn load_egui_drawings_json(&self, symbol: &str) -> Result<Option<String>, String> {
        let sym = symbol.trim().to_ascii_uppercase();
        if sym.is_empty() {
            return Ok(None);
        }
        let id = format!("egui_doc::{sym}");
        let conn = self.lock_conn()?;
        conn.query_row(
            "SELECT points_json FROM drawings
             WHERE id = ?1 AND type = 'egui_charts_doc' AND COALESCE(visible, 1) != 0",
            params![id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| format!("failed to load egui drawings for '{sym}': {e}"))
    }

    pub fn migrate_legacy_kline_drawings_for_symbol(
        &self,
        symbol: &str,
    ) -> Result<Vec<MigratedLegacyDrawing>, String> {
        let sym = symbol.trim().to_ascii_uppercase();
        if sym.is_empty() {
            return Ok(Vec::new());
        }
        let conn = self.lock_conn()?;
        let mut stmt = conn
            .prepare(
                "SELECT id, type, symbol, points_json, COALESCE(lock, 0), COALESCE(visible, 1)
                 FROM drawings
                 WHERE UPPER(symbol) = ?1 AND type != 'egui_charts_doc'
                 ORDER BY created_at ASC",
            )
            .map_err(|e| format!("failed to prepare legacy drawings query: {e}"))?;

        let rows = stmt
            .query_map(params![sym], |row| {
                let raw_type: String = row.get(1)?;
                Ok((
                    row.get::<_, String>(0)?,
                    raw_type,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, i64>(4)? != 0,
                    row.get::<_, i64>(5)? != 0,
                ))
            })
            .map_err(|e| format!("failed to query legacy drawings: {e}"))?;

        let mut out = Vec::new();
        for row in rows {
            let (id, raw_type, row_sym, points_json, locked, visible) =
                row.map_err(|e| format!("failed to read legacy drawing row: {e}"))?;
            if let Some(egui_tool) = map_kline_drawing_tool(&raw_type) {
                out.push(MigratedLegacyDrawing {
                    id,
                    egui_tool: egui_tool.to_string(),
                    symbol: row_sym,
                    points_json,
                    locked,
                    visible,
                });
            }
        }
        Ok(out)
    }

    pub fn save_candle_cache(
        &self,
        symbol: &str,
        timeframe: &str,
        bars: &[serde_json::Value],
        source: &str,
    ) -> Result<(), String> {
        let sym = symbol.trim().to_ascii_uppercase();
        let tf = timeframe.trim();
        if sym.is_empty() || tf.is_empty() || bars.is_empty() {
            return Ok(());
        }
        let slice = &bars[bars.len().saturating_sub(300)..];
        let bars_json = serde_json::to_string(slice)
            .map_err(|e| format!("failed to serialize candle cache for '{sym}': {e}"))?;
        let src = if source.trim().is_empty() {
            "CACHE"
        } else {
            source.trim()
        };
        let now_ms = chrono::Utc::now().timestamp_millis();
        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT INTO candle_cache (symbol, timeframe, bars_json, source, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(symbol, timeframe) DO UPDATE SET
                bars_json = excluded.bars_json,
                source = excluded.source,
                updated_at = excluded.updated_at",
            params![sym, tf, bars_json, src, now_ms],
        )
        .map_err(|e| format!("failed to save candle cache for '{sym}' ({tf}): {e}"))?;
        conn.execute(
            "DELETE FROM candle_cache
             WHERE rowid NOT IN (
                 SELECT rowid FROM candle_cache ORDER BY updated_at DESC LIMIT 48
             )",
            [],
        )
        .map_err(|e| format!("failed to prune candle_cache: {e}"))?;
        Ok(())
    }

    pub fn load_candle_cache(
        &self,
        symbol: &str,
        timeframe: &str,
    ) -> Result<Option<CachedCandles>, String> {
        let sym = symbol.trim().to_ascii_uppercase();
        let tf = timeframe.trim();
        if sym.is_empty() || tf.is_empty() {
            return Ok(None);
        }
        let conn = self.lock_conn()?;
        let row: Option<(String, String, i64)> = conn
            .query_row(
                "SELECT bars_json, source, updated_at
                 FROM candle_cache
                 WHERE symbol = ?1 AND timeframe = ?2",
                params![sym, tf],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .map_err(|e| format!("failed to load candle cache for '{sym}' ({tf}): {e}"))?;
        let Some((bars_json, source, updated_at)) = row else {
            return Ok(None);
        };
        let Ok(bars) = serde_json::from_str::<Vec<serde_json::Value>>(&bars_json) else {
            return Ok(None);
        };
        if bars.is_empty() {
            return Ok(None);
        }
        Ok(Some(CachedCandles {
            symbol: sym,
            timeframe: tf.to_string(),
            bars,
            source,
            updated_at,
        }))
    }

    pub fn load_symbol_indicators(&self, symbol: &str) -> Result<Vec<StoredIndicator>, String> {
        let sym = symbol.trim().to_ascii_uppercase();
        if sym.is_empty() {
            return Ok(Vec::new());
        }
        let conn = self.lock_conn()?;
        let mut stmt = conn
            .prepare(
                "SELECT id, symbol, name, pane_id, calc_params_json, COALESCE(visible, 1), styles_json
                 FROM indicators
                 WHERE UPPER(symbol) = ?1
                 ORDER BY rowid ASC",
            )
            .map_err(|e| format!("failed to prepare load_symbol_indicators: {e}"))?;

        let rows = stmt
            .query_map(params![sym], |row| {
                Ok(StoredIndicator {
                    id: row.get(0)?,
                    symbol: row.get(1)?,
                    name: row.get(2)?,
                    pane_id: row.get(3)?,
                    calc_params_json: row.get(4)?,
                    visible: row.get::<_, i64>(5)? != 0,
                    styles_json: row.get(6)?,
                })
            })
            .map_err(|e| format!("failed to query indicators for '{sym}': {e}"))?;

        let mut items = Vec::new();
        for row in rows {
            items.push(row.map_err(|e| format!("failed to read indicator row: {e}"))?);
        }
        Ok(items)
    }

    pub fn save_symbol_indicators(
        &self,
        symbol: &str,
        items: &[StoredIndicator],
    ) -> Result<(), String> {
        let sym = symbol.trim().to_ascii_uppercase();
        if sym.is_empty() {
            return Err("symbol cannot be empty".to_string());
        }
        let mut conn = self.lock_conn()?;
        let tx = conn
            .transaction()
            .map_err(|e| format!("failed to start save_symbol_indicators tx: {e}"))?;
        tx.execute("DELETE FROM indicators WHERE UPPER(symbol) = ?1", params![sym])
            .map_err(|e| format!("failed to clear indicators for '{sym}': {e}"))?;
        for item in items {
            tx.execute(
                "INSERT INTO indicators (
                    id, symbol, name, pane_id, calc_params_json, visible, styles_json
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    item.id,
                    sym,
                    item.name,
                    item.pane_id,
                    item.calc_params_json,
                    if item.visible { 1i64 } else { 0i64 },
                    item.styles_json,
                ],
            )
            .map_err(|e| format!("failed to insert indicator '{}': {e}", item.id))?;
        }
        tx.commit()
            .map_err(|e| format!("failed to commit save_symbol_indicators: {e}"))
    }

    pub fn list_alerts(&self) -> Result<Vec<StoredAlert>, String> {
        let conn = self.lock_conn()?;
        let mut stmt = conn
            .prepare(
                "SELECT id, symbol, target_price, direction, COALESCE(triggered, 0),
                        note, created_at, triggered_at
                 FROM alerts
                 ORDER BY created_at DESC",
            )
            .map_err(|e| format!("failed to prepare list_alerts: {e}"))?;

        let rows = stmt
            .query_map([], |row| {
                Ok(StoredAlert {
                    id: row.get(0)?,
                    symbol: row.get(1)?,
                    target_price: row.get(2)?,
                    direction: row.get(3)?,
                    triggered: row.get::<_, i64>(4)? != 0,
                    note: row.get(5)?,
                    created_at: row.get(6)?,
                    triggered_at: row.get(7)?,
                })
            })
            .map_err(|e| format!("failed to query alerts: {e}"))?;

        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| format!("failed to read alert row: {e}"))?);
        }
        Ok(out)
    }

    pub fn upsert_alert(&self, alert: &StoredAlert) -> Result<(), String> {
        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT OR REPLACE INTO alerts (
                id, symbol, target_price, direction, triggered, note, created_at, triggered_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                alert.id,
                alert.symbol.trim().to_ascii_uppercase(),
                alert.target_price,
                alert.direction,
                if alert.triggered { 1i64 } else { 0i64 },
                alert.note,
                alert.created_at,
                alert.triggered_at,
            ],
        )
        .map_err(|e| format!("failed to upsert alert '{}': {e}", alert.id))?;
        Ok(())
    }

    pub fn delete_alert(&self, id: &str) -> Result<(), String> {
        let conn = self.lock_conn()?;
        conn.execute("DELETE FROM alerts WHERE id = ?1", params![id])
            .map_err(|e| format!("failed to delete alert '{id}': {e}"))?;
        Ok(())
    }

    pub fn mark_alert_triggered(&self, id: &str, triggered_at_ms: i64) -> Result<(), String> {
        let conn = self.lock_conn()?;
        conn.execute(
            "UPDATE alerts SET triggered = 1, triggered_at = ?2 WHERE id = ?1",
            params![id, triggered_at_ms],
        )
        .map_err(|e| format!("failed to mark alert '{id}' triggered: {e}"))?;
        Ok(())
    }

    pub fn load_paper_account(&self, id: &str) -> Result<Option<String>, String> {
        let conn = self.lock_conn()?;
        conn.query_row(
            "SELECT data_json FROM paper_accounts WHERE id = ?1",
            params![id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| format!("failed to load paper account '{id}': {e}"))
    }

    pub fn save_paper_account(&self, id: &str, data_json: &str) -> Result<(), String> {
        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT OR REPLACE INTO paper_accounts (id, data_json) VALUES (?1, ?2)",
            params![id, data_json],
        )
        .map_err(|e| format!("failed to save paper account '{id}': {e}"))?;
        Ok(())
    }

    pub fn list_chart_layouts(&self) -> Result<Vec<StoredChartLayout>, String> {
        let conn = self.lock_conn()?;
        let mut stmt = conn
            .prepare(
                "SELECT id, name, symbol, timeframe, chart_type, indicators_json, active_panel,
                        COALESCE(is_favorite, 0), description, created_at, updated_at
                 FROM chart_layouts
                 ORDER BY is_favorite DESC, updated_at DESC",
            )
            .map_err(|e| format!("failed to prepare list_chart_layouts: {e}"))?;

        let rows = stmt
            .query_map([], |row| {
                Ok(StoredChartLayout {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    symbol: row.get(2)?,
                    timeframe: row.get(3)?,
                    chart_type: row.get(4)?,
                    indicators_json: row.get(5)?,
                    active_panel: row.get(6)?,
                    is_favorite: row.get::<_, i64>(7)? != 0,
                    description: row.get(8)?,
                    created_at: row.get(9)?,
                    updated_at: row.get(10)?,
                })
            })
            .map_err(|e| format!("failed to query chart_layouts: {e}"))?;

        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| format!("failed to read chart_layout row: {e}"))?);
        }
        Ok(out)
    }

    pub fn upsert_chart_layout(&self, layout: &StoredChartLayout) -> Result<(), String> {
        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT OR REPLACE INTO chart_layouts (
                id, name, symbol, timeframe, chart_type, indicators_json,
                active_panel, is_favorite, description, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                layout.id,
                layout.name,
                layout.symbol.trim().to_ascii_uppercase(),
                layout.timeframe,
                layout.chart_type,
                layout.indicators_json,
                layout.active_panel,
                if layout.is_favorite { 1i64 } else { 0i64 },
                layout.description,
                layout.created_at,
                layout.updated_at,
            ],
        )
        .map_err(|e| format!("failed to upsert chart layout '{}': {e}", layout.id))?;
        Ok(())
    }

    pub fn delete_chart_layout(&self, id: &str) -> Result<(), String> {
        let conn = self.lock_conn()?;
        conn.execute("DELETE FROM chart_layouts WHERE id = ?1", params![id])
            .map_err(|e| format!("failed to delete chart layout '{id}': {e}"))?;
        Ok(())
    }

    pub(crate) fn with_conn<F, R>(&self, f: F) -> Result<R, String>
    where
        F: FnOnce(&mut Connection) -> Result<R, String>,
    {
        let mut conn = self.lock_conn()?;
        f(&mut conn)
    }

    fn lock_conn(&self) -> Result<MutexGuard<'_, Connection>, String> {
        self.conn
            .lock()
            .map_err(|_| "database connection mutex poisoned".to_string())
    }
}

/// Copies `legacy_path` to `dev_path` only if `legacy_path` starts with `SQLITE_MAGIC`
/// and the resulting copy passes `PRAGMA quick_check`. Never writes to `legacy_path`.
fn try_clone_valid_legacy(legacy_path: &Path, dev_path: &Path) {
    if !legacy_path.is_file() {
        return;
    }

    let Ok(mut file) = std::fs::File::open(legacy_path) else {
        return;
    };
    let mut header = [0u8; 16];
    if file.read_exact(&mut header).is_err() || &header != SQLITE_MAGIC {
        return;
    }
    drop(file);

    if std::fs::copy(legacy_path, dev_path).is_err() {
        let _ = std::fs::remove_file(dev_path);
        return;
    }

    if !validate_sqlite_copy(dev_path) {
        let _ = std::fs::remove_file(dev_path);
    }
}

fn validate_sqlite_copy(path: &Path) -> bool {
    let Ok(conn) = Connection::open(path) else {
        return false;
    };
    let Ok(mut stmt) = conn.prepare("PRAGMA quick_check;") else {
        return false;
    };
    let Ok(rows) = stmt.query_map([], |row| row.get::<_, String>(0)) else {
        return false;
    };

    let mut saw_ok = false;
    for row in rows {
        match row {
            Ok(val) if val.eq_ignore_ascii_case("ok") => saw_ok = true,
            _ => return false,
        }
    }
    saw_ok
}

fn run_migrations(conn: &mut Connection) -> Result<(), String> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_version (
            version INTEGER PRIMARY KEY
         );",
    )
    .map_err(|e| format!("failed to create schema_version table: {e}"))?;

    let current_version: i64 = conn
        .query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_version",
            [],
            |row| row.get(0),
        )
        .map_err(|e| format!("failed to read current schema_version: {e}"))?;

    if current_version < 1 {
        migrate_v1(conn)?;
    }
    if current_version < 2 {
        migrate_v2(conn)?;
    }
    if current_version < 3 {
        migrate_v3(conn)?;
    }
    if current_version < 4 {
        migrate_v4(conn)?;
    }
    if current_version < 5 {
        migrate_v5(conn)?;
    }
    if current_version < 6 {
        migrate_v6(conn)?;
    }
    if current_version < 7 {
        migrate_v7(conn)?;
    }
    if current_version < 8 {
        migrate_v8(conn)?;
    }

    Ok(())
}

fn map_kline_drawing_tool(raw_type: &str) -> Option<&'static str> {
    match raw_type.trim().to_ascii_lowercase().as_str() {
        "segment" | "straightline" | "trendline" => Some("TrendLine"),
        "rayline" | "ray" => Some("Ray"),
        "horizontalstraightline" | "horizontalsegment" | "priceline" | "horizontalline" => {
            Some("HorizontalLine")
        }
        "verticalstraightline" | "verticalline" => Some("VerticalLine"),
        "parallelstraightline" | "parallelchannel" => Some("ParallelChannel"),
        "fibonacciline" | "fibonacciretracement" => Some("FibonacciRetracement"),
        "rect" | "rectangle" => Some("Rect"),
        "simpleannotation" | "text" | "textlabel" => Some("TextLabel"),
        _ => None,
    }
}

fn normalize_legacy_indicator_name(raw: &str) -> String {
    match raw.trim().to_ascii_uppercase().as_str() {
        "BOLL" => "Bollinger Bands".to_string(),
        "VOL" => "Volume".to_string(),
        _ => raw.trim().to_string(),
    }
}

fn table_has_column(
    tx: &rusqlite::Transaction<'_>,
    table: &str,
    column: &str,
) -> Result<bool, String> {
    if !matches!(table, "user_profile" | "drawings" | "indicators") {
        return Err(format!("unsupported table '{table}' in column check"));
    }
    let sql = format!("PRAGMA table_info({table})");
    let mut stmt = tx
        .prepare(&sql)
        .map_err(|e| format!("failed to inspect {table} columns: {e}"))?;
    let mut rows = stmt
        .query([])
        .map_err(|e| format!("failed to read {table} table_info: {e}"))?;
    while let Some(row) = rows
        .next()
        .map_err(|e| format!("failed to step {table} table_info: {e}"))?
    {
        let name: String = row
            .get(1)
            .map_err(|e| format!("failed to read column name in {table}: {e}"))?;
        if name == column {
            return Ok(true);
        }
    }
    Ok(false)
}

fn set_schema_version(tx: &rusqlite::Transaction<'_>, version: i64) -> Result<(), String> {
    tx.execute("DELETE FROM schema_version", [])
        .map_err(|e| format!("failed to clear schema_version for v{version}: {e}"))?;
    tx.execute(
        "INSERT INTO schema_version (version) VALUES (?1)",
        params![version],
    )
    .map_err(|e| format!("failed to set schema_version to v{version}: {e}"))?;
    Ok(())
}

fn migrate_v1(conn: &mut Connection) -> Result<(), String> {
    let tx = conn
        .transaction()
        .map_err(|e| format!("failed to start v1 migration transaction: {e}"))?;

    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS drawings (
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
        );",
    )
    .map_err(|e| format!("failed to execute v1 schema migration: {e}"))?;

    let wl_count: i64 = tx
        .query_row("SELECT count(*) FROM watchlists", [], |row| row.get(0))
        .map_err(|e| format!("failed to count watchlists: {e}"))?;
    if wl_count == 0 {
        tx.execute(
            "INSERT INTO watchlists (id, name, symbols_json) VALUES (?1, ?2, ?3)",
            params!["default", "My Watchlist", "[]"],
        )
        .map_err(|e| format!("failed to seed default watchlist: {e}"))?;
    }

    set_schema_version(&tx, 1)?;
    tx.commit()
        .map_err(|e| format!("failed to commit v1 migration: {e}"))
}

fn migrate_v2(conn: &mut Connection) -> Result<(), String> {
    let tx = conn
        .transaction()
        .map_err(|e| format!("failed to start v2 migration transaction: {e}"))?;

    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS chart_layouts (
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

        CREATE INDEX IF NOT EXISTS idx_chart_layouts_updated ON chart_layouts (updated_at DESC);",
    )
    .map_err(|e| format!("failed to execute v2 schema migration: {e}"))?;

    let layout_count: i64 = tx
        .query_row("SELECT count(*) FROM chart_layouts", [], |row| row.get(0))
        .map_err(|e| format!("failed to count chart_layouts: {e}"))?;
    if layout_count == 0 {
        let now_ms = chrono::Utc::now().timestamp_millis();
        let default_indicators = serde_json::json!([
            {
                "id": "default_ema_20",
                "name": "EMA",
                "paneId": "candle_pane",
                "calcParams": [20],
                "visible": true
            },
            {
                "id": "default_rsi_14",
                "name": "RSI",
                "paneId": "pane_rsi",
                "calcParams": [14],
                "visible": true
            }
        ])
        .to_string();

        tx.execute(
            "INSERT INTO chart_layouts (
                id, name, symbol, timeframe, chart_type, indicators_json,
                active_panel, is_favorite, description, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                "layout_live_main",
                "Live Chart Setup",
                "",
                "1h",
                "candle_solid",
                default_indicators,
                "watchlist",
                1i64,
                "Live provider chart with EMA and RSI",
                now_ms,
                now_ms,
            ],
        )
        .map_err(|e| format!("failed to seed default chart_layout: {e}"))?;
    }

    set_schema_version(&tx, 2)?;
    tx.commit()
        .map_err(|e| format!("failed to commit v2 migration: {e}"))
}

fn migrate_v3(conn: &mut Connection) -> Result<(), String> {
    let tx = conn
        .transaction()
        .map_err(|e| format!("failed to start v3 migration transaction: {e}"))?;

    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS user_profile (
            id TEXT PRIMARY KEY,
            email TEXT,
            name TEXT,
            avatar_url TEXT,
            plan TEXT DEFAULT 'enterprise',
            updated_at INTEGER NOT NULL
        );",
    )
    .map_err(|e| format!("failed to execute v3 schema migration: {e}"))?;

    set_schema_version(&tx, 3)?;
    tx.commit()
        .map_err(|e| format!("failed to commit v3 migration: {e}"))
}

fn migrate_v4(conn: &mut Connection) -> Result<(), String> {
    let tx = conn
        .transaction()
        .map_err(|e| format!("failed to start v4 migration transaction: {e}"))?;

    let has_plan_column = {
        let mut stmt = tx
            .prepare("PRAGMA table_info(user_profile)")
            .map_err(|e| format!("failed to inspect user_profile columns: {e}"))?;
        let mut rows = stmt
            .query([])
            .map_err(|e| format!("failed to read user_profile table_info: {e}"))?;
        let mut found = false;
        while let Some(row) = rows
            .next()
            .map_err(|e| format!("failed to step user_profile table_info: {e}"))?
        {
            let name: String = row
                .get(1)
                .map_err(|e| format!("failed to read column name: {e}"))?;
            if name == "plan" {
                found = true;
                break;
            }
        }
        found
    };

    if !has_plan_column {
        tx.execute(
            "ALTER TABLE user_profile ADD COLUMN plan TEXT DEFAULT 'enterprise'",
            [],
        )
        .map_err(|e| format!("failed to add plan column to user_profile: {e}"))?;
    }

    set_schema_version(&tx, 4)?;
    tx.commit()
        .map_err(|e| format!("failed to commit v4 migration: {e}"))
}

fn migrate_v5(conn: &mut Connection) -> Result<(), String> {
    let tx = conn
        .transaction()
        .map_err(|e| format!("failed to start v5 migration transaction: {e}"))?;

    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS market_memory_episodes (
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

        CREATE INDEX IF NOT EXISTS idx_market_memory_symbol ON market_memory_episodes (symbol, created_at DESC);",
    )
    .map_err(|e| format!("failed to execute v5 schema migration: {e}"))?;

    set_schema_version(&tx, 5)?;
    tx.commit()
        .map_err(|e| format!("failed to commit v5 migration: {e}"))
}

fn migrate_v6(conn: &mut Connection) -> Result<(), String> {
    let tx = conn
        .transaction()
        .map_err(|e| format!("failed to start v6 migration transaction: {e}"))?;

    if !table_has_column(&tx, "drawings", "legacy_payload_json")? {
        tx.execute(
            "ALTER TABLE drawings ADD COLUMN legacy_payload_json TEXT",
            [],
        )
        .map_err(|e| format!("failed to add legacy_payload_json to drawings: {e}"))?;
    }
    if !table_has_column(&tx, "indicators", "legacy_payload_json")? {
        tx.execute(
            "ALTER TABLE indicators ADD COLUMN legacy_payload_json TEXT",
            [],
        )
        .map_err(|e| format!("failed to add legacy_payload_json to indicators: {e}"))?;
    }

    {
        let mut stmt = tx
            .prepare(
                "SELECT id, type, symbol, timeframe, points_json, style_json,
                        COALESCE(lock, 0), COALESCE(visible, 1), created_at, updated_at
                 FROM drawings
                 WHERE type != 'egui_charts_doc' AND legacy_payload_json IS NULL",
            )
            .map_err(|e| format!("failed to query legacy drawings in v6 migration: {e}"))?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, Option<String>>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                    row.get::<_, i64>(6)?,
                    row.get::<_, i64>(7)?,
                    row.get::<_, i64>(8)?,
                    row.get::<_, i64>(9)?,
                ))
            })
            .map_err(|e| format!("failed to map legacy drawings in v6 migration: {e}"))?;

        let mut updates = Vec::new();
        for row in rows {
            let (id, typ, sym, tf, pts, style, lock, visible, created, updated) =
                row.map_err(|e| format!("failed to read drawing row in v6 migration: {e}"))?;
            let raw = serde_json::json!({
                "id": id,
                "type": typ,
                "symbol": sym,
                "timeframe": tf,
                "points_json": pts,
                "style_json": style,
                "lock": lock,
                "visible": visible,
                "created_at": created,
                "updated_at": updated,
            })
            .to_string();
            updates.push((raw, id));
        }
        drop(stmt);
        for (raw, id) in updates {
            tx.execute(
                "UPDATE drawings SET legacy_payload_json = ?1 WHERE id = ?2",
                params![raw, id],
            )
            .map_err(|e| format!("failed to archive legacy drawing '{id}': {e}"))?;
        }
    }

    {
        let mut stmt = tx
            .prepare(
                "SELECT id, symbol, name, pane_id, calc_params_json,
                        COALESCE(visible, 1), styles_json
                 FROM indicators
                 WHERE legacy_payload_json IS NULL",
            )
            .map_err(|e| format!("failed to query legacy indicators in v6 migration: {e}"))?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, i64>(5)?,
                    row.get::<_, Option<String>>(6)?,
                ))
            })
            .map_err(|e| format!("failed to map legacy indicators in v6 migration: {e}"))?;

        let mut updates = Vec::new();
        for row in rows {
            let (id, sym, name, pane_id, params_json, visible, styles_json) =
                row.map_err(|e| format!("failed to read indicator row in v6 migration: {e}"))?;
            let raw = serde_json::json!({
                "id": id,
                "symbol": sym,
                "name": name,
                "pane_id": pane_id,
                "calc_params_json": params_json,
                "visible": visible,
                "styles_json": styles_json,
            })
            .to_string();
            let normalized = normalize_legacy_indicator_name(&name);
            updates.push((raw, normalized, id));
        }
        drop(stmt);
        for (raw, normalized, id) in updates {
            tx.execute(
                "UPDATE indicators SET legacy_payload_json = ?1, name = ?2 WHERE id = ?3",
                params![raw, normalized, id],
            )
            .map_err(|e| format!("failed to archive legacy indicator '{id}': {e}"))?;
        }
    }

    set_schema_version(&tx, 6)?;
    tx.commit()
        .map_err(|e| format!("failed to commit v6 migration: {e}"))
}

fn migrate_v7(conn: &mut Connection) -> Result<(), String> {
    let tx = conn
        .transaction()
        .map_err(|e| format!("failed to start v7 migration transaction: {e}"))?;

    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS candle_cache (
            symbol TEXT NOT NULL,
            timeframe TEXT NOT NULL,
            bars_json TEXT NOT NULL,
            source TEXT NOT NULL DEFAULT 'CACHE',
            updated_at INTEGER NOT NULL,
            PRIMARY KEY (symbol, timeframe)
        );

        CREATE INDEX IF NOT EXISTS idx_candle_cache_updated
            ON candle_cache (updated_at DESC);",
    )
    .map_err(|e| format!("failed to execute v7 candle_cache migration: {e}"))?;

    set_schema_version(&tx, 7)?;
    tx.commit()
        .map_err(|e| format!("failed to commit v7 migration: {e}"))
}

fn migrate_v8(conn: &mut Connection) -> Result<(), String> {
    let tx = conn
        .transaction()
        .map_err(|e| format!("failed to start v8 migration transaction: {e}"))?;

    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS econ_datasets (
            account_scope TEXT NOT NULL DEFAULT 'public',
            dataset_id TEXT NOT NULL,
            provider_id TEXT NOT NULL,
            title TEXT NOT NULL,
            schema_version INTEGER NOT NULL DEFAULT 1,
            dataset_version INTEGER NOT NULL DEFAULT 0,
            latest_seq INTEGER NOT NULL DEFAULT 0,
            observation_count INTEGER NOT NULL DEFAULT 0,
            checksum_sha256 TEXT NOT NULL DEFAULT '',
            frequency TEXT NOT NULL,
            license_name TEXT NOT NULL,
            attribution_text TEXT NOT NULL,
            delay_disclosure TEXT NOT NULL,
            last_modified_at TEXT,
            size_bytes INTEGER NOT NULL DEFAULT 0,
            updated_at TEXT NOT NULL,
            PRIMARY KEY (account_scope, dataset_id)
        );

        CREATE TABLE IF NOT EXISTS econ_observations (
            account_scope TEXT NOT NULL DEFAULT 'public',
            obs_id TEXT NOT NULL,
            dataset_id TEXT NOT NULL,
            country_iso3 TEXT NOT NULL,
            region_code TEXT,
            indicator_code TEXT NOT NULL,
            observation_date TEXT NOT NULL,
            publication_date TEXT,
            revision_date TEXT,
            value REAL,
            currency TEXT,
            unit TEXT NOT NULL,
            frequency TEXT NOT NULL,
            seasonal_adjustment TEXT NOT NULL,
            quality TEXT NOT NULL,
            source_attribution TEXT NOT NULL,
            dataset_version INTEGER NOT NULL DEFAULT 0,
            updated_at TEXT NOT NULL,
            PRIMARY KEY (account_scope, obs_id)
        );
        CREATE INDEX IF NOT EXISTS idx_econ_obs_lookup
            ON econ_observations (account_scope, dataset_id, indicator_code, country_iso3, observation_date);
        CREATE INDEX IF NOT EXISTS idx_econ_obs_pubdate
            ON econ_observations (account_scope, publication_date);

        CREATE TABLE IF NOT EXISTS econ_revisions (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            account_scope TEXT NOT NULL DEFAULT 'public',
            obs_id TEXT NOT NULL,
            dataset_id TEXT NOT NULL,
            previous_value REAL,
            new_value REAL,
            revised_at TEXT NOT NULL,
            previous_version INTEGER NOT NULL,
            new_version INTEGER NOT NULL
        );

        CREATE TABLE IF NOT EXISTS econ_sync_meta (
            account_scope TEXT NOT NULL DEFAULT 'public',
            dataset_id TEXT NOT NULL,
            local_version INTEGER NOT NULL DEFAULT 0,
            local_seq INTEGER NOT NULL DEFAULT 0,
            last_synced_at TEXT,
            pinned INTEGER NOT NULL DEFAULT 0,
            checksum_sha256 TEXT NOT NULL DEFAULT '',
            PRIMARY KEY (account_scope, dataset_id)
        );

        CREATE TABLE IF NOT EXISTS econ_blobs (
            account_scope TEXT NOT NULL DEFAULT 'public',
            blob_key TEXT NOT NULL,
            codec INTEGER NOT NULL DEFAULT 0,
            payload BLOB NOT NULL,
            checksum_sha256 TEXT NOT NULL,
            uncompressed_bytes INTEGER NOT NULL DEFAULT 0,
            updated_at TEXT NOT NULL,
            PRIMARY KEY (account_scope, blob_key)
        );",
    )
    .map_err(|e| format!("failed to execute v8 economic intelligence migration: {e}"))?;

    set_schema_version(&tx, 8)?;
    tx.commit()
        .map_err(|e| format!("failed to commit v8 migration: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    struct TempDirGuard {
        path: PathBuf,
    }

    impl TempDirGuard {
        fn new(prefix: &str) -> Self {
            let path = std::env::temp_dir().join(format!("{prefix}-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&path).expect("create temp test dir");
            Self { path }
        }

        fn paths(&self) -> AppPaths {
            AppPaths::from_data_dir(self.path.clone())
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn fresh_db_creates_all_16_tables_and_reaches_schema_version_8() {
        let dir = TempDirGuard::new("orca-db-fresh");
        let paths = dir.paths();
        let db = Database::open_isolated(&paths).expect("open_isolated should succeed");

        assert_eq!(db.schema_version().expect("schema_version"), 8);

        let tables = db.list_tables().expect("list_tables");
        let expected_tables = [
            "alerts",
            "candle_cache",
            "chart_layouts",
            "chart_settings",
            "drawings",
            "econ_blobs",
            "econ_datasets",
            "econ_observations",
            "econ_revisions",
            "econ_sync_meta",
            "indicators",
            "market_memory_episodes",
            "paper_accounts",
            "schema_version",
            "user_profile",
            "watchlists",
        ];
        for table in expected_tables {
            assert!(
                tables.iter().any(|t| t == table),
                "missing table {table} in {tables:?}"
            );
        }
        assert_eq!(
            tables.len(),
            16,
            "expected exactly 16 tables, got {tables:?}"
        );

        let conn = db.conn.lock().expect("lock db");
        let (wl_name, wl_symbols): (String, String) = conn
            .query_row(
                "SELECT name, symbols_json FROM watchlists WHERE id = 'default'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .expect("default watchlist row should exist");
        assert_eq!(wl_name, "My Watchlist");
        assert_eq!(wl_symbols, "[]");

        let (layout_name, timeframe, chart_type, active_panel, is_favorite): (
            String,
            String,
            String,
            Option<String>,
            i64,
        ) = conn
            .query_row(
                "SELECT name, timeframe, chart_type, active_panel, is_favorite FROM chart_layouts WHERE id = 'layout_live_main'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
            )
            .expect("layout_live_main starter row should exist");
        assert_eq!(layout_name, "Live Chart Setup");
        assert_eq!(timeframe, "1h");
        assert_eq!(chart_type, "candle_solid");
        assert_eq!(active_panel.as_deref(), Some("watchlist"));
        assert_eq!(is_favorite, 1);
    }

    #[test]
    fn open_isolated_copies_valid_legacy_db_without_modifying_legacy() {
        let dir = TempDirGuard::new("orca-db-legacy-copy");
        let paths = dir.paths();

        {
            let legacy_conn =
                Connection::open(paths.legacy_db_path()).expect("create valid legacy db");
            legacy_conn
                .execute_batch(
                    "CREATE TABLE chart_settings (key TEXT PRIMARY KEY, value_json TEXT NOT NULL);",
                )
                .expect("create legacy chart_settings");
            legacy_conn
                .execute(
                    "INSERT INTO chart_settings (key, value_json) VALUES (?1, ?2)",
                    ("legacy_pref", "\"enabled\""),
                )
                .expect("insert legacy setting");
        }

        let legacy_bytes_before =
            std::fs::read(paths.legacy_db_path()).expect("read legacy db bytes before");

        let db = Database::open_isolated(&paths).expect("open_isolated should succeed");
        assert_eq!(db.schema_version().expect("schema_version"), 8);
        assert_eq!(
            db.get_setting("legacy_pref").expect("get legacy_pref"),
            Some("\"enabled\"".to_string())
        );

        db.set_setting("dev_only_key", "\"dev_value\"")
            .expect("set dev_only_key");
        assert_eq!(
            db.get_setting("dev_only_key").expect("get dev_only_key"),
            Some("\"dev_value\"".to_string())
        );

        let legacy_bytes_after =
            std::fs::read(paths.legacy_db_path()).expect("read legacy db bytes after");
        assert_eq!(
            legacy_bytes_before, legacy_bytes_after,
            "legacy db must remain byte-for-byte untouched"
        );

        let legacy_wal = PathBuf::from(format!("{}-wal", paths.legacy_db_path().display()));
        assert!(
            !legacy_wal.exists(),
            "legacy db must not have a -wal sidecar at {}",
            legacy_wal.display()
        );
        assert!(paths.dev_db_path().exists(), "dev db should exist");
    }

    #[test]
    fn open_isolated_handles_corrupted_legacy_db_safely() {
        // Case 1: Invalid header bytes
        let dir = TempDirGuard::new("orca-db-corrupt-header");
        let paths = dir.paths();
        let bad_bytes = b"NOT A SQLITE DB";
        std::fs::write(paths.legacy_db_path(), bad_bytes).expect("write corrupt legacy db");

        let db = Database::open_isolated(&paths)
            .expect("open_isolated should recover cleanly from corrupt legacy header");
        assert_eq!(db.schema_version().expect("schema_version"), 8);
        assert_eq!(
            std::fs::read(paths.legacy_db_path()).expect("read legacy db"),
            bad_bytes,
            "corrupt legacy db must not be overwritten"
        );
        drop(db);

        // Case 2: Valid SQLite magic header followed by corrupted payload (fails quick_check)
        let dir2 = TempDirGuard::new("orca-db-corrupt-body");
        let paths2 = dir2.paths();
        let mut fake_sqlite = Vec::from(*SQLITE_MAGIC);
        fake_sqlite.extend_from_slice(&[0xFFu8; 4096]);
        std::fs::write(paths2.legacy_db_path(), &fake_sqlite)
            .expect("write corrupt-body legacy db");

        let db2 = Database::open_isolated(&paths2)
            .expect("open_isolated should recover cleanly when quick_check fails");
        assert_eq!(db2.schema_version().expect("schema_version"), 8);
        assert_eq!(
            std::fs::read(paths2.legacy_db_path()).expect("read corrupt-body legacy db"),
            fake_sqlite,
            "corrupt-body legacy db must not be overwritten"
        );
    }

    #[test]
    fn settings_roundtrip_persists_across_reopen() {
        let dir = TempDirGuard::new("orca-db-roundtrip");
        let paths = dir.paths();

        {
            let db = Database::open_isolated(&paths).expect("initial open_isolated");
            assert_eq!(db.get_setting("orca_theme").expect("missing key"), None);
            db.set_setting("orca_theme", "\"midnight\"")
                .expect("set orca_theme");
            db.set_setting("orca_theme", "\"obsidian\"")
                .expect("update orca_theme");
        }

        let reopened = Database::open_isolated(&paths).expect("reopen_isolated");
        assert_eq!(
            reopened.get_setting("orca_theme").expect("get orca_theme"),
            Some("\"obsidian\"".to_string())
        );
    }

    #[test]
    fn migrate_v5_to_v6_archives_legacy_kline_drawings_and_maps_core_tools() {
        let dir = TempDirGuard::new("orca-db-v5-to-v6");
        let v5_path = dir.path.join("manual-v5.db");
        {
            let mut conn = Connection::open(&v5_path).expect("open manual v5");
            conn.execute_batch(
                "CREATE TABLE schema_version (version INTEGER PRIMARY KEY);",
            )
            .unwrap();
            migrate_v1(&mut conn).unwrap();
            migrate_v2(&mut conn).unwrap();
            migrate_v3(&mut conn).unwrap();
            migrate_v4(&mut conn).unwrap();
            migrate_v5(&mut conn).unwrap();
            conn.execute(
                "INSERT INTO drawings (id, type, symbol, timeframe, points_json, style_json, lock, visible, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, 1, 100, 100)",
                params![
                    "kline-1",
                    "horizontalStraightLine",
                    "BTCUSDT_PERP",
                    "5m",
                    r#"[{"timestamp":1700000000000,"value":95000.0}]"#,
                    r##"{"line":{"color":"#ff9e32"}}"##,
                ],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO indicators (id, symbol, name, pane_id, calc_params_json, visible, styles_json)
                 VALUES (?1, ?2, ?3, ?4, ?5, 1, NULL)",
                params!["ind-1", "BTCUSDT_PERP", "BOLL", "candle_pane", "[20,2]"],
            )
            .unwrap();
        }

        let db = Database::open_at(&v5_path).expect("upgrade v5 -> v8");
        assert_eq!(db.schema_version().expect("schema_version"), 8);
        let tables = db.list_tables().expect("tables");
        assert_eq!(tables.len(), 16);
        assert!(tables.iter().any(|t| t == "econ_blobs"));

        let migrated = db
            .migrate_legacy_kline_drawings_for_symbol("btcusdt_perp")
            .expect("migrate legacy drawings");
        assert_eq!(migrated.len(), 1);
        assert_eq!(migrated[0].egui_tool, "HorizontalLine");
        assert!(migrated[0].locked);

        let inds = db.load_symbol_indicators("BTCUSDT_PERP").expect("load indicators");
        assert_eq!(inds.len(), 1);
        assert_eq!(inds[0].name, "Bollinger Bands");

        let conn = db.conn.lock().expect("lock db");
        let archived_drawing: Option<String> = conn
            .query_row(
                "SELECT legacy_payload_json FROM drawings WHERE id = 'kline-1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(archived_drawing.as_deref().is_some_and(|s| s.contains("horizontalStraightLine")));

        let archived_ind: Option<String> = conn
            .query_row(
                "SELECT legacy_payload_json FROM indicators WHERE id = 'ind-1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(archived_ind.as_deref().is_some_and(|s| s.contains("BOLL")));
    }

    #[test]
    fn db_crud_roundtrips_drawings_indicators_alerts_paper_account_and_layouts() {
        let dir = TempDirGuard::new("orca-db-crud");
        let db = Database::open_isolated(&dir.paths()).expect("open isolated");
        assert_eq!(db.schema_version().expect("v8"), 8);

        db.save_egui_drawings_json("BTCUSDT_PERP", r#"{"drawings":[1]}"#)
            .expect("save drawings");
        assert_eq!(
            db.load_egui_drawings_json("btcusdt_perp").expect("load drawings"),
            Some(r#"{"drawings":[1]}"#.to_string())
        );

        let indicators = vec![StoredIndicator {
            id: "s1".to_string(),
            symbol: "BTCUSDT_PERP".to_string(),
            name: "RSI".to_string(),
            pane_id: "pane_rsi".to_string(),
            calc_params_json: "[14]".to_string(),
            visible: true,
            styles_json: None,
        }];
        db.save_symbol_indicators("BTCUSDT_PERP", &indicators)
            .expect("save indicators");
        assert_eq!(
            db.load_symbol_indicators("BTCUSDT_PERP").expect("load indicators"),
            indicators
        );

        let alert = StoredAlert {
            id: "a1".to_string(),
            symbol: "XAUUSD".to_string(),
            target_price: 2700.0,
            direction: "above".to_string(),
            triggered: false,
            note: Some("Breakout".to_string()),
            created_at: 1000,
            triggered_at: None,
        };
        db.upsert_alert(&alert).expect("upsert alert");
        assert_eq!(db.list_alerts().expect("list alerts").len(), 1);
        db.mark_alert_triggered("a1", 2000).expect("trigger alert");
        let after = db.list_alerts().expect("list triggered");
        assert!(after[0].triggered);
        assert_eq!(after[0].triggered_at, Some(2000));
        db.delete_alert("a1").expect("delete alert");
        assert!(db.list_alerts().expect("empty alerts").is_empty());

        db.save_paper_account("default", r#"{"balance":100000.0}"#)
            .expect("save paper");
        assert_eq!(
            db.load_paper_account("default").expect("load paper"),
            Some(r#"{"balance":100000.0}"#.to_string())
        );

        let layout = StoredChartLayout {
            id: "lay-1".to_string(),
            name: "Scalp 5M".to_string(),
            symbol: "BTCUSDT_PERP".to_string(),
            timeframe: "5".to_string(),
            chart_type: "Candles".to_string(),
            indicators_json: r#"["EMA","RSI"]"#.to_string(),
            active_panel: Some("piascript".to_string()),
            is_favorite: true,
            description: Some("Fast momentum".to_string()),
            created_at: 1000,
            updated_at: 1000,
        };
        db.upsert_chart_layout(&layout).expect("upsert layout");
        let layouts = db.list_chart_layouts().expect("list layouts");
        assert!(layouts.iter().any(|l| l.id == "lay-1" && l.is_favorite));
        db.delete_chart_layout("lay-1").expect("delete layout");
        assert!(!db.list_chart_layouts().expect("list after delete").iter().any(|l| l.id == "lay-1"));
    }

    #[test]
    fn takeover_legacy_with_backup_creates_backup_once_and_preserves_data() {
        let dir = TempDirGuard::new("orca-db-takeover");
        let paths = dir.paths();
        paths.ensure_dirs().unwrap();
        let legacy_path = paths.legacy_db_path();

        {
            let legacy = Database::open_at(&legacy_path).expect("seed legacy db");
            legacy
                .set_setting("legacy_pref", r#"{"ok":true}"#)
                .expect("write setting");
        }

        let db = Database::takeover_legacy_with_backup(&paths).expect("takeover");
        let backup_path = legacy_path.with_extension("db.pre-egui.bak");
        assert!(backup_path.is_file(), "expected backup at {:?}", backup_path);
        assert_eq!(
            db.get_setting("legacy_pref").expect("read setting"),
            Some(r#"{"ok":true}"#.to_string())
        );

        db.set_setting("after_takeover", "1").expect("write new setting");
        drop(db);

        let _db2 = Database::takeover_legacy_with_backup(&paths).expect("second takeover");
        let backup_db = Database::open_at(&backup_path).expect("open backup");
        assert_eq!(backup_db.get_setting("after_takeover").unwrap(), None);
    }

    #[test]
    fn candle_cache_roundtrips_caps_bars_and_evicts_oldest() {
        let dir = TempDirGuard::new("orca-db-candle-cache");
        let db = Database::open_isolated(&dir.paths()).expect("open isolated");

        let bars_350: Vec<serde_json::Value> = (0..350)
            .map(|i| {
                serde_json::json!({
                    "time": 1_700_000_000 + i * 900,
                    "open": 100.0 + i as f64,
                    "high": 102.0 + i as f64,
                    "low": 99.0 + i as f64,
                    "close": 101.0 + i as f64,
                    "volume": 10.0,
                })
            })
            .collect();
        db.save_candle_cache("xauusd", "15", &bars_350, "PIA")
            .expect("save candle cache");
        let loaded = db
            .load_candle_cache("XAUUSD", "15")
            .expect("load candle cache")
            .expect("cache hit");
        assert_eq!(loaded.bars.len(), 300);
        assert_eq!(loaded.source, "PIA");
        assert_eq!(loaded.bars[0]["time"], serde_json::json!(1_700_000_000 + 50 * 900));

        // Insert 55 distinct pairs and confirm pruning caps table at 48 rows
        for idx in 0..55 {
            let sym = format!("SYM{idx}");
            let sample = vec![serde_json::json!({
                "time": 1_700_000_000 + idx,
                "open": 1.0,
                "high": 2.0,
                "low": 0.5,
                "close": 1.5,
                "volume": 5.0,
            })];
            db.save_candle_cache(&sym, "15", &sample, "PIA")
                .expect("save pair");
        }
        let conn = db.lock_conn().expect("lock db");
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM candle_cache", [], |r| r.get(0))
            .expect("count candle_cache");
        assert_eq!(count, 48);
    }
}
