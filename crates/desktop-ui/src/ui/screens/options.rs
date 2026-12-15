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
    pub(super) fn edition_choices(&self, item: &Item, cx: &mut Context<Self>) -> Div {
        let sources = item.editions();
        let selected = item.detail_source(self.state.choice.source.as_deref());
        let mut versions = choices();
        for (i, source) in sources.iter().enumerate() {
            let id = source.id.clone();
            let active = selected.is_some_and(|s| s.id == id);
            versions = versions.child(choice(("version", i), source.name(), active).on_click(
                cx.listener(move |s, _, _, cx| {
                    s.choose(
                        MediaChoice {
                            source: Some(id.clone()),
                            ..Default::default()
                        },
                        cx,
                    );
                }),
            ));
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
            && self.prefs.video.windows_dolby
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
            .id("copy-options")
            .max_w(px(620.))
            .w_full()
            .min_w_0()
            .min_h_0()
            .max_h_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_3()
            .p_5()
            .rounded_xl()
            .border_1()
            .border_color(rgba(0xffffff26))
            .bg(rgba(0x10171efa))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        glyph_button("Back", BACK)
                            .on_click(cx.listener(|s, _, w, cx| s.back(w, cx))),
                    )
                    .child(self.eyebrow(item.name.clone()).min_w_0()),
            )
            .child(section_heading("Choose a copy", 25.))
            .children(self.version_display_label());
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
            let source = copy.detail_source(None);
            let mut parts = vec![host.clone()];
            if let Some(rate) = source.and_then(|s| s.estimated_bitrate()) {
                parts.push(crate::jellyfin::formats::bitrate_label(rate));
            }
            let badges = self
                .card_formats(copy)
                .and_then(|f| format_strip::strip(&f, true));
            let row = div()
                .id(("library-copy", i))
                .flex_none()
                .p_3()
                .rounded_lg()
                .cursor_pointer()
                .focusable()
                .tab_stop(true)
                .border_1()
                .border_color(rgba(0xffffff21))
                .bg(rgba(0xffffff08))
                .hover(|d| d.bg(rgba(0xffffff18)))
                .focus_visible(|d| d.border_color(rgb(FOCUS)))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(title(copy.name.clone(), 16.).flex_1().min_w_0().truncate())
                        .children(badges),
                )
                .child(metadata_label(parts.join(" · "), 13., BODY))
                .children(source.map(|src| label(self.version_route(src), 13., BODY)))
                .children(self.downloaded_badge(copy));
            panel = panel.child(
                named_button(
                    row,
                    format!("{} · {host} · {}", copy.name, copy.badges().join(" · ")),
                )
                .on_click(cx.listener(move |s, _, w, cx| match action {
                    CopyAction::Details => s.open_item(target.clone(), w, cx),
                    CopyAction::Play { position } => {
                        s.play_item_at(target.clone(), position, w, cx)
                    }
                })),
            );
        }
        div()
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .flex()
            .items_center()
            .justify_center()
            .gap_5()
            .p_5()
            .children(self.artwork.get(background(item)).map(|art| {
                img(art)
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(ObjectFit::Cover)
            }))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .bg(rgba(0x020407ba))
                    .backdrop_blur(px(8.)),
            )
            .children(self.artwork.get(item.art(ArtKind::LargePoster)).map(|p| {
                img(p)
                    .w(relative(0.27))
                    .max_w(px(248.))
                    .h(relative(0.70))
                    .object_fit(ObjectFit::Contain)
            }))
            .child(panel)
    }

    pub(super) fn settings_choice(
        &self,
        cx: &App,
        id: impl Into<ElementId>,
        text: impl Into<SharedString>,
        active: bool,
    ) -> Stateful<Div> {
        let text = text.into();
        self.named_settings_choice(cx, id, text.clone(), text, active)
    }

    pub(super) fn named_settings_choice(
        &self,
        cx: &App,
        id: impl Into<ElementId>,
        text: impl Into<SharedString>,
        name: impl Into<SharedString>,
        active: bool,
    ) -> Stateful<Div> {
        let name = name.into();
        let name: SharedString = if active {
            format!("{name}, selected").into()
        } else {
            name
        };
        let style = if active {
            self.settings_artwork_accent()
                .map_or(PillStyle::Selected, PillStyle::ArtworkSelected)
        } else {
            PillStyle::Neutral
        };
        self.settings_button(
            named_pill(id, text, None, style, name)
                .h(px(32.))
                .px_3()
                .max_w_full()
                .truncate()
                .active(|d| d.border_color(rgb(FOCUS))),
            cx,
        )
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
                BODY,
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
}
