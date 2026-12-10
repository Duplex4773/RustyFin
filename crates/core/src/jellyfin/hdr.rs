use super::Stream;

pub struct VideoFacts<'a> {
    pub track_count: usize,
    pub dolby: Option<DolbyFacts<'a>>,
    pub all_ranges_known: bool,
}

impl<'a> VideoFacts<'a> {
    pub fn from_streams(streams: &'a [Stream]) -> Self {
        let mut facts = Self {
            track_count: 0,
            dolby: None,
            all_ranges_known: true,
        };
        for stream in streams
            .iter()
            .filter(|stream| stream.kind == "Video" && !stream.is_attached_pic)
        {
            facts.track_count += 1;
            if facts.dolby.is_none() && stream.is_dolby_vision() {
                facts.dolby = Some(DolbyFacts { stream });
            }
            facts.all_ranges_known &=
                stream.video_range_type.as_deref().is_some_and(|range| {
                    !range.is_empty() && !range.eq_ignore_ascii_case("Unknown")
                }) || standard_hdr(stream).is_some()
                    || matches!(
                        stream.codec.as_deref(),
                        Some("mpeg2video" | "mpeg4" | "vp8" | "vp9" | "vc1")
                    );
        }
        facts
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DolbyBaseLayer {
    Hdr10,
    Hlg,
    Sdr,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StandardHdr {
    Hdr10,
    Hdr10Plus,
    Hlg,
}

/// HDR format of an ordinary video track. The host checks codec and display support.
pub fn standard_hdr(stream: &Stream) -> Option<StandardHdr> {
    use StandardHdr::*;
    if stream.is_dolby_vision() || stream.is_attached_pic || stream.kind != "Video" {
        return None;
    }
    let range = stream
        .video_range_type
        .as_deref()
        .unwrap_or_default()
        .trim()
        .to_ascii_uppercase();
    match range.as_str() {
        "HDR10" => Some(Hdr10),
        "HDR10PLUS" | "HDR10+" => Some(Hdr10Plus),
        "HLG" => Some(Hlg),
        "" | "UNKNOWN" | "HDR"
            if stream
                .color_transfer
                .as_deref()
                .is_some_and(|transfer| transfer.eq_ignore_ascii_case("arib-std-b67")) =>
        {
            Some(Hlg)
        }
        _ => None,
    }
}

pub struct DolbyFacts<'a> {
    stream: &'a Stream,
}

impl DolbyFacts<'_> {
    pub fn profile(&self) -> Option<u8> {
        self.stream.dv_profile
    }

    /// Transfer of a compatible base layer. An explicit compatibility ID
    /// takes precedence over a server's free-form range tag.
    pub fn base_layer(&self) -> Option<DolbyBaseLayer> {
        use DolbyBaseLayer::*;
        match (self.profile(), self.stream.dv_bl_signal_compatibility_id) {
            (Some(7), _) => Some(Hdr10),
            (Some(8) | None, Some(1)) => Some(Hdr10),
            (Some(8) | None, Some(2)) => Some(Sdr),
            (Some(8) | None, Some(4)) => Some(Hlg),
            (Some(8) | None, None) => {
                match self
                    .stream
                    .video_range_type
                    .as_deref()?
                    .to_ascii_uppercase()
                    .as_str()
                {
                    "DOVIWITHHDR10" | "DOVIWITHHDR10PLUS" => Some(Hdr10),
                    "DOVIWITHHLG" => Some(Hlg),
                    "DOVIWITHSDR" => Some(Sdr),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    pub fn has_standard_base_layer(&self) -> bool {
        self.base_layer().is_some()
    }

    pub fn codec(&self) -> String {
        self.stream
            .codec
            .as_deref()
            .unwrap_or("")
            .to_ascii_lowercase()
    }

    pub fn metadata_valid(&self) -> bool {
        self.stream.rpu_present_flag != Some(0)
            && self
                .stream
                .video_range_type
                .as_deref()
                .is_none_or(|range| !range.eq_ignore_ascii_case("DOVIINVALID"))
    }

    pub fn explicitly_missing_enhancement(&self) -> bool {
        self.stream.el_present_flag == Some(0)
    }

    pub fn has_enhancement(&self) -> bool {
        self.stream.el_present_flag == Some(1)
            || self
                .stream
                .video_range_type
                .as_deref()
                .is_some_and(|range| range.to_ascii_uppercase().contains("WITHEL"))
    }
}

/// Profile 7 fallback choices. Hosts provide the detected layer and output capability.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Profile7Playback {
    ReconstructFel,
    Hdr10Base,
    NativeMel81,
    DynamicMetadata,
}

pub fn profile7_playback(
    full_enhancement: Option<bool>,
    prefer_mel_hdr10: bool,
    native_mel81_available: bool,
) -> Profile7Playback {
    match full_enhancement {
        Some(true) => Profile7Playback::ReconstructFel,
        Some(false) if prefer_mel_hdr10 => Profile7Playback::Hdr10Base,
        Some(false) if native_mel81_available => Profile7Playback::NativeMel81,
        Some(false) | None => Profile7Playback::DynamicMetadata,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_standard_dolby_base_layers_can_use_legacy_tone_mapping() {
        use DolbyBaseLayer::*;
        for (profile, compatibility, range, expected) in [
            (5, Some(0), "DOVI", None),
            (5, None, "DOVIWithHDR10", None),
            (7, Some(6), "DOVIWithELHDR10", Some(Hdr10)),
            (8, Some(1), "DOVIWithHDR10", Some(Hdr10)),
            (8, Some(2), "DOVIWithHDR10", Some(Sdr)),
            (8, Some(4), "DOVIWithHLG", Some(Hlg)),
            (8, Some(0), "DOVIWithHDR10", None),
            (8, None, "DOVIWithHDR10Plus", Some(Hdr10)),
            (8, None, "DOVIWithHLG", Some(Hlg)),
            (8, None, "DOVI", None),
        ] {
            let stream = serde_json::from_value(json!({
                "Type": "Video", "DvProfile": profile, "DvBlSignalCompatibilityId": compatibility,
                "VideoRangeType": range,
            }))
            .unwrap();
            let streams = [stream];
            let dolby = VideoFacts::from_streams(&streams).dolby.unwrap();
            assert_eq!(
                dolby.base_layer(),
                expected,
                "{profile} {compatibility:?} {range}"
            );
        }
    }

    #[test]
    fn standard_hdr_uses_the_video_signal_and_excludes_dolby() {
        let video = |range| {
            serde_json::from_value(json!({
                "Type":"Video", "VideoRangeType":range, "ColorTransfer":"arib-std-b67",
            }))
            .unwrap()
        };
        assert_eq!(standard_hdr(&video("Unknown")), Some(StandardHdr::Hlg));
        assert_eq!(standard_hdr(&video("HDR10+")), Some(StandardHdr::Hdr10Plus));
        assert_eq!(standard_hdr(&video("DOVIWithHDR10")), None);
        assert_eq!(standard_hdr(&video("SDR")), None);
    }
}
