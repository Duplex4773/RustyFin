use super::*;
use crate::jellyfin::{MediaChoice, SelectableTrack, SubtitleChoice};

fn choices() -> Div {
    div().flex().items_center().flex_wrap().gap_2()
}
fn section(text: &str) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .py_2()
        .child(section_heading(text.to_owned(), 17.))
}
fn choice(id: impl Into<ElementId>, text: impl Into<SharedString>, active: bool) -> Stateful<Div> {
    pill(id, text, None, active).h(px(30.)).px_3()
}

impl Library {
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
            let buttons = choices().child(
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
                        MUTED,
                    ))
                    .children(saved_warning.map(|message| label(message, 13., MUTED)))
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

    pub(super) fn edition_choices(&self, item: &Item, cx: &mut Context<Self>) -> Div {
        let sources = item.editions();
        let selected = item.detail_source(self.state.choice.source.as_deref());
        let mut versions = choices();
        for (i, source) in sources.iter().enumerate() {
            let id = source.id.clone();
            let active = selected.is_some_and(|s| s.id == id);
            versions = versions.child(
                choice(("version", i), source.name(), active)
                    .when(
                        self.state.detail_panel == Some(DetailPanel::Editions)
                            && (active || (selected.is_none() && i == 0)),
                        |b| b.track_focus(&self.detail_current_focus),
                    )
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.choose(
                            MediaChoice {
                                source: Some(id.clone()),
                                ..Default::default()
                            },
                            cx,
                        );
                        if s.state.detail_panel == Some(DetailPanel::Editions)
                            && s.state.choice.source.as_ref() == Some(&id)
                        {
                            s.state.detail_panel = None;
                            s.edition_focus.focus(w, cx);
                        }
                    })),
            );
        }
        versions
    }

    pub(super) fn file_info(&self, item: &Item, cx: &mut Context<Self>) -> Div {
        let mut view = div().px_5().pb_3();
        let sources = item.editions();
        let selected = &self.state.choice;
        if sources.is_empty() {
            return view.child(label("Jellyfin supplied no file details.", 14., MUTED));
        }
        view = view.child(section("Version").child(self.edition_choices(item, cx)));
        let Some(source) = item.detail_source(selected.source.as_deref()) else {
            return view.child(label("Choose an available edition.", 14., MUTED));
        };
        let mut audio = choices().child(
            choice("server-audio", "Server default", selected.audio.is_none()).on_click(
                cx.listener(|s, _, _, cx| {
                    s.choose(
                        MediaChoice {
                            audio: None,
                            ..s.state.choice.clone()
                        },
                        cx,
                    );
                }),
            ),
        );
        let mut subtitles = choices();
        for (i, selection, name) in [
            (0, SubtitleChoice::Default, "Server default"),
            (1, SubtitleChoice::Off, "Off"),
        ] {
            let index = selection.saved_index();
            subtitles = subtitles.child(
                choice(
                    ("sub-default", i as usize),
                    name,
                    selected.subtitle == index,
                )
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.choose(
                        MediaChoice {
                            subtitle: index,
                            ..s.state.choice.clone()
                        },
                        cx,
                    );
                })),
            );
        }
        let mut streams = section("File info");
        let info = [
            source.container.as_ref().map(|s| s.to_uppercase()),
            source
                .size
                .map(|n| format!("{:.2} GiB", n as f64 / 1_073_741_824.)),
            source
                .bitrate
                .map(|n| format!("{:.1} Mb/s", n as f64 / 1_000_000.)),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");
        streams = streams.child(label(info, 14., TEXT));
        if let Some(path) = &source.path
            && !path.contains("://")
        {
            streams = streams.child(label(path.clone(), 13., MUTED));
        }
        let native = crate::player::PLAYBACK_CAPS.native_dolby
            && self.prefs.windows_dolby
            && crate::jellyfin::native_dolby(source);
        for (i, track) in source.media_streams.iter().flatten().enumerate() {
            let text = track.label();
            streams = streams.child(label(format!("{}   {}", track.kind, text), 13., MUTED));
            if let Some(SelectableTrack::Audio(index)) = track.selection() {
                audio = audio.child(
                    choice(("audio-track", i), text, selected.audio == Some(index)).on_click(
                        cx.listener(move |s, _, _, cx| {
                            s.choose(
                                MediaChoice {
                                    audio: Some(index),
                                    ..s.state.choice.clone()
                                },
                                cx,
                            );
                        }),
                    ),
                );
            } else if let Some(SelectableTrack::Subtitle(index)) = track.selection() {
                let text = if native && track.bitmap_subtitle() && !track.is_external {
                    format!("{text} · Use mpv HDR instead of native Dolby Vision")
                } else {
                    text
                };
                if let Some(reason) = crate::jellyfin::subtitle_limitation(track, false) {
                    subtitles =
                        subtitles.child(label(format!("{text} · {reason}"), 13., MUTED).px_2());
                    continue;
                }
                subtitles = subtitles.child(
                    choice(
                        ("subtitle-track", i),
                        text,
                        selected.subtitle == Some(index),
                    )
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.choose(
                            MediaChoice {
                                subtitle: Some(index),
                                ..s.state.choice.clone()
                            },
                            cx,
                        );
                    })),
                );
            }
        }
        view = view
            .child(section("Audio").child(audio))
            .child(
                section("Subtitles")
                    .child(subtitles)
                    .child(self.subtitle_lookup(item, cx)),
            )
            .child(streams);
        if let Some(chapters) = &item.chapters
            && !chapters.is_empty()
        {
            let mut group = choices();
            for (i, c) in chapters.iter().enumerate() {
                let at = c.start_position_ticks as f64 / 10_000_000.;
                let item = item.clone();
                let text = format!(
                    "{}  ·  {}",
                    clock(at),
                    c.name
                        .clone()
                        .unwrap_or_else(|| format!("Chapter {}", i + 1))
                );
                group = group.child(choice(("start-chapter", i), text, false).on_click(
                    cx.listener(move |s, _, w, cx| s.play_item_at(item.clone(), Some(at), w, cx)),
                ));
            }
            view = view.child(section("Chapters").child(group));
        }
        view
    }
    pub(super) fn credits_extras(&self, item: &Item, w: &Window, cx: &mut Context<Self>) -> Div {
        if matches!(item.kind.as_str(), "Series" | "Movie") {
            return self.credit_cards(item, w, cx);
        }
        let mut view = div().px_5();
        let notice = self.extras_notice(cx);
        if self.state.extra_items().next().is_some() || notice.is_some() {
            let mut group = choices();
            for (i, extra) in self.state.extra_items().enumerate() {
                let extra = extra.clone();
                group =
                    group.child(choice(("extra", i), extra.name.clone(), false).on_click(
                        cx.listener(move |s, _, w, cx| s.open_item(extra.clone(), w, cx)),
                    ));
            }
            view = view.child(section("Trailers and extras").children(notice).child(group));
        }
        if let Some(people) = &item.people
            && !people.is_empty()
        {
            let mut group = choices();
            for (i, person) in people.iter().enumerate() {
                let id = person.id.clone();
                let role = person
                    .role
                    .as_deref()
                    .filter(|r| !r.is_empty())
                    .or(person.kind.as_deref())
                    .unwrap_or("");
                let text = if role.is_empty() {
                    person.name.clone()
                } else {
                    format!("{} · {role}", person.name)
                };
                group = group.child(choice(("person", i), text, false).on_click(cx.listener(
                    move |s, _, w, cx| {
                        s.open_person(&id, w, cx);
                    },
                )));
            }
            view = view.child(section("Cast and crew").child(group));
        }
        view
    }

    pub(super) fn copy_picker(
        &self,
        item: &Item,
        action: CopyAction,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut panel = div()
            .flex_1()
            .p_5()
            .child(title(item.name.clone(), 26.))
            .child(label("Choose a copy", 16., MUTED))
            .child(glyph_button("Back", BACK).on_click(cx.listener(|s, _, w, cx| s.back(w, cx))));
        for (i, copy) in std::iter::once(item).chain(&item.copies).enumerate() {
            let mut target = copy.clone();
            target.copies.clear();
            let account = self
                .accounts
                .iter()
                .find(|a| Some(a.key()) == copy.origin)
                .map(|a| a.server.as_str())
                .or_else(|| self.server.as_ref()?.identity().map(|a| a.server.as_str()));
            let host = account
                .and_then(|address| url::Url::parse(address).ok())
                .and_then(|u| u.host_str().map(str::to_owned))
                .unwrap_or_default();
            panel = panel.child(
                div().py_2().child(
                    choice(
                        ("library-copy", i),
                        format!("{host} · {} · {}", copy.name, copy.badges().join(" · ")),
                        false,
                    )
                    .on_click(cx.listener(move |s, _, w, cx| match action {
                        CopyAction::Details => s.open_item(target.clone(), w, cx),
                        CopyAction::Play { position } => {
                            s.play_item_at(target.clone(), position, w, cx)
                        }
                    })),
                ),
            );
        }
        panel
    }
    pub(super) fn settings_choice(
        &self,
        cx: &App,
        id: impl Into<ElementId>,
        text: impl Into<SharedString>,
        active: bool,
    ) -> Stateful<Div> {
        self.settings_button(choice(id, text, active), cx)
    }
    #[cfg(target_os = "linux")]
    pub(super) fn display_settings(&self, _: &mut Context<Self>) -> Div {
        div().child(label(
            "The Linux desktop manages the display. Embedded playback currently uses SDR.",
            14.,
            BODY,
        ))
    }

    #[cfg(windows)]
    pub(super) fn display_settings(&self, cx: &mut Context<Self>) -> Div {
        let mut settings = div().flex().flex_col().gap_2();
        let mut buttons = choices();
        if let Some(hdr) = &self.hdr {
            settings = settings.child(title(hdr.name.clone(), 16.)).child(label(
                hdr.description.clone(),
                14.,
                MUTED,
            ));
            if hdr.supported {
                buttons = buttons.child(
                    self.settings_choice(
                        cx,
                        "system-hdr",
                        if hdr.enabled {
                            "Turn Windows HDR off"
                        } else {
                            "Turn Windows HDR on"
                        },
                        false,
                    )
                    .on_click(cx.listener(|s, _, w, cx| s.change_hdr(w, cx))),
                );
            }
        }
        settings.child(
            buttons
                .child(
                    self.settings_choice(cx, "check-display", "Refresh display status", false)
                        .on_click(cx.listener(|s, _, w, cx| s.read_display(w, cx))),
                )
                .child(
                    self.settings_choice(cx, "windows-display", "Windows display settings", false)
                        .on_click(|_, _, cx| cx.open_url("ms-settings:display")),
                ),
        )
    }
    fn scaling_settings(&self, cx: &mut Context<Self>) -> Div {
        use crate::preferences::ScalingQuality;
        let selected = self.prefs.mpv.scaling;
        let presets = choices().children(ScalingQuality::ALL.into_iter().enumerate().map(
            |(i, preset)| {
                let active = preset == selected;
                let name = if active {
                    format!("{}, selected", preset.label())
                } else {
                    preset.label().into()
                };
                self.settings_button(
                    named_pill(("scaling-quality", i), preset.label(), None, active, name),
                    cx,
                )
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.prefs.mpv.scaling = preset;
                    s.save_preferences(cx);
                }))
            },
        ));
        let overrides = choices().children(selected.overrides().iter().map(|(key, value)| {
            label(format!("{key}={value}"), 13., BODY)
                .px_2()
                .py_1()
                .rounded_md()
                .bg(rgba(0xffffff0d))
        }));
        let display = self
            .hdr
            .as_ref()
            .filter(|h| h.bits_per_channel > 0)
            .map(|h| {
                format!(
                    "{} · {}-bit output reported by Windows",
                    h.name, h.bits_per_channel
                )
            })
            .unwrap_or_else(|| "Display bit depth unavailable".into());
        super::settings::group().p_4().gap_2()
            .child(presets)
            .child(label(selected.description(), 14., BODY))
            .when(!selected.overrides().is_empty(), |d| d.child(overrides))
            .child(title("Dither depth · Automatic", 14.).mt_1())
            .when(crate::player::PLAYBACK_CAPS.display_controls, |d| d.child(choices().child(label(display, 13., MUTED)).child(
                self.settings_choice(cx, "refresh-scaling-display", "Refresh display", false)
                    .on_click(cx.listener(|s, _, w, cx| s.read_display(w, cx)))
            )))
            .child(label("Applies to the next mpv video. A selected shader takes priority until you switch it off. View the active dither depth in the Performance overlay.", 13., MUTED))
    }

    pub(super) fn playback_settings(&self, cx: &mut Context<Self>) -> Div {
        use super::settings::{group, rows, toggle};
        use crate::jellyfin::TranscodeCodec;
        use crate::preferences::Preferences;
        let setting = |glyph, name, description, on, flag: fn(&mut Preferences) -> &mut bool| {
            self.settings_row(cx, name, glyph, name, description, toggle(on))
                .on_click(cx.listener(move |s, _, _, cx| {
                    let value = flag(&mut s.prefs);
                    *value = !*value;
                    s.save_preferences(cx);
                }))
        };
        let playback = rows([
            setting(
                PLAY,
                "Play next episode",
                "Continue automatically when an episode ends",
                self.prefs.autoplay,
                |p| &mut p.autoplay,
            ),
            setting(
                NEXT,
                "Skip intros and credits",
                "Use the skip segments provided by Jellyfin",
                self.prefs.auto_skip,
                |p| &mut p.auto_skip,
            ),
        ])
        .child(
            div()
                .px(px(13.))
                .py_3()
                .flex()
                .flex_col()
                .gap_2()
                .child(section_heading("Resume rewind", 15.))
                .child(label(
                    "Replay the last few seconds when reopening a video",
                    13.,
                    MUTED,
                ))
                .child(
                    choices().children(
                        rustyfin_core::session::ResumeRewind::CHOICES
                            .into_iter()
                            .enumerate()
                            .map(|(index, rewind)| {
                                let name = match rewind.seconds() {
                                    0 => "Off".into(),
                                    seconds => format!("{seconds} seconds"),
                                };
                                self.settings_choice(
                                    cx,
                                    ("resume-rewind", index),
                                    name,
                                    self.prefs.resume_rewind == rewind,
                                )
                                .on_click(cx.listener(
                                    move |s, _, _, cx| {
                                        s.prefs.resume_rewind = rewind;
                                        s.save_preferences(cx);
                                    },
                                ))
                            }),
                    ),
                ),
        );
        let video_codecs = rows([
            setting(
                VIDEO,
                "Transcode above display resolution",
                "Ask Jellyfin to fit oversized video to this display. For downloads, use Stream from Jellyfin.",
                self.prefs.transcode_above_display,
                |p| &mut p.transcode_above_display,
            ),
            setting(
                VIDEO,
                "Transcode AV1",
                "Ask Jellyfin to convert AV1 even when hardware playback is available.",
                self.prefs.transcode_av1,
                |p| &mut p.transcode_av1,
            ),
            setting(
                VIDEO,
                "Transcode HEVC",
                "Ask Jellyfin to convert HEVC even when hardware playback is available.",
                self.prefs.transcode_hevc,
                |p| &mut p.transcode_hevc,
            ),
        ])
        .child(
            div().flex().flex_col().gap_2().px(px(13.)).py_3()
                .child(section_heading("Jellyfin transcode codec", 15.))
                .child(label("Choose the SDR video format RustyFin requests when Jellyfin needs to transcode.", 13., MUTED))
                .child(choices().children([TranscodeCodec::H264, TranscodeCodec::H265].into_iter().enumerate().map(|(index, codec)| {
                    self.settings_choice(cx, ("jellyfin-transcode-codec", index), codec.label(), self.prefs.transcode_codec == codec)
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.prefs.transcode_codec = codec;
                            s.save_preferences(cx);
                        }))
                }))),
        );
        #[cfg(windows)]
        let video_output = rows([
            setting(
                "\u{e7f4}",
                "Match fullscreen refresh rate",
                "Match the display refresh rate to the video",
                self.prefs.match_refresh,
                |p| &mut p.match_refresh,
            ),
            setting(
                VIDEO,
                "Use Windows Dolby Vision output",
                "Use the Windows renderer for compatible profiles in HDR. Profile 7 FEL uses mpv.",
                self.prefs.windows_dolby,
                |p| &mut p.windows_dolby,
            ),
            setting(
                VIDEO,
                "Use Dolby Vision metadata for Profile 7 MEL",
                "The Windows renderer converts MEL to Profile 8.1. Turn off to use the HDR10 base layer.",
                self.prefs.mel_to_81,
                |p| &mut p.mel_to_81,
            ),
        ]);
        let passthrough = setting(
            "\u{e8d6}",
            "Audio passthrough",
            "Send supported audio formats directly to the receiver",
            self.prefs.passthrough,
            |p| &mut p.passthrough,
        );
        let remote_streaming = group().child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .px(px(13.))
                .py_3()
                .child(section_heading("Maximum remote bitrate", 15.))
                .child(label(
                    "Ask Jellyfin to lower the video bitrate when a remote stream exceeds this limit.",
                    13.,
                    MUTED,
                ))
                .child(choices().children(
                    std::iter::once(None)
                        .chain(
                            [80_000_000, 40_000_000]
                                .into_iter()
                                .chain(crate::ui::playback::BITRATE_LIMITS)
                                .map(std::num::NonZeroU32::new),
                        )
                        .map(|limit| {
                            let value = limit.map_or(0, |v| v.get());
                            let name = limit.map_or_else(
                                || "Unlimited".into(),
                                |v| format!("{} Mbps", f64::from(v.get()) / 1_000_000.),
                            );
                            self.settings_choice(
                                cx,
                                ("remote-streaming-bitrate", value as usize),
                                name,
                                self.prefs.remote_streaming_bitrate == limit,
                            )
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.prefs.remote_streaming_bitrate = limit;
                                s.save_preferences(cx);
                            }))
                        }),
                )),
        );
        let mut sizes = choices().child(label("Subtitle size", 15., TEXT));
        for (i, n) in [24, 30, 36, 42, 48].into_iter().enumerate() {
            sizes = sizes.child(
                self.settings_choice(
                    cx,
                    ("subtitle-size", i),
                    format!("{n}"),
                    self.prefs.subtitle_size == n,
                )
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.prefs.subtitle_size = n;
                    s.save_preferences(cx);
                })),
            );
        }
        use crate::preferences::{Channels, SubtitleStyle};
        let mut channels = choices().child(label("mpv PCM output", 15., TEXT));
        for (i, (value, name)) in [
            (Channels::System, "System layout"),
            (Channels::Stereo, "Stereo"),
            (Channels::Surround, "Up to 5.1"),
        ]
        .into_iter()
        .enumerate()
        {
            channels = channels.child(
                self.settings_choice(
                    cx,
                    ("output-layout", i),
                    name,
                    self.prefs.mpv.channels == value,
                )
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.prefs.mpv.channels = value;
                    s.save_preferences(cx);
                })),
            );
        }
        let mut audio = div().flex().flex_col().gap(px(2.)).child(
            self.settings_row(
                cx,
                "normalize-pcm",
                "\u{e995}",
                "Normalize PCM volume",
                "Even out changes in loudness during PCM playback",
                toggle(self.prefs.mpv.normalize),
            )
            .on_click(cx.listener(|s, _, _, cx| {
                s.prefs.mpv.normalize = !s.prefs.mpv.normalize;
                s.save_preferences(cx);
            })),
        );
        if self.prefs.mpv.channels == Channels::Stereo {
            audio = audio.child(
                self.settings_row(
                    cx,
                    "boost-center",
                    "\u{e767}",
                    "Boost center in stereo mix",
                    "Raise the center channel when downmixing to stereo",
                    toggle(self.prefs.mpv.center),
                )
                .on_click(cx.listener(|s, _, _, cx| {
                    s.prefs.mpv.center = !s.prefs.mpv.center;
                    s.save_preferences(cx);
                })),
            );
        }
        let mut style = choices().child(label("mpv subtitle style", 15., TEXT));
        for (i, (value, name)) in [
            (SubtitleStyle::Authored, "Original"),
            (SubtitleStyle::WhiteOutline, "White outline"),
            (SubtitleStyle::YellowOutline, "Yellow outline"),
        ]
        .into_iter()
        .enumerate()
        {
            style = style.child(
                self.settings_choice(
                    cx,
                    ("caption-style", i),
                    name,
                    self.prefs.mpv.subtitle == value,
                )
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.prefs.mpv.subtitle = value;
                    s.save_preferences(cx);
                })),
            );
        }
        let options = |choices: Div| choices.min_h(px(54.)).px(px(13.)).py_3();
        let buffer = choices().children(
            crate::preferences::BUFFER_CHOICES
                .into_iter()
                .enumerate()
                .map(|(i, seconds)| {
                    let active = seconds == self.prefs.playback_buffer_seconds;
                    let label = seconds.map_or_else(|| "Until end".into(), |n| format!("{n} s"));
                    let description =
                        seconds.map_or_else(|| label.clone(), |n| format!("{n} seconds"));
                    let name = format!("{description}{}", if active { ", selected" } else { "" });
                    self.settings_button(
                        named_pill(("playback-buffer", i), label, None, active, name),
                        cx,
                    )
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.prefs.playback_buffer_seconds = seconds;
                        s.save_preferences(cx);
                    }))
                }),
        );
        use super::settings::section_stack;
        let mut outputs = choices();
        for (i, (id, name)) in std::iter::once((None, "System default".to_owned()))
            .chain(
                self.audio_devices
                    .iter()
                    .map(|(id, n)| (Some(id.clone()), n.clone())),
            )
            .enumerate()
        {
            outputs = outputs.child(
                self.settings_choice(
                    cx,
                    ("audio-endpoint", i),
                    name,
                    self.prefs.audio_endpoint == id,
                )
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.prefs.audio_endpoint = id.clone();
                    s.save_preferences(cx);
                })),
            );
        }
        outputs = outputs.child(
            self.settings_choice(cx, "refresh-audio", "Refresh devices", false)
                .on_click(cx.listener(|s, _, _, cx| {
                    match crate::player::audio_devices() {
                        Ok(devices) => s.audio_devices = devices,
                        Err(e) => s.message = e.to_string(),
                    };
                    cx.notify();
                })),
        );
        #[cfg(windows)]
        let video_output = {
            let mut screens = choices().child(label("Fullscreen display", 15., TEXT));
            let monitors = cx.displays().into_iter().enumerate().filter_map(|(i, d)| {
                Some((
                    Some(d.uuid().ok()?.to_string()),
                    format!(
                        "{} ({:.0} × {:.0})",
                        crate::player::display_label(d.id())
                            .unwrap_or_else(|| format!("Display {}", i + 1)),
                        d.bounds().size.width.as_f32(),
                        d.bounds().size.height.as_f32()
                    ),
                ))
            });
            for (i, (id, name)) in std::iter::once((None, "Current display".to_owned()))
                .chain(monitors)
                .enumerate()
            {
                screens = screens.child(
                    self.settings_choice(
                        cx,
                        ("fullscreen-display", i),
                        name,
                        self.prefs.fullscreen_display == id,
                    )
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.prefs.fullscreen_display = id.clone();
                        s.save_preferences(cx);
                    })),
                );
            }
            group().child(video_output).child(options(screens))
        };
        let video_codecs = video_codecs.child(self.category(
            SettingsPage::Codecs,
            VIDEO,
            "View hardware decoding support by GPU",
            cx,
        ));
        let scaling = self.scaling_settings(cx);
        let custom_mpv = self.custom_mpv_settings(cx);
        let mut section_card = |name, body| self.settings_section(name, body, cx);
        section_stack()
            .child(section_card("Playback", playback))
            .child(section_card("Video codecs", video_codecs))
            .child(section_card(
                "mpv scaling quality",
                scaling,
            ))
            .child(section_card("Remote streaming", remote_streaming))
            .child(section_card("Custom mpv settings", custom_mpv))
            .map(|stack| {
                #[cfg(windows)]
                let stack = stack.child(section_card("Video output", video_output));
                stack
            })
            .child(section_card(
                "Playback buffer",
                group().p_4().gap_2().child(buffer).child(label(
                    "Playback buffers ahead while you watch. Until end uses temporary storage and defaults to 180 seconds for live streams. Applies to the next video.",
                    14.,
                    MUTED,
                )),
            ))
            .child(section_card(
                "Subtitles",
                group().child(options(sizes)).child(options(style)),
            ))
            .child(section_card(
                "Audio output",
                group()
                    .when(crate::player::PLAYBACK_CAPS.audio_endpoints, |d| d.child(options(outputs)).child(label("Applies when playback starts.",13.,MUTED).px_3()))
                    .child(passthrough)
                    .child(options(channels))
                    .child(audio),
            ))
    }
}
