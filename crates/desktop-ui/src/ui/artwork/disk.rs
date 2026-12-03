use crate::jellyfin::{Art, ArtKind, Server};
use gpui::{Image, ImageFormat, RenderImage};
use rustyfin_core::artwork_cache::ArtworkCache;
use std::sync::Arc;

const DISK_BUDGET: u64 = 1024 * 1024 * 1024;

pub(super) fn load(
    server: &Server,
    art: &Art,
    online: bool,
    decode: impl Fn(&Image) -> Option<Arc<RenderImage>>,
) -> Option<Arc<RenderImage>> {
    let entry = crate::preferences::artwork_cache_path()
        .ok()
        .and_then(|root| ArtworkCache::new(&root, DISK_BUDGET).entry(server, art));
    let format = if art.kind == ArtKind::Logo {
        ImageFormat::Png
    } else {
        ImageFormat::Jpeg
    };
    if let Some(entry) = &entry
        && let Some(bytes) = entry.read()
        && let Some(image) = decode(&Image::from_bytes(format, bytes))
    {
        return Some(image);
    }

    if !online {
        return None;
    }
    let encoded = Image::from_bytes(format, server.artwork(art).ok()?);
    let image = decode(&encoded)?;
    if let Some(entry) = entry {
        // A read-only or full disk must still allow the network image to be displayed.
        let _ = entry.store(&encoded.bytes);
    }
    Some(image)
}
