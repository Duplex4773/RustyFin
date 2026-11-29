//! Shared Jellyfin client and profile storage. Network operations block; call them on a worker thread.
pub mod jellyfin;
pub mod preferences;
