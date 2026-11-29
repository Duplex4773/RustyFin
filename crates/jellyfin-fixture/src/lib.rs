//! Local Jellyfin fixture used by integration tests and client development.
mod server;
pub use server::{Call, Fixture, Report};

/// Canonical cross-client Direct Play reproducer at 125% display scaling.
pub mod playback {
    pub const ACCOUNT: &str = "west";
    pub const OTHER_ACCOUNT: &str = "east";
    pub const EPISODE: &str = "episode-1";
    pub const NEXT_EPISODE: &str = "episode-2";
    pub const EXTERNAL_SUBTITLE: i32 = 0;
    pub const ENGLISH_AUDIO: i32 = 2;
    pub const SPANISH_AUDIO: i32 = 3;
    pub const EMBEDDED_SUBTITLE: i32 = 4;
    pub const SUBTITLE_SEEK_SECONDS: f64 = 41.7;
}
