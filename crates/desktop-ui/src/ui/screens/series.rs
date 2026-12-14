use super::*;
use crate::jellyfin::Stream;
use rustyfin_core::jellyfin::episodes::{
    EpisodeProgress, UPCOMING_EPISODES, following_episodes, spotlight_index,
};

use std::sync::Arc;

const SPOTLIGHT_RADIUS: f32 = 14.;
const SPOTLIGHT_CHARCOAL: u32 = 0x161616;
const UPCOMING_RADIUS: f32 = 10.;

// GPUI's overflow clip is rectangular. Round each edge-to-edge paint layer
// where it meets the inside of the one-pixel card border.
fn upcoming_corners<E: Styled>(element: E, compact: bool) -> E {
    let radius = px(UPCOMING_RADIUS - 1.);
    if compact {
        element.rounded_l(radius)
    } else {
        element.rounded_t(radius)
    }
}

#[derive(IntoElement)]
struct SpotlightBackdrop {
    image: Option<Arc<RenderImage>>,
    loading: bool,
    masked: bool,
}

#[derive(Default)]
struct Dissolve {
    current: Option<Arc<RenderImage>>,
    previous: Option<Arc<RenderImage>>,
    started: Option<Instant>,
}

pub(super) fn saved_backdrop(image: Arc<RenderImage>) -> impl IntoElement {
    SpotlightBackdrop {
        image: Some(image),
        loading: false,
        masked: false,
    }
}
impl RenderOnce for SpotlightBackdrop {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        let motion = scrolling::animations_enabled(cx);
        w.with_global_id("spotlight-art".into(), |id, w| {
            w.with_element_state(id, |old: Option<Dissolve>, w| {
                let mut state = old.unwrap_or_default();
                if self.masked || !motion {
                    state = Dissolve {
                        current: self.image,
                        ..Default::default()
                    };
                } else if !self.loading
                    && state.current.as_ref().map(|i| i.id) != self.image.as_ref().map(|i| i.id)
                {
                    state.previous = state.current.take();
                    state.current = self.image;
                    state.started = Some(Instant::now());
                }
                let alpha = state
                    .started
                    .map_or(1., |t| (t.elapsed().as_secs_f32() / 0.22).min(1.));
                if alpha < 1. {
                    w.request_animation_frame();
                } else {
                    state.previous = None;
                    state.started = None;
                }
                let layer = |image: &Arc<RenderImage>| {
                    img(image.clone())
                        .absolute()
                        .right_0()
                        .top_0()
                        .h_full()
                        .w(relative(0.74))
                        .rounded_r(px(SPOTLIGHT_RADIUS - 1.))
                        .object_fit(ObjectFit::Cover)
                };
                let radius = px(SPOTLIGHT_RADIUS - 1.);
                let charcoal = SPOTLIGHT_CHARCOAL << 8;
                let art = div()
                    .absolute()
                    .inset_0()
                    .children(state.previous.as_ref().map(|im| {
                        layer(im).opacity(if state.current.is_some() {
                            1.
                        } else {
                            1. - alpha
                        })
                    }))
                    .children(state.current.as_ref().map(|im| layer(im).opacity(alpha)))
                    .child(coat(90., charcoal | 0xff, charcoal, 0.28, 0.88).rounded(radius))
                    .child(coat(180., 0x00000000, 0x00000088, 0.30, 1.).rounded(radius));
                (art, state)
            })
        })
    }
}

fn season_marker(
    handle: ScrollHandle,
    selected: usize,
    animate: bool,
    accent: Rgba,
) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |_, _, w, _| {
            let Some(bounds) = handle.bounds_for_item(selected) else {
                return;
            };
            let target = (bounds.left(), bounds.size.width);
            let (x, width) =
                face_motion::underline(w, "selected-season-underline", target, animate);
            let track = Bounds::new(
                point(x + handle.offset().x + px(9.), bounds.bottom() + px(2.)),
                size((width - px(18.)).max(px(1.)), px(2.)),
            );
            w.paint_quad(fill(track, accent).corner_radii(px(1.)));
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}

// Keep the series hero and the resume target fixed as seasons change.
// Only the panel below the banner takes on the selected poster's palette.
fn season_light(accent: Option<Rgba>, animate: bool) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, w, _| {
            w.with_global_id("season-light".into(), |id, w| {
                w.with_element_state(id, |prev: Option<(Rgba, Rgba, Instant)>, w| {
                    let now = Instant::now();
                    let target = accent.map_or(transparent_black().into(), |c| {
                        let h: Hsla = c.into();
                        Rgba::from(hsla(h.h, h.s.min(0.66), 0.42, 0.24))
                    });
                    let (from, to, start) = prev.unwrap_or((target, target, now));
                    let t = if animate {
                        gpui::ease_in_out((now.duration_since(start).as_secs_f32() / 0.32).min(1.))
                    } else {
                        1.
                    };
                    let mix = |a: f32, b: f32| a + (b - a) * t;
                    let colour = if !animate || (t == 1. && target == to) {
                        target
                    } else {
                        Rgba {
                            r: mix(from.r, to.r),
                            g: mix(from.g, to.g),
                            b: mix(from.b, to.b),
                            a: mix(from.a, to.a),
                        }
                    };
                    if colour.a > 0. {
                        w.paint_quad(fill(
                            bounds,
                            linear_gradient(
                                180.,
                                linear_color_stop(colour, 0.),
                                linear_color_stop(Rgba { a: 0., ..colour }, 1.),
                            ),
                        ));
                    }
                    if animate && (to != target || (t < 1. && from != to)) {
                        w.request_animation_frame();
                    }
                    (
                        (),
                        if !animate {
                            (target, target, now)
                        } else if to != target {
                            (colour, target, now)
                        } else {
                            (from, to, start)
                        },
                    )
                })
            })
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .w_full()
    .h(px(410.))
}

pub(super) fn content_width(w: &Window) -> f32 {
    (f32::from(w.viewport_size().width) - 2. * CONTENT_GUTTER).clamp(1., SERIES_MAX_WIDTH)
}

pub(super) fn sidebar_width(w: &Window) -> f32 {
    let width = content_width(w);
    if width >= SERIES_SPLIT_MIN {
        width * SIDEBAR_FRACTION
    } else {
        width
    }
}

fn panel() -> Div {
    glass_panel(div())
        .w_full()
        .min_w_0()
        .px(px(14.))
        .py(px(9.))
        .flex()
        .flex_col()
        .gap(px(5.))
        .rounded(px(12.))
}

fn fact(key: &'static str, value: String) -> Div {
    div()
        .w_full()
        .flex()
        .items_start()
        .gap_2()
        .child(
            metadata_label(key, 12., META)
                .w(px(88.))
                .flex_none()
                .line_height(px(18.)),
        )
        .child(
            label(value, 13., TEXT)
                .min_w_0()
                .flex_1()
                .line_height(px(18.)),
        )
}

fn show_details(item: &Item) -> Option<Div> {
    let studios = item
        .studios
        .iter()
        .flatten()
        .map(|s| s.name.trim())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(", ");
    let facts = [
        ("Network", item.network.clone()),
        // Jellyfin libraries can store the broadcaster in Studios.
        (
            if item.network.is_some() {
                "Studio"
            } else {
                "Studio / network"
            },
            Some(studios),
        ),
        ("Status", item.status.clone()),
        ("Genres", item.genres.as_ref().map(|v| v.join(", "))),
        ("Certification", item.official_rating.clone()),
    ];
    let rows: Vec<_> = facts
        .into_iter()
        .filter_map(|(key, value)| {
            let value = value?;
            (!value.trim().is_empty()).then(|| fact(key, value))
        })
        .collect();
    (!rows.is_empty()).then(|| {
        panel()
            .child(section_heading("Show details", 18.))
            .children(rows)
    })
}

fn spec_row(key: String, values: Vec<String>) -> Option<Div> {
    if values.is_empty() {
        return None;
    }
    let chips = div()
        .min_w_0()
        .flex_1()
        .flex()
        .flex_wrap()
        .gap(px(4.))
        .children(values.into_iter().map(|value| {
            metadata_label(value, 12., BODY)
                .flex_none()
                .max_w_full()
                .line_height(px(17.))
                .px(px(6.))
                .py(px(1.))
                .rounded(px(5.))
                .bg(rgba(MICRO_FILL))
        }));
    Some(
        div()
            .w_full()
            .flex()
            .items_start()
            .gap_2()
            .child(
                metadata_label(key, 12., META)
                    .w(px(88.))
                    .flex_none()
                    .line_height(px(19.)),
            )
            .child(chips),
    )
}

fn track_specs(streams: &[Stream], kind: &str, label: &str) -> Option<Div> {
    let values: Vec<_> = streams
        .iter()
        .filter(|s| s.kind == kind)
        .enumerate()
        .map(|(index, track)| {
            let number = track
                .index
                .map_or_else(|| (index + 1).to_string(), |i| i.to_string());
            let mut parts = vec![format!("#{number}")];
            parts.extend(
                track
                    .display_title
                    .as_ref()
                    .or(track.title.as_ref())
                    .cloned(),
            );
            for value in [
                track.language.clone(),
                track.codec.as_ref().map(|c| c.to_uppercase()),
                track
                    .channel_layout
                    .clone()
                    .or_else(|| track.channels.map(|n| format!("{n} ch"))),
                track.spatial_audio(),
                track
                    .sample_rate
                    .map(|n| format!("{} kHz", n as f64 / 1000.)),
                track.bitrate.map(crate::jellyfin::formats::bitrate_label),
                track.is_default.then(|| "Default".into()),
                track.is_forced.then(|| "Forced".into()),
                track.is_hearing_impaired.then(|| "SDH".into()),
            ]
            .into_iter()
            .flatten()
            {
                if !parts.iter().any(|s| s.eq_ignore_ascii_case(&value)) {
                    parts.push(value);
                }
            }
            parts.join(" · ")
        })
        .collect();
    spec_row(format!("{label} ({})", values.len()), values)
}

fn technical_specs(episode: &Item, display_name: String) -> Option<Div> {
    let specs = crate::jellyfin::title_summary::SeriesSpecs::for_episode(episode)?;
    let mut video = specs
        .video_formats
        .labels()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    if let Some(track) = specs.primary_video {
        video.extend(
            [
                track
                    .width
                    .zip(track.height)
                    .map(|(x, y)| format!("{x}×{y}")),
                track
                    .average_frame_rate
                    .or(track.real_frame_rate)
                    .map(|n| format!("{n:.3} fps")),
                track.bit_depth.map(|n| format!("{n}-bit")),
                track.bitrate.map(crate::jellyfin::formats::bitrate_label),
                track.profile.clone(),
                track.pixel_format.clone(),
            ]
            .into_iter()
            .flatten(),
        );
    }
    let caption = match crate::jellyfin::title_summary::TitleSummary::from(episode).episode_number {
        Some((s, e)) => format!("S{s} • E{e} · {display_name}"),
        _ => display_name,
    };
    Some(
        panel()
            .child(section_heading("Technical specs", 18.))
            .child(metadata_label(caption, 13., META))
            .children(spec_row("Video".into(), video))
            .children(track_specs(specs.streams, "Audio", "Audio"))
            .children(track_specs(specs.streams, "Subtitle", "Subtitles")),
    )
}

impl Library {
    fn mask_episode(&self, ep: &Item) -> bool {
        self.prefs.appearance.hide_unwatched_previews
            && ep.position() == 0
            && !ep
                .user_data
                .as_ref()
                .and_then(|data| data.played)
                .unwrap_or(false)
    }

    pub(super) fn episode_display_name(&self, ep: &Item) -> String {
        if self.mask_episode(ep) {
            "Unwatched episode".into()
        } else {
            ep.name.clone()
        }
    }

    pub(super) fn season_colour(&self) -> Option<Rgba> {
        let Screen::Detail(item, Some(selected)) = &self.state.screen else {
            return None;
        };
        if item.kind != "Series" {
            return None;
        }
        let part = self.state.seasons.iter().find(|s| s.id == *selected)?;
        let image = self.artwork.get(part.art(ArtKind::Poster))?;
        self.artwork.season_accent(&image)
    }

    fn season_progress(
        &self,
        episodes: &[Item],
        season: Option<&str>,
        width: f32,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let full = self
            .state
            .season_segments
            .as_ref()
            .filter(|(id, _)| Some(id.as_str()) == season);
        let items = full.map_or(episodes, |(_, items)| items.as_slice());
        let mut handles = self.state.segment_handles.borrow_mut();
        handles.resize_with(items.len(), || cx.focus_handle().tab_stop(true));
        let mut caption = self
            .state
            .seasons
            .iter()
            .find(|s| Some(s.id.as_str()) == season)
            .map_or_else(
                || "Season progress".to_owned(),
                |s| format!("{} progress", s.name),
            );
        let mut rail = div().flex().flex_wrap().gap(px(3.));
        let per_line = items.len().min(((width / 22.) as usize).max(1));
        let cell = ((width + 3.) / per_line.max(1) as f32 - 3.)
            .min(64.)
            .floor();
        for (i, ep) in items.iter().enumerate() {
            // Prefer the current page's refreshed watch state over the season index.
            let ep = full
                .and_then(|_| i.checked_sub(self.state.offset))
                .and_then(|j| episodes.get(j))
                .filter(|current| current.id == ep.id)
                .unwrap_or(ep);
            let ep = self
                .state
                .series_target
                .as_ref()
                .filter(|t| t.id == ep.id)
                .unwrap_or(ep);
            let id = ep.id.clone();
            let index = if full.is_some() {
                i
            } else {
                self.state.offset + i
            };
            let title = format!(
                "Episode {} · {}",
                ep.index_number
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| (index + 1).to_string()),
                self.episode_display_name(ep)
            );
            let progress = EpisodeProgress::from_item(ep);
            let fraction = progress.fraction();
            let state = match progress {
                EpisodeProgress::Watched => "Watched",
                EpisodeProgress::InProgress(_) => "In progress",
                EpisodeProgress::Unwatched => "Unwatched",
            };
            let name = format!("{title} · {state}");
            let handle = &handles[i];
            if handle.is_focused(w) {
                caption = name.clone();
            }
            let segment =
                div()
                    .id(("season-progress", i))
                    .w(px(cell))
                    .h(px(24.))
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .rounded(px(3.))
                    .hover(|d| d.bg(rgba(0xffffff20)))
                    .focus_visible(|d| d.bg(rgba(0xffffff44)))
                    .child(
                        div()
                            .w_full()
                            .h(px(8.))
                            .rounded(px(3.))
                            .border_1()
                            .border_color(rgba(0xffffff70))
                            .when(fraction > 0., |d| {
                                d.child(div().h_full().w(relative(fraction)).rounded(px(2.)).bg(
                                    self.season_colour().unwrap_or_else(|| self.cinema_accent()),
                                ))
                            }),
                    );
            rail = rail.child(
                accessibility::focus(
                    accessibility::button(segment, name.clone(), Some(handle.clone()), false),
                    handle,
                )
                .tooltip(move |w, cx| Tooltip::new(name.clone()).build(w, cx))
                .on_click(
                    cx.listener(move |s, _, w, cx| s.reveal_season_episode(index, &id, w, cx)),
                )
                .on_key_down({
                    cx.listener(move |s, event: &KeyDownEvent, w, cx| {
                        let next = match event.keystroke.key.as_str() {
                            "left" => i.saturating_sub(1),
                            "right" => i.saturating_add(1),
                            _ => return,
                        };
                        if let Some(handle) = s.state.segment_handles.borrow().get(next) {
                            handle.focus(w, cx);
                        }
                        cx.stop_propagation();
                        cx.notify();
                    })
                }),
            );
        }
        div()
            .mt_2()
            .child(label(caption, 13., BODY).truncate())
            .child(rail)
    }

    fn reveal_season_episode(
        &mut self,
        index: usize,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.state.wheel_motion = None;
        self.keyboard = true;
        self.focus.focus(w, cx);
        if let Some(i) = self
            .state
            .page
            .as_ref()
            .and_then(|page| page.items.iter().position(|ep| ep.id == id))
        {
            self.state.series_focus = SeriesFocus::Episodes;
            self.state.selection = i;
            self.state.reveal_row(i + 1, w);
        } else {
            let size = self.state.screen.page_size();
            self.state.offset = index / size * size;
            self.state.reveal_episode = Some(id.to_owned());
            self.state.page = None;
            self.load(w, cx);
        }
        cx.notify();
    }

    fn season_selector(
        &self,
        item: &Item,
        season: Option<&str>,
        progress: Option<Div>,
        cx: &mut Context<Self>,
    ) -> Div {
        let hidden = self.prefs.appearance.hide_unwatched_previews;
        let toggle = pill(
            "spoiler-previews",
            if hidden {
                "Show unwatched previews"
            } else {
                "Hide unwatched previews"
            },
            None,
            false,
        )
        .on_click(cx.listener(|s, _, _, cx| {
            s.prefs.appearance.hide_unwatched_previews =
                !s.prefs.appearance.hide_unwatched_previews;
            s.save_preferences(cx);
            cx.notify();
        }));
        let mut header = div().child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap_2()
                .child(section_heading("Seasons", 22.))
                .children(progress)
                .child(toggle),
        );
        if !self.state.seasons.is_empty() {
            let seasons = div()
                .id(SharedString::from(format!(
                    "seasons-{}-{}",
                    item.origin.as_deref().unwrap_or_default(),
                    item.id
                )))
                .track_scroll(&self.state.season_scroll)
                .w_full()
                .overflow_x_scroll()
                .flex()
                .gap_2()
                .py_2()
                .children(self.state.seasons.iter().enumerate().map(|(i, part)| {
                    let id = part.id.clone();
                    let current = season == Some(id.as_str());
                    let poster = self.artwork.get(part.art(ArtKind::Poster));
                    let accent = current
                        .then(|| {
                            poster
                                .as_deref()
                                .and_then(|art| self.artwork.season_accent(art))
                        })
                        .flatten()
                        .unwrap_or(rgb(0xb4deff));
                    let stats = self
                        .state
                        .page
                        .as_ref()
                        .filter(|p| {
                            current
                                && p.total_record_count > 0
                                && p.total_record_count == p.items.len()
                        })
                        .map(|p| {
                            let watched = p
                                .items
                                .iter()
                                .filter(|e| {
                                    e.user_data.as_ref().and_then(|u| u.played) == Some(true)
                                })
                                .count();
                            (
                                format!("{watched} of {} watched", p.items.len()),
                                watched as f32 / p.items.len() as f32,
                            )
                        })
                        .or_else(|| {
                            part.user_data
                                .as_ref()?
                                .played_percentage
                                .filter(|n| n.is_finite())
                                .map(|n| {
                                    let n = n.clamp(0., 100.);
                                    (format!("{n:.0}% watched"), n as f32 / 100.)
                                })
                        });
                    let tile = div()
                        .id(("season", i))
                        .focusable()
                        .tab_stop(true)
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap_2()
                        .w(px(182.))
                        .h(px(86.))
                        .p_1()
                        .rounded_md()
                        .overflow_hidden()
                        .border_2()
                        .border_color(if current { accent } else { rgba(REST_EDGE) })
                        .bg(rgb(SURFACE))
                        .cursor_pointer()
                        .hover(|d| d.border_color(rgb(MUTED)))
                        .focus(|d| d.border_color(rgb(FOCUS)))
                        .child(
                            div()
                                .flex_none()
                                .w(px(49.))
                                .h(px(74.))
                                .flex()
                                .justify_center()
                                .items_center()
                                .map(|d| {
                                    if let Some(art) = poster {
                                        d.child(img(art).size_full().object_fit(ObjectFit::Contain))
                                    } else {
                                        d.child(icon(VIDEO, 18.))
                                    }
                                }),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .pr_1()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(title(part.name.clone(), 14.).line_clamp(2))
                                .when_some(stats, |d, (text, progress)| {
                                    d.child(label(text, 12., BODY)).child(
                                        div()
                                            .h(px(3.))
                                            .w_full()
                                            .rounded_full()
                                            .overflow_hidden()
                                            .bg(rgba(0xffffff20))
                                            .child(
                                                div()
                                                    .h_full()
                                                    .w(relative(progress))
                                                    .rounded_full()
                                                    .bg(if current { accent } else { rgb(MUTED) }),
                                            ),
                                    )
                                }),
                        );
                    accessibility::keyboard_focus(
                        accessibility::button(tile, part.name.clone(), None, current),
                        cx,
                    )
                    .when(
                        current && self.keyboard && self.state.series_focus == SeriesFocus::Seasons,
                        |d| d.border_2().border_color(rgb(META)),
                    )
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.state.series_focus = SeriesFocus::Seasons;
                        s.focus.focus(w, cx);
                        s.select_season(&id, w, cx);
                    }))
                }))
                .when_some(
                    self.state
                        .seasons
                        .iter()
                        .position(|part| season == Some(part.id.as_str())),
                    |d, selected| {
                        d.relative().child(season_marker(
                            self.state.season_scroll.clone(),
                            selected,
                            scrolling::animations_enabled(cx),
                            self.season_colour().unwrap_or_else(|| rgb(0xb4deff)),
                        ))
                    },
                );
            header = header.child(seasons);
        }
        header
    }

    fn episode_spotlight(&self, episode: Option<&Item>, width: f32, cx: &mut Context<Self>) -> Div {
        let masked = episode.is_some_and(|ep| self.mask_episode(ep));
        let key = self.spotlight_art();
        let still = self.artwork.get(key.clone()).or_else(|| {
            self.artwork
                .get(episode.filter(|_| !masked).and_then(Item::landscape))
        });
        let backdrop = SpotlightBackdrop {
            image: still.clone(),
            masked,
            loading: episode.is_none()
                || (still.is_none() && key.as_ref().is_some_and(|art| !self.artwork.settled(art))),
        };
        let panel = div()
            .id("series-spotlight")
            .w_full()
            .min_h(px(250.))
            .flex_auto()
            .relative()
            .overflow_hidden()
            .flex()
            .flex_col()
            .justify_end()
            .rounded(px(SPOTLIGHT_RADIUS))
            .border_1()
            .border_color(rgba(GLASS_EDGE))
            .bg(rgb(SPOTLIGHT_CHARCOAL))
            .child(backdrop);
        let Some(episode) = episode else {
            return div()
                .w(px(width))
                .flex_none()
                .flex()
                .flex_col()
                .child(panel);
        };
        let accent = still
            .as_deref()
            .and_then(|art| self.artwork.episode_accent(art))
            .unwrap_or_else(|| rgb(0xd6d6d6));
        let (time, progress) = detail::episode_timing(episode);
        let target = episode.clone();
        let action = episode_button_text(episode);
        let context = match (
            episode.position(),
            episode.parent_index_number,
            episode.index_number,
        ) {
            (1.., _, _) => "Continue watching".to_owned(),
            (_, Some(season), Some(1)) if season > 0 => format!("Season {season} opener"),
            _ => "Next episode".to_owned(),
        };
        let number = match (episode.parent_index_number, episode.index_number) {
            (Some(s), Some(e)) => format!("S{s} · E{e}"),
            (_, Some(e)) => format!("Episode {e}"),
            _ => String::new(),
        };
        let metadata = [Some(number).filter(|n| !n.is_empty()), time]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join("  ·  ");
        div().w(px(width)).flex_none().flex().flex_col().child(
            panel.child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap_2()
                    .p(px(if width < 420. { 16. } else { 22. }))
                    .w(px((width * 0.73).clamp(350., 780.).min(width)))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().w(px(22.)).h(px(2.)).bg(accent))
                            .child(label(context, 13., TEXT).font_weight(FontWeight::SEMIBOLD)),
                    )
                    .child(
                        title(
                            self.episode_display_name(episode),
                            (width * 0.034).clamp(20., 30.),
                        )
                        .max_w_full()
                        .line_clamp(2)
                        .text_ellipsis(),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .flex_wrap()
                            .when(!metadata.is_empty(), |d| {
                                d.child(metadata_label(metadata, 13., BODY))
                            })
                            .children(
                                self.card_formats(episode)
                                    .and_then(|f| format_strip::strip(&f, true)),
                            ),
                    )
                    .when_some(progress, |d, progress| {
                        d.child(
                            div()
                                .w(px(150.))
                                .max_w_full()
                                .h(px(4.))
                                .rounded_full()
                                .bg(rgba(0xffffff40))
                                .overflow_hidden()
                                .child(
                                    div()
                                        .h_full()
                                        .w(relative(progress))
                                        .rounded_full()
                                        .bg(accent),
                                ),
                        )
                    })
                    .child(
                        named_pill(
                            "episode-spotlight-play",
                            action,
                            Some(PLAY),
                            PillStyle::Primary,
                            episode_button_text(episode),
                        )
                        .on_click(
                            cx.listener(move |s, _, w, cx| s.play_item(target.clone(), w, cx)),
                        ),
                    ),
            ),
        )
    }

    fn spotlight_episode(&self) -> Option<(usize, &Item)> {
        let episodes = &self.state.page.as_ref()?.items;
        let i = self.spotlight_index()?;
        let ep = self
            .state
            .series_target
            .as_ref()
            .filter(|ep| ep.id == episodes[i].id)
            .unwrap_or(&episodes[i]);
        Some((i, ep))
    }

    pub(in crate::ui) fn spotlight_art(&self) -> Option<crate::jellyfin::Art> {
        let (_, episode) = self.spotlight_episode()?;
        if self.mask_episode(episode) {
            return None;
        }
        let mut art = episode.landscape()?;
        art.max_width = 1280;
        Some(art)
    }
    fn spotlight_index(&self) -> Option<usize> {
        let episodes = &self.state.page.as_ref()?.items;
        spotlight_index(episodes, self.state.series_target.as_ref(), |ep| {
            self.can_play_title(ep)
        })
    }

    pub(in crate::ui) fn load_next_episode_page(&mut self, w: &Window, cx: &mut Context<Self>) {
        let Screen::Detail(item, season) = &self.state.screen else {
            return;
        };
        if item.kind != "Series" || self.busy || self.is_offline(Some(item)) {
            return;
        }
        let Some(i) = self.spotlight_index() else {
            return;
        };
        let page = self.state.page.as_ref().unwrap();
        let next = self.state.offset + page.items.len();
        if page.items.len() - i > UPCOMING_EPISODES || next >= page.total_record_count {
            return;
        }
        let last = page.items.last().unwrap().id.clone();
        if self
            .state
            .next_episode_page
            .as_ref()
            .is_some_and(|(id, _)| id == &last)
        {
            return;
        }
        let Some(server) = self.source_server(item.origin.as_deref()) else {
            return;
        };
        let item = item.clone();
        let season = season.clone();
        self.state.next_episode_page = Some((last.clone(), Vec::new()));
        let id = item.id.clone();
        let origin = item.origin.clone();
        let selected_season = season.clone();
        let request = cx
            .background_executor()
            .spawn(async move { server.children(&item, season.as_deref(), next) });
        cx.spawn_in(w, async move |view, cx| {
            let Ok(page) = request.await else { return };
            let _ = view.update_in(cx, |s, w, cx| {
                let same_season = matches!(&s.state.screen, Screen::Detail(current, selected)
                    if current.id == id && current.origin == origin && *selected == selected_season);
                if same_season && let Some((key, items)) = &mut s.state.next_episode_page && *key == last {
                    *items = page.items.into_iter().take(UPCOMING_EPISODES).collect();
                    s.load_artwork(w, cx);
                    cx.notify();
                }
            });
        }).detach();
    }

    fn upcoming_episode(
        &self,
        ep: &Item,
        i: usize,
        width: f32,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let display = self.episode_display_name(ep);
        let number = ep
            .index_number
            .map_or_else(|| "Episode".to_owned(), |n| format!("Episode {n}"));
        let played = ep.user_data.as_ref().and_then(|u| u.played) == Some(true);
        let status = if played {
            "Watched"
        } else if ep.position() > 0 {
            "In progress"
        } else {
            "Unwatched"
        };
        let (time, _) = detail::episode_timing(ep);
        let subtitle = [Some(number.clone()), time.clone(), Some(status.to_string())]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ");
        let art = (!self.mask_episode(ep))
            .then(|| self.artwork.get(ep.landscape()))
            .flatten();
        let image_width = if compact {
            (width * 0.34).clamp(116., 168.)
        } else {
            width - 2.
        };
        let image_height = (image_width * 9. / 16.).min(166.);
        let frame = upcoming_corners(div(), compact)
            .relative()
            .flex_none()
            .h(px(image_height))
            .when(compact, |d| d.w(px(image_width)))
            .when(!compact, |d| d.w_full())
            .bg(rgb(SURFACE))
            .overflow_hidden()
            .map(|d| match art {
                Some(image) => d
                    .child(
                        upcoming_corners(img(image), compact)
                            .size_full()
                            .object_fit(ObjectFit::Cover),
                    )
                    .child(upcoming_corners(
                        coat(180., 0x080a1000, 0x080a1080, 0.48, 1.),
                        compact,
                    ))
                    .child(
                        label(number, 12., TEXT)
                            .font_weight(FontWeight::SEMIBOLD)
                            .absolute()
                            .bottom_1()
                            .left_1()
                            .px_2()
                            .py(px(2.))
                            .rounded_md()
                            .bg(rgba(0x090c12dc)),
                    ),
                None => d
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(upcoming_corners(
                        coat(125., 0x303846ff, 0x10141cff, 0., 1.),
                        compact,
                    ))
                    .child(
                        title(number, if compact { 14. } else { 20. })
                            .relative()
                            .text_color(rgb(BODY)),
                    ),
            });
        let metadata = time
            .into_iter()
            .chain(Some(status.to_owned()))
            .collect::<Vec<_>>()
            .join(" · ");
        let row = div()
            .id(("following-episode", i))
            .focusable()
            .tab_stop(true)
            .w(px(width))
            .min_w_0()
            .flex_none()
            .flex()
            .when(!compact, |d| d.flex_col())
            .when(compact, |d| d.items_center())
            .overflow_hidden()
            .rounded(px(UPCOMING_RADIUS))
            .bg(rgb(0x151820))
            .border_1()
            .border_color(rgba(GLASS_EDGE))
            .cursor_pointer()
            .hover(|d| d.bg(rgb(0x222834)).border_color(rgb(MUTED)))
            .focus(|d| d.border_color(rgb(FOCUS)))
            .child(frame.children(self.card_format_strip(
                ep,
                &("upcoming-format", i).into(),
                image_width,
                cx,
            )))
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .gap_1()
                    .px_3()
                    .py_2()
                    .child(title(display.clone(), 15.).line_clamp(2).text_ellipsis())
                    .child(metadata_label(metadata, 12., BODY).truncate()),
            )
            .when(!self.can_play_title(ep), |d| d.opacity(0.55));
        let target = ep.clone();
        accessibility::keyboard_focus(
            accessibility::button(row, format!("Up next, {display}, {subtitle}"), None, false),
            cx,
        )
        .on_click(cx.listener(move |s, _, w, cx| s.open_item(target.clone(), w, cx)))
    }

    fn series_episode_row(
        &self,
        episode: &Item,
        index: usize,
        width: f32,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let image_width = (width * 0.23).clamp(116., 172.);
        let selected = self.keyboard
            && self.focus.is_focused(w)
            && self.state.series_focus == SeriesFocus::Episodes
            && self.state.selection == index;
        let play_target = self
            .state
            .series_target
            .as_ref()
            .filter(|ep| ep.id == episode.id)
            .unwrap_or(episode);
        let played = play_target.user_data.as_ref().and_then(|d| d.played) == Some(true);
        let hover = self
            .state
            .hovered_episode
            .as_ref()
            .filter(|(id, _)| id == &episode.id);
        let mut opacity = if selected || hover.is_some() { 1. } else { 0. };
        if !selected
            && let Some((_, since)) = hover
            && scrolling::animations_enabled(cx)
        {
            opacity = (since.elapsed().as_secs_f32() / 0.14).min(1.);
            if opacity < 1. {
                w.request_animation_frame();
            }
        }
        let play = play_target.clone();
        let masked = self.mask_episode(play_target);
        let display_name = self.episode_display_name(play_target);
        let play_label = format!("{} · {display_name}", episode_action(play_target));
        let overlay = tip(
            div()
                .id(("play-episode", index))
                .size(px(40.))
                .rounded_full()
                .bg(rgb(TEXT))
                .text_color(rgb(BG))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .child(icon(PLAY, 16.)),
            play_label,
        )
        .opacity(opacity)
        .focus(|d| d.opacity(1.).border_2().border_color(rgb(META)))
        .on_click(cx.listener(move |s, _, w, cx| {
            cx.stop_propagation();
            s.play_item(play.clone(), w, cx);
        }));
        let still = div()
            .relative()
            .flex_none()
            .w(px(image_width))
            .h(px((image_width * 9. / 16.).round()))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(8.))
            .overflow_hidden()
            .bg(rgb(SURFACE))
            .border_1()
            .border_color(rgba(REST_EDGE))
            .when_some(
                (!masked)
                    .then(|| self.artwork.get(episode.landscape()))
                    .flatten(),
                |d, art| {
                    d.child(
                        img(art)
                            .absolute()
                            .inset_0()
                            .size_full()
                            .rounded(px(8.))
                            .object_fit(ObjectFit::Cover),
                    )
                },
            )
            .when(self.can_play_title(play_target), |still| {
                still.child(overlay)
            })
            .children(self.card_format_strip(episode, &("episode", index).into(), image_width, cx));
        let heading = episode
            .index_number
            .map_or_else(|| display_name.clone(), |n| format!("{n}. {display_name}"));
        let copy = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        title(heading, EPISODE_TITLE_SIZE)
                            .line_clamp(2)
                            .text_ellipsis(),
                    )
                    .when_some(episode.run_time_ticks.filter(|n| *n > 0), |d, ticks| {
                        d.child(
                            metadata_label(format!("{}m", ticks.div_ceil(600_000_000)), 12., BODY)
                                .px_2()
                                .rounded_full()
                                .bg(rgba(0xffffff0f)),
                        )
                    }),
            )
            .when_some(
                episode
                    .overview
                    .as_ref()
                    .filter(|s| !masked && !s.trim().is_empty()),
                |d, desc| {
                    d.child(
                        label(desc.clone(), 13., BODY)
                            .text_ellipsis()
                            .line_height(px(18.))
                            .line_clamp(2),
                    )
                },
            );
        let target = episode.clone();
        let id = episode.id.clone();
        let row = div()
            .id(("episode", index))
            .relative()
            .focusable()
            .tab_stop(true);
        let row = if masked {
            accessibility::button(
                row,
                format!(
                    "Episode {}, unwatched",
                    episode.index_number.unwrap_or_default()
                ),
                None,
                selected,
            )
        } else {
            accessibility::title_button(row, episode, None, selected)
        };
        accessibility::keyboard_focus(row, cx)
            .w_full()
            .flex()
            .items_center()
            .gap_2()
            .p(px(7.))
            .rounded(px(10.))
            .bg(rgba(0xffffff08))
            .border_1()
            .border_color(rgba(0))
            .when(
                self.state
                    .series_target
                    .as_ref()
                    .is_some_and(|target| target.id == episode.id),
                |row| {
                    let accent = self.season_colour().unwrap_or_else(|| self.cinema_accent());
                    row.bg(Rgba { a: 0.09, ..accent })
                        .border_color(Rgba { a: 0.46, ..accent })
                },
            )
            .cursor_pointer()
            .hover(|d| d.bg(rgba(HOVER_FILL)).border_color(rgba(REST_EDGE)))
            .focus(|d| d.border_color(rgb(FOCUS)))
            .when(selected, |d| d.border_color(rgb(FOCUS)))
            .on_hover(cx.listener(move |s, inside, _, cx| {
                if *inside {
                    s.state.hovered_episode = Some((id.clone(), Instant::now()));
                } else if s
                    .state
                    .hovered_episode
                    .as_ref()
                    .is_some_and(|(key, _)| key == &id)
                {
                    s.state.hovered_episode = None;
                } else {
                    return;
                }
                cx.notify();
            }))
            .child(art_slot(
                still,
                image_width,
                (image_width * 9. / 16.).round(),
                selected,
            ))
            .child(copy)
            .children(self.downloaded_badge(episode))
            .when(!self.can_play_title(episode), |row| row.opacity(0.55))
            .when(played, |d| {
                d.child(
                    div()
                        .flex_none()
                        .rounded_full()
                        .bg(rgba(INK_BACKING))
                        .p(px(3.))
                        .child(icon("\u{e73e}", 15.).text_color(rgb(0xa7d5c7))),
                )
            })
            .on_click(cx.listener(move |s, _, w, cx| s.open_item(target.clone(), w, cx)))
    }

    pub(super) fn series_detail(
        &self,
        item: &Item,
        season: Option<&str>,
        head: Div,
        supplements: Div,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let width = content_width(w);
        let colour = self.season_colour();
        let rule = |text| {
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(section_heading(text, 20.))
                .child(div().flex_1().h(px(1.)).bg(linear_gradient(
                    90.,
                    linear_color_stop(
                        Rgba {
                            a: 0.37,
                            ..colour.unwrap_or(rgb(BODY))
                        },
                        0.,
                    ),
                    linear_color_stop(transparent_black(), 1.),
                )))
        };
        let page = self.state.page.as_ref();
        let episodes = page.map(|p| p.items.as_slice()).unwrap_or_default();
        let cast = self.cast_cards(item, w, cx).map(|cast| panel().child(cast));
        let info = show_details(item);
        let specs = self
            .state
            .series_target
            .iter()
            .filter(|ep| episodes.iter().any(|it| it.id == ep.id))
            .chain(episodes)
            .find_map(|ep| technical_specs(ep, self.episode_display_name(ep)));
        let spotlight = self.spotlight_episode();
        let next_page = self
            .state
            .next_episode_page
            .as_ref()
            .map(|(_, items)| items.as_slice())
            .unwrap_or_default();
        let following: Vec<_> = spotlight
            .into_iter()
            .flat_map(|(i, _)| following_episodes(episodes, i, next_page))
            .collect();
        let placeholder = self.busy && page.is_none();
        // The main header already offers this episode. Keep a separate spotlight
        // only for a different season or while the series target is unavailable.
        let other = spotlight.filter(|(_, ep)| {
            self.state
                .series_target
                .as_ref()
                .is_none_or(|target| target.id != ep.id)
        });
        let show_spotlight = other.is_some() || placeholder;
        let compact = width < 650.;
        let gap = 12.;
        // When another season is selected, give the spotlight the left column
        // and put the full episode list below. Keep all three upcoming slots.
        let split = !following.is_empty()
            && (width >= 1200. || (show_spotlight && following.len() == 1 && width >= 860.));
        let rail_width = if !split {
            width
        } else if show_spotlight {
            match following.len() {
                1 => (width * 0.31).min(390.),
                2 => (width * 0.42).min(620.),
                _ => (width * 0.49).floor(),
            }
        } else {
            width - (width * 0.53).floor() - 24.
        };
        let left = if split {
            width - rail_width - 24.
        } else {
            width
        };
        let list_width = if show_spotlight { width } else { left };
        let slots = if compact {
            1
        } else if show_spotlight && split {
            following.len()
        } else {
            UPCOMING_EPISODES
        };
        let card_width = (rail_width + gap) / slots as f32 - gap;
        let mut rows = div()
            .id("series-rows")
            .track_scroll(&self.state.series_rows)
            .relative()
            .w(px(list_width))
            .flex_none()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_2()
            .child(rule("All episodes"));
        for (i, ep) in episodes.iter().enumerate() {
            rows = rows.child(self.series_episode_row(ep, i, list_width, w, cx));
        }
        rows = if episodes.is_empty() {
            rows.child(self.empty("No episodes in this selection."))
        } else {
            rows.child(self.paging(cx))
        };
        let rail =
            (!following.is_empty()).then(|| {
                div()
                    .w(px(rail_width))
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(rule("Up next"))
                    .child(
                        div()
                            .flex()
                            .when(show_spotlight && split, |d| d.flex_auto().items_stretch())
                            .gap(px(gap))
                            .when(compact, |d| d.flex_col())
                            .children(following.iter().enumerate().map(|(i, ep)| {
                                self.upcoming_episode(ep, i, card_width, compact, cx)
                            })),
                    )
            });
        let layout = div().w(px(width)).flex().items_start().gap(px(24.));
        let layout = if show_spotlight {
            let banner = self.episode_spotlight(other.map(|(_, ep)| ep), left, cx);
            let pair = layout
                .items_stretch()
                .when(!split, |d| d.flex_col())
                .child(banner)
                .children(rail);
            div()
                .w(px(width))
                .flex()
                .flex_col()
                .gap_4()
                .child(pair)
                .child(rows)
        } else if split {
            layout.child(rows).children(rail)
        } else {
            layout.flex_col().children(rail).child(rows)
        };
        let facts = div()
            .w(px(width))
            .flex()
            .flex_wrap()
            .items_start()
            .gap_3()
            .when_some(cast, |d, c| d.child(div().w(px(sidebar_width(w))).child(c)))
            .when_some(info, |d, info| {
                d.child(div().w(px(sidebar_width(w))).child(info))
            });
        let pending = self.state.reveal_episode.clone().filter(|id| {
            episodes
                .get(self.state.selection)
                .is_some_and(|ep| &ep.id == id)
        });
        let inline_progress = width >= 1060.
            && episodes.len() <= 20
            && self
                .state
                .season_segments
                .as_ref()
                .is_none_or(|(_, items)| items.len() <= 20);
        let progress_width = if inline_progress {
            (width * 0.44).min(620.)
        } else {
            width
        };
        let mut progress = (!episodes.is_empty()).then(|| {
            self.season_progress(episodes, season, progress_width, w, cx)
                .w(px(progress_width))
        });
        let inline = if inline_progress {
            progress.take()
        } else {
            None
        };
        let content = div()
            .relative()
            .child(season_light(colour, scrolling::animations_enabled(cx)))
            .when_some(pending, |d, id| {
                let view = cx.weak_entity();
                d.on_children_prepainted(move |_, w, _| {
                    let view = view.clone();
                    let id = id.clone();
                    w.on_next_frame(move |w, cx| {
                        let _ = view.update(cx, |s, cx| {
                            if s.state.reveal_episode.as_ref() == Some(&id) {
                                s.state.reveal_episode = None;
                                s.state.reveal_row(s.state.selection + 1, w);
                                cx.notify();
                            }
                        });
                    });
                })
            })
            .w_full()
            .flex()
            .flex_col()
            .items_center()
            .py_4()
            .gap_4()
            .child(
                div()
                    .w(px(width))
                    .child(self.season_selector(item, season, inline, cx))
                    .children(progress),
            )
            .child(layout)
            .child(facts)
            .child(
                div()
                    .w(px(width))
                    .child(self.extra_cards(item, w, cx))
                    .child(supplements)
                    .children(specs.map(|panel| panel.mt_4())),
            );
        div().size_full().min_h_0().child(
            div()
                .id("title-details")
                .track_scroll(&self.state.scroll)
                .size_full()
                .overflow_y_scroll()
                .child(head)
                .child(content)
                .children(self.similar_section(w, cx)),
        )
    }
}
