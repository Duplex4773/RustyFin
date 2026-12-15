use super::*;
use crate::jellyfin::Art;
use std::{cell::RefCell, collections::HashMap, rc::Rc};

pub(in crate::ui) fn preview_art(item: &Item, screen: &Screen, w: &Window) -> Option<Art> {
    if item.art(ArtKind::Backdrop).is_some() {
        if screen.spotlight() {
            marquee_art(item, w)
        } else {
            item.art(ArtKind::Backdrop)
        }
    } else if item.kind == "Episode" {
        item.art(ArtKind::Thumb)
    } else {
        None
    }
}

pub(super) fn metadata(item: &Item) -> String {
    let kind = match item.kind.as_str() {
        "Series" => "TV series",
        "BoxSet" => "Collection",
        "MusicAlbum" => "Album",
        "MusicArtist" => "Artist",
        "MusicVideo" => "Music video",
        "Audio" => "Song",
        kind => kind,
    };
    let mut parts = vec![kind.to_owned()];
    if item.kind == "Episode" {
        parts.push(item.caption());
    } else if let Some(year) = item.production_year {
        parts.push(year.to_string());
    }
    if let Some(genres) = &item.genres {
        parts.extend(genres.iter().take(2).cloned());
    }
    if let Some(minutes) =
        crate::jellyfin::title_summary::TitleSummary::from(item).runtime_minutes_rounded_up
    {
        parts.push(if minutes >= 60 {
            format!("{}h {}m", minutes / 60, minutes % 60)
        } else {
            format!("{minutes}m")
        });
    }
    parts.retain(|part| !part.is_empty());
    parts.join("   ·   ")
}

// GPUI quads have two colour stops. Adjacent quads share the exact same stop
// colour and position, so the scrim stays continuous at every viewport width.
fn spotlight_scrim() -> impl IntoElement {
    canvas(
        |_, _, _| (),
        |b, _, w, _| {
            let stops = [
                (0., 0x090b12ae),
                (0.30, 0x090b1294),
                (0.50, 0x090b125c),
                (0.73, 0x090b1218),
                (1., 0x090b1204),
            ];
            for pair in stops.windows(2) {
                let [(left, start), (right, end)] = [pair[0], pair[1]];
                let x = b.left() + b.size.width * left;
                let finish = b.left() + b.size.width * right;
                w.paint_quad(fill(
                    Bounds::new(point(x, b.top()), size(finish - x, b.size.height)),
                    linear_gradient(
                        90.,
                        linear_color_stop(rgba(start), 0.),
                        linear_color_stop(rgba(end), 1.),
                    ),
                ));
            }
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}

fn entering(layer: Div, key: &str, stage: &'static str, delay: f32, cx: &App) -> AnyElement {
    if !scrolling::animations_enabled(cx) {
        return layer.into_any_element();
    }
    layer
        .with_animation(
            SharedString::from(format!("{stage}-{key}")),
            Animation::new(Duration::from_millis(200)).with_easing(move |t| {
                let t = ((t - delay) / (1. - delay)).clamp(0., 1.);
                1. - (1. - t).powi(5)
            }),
            |d, t| {
                d.opacity(t).when(t < 1., |d| {
                    d.layer_translate(point(px(0.), px(5. * (1. - t))))
                })
            },
        )
        .into_any_element()
}

impl Library {
    pub(in crate::ui) fn catalog_preview_visible(&self) -> bool {
        self.state.screen.catalog_preview()
            && (self.state.wall.gallery_width > 0.
                || self.state.screen.library_pick_kind().is_none()
                || !self.state.wall.picks.entries.is_empty())
            && !self.filters_open
            && self.state.wall.pages.total.unwrap_or(0) > 0
    }

    pub(super) fn catalog_preview_panel(&self, w: &Window, cx: &mut Context<Self>) -> Option<Div> {
        if self.state.wall.gallery_width > 0. || !self.catalog_preview_visible() {
            return None;
        }
        let screen = &self.state.screen;
        let spot = screen.spotlight();
        let feed = screen.library_pick_kind().is_some();
        let picks = &self.state.wall.picks;
        let viewport_height = f32::from(w.viewport_size().height);
        let short = viewport_height < 600.;
        let height = if spot {
            (viewport_height * 0.37).clamp(if short { 184. } else { 246. }, 610.)
        } else if short {
            115.
        } else if feed && viewport_height >= 850. {
            (viewport_height * 0.235).clamp(184., 248.)
        } else {
            (viewport_height * 0.19).clamp(147., 184.)
        };
        let width =
            f32::from(w.viewport_size().width) - if spot { 0. } else { 2. * CONTENT_GUTTER };
        let mut panel = div()
            .id("catalog-spotlight-surface")
            .when(feed, |d| {
                d.track_focus(&self.library_preview_focus)
                    .on_hover(cx.listener(|s, inside, _, _| {
                        s.state.wall.picks.hovered = *inside;
                    }))
            })
            .relative()
            .flex_none()
            .h(px(height))
            .overflow_hidden()
            .bg(rgb(if self.prefs.appearance.oled_surfaces {
                0
            } else {
                BG
            }))
            .when(!spot, |d| {
                d.mx(px(CONTENT_GUTTER))
                    .my(px(7.))
                    .rounded_xl()
                    .backdrop_blur(px(12.))
                    .bg(rgba(0x12141ca6))
                    .border_1()
                    .border_color(rgba(0xffffff1a))
                    .shadow(vec![panel_shadow()])
            });
        let Some(item) = self.state.wall.preview_item(screen, self.state.selection) else {
            // Keep the wall's visible range stable while the selected page loads.
            return Some(div().flex_none().child(panel));
        };
        let key = format!("{}:{}", item.origin.as_deref().unwrap_or(""), item.id);
        panel = panel
            .child(self.artwork.glass.diffuse_art(0.43))
            .child(self.artwork.glass.hero_light());
        for (image, alpha) in self.artwork.marquee_layers() {
            let src = image.size(0);
            let portrait = src.width < src.height;
            if portrait {
                // Carry the cover's shapes through the wide empty space when the
                // server only has a poster. Keep a sharp, uncropped copy in front.
                let span = (width * 0.66).min(height * 9.);
                panel = panel.child(
                    div()
                        .absolute()
                        .right_0()
                        .top_0()
                        .bottom_0()
                        .w(px(span))
                        .overflow_hidden()
                        .blur(px(6.))
                        .fade_sides(px(span * 0.50), px(span * 0.15))
                        .opacity(0.45 * alpha)
                        .child(img(image.clone()).size_full().object_fit(ObjectFit::Cover)),
                );
            }
            let area = if portrait {
                (height * src.width.0 as f32 / src.height.0 as f32).min(width * 0.42)
            } else if spot {
                width * 0.86
            } else {
                width * 0.67
            };
            let feather = if portrait { area * 0.13 } else { area * 0.54 };
            let image_layer = div()
                .absolute()
                .right(px(if portrait { width * 0.08 } else { 0. }))
                .top_0()
                .bottom_0()
                .w(px(area))
                .overflow_hidden()
                .fade_sides(px(feather), px(if portrait { feather } else { 0. }))
                .child(
                    img(image)
                        .size_full()
                        .when(!spot && !portrait, |d| d.rounded_r(px(11.)))
                        .object_fit(ObjectFit::Cover),
                )
                .opacity(alpha);
            panel = panel.child(image_layer);
        }
        panel = panel.child(spotlight_scrim());
        let name = &item.name;
        let title_width = (width * 0.44).clamp(240., 520.);
        let heading = if spot {
            let logo = self.title_logo(item, title_width, (height * 0.235).clamp(36., 118.));
            accessibility::heading(
                logo.unwrap_or_else(|| {
                    title(name.clone(), (height * 0.145).clamp(24., 56.)).truncate()
                }),
                name.clone().into(),
                2,
            )
        } else {
            section_heading(
                name.clone(),
                if short {
                    21.
                } else if feed && height >= 190. {
                    31.
                } else {
                    27.
                },
            )
            .line_height(px(if short {
                24.
            } else if feed && height >= 190. {
                37.
            } else {
                31.
            }))
            .when_else(
                feed && height >= 230.,
                |d| d.line_clamp(2).text_ellipsis(),
                |d| d.truncate(),
            )
        };
        let meta = div()
            .max_w_full()
            .flex()
            .items_center()
            .gap(px(9.))
            .child(
                metadata_label(metadata(item), 12., BODY)
                    .min_w_0()
                    .truncate(),
            )
            .children(self.downloaded_badge(item))
            .children(
                self.card_formats(item)
                    .and_then(|f| format_strip::strip(&f, true)),
            );
        let summary = item.overview.as_deref().unwrap_or("").trim();
        let info = div()
            .min_w_0()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(3.))
            .when(feed, |d| {
                d.child(self.eyebrow(picks.entries[picks.index].reason.clone()))
            })
            .child(heading)
            .child(meta)
            .when(!summary.is_empty() && !short, |d| {
                d.child(
                    label(summary.to_owned(), 13., META)
                        .line_height(px(17.))
                        .when_else(
                            (spot && height >= 290.) || (feed && height >= 210.),
                            |d| d.line_clamp(2).text_ellipsis(),
                            |d| d.truncate(),
                        ),
                )
            });
        let mut actions = div().flex().items_center().gap(px(8.));
        if (item.playable() || item.kind == "Series") && self.can_play_title(item) {
            let action = if item.position() > 0 {
                "Resume"
            } else {
                "Play"
            };
            let target = item.clone();
            let play = named_pill(
                "catalog-preview-play",
                action,
                Some(PLAY),
                PillStyle::Primary,
                format!("{action} {name}"),
            )
            .h(px(if short { 27. } else { 33. }))
            .on_click(cx.listener(move |s, _, w, cx| {
                s.play_item(target.clone(), w, cx);
            }));
            actions = actions.child(accessibility::focus(play, &self.preview_play_focus));
        }
        let target = item.clone();
        let details = named_pill(
            "catalog-preview-details",
            "Details",
            None,
            PillStyle::Glass,
            format!("Details for {name}"),
        )
        .h(px(if short { 27. } else { 33. }))
        .on_click(cx.listener(move |s, _, w, cx| {
            s.open_item(target.clone(), w, cx);
        }));
        actions = actions.child(accessibility::focus(details, &self.preview_details_focus));
        if item.playable() || item.kind == "Series" {
            actions = actions.child(self.organize_button(item, cx));
        }
        if feed && picks.entries.len() > 1 {
            let mut controls = div()
                .absolute()
                .right_3()
                .bottom_3()
                .flex()
                .items_center()
                .gap_1()
                .rounded_full()
                .bg(rgba(ART_CONTROL_BG))
                .px_1();
            for (title, icon, forward) in
                [("Previous pick", PREV, false), ("Next pick", NEXT, true)]
            {
                controls = controls.child(glyph_button(title, icon).size(px(30.)).on_click(
                    cx.listener(move |s, _, _, cx| {
                        s.state.wall.picks.advance(forward);
                        s.state.wall.needs_prefetch = true;
                        cx.notify();
                    }),
                ));
            }
            if scrolling::animations_enabled(cx) {
                controls = controls.child(
                    glyph_button(
                        if picks.paused {
                            "Start library slideshow"
                        } else {
                            "Pause library slideshow"
                        },
                        if picks.paused { PLAY } else { PAUSE },
                    )
                    .size(px(30.))
                    .on_click(cx.listener(|s, _, _, cx| {
                        let picks = &mut s.state.wall.picks;
                        picks.paused = !picks.paused;
                        picks.clock.reset();
                        cx.notify();
                    })),
                );
            }
            panel = panel.child(controls);
        }
        let inset = if spot {
            CONTENT_GUTTER
        } else if short {
            12.
        } else {
            18.
        };
        let copy = div()
            .absolute()
            .left(px(inset))
            .bottom(px(if short { 9. } else { 15. }))
            .w(px((width * 0.58).clamp(290., 740.).min(width - inset * 2.)))
            .flex()
            .flex_col()
            .items_start()
            .gap(px(if short { 5. } else { 8. }))
            .child(entering(info, &key, "spotlight-copy", 0., cx))
            .child(entering(actions, &key, "spotlight-actions", 0.14, cx));
        Some(div().relative().flex_none().child(panel.child(copy)))
    }
}

#[derive(Clone, Copy, Eq, PartialEq, Hash)]
pub(in crate::ui) enum CoverOrigin {
    Browse(usize),
    Discover(usize, usize),
}

#[derive(Clone, Default)]
pub(in crate::ui) struct CoverAnchors(Rc<RefCell<HashMap<CoverOrigin, Bounds<Pixels>>>>);

impl CoverAnchors {
    pub fn clear(&self) {
        self.0.borrow_mut().clear();
    }

    fn get(&self, origin: CoverOrigin) -> Option<Bounds<Pixels>> {
        self.0.borrow().get(&origin).copied()
    }

    pub fn measure(&self, origin: CoverOrigin, height: Pixels) -> AnyElement {
        let anchors = self.clone();
        canvas(
            move |bounds, w, _| {
                if bounds.intersects(&w.content_mask().bounds) {
                    anchors.0.borrow_mut().insert(origin, bounds);
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .left_0()
        .top(px(POSTER_HEADROOM))
        .w_full()
        .h(height)
        .into_any_element()
    }
}

pub(in crate::ui) struct CatalogCover {
    pub(in crate::ui) kind: ArtKind,
    pub(super) keep_poster: bool,
    origin: CoverOrigin,
    entrance: Option<CoverEntrance>,
}

#[derive(Clone, Copy)]
struct CoverEntrance {
    source: Bounds<Pixels>,
    offset: Point<Pixels>,
    started: Instant,
}

const COVER_SECONDS: f32 = 0.32;
const POSTER_OUT: f32 = 0.46;

pub(in crate::ui) struct CoverReturn {
    from: f32,
    started: Instant,
}

impl CoverReturn {
    fn progress(&self) -> f32 {
        (self.from - self.started.elapsed().as_secs_f32() / COVER_SECONDS).max(0.)
    }

    pub(in crate::ui) fn finished(&self) -> bool {
        self.progress() == 0.
    }
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

#[derive(Clone, Copy)]
pub(super) struct CoverFrame {
    source: Bounds<Pixels>,
    offset: Point<Pixels>,
    progress: f32,
}

impl CoverFrame {
    pub fn page_opacity(self) -> f32 {
        smooth((self.progress - 0.12) / 0.67)
    }

    fn poster(self) -> Option<(Bounds<Pixels>, f32)> {
        if self.progress >= POSTER_OUT {
            return None;
        }
        // Keep the cover the same shape as its card. Hand off to the actual
        // banner before the cover can grow over the rest of the page.
        let travel = smooth(self.progress / POSTER_OUT);
        let width = self.source.size.width * (1. + 0.28 * travel);
        let height = self.source.size.height * (1. + 0.28 * travel);
        let center = self.source.center() - self.offset * (2.2 * travel);
        let bounds = Bounds::new(
            center - point(width * 0.5, height * 0.5),
            size(width, height),
        );
        Some((bounds, 1. - travel))
    }
}

fn artwork_entry_offset(source: Bounds<Pixels>, viewport: Size<Pixels>) -> Point<Pixels> {
    const FRACTION: f32 = 0.014;
    let center = source.center();
    let x = ((center.x - viewport.width * 0.5) * FRACTION).clamp(px(-16.), px(16.));
    let y = ((center.y - viewport.height * 0.5) * FRACTION).clamp(px(-7.), px(7.));
    point(x, y)
}

impl Library {
    pub(in crate::ui) fn catalog_cover_for(
        &self,
        item: &Item,
        w: &Window,
        cx: &App,
    ) -> Option<CatalogCover> {
        let cinematic = matches!(item.kind.as_str(), "Movie" | "Series");
        let (origin, kind) = match &self.state.screen {
            Screen::Library(..) if cinematic || self.catalog_preview_visible() => (
                CoverOrigin::Browse(self.state.wall.index_of(&item.id)?),
                CatalogGrid::for_wall(
                    w,
                    &self.state.screen,
                    self.prefs.poster_size,
                    self.state.wall.gallery_width,
                )
                .poster,
            ),
            Screen::Discover if cinematic => {
                let row = self.state.shelf?;
                let index = self.state.selection;
                let shelf = self.shelves.get(row)?;
                let kind = shelf.kind.art(item)?.kind;
                (CoverOrigin::Discover(row, index), kind)
            }
            _ => return None,
        };
        let source = self.cover_item(&self.state, origin)?;
        if source.id != item.id || source.origin != item.origin {
            return None;
        }
        item.art(kind)?;
        let entrance = self
            .state
            .cover_anchors
            .get(origin)
            .filter(|_| {
                scrolling::animations_enabled(cx) && self.artwork.get(item.art(kind)).is_some()
            })
            .map(|from| CoverEntrance {
                source: from,
                offset: artwork_entry_offset(from, w.viewport_size()),
                started: Instant::now(),
            });
        if entrance.is_none() && !self.catalog_preview_visible() {
            return None;
        }
        Some(CatalogCover {
            kind,
            keep_poster: self.catalog_preview_visible(),
            origin,
            entrance,
        })
    }

    fn cover_item<'a>(&'a self, state: &'a ViewState, origin: CoverOrigin) -> Option<&'a Item> {
        match (origin, &state.screen) {
            (CoverOrigin::Browse(index), Screen::Library(..)) => state.wall.item(index),
            (CoverOrigin::Discover(row, index), Screen::Discover) => {
                self.shelves.get(row)?.items.get(index)
            }
            _ => None,
        }
    }

    pub(in crate::ui) fn prepare_cover_return(&self, w: &Window) -> Option<CoverReturn> {
        let Screen::Detail(item, _) = &self.state.screen else {
            return None;
        };
        let cover = self.state.catalog_cover.as_ref()?;
        let entrance = cover.entrance?;
        if self.state.scroll.offset().y < px(-24.)
            || !entrance
                .source
                .intersects(&Bounds::new(Point::default(), w.viewport_size()))
        {
            return None;
        }
        let previous = self.history.back.last()?;
        let card = self.cover_item(previous, cover.origin)?;
        if card.id != item.id
            || card.origin != item.origin
            || self.state.profile != previous.profile
        {
            return None;
        }
        self.artwork.get(item.art(cover.kind))?;
        Some(CoverReturn {
            from: self.cover_frame(w).map_or(1., |frame| frame.progress),
            started: Instant::now(),
        })
    }

    pub(super) fn cover_frame(&self, w: &Window) -> Option<CoverFrame> {
        if self.state.organizer.is_some() || self.adding_connection.is_some() {
            return None;
        }
        let entrance = self.state.catalog_cover.as_ref()?.entrance?;
        let progress = self.cover_return.as_ref().map_or_else(
            || entrance.started.elapsed().as_secs_f32() / COVER_SECONDS,
            CoverReturn::progress,
        );
        if progress >= 1. {
            return None;
        }
        w.request_animation_frame();
        Some(CoverFrame {
            source: entrance.source,
            offset: entrance.offset,
            progress,
        })
    }

    pub(super) fn cover_handoff(&self, frame: CoverFrame) -> Option<AnyElement> {
        let (bounds, opacity) = frame.poster()?;
        let Screen::Detail(item, _) = &self.state.screen else {
            return None;
        };
        let image = self
            .artwork
            .get(item.art(self.state.catalog_cover.as_ref()?.kind))?;
        Some(
            div()
                .absolute()
                .left(bounds.left())
                .top(bounds.top())
                .w(bounds.size.width)
                .h(bounds.size.height)
                .opacity(opacity)
                .overflow_hidden()
                .child(
                    img(image)
                        .size_full()
                        .rounded(px(8.))
                        .object_fit(ObjectFit::Cover),
                )
                .into_any_element(),
        )
    }

    pub(super) fn settle_cover_copy(&self, copy: Div, w: &Window) -> Div {
        copy.when_some(self.cover_frame(w), |copy, frame| {
            let t = smooth((frame.progress - POSTER_OUT) / (1. - POSTER_OUT));
            copy.opacity(0.76 + 0.24 * t)
                .layer_translate(point(px(0.), px(6. * (1. - t))))
        })
    }

    pub(super) fn settle_cover_artwork(&self, art: Div, w: &Window) -> Div {
        div()
            .absolute()
            .inset_0()
            .overflow_hidden()
            .child(art.when_some(self.cover_frame(w), |art, frame| {
                let remaining = 1. - smooth(frame.progress);
                art.layer_translate(frame.offset * (1.8 * remaining))
                    .layer_scale(1. + 0.09 * remaining)
            }))
    }

    pub(super) fn detail_catalog_poster(&self, item: &Item, width: f32) -> Option<Div> {
        let cover = self.state.catalog_cover.as_ref()?;
        let image = self.artwork.get(item.art(cover.kind))?;
        Some(
            div()
                .relative()
                .flex_none()
                .w(px(width))
                .h(catalog_poster::image_height(item, width))
                .child(
                    img(image)
                        .size_full()
                        .rounded_lg()
                        .object_fit(ObjectFit::Cover),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Bounds, CoverFrame, POSTER_OUT, artwork_entry_offset, point, px, size};

    #[test]
    fn fullscreen_shelf_distance_does_not_turn_into_banner_travel() {
        let viewport = size(px(3072.), px(1680.));
        let left = Bounds::new(point(px(24.), px(992.)), size(px(144.), px(216.)));
        let right = Bounds::new(point(px(2875.), px(1320.)), left.size);
        let left = artwork_entry_offset(left, viewport);
        let right = artwork_entry_offset(right, viewport);
        assert_eq!(left.x, px(-16.));
        assert_eq!(right.x, px(16.));
        assert!(left.y > px(0.) && left.y <= px(7.));
        assert_eq!(right.y, px(7.));
    }

    #[test]
    fn poster_matches_its_card_and_fades_before_the_full_page_is_visible() {
        let source = Bounds::new(point(px(24.), px(992.)), size(px(144.), px(216.)));
        let mut frame = CoverFrame {
            source,
            offset: point(px(-16.), px(6.)),
            progress: 0.,
        };
        assert_eq!(frame.poster(), Some((source, 1.)));
        assert_eq!(frame.page_opacity(), 0.);
        frame.progress = POSTER_OUT * 0.8;
        let (bounds, opacity) = frame.poster().unwrap();
        assert!(bounds.size.width <= source.size.width * 1.28);
        assert!(bounds.size.height <= source.size.height * 1.28);
        assert!(opacity < 0.15);
        frame.progress = POSTER_OUT;
        assert!(frame.poster().is_none() && frame.page_opacity() < 1.);
        frame.progress = 1.;
        assert_eq!(frame.page_opacity(), 1.);
    }
}
