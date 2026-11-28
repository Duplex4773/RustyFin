use super::*;
use crate::jellyfin::federation::{HomeFeed, home_shelves};
use crate::preferences::{DismissedTitle, FeaturedMode, HomePreferences, ResumeKey};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

#[derive(Clone, Copy)]
pub(super) enum RemovalScope {
    Item,
    Series,
}

#[derive(Clone, PartialEq, Eq)]
pub(super) enum HomeNotice {
    Continue(DismissedTitle),
    Hidden(DismissedTitle),
    MoreLike(DismissedTitle),
}

impl HomeNotice {
    pub(super) fn title(&self) -> &DismissedTitle {
        match self {
            Self::Continue(t) | Self::Hidden(t) | Self::MoreLike(t) => t,
        }
    }
    pub(super) fn caption(&self) -> &'static str {
        match self {
            Self::Continue(_) => "Removed from Continue Watching",
            Self::Hidden(_) => "Hidden from Featured",
            Self::MoreLike(_) => "Saved for more suggestions in For You",
        }
    }
}

struct CardPosition {
    origin: Option<String>,
    id: String,
    slot: f32,
    opacity: f32,
}

pub(super) struct ContinueReflow {
    before: Vec<CardPosition>,
    start: Instant,
}

impl ContinueReflow {
    pub(super) fn progress(&self, now: Instant) -> f32 {
        let t = (now.duration_since(self.start).as_secs_f32() / 0.19).min(1.);
        1. - (1. - t).powi(3)
    }

    // Store slots instead of pixels so resizing the window mid-transition
    // keeps the moving cards aligned with the current shelf geometry.
    pub(super) fn position(&self, item: &Item, index: usize, t: f32) -> (f32, f32) {
        let slot = index as f32;
        let Some(old) = self
            .before
            .iter()
            .find(|p| p.origin == item.origin && p.id == item.id)
        else {
            return (slot, t);
        };
        (
            slot + (old.slot - slot) * (1. - t),
            old.opacity + (1. - old.opacity) * t,
        )
    }
}

impl DismissedTitle {
    pub(super) fn from_item(item: &Item, scope: RemovalScope) -> Self {
        let mut copies = Vec::new();
        for copy in std::iter::once(item).chain(&item.copies) {
            if let Some(account) = &copy.origin {
                let title = match scope {
                    RemovalScope::Item => &copy.id,
                    RemovalScope::Series => copy.series_id.as_ref().unwrap_or(&copy.id),
                };
                let key = ResumeKey {
                    account: account.clone(),
                    title: title.clone(),
                };
                if !copies.contains(&key) {
                    copies.push(key);
                }
            }
        }
        let name = match (&item.series_name, scope) {
            (Some(series), RemovalScope::Series) => series.clone(),
            (Some(_), RemovalScope::Item) => format!("{} · {}", item.caption(), item.name),
            (None, _) => item.name.clone(),
        };
        Self {
            name,
            copies,
            providers: Vec::new(),
        }
    }

    pub(super) fn contains(&self, item: &Item) -> bool {
        self.copies.iter().any(|key| {
            // Jellyfin item and series IDs share a namespace. Existing profile
            // entries for a whole series already store its series ID.
            item.origin.as_ref() == Some(&key.account)
                && (item.id == key.title
                    || (item.kind == "Episode" && item.series_id.as_ref() == Some(&key.title)))
        })
    }
}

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
            .filter(|f| !matches!(f, HomeFeed::Discovery(_)))
            .all(|f| self.feeds[f.index()].pending.is_none())
    }
}

#[derive(Default)]
pub(super) struct Home {
    sources: Vec<Source>,
    next_request: u64,
    live_refresh: Option<Instant>,
    featured_refresh: Option<(chrono::NaiveDate, Instant)>,
    early_feature: bool,
}

impl Home {
    fn featured_settled(&self) -> bool {
        self.sources.iter().all(Source::featured_settled)
    }

    pub(super) fn clear(&mut self) {
        // Keep the request sequence across account changes so late responses cannot
        // write into a new session, even when the same account signs in again.
        self.sources.clear();
        self.live_refresh = None;
        self.featured_refresh = None;
        self.early_feature = false;
    }

    fn sync(&mut self, servers: &[Server]) {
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

    fn begin(&mut self, origin: &str, feed: HomeFeed) -> Option<u64> {
        self.next_request += 1;
        let request = self.next_request;
        let slot = self.feed_mut(origin, feed)?;
        slot.cancelled.store(true, Ordering::Relaxed);
        slot.cancelled = Arc::default();
        slot.pending = Some(request);
        Some(request)
    }

    fn finish(
        &mut self,
        origin: &str,
        feed: HomeFeed,
        request: u64,
        result: Result<Vec<Item>>,
    ) -> bool {
        let Some(slot) = self.feed_mut(origin, feed) else {
            return false;
        };
        if slot.pending != Some(request) {
            return false;
        }
        slot.pending = None;
        match result {
            Ok(mut items) => {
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

    fn shelves(&self, prefs: &HomePreferences) -> Vec<Shelf> {
        let mut shelves = home_shelves(
            self.sources
                .iter()
                .map(|s| s.feeds.each_ref().map(|f| f.items.as_slice())),
            self.sources.len() > 1,
            |item| !prefs.dismissed.iter().any(|title| title.contains(item)),
        );
        let order = prefs.layout.shelf_order();
        if let Some(live) = shelves.iter_mut().find(|s| s.kind == ShelfKind::LiveNow) {
            let now = chrono::Utc::now();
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

    pub(super) fn loading(&self) -> bool {
        self.sources
            .iter()
            .flat_map(|s| &s.feeds)
            .any(|f| f.pending.is_some())
    }

    pub(super) fn server_status(&self, origin: &str) -> &'static str {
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

    pub(super) fn continue_ready(&self, origin: Option<&str>) -> bool {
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

    pub(super) fn unavailable(&self) -> bool {
        !self.sources.is_empty() && self.sources.iter().all(|s| self.source_unavailable(s))
    }

    fn source_unavailable(&self, source: &Source) -> bool {
        HomeFeed::ALL.into_iter().all(|feed| {
            let slot = &source.feeds[feed.index()];
            matches!(slot.status, FeedStatus::Failed(_))
                || matches!(feed, HomeFeed::Discovery(_) | HomeFeed::Featured)
                    && matches!(slot.status, FeedStatus::Idle)
                    && slot.pending.is_none()
        })
    }

    pub(super) fn failures(&self) -> impl Iterator<Item = (&str, &str, Vec<(HomeFeed, &str)>)> {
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

    pub(super) fn update_items(&mut self, update: impl Fn(&mut Item)) {
        for item in self
            .sources
            .iter_mut()
            .flat_map(|s| &mut s.feeds)
            .flat_map(|f| &mut f.items)
        {
            update(item);
        }
    }
}

impl Library {
    pub(super) fn reset_home_cache(&mut self) {
        self.home.clear();
        self.shelves.clear();
        self.featured.clear();
        self.hero = 0;
        self.home_undo = None;
        self.home_dirty = true;
    }

    fn capture_continue_positions(&mut self) {
        let previous = self.state.continue_reflow.take();
        if !matches!(self.state.screen, Screen::Discover) || !scrolling::animations_enabled() {
            return;
        }
        let now = Instant::now();
        let before = self
            .shelves
            .iter()
            .find(|shelf| shelf.kind == ShelfKind::Continue)
            .into_iter()
            .flat_map(|shelf| &shelf.items)
            .enumerate()
            .map(|(index, item)| {
                let (slot, opacity) = previous.as_ref().map_or((index as f32, 1.), |motion| {
                    motion.position(item, index, motion.progress(now))
                });
                CardPosition {
                    origin: item.origin.clone(),
                    id: item.id.clone(),
                    slot,
                    opacity,
                }
            })
            .collect();
        self.state.continue_reflow = Some(ContinueReflow { before, start: now });
    }

    pub(super) fn save_home(&mut self, cx: &mut Context<Self>) {
        self.home.early_feature = false;
        for feed in HomeFeed::ALL {
            if let HomeFeed::Discovery(kind) = feed
                && !self.prefs.home.layout.visible(kind)
            {
                for source in &mut self.home.sources {
                    let slot = &mut source.feeds[feed.index()];
                    if slot.pending.is_some() || !matches!(slot.status, FeedStatus::Idle) {
                        *slot = Feed::default();
                    }
                }
            }
        }
        self.publish_home(true);
        self.save_preferences(cx);
    }

    pub(super) fn change_featured(&mut self, reload: bool, w: &Window, cx: &mut Context<Self>) {
        self.home.early_feature = false;
        if reload {
            for source in &mut self.home.sources {
                source.feeds[HomeFeed::Featured.index()] = Feed::default();
            }
            for server in self.browse_servers() {
                self.load_home_feed(&server, HomeFeed::Featured, w, cx);
            }
        }
        self.hero = 0;
        self.featured.clear();
        self.publish_home(self.home.featured_settled());
        self.save_preferences(cx);
        // When preference changes require new candidates, open on the new first pick.
        self.home.featured_refresh = Some((chrono::Local::now().date_naive(), Instant::now()));
    }

    pub(super) fn refresh_featured_if_due(&mut self, w: &Window, cx: &mut Context<Self>) {
        if !matches!(self.state.screen, Screen::Discover)
            || self.player.is_some()
            || self.popup_menu.is_some()
        {
            return;
        }
        let Some((day, last)) = self.home.featured_refresh else {
            return;
        };
        // Give accounts a moment to finish together. An unavailable second server
        // must not leave the banner empty when another account already has a lineup.
        if self.featured.is_empty()
            && !self.home.featured_settled()
            && last.elapsed() >= Duration::from_secs(2)
        {
            let ready: Vec<_> = self
                .home
                .sources
                .iter()
                .filter(|s| s.featured_settled())
                .collect();
            if !ready.is_empty() {
                let shelves = home_shelves(
                    ready
                        .iter()
                        .map(|s| s.feeds.each_ref().map(|f| f.items.as_slice())),
                    ready.len() > 1,
                    |i| !self.prefs.home.dismissed.iter().any(|t| t.contains(i)),
                );
                let personal = ready
                    .iter()
                    .flat_map(|s| &s.feeds[HomeFeed::Featured.index()].items);
                let mut lineup = super::featured::lineup(
                    &shelves,
                    personal,
                    &self.prefs.home.featured,
                    chrono::Local::now().date_naive(),
                );
                if !lineup.is_empty() {
                    lineup.truncate(1);
                    self.update_featured(lineup);
                    self.home.early_feature = true;
                    cx.notify();
                }
            }
        }
        let today = chrono::Local::now().date_naive();
        if today == day && last.elapsed() < Duration::from_secs(15 * 60) {
            return;
        }
        if !self.home.featured_settled() {
            return;
        }
        self.home.featured_refresh = Some((today, Instant::now()));
        for server in self.browse_servers() {
            for feed in [
                HomeFeed::Resume,
                HomeFeed::NextUp,
                HomeFeed::RecentTv,
                HomeFeed::RecentMovies,
            ] {
                self.load_home_feed(&server, feed, w, cx);
            }
            if today != day {
                self.load_home_feed(&server, HomeFeed::Featured, w, cx);
            }
        }
    }

    pub(super) fn toggle_home_shelf(
        &mut self,
        kind: ShelfKind,
        w: &Window,
        cx: &mut Context<Self>,
    ) {
        self.prefs.home.layout.toggle(kind);
        if kind.optional() && self.prefs.home.layout.visible(kind) {
            let feed = HomeFeed::Discovery(kind);
            for server in self.browse_servers() {
                self.load_home_feed(&server, feed, w, cx);
            }
        }
        self.save_home(cx);
    }

    pub(super) fn refresh_live_shelf(&mut self, w: &Window, cx: &mut Context<Self>) {
        if self.prefs.home.layout.visible(ShelfKind::LiveNow)
            && matches!(self.state.screen, Screen::Discover)
            && self.player.is_none()
            && self
                .home
                .live_refresh
                .is_some_and(|last| last.elapsed() >= Duration::from_secs(60))
        {
            let feed = HomeFeed::Discovery(ShelfKind::LiveNow);
            for server in self.browse_servers() {
                if server.identity().is_some_and(|a| {
                    self.home
                        .feed_mut(&a.key(), feed)
                        .is_some_and(|slot| slot.pending.is_none())
                }) {
                    self.load_home_feed(&server, feed, w, cx);
                }
            }
        }
    }

    pub(super) fn dismiss_continue(
        &mut self,
        item: &Item,
        scope: RemovalScope,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dismissal = DismissedTitle::from_item(item, scope);
        if dismissal.copies.is_empty() || self.prefs.home.dismissed.contains(&dismissal) {
            return;
        }
        self.capture_continue_positions();
        self.prefs.home.dismissed.push(dismissal.clone());
        self.home_undo = Some(HomeNotice::Continue(dismissal));
        self.shelf_light.hovered = None;
        self.save_home(cx);
        if self.keyboard {
            let view = cx.weak_entity();
            w.defer(cx, move |w, cx| {
                let _ = view.update(cx, |s, _| {
                    if s.home_undo.is_some() && matches!(s.state.screen, Screen::Discover) {
                        s.home_undo_focus.focus(w);
                    }
                });
            });
        }
    }

    pub(super) fn restore_continue(&mut self, title: &DismissedTitle, cx: &mut Context<Self>) {
        self.capture_continue_positions();
        self.prefs
            .home
            .dismissed
            .retain(|dismissed| dismissed != title);
        if matches!(&self.home_undo, Some(HomeNotice::Continue(t)) if t == title) {
            self.home_undo = None;
        }
        self.save_home(cx);
    }

    pub(super) fn feature_feedback(
        &mut self,
        item: &Item,
        hide: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let title = DismissedTitle::for_feature(
            item,
            self.home
                .sources
                .iter()
                .flat_map(|s| &s.feeds)
                .flat_map(|feed| &feed.items),
        );
        let f = &mut self.prefs.home.featured;
        let list = if hide {
            &mut f.hidden
        } else {
            &mut f.more_like
        };
        if title.copies.is_empty() || list.iter().any(|t| t.matches_feature(item)) {
            return;
        }
        list.push(title.clone());
        self.home_undo = Some(if hide {
            HomeNotice::Hidden(title)
        } else {
            HomeNotice::MoreLike(title)
        });
        if !hide && f.mode == FeaturedMode::ForYou {
            for server in self.browse_servers() {
                self.load_home_feed(&server, HomeFeed::Featured, w, cx);
            }
        }
        self.save_home(cx);
        if self.keyboard {
            let handle = self.home_undo_focus.clone();
            w.defer(cx, move |w, _| handle.focus(w));
        }
    }

    pub(super) fn undo_home(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(action) = self.home_undo.take() else {
            return;
        };
        self.focus.focus(w);
        match action {
            HomeNotice::Continue(title) => self.restore_continue(&title, cx),
            HomeNotice::Hidden(title) => {
                self.prefs.home.featured.hidden.retain(|t| t != &title);
                self.save_home(cx);
            }
            HomeNotice::MoreLike(title) => {
                self.prefs.home.featured.more_like.retain(|t| t != &title);
                self.change_featured(true, w, cx);
            }
        }
    }

    pub(super) fn load_home(&mut self, w: &Window, cx: &mut Context<Self>) {
        if !self.home.sources.is_empty() && !self.home_dirty {
            cx.notify();
            return;
        }
        self.home_dirty = false;
        let servers = self.browse_servers();
        self.home.sync(&servers);
        self.home.featured_refresh = Some((chrono::Local::now().date_naive(), Instant::now()));
        self.publish_home(false);
        for server in servers {
            for feed in HomeFeed::ALL {
                self.load_home_feed(&server, feed, w, cx);
            }
        }
        cx.notify();
    }

    pub(super) fn load_home_feed(
        &mut self,
        server: &Server,
        feed: HomeFeed,
        w: &Window,
        cx: &mut Context<Self>,
    ) {
        if let HomeFeed::Discovery(kind) = feed
            && !self.prefs.home.layout.visible(kind)
        {
            return;
        }
        if feed == HomeFeed::Featured && self.prefs.home.featured.mode != FeaturedMode::ForYou {
            return;
        }
        let Some(origin) = server.identity().map(|a| a.key()) else {
            return;
        };
        let Some(request) = self.home.begin(&origin, feed) else {
            return;
        };
        if feed == HomeFeed::Discovery(ShelfKind::LiveNow) {
            self.home.live_refresh = Some(Instant::now());
        }
        let cancelled = self.home.feed_mut(&origin, feed).unwrap().cancelled.clone();
        let server = server.clone();
        let sport_only = self.prefs.home.layout.live_sport_only;
        let featured = self.prefs.home.featured.clone();
        let worker = cx
            .background_executor()
            .spawn(async move { server.home_items(feed, &cancelled, sport_only, &featured) });
        cx.spawn_in(w, async move |view, cx| {
            let result = worker.await;
            let _ = view.update(cx, |s, cx| {
                if s.home.finish(&origin, feed, request, result) {
                    let ready =
                        !matches!(feed, HomeFeed::Discovery(_)) && s.home.featured_settled();
                    s.publish_home(ready);
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn update_featured(&mut self, mut featured: Vec<Item>) {
        if std::mem::take(&mut self.home.early_feature)
            && let Some(lead) = self.featured.first()
        {
            featured.retain(|i| !super::featured::same_title(lead, i));
            featured.insert(0, lead.clone());
            featured.truncate(6);
        }
        let old = self.featured.get(self.hero);
        self.hero = old
            .and_then(|old| {
                featured
                    .iter()
                    .position(|i| i.id == old.id && i.origin == old.origin)
            })
            .unwrap_or(0);
        if old.map(|i| (&i.id, &i.origin)) != featured.get(self.hero).map(|i| (&i.id, &i.origin)) {
            self.last_slide = Instant::now();
        }
        self.featured = featured;
    }

    fn publish_home(&mut self, update_featured: bool) {
        let mut shelves = self.home.shelves(&self.prefs.home);
        if update_featured {
            let personal = self
                .home
                .sources
                .iter()
                .flat_map(|s| &s.feeds[HomeFeed::Featured.index()].items);
            let featured = super::featured::lineup(
                &shelves,
                personal,
                &self.prefs.home.featured,
                chrono::Local::now().date_naive(),
            );
            self.update_featured(featured);
        }
        shelves.retain(|shelf| self.prefs.home.layout.visible(shelf.kind));
        let active = self
            .server
            .as_ref()
            .and_then(Server::identity)
            .map(|a| a.key());
        for state in self
            .history
            .iter_mut()
            .chain(std::iter::once(&mut self.state))
        {
            if !matches!(state.screen, Screen::Discover)
                || (state.profile.is_some() && state.profile != active)
            {
                continue;
            }
            let Some(row) = state.shelf else {
                continue;
            };
            let Some(old) = self.shelves.get(row) else {
                state.shelf = None;
                state.selection = 0;
                continue;
            };
            state.shelf = shelves.iter().position(|s| s.kind == old.kind);
            state.selection = state.shelf.map_or(0, |row| {
                let items = &shelves[row].items;
                old.items
                    .get(state.selection)
                    .and_then(|old| {
                        items
                            .iter()
                            .position(|i| i.id == old.id && i.origin == old.origin)
                    })
                    .unwrap_or_else(|| state.selection.min(items.len().saturating_sub(1)))
            });
        }
        self.shelf_scroll = shelves
            .iter()
            .map(|shelf| {
                self.shelves
                    .iter()
                    .position(|s| s.kind == shelf.kind)
                    .and_then(|i| self.shelf_scroll.get(i))
                    .cloned()
                    .unwrap_or_default()
            })
            .collect();
        self.shelves = shelves;
    }
}

#[cfg(test)]
mod tests {
    use super::{
        DismissedTitle, Home, HomeFeed, HomePreferences, Item, RemovalScope, Server, ShelfKind,
    };
    use crate::preferences::Preferences;

    fn server(name: &str) -> Server {
        Server::restore(crate::jellyfin::Account {
            server: format!("http://{name}.example:8096"),
            device: "fixture".into(),
            user: name.into(),
            username: None,
            token: "test".into(),
        })
        .unwrap()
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
        let shelf = home.shelves(&prefs);
        let dismissal = DismissedTitle::from_item(&shelf[0].items[0], RemovalScope::Series);
        assert_eq!(dismissal.copies.len(), 2);
        prefs.dismissed.push(dismissal);
        assert!(home.shelves(&prefs).is_empty());

        let next = home.begin(&primary, HomeFeed::NextUp).unwrap();
        home.finish(
            &primary,
            HomeFeed::NextUp,
            next,
            Ok(vec![episode("next", "series", 0)]),
        );
        assert!(home.shelves(&prefs).is_empty());
        assert_eq!(
            home.sources[0].feeds[HomeFeed::Resume.index()].items[0].position(),
            200
        );
        assert_eq!(
            home.shelves(&HomePreferences::default())[0].items[0].position(),
            200
        );
        prefs.dismissed.clear();
        assert_eq!(home.shelves(&prefs)[0].items[0].position(), 200);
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
        let shelf = home.shelves(&prefs);
        for card in &shelf[0].items {
            prefs
                .dismissed
                .push(DismissedTitle::from_item(card, RemovalScope::Item));
        }
        let restored: HomePreferences =
            serde_json::from_slice(&serde_json::to_vec(&prefs).unwrap()).unwrap();
        let shelf = home.shelves(&restored);
        assert_eq!(shelf[0].items.len(), 1);
        assert_eq!(shelf[0].items[0].id, "second");
        prefs.dismissed.clear();
        let shelf = home.shelves(&prefs);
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
    fn shelf_reflow_tracks_the_same_copy_and_resumes_from_its_visible_position() {
        use super::{CardPosition, ContinueReflow, Duration, Instant};
        let start = Instant::now();
        let mut film = item("film");
        film.origin = Some("local".into());
        let motion = ContinueReflow {
            start,
            before: vec![CardPosition {
                origin: film.origin.clone(),
                id: film.id.clone(),
                slot: 2.5,
                opacity: 0.5,
            }],
        };
        assert_eq!(
            motion.position(&film, 1, motion.progress(start)),
            (2.5, 0.5)
        );
        let halfway = motion.progress(start + Duration::from_millis(95));
        assert_eq!(motion.position(&film, 1, halfway), (1.1875, 0.9375));
        film.origin = Some("other".into());
        assert_eq!(motion.position(&film, 1, halfway), (1., halfway));
        assert_eq!(
            motion.position(&film, 1, motion.progress(start + Duration::from_secs(1))),
            (1., 1.)
        );
    }

    #[test]
    fn older_profiles_get_standard_home_and_new_layout_round_trips() {
        let mut prefs: Preferences = serde_json::from_str(r#"{"rotate":false}"#).unwrap();
        assert_eq!(prefs.home.layout.shelf_order(), ShelfKind::ALL);
        assert!(!prefs.rotate);
        prefs.home.layout.move_shelf(ShelfKind::RecentMovies, -1);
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
    fn optional_shelves_stay_off_until_enabled_even_after_moving_an_older_layout() {
        let mut prefs: Preferences = serde_json::from_value(serde_json::json!({"home":{"layout":{
            "shelves":["RecentTv","Continue","RecentMovies"],"hidden":["RecentMovies"]
        }}}))
        .unwrap();
        let layout = &mut prefs.home.layout;
        for kind in ShelfKind::ALL.into_iter().filter(|k| k.optional()) {
            assert!(!layout.visible(kind));
            layout.move_shelf(kind, -1);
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
        assert_eq!(home.shelves(&prefs)[0].items[0].id, "unfinished");
        assert_eq!(
            home.shelves(&prefs)[1].items[0].origin.as_deref(),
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
        assert_eq!(home.shelves(&prefs)[1].items[0].id, "film");
        assert_eq!(home.failures().count(), 1);
        assert!(!home.unavailable());

        let retry = home.begin(&primary, HomeFeed::RecentMovies).unwrap();
        home.finish(&primary, HomeFeed::RecentMovies, retry, Ok(vec![]));
        assert_eq!(home.shelves(&prefs).len(), 1);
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
        assert!(home.shelves(&prefs).is_empty());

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
        assert!(home.shelves(&prefs).is_empty());
    }
}
