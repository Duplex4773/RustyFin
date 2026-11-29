use rustyfin_recommendations::{
    Axis, DiscoveryStyle, Features, Interaction, MediaKind, Profile, QualityPolicy, Signal, Title,
    sample,
};

const NOW: i64 = 1_735_689_600;
const DAY: i64 = 86_400;

fn strings(keys: &[&str]) -> Vec<String> {
    keys.iter().map(|s| (*s).into()).collect()
}

fn close(actual: f64, expected: f64) {
    assert!((actual - expected).abs() < 1e-10, "{actual} vs {expected}");
}

// Golden outputs from the reference Python methods, using UTC midnight on 2025-01-01.
// Includes a repeat watch, an undated like, an abandonment, and a producer/director match.
#[test]
fn numeric_reference_fixture() {
    for (kind, expected_final) in [
        (MediaKind::Movie, 2.5848111624189616),
        (MediaKind::Series, 2.5804111624189616),
    ] {
        let history = [
            Interaction {
                saved: true,
                duration_seconds: 6000,
                watched_seconds: 6000,
                total_watched_seconds: 12000,
                play_count: 2,
                last_watched: Some(NOW - 30 * DAY),
                ..Interaction::new("one", kind, Signal::Loved)
            },
            Interaction {
                saved: true,
                play_count: 1,
                ..Interaction::new("two", kind, Signal::Liked)
            },
            Interaction {
                duration_seconds: 6000,
                watched_seconds: 1200,
                last_watched: Some(NOW),
                ..Interaction::new("three", kind, Signal::InProgress)
            },
        ];
        let vals = [
            (88.195919791379, 0.9196986029286058),
            (40.5, 0.75),
            (32.0, -0.2),
        ];
        for (i, (interest, evidence)) in history.iter().zip(vals) {
            close(i.interest(NOW), interest);
            close(i.evidence(NOW), evidence);
        }
        let mut titles: Vec<_> = history.iter().map(|i| Title::new(&i.id, kind)).collect();
        let features = [
            (
                strings(&["1", "2", "3", "4"]),
                strings(&["9"]),
                strings(&["8", "7", "6"]),
                1991,
                "US",
                25,
            ),
            (
                strings(&["2", "1"]),
                strings(&["9", "10"]),
                strings(&["7", "8"]),
                2011,
                "GB",
                200,
            ),
            (
                strings(&["3", "5"]),
                strings(&["11"]),
                strings(&["6"]),
                1999,
                "US",
                25,
            ),
        ];
        for (title, (genres, keywords, cast, year, country, minutes)) in
            titles.iter_mut().zip(features)
        {
            title.features = Features {
                genres,
                keywords,
                cast,
                year: Some(year),
                countries: strings(&[country]),
                minutes: Some(minutes),
                directors: strings(&["12"]),
                ..Default::default()
            };
        }
        let p = Profile::build(kind, history.iter().zip(&titles), NOW);
        for (axis, key, expected) in [
            (Axis::Genre, "1", 1.462532474808622),
            (Axis::Genre, "2", 1.4298694563345042),
            (Axis::Genre, "3", 0.25007461427911337),
            (Axis::Genre, "4", 0.0),
            (Axis::Genre, "5", -0.144),
            (Axis::Keyword, "9", 1.2498033035803628),
            (Axis::Cast, "7", 1.3413592036286657),
            (Axis::Director, "12", 1.46804534775916),
            (Axis::Country, "US", 0.21590958087858175),
            (Axis::Era, "1990s", 0.4318191617571635),
            (Axis::Runtime, "short", 0.2308752926027686),
        ] {
            close(p.raw(axis, key), expected);
        }
        let t = Title {
            features: Features {
                genres: strings(&["2", "3"]),
                keywords: strings(&["9", "11"]),
                cast: strings(&["7", "98"]),
                producers: strings(&["12"]),
                countries: strings(&["US"]),
                year: Some(1999),
                ..Default::default()
            },
            rating: Some(8.0),
            votes: Some(300),
            popularity: Some(50.0),
            ..Title::new("x", kind)
        };
        close(p.similarity(&t), 3.025469042102548);
        close(
            QualityPolicy::VoteBand(DiscoveryStyle::Balanced).score(&p, &t),
            expected_final,
        );
    }
}

#[test]
fn partial_progress_boundaries_missing_dates_and_manual_watches() {
    let mut i = Interaction {
        duration_seconds: 6000,
        last_watched: Some(NOW),
        ..Interaction::new("id", MediaKind::Movie, Signal::InProgress)
    };
    for (seconds, weight) in [
        (899, 0.0),
        (900, -0.2),
        (1799, -0.2),
        (1800, 0.5),
        (4199, 0.5),
        (4200, 1.0),
    ] {
        i.watched_seconds = seconds;
        close(i.evidence(NOW), weight);
    }
    i.saved = true;
    i.watched_seconds = 1800;
    close(i.evidence(NOW), 0.3);
    i.signal = Signal::Loved;
    i.last_watched = None;
    close(i.evidence(NOW), 1.25);
    i.modified = Some(NOW + DAY);
    close(i.evidence(NOW), 2.5);
    i.modified = Some(NOW - 2000 * DAY);
    close(i.evidence(NOW), 0.25);
    i.play_count = 3;
    i.marked_watched = true;
    close(i.interest(NOW), 48.0);
    assert_eq!(Signal::from_history(Some(8.9), 3), Signal::Liked);
    assert_eq!(Signal::from_history(Some(9.0), 1), Signal::Loved);
    assert_eq!(Signal::from_history(None, 2), Signal::Loved);
    assert_eq!(Signal::from_history(Some(4.0), 2), Signal::Disliked);
}

#[test]
fn production_quota_and_highest_interest_backfill() {
    let mut history = Vec::new();
    for signal in [Signal::Liked, Signal::Added, Signal::Watched] {
        for n in 0..300 {
            let mut i = Interaction::new(format!("{signal:?}-{n}"), MediaKind::Movie, signal);
            i.last_watched = Some(NOW - (300 - n) * DAY);
            history.push(i);
        }
    }
    let refs: Vec<_> = history.iter().collect();
    let keep = sample(&refs, 200, NOW);
    for (signal, count) in [
        (Signal::Liked, 110),
        (Signal::Added, 20),
        (Signal::Watched, 70),
    ] {
        assert_eq!(keep.iter().filter(|i| i.signal == signal).count(), count);
        assert_eq!(
            keep.iter().find(|i| i.signal == signal).unwrap().id,
            format!("{signal:?}-299")
        );
    }
    assert_eq!(
        sample(&refs[600..], 3, NOW)
            .iter()
            .map(|i| i.id.as_str())
            .collect::<Vec<_>>(),
        ["Watched-299", "Watched-298", "Watched-297"]
    );
}

#[test]
fn incremental_updates_decay_once_and_repeat_safely() {
    let kind = MediaKind::Series;
    let mut a = Title::new("a", kind);
    a.features.genres = strings(&["a"]);
    a.features.episode_count = Some(20);
    let mut b = Title::new("b", kind);
    b.features.genres = strings(&["b"]);
    let ia = Interaction::new("a", kind, Signal::Liked);
    let ib = Interaction::new("b", kind, Signal::Loved);
    let mut p = Profile::build(kind, [(&ia, &a)], NOW);
    assert_eq!(p.average_episodes, Some(20.));
    p.extend_new([(&ib, &b)], NOW);
    close(p.raw(Axis::Genre, "a"), 0.75 * 0.9 * 0.98);
    p.extend_new([(&ia, &a), (&ib, &b)], NOW);
    close(p.raw(Axis::Genre, "a"), 0.75 * 0.9 * 0.98);
    assert_eq!(p.processed_count(), 2);
}

#[test]
fn all_negative_feature_values_keep_their_magnitude_and_strong_scores_cap() {
    let k = MediaKind::Movie;
    let mut t = Title::new("x", k);
    t.features.genres = strings(&["noir"]);
    let i = Interaction {
        duration_seconds: 6000,
        watched_seconds: 1000,
        last_watched: Some(NOW),
        ..Interaction::new("x", k, Signal::InProgress)
    };
    let p = Profile::build(k, [(&i, &t)], NOW);
    close(p.similarity(&t), -0.2 * 0.9 * 0.9);
    let pairs: Vec<_> = (0..100)
        .map(|n| {
            let mut title = t.clone();
            title.id = n.to_string();
            (Interaction::new(&title.id, k, Signal::Loved), title)
        })
        .collect();
    let p = Profile::build(k, pairs.iter().map(|(i, t)| (i, t)), NOW);
    close(p.raw(Axis::Genre, "noir"), 50.0);
}
