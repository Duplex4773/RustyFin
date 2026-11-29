use super::Server;
use crate::preferences;
use anyhow::Result;
use std::{
    path::Path,
    time::{Duration, Instant},
};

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
