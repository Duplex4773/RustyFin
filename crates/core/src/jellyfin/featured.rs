use super::*;
use crate::preferences::{FeaturedMedia, FeaturedPreferences};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reason {
    FavouriteEpisode,
    MoreLike(String),
    Favourite(String),
    Watched(String),
    Cast,
    Director,
    FavouriteTitle,
    Genre(String),
    Continue,
    NextUp,
    Recent,
}

impl Reason {
    pub fn caption(&self) -> String {
        match self {
            Self::FavouriteEpisode => "Next episode of a favourite show".into(),
            Self::MoreLike(s) => format!("You asked for more like {s}"),
            Self::Favourite(s) => format!("Because you favourited {s}"),
            Self::Watched(s) => format!("Because you watched {s}"),
            Self::Cast => "A cast pick from your Jellyfin recommendations".into(),
            Self::Director => "A director pick from your Jellyfin recommendations".into(),
            Self::FavouriteTitle => "From your favourites".into(),
            Self::Genre(s) => format!("Picked for your interest in {s}"),
            Self::Continue => "Continue where you left off".into(),
            Self::NextUp => "Your next episode".into(),
            Self::Recent => "Recently added to your library".into(),
        }
    }
}

const FIELDS: &str = "Genres,Overview,MediaSources,ProviderIds,DateCreated,DateLastMediaAdded";

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(super) struct MovieSuggestions {
    pub recommendation_type: String,
    pub baseline_item_name: Option<String>,
    pub items: Vec<Item>,
}

impl Server {
    pub(super) fn movie_suggestions(
        &self,
        fields: &str,
        categories: usize,
        items: usize,
    ) -> Result<Vec<MovieSuggestions>> {
        read(self.get(&["Movies", "Recommendations"]).query(&[
            ("userId", self.user_id()?),
            ("fields", fields),
            ("categoryLimit", &categories.to_string()),
            ("itemLimit", &items.to_string()),
        ]))
    }

    pub(super) fn featured_candidates(
        &self,
        prefs: &FeaturedPreferences,
        cancelled: &AtomicBool,
    ) -> Result<Vec<Item>> {
        let origin = self.identity().context("Missing Featured profile")?.key();
        let kinds = match prefs.media {
            FeaturedMedia::All => "Movie,Series",
            FeaturedMedia::Movies => "Movie",
            FeaturedMedia::Shows => "Series",
        };
        let active = || -> Result<()> {
            ensure!(
                !cancelled.load(Ordering::Relaxed),
                "Featured request was superseded."
            );
            Ok(())
        };
        let mut candidates = Vec::new();
        let mut seeds = Vec::new();
        for title in prefs.more_like.iter().rev() {
            if let Some(key) = title.copies.iter().find(|k| k.account == origin) {
                seeds.push((key.title.clone(), Reason::MoreLike(title.name.clone())));
            }
        }
        let day = chrono::Local::now().date_naive();
        let day_index = day.signed_duration_since(chrono::NaiveDate::MIN).num_days() as usize;
        // Always use the latest request. Rotate older feedback through the remaining
        // slots to bound similar-title requests independently of profile age.
        if seeds.len() > 4 {
            let older = &mut seeds[1..];
            older.rotate_left(day_index % older.len());
            seeds.truncate(4);
        }
        // Favourite series are also used to recognise Next Up episodes by series ID.
        let mut offset = 0;
        let mut succeeded = false;
        let mut error = None;
        loop {
            active()?;
            let page = read::<Page>(self.shelf_query(kinds)?.query(&[
                ("filters", "IsFavorite"),
                ("fields", FIELDS),
                ("sortBy", "SortName"),
                ("limit", "96"),
                ("startIndex", &offset.to_string()),
            ]));
            let page = match page {
                Ok(page) => page,
                Err(e) => {
                    error = Some(e);
                    break;
                }
            };
            succeeded = true;
            offset += page.items.len();
            let done = page.items.is_empty() || offset >= page.total_record_count;
            for mut item in page.items {
                if !item
                    .user_data
                    .as_ref()
                    .is_some_and(|u| u.is_favorite == Some(true))
                {
                    continue;
                }
                item.featured_reason = Some(Reason::FavouriteTitle);
                candidates.push(item);
            }
            if done {
                break;
            }
        }
        // Use different favourites on different days even in a large collection.
        if !candidates.is_empty() {
            let favourite = &candidates[day_index % candidates.len()];
            seeds.push((
                favourite.id.clone(),
                Reason::Favourite(favourite.name.clone()),
            ));
        }
        active()?;
        let history_kinds = match prefs.media {
            FeaturedMedia::All => "Movie,Episode",
            FeaturedMedia::Movies => "Movie",
            FeaturedMedia::Shows => "Episode",
        };
        match read::<Page>(self.shelf_query(history_kinds)?.query(&[
            ("isPlayed", "true"),
            ("sortBy", "DatePlayed"),
            ("sortOrder", "Descending"),
            ("limit", "48"),
        ])) {
            Ok(page) => {
                succeeded = true;
                let mut seen = HashSet::new();
                for i in page.items {
                    let (id, name) = if i.kind == "Episode" {
                        let Some(pair) = i.series_id.zip(i.series_name) else {
                            continue;
                        };
                        pair
                    } else {
                        (i.id, i.name)
                    };
                    if seen.insert(id.clone()) {
                        seeds.push((id, Reason::Watched(name)));
                        if seen.len() == 2 {
                            break;
                        }
                    }
                }
            }
            Err(e) => error = Some(e),
        }
        if !prefs.genres.is_empty() {
            active()?;
            let genres = prefs.genres.join("|");
            match read::<Page>(self.shelf_query(kinds)?.query(&[
                ("genres", genres.as_str()),
                ("isPlayed", "false"),
                ("fields", FIELDS),
                ("sortBy", "DateCreated"),
                ("sortOrder", "Descending"),
                ("limit", "64"),
            ])) {
                Ok(page) => {
                    succeeded = true;
                    candidates.extend(page.items.into_iter().filter(|i| {
                        i.genres.iter().flatten().any(|g| {
                            prefs
                                .genres
                                .iter()
                                .any(|wanted| g.eq_ignore_ascii_case(wanted))
                        })
                    }));
                }
                Err(e) => error = Some(e),
            }
        }
        let mut queried = HashSet::new();
        for (id, reason) in seeds {
            active()?;
            if !queried.insert(id.clone()) {
                continue;
            }
            match self.similar_titles(&id) {
                Ok(items) => {
                    succeeded = true;
                    candidates.extend(items.into_iter().map(|mut i| {
                        i.featured_reason = Some(reason.clone());
                        i
                    }));
                }
                Err(e) => error = Some(e),
            }
        }
        if prefs.media != FeaturedMedia::Shows {
            active()?;
            match self.movie_suggestions(FIELDS, 6, 12) {
                Ok(groups) => {
                    succeeded = true;
                    for g in groups {
                        let reason = match g.recommendation_type.as_str() {
                            "SimilarToLikedItem" => g.baseline_item_name.map(Reason::Favourite),
                            "SimilarToRecentlyPlayed" => g.baseline_item_name.map(Reason::Watched),
                            "HasLikedActor" | "HasActorFromRecentlyPlayed" => Some(Reason::Cast),
                            "HasLikedDirector" | "HasDirectorFromRecentlyPlayed" => {
                                Some(Reason::Director)
                            }
                            _ => None,
                        };
                        if let Some(reason) = reason {
                            candidates.extend(g.items.into_iter().map(|mut i| {
                                i.featured_reason = Some(reason.clone());
                                i
                            }));
                        }
                    }
                }
                Err(e) => error = Some(e),
            }
        }
        if !succeeded && let Some(e) = error {
            return Err(e);
        }
        Ok(candidates)
    }
}
