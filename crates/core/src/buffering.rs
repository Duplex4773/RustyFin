//! Renderer-independent buffered positions and read-ahead sizing.
use std::{
    num::NonZeroU32,
    time::{Duration, Instant},
};

pub type BufferedRange = (f64, f64);

pub fn buffered_range(start: f64, end: f64) -> Option<BufferedRange> {
    (start.is_finite() && end.is_finite() && end > start.max(0.)).then_some((start.max(0.), end))
}

pub fn range_to_duration(start: f64, end: f64, duration: f64) -> Option<BufferedRange> {
    let (start, end) = buffered_range(start, end)?;
    if !duration.is_finite() || duration <= 0. {
        return None;
    }
    buffered_range(start.min(duration), end.min(duration))
}

pub fn fraction(end: f64, duration: f64) -> f32 {
    if duration.is_finite() && duration > 0. && end.is_finite() {
        (end / duration).clamp(0., 1.) as f32
    } else {
        0.
    }
}

pub fn ahead_of(position: f64, ranges: &[BufferedRange]) -> Option<f64> {
    ranges
        .iter()
        .find_map(|&(start, end)| (start <= position && position <= end).then_some(end - position))
}

/// Shared total bitrate choices, in bits per second, from highest to lowest.
pub const BITRATE_LIMITS: [u32; 8] = [
    20_000_000, 12_000_000, 8_000_000, 5_000_000, 3_000_000, 2_000_000, 1_000_000, 500_000,
];

/// The next preset at least 25% below the effective current bitrate.
pub fn remote_step_limit(baseline: u64, remote_cap: Option<NonZeroU32>) -> Option<NonZeroU32> {
    let ceiling = baseline.saturating_mul(3) / 4;
    BITRATE_LIMITS
        .iter()
        .copied()
        .find(|&rate| u64::from(rate) <= ceiling && remote_cap.is_none_or(|cap| rate <= cap.get()))
        .and_then(NonZeroU32::new)
}

/// A host reports timings from its active renderer. Set `eligible` only for
/// automatic quality on a confirmed remote, seekable stream after the first frame.
#[derive(Clone, Copy)]
pub struct RemoteQualitySample {
    pub now: Instant,
    pub opened_at: Instant,
    pub position: f64,
    pub duration: f64,
    pub eligible: bool,
    pub paused: bool,
    pub seeking: bool,
    pub buffering: bool,
}

/// Evidence for a single bitrate reduction during a title. Feed only confirmed
/// cache stalls after playback starts. Reset the sample window on user pauses
/// and seeks so the deliberate interruption does not count as buffering.
#[derive(Default)]
pub struct RemoteQuality {
    window: Option<Instant>,
    last_stall: Option<Instant>,
    stalled: Duration,
    ignore_until: Option<Instant>,
    attempted: bool,
}

impl RemoteQuality {
    pub fn reset_samples(&mut self) {
        self.window = None;
        self.last_stall = None;
        self.stalled = Duration::ZERO;
    }

    pub fn after_seek(&mut self, now: Instant) {
        self.reset_samples();
        self.ignore_until = Some(now + Duration::from_secs(3));
    }

    /// Choose a single automatic bitrate reduction using confirmed playback stalls.
    pub fn step_down(
        &mut self,
        sample: RemoteQualitySample,
        source_bitrate: Option<u64>,
        active_cap: Option<NonZeroU32>,
        remote_cap: Option<NonZeroU32>,
    ) -> Option<NonZeroU32> {
        if sample.seeking {
            self.after_seek(sample.now);
        }
        if !sample.eligible
            || sample.paused
            || sample.seeking
            || sample.now.saturating_duration_since(sample.opened_at) < Duration::from_secs(4)
            || (sample.duration > 0. && sample.duration - sample.position < 5.)
        {
            self.reset_samples();
            return None;
        }
        let baseline = source_bitrate
            .filter(|&rate| rate > 0)
            .into_iter()
            .chain(active_cap.map(|cap| u64::from(cap.get())))
            .min()?;
        let target = remote_step_limit(baseline, remote_cap)?;
        self.observe(sample.now, sample.buffering).then_some(target)
    }

    /// Returns true once, after six seconds of stalls within a thirty-second window.
    pub fn observe(&mut self, now: Instant, buffering: bool) -> bool {
        if self.attempted || self.ignore_until.is_some_and(|until| now < until) {
            return false;
        }
        if self
            .window
            .is_some_and(|start| now.saturating_duration_since(start) >= Duration::from_secs(30))
        {
            self.reset_samples();
        }
        if !buffering {
            self.last_stall = None;
            return false;
        }
        self.window.get_or_insert(now);
        if let Some(last) = self.last_stall.replace(now) {
            let interval = now.saturating_duration_since(last);
            // A missing poll is not proof that the cache was empty in between.
            if interval <= Duration::from_secs(1) {
                self.stalled += interval;
            }
        }
        if self.stalled >= Duration::from_secs(6) {
            self.attempted = true;
        }
        self.attempted
    }
}

/// mpv uses bytes for packet limits and seconds for local and network read-ahead.
#[derive(Debug, PartialEq, Eq)]
pub struct MpvBufferBudget {
    pub seconds: u32,
    pub max_bytes: u64,
    pub back_bytes: Option<u64>,
    pub disk_cache: bool,
}

impl MpvBufferBudget {
    pub fn new(seconds: Option<u32>, local: bool, seekable: bool, bitrate: Option<u64>) -> Self {
        let ahead = seconds.unwrap_or(if local { 1 } else { i32::MAX as u32 });
        let bytes_per_second = bitrate.filter(|rate| *rate > 0).unwrap_or(64_000_000) / 8;
        let estimated_bytes = bytes_per_second.saturating_mul(u64::from(ahead));
        let history =
            (!local && seekable).then(|| bytes_per_second.saturating_mul(45).max(64 * 1024 * 1024));
        let disk_cache = history.is_some_and(|back| {
            seconds.is_none() || estimated_bytes.saturating_add(back) > 256 * 1024 * 1024
        });
        let max_bytes = if disk_cache {
            // mpv counts only packet metadata against this limit with disk caching.
            1024 * 1024 * 1024
        } else {
            estimated_bytes
                .saturating_mul(2)
                .clamp(128 * 1024 * 1024, 1024 * 1024 * 1024)
        };
        Self {
            seconds: ahead,
            max_bytes,
            back_bytes: history.map(|back| {
                if disk_cache {
                    // Disk-backed packets spend only metadata against this limit.
                    64 * 1024 * 1024
                } else {
                    back
                }
            }),
            disk_cache,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn step_down_observes_playback_and_the_active_rendition_limit() {
        let opened_at = Instant::now();
        let sample = RemoteQualitySample {
            opened_at,
            now: opened_at,
            position: 10.,
            duration: 120.,
            eligible: true,
            paused: false,
            seeking: false,
            buffering: true,
        };
        let mut state = RemoteQuality::default();
        let active = NonZeroU32::new(8_000_000);
        let remote = NonZeroU32::new(5_000_000);
        let observe = |state: &mut RemoteQuality, seconds: u64, base: RemoteQualitySample| {
            state
                .step_down(
                    RemoteQualitySample {
                        now: opened_at + Duration::from_secs(seconds),
                        ..base
                    },
                    Some(20_000_000),
                    active,
                    remote,
                )
                .map(NonZeroU32::get)
        };
        for seconds in 0..6 {
            assert_eq!(observe(&mut state, seconds, sample), None);
        }
        assert_eq!(
            observe(
                &mut state,
                6,
                RemoteQualitySample {
                    seeking: true,
                    ..sample
                }
            ),
            None
        );
        for seconds in 7..15 {
            assert_eq!(observe(&mut state, seconds, sample), None);
        }
        assert_eq!(observe(&mut state, 15, sample), Some(5_000_000));
        assert_eq!(observe(&mut state, 16, sample), None);
    }

    #[test]
    fn remote_quality_counts_confirmed_stalls_once_and_ignores_seek_and_stale_samples() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut quality = RemoteQuality::default();
        quality.after_seek(start);
        for t in (0..3_000).step_by(200) {
            assert!(!quality.observe(at(t), true));
        }
        for t in (3_000..5_000).step_by(200) {
            assert!(!quality.observe(at(t), true));
        }
        assert!(!quality.observe(at(15_000), true)); // Missed polls don't count.
        for t in (15_200..17_200).step_by(200) {
            assert!(!quality.observe(at(t), true));
        }
        assert!(!quality.observe(at(17_200), false));
        // 3.8 seconds of confirmed buffering, then a later stall tips it over.
        for t in (20_000..22_200).step_by(200) {
            assert!(!quality.observe(at(t), true));
        }
        assert!(quality.observe(at(22_200), true));
        quality.reset_samples();
        assert!(!quality.observe(at(23_000), true));
        assert!(!quality.observe(at(24_000), true));
    }

    #[test]
    fn read_ahead_uses_disk_for_large_remote_seekable_files_only() {
        assert_eq!(
            MpvBufferBudget::new(None, true, true, None),
            MpvBufferBudget {
                seconds: 1,
                max_bytes: 128 * 1024 * 1024,
                back_bytes: None,
                disk_cache: false,
            }
        );
        assert!(MpvBufferBudget::new(Some(120), false, true, Some(64_000_000)).disk_cache);
        assert!(!MpvBufferBudget::new(Some(120), false, false, Some(64_000_000)).disk_cache);
        assert!(MpvBufferBudget::new(None, false, true, None).disk_cache);
        assert_eq!(
            MpvBufferBudget::new(Some(30), false, true, Some(10_000_000)).back_bytes,
            Some(64 * 1024 * 1024)
        );
        assert_eq!(
            MpvBufferBudget::new(Some(30), false, false, None).back_bytes,
            None
        );
    }

    #[test]
    fn buffered_gaps_are_preserved_and_invalid_extents_are_ignored() {
        assert_eq!(range_to_duration(-2., 30., 20.), Some((0., 20.)));
        assert_eq!(range_to_duration(21., 30., 20.), None);
        assert_eq!(buffered_range(f64::NAN, 20.), None);
        assert_eq!(ahead_of(5., &[(0., 3.), (7., 9.)]), None);
        assert_eq!(ahead_of(8., &[(0., 3.), (7., 9.)]), Some(1.));
    }
}
