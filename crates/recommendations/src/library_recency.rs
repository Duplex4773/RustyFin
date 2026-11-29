use crate::{Interaction, Signal, Title};
use indexmap::IndexMap;

pub(super) struct LibraryRecency {
    sorted_dates: Vec<i64>,
    preference: f64,
}

impl LibraryRecency {
    /// Fraction of then-available titles that were newer, with midranks for tied additions.
    fn newer_fraction(dates: &[i64], added: i64) -> f64 {
        let before = dates.partition_point(|&s| s < added);
        let through = dates.partition_point(|&s| s <= added);
        (dates.len() - through) as f64 / dates.len() as f64
            + (through - before) as f64 / (2.0 * dates.len() as f64)
    }

    pub(super) fn new(titles: &IndexMap<&str, &Title>, history: &[&Interaction], now: i64) -> Self {
        let mut sorted_dates: Vec<_> = titles
            .values()
            .filter_map(|t| t.library_added_at.filter(|&s| s <= now))
            .collect();
        sorted_dates.sort_unstable();
        let mut preference = 0.0;
        let mut total_weight = 0.0;
        let mut count = 0;
        for i in history {
            if i.played == Some(false) {
                continue;
            }
            let weight = match i.signal {
                Signal::Loved => 2.5,
                Signal::Liked => 1.5,
                Signal::Watched => 1.0,
                _ => continue,
            };
            let Some(when) = i.last_watched.filter(|&s| s <= now) else {
                continue;
            };
            let Some(added) = titles
                .get(i.id.as_str())
                .and_then(|t| t.library_added_at)
                .filter(|&s| s <= when)
            else {
                continue;
            };
            let available = sorted_dates.partition_point(|&s| s <= when);
            if available < 2 {
                continue;
            }
            let fraction = Self::newer_fraction(&sorted_dates[..available], added);
            preference += weight * (1.0 - 2.0 * fraction);
            total_weight += weight;
            count += 1;
        }
        // Four neutral observations shrink a short watch history toward the existing ranker.
        preference = if count >= 4 {
            preference / (4.0 + total_weight)
        } else {
            0.0
        };
        Self {
            sorted_dates,
            preference,
        }
    }

    pub(super) fn adjustment(&self, added: Option<i64>) -> f64 {
        let Some(added) = added else {
            return 0.0;
        };
        if self.preference == 0.0 || self.sorted_dates.last().is_none_or(|&last| added > last) {
            return 0.0;
        }
        let p = Self::newer_fraction(&self.sorted_dates, added);
        0.8 * self.preference * ((-p.ln()).min(4.0) - 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MediaKind;

    fn title(i: i64) -> Title {
        Title {
            library_added_at: Some(i * 10),
            ..Title::new(i.to_string(), MediaKind::Movie)
        }
    }

    fn watch(i: i64, time: i64) -> Interaction {
        Interaction {
            last_watched: Some(time),
            played: Some(true),
            ..Interaction::new(i.to_string(), MediaKind::Movie, Signal::Watched)
        }
    }

    fn fit(titles: &[Title], history: &[Interaction], now: i64) -> LibraryRecency {
        let catalog = titles.iter().map(|t| (t.id.as_str(), t)).collect();
        LibraryRecency::new(&catalog, &history.iter().collect::<Vec<_>>(), now)
    }

    #[test]
    fn the_same_catalog_can_learn_opposite_preferences() {
        let titles: Vec<_> = (1..=16).map(title).collect();
        let fresh: Vec<_> = (9..=12).map(|i| watch(i, i * 10 + 1)).collect();
        let older: Vec<_> = (1..=4).map(|i| watch(i, 121)).collect();
        let fresh = fit(&titles, &fresh, 161);
        let older = fit(&titles, &older, 161);
        assert!(fresh.adjustment(Some(160)) > fresh.adjustment(Some(10)));
        assert!(older.adjustment(Some(160)) < older.adjustment(Some(10)));
        assert_eq!(fresh.adjustment(None), 0.0);
        assert_eq!(fresh.adjustment(Some(162)), 0.0);
    }

    #[test]
    fn invalid_dates_and_an_unplayed_favourite_do_not_establish_a_pattern() {
        let mut titles: Vec<_> = (1..=12).map(title).collect();
        titles[4].library_added_at = None;
        let mut h: Vec<_> = (5..=7).map(|i| watch(i, i * 10 + 1)).collect();
        h.extend([watch(8, 75), watch(9, 1000)]);
        h.push(Interaction {
            signal: Signal::Loved,
            played: Some(false),
            ..watch(10, 110)
        });
        assert_eq!(fit(&titles, &h, 125).adjustment(Some(120)), 0.0);
    }

    #[test]
    fn imports_with_identical_timestamps_have_equal_midranks() {
        assert_eq!(LibraryRecency::newer_fraction(&[10, 10, 10, 10], 10), 0.5);
        assert_eq!(LibraryRecency::newer_fraction(&[10, 10, 20, 30], 10), 0.75);
        let mut titles: Vec<_> = (1..=6).map(title).collect();
        for t in &mut titles {
            t.library_added_at = Some(10);
        }
        let h: Vec<_> = (1..=4).map(|i| watch(i, 12)).collect();
        assert_eq!(fit(&titles, &h, 20).adjustment(Some(10)), 0.0);
    }
}
