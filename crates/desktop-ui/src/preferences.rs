use anyhow::{Context, Result};
pub use rustyfin_core::preferences::*;

mod settings;
pub(crate) use settings::DesktopSettings;
use std::{fs, path::PathBuf};
#[cfg(target_os = "windows")]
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
    let path = storage_roots()?.cache.join("mpv-shader-cache");
    fs::create_dir_all(&path)?;
    Ok(path)
}
#[cfg(target_os = "windows")]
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

#[cfg(target_os = "linux")]
pub(crate) fn directory() -> Result<PathBuf> {
    xdg_root("XDG_DATA_HOME", ".local/share")
}

#[cfg(target_os = "linux")]
fn xdg_root(var: &str, fallback: &str) -> Result<PathBuf> {
    let base = std::env::var_os(var)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .map(Ok)
        .unwrap_or_else(|| {
            let home = std::env::var_os("HOME").context("Home directory is unavailable.")?;
            Ok::<_, anyhow::Error>(PathBuf::from(home).join(fallback))
        })?;
    Ok(base.join("rustyfin"))
}

#[cfg(target_os = "linux")]
pub fn storage_roots() -> Result<StorageRoots> {
    Ok(StorageRoots {
        data: directory()?,
        cache: xdg_root("XDG_CACHE_HOME", ".cache")?,
    })
}
