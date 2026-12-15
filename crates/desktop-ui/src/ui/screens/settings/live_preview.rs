//! Appearance samples use decoded library artwork. Nothing in the selector changes
//! Discover's selection, playback state, network requests or carousel clock.
use super::*;
use crate::preferences::{BackgroundLight, BackgroundMotion};
use std::sync::{Arc, OnceLock};

const BLUR_CONTROL: &str = "settings-backdrop-blur";
const STYLES: &[(FeaturedBackground, &str, &str)] = &[
    (
        FeaturedBackground::OledBlack,
        "OLED Black",
        "Fade the artwork into pure black.",
    ),
    (
        FeaturedBackground::ArtworkHalo,
        "Artwork Halo",
        "Blend colour around the artwork and keep the outer edges black.",
    ),
    (
        FeaturedBackground::ArtworkWash,
        "Artwork Wash",
        "Blend two artwork colours across the full banner.",
    ),
];
const STRENGTHS: &[(ArtworkEffect, &str)] = &[
    (ArtworkEffect::Off, "Off"),
    (ArtworkEffect::Subtle, "Subtle"),
    (ArtworkEffect::Vivid, "Vivid"),
    (ArtworkEffect::Bold, "Bold"),
];

struct Sample<'a> {
    item: &'a Item,
    image: Arc<RenderImage>,
}

// Feed a stable image through the same palette, masks and lighting as real
// artwork when the library is empty or no backdrop has decoded yet.
fn colour_sample() -> Arc<RenderImage> {
    static SAMPLE: OnceLock<Arc<RenderImage>> = OnceLock::new();
    SAMPLE
        .get_or_init(|| {
            let pixels = image::RgbaImage::from_fn(192, 96, |x, y| {
                let x = x as f32 / 191.;
                let y = y as f32 / 95.;
                let warm = (x * 1.7 + y * 0.35 - 0.64).clamp(0., 1.);
                let light = 1. - 0.8 * (x - 0.75).hypot(y - 0.4);
                let blend = |a: f32, b: f32| ((a + (b - a) * warm) * light) as u8;
                image::Rgba([blend(164., 80.), blend(127., 136.), blend(49., 238.), 255])
            });
            Arc::new(RenderImage::new(vec![image::Frame::new(pixels)]))
        })
        .clone()
}

fn selected_index(samples: &[Sample<'_>], key: Option<&(Option<String>, String)>) -> usize {
    key.and_then(|(origin, id)| {
        samples
            .iter()
            .position(|s| &s.item.origin == origin && &s.item.id == id)
    })
    .unwrap_or(0)
}

fn sample_mode(mode: FeaturedBackground, compare: bool) -> FeaturedBackground {
    if compare {
        FeaturedBackground::OledBlack
    } else {
        mode
    }
}

impl Library {
    fn settings_samples(&self, w: &Window) -> Vec<Sample<'_>> {
        let current = match &self.state.screen {
            Screen::Detail(item, _) => Some(item.as_ref()),
            screen if screen.catalog_preview() => {
                self.state.wall.preview_item(screen, self.state.selection)
            }
            _ => None,
        };
        let mut samples = Vec::new();
        let start = self.hero.min(self.featured.len());
        let items = current
            .into_iter()
            .chain(self.featured[start..].iter())
            .chain(&self.featured[..start])
            .chain(self.shelves.iter().flat_map(|s| s.items.iter().take(8)));
        for item in items {
            if !matches!(item.kind.as_str(), "Series" | "Movie" | "BoxSet")
                || samples
                    .iter()
                    .any(|s: &Sample| s.item.origin == item.origin && s.item.id == item.id)
            {
                continue;
            }
            let Some(image) = self
                .marquee_image(item, w)
                .or_else(|| self.artwork.get(item.landscape()))
                .or_else(|| self.artwork.get(item.art(ArtKind::Poster)))
            else {
                continue;
            };
            samples.push(Sample { item, image });
            if samples.len() == 8 {
                break;
            }
        }
        samples
    }

    fn choose_sample(
        &mut self,
        key: (Option<String>, String),
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(overlay) = &mut self.settings_overlay {
            overlay.preview_item = Some(key);
            if !overlay.compare_off {
                self.preview_motion(w, cx);
            }
            cx.notify();
        }
    }

    fn preview_image(
        &self,
        overlay: &SettingsOverlay,
        sample: Option<&Sample<'_>>,
        width: f32,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut appearance = self.prefs.appearance;
        appearance.reduce_motion |= !scrolling::animations_enabled(cx);
        let featured = &self.prefs.home.featured;
        let mode = sample_mode(featured.background, overlay.compare_off);
        let radius = px(12.);
        let height = (width * 0.49).clamp(156., 258.);
        let frame = sample.map_or_else(colour_sample, |s| s.image.clone());
        let mut glass = overlay.preview_glass.borrow_mut();
        glass.sample(
            Some(&frame),
            ArtworkSurface::Details(mode, featured.colour_intensity),
            false,
            None,
            w,
            cx,
        );
        let background = glass.preview_background(radius);
        let light = if overlay.compare_off {
            None
        } else {
            glass.preview_light(
                &frame,
                appearance,
                overlay
                    .preview_started
                    .map(|t| t.elapsed())
                    .unwrap_or_default(),
            )
        };
        let accent = glass
            .surface_colours()
            .map_or_else(|| rgb(DEFAULT_ACCENT), |c| c.accent);
        drop(glass);
        let shade = |angle, from, to| {
            div()
                .absolute()
                .inset_0()
                .rounded_t(radius)
                .bg(linear_gradient(
                    angle,
                    linear_color_stop(rgba(from), 0.),
                    linear_color_stop(rgba(to), 1.),
                ))
        };
        let base = div()
            .relative()
            .w_full()
            .h(px(height))
            .rounded_t(radius)
            .overflow_hidden()
            .child(
                img(frame)
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(ObjectFit::Cover)
                    .rounded_t(radius),
            )
            .child(shade(90., 0x00000094, 0x00000000))
            .child(shade(180., 0x00000000, 0x000000ff))
            .children(light)
            .children(background);
        let item = sample.map(|s| s.item);
        let logo = item.and_then(|item| self.title_logo(item, width * 0.55, height * 0.27));
        let title = logo.unwrap_or_else(|| {
            let name = item.map_or_else(|| "RustyFin".to_owned(), |item| item.name.clone());
            label(name, 22., TEXT)
                .font_weight(FontWeight::BOLD)
                .line_height(px(27.))
                .line_clamp(2)
                .text_ellipsis()
        });
        let badges = item
            .and_then(|item| self.card_formats(item))
            .and_then(|f| format_strip::strip(&f, true));
        let nav = div()
            .absolute()
            .left_0()
            .top_0()
            .right_0()
            .h(px(38.))
            .px_3()
            .rounded_t(radius)
            .flex()
            .items_center()
            .justify_between()
            .bg(if appearance.artwork_glass_navigation {
                rgba(0x07080a62)
            } else {
                rgba(0x050608ef)
            })
            .child(crate::navigation_icons::wordmark(84., 21.))
            .when(overlay.compare_off, |d| {
                d.child(
                    label("OLED Black · Effects off", 12., TEXT).font_weight(FontWeight::SEMIBOLD),
                )
            })
            .when(!overlay.compare_off, |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(
                            svg_icon("nav/home", 13., TEXT)
                                .when(appearance.artwork_accent_colours, |d| d.text_color(accent)),
                        )
                        .child(svg_icon("nav/search", 13., BODY))
                        .child(svg_icon("nav/profiles", 13., BODY)),
                )
            });
        base.child(nav).child(
            div()
                .absolute()
                .left_4()
                .right_4()
                .bottom_3()
                .flex()
                .flex_col()
                .items_start()
                .gap_2()
                .child(title)
                .children(badges),
        )
    }

    fn preview_samples(
        &self,
        overlay: &SettingsOverlay,
        samples: &[Sample<'_>],
        selected: usize,
        width: f32,
        cx: &Context<Self>,
    ) -> Div {
        let accent = self
            .settings_artwork_accent()
            .unwrap_or_else(|| rgb(DEFAULT_ACCENT));
        let radius = px(12.);
        let fill = if self.prefs.appearance.oled_surfaces {
            rgb(0)
        } else {
            rgb(BG)
        };
        let mut appearance = self.prefs.appearance;
        appearance.reduce_motion |= !scrolling::animations_enabled(cx);
        let panel =
            div()
                .w_full()
                .rounded_b(radius)
                .bg(if overlay.compare_off { rgb(0) } else { fill })
                .when(
                    !overlay.compare_off && appearance.ambient_shelf_lighting,
                    |d| {
                        d.bg(linear_gradient(
                            170.,
                            linear_color_stop(fill.blend(Rgba { a: 0.09, ..accent }), 0.),
                            linear_color_stop(fill, 1.),
                        ))
                    },
                )
                .when(atmosphere::enabled(appearance), |d| {
                    let elapsed = overlay
                        .preview_started
                        .map_or(0., |t| t.elapsed().as_secs_f32());
                    d.child(div().relative().w_full().h(px(72.)).when(
                        !overlay.compare_off,
                        |strip| {
                            strip.children(overlay.preview_glass.borrow().background_light(
                                appearance,
                                px(0.),
                                Some(elapsed),
                            ))
                        },
                    ))
                });
        if samples.is_empty() {
            return panel.child(
                label(
                    "A colour sample is shown until library artwork is available.",
                    13.,
                    BODY,
                )
                .p_3(),
            );
        }
        let start = selected
            .saturating_sub(1)
            .min(samples.len().saturating_sub(4));
        let mut row = div().w_full().p_3().flex().gap_2();
        let slot = ((width - 48.) / 4.).floor();
        for (i, sample) in samples.iter().enumerate().skip(start).take(4) {
            let item = sample.item;
            let selected = i == selected;
            let key = (item.origin.clone(), item.id.clone());
            let progress = item
                .user_data
                .as_ref()
                .and_then(|u| u.played_percentage)
                .map(|p| (p as f32 / 100.).clamp(0., 1.))
                .filter(|p| *p > 0.);
            let button = div()
                .id(("preview-artwork", i))
                .relative()
                .w(px(slot))
                .h(px(slot * 0.59))
                .rounded(px(7.))
                .border_2()
                .border_color(if selected { accent } else { rgba(REST_EDGE) })
                .cursor_pointer()
                .hover(|d| d.border_color(rgb(TEXT)))
                .focus_visible(|d| d.border_color(rgb(FOCUS)))
                .child(
                    img(sample.image.clone())
                        .size_full()
                        .rounded(px(5.))
                        .object_fit(ObjectFit::Cover),
                )
                .when_some(progress, |d, progress| {
                    d.child(
                        div()
                            .absolute()
                            .bottom_1()
                            .left_1()
                            .right_1()
                            .rounded_full()
                            .h(px(2.))
                            .bg(rgba(0x00000099))
                            .child(
                                div()
                                    .h_full()
                                    .rounded_full()
                                    .w(relative(progress))
                                    .bg(accent),
                            ),
                    )
                });
            let name = format!("Preview {}", item.name);
            row = row.child(
                self.settings_button(accessibility::button(button, name, None, selected), cx)
                    .on_click(cx.listener(move |s, _, w, cx| s.choose_sample(key.clone(), w, cx))),
            );
        }
        panel.child(row)
    }

    fn live_preview(
        &self,
        overlay: &SettingsOverlay,
        width: f32,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let samples = self.settings_samples(w);
        let selected = selected_index(&samples, overlay.preview_item.as_ref());
        let sample = samples.get(selected);
        let hero = self.preview_image(overlay, sample, width, w, cx);
        let compare = self
            .named_settings_choice(
                cx,
                "compare-artwork-effects",
                if overlay.compare_off {
                    "Show changes"
                } else {
                    "Compare"
                },
                if overlay.compare_off {
                    "Show selected effects"
                } else {
                    "Compare with OLED Black and effects off"
                },
                overlay.compare_off,
            )
            .on_click(cx.listener(|s, _, w, cx| {
                if let Some(overlay) = &mut s.settings_overlay {
                    overlay.compare_off = !overlay.compare_off;
                    overlay.preview_started = None;
                    if !overlay.compare_off {
                        s.preview_motion(w, cx);
                    }
                    cx.notify();
                }
            }));
        let header = div()
            .w_full()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_1()
            .child(section_heading("Live preview", 18.))
            .child(compare);
        let mut column = div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_3()
            .child(header)
            .child(
                div()
                    .w_full()
                    .child(hero)
                    .child(self.preview_samples(overlay, &samples, selected, width, cx)),
            );
        if let Some(sample) = sample {
            let step = |name, glyph, i: usize| {
                let item = samples[i].item;
                let key = (item.origin.clone(), item.id.clone());
                self.settings_button(glyph_button(name, glyph), cx)
                    .on_click(cx.listener(move |s, _, w, cx| s.choose_sample(key.clone(), w, cx)))
            };
            let count = samples.len();
            column = column.child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .when(count > 1, |d| {
                        d.child(step(
                            "Previous preview artwork",
                            PREV,
                            (count + selected - 1) % count,
                        ))
                    })
                    .child(
                        label(sample.item.name.clone(), 14., BODY)
                            .font_weight(FontWeight::SEMIBOLD)
                            .min_w_0()
                            .truncate(),
                    )
                    .when(count > 1, |d| {
                        d.child(step("Next preview artwork", NEXT, (selected + 1) % count))
                    }),
            );
        }
        if self.preview_motion_enabled(cx) {
            column = column.child(
                div().flex().justify_center().child(
                    self.settings_choice(
                        cx,
                        "preview-live-backdrops",
                        if overlay.preview_started.is_some() {
                            "Replay motion"
                        } else {
                            "Preview motion"
                        },
                        overlay.preview_started.is_some(),
                    )
                    .on_click(cx.listener(|s, _, w, cx| s.preview_motion(w, cx))),
                ),
            );
        }
        column
    }

    fn preview_edit(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
        edit: impl FnOnce(&mut crate::preferences::DesktopSettings),
    ) {
        if self.update_settings(cx, edit) {
            if let Some(overlay) = &mut self.settings_overlay {
                overlay.compare_off = false;
                overlay.preview_started = None;
            }
            self.preview_motion(w, cx);
        }
    }

    fn preview_segment(
        &self,
        cx: &App,
        id: (&'static str, usize),
        name: &'static str,
        group: &'static str,
        active: bool,
    ) -> Stateful<Div> {
        let accent = self
            .settings_artwork_accent()
            .unwrap_or_else(|| rgb(DEFAULT_ACCENT));
        let segment = div()
            .id(id)
            .flex_1()
            .min_w_0()
            .h(px(31.))
            .flex()
            .justify_center()
            .items_center()
            .rounded(px(6.))
            .border_1()
            .border_color(transparent_black())
            .cursor_pointer()
            .hover(|d| d.bg(rgba(MICRO_FILL)))
            .active(|d| d.bg(rgba(PRESS_FILL)))
            .when(active, |d| {
                d.bg(Rgba { a: 0.19, ..accent })
                    .border_color(Rgba { a: 0.4, ..accent })
            })
            .focus_visible(|d| d.border_color(rgb(FOCUS)))
            .child(
                label(name, 13., BODY)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if active { accent } else { rgb(BODY) })
                    .truncate(),
            );
        self.settings_button(
            accessibility::button(segment, format!("{group}, {name}"), None, active),
            cx,
        )
    }

    fn preview_switch(
        &self,
        cx: &Context<Self>,
        id: &'static str,
        name: &'static str,
        description: &'static str,
        field: fn(&mut AppearancePreferences) -> &mut bool,
    ) -> Stateful<Div> {
        let mut appearance = self.prefs.appearance;
        let on = *field(&mut appearance);
        let row = div()
            .id(id)
            .w_full()
            .min_h(px(50.))
            .flex()
            .items_center()
            .justify_between()
            .rounded(px(6.))
            .px_1()
            .gap_2()
            .border_t_1()
            .border_color(rgba(REST_EDGE))
            .cursor_pointer()
            .hover(|d| d.bg(rgba(HOVER_FILL)))
            .focus_visible(|d| d.bg(rgba(MICRO_FILL)).border_color(rgb(FOCUS)))
            .child(control_label(name))
            .child(draw_toggle(
                on,
                scrolling::animations_enabled(cx),
                self.settings_artwork_accent(),
            ))
            .tooltip(move |w, cx| Tooltip::new(description).build(w, cx));
        self.settings_button(accessibility::switch(row, name.into(), on, None), cx)
            .on_click(cx.listener(move |s, _, w, cx| {
                s.preview_edit(w, cx, |prefs| {
                    let value = field(&mut prefs.appearance);
                    *value = !*value;
                });
            }))
    }

    fn effect_choice(
        &self,
        cx: &Context<Self>,
        id: &'static str,
        name: &'static str,
        field: fn(&mut AppearancePreferences) -> &mut ArtworkEffect,
        compact: bool,
    ) -> Div {
        let control = self
            .appearance_options(cx, id, name, STRENGTHS, field)
            .w(px(252.));
        control_row(name, compact).child(control)
    }

    fn appearance_options<T: Copy + Eq + 'static>(
        &self,
        cx: &Context<Self>,
        id: &'static str,
        name: &'static str,
        options: &[(T, &'static str)],
        field: fn(&mut AppearancePreferences) -> &mut T,
    ) -> Div {
        let mut appearance = self.prefs.appearance;
        let current = *field(&mut appearance);
        segments().children(options.iter().enumerate().map(|(i, &(level, text))| {
            self.preview_segment(cx, (id, i), text, name, current == level)
                .on_click(cx.listener(move |s, _, w, cx| {
                    s.preview_edit(w, cx, |prefs| *field(&mut prefs.appearance) = level);
                }))
        }))
    }

    fn background_controls(&self, cx: &Context<Self>, compact: bool) -> Div {
        let styles = [
            (BackgroundLight::Waterline, "Waterline"),
            (BackgroundLight::Aurora, "Aurora"),
            (BackgroundLight::Beacon, "Beacon"),
            (BackgroundLight::Eclipse, "Eclipse"),
        ];
        let speeds = [
            (BackgroundMotion::Still, "Still"),
            (BackgroundMotion::Slow, "Slow"),
            (BackgroundMotion::Normal, "Normal"),
            (BackgroundMotion::Fast, "Fast"),
        ];
        let options =
            self.appearance_options(cx, "background-light", "Background light", &styles, |p| {
                &mut p.background_light
            });
        let motion =
            self.appearance_options(cx, "background-motion", "Background motion", &speeds, |p| {
                &mut p.background_motion
            });
        div()
            .w_full()
            .flex()
            .flex_col()
            .child(section_heading("Background light", 18.).mb_2())
            .child(options.w_full())
            .child(
                label("Colour behind the artwork and shelves.", 13., BODY)
                    .mt_2()
                    .mb_2(),
            )
            .child(self.effect_choice(
                cx,
                "background-intensity",
                "Intensity",
                |a| &mut a.background_intensity,
                compact,
            ))
            .child(control_row("Motion", compact).child(motion.w(px(268.))))
            .mb_4()
    }

    fn preview_controls(&self, overlay: &SettingsOverlay, width: f32, cx: &Context<Self>) -> Div {
        let current = self.prefs.home.featured.background;
        let compact = width < 405.;
        let options =
            segments()
                .w_full()
                .children(STYLES.iter().enumerate().map(|(i, &(mode, name, _))| {
                    self.preview_segment(
                        cx,
                        ("featured-background", i),
                        name,
                        "Featured background",
                        current == mode,
                    )
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.preview_edit(w, cx, |prefs| prefs.home.featured.background = mode);
                    }))
                }));
        let description = STYLES
            .iter()
            .find(|s| s.0 == current)
            .map(|s| s.2)
            .unwrap_or_default();
        let mut controls = div()
            .w_full()
            .flex()
            .flex_col()
            .min_w_0()
            .child(self.background_controls(cx, compact))
            .child(section_heading("Featured background", 18.).mb_2())
            .child(options)
            .child(label(description, 13., BODY).mt_2().mb_2());
        if current != FeaturedBackground::OledBlack {
            let intensity = self.prefs.home.featured.colour_intensity;
            let strengths = [
                (ArtworkColourIntensity::Subtle, "Subtle"),
                (ArtworkColourIntensity::Vivid, "Vivid"),
                (ArtworkColourIntensity::Bold, "Bold"),
            ];
            controls = controls.child(
                control_row("Artwork colour intensity", compact || width < 458.).child(
                    segments()
                        .w(px(238.))
                        .children(strengths.into_iter().enumerate().map(|(i, (level, name))| {
                            self.preview_segment(
                                cx,
                                ("artwork-intensity", i),
                                name,
                                "Artwork colour intensity",
                                intensity == level,
                            )
                            .on_click(cx.listener(
                                move |s, _, w, cx| {
                                    s.preview_edit(w, cx, |prefs| {
                                        prefs.home.featured.colour_intensity = level
                                    });
                                },
                            ))
                        })),
                ),
            );
        }
        controls
            .child(self.effect_choice(
                cx,
                "adaptive-light",
                "Adaptive light",
                |a| &mut a.adaptive_light,
                compact,
            ))
            .child(self.effect_choice(
                cx,
                "live-backdrops",
                "Live backdrops",
                |a| &mut a.live_backdrops,
                compact,
            ))
            .when(
                (self.prefs.appearance.live_backdrops != ArtworkEffect::Off
                    || (atmosphere::enabled(self.prefs.appearance)
                        && self.prefs.appearance.background_motion != BackgroundMotion::Still))
                    && !self.preview_motion_enabled(cx),
                |d| {
                    d.child(
                        label(
                            "Paused by Reduce motion. Your choices are saved.",
                            13.,
                            BODY,
                        )
                        .mb_2(),
                    )
                },
            )
            .child(self.blur_control(overlay, compact, cx))
            .child(self.preview_switch(
                cx,
                "artwork-glass-navigation",
                "Artwork glass navigation",
                "Blend the centred tabs and toolbar with the featured artwork",
                |p| &mut p.artwork_glass_navigation,
            ))
            .child(self.preview_switch(
                cx,
                "show-technical-badges",
                "Show technical badges",
                "Show resolution, dynamic range and codec on artwork cards",
                |p| &mut p.show_technical_badges,
            ))
            .child(self.preview_switch(
                cx,
                "reduce-motion",
                "Reduce motion",
                "Use immediate transitions and pause automatic featured rotation",
                |p| &mut p.reduce_motion,
            ))
    }

    pub(super) fn appearance_settings(
        &self,
        overlay: &SettingsOverlay,
        inner: Pixels,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let width = f32::from(inner);
        let wide = width >= 634.;
        let gap = if width >= 900. { 32. } else { 18. };
        let preview_width = if wide {
            ((width - gap) * 0.49).min(width - gap - 406.).max(278.)
        } else {
            width.min(440.)
        };
        let controls_width = if wide {
            width - gap - preview_width
        } else {
            width
        };
        let preview = self.live_preview(overlay, preview_width, w, cx);
        let controls = self.preview_controls(overlay, controls_width, cx);
        let workspace = div()
            .w_full()
            .flex_none()
            .flex()
            .items_start()
            .when(wide, |d| d.gap(px(gap)))
            .when(!wide, |d| d.flex_col().items_center().gap_4())
            .child(
                div()
                    .w(px(preview_width))
                    .max_w_full()
                    .flex_none()
                    .child(preview),
            )
            .child(
                div()
                    .w(px(controls_width))
                    .max_w_full()
                    .min_w_0()
                    .child(controls),
            );
        let mut appearance = self.prefs.appearance;
        let mut row =
            |id, name, description, field: fn(&mut AppearancePreferences) -> &mut bool| {
                self.settings_row(
                    cx,
                    id,
                    "\u{e790}",
                    name,
                    description,
                    toggle(*field(&mut appearance)),
                )
                .on_click(cx.listener(move |s, _, w, cx| {
                    s.preview_edit(w, cx, |settings| {
                        let value = field(&mut settings.appearance);
                        *value = !*value;
                    });
                }))
            };
        let artwork = rows([
            row(
                "oled-surfaces",
                "OLED dark surfaces",
                "Use pure black behind desktop pages and keep cards and menus distinct",
                |p| &mut p.oled_surfaces,
            ),
            row(
                "artwork-accents",
                "Use artwork accent colours",
                "Tint the active tab and carousel indicator using the featured artwork",
                |p| &mut p.artwork_accent_colours,
            ),
            row(
                "ambient-shelf-lighting",
                "Show ambient shelf lighting",
                "Show artwork lighting behind Discover shelves and collection covers",
                |p| &mut p.ambient_shelf_lighting,
            ),
            row(
                "show-title-logos",
                "Use artwork title logos",
                "Show supplied title logos where available",
                |p| &mut p.show_title_logos,
            ),
            row(
                "show-rating-badges",
                "Show rating badges",
                "Show score badges on posters",
                |p| &mut p.show_rating_badges,
            ),
        ]);
        let player = rows([row(
            "blur-player-dock",
            "Blur the player dock",
            "Soften the picture behind the playback controls when supported",
            |p| &mut p.blur_player_dock,
        )]);
        section_stack()
            .child(workspace)
            .child(self.gallery_settings(cx))
            .child(self.settings_section("Artwork and surfaces", artwork, cx))
            .child(self.settings_section("Motion and player", player, cx))
            .child(self.settings_section("Details theme media", self.detail_theme_settings(cx), cx))
    }

    pub(super) fn settings_blur(&self, overlay: &SettingsOverlay) -> u8 {
        overlay
            .blur_drag
            .unwrap_or(self.prefs.appearance.settings_blur)
            .min(MAX_SETTINGS_BLUR)
    }

    pub(in crate::ui) fn set_settings_blur(&mut self, value: u8, cx: &mut Context<Self>) {
        if let Some(overlay) = &mut self.settings_overlay
            && overlay.page == SettingsPage::Appearance
        {
            overlay.blur_drag = None;
            let value = value.min(MAX_SETTINGS_BLUR);
            if value != self.prefs.appearance.settings_blur {
                self.update_settings(cx, |p| p.appearance.settings_blur = value);
            }
            cx.notify();
        }
    }

    pub(in crate::ui) fn settings_blur_key(
        &mut self,
        key: &str,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(overlay) = &self.settings_overlay else {
            return false;
        };
        if overlay.page != SettingsPage::Appearance
            || !overlay.nav.scope(BLUR_CONTROL.into(), cx).is_focused(w)
        {
            return false;
        }
        let current = self.settings_blur(overlay);
        let value = match key {
            "left" => current.saturating_sub(1),
            "right" => current.saturating_add(1),
            "home" => 0,
            "end" => MAX_SETTINGS_BLUR,
            _ => return false,
        };
        self.set_settings_blur(value, cx);
        true
    }

    fn finish_blur(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(value) = self.settings_overlay.as_ref().and_then(|o| o.blur_drag) {
            self.set_settings_blur(value, cx);
        }
    }

    fn blur_control(&self, overlay: &SettingsOverlay, compact: bool, cx: &Context<Self>) -> Div {
        let value = self.settings_blur(overlay);
        let focus = overlay.nav.scope(BLUR_CONTROL.into(), cx);
        let accent = self
            .settings_artwork_accent()
            .unwrap_or_else(|| rgb(DEFAULT_ACCENT));
        let rail = crate::ui::playback::SeekRail::default();
        let measured = rail.clone();
        let pressed = rail.clone();
        let slider = div()
            .id(BLUR_CONTROL)
            .relative()
            .flex_1()
            .h(px(34.))
            .flex()
            .items_center()
            .px(px(SEEK_THUMB / 2.))
            .cursor_pointer()
            .rounded_md()
            .border_1()
            .border_color(transparent_black())
            .focus_visible(|d| d.border_color(rgb(FOCUS)))
            .child(
                div()
                    .w_full()
                    .h(px(4.))
                    .rounded_full()
                    .bg(rgba(0xffffff45))
                    .child(
                        div()
                            .relative()
                            .w(relative(value as f32 / MAX_SETTINGS_BLUR as f32))
                            .h_full()
                            .rounded_full()
                            .bg(accent)
                            .child(
                                div()
                                    .absolute()
                                    .right(px(-7.))
                                    .top(px(-5.))
                                    .size(px(14.))
                                    .rounded_full()
                                    .bg(accent),
                            ),
                    ),
            )
            .child(
                canvas(
                    move |b, _, _| {
                        measured.measure(b);
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0()
                .size_full(),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, e: &MouseDownEvent, w, cx| {
                    if let Some(overlay) = &mut s.settings_overlay {
                        overlay.nav.scope(BLUR_CONTROL.into(), cx).focus(w, cx);
                        overlay.blur_drag = pressed.fraction_at(e.position.x).map(blur_value);
                        cx.notify();
                    }
                }),
            )
            .on_mouse_move(cx.listener(move |s, e: &MouseMoveEvent, _, cx| {
                if let Some(overlay) = &mut s.settings_overlay
                    && overlay.blur_drag.is_some()
                    && e.pressed_button == Some(MouseButton::Left)
                {
                    let next = rail.fraction_at(e.position.x).map(blur_value);
                    if next != overlay.blur_drag {
                        overlay.blur_drag = next;
                        cx.notify();
                    }
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::finish_blur))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::finish_blur));
        let slider = accessibility::settings_blur(slider, value, MAX_SETTINGS_BLUR, &focus);
        control_row("Backdrop blur", compact).child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .w(px(206.))
                .child(self.settings_button(slider, cx))
                .child(
                    label(format!("{value} px"), 13., BODY)
                        .w(px(46.))
                        .text_right(),
                ),
        )
    }
}

fn blur_value(fraction: f32) -> u8 {
    (fraction.clamp(0., 1.) * MAX_SETTINGS_BLUR as f32).round() as u8
}

fn control_row(name: &'static str, compact: bool) -> Div {
    div()
        .w_full()
        .px_1()
        .flex()
        .min_h(px(54.))
        .items_center()
        .justify_between()
        .when(compact, |d| d.flex_col().items_start().gap_1().py_2())
        .border_t_1()
        .border_color(rgba(REST_EDGE))
        .child(control_label(name))
}

fn control_label(name: &'static str) -> Div {
    label(name, 15., TEXT).font_weight(FontWeight::SEMIBOLD)
}

fn segments() -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(2.))
        .p(px(3.))
        .rounded(px(9.))
        .bg(rgba(0x030408a0))
        .border_1()
        .border_color(rgba(REST_EDGE))
}

#[cfg(test)]
mod tests {
    use super::{FeaturedBackground, MAX_SETTINGS_BLUR, STYLES, blur_value, sample_mode};

    #[test]
    fn comparison_uses_black_without_overwriting_the_selected_style() {
        for &(mode, _, _) in STYLES {
            assert_eq!(sample_mode(mode, true), FeaturedBackground::OledBlack);
            assert_eq!(sample_mode(mode, false), mode);
        }
    }

    #[test]
    fn blur_scrubbing_stays_inside_the_control() {
        assert_eq!(blur_value(-0.2), 0);
        assert_eq!(blur_value(0.5), 9);
        assert_eq!(blur_value(1.2), MAX_SETTINGS_BLUR);
    }
}
