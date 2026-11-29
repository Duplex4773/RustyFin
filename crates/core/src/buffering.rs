//! Renderer-independent buffered positions and read-ahead sizing.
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

/// mpv uses bytes for packet limits and seconds for local and network read-ahead.
#[derive(Debug, PartialEq, Eq)]
pub struct MpvBufferBudget {
    pub seconds: u32,
    pub max_bytes: u64,
    pub disk_cache: bool,
}

impl MpvBufferBudget {
    pub fn new(seconds: Option<u32>, local: bool, seekable: bool, bitrate: Option<u64>) -> Self {
        let ahead = seconds.unwrap_or(if local { 1 } else { i32::MAX as u32 });
        let estimated_bytes = bitrate
            .unwrap_or(64_000_000)
            .saturating_mul(u64::from(ahead))
            / 8;
        let disk_cache =
            !local && seekable && (seconds.is_none() || estimated_bytes > 256 * 1024 * 1024);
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
            disk_cache,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_ahead_uses_disk_for_large_remote_seekable_files_only() {
        assert_eq!(
            MpvBufferBudget::new(None, true, true, None),
            MpvBufferBudget {
                seconds: 1,
                max_bytes: 128 * 1024 * 1024,
                disk_cache: false,
            }
        );
        assert!(MpvBufferBudget::new(Some(120), false, true, Some(64_000_000)).disk_cache);
        assert!(!MpvBufferBudget::new(Some(120), false, false, Some(64_000_000)).disk_cache);
        assert!(MpvBufferBudget::new(None, false, true, None).disk_cache);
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
