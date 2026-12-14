use super::theme::{CONTINUE_WIDTH, HOME_POSTER_WIDTH, SHELF_GAP};
use super::*;

pub(super) use crate::jellyfin::carousel::DwellClock;

impl Library {
    pub(super) fn carousel_running(&self, w: &Window, cx: &App) -> bool {
        self.rotate
            && scrolling::animations_enabled(cx)
            && w.is_window_active()
            && self.popup_menu.is_none()
            && self.settings_overlay.is_none()
            && !self.keyboard
            && !self.hero_focus.contains_focused(w, cx)
            && matches!(self.state.screen, Screen::Discover)
            && self.state.scroll.offset().y > px(-40.)
            && self.player.is_none()
            && !self.busy
            && self.featured.len() > 1
    }
}
/// Horizontal bounds used by layout, keyboard reveal and both prefetch queues.
pub(super) struct ShelfLayout {
    pub width: f32,
    pub columns: usize,
    viewport: f32,
}

impl ShelfLayout {
    // A short Continue shelf can use the spare space for an episode title
    // alongside the still. Long shelves keep the normal landscape stride.
    pub const WIDE_CONTINUE: f32 = 430.;

    pub fn continue_art_width(width: f32) -> f32 {
        if width >= Self::WIDE_CONTINUE {
            (width * 0.49).floor()
        } else {
            width
        }
    }

    pub fn for_items(kind: ShelfKind, viewport: f32, count: usize) -> Self {
        let mut layout = Self::new(kind, viewport);
        if count == 0 {
            return layout;
        }
        let fitting = ((viewport + SHELF_GAP) / count as f32 - SHELF_GAP).floor();
        if kind == ShelfKind::Continue && count <= 3 && fitting >= Self::WIDE_CONTINUE {
            layout.width = fitting.min(640.);
        } else if layout.columns < count && fitting >= layout.width * 0.95 {
            // Avoid a final page which reveals just a sliver of the last card.
            layout.width = fitting;
        }
        layout.columns = ((layout.viewport + SHELF_GAP) / (layout.width + SHELF_GAP))
            .floor()
            .max(1.) as usize;
        layout
    }

    pub fn new(kind: ShelfKind, viewport: f32) -> Self {
        let viewport = viewport.max(1.);
        let target = if matches!(kind, ShelfKind::Continue | ShelfKind::LiveNow) {
            CONTINUE_WIDTH + ((viewport - 1000.) * 0.095).clamp(0., 82.)
        } else {
            HOME_POSTER_WIDTH + ((viewport - 1000.) * 0.04).clamp(0., 54.)
        };
        let nearest = ((viewport + SHELF_GAP) / (target + SHELF_GAP))
            .round()
            .max(1.);
        let width = ((viewport + SHELF_GAP) / nearest - SHELF_GAP)
            .clamp(target - 5., target + 5.)
            .floor();
        Self {
            width,
            viewport,
            columns: ((viewport + SHELF_GAP) / (width + SHELF_GAP))
                .floor()
                .max(1.) as usize,
        }
    }

    pub fn first_visible(&self, offset: Pixels) -> usize {
        let left = (-f32::from(offset)).max(0.);
        // Once the trailing edge disappears, the gap belongs to the next card.
        ((left + SHELF_GAP) / (self.width + SHELF_GAP)).floor() as usize
    }

    pub fn range(&self, offset: Pixels, count: usize) -> std::ops::Range<usize> {
        let left = (-f32::from(offset)).max(0.);
        let stride = self.width + SHELF_GAP;
        let start = ((left / stride).floor() as usize)
            .saturating_sub(1)
            .min(count);
        let end = (((left + self.viewport) / stride).ceil() as usize + 1).min(count);
        start..end
    }

    pub fn spacer(&self, count: usize) -> Option<Div> {
        (count > 0).then(|| {
            div()
                .flex_none()
                .w(px(count as f32 * (self.width + SHELF_GAP) - SHELF_GAP))
        })
    }

    pub fn reveal(&self, index: usize, offset: Pixels) -> Pixels {
        let start = index as f32 * (self.width + SHELF_GAP);
        px(f32::from(offset)
            .max(-start)
            .min(self.viewport - start - self.width)
            .min(0.))
    }
}

use crate::jellyfin::{federation::HomeFeed, home_state::home_feed_enabled};
use crate::preferences::{DismissedTitle, FeaturedFeedback, FeaturedMode, HomeEdit};

pub(super) use crate::{jellyfin::home_state::Home, preferences::RemovalScope};

fn shelf_near_viewport(shelf: Bounds<Pixels>, viewport: Bounds<Pixels>, offset: Pixels) -> bool {
    let padding = viewport.size.height * 0.5;
    shelf.bottom() + offset >= viewport.top() - padding
        && shelf.top() + offset <= viewport.bottom() + padding
}

pub(super) fn home_edit_caption(edit: &HomeEdit) -> &'static str {
    match edit {
        HomeEdit::Continue(_) => "Removed from Continue Watching",
        HomeEdit::Hidden(_) => "Hidden from Featured",
        HomeEdit::MoreLike(_) => "Saved for more suggestions in For You",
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

impl ViewState {
    pub(super) fn offscreen_discover_shelf(
        &self,
        row: usize,
        viewport_size: Size<Pixels>,
        keyboard: bool,
    ) -> Option<Pixels> {
        if self.discover_layout_size != Some(viewport_size) || (keyboard && self.shelf == Some(row))
        {
            return None;
        }
        let scroll = &self.scroll;
        let viewport = scroll.bounds();
        // The featured header is child zero. The measured shelves are in
        // content coordinates, so use the latest scroll offset here.
        let shelf = scroll.bounds_for_item(row + 1)?;
        (viewport.size.height > px(0.)
            && shelf.size.height > px(0.)
            && !shelf_near_viewport(shelf, viewport, scroll.offset().y))
        .then_some(shelf.size.height)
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

    fn capture_continue_positions(&mut self, cx: &App) {
        let previous = self.state.continue_reflow.take();
        if !matches!(self.state.screen, Screen::Discover) || !scrolling::animations_enabled(cx) {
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
        self.home.apply_preferences(&self.prefs.home);
        self.publish_home(true);
        self.save_preferences(cx);
    }

    pub(super) fn change_featured(&mut self, reload: bool, w: &Window, cx: &mut Context<Self>) {
        self.home.reset_featured(reload);
        if reload {
            for server in self.browse_servers() {
                self.load_home_feed(&server, HomeFeed::Featured, w, cx);
            }
        }
        self.hero = 0;
        self.featured.clear();
        self.publish_home(self.home.featured_settled());
        self.save_preferences(cx);
        // When preference changes require new candidates, open on the new first pick.
        self.home
            .mark_featured_refreshed(chrono::Local::now().date_naive(), Instant::now());
    }

    pub(super) fn refresh_featured_if_due(&mut self, w: &Window, cx: &mut Context<Self>) {
        if !matches!(self.state.screen, Screen::Discover)
            || self.player.is_some()
            || self.popup_menu.is_some()
        {
            return;
        }
        let today = chrono::Local::now().date_naive();
        let now = Instant::now();
        if self.featured.is_empty()
            && let Some(lead) = self.home.early_lineup(&self.prefs.home, today, now)
        {
            self.update_featured(vec![lead]);
            cx.notify();
        }
        let Some(new_day) = self.home.featured_due(today, now) else {
            return;
        };
        for server in self.browse_servers() {
            for feed in [
                HomeFeed::Resume,
                HomeFeed::NextUp,
                HomeFeed::RecentTv,
                HomeFeed::RecentMovies,
            ] {
                self.load_home_feed(&server, feed, w, cx);
            }
            if new_day {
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
        self.prefs.home.toggle_shelf(kind);
        if kind.ranked() {
            self.refresh_recommendations(w, cx);
        } else if kind.optional() && self.prefs.home.layout.visible(kind) {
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
            && self.home.live_due(Instant::now())
        {
            let feed = HomeFeed::Discovery(ShelfKind::LiveNow);
            for server in self.browse_servers() {
                if server
                    .identity()
                    .is_some_and(|a| self.home.feed_idle(&a.key(), feed))
                {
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
        let Some(edit) = self.prefs.home.dismiss_continue(item, scope) else {
            return;
        };
        self.capture_continue_positions(cx);
        self.home_undo = Some(edit);
        self.save_home(cx);
        if self.keyboard {
            let view = cx.weak_entity();
            w.defer(cx, move |w, cx| {
                let _ = view.update(cx, |s, cx| {
                    if s.home_undo.is_some() && matches!(s.state.screen, Screen::Discover) {
                        s.home_undo_focus.focus(w, cx);
                    }
                });
            });
        }
    }

    pub(super) fn restore_continue(&mut self, title: &DismissedTitle, cx: &mut Context<Self>) {
        self.capture_continue_positions(cx);
        self.prefs.home.restore_continue(title);
        if matches!(&self.home_undo, Some(HomeEdit::Continue(t)) if t == title) {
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
        let f = &mut self.prefs.home.featured;
        let Some(edit) = f.record_feedback(
            item,
            self.home.feedback_candidates(),
            if hide {
                FeaturedFeedback::Hide
            } else {
                FeaturedFeedback::MoreLike
            },
        ) else {
            return;
        };
        self.home_undo = Some(edit);
        if !hide && f.modes.contains(&FeaturedMode::ForYou) {
            for server in self.browse_servers() {
                self.load_home_feed(&server, HomeFeed::Featured, w, cx);
            }
        }
        if !hide {
            self.refresh_recommendations(w, cx);
        }
        self.save_home(cx);
        if self.keyboard {
            let handle = self.home_undo_focus.clone();
            w.defer(cx, move |w, cx| handle.focus(w, cx));
        }
    }

    pub(super) fn undo_home(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(action) = self.home_undo.take() else {
            return;
        };
        self.focus.focus(w, cx);
        if matches!(action, HomeEdit::Continue(_)) {
            self.capture_continue_positions(cx);
        }
        action.undo(&mut self.prefs.home);
        if matches!(action, HomeEdit::MoreLike(_)) {
            self.change_featured(true, w, cx);
            self.refresh_recommendations(w, cx);
        } else {
            self.save_home(cx);
        }
    }

    pub(super) fn load_home(&mut self, w: &Window, cx: &mut Context<Self>) {
        if self.is_offline(None) {
            cx.notify();
            return;
        }
        if !self.home.is_empty() && !self.home_dirty {
            cx.notify();
            return;
        }
        self.home_dirty = false;
        let servers = self.browse_servers();
        self.home.sync(&servers);
        self.home
            .mark_featured_refreshed(chrono::Local::now().date_naive(), Instant::now());
        self.publish_home(false);
        for server in servers {
            for feed in HomeFeed::ALL {
                self.load_home_feed(&server, feed, w, cx);
            }
        }
        cx.notify();
    }

    pub(super) fn refresh_recommendations(&mut self, w: &Window, cx: &mut Context<Self>) {
        for server in self.browse_servers() {
            for feed in HomeFeed::ALL {
                if matches!(
                    feed,
                    HomeFeed::Ranked(_) | HomeFeed::Discovery(ShelfKind::BecauseYouWatched)
                ) {
                    self.load_home_feed(&server, feed, w, cx);
                }
            }
        }
    }

    pub(super) fn refresh_rated_title(&mut self, item: &Item, w: &Window, cx: &mut Context<Self>) {
        use crate::jellyfin::recommendations::MediaKind;
        let Some(server) = self.source_server(item.origin.as_deref()) else {
            return;
        };
        let feed = if self.prefs.home.use_rustyfin() {
            match item.kind.as_str() {
                "Movie" => HomeFeed::Ranked(MediaKind::Movie),
                "Series" => HomeFeed::Ranked(MediaKind::Series),
                _ => return,
            }
        } else {
            HomeFeed::Discovery(ShelfKind::BecauseYouWatched)
        };
        self.load_home_feed(&server, feed, w, cx);
    }

    pub(super) fn load_home_feed(
        &mut self,
        server: &Server,
        feed: HomeFeed,
        w: &Window,
        cx: &mut Context<Self>,
    ) {
        if !home_feed_enabled(&self.prefs.home, feed) {
            return;
        }
        let Some(origin) = server.identity().map(|a| a.key()) else {
            return;
        };
        if self.offline.owner_offline(Some(&origin)) {
            return;
        }
        let Some(request) = self.home.begin(&origin, feed) else {
            return;
        };
        if feed == HomeFeed::Discovery(ShelfKind::LiveNow) {
            self.home.mark_live_refreshed(Instant::now());
        }
        let Some(cancelled) = self.home.cancellation(&origin, feed) else {
            return;
        };
        let server = server.clone();
        let sport_only = self.prefs.home.layout.live_sport_only;
        let mut prefs = self.prefs.home.clone();
        // Layout is the active viewer's. Personal-additions intent belongs to the source account.
        let secondary = matches!(feed, HomeFeed::Ranked(_))
            && self
                .server
                .as_ref()
                .and_then(Server::identity)
                .is_none_or(|a| a.key() != origin);
        let worker = cx.background_executor().spawn(async move {
            if secondary {
                let source_prefs: crate::preferences::DesktopSettings =
                    crate::preferences::load(&server.profile_path()?.join("preferences.json"))?;
                prefs.recommendations = source_prefs.home.recommendations;
            }
            let result = server.home_items(feed, &cancelled, sport_only, &prefs)?;
            if !cancelled.load(std::sync::atomic::Ordering::Relaxed)
                && let crate::jellyfin::federation::HomePayload::Items(items) = &result
            {
                rustyfin_core::jellyfin::catalog_cache::remember_home_feed(&server, feed, items);
            }
            Ok(result)
        });
        cx.spawn_in(w, async move |view, cx| {
            let result = worker.await;
            let _ = view.update(cx, |s, cx| {
                if s.home.finish_payload(&origin, feed, request, result) {
                    let ready = !matches!(feed, HomeFeed::Discovery(_) | HomeFeed::Ranked(_))
                        && s.home.featured_settled();
                    s.publish_home(ready);
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn update_featured(&mut self, featured: Vec<Item>) {
        let old = self.featured.get(self.hero);
        self.hero = old
            .and_then(|old| {
                featured
                    .iter()
                    .position(|i| i.id == old.id && i.origin == old.origin)
            })
            .unwrap_or(0);
        if old.map(|i| (&i.id, &i.origin)) != featured.get(self.hero).map(|i| (&i.id, &i.origin)) {
            self.dwell.reset();
        }
        self.featured = featured;
    }

    fn publish_home(&mut self, update_featured: bool) {
        let mut shelves = self.home.shelves(&self.prefs.home, chrono::Utc::now());
        if update_featured {
            let featured = self.home.featured_lineup(
                &shelves,
                &self.prefs.home,
                chrono::Local::now().date_naive(),
                self.featured.first(),
            );
            self.update_featured(featured);
        }
        shelves.retain(|shelf| self.prefs.home.shelf_visible(shelf.kind));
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
            state.discover_layout_size = None;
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
        self.state.wall.picks.dirty = true;
    }
}

#[cfg(test)]
mod shelf_layout_tests {
    use super::{DwellClock, SHELF_GAP, ShelfKind, ShelfLayout, shelf_near_viewport};
    use gpui::{Bounds, point, px, size};
    use std::time::{Duration, Instant};

    fn item(id: &str) -> super::Item {
        serde_json::from_value(serde_json::json!({"Id":id,"Name":id})).unwrap()
    }

    #[test]
    fn shelf_snaps_only_small_overflows_and_expands_short_continue_rows() {
        let viewport = 3742. / 1.25 - 48.;
        let layout = ShelfLayout::for_items(ShelfKind::RecentTv, viewport, 14);
        assert_eq!(layout.columns, 14);
        assert_eq!(layout.reveal(13, px(0.)), px(0.));
        assert!(ShelfLayout::for_items(ShelfKind::RecentTv, viewport, 15).columns < 15);
        for count in 1..=3 {
            let wide = ShelfLayout::for_items(ShelfKind::Continue, viewport, count);
            assert!(wide.width >= ShelfLayout::WIDE_CONTINUE);
            assert_eq!(wide.reveal(count - 1, px(0.)), px(0.));
        }
        assert!(
            ShelfLayout::for_items(ShelfKind::Continue, 720., 2).width < ShelfLayout::WIDE_CONTINUE
        );
        assert!(
            ShelfLayout::for_items(ShelfKind::Continue, viewport, 7).width
                < ShelfLayout::WIDE_CONTINUE
        );
    }

    #[test]
    fn leading_card_changes_at_its_trailing_edge_independently_of_prefetch() {
        let layout = ShelfLayout::new(ShelfKind::Continue, 1200.);
        let width = layout.width;
        assert_eq!(layout.first_visible(px(0.)), 0);
        assert_eq!(layout.first_visible(px(-width + 0.25)), 0);
        assert_eq!(layout.first_visible(px(-width)), 1);
        assert_eq!(layout.first_visible(px(-width - SHELF_GAP)), 1);
        assert_eq!(layout.range(px(-width - SHELF_GAP), 8).start, 0);
    }

    #[test]
    fn discover_prefetch_follows_the_current_vertical_offset_with_overscan() {
        let viewport = Bounds::new(point(px(0.), px(40.)), size(px(1080.), px(600.)));
        let shelf = Bounds::new(point(px(0.), px(1200.)), size(px(1080.), px(290.)));
        assert!(!shelf_near_viewport(shelf, viewport, px(0.)));
        assert!(shelf_near_viewport(shelf, viewport, px(-300.)));
        assert!(shelf_near_viewport(shelf, viewport, px(-1100.)));
        assert!(!shelf_near_viewport(shelf, viewport, px(-1800.)));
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
    fn horizontal_virtualization_keeps_the_original_stride_and_reveals_the_last_card() {
        for viewport in [602., 1032., 1488., 3024., 3792.] {
            for kind in [ShelfKind::Continue, ShelfKind::RecentTv] {
                let layout = ShelfLayout::new(kind, viewport);
                let first = layout.range(px(0.), 96);
                let offset = layout.reveal(95, px(0.));
                let last = layout.range(offset, 96);
                assert!(first.len() <= layout.columns + 3 && last.len() <= layout.columns + 3);
                assert_eq!(first.start, 0);
                assert!(last.contains(&95));
                assert_eq!(layout.reveal(95, offset), offset);
                assert_eq!(layout.reveal(0, offset), px(0.));
                assert_eq!(layout.range(offset, 0), 0..0);
            }
        }
    }

    #[test]
    fn paused_carousel_keeps_its_remaining_dwell() {
        let mut clock = DwellClock::default();
        let now = Instant::now();
        clock.advance(true, now);
        clock.advance(false, now + Duration::from_secs(3));
        clock.advance(true, now + Duration::from_secs(100));
        assert!((clock.fraction() - 1. / 3.).abs() < 0.0001);
        clock.advance(true, now + Duration::from_secs(106));
        assert_eq!(clock.fraction(), 1.);
        clock.reset();
        assert_eq!(clock.fraction(), 0.);
    }
}
