use super::{Catalog, Neighbours, QualityPolicy, Title};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};

impl<'a> Catalog<'a> {
    /// Top Picks for a viewer who adds titles with the intention of watching them.
    /// The first three slots go to the newest eligible additions. The rest blend
    /// personalised rank and addition rank. Both stages ignore vote counts and
    /// vote bands. History, visibility and year filters still apply.
    ///
    /// Returns a reserve like `top_picks`. With no usable profile the reserve is
    /// filled from dated additions. Missing and future dates cannot earn promotion.
    pub fn top_picks_for_personal_additions(
        &self,
        related: &Neighbours,
        limit: usize,
    ) -> Vec<&'a Title> {
        let capacity = limit.saturating_mul(3).min(100);
        if capacity == 0 {
            return Vec::new();
        }
        let policy = QualityPolicy::LibraryWithoutVotes;
        let mut ranked = self.ranked_top_picks(related, limit, policy);
        let positions: HashMap<_, _> = ranked
            .iter()
            .enumerate()
            .map(|(i, t)| (t.id.as_str(), i))
            .collect();
        let cold = self.profile.processed_count() == 0;
        let slots = if cold { capacity } else { 3.min(limit) };
        let newest = self.newest_eligible(&positions, slots);
        if cold {
            return newest;
        }

        let visible = ranked.len().min(limit);
        blend_dated_ranks(&mut ranked[..visible], self.now);
        let mut seen = HashSet::new();
        newest
            .into_iter()
            .chain(ranked)
            .filter(|t| seen.insert(t.id.as_str()))
            .take(capacity)
            .collect()
    }

    fn newest_eligible(&self, positions: &HashMap<&str, usize>, slots: usize) -> Vec<&'a Title> {
        // The largest key is the worst retained title. Break date ties by taste
        // and then catalog position to reproduce the stable order of a full sort.
        let mut best = BinaryHeap::<(Reverse<i64>, usize, usize)>::with_capacity(slots);
        for (index, &title) in self.titles.values().enumerate() {
            let Some(date) = title.library_added_at.filter(|&s| s <= self.now) else {
                continue;
            };
            let date = Reverse(date);
            if best.len() == slots && best.peek().is_some_and(|worst| date > worst.0) {
                continue;
            }
            if !self.eligible_with(title, QualityPolicy::LibraryWithoutVotes) {
                continue;
            }
            let rank = positions
                .get(title.id.as_str())
                .copied()
                .unwrap_or(usize::MAX);
            let key = (date, rank, index);
            if best.len() < slots {
                best.push(key);
            } else if let Some(mut worst) = best.peek_mut()
                && key < *worst
            {
                *worst = key;
            }
        }
        best.into_sorted_vec()
            .into_iter()
            .map(|(_, _, index)| self.titles[index])
            .collect()
    }
}

fn blend_dated_ranks(row: &mut [&Title], now: i64) {
    let slots: Vec<_> = row
        .iter()
        .enumerate()
        .filter_map(|(i, t)| t.library_added_at.filter(|&s| s <= now).map(|_| i))
        .collect();
    let mut by_date = slots.clone();
    by_date.sort_by_key(|&i| Reverse(row[i].library_added_at));
    // Sum the two ordinal ranks. Undated cards keep their slots during fusion.
    let mut scores: Vec<_> = slots
        .iter()
        .zip(by_date)
        .map(|(&date_rank, taste_rank)| (date_rank + taste_rank, taste_rank, row[taste_rank]))
        .collect();
    scores.sort_unstable_by_key(|&(score, taste_rank, _)| (score, taste_rank));
    for (slot, (_, _, title)) in slots.into_iter().zip(scores) {
        row[slot] = title;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MediaKind;

    #[test]
    fn bounded_newest_selection_matches_stable_sort_at_each_capacity() {
        let mut titles: Vec<_> = (0..173)
            .map(|i| Title {
                library_added_at: (i % 9 != 0).then_some((i * 29) % 18),
                ..Title::new(i.to_string(), MediaKind::Movie)
            })
            .collect();
        titles.push(titles[10].clone());
        let options = crate::Options {
            hidden_ids: ["19".to_owned(), "72".to_owned()].into(),
            ..Default::default()
        };
        let history = [crate::Interaction::new(
            "49",
            MediaKind::Movie,
            crate::Signal::Watched,
        )];
        let catalog = Catalog::new(MediaKind::Movie, &titles, &history, 11, options);
        let positions: HashMap<_, _> = titles
            .iter()
            .take(60)
            .rev()
            .enumerate()
            .map(|(p, t)| (t.id.as_str(), p))
            .collect();
        let mut expected: Vec<_> = catalog
            .titles
            .values()
            .copied()
            .filter(|t| catalog.eligible_with(t, QualityPolicy::LibraryWithoutVotes))
            .filter(|t| t.library_added_at.is_some_and(|d| d <= 11))
            .collect();
        expected.sort_by_key(|t| {
            (
                Reverse(t.library_added_at),
                positions.get(t.id.as_str()).copied().unwrap_or(usize::MAX),
            )
        });
        for count in [1, 2, 3, 24, 72, 100] {
            let actual = catalog.newest_eligible(&positions, count);
            assert!(
                actual
                    .iter()
                    .map(|t| &t.id)
                    .eq(expected.iter().take(count).map(|t| &t.id))
            );
        }
    }

    #[test]
    fn rank_sum_keeps_undated_slots_and_breaks_ties_by_taste() {
        let titles: Vec<_> = [Some(1), None, Some(3), Some(11), Some(3), Some(9)]
            .into_iter()
            .enumerate()
            .map(|(i, date)| Title {
                library_added_at: date,
                ..Title::new(i.to_string(), MediaKind::Movie)
            })
            .collect();
        let mut row: Vec<_> = titles.iter().collect();
        blend_dated_ranks(&mut row, 10);
        assert_eq!(
            row.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
            ["2", "1", "0", "3", "5", "4"]
        );
    }
}
