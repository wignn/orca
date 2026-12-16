use std::io::Read;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use rusqlite::{params, Connection, OptionalExtension};

use crate::paths::AppPaths;

/// Standard 16-byte SQLite database file header magic.
pub const SQLITE_MAGIC: &[u8; 16] = b"SQLite format 3\0";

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

    Ok(())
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
    fn fresh_db_creates_all_10_tables_and_reaches_schema_version_5() {
        let dir = TempDirGuard::new("orca-db-fresh");
        let paths = dir.paths();
        let db = Database::open_isolated(&paths).expect("open_isolated should succeed");

        assert_eq!(db.schema_version().expect("schema_version"), 5);

        let tables = db.list_tables().expect("list_tables");
        let expected_tables = [
            "alerts",
            "chart_layouts",
            "chart_settings",
            "drawings",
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
        assert_eq!(tables.len(), 10, "expected exactly 10 tables, got {tables:?}");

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
        assert_eq!(db.schema_version().expect("schema_version"), 5);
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
        assert_eq!(db.schema_version().expect("schema_version"), 5);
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
        assert_eq!(db2.schema_version().expect("schema_version"), 5);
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
}
