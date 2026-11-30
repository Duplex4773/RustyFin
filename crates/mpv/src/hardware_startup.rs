use std::time::{Duration, Instant};

// Give libmpv time to try its remaining backends before using the server fallback.
const DECODER_RECOVERY: Duration = Duration::from_secs(2);
const REPEATED_FAILURES: u8 = 3;

#[derive(Default)]
pub(super) struct HardwareStartup {
    first_failure: Option<Instant>,
    failures: u8,
    decode_error_seen: bool,
    pub(super) frame_probe_pending: bool,
    pub(super) frame_confirmed: bool,
    pub(super) quiet_after_ready: bool,
}

impl HardwareStartup {
    pub(super) fn decoder_log(&mut self, message: &str, now: Instant) {
        if message.starts_with("Trying hardware decoding via ") {
            self.first_failure = None;
            self.failures = 0;
        } else if matches!(
            message.trim(),
            "Error while decoding frame (hardware decoding)!"
                | "Could not copy back hardware decoded frame."
        ) {
            self.decode_error_seen = true;
            self.first_failure.get_or_insert(now);
            self.failures = self.failures.saturating_add(1);
        }
    }

    pub(super) fn decode_failed_before_frame(&self) -> bool {
        self.decode_error_seen && !self.frame_confirmed
    }

    pub(super) fn failed(&self, now: Instant, ended: bool) -> bool {
        !self.frame_confirmed
            && self.failures >= REPEATED_FAILURES
            && self
                .first_failure
                .is_some_and(|first| ended || now.duration_since(first) >= DECODER_RECOVERY)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_repeated_decoder_errors_with_no_frame_trigger_fallback() {
        let mut startup = HardwareStartup::default();
        let start = Instant::now();
        let deadline = start + DECODER_RECOVERY;
        assert!(!startup.failed(deadline, true));
        for _ in 0..REPEATED_FAILURES {
            startup.decoder_log("Error while decoding frame (hardware decoding)!\n", start);
        }
        assert!(!startup.failed(start, false));
        assert!(startup.failed(deadline, false));
        assert!(startup.failed(start, true));

        startup.decoder_log("Trying hardware decoding via av1-vulkan-copy.\n", deadline);
        assert!(!startup.failed(deadline + DECODER_RECOVERY, false));
        for _ in 0..REPEATED_FAILURES {
            startup.decoder_log(
                "Error while decoding frame (hardware decoding)!\n",
                deadline,
            );
        }
        startup.frame_confirmed = true;
        assert!(!startup.failed(deadline + DECODER_RECOVERY, true));
    }

    #[test]
    fn switching_decoders_retains_failure_evidence_for_a_terminal_error() {
        let mut startup = HardwareStartup::default();
        let start = Instant::now();
        assert!(!startup.decode_failed_before_frame());

        startup.decoder_log("Error while decoding frame (hardware decoding)!\n", start);
        startup.decoder_log("Trying hardware decoding via av1-d3d11va-copy.\n", start);
        assert!(!startup.failed(start + DECODER_RECOVERY, false));
        assert!(startup.decode_failed_before_frame());

        startup.frame_confirmed = true;
        assert!(!startup.decode_failed_before_frame());
    }
}
