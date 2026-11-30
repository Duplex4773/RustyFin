use super::{Codec, platform};
use crate::jellyfin::{Source, Stream, hdr::VideoFacts};
use std::{
    collections::HashMap,
    sync::{OnceLock, mpsc},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Support {
    Unsupported,
    Unknown,
    Supported,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Profile {
    Baseline,
    Main,
    Main10,
    High,
    Professional,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Chroma {
    Yuv420,
    Yuv422,
    Yuv444,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct Video {
    pub codec: Codec,
    pub profile: Profile,
    pub chroma: Chroma,
    pub depth: u8,
    pub width: u32,
    pub height: u32,
}

impl Video {
    fn from_source(source: &Source) -> Option<Self> {
        let streams = source.media_streams.as_deref()?;
        let mut videos = streams
            .iter()
            .filter(|stream| stream.kind == "Video" && !stream.is_attached_pic);
        let stream = videos.next()?;
        // Alternate video tracks and Dolby Vision can use different renderer routes.
        if videos.next().is_some() || VideoFacts::from_streams(streams).dolby.is_some() {
            return None;
        }
        Self::from_stream(stream)
    }

    fn from_stream(stream: &Stream) -> Option<Self> {
        use {Chroma::*, Codec::*, Profile::*};
        let codec = match stream.codec.as_deref()?.to_ascii_lowercase().as_str() {
            "av1" => Av1,
            "h264" | "avc" => H264,
            "hevc" | "h265" => Hevc,
            _ => return None,
        };
        let profile = match (
            codec,
            stream
                .profile
                .as_deref()?
                .trim()
                .to_ascii_lowercase()
                .as_str(),
        ) {
            (Av1, "main" | "main 10" | "0") | (H264 | Hevc, "main") => Main,
            (Av1, "high" | "1") | (H264, "high") => High,
            (Av1, "professional" | "2") => Professional,
            (H264, "baseline" | "constrained baseline") => Baseline,
            (Hevc, "main 10" | "main10") => Main10,
            _ => return None,
        };
        let pixel = stream.pixel_format.as_deref().unwrap_or_default();
        let (chroma, suffix) = match pixel {
            "nv12" => (Some(Yuv420), Some(8)),
            "p010le" => (Some(Yuv420), Some(10)),
            _ => {
                let pixel = pixel
                    .strip_prefix("yuvj")
                    .or_else(|| pixel.strip_prefix("yuv"));
                let (chroma, suffix) = match pixel {
                    Some(value) if value.starts_with("420p") => (Some(Yuv420), &value[4..]),
                    Some(value) if value.starts_with("422p") => (Some(Yuv422), &value[4..]),
                    Some(value) if value.starts_with("444p") => (Some(Yuv444), &value[4..]),
                    _ => (None, ""),
                };
                let depth = match (chroma, suffix) {
                    (Some(_), "") => Some(8),
                    (_, "10le" | "10be") => Some(10),
                    (_, "12le" | "12be") => Some(12),
                    _ => None,
                };
                if !stream.pixel_format.as_ref().is_none_or(|p| p.is_empty()) && depth.is_none() {
                    return None;
                }
                (chroma, depth)
            }
        };
        let expected_chroma = match (codec, profile) {
            (Av1, High) => Some(Yuv444),
            (Av1, Professional) => None,
            _ => Some(Yuv420),
        };
        let chroma = chroma.or(expected_chroma)?;
        let depth = stream
            .bit_depth
            .and_then(|depth| depth.try_into().ok())
            .or(suffix)?;
        if expected_chroma.is_some_and(|expected| expected != chroma)
            || suffix.is_some_and(|expected| expected != depth)
            || !matches!(
                (codec, profile, depth),
                (Av1, Main | High, 8 | 10)
                    | (Av1, Professional, 8 | 10 | 12)
                    | (H264, Baseline | Main | High, 8)
                    | (Hevc, Main, 8)
                    | (Hevc, Main10, 8 | 10)
            )
        {
            return None;
        }
        let (width, height) = (stream.width?, stream.height?);
        (width > 0 && height > 0).then_some(Self {
            codec,
            profile,
            chroma,
            depth,
            width,
            height,
        })
    }
}

type Request = (Video, mpsc::SyncSender<Support>);

pub(crate) fn preflight(source: &Source) -> Support {
    let Some(video) = Video::from_source(source) else {
        return Support::Unknown;
    };
    static WORKER: OnceLock<Option<mpsc::SyncSender<Request>>> = OnceLock::new();
    let Some(worker) = WORKER.get_or_init(|| {
        let (sender, receiver) = mpsc::sync_channel::<Request>(1);
        std::thread::Builder::new()
            .name("video-capabilities".into())
            .spawn(move || {
                let mut cache = HashMap::new();
                while let Ok((video, reply)) = receiver.recv() {
                    let now = Instant::now();
                    cache.retain(|_, (_, checked): &mut (Support, Instant)| {
                        now.duration_since(*checked) < Duration::from_secs(300)
                    });
                    if cache.len() >= 64 {
                        cache.clear();
                    }
                    let result =
                        cache
                            .get(&video)
                            .map(|(result, _)| *result)
                            .unwrap_or_else(|| {
                                let result = platform::probe(video);
                                if result != Support::Unknown {
                                    cache.insert(video, (result, Instant::now()));
                                }
                                result
                            });
                    let _ = reply.send(result);
                }
            })
            .ok()?;
        Some(sender)
    }) else {
        return Support::Unknown;
    };
    let (reply, result) = mpsc::sync_channel(1);
    if worker.try_send((video, reply)).is_err() {
        return Support::Unknown;
    }
    // A slow or blocked driver still leaves the existing hardware startup path available.
    result
        .recv_timeout(Duration::from_millis(900))
        .unwrap_or(Support::Unknown)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn av1(profile: &str, pixel: &str) -> Stream {
        serde_json::from_value(serde_json::json!({
            "Type": "Video", "Codec": "av1", "Profile": profile, "PixelFormat": pixel, "Width": 960, "Height": 540
        })).unwrap()
    }

    #[test]
    fn av1_high_and_main_use_different_decoder_formats() {
        let high = Video::from_stream(&av1("High", "yuv444p")).unwrap();
        let main = Video::from_stream(&av1("Main", "yuv420p10le")).unwrap();
        assert_eq!(
            (high.profile, high.chroma, high.depth),
            (Profile::High, Chroma::Yuv444, 8)
        );
        assert_eq!(
            (main.profile, main.chroma, main.depth),
            (Profile::Main, Chroma::Yuv420, 10)
        );
    }

    #[test]
    fn missing_or_contradictory_source_metadata_stays_unknown() {
        assert!(Video::from_stream(&av1("Main", "yuv444p")).is_none());
        assert!(Video::from_stream(&av1("High", "")).is_none());
        assert!(Video::from_stream(&av1("Unknown", "yuv420p")).is_none());
        let mut source = Source::default();
        source.media_streams = Some(vec![av1("High", "yuv444p"), av1("Main", "yuv420p")]);
        assert!(Video::from_source(&source).is_none());
    }

    #[test]
    #[ignore = "requires compatible AV1 Main hardware and no AV1 High 4:4:4 decoder"]
    fn av1_hardware_preflight_smoke() {
        let mut source = Source::default();
        source.media_streams = Some(vec![av1("High", "yuv444p")]);
        assert_eq!(preflight(&source), Support::Unsupported);
        source.media_streams = Some(vec![av1("Main", "yuv420p")]);
        assert_eq!(preflight(&source), Support::Supported);
        source.media_streams = Some(vec![av1("High", "yuv444p")]);
        assert_eq!(preflight(&source), Support::Unsupported);
    }
}
