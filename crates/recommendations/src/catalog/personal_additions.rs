use super::{Catalog, Neighbours, QualityPolicy, Title};
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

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
        let mut newest: Vec<_> = self
            .titles
            .values()
            .copied()
            .filter(|t| self.eligible_with(t, policy))
            .filter_map(|t| Some((t, t.library_added_at.filter(|&s| s <= self.now)?)))
            .collect();
        // For a batch import use taste order first, then stable catalog order.
        newest.sort_by_key(|(t, date)| {
            (
                Reverse(*date),
                positions.get(t.id.as_str()).copied().unwrap_or(usize::MAX),
            )
        });
        if self.profile.processed_count() == 0 {
            return newest.into_iter().take(capacity).map(|(t, _)| t).collect();
        }

        let visible = ranked.len().min(limit);
        blend_dated_ranks(&mut ranked[..visible], self.now);
        let mut seen = HashSet::new();
        newest
            .into_iter()
            .take(3.min(limit))
            .map(|(t, _)| t)
            .chain(ranked)
            .filter(|t| seen.insert(t.id.as_str()))
            .take(capacity)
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
