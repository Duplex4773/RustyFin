use super::*;
use crate::preferences::{
    AppearancePreferences, ArtworkColourIntensity, FeaturedBackground, GalleryMode,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::ui) enum SettingsPage {
    Overview,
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
}

impl SettingsPage {
    fn title(self) -> &'static str {
        match self {
            Self::Overview => "Settings",
            Self::Playback => "Video playback",
            Self::Appearance => "Appearance",
            Self::VideoQuality => "Video quality",
            Self::Streaming => "Streaming and buffer",
            Self::Tracks => "Audio and subtitles",
            Self::Codecs => "Supported codecs",
            Self::Display => "Playback display",
            Self::Services => "Services",
            Self::Profiles => "Profiles",
            Self::Shortcuts => "Video player controls",
            Self::Home => "Customise Home",
        }
    }
}

pub(super) fn group() -> Div {
    glass_panel(div())
        .flex_none()
        .w_full()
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
        let open = !self.state.settings_nav.collapsed.contains(name);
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
            .focus(|d| d.bg(rgba(MICRO_FILL)).border_color(rgb(FOCUS)))
            .child(section_heading(name, 18.).font_weight(FontWeight::BOLD))
            .child(icon(if open { "\u{e70e}" } else { "\u{e70d}" }, 11.).text_color(rgb(META)))
            .aria_expanded(open);
        let header = accessibility::button(
            header,
            format!("{name}, {}", if open { "expanded" } else { "collapsed" }),
            None,
            false,
        );
        let header = self
            .page_button(header, cx)
            .on_click(cx.listener(move |s, _, w, cx| {
                if !s.state.settings_nav.collapsed.remove(name) {
                    s.state.settings_nav.collapsed.insert(name);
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

pub(super) fn settings_columns(wide: bool, first: Div, second: Div) -> Div {
    div()
        .w_full()
        .flex()
        .gap(px(20.))
        .items_start()
        .when(!wide, |d| d.flex_col())
        .child(first.when(wide, |d| d.flex_1().min_w_0().w_auto()))
        .child(second.when(wide, |d| d.flex_1().min_w_0().w_auto()))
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
        let (trailing, state) = match trailing.into() {
            SettingAdornment::Navigate => (Some(arrow()), None),
            SettingAdornment::Switch(on) => (
                Some(draw_toggle(on, scrolling::animations_enabled(cx))),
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
            .focus(|d| d.bg(rgba(MICRO_FILL)).border_color(rgb(FOCUS)))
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
                    .child(title(name.clone(), 15.).line_height(px(20.)))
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

fn draw_toggle(on: bool, animate: bool) -> Div {
    let target = if on { 1. } else { 0. };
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
                        let mix = |a, b| {
                            rgb(a).blend(Rgba {
                                a: progress,
                                ..rgb(b)
                            })
                        };
                        w.paint_quad(quad(
                            bounds,
                            px(11.),
                            mix(0x242a36, TEXT),
                            px(1.),
                            mix(0x626d7e, TEXT),
                            BorderStyle::Solid,
                        ));
                        let thumb = Bounds::new(
                            bounds.origin + point(px(3. + 16. * progress), px(3.)),
                            size(px(16.), px(16.)),
                        );
                        w.paint_quad(fill(thumb, mix(0xb7c2d2, BG)).corner_radii(px(8.)));
                        ((), spring)
                    });
                });
            },
        )
        .size_full(),
    )
}

fn arrow() -> Div {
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
                .text_color(rgb(META))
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
        .on_click(cx.listener(move |s, _, w, cx| {
            s.navigate(Screen::Settings(page), w, cx);
            if page == SettingsPage::Codecs
                && matches!(s.hardware_codec_scan, crate::hardware_codecs::Scan::Pending)
            {
                s.scan_hardware_codecs(w, cx);
            }
        }))
    }

    fn settings_overview(&self, wide: bool, cx: &mut Context<Self>) -> Div {
        use SettingsPage::*;
        let host = self.server.as_ref().map_or("", Server::host);
        let experience = group()
            .child(self.category(
                Playback,
                PLAY,
                if crate::player::PLAYBACK_CAPS.native_dolby {
                    "Video quality, Dolby Vision, audio and streaming"
                } else {
                    "Video quality, audio and streaming"
                },
                cx,
            ))
            .when(crate::player::PLAYBACK_CAPS.display_controls, |d| {
                d.child(self.category(Display, "\u{e7f4}", "Monitor and Windows HDR settings", cx))
            })
            .child(self.category(
                Appearance,
                "\u{e790}",
                "Choose the featured background on Discover",
                cx,
            ))
            .child(self.category(
                Home,
                "\u{e713}",
                "Choose a recommendation provider and arrange shelves",
                cx,
            ))
            .child(
                self.settings_row(
                    cx,
                    "rotation",
                    "\u{e91b}",
                    "Rotate featured titles",
                    "Cycle through featured titles on Discover",
                    toggle(self.rotate),
                )
                .on_click(cx.listener(|s, _, _, cx| {
                    if s.update_settings(cx, |settings| settings.rotate = !settings.rotate) {
                        s.dwell.reset();
                    }
                })),
            );
        let theme_media = rows([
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
        ]);
        let connections = rows([
            self.category(Services, REFRESH, "Seerr, AniList, MDBList and Discord", cx),
            self.settings_row(
                cx,
                "add-profile",
                "\u{e710}",
                "Add connection",
                "Connect another Jellyfin account or server",
                SettingAdornment::Navigate,
            )
            .on_click(cx.listener(|s, _, w, cx| s.add_connection(w, cx))),
            self.category(Profiles, ACCOUNT, format!("Manage accounts · {host}"), cx),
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
        ]);
        let download_destination = self.prefs.download_destination.as_ref().map_or_else(
            || "Default app storage".into(),
            |path| path.display().to_string(),
        );
        let downloads = rows([self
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
                    "Video format Jellyfin uses for new 1080p and 720p downloads",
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
        );

        let controls =
            rows([self.category(Shortcuts, "\u{e765}", "Customize keyboard shortcuts", cx)]);
        let advanced = rows([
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
        ]);
        let management = section_stack()
            .child(self.settings_section("Connections", connections, cx))
            .child(self.settings_section("Settings backup", advanced, cx));
        #[cfg(all(windows, target_arch = "x86_64"))]
        let management = management.child(self.app_updates(cx));
        settings_columns(
            wide,
            section_stack()
                .child(self.settings_section("Playback and appearance", experience, cx))
                .child(self.settings_section("Details theme media", theme_media, cx))
                .child(self.settings_section("Controls", controls, cx))
                .child(self.settings_section("Downloads", downloads, cx)),
            management,
        )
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
                                self.settings_choice(
                                    cx,
                                    ("featured-background", index),
                                    name,
                                    current == mode,
                                )
                                .on_click(cx.listener(
                                    move |s, _, _, cx| {
                                        if s.prefs.home.featured.background != mode {
                                            s.update_settings(cx, |settings| {
                                                settings.home.featured.background = mode
                                            });
                                        }
                                    },
                                ))
                            },
                        )),
                )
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
                "Show artwork lighting behind shelves on Discover",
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
        section_stack()
            .child(background)
            .child(self.gallery_settings(cx))
            .child(self.settings_section("Artwork and surfaces", artwork, cx))
            .child(self.settings_section("Motion and player", motion, cx))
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
                    div().flex().child(self.service_button(cx, "start-gallery", "Start now", None, false)
                        .on_click(cx.listener(|s, _, w, cx| s.start_gallery(true, w, cx)))),
                ),
        )
    }

    fn profile_settings(&self, cx: &mut Context<Self>) -> Div {
        let active = self.server.as_ref().and_then(Server::identity);
        let mut accounts = group();
        for (i, account) in self.accounts.iter().enumerate() {
            let selected =
                active.is_some_and(|a| a.user == account.user && a.server == account.server);
            let account = account.profile();
            let key = account.key();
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
        accounts.child(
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
                        s.focus.focus(w, cx);
                        cx.notify();
                    })),
            );
        }
        list.child(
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
        )
    }

    pub(super) fn settings(&self, page: SettingsPage, w: &Window, cx: &mut Context<Self>) -> Div {
        self.state.settings_nav.begin_layout();
        let header = div()
            .flex()
            .items_center()
            .gap_2()
            .mb(px(25.))
            .when(page != SettingsPage::Overview, |d| {
                d.child(
                    self.settings_button(glyph_button("Back", BACK), cx)
                        .on_click(cx.listener(|s, _, w, cx| s.back(w, cx))),
                )
            })
            .child(page_heading(page.title(), 28.))
            .when(page == SettingsPage::Overview, |d| {
                d.child(
                    div()
                        .ml_auto()
                        .text_sm()
                        .text_color(rgb(META))
                        .child(format!("RustyFin {}", crate::app_version())),
                )
            });
        let wide = w.viewport_size().width >= px(1020.);
        let card = |form: Div| glass_panel(div()).w_full().p_2().child(form);
        let body = match page {
            SettingsPage::Overview => self.settings_overview(wide, cx),
            SettingsPage::Appearance => self.appearance_settings(cx),
            SettingsPage::Profiles => self.profile_settings(cx),
            SettingsPage::Shortcuts => self.shortcuts_settings(cx),
            SettingsPage::Home => self.home_settings(wide, cx),
            SettingsPage::Display => card(self.display_settings(cx).px_4().py_3()),
            SettingsPage::Playback => self.playback_settings(wide, cx),
            SettingsPage::VideoQuality => self.video_quality_settings(wide, cx),
            SettingsPage::Streaming => self.streaming_settings(wide, cx),
            SettingsPage::Tracks => self.track_settings(wide, cx),
            SettingsPage::Codecs => self.hardware_codec_settings(cx),
            SettingsPage::Services => section_stack()
                .child(card(self.seerr_settings(cx)))
                .child(card(self.anime_settings(cx)))
                .child(card(self.other_services(cx))),
        };
        div().flex_1().min_w_0().min_h_0().child(
            div()
                .id("settings-scroll")
                .size_full()
                .overflow_y_scroll()
                .track_scroll(&self.state.scroll)
                .px(px(CONTENT_GUTTER))
                .pt(px(22.))
                .pb(px(36.))
                .child(
                    div().flex().justify_center().child(
                        div()
                            .w_full()
                            .min_w_0()
                            .max_w(px(
                                if matches!(
                                    page,
                                    SettingsPage::Overview
                                        | SettingsPage::Home
                                        | SettingsPage::Playback
                                        | SettingsPage::VideoQuality
                                        | SettingsPage::Streaming
                                        | SettingsPage::Tracks
                                ) {
                                    1040.
                                } else {
                                    800.
                                },
                            ))
                            .child(header)
                            .child(reveal_panel(
                                body,
                                ("settings-page", page as usize),
                                point(
                                    px(if page == SettingsPage::Overview {
                                        -8.
                                    } else {
                                        8.
                                    }),
                                    px(0.),
                                ),
                                cx,
                            )),
                    ),
                ),
        )
    }
}
