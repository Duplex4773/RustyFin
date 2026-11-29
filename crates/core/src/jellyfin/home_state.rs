use super::{
    Item, Server, Shelf, ShelfKind,
    federation::{HomeFeed, HomePayload, home_shelves, ranked_shelves},
    lineup::lineup,
};
use crate::preferences::{FeaturedMode, HomePreferences};
use anyhow::Result;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

#[derive(Default)]
enum FeedStatus {
    #[default]
    Idle,
    Ready,
    Failed(String),
}

#[derive(Default)]
struct Feed {
    status: FeedStatus,
    pending: Option<u64>,
    items: Vec<Item>,
    rows: Vec<Shelf>,
    cancelled: Arc<AtomicBool>,
}

impl Drop for Feed {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

struct Source {
    origin: String,
    host: String,
    feeds: [Feed; HomeFeed::ALL.len()],
}

impl Source {
    fn featured_settled(&self) -> bool {
        HomeFeed::ALL
            .iter()
            .filter(|f| !matches!(f, HomeFeed::Discovery(_) | HomeFeed::Ranked(_)))
            .all(|f| self.feeds[f.index()].pending.is_none())
    }
}

#[derive(Default)]
pub struct Home {
    sources: Vec<Source>,
    next_request: u64,
    live_refresh: Option<Instant>,
    featured_refresh: Option<(chrono::NaiveDate, Instant)>,
    early_feature: bool,
}

impl Home {
    pub fn featured_settled(&self) -> bool {
        self.sources.iter().all(Source::featured_settled)
    }

    pub fn clear(&mut self) {
        // Keep the request sequence across account changes so late responses cannot
        // write into a new session, even when the same account signs in again.
        self.sources.clear();
        self.live_refresh = None;
        self.featured_refresh = None;
        self.early_feature = false;
    }

    pub fn sync(&mut self, servers: &[Server]) {
        self.early_feature = false;
        let mut previous = std::mem::take(&mut self.sources);
        for server in servers {
            let Some(account) = server.identity() else {
                continue;
            };
            let origin = account.key();
            let source = previous
                .iter()
                .position(|s| s.origin == origin)
                .map(|i| previous.swap_remove(i))
                .unwrap_or_else(|| Source {
                    origin,
                    host: account.server.trim_end_matches('/').to_string(),
                    feeds: Default::default(),
                });
            self.sources.push(source);
        }
    }

    fn feed_mut(&mut self, origin: &str, feed: HomeFeed) -> Option<&mut Feed> {
        Some(&mut self.sources.iter_mut().find(|s| s.origin == origin)?.feeds[feed.index()])
    }

    pub fn begin(&mut self, origin: &str, feed: HomeFeed) -> Option<u64> {
        self.next_request += 1;
        let request = self.next_request;
        let slot = self.feed_mut(origin, feed)?;
        slot.cancelled.store(true, Ordering::Relaxed);
        slot.cancelled = Arc::default();
        slot.pending = Some(request);
        Some(request)
    }

    #[cfg(test)]
    fn finish(
        &mut self,
        origin: &str,
        feed: HomeFeed,
        request: u64,
        result: Result<Vec<Item>>,
    ) -> bool {
        self.finish_payload(origin, feed, request, result.map(HomePayload::Items))
    }

    pub fn finish_payload(
        &mut self,
        origin: &str,
        feed: HomeFeed,
        request: u64,
        result: Result<HomePayload>,
    ) -> bool {
        let Some(slot) = self.feed_mut(origin, feed) else {
            return false;
        };
        if slot.pending != Some(request) {
            return false;
        }
        slot.pending = None;
        match result {
            Ok(HomePayload::Rows(rows)) => {
                slot.rows = rows;
                slot.status = FeedStatus::Ready;
            }
            Ok(HomePayload::Items(mut items)) => {
                for item in &mut items {
                    item.origin = Some(origin.to_string());
                }
                slot.items = items;
                slot.status = FeedStatus::Ready;
            }
            Err(e) => slot.status = FeedStatus::Failed(e.to_string()),
        }
        true
    }

    pub fn shelves(
        &self,
        prefs: &HomePreferences,
        now: chrono::DateTime<chrono::Utc>,
    ) -> Vec<Shelf> {
        let mut shelves = home_shelves(
            self.sources
                .iter()
                .map(|s| s.feeds.each_ref().map(|f| f.items.as_slice())),
            self.sources.len() > 1,
            |item| !prefs.dismissed.iter().any(|title| title.contains(item)),
        );
        use crate::jellyfin::recommendations::MediaKind::{Movie, Series};
        shelves.extend(ranked_shelves(self.sources.iter().map(|s| {
            [Movie, Series].map(|kind| s.feeds[HomeFeed::Ranked(kind).index()].rows.as_slice())
        })));
        let order = prefs.layout.shelf_order();
        if let Some(live) = shelves.iter_mut().find(|s| s.kind == ShelfKind::LiveNow) {
            live.items.retain(|item| {
                item.live_minutes_left(now).is_some()
                    && (!prefs.layout.live_sport_only
                        || item.current_program.as_ref().and_then(|p| p.is_sports) == Some(true))
            });
            shelves.retain(|s| !s.items.is_empty());
        }
        shelves.sort_by_key(|shelf| order.iter().position(|&kind| kind == shelf.kind));
        shelves
    }

    pub fn loading(&self) -> bool {
        self.sources
            .iter()
            .flat_map(|s| &s.feeds)
            .any(|f| f.pending.is_some())
    }

    pub fn server_status(&self, origin: &str) -> &'static str {
        let Some(source) = self.sources.iter().find(|s| s.origin == origin) else {
            return "Connecting";
        };
        let ready = source
            .feeds
            .iter()
            .any(|f| matches!(f.status, FeedStatus::Ready));
        let failed = source
            .feeds
            .iter()
            .any(|f| matches!(f.status, FeedStatus::Failed(_)));
        match (ready, failed) {
            (true, false) => "Connected",
            (true, true) => "Limited",
            _ if self.source_unavailable(source) => "Unavailable",
            _ => "Connecting",
        }
    }

    pub fn continue_ready(&self, origin: Option<&str>) -> bool {
        self.sources
            .iter()
            .find(|s| Some(s.origin.as_str()) == origin)
            .is_some_and(|s| {
                [HomeFeed::Resume, HomeFeed::NextUp].iter().all(|feed| {
                    let slot = &s.feeds[feed.index()];
                    slot.pending.is_none() && matches!(slot.status, FeedStatus::Ready)
                })
            })
    }

    pub fn unavailable(&self) -> bool {
        !self.sources.is_empty() && self.sources.iter().all(|s| self.source_unavailable(s))
    }

    fn source_unavailable(&self, source: &Source) -> bool {
        HomeFeed::ALL.into_iter().all(|feed| {
            let slot = &source.feeds[feed.index()];
            matches!(slot.status, FeedStatus::Failed(_))
                || matches!(
                    feed,
                    HomeFeed::Discovery(_) | HomeFeed::Ranked(_) | HomeFeed::Featured
                ) && matches!(slot.status, FeedStatus::Idle)
                    && slot.pending.is_none()
        })
    }

    pub fn failures(&self) -> impl Iterator<Item = (&str, &str, Vec<(HomeFeed, &str)>)> {
        self.sources.iter().filter_map(|source| {
            let failures: Vec<_> = HomeFeed::ALL
                .into_iter()
                .filter_map(|feed| {
                    let slot = &source.feeds[feed.index()];
                    if slot.pending.is_none()
                        && let FeedStatus::Failed(error) = &slot.status
                    {
                        Some((feed, error.as_str()))
                    } else {
                        None
                    }
                })
                .collect();
            (!failures.is_empty()).then_some((
                source.origin.as_str(),
                source.host.as_str(),
                failures,
            ))
        })
    }

    pub fn update_items(&mut self, update: impl Fn(&mut Item)) {
        for item in self
            .sources
            .iter_mut()
            .flat_map(|s| &mut s.feeds)
            .flat_map(|f| {
                f.items
                    .iter_mut()
                    .chain(f.rows.iter_mut().flat_map(|r| &mut r.items))
            })
        {
            update(item);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.sources.is_empty()
    }

    pub fn feed_idle(&self, origin: &str, feed: HomeFeed) -> bool {
        self.sources
            .iter()
            .find(|source| source.origin == origin)
            .is_some_and(|source| source.feeds[feed.index()].pending.is_none())
    }

    pub fn cancellation(&self, origin: &str, feed: HomeFeed) -> Option<Arc<AtomicBool>> {
        let source = self.sources.iter().find(|source| source.origin == origin)?;
        Some(source.feeds[feed.index()].cancelled.clone())
    }

    pub fn reset_featured(&mut self, reload: bool) {
        self.early_feature = false;
        if reload {
            for source in &mut self.sources {
                source.feeds[HomeFeed::Featured.index()] = Feed::default();
            }
        }
    }

    pub fn apply_preferences(&mut self, prefs: &HomePreferences) {
        self.early_feature = false;
        for feed in HomeFeed::ALL {
            // Featured was separately reset only on an explicit banner preference change.
            if feed != HomeFeed::Featured && !home_feed_enabled(prefs, feed) {
                for source in &mut self.sources {
                    let slot = &mut source.feeds[feed.index()];
                    if slot.pending.is_some() || !matches!(slot.status, FeedStatus::Idle) {
                        *slot = Feed::default();
                    }
                }
            }
        }
    }

    pub fn mark_featured_refreshed(&mut self, day: chrono::NaiveDate, now: Instant) {
        self.featured_refresh = Some((day, now));
    }

    pub fn mark_live_refreshed(&mut self, now: Instant) {
        self.live_refresh = Some(now);
    }

    pub fn live_due(&self, now: Instant) -> bool {
        self.live_refresh
            .is_some_and(|last| now.saturating_duration_since(last) >= Duration::from_secs(60))
    }

    /// Return whether this scheduled refresh also needs the new day's personal candidates.
    pub fn featured_due(&mut self, today: chrono::NaiveDate, now: Instant) -> Option<bool> {
        let (day, last) = self.featured_refresh?;
        if (today == day && now.saturating_duration_since(last) < Duration::from_secs(15 * 60))
            || !self.featured_settled()
        {
            return None;
        }
        self.mark_featured_refreshed(today, now);
        Some(today != day)
    }

    pub fn early_lineup(
        &mut self,
        prefs: &HomePreferences,
        today: chrono::NaiveDate,
        now: Instant,
    ) -> Option<Item> {
        let (_, last) = self.featured_refresh?;
        if prefs.featured.modes.is_empty()
            || self.featured_settled()
            || now.saturating_duration_since(last) < Duration::from_secs(2)
        {
            return None;
        }
        let ready: Vec<_> = self
            .sources
            .iter()
            .filter(|source| source.featured_settled())
            .collect();
        if ready.is_empty() {
            return None;
        }
        let shelves = home_shelves(
            ready
                .iter()
                .map(|source| source.feeds.each_ref().map(|feed| feed.items.as_slice())),
            ready.len() > 1,
            |item| !prefs.dismissed.iter().any(|title| title.contains(item)),
        );
        let personal = ready
            .iter()
            .flat_map(|source| &source.feeds[HomeFeed::Featured.index()].items);
        let lead = lineup(&shelves, personal, &prefs.featured, today, None)
            .into_iter()
            .next()?;
        self.early_feature = true;
        Some(lead)
    }

    pub fn featured_lineup(
        &mut self,
        shelves: &[Shelf],
        prefs: &HomePreferences,
        today: chrono::NaiveDate,
        current_lead: Option<&Item>,
    ) -> Vec<Item> {
        let keep = std::mem::take(&mut self.early_feature)
            .then_some(current_lead)
            .flatten();
        let personal = self
            .sources
            .iter()
            .flat_map(|source| &source.feeds[HomeFeed::Featured.index()].items);
        lineup(shelves, personal, &prefs.featured, today, keep)
    }

    pub fn feedback_candidates(&self) -> impl Iterator<Item = &Item> {
        self.sources
            .iter()
            .flat_map(|source| &source.feeds)
            .flat_map(|feed| &feed.items)
    }
}

pub fn home_feed_enabled(prefs: &HomePreferences, feed: HomeFeed) -> bool {
    match feed {
        HomeFeed::Ranked(kind) => {
            prefs.use_rustyfin()
                && ShelfKind::ALL.into_iter().any(|slot| {
                    slot.ranked()
                        && prefs.layout.visible(slot)
                        && (!matches!(slot, ShelfKind::MoviePicks | ShelfKind::SeriesPicks)
                            || slot == crate::jellyfin::recommendations::per_kind(kind))
                })
        }
        HomeFeed::Discovery(ShelfKind::BecauseYouWatched) => {
            !prefs.use_rustyfin() && prefs.shelf_visible(ShelfKind::BecauseYouWatched)
        }
        HomeFeed::Featured => prefs.featured.modes.contains(&FeaturedMode::ForYou),
        HomeFeed::Discovery(kind) => prefs.layout.visible(kind),
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preferences::{DismissedTitle, Preferences, RemovalScope};

    fn server(name: &str) -> Server {
        Server::restore(
            serde_json::from_value(serde_json::json!({
                "server": format!("http://{name}.example:8096"), "device":"fixture","user":name,"token":"test"
            })).unwrap(),
            super::super::ClientConfig {
                device_name: "Fixture".into(),
                installation_id: "fixture".into(),
                app_version: "0.0.0".into(),
                storage: crate::preferences::StorageRoots { data: std::env::temp_dir(), cache: std::env::temp_dir() },
            },
        ).unwrap()
    }

    fn item(id: &str) -> Item {
        serde_json::from_value(serde_json::json!({"Id":id, "Name":id, "Type":"Movie", "UserData":{"PlaybackPositionTicks":200}})).unwrap()
    }

    #[test]
    fn dismissing_a_series_survives_refresh_and_keeps_resume_progress() {
        let mut home = Home::default();
        home.sync(&[server("primary"), server("secondary")]);
        let primary = home.sources[0].origin.clone();
        let secondary = home.sources[1].origin.clone();
        let episode = |id: &str, series: &str, position: u64| {
            serde_json::from_value(serde_json::json!({
                "Id": id,
                "Name": "Episode",
                "Type": "Episode",
                "SeriesId": series,
                "SeriesName": "Test show",
                "ProviderIds": { "Imdb": "tt1234" },
                "UserData": { "PlaybackPositionTicks": position }
            }))
            .unwrap()
        };
        let resume = home.begin(&primary, HomeFeed::Resume).unwrap();
        home.finish(
            &primary,
            HomeFeed::Resume,
            resume,
            Ok(vec![episode("first", "series", 200)]),
        );
        let resume = home.begin(&secondary, HomeFeed::Resume).unwrap();
        home.finish(
            &secondary,
            HomeFeed::Resume,
            resume,
            Ok(vec![episode("copy", "linked-series", 100)]),
        );
        let mut prefs = HomePreferences::default();
        let shelf = home.shelves(&prefs, chrono::Utc::now());
        let dismissal = DismissedTitle::from_item(&shelf[0].items[0], RemovalScope::Series);
        assert_eq!(dismissal.copies.len(), 2);
        prefs.dismissed.push(dismissal);
        assert!(home.shelves(&prefs, chrono::Utc::now()).is_empty());

        let next = home.begin(&primary, HomeFeed::NextUp).unwrap();
        home.finish(
            &primary,
            HomeFeed::NextUp,
            next,
            Ok(vec![episode("next", "series", 0)]),
        );
        assert!(home.shelves(&prefs, chrono::Utc::now()).is_empty());
        assert_eq!(
            home.sources[0].feeds[HomeFeed::Resume.index()].items[0].position(),
            200
        );
        assert_eq!(
            home.shelves(&HomePreferences::default(), chrono::Utc::now())[0].items[0].position(),
            200
        );
        prefs.dismissed.clear();
        assert_eq!(
            home.shelves(&prefs, chrono::Utc::now())[0].items[0].position(),
            200
        );
    }

    #[test]
    fn removing_one_episode_leaves_other_episodes_eligible_and_undo_keeps_progress() {
        let mut home = Home::default();
        home.sync(&[server("primary")]);
        let origin = home.sources[0].origin.clone();
        let episode = |id: &str| Item {
            kind: "Episode".into(),
            series_id: Some("show".into()),
            series_name: Some("The show".into()),
            ..item(id)
        };
        let resume = home.begin(&origin, HomeFeed::Resume).unwrap();
        home.finish(
            &origin,
            HomeFeed::Resume,
            resume,
            Ok(vec![episode("first"), item("film")]),
        );
        let next = home.begin(&origin, HomeFeed::NextUp).unwrap();
        home.finish(
            &origin,
            HomeFeed::NextUp,
            next,
            Ok(vec![episode("first"), episode("second")]),
        );
        let mut prefs = HomePreferences::default();
        let shelf = home.shelves(&prefs, chrono::Utc::now());
        for card in &shelf[0].items {
            prefs
                .dismissed
                .push(DismissedTitle::from_item(card, RemovalScope::Item));
        }
        let restored: HomePreferences =
            serde_json::from_slice(&serde_json::to_vec(&prefs).unwrap()).unwrap();
        let shelf = home.shelves(&restored, chrono::Utc::now());
        assert_eq!(shelf[0].items.len(), 1);
        assert_eq!(shelf[0].items[0].id, "second");
        prefs.dismissed.clear();
        let shelf = home.shelves(&prefs, chrono::Utc::now());
        assert_eq!(
            shelf[0]
                .items
                .iter()
                .map(|i| (i.id.as_str(), i.position()))
                .collect::<Vec<_>>(),
            [("first", 200), ("film", 200)]
        );
    }

    #[test]
    fn older_profiles_get_standard_home_and_new_layout_round_trips() {
        let mut prefs: Preferences = serde_json::from_str(r#"{"rotate":false}"#).unwrap();
        assert_eq!(prefs.home.layout.shelf_order(), ShelfKind::ALL);
        assert!(!prefs.rotate);
        prefs
            .home
            .layout
            .move_shelf_to(ShelfKind::RecentMovies, ShelfKind::RecentTv);
        prefs.home.layout.hidden.push(ShelfKind::RecentTv);
        prefs.home.layout.pin_favourites = true;
        prefs
            .home
            .layout
            .pinned_libraries
            .push("library".to_owned());
        let loaded: Preferences =
            serde_json::from_slice(&serde_json::to_vec(&prefs).unwrap()).unwrap();
        let mut expected = ShelfKind::ALL;
        expected.swap(1, 2);
        assert_eq!(loaded.home.layout.shelf_order(), expected);
        assert_eq!(loaded.home.layout.hidden, [ShelfKind::RecentTv]);
        assert!(loaded.home.layout.pin_favourites);
        assert_eq!(loaded.home.layout.pinned_libraries, ["library"]);
    }

    #[test]
    fn switching_providers_preserves_local_settings_and_uses_only_the_selected_feed() {
        use crate::jellyfin::recommendations::MediaKind;
        use crate::preferences::RecommendationMode;
        let ranked = HomeFeed::Ranked(MediaKind::Movie);
        let native = HomeFeed::Discovery(ShelfKind::BecauseYouWatched);
        let enabled = home_feed_enabled;
        let mut prefs = HomePreferences::default();
        prefs.recommendations = RecommendationMode::PersonalAdditions;
        prefs.layout.toggle(ShelfKind::TopPicks);
        assert!(enabled(&prefs, ranked) && !enabled(&prefs, native));
        prefs.set_use_rustyfin(false);
        assert!(enabled(&prefs, native) && !enabled(&prefs, ranked));
        assert!(!prefs.shelf_visible(ShelfKind::TopPicks));
        prefs.toggle_shelf(ShelfKind::BecauseYouWatched);
        let mut saved: HomePreferences =
            serde_json::from_slice(&serde_json::to_vec(&prefs).unwrap()).unwrap();
        assert!(!enabled(&saved, native));
        saved.set_use_rustyfin(true);
        assert!(saved.recommendations == RecommendationMode::PersonalAdditions);
        assert!(saved.shelf_visible(ShelfKind::TopPicks));
        assert!(!saved.layout.visible(ShelfKind::BecauseYouWatched));
        saved.set_use_rustyfin(false);
        assert!(!enabled(&saved, native));
    }

    #[test]
    fn optional_shelves_stay_off_until_enabled_even_after_moving_an_older_layout() {
        let mut prefs: Preferences = serde_json::from_value(serde_json::json!({"home":{"layout":{
            "shelves":["RecentTv","Continue","RecentMovies"],"hidden":["RecentMovies"]
        }}}))
        .unwrap();
        let layout = &mut prefs.home.layout;
        for kind in ShelfKind::ALL.into_iter().filter(|k| k.optional()) {
            assert!(!layout.visible(kind));
            layout.move_shelf_to(kind, ShelfKind::Continue);
            assert!(!layout.visible(kind));
            layout.toggle(kind);
        }
        layout.toggle(ShelfKind::LiveNow);
        let loaded: Preferences =
            serde_json::from_slice(&serde_json::to_vec(&prefs).unwrap()).unwrap();
        assert_eq!(
            loaded.home.layout.shelf_order(),
            prefs.home.layout.shelf_order()
        );
        assert!(!loaded.home.layout.visible(ShelfKind::LiveNow));
        assert!(!loaded.home.layout.visible(ShelfKind::RecentMovies));
        assert!(loaded.home.layout.visible(ShelfKind::HdrShowcase));
        assert!(
            !Preferences::default()
                .home
                .layout
                .visible(ShelfKind::HdrShowcase)
        );
    }

    #[test]
    fn home_keeps_ready_feeds_and_ignores_superseded_responses() {
        let mut home = Home::default();
        let prefs = HomePreferences::default();
        home.sync(&[server("primary"), server("secondary")]);
        let primary = home.sources[0].origin.clone();
        let secondary = home.sources[1].origin.clone();
        let slow = home.begin(&secondary, HomeFeed::RecentMovies).unwrap();
        let resume = home.begin(&primary, HomeFeed::Resume).unwrap();
        home.finish(
            &primary,
            HomeFeed::Resume,
            resume,
            Ok(vec![item("unfinished")]),
        );
        let movies = home.begin(&primary, HomeFeed::RecentMovies).unwrap();
        home.finish(
            &primary,
            HomeFeed::RecentMovies,
            movies,
            Ok(vec![item("film")]),
        );
        assert_eq!(
            home.shelves(&prefs, chrono::Utc::now())[0].items[0].id,
            "unfinished"
        );
        assert_eq!(
            home.shelves(&prefs, chrono::Utc::now())[1].items[0]
                .origin
                .as_deref(),
            Some(primary.as_str())
        );
        assert!(home.loading());

        let old = home.begin(&primary, HomeFeed::RecentMovies).unwrap();
        let new = home.begin(&primary, HomeFeed::RecentMovies).unwrap();
        home.finish(
            &primary,
            HomeFeed::RecentMovies,
            new,
            Err(anyhow::anyhow!("unavailable")),
        );
        assert!(!home.finish(&primary, HomeFeed::RecentMovies, old, Ok(vec![])));
        assert_eq!(
            home.shelves(&prefs, chrono::Utc::now())[1].items[0].id,
            "film"
        );
        assert_eq!(home.failures().count(), 1);
        assert!(!home.unavailable());

        let retry = home.begin(&primary, HomeFeed::RecentMovies).unwrap();
        home.finish(&primary, HomeFeed::RecentMovies, retry, Ok(vec![]));
        assert_eq!(home.shelves(&prefs, chrono::Utc::now()).len(), 1);
        assert_eq!(home.failures().count(), 0);
        home.sync(&[server("primary")]);
        assert!(!home.finish(
            &secondary,
            HomeFeed::RecentMovies,
            slow,
            Ok(vec![item("private")])
        ));
    }

    #[test]
    fn ranked_results_keep_their_account_and_ignore_replaced_requests() {
        use crate::jellyfin::recommendations::MediaKind::Movie;
        use crate::jellyfin::{Shelf, federation::HomePayload};
        let mut home = Home::default();
        home.sync(&[server("first"), server("second")]);
        let a = home.sources[0].origin.clone();
        let b = home.sources[1].origin.clone();
        let feed = HomeFeed::Ranked(Movie);
        let payload = |origin: &str, prefix: &str| {
            let mut local = item("colliding-id");
            local.name = prefix.to_owned();
            local.origin = Some(origin.to_owned());
            let mut edition = item(prefix);
            edition.origin = local.origin.clone();
            edition.provider_ids = Some([("Imdb".into(), "tt1".into())].into());
            HomePayload::Rows(vec![
                Shelf {
                    kind: ShelfKind::TopPicks,
                    custom_heading: None,
                    items: vec![local.clone(), edition],
                },
                Shelf {
                    kind: ShelfKind::BecauseYouWatched,
                    custom_heading: Some(format!("Because You Watched {prefix}")),
                    items: vec![local],
                },
            ])
        };
        let old = home.begin(&a, feed).unwrap();
        let cancelled = home.feed_mut(&a, feed).unwrap().cancelled.clone();
        let new = home.begin(&a, feed).unwrap();
        assert!(cancelled.load(super::Ordering::Relaxed));
        let slow = home.begin(&b, feed).unwrap();
        assert!(home.finish_payload(&a, feed, new, Ok(payload(&a, "Primary"))));
        assert!(!home.finish_payload(&a, feed, old, Ok(payload(&a, "Stale"))));
        assert_eq!(
            home.shelves(&HomePreferences::default(), chrono::Utc::now())
                .iter()
                .find(|r| r.kind == ShelfKind::TopPicks)
                .unwrap()
                .items
                .len(),
            2
        );
        assert!(home.finish_payload(&b, feed, slow, Ok(payload(&b, "Secondary"))));
        let rows = home.shelves(&HomePreferences::default(), chrono::Utc::now());
        let picks = &rows
            .iter()
            .find(|r| r.kind == ShelfKind::TopPicks)
            .unwrap()
            .items;
        assert_eq!(picks.len(), 3);
        assert_eq!(picks[0].origin.as_ref(), Some(&a));
        assert_eq!(picks[1].origin.as_ref(), Some(&b));
        assert_eq!(picks[2].id, "Primary");
        assert_eq!(picks[2].copies[0].origin.as_ref(), Some(&b));
        let because = rows
            .iter()
            .find(|r| r.kind == ShelfKind::BecauseYouWatched)
            .unwrap();
        assert_eq!(because.heading(), "Because You Watched Primary");
        assert_eq!(because.items.len(), 1);
        let old = home.begin(&a, feed).unwrap();
        home.clear();
        home.sync(&[server("first")]);
        assert!(!home.finish_payload(&a, feed, old, Ok(payload(&a, "Previous login"))));
    }

    #[test]
    fn home_distinguishes_an_empty_success_from_all_requests_failing() {
        let mut home = Home::default();
        let prefs = HomePreferences::default();
        let server = server("primary");
        home.sync(std::slice::from_ref(&server));
        let key = home.sources[0].origin.clone();
        for feed in HomeFeed::ALL {
            let request = home.begin(&key, feed).unwrap();
            home.finish(&key, feed, request, Err(anyhow::anyhow!("unreachable")));
        }
        assert!(home.unavailable());
        assert!(!home.loading());
        let retry = home.begin(&key, HomeFeed::RecentTv).unwrap();
        // Offline downloads stay available while an explicit retry is pending.
        assert!(home.unavailable());
        assert!(home.loading());
        home.finish(&key, HomeFeed::RecentTv, retry, Ok(vec![]));
        assert!(!home.unavailable());
        assert!(home.shelves(&prefs, chrono::Utc::now()).is_empty());

        let old = home.begin(&key, HomeFeed::Resume).unwrap();
        home.clear();
        home.sync(&[server]);
        home.begin(&key, HomeFeed::Resume);
        assert!(!home.finish(
            &key,
            HomeFeed::Resume,
            old,
            Ok(vec![item("previous-session")])
        ));
        assert!(home.shelves(&prefs, chrono::Utc::now()).is_empty());
    }
}
