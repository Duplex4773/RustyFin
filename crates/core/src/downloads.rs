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
