//! Media positions in seconds and Jellyfin's 100 ns ticks.
use crate::jellyfin::Chapter;

const TICKS_PER_SECOND: u64 = 10_000_000;

pub fn seconds_from_ticks(ticks: u64) -> f64 {
    ticks as f64 / TICKS_PER_SECOND as f64
}

pub fn whole_seconds_from_ticks(ticks: u64) -> u64 {
    ticks / TICKS_PER_SECOND
}

/// Truncates fractional ticks. Negative and NaN positions map to zero.
/// Values above the representable range saturate.
pub fn ticks_from_seconds(seconds: f64) -> u64 {
    (seconds * TICKS_PER_SECOND as f64) as u64
}

/// Indices into a Jellyfin chapter list in timestamp order.
#[derive(Debug, PartialEq, Eq)]
pub struct ChapterNavigation {
    pub current: Option<usize>,
    pub previous: Option<usize>,
    pub next: Option<usize>,
}

pub fn chapter_navigation(chapters: &[Chapter], position: f64) -> ChapterNavigation {
    ChapterNavigation {
        current: chapters
            .partition_point(|c| c.start_seconds() <= position)
            .checked_sub(1),
        previous: chapters
            .iter()
            .rposition(|c| c.start_seconds() < position - 2.),
        next: chapters
            .iter()
            .position(|c| c.start_seconds() > position + 0.25),
    }
}

pub fn chapter_at_ticks(chapters: &[Chapter], position: u64) -> Option<usize> {
    chapters
        .partition_point(|c| c.start_position_ticks <= position)
        .checked_sub(1)
}

impl Chapter {
    pub fn start_seconds(&self) -> f64 {
        seconds_from_ticks(self.start_position_ticks)
    }

    /// A marker in the interior of a seekable timeline.
    pub fn marker_fraction(&self, duration: f64) -> Option<f64> {
        let start = self.start_seconds();
        (duration.is_finite() && start > 0. && start < duration).then(|| start / duration)
    }
}

pub fn chapter_progress(position: u64, start: u64, end: Option<u64>) -> Option<f32> {
    let duration = end?.checked_sub(start).filter(|n| *n > 0)?;
    Some((position.saturating_sub(start).min(duration) as f64 / duration as f64) as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamps_preserve_the_existing_precision_and_saturation() {
        assert_eq!(seconds_from_ticks(41_700_000), 4.17);
        assert_eq!(whole_seconds_from_ticks(41_700_000), 4);
        assert_eq!(ticks_from_seconds(4.17), 41_700_000);
        assert_eq!(ticks_from_seconds(0.000_000_19), 1);
        assert_eq!(ticks_from_seconds(-1.), 0);
        assert_eq!(ticks_from_seconds(f64::NAN), 0);
    }

    #[test]
    fn chapters_keep_the_previous_restart_and_next_thresholds() {
        let chapters = [0, 10, 20].map(|at| Chapter {
            image_tag: None,
            name: None,
            start_position_ticks: at * TICKS_PER_SECOND,
        });
        assert_eq!(
            chapter_at_ticks(&chapters, ticks_from_seconds(10.)),
            Some(1)
        );
        assert_eq!(
            chapter_navigation(&chapters, 10.),
            ChapterNavigation {
                current: Some(1),
                previous: Some(0),
                next: Some(2),
            }
        );
        assert_eq!(chapter_navigation(&chapters, 12.).previous, Some(0));
        assert_eq!(chapter_navigation(&chapters, 12.001).previous, Some(1));
        assert_eq!(chapter_navigation(&chapters, 19.75).next, None);
        assert_eq!(chapter_navigation(&[], 12.).current, None);
        assert_eq!(chapters[0].marker_fraction(20.), None);
        assert_eq!(chapters[1].marker_fraction(20.), Some(0.5));
        assert_eq!(chapters[2].marker_fraction(20.), None);
    }
}
