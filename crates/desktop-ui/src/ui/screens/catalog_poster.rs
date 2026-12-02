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
        let title = line(&key.title, 13., FontWeight::SEMIBOLD, TEXT, width, w, cx);
        let subtitle = line(&key.subtitle, 11., FontWeight::NORMAL, META, width, w, cx);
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
        Self {
            scores,
            key,
            title,
            subtitle,
            labels,
        }
    }

    // Static scores take the same two slots as the interactive badges on hover.
    fn paint_scores(&self, picture: Bounds<Pixels>, bottom: f32, w: &mut Window, cx: &mut App) {
        let mut y = picture.bottom() - px(bottom + 20.);
        for (i, score) in self.scores.iter().enumerate() {
            let Some(score) = score else {
                continue;
            };
            let icon_space = if i == 1 { px(16.) } else { px(0.) };
            let width = score.width + icon_space + px(10.);
            let x = picture.right() - px(5.) - width;
            w.paint_quad(
                fill(
                    Bounds::new(point(x, y), size(width, px(20.))),
                    rgba(0x080a0de6),
                )
                .corner_radii(px(4.)),
            );
            if i == 1 {
                let _ = w.paint_svg(
                    Bounds::new(point(x + px(5.), y + px(4.)), size(px(12.), px(12.))),
                    "icons/tomato.svg".into(),
                    None,
                    TransformationMatrix::unit(),
                    rgb(0xff6a57).into(),
                    cx,
                );
            }
            let _ = score.paint(
                point(x + px(5.) + icon_space, y),
                px(20.),
                TextAlign::Left,
                None,
                w,
                cx,
            );
            y -= px(22.);
        }
    }

    fn paint(&self, picture: Bounds<Pixels>, slot: Bounds<Pixels>, w: &mut Window, cx: &mut App) {
        if !self.labels.is_empty() && picture.intersects(&w.content_mask().bounds) {
            w.with_content_mask(Some(ContentMask { bounds: picture }), |w| {
                paint_format_strip(&self.labels, picture, w, cx);
            });
        }
        let caption = Bounds::new(
            point(slot.left(), slot.bottom() + px(4.)),
            size(slot.size.width, px(27.)),
        );
        if caption.intersects(&w.content_mask().bounds) {
            w.with_content_mask(Some(ContentMask { bounds: caption }), |w| {
                let _ = self
                    .title
                    .paint(caption.origin, px(15.), TextAlign::Left, None, w, cx);
                let _ = self.subtitle.paint(
                    caption.origin + point(px(0.), px(15.)),
                    px(12.),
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
    let inset = px(if compact { 4. } else { 7. });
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

fn paint_progress(picture: Bounds<Pixels>, progress: f32, focus: f32, w: &mut Window) {
    let height = px(2. + 2. * focus);
    let track = Bounds::new(
        point(picture.left() + px(6.), picture.bottom() - px(4.) - height),
        size(picture.size.width - px(12.), height),
    );
    w.paint_quad(fill(track, rgba(0x000000aa)).corner_radii(px(1.5)));
    w.paint_quad(
        fill(
            Bounds::new(
                track.origin,
                size(track.size.width * progress, track.size.height),
            ),
            rgb(TEXT),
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
        let art = self.artwork.get(item.art(poster));
        let name = item.name.clone();
        let subtitle = if item.kind == "Episode" {
            item.caption()
        } else {
            item.production_year
                .map(|y| y.to_string())
                .unwrap_or_default()
        };
        let formats = self
            .prefs
            .appearance
            .show_technical_badges
            .then(|| self.formats.for_item(item).filter(|f| !f.mixed()))
            .flatten();
        let watched = item.user_data.as_ref().and_then(|u| u.played) == Some(true);
        let progress = item
            .run_time_ticks
            .filter(|&n| n > 0)
            .map_or(0., |n| (item.position() as f32 / n as f32).clamp(0., 1.));
        let missing = art.is_none();
        let ratings = if self.prefs.appearance.show_rating_badges {
            PosterRatings::from(item)
        } else {
            PosterRatings {
                critic: None,
                community: None,
            }
        };
        let score_bottom = if progress > 0. { 11. } else { 5. };
        let playable = item.playable();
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
                    .top(px(3.))
                    .right(px(3.))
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
        div()
            .relative()
            .w_full()
            .h(height + px(31.))
            .child(MotionFace {
                active: selected,
                pointer: true,
                focus: None,
                duration: (0.205, 0.175),
                draw: Box::new(move |t, animate| {
                    let mut overlay = if t > 0. {
                        overlay.children(poster_scores(ratings, score_bottom))
                    } else {
                        overlay
                    };
                    if t > 0. && playable {
                        overlay = overlay.child(
                            face_motion::action_reveal(t)
                                .absolute()
                                .left(px(6.))
                                .bottom(px(score_bottom + 2.))
                                .child(quick_play_button(&name, resume, on_play)),
                        );
                    }
                    let paint = canvas(
                        |_, _, _| (),
                        move |bounds, _, w, cx| {
                            let slot = Bounds::new(bounds.origin, size(bounds.size.width, height));
                            let picture = raised_bounds(slot, t, animate);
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
                                    } else {
                                        w.paint_quad(
                                            fill(picture, rgb(SURFACE)).corner_radii(px(8.)),
                                        );
                                    }
                                    w.paint_quad(
                                        fill(picture, poster_scrim()).corner_radii(px(8.)),
                                    );
                                    if progress > 0. {
                                        paint_progress(picture, progress, t, w);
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
                                        if selected {
                                            w.paint_quad(quad(
                                                picture.inset(px(2.)),
                                                px(6.),
                                                rgba(0),
                                                px(1.),
                                                rgba(0x090a0fda),
                                                BorderStyle::Solid,
                                            ));
                                        }
                                        if t == 0. {
                                            text.paint_scores(picture, score_bottom, w, cx);
                                        }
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
                    let slot = Bounds::new(Point::default(), size(px(width), height));
                    let art = raised_bounds(slot, t, animate);
                    div()
                        .relative()
                        .size_full()
                        .when(t > 0., |d| {
                            d.child(raised_art(div().rounded(px(8.)), art, t))
                        })
                        .child(paint)
                        .when(missing || watched || t > 0., |d| {
                            d.child(
                                overlay
                                    .left(art.left())
                                    .top(art.top())
                                    .w(art.size.width)
                                    .h(art.size.height),
                            )
                        })
                }),
            })
    }
}
