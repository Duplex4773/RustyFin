use super::*;
use crate::{
    jellyfin::Source,
    player::ShaderStatus,
    preferences::Shader,
    ui::playback::{BITRATE_LIMITS, PlayerMenu, bitrate_limit_label},
};
use PlayerMenu::*;
use std::num::NonZeroU32;
mod episodes;
mod file_info;

const ROW: f32 = 38.;
const HEADER: f32 = 48.;
const SECONDARY: u32 = BODY;
const SHADER_READOUT: f32 = 62.;

pub(super) fn shader_status_details(status: ShaderStatus) -> (&'static str, String, u32) {
    use rustyfin_mpv::diagnostics::ShaderTone;
    let (state, detail, tone) = status.readout();
    let color = match tone {
        ShaderTone::Normal => TEXT,
        ShaderTone::Muted => SECONDARY,
        ShaderTone::Warning => 0xffd9b3,
    };
    (state, detail, color)
}

fn shader_readout(status: ShaderStatus) -> Div {
    let (state, detail, color) = shader_status_details(status);
    div()
        .h(px(SHADER_READOUT))
        .w_full()
        .flex_none()
        .px_3()
        .flex()
        .flex_col()
        .justify_center()
        .border_b_1()
        .border_color(rgba(0xffffff28))
        .child(label(state, 14., color).font_weight(FontWeight::SEMIBOLD))
        .child(label(detail, 12., SECONDARY).line_clamp(2))
}

impl PlayerMenu {
    fn title(self) -> &'static str {
        match self {
            Settings => "Playback Settings",
            Speed => "Playback Speed",
            Zoom => "Zoom",
            Shaders => "Shaders",
            Quality => "Quality",
            Timer => "Sleep Timer",
            AudioOutput => "Audio output",
            AudioSync => "Audio Sync",
            SubtitleSync => "Adjust subtitles",
            PlaybackDetails => "Playback details",
            Audio => "Audio Tracks",
            Subtitles => "Subtitles",
            Chapters => "Chapters",
            Episodes => "Episodes",
            EpisodeSeasons => "Choose season",
            Queue => "Up Next",
            Info => "File Info",
        }
    }
    fn glyph(self) -> &'static str {
        match self {
            Settings => "\u{e9e9}",
            Speed => "\u{ec4a}",
            Zoom => "\u{e8a3}",
            Shaders => "\u{e790}",
            Quality => "\u{e714}",
            Timer => "\u{e708}",
            AudioSync => "\u{e895}",
            SubtitleSync | Subtitles => "\u{e7f0}",
            Audio | AudioOutput => "\u{e8d6}",
            Chapters => "\u{e8fd}",
            Episodes | EpisodeSeasons => "\u{e8fd}",
            Queue => "\u{e8ef}",
            PlaybackDetails | Info => "\u{e946}",
        }
    }
}

fn line() -> Div {
    div()
        .h(px(ROW))
        .flex_none()
        .px_3()
        .w_full()
        .flex()
        .items_center()
        .gap_2()
}

fn action(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    glyph: Option<&'static str>,
) -> Stateful<Div> {
    action_row(id, name, glyph, None)
}

fn action_row(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    glyph: Option<&'static str>,
    state: Option<bool>,
) -> Stateful<Div> {
    let name = name.into();
    let button = line()
        .id(id)
        .focusable()
        .tab_stop(true)
        .cursor_pointer()
        .rounded_md()
        .border_1()
        .border_color(rgba(0x00000000))
        .hover(|d| d.bg(rgba(0xffffff16)))
        .focus(|d| d.bg(rgba((ACTIVE << 8) | 0xb0)).border_color(rgb(FOCUS)))
        .when_some(glyph, |d, g| {
            d.child(icon(g, 17.).text_color(rgb(SECONDARY)))
        })
        .child(label(name.clone(), 15., TEXT).min_w_0().flex_1().truncate());
    match state {
        Some(on) => accessibility::switch(button.child(switch(on)), name, on, None),
        None => accessibility::button(button, name, None, false),
    }
}

fn unavailable_shader_row(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    reason: &'static str,
) -> Stateful<Div> {
    line()
        .id(id)
        .rounded_md()
        .child(label(name, 15., MUTED).flex_1().min_w_0().truncate())
        .child(icon("\u{e7ba}", 17.).text_color(rgb(MUTED)))
        .tooltip(move |w, cx| {
            super::player_chrome::player_tooltip(Tooltip::new(reason)).build(w, cx)
        })
}

fn selection(id: impl Into<ElementId>, name: impl Into<SharedString>, on: bool) -> Stateful<Div> {
    action(id, name, None).when(on, |d| {
        d.child(icon("\u{e73e}", 16.).text_color(rgb(FOCUS)))
    })
}

fn switch(on: bool) -> Div {
    div()
        .relative()
        .flex_none()
        .w(px(38.))
        .h(px(22.))
        .rounded_full()
        .border_2()
        .border_color(if on { rgb(FOCUS) } else { rgba(0xffffff70) })
        .bg(if on { rgb(FOCUS) } else { rgba(0x0a0e105e) })
        .child(
            div()
                .absolute()
                .left(px(if on { 17. } else { 2. }))
                .top(px(2.))
                .size(px(14.))
                .rounded_full()
                .bg(rgb(if on { BG } else { SECONDARY })),
        )
}

fn readout(name: &str, value: impl Into<String>) -> Div {
    let value = value.into();
    div()
        .w_full()
        .min_h(px(ROW))
        .flex_none()
        .px_3()
        .py_2()
        .flex()
        .items_center()
        .gap_3()
        .child(
            label(name.to_owned(), 13., SECONDARY)
                .w(rems(7.25))
                .flex_none(),
        )
        .child(label(value, 14., TEXT).min_w_0().flex_1())
}

fn speed_label(speed: f64) -> String {
    if speed == 1. {
        "Normal".into()
    } else {
        format!("{speed}×")
    }
}

fn playback_menu_fill(page: PlayerMenu) -> u32 {
    if page.episode_drawer() {
        PLAYER_DRAWER_FILL
    } else {
        PLAYER_MENU_FILL
    }
}

fn playback_quality(
    local_file: bool,
    transcoding: bool,
    source_bitrate: Option<u64>,
) -> (&'static str, Option<String>) {
    if transcoding {
        ("Jellyfin transcode", None)
    } else {
        (
            if local_file {
                "Local file"
            } else {
                "Direct Play"
            },
            source_bitrate
                .filter(|&rate| rate > 0)
                .map(|bitrate| format!("{:.1} Mbps", bitrate as f64 / 1_000_000.)),
        )
    }
}

fn quality_preference(limit: Option<NonZeroU32>) -> String {
    limit.map_or_else(|| "Automatic".into(), bitrate_limit_label)
}

impl Library {
    pub(super) fn current_source(&self) -> Option<&Source> {
        self.player
            .as_ref()
            .map(|player| &player.opening_request.source)
    }

    fn sleep_label(&self) -> String {
        if self.controls.sleep_at_end {
            "End of title".into()
        } else if let Some(t) = self.controls.sleep {
            format!(
                "{} left",
                clock(t.saturating_duration_since(Instant::now()).as_secs_f64())
            )
        } else {
            "Off".into()
        }
    }

    fn navigate_setting(
        &self,
        page: PlayerMenu,
        value: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        action(page.title(), page.title(), Some(page.glyph()))
            .when(self.menu_focus.settings_row == page, |d| {
                self.initial_menu_button(d)
            })
            .child(
                label(value, 13., SECONDARY)
                    .truncate()
                    .max_w(relative(0.45)),
            )
            .child(icon(NEXT, 12.).text_color(rgb(SECONDARY)))
            .on_click(cx.listener(move |s, _, _, cx| s.enter_player_menu(page, cx)))
    }

    fn settings_rows(&self, p: &Player, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut rows = Vec::new();
        // Group labels are non-focusable rows. Keep them inside the same scroll
        // container so the existing focus handles continue to reveal the right item.
        let heading = |name: &'static str| self.eyebrow(name).h(px(ROW)).px_3().into_any_element();
        rows.push(heading(if p.audio_only { "DELIVERY" } else { "PICTURE" }));
        let request = &p.opening_request;
        let (route, _) = playback_quality(
            p.local_file,
            request.server_tone_mapped(),
            request.source.bitrate,
        );
        let preference = request
            .can_change_bitrate()
            .then(|| quality_preference(request.manual_bitrate_limit));
        let reason = request.transcode_reason_label();
        let summary =
            preference.map_or_else(|| route.to_owned(), |value| format!("{value} · {route}"));
        let accessible_name = reason.map_or_else(
            || format!("Quality, {summary}"),
            |reason| format!("Quality, {summary}, {reason}"),
        );
        rows.push(
            accessibility::button(
                action(Quality.title(), Quality.title(), Some(Quality.glyph())),
                accessible_name,
                None,
                false,
            )
            .when(self.menu_focus.settings_row == Quality, |row| {
                self.initial_menu_button(row)
            })
            .h(px(if reason.is_some() { 50. } else { ROW }))
            .child(
                div()
                    .min_w_0()
                    .max_w(relative(0.72))
                    .flex()
                    .flex_col()
                    .items_end()
                    .child(label(summary, 13., SECONDARY).max_w_full().truncate())
                    .when_some(reason, |row, reason| {
                        row.child(label(reason, 12., MUTED).max_w_full().truncate())
                    }),
            )
            .child(icon(NEXT, 12.).text_color(rgb(SECONDARY)))
            .on_click(cx.listener(|s, _, _, cx| s.enter_player_menu(Quality, cx)))
            .into_any_element(),
        );
        if p.mpv() && !p.audio_only {
            rows.push(
                self.navigate_setting(
                    Zoom,
                    format!("{:.0}%", self.controls.adjustments.zoom * 100.),
                    cx,
                )
                .into_any_element(),
            );
        }
        if let Some(shader) = p.shader() {
            rows.push(
                self.navigate_setting(Shaders, shader.label().to_owned(), cx)
                    .into_any_element(),
            );
        }
        let audio_start = rows.len();
        if let Some(source) = self.current_source() {
            let streams = source.media_streams.as_deref().unwrap_or_default();
            if let Some(audio) = source
                .selected_audio(self.controls.choice.audio)
                .ok()
                .flatten()
            {
                rows.push(
                    self.navigate_setting(Audio, audio.label(), cx)
                        .into_any_element(),
                );
            }
            if streams.iter().any(|s| s.kind == "Subtitle") {
                let sub = self
                    .controls
                    .choice
                    .subtitle
                    .or(source.default_subtitle_stream_index);
                let value = streams
                    .iter()
                    .find(|s| s.kind == "Subtitle" && s.index == sub)
                    .map_or_else(|| "Off".into(), |s| s.label());
                rows.push(
                    self.navigate_setting(Subtitles, value, cx)
                        .into_any_element(),
                );
            }
        }
        if crate::player::PLAYBACK_CAPS.audio_endpoints {
            let device = self
                .prefs
                .playback
                .audio_endpoint
                .as_ref()
                .and_then(|id| self.audio_devices.iter().find(|(key, _)| key == id))
                .map_or("Windows default", |(_, name)| name);
            rows.push(
                self.navigate_setting(AudioOutput, device.to_owned(), cx)
                    .into_any_element(),
            );
        }
        if p.mpv() {
            rows.push(
                self.navigate_setting(
                    AudioSync,
                    format!("{:+} ms", self.controls.adjustments.audio_delay_ms),
                    cx,
                )
                .into_any_element(),
            );
        }
        if !p.audio_only && (p.mpv() || !self.controls.captions.is_empty()) {
            rows.push(
                self.navigate_setting(
                    SubtitleSync,
                    format!("{:+} ms", self.controls.adjustments.subtitle_delay_ms),
                    cx,
                )
                .into_any_element(),
            );
        }
        if rows.len() > audio_start {
            rows.insert(audio_start, heading("SOUND AND SUBTITLES"));
        }
        rows.push(heading("PLAYBACK"));
        rows.push(
            self.navigate_setting(Speed, speed_label(self.controls.adjustments.speed), cx)
                .into_any_element(),
        );
        rows.push(
            self.navigate_setting(Timer, self.sleep_label(), cx)
                .into_any_element(),
        );
        rows.push(
            action_row(
                "autoplay-next",
                "Auto-Play Next",
                Some("\u{e893}"),
                Some(self.prefs.playback.autoplay),
            )
            .on_click(cx.listener(|s, _, _, cx| {
                s.prefs.playback.autoplay = !s.prefs.playback.autoplay;
                s.save_preferences(cx);
            }))
            .into_any_element(),
        );
        rows.push(
            action_row(
                "performance-overlay",
                "Performance overlay",
                Some("\u{e9d9}"),
                Some(p.performance.enabled),
            )
            .on_click(cx.listener(|s, _, _, cx| {
                if let Some(player) = &mut s.player {
                    let enabled = !player.performance.enabled;
                    player.performance.set_enabled(enabled);
                    s.prefs.playback.performance_overlay = enabled;
                    s.save_preferences(cx);
                    cx.notify();
                }
            }))
            .into_any_element(),
        );
        if let Some(chapters) = self.playing.as_ref().and_then(|i| i.chapters.as_ref())
            && !chapters.is_empty()
            && p.seekable
        {
            rows.push(
                self.navigate_setting(Chapters, chapters.len().to_string(), cx)
                    .into_any_element(),
            );
        }
        if let Some(q) = &self.controls.queue {
            rows.push(
                self.navigate_setting(Queue, q.len().to_string(), cx)
                    .into_any_element(),
            );
        }
        if p.seekable && p.status.ready {
            rows.push(
                action("restart-playback", "Play from beginning", Some("\u{e72c}"))
                    .on_click(cx.listener(|s, _, w, cx| {
                        if let Some(p) = &s.player {
                            let paused = p.status.paused;
                            let rewind = -p.status.duration.max(p.status.position);
                            s.toggle_player_menu(Settings, w, cx);
                            s.control(Some(rewind), cx);
                            if paused {
                                s.control(None, cx);
                            }
                        }
                    }))
                    .into_any_element(),
            );
        }
        if self.next_title().is_some() {
            rows.push(
                action("play-next-title", "Play next", Some("\u{e893}"))
                    .on_click(cx.listener(|s, _, w, cx| s.advance(w, cx)))
                    .into_any_element(),
            );
        }
        rows.push(
            self.navigate_setting(Info, p.label.clone(), cx)
                .into_any_element(),
        );
        rows
    }

    fn initial_menu_button(&self, button: Stateful<Div>) -> Stateful<Div> {
        self.menu_focus.selected.set(true);
        accessibility::focus(button, &self.menu_focus.current)
    }

    fn track_rows(&self, page: PlayerMenu, p: &Player, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut rows = Vec::new();
        let source = &p.opening_request.source;
        let current = &self.controls.choice;
        let audio = page == Audio;
        let index = if audio {
            source
                .selected_audio(current.audio)
                .ok()
                .flatten()
                .and_then(|s| s.index)
        } else if p.mpv() || self.downloads.playing.is_some() {
            current.subtitle.or(source.default_subtitle_stream_index)
        } else {
            self.controls.native_subtitle_index
        };
        let add = |id, label: String, value: i32| {
            let mut choice = current.clone();
            choice.source = Some(source.id.clone());
            if audio {
                choice.audio = Some(value);
            } else {
                choice.subtitle = Some(value);
            }
            let selected = index.unwrap_or(-1) == value;
            selection(("stream-option", id), label, selected)
                .when(selected, |d| self.initial_menu_button(d))
                .on_click(cx.listener(move |s, _, w, cx| {
                    if audio {
                        s.select_audio_track(choice.clone(), w, cx);
                    } else {
                        s.select_subtitle(choice.clone(), w, cx);
                    }
                }))
                .into_any_element()
        };
        if audio && let Some(output) = p.audio_output() {
            rows.push(readout("Output", output).into_any_element());
        }
        if !audio
            && !p.mpv()
            && source
                .media_streams
                .iter()
                .flatten()
                .any(|t| t.bitmap_subtitle() && !t.is_external)
        {
            rows.push(label("Bitmap subtitles open in mpv at this position. On an HDR display, mpv renders HDR instead of sending native Dolby Vision. Choose a text track to stay in Dolby Vision.",13.,SECONDARY).px_3().into_any_element());
        }
        if !audio {
            rows.push(add(0, "Off".into(), -1));
        }
        for (i, t) in source.media_streams.iter().flatten().enumerate() {
            if let Some(index) = t.index
                && ((audio && t.kind == "Audio" && !t.is_external)
                    || (!audio && t.kind == "Subtitle"))
            {
                if !p.mpv() && t.bitmap_subtitle() && !t.is_external {
                    let choice = MediaChoice {
                        subtitle: Some(index),
                        source: Some(source.id.clone()),
                        ..current.clone()
                    };
                    rows.push(
                        action(
                            ("bitmap-mpv", i),
                            format!("{} · Switch to mpv", t.label()),
                            None,
                        )
                        .on_click(
                            cx.listener(move |s, _, w, cx| s.switch_tracks(choice.clone(), w, cx)),
                        )
                        .into_any_element(),
                    );
                } else if let Some(reason) = crate::jellyfin::subtitle_limitation(t, !p.mpv()) {
                    rows.push(
                        line()
                            .flex_col()
                            .items_start()
                            .justify_center()
                            .gap_0()
                            .child(label(t.label(), 14., MUTED).truncate().max_w_full())
                            .child(label(reason, 12., SECONDARY))
                            .into_any_element(),
                    );
                } else {
                    rows.push(add(i + 1, t.label(), index));
                }
            }
        }
        if !audio && !p.audio_only {
            rows.push(
                self.navigate_setting(SubtitleSync, "", cx)
                    .into_any_element(),
            );
        }
        if self.downloads.playing.is_none()
            && self
                .playing
                .as_ref()
                .is_some_and(|i| i.kind == "Episode" && i.series_id.is_some())
            && !self.busy
            && p.status.ready
            && self.controls.subtitle_job.is_none()
        {
            rows.insert(
                0,
                action("apply-series-tracks", "Apply to this series", None)
                    .on_click(cx.listener(|s, _, _, cx| s.apply_playing_series_tracks(cx)))
                    .into_any_element(),
            );
        }
        rows
    }

    fn live_readout(id: &'static str, name: &str, value: String) -> Div {
        accessibility::readable_text(
            readout(name, value.clone()).py_0(),
            id,
            &format!("{name}, {value}"),
            false,
        )
    }

    fn subtitle_step(id: &'static str, name: &'static str, symbol: &'static str) -> Stateful<Div> {
        let button = div()
            .id(id)
            .size(px(32.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .focusable()
            .tab_stop(true)
            .cursor_pointer()
            .rounded_md()
            .bg(rgba(0xffffff12))
            .hover(|d| d.bg(rgba(0xffffff28)))
            .focus_visible(|d| d.bg(rgb(ACTIVE)))
            .child(label(symbol, 18., TEXT));
        tip(button, name)
    }

    fn subtitle_adjustment_rows(&self, p: &Player, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let req = &p.opening_request;
        if req.server_tone_mapped()
            && req.subtitle_index.is_some_and(|i| i >= 0)
            && req.external_subtitle.is_none()
        {
            return vec![
                readout(
                    "Subtitles",
                    "Jellyfin renders these subtitles into the picture.",
                )
                .into_any_element(),
            ];
        }
        let bitmap = self
            .controls
            .choice
            .subtitle
            .or(req.subtitle_index)
            .or(req.source.default_subtitle_stream_index)
            .is_some_and(|index| {
                req.source
                    .media_streams
                    .iter()
                    .flatten()
                    .any(|t| t.index == Some(index) && t.bitmap_subtitle())
            });
        let style = self.controls.adjustments.subtitles;
        let mut rows = Vec::new();
        let timing = self.controls.adjustments.subtitle_delay_seconds();
        let mut row =
            Self::live_readout("live-subtitle-timing", "Timing", format!("{timing:+.1} s"));
        for (id, name, step) in [
            ("sub-earlier", "Earlier by 0.1 s", -1),
            ("sub-later", "Later by 0.1 s", 1),
        ] {
            row = row.child(
                Self::subtitle_step(id, name, if step < 0 { "−" } else { "+" }).on_click(
                    cx.listener(move |s, _, _, cx| {
                        let value = s
                            .controls
                            .adjustments
                            .subtitle_delay_ms
                            .saturating_add(step * 100);
                        if let Some(p) = &s.player {
                            match p.subtitle_delay(value) {
                                Ok(()) => {
                                    s.controls.adjustments.subtitle_delay_ms = value;
                                    s.controls.warning.clear();
                                }
                                Err(e) => s.controls.warning = e.to_string(),
                            }
                        }
                        cx.notify();
                    }),
                ),
            );
        }
        rows.push(row.into_any_element());
        if bitmap {
            rows.push(readout("Style", "This track uses subtitle images.").into_any_element());
        } else {
            for (size, title, value, options) in [
                (
                    true,
                    "Text size",
                    format!("{}%", style.size),
                    [
                        ("sub-smaller", "Smaller text", -10i16),
                        ("sub-larger", "Larger text", 10),
                    ],
                ),
                (
                    false,
                    "Background",
                    style
                        .opacity
                        .map_or_else(|| "Track default".to_owned(), |v| format!("{v}%")),
                    [
                        ("sub-lighter", "Less opaque", -10),
                        ("sub-darker", "More opaque", 10),
                    ],
                ),
            ] {
                let mut row = Self::live_readout(
                    if size {
                        "live-subtitle-size"
                    } else {
                        "live-subtitle-background"
                    },
                    title,
                    value,
                );
                for (id, name, delta) in options {
                    row = row.child(
                        Self::subtitle_step(id, name, if delta < 0 { "−" } else { "+" }).on_click(
                            cx.listener(move |s, _, _, cx| {
                                let style = s.controls.adjustments.subtitles;
                                let next = if size {
                                    style.size_step(delta)
                                } else {
                                    style.opacity_step(delta)
                                };
                                if let Some(p) = &s.player {
                                    match p.subtitle_style(next.size, next.opacity) {
                                        Ok(()) => {
                                            s.controls.adjustments.subtitles = next;
                                            s.update_caption_height();
                                            s.controls.warning.clear();
                                        }
                                        Err(e) => {
                                            let _ = p.subtitle_style(
                                                s.controls.adjustments.subtitles.size,
                                                s.controls.adjustments.subtitles.opacity,
                                            );
                                            s.controls.warning = e.to_string();
                                        }
                                    }
                                }
                                cx.notify();
                            }),
                        ),
                    );
                }
                rows.push(row.into_any_element());
            }
        }
        rows.push(
            action("reset-live-subtitles", "Reset subtitle adjustments", None)
                .on_click(cx.listener(|s, _, _, cx| {
                    if let Some(p) = &s.player {
                        let defaults = rustyfin_core::session::PlaybackAdjustments::default();
                        match p
                            .subtitle_style(defaults.subtitles.size, defaults.subtitles.opacity)
                            .and_then(|_| p.subtitle_delay(defaults.subtitle_delay_ms))
                        {
                            Ok(()) => {
                                s.controls.adjustments.subtitles = defaults.subtitles;
                                s.update_caption_height();
                                s.controls.adjustments.subtitle_delay_ms =
                                    defaults.subtitle_delay_ms;
                                s.controls.warning.clear();
                            }
                            Err(e) => s.controls.warning = e.to_string(),
                        }
                    }
                    cx.notify();
                }))
                .into_any_element(),
        );
        rows
    }

    fn menu_rows(&self, page: PlayerMenu, p: &Player, cx: &mut Context<Self>) -> Vec<AnyElement> {
        match page {
            AudioOutput if !crate::player::PLAYBACK_CAPS.audio_endpoints => Vec::new(),
            AudioOutput => {
                std::iter::once((None, "Windows default".to_owned()))
                    .chain(
                        self.audio_devices
                            .iter()
                            .map(|(id, name)| (Some(id.clone()), name.clone())),
                    )
                    .enumerate()
                    .map(|(i, (id, name))| {
                        let active = id == self.prefs.playback.audio_endpoint;
                        selection(("osd-output", i), name, active)
                            .when(active, |row| self.initial_menu_button(row))
                            .on_click(cx.listener(move |s, _, w, cx| {
                                s.change_audio_output(id.clone(), w, cx)
                            }))
                            .into_any_element()
                    })
                    .collect()
            }
            Settings => self.settings_rows(p, cx),
            Shaders => self.shader_rows(p, cx),
            Audio | Subtitles => self.track_rows(page, p, cx),
            Episodes => self.episode_drawer_rows(p, cx),
            EpisodeSeasons => self.episode_season_rows(cx),
            Speed if p.native_bitstream() => vec![
                readout("Normal", "1× · Digital bitstream").into_any_element(),
                label(
                    "The receiver requires normal speed for this audio output.",
                    13.,
                    SECONDARY,
                )
                .px_3()
                .py_2()
                .into_any_element(),
            ],
            Speed | Zoom => {
                let values: &[f64] = if page == Speed {
                    &[0.25, 0.5, 0.75, 1., 1.25, 1.5, 2., 4., 8.]
                } else {
                    &[0.5, 0.75, 1., 1.25, 1.5, 2.]
                };
                values
                    .iter()
                    .copied()
                    .filter(|rate| page != Speed || p.supports_speed(*rate))
                    .enumerate()
                    .map(|(i, v)| {
                        let speed = page == Speed;
                        let current = if speed {
                            self.controls.adjustments.speed
                        } else {
                            self.controls.adjustments.zoom
                        };
                        let name = if speed {
                            speed_label(v)
                        } else {
                            format!("{:.0}%", 100. * v)
                        };
                        selection(("player-value", i), name, current == v)
                            .when(current == v, |d| self.initial_menu_button(d))
                            .on_click(cx.listener(move |s, _, _, cx| {
                                if let Some(p) = &s.player {
                                    let result = if speed { p.speed(v) } else { p.zoom(v) };
                                    match result {
                                        Ok(()) => {
                                            if speed {
                                                s.controls.adjustments.speed = v;
                                            } else {
                                                s.controls.adjustments.zoom = v;
                                            }
                                            s.controls.warning.clear();
                                        }
                                        Err(e) => s.controls.warning = e.to_string(),
                                    }
                                }
                                cx.notify();
                            }))
                            .into_any_element()
                    })
                    .collect()
            }
            Timer => [
                ("Off", 0),
                ("15 min", 15),
                ("30 min", 30),
                ("60 min", 60),
                ("End of title", -1),
            ]
            .into_iter()
            .enumerate()
            .map(|(i, (name, minutes))| {
                let selected = match minutes {
                    -1 => self.controls.sleep_at_end,
                    0 => !self.controls.sleep_at_end && self.controls.sleep.is_none(),
                    _ => false,
                };
                selection(("timer", i), name, selected)
                    .when(selected, |d| self.initial_menu_button(d))
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.controls.sleep_at_end = minutes < 0;
                        s.controls.sleep = (minutes > 0)
                            .then(|| Instant::now() + Duration::from_secs(minutes as u64 * 60));
                        s.back_player_menu(w, cx);
                    }))
                    .into_any_element()
            })
            .collect(),
            PlaybackDetails => super::player_chrome::playback_badges::detail_rows(p)
                .into_iter()
                .map(|(name, value)| {
                    accessibility::readable_text(
                        readout(name, value.clone()),
                        name,
                        &format!("{name}, {value}"),
                        false,
                    )
                    .into_any_element()
                })
                .collect(),
            SubtitleSync => self.subtitle_adjustment_rows(p, cx),
            AudioSync => {
                let current = self.controls.adjustments.audio_delay_ms;
                let mut rows =
                    vec![readout("Offset", format!("{current:+} ms")).into_any_element()];
                for (i, (name, delta)) in [("−50 ms", -50), ("Reset", 0), ("+50 ms", 50)]
                    .into_iter()
                    .enumerate()
                {
                    rows.push(
                        action(("sync", i), name, None)
                            .on_click(cx.listener(move |s, _, _, cx| {
                                let v = if delta == 0 {
                                    0
                                } else {
                                    current.saturating_add(delta)
                                };
                                if let Some(p) = &s.player {
                                    match p.audio_delay(v) {
                                        Ok(()) => {
                                            s.controls.adjustments.audio_delay_ms = v;
                                            s.controls.warning.clear();
                                        }
                                        Err(e) => s.controls.warning = e.to_string(),
                                    }
                                }
                                cx.notify();
                            }))
                            .into_any_element(),
                    );
                }
                rows
            }
            Quality => {
                let request = &p.opening_request;
                let (route, bitrate) = playback_quality(
                    p.local_file,
                    request.server_tone_mapped(),
                    request.source.bitrate,
                );
                let can_change_bitrate = request.can_change_bitrate();
                let mut rows = Vec::new();
                if can_change_bitrate {
                    rows.push(
                        readout(
                            "Preference",
                            quality_preference(request.manual_bitrate_limit),
                        )
                        .into_any_element(),
                    );
                }
                rows.push(readout("Active route", route).into_any_element());
                if let Some(reason) = request.transcode_reason_label() {
                    rows.push(readout("Reason", reason).into_any_element());
                }
                if let Some(limit) = request.bitrate_limit {
                    rows.push(
                        readout("Stream limit", bitrate_limit_label(limit)).into_any_element(),
                    );
                }
                if let Some(limit) = request.resolution_limit {
                    rows.push(
                        readout(
                            "Resolution limit",
                            format!("{} × {}", limit.width, limit.height),
                        )
                        .into_any_element(),
                    );
                }
                if let Some(bitrate) = bitrate {
                    rows.push(readout("Source bitrate", bitrate).into_any_element());
                }
                if can_change_bitrate {
                    let source_bitrate = request.source.bitrate.filter(|rate| *rate > 0);
                    if let Some(cap) = request.remote_bitrate_limit {
                        rows.push(
                            readout("Remote limit", bitrate_limit_label(cap)).into_any_element(),
                        );
                    }
                    let limits = BITRATE_LIMITS
                        .into_iter()
                        .filter_map(NonZeroU32::new)
                        .filter(|limit| {
                            request.manual_bitrate_limit == Some(*limit)
                                || (request.remote_bitrate_limit.is_none_or(|cap| *limit <= cap)
                                    && source_bitrate
                                        .is_none_or(|source| u64::from(limit.get()) < source))
                        });
                    if self.busy {
                        rows.push(readout("Status", "Opening stream…").into_any_element());
                    }
                    rows.extend(std::iter::once(None).chain(limits.map(Some)).map(|limit| {
                        let selected = request.manual_bitrate_limit == limit;
                        let name = quality_preference(limit);
                        let row = selection(
                            (
                                "bitrate-limit",
                                limit.map_or(0, |value| value.get()) as usize,
                            ),
                            name.clone(),
                            selected,
                        )
                        .when(selected, |row| {
                            accessibility::button(
                                self.initial_menu_button(row),
                                format!("{name}, selected"),
                                None,
                                false,
                            )
                        });
                        row.on_click(
                            cx.listener(move |s, _, w, cx| s.change_playback_bitrate(limit, w, cx)),
                        )
                        .into_any_element()
                    }));
                }
                if self.downloads.playing.is_none()
                    && let Some(sources) =
                        self.playing.as_ref().and_then(|i| i.media_sources.as_ref())
                    && sources.len() > 1
                {
                    rows.push(
                        label("Edition", 13., SECONDARY)
                            .px_3()
                            .py_2()
                            .into_any_element(),
                    );
                    for (i, v) in sources.iter().enumerate() {
                        let choice = MediaChoice {
                            source: Some(v.id.clone()),
                            ..Default::default()
                        };
                        rows.push(
                            selection(("version", i), v.name(), v.id == self.controls.source)
                                .when(!can_change_bitrate && v.id == self.controls.source, |d| {
                                    self.initial_menu_button(d)
                                })
                                .on_click(cx.listener(move |s, _, w, cx| {
                                    s.switch_tracks(choice.clone(), w, cx)
                                }))
                                .into_any_element(),
                        );
                    }
                }
                rows
            }
            Chapters => {
                let chapters = self
                    .playing
                    .as_ref()
                    .and_then(|i| i.chapters.as_deref())
                    .unwrap_or_default();
                let navigation =
                    rustyfin_core::timeline::chapter_navigation(chapters, p.status.position);
                let current = navigation.current;
                let mut rows = Vec::new();
                let jump = |row: Stateful<Div>, at: f64, cx: &mut Context<Self>| {
                    row.on_click(cx.listener(move |s, _, w, cx| {
                        if s.player.is_some() {
                            s.seek_to(at, cx);
                            s.toggle_player_menu(Chapters, w, cx);
                        }
                    }))
                    .into_any_element()
                };
                if let Some(i) = navigation.previous {
                    let chapter = &chapters[i];
                    let name = if current == Some(i) {
                        "Restart chapter"
                    } else {
                        "Previous chapter"
                    };
                    rows.push(jump(
                        action("previous-chapter", name, Some("\u{e892}")),
                        chapter.start_seconds(),
                        cx,
                    ));
                }
                if let Some(i) = navigation.next {
                    let chapter = &chapters[i];
                    rows.push(jump(
                        action("next-chapter", "Next chapter", Some("\u{e893}")),
                        chapter.start_seconds(),
                        cx,
                    ));
                }
                for (i, chapter) in chapters.iter().enumerate() {
                    let at = chapter.start_seconds();
                    let name = chapter
                        .name
                        .clone()
                        .unwrap_or_else(|| format!("Chapter {}", i + 1));
                    let row = selection(
                        ("chapter", i),
                        format!("{}    {name}", clock(at)),
                        current == Some(i),
                    )
                    .when(current == Some(i), |d| self.initial_menu_button(d));
                    rows.push(jump(row, at, cx));
                }
                rows
            }
            Queue => {
                let mut rows = Vec::new();
                if let Some(q) = &self.controls.queue {
                    if q.is_empty() {
                        rows.push(readout("Queue", "Empty").into_any_element());
                    }
                    if let Some(now) = &self.playing {
                        let title = format!("Up Next – {}", now.name);
                        let origin = now.origin.clone();
                        let ids = std::iter::once(now)
                            .chain(q.iter())
                            .map(|i| i.id.clone())
                            .collect::<Vec<_>>();
                        if q.iter().all(|i| i.origin == origin) {
                            rows.push(
                                action("save-queue", "Save as new playlist", None)
                                    .on_click(cx.listener(move |s, _, w, cx| {
                                        if s.busy {
                                            return;
                                        }
                                        let Some(server) = s.source_server(origin.as_deref())
                                        else {
                                            return;
                                        };
                                        let (name, ids) = (title.clone(), ids.clone());
                                        s.work(
                                            w,
                                            cx,
                                            move || {
                                                server.create_playlist(&name, &ids)?;
                                                Ok(name)
                                            },
                                            |s, name, _, _| {
                                                s.controls.warning = format!("Saved {name}");
                                                Ok(())
                                            },
                                        );
                                    }))
                                    .into_any_element(),
                            );
                        }
                    }
                    for (i, item) in q.iter().take(50).enumerate() {
                        rows.push(
                            line()
                                .child(label(item.name.clone(), 14., TEXT).flex_1().truncate())
                                .child(pill(("queue-next", i), "Play next", None, false).on_click(
                                    cx.listener(move |s, _, _, cx| {
                                        if let Some(q) = &mut s.controls.queue
                                            && let Some(item) = q.remove(i)
                                        {
                                            q.push_front(item);
                                        }
                                        cx.notify();
                                    }),
                                ))
                                .child(pill(("queue-remove", i), "Remove", None, false).on_click(
                                    cx.listener(move |s, _, _, cx| {
                                        if let Some(q) = &mut s.controls.queue {
                                            q.remove(i);
                                        }
                                        cx.notify();
                                    }),
                                ))
                                .into_any_element(),
                        );
                    }
                }
                rows
            }
            Info => self.file_info_rows(p, cx),
        }
    }

    fn shader_rows(&self, p: &Player, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(current) = p.shader() else {
            return Vec::new();
        };
        let custom = self
            .prefs
            .video
            .mpv
            .custom_shaders
            .iter()
            .cloned()
            .map(Shader::Custom);
        let mut rows = Vec::new();
        if crate::player::PLAYBACK_CAPS.rtx_vsr {
            let rtx_selected = current == &Shader::RtxVsr;
            let rtx_label = Shader::RtxVsr.label().to_owned();
            let rtx_row = match p.rtx_support() {
                Ok(()) => action_row(
                    "rtx-video-super-resolution",
                    rtx_label,
                    None,
                    Some(rtx_selected),
                )
                .when(rtx_selected, |d| self.initial_menu_button(d))
                .on_click(cx.listener(move |s, _, w, cx| {
                    s.select_shader(
                        if rtx_selected {
                            Shader::Off
                        } else {
                            Shader::RtxVsr
                        },
                        w,
                        cx,
                    );
                })),
                Err(reason) => {
                    unavailable_shader_row("rtx-video-super-resolution", rtx_label, reason)
                }
            };
            rows.push(rtx_row.into_any_element());
            #[cfg(windows)]
            {
                let hdr = match p.hdr_switch() {
                    Ok(on) => action_row("rtx-video-hdr", "RTX Video HDR", None, Some(on))
                        .on_click(cx.listener(|s, _, _, cx| {
                            if let Some(player) = s.player.as_mut() {
                                s.controls.warning = player
                                    .toggle_rtx_hdr()
                                    .err()
                                    .map(|err| format!("{err:#}"))
                                    .unwrap_or_default();
                                cx.notify();
                            }
                        })),
                    Err(reason) => unavailable_shader_row("rtx-video-hdr", "RTX Video HDR", reason),
                };
                rows.push(hdr.into_any_element());
            }
        }
        for (i, shader) in Shader::PRESETS.iter().cloned().chain(custom).enumerate() {
            let id = ("player-shader", i);
            let name = shader.label().to_owned();
            if let Some(reason) = shader.disabled_reason() {
                rows.push(unavailable_shader_row(id, name, reason).into_any_element());
                continue;
            }
            let selected = current == &shader;
            rows.push(
                action(id, name, None)
                    .when(selected, |d| self.initial_menu_button(d))
                    .child(
                        label(shader.description(), 12., SECONDARY)
                            .truncate()
                            .max_w(relative(0.5)),
                    )
                    .when(selected, |d| {
                        d.child(icon("\u{e73e}", 16.).text_color(rgb(FOCUS)))
                    })
                    .on_click(
                        cx.listener(move |s, _, w, cx| s.select_shader(shader.clone(), w, cx)),
                    )
                    .into_any_element(),
            );
        }
        rows.push(
            action("add-shader-file", "Add shader file…", Some("\u{e710}"))
                .on_click(cx.listener(|s, _, w, cx| s.import_shader(w, cx)))
                .into_any_element(),
        );
        rows
    }

    pub(super) fn playback_menu(
        &self,
        p: &Player,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> (Div, f32) {
        let page = self.controls.menu;
        self.menu_focus.selected.set(false);
        let rows = self.menu_rows(page, p, cx);
        let mut scopes = self.menu_focus.rows.borrow_mut();
        scopes.resize_with(rows.len(), || cx.focus_handle());
        if self.menu_focus.entering.replace(false) {
            let weak = cx.weak_entity();
            w.on_next_frame(move |w, cx| {
                let _ = weak.update(cx, |s, cx| {
                    if let Some(p) = s.player.as_ref().filter(|p| p.panel_open)
                        && s.controls.menu == page
                    {
                        let focus = &s.menu_focus;
                        if matches!(page, Info | PlaybackDetails) {
                            focus.close.focus(w, cx);
                        } else if focus.selected.get() {
                            focus.current.focus(w, cx);
                        } else {
                            focus.close.focus(w, cx);
                            w.focus_next(cx);
                            if !focus.scope.contains_focused(w, cx) {
                                focus.close.focus(w, cx);
                            }
                        }
                        focus.reveal(
                            w,
                            cx,
                            !s.player_menu_notice(page).is_empty(),
                            page == Episodes,
                        );
                        if !p.keyboard_controls() {
                            focus.scope.focus(w, cx);
                        }
                        cx.notify();
                    }
                });
            });
        }
        let notice = self.player_menu_notice(page).to_owned();
        let warning = !notice.is_empty();
        let shader_status = (page == Shaders).then(|| p.shader_status()).flatten();
        let status_height = if shader_status.is_some() {
            SHADER_READOUT
        } else {
            0.
        };
        let height = if page == Settings && !warning {
            // Fit whole rows above the clocks, including the taller bitrate reason.
            let reason_height = if p.opening_request.transcode_reason_label().is_some() {
                50. - ROW
            } else {
                0.
            };
            let fixed = HEADER + 12. + reason_height;
            let bounds = super::player_chrome::settings_capacity(w, !p.audio_only);
            let visible = ((bounds - fixed) / ROW)
                .floor()
                .max(1.)
                .min(rows.len() as f32);
            fixed + visible * ROW
        } else if page.episode_drawer() || page == Info {
            810.
        } else {
            (HEADER
                + status_height
                + 12.
                + ROW * rows.len() as f32
                + if warning { 48. } else { 0. })
            .min(492.)
        };
        let header = div()
            .h(px(HEADER))
            .w_full()
            .flex_none()
            .px_3()
            .flex()
            .items_center()
            .gap_2()
            .border_b_1()
            .border_color(rgba(0xffffff28))
            .when(matches!(page, Settings | Episodes), |d| {
                d.child(icon(page.glyph(), 19.).ml_1())
            })
            .when(!matches!(page, Settings | Episodes), |d| {
                d.child(
                    glyph_button("Back", BACK)
                        .on_click(cx.listener(|s, _, w, cx| s.back_player_menu(w, cx))),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(section_heading(page.title(), 18.))
                    .when_some(
                        self.playing
                            .as_ref()
                            .and_then(|i| i.series_name.as_ref())
                            .filter(|_| page.episode_drawer()),
                        |d, name| d.child(label(name.clone(), 12., SECONDARY).truncate()),
                    ),
            )
            .child(
                glyph_button(
                    if page.episode_drawer() {
                        "Close episodes"
                    } else {
                        "Close playback settings"
                    },
                    "\u{e711}",
                )
                .track_focus(&self.menu_focus.close)
                .on_click(cx.listener(move |s, _, w, cx| s.toggle_player_menu(page, w, cx))),
            );
        let body =
            div()
                .id(("player-menu-body", page as usize))
                .track_scroll(&self.menu_focus.scroll)
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .px(px(6.))
                .py(px(6.))
                .when(warning, |d| {
                    d.child(label(notice, 13., 0xffd9b3).px_3().py_2())
                })
                .children(rows.into_iter().zip(scopes.iter()).enumerate().map(
                    |(i, (row, handle))| {
                        div()
                            .id(("menu-row", i))
                            .track_focus(handle)
                            .tab_stop(false)
                            .child(row)
                    },
                ));
        let mut content = div().flex_1().min_h_0().flex().flex_col().relative();
        if scrolling::animations_enabled(cx)
            && let Some((start, direction)) = self.controls.menu_page_motion
        {
            let remaining = 1. - (start.elapsed().as_secs_f32() / 0.16).min(1.);
            if remaining > 0. {
                let offset = remaining * remaining * remaining;
                w.request_animation_frame();
                content = content
                    .left(px(14. * direction * offset))
                    .opacity(1. - 0.45 * offset);
            }
        }
        let fill = playback_menu_fill(page);
        (
            super::player_chrome::video_overlay_surface(div(), p, fill)
                .bg(player_glass_gradient(
                    player_glass_fill(fill, p.native_dolby()),
                    0.91,
                ))
                .track_focus(&self.menu_focus.scope)
                .tab_stop(false)
                .size_full()
                .flex()
                .flex_col()
                .overflow_hidden()
                .rounded(px(OSD_RADIUS))
                .child(header)
                .child(
                    content
                        .when(page == Episodes, |d| {
                            d.children(self.episode_season_selector(cx))
                        })
                        .when_some(shader_status, |d, status| d.child(shader_readout(status)))
                        .child(body),
                ),
            height + 2.,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{
        EpisodeSeasons, Episodes, Info, Quality, Settings, playback_menu_fill, playback_quality,
        quality_preference,
    };

    #[test]
    fn menu_material_has_deeper_tint_in_the_episode_drawer() {
        for page in [Settings, Quality, Info] {
            assert_eq!(playback_menu_fill(page) & 0xff, 0xad);
        }
        for page in [Episodes, EpisodeSeasons] {
            assert_eq!(playback_menu_fill(page) & 0xff, 0xd4);
        }
    }

    #[test]
    fn quality_readout_distinguishes_the_transcode_from_the_original() {
        let bitrate = Some(21_600_000);
        assert_eq!(
            playback_quality(false, true, bitrate),
            ("Jellyfin transcode", None)
        );
        assert_eq!(
            playback_quality(false, false, bitrate),
            ("Direct Play", Some("21.6 Mbps".into()))
        );
        assert_eq!(playback_quality(true, false, None), ("Local file", None));
        assert_eq!(quality_preference(None), "Automatic");
        assert_eq!(
            quality_preference(2_000_000.try_into().ok()),
            "Up to 2 Mbps"
        );
    }
}
