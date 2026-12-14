use super::*;
use crate::jellyfin::offline::{Download, SavedEdition};
use rustyfin_core::jellyfin::catalog_cache::{
    MAX_VIEWS, View, cache_library, cached_catalog, cached_home, cached_libraries, cached_page,
    library_query, remember_libraries,
};
use rustyfin_core::jellyfin::failure::LibraryProbe;
pub(super) use rustyfin_core::jellyfin::failure::unreachable as unavailable;
use rustyfin_core::session::{ResumeCheckpoint, ResumeState};
use std::collections::HashSet;

#[derive(Default)]
pub(super) struct Offline {
    pub checked: bool,
    pub sign_in_required: bool,
    last_probe: Option<Instant>,
    unreachable: HashSet<String>,
    catalog_job: Option<Task<()>>,
    home_job: Option<Task<()>>,
}

impl Offline {
    pub(super) fn owner_offline(&self, owner: Option<&str>) -> bool {
        owner.is_some_and(|owner| self.unreachable.contains(owner))
    }
}

impl Library {
    pub(super) fn restore_cached_libraries(&mut self) {
        self.offline = Offline::default();
        self.library_list_job = None;
        self.libraries = self
            .server
            .as_ref()
            .and_then(|server| {
                Some(cached_libraries(
                    &server.profile_path().ok()?,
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

    pub(super) fn retry_offline_connection(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.offline.sign_in_required {
            if let Some(address) = self
                .server
                .as_ref()
                .and_then(Server::identity)
                .map(|a| a.server.clone())
            {
                // Leave the stored credential and downloads in place until login succeeds.
                self.clear_session(w, cx);
                self.address
                    .update(cx, |input, cx| input.set_value(address, w, cx));
                self.message = "Sign in again to reconnect to this Jellyfin server.".into();
                cx.notify();
            }
            return;
        }
        self.offline.last_probe = None;
        self.refresh_library_connection(w, cx);
    }

    fn start_catalog_cache(&mut self, w: &Window, cx: &mut Context<Self>) {
        if self.offline.catalog_job.is_some() {
            return;
        }
        let Some(server) = self.server.clone() else {
            return;
        };
        let Ok(profile) = server.profile_path() else {
            return;
        };
        let queries = self
            .libraries
            .iter()
            .map(library_query)
            .chain([
                CatalogQuery::favourites(),
                CatalogQuery {
                    kind: "BoxSet",
                    ..Default::default()
                },
                CatalogQuery::default(),
            ])
            .take(MAX_VIEWS)
            .collect::<Vec<_>>();
        self.offline.catalog_job = Some(cx.spawn_in(w, async move |_, cx| {
            for query in queries {
                let (server, profile) = (server.clone(), profile.clone());
                let result = cx
                    .background_executor()
                    .spawn(async move { cache_library(&server, &profile, &query) })
                    .await;
                if result.as_ref().is_err_and(unavailable) {
                    break;
                }
            }
        }));
    }

    pub(super) fn load_offline_home(&mut self, w: &Window, cx: &mut Context<Self>, startup: bool) {
        if self.offline.home_job.is_some() || !self.shelves.is_empty() {
            return;
        }
        let Some(server) = &self.server else { return };
        let Ok(profile) = server.profile_path() else {
            return;
        };
        let Some(owner) = server.identity().map(|account| account.key()) else {
            return;
        };
        let prefs = self.prefs.home.clone();
        let libraries = self.libraries.clone();
        let worker = cx.background_executor().spawn(async move {
            let shelves = cached_home(&profile, &owner, &prefs);
            let browse = (startup && shelves.is_empty())
                .then(|| {
                    libraries
                        .iter()
                        .map(library_query)
                        .chain([CatalogQuery::default()])
                        .find(|query| {
                            cached_catalog(&profile, query, &owner)
                                .is_some_and(|page| !page.items.is_empty())
                        })
                })
                .flatten();
            (owner, shelves, browse)
        });
        self.offline.home_job = Some(cx.spawn_in(w, async move |view, cx| {
            let (owner, shelves, browse) = worker.await;
            let _ = view.update_in(cx, |s, w, cx| {
                if !s.offline.owner_offline(Some(&owner))
                    || s.server
                        .as_ref()
                        .and_then(Server::identity)
                        .is_none_or(|a| a.key != owner)
                {
                    return;
                }
                s.shelf_scroll = shelves.iter().map(|_| ScrollHandle::default()).collect();
                s.shelves = shelves;
                if startup && matches!(s.state.screen, Screen::Discover) && s.shelves.is_empty() {
                    if let Some(query) = browse {
                        s.navigate(Screen::Library(Tab::Browse, query), w, cx);
                    } else if !s.downloads.records.is_empty() {
                        s.navigate(Screen::Downloads, w, cx);
                    }
                }
                cx.notify();
            });
        }));
    }

    pub(super) fn refresh_library_connection(&mut self, w: &Window, cx: &mut Context<Self>) {
        let delay = if self.is_offline(None) && !self.offline.sign_in_required {
            5
        } else {
            30
        };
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
            let probe = server.probe_libraries(Duration::from_secs(4));
            if let LibraryProbe::Online(libraries) = &probe
                && let Ok(profile) = server.profile_path()
            {
                remember_libraries(&profile, libraries);
            }
            probe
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
                s.offline.sign_in_required = matches!(&result, LibraryProbe::SignInRequired);
                match result {
                    LibraryProbe::Online(libraries) => {
                        s.offline.unreachable.remove(&owner);
                        s.libraries = libraries;
                        // The authenticated probe may just have linked a legacy LAN profile.
                        if (first || was_offline)
                            && let Some(profile) = &s.downloads.profile
                        {
                            match crate::jellyfin::offline::Download::list(profile) {
                                Ok(records) => s.downloads.records = records,
                                Err(error) => s.downloads.notice = error.to_string(),
                            }
                        }
                        s.start_catalog_cache(w, cx);
                        if was_offline {
                            s.offline.home_job = None;
                            // Discard failed summaries and late requests from before
                            // the outage, just as a manual library refresh would.
                            s.formats.clear();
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
                    LibraryProbe::Offline | LibraryProbe::SignInRequired => {
                        s.mark_offline(owner);
                        if !was_offline {
                            s.offline.catalog_job = None;
                            s.state.wall.invalidate();
                            if s.player.is_none() && matches!(s.state.screen, Screen::Detail(..)) {
                                s.job = None;
                                s.load_offline_detail(w, cx);
                            }
                        }
                        if matches!(s.state.screen, Screen::Discover) {
                            s.load_offline_home(w, cx, first && !s.offline.sign_in_required);
                        }
                    }
                    LibraryProbe::Failed(_) => {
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
        let download = self.downloads.profile.as_deref().and_then(|profile| {
            Download::saved_copy(
                &self.downloads.records,
                profile,
                item,
                preferred.map_or(SavedEdition::Any, SavedEdition::Prefer),
            )
        });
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
        let mut title = cached_page(&profile, View::Title(&item.id), &owner)
            .and_then(|page| page.items.into_iter().next())
            .unwrap_or(*item);
        let records = if self.downloads.profile.as_ref() == Some(&profile) {
            self.downloads.records.clone()
        } else {
            Download::list(&profile).unwrap_or_default()
        };
        if title.playable() {
            if let Some(copy) = Download::saved_copy(&records, &profile, &title, SavedEdition::Any)
                && let Ok(played) = copy.item_with_progress(&profile)
            {
                title.user_data = played.user_data;
            }
        } else {
            self.state.series_target =
                Download::saved_copy(&records, &profile, &title, SavedEdition::Any)
                    .and_then(|d| d.item_with_progress(&profile).ok());
            if title.kind == "Series" {
                self.state.seasons = cached_page(&profile, View::Seasons(&title.id), &owner)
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
                View::Children {
                    item: &title.id,
                    season: season.as_deref(),
                },
                &owner,
            )
            .map(|page| page.items)
            .unwrap_or_default();
            for copy in records
                .iter()
                .filter(|d| d.belongs_to(&title) && d.playable_on_disk(&profile))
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
            if title.kind == "BoxSet" {
                self.select_collection_member(&items, w);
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
