use super::*;
use crate::jellyfin::Route;
use crate::ui::playback::{EpisodeDirection, PlayerMenu};
mod episode_transport;
mod filmstrip;
mod performance_overlay;
pub(super) mod playback_badges;
#[cfg(target_os = "linux")]
mod poll_redraw;
#[cfg(target_os = "linux")]
pub(in crate::ui) use poll_redraw::PollRedraw;

const EDGE: f32 = 14.;
// Leave clearance even throughout the vertical menu entrance (up to 8 px).
const MENU_GAP: f32 = 16.;
const DOCK_PADDING: f32 = 10.;
const DOCK_GAP: f32 = 4.;
pub(super) const CONTROLS_HEIGHT: f32 = OSD_MARGIN_BOTTOM
    + 2.
    + 2. * DOCK_PADDING
    + CLOCK_HEIGHT
    + SEEK_HIT_HEIGHT
    + DOCK_GAP
    + OSD_TARGET;
const SEEK_HIT_HEIGHT: f32 = 32.;
const CLOCK_HEIGHT: f32 = 20.;
const MENU_REVEAL: f32 = 0.18;
const MENU_DISMISS: f32 = 0.13;
const PLAYBACK_TITLE_MAX_WIDTH: f32 = 700.;
// Three metadata lines, an optional status line and the card's vertical padding.
const PLAYBACK_TITLE_MAX_HEIGHT: f32 = 88.;

#[cfg(target_os = "linux")]
fn buffering_notice_visible(status: &crate::player::Status) -> bool {
    status.buffering && !status.paused
}

fn panel_reveal(at: Instant) -> f32 {
    let t = (at.elapsed().as_secs_f32() / MENU_REVEAL).min(1.);
    1. - (1. - t).powi(3)
}

#[derive(Clone, Copy, PartialEq)]
pub(super) struct CreditsCountdown {
    pub seconds: u64,
    pub ring: u8,
    skipping: bool,
}

fn countdown_ring(countdown: CreditsCountdown, colour: Rgba) -> Div {
    let size = px(40.);
    let ring = canvas(
        |_, _, _| (),
        move |bounds, _, w, _| {
            let center = bounds.center();
            for (fraction, shade) in [
                (1., rgba(0xffffff36)),
                (f32::from(countdown.ring) / 100., colour),
            ] {
                if fraction <= 0. {
                    continue;
                }
                let mut ring = PathBuilder::stroke(px(2.5));
                let point_at = |step: f32| {
                    let angle = std::f32::consts::TAU * step;
                    center + point(px(17. * angle.sin()), px(-17. * angle.cos()))
                };
                let steps = (fraction * 36.).ceil() as usize;
                ring.move_to(point_at(0.));
                for i in 1..=steps {
                    ring.line_to(point_at(fraction * i as f32 / steps as f32));
                }
                if let Ok(path) = ring.build() {
                    w.paint_path(path, shade);
                }
            }
        },
    )
    .absolute()
    .inset_0()
    .size_full();
    div()
        .relative()
        .flex_none()
        .size(size)
        .flex()
        .items_center()
        .justify_center()
        .bg(rgba(0x090c12c9))
        .rounded_full()
        .child(ring)
        .child(label(countdown.seconds.to_string(), 13., TEXT).font_weight(FontWeight::SEMIBOLD))
}

pub(in crate::ui) const PREVIEW_WIDTH: f32 = 196.;
const PREVIEW_HEIGHT: f32 = PREVIEW_WIDTH * 9. / 16.;

fn rail(width: f32) -> (f32, f32) {
    let start = OSD_MARGIN_X + 1. + OSD_MARGIN_X;
    (start, (width - 2. * start).max(1.))
}

fn menu_bounds(
    width: f32,
    height: f32,
    preferred_height: f32,
    page: PlayerMenu,
    title_visible: bool,
) -> Bounds<Pixels> {
    let edge = rail(width).0;
    let bottom = height - CONTROLS_HEIGHT - MENU_GAP;
    let panel_width = match page {
        PlayerMenu::Info => (width * 0.56).clamp(510., 690.),
        _ if page.episode_drawer() => (width * 0.48).clamp(380., 496.),
        _ => (width * 0.35).clamp(380., 460.),
    }
    .min((width - 2. * edge).max(1.));
    if page == PlayerMenu::PlaybackDetails {
        let top = EDGE + PLAYBACK_TITLE_MAX_HEIGHT + 8.;
        return Bounds::new(
            point(px(OSD_MARGIN_X), px(top)),
            size(
                px(panel_width),
                px(preferred_height.min((bottom - top).max(1.))),
            ),
        );
    }
    let left = width - edge - panel_width;
    let title_right = OSD_MARGIN_X + playback_title_width(width);
    let top = if title_visible && left < title_right + 8. {
        EDGE + PLAYBACK_TITLE_MAX_HEIGHT + 8.
    } else {
        16.
    };

    let panel_height = preferred_height.min((bottom - top).max(1.));
    Bounds::new(
        point(px(left), px(bottom - panel_height)),
        size(px(panel_width), px(panel_height)),
    )
}

pub(super) fn settings_capacity(w: &Window, title_visible: bool) -> f32 {
    let view = w.viewport_size();
    let area = menu_bounds(
        f32::from(view.width),
        f32::from(view.height - titlebar::height(w)),
        554.,
        PlayerMenu::Settings,
        title_visible,
    );
    f32::from(area.size.height) - 2.
}

fn playback_title_width(width: f32) -> f32 {
    (width - 2. * OSD_MARGIN_X).clamp(1., PLAYBACK_TITLE_MAX_WIDTH)
}

fn floating(bounds: Bounds<Pixels>) -> Div {
    div()
        .absolute()
        .left(bounds.left())
        .top(bounds.top())
        .w(bounds.size.width)
        .h(bounds.size.height)
}

fn transport_button(id: &'static str, code: &'static str) -> Stateful<Div> {
    transport_control(id, icon(code, OSD_ICON))
}

fn transport_control(id: &'static str, glyph: Div) -> Stateful<Div> {
    player_tip(icon_button_surface(id, glyph), id)
        .size(px(OSD_TARGET))
        .text_color(rgb(BODY))
        .hover(|d| d.bg(rgba(0xffffff2a)).text_color(rgb(TEXT)))
}

fn play_pause_button(paused: bool) -> Stateful<Div> {
    if paused {
        return transport_button("Play", "\u{f5b0}");
    }
    let bar = || div().w(px(4.)).h(px(14.4)).rounded(px(1.)).bg(rgb(BG));
    transport_control("Pause", div().flex().gap(px(3.2)).child(bar()).child(bar()))
}

fn player_tip(button: Stateful<Div>, text: &'static str) -> Stateful<Div> {
    named_button(button, text).tooltip(move |w, cx| player_tooltip(Tooltip::new(text)).build(w, cx))
}

pub(super) fn player_tooltip(tooltip: Tooltip) -> Tooltip {
    tooltip
        .bg(rgba(PLAYER_NOTICE_FILL))
        .border_color(rgba(PLAYER_GLASS_EDGE))
}

pub(super) fn video_overlay_surface<D: Styled>(panel: D, p: &Player, fill: u32) -> D {
    panel
        .bg(rgba(player_glass_fill(fill, p.native_dolby())))
        .border_1()
        .border_color(rgba(PLAYER_GLASS_EDGE))
}

fn osd_glass(panel: Div, p: &Player, fill: u32) -> Div {
    video_overlay_surface(panel, p, fill)
        .rounded(px(OSD_RADIUS))
        .backdrop_blur(px(8.))
}

fn dock_backdrop_blur() -> bool {
    #[cfg(target_os = "linux")]
    {
        static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *ENABLED.get_or_init(|| {
            std::env::var_os("RUSTYFIN_DOCK_BLUR").as_deref() != Some(std::ffi::OsStr::new("off"))
        })
    }
    #[cfg(not(target_os = "linux"))]
    {
        true
    }
}

// Outline the glyphs so the picture remains visible behind the text.
fn outlined_text(text: String, style: impl Fn(Div) -> Div) -> Div {
    let text: SharedString = text.into();
    let mut view = div().relative().min_w_0().max_w_full();
    for (x, y) in [(-1., 0.), (1., 0.), (0., -1.), (0., 1.)] {
        view = view.child(style(
            div()
                .absolute()
                .left(px(x))
                .top(px(y))
                .w_full()
                .text_color(rgba(0x080a0cc0))
                .child(text.clone()),
        ));
    }
    view.child(style(div().text_color(rgb(0xffffff)).child(text)))
}

fn overlay_text(text: String, size: f32, weight: FontWeight) -> Div {
    outlined_text(text, |d| d.truncate())
        .font_weight(weight)
        .text_size(px(size))
        .line_height(px(size + 5.))
}

impl Library {
    pub(in crate::ui) fn step_player_focus(
        &mut self,
        forward: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(p) = &mut self.player else { return };
        p.use_keyboard_controls();
        if p.panel_open {
            self.move_menu_focus(forward, w, cx);
            return;
        }
        if self.controls.remote_scrub {
            return;
        }
        if self.focus.is_focused(w) || w.focused(cx).is_none() {
            // On an idle player there are no painted tab stops yet. The handles
            // reconnect to the buttons in the first frame after the reveal.
            if forward {
                self.menu_focus.play_pause.focus(w, cx);
            } else {
                self.menu_focus.fullscreen.focus(w, cx);
            }
        } else if forward {
            w.focus_next(cx);
        } else {
            w.focus_prev(cx);
        }
        cx.notify();
    }

    pub(in crate::ui) fn toggle_player_menu(
        &mut self,
        page: PlayerMenu,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(p) = &mut self.player else { return };
        if p.panel_open
            && (self.controls.menu == page
                || page == PlayerMenu::Episodes && self.controls.menu.episode_drawer())
        {
            self.close_player_menu(w, cx);
        } else {
            let already_open = p.panel_open;
            p.panel_open = true;
            p.wake_controls();
            self.end_preview();
            self.menu_focus.origin = page;
            self.menu_focus.settings_row = PlayerMenu::Quality;
            if self.controls.menu.episode_drawer() {
                self.controls.episodes = Default::default();
            }
            self.enter_player_menu(page, cx);
            if !already_open {
                self.menu_focus.scroll.set_offset(Point::default());
                self.controls.menu_page_motion = None;
                self.controls.menu_closing = None;
                self.controls.menu_revealed_at =
                    scrolling::animations_enabled(cx).then(Instant::now);
            }
            if page == PlayerMenu::Episodes {
                self.load_episode_drawer(w, cx);
            }
        }
    }

    pub(in crate::ui) fn enter_player_menu(&mut self, page: PlayerMenu, cx: &mut Context<Self>) {
        if page == PlayerMenu::AudioOutput {
            self.audio_devices = crate::player::audio_devices().unwrap_or_default();
        }
        if self.controls.menu != page {
            self.menu_focus.scroll.set_offset(Point::default());
            let back = page == PlayerMenu::Settings
                || (page == PlayerMenu::Episodes
                    && self.controls.menu == PlayerMenu::EpisodeSeasons);
            self.controls.menu_page_motion = scrolling::animations_enabled(cx)
                .then(|| (Instant::now(), if back { -1. } else { 1. }));
        }
        if page == PlayerMenu::Chapters {
            self.controls.chapter_cursor = self
                .playing
                .as_ref()
                .and_then(|i| i.chapters.as_deref())
                .and_then(|c| {
                    rustyfin_core::timeline::chapter_navigation(
                        c,
                        self.player.as_ref()?.status.position,
                    )
                    .current
                })
                .unwrap_or(0);
        }
        self.controls.menu = page;
        self.menu_focus.entering.set(true);
        cx.notify();
    }

    fn close_player_menu(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        // The strip has its own layout. Do not fade out the settings list in its place.
        let strip = self.filmstrip_range(w).is_some();
        let keyboard = self.player.as_mut().is_some_and(|p| {
            p.panel_open = false;
            p.keyboard_controls()
        });
        self.controls.menu_page_motion = None;
        let opacity = self
            .controls
            .menu_revealed_at
            .take()
            .map_or(1., panel_reveal);
        self.controls.menu_closing =
            (!strip && scrolling::animations_enabled(cx)).then(|| (Instant::now(), opacity));
        self.menu_focus.entering.set(false);
        if keyboard {
            self.menu_focus
                .launcher(self.menu_focus.origin)
                .focus(w, cx);
        } else {
            self.focus.focus(w, cx);
        }
        cx.notify();
    }

    pub(in crate::ui) fn back_player_menu(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.controls.menu == PlayerMenu::EpisodeSeasons {
            self.enter_player_menu(PlayerMenu::Episodes, cx);
        } else if self.controls.menu == PlayerMenu::SubtitleSync
            && self.menu_focus.origin == PlayerMenu::Subtitles
        {
            self.enter_player_menu(PlayerMenu::Subtitles, cx);
        } else if self.controls.menu == PlayerMenu::Settings
            || self.controls.menu == self.menu_focus.origin
        {
            self.close_player_menu(w, cx);
        } else {
            self.menu_focus.settings_row = self.controls.menu;
            self.enter_player_menu(PlayerMenu::Settings, cx);
        }
    }

    pub(in crate::ui) fn move_menu_focus(
        &self,
        forward: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let old = w
            .focused(cx)
            .filter(|_| self.menu_focus.scope.contains_focused(w, cx));
        if forward {
            w.focus_next(cx);
        } else {
            w.focus_prev(cx);
        }
        if !self.menu_focus.scope.contains_focused(w, cx) {
            old.unwrap_or_else(|| self.menu_focus.close.clone())
                .focus(w, cx);
        }
        self.menu_focus.reveal(
            w,
            cx,
            !self.player_menu_notice(self.controls.menu).is_empty(),
            false,
        );
        cx.notify();
    }

    pub(in crate::ui) fn start_preview(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(p) = &self.player
            && !p.panel_open
            && !p.audio_only
            && let Some(duration) = p.seek_duration()
        {
            self.controls.remote_scrub = true;
            self.scrub = Some(rustyfin_core::buffering::fraction(
                p.status.position,
                duration,
            ));
            self.focus.focus(w, cx);
            cx.notify();
        }
    }

    pub(in crate::ui) fn end_preview(&mut self) {
        self.controls.remote_scrub = false;
        self.scrub = None;
        self.controls.hover = None;
        self.controls.episode_hover = None;
    }

    fn finish_scrub(&mut self, event: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if !self.controls.remote_scrub && self.scrub.take().is_some() {
            if let Some(duration) = self.player.as_ref().and_then(Player::seek_duration)
                && let Some(fraction) = self.controls.seek_rail.fraction_at(event.position.x)
            {
                self.seek_to(f64::from(fraction) * duration, cx);
            } else {
                cx.notify();
            }
        }
    }

    pub(in crate::ui) fn seek_preview_fraction(&self, p: &Player, w: &Window) -> Option<f32> {
        let duration = p.seek_duration()?;
        if p.panel_open {
            return None;
        }
        self.scrub.or(self.controls.hover).or_else(|| {
            (p.keyboard_controls() && self.menu_focus.timeline.is_focused(w))
                .then(|| rustyfin_core::buffering::fraction(p.status.position, duration))
        })
    }

    fn timeline(&self, p: &Player, w: &Window, cx: &mut Context<Self>) -> Div {
        let accent = self.cinema_accent();
        let time = p.status.position;
        let duration = p.status.duration;
        let progress = if duration > 0. {
            (time / duration).clamp(0., 1.) as f32
        } else {
            0.
        };
        let preview = self.seek_preview_fraction(p, w);
        let thickness = if preview.is_some() {
            SEEK_TRACK_ACTIVE
        } else {
            SEEK_TRACK
        };
        use rustyfin_core::buffering::{fraction, range_to_duration};
        let buffered = fraction(p.status.buffered_end, duration);
        let ranges = p.status.buffered_ranges.clone();
        let chapters = self
            .playing
            .iter()
            .flat_map(|item| item.chapters.iter().flatten())
            .filter_map(|c| c.marker_fraction(duration).map(|fraction| fraction as f32))
            .collect::<Vec<_>>();
        let clock_fill = rgba(player_glass_fill(PLAYER_CLOCK_FILL, p.native_dolby()));
        let rail = self.controls.seek_rail.clone();
        let mut remaining = overlay_text(
            format!("−{}", clock(duration - time)),
            14.,
            FontWeight::MEDIUM,
        )
        .font(tabular_font())
        .px(px(6.))
        .rounded(px(5.))
        .bg(clock_fill)
        .id("player-time-remaining");
        if !p.status.paused && self.controls.adjustments.speed > 0. {
            let seconds =
                ((duration - time).max(0.) / self.controls.adjustments.speed).ceil() as i64;
            if let Some(end) = chrono::TimeDelta::try_seconds(seconds)
                .and_then(|d| chrono::Local::now().checked_add_signed(d))
            {
                let message = format!("Ends at {}", end.format("%H:%M"));
                remaining = remaining.tooltip(move |w, cx| {
                    player_tooltip(Tooltip::new(message.clone())).build(w, cx)
                });
            }
        }
        let track = div()
            .id("timeline")
            .occlude()
            .track_focus(&self.menu_focus.timeline)
            .tab_stop(true)
            .w_full()
            .h(px(SEEK_HIT_HEIGHT))
            .flex()
            .items_center()
            .cursor_pointer()
            .child(
                canvas(
                    move |hit, _, _| rail.measure(hit),
                    move |_, rail, w, _| {
                        let width = rail.size.width;
                        if width <= px(0.) {
                            return;
                        }
                        let mid = rail.center().y;
                        let left = rail.left();
                        let mut mark = |x: Pixels, width: Pixels, height: f32, color: Rgba| {
                            if width <= px(0.) {
                                return;
                            }
                            let bounds = Bounds::new(
                                point(x, mid - px(height / 2.)),
                                size(width, px(height)),
                            );
                            w.paint_quad(fill(bounds, color).corner_radii(px(height / 2.)));
                        };
                        mark(left - px(1.), width + px(2.), thickness + 2., clock_fill);
                        mark(left, width, thickness, rgba(0xffffff32));
                        if ranges.is_empty() {
                            mark(
                                left + width * progress,
                                width * (buffered - progress),
                                thickness,
                                rgba(OSD_BUFFER),
                            );
                        } else {
                            for (a, b) in ranges
                                .iter()
                                .filter_map(|&(a, b)| range_to_duration(a, b, duration))
                            {
                                let start = fraction(a, duration);
                                let end = fraction(b, duration);
                                mark(
                                    left + width * start,
                                    width * (end - start),
                                    thickness,
                                    rgba(OSD_BUFFER),
                                );
                            }
                        }
                        mark(left, width * progress, thickness, accent);
                        for chapter in chapters {
                            let x = left + width * chapter;
                            mark(x - px(2.), px(4.), 10., rgba(0x090a0fda));
                            mark(x - px(1.), px(2.), 8., rgb(BODY));
                        }
                        let x = left + width * progress;
                        if preview.is_some() {
                            mark(x - px(9.), px(18.), 18., rgba(0xffffff2b));
                        }
                        mark(
                            x - px(SEEK_THUMB / 2. + 1.),
                            px(SEEK_THUMB + 2.),
                            SEEK_THUMB + 2.,
                            clock_fill,
                        );
                        mark(
                            x - px(SEEK_THUMB / 2.),
                            px(SEEK_THUMB),
                            SEEK_THUMB,
                            rgb(TEXT),
                        );
                        if let Some(f) = preview {
                            mark(left + width * f - px(1.), px(2.), 14., rgb(TEXT));
                        }
                    },
                )
                .size_full(),
            )
            .on_click(cx.listener(|s, e: &ClickEvent, w, cx| {
                if e.mouse_position().is_none() {
                    s.start_preview(w, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, e: &MouseDownEvent, _, cx| {
                    if s.player.as_ref().and_then(Player::seek_duration).is_some() {
                        s.controls.remote_scrub = false;
                        s.scrub = s.controls.seek_rail.fraction_at(e.position.x);
                        cx.notify();
                    }
                }),
            )
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| {
                let Some(value) = s.controls.seek_rail.fraction_at(e.position.x) else {
                    return;
                };
                s.controls.hover = Some(value);
                if s.scrub.is_some() && !s.controls.remote_scrub {
                    s.scrub = Some(value);
                }
                cx.notify();
            }))
            .on_hover(cx.listener(|s, inside, _, cx| {
                if !inside {
                    s.controls.hover = None;
                    cx.notify();
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::finish_scrub))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::finish_scrub));
        div()
            .w_full()
            .flex_none()
            .flex()
            .flex_col()
            .child(
                div()
                    .w_full()
                    .h(px(CLOCK_HEIGHT))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        overlay_text(clock(time), 14., FontWeight::MEDIUM)
                            .font(tabular_font())
                            .px(px(6.))
                            .rounded(px(5.))
                            .bg(clock_fill),
                    )
                    .child(remaining),
            )
            .child(accessibility::timeline(
                track,
                p.seek_duration().unwrap_or_default(),
                time,
                &self.menu_focus.timeline,
            ))
    }

    fn volume_control(&self, w: &Window, p: &Player, cx: &mut Context<Self>) -> Stateful<Div> {
        let value = self.volume;
        let bounds = std::rc::Rc::new(std::cell::Cell::new(Bounds::<Pixels>::default()));
        let measured = bounds.clone();
        let slider = div()
            .id("volume-slider")
            .relative()
            .w(px(if w.viewport_size().width < px(820.) {
                56.
            } else {
                82.
            }))
            .h(px(OSD_TARGET))
            .cursor_pointer()
            .flex()
            .items_center()
            .child(
                div()
                    .w_full()
                    .h(px(5.))
                    .rounded_full()
                    .bg(rgb(0x505157))
                    .child(
                        div()
                            .relative()
                            .h_full()
                            .w(relative(value as f32))
                            .rounded_full()
                            .bg(rgb(BODY))
                            .child(
                                div()
                                    .absolute()
                                    .right(px(-1.))
                                    .top(px(-3.))
                                    .w(px(3.))
                                    .h(px(11.))
                                    .rounded_full()
                                    .bg(rgb(TEXT)),
                            ),
                    ),
            )
            .child(
                canvas(move |b, _, _| measured.set(b), |_, _, _, _| {})
                    .absolute()
                    .inset_0()
                    .size_full(),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener({
                    let bounds = bounds.clone();
                    move |s, e: &MouseDownEvent, _, cx| {
                        let b = bounds.get();
                        if b.size.width > px(0.) {
                            s.volume(
                                Some(f64::from((e.position.x - b.left()) / b.size.width)),
                                cx,
                            );
                        }
                    }
                }),
            )
            .on_mouse_move(cx.listener(move |s, e: &MouseMoveEvent, _, cx| {
                let b = bounds.get();
                if e.pressed_button == Some(MouseButton::Left) && b.size.width > px(0.) {
                    s.volume(
                        Some(f64::from((e.position.x - b.left()) / b.size.width)),
                        cx,
                    );
                }
            }));
        div()
            .id("player-volume")
            .flex()
            .items_center()
            .when(
                accessibility::active()
                    || self.controls.volume_hovered
                    || (p.keyboard_controls() && self.menu_focus.volume.is_focused(w)),
                |d| {
                    d.pl_2().gap_1().child(accessibility::volume(
                        slider,
                        value,
                        &self.menu_focus.volume,
                    ))
                },
            )
            .child(
                accessibility::focus(
                    transport_button(
                        if value == 0. { "Unmute" } else { "Mute" },
                        if value == 0. { "\u{e74f}" } else { "\u{e767}" },
                    ),
                    &self.menu_focus.volume,
                )
                .on_click(cx.listener(|s, _, _, cx| s.volume(None, cx))),
            )
            .on_hover(cx.listener(|s, inside, _, cx| {
                if s.controls.volume_hovered != *inside {
                    s.controls.volume_hovered = *inside;
                    cx.notify();
                }
            }))
    }

    fn menu_button(
        &self,
        name: &'static str,
        glyph: &'static str,
        page: PlayerMenu,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        accessibility::focus(
            transport_button(name, glyph),
            self.menu_focus.launcher(page),
        )
        .when(
            self.player.as_ref().is_some_and(|p| p.panel_open) && self.controls.menu == page,
            |d| d.bg(rgba(0xffffff26)).text_color(rgb(TEXT)),
        )
        .on_click(cx.listener(move |s, _, w, cx| s.toggle_player_menu(page, w, cx)))
    }

    fn skip_button(&self, forward: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let inset = (OSD_TARGET - OSD_ICON) / 2.;
        let arrow_size = 10.;
        let arrow_left = (OSD_TARGET - arrow_size) / 2. + if forward { 4. } else { -4. };
        let name = if forward {
            "Forward 10 seconds"
        } else {
            "Back 10 seconds"
        };
        player_tip(
            div()
                .id(name)
                .size(px(OSD_TARGET))
                .flex_none()
                .relative()
                .rounded_full()
                .cursor_pointer()
                .hover(|d| d.bg(rgb(ACTIVE)))
                .child(
                    div()
                        .absolute()
                        .left(px(inset))
                        .top(px(inset))
                        .size(px(OSD_ICON))
                        .rounded_full()
                        .border_2()
                        .border_color(rgb(TEXT))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            label("10", 9., TEXT)
                                .line_height(px(11.))
                                .font_weight(FontWeight::BOLD),
                        ),
                )
                .child(
                    div()
                        .absolute()
                        .top(px(3.))
                        .left(px(arrow_left))
                        .child(icon(
                            if forward { "\u{e76c}" } else { "\u{e76b}" },
                            arrow_size,
                        )),
                ),
            name,
        )
        .on_click(
            cx.listener(move |s, _, _, cx| s.control(Some(if forward { 10. } else { -10. }), cx)),
        )
    }

    fn exit_player(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        transport_button("Back to title", BACK)
            .occlude()
            .on_click(cx.listener(|s, _, _, cx| {
                s.stop();
                cx.notify();
            }))
    }

    fn playback_title(&self, p: &Player, width: f32, cx: &mut Context<Self>) -> Div {
        let reserved = if self.has_chapter_strip(p) { 138. } else { 0. };
        let mut view = div()
            .max_w(px(playback_title_width(width - reserved)))
            .py(px(5.))
            .pl(px(5.))
            .pr(px(14.))
            .flex()
            .items_center()
            .gap_2()
            .child(self.exit_player(cx));
        if let Some(item) = &self.playing {
            let series = item.series_name.as_ref().filter(|s| !s.is_empty());
            let name = series.unwrap_or(&item.name);
            let detail = match (series, item.parent_index_number, item.index_number) {
                (Some(_), Some(season), Some(episode)) => {
                    format!("S{season}:E{episode} · {}", item.name)
                }
                (Some(_), _, _) => item.name.clone(),
                _ => String::new(),
            };
            let mut info = div().min_w_0().flex().flex_col().items_start().child(
                title(name.clone(), if width > 1250. { 22. } else { 18. })
                    .line_height(px(26.))
                    .truncate(),
            );
            if !detail.is_empty() {
                info = info.child(label(detail, 13., BODY).line_height(px(17.)).truncate());
            }
            if p.status.ready && p.status.video_presented {
                info = info.child(playback_badges::strip(
                    p,
                    self.menu_focus.launcher(PlayerMenu::PlaybackDetails),
                    p.panel_open && self.controls.menu == PlayerMenu::PlaybackDetails,
                    cx,
                ));
            }
            let status = if self.controls.remote_scrub {
                Some("← → preview   Enter / A seek   Esc / B cancel")
            } else if !p.status.ready {
                Some("Opening…")
            } else if !p.seekable {
                Some("Live")
            } else {
                None
            };
            if let Some(status) = status {
                info =
                    info.child(overlay_text(status.to_owned(), 13., FontWeight::MEDIUM).truncate());
            }
            view = view.child(info);
        }
        view
    }

    fn transport(&self, p: &Player, w: &Window, cx: &mut Context<Self>) -> Div {
        let width = f32::from(w.viewport_size().width);
        let group = || {
            div()
                .rounded_full()
                .when(p.audio_only, |d| d.bg(rgba(PLAYER_TRANSPORT_FILL)))
                .when(
                    !p.audio_only && self.prefs.appearance.blur_player_dock && dock_backdrop_blur(),
                    |d| {
                        d.backdrop_blur(px(6.))
                            .bg(rgba(player_glass_fill(0x07080b35, p.native_dolby())))
                    },
                )
                .flex_none()
                .flex()
                .items_center()
                .gap(px(if width < 800. { 2. } else { 6. }))
        };
        let mut playback = group();
        if p.audio_only {
            playback = playback.child(self.exit_player(cx));
        }
        let episodes = !p.audio_only && self.has_episode_drawer();
        if episodes {
            playback = playback.child(self.episode_button(EpisodeDirection::Previous, cx));
        }
        if p.seekable {
            playback = playback.child(self.skip_button(false, cx));
        }
        playback = playback.child(
            accessibility::focus(
                play_pause_button(p.status.paused)
                    .bg(rgb(TEXT))
                    .text_color(rgb(BG))
                    .hover(|d| d.bg(rgb(0xe9edf3)).text_color(rgb(BG))),
                &self.menu_focus.play_pause,
            )
            .focus(|d| d.border_2().border_color(rgb(BG)))
            .on_click(cx.listener(|s, _, _, cx| s.control(None, cx))),
        );
        if p.seekable {
            playback = playback.child(self.skip_button(true, cx));
        }
        if episodes {
            playback = playback.child(self.episode_button(EpisodeDirection::Next, cx));
        }
        if p.audio_only && self.next_title().is_some() {
            playback = playback.child(
                transport_button("Next title", "\u{e893}")
                    .on_click(cx.listener(|s, _, w, cx| s.advance(w, cx))),
            );
        }

        let centred = width >= 900. && !p.audio_only;
        let mut utility = group();
        let mut volume = p
            .pcm_volume
            .is_some()
            .then(|| self.volume_control(w, p, cx));
        if !centred {
            utility = utility.children(volume.take());
        }
        if let Some(source) = self.current_source() {
            let streams = source.media_streams.as_deref().unwrap_or_default();
            if streams.iter().any(|s| s.kind == "Subtitle") {
                utility = utility.child(self.menu_button(
                    "Subtitles",
                    "\u{e7f0}",
                    PlayerMenu::Subtitles,
                    cx,
                ));
            }
            if streams.iter().any(|s| s.kind == "Audio" && !s.is_external) {
                utility = utility.child(self.menu_button(
                    "Audio tracks",
                    "\u{e8d6}",
                    PlayerMenu::Audio,
                    cx,
                ));
            }
        }
        if !p.audio_only && self.has_episode_drawer() {
            utility = utility.child(
                self.menu_button("Episodes", "\u{e8fd}", PlayerMenu::Episodes, cx)
                    .when(width >= 1024., |d| {
                        d.w_auto()
                            .px_2()
                            .gap_1()
                            .child(label("Episodes", 13., BODY))
                    }),
            );
        }
        utility = utility
            .child(self.menu_button("Playback settings", "\u{e9e9}", PlayerMenu::Settings, cx))
            .child(
                transport_button(
                    if w.is_fullscreen() {
                        "Exit fullscreen"
                    } else {
                        "Fullscreen"
                    },
                    if w.is_fullscreen() {
                        "\u{e73f}"
                    } else {
                        "\u{e740}"
                    },
                )
                .track_focus(&self.menu_focus.fullscreen)
                .on_click(cx.listener(|s, _, w, cx| {
                    crate::window_placement::fullscreen(
                        w,
                        cx,
                        s.prefs.video.fullscreen_display.as_deref(),
                    )
                })),
            );
        let row = div()
            .w_full()
            .flex_none()
            .h(px(OSD_TARGET))
            .flex()
            .items_center()
            .justify_between();
        let row = if centred {
            let side = || div().flex_1().min_w_0().flex().items_center();
            row.child(side().children(volume.map(|control| group().child(control))))
                .child(playback)
                .child(side().justify_end().child(utility))
        } else {
            row.child(playback).child(utility)
        };
        let dock = if p.audio_only {
            video_overlay_surface(div().occlude(), p, PLAYER_DOCK_FILL)
                .rounded(px(OSD_RADIUS))
                .bg(player_dock_background(p.native_dolby()))
                .when(
                    self.prefs.appearance.blur_player_dock && dock_backdrop_blur(),
                    |d| d.backdrop_blur(px(8.)),
                )
        } else {
            div().occlude()
        };
        let timeline = p.seekable && p.status.duration > 0.;
        let reserved = if timeline {
            CONTROLS_HEIGHT
        } else {
            CONTROLS_HEIGHT - CLOCK_HEIGHT - SEEK_HIT_HEIGHT - DOCK_GAP
        };
        dock.flex_none()
            .h(px(reserved - OSD_MARGIN_BOTTOM))
            .mx(px(OSD_MARGIN_X))
            .mb(px(OSD_MARGIN_BOTTOM))
            .px(px(OSD_MARGIN_X))
            .py(px(DOCK_PADDING))
            .flex()
            .flex_col()
            .gap(px(DOCK_GAP))
            .when(timeline, |d| d.child(self.timeline(p, w, cx)))
            .child(row)
    }

    fn active_skip_segment(
        &self,
        p: &Player,
        show_bar: bool,
    ) -> Option<(&crate::jellyfin::Segment, f64)> {
        if !p.status.ready || !p.seekable || p.audio_only || p.panel_open || self.scrub.is_some() {
            return None;
        }
        let segment = self.controls.segments.iter().find(|g| {
            (match g.kind.as_str() {
                "Intro" => true,
                "Outro" => !self.controls.session.watching_credits(),
                _ => show_bar,
            }) && g.active(p.status.position)
        })?;
        let end =
            rustyfin_core::timeline::seconds_from_ticks(segment.end_ticks).min(p.status.duration);
        (end > p.status.position).then_some((segment, end))
    }

    fn segment_skip_button(
        &self,
        p: &Player,
        show_bar: bool,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let (segment, end) = self.active_skip_segment(p, show_bar)?;
        let start = segment.start_ticks;
        let label = match segment.kind.as_str() {
            "Intro" => "Skip intro".to_owned(),
            "Outro" => "Skip credits".to_owned(),
            other => format!("Skip {other}"),
        };
        Some(
            video_overlay_surface(
                pill("skip-intro-or-credits", label, Some(NEXT), false).occlude(),
                p,
                PLAYER_TITLE_FILL,
            )
            .hover(|d| d.bg(rgba(PLAYER_NOTICE_FILL)))
            .on_click(cx.listener(move |s, _, _, cx| {
                if let Some(player) = &s.player
                    && end > player.status.position
                {
                    s.controls.session.mark_skipped(start);
                    s.seek_to(end, cx);
                }
            })),
        )
    }

    fn credits_countdown(&self, p: &Player) -> Option<CreditsCountdown> {
        if p.status.paused {
            return None;
        }
        let time = p.status.position;
        let duration = p.status.duration;
        let speed = self.controls.adjustments.speed.max(0.25);
        let auto = self.prefs.playback.autoplay
            || self.controls.queue.is_some()
            || self.downloads.playing.is_some();
        let outro = self
            .controls
            .segments
            .iter()
            .find(|segment| segment.kind == "Outro" && segment.active(time));
        let (remaining, total, skipping) = if let Some((start, at)) =
            self.controls.session.outro_deadline()
            && at > time
            && at < duration
        {
            (
                at - time,
                at - rustyfin_core::timeline::seconds_from_ticks(start),
                true,
            )
        } else {
            let remaining = duration - time;
            if !auto || remaining <= 0. || remaining / speed > 30. {
                return None;
            }
            let credit_duration = outro.map_or(15_f64.min(duration * 0.1), |segment| {
                duration - rustyfin_core::timeline::seconds_from_ticks(segment.start_ticks)
            });
            (remaining, credit_duration.min(30. * speed), false)
        };
        Some(CreditsCountdown {
            seconds: (remaining / speed).ceil() as u64,
            ring: (100. * (remaining / total.max(0.001)).clamp(0., 1.)).round() as u8,
            skipping,
        })
    }

    fn credits_heading(&self, countdown: Option<CreditsCountdown>) -> String {
        match countdown {
            Some(CreditsCountdown {
                seconds,
                skipping: true,
                ..
            }) => format!("Skipping credits in {seconds}s"),
            Some(CreditsCountdown { seconds, .. }) => format!("Up next in {seconds}s"),
            None => "Up next".into(),
        }
    }

    fn active_caption(&self, p: &Player) -> String {
        self.controls.captions.active(
            p.status.position - self.controls.adjustments.subtitle_delay_seconds(),
            |index, at| p.text_at(index, at),
        )
    }

    fn active_profile_notice(&self, now: Instant) -> Option<&'static str> {
        self.controls
            .profile_notice
            .filter(|(_, shown)| now.saturating_duration_since(*shown) < Duration::from_secs(5))
            .map(|(text, _)| text)
    }

    pub(super) fn playback_screen(
        &self,
        root: Div,
        p: &Player,
        w: &Window,
        chrome_opacity: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let view = w.viewport_size();
        let width = f32::from(view.width);
        let height = f32::from(view.height - titlebar::height(w));
        let show_bar = chrome_opacity > 0.;
        let view = cx.weak_entity();
        let performance_paints = p.performance.enabled.then(|| p.performance.paints.clone());
        let mut root = root.relative().child(
            canvas(
                |_, _, _| (),
                move |_, _, w, _| {
                    if let Some(paints) = &performance_paints {
                        paints.set(paints.get().saturating_add(1));
                    }
                    w.on_mouse_event(move |event: &MouseDownEvent, phase, w, cx| {
                        let size = w.viewport_size();
                        // GPUI also dispatches mouse events from the Windows title bar and resize frame.
                        if phase == DispatchPhase::Capture
                            && event.button == MouseButton::Left
                            && event.position.x >= px(0.)
                            && event.position.y >= titlebar::height(w)
                            && event.position.x < size.width
                            && event.position.y < size.height
                        {
                            let _ = view.update(cx, |s, cx| {
                                if let Some(player) = &mut s.player {
                                    player.use_pointer_controls();
                                    if player.panel_open {
                                        s.menu_focus.scope.focus(w, cx);
                                    } else {
                                        s.focus.focus(w, cx);
                                    }
                                    // Let the control click run without assigning mouse focus.
                                    w.prevent_default();
                                    cx.notify();
                                }
                            });
                        }
                    });
                },
            )
            .absolute()
            .size(px(0.)),
        );
        if p.audio_only {
            root = root.bg(rgb(BG)).child(self.now_playing(p, cx));
        } else {
            // Keep the client area opaque until there is a picture beneath GPUI's overlay.
            if !p.status.video_presented {
                root = root.bg(rgb(0));
                // Bridge into the first frame with cached title art only. Never delay the video
                // for a fetch or reveal an unwatched episode still in spoiler-safe mode.
                if let Some(item) = self.playing.as_ref()
                    && let Some(image) =
                        self.artwork.get(item.art(ArtKind::Backdrop)).or_else(|| {
                            if item.kind == "Episode"
                                && self.prefs.appearance.hide_unwatched_previews
                            {
                                None
                            } else {
                                self.artwork.get(item.landscape())
                            }
                        })
                {
                    let size = image.size(0);
                    let fit = if size.width < size.height {
                        ObjectFit::Contain
                    } else {
                        ObjectFit::Cover
                    };
                    root = root.child(
                        img(image)
                            .absolute()
                            .inset_0()
                            .size_full()
                            .object_fit(fit)
                            .opacity(0.38),
                    );
                }
            }
            root = root.child(div().flex_1()).child(
                div()
                    .id("video-surface")
                    .absolute()
                    .inset_0()
                    .when(!show_bar, |d| {
                        d.children(accessibility::show_playback_controls())
                    })
                    .on_click(cx.listener(|s, event: &ClickEvent, w, cx| {
                        if event.click_count() == 2 {
                            crate::window_placement::fullscreen(
                                w,
                                cx,
                                s.prefs.video.fullscreen_display.as_deref(),
                            );
                        }
                    })),
            );

            if p.caption_height > 0. {
                let text = self.active_caption(p);
                if !text.is_empty() {
                    let cw = (width * 0.88).min(1140.);
                    let y = height - if show_bar { CONTROLS_HEIGHT } else { 0. } - p.caption_height;
                    let bounds = Bounds::new(
                        point(px((width - cw) * 0.5), px(y)),
                        size(px(cw), px(p.caption_height)),
                    );
                    root = root.child(
                        floating(bounds)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                outlined_text(text, |d| d.text_center().line_clamp(2))
                                    .max_w(px(cw))
                                    .when_some(
                                        self.controls.adjustments.subtitles.opacity,
                                        |d, opacity| d.bg(rgba(u32::from(opacity) * 255 / 100)),
                                    )
                                    .text_size(px(self.prefs.playback.subtitle_size as f32
                                        * 0.8
                                        * f32::from(self.controls.adjustments.subtitles.size)
                                        / 100.)),
                            ),
                    );
                }
            }
        }
        let strip = self.filmstrip_range(w);
        if show_bar && !p.audio_only {
            // Fade with the controls on the compositor's UI plane. Never darken
            // the video surface when controls are hidden.
            let ink = player_glass_fill(0x000000de, p.native_dolby());
            let lower: f32 = if strip.is_some() { 400. } else { 212. };
            root = root
                .child(
                    coat(180., ink, 0, 0., 1.)
                        .bottom_auto()
                        .h(px(166.))
                        .opacity(chrome_opacity),
                )
                .child(
                    coat(180., 0, ink, 0., 1.)
                        .top_auto()
                        .h(px(lower.min(height * 0.78)))
                        .opacity(chrome_opacity),
                );
            if self.has_chapter_strip(p) && !p.panel_open {
                root = root.child(
                    div()
                        .absolute()
                        .top(px(EDGE + 6.))
                        .right(px(OSD_MARGIN_X))
                        .opacity(chrome_opacity)
                        .child(
                            self.menu_button("Chapters", "\u{e8fd}", PlayerMenu::Chapters, cx)
                                .w_auto()
                                .px_3()
                                .gap_2()
                                .rounded_full()
                                .bg(rgba(player_glass_fill(PLAYER_TITLE_FILL, p.native_dolby())))
                                .child(label("Chapters", 13., TEXT)),
                        ),
                );
            }
        }
        let mut upper = div()
            .absolute()
            .left(px(OSD_MARGIN_X))
            .top(px(EDGE))
            .flex()
            .flex_col()
            .items_start()
            .gap(px(8.));
        if show_bar && !p.audio_only {
            upper = upper.child(
                self.playback_title(p, width, cx)
                    .opacity(chrome_opacity)
                    .when(chrome_opacity < 1., |d| {
                        d.layer_translate(point(px(0.), px(-5. * (1. - chrome_opacity))))
                    }),
            );
            if p.silent_audio_output() {
                let message = "No audio device available. Video is playing without sound.";
                upper = upper.child(
                    osd_glass(div(), p, PLAYER_NOTICE_FILL)
                        .max_w(px((width - 2. * OSD_MARGIN_X).min(390.)))
                        .px_3()
                        .py_2()
                        .opacity(chrome_opacity)
                        .child(label(message, 13., BODY).line_clamp(2))
                        .children(accessibility::status(message)),
                );
            }
        }
        if let Some(message) = self.active_profile_notice(Instant::now()) {
            let (heading, detail) = message
                .split_once('\n')
                .map_or((message, None), |(a, b)| (a, Some(b)));
            upper = upper.child(
                osd_glass(div(), p, PLAYER_NOTICE_FILL)
                    .max_w(px((width - 2. * OSD_MARGIN_X).min(390.)))
                    .px_3()
                    .py_2()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(icon("\u{e946}", 16.).text_color(rgb(0xa7d5c7)))
                    .child(
                        div()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(title(heading, 14.).line_height(px(18.)).line_clamp(2))
                            .when_some(detail, |d, text| {
                                d.child(label(text, 12., BODY).line_height(px(16.)).line_clamp(2))
                            }),
                    )
                    .children(accessibility::status(message)),
            );
        }
        #[cfg(target_os = "linux")]
        if buffering_notice_visible(&p.status) {
            let message = "Buffering…";
            upper = upper.child(
                osd_glass(div(), p, PLAYER_NOTICE_FILL)
                    .px_3()
                    .py_2()
                    .child(label(message, 13., BODY))
                    .children(accessibility::status(message)),
            );
        }
        if p.performance.enabled {
            upper = upper.child(self.performance_overlay(p, width));
        }
        root = root.child(upper);
        let credits = self.credits_prompt();
        let mut skip = self.segment_skip_button(p, show_bar, cx);
        if credits.is_none()
            && self.seek_preview_fraction(p, w).is_none()
            && let Some(skip) = skip.take()
        {
            let bottom = CONTROLS_HEIGHT + p.caption_height + EDGE;
            root = root.child(
                div()
                    .absolute()
                    .right(px(rail(width).0))
                    .bottom(px(bottom))
                    .child(skip),
            );
        }
        let panel_opacity = if p.panel_open {
            self.controls
                .menu_revealed_at
                .map(panel_reveal)
                .or(Some(1.))
        } else {
            self.controls.menu_closing.and_then(|(start, opacity)| {
                let t = (start.elapsed().as_secs_f32() / MENU_DISMISS).min(1.);
                (t < 1.).then_some(opacity * (1. - t * t))
            })
        };
        if p.panel_open {
            root = root.child(div().absolute().inset_0().occlude().on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, _, w, cx| {
                    s.close_player_menu(w, cx);
                }),
            ));
        }
        if show_bar {
            root = root.child(
                self.transport(p, w, cx)
                    .relative()
                    .when(chrome_opacity < 1., |d| {
                        d.layer_translate(point(px(0.), px((1. - chrome_opacity) * 8.)))
                    })
                    .opacity(chrome_opacity),
            );
            if !p.panel_open
                && let Some(preview) = self.episode_preview(p, width)
            {
                root = root.child(preview.opacity(chrome_opacity));
            }
        }
        if let Some(range) = strip
            && let Some(opacity) = panel_opacity
        {
            if opacity < 1. {
                w.request_animation_frame();
            }
            root = root.child(self.chapter_strip(p, range, w, cx).opacity(opacity));
        } else if let Some(opacity) = panel_opacity {
            if opacity < 1. {
                w.request_animation_frame();
            }
            let page = self.controls.menu;
            let episodes = page.episode_drawer();
            let (menu, preferred_height) = self.playback_menu(p, w, cx);
            let bounds = menu_bounds(
                width,
                height,
                preferred_height,
                page,
                show_bar && !p.audio_only,
            );
            let offset = (1. - opacity) * if episodes { 22. } else { 8. };
            root = root.child(
                floating(bounds)
                    .opacity(opacity)
                    .when(opacity < 1., |d| {
                        d.layer_translate(if episodes {
                            point(px(offset), px(0.))
                        } else {
                            point(px(0.), px(offset))
                        })
                    })
                    .child(div().size_full().occlude().child(menu))
                    .when(!p.panel_open, |d| {
                        d.child(
                            div()
                                .absolute()
                                .inset_0()
                                .occlude()
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()),
                        )
                    }),
            );
        } else if let Some(next) = credits {
            let bottom = CONTROLS_HEIGHT + p.caption_height + EDGE;
            let countdown = self.credits_countdown(p);
            let heading = self.credits_heading(countdown);
            let art = self.artwork.get(next.landscape());
            let accent = art
                .as_deref()
                .and_then(|image| self.artwork.episode_accent(image))
                .unwrap_or_else(|| rgb(TEXT));
            let mut info = div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(label(heading, 13., MUTED))
                .child(title(next.name.clone(), 18.).truncate());
            if let (Some(season), Some(episode)) = (next.parent_index_number, next.index_number) {
                info = info.child(label(format!("S{season} E{episode}"), 13., MUTED));
            }
            let card = video_overlay_surface(div(), p, PLAYER_DRAWER_FILL)
                .w_full()
                .max_w(px(408.))
                .min_h(px(140.))
                .occlude()
                .rounded(px(12.))
                .p_3()
                .flex()
                .flex_col()
                .justify_between()
                .gap_3()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .when_some(art, |d, art| {
                            d.child(
                                img(art)
                                    .w(px(96.))
                                    .h(px(54.))
                                    .rounded_md()
                                    .object_fit(ObjectFit::Cover),
                            )
                        })
                        .child(info)
                        .when_some(countdown, |d, countdown| {
                            d.child(countdown_ring(countdown, accent))
                        }),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .child(
                            pill("credits-next", "Play next", Some(PLAY), true)
                                .track_focus(&self.menu_focus.next)
                                .on_click(cx.listener(|s, _, w, cx| s.play_from_credits(w, cx))),
                        )
                        .children(skip)
                        .child(
                            pill("watch-credits", "Watch credits", None, false)
                                .track_focus(&self.menu_focus.credits)
                                .on_click(cx.listener(|s, _, w, cx| s.watch_credits(w, cx))),
                        ),
                );
            // The player surface can be smaller than the compositor's window viewport.
            root = root.child(
                div()
                    .absolute()
                    .left(px(OSD_MARGIN_X))
                    .right(px(OSD_MARGIN_X))
                    .bottom(px(bottom))
                    .flex()
                    .justify_end()
                    .child(card),
            );
        } else if show_bar && let Some(f) = self.seek_preview_fraction(p, w) {
            let chapter = self.preview_chapter(w);
            let art = self.artwork.trickplay.preview().or_else(|| {
                chapter.and_then(|(i, _, _)| {
                    self.artwork
                        .get(self.playing.as_ref()?.art(ArtKind::Chapter(i)))
                })
            });
            let timestamp = clock(f64::from(f) * p.status.duration);
            let caption = chapter.map_or(timestamp.clone(), |(i, chapter, _)| {
                let name = chapter
                    .name
                    .clone()
                    .unwrap_or_else(|| format!("Chapter {}", i + 1));
                format!("{timestamp} · {name}")
            });
            let has_image = art.is_some();
            let preview_width = if chapter.is_some() {
                PREVIEW_WIDTH
            } else {
                65.
            };
            let (sw, sh) = art.as_ref().map_or((preview_width, 30.), |image| {
                let pixels = image.size(0);
                let aspect = pixels.width.0.max(1) as f32 / pixels.height.0.max(1) as f32;
                let width = PREVIEW_WIDTH.min(PREVIEW_HEIGHT * aspect);
                (width, width / aspect)
            });
            let (left, length) = self
                .controls
                .seek_rail
                .bounds()
                .map(|r| (f32::from(r.left()), f32::from(r.size.width)))
                .unwrap_or_else(|| rail(width));
            let x = (left + f * length - sw * 0.5).clamp(EDGE, (width - EDGE - sw).max(EDGE));
            // Keep an edge-clamped preview clear of the elapsed/remaining clocks.
            let near_clock = x < left + 72. || x + sw > width - left - 72.;
            let bottom = OSD_MARGIN_BOTTOM
                + 1.
                + DOCK_PADDING
                + OSD_TARGET
                + DOCK_GAP
                + SEEK_HIT_HEIGHT
                + if near_clock { CLOCK_HEIGHT + 5. } else { 6. };
            let bounds = Bounds::new(point(px(x), px(height - bottom - sh)), size(px(sw), px(sh)));
            root = root.child(
                floating(bounds)
                    .opacity(chrome_opacity)
                    .rounded(px(7.))
                    .overflow_hidden()
                    .bg(rgba(PLAYER_NOTICE_FILL))
                    .flex()
                    .items_center()
                    .justify_center()
                    .when_some(art, |d, image| {
                        d.child(
                            img(image)
                                .absolute()
                                .inset_0()
                                .size_full()
                                .rounded(px(7.))
                                .object_fit(ObjectFit::Cover),
                        )
                    })
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .rounded(px(7.))
                            .border_1()
                            .border_color(rgba(PLAYER_GLASS_EDGE)),
                    )
                    .child(
                        label(caption, 12., TEXT)
                            .max_w(px((sw - 6.).max(1.)))
                            .truncate()
                            .px_1()
                            .rounded_sm()
                            .bg(rgba(PLAYER_NOTICE_FILL))
                            .when(has_image, |d| d.absolute().bottom(px(4.))),
                    ),
            );
        }
        root
    }
}

#[cfg(test)]
mod tests {
    use super::{CONTROLS_HEIGHT, EDGE, PLAYBACK_TITLE_MAX_HEIGHT, PlayerMenu, menu_bounds, px};

    #[test]
    fn menus_clear_the_dock_even_during_reveal() {
        for (width, height) in [(800., 480.), (1040., 680.), (1536., 864.), (3072., 1728.)] {
            for page in [
                PlayerMenu::Settings,
                PlayerMenu::PlaybackDetails,
                PlayerMenu::Shaders,
                PlayerMenu::Episodes,
            ] {
                let bounds = menu_bounds(width, height, 810., page, true);
                assert!(bounds.size.height > px(0.));
                assert!(bounds.bottom() + px(8.) < px(height - CONTROLS_HEIGHT));
            }
        }
    }
    #[test]
    fn tall_playback_panels_clear_the_title_in_narrow_windows() {
        let bottom = px(720. - CONTROLS_HEIGHT - super::MENU_GAP);
        for page in [PlayerMenu::Episodes, PlayerMenu::Info] {
            let narrow = menu_bounds(1080., 720., 810., page, true);
            assert!(narrow.top() >= px(EDGE + PLAYBACK_TITLE_MAX_HEIGHT + 8.));
            assert_eq!(narrow.bottom(), bottom);
            let wide = menu_bounds(1920., 720., 810., page, true);
            assert_eq!(wide.top(), px(16.));
            assert_eq!(wide.bottom(), bottom);
        }
    }
}
