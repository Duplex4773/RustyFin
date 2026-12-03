use super::*;
use crate::jellyfin::offline::{Download, LocalIntegrity};
use rustyfin_core::jellyfin::failure::{FailureKind, classify};
use rustyfin_core::session::{ResumeCheckpoint, ResumeState};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

const MAX_VIEWS: usize = 32;
const MAX_TITLES: usize = 2048;

#[derive(Default)]
pub(super) struct Offline {
    pub checked: bool,
    last_probe: Option<Instant>,
    unreachable: HashSet<String>,
}

impl Offline {
    pub(super) fn owner_offline(&self, owner: Option<&str>) -> bool {
        owner.is_some_and(|owner| self.unreachable.contains(owner))
    }
}

pub(super) fn unavailable(error: &anyhow::Error) -> bool {
    matches!(
        classify(error),
        FailureKind::Connection | FailureKind::Timeout | FailureKind::Server
    )
}

fn cache_root(profile: &Path) -> PathBuf {
    profile.join("offline-catalog-v1")
}

fn cached_items(profile: &Path, file: &str, owner: &str) -> Vec<Item> {
    let mut items: Vec<Item> =
        preferences::load(&cache_root(profile).join(file)).unwrap_or_default();
    restore_origins(&mut items, owner);
    items
}

fn restore_origins(items: &mut [Item], owner: &str) {
    for item in items {
        item.origin = Some(owner.to_owned());
    }
}

fn without_server_paths(mut item: Item) -> Item {
    for source in item.media_sources.iter_mut().flatten() {
        source.path = None;
    }
    item.current_program = None;
    item
}

pub(super) fn query_key(query: &CatalogQuery) -> String {
    format!(
        "browse-{}",
        serde_json::to_string(query).expect("catalog query is serializable")
    )
}

pub(super) fn children_key(item: &str, season: Option<&str>) -> String {
    format!("children-{item}-{}", season.unwrap_or_default())
}

pub(super) fn seasons_key(item: &str) -> String {
    format!("seasons-{item}")
}

fn cache_file(profile: &Path, key: &str) -> PathBuf {
    cache_root(profile).join(format!("view-{}.json", preferences::item_key(key)))
}

#[derive(Default, Deserialize, Serialize)]
struct Snapshot {
    total: usize,
    items: BTreeMap<usize, Item>,
}

pub(super) fn remember_page(profile: &Path, key: &str, offset: usize, page: &Page) {
    let path = cache_file(profile, key);
    let mut cache: Snapshot = preferences::load(&path).unwrap_or_default();
    if cache.total != page.total_record_count {
        cache.items.clear();
    }
    cache.total = page.total_record_count;
    let end = offset.saturating_add(page.items.len().min(MAX_TITLES));
    cache
        .items
        .retain(|index, _| *index < cache.total && !(*index >= offset && *index < end));
    cache.items.extend(
        (offset..end).zip(
            page.items
                .iter()
                .take(MAX_TITLES)
                .cloned()
                .map(without_server_paths),
        ),
    );
    while cache.items.len() > MAX_TITLES {
        cache.items.pop_last();
    }
    if preferences::save(&path, &cache).is_ok() {
        prune_views(profile, &path);
    }
}

fn prune_views(profile: &Path, current: &Path) {
    let Ok(files) = fs::read_dir(cache_root(profile)) else {
        return;
    };
    let mut files = files
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name();
            let name = name.to_str()?;
            let path = entry.path();
            if path == current
                || !name.starts_with("view-")
                || !name.ends_with(".json")
                || !entry.file_type().ok()?.is_file()
            {
                return None;
            }
            Some((entry.metadata().ok()?.modified().ok()?, path))
        })
        .collect::<Vec<(std::time::SystemTime, PathBuf)>>();
    files.sort_unstable_by(|a, b| b.0.cmp(&a.0));
    for (_, path) in files.into_iter().skip(MAX_VIEWS - 1) {
        let _ = fs::remove_file(path);
    }
}

pub(super) fn cached_page(profile: &Path, key: &str, owner: &str) -> Option<Page> {
    let path = cache_file(profile, key);
    if !path.is_file() {
        return None;
    }
    let cache: Snapshot = preferences::load(&path).ok()?;
    let mut seen = HashSet::new();
    let mut items = cache
        .items
        .into_values()
        .filter(|item| seen.insert(item.id.clone()))
        .collect::<Vec<_>>();
    restore_origins(&mut items, owner);
    Some(Page {
        total_record_count: items.len(),
        items,
    })
}

pub(super) fn remember_title(profile: &Path, item: &Item) {
    remember_page(
        profile,
        &format!("title-{}", item.id),
        0,
        &Page {
            items: vec![item.clone()],
            total_record_count: 1,
        },
    );
}

impl Library {
    pub(super) fn restore_cached_libraries(&mut self) {
        self.offline = Offline::default();
        self.library_list_job = None;
        self.libraries = self
            .server
            .as_ref()
            .and_then(|server| {
                Some(cached_items(
                    &server.profile_path().ok()?,
                    "libraries.json",
                    &server.identity()?.key,
                ))
            })
            .unwrap_or_default();
    }

    pub(super) fn is_offline(&self, item: Option<&Item>) -> bool {
        self.offline.owner_offline(
            item.and_then(|item| item.origin.as_deref())
                .or_else(|| self.server.as_ref()?.identity().map(|a| a.key.as_str())),
        )
    }

    pub(super) fn mark_offline(&mut self, owner: String) {
        self.offline.unreachable.insert(owner);
    }

    pub(super) fn retry_offline_connection(&mut self, w: &Window, cx: &mut Context<Self>) {
        self.offline.last_probe = None;
        self.refresh_library_connection(w, cx);
    }

    pub(super) fn refresh_library_connection(&mut self, w: &Window, cx: &mut Context<Self>) {
        let delay = if self.is_offline(None) { 5 } else { 30 };
        if self.library_list_job.is_some()
            || self
                .offline
                .last_probe
                .is_some_and(|last| last.elapsed() < Duration::from_secs(delay))
        {
            return;
        }
        let Some(server) = self.server.clone() else {
            return;
        };
        let Some(account) = server.identity() else {
            return;
        };
        let owner = account.key();
        self.offline.last_probe = Some(Instant::now());
        let worker = cx.background_executor().spawn(async move {
            let libraries = server.libraries_with_timeout(Duration::from_secs(4))?;
            if let Ok(profile) = server.profile_path() {
                let cache: Vec<_> = libraries
                    .iter()
                    .cloned()
                    .map(without_server_paths)
                    .collect();
                let _ = preferences::save(&cache_root(&profile).join("libraries.json"), &cache);
            }
            Ok::<_, anyhow::Error>(libraries)
        });
        self.library_list_job = Some(cx.spawn_in(w, async move |view, cx| {
            let result = worker.await;
            let _ = view.update_in(cx, |s, w, cx| {
                if s.server
                    .as_ref()
                    .and_then(Server::identity)
                    .is_none_or(|a| a.key != owner)
                {
                    return;
                }
                s.library_list_job = None;
                let first = !std::mem::replace(&mut s.offline.checked, true);
                let was_offline = s.is_offline(None);
                match result {
                    Ok(libraries) => {
                        s.offline.unreachable.remove(&owner);
                        s.libraries = libraries;
                        if was_offline {
                            s.artwork.clear(w, cx);
                            s.state.wall.invalidate();
                            s.reset_home_cache();
                            if s.player.is_none() {
                                s.load(w, cx);
                            }
                        } else if first && matches!(s.state.screen, Screen::Discover) {
                            s.load_home(w, cx);
                        }
                    }
                    Err(e) if unavailable(&e) => {
                        s.mark_offline(owner);
                        if !was_offline {
                            s.state.wall.invalidate();
                            if s.player.is_none() && matches!(s.state.screen, Screen::Detail(..)) {
                                s.job = None;
                                s.load_offline_detail(w, cx);
                            }
                        }
                        if first
                            && matches!(s.state.screen, Screen::Discover)
                            && !s.downloads.records.is_empty()
                        {
                            s.navigate(Screen::Downloads, w, cx);
                        }
                    }
                    Err(_) => {
                        if first && matches!(s.state.screen, Screen::Discover) {
                            s.load_home(w, cx);
                        }
                    }
                }
                cx.notify();
            });
        }));
    }

    pub(super) fn begin_offline(
        &mut self,
        item: &Item,
        position: Option<f64>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(owner) = &item.origin
            && !self
                .server
                .as_ref()
                .and_then(Server::identity)
                .is_some_and(|a| &a.key == owner)
            && !self.activate_profile(owner, w, cx)
        {
            return;
        }
        let preferred = item.showcase_source.as_deref().or_else(|| {
            matches!(&self.state.screen, Screen::Detail(current, _) if current.id == item.id && current.origin == item.origin)
                .then(|| self.state.choice.source.as_deref()).flatten()
        });
        let download = self
            .downloads
            .profile
            .as_deref()
            .and_then(|profile| saved_copy(&self.downloads.records, profile, item, preferred));
        if let Some(download) = download.cloned() {
            self.stop_theme_media(w, cx);
            self.message.clear();
            let resume = position.map(|position| {
                (
                    ResumeState::capture(true, position, false),
                    ResumeCheckpoint::default(),
                )
            });
            self.open_download_playback(download, resume, w, cx);
        } else {
            self.message = "This title has no playable download on this device.".into();
            cx.notify();
        }
    }

    pub(super) fn load_offline_detail(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Screen::Detail(item, mut season) = self.state.screen.clone() else {
            return;
        };
        let Some(server) = self.source_server(item.origin.as_deref()) else {
            return;
        };
        let Ok(profile) = server.profile_path() else {
            return;
        };
        let Some(owner) = server.identity().map(|a| a.key()) else {
            return;
        };
        let mut title = cached_page(&profile, &format!("title-{}", item.id), &owner)
            .and_then(|page| page.items.into_iter().next())
            .unwrap_or(*item);
        let records = if self.downloads.profile.as_ref() == Some(&profile) {
            self.downloads.records.clone()
        } else {
            Download::list(&profile).unwrap_or_default()
        };
        if title.playable() {
            if let Some(copy) = saved_copy(&records, &profile, &title, None)
                && let Ok(played) = copy.item_with_progress(&profile)
            {
                title.user_data = played.user_data;
            }
        } else {
            self.state.series_target = saved_copy(&records, &profile, &title, None)
                .and_then(|d| d.item_with_progress(&profile).ok());
            if title.kind == "Series" {
                self.state.seasons = cached_page(&profile, &seasons_key(&title.id), &owner)
                    .map(|page| page.items)
                    .unwrap_or_default();
                if season.is_none() && !self.state.seasons.is_empty() {
                    season = self
                        .state
                        .series_target
                        .as_ref()
                        .and_then(|ep| ep.season_id.clone())
                        .or_else(|| first_season(&self.state.seasons).map(|part| part.id.clone()));
                }
            }
            let mut items = cached_page(
                &profile,
                &children_key(&title.id, season.as_deref()),
                &owner,
            )
            .map(|page| page.items)
            .unwrap_or_default();
            for copy in records
                .iter()
                .filter(|d| belongs_to(&d.item, &title) && d.ready(&profile))
            {
                if season
                    .as_ref()
                    .is_some_and(|id| copy.item.season_id.as_ref() != Some(id))
                {
                    continue;
                }
                let episode = copy
                    .item_with_progress(&profile)
                    .unwrap_or_else(|_| copy.item.clone());
                if let Some(previous) = items.iter_mut().find(|i| i.id == episode.id) {
                    *previous = episode;
                } else {
                    items.push(episode);
                }
            }
            if title.kind == "Series" {
                items.sort_by_key(|ep| {
                    (
                        ep.parent_index_number.unwrap_or(0),
                        ep.index_number.unwrap_or(0),
                    )
                });
            }
            self.state.offset = 0;
            self.state.page = Some(Page {
                total_record_count: items.len(),
                items,
            });
        }
        self.busy = false;
        self.state.screen = Screen::Detail(Box::new(title), season);
        self.load_artwork(w, cx);
        cx.notify();
    }
}

fn belongs_to(item: &Item, title: &Item) -> bool {
    item.id == title.id
        || (title.kind == "Series" && item.series_id.as_ref() == Some(&title.id))
        || (title.kind == "Season" && item.season_id.as_ref() == Some(&title.id))
        || (title.kind == "MusicAlbum" && item.album_id.as_ref() == Some(&title.id))
}

fn saved_copy<'a>(
    records: &'a [Download],
    profile: &Path,
    item: &Item,
    preferred: Option<&str>,
) -> Option<&'a Download> {
    records
        .iter()
        .filter(|d| {
            item.origin
                .as_ref()
                .is_none_or(|owner| d.item.origin.as_ref() == Some(owner))
                && belongs_to(&d.item, item)
                && preferred.is_none_or(|id| d.source.id == id)
                && !d.removed(profile)
                && matches!(d.integrity(profile), Ok(LocalIntegrity::Ready { .. }))
        })
        .min_by_key(|d| {
            let priority = if item.playable() {
                0
            } else {
                let episode = d
                    .item_with_progress(profile)
                    .unwrap_or_else(|_| d.item.clone());
                match episode.user_data.as_ref().and_then(|data| data.played) {
                    Some(true) => 2,
                    _ if episode.position() > 0 => 0,
                    _ => 1,
                }
            };
            (
                priority,
                d.item.parent_index_number,
                d.item.index_number,
                d.transcode_codec().is_some(),
            )
        })
}

#[cfg(test)]
mod tests {
    use super::{
        CatalogQuery, Download, Item, Page, cached_page, query_key, remember_page, saved_copy,
    };
    use std::fs;

    fn item(id: &str, name: &str) -> Item {
        serde_json::from_value(serde_json::json!({
            "Id": id,
            "Name": name,
            "Type": "Movie",
            "MediaSources": [{"Id": "cut", "Path": "sensitive server location"}],
        }))
        .unwrap()
    }

    #[test]
    fn disk_snapshot_keeps_loaded_pages_and_restores_only_their_owner() {
        let temp = tempfile::tempdir().unwrap();
        let east = temp.path().join("east");
        let west = temp.path().join("west");
        let key = query_key(&CatalogQuery::default());
        remember_page(
            &east,
            &key,
            0,
            &Page {
                items: vec![item("same", "East title")],
                total_record_count: 3,
            },
        );
        remember_page(
            &east,
            &key,
            2,
            &Page {
                items: vec![item("other", "East third")],
                total_record_count: 3,
            },
        );
        remember_page(
            &west,
            &key,
            0,
            &Page {
                items: vec![item("same", "West title")],
                total_record_count: 1,
            },
        );
        let page = cached_page(&east, &key, "east").unwrap();
        assert_eq!(page.total_record_count, 2);
        assert_eq!(page.items[0].name, "East title");
        assert_eq!(page.items[1].name, "East third");
        assert!(
            page.items
                .iter()
                .all(|i| i.origin.as_deref() == Some("east"))
        );
        assert!(
            page.items[0].media_sources.as_ref().unwrap()[0]
                .path
                .is_none()
        );
        let page = cached_page(&west, &key, "west").unwrap();
        assert_eq!(page.items[0].name, "West title");
        assert_eq!(page.items[0].origin.as_deref(), Some("west"));
    }

    #[test]
    fn saved_copy_matches_account_edition_and_complete_file() {
        let temp = tempfile::tempdir().unwrap();
        let profile = temp.path().join("east");
        let mut saved: Download = serde_json::from_value(serde_json::json!({
            "item": item("same", "East title"),
            "source": {"Id": "cut", "Size": 4},
            "format": "MKV",
            "queued": 0,
        }))
        .unwrap();
        saved.restore_owner(&profile);
        let mut title = saved.item.clone();
        let dir = saved.dir(&profile);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("original"), [0; 3]).unwrap();
        let records = [saved];
        assert!(saved_copy(&records, &profile, &title, None).is_none());
        fs::write(dir.join("original"), [0; 4]).unwrap();
        assert!(saved_copy(&records, &profile, &title, Some("cut")).is_some());
        assert!(saved_copy(&records, &profile, &title, Some("other")).is_none());
        title.origin = Some("west".into());
        assert!(saved_copy(&records, &profile, &title, None).is_none());
    }
}
