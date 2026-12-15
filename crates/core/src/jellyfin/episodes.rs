//! Episode lists for a particular season, online or from an existing download profile.
use super::{Item, Page, Server, offline::Download};
use anyhow::{Context, Result};
use std::{collections::HashSet, path::Path};

#[derive(Clone)]
pub struct EpisodeSeason {
    pub id: Option<String>,
    pub number: Option<u32>,
    pub name: String,
}

impl EpisodeSeason {
    fn named(number: Option<u32>, id: Option<String>) -> Self {
        let name = match number {
            Some(0) => "Specials".into(),
            Some(n) => format!("Season {n}"),
            None => "All episodes".into(),
        };
        Self { id, number, name }
    }
}

/// Seasons in display order, the selected season index, and its episodes.
pub struct EpisodeGroup {
    pub seasons: Vec<EpisodeSeason>,
    pub selected: usize,
    pub episodes: Vec<Item>,
}

fn current_season(seasons: &[EpisodeSeason], playing: &Item) -> Option<usize> {
    playing
        .season_id
        .as_ref()
        .and_then(|id| seasons.iter().position(|s| s.id.as_ref() == Some(id)))
        .or_else(|| {
            seasons
                .iter()
                .position(|s| s.number == playing.parent_index_number)
        })
}

impl Server {
    /// Pass an empty season list to discover seasons and select the playing episode's season.
    pub fn episode_group(
        &self,
        playing: &Item,
        mut seasons: Vec<EpisodeSeason>,
        selected: usize,
    ) -> Result<EpisodeGroup> {
        self.ensure_origin(playing)?;
        let series = playing
            .series_id
            .as_deref()
            .context("This episode has no series ID.")?;
        let selected = if seasons.is_empty() {
            seasons = self
                .seasons(series)?
                .into_iter()
                .map(|s| EpisodeSeason {
                    id: Some(s.id),
                    number: s.index_number,
                    name: s.name,
                })
                .collect();
            current_season(&seasons, playing).unwrap_or_else(|| {
                seasons.push(EpisodeSeason::named(
                    playing.parent_index_number,
                    playing.season_id.clone(),
                ));
                seasons.len() - 1
            })
        } else {
            selected
        };
        let season = seasons
            .get(selected)
            .context("This season is unavailable.")?;
        let episodes = self.season_episodes(series, season.id.as_deref())?;
        Ok(EpisodeGroup {
            seasons,
            selected,
            episodes,
        })
    }
}

/// Group the ready episodes in a single account's download profile.
pub fn downloaded_episode_group(
    profile: &Path,
    records: &[Download],
    playing: &Item,
    season: Option<&EpisodeSeason>,
) -> EpisodeGroup {
    let mut seen = HashSet::new();
    let mut items: Vec<_> = records
        .iter()
        .filter(|d| {
            playing.series_id.is_some()
                && d.item.kind == "Episode"
                && d.item.series_id == playing.series_id
                && d.playable_on_disk(profile)
                && seen.insert(d.item.id.clone())
        })
        .map(|d| {
            d.item_with_progress(profile)
                .unwrap_or_else(|_| d.item.clone())
        })
        .collect();
    if !items.iter().any(|i| i.id == playing.id) {
        items.push(playing.clone());
    }
    items.sort_by_key(|i| (i.parent_index_number, i.index_number));
    let mut numbers: Vec<_> = items.iter().map(|i| i.parent_index_number).collect();
    numbers.dedup();
    let number = season.map_or(playing.parent_index_number, |s| s.number);
    let selected = numbers.iter().position(|&n| n == number).unwrap_or(0);
    let number = numbers[selected];
    items.retain(|i| i.parent_index_number == number);
    let seasons = numbers
        .into_iter()
        .map(|n| EpisodeSeason::named(n, None))
        .collect();
    EpisodeGroup {
        seasons,
        selected,
        episodes: items,
    }
}

pub fn first_playable_episode(episodes: &[Item]) -> Option<Item> {
    episodes
        .iter()
        .filter(|e| e.playable())
        .find(|e| e.user_data.as_ref().and_then(|u| u.played) != Some(true))
        .or_else(|| episodes.iter().find(|e| e.playable()))
        .cloned()
}

pub fn first_season(seasons: &[Item]) -> Option<&Item> {
    seasons
        .iter()
        .find(|s| s.index_number != Some(0))
        .or_else(|| seasons.first())
}

pub fn episode_season<'a>(episode: &'a Item, seasons: &'a [Item]) -> Option<&'a str> {
    episode.season_id.as_deref().or_else(|| {
        let number = episode.parent_index_number?;
        seasons
            .iter()
            .find(|s| s.index_number == Some(number))
            .map(|s| s.id.as_str())
    })
}

pub struct SeriesResume {
    pub target: Option<Item>,
    pub location: Option<SeriesEpisodePage>,
}

pub struct SeriesEpisodePage {
    pub season_id: Option<String>,
    pub page: Page,
    pub offset: usize,
}

impl Server {
    /// Use Jellyfin's next-up result, then the first playable episode. Locating the
    /// episode in a display page is optional and cannot invalidate a playable target.
    pub fn series_resume(
        &self,
        series: &Item,
        seasons: &[Item],
        selected_season: Option<&str>,
        current_page: Option<&Page>,
        current_offset: usize,
        locate: bool,
    ) -> Result<SeriesResume> {
        self.ensure_origin(series)?;
        let first = first_season(seasons).map(|s| s.id.as_str());
        let target = match self.series_target(&series.id)? {
            Some(episode) => Some(episode),
            None => {
                let first_page =
                    current_page.filter(|_| current_offset == 0 && selected_season == first);
                match first_page {
                    Some(page) => first_playable_episode(&page.items),
                    None => first_playable_episode(&self.children(series, first, 0)?.items),
                }
            }
        };
        let location = target
            .as_ref()
            .filter(|episode| {
                locate && current_page.is_none_or(|p| !p.items.iter().any(|e| e.id == episode.id))
            })
            .and_then(|episode| {
                let season_id = episode_season(episode, seasons).or(selected_season);
                let (page, offset) = self
                    .children_page(series, season_id, 0, Some(episode))
                    .ok()?;
                page.items
                    .iter()
                    .any(|e| e.id == episode.id)
                    .then(|| SeriesEpisodePage {
                        season_id: season_id.map(str::to_owned),
                        page,
                        offset,
                    })
            });
        Ok(SeriesResume { target, location })
    }
}

/// A season segment's state, independent of layout and interaction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EpisodeProgress {
    Watched,
    InProgress(f32),
    Unwatched,
}

impl EpisodeProgress {
    pub fn from_item(episode: &Item) -> Self {
        let user = episode.user_data.as_ref();
        season_episode_fill(
            user.and_then(|data| data.played) == Some(true),
            episode.position(),
            episode.run_time_ticks,
            user.and_then(|data| data.played_percentage),
        )
    }

    pub fn fraction(self) -> f32 {
        match self {
            Self::Watched => 1.,
            Self::InProgress(fraction) => fraction,
            Self::Unwatched => 0.,
        }
    }
}

fn season_episode_fill(
    watched: bool,
    position: u64,
    runtime: Option<u64>,
    percent: Option<f64>,
) -> EpisodeProgress {
    if watched {
        return EpisodeProgress::Watched;
    }
    let ratio = match (position, runtime) {
        (p, Some(n)) if p > 0 && n > 0 => p as f64 / n as f64,
        _ => percent.filter(|v| v.is_finite()).unwrap_or(0.) / 100.,
    };
    if ratio > 0. || position > 0 {
        EpisodeProgress::InProgress((ratio as f32).clamp(0.04, 0.96))
    } else {
        EpisodeProgress::Unwatched
    }
}

pub const UPCOMING_EPISODES: usize = 3;

/// Prefer the resume target in the current page, then the first unwatched
/// episode the host can play. The host decides availability of local files.
pub fn spotlight_index(
    episodes: &[Item],
    target: Option<&Item>,
    can_play: impl Fn(&Item) -> bool,
) -> Option<usize> {
    let eligible = |ep: &Item| {
        ep.playable()
            && can_play(ep)
            && ep.user_data.as_ref().and_then(|data| data.played) != Some(true)
    };
    target
        .filter(|ep| eligible(ep))
        .and_then(|target| {
            episodes
                .iter()
                .position(|ep| ep.id == target.id && ep.origin == target.origin)
        })
        .or_else(|| episodes.iter().position(eligible))
}

pub fn following_episodes<'a>(
    episodes: &'a [Item],
    spotlight: usize,
    next_page: &'a [Item],
) -> impl Iterator<Item = &'a Item> {
    episodes
        .get(spotlight..)
        .into_iter()
        .flat_map(move |current| current.iter().skip(1).chain(next_page))
        .take(UPCOMING_EPISODES)
}

#[cfg(test)]
mod progress_tests {
    use super::*;

    #[test]
    fn episode_fill_distinguishes_finished_partial_and_future() {
        assert_eq!(
            season_episode_fill(true, 0, None, None),
            EpisodeProgress::Watched
        );
        assert_eq!(
            season_episode_fill(false, 0, Some(40), None),
            EpisodeProgress::Unwatched
        );
        assert_eq!(
            season_episode_fill(false, 10, Some(40), None).fraction(),
            0.25
        );
        assert_eq!(
            season_episode_fill(false, 0, None, Some(50.)).fraction(),
            0.5
        );
        assert!(season_episode_fill(false, 40, Some(40), None).fraction() < 1.);
    }

    #[test]
    fn spotlight_continues_into_next_page_and_stays_in_its_owner() {
        let episode = |id: &str, owner: &str, watched: bool| {
            let mut item: Item = serde_json::from_value(serde_json::json!({
                "Id":id, "Name":id, "Type":"Episode", "UserData":{"Played":watched},
            }))
            .unwrap();
            item.origin = Some(owner.into());
            item
        };
        let page = [
            episode("1", "east", true),
            episode("2", "east", false),
            episode("3", "east", false),
        ];
        let next_page = [
            episode("4", "east", false),
            episode("5", "east", false),
            episode("6", "east", false),
        ];
        let target = episode("3", "west", false);
        assert_eq!(spotlight_index(&page, Some(&target), |_| true), Some(1));
        assert_eq!(spotlight_index(&page, Some(&page[2]), |_| true), Some(2));
        assert_eq!(
            following_episodes(&page, 1, &next_page)
                .map(|ep| ep.id.as_str())
                .collect::<Vec<_>>(),
            ["3", "4", "5"]
        );
        assert!(following_episodes(&page, 4, &next_page).next().is_none());
    }
}
