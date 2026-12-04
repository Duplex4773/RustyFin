use rand::{SeedableRng, rngs::StdRng};
use rustyfin_recommendations::{
    Catalog, Constraint, DiscoveryStyle, Interaction, MediaKind, Neighbours, Options,
    QualityPolicy, Signal, Theme, Title, interleave,
};

const MOVIE: MediaKind = MediaKind::Movie;
const NOW: i64 = 1_735_689_600;

fn title(id: &str, genre: &str, rating: f64) -> Title {
    let mut t = Title::new(id, MOVIE);
    t.features.genres.push(genre.into());
    t.rating = Some(rating);
    t
}

fn ids<'a>(titles: &[&'a Title]) -> Vec<&'a str> {
    titles.iter().map(|t| t.id.as_str()).collect()
}

#[test]
fn personal_additions_admit_new_genres_respect_filters_and_ignore_votes() {
    let mut titles = vec![title("seed", "drama", 8.0)];
    for i in 1..=36 {
        let genre = if i > 30 { "comedy" } else { "drama" };
        let mut t = title(&i.to_string(), genre, 10.0 - f64::from(i % 8));
        t.library_added_at = Some(NOW - 40 + i64::from(i));
        titles.push(t);
    }
    titles[36].features.year = Some(1900);
    let history = [
        Interaction::new("seed", MOVIE, Signal::Loved),
        Interaction::new("34", MOVIE, Signal::Watched),
    ];
    let recommend = |ts: &[Title]| {
        let catalog = Catalog::new(
            MOVIE,
            ts,
            &history,
            NOW,
            Options {
                hidden_ids: ["35".to_string()].into(),
                min_year: Some(1950),
                quality: QualityPolicy::VoteBand(DiscoveryStyle::Mainstream),
                ..Default::default()
            },
        );
        catalog
            .top_picks_for_personal_additions(&Neighbours::new(), 24)
            .iter()
            .map(|t| t.id.clone())
            .collect::<Vec<_>>()
    };
    let picks = recommend(&titles);
    assert_eq!(&picks[..3], ["33", "32", "31"]);
    assert_eq!(picks.len(), 33);
    assert_eq!(
        picks.iter().collect::<std::collections::HashSet<_>>().len(),
        picks.len()
    );
    for (i, title) in titles.iter_mut().enumerate() {
        title.votes = Some(if i % 2 == 0 { 1 } else { 100_000 });
    }
    assert_eq!(recommend(&titles), picks);
}

#[test]
fn personal_additions_cold_start_observes_dates_and_reserve_limit() {
    let titles: Vec<_> = [None, Some(NOW + 1), Some(1), Some(3), Some(2), Some(3)]
        .into_iter()
        .enumerate()
        .map(|(i, date)| Title {
            library_added_at: date,
            ..Title::new(i.to_string(), MOVIE)
        })
        .collect();
    let catalog = Catalog::new(MOVIE, &titles, &[], NOW, Default::default());
    let related = Neighbours::new();
    assert!(
        catalog
            .top_picks_for_personal_additions(&related, 0)
            .is_empty()
    );
    assert_eq!(
        ids(&catalog.top_picks_for_personal_additions(&related, 1)),
        ["3", "5", "4"]
    );
}

#[test]
fn local_and_vote_backed_top_picks_have_distinct_missing_data_rules() {
    let mut titles = vec![
        title("seed", "drama", 8.0),
        title("local", "drama", 9.0),
        title("gated", "drama", 8.0),
        title("edge", "drama", 7.2),
        title("popular", "drama", 8.0),
    ];
    titles[2].votes = Some(4000);
    titles[3].votes = Some(150); // Raw rating passes gems; movie weighted rating is only 7.0.
    titles[4].votes = Some(4001);
    let history = [Interaction::new("seed", MOVIE, Signal::Loved)];
    let local = Catalog::new(MOVIE, &titles, &history, NOW, Options::default());
    assert!(ids(&local.top_picks(&Neighbours::new(), 10)).contains(&"local"));
    let strict = Catalog::new(
        MOVIE,
        &titles,
        &history,
        NOW,
        Options {
            quality: QualityPolicy::VoteBand(DiscoveryStyle::Gems),
            ..Default::default()
        },
    );
    assert_eq!(ids(&strict.top_picks(&Neighbours::new(), 10)), ["gated"]);
}

#[test]
fn diversity_caps_the_reserve_and_only_counts_the_primary_genre() {
    let mut titles: Vec<_> = (0..10)
        .map(|n| title(&n.to_string(), "drama", 8.0))
        .collect();
    for t in &mut titles[7..] {
        t.features.genres.insert(0, "crime".into());
    }
    let history = [Interaction::new("0", MOVIE, Signal::Loved)];
    let catalog = Catalog::new(MOVIE, &titles, &history, NOW, Default::default());
    assert_eq!(
        ids(&catalog.top_picks(&Neighbours::new(), 2)),
        ["1", "2", "3", "7", "8", "9"]
    );
    assert!(catalog.top_picks(&Neighbours::new(), 0).is_empty());
}

#[test]
fn source_order_profile_reranking_and_exclusions() {
    let mut titles = vec![
        title("seed", "drama", 8.0),
        title("a", "drama", 9.0),
        title("b", "crime", 5.0),
        title("removed", "drama", 10.0),
        title("blocked", "drama", 10.0),
        title("old", "drama", 9.0),
        title("different", "comedy", 9.0),
        title("saved", "drama", 10.0),
    ];
    titles[5].features.year = Some(1930);
    let history = [
        Interaction::new("seed", MOVIE, Signal::Loved),
        Interaction::new("removed", MOVIE, Signal::Removed),
        Interaction::new("saved", MOVIE, Signal::Added),
        Interaction::new("a", MediaKind::Series, Signal::Loved),
    ];
    let opt = Options {
        hidden_ids: ["blocked".to_owned()].into(),
        excluded_genres: ["comedy".to_owned()].into(),
        min_year: Some(1970),
        ..Default::default()
    };
    let c = Catalog::new(MOVIE, &titles, &history, NOW, opt);
    let related: Neighbours = [(
        "seed".into(),
        [
            "seed",
            "removed",
            "blocked",
            "different",
            "old",
            "b",
            "a",
            "b",
            "saved",
            "unknown",
        ]
        .map(String::from)
        .to_vec(),
    )]
    .into();
    assert_eq!(
        ids(&c.because(&history[0], &related, 10)),
        ["b", "a", "saved"]
    );
    assert_eq!(
        ids(&c.from_rated(Signal::Loved, &related, 10)),
        ["saved", "a", "b"]
    );
    assert_eq!(ids(&c.top_picks(&related, 10)), ["saved", "a", "b"]);
    assert!(c.from_rated(Signal::Liked, &related, 10).is_empty());
    assert!(c.because(&history[3], &related, 10).is_empty());
}

#[test]
fn seed_pool_uses_three_recent_per_bucket_and_ten_rated_in_input_order() {
    let mut history = Vec::new();
    for signal in [Signal::Loved, Signal::Watched, Signal::Liked] {
        for n in 0..15 {
            let mut i = Interaction::new(format!("{signal:?}-{n}"), MOVIE, signal);
            i.last_watched = Some(NOW + n);
            history.push(i);
        }
    }
    let c = Catalog::new(MOVIE, &[], &history, NOW, Default::default());
    assert_eq!(c.top_seeds().len(), 15);
    let rated = c.rated_seeds(Signal::Loved);
    assert_eq!((rated.len(), rated[9].id.as_str()), (10, "Loved-9"));
    let mut rng = StdRng::seed_from_u64(1);
    let mut seeds: Vec<_> = c
        .because_seeds(20, &mut rng)
        .iter()
        .map(|i| i.id.as_str())
        .collect();
    seeds.sort();
    assert_eq!(
        seeds,
        [
            "Loved-12",
            "Loved-13",
            "Loved-14",
            "Watched-12",
            "Watched-13",
            "Watched-14"
        ]
    );
}

#[test]
fn recurring_creators_and_sparse_director_fallback() {
    let mut titles: Vec<_> = (0..6)
        .map(|n| title(&n.to_string(), "drama", 7.0))
        .collect();
    for (n, t) in titles.iter_mut().enumerate() {
        t.features.directors.push(n.to_string());
        t.features.cast.push(n.to_string());
    }
    titles[5].features.directors.push("0".into());
    let history: Vec<_> = titles[..5]
        .iter()
        .map(|t| Interaction::new(&t.id, MOVIE, Signal::Liked))
        .collect();
    let sparse = Catalog::new(MOVIE, &titles, &history[..1], NOW, Default::default());
    assert_eq!(sparse.profile.creators(), (vec!["0"], vec![]));
    assert_eq!(ids(&sparse.from_creators(10)), ["5"]);
    let full = Catalog::new(MOVIE, &titles, &history, NOW, Default::default());
    assert!(full.from_creators(10).is_empty());
    for t in &mut titles[3..] {
        t.features.cast.push("actor".into());
    }
    let full = Catalog::new(MOVIE, &titles, &history, NOW, Default::default());
    assert_eq!(full.profile.creators(), (vec![], vec!["actor"]));
    assert_eq!(ids(&full.from_creators(10)), ["5"]);
}

#[test]
fn themes_score_anchor_roles_expand_sparse_results_and_generate_distinct_recipes() {
    let mut titles = vec![
        title("seed", "drama", 7.0),
        title("both", "drama", 7.0),
        title("one", "drama", 9.0),
        title("other", "horror", 8.0),
    ];
    titles[0]
        .features
        .genres
        .extend(["crime".into(), "mystery".into()]);
    titles[0].features.keywords = ["detective", "storm", "night", "ship"]
        .map(String::from)
        .to_vec();
    titles[1].features.keywords = vec!["detective".into()];
    for t in &mut titles[..3] {
        t.features.countries = vec!["GB".into()];
    }
    let history = [Interaction::new("seed", MOVIE, Signal::Loved)];
    let c = Catalog::new(MOVIE, &titles, &history, NOW, Default::default());
    let theme = Theme {
        anchors: vec![
            Constraint::Genre(vec!["drama".into()]),
            Constraint::Keyword(vec!["detective".into()]),
        ],
        flavors: vec![Constraint::Country("GB".into())],
        fallbacks: vec![Constraint::Years(2000, 2009)],
    };
    assert!((theme.match_score(&titles[1], QualityPolicy::Library) - 4.7).abs() < 1e-10);
    assert!((theme.match_score(&titles[2], QualityPolicy::Library) - 1.95).abs() < 1e-10);
    let theme = Theme {
        fallbacks: vec![],
        ..theme
    };
    assert_eq!(ids(&c.themed(&theme, 10)), ["both", "one"]);
    let rows = c.profile.themes(&mut StdRng::seed_from_u64(7));
    assert_eq!(rows.len(), 3);
    assert_ne!(rows[0].anchors, rows[1].anchors);
    assert_eq!(rows[2].anchors, [Constraint::Keyword(vec!["ship".into()])]);
}

#[test]
fn rewatch_cooldown_is_strict_unknown_dates_qualify_and_all_recent_falls_back() {
    let titles: Vec<_> = ["boundary", "older", "unknown", "recent", "added"]
        .map(|id| title(id, "drama", 8.0))
        .into();
    let history: Vec<_> = titles
        .iter()
        .zip([
            Some(180 * 86400),
            Some(180 * 86400 + 1),
            None,
            Some(1),
            None,
        ])
        .map(|(t, age)| Interaction {
            last_watched: age.map(|a| NOW - a),
            play_count: 1,
            ..Interaction::new(
                &t.id,
                MOVIE,
                if t.id == "added" {
                    Signal::Added
                } else if t.id == "older" {
                    Signal::Loved
                } else {
                    Signal::Watched
                },
            )
        })
        .collect();
    let mut rng = StdRng::seed_from_u64(2);
    let c = Catalog::new(MOVIE, &titles, &history, NOW, Default::default());
    assert_eq!(ids(&c.rewatch(10, &mut rng)), ["older", "unknown"]);
    let c = Catalog::new(MOVIE, &titles, &history[3..], NOW, Default::default());
    assert_eq!(ids(&c.rewatch(10, &mut rng)), ["recent"]);
}

#[test]
fn cold_start_respects_input_order_and_combined_rows_keep_the_tail() {
    let titles = [title("a", "drama", 8.0), title("b", "comedy", 7.0)];
    let c = Catalog::new(MOVIE, &titles, &[], NOW, Default::default());
    assert!(c.top_picks(&Neighbours::new(), 20).is_empty());
    assert!(c.profile.themes(&mut StdRng::seed_from_u64(3)).is_empty());
    assert_eq!(
        ids(&c.fallback(&["b".into(), "b".into(), "a".into()], 20)),
        ["b", "a"]
    );
    assert_eq!(interleave(vec![0, 2], vec![1, 3, 5]), [0, 1, 2, 3, 5]);
}

#[test]
fn an_unplayed_favourite_can_seed_discovery_but_cannot_be_a_rewatch() {
    let titles = [title("saved", "drama", 8.0), title("new", "drama", 8.0)];
    let history = [Interaction {
        played: Some(false),
        ..Interaction::new("saved", MOVIE, Signal::Loved)
    }];
    let c = Catalog::new(MOVIE, &titles, &history, NOW, Default::default());
    assert_eq!(ids(&c.top_picks(&Neighbours::new(), 10)), ["saved", "new"]);
    assert!(c.rewatch(10, &mut StdRng::seed_from_u64(4)).is_empty());
}

#[test]
fn top_picks_learns_library_recency_without_vote_counts() {
    let mut titles: Vec<_> = (1..=12)
        .map(|i| title(&i.to_string(), "drama", 8.0))
        .collect();
    for (i, t) in titles.iter_mut().enumerate() {
        t.library_added_at = Some(10 * (i as i64 + 1));
    }
    let h: Vec<_> = (4..=7)
        .map(|i| Interaction {
            last_watched: Some(10 * i + 1),
            played: Some(true),
            ..Interaction::new(i.to_string(), MOVIE, Signal::Watched)
        })
        .collect();
    let c = Catalog::new(MOVIE, &titles, &h, 125, Default::default());
    assert_eq!(c.top_picks(&Neighbours::new(), 24)[0].id, "12");
    for t in &mut titles {
        t.library_added_at = None;
    }
    let c = Catalog::new(MOVIE, &titles, &h, 125, Default::default());
    assert_eq!(c.top_picks(&Neighbours::new(), 24)[0].id, "1");
}

#[test]
fn a_preference_common_to_the_whole_library_does_not_outweigh_a_distinctive_one() {
    let mut titles: Vec<_> = ["seed", "generic", "match", "other"]
        .map(|id| title(id, "drama", 8.0))
        .into();
    for index in [0, 2] {
        titles[index].features.genres.push("mystery".into());
    }
    let history = [Interaction::new("seed", MOVIE, Signal::Loved)];
    let c = Catalog::new(MOVIE, &titles, &history, NOW, Default::default());
    assert_eq!(ids(&c.top_picks(&Neighbours::new(), 10))[0], "match");
}

#[test]
fn nearby_years_cross_decade_boundaries_and_classics_are_retrievable() {
    let mut titles = ["seed", "distant", "near"].map(|id| Title::new(id, MOVIE));
    for (t, y) in titles.iter_mut().zip([1939, 1955, 1940]) {
        t.features.year = Some(y);
    }
    let history = [Interaction::new("seed", MOVIE, Signal::Loved)];
    let c = Catalog::new(MOVIE, &titles, &history, NOW, Default::default());
    assert_eq!(
        ids(&c.top_picks(&Neighbours::new(), 10)),
        ["near", "distant"]
    );
}

#[test]
fn two_votes_do_not_outrank_a_well_supported_favourite_with_the_same_features() {
    let mut titles = [
        title("seed", "drama", 8.0),
        title("two-votes", "drama", 10.0),
        title("established", "drama", 8.5),
    ];
    titles[1].votes = Some(2);
    titles[2].votes = Some(200);
    let history = [Interaction::new("seed", MOVIE, Signal::Loved)];
    let c = Catalog::new(MOVIE, &titles, &history, NOW, Default::default());
    assert_eq!(
        ids(&c.top_picks(&Neighbours::new(), 10)),
        ["established", "two-votes"]
    );
}

#[test]
fn an_explicit_dislike_cannot_seed_recommendations_themes_or_rewatches() {
    let titles = [title("poor", "horror", 8.0), title("next", "horror", 8.0)];
    let history = [Interaction::new(
        "poor",
        MOVIE,
        Signal::from_history(Some(2.0), 1),
    )];
    let c = Catalog::new(MOVIE, &titles, &history, NOW, Default::default());
    let related: Neighbours = [("poor".into(), vec!["next".into()])].into();
    let mut rng = StdRng::seed_from_u64(1);
    assert!(c.top_seeds().is_empty());
    assert!(c.because(&history[0], &related, 10).is_empty());
    assert!(c.top_picks(&related, 10).is_empty());
    assert!(c.profile.themes(&mut rng).is_empty());
    assert!(c.rewatch(10, &mut rng).is_empty());
}

#[test]
fn explanations_follow_the_actual_mode_and_only_claim_positive_evidence() {
    use rustyfin_recommendations::PickReason;
    let mut titles = vec![title("seed", "crime", 7.2), title("rare", "crime", 7.2)];
    for i in 0..14 {
        let mut other = title(&i.to_string(), "comedy", 6.0);
        other.library_added_at = Some(NOW - i);
        titles.push(other);
    }
    let history = [Interaction::new("seed", MOVIE, Signal::Loved)];
    let catalog = Catalog::new(MOVIE, &titles, &history, NOW, Default::default());
    let related = Neighbours::new();
    let picks = catalog.explained_top_picks(&related, 24, false);
    assert_eq!(picks[0].reason, Some(PickReason::Genre("crime".into())));
    let blended = catalog.explained_top_picks(&related, 24, true);
    assert!(
        blended[..3]
            .iter()
            .all(|p| p.reason == Some(PickReason::NewLibraryAddition))
    );
    assert_eq!(blended[3].reason, picks[0].reason);
    assert_eq!(
        blended
            .iter()
            .map(|p| p.title.id.as_str())
            .collect::<Vec<_>>(),
        ids(&catalog.top_picks_for_personal_additions(&related, 24))
    );
}

#[test]
fn interrupted_only_profile_uses_cold_start_and_keeps_resume_separate() {
    let mut interrupted = title("resume", "crime", 7.0);
    interrupted.library_added_at = Some(NOW);
    let mut unwatched = title("next", "comedy", 7.0);
    unwatched.library_added_at = Some(NOW - 1);
    let titles = [interrupted, unwatched];
    let history = [Interaction {
        watched_seconds: 1200,
        duration_seconds: 6000,
        played: Some(false),
        ..Interaction::new("resume", MOVIE, Signal::InProgress)
    }];
    let catalog = Catalog::new(MOVIE, &titles, &history, NOW, Default::default());
    assert!(catalog.top_seeds().is_empty());
    assert_eq!(catalog.profile.processed_count(), 0);
    assert_eq!(
        ids(&catalog.top_picks_for_personal_additions(&Neighbours::new(), 24)),
        ["next"]
    );
}

#[test]
fn a_finished_short_film_survives_a_more_recent_interruption_and_profile_cap() {
    let titles = [
        title("short", "animation", 7.0),
        title("resume", "crime", 7.0),
        title("new", "animation", 7.0),
    ];
    let history = [
        Interaction {
            played: Some(true),
            duration_seconds: 480,
            watched_seconds: 480,
            last_watched: Some(NOW - 86_400),
            ..Interaction::new("short", MOVIE, Signal::Watched)
        },
        Interaction {
            played: Some(false),
            duration_seconds: 6000,
            watched_seconds: 480,
            last_watched: Some(NOW),
            ..Interaction::new("resume", MOVIE, Signal::InProgress)
        },
    ];
    let catalog = Catalog::new(
        MOVIE,
        &titles,
        &history,
        NOW,
        Options {
            profile_limit: Some(1),
            ..Default::default()
        },
    );
    assert_eq!(catalog.top_seeds()[0].id, "short");
    assert_eq!(ids(&catalog.top_picks(&Neighbours::new(), 24)), ["new"]);
}
