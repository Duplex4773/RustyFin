use anyhow::{Context, Result, bail, ensure};
pub use rustyfin_core::jellyfin::*;
use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Route {
    Mpv,
    MpvDolby,
    MpvProfile7 {
        fel: bool,
    },
    Dolby(String),
    #[serde(alias = "DolbyMel81")]
    Profile7,
    Mel81,
    DolbyHdr10Base,
    FelHdr10,
    MelHdr10,
    Sdr {
        source: HdrSource,
        hdr_available: bool,
    },
    ServerSdr,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HdrSource {
    Hdr,
    DolbyVision,
    Profile7 { fel: bool },
    Profile7Base,
}

impl Route {
    pub fn startup_notice(&self) -> Option<&'static str> {
        match self {
            Self::Mel81 => Some("Dolby Vision · Profile 7 MEL → 8.1"),
            Self::DolbyHdr10Base => Some("Dolby Vision · Playing HDR10 base layer"),
            Self::MelHdr10 => Some("Profile 7 MEL · Playing HDR10"),
            Self::MpvProfile7 { fel: true } => Some("Dolby Vision Profile 7 · FEL reconstruction"),
            Self::FelHdr10 => Some("Profile 7 · HDR10 base layer fallback"),
            Self::Sdr {
                source,
                hdr_available,
            } => Some(match (source, hdr_available) {
                (HdrSource::Hdr, false) => "HDR video tone-mapped to SDR",
                (HdrSource::Hdr, true) => {
                    "HDR video tone-mapped to SDR\nHDR is available for this display in Windows Settings."
                }
                (HdrSource::Profile7Base, false) => {
                    "Profile 7 · HDR10 base layer tone-mapped to SDR"
                }
                (HdrSource::Profile7Base, true) => {
                    "Profile 7 · HDR10 base layer tone-mapped to SDR\nHDR is available for this display in Windows Settings."
                }
                (HdrSource::Profile7 { fel: true }, false) => "Profile 7 FEL · Tone-mapped to SDR",
                (HdrSource::Profile7 { fel: true }, true) => {
                    "Profile 7 FEL · Tone-mapped to SDR\nHDR is available for this display in Windows Settings."
                }
                (_, false) => "Dolby Vision video tone-mapped to SDR",
                (_, true) => {
                    "Dolby Vision video tone-mapped to SDR\nHDR is available for this display in Windows Settings."
                }
            }),
            _ => None,
        }
    }

    pub fn native_profile(&self) -> Option<&str> {
        match self {
            Self::Dolby(profile) => Some(profile),
            Self::Mel81 => Some("dvhe.08"),
            _ => None,
        }
    }

    pub fn mpv_profile7(&self) -> Option<bool> {
        match self {
            Self::MpvProfile7 { fel }
            | Self::Sdr {
                source: HdrSource::Profile7 { fel },
                ..
            } => Some(*fel),
            _ => None,
        }
    }

    pub fn hdr10_base_layer(&self) -> bool {
        matches!(
            self,
            Self::DolbyHdr10Base
                | Self::FelHdr10
                | Self::MelHdr10
                | Self::Sdr {
                    source: HdrSource::Profile7Base,
                    ..
                }
        )
    }

    #[cfg(windows)]
    pub fn for_hdr10_display(&self, streams: &[Stream]) -> Option<Self> {
        match self {
            Self::Mel81 => Some(Self::MelHdr10),
            Self::MpvProfile7 { .. } => Some(Self::FelHdr10),
            Self::Dolby(_) | Self::MpvDolby => {
                let video = streams
                    .iter()
                    .find(|s| s.kind == "Video" && s.is_dolby_vision())?;
                let hdr10 = video.dv_profile == Some(8)
                    && match video.dv_bl_signal_compatibility_id {
                        Some(id) => id == 1,
                        None => video.video_range_type.as_deref().is_some_and(|range| {
                            range.eq_ignore_ascii_case("DOVIWithHDR10")
                                || range.eq_ignore_ascii_case("DOVIWithHDR10Plus")
                        }),
                    };
                if hdr10 {
                    Some(Self::DolbyHdr10Base)
                } else if self.native_profile().is_some() {
                    Some(Self::MpvDolby)
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    pub fn profile7_fallback(&self) -> Option<Self> {
        self.mpv_profile7()?;
        Some(match self {
            Self::Sdr { hdr_available, .. } => Self::Sdr {
                source: HdrSource::Profile7Base,
                hdr_available: *hdr_available,
            },
            _ => Self::FelHdr10,
        })
    }
}

#[cfg(any(windows, test))]
fn windows_video_route(streams: &[Stream]) -> Result<Route> {
    windows_video_route_for_input(streams, false)
}

#[cfg(any(windows, test))]
fn windows_video_route_for_input(streams: &[Stream], local: bool) -> Result<Route> {
    let facts = hdr::VideoFacts::from_streams(streams);
    if local && facts.dolby.is_none() && (facts.track_count == 0 || !facts.all_ranges_known) {
        // Older and optimized download records can omit the range. mpv reads it from the file.
        return Ok(Route::Mpv);
    }
    ensure!(
        facts.track_count > 0,
        "Jellyfin has no video stream details for this source. Refresh its media information and retry."
    );
    if let Some(dolby) = facts.dolby {
        ensure!(
            facts.track_count == 1,
            "This source contains multiple video tracks. Native Dolby Vision track selection is unavailable."
        );
        ensure!(
            dolby.metadata_valid(),
            "Jellyfin reports invalid or missing Dolby Vision metadata."
        );
        let profile = dolby.profile().context("Jellyfin identified Dolby Vision but did not report a profile. Refresh this title’s media information.")?;
        let family = match dolby.codec().as_str() {
            "hevc" | "h265" => "dvhe",
            "h264" | "avc" => "dvav",
            other => bail!("Native Dolby Vision playback for the {other} codec is unsupported."),
        };
        if profile == 7 {
            ensure!(
                family == "dvhe" && !dolby.explicitly_missing_enhancement(),
                "Invalid Dolby Vision Profile 7 stream configuration."
            );
            return Ok(Route::Profile7);
        }
        ensure!(
            !dolby.has_enhancement(),
            "Dolby Vision profile {profile} with an enhancement layer is unsupported."
        );
        return Ok(Route::Dolby(format!("{family}.{profile:02}")));
    }
    // Avoid sending an unidentified Dolby-capable stream through mpv on Windows.
    ensure!(
        facts.all_ranges_known,
        "Jellyfin has not identified the video range. Refresh this title’s media information before playback."
    );
    Ok(Route::Mpv)
}

#[derive(Clone)]
pub struct PlayRequest {
    pub original: OriginalPlayback,
    pub hdr_route: Option<Route>,
    pub route: Route,
    pub subtitle_size: u32,
    pub allow_passthrough: bool,
    pub start_paused: bool,
    pub resume_checkpoint: rustyfin_core::session::ResumeCheckpoint,
    pub bitrate_limit: Option<std::num::NonZeroU32>,
    pub manual_bitrate_limit: Option<std::num::NonZeroU32>,
    pub resolution_limit: Option<VideoResolution>,
    pub transcode_reason: Option<TranscodeReason>,
}
impl PlayRequest {
    fn new(original: OriginalPlayback, route: Route) -> Self {
        Self {
            original,
            route,
            hdr_route: None,
            subtitle_size: 36,
            allow_passthrough: true,
            start_paused: false,
            resume_checkpoint: Default::default(),
            bitrate_limit: None,
            manual_bitrate_limit: None,
            resolution_limit: None,
            transcode_reason: None,
        }
    }

    pub fn from_server_sdr(sdr: SdrPlayback) -> Self {
        let resolution_limit = sdr.resolution_limit;
        let bitrate_limit = sdr.bitrate_limit;
        let reason = sdr.reason;
        let mut request = Self::new(sdr.into_renderer_input(), Route::ServerSdr);
        request.resolution_limit = resolution_limit;
        request.bitrate_limit = bitrate_limit;
        request.transcode_reason = Some(reason);
        request
    }

    pub(crate) fn rewind_resume(&mut self, pref: rustyfin_core::session::ResumeRewind) {
        if self.seekable && !self.audio_only {
            (self.resume, self.resume_checkpoint) = pref.start(self.resume);
        }
    }

    pub fn restore_position(&mut self, state: rustyfin_core::session::ResumeState) {
        self.resume = state.position;
        self.start_paused = state.paused;
    }

    pub fn server_tone_mapped(&self) -> bool {
        self.route == Route::ServerSdr
    }

    pub fn startup_notice(&self) -> Option<&'static str> {
        if self.transcode_reason == Some(TranscodeReason::RemoteBuffering) {
            Some("Lowered quality for this connection")
        } else if self.server_tone_mapped() {
            Some("Playing a Jellyfin transcode")
        } else {
            self.route.startup_notice()
        }
    }

    pub fn transcode_reason_label(&self) -> Option<&'static str> {
        Some(match self.transcode_reason? {
            TranscodeReason::SelectedBitrate => "Selected bitrate limit",
            TranscodeReason::RemoteBitrate => "Remote bitrate limit",
            TranscodeReason::RemoteBuffering => "Buffering on the remote connection",
            TranscodeReason::DisplayResolution => "Display resolution limit",
            TranscodeReason::DirectPlayUnavailable => "Original unavailable for Direct Play",
            TranscodeReason::DeviceCompatibility => "Device compatibility",
        })
    }

    pub fn can_change_bitrate(&self) -> bool {
        self.original.can_request_server_sdr() || self.original.is_server_sdr()
    }

    pub fn use_server_sdr(&mut self, codec: TranscodeCodec) -> Result<()> {
        let request = self.original.request_server_sdr_with_codec(codec)?;
        self.bitrate_limit = request.bitrate_limit;
        self.transcode_reason = Some(request.reason);
        self.original = request.into_renderer_input();
        self.route = Route::ServerSdr;
        self.hdr_route = None;
        Ok(())
    }
}

impl std::ops::Deref for PlayRequest {
    type Target = OriginalPlayback;
    fn deref(&self) -> &Self::Target {
        &self.original
    }
}
impl std::ops::DerefMut for PlayRequest {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.original
    }
}
impl TryFrom<OriginalPlayback> for PlayRequest {
    type Error = anyhow::Error;
    fn try_from(original: OriginalPlayback) -> Result<Self> {
        let streams = original.source.media_streams.as_deref().unwrap_or_default();
        #[cfg(windows)]
        let route = if original.audio_only {
            Route::Mpv
        } else {
            windows_video_route_for_input(streams, original.url.scheme() == "file")?
        };
        #[cfg(target_os = "linux")]
        let route = linux_mpv_route(streams);
        Ok(Self::new(original, route))
    }
}
#[cfg(target_os = "linux")]
fn linux_mpv_route(streams: &[Stream]) -> Route {
    if hdr::VideoFacts::from_streams(streams).dolby.is_some() {
        Route::MpvDolby
    } else {
        Route::Mpv
    }
}

pub fn native_dolby(source: &Source) -> bool {
    #[cfg(windows)]
    {
        windows_video_route(source.media_streams.as_deref().unwrap_or_default())
            .ok()
            .is_some_and(|r| r.native_profile().is_some())
    }
    #[cfg(target_os = "linux")]
    {
        let _ = source;
        false
    }
}
impl PlayRequest {
    pub fn tone_map_to_sdr(&mut self, hdr_available: bool) {
        let source = match self.route {
            Route::Dolby(_) | Route::MpvDolby | Route::DolbyHdr10Base => HdrSource::DolbyVision,
            Route::MpvProfile7 { fel } => HdrSource::Profile7 { fel },
            Route::Profile7 | Route::Mel81 => HdrSource::Profile7 { fel: false },
            Route::FelHdr10 | Route::MelHdr10 => HdrSource::Profile7Base,
            Route::Mpv if !self.audio_only && self.source.has_hdr_video() => HdrSource::Hdr,
            Route::Mpv | Route::Sdr { .. } => return,
            Route::ServerSdr => return,
        };
        self.hdr_route = Some(self.route.clone());
        self.route = Route::Sdr {
            source,
            hdr_available,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    #[cfg(windows)]
    #[test]
    fn hdr10_display_requires_a_compatible_dolby_base() {
        for (profile, id, range, expected) in [
            (8, Some(1), "DOVI", Route::DolbyHdr10Base),
            (8, None, "DOVIWithHDR10Plus", Route::DolbyHdr10Base),
            (8, Some(4), "DOVIWithHDR10", Route::MpvDolby),
            (8, Some(2), "DOVIWithSDR", Route::MpvDolby),
            (8, None, "DOVI", Route::MpvDolby),
            (5, Some(0), "DOVI", Route::MpvDolby),
        ] {
            let tracks: Vec<Stream> = serde_json::from_value(json!([{"Type":"Video",
                "Codec":"hevc", "VideoRangeType":range, "DvProfile":profile,
                "DvBlSignalCompatibilityId":id}]))
            .unwrap();
            let route = windows_video_route(&tracks).unwrap();
            assert_eq!(route.for_hdr10_display(&tracks), Some(expected.clone()));
            assert_eq!(expected.for_hdr10_display(&tracks), None);
        }
        assert_eq!(Route::Mel81.for_hdr10_display(&[]), Some(Route::MelHdr10));
        assert_eq!(
            Route::MpvProfile7 { fel: true }.for_hdr10_display(&[]),
            Some(Route::FelHdr10)
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn mpv_accepts_missing_metadata_and_multitrack_dolby_sources() {
        assert_eq!(linux_mpv_route(&[]), Route::Mpv);
        let tracks: Vec<Stream> = serde_json::from_value(json!([
            {"Type":"Video","VideoRangeType":"DOVI","DvProfile":8,"Codec":"av1"},
            {"Type":"Video","Codec":"hevc"}
        ]))
        .unwrap();
        assert_eq!(linux_mpv_route(&tracks), Route::MpvDolby);
    }

    fn select(fields: Value) -> Result<Route> {
        let mut s = json!({"Type":"Video","Codec":"hevc"});
        s.as_object_mut()
            .unwrap()
            .extend(fields.as_object().unwrap().clone());
        windows_video_route(&[serde_json::from_value(s)?])
    }
    #[test]
    fn routes_from_stream_metadata() {
        for range in ["SDR", "HDR10", "HDR10Plus", "HLG"] {
            assert_eq!(
                select(json!({"VideoRangeType": range})).unwrap(),
                Route::Mpv
            );
        }
        for range in [
            "DOVI",
            "DOVIWithHDR10",
            "DOVIWithHLG",
            "DOVIWithSDR",
            "DOVIWithHDR10Plus",
        ] {
            assert_eq!(
                select(json!({"VideoRangeType":range,"DvProfile":8})).unwrap(),
                Route::Dolby("dvhe.08".into())
            );
        }
        assert_eq!(
            select(json!({"VideoRangeType":"HDR10","DvProfile":5})).unwrap(),
            Route::Dolby("dvhe.05".into())
        );
    }

    #[cfg(windows)]
    #[test]
    fn optimized_download_with_saved_progress_opens_without_jellyfin_range() -> Result<()> {
        use rustyfin_core::jellyfin::offline::Download;

        let temp = tempfile::tempdir()?;
        let download: Download = serde_json::from_value(json!({
            "quality": "1080p",
            "item": {"Id": "episode", "Name": "Saved episode", "Type": "Episode"},
            "source": {"Id": "cut", "MediaStreams": [{"Type": "Video", "Codec": "hevc"}]},
            "format": "MP4",
            "queued": 0,
        }))?;
        let dir = download.dir(temp.path());
        std::fs::create_dir_all(&dir)?;
        std::fs::write(dir.join("original"), [0; 4])?;
        download.progress(temp.path(), 120_000_000, false)?;

        let (_, local, _) = download.local(temp.path())?;
        assert_eq!(PlayRequest::try_from(local.clone())?.route, Route::Mpv);
        assert_eq!(local.resume, 12.0);
        let mut remote = local;
        remote.url = "https://example.invalid/stream".parse()?;
        assert!(PlayRequest::try_from(remote).is_err());
        Ok(())
    }
    #[test]
    fn profile_7_fallback_keeps_sdr_output_and_stops_retrying() {
        let fel = Route::MpvProfile7 { fel: true };
        assert_eq!(fel.profile7_fallback(), Some(Route::FelHdr10));
        assert_eq!(Route::FelHdr10.profile7_fallback(), None);
        let sdr = Route::Sdr {
            source: HdrSource::Profile7 { fel: true },
            hdr_available: true,
        };
        let fallback = sdr.profile7_fallback().unwrap();
        assert_eq!(
            fallback,
            Route::Sdr {
                source: HdrSource::Profile7Base,
                hdr_available: true,
            }
        );
        assert!(fallback.hdr10_base_layer());
        assert_eq!(fallback.profile7_fallback(), None);
        assert_eq!(Route::MpvDolby.profile7_fallback(), None);
    }

    #[test]
    fn profile_7_requires_hevc_and_defers_layer_selection_to_the_player() {
        let candidate = |codec: &str, el: i32| {
            serde_json::from_value::<Stream>(json!({
            "Type": "Video", "Codec": codec, "DvProfile": 7, "RpuPresentFlag": 1, "ElPresentFlag": el,
            "VideoRangeType": "DOVIWithEL"
        })).unwrap()
        };
        assert_eq!(
            windows_video_route(&[candidate("hevc", 1)]).unwrap(),
            Route::Profile7
        );
        assert!(windows_video_route(&[candidate("hevc", 0)]).is_err());
        assert!(windows_video_route(&[candidate("h264", 1)]).is_err());
        assert!(windows_video_route(&[candidate("hevc", 1), candidate("hevc", 1)]).is_err());
        let legacy: MediaChoice =
            serde_json::from_value(json!({"audio": 1, "mel_compatibility": false})).unwrap();
        assert_eq!(legacy.audio, Some(1));
        assert_eq!(
            serde_json::from_str::<Route>(r#""DolbyMel81""#).unwrap(),
            Route::Profile7
        );
    }

    #[test]
    fn rejects_ambiguous_or_unsupported_dolby() {
        for fields in [
            json!({"VideoRangeType":"DOVIInvalid"}),
            json!({"CodecTag":"dvh1"}),
            json!({"DvProfile":8,"ElPresentFlag":1}),
            json!({"VideoRangeType":"Unknown"}),
            json!({"DvProfile":5,"RpuPresentFlag":0}),
            json!({"RpuPresentFlag":1}),
        ] {
            assert!(select(fields).is_err());
        }
        assert!(windows_video_route(&[]).is_err());
    }
}

fn config(device: String) -> Result<ClientConfig> {
    Ok(ClientConfig {
        device_name: if cfg!(target_os = "linux") {
            "Linux"
        } else {
            "Windows"
        }
        .into(),
        installation_id: device,
        app_version: crate::app_version().into(),
        storage: crate::preferences::storage_roots()?,
    })
}

pub fn restore(account: Account) -> Result<Server> {
    let config = config(account.device.clone())?;
    Server::restore(account, config)
}

pub fn connect(address: &str) -> Result<Server> {
    let root = crate::preferences::directory()?;
    let id = account::installation_id(&root, || uuid::Uuid::new_v4().to_string())?;
    Server::new_for_sign_in(address, config(id)?)
}

pub fn subtitle_limitation(stream: &Stream, native_dolby: bool) -> Option<&'static str> {
    if !stream.bitmap_subtitle() {
        return None;
    }
    if native_dolby {
        Some("Bitmap subtitles require a text alternative in Dolby Vision")
    } else if stream.is_external {
        Some("External bitmap subtitles are unavailable")
    } else {
        None
    }
}

#[cfg(test)]
mod subtitle_tests {
    use super::*;

    #[test]
    fn codec_only_bitmap_metadata_is_handled_on_the_actual_playback_route() {
        let mut stream: Stream = serde_json::from_value(serde_json::json!({
            "Type": "Subtitle", "Codec": "HDMV_PGS_SUBTITLE"
        }))
        .unwrap();
        assert!(subtitle_limitation(&stream, true).is_some());
        assert!(subtitle_limitation(&stream, false).is_none()); // Includes Profile 7 FEL on mpv.
        stream.codec = Some("subrip".into());
        assert!(subtitle_limitation(&stream, true).is_none());
        stream.is_text_subtitle_stream = Some(false);
        assert!(subtitle_limitation(&stream, true).is_some());
        stream.is_external = true;
        assert!(subtitle_limitation(&stream, false).is_some());
    }
}
