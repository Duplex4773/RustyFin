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
    FelHdr10,
    MelHdr10,
    Sdr {
        source: HdrSource,
        hdr_available: bool,
    },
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
            Self::FelHdr10
                | Self::MelHdr10
                | Self::Sdr {
                    source: HdrSource::Profile7Base,
                    ..
                }
        )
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
    let video: Vec<_> = streams.iter().filter(|s| s.kind == "Video").collect();
    ensure!(
        !video.is_empty(),
        "Jellyfin has no video stream details for this source. Refresh its media information and retry."
    );
    for s in &video {
        if !s.is_dolby_vision() {
            continue;
        }
        let range = s
            .video_range_type
            .as_deref()
            .unwrap_or("")
            .to_ascii_uppercase();
        ensure!(
            video.len() == 1,
            "This source contains multiple video tracks. Native Dolby Vision track selection is unavailable."
        );
        ensure!(
            range != "DOVIINVALID" && s.rpu_present_flag != Some(0),
            "Jellyfin reports invalid or missing Dolby Vision metadata."
        );
        let profile = s.dv_profile.context("Jellyfin identified Dolby Vision but did not report a profile. Refresh this title’s media information.")?;
        let family = match s
            .codec
            .as_deref()
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str()
        {
            "hevc" | "h265" => "dvhe",
            "h264" | "avc" => "dvav",
            other => bail!("Native Dolby Vision playback for the {other} codec is unsupported."),
        };
        if profile == 7 {
            ensure!(
                family == "dvhe" && s.el_present_flag != Some(0),
                "Invalid Dolby Vision Profile 7 stream configuration."
            );
            return Ok(Route::Profile7);
        }
        ensure!(
            s.el_present_flag != Some(1) && !range.contains("WITHEL"),
            "Dolby Vision profile {profile} with an enhancement layer is unsupported."
        );
        return Ok(Route::Dolby(format!("{family}.{profile:02}")));
    }
    // A legacy server can return HEVC with no dynamic range analysis at all.
    // Avoid sending an unidentified Dolby-capable stream through mpv.
    for s in video {
        ensure!(
            s.video_range_type
                .as_deref()
                .is_some_and(|v| !v.is_empty() && !v.eq_ignore_ascii_case("Unknown"))
                || matches!(
                    s.codec.as_deref(),
                    Some("mpeg2video" | "mpeg4" | "vp8" | "vp9" | "vc1")
                ),
            "Jellyfin has not identified the video range. Refresh this title’s media information before playback."
        );
    }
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
            windows_video_route(streams)?
        };
        #[cfg(target_os = "linux")]
        let route = linux_mpv_route(streams);
        Ok(Self {
            original,
            route,
            hdr_route: None,
            subtitle_size: 36,
            allow_passthrough: true,
            start_paused: false,
        })
    }
}
#[cfg(target_os = "linux")]
fn linux_mpv_route(streams: &[Stream]) -> Route {
    if streams
        .iter()
        .any(|stream| stream.kind == "Video" && stream.is_dolby_vision())
    {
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
            Route::Dolby(_) | Route::MpvDolby => HdrSource::DolbyVision,
            Route::MpvProfile7 { fel } => HdrSource::Profile7 { fel },
            Route::Profile7 | Route::Mel81 => HdrSource::Profile7 { fel: false },
            Route::FelHdr10 | Route::MelHdr10 => HdrSource::Profile7Base,
            Route::Mpv if !self.audio_only && self.source.has_hdr_video() => HdrSource::Hdr,
            Route::Mpv | Route::Sdr { .. } => return,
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
    std::fs::create_dir_all(&root)?;
    let lock = std::fs::File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(root.join("installation.lock"))?;
    lock.lock()?;
    let path = root.join("installation.json");
    let id = match crate::preferences::load::<Option<String>>(&path)? {
        Some(id) => id,
        None => {
            let id = uuid::Uuid::new_v4().to_string();
            crate::preferences::save(&path, &id)?;
            id
        }
    };
    drop(lock);
    Server::new(address, config(id)?)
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
