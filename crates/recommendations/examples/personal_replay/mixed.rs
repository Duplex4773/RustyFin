use super::*;
use rustyfin_recommendations::{Options, QualityPolicy, interleave};
use std::cmp::Reverse;

const LIMIT: usize = 24;

/// An optional list of first playable local arrivals for individual seasons.
/// A new season changes opportunity only after its arrival, and only for a
/// series already eligible for this discovery shelf.
fn season_arrivals(dir: &Path) -> Result<Option<HashMap<String, Vec<i64>>>> {
    let rows = match fs::read_to_string(dir.join("seasons.tsv")) {
        Ok(rows) => rows,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let mut grouped: HashMap<String, Vec<i64>> = HashMap::new();
    for row in rows.lines() {
        let cols: Vec<_> = row.split('\t').collect();
        let [series, number, arrival] = cols.as_slice() else {
            return Err("expected series ID, season number, arrival".into());
        };
        if number.parse::<u32>()? > 1 {
            grouped
                .entry(format!("Series/{series}"))
                .or_default()
                .push(arrival.parse()?);
        }
    }
    for dates in grouped.values_mut() {
        dates.sort_unstable();
    }
    Ok(Some(grouped))
}

#[derive(Default)]
struct AdditionAge {
    chosen: [f64; 4],
    opportunities: [f64; 4],
}

impl AdditionAge {
    fn band(t: &Title, cutoff: i64) -> usize {
        let days = cutoff
            .saturating_sub(t.library_added_at.unwrap_or(cutoff))
            .div_euclid(DAY);
        [1, 7, 30].partition_point(|&end| days >= end)
    }

    fn order<'a>(&self, head: &[&'a Title], cutoff: i64) -> Vec<&'a Title> {
        let mut scored: Vec<_> = head.iter().copied().enumerate().collect();
        scored.sort_by(|(a, ta), (b, tb)| {
            let score = |i: usize, t: &Title| {
                let band = Self::band(t, cutoff);
                let ratio = (self.chosen[band] + 2.0) / (self.opportunities[band] + 2.0);
                -(i as f64) + 3.0 * ratio.ln().clamp(-2.0, 2.0)
            };
            score(*b, tb).total_cmp(&score(*a, ta)).then(a.cmp(b))
        });
        scored.into_iter().map(|(_, t)| t).collect()
    }

    fn observe(&mut self, eligible: &[&Title], chosen: &HashSet<&str>, cutoff: i64) {
        for t in eligible {
            let band = Self::band(t, cutoff);
            self.opportunities[band] += 1.0 / eligible.len() as f64;
            if chosen.contains(t.id.as_str()) {
                self.chosen[band] += 1.0 / chosen.len() as f64;
            }
        }
    }
}

/// Fuse the two positions only inside the current displayed shelf. Its top-24
/// membership stays fixed, including when the two media kinds have different depths.
fn rank_by_age<'a>(head: &[&'a Title], taste_weight: usize, age_weight: usize) -> Vec<&'a Title> {
    let mut indices: Vec<_> = (0..head.len()).collect();
    indices.sort_by_key(|&i| Reverse(head[i].library_added_at));
    let mut ranked: Vec<_> = indices
        .into_iter()
        .enumerate()
        .map(|(age_rank, taste_rank)| {
            (
                age_rank * age_weight + taste_rank * taste_weight,
                taste_rank,
            )
        })
        .collect();
    ranked.sort_unstable();
    ranked.into_iter().map(|(_, i)| head[i]).collect()
}

/// Full-pool reciprocal-rank fusion. A missing personalised rank contributes zero.
fn fuse_sources<'a>(newest: &[&'a Title], personalised: &[&Title]) -> Vec<&'a Title> {
    let positions: HashMap<_, _> = personalised
        .iter()
        .enumerate()
        .map(|(i, t)| (t.id.as_str(), i))
        .collect();
    let contribution = |i: usize| 1.0 / (11 + i) as f64;
    let mut scored: Vec<_> = newest
        .iter()
        .copied()
        .enumerate()
        .map(|(i, t)| {
            let taste = positions
                .get(t.id.as_str())
                .map_or(0.0, |&pos| contribution(pos));
            (contribution(i) + taste, t)
        })
        .collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    scored.into_iter().map(|(_, t)| t).collect()
}

fn metrics_for_row(
    row: &[&Title],
    truth: &HashSet<&str>,
    baseline: &[&Title],
    previous: &HashSet<String>,
) -> String {
    let (hits10, ndcg10) = metrics(row, truth, 10);
    let (hits5, ndcg5) = metrics(row, truth, 5);
    let (hits24, ndcg24) = metrics(row, truth, LIMIT);
    let ids = |items: &[&Title], k| {
        items
            .iter()
            .take(k)
            .map(|t| t.id.clone())
            .collect::<HashSet<_>>()
    };
    let top10 = ids(row, 10);
    let matched = |k| {
        ids(baseline, k)
            .intersection(&ids(row, k))
            .filter(|id| truth.contains(id.as_str()))
            .count()
    };
    let retained10 = matched(10);
    let retained24 = matched(LIMIT);
    let repeats = top10.intersection(previous).count();
    let mrr = row
        .iter()
        .take(LIMIT)
        .position(|t| truth.contains(t.id.as_str()))
        .map_or(0.0, |i| 1.0 / (i + 1) as f64);
    let genres: HashSet<_> = row
        .iter()
        .take(LIMIT)
        .filter_map(|t| t.features.genres.first())
        .collect();
    format!(
        "{hits10},{ndcg10:.8},{hits24},{ndcg24:.8},{mrr:.8},{retained10},{retained24},{repeats},{},{},{},{hits5},{ndcg5:.8}",
        previous.len(),
        top10.len(),
        genres.len()
    )
}

pub(super) fn run(dir: &Path, part: &str, timing: &str, snapshot_ratings: bool) -> Result<()> {
    let mut records = titles(dir, snapshot_ratings)?;
    let seasons = season_arrivals(dir)?;
    let terms = text_similarity::read_terms(dir)?;
    for r in &mut records {
        r.t.id = format!("{:?}/{}", r.t.kind, r.t.id);
    }
    let tags: text_similarity::Documents = records
        .iter()
        .map(|r| (r.t.id.clone(), r.t.features.keywords.clone()))
        .collect();
    let mut logs = Vec::new();
    for kind in [MediaKind::Movie, MediaKind::Series] {
        let mut log = events(dir, kind)?;
        for e in &mut log {
            e.id = format!("{kind:?}/{}", e.id);
        }
        logs.push(log);
    }
    let mut first: HashMap<&str, i64> = HashMap::new();
    for event in logs
        .iter()
        .flatten()
        .filter(|e| e.signal == Signal::Watched)
    {
        first.entry(&event.id).or_insert(event.time);
    }
    let additions: HashMap<_, _> = records
        .iter()
        .filter_map(|r| Some((r.t.id.as_str(), r.available_at?)))
        .collect();
    let mut cutoffs: BTreeMap<i64, HashSet<&str>> = BTreeMap::new();
    for (&id, &time) in &first {
        let cutoff = if timing == "midnight" {
            time.div_euclid(DAY) * DAY
        } else {
            time
        };
        if additions.get(id).is_some_and(|&added| added < cutoff) {
            cutoffs.entry(cutoff).or_default().insert(id);
        }
    }
    // Use a single mixed timeline, with neither the cutoff nor the history-size
    // requirement depending on which kind is played next.
    cutoffs.retain(|&cutoff, _| {
        first
            .iter()
            .filter(|(id, time)| {
                **time < cutoff && additions.get(**id).is_some_and(|&s| s < cutoff)
            })
            .count()
            >= 4
    });
    let boundary = cutoffs.len() * 3 / 5;
    let mut prev: HashMap<&str, HashSet<String>> = HashMap::new();
    let mut ages = AdditionAge::default();
    println!(
        "timing,split,query,model,candidates,targets,hits10,ndcg10,hits24,ndcg24,mrr24,retained10,retained24,repeated10,prior10,row10,primary_genres24,hits5,ndcg5,cutoff"
    );
    for (index, (cutoff, truth)) in cutoffs.into_iter().enumerate() {
        let split = if index < boundary {
            "validation"
        } else {
            "test"
        };
        let available: Vec<_> = records
            .iter()
            .filter(|r| r.available_at.is_some_and(|s| s < cutoff))
            .map(|r| r.t.clone())
            .collect();
        let mut picks = Vec::new();
        let mut personal = Vec::new();
        let mut recent_kinds = Vec::new();
        let mut seen = HashSet::new();
        let mut prior_counts = Vec::new();
        let kinds = [MediaKind::Movie, MediaKind::Series];
        let histories: Vec<_> = logs
            .iter()
            .zip(kinds)
            .map(|(log, kind)| history(log, kind, cutoff))
            .collect();
        for (h, kind) in histories.iter().zip(kinds) {
            prior_counts.push(
                h.iter()
                    .filter(|i| {
                        i.played == Some(true)
                            && additions.get(i.id.as_str()).is_some_and(|&s| s < cutoff)
                    })
                    .count(),
            );
            seen.extend(
                h.iter()
                    .filter(|i| !i.is_unwatched_intent())
                    .map(|h| h.id.clone()),
            );
            let c = Catalog::new(
                kind,
                &available,
                h,
                cutoff,
                Options {
                    quality: QualityPolicy::LibraryWithoutVotes,
                    ..Default::default()
                },
            );
            let n = Neighbours::new();
            personal.push(c.top_picks(&n, LIMIT));
            let blend = c.top_picks_for_personal_additions(&n, LIMIT);
            let mut recent = blend.clone();
            recent_match::rerank_recent_match(&mut recent, &available, h, LIMIT);
            picks.push(blend);
            recent_kinds.push(recent);
        }
        let mut newest: Vec<_> = available.iter().filter(|t| !seen.contains(&t.id)).collect();
        newest.sort_by_key(|t| Reverse(t.library_added_at));
        let original = interleave(personal[0].clone(), personal[1].clone());
        let current = interleave(picks[0].clone(), picks[1].clone());
        let head = &current[..LIMIT.min(current.len())];
        let mut recent_mixed = head.to_vec();
        recent_match::rerank_recent_match(
            &mut recent_mixed,
            &available,
            histories.iter().flatten(),
            LIMIT,
        );
        let fresh = newest
            .first()
            .and_then(|t| t.library_added_at)
            .is_some_and(|s| cutoff - s <= 7 * DAY);
        let adaptive = if fresh {
            rank_by_age(head, 1, 2)
        } else {
            rank_by_age(head, 2, 1)
        };
        // Allocate scarce early positions in proportion to prior distinct starts,
        // regularised with four pseudo-starts per kind. Reserve order breaks ties.
        let mut shares: Vec<_> = picks
            .iter()
            .enumerate()
            .flat_map(|(k, items)| items.iter().enumerate().map(move |(pos, t)| (k, pos, *t)))
            .collect();
        shares.sort_by(|(a, pa, _), (b, pb, _)| {
            ((2 * pa + 1) * (prior_counts[*b] + 4))
                .cmp(&((2 * pb + 1) * (prior_counts[*a] + 4)))
                .then(a.cmp(b))
        });
        let by_share: Vec<_> = shares.into_iter().map(|(_, _, t)| t).collect();
        let candidates = newest.len();
        let full_fusion = fuse_sources(&newest, &current);
        let learned_age = ages.order(head, cutoff);
        // Score using strictly earlier labels, then update for the next cutoff.
        ages.observe(&newest, &truth, cutoff);
        let mut models = vec![
            ("ranker_alternating", original),
            ("newest_global", newest),
            ("full_rank_fusion", full_fusion),
            ("blend_alternating", current.clone()),
            ("blend_kind_share", by_share),
            ("fixed_newest", rank_by_age(head, 0, 1)),
            ("fixed_equal", rank_by_age(head, 1, 1)),
            ("fixed_adaptive_age", adaptive),
            ("fixed_learned_age", learned_age),
            ("fixed_recent_match", recent_mixed),
            (
                "per_kind_recent_match",
                interleave(recent_kinds[0].clone(), recent_kinds[1].clone()),
            ),
        ];
        let last = prev.get("fixed_repeat_penalty");
        let mut fatigue: Vec<_> = head.iter().copied().enumerate().collect();
        fatigue.sort_by_key(|(i, t)| {
            (
                i + 3 * usize::from(last.is_some_and(|p| p.contains(&t.id))),
                *i,
            )
        });
        models.push((
            "fixed_repeat_penalty",
            fatigue.into_iter().map(|(_, t)| t).collect(),
        ));
        if let Some(seasons) = &seasons {
            let mut by_arrival = head.to_vec();
            by_arrival.sort_by_key(|title| {
                let latest = seasons.get(&title.id).and_then(|dates| {
                    dates[..dates.partition_point(|&ts| ts < cutoff)]
                        .last()
                        .copied()
                });
                Reverse(title.library_added_at.max(latest))
            });
            models.push(("fixed_newest_season", by_arrival));
        }
        if split == "validation"
            && part == split
            && let Some(terms) = &terms
        {
            let seed = histories
                .iter()
                .flatten()
                .filter(|h| {
                    h.played == Some(true)
                        && additions.get(h.id.as_str()).is_some_and(|s| *s < cutoff)
                })
                .filter_map(|h| Some((h.last_watched?, Reverse(h.id.as_str()))))
                .max()
                .map(|(_, id)| id.0);
            models.push((
                "fixed_plot_tfidf",
                text_similarity::rerank(head, &available, seed, terms),
            ));
            models.push((
                "fixed_tag_tfidf",
                text_similarity::rerank(head, &available, seed, &tags),
            ));
        }
        for (name, row) in models {
            let prior = prev.entry(name).or_default();
            if split == part {
                let scores = metrics_for_row(&row, &truth, head, prior);
                println!(
                    "{timing},{split},{index},{name},{candidates},{},{scores},{cutoff}",
                    truth.len()
                );
            }
            *prior = row.iter().take(10).map(|t| t.id.clone()).collect();
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn age_is_learned_from_the_choice_set_with_one_vote_per_query() {
        let cutoff = 100 * DAY;
        let titles: Vec<_> = [1, 2, 3, 40 * DAY]
            .into_iter()
            .enumerate()
            .map(|(i, age)| Title {
                library_added_at: Some(cutoff - age),
                ..Title::new(i.to_string(), MediaKind::Movie)
            })
            .collect();
        let available: Vec<_> = titles.iter().collect();
        let mut age = AdditionAge::default();
        age.observe(&available, &["1", "2"].into(), cutoff);
        assert_eq!(age.chosen, [1.0, 0.0, 0.0, 0.0]);
        assert_eq!(age.opportunities, [0.75, 0.0, 0.0, 0.25]);
    }

    #[test]
    fn feedback_and_progress_after_the_cutoff_cannot_train_a_mixed_shelf() {
        let log = vec![
            Event {
                id: "one".into(),
                time: 10,
                signal: Signal::Watched,
                confirmed_unplayed: false,
            },
            Event {
                id: "two".into(),
                time: 20,
                signal: Signal::Loved,
                confirmed_unplayed: true,
            },
            Event {
                id: "one".into(),
                time: 30,
                signal: Signal::Watched,
                confirmed_unplayed: false,
            },
        ];
        let items = history(&log, MediaKind::Movie, 20);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].last_watched, Some(10));
        assert_eq!(items[0].signal, Signal::Watched);
    }
}
