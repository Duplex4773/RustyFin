use super::*;

pub(super) fn image_height(item: &Item, width: f32) -> Pixels {
    let square = matches!(item.kind.as_str(), "MusicAlbum" | "MusicArtist" | "Audio");
    px((width * if square { 1. } else { 1.5 }).round())
}

// The catalogue has fixed card dimensions. Paint static artwork and text in
// one element. Interactive format strips stay separate from this paint pass.
fn line(
    text: &str,
    size: f32,
    weight: FontWeight,
    color: u32,
    max_width: Option<Pixels>,
    w: &Window,
    cx: &App,
) -> ShapedLine {
    let text: SharedString = if text.contains(['\r', '\n']) {
        text.lines().collect::<Vec<_>>().join(" ").into()
    } else {
        text.to_owned().into()
    };
    let mut run = w.text_style().to_run(text.len());
    if max_width.is_none() {
        run.font.features = tabular_font().features;
    }
    run.font.weight = weight;
    run.color = rgb(color).into();
    let size = px(size);
    let shaped = w
        .text_system()
        .shape_line(text.clone(), size, std::slice::from_ref(&run), None);
    if let Some(width) = max_width.filter(|&width| shaped.width > width) {
        let mut wrapper = cx.text_system().line_wrapper(run.font.clone(), size);
        let runs = [run];
        let (truncated, runs) = wrapper.truncate_line(text, width, "…", &runs, TruncateFrom::End);
        return w.text_system().shape_line(truncated, size, &runs, None);
    }
    shaped
}

#[derive(PartialEq)]
struct PosterTextKey {
    title: String,
    subtitle: String,
    watched: bool,
    ratings: PosterRatings,
    width: Pixels,
    font: Font,
    scale: f32,
}

struct PosterText {
    key: PosterTextKey,
    title: ShapedLine,
    subtitle: ShapedLine,
    scores: [Option<ShapedLine>; 2],
}

impl PosterText {
    fn new(key: PosterTextKey, w: &Window, cx: &App) -> Self {
        let width = Some(key.width);
        let title = line(
            &key.title,
            CARD_TITLE_SIZE,
            FontWeight::SEMIBOLD,
            TEXT,
            width,
            w,
            cx,
        );
        let scores = [
            key.ratings.community.map(|v| {
                line(
                    &format!("★ {v:.1}"),
                    11.,
                    FontWeight::SEMIBOLD,
                    0xffd35a,
                    None,
                    w,
                    cx,
                )
            }),
            key.ratings.critic.map(|v| {
                line(
                    &format!("{v:.0}%"),
                    11.,
                    FontWeight::SEMIBOLD,
                    TEXT,
                    None,
                    w,
                    cx,
                )
            }),
        ];
        let score_width = scores
            .iter()
            .enumerate()
            .filter_map(|(i, s)| {
                s.as_ref()
                    .map(|s| s.width + px(if i == 1 { 22. } else { 6. }))
            })
            .sum::<Pixels>();
        let subtitle = line(
            &key.subtitle,
            CARD_META_SIZE,
            FontWeight::NORMAL,
            META,
            Some((key.width - score_width).max(px(0.))),
            w,
            cx,
        );
        Self {
            scores,
            key,
            title,
            subtitle,
        }
    }

    // Static scores take the same two slots as the interactive badges on hover.
    fn paint_scores(&self, picture: Bounds<Pixels>, w: &mut Window, cx: &mut App) {
        let y = picture.bottom() + px(CARD_CAPTION_GAP + CARD_TITLE_LINE);
        let mut edge = picture.right();
        for (i, score) in self.scores.iter().enumerate() {
            let Some(score) = score else {
                continue;
            };
            let icon_space = if i == 1 { px(16.) } else { px(0.) };
            let x = edge - score.width - icon_space;
            if i == 1 {
                let _ = w.paint_svg(
                    Bounds::new(point(x, y + px(4.)), size(px(12.), px(12.))),
                    "icons/tomato.svg".into(),
                    None,
                    TransformationMatrix::unit(),
                    rgb(0xff6a57).into(),
                    cx,
                );
            }
            let _ = score.paint(
                point(x + icon_space, y),
                px(20.),
                TextAlign::Left,
                None,
                w,
                cx,
            );
            edge = x - px(6.);
        }
    }

    fn paint(&self, slot: Bounds<Pixels>, w: &mut Window, cx: &mut App) {
        let caption = Bounds::new(
            point(slot.left(), slot.bottom() + px(CARD_CAPTION_GAP)),
            size(slot.size.width, px(CARD_TITLE_LINE + CARD_META_LINE)),
        );
        if caption.intersects(&w.content_mask().bounds) {
            w.with_content_mask(Some(ContentMask { bounds: caption }), |w| {
                let _ = self.title.paint(
                    caption.origin,
                    px(CARD_TITLE_LINE),
                    TextAlign::Left,
                    None,
                    w,
                    cx,
                );
                let _ = self.subtitle.paint(
                    caption.origin + point(px(0.), px(CARD_TITLE_LINE)),
                    px(CARD_META_LINE),
                    TextAlign::Left,
                    None,
                    w,
                    cx,
                );
            });
        }
    }
}

pub(super) fn paint_progress(picture: Bounds<Pixels>, progress: f32, accent: Rgba, w: &mut Window) {
    let height = px(CARD_PROGRESS_HEIGHT);
    let track = Bounds::new(
        point(
            picture.left() + px(CARD_INSET),
            picture.bottom() - px(CARD_PROGRESS_BOTTOM) - height,
        ),
        size(picture.size.width - px(2. * CARD_INSET), height),
    );
    let round = height * 0.5;
    w.paint_quad(fill(track, rgba(0x000000aa)).corner_radii(round));
    let length = track.size.width * progress.clamp(0., 1.);
    if length <= px(0.) {
        return;
    }
    let light = accent.blend(rgba(0xffffffaa));
    let edge = (1. - 12. / f32::from(length)).max(0.);
    w.paint_quad(
        fill(
            Bounds::new(track.origin, size(length, height)),
            linear_gradient(
                90.,
                linear_color_stop(accent, edge),
                linear_color_stop(light, 1.),
            ),
        )
        .corner_radii(round.min(length * 0.5)),
    );
}

// Keep a stable palette per title. Only use this after a miss, never in
// place of a loading preview, saved cover or spoiler mask.
fn poster_palette(title: &str) -> (u32, u32) {
    let colours = [
        (0x25445c, 0x185153),
        (0x573529, 0x814327),
        (0x383359, 0x564061),
        (0x25463b, 0x21505a),
        (0x4e273b, 0x733b44),
    ];
    let seed = title
        .bytes()
        .fold(0u32, |v, b| v.wrapping_mul(31).wrapping_add(b as u32));
    colours[seed as usize % colours.len()]
}

pub(super) fn title_cover(item: &Item, width: f32, height: f32) -> Div {
    let (top, bottom) = poster_palette(&item.name);
    let size = (width * 0.128).clamp(13., 30.).min(height * 0.145);
    let lines = if height > width { 4 } else { 2 };
    div()
        .w_full()
        .h(px(height))
        .overflow_hidden()
        .rounded(px(8.))
        .bg(linear_gradient(
            145.,
            linear_color_stop(rgb(top), 0.),
            linear_color_stop(rgb(0x091019), 1.),
        ))
        .relative()
        .child(coat(155., bottom << 8, bottom << 8 | 0xe8, 0.43, 1.).rounded(px(8.)))
        .child(
            div()
                .relative()
                .size_full()
                .flex()
                .flex_col()
                .justify_center()
                .items_center()
                .px(px(width * 0.08))
                .gap_2()
                .child(
                    title(item.name.clone(), size)
                        .text_center()
                        .max_w_full()
                        .line_height(px(size * 1.2))
                        .line_clamp(lines)
                        .text_ellipsis(),
                )
                .when_some(
                    item.production_year.filter(|_| height >= 135.),
                    |d, year| {
                        d.child(div().w(px(width * 0.18)).h(px(1.)).bg(rgba(0xffffff88)))
                            .child(metadata_label(year.to_string(), 12., BODY))
                    },
                ),
        )
}

impl Library {
    pub(super) fn catalog_face(
        &self,
        item: &Item,
        width: f32,
        poster: ArtKind,
        selected: bool,
        on_play: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Div {
        let height = image_height(item, width);
        let accent = self.cinema_accent();
        let key = item.art(poster);
        let preview = self.artwork.preview(key.as_ref());
        let highlight = preview.map_or(accent, |p| p.tint);
        let absent = key.as_ref().is_none_or(|k| self.artwork.failed(k));
        let art = self.artwork.get(key);
        let ready = art.is_some();
        let saved_art = (art.is_none() && self.owns_download_scope(item))
            .then(|| self.downloads.cover(item).map(std::path::Path::to_path_buf))
            .flatten();
        let has_saved_art = saved_art.is_some();
        let name = item.name.clone();
        let downloaded = matches!(self.state.screen, Screen::Downloads);
        let subtitle = if downloaded && item.kind == "Series" {
            let count = self.downloads_for(item);
            format!(
                "{count} {}",
                if count == 1 { "episode" } else { "episodes" }
            )
        } else if item.kind == "Episode" {
            item.caption()
        } else {
            item.production_year
                .map(|y| y.to_string())
                .unwrap_or_default()
        };
        let watched = item.user_data.as_ref().and_then(|u| u.played) == Some(true);
        let progress = item
            .run_time_ticks
            .filter(|&n| n > 0)
            .map_or(0., |n| (item.position() as f32 / n as f32).clamp(0., 1.));
        let missing = art.is_none() && !has_saved_art;
        let ratings = if self.prefs.appearance.show_rating_badges {
            PosterRatings::from(item)
        } else {
            PosterRatings {
                critic: None,
                community: None,
            }
        };
        let score_bottom = if progress > 0. {
            CARD_PROGRESS_BOTTOM + CARD_PROGRESS_HEIGHT + CARD_INSET
        } else {
            CARD_INSET
        };
        let available = self.can_play_title(item);
        let playable = item.playable() && available;
        let resume = item.position() > 0;
        let mut overlay = div().absolute().top_0().left_0();
        let fallback =
            (missing && absent && preview.is_none() && item.kind != "Episode").then(|| {
                title_cover(item, width, height.into())
                    .absolute()
                    .top_0()
                    .left_0()
            });
        let has_fallback = fallback.is_some();
        if watched {
            overlay = overlay.child(
                div()
                    .absolute()
                    .when_else(
                        width < 168. && self.prefs.appearance.show_technical_badges && available,
                        |tick| tick.bottom(px(score_bottom)),
                        |tick| tick.top(px(CARD_INSET)),
                    )
                    .right(px(CARD_INSET))
                    .rounded_full()
                    .size(px(20.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(rgb(TEXT))
                    .text_color(rgb(BG))
                    .child(icon("\u{e73e}", 11.)),
            );
        }
        let badge = self.card_availability_badge(item);
        let has_availability = badge.is_some();
        overlay = overlay.children(badge.map(|badge| {
            let badge = badge
                .absolute()
                .right(px(CARD_INSET))
                .max_w(px(width - 2. * CARD_INSET));
            if available {
                badge.top(px(CARD_INSET + 25.))
            } else {
                badge.bottom(px(score_bottom))
            }
        }));
        div()
            .relative()
            .when(!available, |card| card.opacity(0.55))
            .w_full()
            .h(height + px(CARD_CAPTION_HEIGHT))
            .child(MotionFace {
                active: selected,
                pointer: true,
                focus: None,
                duration: (0.16, 0.12),
                draw: Box::new(move |t, animate| {
                    let mut overlay = if t > 0. {
                        overlay.children(poster_scores(ratings, height))
                    } else {
                        overlay
                    };
                    if t > 0. && playable {
                        overlay = overlay.child(
                            face_motion::action_reveal(t)
                                .absolute()
                                .left(px(CARD_INSET))
                                .bottom(px(score_bottom))
                                .child(quick_play_button(&name, resume, on_play)),
                        );
                    }
                    let paint = canvas(
                        |_, _, _| (),
                        move |bounds, _, w, cx| {
                            let slot = Bounds::new(bounds.origin, size(bounds.size.width, height));
                            let picture = slot;
                            if picture.intersects(&w.content_mask().bounds) {
                                w.with_content_mask(Some(ContentMask { bounds: picture }), |w| {
                                    if let Some(image) = art {
                                        // Keep embedded titles intact on unusually wide or tall posters.
                                        let source = image.size(0);
                                        let relative_aspect = (source.width.0 as f32
                                            / source.height.0.max(1) as f32)
                                            / (picture.size.width / picture.size.height);
                                        let fit = if !(0.87..=1.15).contains(&relative_aspect) {
                                            w.paint_quad(
                                                fill(picture, rgb(SURFACE)).corner_radii(px(8.)),
                                            );
                                            ObjectFit::Contain.get_bounds(picture, source)
                                        } else {
                                            ObjectFit::Cover.get_bounds(
                                                if animate {
                                                    picture.dilate(px(1.5 * t))
                                                } else {
                                                    picture
                                                },
                                                source,
                                            )
                                        };
                                        let _ = w.paint_image(
                                            picture,
                                            fit,
                                            px(8.).into(),
                                            image,
                                            0,
                                            false,
                                        );
                                    } else if !has_saved_art && !has_fallback {
                                        w.paint_quad(
                                            fill(picture, rgb(SURFACE)).corner_radii(px(8.)),
                                        );
                                    }
                                    if let Some(preview) = preview.filter(|_| !has_saved_art) {
                                        preview.paint(picture, ready, w, cx);
                                    }
                                    w.paint_quad(
                                        fill(picture, poster_scrim()).corner_radii(px(8.)),
                                    );
                                    if progress > 0. {
                                        paint_progress(picture, progress, accent, w);
                                    }
                                });
                            }
                            let key = PosterTextKey {
                                title: name,
                                subtitle,
                                watched,
                                ratings,
                                width: slot.size.width,
                                font: w.text_style().font(),
                                scale: w.scale_factor(),
                            };
                            // GPUI retains this state only while the card participates in a frame.
                            w.with_global_id("catalog-text".into(), |id, w| {
                                w.with_element_state(id, |previous: Option<PosterText>, w| {
                                    let text = previous
                                        .filter(|p| p.key == key)
                                        .unwrap_or_else(|| PosterText::new(key, w, cx));
                                    if picture.intersects(&w.content_mask().bounds) {
                                        let edge = if selected {
                                            rgb(FOCUS)
                                        } else {
                                            Rgba {
                                                a: 0.10 + 0.58 * t,
                                                ..highlight
                                            }
                                        };
                                        w.paint_quad(quad(
                                            picture,
                                            px(8.),
                                            rgba(0),
                                            px(if selected { 2. } else { 1. }),
                                            edge,
                                            BorderStyle::Solid,
                                        ));
                                    }
                                    if t == 0. && bounds.intersects(&w.content_mask().bounds) {
                                        text.paint_scores(picture, w, cx);
                                    }
                                    text.paint(slot, w, cx);
                                    ((), text)
                                })
                            });
                        },
                    )
                    .absolute()
                    .inset_0()
                    .size_full();
                    div()
                        .relative()
                        .size_full()
                        .when(animate, |d| d.top(px(-2. * t)))
                        .when_some(saved_art, |d, cover| {
                            d.child(
                                img(cover)
                                    .absolute()
                                    .top_0()
                                    .left_0()
                                    .w_full()
                                    .h(height)
                                    .rounded(px(8.))
                                    .object_fit(ObjectFit::Cover),
                            )
                        })
                        .children(fallback)
                        .child(paint)
                        .when(t > 0., |d| {
                            d.child(face_motion::rim(t, selected, highlight).h(height).shadow(
                                vec![illumination(
                                    if selected { rgb(FOCUS) } else { highlight },
                                    t,
                                )],
                            ))
                        })
                        .when(missing || watched || has_availability || t > 0., |d| {
                            d.child(overlay.w_full().h(height))
                        })
                }),
            })
    }
}
