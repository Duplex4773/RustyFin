//! Shared Jellyfin client and profile storage. Network operations block; call them on a worker thread.
pub mod artwork_cache;
pub mod artwork_palette;
pub mod buffering;
pub mod downloads;
pub mod jellyfin;
pub mod playback_info;
pub mod preferences;
pub mod services;
pub mod session;
pub mod shader_file;
pub mod text_cues;
pub mod timeline;
pub mod updater;
