use super::*;
use crate::jellyfin::formats::{FormatCatalog, Formats};

#[derive(Default)]
pub(super) struct CardFormats {
    cache: FormatCatalog,
    pub(super) expanded: Option<(ElementId, String)>,
}

impl CardFormats {
    pub fn clear(&mut self) {
        self.cache.clear();
        self.expanded = None;
    }

    pub fn for_item(&self, item: &Item) -> Option<Formats> {
        self.cache.for_item(item)
    }
}

impl Library {
    pub(super) fn load_card_formats(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.state.screen.collection_gallery() {
            self.load_box_sets(w, cx);
            return;
        }
        if !self.formats.cache.has_capacity() || self.server.is_none() {
            return;
        }
        let items: Box<dyn Iterator<Item = &Item> + '_> = match &self.state.screen {
            Screen::Discover => Box::new(
                self.featured.get(self.hero).into_iter().chain(
                    self.shelves
                        .iter()
                        .zip(&self.shelf_scroll)
                        .enumerate()
                        .filter(|(row, _)| {
                            self.state
                                .offscreen_discover_shelf(*row, w.viewport_size(), self.keyboard)
                                .is_none()
                        })
                        .flat_map(|(_, (shelf, scroll))| {
                            let layout = home::ShelfLayout::for_items(
                                shelf.kind,
                                f32::from(w.viewport_size().width)
                                    - 2. * crate::ui::theme::CONTENT_GUTTER,
                                shelf.items.len(),
                            );
                            shelf.items[layout.range(scroll.offset().x, shelf.items.len())].iter()
                        }),
                ),
            ),
            Screen::Library(..) => Box::new(
                self.state
                    .wall
                    .preview_item(&self.state.screen, self.state.selection)
                    .into_iter()
                    .chain(self.state.wall.near_items()),
            ),
            Screen::Search(_) => {
                Box::new(self.state.search.groups.iter().flat_map(|g| {
                    &g.page.items[g.visible(screens::search_grid(g.kind, w).columns)]
                }))
            }
            Screen::Detail(item, _) if item.kind == "BoxSet" => {
                let visible = self.collection_range(w);
                Box::new(
                    self.state
                        .page
                        .iter()
                        .flat_map(move |page| page.items[visible.clone()].iter()),
                )
            }
            Screen::Detail(item, _) => {
                let (_, range, similar) = self.state.similar_cards(w);
                let (_, extras) = screens::credit_ranges(&self.state, item, w);
                Box::new(
                    self.state
                        .series_target
                        .iter()
                        .chain(self.state.page.iter().flat_map(|p| &p.items))
                        .chain(&similar[range])
                        .chain(
                            self.state
                                .extra_items()
                                .skip(extras.start)
                                .take(extras.len()),
                        ),
                )
            }
            _ => return,
        };
        let mut requests = Vec::new();
        for item in items {
            // A merged card may have a reachable copy even when its first
            // owner is offline. Don't cache a failure if all owners are down.
            let copies = std::iter::once(item).chain(&item.copies);
            if copies.clone().all(|copy| self.is_offline(Some(copy))) {
                continue;
            }
            let Some(request) = self.formats.cache.begin(item) else {
                continue;
            };
            let copies: Vec<_> = copies
                .filter(|copy| !self.is_offline(Some(copy)))
                .filter_map(|copy| {
                    Some((self.source_server(copy.origin.as_deref())?, copy.clone()))
                })
                .collect();
            requests.push((request, copies));
            if !self.formats.cache.has_capacity() {
                break;
            }
        }
        for (request, copies) in requests {
            let work = cx
                .background_executor()
                .spawn(async move { Formats::for_copies(copies) });
            cx.spawn_in(w, async move |view, cx| {
                let summary = work.await;
                let _ = view.update(cx, |s, cx| {
                    if s.formats.cache.complete(request, summary) {
                        s.state.wall.needs_prefetch = true;
                        cx.notify();
                    }
                });
            })
            .detach();
        }
    }
}
