use anyhow::{Context, Result};
pub use rustyfin_core::preferences::*;
use std::{fs, path::PathBuf};
pub(crate) fn directory() -> Result<PathBuf> {
    let base = PathBuf::from(
        std::env::var_os("LOCALAPPDATA")
            .context("Windows local application data is unavailable.")?,
    );
    // Existing download records can contain absolute paths under the original directory.
    let legacy = base.join("RustFin");
    Ok(if legacy.is_dir() {
        legacy
    } else {
        base.join("RustyFin")
    })
}
pub fn shader_cache_path() -> Result<PathBuf> {
    let path = directory()?.join("mpv-shader-cache");
    fs::create_dir_all(&path)?;
    Ok(path)
}
pub fn storage_roots() -> Result<StorageRoots> {
    let data = directory()?;
    Ok(StorageRoots {
        cache: data.clone(),
        data,
    })
}
pub fn artwork_cache_path() -> Result<PathBuf> {
    Ok(storage_roots()?.artwork_cache_path())
}
