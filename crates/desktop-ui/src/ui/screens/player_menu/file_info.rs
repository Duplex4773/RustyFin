use super::*;
use crate::jellyfin::file_info::{FileInfo, TrackInfo};

type Field = (&'static str, Option<String>);

fn dimensions(track: &TrackInfo<'_>) -> Option<String> {
    let (w, h) = track.dimensions?;
    Some(format!("{w} × {h}"))
}

fn number(value: f64, precision: usize) -> String {
    format!("{value:.precision$}")
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_owned()
}

fn frame_rate(track: &TrackInfo<'_>) -> Option<String> {
    track
        .frame_rate
        .map(|fps| format!("{} fps", number(fps, 3)))
}

fn bitrate(bits: u64) -> String {
    if bits >= 1_000_000 {
        format!("{:.1} Mbps", bits as f64 / 1_000_000.)
    } else {
        format!("{:.0} kbps", bits as f64 / 1000.)
    }
}

fn size(bytes: u64) -> String {
    const GIB: u64 = 1024 * 1024 * 1024;
    const MIB: u64 = 1024 * 1024;
    if bytes >= GIB {
        format!("{:.2} GiB", bytes as f64 / GIB as f64)
    } else if bytes >= MIB {
        format!("{:.2} MiB", bytes as f64 / MIB as f64)
    } else {
        format!("{:.1} KiB", bytes as f64 / 1024.)
    }
}

fn duration(seconds: u64) -> String {
    let minutes = seconds / 60;
    if minutes >= 60 {
        format!("{}h {}m {}s", minutes / 60, minutes % 60, seconds % 60)
    } else {
        format!("{minutes}m {}s", seconds % 60)
    }
}

fn codec_profile(track: &TrackInfo<'_>) -> Option<String> {
    let values = [track.codec.as_deref(), track.profile];
    let values: Vec<_> = values.into_iter().flatten().collect();
    (!values.is_empty()).then(|| values.join(" · "))
}

fn dynamic_range(track: &TrackInfo<'_>) -> Option<String> {
    track.dynamic_range.as_ref().map(|range| {
        if range == "DV" {
            "Dolby Vision".into()
        } else {
            range.clone()
        }
    })
}

fn channels(track: &TrackInfo<'_>) -> Option<String> {
    match (track.channel_layout, track.stream.channels) {
        (Some(layout), Some(n)) => Some(format!("{layout} ({n} ch)")),
        (Some(layout), None) => Some(layout.to_owned()),
        (None, n) => n.map(|n| format!("{n} ch")),
    }
}

fn yes_no(value: bool) -> String {
    if value { "Yes" } else { "No" }.into()
}

fn badge(value: String) -> Div {
    label(value, 12., TEXT)
        .font_weight(FontWeight::SEMIBOLD)
        .bg(rgba(0xffffff14))
        .rounded_full()
        .px_2()
        .py_1()
}

fn fields(values: impl IntoIterator<Item = Field>) -> Div {
    let values: Vec<_> = values
        .into_iter()
        .filter_map(|(key, value)| value.map(|value| (key, value)))
        .collect();
    div()
        .flex()
        .flex_col()
        .gap_3()
        .children(values.chunks(2).map(|row| {
            div()
                .flex()
                .w_full()
                .gap_4()
                .children(row.iter().map(|(key, value)| {
                    div()
                        .w(relative(0.5))
                        .flex_1()
                        .min_w_0()
                        .child(label(*key, 12., SECONDARY).font_weight(FontWeight::SEMIBOLD))
                        .child(label(value.clone(), 14., TEXT))
                }))
        }))
}

fn section(name: impl Into<SharedString>, glyph: &'static str) -> Div {
    div()
        .m_1()
        .px_3()
        .py_3()
        .rounded(px(11.))
        .border_1()
        .border_color(rgba(0xffffff13))
        .bg(rgba(0xffffff07))
        .flex()
        .flex_col()
        .gap_3()
        .child(
            div()
                .flex()
                .gap_2()
                .items_center()
                .child(icon(glyph, 16.).text_color(rgb(SECONDARY)))
                .child(section_heading(name, 15.)),
        )
}

fn track(name: String, glyph: &'static str, track: TrackInfo<'_>) -> Div {
    let stream = track.stream;
    let mut values = vec![
        ("Codec", track.codec.clone()),
        ("Profile", track.profile.map(str::to_owned)),
        ("Language", track.language.map(str::to_owned)),
        ("Bitrate", track.bitrate_bps.map(bitrate)),
    ];
    match stream.kind.as_str() {
        "Video" => values.extend([
            ("Resolution", dimensions(&track)),
            ("Aspect ratio", track.aspect_ratio.map(str::to_owned)),
            ("Frame rate", frame_rate(&track)),
            ("Dynamic range", dynamic_range(&track)),
            ("Bit depth", stream.bit_depth.map(|n| format!("{n} bit"))),
            ("Pixel format", track.pixel_format.map(str::to_owned)),
            ("Color space", track.color_space.map(str::to_owned)),
            ("Color primaries", track.color_primaries.map(str::to_owned)),
            ("Color transfer", track.color_transfer.map(str::to_owned)),
            (
                "Scan type",
                stream
                    .is_interlaced
                    .map(|i| if i { "Interlaced" } else { "Progressive" }.into()),
            ),
            ("Anamorphic", stream.is_anamorphic.map(yes_no)),
            ("Level", track.level.map(|n| number(n, 2))),
        ]),
        "Audio" => values.extend([
            ("Channels", channels(&track)),
            (
                "Sample rate",
                track
                    .sample_rate_hz
                    .map(|n| format!("{} kHz", number(f64::from(n) / 1000., 3))),
            ),
            ("Spatial audio", track.spatial_audio),
        ]),
        "Subtitle" => values.extend([
            ("Text based", stream.is_text_subtitle_stream.map(yes_no)),
            (
                "Can be served separately",
                stream.supports_external_stream.map(yes_no),
            ),
        ]),
        _ => (),
    }
    values.extend([
        ("Track title", track.title.map(str::to_owned)),
        ("Stream index", track.index.map(|n| n.to_string())),
        ("Time base", track.time_base.map(str::to_owned)),
    ]);
    let flags = [
        stream.is_default.then_some("Default"),
        stream.is_forced.then_some("Forced"),
        stream.is_external.then_some("External"),
        stream.is_hearing_impaired.then_some("Hearing impaired"),
    ];
    section(name, glyph)
        .when_some(track.display_title.map(str::to_owned), |d, name| {
            d.child(label(name, 13., SECONDARY))
        })
        .when(flags.iter().any(Option::is_some), |d| {
            d.child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .children(flags.into_iter().flatten().map(|flag| badge(flag.into()))),
            )
        })
        .child(fields(values))
}

impl Library {
    pub(in crate::ui) fn scroll_file_info(&mut self, key: &str, cx: &mut Context<Self>) {
        let scroll = &self.menu_focus.scroll;
        let before = scroll.offset();
        let limit = scroll.max_offset().y;
        let page = (scroll.bounds().size.height - px(36.)).max(px(0.));
        let y = match key {
            "up" => before.y + px(48.),
            "down" => before.y - px(48.),
            "pageup" => before.y + page,
            "pagedown" => before.y - page,
            "home" => px(0.),
            "end" => -limit,
            _ => return,
        };
        self.state.wheel_motion = None;
        scroll.set_offset(point(before.x, y.clamp(-limit, px(0.))));
        cx.notify();
    }

    pub(super) fn file_info_rows(&self, p: &Player, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let source = &p.opening_request.source;
        let info = FileInfo::new(
            source,
            self.playing.as_ref().and_then(|i| i.run_time_ticks),
            Some(p.status.duration),
            self.controls.choice.audio,
        );
        let video = info.video.as_ref();
        let audio = info.audio.as_ref();
        let runtime = info.duration_seconds.map(duration);
        let format = info.container.map(str::to_uppercase);
        let file_size = info.size_bytes.map(size);
        let badges = [
            format.clone(),
            video.and_then(dimensions),
            video.and_then(dynamic_range),
            video.and_then(|t| t.codec.clone()),
            audio.and_then(|t| t.codec.clone()),
            audio.and_then(|t| t.spatial_audio.clone()),
            file_size.clone(),
            runtime.clone(),
        ];
        let heading = self.playing.as_ref().map(|i| {
            i.series_name
                .as_ref()
                .map_or_else(|| i.name.clone(), |series| format!("{series} · {}", i.name))
        });
        let mut overview = section("Overview", "\u{e946}").child(fields([
            ("Container", format.clone()),
            ("Duration", runtime.clone()),
            ("Total size", file_size.clone()),
            ("Overall bitrate", info.bitrate_bps.map(bitrate)),
            ("Resolution", video.and_then(dimensions)),
            (
                "Aspect ratio",
                video.and_then(|t| t.aspect_ratio.map(str::to_owned)),
            ),
            ("Video", video.and_then(codec_profile)),
            ("Frame rate", video.and_then(frame_rate)),
            ("Audio", audio.and_then(codec_profile)),
            ("Channels", audio.and_then(channels)),
            ("Playback engine", Some(p.label.clone())),
            ("Current audio output", p.audio_output()),
        ]));
        if let Some(notice) = p.route_notice {
            overview = overview.child(label(notice, 13., BODY));
        }
        // A remote media URL can contain an access token. Only offer a filesystem path.
        let path = source.path.as_deref().filter(|path| {
            let bytes = path.as_bytes();
            !path.contains("://") && (path.starts_with(['/', '\\']) || matches!(bytes, [drive, b':', b'/' | b'\\', ..] if drive.is_ascii_alphabetic()))
        });
        let name = path
            .and_then(|path| path.rsplit(['/', '\\']).next())
            .map(str::to_owned);
        let mut file = section("File", "\u{e8a5}");
        if let Some(path) = path {
            let text = path.to_owned();
            file = file.child(
                div()
                    .flex()
                    .items_start()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(label("Path", 12., SECONDARY).font_weight(FontWeight::SEMIBOLD))
                            .child(label(text.clone(), 13., TEXT)),
                    )
                    .child(
                        glyph_button("Copy file path", "\u{e8c8}").on_click(cx.listener(
                            move |_, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                            },
                        )),
                    ),
            );
        }
        file = file.child(fields([
            ("File name", name),
            (
                "Source name",
                info.source_name
                    .filter(|_| path.is_none())
                    .map(str::to_owned),
            ),
            ("Size", file_size),
            ("Container", format),
            ("Duration", runtime),
            (
                "File ID",
                (!source.id.is_empty()).then(|| source.id.clone()),
            ),
        ]));
        let mut rows = vec![
            div()
                .px_3()
                .py_2()
                .flex()
                .flex_col()
                .gap_2()
                .when_some(heading, |d, name| d.child(title(name, 18.)))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_1()
                        .children(badges.into_iter().flatten().map(badge)),
                )
                .into_any_element(),
            overview.into_any_element(),
            file.into_any_element(),
        ];
        for (kind, name, glyph) in [
            ("Video", "Video", VIDEO),
            ("Audio", "Audio", "\u{e8d6}"),
            ("Subtitle", "Subtitles", "\u{e7f0}"),
        ] {
            let tracks = info.tracks(kind);
            let numbered = kind == "Subtitle" || tracks.clone().nth(1).is_some();
            for (i, stream) in tracks.enumerate() {
                let name = if numbered {
                    format!("{name} {}", i + 1)
                } else {
                    name.into()
                };
                rows.push(track(name, glyph, stream).into_any_element());
            }
        }
        rows
    }
}
