use std::path::{Path, PathBuf};

const APP_IDENTIFIER: &str = "dev.wign.orca.enterprise";
const LEGACY_DB_FILENAME: &str = "pia-terminal.db";
const DEV_DB_FILENAME: &str = "pia-terminal-egui.db";

/// Cross-OS application data and database paths compatible with legacy Tauri locations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppPaths {
    app_data_dir: PathBuf,
}

impl AppPaths {
    /// Resolves the application data directory.
    ///
    /// Honors non-empty `ORCA_DATA_DIR` if set; otherwise uses `<data_dir>/dev.wign.orca.enterprise`
    /// via `directories::BaseDirs::new().data_dir()` to match Tauri's `%APPDATA%` / `$XDG_DATA_HOME` path.
    pub fn resolve() -> Result<Self, String> {
        if let Some(override_dir) = std::env::var_os("ORCA_DATA_DIR") {
            let path = PathBuf::from(override_dir);
            if !path.as_os_str().is_empty() {
                return Ok(Self::from_data_dir(path));
            }
        }

        let base_dirs = directories::BaseDirs::new()
            .ok_or_else(|| "unable to determine user data directory".to_string())?;
        Ok(Self::from_data_dir(base_dirs.data_dir().join(APP_IDENTIFIER)))
    }

    /// Constructs `AppPaths` rooted at an explicit data directory.
    pub fn from_data_dir(dir: PathBuf) -> Self {
        Self { app_data_dir: dir }
    }

    /// Returns the root application data directory.
    pub fn app_data_dir(&self) -> &Path {
        &self.app_data_dir
    }

    /// Returns the legacy Tauri/sql.js database path (`pia-terminal.db`).
    pub fn legacy_db_path(&self) -> PathBuf {
        self.app_data_dir.join(LEGACY_DB_FILENAME)
    }

    /// Returns the isolated egui development database path (`pia-terminal-egui.db`).
    pub fn dev_db_path(&self) -> PathBuf {
        self.app_data_dir.join(DEV_DB_FILENAME)
    }

    /// Creates the application data directory if it does not already exist.
    pub fn ensure_dirs(&self) -> Result<(), String> {
        std::fs::create_dir_all(&self.app_data_dir).map_err(|e| {
            format!(
                "failed to create app data directory {}: {e}",
                self.app_data_dir.display()
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_legacy_and_isolated_dev_db_paths() {
        let base = PathBuf::from("/tmp/orca-test-data");
        let paths = AppPaths::from_data_dir(base.clone());
        assert_eq!(paths.app_data_dir(), base.as_path());
        assert_eq!(paths.legacy_db_path(), base.join("pia-terminal.db"));
        assert_eq!(paths.dev_db_path(), base.join("pia-terminal-egui.db"));
    }

    #[test]
    fn resolve_uses_orca_enterprise_identifier() {
        let paths = AppPaths::resolve().expect("should resolve app paths");
        let dir_str = paths.app_data_dir().to_string_lossy();
        assert!(
            dir_str.contains("dev.wign.orca.enterprise") || dir_str.contains("orca-enterprise"),
            "unexpected app data dir: {dir_str}"
        );
    }

    #[test]
    fn ensure_dirs_creates_app_data_directory() {
        let dir = std::env::temp_dir().join(format!("orca-paths-test-{}", uuid::Uuid::new_v4()));
        let paths = AppPaths::from_data_dir(dir.clone());
        assert!(!dir.exists());
        paths.ensure_dirs().expect("ensure_dirs should succeed");
        assert!(dir.is_dir());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
