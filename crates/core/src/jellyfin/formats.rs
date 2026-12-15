use super::*;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

impl Stream {
    pub fn is_dolby_vision(&self) -> bool {
        let range = self
            .video_range_type
            .as_deref()
            .unwrap_or("")
            .to_ascii_uppercase();
        let tag = self.codec_tag.as_deref().unwrap_or("").to_ascii_lowercase();
        range.starts_with("DOVI")
            || self.dv_profile.is_some()
            || self.dv_version_major.is_some()
            || ["dvhe", "dvh1", "dvav", "dva1", "dav1"]
                .iter()
                .any(|prefix| tag.starts_with(prefix))
            || self.rpu_present_flag == Some(1)
            || self.el_present_flag == Some(1)
    }

    fn resolution(&self) -> Option<String> {
        let width = self.width.unwrap_or(0);
        let height = self.height.unwrap_or(0);
        resolution_label(width, height, self.is_interlaced == Some(true))
    }

    pub fn range(&self) -> Option<String> {
        if self.is_dolby_vision() {
            return Some("DV".into());
        }
        let range = [&self.video_range_type, &self.video_range]
            .into_iter()
            .flatten()
            .map(|s| s.trim())
            .find(|s| !s.is_empty() && !s.eq_ignore_ascii_case("unknown"))?;
        Some(match range.to_ascii_uppercase().as_str() {
            "HDR10PLUS" | "HDR10+" => "HDR10+".into(),
            "DOLBYVISION" | "DOLBY VISION" => "DV".into(),
            other => other.to_owned(),
        })
    }

    pub fn codec_name(&self) -> Option<String> {
        let codec = self.codec.as_ref()?.trim().to_ascii_uppercase();
        match codec.as_str() {
            "" | "UNKNOWN" => None,
            "H264" | "H.264" | "AVC1" => Some("AVC".into()),
            "H265" | "H.265" | "HEV1" | "HVC1" => Some("HEVC".into()),
            "AV01" => Some("AV1".into()),
            _ => Some(codec),
        }
    }
}

/// Compact label for the encoded dimensions of a video stream.
pub fn resolution_label(width: u32, height: u32, interlaced: bool) -> Option<String> {
    // Width also identifies cinema crops such as 3840 × 1600.
    let scan = if interlaced { 'i' } else { 'p' };
    if width >= 7600 || height >= 4320 {
        Some("8K".into())
    } else if width >= 3800 || height >= 2160 {
        Some("4K".into())
    } else if height >= 1440 {
        Some(format!("{height}{scan}"))
    } else if width >= 1900 || height == 1080 {
        Some(format!("1080{scan}"))
    } else if (width == 1280 && height <= 720) || height == 720 {
        Some(format!("720{scan}"))
    } else if height > 0 {
        Some(format!("{height}{scan}"))
    } else {
        None
    }
}

/// One reported video stream. Missing fields are never borrowed from another
/// edition or episode when grouping technical badges.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct EpisodeFormat {
    pub resolution: Option<String>,
    pub range: Option<String>,
    pub codec: Option<String>,
}

type EpisodeGroups = BTreeMap<EpisodeFormat, BTreeSet<(u32, u32)>>;

#[derive(Clone, Default, PartialEq, Eq)]
pub struct Formats {
    fields: [BTreeSet<String>; 3],
    // Only label an entire group with a value when all files report that field.
    partial: [bool; 3],
    // Card renderers clone summaries every frame. Share the per-series index.
    episodes: Option<Arc<EpisodeGroups>>,
    unnumbered: bool,
}

impl Formats {
    pub fn from_streams(streams: &[Stream], audio_only: bool) -> Self {
        let video = streams
            .iter()
            .find(|s| s.kind == "Video" && !audio_only && !s.is_attached_pic);
        let audio = streams.iter().find(|s| s.kind == "Audio");
        let values = [
            video.and_then(Stream::resolution),
            video.and_then(Stream::range),
            video
                .or_else(|| audio.filter(|_| audio_only))
                .and_then(Stream::codec_name),
        ];
        Self {
            partial: values.each_ref().map(Option::is_none),
            fields: values.map(|v| v.into_iter().collect()),
            ..Default::default()
        }
    }

    /// Include one actual rendition in a single series or season. A file
    /// with no metadata is still a known episode, with an unknown format.
    pub fn merge_episode(&mut self, item: &Item, file: Self) {
        if item.kind == "Episode" {
            if let (Some(season), Some(number)) = (item.parent_index_number, item.index_number)
                && !file.mixed()
            {
                let field = |i: usize| file.fields[i].first().filter(|_| !file.partial[i]).cloned();
                let key = EpisodeFormat {
                    resolution: field(0),
                    range: field(1),
                    codec: field(2),
                };
                Arc::make_mut(self.episodes.get_or_insert_with(Default::default))
                    .entry(key)
                    .or_default()
                    .insert((season, number));
            } else {
                self.unnumbered = true;
            }
        }
        self.merge(file);
    }

    /// Distinct season/episode numbers for each actual format. Alternate
    /// editions may put a number in more than one group.
    pub fn episode_formats(&self) -> impl Iterator<Item = (&EpisodeFormat, &BTreeSet<(u32, u32)>)> {
        self.episodes.iter().flat_map(|groups| groups.iter())
    }

    pub fn has_unnumbered_episodes(&self) -> bool {
        self.unnumbered
    }

    pub fn merge(&mut self, other: Self) {
        self.unnumbered |= other.unnumbered;
        if let Some(groups) = other.episodes {
            if let Some(existing) = &mut self.episodes {
                let existing = Arc::make_mut(existing);
                for (key, numbers) in Arc::unwrap_or_clone(groups) {
                    existing.entry(key).or_default().extend(numbers);
                }
            } else {
                self.episodes = Some(groups);
            }
        }
        for (i, values) in other.fields.into_iter().enumerate() {
            self.fields[i].extend(values);
            self.partial[i] |= other.partial[i];
        }
    }

    pub fn mixed(&self) -> bool {
        self.fields.iter().any(|v| v.len() > 1)
    }

    pub fn labels(&self) -> impl Iterator<Item = &str> {
        self.fields
            .iter()
            .zip(self.partial)
            .filter(|(_, partial)| !partial)
            .filter_map(|(values, _)| values.first().map(String::as_str))
    }

    pub fn details(&self) -> impl Iterator<Item = (&'static str, String)> + '_ {
        ["Resolution", "Range", "Codec"]
            .into_iter()
            .enumerate()
            .filter_map(|(i, name)| {
                let values = &self.fields[i];
                if values.is_empty() {
                    return None;
                }
                let mut text = values
                    .iter()
                    .map(|s| {
                        if s == "DV" {
                            "Dolby Vision"
                        } else {
                            s.as_str()
                        }
                    })
                    .collect::<Vec<_>>();
                if self.partial[i] {
                    text.push("Unknown");
                }
                Some((name, text.join(" / ")))
            })
    }
}

pub fn bitrate_label(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.1} Mb/s", n as f64 / 1_000_000.)
    } else {
        format!("{} kb/s", (n + 500) / 1000)
    }
}

impl Item {
    pub fn format_group(&self) -> bool {
        matches!(
            self.kind.as_str(),
            "Series" | "Season" | "BoxSet" | "Playlist" | "MusicAlbum"
        )
    }

    pub fn detail_source(&self, selected: Option<&str>) -> Option<&Source> {
        let sources = self.media_sources.as_deref().unwrap_or_default();
        match selected {
            Some(id) => sources.iter().find(|s| s.id == id),
            None => sources
                .iter()
                .find(|s| s.supports_direct_play)
                .or_else(|| sources.first()),
        }
    }

    pub fn file_formats(&self, selected: Option<&str>) -> Formats {
        let sources = self.media_sources.as_deref().unwrap_or_default();
        let source = self.detail_source(selected);
        let streams = source
            .and_then(|s| s.media_streams.as_deref())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                let is_default = source
                    .zip(sources.first())
                    .is_some_and(|(s, first)| s.id == first.id);
                if sources.is_empty() && selected.is_none() || is_default {
                    self.media_streams.as_deref()
                } else {
                    None
                }
            });
        Formats::from_streams(streams.unwrap_or_default(), self.kind == "Audio")
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct Key(Vec<(Option<String>, String, Option<String>)>);

impl Key {
    fn for_item(item: &Item) -> Self {
        Self(
            std::iter::once(item)
                .chain(&item.copies)
                .map(|i| {
                    (
                        i.origin.clone(),
                        i.id.clone(),
                        i.date_last_media_added.clone(),
                    )
                })
                .collect(),
        )
    }
}

fn needs_summary(item: &Item) -> bool {
    item.showcase_source.is_none()
        && (item.format_group()
            || !item.copies.is_empty()
            || item.media_sources.as_ref().is_some_and(|v| v.len() > 1))
}

/// Deduplicate and limit requests for grouped card formats across catalog views.
#[derive(Default)]
pub struct FormatCatalog {
    entries: std::collections::HashMap<Key, Option<Formats>>,
    pending: usize,
    generation: u64,
}

pub struct FormatRequest {
    key: Key,
    generation: u64,
}

impl FormatCatalog {
    pub fn has_capacity(&self) -> bool {
        self.pending < 2
    }

    pub fn loading(&self) -> bool {
        self.pending > 0
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.pending = 0;
        self.generation += 1;
    }

    pub fn for_item(&self, item: &Item) -> Option<Formats> {
        if needs_summary(item) {
            self.entries.get(&Key::for_item(item))?.clone()
        } else {
            Some(item.file_formats(item.showcase_source.as_deref()))
        }
    }

    pub fn begin(&mut self, item: &Item) -> Option<FormatRequest> {
        if !self.has_capacity() || !needs_summary(item) {
            return None;
        }
        let key = Key::for_item(item);
        if self.entries.contains_key(&key) {
            return None;
        }
        self.entries.insert(key.clone(), None);
        self.pending += 1;
        Some(FormatRequest {
            key,
            generation: self.generation,
        })
    }

    /// Ignore results from requests launched before a refresh.
    pub fn complete(&mut self, request: FormatRequest, summary: Result<Formats>) -> bool {
        if self.generation != request.generation {
            return false;
        }
        self.pending -= 1;
        self.entries
            .insert(request.key, Some(summary.unwrap_or_default()));
        true
    }
}

impl Formats {
    /// Summarise the copies that answered. A failed account cannot supply
    /// badges or erase the results of another account that is still online.
    pub fn for_copies(copies: impl IntoIterator<Item = (Server, Item)>) -> Result<Self> {
        let mut summary = None;
        let mut failure = None;
        for (server, item) in copies {
            match server.card_formats(&item) {
                Ok(file) => summary.get_or_insert_with(Self::default).merge(file),
                Err(error) => failure = Some(error),
            }
        }
        match (summary, failure) {
            (Some(formats), _) => Ok(formats),
            (None, Some(error)) => Err(error),
            (None, None) => Ok(Self::default()),
        }
    }
}

impl Server {
    fn collect_file_formats(&self, item: &Item, summary: &mut Formats, series: bool) -> Result<()> {
        let selected = if item.media_sources.as_ref().is_some_and(|s| s.len() > 1) {
            crate::preferences::load::<MediaChoice>(&crate::preferences::item_path(
                &self.profile_path()?,
                &item.id,
            ))?
            .source
        } else {
            None
        };
        let mut include = |file| {
            if series {
                summary.merge_episode(item, file);
            } else {
                summary.merge(file);
            }
        };
        if selected.is_none()
            && let Some(editions) = item.media_sources.as_ref().filter(|v| v.len() > 1)
        {
            for edition in editions {
                include(item.file_formats(Some(&edition.id)));
            }
        } else {
            include(item.file_formats(selected.as_deref()));
        }
        Ok(())
    }

    pub fn card_formats(&self, item: &Item) -> Result<Formats> {
        let mut formats = Formats::default();
        if !item.format_group() {
            self.collect_file_formats(item, &mut formats, false)?;
            return Ok(formats);
        }
        let series = matches!(item.kind.as_str(), "Series" | "Season");
        let mut offset = 0;
        loop {
            let request = if item.kind == "Playlist" {
                self.get(&["Playlists", &item.id, "Items"])
            } else {
                self.get(&["Items"]).query(&[
                    ("parentId", item.id.as_str()),
                    ("recursive", "true"),
                    (
                        "includeItemTypes",
                        "Episode,Movie,Video,MusicVideo,Trailer,Audio",
                    ),
                ])
            };
            let page: Page = read(request.query(&[
                ("userId", self.user_id()?),
                ("fields", "MediaSources,MediaStreams"),
                ("enableImages", "false"),
                ("enableUserData", "false"),
                ("limit", "64"),
                ("startIndex", &offset.to_string()),
            ]))?;
            offset += page.items.len();
            for child in &page.items {
                if child.playable() {
                    self.collect_file_formats(child, &mut formats, series)?;
                }
            }
            if page.items.is_empty() || offset >= page.total_record_count {
                return Ok(formats);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn video(mut fields: serde_json::Value) -> Stream {
        fields["Type"] = json!("Video");
        serde_json::from_value(fields).unwrap()
    }

    #[test]
    fn poster_strip_ignores_audio_variants_and_bitrate() {
        let picture =
            video(json!({"Height":2160, "Codec":"hevc", "DvProfile":8, "BitRate":34_000_000}));
        let audio: Stream = serde_json::from_value(json!({"Type":"Audio", "Codec":"eac3",
            "Channels":6, "AudioSpatialFormat":"DolbyAtmos", "BitRate":768000}))
        .unwrap();
        let mut show = Formats::from_streams(&[picture, audio], false);
        show.merge(Formats::from_streams(
            &[video(
                json!({"Height":2160,"Codec":"hevc","DvProfile":8,"BitRate":22_000_000}),
            )],
            false,
        ));
        assert!(!show.mixed());
        assert_eq!(show.labels().collect::<Vec<_>>(), ["4K", "DV", "HEVC"]);
    }

    #[test]
    fn cropped_video_and_sdr_use_source_metadata() {
        let film = video(
            json!({"Width":3840,"Height":1600,"VideoRangeType":"DOVIWithHDR10","Codec":"h265"}),
        );
        assert_eq!(
            Formats::from_streams(&[film], false)
                .labels()
                .collect::<Vec<_>>(),
            ["4K", "DV", "HEVC"]
        );
        let tv = video(
            json!({"Width":1920,"Height":1080,"IsInterlaced":true,"VideoRangeType":"Unknown","VideoRange":"SDR","Codec":"h264"}),
        );
        assert_eq!(
            Formats::from_streams(&[tv], false)
                .labels()
                .collect::<Vec<_>>(),
            ["1080i", "SDR", "AVC"]
        );
    }

    #[test]
    fn mixed_series_collects_real_values_and_leaves_unknown_fields_unlabelled() {
        let file = |range: &str, codec: &str| {
            Formats::from_streams(
                &[video(
                    json!({"Height":2160,"VideoRangeType":range,"Codec":codec}),
                )],
                false,
            )
        };
        let mut show = file("HDR10Plus", "hevc");
        show.merge(file("HDR10+", "h265"));
        assert!(!show.mixed());
        show.merge(file("Unknown", "hevc"));
        assert_eq!(show.labels().collect::<Vec<_>>(), ["4K", "HEVC"]);
        show.merge(file("DOVI", "av01"));
        assert!(show.mixed());
        assert_eq!(
            show.details().collect::<Vec<_>>(),
            [
                ("Resolution", "4K".into()),
                ("Range", "Dolby Vision / HDR10+ / Unknown".into()),
                ("Codec", "AV1 / HEVC".into())
            ]
        );
    }

    #[test]
    fn episode_formats_preserve_pairs_editions_and_missing_metadata() {
        let episode = |s, e| {
            serde_json::from_value::<Item>(json!({
                "Id":"ep", "Name":"show", "Type":"Episode","ParentIndexNumber":s,"IndexNumber":e
            }))
            .unwrap()
        };
        let uhd = Formats::from_streams(
            &[video(json!({"Height":2160,"DvProfile":8,"Codec":"hevc"}))],
            false,
        );
        let hd = Formats::from_streams(
            &[video(
                json!({"Height":1080,"VideoRange":"SDR","Codec":"avc"}),
            )],
            false,
        );
        let mut show = Formats::default();
        show.merge_episode(&episode(1, 1), hd.clone());
        show.merge_episode(&episode(1, 1), uhd.clone());
        show.merge_episode(&episode(2, 1), uhd.clone());
        show.merge_episode(&episode(2, 2), Formats::default());
        let mut other = show.clone();
        other.merge_episode(&episode(2, 3), hd);
        other.merge_episode(&episode(1, 1), uhd);
        assert_eq!(show.episode_formats().count(), 3);
        let numbers = |f: &Formats, range: &str| {
            f.episode_formats()
                .find(|(key, _)| key.range.as_deref() == Some(range))
                .unwrap()
                .1
                .clone()
        };
        assert_eq!(numbers(&show, "SDR"), BTreeSet::from([(1, 1)]));
        show.merge(other);
        assert_eq!(numbers(&show, "SDR"), BTreeSet::from([(1, 1), (2, 3)]));
        assert_eq!(numbers(&show, "DV"), BTreeSet::from([(1, 1), (2, 1)]));
        assert!(
            show.episode_formats()
                .any(|(f, n)| *f == EpisodeFormat::default() && *n == BTreeSet::from([(2, 2)]))
        );
        let mut missing = episode(1, 4);
        missing.index_number = None;
        show.merge_episode(&missing, Formats::default());
        assert!(show.has_unnumbered_episodes());
    }

    #[test]
    fn edition_selection_and_audio_cover_art_use_the_correct_stream() {
        let movie: Item = serde_json::from_value(json!({"Id":"movie","Name":"movie","Type":"Movie",
            "MediaSources":[{"Id":"hd","MediaStreams":[{"Type":"Video","Height":1080,"Codec":"avc"}]},
                {"Id":"uhd","MediaStreams":[{"Type":"Video","Height":2160,"Codec":"av1"}]}]})).unwrap();
        assert_eq!(
            movie.file_formats(Some("uhd")).labels().collect::<Vec<_>>(),
            ["4K", "AV1"]
        );
        assert!(
            movie
                .file_formats(Some("missing"))
                .labels()
                .next()
                .is_none()
        );
        let tracks = [
            video(json!({"IsAttachedPic":true,"Height":720,"Codec":"mjpeg"})),
            serde_json::from_value(json!({"Type":"Audio","Codec":"flac"})).unwrap(),
        ];
        assert_eq!(
            Formats::from_streams(&tracks, true)
                .labels()
                .collect::<Vec<_>>(),
            ["FLAC"]
        );
    }
}
