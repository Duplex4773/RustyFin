use super::*;
use crate::jellyfin::{LIBRARY_PAGE_SIZE, catalog_initial, catalog_pages::CatalogPages};
use std::ops::Range;

pub(super) struct CatalogWall {
    pub gallery_width: f32,
    pub preview_pending: Option<(usize, Task<()>)>,
    pub sets: screens::BoxSets,
    pub picks: super::library_picks::LibraryPicks,
    pub pages: CatalogPages,
    pub scroll: UniformListScrollHandle,
    pub rail_scroll: ScrollHandle,
    pub visible: Range<usize>,
    pub needs_prefetch: bool,
    last_scroll_y: Pixels,
    pub columns: usize,
    pub card_width: f32,
    pub ready_files: usize,
    pub offline_resume: Option<crate::jellyfin::offline::Download>,
    resume_job: Option<Task<()>>,
    page_job: Option<Task<()>>,
    index_job: Option<Task<()>>,
    pub page_error: Option<String>,
    pub index_error: Option<String>,
    pub rail_focus: Option<char>,
    cached: bool,
}

impl Default for CatalogWall {
    fn default() -> Self {
        Self {
            gallery_width: 0.,
            preview_pending: None,
            sets: Default::default(),
            picks: Default::default(),
            pages: Default::default(),
            scroll: UniformListScrollHandle::new(),
            rail_scroll: ScrollHandle::new(),
            visible: 0..0,
            needs_prefetch: true,
            last_scroll_y: px(0.),
            columns: 1,
            card_width: 0.,
            ready_files: 0,
            offline_resume: None,
            resume_job: None,
            page_job: None,
            index_job: None,
            page_error: None,
            index_error: None,
            rail_focus: None,
            cached: false,
        }
    }
}

impl CatalogWall {
    fn reveal_letter(&self, c: char, descending: bool) {
        let index = if c == '#' {
            0
        } else {
            c as usize - 'A' as usize + 1
        };
        self.rail_scroll
            .scroll_to_item(if descending { 26 - index } else { index });
    }

    pub fn refresh_resume(&mut self) {
        self.resume_job = None;
        self.offline_resume = None;
    }

    pub fn suspend(&mut self) {
        self.preview_pending = None;
        self.sets = Default::default();
        self.needs_prefetch = true;
        if self.page_job.is_some() {
            self.cached = false;
        }
        self.page_job = None;
        self.refresh_resume();
        self.index_job = None;
        self.rail_focus = None;
        self.picks.hovered = false;
        self.picks.clock.advance(false, Instant::now());
        self.picks.dirty = true;
    }

    // Preserve the viewport while refreshing membership or metadata.
    pub fn invalidate(&mut self) {
        self.suspend();
        self.cached = false;
        self.pages.invalidate();
        self.picks = Default::default();
        self.page_error = None;
        self.index_error = None;
    }

    pub fn item(&self, index: usize) -> Option<&Item> {
        self.pages.item(index)
    }

    pub fn index_of(&self, id: &str) -> Option<usize> {
        self.pages.index_of(id)
    }

    pub fn prefetch_due(&mut self, animating: bool) -> bool {
        let position = self.scroll.0.borrow().base_handle.offset().y;
        let moved = std::mem::replace(&mut self.last_scroll_y, position) != position;
        // Visible range changes and completed requests make work available.
        // A wheel tick on the same rows does not, even with a request in flight.
        std::mem::take(&mut self.needs_prefetch) || !(animating || moved)
    }

    pub fn near_items(&self) -> impl Iterator<Item = &Item> {
        self.pages.near_items(&self.visible, self.columns)
    }

    fn needed_offset(&self) -> Option<usize> {
        self.pages.needed_offset(&self.visible, self.columns)
    }

    fn receive(&mut self, offset: usize, page: Page, alphabetical: bool, selection: usize) {
        self.needs_prefetch = true;
        if self.pages.total_changed(page.total_record_count) {
            self.invalidate();
        }
        if !self.pages.receive(
            offset,
            page,
            alphabetical,
            selection,
            &self.visible,
            self.columns,
        ) {
            self.page_error =
                Some("Jellyfin returned an empty page before the end of this library.".into());
        }
    }

    fn record_pick_page(&mut self, offset: usize) {
        let count = if self.pages.whole_result {
            self.pages.total.unwrap_or(0)
        } else {
            LIBRARY_PAGE_SIZE
        };
        self.picks.members.extend(
            (offset..offset + count).filter_map(|i| self.pages.item(i).map(|it| it.id.clone())),
        );
        self.picks.dirty = true;
    }

    pub fn update_items(&mut self, q: &CatalogQuery, update: &impl Fn(&mut Item)) {
        self.needs_prefetch = true;
        self.picks.dirty = true;
        self.sets = Default::default();
        self.picks
            .entries
            .iter_mut()
            .for_each(|p| update(&mut p.item));
        if self.pages.update_items(q, update) {
            self.invalidate();
        }
    }
}

impl Screen {
    pub(super) fn collection_gallery(&self) -> bool {
        matches!(self, Self::Library(Tab::Collections, _))
            || matches!(self, Self::Library(Tab::Browse, q) if q.kind == "BoxSet" && !q.favorites)
    }

    pub(super) fn spotlight(&self) -> bool {
        matches!(self, Self::Library(Tab::Browse, q) if q.favorites)
    }

    pub(super) fn catalog_preview(&self) -> bool {
        matches!(self, Self::Library(Tab::Browse, _)) && !self.collection_gallery()
    }

    pub(super) fn alphabetical(&self) -> bool {
        matches!(self, Self::Library(tab, q) if *tab != Tab::Recommended && q.sort == "SortName" && q.initial.is_none() && (*tab != Tab::Browse || q.kind != "Folder"))
    }
}

impl Library {
    pub(super) fn load_wall(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.state.screen, Screen::Downloads) {
            if self.state.wall.resume_job.is_none()
                && let Some(profile) = self.downloads.profile.clone()
            {
                let records = self.downloads.records.clone();
                let category = self.state.download_category;
                let source = profile.clone();
                let task = cx.background_executor().spawn(async move {
                    super::downloads::continue_offline(records, category, &source)
                });
                self.state.wall.resume_job = Some(cx.spawn_in(w, async move |view, cx| {
                    let pick = task.await;
                    let _ = view.update(cx, |s, cx| {
                        if matches!(s.state.screen, Screen::Downloads)
                            && s.downloads.profile.as_ref() == Some(&profile)
                            && s.state.download_category == category
                        {
                            s.state.wall.offline_resume = pick;
                            s.state.wall.needs_prefetch = true;
                            cx.notify();
                        }
                    });
                }));
            }
            if self.state.wall.pages.total.is_none() {
                let (items, files) = self.download_gallery();
                self.state.wall.ready_files = files;
                let total = items.len();
                let wall = &mut self.state.wall;
                wall.pages.whole_result = true;
                self.state.selection = self.state.selection.min(total.saturating_sub(1));
                wall.receive(
                    0,
                    Page {
                        items,
                        total_record_count: total,
                    },
                    false,
                    self.state.selection,
                );
            }
            return;
        }
        let Screen::Library(tab, mut q) = self.state.screen.clone() else {
            return;
        };
        let Some(server) = self.server.clone() else {
            return;
        };
        match tab {
            Tab::Recommended => {
                q.sort = "CommunityRating";
                q.descending = true;
            }
            Tab::Collections => q.kind = "BoxSet",
            Tab::Playlists => q.kind = "Playlist",
            Tab::Browse => {}
        }
        let shortlist_servers =
            (q.filters.watch_later && q.library.is_none()).then(|| self.browse_servers());
        let alphabetical = self.state.screen.alphabetical();
        let picks = self.state.screen.library_pick_kind().is_some();
        let offline = self.is_offline(None);
        let wall = &mut self.state.wall;
        if offline {
            if wall.cached {
                return;
            }
            wall.suspend();
            wall.picks = Default::default();
            wall.cached = true;
            wall.pages = CatalogPages::default();
            wall.pages.whole_result = true;
            let worker = cx.background_executor().spawn(async move {
                let profile = server.profile_path().ok()?;
                let owner = &server.identity()?.key;
                rustyfin_core::jellyfin::catalog_cache::cached_catalog(&profile, &q, owner)
            });
            wall.page_job = Some(cx.spawn_in(w, async move |view, cx| {
                let page = worker.await;
                let _ = view.update(cx, |s, cx| {
                    let wall = &mut s.state.wall;
                    wall.page_job = None;
                    if let Some(page) = page {
                        wall.receive(0, page, alphabetical, s.state.selection);
                        if picks {
                            wall.record_pick_page(0);
                        }
                        s.state.selection = s
                            .state
                            .selection
                            .min(wall.pages.total.unwrap_or(0).saturating_sub(1));
                    } else {
                        wall.pages.total = Some(0);
                        wall.page_error = Some(
                            "This library view has not been cached. Downloads are still available."
                                .into(),
                        );
                    }
                    cx.notify();
                });
            }));
            return;
        }
        if wall.cached {
            wall.invalidate();
            wall.pages = CatalogPages::default();
        }
        wall.pages.whole_result = q.local_filters();
        if wall.page_job.is_none()
            && wall.page_error.is_none()
            && let Some(offset) = wall.needed_offset()
        {
            let query = q.clone();
            let source = server.clone();
            let owner = server.identity().map(|account| account.key());
            let worker = cx.background_executor().spawn(async move {
                if let Some(servers) = shortlist_servers {
                    return Server::combined_shortlist(&query, &servers);
                }
                let page = if query.local_filters() {
                    source.filtered_catalog(&query)
                } else {
                    source.catalog(&query, None, offset, LIBRARY_PAGE_SIZE)
                }?;
                if let Ok(profile) = source.profile_path() {
                    rustyfin_core::jellyfin::catalog_cache::remember_page(
                        &profile,
                        rustyfin_core::jellyfin::catalog_cache::View::Catalog(&query),
                        offset,
                        &page,
                    );
                }
                Ok((page, Vec::new()))
            });
            wall.page_job = Some(cx.spawn_in(w, async move |view, cx| {
                let result = worker.await;
                let _ = view.update(cx, |s, cx| {
                    let wall = &mut s.state.wall;
                    wall.page_job = None;
                    match result {
                        Ok((page, failures)) => {
                            if !failures.is_empty() {
                                s.message = format!(
                                    "Some Watch Later titles could not be loaded. {}",
                                    failures.join("; ")
                                );
                            }
                            wall.receive(offset, page, alphabetical, s.state.selection);
                            if picks {
                                wall.record_pick_page(offset);
                            }
                            s.state.selection = s
                                .state
                                .selection
                                .min(wall.pages.total.unwrap_or(0).saturating_sub(1));
                        }
                        Err(e) if super::offline::unavailable(&e) && owner.is_some() => {
                            s.mark_offline(owner.unwrap());
                            s.state.wall.needs_prefetch = true;
                        }
                        Err(e) => wall.page_error = Some(format!("Could not load titles. {e:#}")),
                    }
                    cx.notify();
                });
            }));
        }
        if (alphabetical || picks)
            && !wall.pages.whole_result
            && wall.index_job.is_none()
            && wall.index_error.is_none()
            && wall.pages.scanned < wall.pages.total.unwrap_or(0)
        {
            let offset = wall.pages.scanned;
            let worker = cx
                .background_executor()
                .spawn(async move { server.catalog_index(&q, offset) });
            wall.index_job = Some(cx.spawn_in(w, async move |view, cx| {
                let result = worker.await;
                let _ = view.update(cx, |s, cx| {
                    let wall = &mut s.state.wall;
                    wall.index_job = None;
                    if wall.pages.scanned == offset {
                        match result {
                            Ok((_, total)) if Some(total) != wall.pages.total => {
                                wall.invalidate();
                                wall.pages.total = Some(total);
                            }
                            Ok((letters, _)) if !letters.is_empty() => {
                                if picks {
                                    wall.picks
                                        .members
                                        .extend(letters.iter().map(|(id, _)| id.clone()));
                                    wall.picks.dirty = true;
                                }
                                wall.pages
                                    .index_letters(letters.into_iter().map(|(_, letter)| letter))
                            }
                            Ok(_) => {
                                wall.index_error =
                                    Some("Jellyfin returned an incomplete title index.".into())
                            }
                            Err(e) => {
                                wall.index_error =
                                    Some(format!("Could not load the alphabet index. {e:#}"))
                            }
                        }
                    }
                    cx.notify();
                });
            }));
        }
    }

    pub(super) fn jump_to_letter(&mut self, letter: char, w: &mut Window, cx: &mut Context<Self>) {
        let wall = &mut self.state.wall;
        if let Some(&index) = wall.pages.letters.get(&letter) {
            self.state.selection = index;
            wall.scroll
                .scroll_to_item_strict(index / wall.columns, ScrollStrategy::Top);
            wall.rail_focus = None;
            self.keyboard = true;
            self.focus.focus(w, cx);
            cx.notify();
        }
    }

    pub(super) fn preview_action_key(
        &mut self,
        key: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.catalog_preview_visible()
            || !(self.preview_play_focus.is_focused(w) || self.preview_details_focus.is_focused(w))
        {
            return false;
        }
        let can_play = self
            .state
            .wall
            .preview_item(&self.state.screen, self.state.selection)
            .is_some_and(|item| item.playable() || item.kind == "Series");
        match key {
            "left" if can_play => self.preview_play_focus.focus(w, cx),
            "right" => self.preview_details_focus.focus(w, cx),
            "up" | "down" | "escape" | "backspace" => self.focus.focus(w, cx),
            _ => return false,
        }
        self.keyboard = true;
        true
    }

    pub(super) fn catalog_key(
        &mut self,
        key: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.state.wall.preview_pending = None;
        let alphabetical = self.state.screen.alphabetical();
        let preview = self.catalog_preview_visible();
        let top_preview = self.state.screen.spotlight();
        let wall = &mut self.state.wall;
        let descending = matches!(&self.state.screen, Screen::Library(_,q) if q.descending);
        if let Some(letter) = wall.rail_focus {
            match key {
                "enter" => self.jump_to_letter(letter, w, cx),
                "left" | "escape" | "backspace" => wall.rail_focus = None,
                "up" | "down" => {
                    let next = if (key == "down") != descending {
                        wall.pages.letters.keys().copied().find(|c| *c > letter)
                    } else {
                        wall.pages
                            .letters
                            .keys()
                            .rev()
                            .copied()
                            .find(|c| *c < letter)
                    };
                    wall.rail_focus = next.or(Some(letter));
                    if let Some(c) = wall.rail_focus {
                        wall.reveal_letter(c, descending);
                    }
                }
                _ => return false,
            }
            return true;
        }
        if alphabetical
            && key.len() == 1
            && let Some(c) = key.chars().next()
            && (c.is_ascii_alphabetic() || c == '#')
        {
            self.jump_to_letter(c.to_ascii_uppercase(), w, cx);
            return true;
        }
        let count = wall.pages.total.unwrap_or(0);
        if count == 0 {
            return false;
        }
        let columns = wall.columns;
        // A wheel scroll can leave the last focused poster well outside the viewport.
        let selected = if !wall.visible.is_empty()
            && !wall.visible.contains(&self.state.selection)
            && wall.scroll.0.borrow().deferred_scroll_to_item.is_none()
        {
            (wall.visible.start + self.state.selection % columns).min(count - 1)
        } else {
            self.state.selection
        };
        if preview
            && ((top_preview && key == "up" && selected < columns)
                || (!top_preview && key == "down" && selected / columns == (count - 1) / columns))
            && let Some(item) = wall.preview_item(&self.state.screen, selected)
        {
            let handle = if item.playable() || item.kind == "Series" {
                &self.preview_play_focus
            } else {
                &self.preview_details_focus
            };
            self.state.selection = selected;
            handle.focus(w, cx);
            return true;
        }
        let stride = (wall.visible.len() / columns).max(1) * columns;
        self.state.selection = match key {
            "right"
                if alphabetical
                    && !wall.pages.letters.is_empty()
                    && ((selected + 1).is_multiple_of(columns) || selected + 1 == count) =>
            {
                wall.rail_focus = wall
                    .item(selected)
                    .map(|i| catalog_initial(i.sort_name.as_deref(), &i.name))
                    .filter(|l| wall.pages.letters.contains_key(l))
                    .or_else(|| wall.pages.letters.keys().next().copied());
                if let Some(c) = wall.rail_focus {
                    wall.reveal_letter(c, descending);
                }
                return true;
            }
            "right" => selected + 1,
            "left" => selected.saturating_sub(1),
            "down" => selected + columns,
            "up" => selected.saturating_sub(columns),
            "pagedown" => selected + stride,
            "pageup" => selected.saturating_sub(stride),
            "home" => 0,
            "end" => count - 1,
            "enter" => {
                if let Some(item) = wall.item(selected).cloned() {
                    self.open_item(item, w, cx);
                }
                return true;
            }
            _ => return false,
        }
        .min(count - 1);
        wall.scroll.scroll_to_item(
            self.state.selection / columns,
            if self.state.selection < selected {
                ScrollStrategy::Top
            } else {
                ScrollStrategy::Bottom
            },
        );
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{CatalogWall, Page, catalog_initial, point, px};

    fn page(start: usize, end: usize, total: usize) -> Page {
        let items = (start..end)
            .map(|i| {
                serde_json::from_value(
                    serde_json::json!({"Id": i.to_string(), "Name": format!("Movie {i}")}),
                )
                .unwrap()
            })
            .collect();
        Page {
            items,
            total_record_count: total,
        }
    }

    #[test]
    fn prefetch_revisits_visible_rows_and_retry_capacity_during_scroll() {
        let mut wall = CatalogWall::default();
        assert!(wall.prefetch_due(true));
        assert!(!wall.prefetch_due(true));

        let handle = wall.scroll.0.borrow().base_handle.clone();
        handle.set_offset(point(px(0.), px(-4.)));
        assert!(!wall.prefetch_due(false));

        wall.needs_prefetch = true;
        assert!(wall.prefetch_due(true));
        assert!(!wall.prefetch_due(true));
        assert!(wall.prefetch_due(false));
    }

    #[test]
    fn a_fast_jump_fetches_the_destination_and_accepts_short_server_pages() {
        let mut wall = CatalogWall::default();
        assert_eq!(wall.needed_offset(), Some(0));
        wall.receive(0, page(0, 90, 4000), false, 0);
        wall.columns = 15;
        wall.visible = 3195..3270;
        assert_eq!(wall.needed_offset(), Some(3150));
        wall.receive(3150, page(3150, 3190, 4000), false, 0);
        assert_eq!(wall.needed_offset(), Some(3190));
        wall.receive(3190, page(3190, 3280, 4000), false, 0);
        assert_eq!(wall.needed_offset(), Some(3280));
        assert_eq!(wall.index_of("3210"), Some(3210));
    }

    #[test]
    fn browsing_distant_pages_keeps_the_previewed_title_until_refresh() {
        let mut wall = CatalogWall::default();
        for offset in (0..720).step_by(90) {
            wall.visible = offset..offset + 15;
            wall.receive(offset, page(offset, offset + 90, 720), false, 3);
        }
        assert_eq!(wall.item(3).unwrap().id, "3");
        assert!(wall.item(4).is_none());
        wall.invalidate();
        assert!(wall.item(3).is_none());
    }

    #[test]
    fn shrinking_a_filtered_library_discards_stale_titles_and_clamps_visible_artwork() {
        let mut wall = CatalogWall::default();
        wall.receive(0, page(0, 90, 91), true, 0);
        wall.columns = 4;
        wall.visible = 88..91;
        wall.receive(90, page(0, 0, 2), true, 0);
        assert!(wall.item(87).is_none());
        assert_eq!(wall.near_items().count(), 0);
        wall.visible = 0..2;
        assert_eq!(wall.needed_offset(), Some(0));
        assert!(wall.pages.letters.is_empty());
    }

    #[test]
    fn letters_use_server_order_sort_titles_and_the_first_matching_position() {
        let mut wall = CatalogWall::default();
        wall.pages.index_letters(['Z', 'Z', 'T']);
        wall.pages.index_letters([
            catalog_initial(Some(" John Wick "), "The John Wick Collection"),
            catalog_initial(None, "John Wick"),
            catalog_initial(Some(""), "1917"),
        ]);
        assert_eq!(wall.pages.letters[&'Z'], 0);
        assert_eq!(wall.pages.letters[&'J'], 3);
        assert_eq!(wall.pages.letters[&'#'], 5);
    }
}
