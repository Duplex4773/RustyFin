use crate::jellyfin::{Art, Server};
use gpui::{Image, ImageFormat, RenderImage};
use rustyfin_core::artwork_cache::ArtworkCache;
use std::sync::Arc;

const DISK_BUDGET: u64 = 1024 * 1024 * 1024;

// A server or image proxy may return the original encoding despite Jellyfin's
// requested format. Use the same still-image allowlist on disk and on the wire.
fn still(bytes: Vec<u8>) -> Option<Image> {
    let format = match image::guess_format(&bytes).ok()? {
        image::ImageFormat::Jpeg => ImageFormat::Jpeg,
        image::ImageFormat::Png => ImageFormat::Png,
        image::ImageFormat::WebP => {
            // GPUI otherwise decodes the entire animation into the artwork cache.
            if image::codecs::webp::WebPDecoder::new(std::io::Cursor::new(&bytes))
                .ok()?
                .has_animation()
            {
                return None;
            }
            ImageFormat::Webp
        }
        _ => return None,
    };
    Some(Image::from_bytes(format, bytes))
}

pub(super) fn load(
    server: &Server,
    art: &Art,
    online: bool,
    decode: impl Fn(&Image) -> Option<Arc<RenderImage>>,
) -> Option<Arc<RenderImage>> {
    let entry = crate::preferences::artwork_cache_path()
        .ok()
        .and_then(|root| ArtworkCache::new(&root, DISK_BUDGET).entry(server, art));
    if let Some(entry) = &entry
        && let Some(bytes) = entry.read()
        && let Some(encoded) = still(bytes)
        && let Some(image) = decode(&encoded)
    {
        return Some(image);
    }

    if !online {
        return None;
    }
    let encoded = still(server.artwork(art).ok()?)?;
    let image = decode(&encoded)?;
    if let Some(entry) = entry {
        // A read-only or full disk must still allow the network image to be displayed.
        let _ = entry.store(&encoded.bytes);
    }
    Some(image)
}

#[cfg(test)]
mod tests {
    use super::{ImageFormat, still};
    #[test]
    fn still_uses_the_response_format_and_rejects_unsupported_input() {
        let mut bytes = Vec::new();
        image::codecs::webp::WebPEncoder::new_lossless(&mut bytes)
            .encode(&[13, 48, 72], 1, 1, image::ExtendedColorType::Rgb8)
            .unwrap();
        assert!(matches!(still(bytes).unwrap().format, ImageFormat::Webp));
        assert!(matches!(
            still(b"\x89PNG\r\n\x1a\n".to_vec()).unwrap().format,
            ImageFormat::Png
        ));
        assert!(matches!(
            still(vec![0xff, 0xd8, 0xff, 0xe0]).unwrap().format,
            ImageFormat::Jpeg
        ));
        assert!(still(b"GIF89a".to_vec()).is_none());
        assert!(still(b"not a picture".to_vec()).is_none());
    }
}
