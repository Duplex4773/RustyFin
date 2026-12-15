use super::super::federation::ranked_shelves;
use super::*;
use chrono::TimeZone;
use rustyfin_recommendations::{Catalog, Neighbours, Options, QualityPolicy};
use serde_json::json;

fn prefs(slots: &[ShelfKind]) -> HomePreferences {
    let mut prefs = HomePreferences::default();
    prefs.recommendations = RecommendationMode::PersonalAdditions;
    prefs.layout.enabled_discovery = slots.to_vec();
    prefs
}

const NOW: i64 = 1_750_000_000;

fn fixture(kind: MediaKind, trained: bool) -> (Snapshot, Vec<Title>, Vec<Interaction>) {
    let mut items = vec![];
    let mut titles = vec![];
    let mut history = vec![];
    for n in 0..55 {
        let id = format!("{}-{n}", jellyfin_type(kind));
        // Same-day arrivals, including imports with exactly equal timestamps.
        let date = NOW - 40_000 + i64::from(n / 2) * 300;
        let mut dto = json!({"Id":id,"Name":id,"Type":jellyfin_type(kind)});
        let mut t = Title::new(&id, kind);
        if n != 7 {
            dto["DateCreated"] = json!(
                chrono::FixedOffset::east_opt(7200)
                    .unwrap()
                    .timestamp_opt(date, 0)
                    .unwrap()
                    .to_rfc3339()
            );
            t.library_added_at = Some(date);
        }
        if n % 4 != 3 {
            let genre = if n % 2 == 0 { "Drama" } else { "Thriller" };
            dto["Genres"] = json!([genre]);
            dto["CommunityRating"] = json!(6. + f64::from(n % 4));
            t.features.genres = vec![genre.to_owned()];
            t.rating = Some(6. + f64::from(n % 4));
        }
        if trained && n == 0 {
            dto["Genres"] = json!(["Drama", "Thriller"]);
            t.features.genres.push("Thriller".into());
        }
        if n >= 42 {
            dto["LocationType"] = json!("Virtual");
        }
        if n == 35 {
            dto["ProviderIds"] = json!({"Imdb":"tt35"});
        }
        if trained && n == 0 {
            dto["UserData"] = json!({"IsFavorite":true,"Played":false,"PlayCount":0});
            let mut h = Interaction::new(&id, kind, Signal::Loved);
            h.played = Some(false);
            history.push(h);
        }
        let mut item: Item = serde_json::from_value(dto).unwrap();
        item.origin = Some("primary".into());
        items.push(item);
        titles.push(t);
    }
    let mut edition = items[35].clone();
    edition.id = "edition".into();
    items.push(edition);
    let mut hidden = items[7].clone();
    hidden.id = "hidden".into();
    hidden.play_access = Some("None".into());
    items.push(hidden);
    (Snapshot::new(kind, items), titles, history)
}

#[test]
fn displayed_picks_match_standalone_for_both_kinds_and_the_mixed_limit() {
    use ShelfKind::*;
    for trained in [false, true] {
        for similar in [false, true] {
            let mut source = vec![];
            let mut expected = vec![];
            for kind in [MediaKind::Movie, MediaKind::Series] {
                let (snapshot, titles, history) = fixture(kind, trained);
                let calls = std::sync::atomic::AtomicUsize::new(0);
                let rows = snapshot
                    .rows(
                        &prefs(&[TopPicks, per_kind(kind)]),
                        "primary",
                        NOW,
                        |_| {
                            calls.fetch_add(1, Ordering::Relaxed);
                            Ok(if similar {
                                vec![
                                    snapshot.groups[39].clone(),
                                    snapshot.groups[35].copies[0].clone(),
                                ]
                            } else {
                                vec![]
                            })
                        },
                        |_, _| unreachable!(),
                        &AtomicBool::new(false),
                    )
                    .unwrap();
                let related = if trained && similar {
                    [(
                        titles[0].id.clone(),
                        vec![titles[39].id.clone(), titles[35].id.clone()],
                    )]
                    .into()
                } else {
                    Neighbours::new()
                };
                assert_eq!(calls.load(Ordering::Relaxed), usize::from(trained));
                let reference = Catalog::new(
                    kind,
                    &titles,
                    &history,
                    NOW,
                    Options {
                        quality: QualityPolicy::LibraryWithoutVotes,
                        ..Default::default()
                    },
                );
                let ranked = reference.top_picks_for_personal_additions(&related, 24);
                let playable = |t: &&Title| {
                    t.id.split('-')
                        .next_back()
                        .unwrap()
                        .parse::<usize>()
                        .unwrap()
                        < 42
                };
                let ids: Vec<_> = ranked
                    .iter()
                    .copied()
                    .filter(playable)
                    .take(24)
                    .map(|t| t.id.clone())
                    .collect();
                if !trained {
                    assert!(ranked.iter().take(24).copied().filter(playable).count() < 24);
                }
                assert_eq!(ids.len(), 24);
                assert!(snapshot.titles.iter().all(|t| t.votes.is_none()));
                assert_eq!(snapshot.titles[7].library_added_at, None);
                assert!(!snapshot.index.contains_key("hidden"));
                assert_eq!(snapshot.titles.len(), titles.len());
                expected.push(ids);
                source.push(rows);
            }
            let displayed = ranked_shelves(std::iter::once([
                source[0].as_slice(),
                source[1].as_slice(),
            ]));
            let ids = |k| {
                displayed
                    .iter()
                    .find(|r| r.kind == k)
                    .unwrap()
                    .items
                    .iter()
                    .map(|i| i.id.clone())
                    .collect::<Vec<_>>()
            };
            assert_eq!(ids(MoviePicks), expected[0]);
            assert_eq!(ids(SeriesPicks), expected[1]);
            assert_eq!(
                ids(TopPicks),
                rustyfin_recommendations::interleave(expected[0].clone(), expected[1].clone())
                    .into_iter()
                    .take(24)
                    .collect::<Vec<_>>()
            );
        }
    }
}

fn item(doc: serde_json::Value) -> Item {
    serde_json::from_value(doc).unwrap()
}

#[test]
fn thumbs_train_both_kinds_and_a_down_vote_cannot_seed_recommendations() {
    for kind in [MediaKind::Movie, MediaKind::Series] {
        let make = |id: &str, data| {
            item(json!({
                "Id":id, "Type":jellyfin_type(kind), "Name":id, "UserData":data
            }))
        };
        let snapshot = Snapshot::new(
            kind,
            vec![
                make("up", json!({"Rating":10,"Likes":true,"Played":false})),
                make(
                    "down",
                    json!({"Rating":1,"Likes":false,"Played":true,"PlayCount":4,"IsFavorite":true}),
                ),
                make(
                    "cleared",
                    json!({"Rating":null,"Likes":null,"Played":false}),
                ),
                make("similar", json!({})),
            ],
        );
        let p = prefs(&[ShelfKind::LikedPicks, ShelfKind::BecauseYouWatched]);
        let history = snapshot.history(&p, "a");
        assert_eq!(history.len(), 2);
        assert!(history.iter().any(|h| h.id == "up"
            && h.signal == Signal::Liked
            && h.played == Some(false)
            && h.evidence(NOW) > 0.0));
        assert!(
            history
                .iter()
                .any(|h| h.id == "down" && h.signal == Signal::Disliked && h.evidence(NOW) < 0.0)
        );
        let rows = snapshot
            .rows(
                &p,
                "a",
                NOW,
                |seed| {
                    assert_eq!(seed, "up");
                    Ok(vec![make("down", json!({})), make("similar", json!({}))])
                },
                |_, _| panic!("A disliked title was used as a fallback seed"),
                &AtomicBool::new(false),
            )
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].kind, ShelfKind::LikedPicks);
        assert_eq!(
            rows[0]
                .items
                .iter()
                .map(|i| i.id.as_str())
                .collect::<Vec<_>>(),
            ["similar"]
        );
    }
}

#[test]
fn plays_favourites_episodes_and_feedback_are_scoped_and_coalesced() {
    let shows = vec![item(
        json!({"Id":"s","Name":"Show","Type":"Series","Genres":["Drama","Thriller"],
        "People":[{"Id":"a","Name":"A","Type":"Actor"},{"Id":"a","Name":"A","Type":"Actor"}],
        "UserData":{"Played":false}}),
    )];
    let mut snapshot = Snapshot::new(MediaKind::Series, shows);
    for (id, date) in [
        ("e1", "2025-01-02T01:00:00Z"),
        ("e2", "2025-01-04T00:00:00Z"),
    ] {
        snapshot.episode(item(json!({"Id":id,"Name":id,"Type":"Episode","SeriesId":"s",
            "RunTimeTicks":24_005_000_000_u64,"UserData":{"Played":true,"PlayCount":3,"LastPlayedDate":date}})));
    }
    let mut p = HomePreferences::default();
    let h = snapshot.history(&p, "a");
    assert_eq!(h.len(), 1);
    assert_eq!(
        (h[0].signal, h[0].play_count, h[0].played),
        (Signal::Watched, 1, Some(false))
    );
    assert_eq!(h[0].last_watched, timestamp(Some("2025-01-04T00:00:00Z")));
    assert_eq!(snapshot.titles[0].features.cast, ["a"]);
    assert_eq!(snapshot.titles[0].features.episode_count, Some(2));
    assert_eq!(snapshot.titles[0].features.minutes, Some(40));
    let movies = vec![
        item(
            json!({"Id":"f","Type":"Movie","Name":"Favourite","UserData":{"IsFavorite":true,"Played":false}}),
        ),
        item(
            json!({"Id":"w","Type":"Movie","Name":"Finished","RunTimeTicks":54_010_000_000_u64,
            "UserData":{"Played":true,"PlayCount":1,"PlaybackPositionTicks":0}}),
        ),
        item(json!({"Id":"s","Type":"Movie","Name":"Feedback"})),
        item(json!({"Id":"d","Type":"Movie","Name":"Disliked","UserData":{"Rating":3}})),
        item(
            json!({"Id":"p","Type":"Movie","Name":"Partial","UserData":{"PlaybackPositionTicks":255_0000000u64,"Played":false}}),
        ),
        item(json!({"Id":"ten","Type":"Movie","Name":"Numeric rating","UserData":{"Rating":10}})),
    ];
    let snapshot = Snapshot::new(MediaKind::Movie, movies);
    p.featured
        .more_like
        .push(crate::preferences::DismissedTitle {
            name: "Feedback".into(),
            providers: vec![],
            copies: vec![crate::preferences::ResumeKey {
                account: "a".into(),
                title: "s".into(),
            }],
        });
    let h = snapshot.history(&p, "a");
    assert_eq!((h[0].signal, h[0].played), (Signal::Loved, Some(false)));
    assert_eq!(
        (h[1].signal, h[1].played, h[1].watched_seconds),
        (Signal::Watched, Some(true), 5401)
    );
    assert_eq!(h[2].signal, Signal::Liked);
    assert_eq!(h[3].signal, Signal::Disliked);
    assert_eq!(h[5].signal, Signal::Loved);
    assert_eq!(
        (h[4].signal, h[4].watched_seconds),
        (Signal::InProgress, 255)
    );
    assert!(!snapshot.history(&p, "b").iter().any(|h| h.id == "s"));
    let catalog = Catalog::new(
        MediaKind::Movie,
        &snapshot.titles,
        &h,
        NOW,
        Default::default(),
    );
    assert_eq!(
        catalog
            .rewatch(24, &mut rand::rng())
            .into_iter()
            .map(|t| &t.id)
            .collect::<Vec<_>>(),
        ["w"]
    );
}

#[test]
fn default_mode_cold_start_uses_labelled_fallback_and_failed_neighbours_are_optional() {
    use ShelfKind::*;
    let (cold, _, _) = fixture(MediaKind::Movie, false);
    let mut p = prefs(&[TopPicks]);
    p.recommendations = RecommendationMode::Personalised;
    let rows = cold
        .rows(
            &p,
            "a",
            NOW,
            |_| unreachable!(),
            |_, _| unreachable!(),
            &AtomicBool::default(),
        )
        .unwrap();
    assert_eq!(rows[0].heading(), "Unwatched in Your Library");
    let (trained, _, _) = fixture(MediaKind::Movie, true);
    p.layout
        .enabled_discovery
        .extend([BecauseYouWatched, LovedPicks, Rewatch]);
    let calls = std::sync::atomic::AtomicUsize::new(0);
    let rows = trained
        .rows(
            &p,
            "a",
            NOW,
            |_| {
                calls.fetch_add(1, Ordering::Relaxed);
                anyhow::bail!("offline")
            },
            |_, _| unreachable!(),
            &AtomicBool::default(),
        )
        .unwrap();
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    assert!(rows.iter().any(|r| r.kind == TopPicks));
    assert!(
        !rows
            .iter()
            .any(|r| r.kind == Rewatch || r.kind == LovedPicks)
    );
}

#[test]
fn neighbour_editions_use_provider_order_and_late_arrivals_join_the_snapshot() {
    let movie = |id: &str, provider: &str| {
        item(json!({"Id":id,"Name":id,"Type":"Movie","ProviderIds":{"Tmdb":provider}}))
    };
    let mut seed = movie("seed", "1");
    seed.user_data = Some(serde_json::from_value(json!({"IsFavorite":true})).unwrap());
    let mut denied = movie("denied", "4");
    denied.play_access = Some("None".into());
    let snapshot = Snapshot::new(MediaKind::Movie, vec![seed, movie("first", "2"), denied]);
    let prefs = prefs(&[ShelfKind::BecauseYouWatched, ShelfKind::LovedPicks]);
    let rows = snapshot
        .rows(
            &prefs,
            "user",
            NOW,
            |_| {
                Ok(vec![
                    movie("edition", "2"),
                    movie("new", "3"),
                    movie("denied", "4"),
                    movie("first", "2"),
                ])
            },
            |_, _| unreachable!(),
            &AtomicBool::default(),
        )
        .unwrap();
    let because = rows
        .iter()
        .find(|r| r.kind == ShelfKind::BecauseYouWatched)
        .unwrap();
    assert_eq!(because.heading(), "Because You Loved seed");
    assert_eq!(
        because
            .items
            .iter()
            .map(|i| i.id.as_str())
            .collect::<Vec<_>>(),
        ["first", "new"]
    );
    assert_eq!(because.items[0].copies[0].id, "edition");
    assert!(
        rows.iter()
            .all(|r| r.items.iter().all(|i| i.id != "denied"))
    );
}

#[test]
fn saved_editions_are_eligible_and_explained_until_playback_starts() {
    let mut seed = item(json!({"Id":"main","Name":"Film","Type":"Movie",
        "LocationType":"Virtual","ProviderIds":{"Tmdb":"1"}}));
    seed.origin = Some("a".into());
    let mut local =
        item(json!({"Id":"local","Name":"Film","Type":"Movie","ProviderIds":{"Tmdb":"1"}}));
    local.origin = Some("a".into());
    let mut snapshot = Snapshot::new(MediaKind::Movie, vec![seed, local]);
    snapshot.watch_later.insert("local".into());
    let p = prefs(&[ShelfKind::TopPicks]);
    let get = |snapshot: &Snapshot| {
        snapshot
            .rows(
                &p,
                "a",
                NOW,
                |_| Ok(vec![]),
                |_, _| unreachable!(),
                &AtomicBool::default(),
            )
            .unwrap()
    };
    let rows = get(&snapshot);
    let shown = &rows[0].items[0];
    assert_eq!(shown.id, "local");
    assert_eq!(shown.origin.as_deref(), Some("a"));
    assert_eq!(
        shown.recommendation_reason,
        Some(PickReason::PositiveIntent)
    );
    assert!(
        serde_json::to_string(shown)
            .unwrap()
            .find("PositiveIntent")
            .is_none()
    );
    snapshot.evidence[0].position = 120;
    assert!(get(&snapshot).is_empty());
}

#[test]
fn virtual_only_intent_cannot_suppress_the_playable_fallback() {
    let mut snapshot = Snapshot::new(
        MediaKind::Movie,
        vec![
            item(json!({"Id":"saved","Name":"Saved","Type":"Movie","LocationType":"Virtual"})),
            item(json!({"Id":"playable","Name":"Playable","Type":"Movie"})),
        ],
    );
    snapshot.watch_later.insert("saved".into());
    let mut prefs = prefs(&[ShelfKind::TopPicks]);
    prefs.recommendations = RecommendationMode::Personalised;
    let rows = snapshot
        .rows(
            &prefs,
            "a",
            NOW,
            |_| Ok(vec![]),
            |_, _| unreachable!(),
            &AtomicBool::default(),
        )
        .unwrap();
    assert_eq!(rows[0].items[0].id, "playable");
    assert_eq!(
        rows[0].items[0].recommendation_reason,
        Some(PickReason::UnwatchedLibraryFallback)
    );
}

#[test]
fn an_explicit_downvote_survives_alternate_edition_order_and_late_arrivals() {
    let edition = |id: &str, likes: bool| {
        item(json!({"Id":id,"Name":"Film","Type":"Movie",
        "ProviderIds":{"Tmdb":"1"},"UserData":{"Likes":likes,"Played":false}}))
    };
    for first in [true, false] {
        let up = edition("a", first);
        let down = edition("b", !first);
        let initial = Snapshot::new(MediaKind::Movie, vec![up.clone()]);
        let extended = initial
            .with_new_neighbours(&[("a".into(), vec![down.clone()])])
            .unwrap();
        for snapshot in [extended, Snapshot::new(MediaKind::Movie, vec![up, down])] {
            let history = snapshot.history(&HomePreferences::default(), "owner");
            assert_eq!(history.len(), 1);
            assert_eq!(history[0].signal, Signal::Disliked);
            assert!(!history[0].is_unwatched_intent());
        }
    }
}
