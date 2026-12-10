use super::*;
use std::num::NonZeroU32;

const HLS_SEGMENT_CONTAINER: &str = "ts";

/// Video codec requested for a Jellyfin transcode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TranscodeCodec {
    #[default]
    H264,
    H265,
}

impl TranscodeCodec {
    pub const fn label(self) -> &'static str {
        match self {
            Self::H264 => "H.264",
            Self::H265 => "H.265",
        }
    }

    pub(super) fn jellyfin_name(self) -> &'static str {
        match self {
            Self::H264 => "h264",
            Self::H265 => "hevc",
        }
    }
}

/// The playback decision that caused a Jellyfin transcode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TranscodeReason {
    SelectedBitrate,
    RemoteBitrate,
    RemoteBuffering,
    DisplayResolution,
    DirectPlayUnavailable,
    DeviceCompatibility,
}

impl TranscodeReason {
    pub const fn label(self) -> &'static str {
        match self {
            Self::SelectedBitrate => "Selected bitrate limit",
            Self::RemoteBitrate => "Remote bitrate limit",
            Self::RemoteBuffering => "Buffering on the remote connection",
            Self::DisplayResolution => "Display resolution limit",
            Self::DirectPlayUnavailable => "Original unavailable for Direct Play",
            Self::DeviceCompatibility => "Device compatibility",
        }
    }
}

/// The server's SDR stream and reporting session for the same item and edition.
/// Renderer URLs carry credentials and must stay out of logs and views.
pub struct SdrPlayback {
    pub codec: TranscodeCodec,
    pub reason: TranscodeReason,
    pub resolution_limit: Option<VideoResolution>,
    pub bitrate_limit: Option<NonZeroU32>,
    pub(super) remote_bitrate_limit: Option<NonZeroU32>,
    pub(super) remote_connection: bool,
    pub url: Url,
    pub session: String,
    pub reporter: PlaybackReporter,
    pub item: String,
    pub source: Source,
    /// Start position in seconds on the original timeline.
    pub resume: f64,
    /// Jellyfin source indices for track menus and future negotiations.
    /// The HLS rendition already contains the selected audio or burned-in subtitle.
    pub audio_index: Option<i32>,
    pub subtitle_index: Option<i32>,
    pub external_subtitle: Option<Url>,
}

impl SdrPlayback {
    /// Adapt the negotiated stream to renderers that accept `OriginalPlayback`.
    /// The result keeps the original edition and source track indices for the UI.
    /// Use `OriginalPlayback::is_server_sdr` to distinguish the negotiated HLS stream.
    pub fn into_renderer_input(self) -> OriginalPlayback {
        let subtitle_track = self
            .subtitle_index
            .and_then(|index| self.source.subtitle_track(index))
            .cloned();
        OriginalPlayback {
            url: self.url,
            source: self.source,
            session: self.session,
            item: self.item,
            resume: self.resume,
            format: format!("{} SDR", self.codec.label()),
            audio_index: self.audio_index,
            subtitle_index: self.subtitle_index,
            subtitle_track,
            external_subtitle: self.external_subtitle,
            audio_only: false,
            remote_bitrate_limit: self.remote_bitrate_limit,
            remote_connection: self.remote_connection,
            frame_rate: None,
            seekable: true,
            reporter: Some(self.reporter),
            _live: None,
            _offline: None,
        }
    }
}

impl OriginalPlayback {
    /// Keep the edition and Jellyfin source indices when preparing a replacement.
    pub fn media_choice(&self) -> MediaChoice {
        MediaChoice {
            source: Some(self.source.id.clone()),
            audio: self.audio_index,
            subtitle: Some(self.subtitle_index.unwrap_or(-1)),
        }
    }

    /// Whether a new finite, online video rendition can be requested for this session.
    pub fn can_request_server_sdr(&self) -> bool {
        self.seekable
            && !self.audio_only
            && self._live.is_none()
            && !self.source.requires_opening
            && self.reporter.is_some()
            && !self.is_server_sdr()
    }

    /// Whether this renderer input carries a negotiated Jellyfin SDR stream.
    pub fn is_server_sdr(&self) -> bool {
        self.reporter
            .as_ref()
            .is_some_and(|reporter| reporter.transcoded)
    }

    /// Explicitly negotiate a server SDR fallback using this file's authenticated account.
    pub fn request_server_sdr(&self) -> Result<SdrPlayback> {
        self.request_server_sdr_with_codec(TranscodeCodec::default())
    }

    /// Negotiate a Jellyfin SDR stream with the requested output codec.
    pub fn request_server_sdr_with_codec(&self, codec: TranscodeCodec) -> Result<SdrPlayback> {
        ensure!(
            self.seekable
                && !self.audio_only
                && self._live.is_none()
                && !self.source.requires_opening,
            "This source cannot use Jellyfin SDR playback."
        );
        let reporter = self
            .reporter
            .as_ref()
            .context("Jellyfin transcoding is unavailable for an offline file.")?;
        ensure!(
            !self.is_server_sdr(),
            "This session already uses Jellyfin SDR playback."
        );
        ensure!(
            self.item == reporter.ids.0 && self.source.id == reporter.ids.1,
            "The playback item or edition no longer matches its reporting session."
        );
        let mut request = reporter.server.negotiate_server_sdr(
            &self.item,
            self.source.clone(),
            self.audio_index,
            self.subtitle_track.clone(),
            self.resume,
            PlaybackOptions {
                transcode_codec: codec,
                policy: self.remote_bitrate_limit.map_or(
                    PlaybackPolicy::RequireServerSdr,
                    PlaybackPolicy::RequireCappedServerSdr,
                ),
            },
            None,
        )?;
        request.remote_bitrate_limit = self.remote_bitrate_limit;
        request.remote_connection = self.remote_connection;
        Ok(request)
    }
}

impl Server {
    pub(super) fn negotiate_server_sdr(
        &self,
        item: &str,
        source: Source,
        audio_index: Option<i32>,
        subtitle: Option<Stream>,
        resume: f64,
        options: PlaybackOptions,
        resolution_limit: Option<VideoResolution>,
    ) -> Result<SdrPlayback> {
        let account = self.account.as_ref().context("Sign in before playback.")?;
        let codec = options.transcode_codec;
        let bitrate_limit = options.policy.bitrate_limit();
        let max_bitrate = bitrate_limit
            .map_or(Ok(i32::MAX), |limit| i32::try_from(limit.get()))
            .context("Jellyfin bitrate limit is out of range.")?;
        let edition = &source.id;
        let burn_subtitle = subtitle.as_ref().is_some_and(Stream::bitmap_subtitle);
        let subtitle_index = subtitle.as_ref().and_then(|track| track.index);
        let external_subtitle = subtitle
            .as_ref()
            .filter(|_| !burn_subtitle)
            .map(|track| self.subtitle_url(item, edition, track))
            .transpose()?;
        let mut video_conditions = vec![json!({
            "Property": "VideoRangeType", "Condition": "Equals", "Value": "SDR", "IsRequired": true
        })];
        if let Some(limit) = resolution_limit {
            for (property, value) in [("Width", limit.width), ("Height", limit.height)] {
                video_conditions.push(json!({
                    "Property": property, "Condition": "LessThanEqual",
                    "Value": value.to_string(), "IsRequired": true
                }));
            }
        }

        #[derive(Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct Negotiation {
            media_sources: Vec<SdrSource>,
            play_session_id: Option<String>,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct SdrSource {
            id: String,
            supports_transcoding: bool,
            transcoding_url: Option<String>,
        }

        // Let mpv seek in the complete HLS timeline, including to the saved position.
        let info: Negotiation = read(self.post(&["Items", item, "PlaybackInfo"]).json(&json!({
            "UserId": account.user, "MediaSourceId": edition, "StartTimeTicks": 0,
            "AudioStreamIndex": audio_index,
            "SubtitleStreamIndex": subtitle_index.filter(|_| burn_subtitle).unwrap_or(-1),
            "AlwaysBurnInSubtitleWhenTranscoding": burn_subtitle,
            "EnableDirectPlay": false, "EnableDirectStream": false, "EnableTranscoding": true,
            "AllowVideoStreamCopy": false, "AllowAudioStreamCopy": false,
            "MaxStreamingBitrate": max_bitrate,
            "DeviceProfile": {
                "Name": "RustyFin SDR", "MaxStreamingBitrate": max_bitrate,
                "DirectPlayProfiles": [],
                "TranscodingProfiles": [{"Type": "Video", "Context": "Streaming", "Protocol": "hls",
                    // Older libavformat versions can hit EOF when seeking Jellyfin's
                    // fragmented MP4 HEVC playlist. MPEG-TS keeps hardware HEVC seekable.
                    "Container": HLS_SEGMENT_CONTAINER, "VideoCodec": codec.jellyfin_name(), "AudioCodec": "aac"}],
                "CodecProfiles": [{"Type": "Video", "Codec": codec.jellyfin_name(),
                    "Conditions": video_conditions}]
            }
        }))).context("Jellyfin could not negotiate an SDR stream.")?;
        let path = info
            .media_sources
            .into_iter()
            .find(|s| &s.id == edition && s.supports_transcoding)
            .and_then(|s| s.transcoding_url)
            .with_context(|| {
                format!(
                    "Jellyfin did not offer SDR transcoding for this edition ({}).",
                    codec.label()
                )
            })?;
        let session = info
            .play_session_id
            .filter(|id| !id.is_empty())
            .context("Jellyfin did not open an SDR playback session.")?;
        let url = sdr_url(
            &self.base,
            item,
            edition,
            &session,
            &path,
            &account.token,
            options,
            resolution_limit,
        )?;
        let reporter = PlaybackReporter {
            server: self.clone(),
            ids: (item.to_owned(), edition.clone(), session.clone()),
            seekable: true,
            transcoded: true,
        };
        Ok(SdrPlayback {
            codec,
            reason: TranscodeReason::DeviceCompatibility,
            resolution_limit,
            bitrate_limit,
            remote_bitrate_limit: None,
            remote_connection: false,
            url,
            session,
            reporter,
            item: item.to_owned(),
            source,
            resume,
            audio_index,
            subtitle_index,
            external_subtitle,
        })
    }
}

fn sdr_url(
    base: &Url,
    item: &str,
    edition: &str,
    session: &str,
    path: &str,
    token: &str,
    playback: PlaybackOptions,
    resolution_limit: Option<VideoResolution>,
) -> Result<Url> {
    let codec = playback.transcode_codec;
    let same_id = |left: &str, right: &str| {
        left.eq_ignore_ascii_case(right)
            || uuid::Uuid::try_parse(left)
                .ok()
                .is_some_and(|id| uuid::Uuid::try_parse(right).ok() == Some(id))
    };
    let matches_item = |url: &Url| {
        let Some(path) = url.path().strip_prefix(base.path()) else {
            return false;
        };
        let segments: Vec<_> = path.split('/').collect();
        let [collection, id, file] = segments.as_slice() else {
            return false;
        };
        collection.eq_ignore_ascii_case("Videos")
            && file.eq_ignore_ascii_case("master.m3u8")
            && same_id(id, item)
    };
    // Jellyfin ordinarily supplies a root-relative path without the reverse proxy prefix.
    // Accept the proxy-prefixed form too, within the authenticated account's own base URL.
    let mut url = base
        .join(path.trim_start_matches('/'))
        .ok()
        .filter(&matches_item)
        .or_else(|| base.join(path).ok())
        .filter(|url| {
            url.origin() == base.origin()
                && matches_item(url)
                && url.username().is_empty()
                && url.password().is_none()
                && url.fragment().is_none()
        })
        .context("Jellyfin returned an unexpected SDR stream endpoint.")?;
    let mut offered = url
        .query_pairs()
        .filter(|(key, _)| key.eq_ignore_ascii_case("VideoCodec"));
    ensure!(
        offered.next().is_some_and(|(_, value)| {
            value.eq_ignore_ascii_case(codec.jellyfin_name())
                || (codec == TranscodeCodec::H265 && value.eq_ignore_ascii_case("h265"))
        }) && offered.next().is_none(),
        "Jellyfin did not offer a {} SDR stream.",
        codec.label()
    );
    if codec == TranscodeCodec::H265 {
        let mut containers = url
            .query_pairs()
            .filter(|(key, _)| key.eq_ignore_ascii_case("SegmentContainer"));
        let container = containers.next();
        ensure!(
            container
                .as_ref()
                .is_none_or(|(_, value)| value.eq_ignore_ascii_case(HLS_SEGMENT_CONTAINER))
                && containers.next().is_none(),
            "Jellyfin did not offer MPEG-TS for the H.265 stream."
        );
        if container.is_none() {
            url.query_pairs_mut()
                .append_pair("SegmentContainer", HLS_SEGMENT_CONTAINER);
        }
    }
    ensure!(
        url.query_pairs().all(|(key, value)| {
            (!key.eq_ignore_ascii_case("MediaSourceId") || same_id(&value, edition))
                && (!key.eq_ignore_ascii_case("PlaySessionId") || same_id(&value, session))
        }),
        "Jellyfin returned a stream for a different edition or playback session."
    );
    if let Some(limit) = playback.policy.bitrate_limit() {
        verify_bitrate(&url, limit)?;
    }
    if let Some(limit) = resolution_limit {
        cap_resolution(&mut url, limit)?;
    }
    let options: Vec<_> = url
        .query_pairs()
        .into_owned()
        .filter(|(key, _)| {
            ![
                "api_key",
                MEDIA_AUTH_QUERY,
                "AllowVideoStreamCopy",
                "AllowAudioStreamCopy",
                "VideoCodec",
                "MediaSourceId",
                "PlaySessionId",
            ]
            .iter()
            .any(|name| key.eq_ignore_ascii_case(name))
        })
        .collect();
    url.query_pairs_mut()
        .clear()
        .extend_pairs(options)
        .extend_pairs([
            ("VideoCodec", codec.jellyfin_name()),
            ("AllowVideoStreamCopy", "false"),
            ("AllowAudioStreamCopy", "false"),
            ("MediaSourceId", edition),
            ("PlaySessionId", session),
            (MEDIA_AUTH_QUERY, token),
        ]);
    Ok(url)
}

fn cap_resolution(url: &mut Url, limit: VideoResolution) -> Result<()> {
    let mut retained = Vec::new();
    let mut width: Option<u32> = None;
    let mut height: Option<u32> = None;
    for (key, value) in url.query_pairs() {
        let dimension = if key.eq_ignore_ascii_case("MaxWidth") {
            &mut width
        } else if key.eq_ignore_ascii_case("MaxHeight") {
            &mut height
        } else {
            retained.push((key.into_owned(), value.into_owned()));
            continue;
        };
        ensure!(
            dimension.is_none(),
            "Jellyfin returned conflicting video dimensions."
        );
        *dimension = Some(
            value
                .parse()
                .context("Jellyfin returned an invalid video dimension.")?,
        );
    }
    // Retain tighter server caps. Explicitly supply the limits for an older server
    // that omits the profile conditions from the returned HLS URL.
    let capped = |offered: Option<u32>, limit: NonZeroU32| {
        offered
            .filter(|value| *value > 0)
            .unwrap_or(limit.get())
            .min(limit.get())
            .to_string()
    };
    url.query_pairs_mut()
        .clear()
        .extend_pairs(retained)
        .append_pair("MaxWidth", &capped(width, limit.width))
        .append_pair("MaxHeight", &capped(height, limit.height));
    Ok(())
}

fn verify_bitrate(url: &Url, limit: NonZeroU32) -> Result<()> {
    let bitrate = |key: &str| -> Result<Option<u32>> {
        let mut values = url
            .query_pairs()
            .filter(|(candidate, _)| candidate.eq_ignore_ascii_case(key))
            .map(|(_, value)| value.parse());
        let value = values.next().transpose()?;
        ensure!(
            values.next().is_none(),
            "Jellyfin returned conflicting bitrates."
        );
        Ok(value)
    };
    let video = bitrate("VideoBitrate")?
        .filter(|value| *value > 0)
        .context("Jellyfin did not supply a video bitrate for this stream.")?;
    let audio = bitrate("AudioBitrate")?.unwrap_or(0);
    ensure!(
        u64::from(video) + u64::from(audio) <= u64::from(limit.get()),
        "Jellyfin could not meet the selected bitrate limit."
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capped_stream_counts_video_and_audio_and_rejects_ambiguous_bitrates() -> Result<()> {
        let cap = NonZeroU32::new(500_000).unwrap();
        let url = |query: &str| {
            Url::parse(&format!(
                "https://media.example/videos/id/master.m3u8?{query}"
            ))
        };
        verify_bitrate(&url("VideoBitRate=372000&AudioBitRate=128000")?, cap)?;
        verify_bitrate(&url("VideoBitRate=500000")?, cap)?;
        assert!(verify_bitrate(&url("VideoBitRate=500000&AudioBitRate=128000")?, cap).is_err());
        assert!(verify_bitrate(&url("VideoBitRate=100000&videobitrate=600000")?, cap).is_err());
        assert!(verify_bitrate(&url("AudioBitRate=128000")?, cap).is_err());
        Ok(())
    }

    #[test]
    fn sdr_endpoint_matches_the_jellyfin_item_across_guid_formats() -> Result<()> {
        let base = Url::parse("https://media.example/jellyfin/")?;
        let item = "75b839f6c6972c625fa330c1638e975d";
        let resolve = |item: &str, path: &str| {
            sdr_url(
                &base,
                item,
                "cut",
                "session",
                path,
                "fixture-secret",
                PlaybackOptions::default(),
                None,
            )
        };
        let path = "/videos/75b839f6-c697-2c62-5fa3-30c1638e975d/master.m3u8?VideoCodec=h264&ApiKey=returned&allowVideoStreamCopy=true";
        for candidate in [path.to_owned(), format!("/jellyfin{path}")] {
            let resolved = resolve(item, &candidate)?;
            assert!(resolved.path().starts_with("/jellyfin/videos/"));
            let query: HashMap<_, _> = resolved.query_pairs().into_owned().collect();
            assert_eq!(
                query.get(MEDIA_AUTH_QUERY).map(String::as_str),
                Some("fixture-secret")
            );
            assert_eq!(
                query.get("AllowVideoStreamCopy").map(String::as_str),
                Some("false")
            );
            assert!(!query.contains_key("api_key"));
        }
        assert!(resolve(item, &format!("https://other.example/jellyfin{path}")).is_err());
        assert!(resolve("a-different-title", path).is_err());
        assert!(resolve(item, &format!("{path}&PlaySessionId=other")).is_err());
        Ok(())
    }
    #[test]
    fn hevc_sdr_uses_mpeg_ts_segments() -> Result<()> {
        let base = Url::parse("https://media.example/")?;
        let resolve = |path: &str| {
            sdr_url(
                &base,
                "id",
                "cut",
                "session",
                path,
                "fixture-secret",
                PlaybackOptions {
                    transcode_codec: TranscodeCodec::H265,
                    ..Default::default()
                },
                None,
            )
        };
        let path = "/Videos/id/master.m3u8?VideoCodec=hevc";
        let explicit = format!("{path}&SegmentContainer=ts");
        for path in [path, &explicit] {
            let url = resolve(path)?;
            assert_eq!(
                url.query_pairs()
                    .filter(|(key, _)| key == "SegmentContainer")
                    .map(|(_, value)| value)
                    .collect::<Vec<_>>(),
                vec!["ts"]
            );
        }
        assert!(resolve(&format!("{path}&SegmentContainer=mp4")).is_err());
        assert!(resolve(&format!("{explicit}&SegmentContainer=mp4")).is_err());
        Ok(())
    }
}
