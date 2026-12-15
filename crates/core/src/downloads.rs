//! Offline library policy. Schedule blocking I/O on a host worker and cancel it on profile changes.
use crate::{
    jellyfin::{
        Item, MediaChoice, Server, TranscodeCodec,
        offline::{Download, DownloadQuality},
    },
    preferences,
};
use anyhow::{Result, ensure};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
pub mod activity;
pub mod attempt;
pub mod library;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct SyncRule {
    pub series: String,
    pub name: String,
    pub limit: usize,
    pub specials: bool,
    #[serde(default)]
    pub cleanup_finished: bool,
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
        .filter(|d| d.has_pending_progress(profile))
        .cloned()
        .collect()
}
pub fn next_transfer<'a>(records: &'a [Download], profile: &Path) -> Option<&'a Download> {
    records.iter().find(|d| {
        !d.removed(profile)
            && !d.paused(profile)
            && d.destination_available(profile)
            && !d.ready(profile)
    })
}
pub fn save_rule(
    profile: &Path,
    current: &[SyncRule],
    series: &Item,
    limit: usize,
    specials: bool,
) -> Result<Vec<SyncRule>> {
    let cleanup_finished = current
        .iter()
        .any(|r| r.series == series.id && r.cleanup_finished);
    save_rule_with_cleanup(profile, current, series, limit, specials, cleanup_finished)
}

pub fn save_rule_with_cleanup(
    profile: &Path,
    current: &[SyncRule],
    series: &Item,
    limit: usize,
    specials: bool,
    cleanup_finished: bool,
) -> Result<Vec<SyncRule>> {
    let mut rules = current.to_vec();
    rules.retain(|r| r.series != series.id);
    if limit > 0 {
        rules.push(SyncRule {
            series: series.id.clone(),
            name: series.name.clone(),
            limit,
            specials,
            cleanup_finished,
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

/// Snapshot of an owned series and the saved edition and tracks for each episode.
/// Preparing the snapshot does not queue or start any transfers.
pub struct SeriesDownloadPlan {
    episodes: Vec<(Item, MediaChoice)>,
}

impl SeriesDownloadPlan {
    pub fn prepare(server: &Server, series: &Item, cancel: &AtomicBool) -> Result<Self> {
        ensure!(series.kind == "Series", "Choose a TV series to download.");
        server.ensure_origin(series)?;
        let profile = server.profile_path()?;
        let items = server.queue(None, Some(series), false)?;
        ensure!(!items.is_empty(), "There are no episodes to download.");
        let mut episodes = Vec::with_capacity(items.len());
        for item in items {
            ensure!(
                !cancel.load(Ordering::Acquire),
                "Download planning was cancelled."
            );
            let choice = preferences::load(&preferences::item_path(&profile, &item.id))?;
            let item = server.item(&item.id)?;
            ensure!(
                DownloadQuality::Original.is_available_for(&item, &choice),
                "“{}” has no downloadable edition.",
                item.name
            );
            episodes.push((item, choice));
        }
        Ok(Self { episodes })
    }

    pub fn episode_count(&self) -> usize {
        self.episodes.len()
    }

    pub fn quality_estimates(&self, codec: TranscodeCodec) -> Vec<(DownloadQuality, Option<u64>)> {
        DownloadQuality::ALL
            .into_iter()
            .filter(|quality| self.supports(*quality, codec))
            .map(|quality| {
                let total = self
                    .episodes
                    .iter()
                    .try_fold(0u64, |total, (item, choice)| {
                        let source = item.detail_source(choice.source.as_deref())?;
                        total.checked_add(quality.estimate_bytes_with_codec(item, source, codec)?)
                    });
                (quality, total)
            })
            .collect()
    }

    fn supports(&self, quality: DownloadQuality, codec: TranscodeCodec) -> bool {
        self.episodes
            .iter()
            .all(|(item, choice)| quality.is_available_for_codec(item, choice, codec))
    }

    pub fn enqueue(
        &self,
        server: &Server,
        quality: DownloadQuality,
        codec: TranscodeCodec,
        cancel: &AtomicBool,
    ) -> Result<(Vec<Download>, Result<()>)> {
        ensure!(
            self.supports(quality, codec),
            "This quality is unavailable for one or more episodes."
        );
        let profile = server.profile_path()?;
        let mut result = Ok(());
        for (item, choice) in &self.episodes {
            if cancel.load(Ordering::Acquire) {
                break;
            }
            if let Err(error) =
                server.queue_resolved_download(item.clone(), choice, quality, codec, false, None)
            {
                result = Err(error);
                break;
            }
        }
        Ok((Download::list(&profile)?, result))
    }
}
pub fn refresh_rules(
    server: &Server,
    rules: &[SyncRule],
    cancel: &AtomicBool,
) -> Result<Vec<Download>> {
    let profile = server.profile_path()?;
    let mut records = Download::list(&profile)?;
    let mut known: HashSet<_> = records.iter().map(|d| d.item.id.clone()).collect();
    for rule in rules {
        if cancel.load(Ordering::Acquire) {
            break;
        }
        let series = server.item(&rule.series)?;
        let episodes = server.queue(None, Some(&series), false)?;
        if rule.cleanup_finished {
            cleanup_replaced(&profile, rule, &episodes, &records, cancel)?;
        }
        let mut finished = if rule.cleanup_finished {
            finished_slots(&profile, rule, &episodes, &records)
        } else {
            Vec::new()
        };
        for (index, ep) in episodes
            .iter()
            .enumerate()
            .filter(|(_, ep)| !played(ep) && (rule.specials || ep.parent_index_number != Some(0)))
            .take(rule.limit)
        {
            if cancel.load(Ordering::Acquire) {
                break;
            }
            if !known.insert(ep.id.clone()) {
                continue;
            }
            let choice = preferences::load(&preferences::item_path(&profile, &ep.id))?;
            let slot = finished.iter().position(|(previous, _)| *previous < index);
            let replaces = slot.map(|slot| finished[slot].1.clone());
            let download = server.add_auto_download(ep, &choice, replaces.clone())?;
            if let Some(slot) = slot
                && download.replaces() == replaces.as_deref()
            {
                finished.remove(slot);
            }
            records.push(download);
        }
    }
    Download::list(&profile)
}

fn played(item: &Item) -> bool {
    item.user_data.as_ref().and_then(|data| data.played) == Some(true)
}

fn finished_slots(
    profile: &Path,
    rule: &SyncRule,
    episodes: &[Item],
    records: &[Download],
) -> Vec<(usize, String)> {
    let reserved: HashSet<_> = records
        .iter()
        .filter(|d| !d.removed(profile))
        .filter_map(Download::replaces)
        .collect();
    let order: HashMap<_, _> = episodes
        .iter()
        .enumerate()
        .filter(|(_, ep)| played(ep))
        .map(|(i, ep)| (ep.id.as_str(), i))
        .collect();
    let mut slots: Vec<_> = records
        .iter()
        .filter(|d| {
            d.automatic()
                && !d.pinned()
                && d.ready(profile)
                && !d.removed(profile)
                && d.item.series_id.as_deref() == Some(&rule.series)
        })
        .filter_map(|d| {
            let key = d.storage_key();
            let index = *order.get(d.item.id.as_str())?;
            (!reserved.contains(key.as_str())).then_some((index, key))
        })
        .collect();
    slots.sort_by_key(|(index, _)| *index);
    slots
}

fn cleanup_replaced(
    profile: &Path,
    rule: &SyncRule,
    episodes: &[Item],
    records: &[Download],
    cancel: &AtomicBool,
) -> Result<()> {
    let watched: HashSet<_> = episodes
        .iter()
        .filter(|ep| played(ep))
        .map(|ep| ep.id.as_str())
        .collect();
    let candidates: HashMap<_, _> = records
        .iter()
        .filter(|d| {
            d.automatic()
                && !d.pinned()
                && d.ready(profile)
                && !d.removed(profile)
                && d.item.series_id.as_deref() == Some(&rule.series)
                && watched.contains(d.item.id.as_str())
        })
        .map(|d| (d.storage_key(), d))
        .collect();
    for replacement in records.iter().filter(|d| {
        d.ready(profile) && !d.removed(profile) && d.item.series_id.as_deref() == Some(&rule.series)
    }) {
        if cancel.load(Ordering::Acquire) {
            break;
        }
        if let Some(previous) = replacement.replaces().and_then(|key| candidates.get(key)) {
            // The rules may have changed while the Jellyfin request was in flight.
            if !load_rules(profile)?
                .iter()
                .any(|r| r.series == rule.series && r.cleanup_finished)
            {
                break;
            }
            previous.remove_replaced(profile, replacement)?;
        }
    }
    Ok(())
}

pub fn offline_group(
    records: &[Download],
    from: &Download,
    profile: &Path,
) -> std::collections::VecDeque<Download> {
    let mut downloads: Vec<_> = records
        .iter()
        .filter(|d| {
            ((from.item.album_id.is_some() && from.item.album_id == d.item.album_id)
                || (from.item.series_id.is_some() && from.item.series_id == d.item.series_id))
                && d.playable_on_disk(profile)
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
            && d.playable_on_disk(profile)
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
    fn cleanup_waits_for_a_complete_replacement_and_respects_pins_and_playback() -> Result<()> {
        let root = tempfile::tempdir()?;
        let profile = root.path();
        let record = |id: &str, automatic, replaces: Option<String>| -> Result<Download> {
            let d: Download = from_value(json!({
                "item": {"Id": id, "Name": id, "Type": "Episode", "SeriesId": "series"},
                "source": {"Id": id, "Size": 4}, "format": "mkv", "queued": 0,
                "automatic": automatic, "replaces": replaces
            }))?;
            preferences::save(&d.dir(profile).join("metadata.json"), &d)?;
            Ok(d)
        };
        let old = record("watched", true, None)?;
        let manual = record("manual", false, None)?;
        let next = record("next", true, Some(old.storage_key()))?;
        for d in [&old, &manual] {
            std::fs::write(d.dir(profile).join("original"), b"file")?;
        }
        let rule = SyncRule {
            series: "series".into(),
            name: "Series".into(),
            limit: 3,
            specials: false,
            cleanup_finished: true,
        };
        preferences::save(&profile.join("sync-rules.json"), &[&rule])?;
        let mut watched = old.item.clone();
        watched
            .user_data
            .get_or_insert_with(Default::default)
            .played = Some(true);
        let mut watched_manual = manual.item.clone();
        watched_manual
            .user_data
            .get_or_insert_with(Default::default)
            .played = Some(true);
        let episodes = [watched, watched_manual, next.item.clone()];
        assert_eq!(
            finished_slots(profile, &rule, &episodes, &[old.clone(), manual.clone()]),
            vec![(0, old.storage_key())]
        );
        let records = [old.clone(), manual.clone(), next.clone()];
        let cancel = AtomicBool::new(false);
        let cleanup = || cleanup_replaced(profile, &rule, &episodes, &records, &cancel);
        assert!(finished_slots(profile, &rule, &episodes, &records).is_empty());
        cleanup()?;
        assert!(old.ready(profile));
        std::fs::write(next.dir(profile).join("original"), b"bad")?;
        cleanup()?;
        assert!(old.ready(profile));
        std::fs::write(next.dir(profile).join("original"), b"good")?;
        old.set_pinned(profile, true)?;
        cleanup()?;
        assert!(old.ready(profile));
        old.set_pinned(profile, false)?;
        let (_, lease, _) = old.local(profile)?;
        old.progress(profile, 123, true)?;
        cleanup()?;
        assert!(old.ready(profile));
        drop(lease);
        cleanup()?;
        assert!(old.removed(profile));
        assert!(old.has_pending_progress(profile));
        assert!(manual.ready(profile) && next.ready(profile));
        Ok(())
    }

    #[test]
    fn offline_playback_skips_incomplete_editions_and_removed_files() -> Result<()> {
        let root = tempfile::tempdir()?;
        let profile = root.path();
        let copy = |id: &str, number: u32, source: &str, size: u64| -> Result<Download> {
            let record: Download = from_value(json!({
                "item": {"Id":id, "Name":id, "Type":"Episode", "SeriesId":"show",
                    "ParentIndexNumber":1, "IndexNumber":number},
                "source": {"Id":source, "Size":size}, "format":"mkv", "queued":0
            }))?;
            let dir = record.dir(profile);
            std::fs::create_dir_all(&dir)?;
            std::fs::write(dir.join("original"), b"data")?;
            Ok(record)
        };
        let current = copy("one", 1, "one", 4)?;
        let removed = copy("two", 2, "two", 4)?;
        std::fs::write(removed.dir(profile).join("removed"), [])?;
        let broken = copy("three", 3, "bad", 5)?;
        let valid = copy("three", 3, "good", 4)?;
        let records = [current, removed, broken, valid];
        let playing = &records[0];
        let queue = offline_group(&records, playing, profile);
        assert_eq!(queue.len(), 2);
        assert_eq!(queue[1].source.id, "good");
        let (_, next) = offline_episode_neighbors(&records, &playing.item, profile);
        assert_eq!(next.unwrap().source.id, "good");
        let group = crate::jellyfin::episodes::downloaded_episode_group(
            profile,
            &records,
            &playing.item,
            None,
        );
        assert_eq!(group.episodes.len(), 2);
        assert_eq!(group.episodes[1].id, "three");
        assert!(records[1].local(profile).is_err());
        assert!(records[2].local(profile).is_err());
        assert!(records[2].dir(profile).join("original").exists());
        Ok(())
    }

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
                std::fs::write(dir.join("original"), b"data")?;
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
