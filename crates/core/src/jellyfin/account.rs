use super::Server;
use crate::preferences;
use anyhow::Result;
use std::{
    path::Path,
    time::{Duration, Instant},
};

#[derive(Clone, Copy)]
pub struct PairingClock(Instant);

impl PairingClock {
    pub const POLL_INTERVAL: Duration = Duration::from_secs(2);

    pub fn new(now: Instant) -> Self {
        Self(now)
    }

    pub fn check(&self, now: Instant) -> Result<()> {
        if now.saturating_duration_since(self.0) >= Duration::from_secs(300) {
            return Err(super::failure::AccountFailure::PairingExpired.into());
        }
        Ok(())
    }
}

/// The host advances this whenever a pairing is started or cancelled.
#[derive(Default)]
pub struct PairingGeneration(u64);

impl PairingGeneration {
    pub fn advance(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(1).max(1);
        self.0
    }

    pub fn is_current(&self, attempt: u64) -> bool {
        attempt != 0 && self.0 == attempt
    }
}

/// One Quick Connect code, bound to the initiating address and any expected profile.
#[derive(Clone)]
pub struct PairingSession {
    server: Server,
    code: String,
    secret: String,
    clock: PairingClock,
    expected_profile: Option<String>,
}

impl PairingSession {
    pub fn start(server: Server, expected_profile: Option<String>) -> Result<Option<Self>> {
        let Some(pairing) = server.pair()? else {
            return Ok(None);
        };
        Ok(Some(Self {
            server,
            code: pairing.code,
            secret: pairing.secret,
            clock: PairingClock::new(Instant::now()),
            expected_profile,
        }))
    }

    pub fn code(&self) -> &str {
        &self.code
    }

    /// This polls Jellyfin without saving credentials. Recheck the attempt in
    /// the host immediately before saving a returned account.
    pub fn claim(&self) -> Result<Option<super::Account>> {
        self.clock.check(Instant::now())?;
        let account = self.server.claim(&self.secret)?;
        self.clock.check(Instant::now())?;
        if let (Some(expected), Some(account)) = (&self.expected_profile, &account) {
            anyhow::ensure!(
                account.key() == *expected,
                "Use the Jellyfin account already associated with this address."
            );
        }
        Ok(account)
    }
}

/// The host generates an ID on first launch and supplies the storage directory.
pub fn installation_id(root: &Path, generate: impl FnOnce() -> String) -> Result<String> {
    std::fs::create_dir_all(root)?;
    let lock = std::fs::File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(root.join("installation.lock"))?;
    lock.lock()?;
    let path = root.join("installation.json");
    if let Some(id) = preferences::load::<Option<String>>(&path)? {
        return Ok(id);
    }
    let id = generate();
    preferences::save(&path, &id)?;
    Ok(id)
}

impl Server {
    pub fn needs_new_profile_defaults(&self, known_account: bool) -> bool {
        !known_account
            && self
                .profile_path()
                .is_ok_and(|path| matches!(path.join("preferences.json").try_exists(), Ok(false)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairing_uses_a_deadline_and_cancellation_invalidates_old_attempts() {
        let now = Instant::now();
        let clock = PairingClock::new(now);
        assert!(clock.check(now + Duration::from_secs(299)).is_ok());
        assert!(clock.check(now + Duration::from_secs(300)).is_err());

        let mut attempts = PairingGeneration::default();
        let first = attempts.advance();
        assert!(attempts.is_current(first));
        let second = attempts.advance();
        assert!(!attempts.is_current(first));
        assert!(attempts.is_current(second));
    }
}
