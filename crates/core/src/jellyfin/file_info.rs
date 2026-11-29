//! Source metadata for File Info. Units and display strings belong to the host.
use super::{Source, Stream};

pub struct FileInfo<'a> {
    pub container: Option<&'a str>,
    pub source_name: Option<&'a str>,
    pub size_bytes: Option<u64>,
    pub bitrate_bps: Option<u64>,
    pub duration_seconds: Option<u64>,
    pub video: Option<TrackInfo<'a>>,
    pub audio: Option<TrackInfo<'a>>,
    streams: &'a [Stream],
}

impl<'a> FileInfo<'a> {
    /// Use the source runtime first, then the item runtime, then a host-supplied
    /// duration from the active player if one is available.
    pub fn new(
        source: &'a Source,
        item_runtime_ticks: Option<u64>,
        player_duration_seconds: Option<f64>,
        audio_index: Option<i32>,
    ) -> Self {
        let streams = source.media_streams.as_deref().unwrap_or_default();
        let duration_seconds = source
            .run_time_ticks
            .or(item_runtime_ticks)
            .filter(|&ticks| ticks > 0)
            .map(crate::timeline::whole_seconds_from_ticks)
            .or_else(|| {
                player_duration_seconds
                    .filter(|n| n.is_finite() && *n > 0.)
                    .map(|n| n.round() as u64)
            });
        Self {
            container: text(&source.container),
            source_name: text(&source.name),
            size_bytes: source.size.filter(|&n| n > 0),
            bitrate_bps: source.bitrate.filter(|&n| n > 0),
            duration_seconds,
            video: streams
                .iter()
                .find(|s| real_track(s, "Video"))
                .map(TrackInfo::from),
            audio: source
                .selected_audio(audio_index)
                .ok()
                .flatten()
                .map(TrackInfo::from),
            streams,
        }
    }

    pub fn tracks<'b>(&'b self, kind: &'b str) -> impl Iterator<Item = TrackInfo<'a>> + Clone + 'b {
        self.streams
            .iter()
            .filter(move |s| real_track(s, kind))
            .map(TrackInfo::from)
    }
}

fn real_track(stream: &Stream, kind: &str) -> bool {
    stream.kind == kind && !stream.is_attached_pic
}

#[derive(Clone)]
pub struct TrackInfo<'a> {
    pub stream: &'a Stream,
    pub codec: Option<String>,
    pub dynamic_range: Option<String>,
    pub spatial_audio: Option<String>,
    pub profile: Option<&'a str>,
    pub display_title: Option<&'a str>,
    pub title: Option<&'a str>,
    pub language: Option<&'a str>,
    pub index: Option<i32>,
    pub time_base: Option<&'a str>,
    pub bitrate_bps: Option<u64>,
    pub dimensions: Option<(u32, u32)>,
    pub aspect_ratio: Option<&'a str>,
    pub frame_rate: Option<f64>,
    pub pixel_format: Option<&'a str>,
    pub color_space: Option<&'a str>,
    pub color_primaries: Option<&'a str>,
    pub color_transfer: Option<&'a str>,
    pub level: Option<f64>,
    pub channel_layout: Option<&'a str>,
    pub sample_rate_hz: Option<u32>,
}

impl<'a> From<&'a Stream> for TrackInfo<'a> {
    fn from(stream: &'a Stream) -> Self {
        Self {
            stream,
            codec: stream.codec_name(),
            dynamic_range: stream.range(),
            spatial_audio: stream.spatial_audio(),
            profile: text(&stream.profile),
            display_title: text(&stream.display_title),
            title: text(&stream.title),
            language: text(&stream.language),
            index: stream.index.filter(|&n| n >= 0),
            time_base: text(&stream.time_base),
            bitrate_bps: stream.bitrate.filter(|&n| n > 0),
            dimensions: stream
                .width
                .zip(stream.height)
                .filter(|&(w, h)| w > 0 && h > 0),
            aspect_ratio: text(&stream.aspect_ratio),
            frame_rate: stream.frame_rate(),
            pixel_format: text(&stream.pixel_format),
            color_space: text(&stream.color_space),
            color_primaries: text(&stream.color_primaries),
            color_transfer: text(&stream.color_transfer),
            level: stream.level.filter(|n| n.is_finite() && *n > 0.),
            channel_layout: text(&stream.channel_layout),
            sample_rate_hz: stream.sample_rate.filter(|&n| n > 0),
        }
    }
}

fn text(value: &Option<String>) -> Option<&str> {
    value
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("unknown"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_info_filters_cover_art_and_reports_source_values_in_native_units() {
        let source: Source = serde_json::from_value(serde_json::json!({
            "Container": " mkv ",
            "Name": " unknown ",
            "Bitrate": 12_000_000,
            "RunTimeTicks": 0,
            "MediaStreams": [
                {"Type": "Video", "IsAttachedPic": true, "Width": 800, "Height": 1200},
                {"Type": "Video", "Codec": "h265", "Width": 3840, "Height": 1600, "VideoRangeType": "HDR10PLUS"},
                {"Type": "Audio", "Index": 1, "Codec": "aac", "IsDefault": true},
                {"Type": "Audio", "Index": 2, "Codec": "eac3", "SampleRate": 48000, "AudioSpatialFormat": "DolbyAtmos"}
            ]
        })).unwrap();
        let info = FileInfo::new(&source, None, Some(91.6), Some(2));
        assert_eq!(info.container, Some("mkv"));
        assert_eq!(info.source_name, None);
        assert_eq!(info.bitrate_bps, Some(12_000_000));
        assert_eq!(info.duration_seconds, Some(92));
        assert_eq!(info.tracks("Video").count(), 1);
        let video = info.video.unwrap();
        assert_eq!(video.dimensions, Some((3840, 1600)));
        assert_eq!(video.dynamic_range.as_deref(), Some("HDR10+"));
        let audio = info.audio.unwrap();
        assert_eq!(audio.index, Some(2));
        assert_eq!(audio.sample_rate_hz, Some(48_000));
        assert_eq!(audio.spatial_audio.as_deref(), Some("Dolby Atmos"));
    }
}
