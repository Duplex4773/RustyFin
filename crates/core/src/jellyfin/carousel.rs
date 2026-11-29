//! Featured carousel timing. The host decides when visibility or input pause rotation.
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct DwellClock {
    elapsed: Duration,
    last: Option<Instant>,
}
impl DwellClock {
    pub fn reset(&mut self) {
        *self = Self::default();
    }
    pub fn advance(&mut self, running: bool, now: Instant) {
        if let Some(last) = self.last {
            self.elapsed += now.saturating_duration_since(last);
        }
        self.last = running.then_some(now);
    }
    pub fn fraction(&self) -> f32 {
        self.fraction_at(Instant::now())
    }

    pub fn fraction_at(&self, now: Instant) -> f32 {
        let elapsed = self.elapsed
            + self
                .last
                .map_or(Duration::ZERO, |last| now.saturating_duration_since(last));
        (elapsed.as_secs_f32() / 9.).min(1.)
    }
}
