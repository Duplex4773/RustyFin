use super::*;
use crate::preferences::{
    AppearancePreferences, ArtworkColourIntensity, ArtworkEffect, FeaturedBackground, GalleryMode,
};
use gpui_component::{
    FocusTrapElement as _,
    scroll::{Scrollbar, ScrollbarMode},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::ui) enum SettingsPage {
    Playback,
    Appearance,
    VideoQuality,
    Streaming,
    Tracks,
    Codecs,
    Display,
    Services,
    Profiles,
    Shortcuts,
    Home,
    Downloads,
    Backup,
    #[cfg(all(windows, target_arch = "x86_64"))]
    Updates,
}

impl SettingsPage {
    fn title(self) -> &'static str {
        match self {
            Self::Playback => "Playback behaviour",
            Self::Appearance => "Appearance",
            Self::VideoQuality => "Video quality",
            Self::Streaming => "Streaming and buffer",
            Self::Tracks => "Audio and subtitles",
            Self::Codecs => "Supported codecs",
            Self::Display => "Playback display",
            Self::Services => "Services",
            Self::Profiles => "Profiles",
            Self::Shortcuts => "Controls",
            Self::Home => "Customise Home",
            Self::Downloads => "Downloads",
            Self::Backup => "Settings backup",
            #[cfg(all(windows, target_arch = "x86_64"))]
            Self::Updates => "App updates",
        }
    }

    pub(super) fn category(self) -> Self {
        match self {
            Self::Playback
            | Self::Streaming
            | Self::Tracks
            | Self::Codecs
            | Self::Display
            | Self::Shortcuts => Self::VideoQuality,
            Self::Backup => Self::Profiles,
            page => page,
        }
    }

    pub(super) fn sidebar_target(self) -> (&'static str, usize) {
        match self {
            Self::Codecs => ("settings-sub", Self::VideoQuality as usize),
            Self::VideoQuality
            | Self::Playback
            | Self::Tracks
            | Self::Streaming
            | Self::Shortcuts
            | Self::Display
            | Self::Backup => ("settings-sub", self as usize),
            page => ("settings-main", page as usize),
        }
    }
}

const SETTINGS_RADIUS: f32 = 18.;
// The one-pixel panel border insets the surfaces painted by its children.
const SETTINGS_INNER_RADIUS: f32 = SETTINGS_RADIUS - 1.;
const SETTINGS_GLASS_OPACITY: f32 = 0.72;
const SETTINGS_SIDEBAR: u32 = (BG << 8) | 0xb8;
const PLAYBACK_PAGES: &[SettingsPage] = &[
    SettingsPage::VideoQuality,
    SettingsPage::Playback,
    SettingsPage::Tracks,
    SettingsPage::Streaming,
    SettingsPage::Shortcuts,
    SettingsPage::Display,
];

fn settings_card() -> Div {
    div()
        .w_full()
        .rounded(px(10.))
        .border_1()
        .border_color(rgba(REST_EDGE))
        .bg(rgba((SURFACE << 8) | 0xe8))
}

fn settings_scrollbar(id: &'static str, scroll: &ScrollHandle, accent: Rgba) -> Div {
    div().absolute().inset_0().right(px(3.)).child(
        Scrollbar::vertical(scroll)
            .id(id)
            .mode(ScrollbarMode::Always)
            .viewport_from_layout()
            .styles(move |styles| {
                styles
                    .track(|s| {
                        s.bg(transparent_black())
                            .border_color(transparent_black())
                            .width(px(12.))
                    })
                    .thumb(|s| {
                        s.bg(Rgba { a: 0.32, ..accent })
                            .width(px(3.))
                            .inset(px(5.))
                            .radius(px(2.))
                    })
                    .thumb_hover(|s| s.bg(Rgba { a: 0.56, ..accent }).width(px(4.)))
                    .thumb_active(|s| s.bg(Rgba { a: 0.72, ..accent }).width(px(4.)))
            }),
    )
}

pub(super) fn group() -> Div {
    settings_card()
        .flex_none()
        .flex()
        .flex_col()
        .gap(px(3.))
        .p(px(8.))
}

pub(super) fn rows<const N: usize>(items: [Stateful<Div>; N]) -> Div {
    group().children(items)
}

pub(super) fn section_stack() -> Div {
    div().w_full().min_w_0().flex().flex_col().gap(px(22.))
}

#[derive(IntoElement)]
struct SectionBody {
    open: bool,
    card: Div,
}

impl RenderOnce for SectionBody {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        use std::{cell::Cell, rc::Rc};
        let target = if self.open { 1. } else { 0. };
        let (t, measured) = w.with_global_id("disclosure".into(), |id, w| {
            w.with_element_state(
                id,
                |last: Option<(face_motion::Spring, Rc<Cell<Pixels>>)>, w| {
                    let now = Instant::now();
                    let (mut spring, measured) = last.unwrap_or_else(|| {
                        (
                            face_motion::Spring::settled(target, now),
                            Default::default(),
                        )
                    });
                    let (t, moving) = spring.advance(
                        target,
                        now,
                        (0.20, 0.16),
                        scrolling::animations_enabled(cx),
                    );
                    if moving {
                        w.request_animation_frame();
                    }
                    ((t, measured.clone()), (spring, measured))
                },
            )
        });
        let height = measured.get();
        div()
            .w_full()
            .overflow_hidden()
            .when(t < 1., |d| d.h(height * t))
            .when(self.open || t > 0., |d| {
                d.child(
                    self.card.flex_none().relative().child(
                        canvas(move |b, _, _| measured.set(b.size.height), |_, _, _, _| {})
                            .absolute()
                            .inset_0()
                            .size_full(),
                    ),
                )
            })
    }
}

impl Library {
    pub(super) fn settings_section(
        &self,
        name: &'static str,
        card: Div,
        cx: &mut Context<Self>,
    ) -> Div {
        let open = self
            .settings_overlay
            .as_ref()
            .is_none_or(|overlay| !overlay.nav.collapsed.contains(name));
        let id: ElementId = SharedString::from(format!("section-{name}")).into();
        let header = div()
            .id(id.clone())
            .focusable()
            .tab_stop(true)
            .cursor_pointer()
            .w_full()
            .min_h(px(36.))
            .mb(px(6.))
            .px(px(4.))
            .rounded_md()
            .border_1()
            .border_color(transparent_black())
            .flex()
            .items_center()
            .justify_between()
            .hover(|d| d.bg(rgba(HOVER_FILL)))
            .active(|d| d.bg(rgba(PRESS_FILL)))
            .focus(|d| {
                d.bg(rgba(MICRO_FILL))
                    .border_color(rgb(FOCUS))
                    .shadow(vec![illumination(rgb(FOCUS), 1.)])
            })
            .child(
                section_heading(name, 18.)
                    .font_weight(FontWeight::BOLD)
                    .when_some(self.settings_artwork_accent(), |d, accent| {
                        d.text_color(rgb(TEXT).blend(Rgba { a: 0.38, ..accent }))
                    }),
            )
            .child(icon(if open { "\u{e70e}" } else { "\u{e70d}" }, 11.).text_color(rgb(META)))
            .aria_expanded(open);
        let header = accessibility::button(
            header,
            format!("{name}, {}", if open { "expanded" } else { "collapsed" }),
            None,
            false,
        );
        let header = self
            .settings_button(header, cx)
            .on_click(cx.listener(move |s, _, w, cx| {
                if let Some(overlay) = s.settings_overlay.as_mut()
                    && !overlay.nav.collapsed.remove(name)
                {
                    overlay.nav.collapsed.insert(name);
                }
                s.focus_page_button(id.clone(), w, cx);
                cx.notify();
            }));
        div().w_full().child(
            div()
                .id(name)
                .w_full()
                .child(header)
                .child(SectionBody { open, card }),
        )
    }
}

pub(super) enum SettingAdornment {
    Navigate,
    Switch(bool),
    Action,
    Value(Div),
}

impl From<Div> for SettingAdornment {
    fn from(value: Div) -> Self {
        Self::Value(value)
    }
}

impl Library {
    pub(super) fn settings_artwork_accent(&self) -> Option<Rgba> {
        self.settings_overlay.as_ref()?;
        self.season_colour()
            .or_else(|| self.artwork.glass.surface_colours().map(|c| c.accent))
    }

    pub(super) fn settings_row(
        &self,
        cx: &App,
        id: impl Into<ElementId>,
        glyph: &'static str,
        name: impl Into<SharedString>,
        description: impl Into<SharedString>,
        trailing: impl Into<SettingAdornment>,
    ) -> Stateful<Div> {
        let description = description.into();
        let name = name.into();
        let accent = self.settings_artwork_accent();
        let (trailing, state) = match trailing.into() {
            SettingAdornment::Navigate => (Some(arrow(accent.unwrap_or_else(|| rgb(META)))), None),
            SettingAdornment::Switch(on) => (
                Some(draw_toggle(on, scrolling::animations_enabled(cx), accent)),
                Some(on),
            ),
            SettingAdornment::Action => (None, None),
            SettingAdornment::Value(value) => (Some(value), None),
        };
        let button = div()
            .id(id)
            .group("setting-row")
            .focusable()
            .tab_stop(true)
            .flex_none()
            .w_full()
            .min_h(px(64.))
            .px(px(14.))
            .py(px(11.))
            .flex()
            .items_center()
            .gap_3()
            .rounded(px(10.))
            .border_1()
            .border_color(transparent_black())
            .cursor_pointer()
            .hover(|d| d.bg(rgba(HOVER_FILL)).border_color(rgba(REST_EDGE)))
            .active(|d| d.bg(rgba(PRESS_FILL)))
            .focus(|d| {
                d.bg(rgba(MICRO_FILL))
                    .border_color(rgb(FOCUS))
                    .shadow(vec![illumination(rgb(FOCUS), 1.)])
            })
            .when(state.is_none(), |d| {
                d.child(
                    div()
                        .size(px(34.))
                        .rounded(px(8.))
                        .bg(rgba(HOVER_FILL))
                        .text_color(rgb(BODY))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon(glyph, 18.)),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        label(name.clone(), 15., TEXT)
                            .font_weight(FontWeight::SEMIBOLD)
                            .line_height(px(20.)),
                    )
                    .when(!description.is_empty(), |d| {
                        d.child(label(description, 14., BODY).line_height(px(19.)))
                    }),
            )
            .children(trailing.map(|control| control.flex_none()));
        let button = match state {
            Some(on) => accessibility::switch(button, name, on, None),
            None => accessibility::button(button, name, None, false),
        };
        self.settings_button(button, cx)
    }
}

pub(super) fn toggle(on: bool) -> SettingAdornment {
    SettingAdornment::Switch(on)
}

fn draw_toggle(on: bool, animate: bool, accent: Option<Rgba>) -> Div {
    let target = if on { 1. } else { 0. };
    let off_track = rgb(0x242a36);
    let on_track = accent.map_or_else(|| rgb(TEXT), |a| off_track.blend(Rgba { a: 0.33, ..a }));
    let on_edge = accent.unwrap_or_else(|| rgb(TEXT));
    let on_thumb = accent.unwrap_or_else(|| rgb(BG));
    div().w(px(38.)).h(px(22.)).child(
        canvas(
            |_, _, _| (),
            move |bounds, _, w, _| {
                w.with_global_id("switch-travel".into(), |id, w| {
                    w.with_element_state(id, |state: Option<face_motion::Spring>, w| {
                        let now = Instant::now();
                        let mut spring =
                            state.unwrap_or_else(|| face_motion::Spring::settled(target, now));
                        let (progress, moving) = spring.advance(target, now, (0.18, 0.18), animate);
                        if moving {
                            w.request_animation_frame();
                        }
                        let mix = |off: Rgba, on: Rgba| off.blend(Rgba { a: progress, ..on });
                        w.paint_quad(quad(
                            bounds,
                            px(11.),
                            mix(off_track, on_track),
                            px(1.),
                            mix(rgb(0x626d7e), on_edge),
                            BorderStyle::Solid,
                        ));
                        let thumb = Bounds::new(
                            bounds.origin + point(px(3. + 16. * progress), px(3.)),
                            size(px(16.), px(16.)),
                        );
                        w.paint_quad(
                            fill(thumb, mix(rgb(0xb7c2d2), on_thumb)).corner_radii(px(8.)),
                        );
                        ((), spring)
                    });
                });
            },
        )
        .size_full(),
    )
}

fn arrow(accent: Rgba) -> Div {
    div()
        .size(px(30.))
        .rounded_full()
        .border_1()
        .border_color(rgba(REST_EDGE))
        .bg(rgba(MICRO_FILL))
        .flex()
        .items_center()
        .justify_center()
        .group_hover("setting-row", |d| d.bg(rgba(HOVER_FILL)))
        .child(
            svg()
                .path("icons/chevron-right.svg")
                .size(px(14.))
                .flex_none()
                .text_color(accent)
                .group_hover("setting-row", |s| s.text_color(rgb(TEXT))),
        )
}

impl Library {
    pub(super) fn category(
        &self,
        page: SettingsPage,
        glyph: &'static str,
        description: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        self.settings_row(
            cx,
            page.title(),
            glyph,
            page.title(),
            description,
            SettingAdornment::Navigate,
        )
        .on_click(cx.listener(move |s, _, w, cx| s.open_settings(page, w, cx)))
    }

    fn detail_theme_settings(&self, cx: &mut Context<Self>) -> Div {
        rows([
            self.settings_row(
                cx,
                "detail-theme-songs",
                "\u{e8d6}",
                "Theme songs",
                "Play theme music supplied by Jellyfin on movie and series details",
                toggle(self.prefs.detail_theme_songs),
            )
            .on_click(cx.listener(|s, _, _, cx| {
                s.update_settings(cx, |settings| {
                    settings.detail_theme_songs = !settings.detail_theme_songs
                });
            })),
            self.settings_row(
                cx,
                "detail-theme-backdrops",
                "\u{e714}",
                "Video backdrops",
                "Play silent theme videos supplied by Jellyfin on movie and series details",
                toggle(self.prefs.detail_theme_backdrops),
            )
            .on_click(cx.listener(|s, _, _, cx| {
                s.update_settings(cx, |settings| {
                    settings.detail_theme_backdrops = !settings.detail_theme_backdrops
                });
            })),
        ])
    }

    fn download_settings(&self, cx: &mut Context<Self>) -> Div {
        let download_destination = self.prefs.download_destination.as_ref().map_or_else(
            || "Default app storage".into(),
            |path| path.display().to_string(),
        );
        rows([self
            .settings_row(
                cx,
                "settings-downloads",
                "\u{e8b7}",
                "Offline library",
                "View saved media and manage downloads",
                SettingAdornment::Navigate,
            )
            .on_click(cx.listener(|s, _, w, cx| s.navigate(Screen::Downloads, w, cx)))])
        .when(self.downloads.profile.is_some(), |group| {
            group
                .child(
                    self.settings_row(
                        cx,
                        "choose-download-destination",
                        "\u{e8b7}",
                        "Download destination",
                        download_destination,
                        SettingAdornment::Action,
                    )
                    .on_click(cx.listener(|s, _, w, cx| s.choose_download_destination(w, cx))),
                )
                .child(
                    div()
                        .px(px(13.))
                        .pb_2()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(label(
                            "New downloads use the selected folder. Existing downloads stay where they are.",
                            14.,
                            BODY,
                        ))
                        .when(self.prefs.download_destination.is_some(), |row| {
                            row.child(
                                div().child(
                                    self.settings_choice(cx, "reset-download-destination", "Use default folder", false)
                                        .on_click(cx.listener(|s, _, _, cx| {
                                            s.update_settings(cx, |settings| settings.download_destination = None);
                                        })),
                                ),
                            )
                        }),
                )
        })
        .child(
            div()
                .px(px(13.))
                .py_3()
                .flex()
                .flex_col()
                .gap_2()
                .child(section_heading("Download codec", 15.))
                .child(label(
                    "Video format Jellyfin uses for compressed downloads",
                    14.,
                    BODY,
                ))
                .child(
                    div().flex().flex_wrap().gap_2().children(
                        [
                            crate::jellyfin::TranscodeCodec::H265,
                            crate::jellyfin::TranscodeCodec::H264,
                        ]
                        .into_iter()
                        .enumerate()
                        .map(|(index, codec)| {
                            self.settings_choice(
                                cx,
                                ("download-codec", index),
                                codec.label(),
                                self.prefs.download_transcode_codec == codec,
                            )
                            .on_click(cx.listener(
                                move |s, _, _, cx| {
                                    s.update_settings(cx, |settings| {
                                        settings.download_transcode_codec = codec
                                    });
                                },
                            ))
                        }),
                    ),
                ),
        )
    }

    fn settings_backup(&self, cx: &mut Context<Self>) -> Div {
        rows([
            self.settings_row(
                cx,
                "export-prefs",
                "\u{e898}",
                "Export settings",
                "Save this profile’s preferences to a file",
                SettingAdornment::Action,
            )
            .on_click(cx.listener(|s, _, w, cx| s.settings_file(true, w, cx))),
            self.settings_row(
                cx,
                "import-prefs",
                "\u{e896}",
                "Import settings",
                "Restore preferences from a RustyFin settings file",
                SettingAdornment::Action,
            )
            .on_click(cx.listener(|s, _, w, cx| s.settings_file(false, w, cx))),
        ])
    }

    fn preview_motion_enabled(&self, cx: &App) -> bool {
        !self.prefs.appearance.reduce_motion
            && scrolling::animations_enabled(cx)
            && self.prefs.appearance.live_backdrops != ArtworkEffect::Off
    }

    fn preview_motion(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.preview_motion_enabled(cx) {
            return;
        }
        let Some(overlay) = &mut self.settings_overlay else {
            return;
        };
        let start = std::time::Instant::now();
        overlay.compare_off = false;
        overlay.preview_started = Some(start);
        cx.notify();
        cx.spawn_in(w, async move |view, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(40))
                    .await;
                let running = view.update_in(cx, |s, w, cx| {
                    let active = w.is_window_active() && s.preview_motion_enabled(cx);
                    let Some(overlay) = &mut s.settings_overlay else {
                        return false;
                    };
                    if overlay.preview_started != Some(start) {
                        return false;
                    }
                    let running = active
                        && overlay.page == SettingsPage::Appearance
                        && start.elapsed().as_secs_f32() < 17.;
                    if !running {
                        overlay.preview_started = None;
                    }
                    cx.notify();
                    running
                });
                if !running.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    fn preview_controls(&self, cx: &Context<Self>) -> Option<Div> {
        let off = self
            .settings_overlay
            .as_ref()
            .is_some_and(|o| o.compare_off);
        let playing = self
            .settings_overlay
            .as_ref()
            .is_some_and(|o| o.preview_started.is_some());
        if !off
            && self.prefs.appearance.adaptive_light == ArtworkEffect::Off
            && !self.preview_motion_enabled(cx)
        {
            return None;
        }
        Some(
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .items_center()
                .child(label(
                    if off {
                        "Preview · Effects off"
                    } else {
                        "Preview"
                    },
                    14.,
                    BODY,
                ))
                .child(
                    self.settings_choice(
                        cx,
                        "compare-artwork-effects",
                        if off {
                            "Show selected effects"
                        } else {
                            "Compare with Off"
                        },
                        off,
                    )
                    .on_click(cx.listener(|s, _, _, cx| {
                        if let Some(overlay) = &mut s.settings_overlay {
                            overlay.compare_off = !overlay.compare_off;
                            overlay.preview_started = None;
                            cx.notify();
                        }
                    })),
                )
                .when(self.preview_motion_enabled(cx), |d| {
                    d.child(
                        self.settings_choice(
                            cx,
                            "preview-live-backdrops",
                            if playing {
                                "Replay motion"
                            } else {
                                "Preview motion"
                            },
                            playing,
                        )
                        .on_click(cx.listener(|s, _, w, cx| s.preview_motion(w, cx))),
                    )
                }),
        )
    }

    fn background_choice(
        &self,
        index: usize,
        mode: FeaturedBackground,
        name: &'static str,
        cx: &App,
    ) -> Stateful<Div> {
        let active = self.prefs.home.featured.background == mode;
        let accent = self.cinema_accent();
        let frame = self
            .artwork
            .marquee_layers()
            .last()
            .map(|(image, _)| image)
            .or_else(|| match &self.state.screen {
                Screen::Detail(item, _) => self.artwork.get(crate::ui::artwork::background(item)),
                _ => None,
            });
        let (dominant, secondary) = self
            .artwork
            .glass
            .surface_colours()
            .map(|colours| (colours.dominant, colours.secondary))
            .unwrap_or((rgb(0x345c79), rgb(0xd78050)));
        let strength = match self.prefs.home.featured.colour_intensity {
            ArtworkColourIntensity::Subtle => 0.42,
            ArtworkColourIntensity::Vivid => 0.68,
            ArtworkColourIntensity::Bold => 0.92,
        };
        let ink = |tint| {
            rgb(0).blend(Rgba {
                a: strength,
                ..tint
            })
        };
        let (edge, centre) = match mode {
            FeaturedBackground::OledBlack => (rgb(0), rgba(0)),
            FeaturedBackground::ArtworkHalo => (
                rgb(0),
                Rgba {
                    a: 0.48,
                    ..ink(dominant)
                },
            ),
            FeaturedBackground::ArtworkWash => (
                ink(dominant),
                Rgba {
                    a: 0.45,
                    ..ink(secondary)
                },
            ),
        };
        let radius = px(8.);
        let layer = |angle, left, right| {
            div()
                .absolute()
                .inset_0()
                .rounded_t(radius)
                .bg(linear_gradient(
                    angle,
                    linear_color_stop(left, 0.),
                    linear_color_stop(right, 1.),
                ))
        };
        let overlay = self.settings_overlay.as_ref();
        let mut prefs = self.prefs.appearance;
        prefs.reduce_motion |= !scrolling::animations_enabled(cx);
        let light = if overlay.is_some_and(|o| o.compare_off) {
            None
        } else {
            let elapsed = overlay
                .and_then(|o| o.preview_started)
                .map(|t| t.elapsed())
                .unwrap_or_default();
            self.artwork.glass.preview_light(prefs, elapsed)
        };
        let preview = div()
            .relative()
            .w_full()
            .h(px(102.))
            .rounded_t(radius)
            .bg(linear_gradient(
                125.,
                linear_color_stop(dominant, 0.),
                linear_color_stop(secondary, 1.),
            ))
            .children(frame.map(|image| {
                img(image)
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(ObjectFit::Cover)
                    .rounded_t(radius)
            }))
            .child(layer(90., edge, centre))
            .when(mode != FeaturedBackground::ArtworkWash, |d| {
                d.child(layer(
                    180.,
                    rgba(0),
                    rgba(if mode == FeaturedBackground::OledBlack {
                        0x000000ff
                    } else {
                        0x000000a0
                    }),
                ))
            })
            .children(light)
            .child(
                div()
                    .absolute()
                    .bottom_2()
                    .left_2()
                    .child(crate::navigation_icons::play_fin(87., 22.)),
            );
        let button = div()
            .id(("featured-background", index))
            .flex_1()
            .min_w(px(154.))
            .rounded(px(10.))
            .border_2()
            .border_color(if active { accent } else { rgba(REST_EDGE) })
            .bg(if active {
                Rgba { a: 0.14, ..accent }
            } else {
                rgba(0x080a1066)
            })
            .cursor_pointer()
            .hover(|d| d.bg(rgb(ACTIVE)))
            .child(preview)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_2()
                    .py_2()
                    .child(label(name, 13., TEXT).font_weight(FontWeight::SEMIBOLD))
                    .when(active, |d| {
                        d.child(icon("\u{e73e}", 13.).text_color(accent))
                    }),
            );
        self.settings_button(accessibility::button(button, name, None, active), cx)
    }

    fn appearance_settings(&self, cx: &mut Context<Self>) -> Div {
        let current = self.prefs.home.featured.background;
        let choices = [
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
        let description = choices
            .iter()
            .find_map(|&(mode, _, description)| (current == mode).then_some(description));
        let background = group().child(
            div()
                .p_3()
                .flex()
                .flex_col()
                .gap_2()
                .child(section_heading("Featured background", 18.))
                .child(label(
                    "Used on Discover and on movie, TV show and collection pages.",
                    14.,
                    BODY,
                ))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .children(choices.into_iter().enumerate().map(
                            |(index, (mode, name, _))| {
                                self.background_choice(index, mode, name, cx)
                                    .on_click(cx.listener(move |s, _, _, cx| {
                                        if s.prefs.home.featured.background != mode {
                                            s.update_settings(cx, |settings| {
                                                settings.home.featured.background = mode
                                            });
                                        }
                                    }))
                            },
                        )),
                )
                .children(self.preview_controls(cx))
                .children(description.map(|text| label(text, 14., BODY)))
                .when(current != FeaturedBackground::OledBlack, |panel| {
                    let current = self.prefs.home.featured.colour_intensity;
                    panel
                        .child(section_heading("Artwork colour intensity", 15.))
                        .child(
                            div().flex().flex_wrap().gap_2().children(
                                [
                                    (ArtworkColourIntensity::Subtle, "Subtle"),
                                    (ArtworkColourIntensity::Vivid, "Vivid"),
                                    (ArtworkColourIntensity::Bold, "Bold"),
                                ]
                                .into_iter()
                                .enumerate()
                                .map(
                                    |(index, (intensity, name))| {
                                        self.settings_choice(
                                            cx,
                                            ("artwork-intensity", index),
                                            name,
                                            current == intensity,
                                        )
                                        .on_click(
                                            cx.listener(move |s, _, _, cx| {
                                                if s.prefs.home.featured.colour_intensity
                                                    != intensity
                                                {
                                                    s.update_settings(cx, |settings| {
                                                        settings.home.featured.colour_intensity =
                                                            intensity;
                                                    });
                                                }
                                            }),
                                        )
                                    },
                                ),
                            ),
                        )
                }),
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
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.update_settings(cx, |settings| {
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
                "artwork-glass-navigation",
                "Artwork glass navigation",
                "Blend the centred tabs and toolbar with the featured artwork",
                |p| &mut p.artwork_glass_navigation,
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
                "show-technical-badges",
                "Show technical badges",
                "Show resolution, dynamic range and codec on artwork cards",
                |p| &mut p.show_technical_badges,
            ),
            row(
                "show-rating-badges",
                "Show rating badges",
                "Show score badges on posters",
                |p| &mut p.show_rating_badges,
            ),
        ]);
        let motion = rows([
            row(
                "reduce-motion",
                "Reduce motion",
                "Use immediate transitions and pause automatic featured rotation",
                |p| &mut p.reduce_motion,
            ),
            row(
                "blur-player-dock",
                "Blur the player dock",
                "Soften the picture behind the playback controls when supported",
                |p| &mut p.blur_player_dock,
            ),
        ]);
        let effects = group().child(
            div().p_3().flex().flex_col().gap_3()
                .child(self.effect_choice(
                    "adaptive-light", "Adaptive light",
                    "Carry colours from the edges of the artwork into the banner and shelf below.",
                    |a| &mut a.adaptive_light, cx))
                .child(self.effect_choice(
                    "live-backdrops", "Live backdrops",
                    if appearance.reduce_motion || !scrolling::animations_enabled(cx) {
                        "Paused by Reduce motion. Your strength is saved."
                    } else {
                        "Slowly shift light over artwork. Pauses while scrolling, playing video or using another window."
                    },
                    |a| &mut a.live_backdrops, cx))
        );
        section_stack()
            .child(background)
            .child(effects)
            .child(self.gallery_settings(cx))
            .child(self.settings_section("Artwork and surfaces", artwork, cx))
            .child(self.settings_section("Motion and player", motion, cx))
            .child(self.settings_section("Details theme media", self.detail_theme_settings(cx), cx))
    }

    fn effect_choice(
        &self,
        id: &'static str,
        title: &'static str,
        description: &'static str,
        field: fn(&mut AppearancePreferences) -> &mut ArtworkEffect,
        cx: &Context<Self>,
    ) -> Div {
        let mut appearance = self.prefs.appearance;
        let current = *field(&mut appearance);
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(section_heading(title, 16.))
            .child(label(description, 14., BODY))
            .child(
                div().flex().flex_wrap().gap_2().mt_1().children(
                    [
                        (ArtworkEffect::Off, "Off"),
                        (ArtworkEffect::Subtle, "Subtle"),
                        (ArtworkEffect::Vivid, "Vivid"),
                        (ArtworkEffect::Bold, "Bold"),
                    ]
                    .into_iter()
                    .enumerate()
                    .map(|(i, (level, name))| {
                        self.named_settings_choice(
                            cx,
                            (id, i),
                            name,
                            format!("{title}, {name}"),
                            current == level,
                        )
                        .on_click(cx.listener(move |s, _, _, cx| {
                            if let Some(overlay) = &mut s.settings_overlay {
                                overlay.compare_off = false;
                                overlay.preview_started = None;
                                cx.notify();
                            }
                            if current != level {
                                s.update_settings(cx, |prefs| {
                                    *field(&mut prefs.appearance) = level
                                });
                            }
                        }))
                    }),
                ),
            )
    }

    fn gallery_settings(&self, cx: &mut Context<Self>) -> Div {
        let current = self.prefs.appearance.gallery_mode;
        let options = [
            (GalleryMode::Off, "Off"),
            (GalleryMode::Artwork, "Artwork"),
            (GalleryMode::ArtworkThenBlack, "Artwork then black"),
        ];
        group().child(
            div().p_3().flex().flex_col().gap_2()
                .child(section_heading("Gallery Mode", 18.))
                .child(label(
                    "Show movie and TV artwork after two idle minutes in the library. Move the pointer or press a key to return.",
                    14., BODY,
                ))
                .child(
                    div().flex().flex_wrap().gap_2().children(options.into_iter().enumerate().map(
                        |(index, (mode, name))| {
                            self.settings_choice(cx, ("gallery-mode", index), name, current == mode)
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    if s.prefs.appearance.gallery_mode != mode {
                                        s.update_settings(cx, |settings| settings.appearance.gallery_mode = mode);
                                    }
                                }))
                        },
                    )),
                )
                .when(current == GalleryMode::ArtworkThenBlack, |panel| {
                    panel.child(label("Fade to pure black after five minutes.", 14., BODY))
                })
                .child(
                    div().flex().child(self.service_button(cx, "start-gallery", "Start now", None, false, true)
                        .on_click(cx.listener(|s, _, w, cx| s.start_gallery(true, w, cx)))),
                ),
        )
    }

    fn profile_settings(&self, cx: &mut Context<Self>) -> Div {
        let active = self.server.as_ref().and_then(Server::identity);
        let mut accounts = group();
        for (i, account) in self.accounts.iter().enumerate() {
            let account = account.profile();
            let key = account.key();
            let selected = active.is_some_and(|active| active.key == key);
            accounts = accounts.child(
                self.settings_row(
                    cx,
                    ("profile", i),
                    ACCOUNT,
                    account
                        .username
                        .clone()
                        .unwrap_or_else(|| "Jellyfin".into()),
                    account.server.clone(),
                    if selected {
                        SettingAdornment::Value(icon("\u{e73e}", 16.))
                    } else {
                        SettingAdornment::Action
                    },
                )
                .on_click(cx.listener(move |s, _, w, cx| s.choose_account(&key, w, cx))),
            );
        }
        accounts
            .child(
                self.settings_row(
                    cx,
                    "add-profile",
                    "\u{e710}",
                    "Add connection",
                    "Connect another Jellyfin account or server",
                    SettingAdornment::Navigate,
                )
                .on_click(cx.listener(|s, _, w, cx| s.add_connection(w, cx))),
            )
            .child(
                self.settings_row(
                    cx,
                    "search-all-servers",
                    SEARCH,
                    "Use all servers in Discover and Search",
                    "Include libraries from your other connected servers",
                    toggle(self.prefs.network.all_servers),
                )
                .on_click(cx.listener(|s, _, _, cx| {
                    if s.update_settings(cx, |settings| {
                        settings.network.all_servers = !settings.network.all_servers;
                    }) {
                        s.reset_home_cache();
                    }
                })),
            )
            .child(
                self.settings_row(
                    cx,
                    "sign-out",
                    "\u{f3b1}",
                    "Sign out",
                    "Disconnect the current Jellyfin account",
                    SettingAdornment::Action,
                )
                .on_click(cx.listener(|s, _, w, cx| s.sign_out(w, cx))),
            )
    }

    fn shortcuts_settings(&self, cx: &mut Context<Self>) -> Div {
        let mut list = group();
        for &(id, name, default) in crate::ui::customization::SHORTCUTS {
            let value = if self.rebind == Some(id) {
                "Press a key…".into()
            } else {
                self.prefs.binding(id, default)
            };
            list = list.child(
                self.settings_row(cx, id, "\u{e765}", name, "", label(value, 14., TEXT))
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.rebind = Some(id);
                        if let Some(overlay) = &s.settings_overlay {
                            overlay.focus.focus(w, cx);
                        }
                        cx.notify();
                    })),
            );
        }
        let list = list.child(
            self.settings_row(
                cx,
                "reset-keys",
                REFRESH,
                "Restore default shortcuts",
                "",
                SettingAdornment::Action,
            )
            .on_click(cx.listener(|s, _, _, cx| {
                if s.update_settings(cx, |settings| settings.shortcuts.clear()) {
                    s.rebind = None;
                }
            })),
        );
        #[cfg(any(windows, target_os = "linux"))]
        let list = section_stack()
            .child(self.controller_guide(cx))
            .child(self.settings_section("Keyboard shortcuts", list, cx));
        list
    }

    fn settings_sidebar(
        &self,
        overlay: &SettingsOverlay,
        width: Pixels,
        cx: &mut Context<Self>,
    ) -> Div {
        use SettingsPage::*;
        type SidebarEntry = (SettingsPage, &'static str, &'static str);
        let groups: &[(&str, &[SidebarEntry])] = &[
            (
                "Interface",
                &[
                    (Appearance, "Appearance", "nav/settings"),
                    (Home, "Discover", "nav/home"),
                ],
            ),
            (
                "Media",
                &[
                    (VideoQuality, "Playback", "nav/shows"),
                    (Downloads, "Downloads", DOWNLOAD_ICON),
                ],
            ),
            (
                "Connections",
                &[
                    (Profiles, "Profiles", "nav/profiles"),
                    (Services, "Services", "nav/libraries"),
                ],
            ),
            #[cfg(all(windows, target_arch = "x86_64"))]
            ("Application", &[(Updates, "App updates", "nav/settings")]),
        ];
        let list =
            div()
                .flex()
                .flex_col()
                .gap_4()
                .children(groups.iter().map(|(heading, entries)| {
                    let mut group = div().flex().flex_col().gap_1().child(
                        label(*heading, 12., META)
                            .font_weight(FontWeight::SEMIBOLD)
                            .ml(px(9.))
                            .mb(px(2.)),
                    );
                    for &(page, name, glyph) in *entries {
                        let children = match page {
                            VideoQuality => PLAYBACK_PAGES,
                            Profiles => &[Backup],
                            _ => &[],
                        };
                        let selected = overlay.page.category() == page;
                        let expanded = (!children.is_empty()).then_some(selected);
                        group = group.child(self.settings_sidebar_link(
                            overlay,
                            page,
                            name,
                            Some(glyph),
                            selected,
                            expanded,
                            cx,
                        ));
                        if expanded == Some(true) {
                            group = group.child(
                                div()
                                    .ml(px(15.))
                                    .pl(px(7.))
                                    .border_l_1()
                                    .border_color(rgba(REST_EDGE))
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.))
                                    .children(
                                        children
                                            .iter()
                                            .copied()
                                            .filter(|&child| {
                                                child != Display
                                                    || crate::player::PLAYBACK_CAPS.display_controls
                                            })
                                            .map(|child| {
                                                let name = match child {
                                                    Shortcuts => "Controls",
                                                    Streaming => "Streaming",
                                                    _ => child.title(),
                                                };
                                                let selected = child == overlay.page
                                                    || (child == VideoQuality
                                                        && overlay.page == Codecs);
                                                self.settings_sidebar_link(
                                                    overlay, child, name, None, selected, None, cx,
                                                )
                                            }),
                                    ),
                            );
                        }
                    }
                    group
                }));
        div()
            .relative()
            .w(width)
            .min_h_0()
            .flex_none()
            .border_r_1()
            .border_color(rgba(REST_EDGE))
            .rounded_bl(px(SETTINGS_INNER_RADIUS))
            .bg(rgba(SETTINGS_SIDEBAR))
            .child(
                div()
                    .id("settings-sidebar")
                    .size_full()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&overlay.sidebar_scroll)
                    .pl(px(12.))
                    .pr(px(14.))
                    .pt(px(15.))
                    .pb(px(24.))
                    .child(list),
            )
            .child(settings_scrollbar(
                "settings-sidebar-scrollbar",
                &overlay.sidebar_scroll,
                self.settings_artwork_accent().unwrap_or_else(|| rgb(BODY)),
            ))
    }

    #[allow(clippy::too_many_arguments)]
    fn settings_sidebar_link(
        &self,
        overlay: &SettingsOverlay,
        page: SettingsPage,
        name: &'static str,
        glyph: Option<&'static str>,
        selected: bool,
        expanded: Option<bool>,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let id = (
            if glyph.is_some() {
                "settings-main"
            } else {
                "settings-sub"
            },
            page as usize,
        );
        let accent = self.settings_artwork_accent().unwrap_or_else(|| rgb(BODY));
        let (fill, hover) = match (selected, expanded.is_some()) {
            (true, false) => (Rgba { a: 0.15, ..accent }, Rgba { a: 0.22, ..accent }),
            (true, true) => (rgba(0xffffff10), rgba(0xffffff1d)),
            (false, _) => (transparent_black().into(), rgba(MICRO_FILL)),
        };
        let button = div()
            .id(id)
            .focusable()
            .tab_stop(true)
            .w_full()
            .min_h(px(if glyph.is_some() { 36. } else { 30. }))
            .px_2()
            .py_1()
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded_md()
            .border_1()
            .border_color(transparent_black())
            .cursor_pointer()
            .bg(fill)
            .hover(move |d| d.bg(hover))
            .active(|d| d.bg(rgba(GLASS_FILL)))
            .focus_visible(|d| {
                d.border_color(rgb(FOCUS))
                    .shadow(vec![illumination(rgb(FOCUS), 1.)])
            })
            .when(selected && glyph.is_none(), |d| {
                d.child(
                    div()
                        .absolute()
                        .left_0()
                        .top(px(7.))
                        .bottom(px(7.))
                        .w(px(2.))
                        .rounded_full()
                        .bg(accent),
                )
            })
            .when_some(glyph, |d, glyph| {
                d.child(svg_icon(glyph, 16., BODY).text_color(if selected {
                    accent
                } else {
                    rgb(BODY)
                }))
            })
            .child(
                label(
                    name,
                    if glyph.is_some() { 14. } else { 13. },
                    if selected { TEXT } else { BODY },
                )
                .flex_1()
                .min_w_0()
                .font_weight(if selected {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                }),
            )
            .when_some(expanded, |d, expanded| {
                d.child(
                    icon(if expanded { "\u{e70d}" } else { NEXT }, 10.)
                        .text_color(rgb(META))
                        .flex_none(),
                )
            });
        self.sidebar_button(
            overlay,
            accessibility::button(button, name, None, selected),
            cx,
        )
        .on_click(cx.listener(move |s, _, w, cx| {
            s.open_settings(page, w, cx);
            if let Some(overlay) = &s.settings_overlay {
                overlay
                    .nav
                    .scope(page.sidebar_target().into(), cx)
                    .focus(w, cx);
            }
        }))
    }

    pub(super) fn settings_panel(
        &self,
        overlay: &SettingsOverlay,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        overlay.nav.begin_layout();
        let page = overlay.page;
        let viewport = w.viewport_size();
        let (dominant, ink, accent) = self.artwork.glass.surface_colours().map_or_else(
            || (rgb(SURFACE), rgb(BG), rgb(BODY)),
            |colours| {
                (
                    colours.dominant,
                    rgb(BG).blend(Rgba {
                        a: 0.38,
                        ..colours.secondary
                    }),
                    colours.accent,
                )
            },
        );
        let accent = self.season_colour().unwrap_or(accent);
        let side = if viewport.width >= px(720.) {
            (viewport.width * 0.075).min(px(80.))
        } else {
            px(12.)
        };
        let margin = (viewport.height * 0.07).clamp(px(12.), px(46.));
        let available = viewport.height - titlebar::height(w) - 2. * margin;
        let header = div()
            .rounded_t(px(SETTINGS_INNER_RADIUS))
            .flex_none()
            .flex()
            .items_center()
            .gap_3()
            .pl(px(if viewport.width >= px(720.) { 24. } else { 16. }))
            .pr(px(14.))
            .py(px(8.))
            .bg(linear_gradient(
                90.,
                linear_color_stop(
                    Rgba {
                        a: 0.90,
                        ..dominant
                    },
                    0.,
                ),
                linear_color_stop(Rgba { a: 0.90, ..ink }, 0.82),
            ))
            .border_b_1()
            .border_color(rgba(REST_EDGE))
            .when(overlay.has_parent(), |d| {
                d.child(
                    self.settings_header_button(overlay, "Back in Settings", BACK, cx)
                        .on_click(cx.listener(|s, _, w, cx| s.back_settings(w, cx))),
                )
            })
            .child(page_heading("Settings", 22.))
            .child(div().flex_1())
            .when(viewport.width >= px(480.), |d| {
                d.child(
                    div()
                        .flex_none()
                        .text_sm()
                        .text_color(rgb(BODY))
                        .font_weight(FontWeight::MEDIUM)
                        .child(format!("RustyFin {}", crate::app_version())),
                )
            })
            .child(
                self.settings_header_button(overlay, "Close Settings", "\u{e711}", cx)
                    .on_click(cx.listener(|s, _, w, cx| s.close_settings(w, cx))),
            );
        let panel_width = (viewport.width - 2. * side).min(px(1120.));
        let sidebar_width = (panel_width * 0.22).clamp(px(184.), px(212.));
        let padding = px(if panel_width >= px(820.) { 24. } else { 14. });
        let card = |form: Div| settings_card().p_2().child(form);
        let body = match page {
            SettingsPage::Appearance => self.appearance_settings(cx),
            SettingsPage::Profiles => self.profile_settings(cx),
            SettingsPage::Shortcuts => self.shortcuts_settings(cx),
            SettingsPage::Home => self.home_settings(cx),
            SettingsPage::Downloads => self.download_settings(cx),
            SettingsPage::Backup => self.settings_backup(cx),
            #[cfg(all(windows, target_arch = "x86_64"))]
            SettingsPage::Updates => self.app_updates(cx),
            SettingsPage::Display => card(self.display_settings(cx).px_4().py_3()),
            SettingsPage::Playback => self.playback_settings(cx),
            SettingsPage::VideoQuality => self.video_quality_settings(cx),
            SettingsPage::Streaming => self.streaming_settings(cx),
            SettingsPage::Tracks => self.track_settings(cx),
            SettingsPage::Codecs => self.hardware_codec_settings(cx),
            SettingsPage::Services => section_stack()
                .child(card(self.seerr_settings(true, cx)))
                .child(card(self.anime_settings(true, cx)))
                .child(card(self.other_services(cx))),
        };
        div()
            .id("settings-overlay")
            .absolute()
            .inset_0()
            .occlude()
            .children(accessibility::modal_boundary())
            .child(
                div()
                    .id("settings-backdrop")
                    .absolute()
                    .inset_0()
                    .backdrop_blur(px(4.))
                    .bg(rgba(0x00000062))
                    .on_click(cx.listener(|s, _, w, cx| s.close_settings(w, cx))),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .px(side)
                    .pt(titlebar::height(w) + margin)
                    .pb(margin)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .id("settings-surface")
                            .role(gpui::accesskit::Role::Dialog)
                            .aria_label(page.title())
                            .occlude()
                            .w_full()
                            .max_w(px(1120.))
                            .h(available.clamp(px(0.), px(800.)))
                            .flex()
                            .flex_col()
                            .overflow_hidden()
                            .rounded(px(SETTINGS_RADIUS))
                            .border_1()
                            .border_color(Rgba { a: 0.22, ..accent })
                            .bg(linear_gradient(
                                135.,
                                linear_color_stop(
                                    Rgba {
                                        a: SETTINGS_GLASS_OPACITY,
                                        ..dominant
                                    },
                                    0.,
                                ),
                                linear_color_stop(
                                    Rgba {
                                        a: SETTINGS_GLASS_OPACITY,
                                        ..ink
                                    },
                                    0.82,
                                ),
                            ))
                            .shadow(vec![panel_shadow()])
                            .focus_trap("settings-focus", &overlay.focus)
                            .child(header)
                            .child(
                                div()
                                    .flex()
                                    .flex_1()
                                    .min_h_0()
                                    .child(self.settings_sidebar(overlay, sidebar_width, cx))
                                    .child(
                                        div()
                                            .relative()
                                            .flex_1()
                                            .min_w_0()
                                            .min_h_0()
                                            .child(
                                                div()
                                                    .id("settings-scroll")
                                                    .size_full()
                                                    .min_h_0()
                                                    .overflow_y_scroll()
                                                    .track_scroll(&overlay.scroll)
                                                    .px(padding)
                                                    .pt(px(20.))
                                                    .pb(px(30.))
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .flex_col()
                                                            .when(
                                                                page.category()
                                                                    == SettingsPage::VideoQuality,
                                                                |d| {
                                                                    d.child(
                                                                        label(
                                                                            "Playback", 13., BODY,
                                                                        )
                                                                        .text_color(accent),
                                                                    )
                                                                },
                                                            )
                                                            .child(
                                                                page_heading(page.title(), 27.)
                                                                    .mb_4(),
                                                            )
                                                            .child(reveal_panel(
                                                                body,
                                                                ("settings-page", page as usize),
                                                                point(px(8.), px(0.)),
                                                                cx,
                                                            )),
                                                    ),
                                            )
                                            .child(settings_scrollbar(
                                                "settings-content-scrollbar",
                                                &overlay.scroll,
                                                accent,
                                            )),
                                    ),
                            )
                            .child(overlay.reveal_focused())
                            .children(self.action_notice(cx)),
                    ),
            )
            .when(titlebar::visible(w), |d| {
                d.child(
                    titlebar::drag_area(w)
                        .absolute()
                        .top_0()
                        .left_0()
                        .right(px(titlebar::BUTTONS_WIDTH))
                        .h(titlebar::height(w)),
                )
                .child(titlebar::buttons(w, cx))
                .when(!w.is_maximized(), |d| d.child(titlebar::top_resize_edge()))
            })
    }
}
