use rustyfin_recommendations::{Interaction, MediaKind, Signal, Title};
use std::cmp::Reverse;
use std::collections::HashMap;

/// A move attributed to agreement with the most recent eligible positive watch.
/// Ranks are one-based positions on the original and reranked shelves.
#[derive(Debug, PartialEq)]
pub struct RecentMatchPromotion<'a> {
    pub title_id: &'a str,
    pub seed_id: &'a str,
    pub similarity: f64,
    pub previous_rank: usize,
    pub rank: usize,
}

pub(super) fn genre_weights(documents: usize, counts: HashMap<&str, usize>) -> HashMap<&str, f64> {
    counts
        .into_iter()
        .map(|(genre, count)| {
            let idf = 1.0 + ((1.0 + documents as f64) / (1.0 + count as f64)).ln();
            (genre, idf * idf)
        })
        .collect()
}

fn unique_genres(title: &Title) -> impl Iterator<Item = &str> {
    let genres = &title.features.genres;
    genres
        .iter()
        .enumerate()
        .filter(|(i, g)| !g.is_empty() && !genres[..*i].contains(g))
        .map(|(_, g)| g.as_str())
}

pub(super) fn similarity(a: &Title, b: &Title, weights: &HashMap<&str, f64>) -> f64 {
    let weight = |g: &str| weights.get(g).copied().unwrap_or(1.0);
    let mass = |t: &Title| unique_genres(t).map(weight).sum::<f64>();
    let denom = (mass(a) * mass(b)).sqrt();
    if denom == 0.0 {
        return 0.0;
    }
    let overlap = unique_genres(a)
        .filter(|g| b.features.genres.iter().any(|key| key == g))
        .map(weight)
        .sum::<f64>();
    let year_factor = match (a.features.year, b.features.year) {
        (Some(x), Some(y)) => 0.5 + 0.5 * (1.0 - f64::from(x.abs_diff(y)) / 20.0).max(0.0),
        _ => 1.0,
    };
    (overlap / denom) * year_factor
}

/// Experimentally reorder the displayed head using the latest dated, played positive title.
/// Supply an as-of snapshot of one account. A mixed-kind row uses its most recent
/// positive across the kinds present. The full library supplies genre document frequencies.
/// Equal similarities preserve order, the reserve is untouched and no vote input is used.
pub fn rerank_recent_match<'a, 'h>(
    row: &mut [&'a Title],
    library: impl IntoIterator<Item = &'a Title>,
    history: impl IntoIterator<Item = &'h Interaction>,
    display_limit: usize,
) -> Vec<RecentMatchPromotion<'a>> {
    let end = row.len().min(display_limit);
    let head = &mut row[..end];
    if head.len() < 2 {
        return Vec::new();
    }
    let movies = head.iter().any(|t| t.kind == MediaKind::Movie);
    let series = head.iter().any(|t| t.kind == MediaKind::Series);
    let valid_kind = |kind| match kind {
        MediaKind::Movie => movies,
        MediaKind::Series => series,
    };
    // Missing seed metadata may occur after a library edit. Select the latest
    // usable positive title by intersecting the history with this snapshot.
    let watched: HashMap<_, _> = history
        .into_iter()
        .filter(|h| {
            valid_kind(h.kind)
                && h.played != Some(false)
                && matches!(h.signal, Signal::Watched | Signal::Liked | Signal::Loved)
        })
        .filter_map(|h| Some(((h.kind, h.id.as_str()), h.last_watched?)))
        .fold(HashMap::new(), |mut dates, (id, time)| {
            dates
                .entry(id)
                .and_modify(|date: &mut i64| *date = (*date).max(time))
                .or_insert(time);
            dates
        });
    if watched.is_empty() {
        return vec![];
    }
    let mut seed: Option<(&Title, i64)> = None;
    let mut documents = 0_usize;
    let mut df = HashMap::new();
    for t in library.into_iter().filter(|t| valid_kind(t.kind)) {
        documents += 1;
        for genre in unique_genres(t) {
            *df.entry(genre).or_insert(0_usize) += 1;
        }
        if let Some(&date) = watched.get(&(t.kind, t.id.as_str()))
            && seed.is_none_or(|(s, time)| {
                (Reverse(date), t.id.as_str()) < (Reverse(time), s.id.as_str())
            })
        {
            seed = Some((t, date));
        }
    }
    let Some((seed, _)) = seed else {
        return vec![];
    };
    let weights = genre_weights(documents, df);
    let scores: Vec<_> = head.iter().map(|t| similarity(t, seed, &weights)).collect();
    let mut by_similarity: Vec<_> = (0..head.len()).collect();
    by_similarity.sort_by(|&a, &b| scores[b].total_cmp(&scores[a]));
    let mut fused: Vec<_> = by_similarity
        .into_iter()
        .enumerate()
        .map(|(rank, old)| (2 * old + rank, old, head[old]))
        .collect();
    fused.sort_by_key(|&(score, old, _)| (score, old));
    let mut promoted = vec![];
    for (new, (_, old, title)) in fused.into_iter().enumerate() {
        head[new] = title;
        if new < old && scores[old] > 0.0 {
            promoted.push(RecentMatchPromotion {
                title_id: &title.id,
                seed_id: &seed.id,
                similarity: scores[old],
                previous_rank: old + 1,
                rank: new + 1,
            });
        }
    }
    promoted
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latest_play_moves_a_matching_card_within_the_displayed_head() {
        let titles: Vec<_> = ["crime", "music", "war", "western", "crime", "crime"]
            .iter()
            .enumerate()
            .map(|(i, g)| {
                let mut t = Title::new(i.to_string(), MediaKind::Movie);
                t.features.genres.push(g.to_string());
                t
            })
            .collect();
        let mut seen = Interaction::new("0", MediaKind::Movie, Signal::Watched);
        seen.last_watched = Some(10);
        let mut unplayed = Interaction::new("1", MediaKind::Movie, Signal::Loved);
        unplayed.played = Some(false);
        unplayed.last_watched = Some(20);
        let mut row: Vec<_> = titles.iter().skip(1).collect();
        let reasons = rerank_recent_match(&mut row, &titles, &[seen, unplayed], 4);
        assert_eq!(
            row.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
            ["1", "2", "4", "3", "5"]
        );
        assert_eq!(reasons.len(), 1);
        assert_eq!(
            (
                reasons[0].title_id,
                reasons[0].seed_id,
                reasons[0].previous_rank,
                reasons[0].rank
            ),
            ("4", "0", 4, 3)
        );
        assert!((reasons[0].similarity - 1.0).abs() < 1e-10);
    }
}
