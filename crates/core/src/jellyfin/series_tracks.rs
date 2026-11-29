use super::*;
use crate::preferences;
use std::path::{Path, PathBuf};

#[derive(Default, Serialize, Deserialize)]
struct SeriesTracks {
    audio: Option<Track>,
    subtitles: Subtitles,
}

#[derive(Default, Serialize, Deserialize)]
enum Subtitles {
    #[default]
    ServerDefault,
    Off,
    Track(Track),
}

#[derive(Serialize, Deserialize)]
struct Track {
    language: String,
    title: String,
    forced: bool,
    hearing_impaired: bool,
    commentary: bool,
    described: bool,
    channels: Option<u32>,
    codec: Option<String>,
}

impl Track {
    fn from_stream(s: &Stream) -> Self {
        let title = s.title.as_deref().unwrap_or_default().trim().to_lowercase();
        let label = format!(
            "{} {}",
            title,
            s.display_title.as_deref().unwrap_or_default()
        )
        .to_lowercase();
        Self {
            language: s
                .language
                .as_deref()
                .unwrap_or_default()
                .trim()
                .to_lowercase(),
            title,
            forced: s.is_forced,
            hearing_impaired: s.is_hearing_impaired
                || label
                    .split(|c: char| !c.is_alphanumeric())
                    .any(|word| word == "sdh"),
            commentary: label.contains("commentary"),
            described: label.contains("audio description")
                || label.contains("descriptive audio")
                || label.contains("visually impaired"),
            channels: s.channels,
            codec: s.codec.as_ref().map(|c| c.to_ascii_lowercase()),
        }
    }

    fn find(&self, source: &Source, kind: &str) -> Option<i32> {
        source
            .media_streams
            .iter()
            .flatten()
            .filter(|s| {
                s.kind == kind
                    && s.index.is_some()
                    && !(kind == "Audio" && s.is_external)
                    && !(s.is_external && s.bitmap_subtitle())
            })
            .filter_map(|s| self.match_rank(s).map(|rank| (rank, s)))
            .max_by_key(|(rank, s)| (*rank, std::cmp::Reverse(s.index)))
            .and_then(|(_, stream)| stream.index)
    }

    fn match_rank(&self, stream: &Stream) -> Option<(bool, bool, bool, bool)> {
        let other = Self::from_stream(stream);
        let same_title = !self.title.is_empty() && self.title == other.title;
        if self.language != other.language
            || (matches!(self.language.as_str(), "" | "und" | "unknown") && !same_title)
            || self.forced != other.forced
            || self.hearing_impaired != other.hearing_impaired
            || self.commentary != other.commentary
            || self.described != other.described
        {
            return None;
        }
        Some((
            same_title,
            self.channels == other.channels,
            self.codec == other.codec,
            stream.is_default,
        ))
    }
}

impl SeriesTracks {
    fn capture(source: &Source, audio: Option<i32>, subtitle: Option<i32>) -> Result<Self> {
        Ok(Self {
            audio: source.selected_audio(audio)?.map(Track::from_stream),
            subtitles: match subtitle.filter(|i| *i >= 0) {
                None => Subtitles::Off,
                Some(i) => Subtitles::Track(Track::from_stream(
                    source
                        .subtitle_track(i)
                        .context("Subtitle track unavailable.")?,
                )),
            },
        })
    }

    fn apply(&self, source: &mut Source) {
        if let Some(index) = self
            .audio
            .as_ref()
            .and_then(|track| track.find(source, "Audio"))
        {
            source.default_audio_stream_index = Some(index);
        }
        let sub = match &self.subtitles {
            Subtitles::ServerDefault => None,
            Subtitles::Off => Some(-1),
            Subtitles::Track(track) => track.find(source, "Subtitle"),
        };
        if let Some(index) = sub {
            source.default_subtitle_stream_index = Some(index);
            source.series_subtitle = true;
        }
    }
}

fn path(profile: &Path, series: &str) -> PathBuf {
    profile
        .join("series-tracks")
        .join(format!("{}.json", preferences::item_key(series)))
}

impl Server {
    pub(super) fn apply_series_defaults(&self, item: &Item, source: &mut Source) -> Result<()> {
        if item.kind == "Episode"
            && let Some(series) = item.series_id.as_deref()
        {
            let rule: SeriesTracks = preferences::load(&path(&self.profile_path()?, series))?;
            rule.apply(source);
        }
        Ok(())
    }

    pub fn save_series_tracks(
        &self,
        item: &Item,
        source: &Source,
        audio: Option<i32>,
        subtitle: Option<i32>,
    ) -> Result<()> {
        let series = item
            .series_id
            .as_deref()
            .filter(|id| !id.is_empty() && item.kind == "Episode")
            .context("This episode has no series ID.")?;
        preferences::save(
            &path(&self.profile_path()?, series),
            &SeriesTracks::capture(source, audio, subtitle)?,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn episode(tracks: serde_json::Value) -> Source {
        serde_json::from_value(json!({"DefaultAudioStreamIndex":1, "DefaultSubtitleStreamIndex":2, "MediaStreams": tracks})).unwrap()
    }

    #[test]
    fn reordered_tracks_match_roles_and_keep_explicit_episode_choices() {
        let first = episode(json!([
            {"Type":"Audio","Index":3,"Language":"ENG","Channels":6},
            {"Type":"Subtitle","Index":4,"Language":"eng","IsForced":true}
        ]));
        let rule = SeriesTracks::capture(&first, Some(3), Some(4)).unwrap();
        let mut next = episode(json!([
            {"Type":"Audio","Index":1,"Language":"spa"},
            {"Type":"Subtitle","Index":2,"Language":"eng"},
            {"Type":"Audio","Index":3,"Language":"eng","Title":"Director commentary","Channels":6},
            {"Type":"Subtitle","Index":4,"Language":"eng","IsHearingImpaired":true},
            {"Type":"Audio","Index":5,"Language":"eng","Channels":2},
            {"Type":"Audio","Index":6,"Language":"eng","Channels":6},
            {"Type":"Subtitle","Index":7,"Language":"eng","IsForced":true}
        ]));
        let stored = serde_json::to_vec(&rule).unwrap();
        serde_json::from_slice::<SeriesTracks>(&stored)
            .unwrap()
            .apply(&mut next);
        assert_eq!(next.selected_audio(None).unwrap().unwrap().index, Some(6));
        assert_eq!(next.default_subtitle_stream_index, Some(7));
        assert_eq!(
            next.selected_audio(Some(1)).unwrap().unwrap().index,
            Some(1)
        );
    }

    #[test]
    fn missing_matches_keep_server_defaults_and_off_persists() {
        let first = episode(json!([
            {"Type":"Audio","Index":1,"Language":"fra"},
            {"Type":"Subtitle","Index":2,"Language":"eng","IsHearingImpaired":true}
        ]));
        let mut next = episode(json!([
            {"Type":"Audio","Index":1,"Language":"eng"},
            {"Type":"Subtitle","Index":2,"Language":"fra"},
            {"Type":"Subtitle","Index":3,"Language":"eng"}
        ]));
        SeriesTracks::capture(&first, None, Some(2))
            .unwrap()
            .apply(&mut next);
        assert_eq!(next.default_audio_stream_index, Some(1));
        assert_eq!(next.default_subtitle_stream_index, Some(2));
        SeriesTracks::capture(&first, None, Some(-1))
            .unwrap()
            .apply(&mut next);
        assert_eq!(next.default_subtitle_stream_index, Some(-1));
    }
}
