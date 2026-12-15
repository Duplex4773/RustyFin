use super::{ArtKind, Client, Download, Item, Title, TitleKey, catalog_cache};
use rustyfin_core::{
    jellyfin::{formats::Formats, offline::DownloadQuality},
    preferences::{ArtworkEffect, FeaturedBackground},
};

// Mirror the profile enums exhaustively, without tying persisted values to ordinal positions.
macro_rules! profile_enum {
    ($local:ident, $shared:ident, $($value:ident),+) => {
        #[derive(Clone, Copy, uniffi::Enum)]
        pub enum $local { $($value),+ }
        impl From<$shared> for $local {
            fn from(value: $shared) -> Self {
                match value { $($shared::$value => Self::$value),+ }
            }
        }
        impl From<$local> for $shared {
            fn from(value: $local) -> Self {
                match value { $($local::$value => Self::$value),+ }
            }
        }
    };
}
profile_enum!(LightLevel, ArtworkEffect, Off, Subtle, Vivid, Bold);
profile_enum!(
    BackgroundStyle,
    FeaturedBackground,
    OledBlack,
    ArtworkHalo,
    ArtworkWash
);

#[derive(Clone, uniffi::Record)]
pub struct VideoFormat {
    pub labels: Vec<String>,
    pub fields: Vec<String>,
    pub groups: Vec<String>,
}

impl From<Formats> for VideoFormat {
    fn from(formats: Formats) -> Self {
        let labels = if formats.mixed() {
            vec!["Mixed formats".into()]
        } else {
            formats.labels().map(str::to_owned).collect()
        };
        let mut groups = Vec::new();
        if formats.mixed() || formats.episode_formats().count() > 1 {
            for (format, episodes) in formats.episode_formats() {
                let fields = [&format.resolution, &format.range, &format.codec]
                    .map(|field| field.as_deref().unwrap_or("Unknown"))
                    .join(" · ");
                let numbers = episodes
                    .iter()
                    .map(|(s, e)| format!("S{s} E{e}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                groups.push(format!(
                    "{fields}
{numbers}"
                ));
            }
            if formats.has_unnumbered_episodes() {
                groups.push("Some episodes have no episode number.".into());
            }
        }
        Self {
            labels,
            fields: formats
                .details()
                .map(|(label, value)| format!("{label} · {value}"))
                .collect(),
            groups,
        }
    }
}

pub(super) fn item_format(item: &Item) -> VideoFormat {
    let mut summary = Formats::default();
    if let Some(editions) = item.media_sources.as_ref().filter(|s| s.len() > 1) {
        for source in editions {
            summary.merge(item.file_formats(Some(&source.id)));
        }
    } else {
        summary = item.file_formats(None);
    }
    summary.into()
}

pub(super) fn saved_format(copy: &Download) -> VideoFormat {
    // A conversion has a known delivery target, but no probed output streams.
    if copy.quality != DownloadQuality::Original {
        return Formats::default().into();
    }
    match copy
        .source
        .media_streams
        .as_deref()
        .filter(|s| !s.is_empty())
    {
        Some(streams) => Formats::from_streams(streams, false),
        None => copy.item.file_formats(Some(&copy.source.id)),
    }
    .into()
}

#[derive(uniffi::Record)]
pub struct CardSummary {
    pub format: VideoFormat,
    pub members: Vec<Title>,
}

#[uniffi::export]
impl Client {
    pub fn logo(&self, key: TitleKey, local_only: bool) -> Option<Vec<u8>> {
        self.detail_art(&key, ArtKind::Logo, local_only)
    }

    /// Visible cards only. Never resolve a child through the globally active server.
    pub fn card_summary(&self, key: TitleKey, local_only: bool) -> Option<CardSummary> {
        let owner = self.owner(Some(&key.origin)).ok()?;
        let profile = owner.profile_path().ok()?;
        let item = if local_only {
            catalog_cache::title(&profile, &key, None)?
        } else {
            owner.item(&key.id).ok()?
        };
        let children = if item.kind == "BoxSet" {
            if local_only {
                catalog_cache::cached_details(&profile, &key, None)?.1
            } else {
                owner.collection_lineup(&item).ok()?.items
            }
        } else {
            Vec::new()
        };
        let format = if local_only {
            Formats::default()
        } else {
            owner.card_formats(&item).unwrap_or_default()
        };
        Some(CardSummary {
            format: format.into(),
            members: self.titles(children),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn phone_badges_keep_actual_episode_pairs_and_never_invent_range() {
        let mut summary = Formats::default();
        for (number, codec, height, range) in [
            (1, "avc", 1080, Some("SDR")),
            (2, "hevc", 2160, Some("HDR10")),
            (3, "av1", 720, None),
        ] {
            let item: Item = serde_json::from_value(json!({
                "Type":"Episode","Id":number.to_string(),"Name":"Film","ParentIndexNumber":3,"IndexNumber":number,
                "MediaStreams":[{"Type":"Video","Height":height,"Codec":codec,"VideoRange":range}]
            })).unwrap();
            summary.merge_episode(&item, item.file_formats(None));
        }
        let badge = VideoFormat::from(summary);
        assert_eq!(badge.labels, ["Mixed formats"]);
        assert!(
            badge.groups.contains(
                &"1080p · SDR · AVC
S3 E1"
                    .into()
            )
        );
        assert!(
            badge.groups.contains(
                &"4K · HDR10 · HEVC
S3 E2"
                    .into()
            )
        );
        assert!(
            badge.groups.contains(
                &"720p · Unknown · AV1
S3 E3"
                    .into()
            )
        );
    }
}
