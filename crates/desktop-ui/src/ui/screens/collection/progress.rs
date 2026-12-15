use super::*;

const MINUTE: u64 = 600_000_000;
const MAX_SEGMENTS: usize = 36;

pub(super) fn duration(ticks: u64) -> String {
    let min = ticks.div_ceil(MINUTE);
    if min >= 60 {
        format!("{}h {:02}m", min / 60, min % 60)
    } else {
        format!("{min} min")
    }
}

pub(super) fn fraction(item: &Item) -> f32 {
    if watched(item) {
        return 1.;
    }
    if let Some(runtime) = item.run_time_ticks.filter(|v| *v > 0)
        && item.position() > 0
    {
        return (item.position() as f64 / runtime as f64).min(1.) as f32;
    }
    item.user_data
        .as_ref()
        .and_then(|d| d.played_percentage)
        .filter(|p| p.is_finite())
        .map_or(0., |p| (p as f32 / 100.).clamp(0., 1.))
}

pub(in crate::ui::screens) struct CollectionStats {
    total: usize,
    movies: usize,
    finished: usize,
    years: Option<String>,
    runtime: Option<u64>,
    remaining: Option<u64>,
    pub(in crate::ui::screens) progress: Vec<f32>,
}

impl CollectionStats {
    pub(in crate::ui::screens) fn new(items: &[Item]) -> Self {
        let years = items.iter().filter_map(Item::collection_year);
        let years = years.clone().min().zip(years.max()).map(|(a, b)| {
            if a == b {
                a.to_string()
            } else {
                format!("{a}–{b}")
            }
        });
        let movies = items.iter().filter(|i| i.kind == "Movie");
        let count = movies.clone().count();
        let finished = movies.clone().filter(|i| watched(i)).count();
        let runtime = movies.clone().try_fold(0u64, |n, i| {
            n.checked_add(i.run_time_ticks.filter(|t| *t > 0)?)
        });
        let remaining = remaining_films(items).try_fold(0u64, |n, i| {
            n.checked_add(
                i.run_time_ticks
                    .filter(|t| *t > 0)?
                    .saturating_sub(i.position()),
            )
        });
        // Group adjacent films only when individual slivers would be unreadable.
        let groups = count.min(MAX_SEGMENTS);
        let mut progress = vec![0.; groups];
        let mut sizes = [0usize; MAX_SEGMENTS];
        for (i, movie) in movies.enumerate() {
            let bin = i * groups / count;
            progress[bin] += fraction(movie);
            sizes[bin] += 1;
        }
        for (value, size) in progress.iter_mut().zip(sizes) {
            *value /= size as f32;
        }
        Self {
            total: items.len(),
            movies: count,
            finished,
            years,
            runtime,
            remaining,
            progress,
        }
    }

    pub(in crate::ui::screens) fn count(&self) -> String {
        let noun = if self.total == self.movies && self.total > 0 {
            "film"
        } else {
            "title"
        };
        format!(
            "{} {noun}{}",
            self.total,
            if self.total == 1 { "" } else { "s" }
        )
    }

    pub(in crate::ui::screens) fn caption(&self) -> String {
        let mut parts = self.years.iter().cloned().collect::<Vec<_>>();
        if self.movies > 0 {
            parts.push(
                if self.movies == self.finished && self.total == self.movies {
                    "✓ All watched".to_owned()
                } else {
                    let noun = if self.movies == self.total {
                        ""
                    } else if self.movies == 1 {
                        " film"
                    } else {
                        " films"
                    };
                    format!("{} of {}{noun} watched", self.finished, self.movies)
                },
            );
        }
        parts.join("  ·  ")
    }

    pub(super) fn marathon(&self) -> Option<String> {
        let qualifier = if self.movies == self.total {
            ""
        } else {
            " of film time"
        };
        if self.movies > self.finished && self.remaining != self.runtime {
            self.remaining
                .filter(|t| *t > 0)
                .map(|t| format!("{}{} left", duration(t), qualifier))
        } else {
            self.runtime
                .filter(|t| *t > 0)
                .map(|t| format!("{}{} total", duration(t), qualifier))
        }
    }
}

pub(in crate::ui::screens) fn progress_track(values: &[f32], accent: Rgba) -> Div {
    div()
        .flex()
        .h(px(4.))
        .gap(px(if values.len() > 18 { 2. } else { 4. }))
        .children(values.iter().map(|&value| {
            div()
                .flex_1()
                .h_full()
                .rounded_full()
                .bg(rgba(0xffffff35))
                .when(value > 0., |d| {
                    d.child(div().h_full().w(relative(value)).rounded_full().bg(accent))
                })
        }))
}

#[cfg(test)]
mod tests {
    use super::{CollectionStats, Item, MAX_SEGMENTS, MINUTE};

    fn film(year: u32, minutes: Option<u64>, pos: u64, played: bool) -> Item {
        serde_json::from_value(serde_json::json!({
            "Id": year.to_string(),
            "Name": "Film",
            "Type": "Movie",
            "ProductionYear": year,
            "RunTimeTicks": minutes.map(|m| m * MINUTE),
            "UserData": {"PlaybackPositionTicks": pos * MINUTE, "Played": played}
        }))
        .unwrap()
    }

    #[test]
    fn collection_dates_follow_release_order_and_ignore_placeholder_years() {
        let mut earlier = film(1991, None, 0, false);
        earlier.premiere_date = Some("1989-06-01T00:00:00Z".into());
        let mut undated = film(1, None, 0, false);
        undated.premiere_date = Some("0001-01-01T00:00:00Z".into());
        let mut fallback = film(1990, None, 0, false);
        fallback.premiere_date = undated.premiere_date.clone();
        let stats = CollectionStats::new(&[earlier, fallback, undated]);
        assert_eq!(stats.years.as_deref(), Some("1989–1990"));
    }

    #[test]
    fn marathon_counts_unfinished_time_and_skips_complete_films() {
        let mut set = [
            film(1989, Some(108), 34, false),
            film(1985, Some(116), 0, true),
            film(1990, Some(118), 0, false),
        ];
        let s = CollectionStats::new(&set);
        assert_eq!(s.count(), "3 films");
        assert_eq!(s.caption(), "1985–1990  ·  1 of 3 watched");
        assert_eq!(s.progress, [34. / 108., 1., 0.]);
        assert_eq!(s.marathon().as_deref(), Some("3h 12m left"));
        for f in &mut set {
            f.user_data.as_mut().unwrap().played = Some(true)
        }
        let s = CollectionStats::new(&set);
        assert!(s.caption().contains("All watched"));
        assert_eq!(s.marathon().as_deref(), Some("5h 42m total"));
    }

    #[test]
    fn mixed_sets_missing_runtime_and_stale_positions_do_not_claim_completion() {
        let mut show = film(2018, None, 0, false);
        show.kind = "Series".into();
        let mixed = CollectionStats::new(&[show.clone(), film(2019, Some(80), 0, true)]);
        assert_eq!(mixed.caption(), "2018–2019  ·  1 of 1 film watched");
        let s = CollectionStats::new(&[
            show,
            film(2019, None, 0, false),
            film(2020, Some(50), 51, false),
        ]);
        assert_eq!(s.count(), "3 titles");
        assert_eq!(s.progress, [0., 1.]);
        assert_eq!(s.marathon(), None);
        assert!(!s.caption().contains("All watched"));
        assert!(CollectionStats::new(&[]).progress.is_empty());
    }

    #[test]
    fn long_sets_keep_progress_bounded() {
        let set = vec![film(2018, Some(90), 45, false); 1001];
        let s = CollectionStats::new(&set);
        assert_eq!(s.progress, vec![0.5; MAX_SEGMENTS]);
    }
}
