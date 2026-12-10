use super::*;
use crate::jellyfin::{Stream, formats::resolution_label};
use rustyfin_mpv::{Transfer, VideoFormat};

#[derive(Clone, Copy, PartialEq)]
enum Delivery {
    Direct,
    Transcode,
    Local,
}

impl Delivery {
    fn for_session(server_transcode: bool, local: bool) -> Self {
        if server_transcode {
            Self::Transcode
        } else if local {
            Self::Local
        } else {
            Self::Direct
        }
    }

    fn presentation(self) -> (&'static str, &'static str, u32) {
        match self {
            Self::Direct => ("Direct Play", "playback/direct", 0xccdfd8),
            Self::Local => ("Local file", "playback/local", 0xd3d5dc),
            Self::Transcode => ("Jellyfin transcode", "playback/transcode", 0xffce92),
        }
    }
}

fn resolution(video: VideoFormat, track: Option<&Stream>, delivery: Delivery) -> Option<String> {
    // The negotiated HLS request retains the original edition's metadata and a maximum size.
    // Neither describes the actual encoded dimensions of the rendition.
    let track = track.filter(|_| delivery != Delivery::Transcode);
    let interlaced = track.is_some_and(|t| t.is_interlaced == Some(true));
    if video.width > 0 && video.height > 0 {
        resolution_label(video.width, video.height, interlaced)
    } else {
        let track = track?;
        resolution_label(
            track.width.unwrap_or(0),
            track.height.unwrap_or(0),
            interlaced,
        )
    }
}

fn dynamic_range(
    route: &Route,
    video: VideoFormat,
    track: Option<&Stream>,
    compositor_managed: bool,
) -> Option<&'static str> {
    use Transfer::*;
    if matches!(route, Route::Dolby(_) | Route::Mel81) {
        return Some("DV");
    }
    if matches!(route, Route::ServerSdr) {
        return Some("SDR");
    }
    if compositor_managed {
        // Raw Wayland buffers have no RustyFin-controlled output transfer.
        return None;
    }
    if matches!(route, Route::Sdr { .. }) || video.target == Some(Sdr) || video.input == Some(Sdr) {
        return Some("SDR");
    }
    if video.target == Some(Hlg) {
        return Some("HLG");
    }
    match route {
        Route::FelHdr10 | Route::MelHdr10 => Some("HDR10"),
        Route::MpvDolby | Route::MpvProfile7 { .. } => Some("HDR"),
        Route::Mpv => {
            let reported = track.and_then(Stream::range);
            match (reported.as_deref(), video.target) {
                (Some("SDR"), _) => Some("SDR"),
                (Some("HDR10"), Some(Pq)) => Some("HDR10"),
                // PQ alone cannot establish that HDR10+ dynamic metadata reached the display.
                (_, Some(Pq)) => Some("HDR"),
                // The source transfer alone cannot confirm an HDR output.
                _ => None,
            }
        }
        _ => None,
    }
}

fn badge(text: &str) -> Div {
    label(text.to_owned(), 11., TEXT)
        .font_weight(FontWeight::BOLD)
        .line_height(px(14.))
        .px(px(4.))
        .rounded(px(4.))
        .border_1()
        .border_color(rgba(0xffffff52))
}

struct Formats {
    delivery: Delivery,
    source_size: Option<String>,
    source_range: Option<String>,
    size: Option<String>,
    range: Option<&'static str>,
}

fn formats(p: &Player) -> Formats {
    let request = &p.opening_request;
    let delivery = Delivery::for_session(request.server_tone_mapped(), p.local_file);

    let track = request
        .source
        .media_streams
        .iter()
        .flatten()
        .find(|s| s.kind == "Video" && !s.is_attached_pic);
    let video = p.status.video_format;
    let size = resolution(video, track, delivery);
    let range = if p.status.rtx_hdr_active {
        Some("HDR")
    } else {
        dynamic_range(
            &request.route,
            video,
            track,
            p.compositor_manages_video_colour(),
        )
    };
    Formats {
        delivery,
        source_size: resolution(VideoFormat::default(), track, Delivery::Direct),
        source_range: track.and_then(Stream::range),
        size,
        range,
    }
}

fn format_label(size: Option<&str>, range: Option<&str>) -> String {
    let range = range.map(|r| if r == "DV" { "Dolby Vision" } else { r });
    let text = [size, range]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");
    if text.is_empty() {
        "Not reported".into()
    } else {
        text
    }
}

pub(in crate::ui::screens) fn detail_rows(p: &Player) -> Vec<(&'static str, String)> {
    let f = formats(p);
    let source = format_label(f.source_size.as_deref(), f.source_range.as_deref());
    let actual = format_label(f.size.as_deref(), f.range);
    let mut rows = vec![
        ("Source", source),
        ("Playback", actual),
        (
            "Delivery",
            match f.delivery {
                Delivery::Direct => "Playing the original stream",
                Delivery::Transcode => "Jellyfin is converting the stream",
                Delivery::Local => "Playing the downloaded file",
            }
            .to_owned(),
        ),
    ];
    if p.status.rtx_hdr_active {
        rows.push(("Enhancement", "NVIDIA RTX Video HDR".into()));
    }
    if let Some(reason) = p.opening_request.transcode_reason_label() {
        rows.push(("Reason", reason.to_owned()));
    }
    rows
}

pub(super) fn strip(
    p: &Player,
    focus: &FocusHandle,
    active: bool,
    cx: &mut Context<Library>,
) -> impl IntoElement {
    let request = &p.opening_request;
    let Formats {
        delivery,
        size,
        range,
        source_range,
        ..
    } = formats(p);
    let (method, glyph, tint) = delivery.presentation();
    let mut details = vec![method.to_owned()];
    details.extend(size.iter().cloned());
    if let Some(range) = range {
        details.push(if range == "DV" { "Dolby Vision" } else { range }.to_owned());
    }
    if let Some(original) = source_range {
        if range != Some(original.as_str()) {
            details.push(format!("Source: {original}"));
        }
    }
    if matches!(request.route, Route::MelHdr10 | Route::FelHdr10) {
        details.push("Compatible HDR10 base layer".into());
    }
    if matches!(request.route, Route::Sdr { .. }) {
        details.push("Tone-mapped to SDR".into());
    }
    let description = details.join(" · ");
    let route = div()
        .flex()
        .items_center()
        .gap(px(4.))
        .child(svg_icon(glyph, 16., tint))
        .when(delivery == Delivery::Transcode, |d| {
            d.child(label("Transcode", 12., tint).font_weight(FontWeight::SEMIBOLD))
        });
    let row = div()
        .flex()
        .items_center()
        .gap(px(5.))
        .mt(px(2.))
        .child(route)
        .when(size.is_some() || range.is_some(), |d| {
            d.child(div().flex_none().w(px(1.)).h(px(12.)).bg(rgba(0xffffff38)))
        })
        .children(size.as_deref().map(badge))
        .children(range.map(badge));
    let row = row
        .id("playback-badges")
        .cursor_pointer()
        .rounded(px(4.))
        .px(px(2.))
        .hover(|d| d.bg(rgba(0xffffff22)))
        .focus_visible(|d| d.bg(rgba(0xffffff40)));
    accessibility::focus(
        accessibility::button(
            row,
            format!("Playback details, {description}"),
            Some(focus.clone()),
            active,
        ),
        focus,
    )
    .on_click(cx.listener(|s, _, w, cx| s.toggle_player_menu(PlayerMenu::PlaybackDetails, w, cx)))
    .tooltip(move |w, cx| player_tooltip(Tooltip::new(description.clone())).build(w, cx))
}

#[cfg(test)]
mod tests {
    use super::{Delivery, Route, Stream, Transfer, VideoFormat, dynamic_range, resolution};

    #[test]
    fn rendition_size_uses_the_playing_stream() {
        let mut track = Stream::default();
        track.width = Some(3840);
        track.height = Some(1600);
        let video = VideoFormat {
            width: 1920,
            height: 800,
            ..Default::default()
        };
        assert_eq!(
            resolution(video, Some(&track), Delivery::Transcode).as_deref(),
            Some("1080p")
        );
        assert_eq!(
            resolution(Default::default(), Some(&track), Delivery::Transcode),
            None
        );
        assert_eq!(
            resolution(Default::default(), Some(&track), Delivery::Direct).as_deref(),
            Some("4K")
        );
        assert_eq!(
            resolution(video, None, Delivery::Local).as_deref(),
            Some("1080p")
        );
    }

    #[test]
    fn range_follows_the_presentation_path() {
        let v = VideoFormat::default();
        let sdr = VideoFormat {
            target: Some(Transfer::Sdr),
            ..v
        };
        let mut plus = Stream::default();
        plus.video_range_type = Some("HDR10PLUS".into());
        assert_eq!(
            dynamic_range(&Route::Dolby("dvhe.08".into()), v, None, false),
            Some("DV")
        );
        assert_eq!(
            dynamic_range(&Route::MpvProfile7 { fel: true }, v, None, false),
            Some("HDR")
        );
        assert_eq!(
            dynamic_range(&Route::MelHdr10, v, None, false),
            Some("HDR10")
        );
        assert_eq!(
            dynamic_range(&Route::MelHdr10, sdr, None, false),
            Some("SDR")
        );
        assert_eq!(
            dynamic_range(&Route::ServerSdr, v, Some(&plus), false),
            Some("SDR")
        );
        assert_eq!(
            dynamic_range(
                &Route::Mpv,
                VideoFormat {
                    target: Some(Transfer::Pq),
                    ..v
                },
                Some(&plus),
                false
            ),
            Some("HDR")
        );
        assert_eq!(
            dynamic_range(
                &Route::Mpv,
                VideoFormat {
                    target: Some(Transfer::Hlg),
                    ..v
                },
                None,
                false
            ),
            Some("HLG")
        );
        assert_eq!(dynamic_range(&Route::Mpv, v, None, false), None);
        assert_eq!(
            dynamic_range(
                &Route::Sdr {
                    source: crate::jellyfin::HdrSource::Hdr,
                    hdr_available: false
                },
                v,
                None,
                true
            ),
            None
        );
    }
}
