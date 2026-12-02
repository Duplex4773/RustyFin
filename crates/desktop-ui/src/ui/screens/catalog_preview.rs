use super::*;
use crate::jellyfin::Art;
use std::{cell::Cell, rc::Rc};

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

fn metadata(item: &Item) -> String {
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
            && !self.filters_open
            && self.state.wall.pages.total.unwrap_or(0) > 0
    }

    pub(super) fn catalog_preview_panel(&self, w: &Window, cx: &mut Context<Self>) -> Option<Div> {
        if !self.catalog_preview_visible() {
            return None;
        }
        let screen = &self.state.screen;
        let spot = screen.spotlight();
        let viewport_height = f32::from(w.viewport_size().height);
        let short = viewport_height < 600.;
        let height = if spot {
            (viewport_height * 0.37).clamp(if short { 184. } else { 246. }, 610.)
        } else if short {
            115.
        } else {
            (viewport_height * 0.19).clamp(147., 184.)
        };
        let width =
            f32::from(w.viewport_size().width) - if spot { 0. } else { 2. * CONTENT_GUTTER };
        let mut panel = div()
            .id("catalog-spotlight-surface")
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
        let Some(item) = self.state.wall.item(self.state.selection) else {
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
                .child(img(image).size_full().object_fit(ObjectFit::Cover))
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
            section_heading(name.clone(), if short { 21. } else { 27. })
                .line_height(px(if short { 24. } else { 31. }))
                .truncate()
        };
        let meta = div()
            .max_w_full()
            .flex()
            .items_center()
            .gap(px(9.))
            .child(label(metadata(item), 12., BODY).min_w_0().truncate())
            .children(
                self.formats
                    .for_item(item)
                    .and_then(|f| format_strip::strip(&f, true)),
            );
        let summary = item.overview.as_deref().unwrap_or("").trim();
        let info = div()
            .min_w_0()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(3.))
            .child(heading)
            .child(meta)
            .when(!summary.is_empty() && !short, |d| {
                d.child(
                    label(summary.to_owned(), 13., META)
                        .line_height(px(17.))
                        .line_clamp(if spot && height >= 290. { 2 } else { 1 }),
                )
            });
        let mut actions = div().flex().items_center().gap(px(8.));
        if item.playable() || item.kind == "Series" {
            let action = if item.position() > 0 {
                "Resume"
            } else {
                "Play"
            };
            let play = named_pill(
                "catalog-preview-play",
                action,
                Some(PLAY),
                PillStyle::Primary,
                format!("{action} {name}"),
            )
            .h(px(if short { 27. } else { 33. }))
            .on_click(cx.listener(|s, _, w, cx| {
                if let Some(item) = s.state.wall.item(s.state.selection).cloned() {
                    s.play_item(item, w, cx);
                }
            }));
            actions = actions.child(accessibility::focus(play, &self.preview_play_focus));
        }
        let details = named_pill(
            "catalog-preview-details",
            "Details",
            None,
            PillStyle::Glass,
            format!("Details for {name}"),
        )
        .h(px(if short { 27. } else { 33. }))
        .on_click(cx.listener(|s, _, w, cx| {
            if let Some(item) = s.state.wall.item(s.state.selection).cloned() {
                s.open_item(item, w, cx);
            }
        }));
        actions = actions.child(accessibility::focus(details, &self.preview_details_focus));
        if item.playable() || item.kind == "Series" {
            actions = actions.child(self.organize_button(item, cx));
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

// Both ends use GPUI's measured bounds in window coordinates, including the
// current scroll offset and poster lift. Keep only geometry in navigation history.
pub(in crate::ui) struct CatalogCover {
    pub(in crate::ui) kind: ArtKind,
    flight: Option<(Instant, Bounds<Pixels>)>,
    destination: Rc<Cell<Option<Bounds<Pixels>>>>,
}

impl CatalogCover {
    fn frame(&self) -> Option<(Bounds<Pixels>, f32)> {
        let (start, bounds) = self.flight?;
        let t = start.elapsed().as_secs_f32() / 0.24;
        (t < 1.).then(|| (bounds, 1. - (1. - t).powi(3)))
    }
}

impl Library {
    pub(in crate::ui) fn catalog_cover_for(
        &self,
        item: &Item,
        w: &Window,
        cx: &App,
    ) -> Option<CatalogCover> {
        if !self.catalog_preview_visible() {
            return None;
        }
        let kind = CatalogGrid::for_wall(w, &self.state.screen, self.prefs.poster_size).poster;
        item.art(kind)?;
        let wall = &self.state.wall;
        let flight = wall
            .selected_bounds
            .get()
            .filter(|(i, _)| {
                wall.visible.contains(i)
                    && wall
                        .item(*i)
                        .is_some_and(|s| s.id == item.id && s.origin == item.origin)
            })
            .filter(|_| {
                scrolling::animations_enabled(cx) && self.artwork.get(item.art(kind)).is_some()
            })
            .map(|(_, bounds)| (Instant::now(), bounds));
        Some(CatalogCover {
            kind,
            flight,
            destination: Default::default(),
        })
    }

    pub(super) fn detail_catalog_poster(&self, item: &Item, width: f32) -> Option<Div> {
        let cover = self.state.catalog_cover.as_ref()?;
        let image = self.artwork.get(item.art(cover.kind))?;
        let destination = cover.destination.clone();
        Some(
            div()
                .relative()
                .flex_none()
                .w(px(width))
                .h(catalog_poster::image_height(item, width))
                .when(cover.frame().is_none(), |d| {
                    d.child(
                        img(image)
                            .size_full()
                            .rounded_lg()
                            .object_fit(ObjectFit::Cover),
                    )
                })
                .child(
                    canvas(
                        move |bounds, _, _| destination.set(Some(bounds)),
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .inset_0()
                    .size_full(),
                ),
        )
    }

    pub(super) fn catalog_cover_overlay(&self, w: &Window) -> Option<impl IntoElement> {
        let Screen::Detail(item, _) = &self.state.screen else {
            return None;
        };
        let cover = self.state.catalog_cover.as_ref()?;
        let (from, t) = cover.frame()?;
        let dest = cover.destination.clone();
        let image = self.artwork.get(item.art(cover.kind))?;
        w.request_animation_frame();
        Some(
            canvas(
                |_, _, _| (),
                move |_, _, w, _| {
                    if let Some(to) = dest.get() {
                        let bounds = Bounds::new(
                            from.origin + (to.origin - from.origin) * t,
                            size(
                                from.size.width + (to.size.width - from.size.width) * t,
                                from.size.height + (to.size.height - from.size.height) * t,
                            ),
                        );
                        w.with_content_mask(Some(ContentMask { bounds }), |w| {
                            let fit = ObjectFit::Cover.get_bounds(bounds, image.size(0));
                            let _ = w.paint_image(bounds, fit, px(8.).into(), image, 0, false);
                        });
                    }
                },
            )
            .absolute()
            .inset_0()
            .size_full(),
        )
    }
}
