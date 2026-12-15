use super::*;
mod live_preview;
pub(in crate::ui) const MAX_SETTINGS_BLUR: u8 = 18;
const SETTINGS_WIDTH: f32 = 1120.;
const DEFAULT_ACCENT: u32 = 0xffb47c;
const MAIN_TABS: &[(SettingsPage, &str, &str)] = &[
    (SettingsPage::Appearance, "Appearance", "nav/appearance"),
    (SettingsPage::Home, "Discover", "nav/home"),
    (SettingsPage::VideoQuality, "Playback", "nav/shows"),
    (SettingsPage::Downloads, "Downloads", DOWNLOAD_ICON),
    (SettingsPage::Profiles, "Profiles", "nav/profiles"),
    (SettingsPage::Services, "Services", "nav/services"),
    #[cfg(all(windows, target_arch = "x86_64"))]
    (SettingsPage::Updates, "App updates", "nav/updates"),
];

fn tab_columns(width: Pixels, count: usize) -> usize {
    if width >= px(106. * count as f32 + 26.) {
        count
    } else if width >= px(440.) {
        count.div_ceil(2)
    } else {
        3
    }
}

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

    pub(super) fn tab_target(self) -> (&'static str, usize) {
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
const SETTINGS_GLASS_OPACITY: f32 = 0.80;
const PLAYBACK_PAGES: &[SettingsPage] = &[
    SettingsPage::VideoQuality,
    SettingsPage::Playback,
    SettingsPage::Tracks,
    SettingsPage::Streaming,
    SettingsPage::Shortcuts,
    SettingsPage::Display,
];

fn subpages(page: SettingsPage) -> &'static [SettingsPage] {
    match page {
        SettingsPage::VideoQuality => PLAYBACK_PAGES,
        SettingsPage::Profiles => &[SettingsPage::Profiles, SettingsPage::Backup],
        _ => &[],
    }
}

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
    fn settings_colours(
        &self,
        overlay: &SettingsOverlay,
    ) -> Option<crate::ui::glass::ArtworkColours> {
        if overlay.page == SettingsPage::Appearance
            && let Some(colours) = overlay.preview_glass.borrow().surface_colours()
        {
            return Some(colours);
        }
        self.artwork.glass.surface_colours()
    }

    pub(super) fn settings_artwork_accent(&self) -> Option<Rgba> {
        let overlay = self.settings_overlay.as_ref()?;
        if overlay.page == SettingsPage::Appearance {
            return Some(
                self.settings_colours(overlay)
                    .map_or_else(|| rgb(DEFAULT_ACCENT), |c| c.accent),
            );
        }
        self.season_colour()
            .or_else(|| self.settings_colours(overlay).map(|c| c.accent))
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
            && (self.prefs.appearance.live_backdrops != ArtworkEffect::Off
                || atmosphere::speed(self.prefs.appearance) > 0.)
    }

    pub(super) fn preview_motion(&mut self, w: &mut Window, cx: &mut Context<Self>) {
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

    fn settings_tabs(&self, overlay: &SettingsOverlay, width: Pixels, cx: &Context<Self>) -> Div {
        use SettingsPage::*;
        let active = overlay.page.category();
        let accent = self
            .settings_artwork_accent()
            .unwrap_or_else(|| rgb(DEFAULT_ACCENT));
        let compact = width < px(885.);
        let columns = tab_columns(width, MAIN_TABS.len());
        let mut strip = div()
            .flex_none()
            .w_full()
            .flex()
            .flex_col()
            .border_b_1()
            .border_color(rgba(REST_EDGE))
            .px_3();
        for tabs in MAIN_TABS.chunks(columns) {
            let row = div()
                .w_full()
                .flex()
                .items_center()
                .children(tabs.iter().map(|&(page, name, glyph)| {
                    let selected = page == active;
                    let colour = if selected { accent } else { rgb(BODY) };
                    let button = div()
                        .id(("settings-main", page as usize))
                        .relative()
                        .flex_1()
                        .min_w_0()
                        .h(px(if compact { 36. } else { 46. }))
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap_2()
                        .rounded_md()
                        .border_1()
                        .border_color(transparent_black())
                        .hover(|d| d.bg(rgba(HOVER_FILL)))
                        .active(|d| d.bg(rgba(PRESS_FILL)))
                        .focus_visible(|d| d.border_color(rgb(FOCUS)))
                        .cursor_pointer()
                        .when(!compact, |d| {
                            d.child(svg_icon(glyph, 16., BODY).text_color(colour))
                        })
                        .child(
                            label(name, if compact { 13. } else { 14. }, BODY)
                                .font_weight(if selected {
                                    FontWeight::BOLD
                                } else {
                                    FontWeight::MEDIUM
                                })
                                .text_color(colour)
                                .truncate(),
                        )
                        .when(selected, |d| {
                            d.child(
                                div()
                                    .absolute()
                                    .bottom_0()
                                    .left_1()
                                    .right_1()
                                    .h(px(2.))
                                    .rounded_full()
                                    .bg(accent),
                            )
                        });
                    self.tab_button(
                        overlay,
                        accessibility::button(button, name, None, selected),
                        cx,
                    )
                    .on_click(cx.listener(move |s, _, w, cx| s.select_settings_tab(page, w, cx)))
                }));
            strip = strip.child(row);
        }
        let children = subpages(active);
        if !children.is_empty() {
            let row = div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_1()
                .py_2()
                .border_t_1()
                .border_color(rgba(REST_EDGE))
                .children(
                    children
                        .iter()
                        .copied()
                        .filter(|page| {
                            *page != Display || crate::player::PLAYBACK_CAPS.display_controls
                        })
                        .map(|page| {
                            let selected = overlay.page == page
                                || (page == VideoQuality && overlay.page == Codecs);
                            let name = match page {
                                Streaming => "Streaming",
                                Profiles => "Accounts",
                                _ => page.title(),
                            };
                            let button = div()
                                .id(("settings-sub", page as usize))
                                .h(px(32.))
                                .px_3()
                                .flex()
                                .items_center()
                                .cursor_pointer()
                                .rounded(px(8.))
                                .border_1()
                                .border_color(transparent_black())
                                .when(selected, |d| {
                                    d.bg(Rgba { a: 0.15, ..accent })
                                        .border_color(Rgba { a: 0.35, ..accent })
                                })
                                .hover(|d| d.bg(rgba(MICRO_FILL)))
                                .active(|d| d.bg(rgba(PRESS_FILL)))
                                .focus_visible(|d| d.border_color(rgb(FOCUS)))
                                .child(
                                    label(name, 13., BODY)
                                        .text_color(if selected { accent } else { rgb(BODY) })
                                        .font_weight(FontWeight::SEMIBOLD),
                                );
                            self.tab_button(
                                overlay,
                                accessibility::button(button, name, None, selected),
                                cx,
                            )
                            .on_click(
                                cx.listener(move |s, _, w, cx| s.select_settings_tab(page, w, cx)),
                            )
                        }),
                );
            strip = strip.child(row);
        }
        strip
    }

    fn select_settings_tab(&mut self, page: SettingsPage, w: &mut Window, cx: &mut Context<Self>) {
        self.open_settings(page, w, cx);
        if let Some(overlay) = &self.settings_overlay {
            overlay.nav.scope(page.tab_target().into(), cx).focus(w, cx);
        }
    }

    pub(super) fn settings_panel(
        &self,
        overlay: &SettingsOverlay,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        overlay.nav.begin_layout();
        let page = overlay.page;
        let viewport = w.viewport_size();
        let side = if viewport.width >= px(960.) {
            (viewport.width * 0.055).min(px(80.))
        } else {
            px(12.)
        };
        let margin = (viewport.height * 0.055).clamp(px(10.), px(46.));
        let available = viewport.height - titlebar::height(w) - 2. * margin;
        let panel_width = (viewport.width - 2. * side).min(px(SETTINGS_WIDTH));
        let padding = px(if panel_width >= px(820.) { 28. } else { 16. });
        let inner = panel_width - 2. * padding - px(2.);
        let card = |form: Div| settings_card().p_2().child(form);
        let body = match page {
            SettingsPage::Appearance => self.appearance_settings(overlay, inner, w, cx),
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
        let colours = self.settings_colours(overlay);
        let accent = self
            .settings_artwork_accent()
            .unwrap_or_else(|| rgb(DEFAULT_ACCENT));
        let dominant = colours.map_or(rgb(SURFACE), |c| {
            rgb(SURFACE).blend(Rgba {
                a: 0.46,
                ..c.dominant
            })
        });
        let ink = colours.map_or(rgb(BG), |c| {
            rgb(BG).blend(Rgba {
                a: 0.19,
                ..c.secondary
            })
        });
        let header = div()
            .flex_none()
            .flex()
            .items_center()
            .gap_3()
            .pl_5()
            .pr_3()
            .pt_2()
            .pb_1()
            .when(overlay.has_parent(), |d| {
                d.child(
                    self.settings_header_button(overlay, "Back in Settings", BACK, cx)
                        .on_click(cx.listener(|s, _, w, cx| s.back_settings(w, cx))),
                )
            })
            .when(!overlay.has_parent(), |d| {
                // Show only the fin from the same supersampled Waterline asset as Discover.
                d.child(
                    div()
                        .w(px(29.))
                        .h(px(24.))
                        .overflow_hidden()
                        .child(crate::navigation_icons::wordmark(96., 24.)),
                )
            })
            .child(page_heading("Settings", 22.))
            .child(div().flex_1())
            .when(viewport.width >= px(480.), |d| {
                d.child(
                    label(format!("RustyFin {}", crate::app_version()), 14., BODY)
                        .flex_none()
                        .font_weight(FontWeight::MEDIUM),
                )
            })
            .child(
                self.settings_header_button(overlay, "Close Settings", "\u{e711}", cx)
                    .on_click(cx.listener(|s, _, w, cx| s.close_settings(w, cx))),
            );
        let content = div()
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .mb(px(10.))
            .child(
                div()
                    .id("settings-scroll")
                    .size_full()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&overlay.scroll)
                    .px(padding)
                    .pt(px(20.))
                    .pb(px(26.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .when(page != SettingsPage::Appearance, |d| {
                                d.child(page_heading(page.title(), 26.).mb_4())
                            })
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
            ));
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
                    .backdrop_blur(px(self.settings_blur(overlay) as f32))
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
                            .max_w(px(SETTINGS_WIDTH))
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
                            .child(self.settings_tabs(overlay, panel_width, cx))
                            .child(content)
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

#[cfg(test)]
mod tests {
    use super::{MAIN_TABS, SettingsPage::*, subpages, tab_columns};
    use gpui::px;

    #[test]
    fn settings_routes_keep_their_tab_and_focus_target() {
        for page in [
            Appearance,
            Home,
            Playback,
            VideoQuality,
            Tracks,
            Streaming,
            Shortcuts,
            Display,
            Codecs,
            Downloads,
            Profiles,
            Backup,
            Services,
            #[cfg(all(windows, target_arch = "x86_64"))]
            Updates,
        ] {
            let parent = page.category();
            assert_eq!(
                MAIN_TABS.iter().filter(|tab| tab.0 == parent).count(),
                1,
                "{}",
                page.title()
            );
            let (kind, target) = page.tab_target();
            if parent == page && kind == "settings-main" {
                assert_eq!(target, page as usize);
            } else {
                assert_eq!(kind, "settings-sub");
                let section = if page == Codecs { VideoQuality } else { page };
                assert_eq!(target, section as usize);
                assert!(subpages(parent).contains(&section));
            }
        }
    }

    #[test]
    fn tabs_have_room_for_their_labels_at_desktop_and_compact_widths() {
        for count in [6, 7] {
            assert_eq!(tab_columns(px(1120.), count), count);
            for width in [398., 480., 652., 744., 805., 880., 1120.] {
                let columns = tab_columns(px(width), count);
                assert!((width - 26.) / columns as f32 >= 100.);
            }
        }
    }
}
