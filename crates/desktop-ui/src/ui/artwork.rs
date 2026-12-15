mod chapter_tiles;
mod disk;

use super::{Library, Screen};
use crate::jellyfin::{Art, ArtKind, Item};
use gpui::*;
use rustyfin_core::artwork_cache::{ArtworkRequests, DecodedArtwork};
use std::{cell::Cell, sync::Arc, time::Instant};

const DECODED_BUDGET: usize = 192 * 1024 * 1024;
pub(super) const FEATURED_DISSOLVE: f32 = 0.42;

#[derive(Default)]
pub(super) struct Artwork {
    pub(super) chapter_tiles: chapter_tiles::ChapterTiles,
    pub(super) trickplay: super::trickplay::Trickplay,
    pub(super) glass: super::glass::ArtworkGlass,
    marquee: MarqueeArtwork,
    previews: std::collections::HashMap<Art, CardPreview>,
    cache: DecodedArtwork<Arc<RenderImage>>,
    season_accent: Cell<Option<(ImageId, Option<Rgba>)>>,
    episode_accent: Cell<Option<(ImageId, Option<Rgba>)>>,
    requests: ArtworkRequests,
}

#[derive(Clone, Copy)]
pub(super) struct CardPreview {
    corners: [Hsla; 4],
    pub tint: Rgba,
    pub focal: Point<f32>,
    loaded: Instant,
}

// Sample local contrast once per decoded image, never on the frame path.
// A weak centre prior keeps quiet backgrounds stable. Ignore letterbox edges.
fn focal_point(pixels: &[u8], width: usize, height: usize) -> Point<f32> {
    let mut sum = point(0., 0.);
    let mut weight = 0.;
    let luma = |x: usize, y: usize| {
        let i = ((y * height / 48) * width + x * width / 80) * 4;
        (pixels[i] as f32 + 6. * pixels[i + 1] as f32 + 3. * pixels[i + 2] as f32) * 0.1
    };
    for y in (5..44).step_by(2) {
        for x in (3..78).step_by(2) {
            let contrast =
                (luma(x - 1, y) - luma(x + 1, y)).abs() + (luma(x, y - 1) - luma(x, y + 1)).abs();
            let score = 3. + contrast.min(110.);
            sum.x += score * x as f32 / 80.;
            sum.y += score * y as f32 / 48.;
            weight += score;
        }
    }
    point(sum.x / weight, sum.y / weight)
}

fn preview_shader() -> &'static Shader {
    static SHADER: std::sync::OnceLock<Shader> = std::sync::OnceLock::new();
    SHADER.get_or_init(|| {
        Shader::new(ShaderSource::new(
            "Artwork preview",
            r#"
        fn shade(input: ShaderInput) -> vec4<f32> {
            let uv = smoothstep(vec2<f32>(0.0), vec2<f32>(1.0), input.uv);
            let top = mix(input.colors[0],input.colors[1],uv.x);
            let bottom = mix(input.colors[2],input.colors[3],uv.x);
            return mix(top,bottom,uv.y);
        }
    "#,
        ))
        .expect("valid artwork preview shader")
    })
}

impl CardPreview {
    pub fn copy_on_right(&self) -> bool {
        // A busy left edge is sufficient. For near-centred scenes also require a darker
        // right side so the normal layout stays stable on balanced and quiet frames.
        let [tl, tr, bl, br] = self.corners;
        self.focal.x < 0.405 || (self.focal.x < 0.475 && tl.l + bl.l > tr.l + br.l + 0.14)
    }

    fn sample(image: &RenderImage) -> Option<Self> {
        let pixels = image.as_bytes(0)?;
        let width = image.size(0).width.0 as usize;
        let height = image.size(0).height.0 as usize;
        if width == 0 || height == 0 {
            return None;
        }
        // Four low-pass samples give us a blurred preview without retaining the
        // full image, allocating another texture or fetching a separate thumbnail.
        let mut corners = [Hsla::default(); 4];
        for (index, corner) in corners.iter_mut().enumerate() {
            let mut sums = [0u32; 3];
            for y in 0..4 {
                for x in 0..4 {
                    let row = (2 * (y + (index / 2) * 4) + 1) * height / 16;
                    let col = (2 * (x + (index % 2) * 4) + 1) * width / 16;
                    let i = (row * width + col) * 4;
                    for (channel, sum) in sums.iter_mut().enumerate() {
                        *sum += u32::from(*pixels.get(i + channel)?);
                    }
                }
            }
            let [b, g, r] = sums.map(|v| v as f32 / (16. * 255.));
            *corner = Rgba { r, g, b, a: 1. }.into();
        }
        let tone = corners.iter().max_by(|a, b| a.s.total_cmp(&b.s))?;
        let tint = hsla(tone.h, tone.s.min(0.68), 0.73, 1.).into();
        Some(Self {
            corners,
            focal: focal_point(pixels, width, height),
            tint,
            loaded: Instant::now(),
        })
    }

    pub fn paint(self, bounds: Bounds<Pixels>, ready: bool, w: &mut Window, cx: &App) {
        let a = if ready {
            if !super::scrolling::animations_enabled(cx) {
                return;
            }
            (1. - self.loaded.elapsed().as_secs_f32() / 0.22).max(0.)
        } else {
            1.
        };
        if a <= 0. || !bounds.intersects(&w.content_mask().bounds) {
            return;
        }
        if ready {
            w.request_animation_frame();
        }
        w.paint_shader(
            bounds,
            px(8.).into(),
            preview_shader(),
            ShaderInstance {
                colors: self.corners.map(|c| Hsla { a, ..c }),
                ..Default::default()
            },
        );
    }
}

// Only crossfade between titles on the same surface. A pending fetch must
// never leave a Discover image behind the selected collection film.
#[derive(Default, PartialEq)]
pub(super) enum MarqueeSurface {
    #[default]
    Discover,
    Preview,
    Collection,
}

#[derive(Default)]
struct MarqueeArtwork {
    surface: MarqueeSurface,
    current: Option<Art>,
    outgoing: Option<Art>,
    started: Option<Instant>,
}

impl MarqueeArtwork {
    fn progress(&self) -> f32 {
        self.started.map_or(1., |start| {
            let seconds = start.elapsed().as_secs_f32();
            if self.surface == MarqueeSurface::Preview {
                1. - (1. - (seconds / 0.20).min(1.)).powi(5)
            } else {
                ease_in_out((seconds / FEATURED_DISSOLVE).min(1.))
            }
        })
    }
}

pub(super) fn background(item: &Item) -> Option<Art> {
    item.background_art()
}

impl Artwork {
    pub fn detail_has_backdrop(&self, item: &Item, w: &Window) -> bool {
        item.art(ArtKind::Backdrop).is_some()
            && super::screens::marquee_art(item, w).is_some_and(|art| !self.cache.failed(&art))
    }

    pub fn preview(&self, key: Option<&Art>) -> Option<CardPreview> {
        let key = key?;
        if self.cache.failed(key) {
            return None;
        }
        self.previews.get(key).copied()
    }

    fn remember(&mut self, key: &Art, image: &RenderImage) {
        if matches!(key.kind, ArtKind::Logo | ArtKind::Chapter(_)) {
            return;
        }
        if let Some(preview) = CardPreview::sample(image) {
            // Keep small colour samples when the full-size texture leaves the LRU.
            if self.previews.len() >= 512
                && let Some(oldest) = self.previews.values().map(|p| p.loaded).min()
            {
                self.previews.retain(|_, p| p.loaded > oldest);
            }
            self.previews.insert(key.clone(), preview);
        }
    }

    // Reuse the same tagged asset across sizes while its preferred texture is loading.
    // Keep the original request in the plan so a smaller copy can never prevent an upgrade.
    fn resident_size(&self, mut art: Art) -> Option<Art> {
        if self.cache.resident(&art) {
            return Some(art);
        }
        use ArtKind::*;
        let sizes: &[(ArtKind, u16)] = match (art.kind, art.max_width) {
            (Poster, 320) => &[(LargePoster, 640)],
            (LargePoster, 640) => &[(Poster, 320)],
            (Backdrop | SmallBackdrop, _) => &[
                (Backdrop, 1440),
                (Backdrop, 2560),
                (Backdrop, 3840),
                (SmallBackdrop, 480),
            ],
            (Thumb, _) => &[
                (Thumb, 480),
                (Thumb, 1280),
                (Thumb, 1440),
                (Thumb, 2560),
                (Thumb, 3840),
            ],
            _ => return None,
        };
        for &(kind, width) in sizes {
            art.kind = kind;
            art.max_width = width;
            if self.cache.resident(&art) {
                return Some(art);
            }
        }
        None
    }

    pub fn get(&self, key: Option<Art>) -> Option<Arc<RenderImage>> {
        self.cache.get(&self.resident_size(key?)?)
    }

    pub fn focal(&self, image: &RenderImage) -> Point<f32> {
        self.marquee
            .current
            .iter()
            .chain(self.marquee.outgoing.iter())
            .find(|key| self.cache.get(key).is_some_and(|i| i.id == image.id))
            .and_then(|key| self.preview(Some(key)))
            .map_or(point(0.5, 0.5), |p| p.focal)
    }

    pub fn settled(&self, key: &Art) -> bool {
        self.cache.contains(key)
    }

    pub fn failed(&self, key: &Art) -> bool {
        self.cache.failed(key)
    }

    pub fn season_accent(&self, image: &RenderImage) -> Option<Rgba> {
        Self::cached_accent(&self.season_accent, image)
    }

    pub fn episode_accent(&self, image: &RenderImage) -> Option<Rgba> {
        Self::cached_accent(&self.episode_accent, image)
    }

    fn cached_accent(
        cache: &Cell<Option<(ImageId, Option<Rgba>)>>,
        image: &RenderImage,
    ) -> Option<Rgba> {
        if let Some((_, colour)) = cache.get().filter(|(id, _)| *id == image.id) {
            return colour;
        }
        let colour = super::glass::artwork_accent(image);
        cache.set(Some((image.id, colour)));
        colour
    }

    pub fn update_marquee(
        &mut self,
        item: &Item,
        w: &Window,
        animate: bool,
    ) -> Option<Arc<RenderImage>> {
        let preferred = super::screens::marquee_art(item, w);
        self.update_layers(
            [preferred, background(item)],
            MarqueeSurface::Discover,
            animate,
            w,
        )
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
        self.update_layers(
            [backdrop, item.art(poster)],
            MarqueeSurface::Preview,
            animate,
            w,
        )
    }

    pub(super) fn update_layers(
        &mut self,
        candidates: [Option<Art>; 2],
        surface: MarqueeSurface,
        animate: bool,
        w: &Window,
    ) -> Option<Arc<RenderImage>> {
        let mut candidates = candidates.into_iter().flatten();
        let pending = candidates.clone().any(|art| !self.cache.contains(&art));
        let next = candidates.find_map(|art| self.resident_size(art));
        let waiting = next.is_none() && pending;
        let marquee = &mut self.marquee;
        if marquee.surface != surface {
            *marquee = MarqueeArtwork {
                surface,
                ..Default::default()
            };
        }
        // A quick selection change interrupts a dissolve immediately.
        if !animate || marquee.progress() >= 1. || (!waiting && marquee.current != next) {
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
                if self.marquee.surface != MarqueeSurface::Preview && self.marquee.current.is_some()
                {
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

    pub fn marquee_transition_start(&self) -> Option<Instant> {
        self.marquee.started
    }

    pub fn reset_marquee(&mut self) {
        self.marquee = MarqueeArtwork::default();
    }

    pub fn clear(&mut self, w: &mut Window, cx: &mut App) {
        for image in self.cache.clear() {
            cx.drop_image(image, Some(w));
        }
        self.previews.clear();
        self.chapter_tiles.clear(w, cx);
        self.trickplay.clear(w, cx);
        self.glass.clear(w, cx);
        self.reset_marquee();
        self.requests.clear();
    }

    pub fn retry(&mut self) {
        self.cache.retry();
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
        let preview = self.playing.as_ref()?.chapter_preview(at)?;
        Some((preview.index, preview.chapter, at))
    }
    pub(super) fn load_artwork(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.server.is_none() {
            return;
        }
        if self.downloads.playing.is_some() && !self.controls.mini {
            return;
        }
        let mut plan = Vec::new();
        if let Some(gallery) = &self.gallery.session {
            plan.extend(gallery.artwork(&self.artwork));
            self.request_artwork(plan, w, cx);
            return;
        }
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
        if let Some(range) = self.filmstrip_range(w)
            && let Some(item) = &self.playing
        {
            plan.extend(range.filter_map(|i| item.art(ArtKind::Chapter(i))));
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
                    if self.prefs.appearance.show_title_logos {
                        plan.extend(item.art(ArtKind::Logo));
                    }
                }
                plan.extend(self.artwork.marquee.current.iter().cloned());
                plan.extend(self.artwork.marquee.outgoing.iter().cloned());
                let available =
                    f32::from(w.viewport_size().width) - 2. * crate::ui::theme::CONTENT_GUTTER;
                for (row, (shelf, scroll)) in
                    self.shelves.iter().zip(&self.shelf_scroll).enumerate()
                {
                    if self
                        .state
                        .offscreen_discover_shelf(row, w.viewport_size(), self.keyboard)
                        .is_some()
                    {
                        continue;
                    }
                    let layout = super::home::ShelfLayout::for_items(
                        shelf.kind,
                        available,
                        shelf.items.len(),
                    );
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
                    if self.prefs.appearance.show_title_logos {
                        plan.extend(next.art(ArtKind::Logo));
                    }
                    if super::screens::illustrated_pager(w, self.featured.len()) {
                        plan.extend(self.featured.iter().filter_map(Item::landscape));
                    }
                }
            }
            Screen::Copies { item, .. } => {
                plan.extend(item.art(ArtKind::LargePoster));
                plan.extend(background(item));
            }
            Screen::Detail(item, _) if item.kind == "BoxSet" => {
                plan.extend(self.collection_artwork(item, w));
                plan.extend(
                    self.artwork
                        .marquee
                        .current
                        .iter()
                        .chain(&self.artwork.marquee.outgoing)
                        .cloned(),
                );
            }
            Screen::Detail(item, _) => {
                if self.state.detail_panel == Some(super::DetailPanel::Editions) {
                    plan.extend(item.art(ArtKind::LargePoster));
                }
                if item.kind == "Movie" {
                    plan.extend(
                        self.chapter_window(item, w)
                            .filter_map(|i| item.art(ArtKind::Chapter(i))),
                    );
                }
                if item.kind == "Series" {
                    plan.extend(self.spotlight_art());
                    plan.extend(
                        self.state
                            .seasons
                            .iter()
                            .filter_map(|s| s.art(ArtKind::Poster)),
                    );
                }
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
                if self.prefs.appearance.show_title_logos {
                    plan.extend(item.art(ArtKind::Logo));
                }
                if let Some((_, items)) = &self.state.next_episode_page {
                    plan.extend(items.iter().filter_map(Item::landscape));
                }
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
            screen if screen.collection_gallery() => {
                plan.extend(self.box_set_artwork());
            }
            Screen::Library(..) | Screen::Downloads => {
                if let Some(copy) = &self.state.wall.offline_resume {
                    plan.extend(copy.item.landscape());
                }
                let poster = super::screens::CatalogGrid::for_wall(
                    w,
                    &self.state.screen,
                    self.prefs.poster_size,
                    self.state.wall.gallery_width,
                )
                .poster;
                if self.state.screen.catalog_preview()
                    && let Some(item) = self
                        .state
                        .wall
                        .preview_item(&self.state.screen, self.state.selection)
                {
                    let preview = super::screens::preview_art(item, &self.state.screen, w);
                    if self.state.wall.gallery_width > 0.
                        && preview.as_ref().is_none_or(|key| self.artwork.failed(key))
                    {
                        plan.extend(item.art(ArtKind::LargePoster));
                    }
                    plan.extend(preview);
                    plan.extend(self.artwork.marquee.current.iter().cloned());
                    plan.extend(self.artwork.marquee.outgoing.iter().cloned());
                    if self.state.screen.spotlight() && self.prefs.appearance.show_title_logos {
                        plan.extend(item.art(ArtKind::Logo));
                    }
                    plan.extend(item.art(poster));
                }
                plan.extend(self.state.wall.near_items().filter_map(|i| i.art(poster)));
                if self.state.wall.gallery_width > 0. {
                    let index = self.state.selection;
                    for next in [index.checked_sub(1), index.checked_add(1)]
                        .into_iter()
                        .flatten()
                    {
                        plan.extend(self.state.wall.item(next).and_then(Item::landscape));
                    }
                }
            }
            Screen::Search(_) => {
                use crate::jellyfin::federation::SearchGroup;
                if let Some(item) = self.state.search.visual_item(w) {
                    let preview = super::screens::preview_art(item, &self.state.screen, w);
                    if preview.as_ref().is_none_or(|key| self.artwork.failed(key)) {
                        plan.extend(item.art(ArtKind::LargePoster));
                    }
                    plan.extend(preview);
                }
                plan.extend(self.state.search.best.as_ref().and_then(Item::landscape));
                for group in &self.state.search.groups {
                    let layout = super::screens::search_grid(group.kind, w);
                    let visible = &group.page.items[group.visible(layout.columns)];
                    if super::screens::visual_search(w) {
                        // Retain the failed request in the cache plan, too, to avoid a retry loop.
                        for item in visible {
                            let key = item.landscape();
                            if key.as_ref().is_none_or(|key| self.artwork.failed(key)) {
                                plan.extend(item.art(ArtKind::Poster));
                            }
                            plan.extend(key);
                        }
                        continue;
                    }
                    plan.extend(visible.iter().filter_map(|item| match group.kind {
                        SearchGroup::People => item.art(ArtKind::Poster),
                        SearchGroup::Episodes | SearchGroup::Videos => item.landscape(),
                        _ => item.art(layout.poster),
                    }));
                }
            }
            _ => {
                if let Some(page) = &self.state.page {
                    plan.extend(page.items.iter().filter_map(|i| i.art(ArtKind::Poster)));
                }
            }
        }
        if self.prefs.appearance.artwork_accent_colours
            && !matches!(self.state.screen, Screen::Discover)
            && let Some(item) = self.featured.get(self.hero)
        {
            plan.extend(super::screens::marquee_art(item, w));
        }
        self.request_artwork(plan, w, cx);
    }

    fn request_artwork(&mut self, plan: Vec<Art>, w: &mut Window, cx: &mut Context<Self>) {
        self.artwork
            .cache
            .trim(&plan, DECODED_BUDGET, |image| cx.drop_image(image, Some(w)));
        for key in plan {
            if !self.artwork.requests.has_capacity() {
                break;
            }
            if self.artwork.cache.contains(&key) || self.artwork.requests.contains(&key) {
                continue;
            }
            let Some(server) = self.source_server(key.origin.as_deref()) else {
                continue;
            };
            let Some(request) = self.artwork.requests.begin(key.clone()) else {
                continue;
            };
            let svg = cx.svg_renderer();
            let fetch = key.clone();
            let online = !self.offline.owner_offline(
                key.origin
                    .as_deref()
                    .or_else(|| server.identity().map(|a| a.key.as_str())),
            );
            let work = cx.background_executor().spawn(async move {
                disk::load(&server, &fetch, online, |image| {
                    image.to_image_data(svg.clone()).ok()
                })
            });
            cx.spawn_in(w, async move |view, cx| {
                let image = work.await;
                let _ = view.update(cx, |s, cx| {
                    if let Some(key) = s.artwork.requests.complete(request) {
                        let entry = image.map(|image| {
                            s.artwork.remember(&key, &image);
                            let bytes = (0..image.frame_count())
                                .filter_map(|i| image.as_bytes(i))
                                .map(<[u8]>::len)
                                .sum();
                            (image, bytes)
                        });
                        s.artwork.cache.insert(key, entry);
                        s.state.wall.needs_prefetch = true;
                        cx.notify();
                    }
                });
            })
            .detach();
        }
    }
}

#[cfg(test)]
mod preview_tests {
    use super::{CardPreview, RenderImage, Rgba, preview_shader};
    #[test]
    fn focal_point_follows_detail_and_leaves_quiet_frames_centred() {
        let image = image::RgbaImage::from_fn(80, 48, |x, y| {
            let v = if x < 32 && y < 24 && x % 4 < 2 {
                255
            } else {
                0
            };
            image::Rgba([v, v, v, 255])
        });
        let focal = super::focal_point(&image, 80, 48);
        assert!(focal.x < 0.40 && focal.y < 0.4);
        let flat = super::focal_point(&[0; 4], 1, 1);
        assert!((flat.x - 0.5).abs() < 0.001 && (flat.y - 0.5).abs() < 0.001);
    }

    #[test]
    fn balanced_frames_keep_the_default_copy_side() {
        let mut image = image::RgbaImage::from_pixel(80, 48, image::Rgba([20, 20, 20, 255]));
        let sample = |pixels| {
            CardPreview::sample(&RenderImage::new(vec![image::Frame::new(pixels)])).unwrap()
        };
        assert!(!sample(image.clone()).copy_on_right());
        for (x, y, p) in image.enumerate_pixels_mut() {
            if x < 36 && y > 8 {
                let v = if x % 4 < 2 { 230 } else { 92 };
                *p = image::Rgba([v, v, v, 255]);
            }
        }
        assert!(sample(image.clone()).copy_on_right());
        assert!(!sample(image::imageops::flip_horizontal(&image)).copy_on_right());
    }

    #[test]
    fn temporary_texture_matches_account_owner_and_tag_and_allows_upgrades() {
        use super::{ArtKind, Artwork, Item};
        let key = |origin: &str, id: &str, tag: &str, kind| {
            let mut item:Item=serde_json::from_value(serde_json::json!({
                "Id":id,"Name":"Movie","Type":"Movie","ImageTags":{"Primary":tag},"BackdropImageTags":[tag]
            })).unwrap();
            item.origin = Some(origin.into());
            item.art(kind).unwrap()
        };
        let mut art = Artwork::default();
        let image = || {
            std::sync::Arc::new(RenderImage::new(vec![image::Frame::new(
                image::RgbaImage::new(1, 1),
            )]))
        };
        for (small, big) in [
            (ArtKind::Poster, ArtKind::LargePoster),
            (ArtKind::SmallBackdrop, ArtKind::Backdrop),
        ] {
            let original = key("a", "1", "tag", small);
            let preferred = key("a", "1", "tag", big);
            art.cache.insert(original.clone(), Some((image(), 4)));
            assert_eq!(art.resident_size(preferred.clone()), Some(original));
            assert!(!art.settled(&preferred));
            assert!(art.get(Some(key("b", "1", "tag", big))).is_none());
            assert!(art.get(Some(key("a", "2", "tag", big))).is_none());
            assert!(art.get(Some(key("a", "1", "updated", big))).is_none());
            art.cache.insert(preferred.clone(), Some((image(), 4)));
            assert_eq!(art.resident_size(preferred.clone()), Some(preferred));
        }
    }

    #[test]
    fn preview_preserves_quadrants_and_bgra_order() {
        let _ = preview_shader();
        let pixels = image::RgbaImage::from_fn(2, 2, |x, y| {
            image::Rgba([255 * y as u8, 0, 255 * x as u8, 255])
        });
        let preview =
            CardPreview::sample(&RenderImage::new(vec![image::Frame::new(pixels)])).unwrap();
        let [black, red, blue, magenta] = preview.corners.map(Rgba::from);
        assert!(
            black.r == 0.
                && red.r > 0.95
                && red.b < 0.05
                && blue.b > 0.95
                && blue.r < 0.05
                && magenta.b > 0.95
                && magenta.r > 0.95
        );
    }
}
