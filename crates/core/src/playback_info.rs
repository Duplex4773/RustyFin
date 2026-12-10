//! Diagnostics shared by native and libmpv hosts. Supply renderer evidence separately
//! from the metadata of the original edition.
use crate::jellyfin::{Source, Stream, TranscodeReason, formats::resolution_label};

/// Encoded video dimensions and the transfer functions reported by the renderer.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct VideoFormat {
    pub width: u32,
    pub height: u32,
    pub input: Option<Transfer>,
    pub target: Option<Transfer>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Transfer {
    Sdr,
    Pq,
    Hlg,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delivery {
    Direct,
    Transcode,
    Local,
}

impl Delivery {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Direct => "Direct Play",
            Self::Transcode => "Jellyfin transcode",
            Self::Local => "Local file",
        }
    }

    pub const fn description(self) -> &'static str {
        match self {
            Self::Direct => "Playing the original stream",
            Self::Transcode => "Jellyfin is converting the stream",
            Self::Local => "Playing the downloaded file",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoRange {
    Sdr,
    Hdr,
    Hdr10,
    Hdr10Plus,
    Hlg,
    DolbyVision,
}

impl VideoRange {
    pub const fn badge(self) -> &'static str {
        match self {
            Self::Sdr => "SDR",
            Self::Hdr => "HDR",
            Self::Hdr10 => "HDR10",
            Self::Hdr10Plus => "HDR10+",
            Self::Hlg => "HLG",
            Self::DolbyVision => "DV",
        }
    }
}

/// Native route selection belongs to the host. A compositor-owned output can
/// leave the transfer unknown. A selected HDR base layer can supply a fallback
/// while a renderer's reported SDR or HLG target still takes precedence.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OutputColor {
    #[default]
    Renderer,
    Unreported,
    Confirmed(VideoRange),
    RendererWithFallback(VideoRange),
}

#[derive(Debug, PartialEq, Eq)]
pub struct VideoDescription {
    pub resolution: Option<String>,
    pub range: Option<String>,
}

impl VideoDescription {
    pub fn label(&self) -> String {
        let range = self
            .range
            .as_deref()
            .map(|r| if r == "DV" { "Dolby Vision" } else { r });
        match (self.resolution.as_deref(), range) {
            (Some(size), Some(range)) => format!("{size} {range}"),
            (Some(label), None) | (None, Some(label)) => label.to_owned(),
            (None, None) => "Not reported".into(),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct PlaybackSummary {
    pub delivery: Delivery,
    pub source: VideoDescription,
    pub playback: VideoDescription,
    pub transcode_reason: Option<TranscodeReason>,
}

impl PlaybackSummary {
    pub fn new(
        source: &Source,
        video: VideoFormat,
        delivery: Delivery,
        color: OutputColor,
        transcode_reason: Option<TranscodeReason>,
    ) -> Self {
        let track = source
            .media_streams
            .iter()
            .flatten()
            .find(|stream| stream.kind == "Video" && !stream.is_attached_pic);
        let source_range = track.and_then(Stream::range);
        let source_resolution = resolution(VideoFormat::default(), track);
        // Negotiated streams retain metadata from the original file. Their
        // resolution becomes known only when the active renderer reports it.
        let playback_track = track.filter(|_| delivery != Delivery::Transcode);
        let playback_resolution = resolution(video, playback_track);
        let range = if delivery == Delivery::Transcode {
            Some(VideoRange::Sdr)
        } else {
            output_range(video, color, source_range.as_deref())
        };
        Self {
            delivery,
            source: VideoDescription {
                resolution: source_resolution,
                range: source_range,
            },
            playback: VideoDescription {
                resolution: playback_resolution,
                range: range.map(|range| range.badge().to_owned()),
            },
            transcode_reason: transcode_reason.filter(|_| delivery == Delivery::Transcode),
        }
    }
}

fn resolution(video: VideoFormat, track: Option<&Stream>) -> Option<String> {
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

fn output_range(
    video: VideoFormat,
    color: OutputColor,
    source_range: Option<&str>,
) -> Option<VideoRange> {
    match color {
        OutputColor::Unreported => return None,
        OutputColor::Confirmed(range) => return Some(range),
        OutputColor::Renderer | OutputColor::RendererWithFallback(_) => {}
    }
    if video.target == Some(Transfer::Sdr) || video.input == Some(Transfer::Sdr) {
        return Some(VideoRange::Sdr);
    }
    if video.target == Some(Transfer::Hlg) {
        return Some(VideoRange::Hlg);
    }
    if let OutputColor::RendererWithFallback(range) = color {
        return Some(range);
    }
    match (source_range, video.target) {
        (Some("SDR"), _) => Some(VideoRange::Sdr),
        (Some("HDR10"), Some(Transfer::Pq)) => Some(VideoRange::Hdr10),
        // PQ does not report delivery of dynamic metadata.
        (_, Some(Transfer::Pq)) => Some(VideoRange::Hdr),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(range: &str) -> Source {
        serde_json::from_value(serde_json::json!({
            "Id": "movie",
            "MediaStreams": [{"Type":"Video","Width":3840,"Height":1600,"VideoRangeType":range}]
        }))
        .unwrap()
    }

    #[test]
    fn rendition_badge_waits_for_actual_dimensions() {
        let original = source("DOVI");
        let reason = Some(TranscodeReason::RemoteBitrate);
        let pending = PlaybackSummary::new(
            &original,
            VideoFormat::default(),
            Delivery::Transcode,
            OutputColor::Renderer,
            reason,
        );
        assert_eq!(pending.source.label(), "4K Dolby Vision");
        assert_eq!(pending.playback.label(), "SDR");
        let active = PlaybackSummary::new(
            &original,
            VideoFormat {
                width: 1920,
                height: 800,
                ..Default::default()
            },
            Delivery::Transcode,
            OutputColor::Renderer,
            reason,
        );
        assert_eq!(active.playback.label(), "1080p SDR");
        assert_eq!(active.transcode_reason, reason);
    }

    #[test]
    fn hdr_metadata_does_not_confirm_display_output() {
        let original = source("HDR10PLUS");
        let video = VideoFormat {
            target: Some(Transfer::Pq),
            ..Default::default()
        };
        let summary =
            |video, color| PlaybackSummary::new(&original, video, Delivery::Direct, color, None);
        assert_eq!(
            summary(video, OutputColor::Renderer).playback.label(),
            "4K HDR"
        );
        assert_eq!(summary(video, OutputColor::Unreported).playback.range, None);
        assert_eq!(
            summary(VideoFormat::default(), OutputColor::Renderer)
                .playback
                .range,
            None
        );
        let sdr = VideoFormat {
            target: Some(Transfer::Sdr),
            ..video
        };
        assert_eq!(
            summary(sdr, OutputColor::RendererWithFallback(VideoRange::Hdr10))
                .playback
                .label(),
            "4K SDR"
        );
        assert_eq!(
            summary(video, OutputColor::Confirmed(VideoRange::DolbyVision))
                .playback
                .label(),
            "4K Dolby Vision"
        );
        let hlg = VideoFormat {
            target: Some(Transfer::Hlg),
            ..video
        };
        assert_eq!(
            summary(hlg, OutputColor::Renderer).playback.label(),
            "4K HLG"
        );
    }
}
