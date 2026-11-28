use super::*;
use crate::jellyfin::{ArtKind, featured::Reason};
use crate::preferences::{DismissedTitle, FeaturedMedia, FeaturedMode, FeaturedPreferences};
use std::hash::{DefaultHasher, Hash, Hasher};

fn title_id(i: &Item) -> &str {
    i.series_id.as_deref().unwrap_or(&i.id)
}

fn providers(i: &Item) -> impl Iterator<Item = String> + '_ {
    i.provider_ids
        .iter()
        .flatten()
        .filter_map(|(provider, id)| {
            let provider = provider.to_ascii_lowercase();
            (!id.is_empty() && matches!(provider.as_str(), "tmdb" | "tvdb" | "imdb"))
                .then(|| format!("{}:{provider}:{id}", i.kind))
        })
}

pub(super) fn same_title(a: &Item, b: &Item) -> bool {
    std::iter::once(a).chain(&a.copies).any(|a| {
        std::iter::once(b).chain(&b.copies).any(|b| {
            (a.origin == b.origin && title_id(a) == title_id(b))
                || (a.kind == b.kind
                    && a.provider_ids.iter().flatten().any(|(provider, id)| {
                        !id.is_empty()
                            && ["tmdb", "tvdb", "imdb"]
                                .iter()
                                .any(|s| provider.eq_ignore_ascii_case(s))
                            && b.provider_ids.iter().flatten().any(|(name, other)| {
                                provider.eq_ignore_ascii_case(name) && id == other
                            })
                    }))
        })
    })
}

impl DismissedTitle {
    pub(super) fn for_feature<'a>(item: &Item, related: impl Iterator<Item = &'a Item>) -> Self {
        let mut title = Self::from_item(item, home::RemovalScope::Series);
        title.providers = providers(item).collect();
        let related: Vec<_> = related.collect();
        // A series record links an episode's local series ID to cross-server provider IDs.
        for i in related.iter().copied().filter(|i| same_title(item, i)) {
            title.providers.extend(providers(i));
        }
        for i in related.into_iter().filter(|i| {
            same_title(item, i) || providers(i).any(|key| title.providers.contains(&key))
        }) {
            for key in Self::from_item(i, home::RemovalScope::Series).copies {
                if !title.copies.contains(&key) {
                    title.copies.push(key);
                }
            }
        }
        title.providers.sort();
        title.providers.dedup();
        title
    }

    pub(super) fn matches_feature(&self, i: &Item) -> bool {
        std::iter::once(i)
            .chain(&i.copies)
            .any(|i| self.contains(i) || providers(i).any(|p| self.providers.contains(&p)))
    }
}

fn allowed(i: &Item, prefs: &FeaturedPreferences) -> bool {
    let media = match i.kind.as_str() {
        "Movie" | "Video" => prefs.media != FeaturedMedia::Shows,
        "Series" | "Episode" => prefs.media != FeaturedMedia::Movies,
        _ => false,
    };
    media && !prefs.hidden.iter().any(|t| t.matches_feature(i))
}

struct Pick<'a> {
    item: &'a Item,
    reason: Reason,
    score: i32,
    disc: Option<&'a str>,
    art: u8,
    daily: u64,
}

pub(super) fn lineup<'a>(
    shelves: &'a [Shelf],
    personal: impl Iterator<Item = &'a Item>,
    prefs: &FeaturedPreferences,
    day: chrono::NaiveDate,
) -> Vec<Item> {
    let row = |kind| {
        shelves
            .iter()
            .find(|s| s.kind == kind)
            .map_or(&[][..], |s| &s.items)
    };
    let movies = row(ShelfKind::RecentMovies);
    let tv = row(ShelfKind::RecentTv);
    let watching = row(ShelfKind::Continue);
    let personal: Vec<_> = personal.collect();
    // Episode provider IDs identify an episode, not its series. Resolve a
    // series record when available before comparing two servers' episodes.
    let mut parents = std::collections::HashMap::new();
    for series in personal
        .iter()
        .copied()
        .chain(tv)
        .filter(|i| i.kind == "Series")
    {
        for copy in std::iter::once(series).chain(&series.copies) {
            parents.insert((copy.origin.as_deref(), copy.id.as_str()), series);
        }
    }
    let same = |a: &Item, b: &Item| {
        let parent_a = parents.get(&(a.origin.as_deref(), title_id(a)));
        let parent_b = parents.get(&(b.origin.as_deref(), title_id(b)));
        same_title(
            parent_a.copied().unwrap_or(a),
            parent_b.copied().unwrap_or(b),
        )
    };
    let continuation = |i: &Item| watching.iter().find(|ep| same(i, ep));
    let eligible = |i: &Item| {
        allowed(i, prefs)
            && (prefs.include_continue || (i.position() == 0 && continuation(i).is_none()))
    };
    if prefs.mode != FeaturedMode::ForYou {
        let mut entries = Vec::new();
        if prefs.mode == FeaturedMode::CurrentMix {
            let rows = [
                movies,
                tv,
                if prefs.include_continue {
                    watching
                } else {
                    &[]
                },
            ];
            for idx in 0..rows.iter().map(|r| r.len()).max().unwrap_or(0) {
                entries.extend(rows.iter().filter_map(|r| r.get(idx)));
            }
        } else {
            entries.extend(movies.iter().chain(tv));
            // RFC3339 offsets and different fractional-second precision occur across servers.
            entries.sort_by_cached_key(|i| {
                std::cmp::Reverse(
                    i.date_last_media_added
                        .as_ref()
                        .or(i.date_created.as_ref())
                        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok()),
                )
            });
        }
        let mut result = Vec::new();
        for i in entries.into_iter().filter(|i| eligible(i)) {
            let target = if i.kind == "Series" && prefs.include_continue {
                continuation(i).unwrap_or(i)
            } else {
                i
            };
            if allowed(target, prefs) && !result.iter().any(|r| same(r, target)) {
                result.push(target.clone());
                if result.len() == 6 {
                    break;
                }
            }
        }
        return result;
    }

    let favourite_shows: std::collections::HashSet<_> = personal
        .iter()
        .copied()
        .chain(tv)
        .filter(|i| {
            i.kind == "Series"
                && i.user_data
                    .as_ref()
                    .is_some_and(|u| u.is_favorite == Some(true))
        })
        .map(|i| (&i.origin, i.id.as_str()))
        .collect();
    let mut picks = Vec::new();
    for (i, is_continue) in watching.iter().map(|i| (i, true)).chain(
        personal
            .into_iter()
            .chain(movies)
            .chain(tv)
            .map(|i| (i, false)),
    ) {
        if !eligible(i) {
            continue;
        }
        if !is_continue
            && (i
                .user_data
                .as_ref()
                .is_some_and(|u| u.played == Some(true) || u.played_percentage.unwrap_or(0.) > 0.)
                || i.position() > 0
                || continuation(i).is_some())
        {
            continue;
        }
        let genre = prefs
            .genres
            .iter()
            .find(|g| i.genres.iter().flatten().any(|s| s.eq_ignore_ascii_case(g)));
        let reason = if is_continue {
            if i.kind == "Episode"
                && i.position() == 0
                && favourite_shows.contains(&(&i.origin, title_id(i)))
            {
                Reason::FavouriteEpisode
            } else if i.position() > 0 {
                Reason::Continue
            } else {
                Reason::NextUp
            }
        } else {
            i.featured_reason
                .clone()
                .unwrap_or_else(|| genre.map_or(Reason::Recent, |g| Reason::Genre(g.clone())))
        };
        let score = match &reason {
            Reason::FavouriteEpisode => 130,
            Reason::MoreLike(_) => 86,
            Reason::Favourite(_) | Reason::Watched(_) => 77,
            Reason::FavouriteTitle => 72,
            Reason::Director | Reason::Cast => 62,
            Reason::Genre(_) => 57,
            Reason::NextUp | Reason::Continue => 49,
            Reason::Recent => 38,
        } + if genre.is_some() { 8 } else { 0 };
        let mut hash = DefaultHasher::new();
        (day, &i.origin, title_id(i)).hash(&mut hash);
        picks.push(Pick {
            item: i,
            reason,
            score,
            daily: hash.finish(),
            art: 2 * u8::from(i.art(ArtKind::Backdrop).is_some())
                + u8::from(i.art(ArtKind::Logo).is_some()),
            disc: if prefs.prefer_disc {
                i.disc_edition().map(|s| s.id.as_str())
            } else {
                None
            },
        });
    }
    let mut result: Vec<Item> = Vec::new();
    while result.len() < 6 {
        let Some(best) = picks.iter().max_by_key(|p| {
            let mut score = p.score;
            for chosen in &result {
                if chosen.featured_reason.as_ref() == Some(&p.reason) {
                    score -= 29;
                }
                if chosen.kind == p.item.kind {
                    score -= 5;
                }
                if let Some(g) = chosen.genres.as_ref().and_then(|v| v.first())
                    && p.item.genres.iter().flatten().any(|s| s == g)
                {
                    score -= 8;
                }
            }
            (score, p.disc.is_some(), p.art, p.daily)
        }) else {
            break;
        };
        let mut item = best.item.clone();
        item.featured_reason = Some(best.reason.clone());
        item.showcase_source = best.disc.map(str::to_owned);
        picks.retain(|p| !same(&item, p.item));
        result.push(item);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::{
        DismissedTitle, FeaturedMedia, FeaturedMode, FeaturedPreferences, Item, Preferences,
        Reason, Shelf, ShelfKind, lineup,
    };
    use serde_json::json;

    fn movie(id: &str) -> Item {
        let mut i: Item = serde_json::from_value(
            json!({"Id":id,"Name":id,"Type":"Movie","UserData":{"Played":false}}),
        )
        .unwrap();
        i.origin = Some("local".into());
        i
    }
    fn pick(rows: &[Shelf], personal: &[Item], f: &FeaturedPreferences) -> Vec<Item> {
        lineup(
            rows,
            personal.iter(),
            f,
            chrono::NaiveDate::from_ymd_opt(2026, 11, 28).unwrap(),
        )
    }

    #[test]
    fn old_profiles_keep_mix_and_recent_orders_across_movies_and_shows() {
        let old: Preferences = serde_json::from_str(r#"{"home":{"dismissed":[]}}"#).unwrap();
        let mut f = old.home.featured;
        assert_eq!(f.mode, FeaturedMode::CurrentMix);
        let film = Item {
            date_created: Some("2026-11-01T13:00:00+02:00".into()),
            ..movie("film")
        };
        let series = Item {
            kind: "Series".into(),
            date_last_media_added: Some("2026-11-01T12:00:00Z".into()),
            ..movie("series")
        };
        let ep = Item {
            kind: "Episode".into(),
            series_id: Some("series".into()),
            ..movie("next")
        };
        let shelves = [
            Shelf {
                kind: ShelfKind::RecentMovies,
                items: vec![film],
            },
            Shelf {
                kind: ShelfKind::RecentTv,
                items: vec![series],
            },
            Shelf {
                kind: ShelfKind::Continue,
                items: vec![ep],
            },
        ];
        assert_eq!(pick(&shelves, &[], &f)[0].id, "film");
        f.mode = FeaturedMode::RecentlyAdded;
        assert_eq!(pick(&shelves, &[], &f)[0].id, "next");
        f.include_continue = false;
        assert_eq!(pick(&shelves, &[], &f).len(), 1);
        f.media = FeaturedMedia::Shows;
        assert!(pick(&shelves, &[], &f).is_empty());
    }

    #[test]
    fn for_you_leads_with_favourite_episode_and_diversifies_matching_reasons() {
        let f = FeaturedPreferences {
            mode: FeaturedMode::ForYou,
            ..Default::default()
        };
        let mut favourite = movie("show");
        favourite.kind = "Series".into();
        favourite.user_data.as_mut().unwrap().is_favorite = Some(true);
        let episode = Item {
            kind: "Episode".into(),
            series_id: Some("show".into()),
            ..movie("episode")
        };
        let rows = [Shelf {
            kind: ShelfKind::Continue,
            items: vec![episode.clone(), episode],
        }];
        let mut personal = vec![favourite];
        for (id, seed) in [
            ("film1", "War drama"),
            ("film2", "War drama"),
            ("film3", "Comedy"),
        ] {
            personal.push(Item {
                featured_reason: Some(Reason::Watched(seed.into())),
                ..movie(id)
            });
        }
        let result = pick(&rows, &personal, &f);
        assert_eq!(result[0].featured_reason, Some(Reason::FavouriteEpisode));
        assert_eq!(result.len(), 4);
        assert_ne!(result[1].featured_reason, result[2].featured_reason);
        personal.reverse();
        assert_eq!(
            result.iter().map(|i| &i.id).collect::<Vec<_>>(),
            pick(&rows, &personal, &f)
                .iter()
                .map(|i| &i.id)
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn taste_precedes_art_and_disc_and_the_qualifying_edition_is_selected() {
        let f = FeaturedPreferences {
            mode: FeaturedMode::ForYou,
            genres: vec!["History".into()],
            ..Default::default()
        };
        let genre = Item {
            genres: Some(vec!["History".into()]),
            ..movie("genre")
        };
        let art = Item {
            backdrop_image_tags: Some(vec!["backdrop".into()]),
            ..movie("art")
        };
        let disc=Item {media_sources:Some(serde_json::from_value(json!([
            {"Id":"web","Name":"2160p.WEB-DL","SupportsDirectPlay":true},
            {"Id":"disc","Name":"2160p.BluRay.REMUX","SupportsDirectPlay":true,"MediaStreams":[{"Type":"Video","Width":3840,"Codec":"hevc","VideoRangeType":"HDR10"}]}
        ])).unwrap()), ..movie("disc")};
        let boosted = Item {
            featured_reason: Some(Reason::MoreLike("Original".into())),
            ..movie("boosted")
        };
        let candidates = [art, disc, genre, boosted];
        assert_eq!(pick(&[], &candidates[..2], &f)[0].id, "art");
        let f = FeaturedPreferences {
            prefer_disc: true,
            ..f
        };
        assert_eq!(
            pick(&[], &candidates[..2], &f)[0]
                .showcase_source
                .as_deref(),
            Some("disc")
        );
        assert_eq!(
            pick(&[], &candidates[..3], &f)[0].featured_reason,
            Some(Reason::Genre("History".into()))
        );
        assert_eq!(pick(&[], &candidates, &f)[0].id, "boosted");
    }

    #[test]
    fn hiding_an_episode_removes_the_show_and_its_other_server_copy_only_from_featured() {
        let s = Item {
            kind: "Series".into(),
            provider_ids: Some([("Tvdb".into(), "123".into())].into()),
            ..movie("s")
        };
        let other = Item {
            origin: Some("other".into()),
            id: "other-show".into(),
            ..s.clone()
        };
        let mut ep = Item {
            kind: "Episode".into(),
            series_id: Some("s".into()),
            ..movie("ep")
        };
        ep.user_data.as_mut().unwrap().playback_position_ticks = Some(36000);
        let title = DismissedTitle::for_feature(&ep, [&s, &other].into_iter());
        assert!(title.matches_feature(&other));
        let another = Item {
            origin: other.origin,
            series_id: Some(other.id),
            ..ep.clone()
        };
        assert!(title.matches_feature(&another));
        let f = FeaturedPreferences {
            hidden: vec![title],
            ..Default::default()
        };
        let rows = [Shelf {
            kind: ShelfKind::Continue,
            items: vec![ep],
        }];
        assert!(pick(&rows, &[], &f).is_empty());
        assert_eq!(
            pick(&rows, &[], &FeaturedPreferences::default())[0].position(),
            36000
        );
    }
}
