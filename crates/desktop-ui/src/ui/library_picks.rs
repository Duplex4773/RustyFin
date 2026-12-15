use super::catalog_wall::CatalogWall;
use super::*;
use std::collections::HashSet;

const PICK_COUNT: usize = 6;

pub(super) struct LibraryPick {
    pub item: Item,
    pub reason: String,
}

#[derive(Default)]
pub(super) struct LibraryPicks {
    pub members: HashSet<String>,
    pub entries: Vec<LibraryPick>,
    pub index: usize,
    pub dirty: bool,
    pub paused: bool,
    pub hovered: bool,
    pub clock: home::DwellClock,
}

impl LibraryPicks {
    pub fn advance(&mut self, forward: bool) {
        let count = self.entries.len();
        if count > 1 {
            self.index = (self.index + if forward { 1 } else { count - 1 }) % count;
        }
        self.clock.reset();
    }

    fn lineup(
        &self,
        kind: &str,
        owner: Option<&str>,
        shelves: &[Shelf],
        featured: &[Item],
        pages: &crate::jellyfin::catalog_pages::CatalogPages,
        available: impl Fn(&Item) -> bool,
    ) -> Vec<LibraryPick> {
        // Use local catalogue metadata when available. Discover rows can group
        // copies from other servers or contain only the fields needed for ranking.
        let loaded: std::collections::HashMap<_, _> = pages
            .loaded_items()
            .map(|i| ((i.origin.as_deref(), i.id.as_str()), i))
            .collect();
        let mut entries = Vec::<LibraryPick>::new();
        let mut add = |candidate: &Item, reason: &str| {
            let item = loaded
                .get(&(candidate.origin.as_deref(), candidate.id.as_str()))
                .copied()
                .unwrap_or(candidate);
            if item.kind == kind
                && item.origin.as_deref() == owner
                && self.members.contains(&item.id)
                && !item
                    .user_data
                    .as_ref()
                    .is_some_and(|u| u.played == Some(true) || u.likes == Some(false))
                && available(item)
                && !entries
                    .iter()
                    .any(|p| crate::jellyfin::lineup::same_title(&p.item, item))
            {
                let mut item = item.clone();
                item.copies.clear();
                entries.push(LibraryPick {
                    item,
                    reason: reason.to_owned(),
                });
            }
            entries.len() == PICK_COUNT
        };
        for row in shelves.iter().filter(|row| row.kind.ranked()) {
            let reason = row.heading();
            if row
                .items
                .iter()
                .flat_map(|i| std::iter::once(i).chain(&i.copies))
                .any(|i| add(i, &reason))
            {
                return entries;
            }
        }
        for group in featured {
            let reason = group
                .featured_reason
                .as_ref()
                .map(|r| r.caption())
                .unwrap_or_else(|| "Featured on Discover".to_owned());
            if std::iter::once(group)
                .chain(&group.copies)
                .any(|i| add(i, &reason))
            {
                return entries;
            }
        }
        // Keep cold-start picks when virtualisation evicts their poster page.
        for pick in &self.entries {
            if add(&pick.item, "From your library") {
                return entries;
            }
        }
        for item in pages.loaded_items() {
            if add(item, "From your library") {
                break;
            }
        }
        entries
    }

    fn replace(&mut self, entries: Vec<LibraryPick>) {
        let retained = self.entries.get(self.index).and_then(|old| {
            entries
                .iter()
                .position(|pick| pick.item.origin == old.item.origin && pick.item.id == old.item.id)
        });
        if retained.is_none() {
            self.clock.reset();
        }
        self.index = retained.unwrap_or(0);
        self.entries = entries;
    }
}

impl Screen {
    pub(super) fn library_pick_kind(&self) -> Option<&'static str> {
        match self {
            Self::Library(Tab::Browse, q)
                if !q.favorites
                    && !q.filters.watch_later
                    && matches!(q.kind, "Movie" | "Series") =>
            {
                Some(q.kind)
            }
            _ => None,
        }
    }
}

impl CatalogWall {
    pub(super) fn preview_item(&self, screen: &Screen, selection: usize) -> Option<&Item> {
        if self.gallery_width == 0. && screen.library_pick_kind().is_some() {
            self.picks
                .entries
                .get(self.picks.index)
                .map(|pick| &pick.item)
        } else {
            self.item(selection)
        }
    }
}

impl Library {
    pub(super) fn sync_library_picks(&mut self) {
        let Some(kind) = self.state.screen.library_pick_kind() else {
            return;
        };
        if !std::mem::take(&mut self.state.wall.picks.dirty) {
            return;
        }
        let owner = self
            .server
            .as_ref()
            .and_then(Server::identity)
            .map(|a| a.key());
        let wall = &self.state.wall;
        let entries = wall.picks.lineup(
            kind,
            owner.as_deref(),
            &self.shelves,
            &self.featured,
            &wall.pages,
            |i| {
                !self.prefs.home.dismissed.iter().any(|t| t.contains(i))
                    && !self
                        .prefs
                        .home
                        .featured
                        .hidden
                        .iter()
                        .any(|t| t.matches_feature(i))
                    && self.can_play_title(i)
            },
        );
        self.state.wall.picks.replace(entries);
    }

    pub(super) fn tick_library_picks(&mut self, w: &Window, cx: &mut Context<Self>) {
        if self.state.screen.library_pick_kind().is_none() {
            return;
        }
        let running = self.state.wall.gallery_width == 0.
            && self.catalog_preview_visible()
            && !self.busy
            && self.player.is_none()
            && self.settings_overlay.is_none()
            && self.popup_menu.is_none()
            && self.state.organizer.is_none()
            && self.gallery.session.is_none()
            && !self.downloads.activity_open
            && !self.keyboard
            && w.is_window_active()
            && scrolling::animations_enabled(cx)
            && !self.library_preview_focus.contains_focused(w, cx);
        let picks = &mut self.state.wall.picks;
        let running = running && picks.entries.len() > 1 && !picks.hovered && !picks.paused;
        picks.clock.advance(running, Instant::now());
        if running && picks.clock.fraction() >= 1. {
            picks.advance(true);
            self.state.wall.needs_prefetch = true;
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Item, LibraryPick, LibraryPicks, Page, Shelf, ShelfKind};
    use crate::jellyfin::catalog_pages::CatalogPages;

    fn title(kind: &str, id: &str, account: &str) -> Item {
        let mut item: Item = serde_json::from_value(serde_json::json!({
            "Id": id, "Name": id, "Type": kind
        }))
        .unwrap();
        item.origin = Some(account.to_owned());
        item
    }

    #[test]
    fn ranked_feed_uses_only_eligible_copies_in_the_current_query() {
        let pick = title("Movie", "one", "west");
        let mut merged = title("Movie", "one", "east");
        merged.copies.push(pick.clone());
        let shelf = Shelf {
            kind: ShelfKind::MoviePicks,
            custom_heading: None,
            items: vec![
                title("Movie", "other-library", "west"),
                title("Movie", "collision", "east"),
                title("Series", "show", "west"),
                title("Episode", "episode", "west"),
                title("Movie", "offline-unavailable", "west"),
                merged,
                pick,
            ],
        };
        let mut feed = LibraryPicks::default();
        feed.members.extend(
            [
                "one",
                "collision",
                "show",
                "episode",
                "offline-unavailable",
                "two",
                "three",
            ]
            .map(str::to_owned),
        );
        let rows = [shelf];
        let featured = [title("Movie", "two", "west")];
        let mut pages = CatalogPages::default();
        let mut three = title("Movie", "three", "west");
        three.name = "Library fallback".into();
        pages.receive(
            0,
            Page {
                items: vec![three],
                total_record_count: 1,
            },
            false,
            0,
            &(0..1),
            1,
        );
        let entries = feed.lineup("Movie", Some("west"), &rows, &featured, &pages, |i| {
            i.id != "offline-unavailable"
        });
        assert_eq!(
            entries
                .iter()
                .map(|p| p.item.id.as_str())
                .collect::<Vec<_>>(),
            ["one", "two", "three"]
        );
        assert!(entries[0].item.copies.is_empty());
        assert_eq!(entries[0].reason, rows[0].heading());
        assert_eq!(entries[2].reason, "From your library");
        let shows = feed.lineup("Series", Some("west"), &rows, &featured, &pages, |_| true);
        assert_eq!(shows.len(), 1);
        assert_eq!(shows[0].item.id, "show");
    }

    #[test]
    fn rotation_wraps_and_refresh_retains_the_visible_title() {
        let entries = || {
            ["a", "b", "c"]
                .map(|id| LibraryPick {
                    item: title("Series", id, "west"),
                    reason: String::new(),
                })
                .into_iter()
                .collect::<Vec<_>>()
        };
        let mut feed = LibraryPicks::default();
        feed.replace(entries());
        feed.advance(false);
        assert_eq!(feed.entries[feed.index].item.id, "c");
        let mut reordered = entries();
        reordered.reverse();
        feed.replace(reordered);
        assert_eq!(feed.index, 0);
        feed.advance(true);
        assert_eq!(feed.entries[feed.index].item.id, "b");
        feed.replace(vec![]);
        feed.advance(true);
        assert_eq!(feed.index, 0);
    }
}
