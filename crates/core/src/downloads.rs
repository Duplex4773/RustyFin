//! Offline library policy. Schedule blocking I/O on a host worker and cancel it on profile changes.
use crate::{
    jellyfin::{Item, Server, offline::Download},
    preferences,
};
use anyhow::Result;
use std::{
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct SyncRule {
    pub series: String,
    pub name: String,
    pub limit: usize,
    pub specials: bool,
}

#[derive(Default)]
pub struct Coordinator {
    rules: Option<Instant>,
    sync: Option<Instant>,
    checkpoint: Option<Instant>,
}
fn due(last: Option<Instant>, now: Instant, interval: u64) -> bool {
    last.is_none_or(|t| now.saturating_duration_since(t) >= Duration::from_secs(interval))
}
impl Coordinator {
    pub fn rules_changed(&mut self) {
        self.rules = None;
    }
    pub fn begin_rules(&mut self, now: Instant) -> bool {
        if !due(self.rules, now, 900) {
            return false;
        }
        self.rules = Some(now);
        true
    }
    pub fn begin_sync(&mut self, now: Instant) -> bool {
        if !due(self.sync, now, 60) {
            return false;
        }
        self.sync = Some(now);
        true
    }
    pub fn started(&mut self, now: Instant) {
        self.checkpoint = Some(now);
    }
    pub fn checkpoint(
        &mut self,
        download: &Download,
        profile: &Path,
        ticks: u64,
        ended: bool,
        force: bool,
        now: Instant,
    ) -> Result<()> {
        if force || due(self.checkpoint, now, 10) {
            download.progress(
                profile,
                ticks,
                ended || download.item.user_data.as_ref().and_then(|u| u.played) == Some(true),
            )?;
            self.checkpoint = Some(now);
        }
        Ok(())
    }
}
pub fn load_rules(profile: &Path) -> Result<Vec<SyncRule>> {
    preferences::load(&profile.join("sync-rules.json"))
}

impl Coordinator {
    /// Only schedule progress reconciliation when the previous job is complete.
    pub fn progress_to_sync(
        &mut self,
        active: bool,
        now: Instant,
        records: &[Download],
        profile: &Path,
    ) -> Vec<Download> {
        if !active && self.begin_sync(now) {
            pending(records, profile)
        } else {
            Vec::new()
        }
    }
}

impl Item {
    pub fn may_download_for(&self, active: Option<&Server>) -> bool {
        self.origin.as_ref().is_none_or(|origin| {
            active
                .and_then(Server::identity)
                .is_some_and(|account| account.key() == *origin)
        })
    }
}

pub fn pending(records: &[Download], profile: &Path) -> Vec<Download> {
    records
        .iter()
        .filter(|d| d.dir(profile).join("pending.json").exists())
        .cloned()
        .collect()
}
pub fn next_transfer<'a>(records: &'a [Download], profile: &Path) -> Option<&'a Download> {
    records
        .iter()
        .find(|d| !d.ready(profile) && !d.removed(profile) && !d.paused(profile))
}
pub fn save_rule(
    profile: &Path,
    current: &[SyncRule],
    series: &Item,
    limit: usize,
    specials: bool,
) -> Result<Vec<SyncRule>> {
    let mut rules = current.to_vec();
    rules.retain(|r| r.series != series.id);
    if limit > 0 {
        rules.push(SyncRule {
            series: series.id.clone(),
            name: series.name.clone(),
            limit,
            specials,
        });
    }
    preferences::save(&profile.join("sync-rules.json"), &rules)?;
    Ok(rules)
}
pub fn enqueue_group(
    server: &Server,
    parent: &Item,
    cancel: &AtomicBool,
) -> Result<(Vec<Download>, Result<()>)> {
    server.ensure_origin(parent)?;
    let profile = server.profile_path()?;
    let items = server.queue(None, Some(parent), false)?;
    let mut result = Ok(());
    for item in items {
        if cancel.load(Ordering::Acquire) {
            break;
        }
        let queued = preferences::load(&preferences::item_path(&profile, &item.id))
            .and_then(|choice| server.add_download(&item, &choice));
        if let Err(e) = queued {
            result = Err(e);
            break;
        }
    }
    Ok((Download::list(&profile)?, result))
}
pub fn refresh_rules(
    server: &Server,
    rules: &[SyncRule],
    cancel: &AtomicBool,
) -> Result<Vec<Download>> {
    let profile = server.profile_path()?;
    let mut known: std::collections::HashSet<_> = Download::list(&profile)?
        .into_iter()
        .map(|d| d.item.id)
        .collect();
    for rule in rules {
        if cancel.load(Ordering::Acquire) {
            break;
        }
        let series = server.item(&rule.series)?;
        for ep in server
            .queue(None, Some(&series), false)?
            .into_iter()
            .filter(|i| {
                i.user_data.as_ref().and_then(|u| u.played) != Some(true)
                    && (rule.specials || i.parent_index_number != Some(0))
            })
            .take(rule.limit)
        {
            if cancel.load(Ordering::Acquire) {
                break;
            }
            if !known.insert(ep.id.clone()) {
                continue;
            }
            let choice = preferences::load(&preferences::item_path(&profile, &ep.id))?;
            server.add_download(&ep, &choice)?;
        }
    }
    Download::list(&profile)
}
pub fn offline_group(
    records: &[Download],
    from: &Download,
    profile: &Path,
) -> std::collections::VecDeque<Download> {
    let mut downloads: Vec<_> = records
        .iter()
        .filter(|d| {
            d.ready(profile)
                && !d.removed(profile)
                && ((from.item.album_id.is_some() && from.item.album_id == d.item.album_id)
                    || (from.item.series_id.is_some() && from.item.series_id == d.item.series_id))
        })
        .cloned()
        .collect();
    downloads.sort_by_key(|d| (d.item.parent_index_number, d.item.index_number));
    let mut seen = std::collections::HashSet::new();
    downloads.retain(|d| seen.insert(d.item.id.clone()));
    downloads.into()
}

/// Find the nearest numbered episodes in a single account's download profile.
/// The order of the records breaks ties between editions of the same episode.
pub fn offline_episode_neighbors<'a>(
    records: &'a [Download],
    playing: &Item,
    profile: &Path,
) -> (Option<&'a Download>, Option<&'a Download>) {
    let Some(series) = playing
        .series_id
        .as_deref()
        .filter(|_| playing.kind == "Episode")
    else {
        return (None, None);
    };
    let order = |item: &Item| item.parent_index_number.zip(item.index_number);
    let Some(at) = order(playing) else {
        return (None, None);
    };
    let mut previous = None;
    let mut next = None;
    for download in records.iter().filter(|d| {
        d.item.kind == "Episode"
            && d.item.series_id.as_deref() == Some(series)
            && d.item.id != playing.id
            && d.ready(profile)
    }) {
        if let Some(key) = order(&download.item) {
            if key < at && previous.as_ref().is_none_or(|(then, _)| key > *then) {
                previous = Some((key, download));
            } else if key > at && next.as_ref().is_none_or(|(then, _)| key < *then) {
                next = Some((key, download));
            }
        }
    }
    (previous.map(|(_, d)| d), next.map(|(_, d)| d))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{from_value, json};

    #[test]
    fn offline_neighbors_use_ready_numbered_episodes_and_keep_the_first_edition() -> Result<()> {
        let root = tempfile::tempdir()?;
        let make = |id: &str,
                    source: &str,
                    season: u32,
                    number: Option<u32>,
                    ready: bool|
         -> Result<Download> {
            let download: Download = from_value(json!({
                "item": {"Id": id, "Name": id, "Type": "Episode", "SeriesId": "series",
                    "ParentIndexNumber": season, "IndexNumber": number},
                "source": {"Id": source}, "format": "mkv", "queued": 0
            }))?;
            if ready {
                let dir = download.dir(root.path());
                std::fs::create_dir_all(&dir)?;
                std::fs::write(dir.join("original"), [])?;
            }
            Ok(download)
        };
        let special = make("special", "spec", 0, Some(1), true)?;
        let current = make("one", "first", 1, Some(1), true)?;
        let pending = make("two", "pending", 1, Some(2), false)?;
        let next = make("three", "preferred", 1, Some(3), true)?;
        let duplicate = make("three", "duplicate", 1, Some(3), true)?;
        let missing = make("unknown", "unknown", 1, None, true)?;
        let playing = current.item.clone();
        let records = [duplicate, pending, special, current, next, missing];
        let (previous, next) = offline_episode_neighbors(&records, &playing, root.path());
        assert_eq!(previous.unwrap().item.id, "special");
        assert_eq!(next.unwrap().source.id, "duplicate");
        assert!(
            offline_episode_neighbors(&records, &records[5].item, root.path())
                .1
                .is_none()
        );
        Ok(())
    }
}
