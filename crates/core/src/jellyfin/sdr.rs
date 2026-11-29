use super::*;

/// The server's SDR stream and reporting session for the same item and edition.
/// Renderer URLs carry credentials and must stay out of logs and views.
pub struct SdrPlayback {
    pub url: Url,
    pub session: String,
    pub reporter: PlaybackReporter,
    pub external_subtitle: Option<Url>,
}

impl OriginalPlayback {
    /// Explicitly negotiate a server SDR fallback using this file's authenticated account.
    pub fn request_server_sdr(&self) -> Result<SdrPlayback> {
        ensure!(
            self.seekable && !self.audio_only,
            "This source cannot use Jellyfin SDR playback."
        );
        let mut reporter = self
            .reporter
            .clone()
            .context("This offline file needs a local renderer with Dolby Vision reshaping.")?;
        let server = &reporter.server;
        let account = server
            .account
            .as_ref()
            .context("Sign in before playback.")?;
        let (item, edition, _) = &reporter.ids;
        let burn_subtitle = self
            .subtitle_track
            .as_ref()
            .is_some_and(Stream::bitmap_subtitle);
        let external_subtitle = self
            .subtitle_track
            .as_ref()
            .filter(|_| !burn_subtitle)
            .map(|track| server.subtitle_url(item, edition, track))
            .transpose()?;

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
        let info: Negotiation = read(server.post(&["Items", item, "PlaybackInfo"]).json(&json!({
            "UserId": account.user, "MediaSourceId": edition, "StartTimeTicks": 0,
            "AudioStreamIndex": self.audio_index,
            "SubtitleStreamIndex": self.subtitle_index.filter(|_| burn_subtitle).unwrap_or(-1),
            "AlwaysBurnInSubtitleWhenTranscoding": burn_subtitle,
            "EnableDirectPlay": false, "EnableDirectStream": false, "EnableTranscoding": true,
            "AllowVideoStreamCopy": false, "AllowAudioStreamCopy": false,
            "MaxStreamingBitrate": i32::MAX,
            "DeviceProfile": {
                "Name": "RustyFin SDR", "MaxStreamingBitrate": i32::MAX,
                "DirectPlayProfiles": [],
                "TranscodingProfiles": [{"Type": "Video", "Context": "Streaming", "Protocol": "hls",
                    "Container": "ts", "VideoCodec": "h264", "AudioCodec": "aac"}],
                "CodecProfiles": [{"Type": "Video", "Codec": "h264", "Conditions": [
                    {"Property": "VideoRangeType", "Condition": "Equals", "Value": "SDR", "IsRequired": true}
                ]}]
            }
        }))).context("Jellyfin could not negotiate an SDR stream.")?;
        let session = info
            .play_session_id
            .filter(|id| !id.is_empty())
            .context("Jellyfin did not open an SDR playback session.")?;
        let path = info
            .media_sources
            .into_iter()
            .find(|s| &s.id == edition && s.supports_transcoding)
            .and_then(|s| s.transcoding_url)
            .context("Jellyfin did not offer SDR transcoding for this edition.")?;
        let url = sdr_url(&server.base, item, &path, &account.token)?;
        reporter.ids.2 = session.clone();
        reporter.transcoded = true;
        Ok(SdrPlayback {
            url,
            session,
            reporter,
            external_subtitle,
        })
    }
}

fn sdr_url(base: &Url, item: &str, path: &str, token: &str) -> Result<Url> {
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
            && (id.eq_ignore_ascii_case(item)
                || uuid::Uuid::try_parse(item)
                    .ok()
                    .is_some_and(|item| uuid::Uuid::try_parse(id).ok() == Some(item)))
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
    ensure!(
        url.query_pairs()
            .any(|(k, v)| k.eq_ignore_ascii_case("VideoCodec") && v.eq_ignore_ascii_case("h264")),
        "Jellyfin did not offer an H.264 SDR stream."
    );
    let options: Vec<_> = url
        .query_pairs()
        .into_owned()
        .filter(|(key, _)| {
            ![
                "api_key",
                "ApiKey",
                "AllowVideoStreamCopy",
                "AllowAudioStreamCopy",
                "VideoCodec",
            ]
            .iter()
            .any(|name| key.eq_ignore_ascii_case(name))
        })
        .collect();
    url.query_pairs_mut()
        .clear()
        .extend_pairs(options)
        .extend_pairs([
            ("VideoCodec", "h264"),
            ("AllowVideoStreamCopy", "false"),
            ("AllowAudioStreamCopy", "false"),
            ("api_key", token),
        ]);
    Ok(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sdr_endpoint_matches_the_jellyfin_item_across_guid_formats() -> Result<()> {
        let base = Url::parse("https://media.example/jellyfin/")?;
        let item = "75b839f6c6972c625fa330c1638e975d";
        let path = "/videos/75b839f6-c697-2c62-5fa3-30c1638e975d/master.m3u8?VideoCodec=h264&ApiKey=returned&allowVideoStreamCopy=true";
        for candidate in [path.to_owned(), format!("/jellyfin{path}")] {
            let resolved = sdr_url(&base, item, &candidate, "fixture-secret")?;
            assert!(resolved.path().starts_with("/jellyfin/videos/"));
            let query: HashMap<_, _> = resolved.query_pairs().into_owned().collect();
            assert_eq!(
                query.get("api_key").map(String::as_str),
                Some("fixture-secret")
            );
            assert_eq!(
                query.get("AllowVideoStreamCopy").map(String::as_str),
                Some("false")
            );
            assert!(!query.contains_key("ApiKey"));
        }
        assert!(
            sdr_url(
                &base,
                item,
                &format!("https://other.example/jellyfin{path}"),
                "fixture-secret"
            )
            .is_err()
        );
        assert!(sdr_url(&base, "a-different-title", path, "fixture-secret").is_err());
        Ok(())
    }
}
