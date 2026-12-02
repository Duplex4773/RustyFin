use super::{
    settings::{group, section_stack, settings_columns, toggle},
    *,
};
use crate::{
    jellyfin::TranscodeCodec,
    preferences::{Channels, DesktopSettings, ScalingQuality, SubtitleStyle},
};
use rustyfin_core::session::ResumeRewind;

fn control_choices() -> Div {
    div().w_full().flex().items_center().flex_wrap().gap_2()
}

fn setting_choices(name: &'static str, description: &'static str, choices: Div) -> Div {
    div()
        .w_full()
        .px(px(14.))
        .py_3()
        .flex()
        .flex_col()
        .gap_2()
        .child(title(name, 15.))
        .when(!description.is_empty(), |d| {
            d.child(label(description, 14., BODY).line_height(px(19.)))
        })
        .child(choices)
}

impl Library {
    fn preference_toggle(
        &self,
        name: &'static str,
        description: &'static str,
        on: bool,
        field: fn(&mut DesktopSettings) -> &mut bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        self.settings_row(cx, name, VIDEO, name, description, toggle(on))
            .on_click(cx.listener(move |s, _, _, cx| {
                s.update_settings(cx, |settings| {
                    let value = field(settings);
                    *value = !*value;
                });
            }))
    }

    fn preference_choices<T, L>(
        &self,
        id: &'static str,
        current: &T,
        options: impl IntoIterator<Item = (T, L)>,
        update: fn(&mut DesktopSettings, T),
        cx: &Context<Self>,
    ) -> Div
    where
        T: Clone + PartialEq + 'static,
        L: Into<SharedString>,
    {
        control_choices().children(
            options
                .into_iter()
                .enumerate()
                .map(|(index, (value, name))| {
                    self.settings_choice(cx, (id, index), name, current == &value)
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.update_settings(cx, |settings| update(settings, value.clone()));
                        }))
                }),
        )
    }

    pub(super) fn playback_settings(&self, wide: bool, cx: &mut Context<Self>) -> Div {
        let rewind = self.preference_choices(
            "resume-rewind",
            &self.prefs.playback.resume_rewind,
            ResumeRewind::CHOICES.into_iter().map(|rewind| {
                let label = match rewind.seconds() {
                    0 => "Off".into(),
                    seconds => format!("{seconds} seconds"),
                };
                (rewind, label)
            }),
            |s, value| s.playback.resume_rewind = value,
            cx,
        );
        let behaviour = group()
            .child(self.preference_toggle(
                "Play next episode",
                "Continue automatically when an episode ends.",
                self.prefs.playback.autoplay,
                |s| &mut s.playback.autoplay,
                cx,
            ))
            .child(self.preference_toggle(
                "Skip intros and credits",
                "Use the skip segments provided by Jellyfin.",
                self.prefs.playback.auto_skip,
                |s| &mut s.playback.auto_skip,
                cx,
            ))
            .child(setting_choices(
                "Resume rewind",
                "Replay the last few seconds when reopening a video.",
                rewind,
            ));
        let options = group()
            .child(self.category(
                SettingsPage::VideoQuality,
                VIDEO,
                "Hardware decoding, Jellyfin transcoding and scaling",
                cx,
            ))
            .child(self.category(
                SettingsPage::Streaming,
                "\u{e9d9}",
                "Remote bitrate limit and read-ahead buffer",
                cx,
            ))
            .child(self.category(
                SettingsPage::Tracks,
                "\u{e8d6}",
                "Audio output, passthrough and subtitle appearance",
                cx,
            ));
        settings_columns(
            wide,
            self.settings_section("Playback behaviour", behaviour, cx),
            self.settings_section("Playback options", options, cx),
        )
    }

    pub(super) fn video_quality_settings(&self, wide: bool, cx: &mut Context<Self>) -> Div {
        let codecs = group().child(self.category(
            SettingsPage::Codecs,
            VIDEO,
            "View supported decoding profiles by GPU",
            cx,
        ));
        let transcode = group()
            .child(self.preference_toggle(
                "Transcode above display resolution",
                "Ask Jellyfin to fit oversized video to this display. For downloads, use Stream from Jellyfin.",
                self.prefs.video.transcoding.above_display,
                |s| &mut s.video.transcoding.above_display,
                cx,
            ))
            .child(self.preference_toggle(
                "Transcode AV1",
                "Ask Jellyfin to convert AV1 even when hardware decoding is available.",
                self.prefs.video.transcoding.force_av1,
                |s| &mut s.video.transcoding.force_av1,
                cx,
            ))
            .child(self.preference_toggle(
                "Transcode HEVC",
                "Ask Jellyfin to convert HEVC even when hardware decoding is available.",
                self.prefs.video.transcoding.force_hevc,
                |s| &mut s.video.transcoding.force_hevc,
                cx,
            ))
            .child(setting_choices(
                "Transcode codec",
                "The SDR video format to request from Jellyfin.",
                self.preference_choices(
                    "jellyfin-transcode-codec",
                    &self.prefs.video.transcoding.codec,
                    [TranscodeCodec::H264, TranscodeCodec::H265].map(|codec| (codec, codec.label())),
                    |s, value| s.video.transcoding.codec = value,
                    cx,
                ),
            ));
        let scaling = self.scaling_settings(cx);
        let first = section_stack()
            .child(self.settings_section("Hardware decoding", codecs, cx))
            .child(self.settings_section("Jellyfin transcoding", transcode, cx));
        let second = section_stack().child(self.settings_section("mpv scaling", scaling, cx));
        #[cfg(windows)]
        let second = {
            let display = self.video_output_settings(cx);
            second.child(self.settings_section("Display output", display, cx))
        };
        let custom = self.custom_mpv_settings(cx);
        section_stack()
            .child(settings_columns(wide, first, second))
            .child(self.settings_section("Custom mpv settings", custom, cx))
    }

    fn scaling_settings(&self, cx: &mut Context<Self>) -> Div {
        let selected = self.prefs.video.mpv.scaling;
        let settings = group().child(setting_choices(
            "Scaling quality",
            selected.description(),
            self.preference_choices(
                "scaling-quality",
                &selected,
                ScalingQuality::ALL.map(|preset| (preset, preset.label())),
                |s, value| s.video.mpv.scaling = value,
                cx,
            ),
        ));
        let overrides =
            control_choices().children(selected.overrides().iter().map(|(key, value)| {
                label(format!("{key}={value}"), 13., BODY)
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .bg(rgba(0xffffff0d))
            }));
        let display = self
            .hdr
            .as_ref()
            .filter(|display| display.bits_per_channel > 0)
            .map(|display| format!("{} · {}-bit output", display.name, display.bits_per_channel))
            .unwrap_or_else(|| "Display bit depth unavailable".into());
        settings.child(
            div().px(px(14.)).pb_3().flex().flex_col().gap_2()
                .when(!selected.overrides().is_empty(), |d| d.child(overrides))
                .child(title("Dither depth · Automatic", 14.))
                .when(crate::player::PLAYBACK_CAPS.display_controls, |d| {
                    d.child(control_choices().child(label(display, 14., BODY)).child(
                        self.settings_choice(cx, "refresh-scaling-display", "Refresh display", false)
                            .on_click(cx.listener(|s, _, w, cx| s.read_display(w, cx))),
                    ))
                })
                .child(label(
                    "Applies to the next mpv video. Shaders take priority. View the active dither depth in the Performance overlay.",
                    14.,
                    BODY,
                ).line_height(px(19.))),
        )
    }

    #[cfg(windows)]
    fn video_output_settings(&self, cx: &Context<Self>) -> Div {
        let monitors = cx
            .displays()
            .into_iter()
            .enumerate()
            .filter_map(|(i, display)| {
                Some((
                    Some(display.uuid().ok()?.to_string()),
                    format!(
                        "{} ({:.0} × {:.0})",
                        crate::player::display_label(display.id())
                            .unwrap_or_else(|| format!("Display {}", i + 1)),
                        display.bounds().size.width.as_f32(),
                        display.bounds().size.height.as_f32(),
                    ),
                ))
            });
        group()
            .child(self.preference_toggle(
                "Match fullscreen refresh rate",
                "Match the display refresh rate to the video.",
                self.prefs.video.match_refresh,
                |s| &mut s.video.match_refresh,
                cx,
            ))
            .child(self.preference_toggle(
                "Use Windows Dolby Vision output",
                "Use the Windows renderer for compatible profiles in HDR. Profile 7 FEL uses mpv.",
                self.prefs.video.windows_dolby,
                |s| &mut s.video.windows_dolby,
                cx,
            ))
            .child(self.preference_toggle(
                "Use Dolby Vision metadata for Profile 7 MEL",
                "Convert MEL to Profile 8.1 in the Windows renderer. Turn off to use the HDR10 base layer.",
                self.prefs.video.mel_to_81,
                |s| &mut s.video.mel_to_81,
                cx,
            ))
            .child(setting_choices(
                "Fullscreen display",
                "",
                self.preference_choices(
                    "fullscreen-display",
                    &self.prefs.video.fullscreen_display,
                    std::iter::once((None, "Current display".to_owned())).chain(monitors),
                    |s, value| s.video.fullscreen_display = value,
                    cx,
                ),
            ))
    }

    pub(super) fn streaming_settings(&self, wide: bool, cx: &mut Context<Self>) -> Div {
        let limits = std::iter::once(None).chain(
            [80_000_000, 40_000_000]
                .into_iter()
                .chain(crate::ui::playback::BITRATE_LIMITS)
                .map(std::num::NonZeroU32::new),
        );
        let bitrate = group().child(setting_choices(
            "Maximum remote bitrate",
            "Ask Jellyfin to transcode remote video that exceeds this limit.",
            self.preference_choices(
                "remote-streaming-bitrate",
                &self.prefs.network.remote_streaming_bitrate,
                limits.map(|limit| {
                    let name = limit.map_or_else(
                        || "Unlimited".into(),
                        |v| format!("{} Mbps", f64::from(v.get()) / 1_000_000.),
                    );
                    (limit, name)
                }),
                |s, value| s.network.remote_streaming_bitrate = value,
                cx,
            ),
        ));
        let buffer = group().child(setting_choices(
            "Buffer ahead",
            "Fill in the background while playing. Until end uses temporary storage and reads up to 180 seconds ahead on live streams.",
            self.preference_choices(
                "playback-buffer",
                &self.prefs.playback.buffer_seconds,
                crate::preferences::BUFFER_CHOICES.map(|seconds| {
                    (seconds, seconds.map_or_else(|| "Until end".into(), |n| format!("{n} seconds")))
                }),
                |s, value| s.playback.buffer_seconds = value,
                cx,
            ),
        ));
        settings_columns(
            wide,
            self.settings_section("Remote streaming", bitrate, cx),
            self.settings_section("Playback buffer", buffer, cx),
        )
    }

    pub(super) fn track_settings(&self, wide: bool, cx: &mut Context<Self>) -> Div {
        let audio = group()
            .when(crate::player::PLAYBACK_CAPS.audio_endpoints, |d| {
                d.child(self.audio_output_settings(cx))
            })
            .child(self.preference_toggle(
                "Audio passthrough",
                "Send supported audio formats directly to the receiver.",
                self.prefs.playback.passthrough,
                |s| &mut s.playback.passthrough,
                cx,
            ))
            .child(setting_choices(
                "mpv PCM output",
                "",
                self.preference_choices(
                    "output-layout",
                    &self.prefs.video.mpv.channels,
                    [
                        (Channels::System, "System layout"),
                        (Channels::Stereo, "Stereo"),
                        (Channels::Surround, "Up to 5.1"),
                    ],
                    |s, value| s.video.mpv.channels = value,
                    cx,
                ),
            ))
            .child(self.preference_toggle(
                "Normalize PCM volume",
                "Even out changes in loudness during PCM playback.",
                self.prefs.video.mpv.normalize,
                |s| &mut s.video.mpv.normalize,
                cx,
            ))
            .when(self.prefs.video.mpv.channels == Channels::Stereo, |d| {
                d.child(self.preference_toggle(
                    "Boost center in stereo mix",
                    "Raise the center channel when downmixing to stereo.",
                    self.prefs.video.mpv.center,
                    |s| &mut s.video.mpv.center,
                    cx,
                ))
            });
        let captions = group()
            .child(setting_choices(
                "Subtitle size",
                "",
                self.preference_choices(
                    "subtitle-size",
                    &self.prefs.playback.subtitle_size,
                    [24, 30, 36, 42, 48].map(|size| (size, size.to_string())),
                    |s, value| s.playback.subtitle_size = value,
                    cx,
                ),
            ))
            .child(setting_choices(
                "mpv subtitle style",
                "",
                self.preference_choices(
                    "caption-style",
                    &self.prefs.video.mpv.subtitle,
                    [
                        (SubtitleStyle::Authored, "Original"),
                        (SubtitleStyle::WhiteOutline, "White outline"),
                        (SubtitleStyle::YellowOutline, "Yellow outline"),
                    ],
                    |s, value| s.video.mpv.subtitle = value,
                    cx,
                ),
            ));
        settings_columns(
            wide,
            self.settings_section("Audio", audio, cx),
            self.settings_section("Subtitles", captions, cx),
        )
    }

    fn audio_output_settings(&self, cx: &Context<Self>) -> Div {
        let devices = std::iter::once((None, "System default".to_owned())).chain(
            self.audio_devices
                .iter()
                .map(|(id, name)| (Some(id.clone()), name.clone())),
        );
        let choices = self.preference_choices(
            "audio-endpoint",
            &self.prefs.playback.audio_endpoint,
            devices,
            |s, value| s.playback.audio_endpoint = value,
            cx,
        );
        setting_choices(
            "Output device",
            "Applies when playback starts.",
            choices.child(
                self.settings_choice(cx, "refresh-audio", "Refresh devices", false)
                    .on_click(cx.listener(|s, _, _, cx| {
                        match crate::player::audio_devices() {
                            Ok(devices) => s.audio_devices = devices,
                            Err(error) => s.message = error.to_string(),
                        }
                        cx.notify();
                    })),
            ),
        )
    }

    fn save_mpv_config(
        &mut self,
        config: crate::player::mpv_config::MpvConfig,
        cx: &mut Context<Self>,
    ) {
        let result = self
            .server
            .as_ref()
            .context("Sign in to save custom mpv settings.")
            .and_then(|server| {
                preferences::save(&server.profile_path()?.join("mpv-overrides.json"), &config)
            });
        match result {
            Ok(()) => {
                self.custom_mpv = config;
                self.message.clear();
            }
            Err(error) => self.message = format!("Could not save custom mpv settings. {error}"),
        }
        cx.notify();
    }

    fn custom_mpv_settings(&self, cx: &mut Context<Self>) -> Div {
        use super::settings::{group, toggle};
        let mut body = group().child(
            self.settings_row(
                cx,
                "custom-mpv-enabled",
                VIDEO,
                "Use custom mpv settings",
                "Apply saved overrides to the embedded player on the next mpv video.",
                toggle(self.custom_mpv.enabled),
            )
            .on_click(cx.listener(|this, _, _, cx| {
                let mut config = this.custom_mpv.clone();
                config.enabled = !config.enabled;
                this.save_mpv_config(config, cx);
            })),
        );
        if let Some(editor) = self
            .custom_mpv_editor
            .as_ref()
            .filter(|_| self.custom_mpv.enabled)
        {
            let editor = editor.clone();
            let buttons = control_choices().child(
                self.settings_choice(cx, "save-custom-mpv", "Save custom settings", false)
                    .on_click(cx.listener(|this, _, _, cx| {
                        let Some(editor) = &this.custom_mpv_editor else {
                            return;
                        };
                        let text = editor.read(cx).value().to_string();
                        match crate::player::mpv_config::MpvConfig::validate(&text) {
                            Ok(()) => {
                                let mut config = this.custom_mpv.clone();
                                config.text = text;
                                this.save_mpv_config(config, cx);
                            }
                            Err(error) => {
                                this.message = error.to_string();
                                cx.notify();
                            }
                        }
                    })),
            );
            let saved_warning =
                crate::player::mpv_config::MpvConfig::validate(&self.custom_mpv.text)
                    .err()
                    .map(|error| format!("{error} Update the saved settings below."));
            body = body.child(
                div()
                    .p_3()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(label(
                        "One name=value per line. RustyFin manages the video output.",
                        13.,
                        BODY,
                    ))
                    .children(saved_warning.map(|message| label(message, 14., BODY)))
                    .child(
                        gpui_component::input::Textarea::new(&editor)
                            .h(px(144.))
                            .w_full()
                            .aria_label("Custom mpv settings"),
                    )
                    .child(buttons),
            );
        }
        body
    }
}
