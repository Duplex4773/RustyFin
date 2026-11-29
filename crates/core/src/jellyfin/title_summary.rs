//! Presentation facts for catalog cards and detail screens.
use super::{Item, Stream, formats::Formats};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReleaseYears {
    Year(u32),
    Continuing { start: u32 },
    Ended { start: u32, end: u32 },
}

pub struct TitleSummary {
    pub years: Option<ReleaseYears>,
    pub runtime_minutes_rounded_up: Option<u64>,
    pub episode_number: Option<(u32, u32)>,
    pub ratings: TitleRatings,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TitleRatings {
    pub critic: Option<f64>,
    /// Jellyfin does not supply a provider for this number.
    pub community: Option<f64>,
}

impl From<&Item> for TitleRatings {
    fn from(item: &Item) -> Self {
        Self {
            critic: item.critic_rating.filter(|r| (0.0..=100.0).contains(r)),
            community: item.community_rating.filter(|&r| r > 0. && r <= 10.),
        }
    }
}

impl From<&Item> for TitleSummary {
    fn from(item: &Item) -> Self {
        let years = item.production_year.map(|start| {
            if item.kind != "Series" {
                return ReleaseYears::Year(start);
            }
            if item.status.as_deref() == Some("Continuing") {
                return ReleaseYears::Continuing { start };
            }
            let end = item
                .end_date
                .as_deref()
                .and_then(|date| date.get(..4)?.parse::<u32>().ok())
                .filter(|&year| year > start);
            end.map_or(ReleaseYears::Year(start), |end| ReleaseYears::Ended {
                start,
                end,
            })
        });
        Self {
            years,
            runtime_minutes_rounded_up: item
                .run_time_ticks
                .filter(|&ticks| ticks > 0)
                .map(|ticks| ticks.div_ceil(600_000_000)),
            episode_number: item.parent_index_number.zip(item.index_number),
            ratings: item.into(),
        }
    }
}

/// The streams used for a series detail's technical summary, in server order.
pub struct SeriesSpecs<'a> {
    pub streams: &'a [Stream],
    pub primary_video: Option<&'a Stream>,
    pub video_formats: Formats,
}

impl<'a> SeriesSpecs<'a> {
    pub fn for_episode(episode: &'a Item) -> Option<Self> {
        let streams = episode
            .detail_source(None)
            .and_then(|s| s.media_streams.as_deref())
            .filter(|s| !s.is_empty())
            .or(episode.media_streams.as_deref())
            .filter(|s| !s.is_empty())?;
        Some(Self {
            streams,
            primary_video: streams
                .iter()
                .find(|s| s.kind == "Video" && !s.is_attached_pic),
            video_formats: Formats::from_streams(streams, false),
        })
    }
}
