mod disk;

use super::{Library, Screen};
use crate::jellyfin::{Art, ArtKind, Item};
use gpui::*;
use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    sync::Arc,
    time::Instant,
};

const DECODED_BUDGET: usize = 192 * 1024 * 1024;

struct CachedImage {
    image: Arc<RenderImage>,
    bytes: usize,
    used: Cell<u64>,
}

#[derive(Default)]
struct DecodedCache {
    images: HashMap<Art, CachedImage>,
    failed: HashSet<Art>,
    bytes: usize,
    clock: Cell<u64>,
    checked_plan: Option<Vec<Art>>,
}

impl DecodedCache {
    fn tick(&self) -> u64 {
        let next = self.clock.get() + 1;
        self.clock.set(next);
        next
    }

    fn get(&self, key: &Art) -> Option<Arc<RenderImage>> {
        let entry = self.images.get(key)?;
        entry.used.set(self.tick());
        Some(entry.image.clone())
    }

    fn contains(&self, key: &Art) -> bool {
        self.images.contains_key(key) || self.failed.contains(key)
    }

    fn insert(&mut self, key: Art, image: Option<Arc<RenderImage>>) {
        debug_assert!(
            !self.contains(&key),
            "artwork requests are deduplicated while pending"
        );
        self.checked_plan = None;
        if let Some(image) = image {
            let bytes = (0..image.frame_count())
                .filter_map(|i| image.as_bytes(i))
                .map(<[u8]>::len)
                .sum();
            let used = Cell::new(self.tick());
            self.bytes += bytes;
            self.images.insert(key, CachedImage { image, bytes, used });
        } else {
            self.failed.insert(key);
        }
    }

    fn trim(&mut self, plan: &[Art], budget: usize, mut release: impl FnMut(Arc<RenderImage>)) {
        if (self.bytes <= budget && self.failed.is_empty())
            || self.checked_plan.as_deref() == Some(plan)
        {
            return;
        }
        let active: HashSet<_> = plan.iter().collect();
        self.failed.retain(|key| active.contains(key));
        if self.bytes > budget {
            let mut idle: Vec<_> = self
                .images
                .iter()
                .filter(|(key, _)| !active.contains(key))
                .map(|(key, entry)| (entry.used.get(), key.clone()))
                .collect();
            idle.sort_unstable_by_key(|(used, _)| *used);
            for (_, key) in idle {
                let entry = self.images.remove(&key).unwrap();
                self.bytes -= entry.bytes;
                release(entry.image);
                if self.bytes <= budget {
                    break;
                }
            }
        }
        // The current view can exceed the budget. Keep its images resident and
        // recheck when the plan or cache changes, rather than evicting and decoding in a loop.
        if self.bytes > budget || !self.failed.is_empty() {
            self.checked_plan = Some(plan.to_vec());
        }
    }
}

#[derive(Default)]
pub(super) struct Artwork {
    pub(super) trickplay: super::trickplay::Trickplay,
    pub(super) glass: super::glass::ArtworkGlass,
    marquee: MarqueeArtwork,
    cache: DecodedCache,
    pending: HashSet<Art>,
    session: u64,
}

#[derive(Default)]
struct MarqueeArtwork {
    preview: bool,
    current: Option<Art>,
    outgoing: Option<Art>,
    started: Option<Instant>,
}

impl MarqueeArtwork {
    fn progress(&self) -> f32 {
        self.started.map_or(1., |start| {
            let seconds = start.elapsed().as_secs_f32();
            if self.preview {
                1. - (1. - (seconds / 0.20).min(1.)).powi(5)
            } else {
                ease_in_out((seconds / 0.36).min(1.))
            }
        })
    }
}

pub(super) fn background(item: &Item) -> Option<Art> {
    item.art(ArtKind::Backdrop)
        .or_else(|| item.art(ArtKind::Thumb))
}

impl Artwork {
    pub fn detail_has_backdrop(&self, item: &Item, w: &Window) -> bool {
        item.art(ArtKind::Backdrop).is_some()
            && super::screens::marquee_art(item, w)
                .is_some_and(|art| !self.cache.failed.contains(&art))
    }

    pub fn get(&self, key: Option<Art>) -> Option<Arc<RenderImage>> {
        self.cache.get(&key?)
    }

    pub fn update_marquee(
        &mut self,
        item: &Item,
        w: &Window,
        animate: bool,
    ) -> Option<Arc<RenderImage>> {
        let preferred = super::screens::marquee_art(item, w);
        self.update_layers([preferred, background(item)], false, animate, w)
    }

    pub fn update_preview(
        &mut self,
        item: &Item,
        screen: &Screen,
        poster: ArtKind,
        w: &Window,
        animate: bool,
    ) -> Option<Arc<RenderImage>> {
        let backdrop = super::screens::preview_art(item, screen, w);
        self.update_layers([backdrop, item.art(poster)], true, animate, w)
    }

    fn update_layers(
        &mut self,
        candidates: [Option<Art>; 2],
        preview: bool,
        animate: bool,
        w: &Window,
    ) -> Option<Arc<RenderImage>> {
        let mut candidates = candidates.into_iter().flatten();
        let pending = candidates.clone().any(|art| !self.cache.contains(&art));
        let next = candidates.find(|art| self.cache.images.contains_key(art));
        let waiting = next.is_none() && pending;
        let marquee = &mut self.marquee;
        if marquee.preview != preview {
            *marquee = MarqueeArtwork {
                preview,
                ..Default::default()
            };
        }
        if !animate || marquee.progress() >= 1. {
            marquee.outgoing = None;
            marquee.started = None;
            // Keep the current artwork on screen while the next title's image is loading.
            if !waiting && marquee.current != next {
                let previous = std::mem::replace(&mut marquee.current, next);
                if animate {
                    marquee.outgoing = previous;
                    marquee.started = Some(Instant::now());
                }
            }
        }
        if marquee.started.is_some() {
            w.request_animation_frame();
        }
        self.get(self.marquee.current.clone())
    }

    pub fn marquee_layers(&self) -> impl Iterator<Item = (Arc<RenderImage>, f32)> {
        let t = self.marquee.progress();
        // Full hero frames cover one another. Preview images have different
        // feathered footprints, so fade the outgoing art out over the colour wash.
        [
            (
                &self.marquee.outgoing,
                if !self.marquee.preview && self.marquee.current.is_some() {
                    1.
                } else {
                    1. - t
                },
            ),
            (&self.marquee.current, t),
        ]
        .into_iter()
        .filter(|(_, alpha)| *alpha > 0.)
        .filter_map(|(art, alpha)| self.get(art.clone()).map(|image| (image, alpha)))
    }

    pub fn reset_marquee(&mut self) {
        self.marquee = MarqueeArtwork::default();
    }

    pub fn clear(&mut self, w: &mut Window, cx: &mut App) {
        for entry in std::mem::take(&mut self.cache).images.into_values() {
            cx.drop_image(entry.image, Some(w));
        }
        self.trickplay.clear(w, cx);
        self.glass.clear(w, cx);
        self.reset_marquee();
        self.session += 1;
        self.pending.clear();
    }

    pub fn loading(&self) -> bool {
        !self.pending.is_empty()
    }

    pub fn retry(&mut self) {
        self.cache.failed.clear();
    }
}

impl Library {
    pub(super) fn preview_chapter(
        &self,
        w: &Window,
    ) -> Option<(usize, &crate::jellyfin::Chapter, f64)> {
        let p = self.player.as_ref()?;
        let frac = self.seek_preview_fraction(p, w)?;
        let at = frac as f64 * p.status.duration;
        let chapters = self.playing.as_ref()?.chapters.as_ref()?;
        let index = rustyfin_core::timeline::chapter_at_ticks(
            chapters,
            rustyfin_core::timeline::ticks_from_seconds(at),
        )?;
        Some((index, &chapters[index], at))
    }
    pub(super) fn load_artwork(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.server.is_none() {
            return;
        }
        if self.downloads.playing.is_some() && !self.controls.mini {
            return;
        }
        let mut plan = Vec::new();
        if self.player.is_some() && self.has_episode_drawer() {
            use super::playback::EpisodeDirection;
            plan.extend(
                [EpisodeDirection::Previous, EpisodeDirection::Next]
                    .into_iter()
                    .filter_map(|direction| {
                        self.episode_target(direction).and_then(Item::landscape)
                    }),
            );
        }
        if self.player.as_ref().is_some_and(|p| p.panel_open)
            && self.controls.menu == super::PlayerMenu::Episodes
        {
            let scroll = &self.menu_focus.scroll;
            let height = super::episodes::EPISODE_ROW_HEIGHT;
            let first = (-f32::from(scroll.offset().y) / height) as usize;
            let count = (f32::from(scroll.bounds().size.height) / height).ceil() as usize + 3;
            plan.extend(
                self.controls
                    .episodes
                    .items()
                    .iter()
                    .skip(first.saturating_sub(1))
                    .take(count)
                    .filter_map(Item::landscape),
            );
        }
        if self.player.is_some()
            && let Some(next) = self.next_title()
        {
            plan.extend(next.landscape());
        }
        if let Some((i, _, _)) = self.preview_chapter(w)
            && let Some(item) = &self.playing
        {
            plan.extend(item.art(ArtKind::Chapter(i)));
        }
        if let Some(item) = self.playing.as_ref().filter(|i| i.kind == "Audio") {
            plan.extend(item.art(ArtKind::Poster));
        }
        match &self.state.screen {
            Screen::Discover => {
                if let Some(item) = self.featured.get(self.hero) {
                    plan.extend(super::screens::marquee_art(item, w));
                    plan.extend(item.art(ArtKind::Logo));
                }
                plan.extend(self.artwork.marquee.current.iter().cloned());
                plan.extend(self.artwork.marquee.outgoing.iter().cloned());
                let available =
                    f32::from(w.viewport_size().width) - 2. * crate::ui::theme::CONTENT_GUTTER;
                for (shelf, scroll) in self.shelves.iter().zip(&self.shelf_scroll) {
                    let layout = super::home::ShelfLayout::new(shelf.kind, available);
                    let visible = layout.range(scroll.offset().x, shelf.items.len());
                    plan.extend(
                        shelf.items[visible]
                            .iter()
                            .filter_map(|item| shelf.kind.art(item)),
                    );
                }
                if self.featured.len() > 1 {
                    let next = &self.featured[(self.hero + 1) % self.featured.len()];
                    plan.extend(super::screens::marquee_art(next, w));
                    plan.extend(next.art(ArtKind::Logo));
                }
            }
            Screen::Detail(item, _) => {
                if let Some(cover) = &self.state.catalog_cover {
                    plan.extend(item.art(cover.kind));
                }
                let (layout, range, items) = self.state.similar_cards(w);
                if matches!(item.kind.as_str(), "Movie" | "Series") {
                    if self.artwork.detail_has_backdrop(item, w) {
                        plan.extend(super::screens::marquee_art(item, w));
                    } else {
                        plan.extend(item.art(ArtKind::Poster));
                    }
                } else {
                    plan.extend(background(item));
                }
                plan.extend(item.art(ArtKind::Logo));
                if let Some(ep) = &self.state.series_target {
                    plan.extend(ep.landscape());
                }
                if let Some(page) = &self.state.page {
                    plan.extend(page.items.iter().filter_map(Item::landscape));
                }
                if matches!(item.kind.as_str(), "Movie" | "Series") {
                    let (cast, extras) = super::screens::credit_ranges(&self.state, item, w);
                    plan.extend(
                        item.people.as_deref().unwrap_or_default()[cast]
                            .iter()
                            .filter_map(|p| p.portrait(item.origin.as_deref())),
                    );
                    plan.extend(
                        self.state
                            .extra_items()
                            .skip(extras.start)
                            .take(extras.len())
                            .filter_map(Item::landscape),
                    );
                }
                plan.extend(
                    items[range]
                        .iter()
                        .filter_map(|item| item.art(layout.poster)),
                );
            }
            Screen::Library(..) => {
                let poster = super::screens::CatalogGrid::for_wall(
                    w,
                    &self.state.screen,
                    self.prefs.poster_size,
                )
                .poster;
                if self.state.screen.catalog_preview()
                    && let Some(item) = self.state.wall.item(self.state.selection)
                {
                    plan.extend(super::screens::preview_art(item, &self.state.screen, w));
                    plan.extend(self.artwork.marquee.current.iter().cloned());
                    plan.extend(self.artwork.marquee.outgoing.iter().cloned());
                    if self.state.screen.spotlight() {
                        plan.extend(item.art(ArtKind::Logo));
                    }
                    plan.extend(item.art(poster));
                }
                plan.extend(self.state.wall.near_items().filter_map(|i| i.art(poster)));
            }
            Screen::Search(_) => {
                use crate::jellyfin::federation::SearchGroup;
                plan.extend(self.state.search.best.as_ref().and_then(Item::landscape));
                for group in &self.state.search.groups {
                    let layout = super::screens::search_grid(group.kind, w);
                    plan.extend(
                        group.page.items[group.visible(layout.columns)]
                            .iter()
                            .filter_map(|item| match group.kind {
                                SearchGroup::People => item.art(ArtKind::Poster),
                                SearchGroup::Episodes | SearchGroup::Videos => item.landscape(),
                                _ => item.art(layout.poster),
                            }),
                    );
                }
            }
            _ => {
                if let Some(page) = &self.state.page {
                    plan.extend(page.items.iter().filter_map(|i| i.art(ArtKind::Poster)));
                }
            }
        }
        self.artwork
            .cache
            .trim(&plan, DECODED_BUDGET, |image| cx.drop_image(image, Some(w)));
        for key in plan {
            if self.artwork.pending.len() >= 5 {
                break;
            }
            if self.artwork.cache.contains(&key) || self.artwork.pending.contains(&key) {
                continue;
            }
            let Some(server) = self.source_server(key.origin.as_deref()) else {
                continue;
            };
            self.artwork.pending.insert(key.clone());
            let session = self.artwork.session;
            let svg = cx.svg_renderer();
            let fetch = key.clone();
            let work = cx.background_executor().spawn(async move {
                disk::load(&server, &fetch, |image| {
                    image.to_image_data(svg.clone()).ok()
                })
            });
            cx.spawn_in(w, async move |view, cx| {
                let image = work.await;
                let _ = view.update(cx, |s, cx| {
                    if s.artwork.session == session {
                        s.artwork.pending.remove(&key);
                        s.artwork.cache.insert(key, image);
                        cx.notify();
                    }
                });
            })
            .detach();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Art, ArtKind, DecodedCache, Item};
    use gpui::RenderImage;
    use image::{Frame, RgbaImage};
    use std::sync::Arc;

    fn poster(id: &str) -> Art {
        let item: Item = serde_json::from_value(serde_json::json!({
            "Id": id, "Type": "Movie", "Name": id, "ImageTags": { "Primary": "tag" }
        }))
        .unwrap();
        item.art(ArtKind::Poster).unwrap()
    }

    #[test]
    fn navigation_retains_posters_and_evicts_by_decoded_bytes_and_last_use() {
        let mut cache = DecodedCache::default();
        let [a, b, c, d] = ["a", "b", "c", "d"].map(poster);
        for (key, width) in [(&a, 3), (&b, 1), (&c, 1), (&d, 1)] {
            let image = RenderImage::new(vec![Frame::new(RgbaImage::new(width, 1))]);
            cache.insert(key.clone(), Some(Arc::new(image)));
        }
        assert_eq!(cache.bytes, 24);
        cache.trim(std::slice::from_ref(&c), 24, |_| panic!("under budget"));
        assert!(cache.get(&a).is_some());
        cache.trim(std::slice::from_ref(&c), 20, |_| ());
        assert!(!cache.contains(&b));
        assert_eq!(cache.bytes, 20);
        assert!(cache.get(&d).is_some());
        // C is on screen, D was just accessed, and evicting A frees 12 bytes.
        cache.trim(std::slice::from_ref(&c), 12, |_| ());
        assert_eq!(cache.bytes, 8);
        assert!(!cache.contains(&a));
        // Pin C even when one image needs more than this test budget.
        cache.trim(std::slice::from_ref(&c), 2, |_| ());
        assert_eq!(cache.bytes, 4);
        assert!(cache.contains(&c));
        cache.trim(&[], 2, |_| ());
        assert_eq!(cache.bytes, 0);
    }

    #[test]
    fn disk_keys_distinguish_accounts_and_image_variants() {
        let art = poster("same-item");
        let key = art.cache_key("account-a").unwrap();
        assert_ne!(art.cache_key("account-b").unwrap(), key);
        let mut resized = art.clone();
        resized.max_width += 1;
        assert_ne!(resized.cache_key("account-a").unwrap(), key);
        let mut chapter = art.clone();
        chapter.kind = ArtKind::Chapter(2);
        assert_ne!(chapter.cache_key("account-a").unwrap(), key);
        chapter.kind = ArtKind::Chapter(3);
        let mut other_chapter = chapter.clone();
        other_chapter.kind = ArtKind::Chapter(4);
        assert_ne!(
            chapter.cache_key("account-a"),
            other_chapter.cache_key("account-a")
        );
    }
}
