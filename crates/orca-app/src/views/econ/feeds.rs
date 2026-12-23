use super::{Duration, EconDeskState, Feed, Instant};
use chrono::{DateTime, Utc};
use orca_core::econ::feeds::{FeedData, FeedUpdate};

#[derive(Default, Debug)]
pub(super) struct Status {
    at: Option<DateTime<Utc>>,
    cached: bool,
    pub(super) pending: bool,
    error: Option<String>,
}
impl EconDeskState {
    pub(super) fn feeds_due(&self, now: Instant) -> bool {
        self.last_feed_refresh.is_none_or(|last| {
            !self.offline_mode
                && !self.preview
                && now.duration_since(last) >= Duration::from_secs(900)
        })
    }
    pub(super) fn schedule_feeds(&mut self, actions: &mut Vec<super::EconDeskAction>) {
        self.last_feed_refresh = Some(Instant::now());
        for feed in Feed::ALL {
            let status = self.feed_status.entry(feed).or_default();
            status.pending = !self.offline_mode && !self.preview;
            status.error = None;
        }
        actions.push(super::EconDeskAction::RefreshFeeds);
    }
    pub fn apply_feed(&mut self, update: FeedUpdate) {
        let status = self.feed_status.entry(update.feed).or_default();
        status.pending = update.cached && !self.offline_mode && !self.preview;
        status.cached = update.cached || update.error.is_some();
        status.error = update.error;
        let Some(data) = update.data else { return };
        status.at = update.at;
        match data {
            FeedData::Providers(rows) => self.providers = rows,
            FeedData::Datasets(rows) => self.datasets = rows,
            FeedData::Minerals(rows) => {
                if !rows.iter().any(|r| r.commodity == self.mineral) {
                    self.mineral = rows
                        .iter()
                        .find(|m| m.production.is_some() && m.country_iso3 != "WLD")
                        .or_else(|| rows.first())
                        .map(|m| m.commodity.clone())
                        .unwrap_or_default();
                }
                self.minerals = rows;
            }
            FeedData::Lights { cells, regions } => {
                self.nightlights = cells;
                self.regions = regions;
            }
            FeedData::Food(rows) => self.food_prices = rows,
            FeedData::Entities(rows) => self.corporate_entities = rows,
            FeedData::Relationships(rows) => self.corporate_relationships = rows,
            FeedData::Energy(rows) => {
                self.monitor.replace_energy(update.feed, &rows);
                self.energy.insert(update.feed, rows);
            }
        }
    }
    pub(super) fn feed_note(&self, feed: Feed) -> String {
        let Some(s) = self.feed_status.get(&feed) else {
            return "Not checked".into();
        };
        let time = s.at.map(|t| t.format("%d %b %Y %H:%M UTC").to_string());
        if self.offline_mode || self.preview {
            return time.map_or_else(
                || "Offline · no cache".into(),
                |t| format!("Offline · cached {t}"),
            );
        }
        if let Some(e) = &s.error {
            return time.map_or_else(
                || format!("Unavailable · {e}"),
                |t| format!("Cached {t} · {e}"),
            );
        }
        if s.pending {
            return time.map_or_else(
                || "Loading…".into(),
                |t| format!("Cached {t} · refreshing…"),
            );
        }
        time.map_or_else(
            || "Not checked".into(),
            |t| format!("{} {t}", if s.cached { "Cached" } else { "Checked" }),
        )
    }
    pub(super) fn provider_note(&self, id: &str) -> String {
        let Some(p) = self.providers.iter().find(|p| p.provider_id == id) else {
            return self.feed_note(Feed::Providers);
        };
        let status = if !p.enabled {
            "Disabled"
        } else if !p.configured {
            "Not configured"
        } else if !p.available || p.last_error.is_some() {
            "Unavailable"
        } else if p.last_success_at.is_none() {
            "Awaiting first sync"
        } else {
            "Available"
        };
        let mut text = status.to_owned();
        if let Some(t) = p.last_success_at {
            text.push_str(&format!(
                " · last success {}",
                t.format("%d %b %Y %H:%M UTC")
            ));
        }
        if let Some(ds) = self
            .datasets
            .iter()
            .find(|ds| ds.provider_id == id && ds.dataset_version > 0)
        {
            text.push_str(&format!(" · v{}", ds.dataset_version));
        }
        if let Some(reason) = &p.last_error {
            text.push_str(" · ");
            text.extend(reason.chars().take(240));
        }
        text
    }
}
