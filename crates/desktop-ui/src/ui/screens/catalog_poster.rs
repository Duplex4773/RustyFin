use super::*;
use crate::jellyfin::formats::Formats;

pub(super) fn image_height(item: &Item, width: f32) -> Pixels {
    let square = matches!(item.kind.as_str(), "MusicAlbum" | "MusicArtist" | "Audio");
    px((width * if square { 1. } else { 1.5 }).round())
}

// The catalogue has fixed card dimensions. Paint static artwork and text in
// one element so scrolling doesn't lay out every glyph label and separator.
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
    formats: Option<Formats>,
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
    labels: Vec<ShapedLine>,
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
        let compact = key.width < px(155.);
        let labels = key
            .formats
            .iter()
            .flat_map(Formats::labels)
            .enumerate()
            .map(|(i, value)| {
                line(
                    value,
                    if compact { 10. } else { 11. },
                    if i == 0 {
                        FontWeight::BOLD
                    } else {
                        FontWeight::SEMIBOLD
                    },
                    0xf6f7f6,
                    None,
                    w,
                    cx,
                )
            })
            .collect();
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
            labels,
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

    fn paint(&self, picture: Bounds<Pixels>, slot: Bounds<Pixels>, w: &mut Window, cx: &mut App) {
        if !self.labels.is_empty() && picture.intersects(&w.content_mask().bounds) {
            w.with_content_mask(Some(ContentMask { bounds: picture }), |w| {
                paint_format_strip(&self.labels, picture, w, cx);
            });
        }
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

fn paint_format_strip(
    labels: &[ShapedLine],
    picture: Bounds<Pixels>,
    w: &mut Window,
    cx: &mut App,
) {
    let compact = picture.size.width < px(155.);
    let inset = px(CARD_INSET);
    let pad = px(if compact { 3. } else { 4. });
    let origin = picture.origin + point(inset, inset);
    let width = labels
        .iter()
        .fold(px(4.), |sum, l| sum + l.width + pad * 2.)
        + px(labels.len().saturating_sub(1) as f32);
    w.paint_quad(
        fill(Bounds::new(origin, size(width, px(19.))), rgba(0x0b0e10e8)).corner_radii(px(4.)),
    );
    let mut x = origin.x + px(2.);
    for (i, label) in labels.iter().enumerate() {
        if i != 0 {
            w.paint_quad(fill(
                Bounds::new(point(x, origin.y + px(5.)), size(px(1.), px(9.))),
                rgba(0xffffff47),
            ));
            x += px(1.);
        }
        let _ = label.paint(
            point(x + pad, origin.y + px(3.)),
            px(13.),
            TextAlign::Left,
            None,
            w,
            cx,
        );
        x += label.width + pad * 2.;
    }
}

fn paint_progress(picture: Bounds<Pixels>, progress: f32, accent: Rgba, w: &mut Window) {
    let height = px(CARD_PROGRESS_HEIGHT);
    let track = Bounds::new(
        point(
            picture.left() + px(CARD_INSET),
            picture.bottom() - px(CARD_PROGRESS_BOTTOM) - height,
        ),
        size(picture.size.width - px(2. * CARD_INSET), height),
    );
    w.paint_quad(fill(track, rgba(0x000000aa)).corner_radii(px(1.5)));
    w.paint_quad(
        fill(
            Bounds::new(
                track.origin,
                size(track.size.width * progress, track.size.height),
            ),
            accent,
        )
        .corner_radii(px(1.5)),
    );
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
        let art = self.artwork.get(item.art(poster));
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
        let formats = self.card_formats(item).filter(|f| !f.mixed());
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
        if missing {
            overlay = overlay
                .flex()
                .items_center()
                .justify_center()
                .child(icon(VIDEO, 23.).text_color(rgb(MUTED)));
        }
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
        let breakdown_open = self
            .formats
            .expanded
            .as_ref()
            .is_some_and(|(_, id)| id == &item.id);
        overlay = overlay.children(badge.map(|badge| {
            let badge = badge
                .absolute()
                .right(px(CARD_INSET))
                .max_w(px(width - 2. * CARD_INSET));
            if available {
                // Clear the title and all three detail rows of the expanded format strip.
                badge.top(px(CARD_INSET + if breakdown_open { 80. } else { 25. }))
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
                                        let fit =
                                            ObjectFit::Cover.get_bounds(picture, image.size(0));
                                        let _ = w.paint_image(
                                            picture,
                                            fit,
                                            px(8.).into(),
                                            image,
                                            0,
                                            false,
                                        );
                                    } else if !has_saved_art {
                                        w.paint_quad(
                                            fill(picture, rgb(SURFACE)).corner_radii(px(8.)),
                                        );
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
                                formats,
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
                                                ..rgb(0xffffff)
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
                                    text.paint(picture, slot, w, cx);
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
                        .child(paint)
                        .when(missing || watched || has_availability || t > 0., |d| {
                            d.child(overlay.w_full().h(height))
                        })
                }),
            })
    }
}
