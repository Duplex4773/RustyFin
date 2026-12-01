use super::*;
use std::path::PathBuf;

#[derive(Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct MediaChoice {
    pub source: Option<String>,
    pub audio: Option<i32>,
    /// A negative index explicitly disables subtitles. An absent value follows Jellyfin.
    pub subtitle: Option<i32>,
}

/// A stream that can be selected in an edition. External audio is excluded from
/// original-file playback. A host can apply renderer-specific subtitle limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectableTrack {
    Audio(i32),
    Subtitle(i32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubtitleChoice {
    Default,
    Off,
    Track(i32),
}

impl SubtitleChoice {
    pub fn saved_index(self) -> Option<i32> {
        match self {
            Self::Default => None,
            Self::Off => Some(-1),
            Self::Track(index) => Some(index),
        }
    }
}

impl Stream {
    pub fn selection(&self) -> Option<SelectableTrack> {
        let index = self.index?;
        match self.kind.as_str() {
            "Audio" if !self.is_external => Some(SelectableTrack::Audio(index)),
            "Subtitle" => Some(SelectableTrack::Subtitle(index)),
            _ => None,
        }
    }
}

impl Item {
    pub fn editions(&self) -> &[Source] {
        self.media_sources.as_deref().unwrap_or_default()
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct Chapter {
    pub image_tag: Option<String>,
    pub name: Option<String>,
    pub start_position_ticks: u64,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct Segment {
    #[serde(rename = "Type")]
    pub kind: String,
    pub start_ticks: u64,
    pub end_ticks: u64,
}
impl Segment {
    pub fn active(&self, seconds: f64) -> bool {
        let at = crate::timeline::ticks_from_seconds(seconds);
        self.start_ticks <= at && at < self.end_ticks
    }
}
impl Stream {
    pub fn spatial_audio(&self) -> Option<String> {
        let spatial = match self.audio_spatial_format.as_deref() {
            Some("DolbyAtmos") => "Dolby Atmos",
            Some("DTSX") => "DTS:X",
            _ => {
                let mentions = |name: &str| {
                    self.profile
                        .iter()
                        .chain(&self.display_title)
                        .any(|value| value.to_ascii_lowercase().contains(name))
                };
                if mentions("atmos") {
                    "Dolby Atmos"
                } else if mentions("dts:x") {
                    "DTS:X"
                } else {
                    return None;
                }
            }
        };
        Some(spatial.into())
    }

    pub fn frame_rate(&self) -> Option<f64> {
        self.average_frame_rate
            .filter(|f| (1.0..=240.0).contains(f))
            .or_else(|| self.real_frame_rate.filter(|f| (1.0..=240.0).contains(f)))
    }

    pub fn bitmap_subtitle(&self) -> bool {
        self.kind == "Subtitle"
            && (self.is_text_subtitle_stream == Some(false)
                || self.codec.as_deref().is_some_and(|codec| {
                    matches!(
                        codec.to_ascii_lowercase().as_str(),
                        "hdmv_pgs_subtitle"
                            | "pgssub"
                            | "pgs"
                            | "dvd_subtitle"
                            | "dvdsub"
                            | "vobsub"
                            | "dvb_subtitle"
                            | "dvbsub"
                            | "xsub"
                    )
                }))
    }

    pub fn label(&self) -> String {
        if let Some(name) = &self.display_title {
            return name.clone();
        }
        let parts = [
            self.title.clone(),
            self.language.clone(),
            self.codec.as_ref().map(|s| s.to_uppercase()),
            self.channels.map(|c| format!("{c} ch")),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>();
        if parts.is_empty() {
            self.kind.clone()
        } else {
            parts.join(" · ")
        }
    }
}
impl Source {
    pub fn estimated_bitrate(&self) -> Option<u64> {
        self.bitrate.filter(|&rate| rate > 0).or_else(|| {
            let size = self.size.filter(|&size| size > 0)?;
            let ticks = self.run_time_ticks.filter(|&ticks| ticks > 0)?;
            Some((size as f64 * 8. / crate::timeline::seconds_from_ticks(ticks)).ceil() as u64)
        })
    }

    pub fn has_hdr_video(&self) -> bool {
        self.media_streams.iter().flatten().any(|stream| {
            stream.kind == "Video"
                && !stream.is_attached_pic
                && (stream.range().is_some_and(|range| {
                    range.starts_with("HDR") || matches!(range.as_str(), "DV" | "HLG" | "PQ")
                }) || stream.color_transfer.as_deref().is_some_and(|transfer| {
                    ["smpte2084", "arib-std-b67"]
                        .iter()
                        .any(|known| transfer.eq_ignore_ascii_case(known))
                }))
        })
    }

    pub fn frame_rate(&self) -> Option<f64> {
        self.media_streams
            .as_ref()?
            .iter()
            .filter(|s| s.kind == "Video")
            .find_map(Stream::frame_rate)
    }
    pub fn selected_audio(&self, desired: Option<i32>) -> Result<Option<&Stream>> {
        let mut tracks = self
            .media_streams
            .iter()
            .flatten()
            .filter(|s| s.kind == "Audio" && !s.is_external);
        match desired {
            Some(index) => {
                Ok(Some(tracks.find(|s| s.index == Some(index)).context(
                    "This audio track is unavailable in the selected file.",
                )?))
            }
            None => Ok(tracks.min_by_key(|s| {
                let server_default = self.default_audio_stream_index.is_some()
                    && s.index == self.default_audio_stream_index;
                (!server_default, !s.is_default)
            })),
        }
    }
    pub fn subtitle_track(&self, index: i32) -> Option<&Stream> {
        if index < 0 {
            return None;
        }
        self.media_streams
            .iter()
            .flatten()
            .find(|s| s.kind == "Subtitle" && s.index == Some(index))
    }
    pub fn name(&self) -> String {
        self.name
            .clone()
            .filter(|s| !s.is_empty())
            .or_else(|| {
                self.path
                    .as_ref()?
                    .rsplit(['/', '\\'])
                    .next()
                    .map(str::to_owned)
            })
            .unwrap_or_else(|| self.container.clone().unwrap_or_else(|| "Original".into()))
    }
}
impl Item {
    pub fn badges(&self) -> Vec<String> {
        let streams = self
            .media_streams
            .as_deref()
            .or_else(|| {
                self.media_sources
                    .as_ref()?
                    .first()?
                    .media_streams
                    .as_deref()
            })
            .unwrap_or_default();
        let mut labels = Vec::new();
        if let Some(v) = streams.iter().find(|s| s.kind == "Video") {
            if let (Some(width), Some(height)) = (v.width, v.height) {
                labels.push(if width >= 7000 {
                    "8K".into()
                } else if width >= 3800 {
                    "4K".into()
                } else if width >= 1900 {
                    "1080p".into()
                } else {
                    format!("{height}p")
                });
            }
            if v.dv_profile.is_some()
                || v.video_range_type
                    .as_deref()
                    .is_some_and(|v| v.starts_with("DOVI"))
            {
                labels.push("Dolby Vision".into());
            } else if let Some(range) = &v.video_range_type
                && !matches!(range.as_str(), "SDR" | "Unknown")
            {
                labels.push(range.replace("Plus", "+"));
            }
        }
        if let Some(a) = streams.iter().find(|s| s.kind == "Audio")
            && let Some(codec) = &a.codec
        {
            labels.push(if a.label().to_ascii_lowercase().contains("atmos") {
                "Atmos".into()
            } else {
                codec.to_uppercase()
            });
        }
        labels
    }
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct Lyric {
    pub start: Option<u64>,
    pub text: String,
}
impl Server {
    pub fn profile_path(&self) -> Result<PathBuf> {
        let a = self.account.as_ref().context("Sign in first.")?;
        Ok(self
            .config
            .storage
            .account_path(self.base.as_str(), &a.user))
    }
    pub fn item(&self, id: &str) -> Result<Item> {
        let mut item = read(
            self.get(&["Items", id])
                .query(&[("userId", self.user_id()?)]),
        )?;
        self.identify_items(std::slice::from_mut(&mut item));
        Ok(item)
    }
    pub fn segments(&self, id: &str) -> Result<Vec<Segment>> {
        #[derive(Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct Segments {
            items: Vec<Segment>,
        }
        let response = self
            .get(&["MediaSegments", id])
            .send()
            .map_err(|e| e.without_url())?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(vec![]);
        }
        Ok(response
            .error_for_status()?
            .json::<Segments>()?
            .items
            .into_iter()
            .filter(|s| {
                s.end_ticks > s.start_ticks
                    && matches!(
                        s.kind.as_str(),
                        "Intro" | "Outro" | "Recap" | "Preview" | "Commercial"
                    )
            })
            .collect())
    }
    fn subtitle_path<'a>(
        &self,
        item: &'a str,
        source: &'a str,
        index: &'a str,
        file: &'a str,
    ) -> [&'a str; 7] {
        ["Videos", item, source, "Subtitles", index, "0", file]
    }
    pub fn subtitle_url(&self, item: &str, source: &str, stream: &Stream) -> Result<Url> {
        let mut url = self.base.clone();
        let format = match stream.codec.as_deref() {
            Some("ass" | "ssa") => "ass",
            Some("subrip" | "srt") => "srt",
            Some("webvtt" | "vtt") => "vtt",
            _ if stream.is_text_subtitle_stream == Some(true) => "vtt",
            _ => bail!("Unsupported external subtitle format."),
        };
        let index = stream
            .index
            .context("Subtitle stream index is missing.")?
            .to_string();
        url.path_segments_mut()
            .unwrap()
            .pop_if_empty()
            .extend(self.subtitle_path(item, source, &index, &format!("Stream.{format}")));
        url.query_pairs_mut().append_pair(
            MEDIA_AUTH_QUERY,
            &self.account.as_ref().context("Sign in first.")?.token,
        );
        Ok(url)
    }
    pub fn captions(&self, item: &str, source: &str, index: i32) -> Result<String> {
        self.read_captions(item, source, index, "Stream.vtt")
    }

    pub fn playback_captions(&self, item: &str, source: &str, track: &Stream) -> Result<String> {
        let index = track.index.context("Subtitle stream index is missing.")?;
        if matches!(track.codec.as_deref(), Some("subrip" | "srt")) {
            // Jellyfin can serve SubRip in its original format without converting it.
            match self.read_captions(item, source, index, "Stream.srt") {
                Err(error)
                    if error.downcast_ref::<reqwest::Error>().is_some_and(|e| {
                        e.status()
                            .is_some_and(|status| matches!(status.as_u16(), 400 | 404 | 415 | 500))
                    }) => {}
                result => return result,
            }
        }
        self.captions(item, source, index)
    }

    fn read_captions(&self, item: &str, source: &str, index: i32, file: &str) -> Result<String> {
        use std::io::Read;
        let response = self
            .get(&self.subtitle_path(item, source, &index.to_string(), file))
            // Extracting embedded subtitles can take longer than a metadata request.
            .timeout(Duration::from_secs(90))
            .send()
            .and_then(|r| r.error_for_status())
            .map_err(|e| e.without_url())?;
        let mut content = String::new();
        response
            .take(16 * 1024 * 1024 + 1)
            .read_to_string(&mut content)?;
        ensure!(
            content.len() <= 16 * 1024 * 1024,
            "Subtitle file is too large."
        );
        Ok(content)
    }
    pub fn next_episode(&self, item: &Item) -> Result<Option<Item>> {
        let Some(series) = &item.series_id else {
            return Ok(None);
        };
        let mut p: Page = read(self.get(&["Shows", series, "Episodes"]).query(&[
            ("userId", self.user_id()?),
            ("startItemId", &item.id),
            ("isMissing", "false"),
            ("limit", "2"),
            ("fields", "Overview,Genres"),
        ]))?;
        self.identify_items(&mut p.items);
        Ok(p.items
            .windows(2)
            .find(|w| w[0].id == item.id)
            .map(|w| w[1].clone()))
    }

    pub fn episode_neighbors(&self, item: &Item) -> Result<(Option<Item>, Option<Item>)> {
        let Some(series) = &item.series_id else {
            return Ok((None, None));
        };
        let mut page: Page = read(self.get(&["Shows", series, "Episodes"]).query(&[
            ("userId", self.user_id()?),
            ("adjacentTo", &item.id),
            ("isMissing", "false"),
            ("fields", "Overview,Genres"),
        ]))?;
        self.identify_items(&mut page.items);
        let Some(at) = page.items.iter().position(|episode| episode.id == item.id) else {
            return Ok((None, self.next_episode(item)?));
        };
        Ok((
            at.checked_sub(1)
                .and_then(|index| page.items.get(index))
                .cloned(),
            page.items.get(at + 1).cloned(),
        ))
    }
    pub fn lyrics(&self, id: &str) -> Result<Vec<Lyric>> {
        #[derive(Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct Lyrics {
            lyrics: Vec<Lyric>,
        }
        Ok(read::<Lyrics>(self.get(&["Audio", id, "Lyrics"]))?.lyrics)
    }
    pub fn extras(&self, item: &Item, kind: ExtraKind) -> Result<Vec<Item>> {
        let mut items = read::<Vec<Item>>(
            self.get(&["Items", &item.id, kind.endpoint()])
                .query(&[("userId", self.user_id()?)]),
        )?;
        self.identify_items(&mut items);
        Ok(items)
    }
}

#[derive(Clone, Copy)]
pub enum ExtraKind {
    Trailers,
    SpecialFeatures,
}

impl ExtraKind {
    pub const ALL: [Self; 2] = [Self::Trailers, Self::SpecialFeatures];

    pub fn count(self, item: &Item) -> u32 {
        match self {
            Self::Trailers => item.local_trailer_count,
            Self::SpecialFeatures => item.special_feature_count,
        }
        .unwrap_or_default()
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Trailers => "trailers",
            Self::SpecialFeatures => "special features",
        }
    }

    fn endpoint(self) -> &'static str {
        match self {
            Self::Trailers => "LocalTrailers",
            Self::SpecialFeatures => "SpecialFeatures",
        }
    }
}
