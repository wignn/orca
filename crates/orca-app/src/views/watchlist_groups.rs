use std::collections::{HashMap, HashSet};

use orca_core::Database;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::views::monitor::models::WatchlistRow;

pub const WATCHLIST_GROUPS_KEY: &str = "orca_watchlist_groups_v1";
pub const GROUP_ALL_ID: &str = "__all__";
pub const GROUP_FAVORITES_ID: &str = "__favorites__";
const MAX_CUSTOM_GROUPS: usize = 12;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WatchlistGroup {
    pub id: String,
    pub name: String,
    pub symbols: Vec<String>,
}

impl Default for WatchlistGroup {
    fn default() -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            name: "Custom".to_string(),
            symbols: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WatchlistGroupsState {
    pub active_group_id: String,
    pub favorites: Vec<String>,
    pub groups: Vec<WatchlistGroup>,
    #[serde(skip)]
    pub new_group_name: String,
    #[serde(skip)]
    pub group_error: Option<String>,
}

impl Default for WatchlistGroupsState {
    fn default() -> Self {
        Self {
            active_group_id: GROUP_ALL_ID.to_string(),
            favorites: vec!["BTCUSDT_PERP".to_string(), "XAUUSD".to_string()],
            groups: vec![
                WatchlistGroup {
                    id: "preset_crypto".to_string(),
                    name: "Crypto Perp".to_string(),
                    symbols: vec![
                        "BTCUSDT_PERP".to_string(),
                        "ETHUSDT_PERP".to_string(),
                        "SOLUSDT_PERP".to_string(),
                        "XRPUSDT_PERP".to_string(),
                    ],
                },
                WatchlistGroup {
                    id: "preset_macro_fx".to_string(),
                    name: "Macro & FX".to_string(),
                    symbols: vec![
                        "XAUUSD".to_string(),
                        "EURUSD".to_string(),
                        "USDJPY".to_string(),
                        "GBPUSD".to_string(),
                        "DXY".to_string(),
                    ],
                },
                WatchlistGroup {
                    id: "preset_scalping".to_string(),
                    name: "Scalping".to_string(),
                    symbols: vec![
                        "BTCUSDT_PERP".to_string(),
                        "XAUUSD".to_string(),
                        "FH_NAS100".to_string(),
                    ],
                },
            ],
            new_group_name: String::new(),
            group_error: None,
        }
    }
}

fn dedup_symbols(raw: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::with_capacity(raw.len());
    for sym in raw {
        let clean = sym.trim().to_ascii_uppercase();
        if !clean.is_empty() && seen.insert(clean.clone()) {
            out.push(clean);
        }
    }
    out
}

impl WatchlistGroupsState {
    pub fn load_from_db(db: &Database) -> Self {
        let mut state = db
            .get_setting(WATCHLIST_GROUPS_KEY)
            .ok()
            .flatten()
            .and_then(|raw| serde_json::from_str::<Self>(&raw).ok())
            .unwrap_or_default();
        state.sanitize();
        state
    }

    pub fn save_to_db(&self, db: &Database) -> Result<(), String> {
        let json = serde_json::to_string(self)
            .map_err(|e| format!("Failed to serialize watchlist groups: {e}"))?;
        db.set_setting(WATCHLIST_GROUPS_KEY, &json)
    }

    fn sanitize(&mut self) {
        self.favorites = dedup_symbols(&self.favorites);
        for g in &mut self.groups {
            g.name = g.name.trim().to_string();
            if g.name.is_empty() {
                g.name = "Group".to_string();
            }
            if g.id.trim().is_empty() {
                g.id = Uuid::new_v4().to_string();
            }
            g.symbols = dedup_symbols(&g.symbols);
        }
        if self.active_group_id != GROUP_ALL_ID
            && self.active_group_id != GROUP_FAVORITES_ID
            && !self.groups.iter().any(|g| g.id == self.active_group_id)
        {
            self.active_group_id = GROUP_ALL_ID.to_string();
        }
    }

    pub fn is_favorite(&self, symbol: &str) -> bool {
        let clean = symbol.trim();
        !clean.is_empty()
            && self
                .favorites
                .iter()
                .any(|s| s.eq_ignore_ascii_case(clean))
    }

    pub fn toggle_favorite(&mut self, symbol: &str) -> bool {
        let clean = symbol.trim().to_ascii_uppercase();
        if clean.is_empty() {
            return false;
        }
        if let Some(pos) = self
            .favorites
            .iter()
            .position(|s| s.eq_ignore_ascii_case(&clean))
        {
            self.favorites.remove(pos);
            false
        } else {
            self.favorites.push(clean);
            true
        }
    }

    pub fn create_group(&mut self, name: &str) -> Result<String, String> {
        let clean = name.trim();
        if clean.is_empty() {
            return Err("Group name cannot be empty.".into());
        }
        if clean.chars().count() > 24 {
            return Err("Group name must be 24 characters or fewer.".into());
        }
        if clean.eq_ignore_ascii_case("ALL") || clean.eq_ignore_ascii_case("FAVORITES") {
            return Err("Group name is reserved.".into());
        }
        if self.groups.len() >= MAX_CUSTOM_GROUPS {
            return Err(format!("Maximum {MAX_CUSTOM_GROUPS} custom groups reached."));
        }
        if self
            .groups
            .iter()
            .any(|g| g.name.eq_ignore_ascii_case(clean))
        {
            return Err(format!("Group \"{clean}\" already exists."));
        }
        let id = Uuid::new_v4().to_string();
        self.groups.push(WatchlistGroup {
            id: id.clone(),
            name: clean.to_string(),
            symbols: Vec::new(),
        });
        self.active_group_id = id.clone();
        self.group_error = None;
        Ok(id)
    }

    pub fn delete_group(&mut self, id: &str) -> bool {
        let before = self.groups.len();
        self.groups.retain(|g| g.id != id);
        if self.groups.len() < before {
            if self.active_group_id == id {
                self.active_group_id = GROUP_ALL_ID.to_string();
            }
            true
        } else {
            false
        }
    }

    pub fn add_symbol_to_group(&mut self, group_id: &str, symbol: &str) -> bool {
        let clean = symbol.trim().to_ascii_uppercase();
        if clean.is_empty() {
            return false;
        }
        if group_id == GROUP_FAVORITES_ID {
            if !self.is_favorite(&clean) {
                self.favorites.push(clean);
                return true;
            }
            return false;
        }
        let Some(group) = self.groups.iter_mut().find(|g| g.id == group_id) else {
            return false;
        };
        if group.symbols.iter().any(|s| s.eq_ignore_ascii_case(&clean)) {
            return false;
        }
        group.symbols.push(clean);
        true
    }

    pub fn remove_symbol_from_group(&mut self, group_id: &str, symbol: &str) -> bool {
        let clean = symbol.trim();
        if clean.is_empty() {
            return false;
        }
        if group_id == GROUP_FAVORITES_ID {
            let before = self.favorites.len();
            self.favorites.retain(|s| !s.eq_ignore_ascii_case(clean));
            return self.favorites.len() < before;
        }
        let Some(group) = self.groups.iter_mut().find(|g| g.id == group_id) else {
            return false;
        };
        let before = group.symbols.len();
        group.symbols.retain(|s| !s.eq_ignore_ascii_case(clean));
        group.symbols.len() < before
    }

    pub fn move_symbol(&mut self, group_id: &str, symbol: &str, delta: isize) -> bool {
        let list = if group_id == GROUP_FAVORITES_ID {
            &mut self.favorites
        } else if let Some(group) = self.groups.iter_mut().find(|g| g.id == group_id) {
            &mut group.symbols
        } else {
            return false;
        };
        let Some(pos) = list.iter().position(|s| s.eq_ignore_ascii_case(symbol.trim())) else {
            return false;
        };
        let next_pos = pos as isize + delta;
        if next_pos < 0 || next_pos as usize >= list.len() || next_pos as usize == pos {
            return false;
        }
        list.swap(pos, next_pos as usize);
        true
    }

    pub fn select_group_by_name_or_id(&mut self, query: &str) -> bool {
        let q = query.trim().to_ascii_lowercase();
        if q.is_empty() {
            return false;
        }
        if matches!(q.as_str(), "all" | "semua" | "*") {
            self.active_group_id = GROUP_ALL_ID.to_string();
            return true;
        }
        if matches!(q.as_str(), "fav" | "favs" | "favorites" | "star" | "★") {
            self.active_group_id = GROUP_FAVORITES_ID.to_string();
            return true;
        }
        if let Some(found) = self
            .groups
            .iter()
            .find(|g| g.id.eq_ignore_ascii_case(&q) || g.name.eq_ignore_ascii_case(&q))
            .or_else(|| {
                self.groups
                    .iter()
                    .find(|g| g.name.to_ascii_lowercase().starts_with(&q))
            })
        {
            self.active_group_id = found.id.clone();
            return true;
        }
        false
    }

    pub fn active_group_label(&self) -> String {
        if self.active_group_id == GROUP_ALL_ID {
            "ALL".to_string()
        } else if self.active_group_id == GROUP_FAVORITES_ID {
            "FAVORITES".to_string()
        } else {
            self.groups
                .iter()
                .find(|g| g.id == self.active_group_id)
                .map(|g| g.name.clone())
                .unwrap_or_else(|| "ALL".to_string())
        }
    }

    pub fn active_custom_group_id(&self) -> Option<&str> {
        self.groups
            .iter()
            .find(|g| g.id == self.active_group_id)
            .map(|g| g.id.as_str())
    }

    pub fn ordered_symbols_for_active(&self) -> Option<&[String]> {
        if self.active_group_id == GROUP_FAVORITES_ID {
            Some(&self.favorites)
        } else {
            self.groups
                .iter()
                .find(|g| g.id == self.active_group_id)
                .map(|g| g.symbols.as_slice())
        }
    }

    pub fn filter_rows<'a>(&self, rows: &'a [WatchlistRow]) -> Vec<&'a WatchlistRow> {
        let lookup: HashMap<String, &'a WatchlistRow> = rows
            .iter()
            .map(|r| (r.symbol.trim().to_ascii_uppercase(), r))
            .collect();

        if self.active_group_id == GROUP_FAVORITES_ID {
            return self
                .favorites
                .iter()
                .filter_map(|sym| lookup.get(&sym.trim().to_ascii_uppercase()).copied())
                .collect();
        }

        if let Some(group) = self.groups.iter().find(|g| g.id == self.active_group_id) {
            return group
                .symbols
                .iter()
                .filter_map(|sym| lookup.get(&sym.trim().to_ascii_uppercase()).copied())
                .collect();
        }

        // GROUP_ALL_ID (or stale fallback): favorites first in favorite order, then remaining rows.
        let mut seen = HashSet::new();
        let mut out = Vec::with_capacity(rows.len());
        for fav in &self.favorites {
            let key = fav.trim().to_ascii_uppercase();
            if let Some(&row) = lookup.get(&key) {
                if seen.insert(key) {
                    out.push(row);
                }
            }
        }
        for row in rows {
            let key = row.symbol.trim().to_ascii_uppercase();
            if seen.insert(key) {
                out.push(row);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use orca_core::paths::AppPaths;

    fn sample_row(sym: &str, last: f64) -> WatchlistRow {
        WatchlistRow {
            symbol: sym.to_string(),
            name: sym.to_string(),
            category: "Test".to_string(),
            last,
            bid: None,
            ask: None,
            pct_24h: None,
            change_basis: None,
            high_24h: None,
            low_24h: None,
            volume_24h: None,
            spark: Vec::new(),
            source: None,
            received_at_ms: None,
            stale: false,
        }
    }

    #[test]
    fn watchlist_groups_crud_favorites_reordering_and_filtering_work() {
        let mut state = WatchlistGroupsState::default();
        assert!(state.is_favorite("BTCUSDT_PERP"));
        assert!(!state.is_favorite("EURUSD"));

        assert!(state.toggle_favorite("EURUSD"));
        assert!(state.is_favorite("eurusd"));

        let id = state.create_group("London Session").expect("create group");
        assert_eq!(state.active_group_id, id);
        assert!(state.add_symbol_to_group(&id, "eurusd"));
        assert!(state.add_symbol_to_group(&id, "xauusd"));
        assert!(!state.add_symbol_to_group(&id, "EURUSD")); // duplicate blocked

        let rows = vec![
            sample_row("SOLUSDT_PERP", 100.0),
            sample_row("XAUUSD", 2600.0),
            sample_row("EURUSD", 1.08),
            sample_row("BTCUSDT_PERP", 95000.0),
        ];

        // Custom group preserves symbol order inside group
        let custom_filtered: Vec<&str> = state
            .filter_rows(&rows)
            .into_iter()
            .map(|r| r.symbol.as_str())
            .collect();
        assert_eq!(custom_filtered, vec!["EURUSD", "XAUUSD"]);

        // Reorder XAUUSD up -> now first
        assert!(state.move_symbol(&id, "XAUUSD", -1));
        let reordered: Vec<&str> = state
            .filter_rows(&rows)
            .into_iter()
            .map(|r| r.symbol.as_str())
            .collect();
        assert_eq!(reordered, vec!["XAUUSD", "EURUSD"]);

        // Select Favorites group by name
        assert!(state.select_group_by_name_or_id("fav"));
        let fav_syms: Vec<&str> = state
            .filter_rows(&rows)
            .into_iter()
            .map(|r| r.symbol.as_str())
            .collect();
        assert_eq!(fav_syms, vec!["BTCUSDT_PERP", "XAUUSD", "EURUSD"]);

        // Select All puts favorites first, then remaining rows
        assert!(state.select_group_by_name_or_id("all"));
        let all_syms: Vec<&str> = state
            .filter_rows(&rows)
            .into_iter()
            .map(|r| r.symbol.as_str())
            .collect();
        assert_eq!(
            all_syms,
            vec!["BTCUSDT_PERP", "XAUUSD", "EURUSD", "SOLUSDT_PERP"]
        );

        assert!(state.remove_symbol_from_group(&id, "EURUSD"));
        assert!(state.delete_group(&id));
    }

    #[test]
    fn watchlist_groups_roundtrip_sqlite() {
        let dir = std::env::temp_dir().join(format!("orca-wl-grp-{}", Uuid::new_v4()));
        let paths = AppPaths::from_data_dir(dir.clone());
        let db = Database::open_isolated(&paths).expect("db opens");

        let mut state = WatchlistGroupsState::default();
        let gid = state.create_group("Asia Scalps").expect("create");
        state.add_symbol_to_group(&gid, "USDJPY");
        state.save_to_db(&db).expect("save succeeds");

        let loaded = WatchlistGroupsState::load_from_db(&db);
        assert_eq!(loaded.active_group_label(), "Asia Scalps");
        assert!(loaded.groups.iter().any(|g| g.name == "Asia Scalps" && g.symbols == vec!["USDJPY"]));

        let _ = std::fs::remove_dir_all(dir);
    }
}
