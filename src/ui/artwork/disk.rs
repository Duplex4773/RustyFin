use crate::jellyfin::{Art, ArtKind, Server};
use gpui::{Image, ImageFormat, RenderImage};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime},
};

const DISK_BUDGET: u64 = 1024 * 1024 * 1024;
const MAX_FILE_BYTES: u64 = 12 * 1024 * 1024;

pub(super) fn load(
    server: &Server,
    art: &Art,
    decode: impl Fn(&Image) -> Option<Arc<RenderImage>>,
) -> Option<Arc<RenderImage>> {
    let path = server.identity().and_then(|account| {
        let key = art.cache_key(&account.key())?;
        let root = crate::preferences::artwork_cache_path().ok()?;
        Some(root.join(&key[..1]).join(format!("{key}.art")))
    });
    let format = if art.kind == ArtKind::Logo {
        ImageFormat::Png
    } else {
        ImageFormat::Jpeg
    };
    if let Some(path) = &path
        && let Some(bytes) = read(path)
        && let Some(image) = decode(&Image::from_bytes(format, bytes))
    {
        return Some(image);
    }

    let encoded = Image::from_bytes(format, server.artwork(art).ok()?);
    let image = decode(&encoded)?;
    if let Some(path) = path {
        // A read-only or full disk must still allow the network image to be displayed.
        let _ = store(&path, &encoded.bytes, DISK_BUDGET / 16);
    }
    Some(image)
}

fn read(path: &Path) -> Option<Vec<u8>> {
    let file = File::open(path).ok()?;
    let meta = file.metadata().ok()?;
    if !(1..=MAX_FILE_BYTES).contains(&meta.len()) {
        return None;
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 != meta.len() {
        return None;
    }
    // Windows can disable access timestamps. Record reuse at most once an hour.
    if meta
        .modified()
        .is_ok_and(|t| t.elapsed().unwrap_or_default() >= Duration::from_secs(3600))
        && let Ok(file) = File::options().write(true).open(path)
    {
        let _ = file.set_modified(SystemTime::now());
    }
    Some(bytes)
}

fn store(path: &Path, bytes: &[u8], budget: u64) -> io::Result<()> {
    let size = bytes.len() as u64;
    if size > budget || size > MAX_FILE_BYTES {
        return Ok(());
    }
    let dir = path.parent().expect("cache file has a bucket");
    fs::create_dir_all(dir)?;
    // The first hash digit splits the total budget into 16 independent buckets.
    // Serialize writes within a bucket even when two RustyFin windows are running.
    let lock = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(dir.join(".lock"))?;
    lock.lock()?;
    let mut total = size;
    let mut files = Vec::<(SystemTime, PathBuf, u64)>::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let other = entry.path();
        if other == path || other.extension().is_none_or(|e| e != "art") {
            continue;
        }
        let meta = entry.metadata()?;
        if meta.is_file() {
            total += meta.len();
            files.push((meta.modified()?, other, meta.len()));
        }
    }
    if total > budget {
        files.sort_unstable_by_key(|(used, _, _)| *used);
        for (_, oldest, len) in files {
            fs::remove_file(oldest)?;
            total -= len;
            if total <= budget {
                break;
            }
        }
    }
    // With the lock held, a failed or interrupted write can leave only one staging
    // file per bucket. The next writer truncates it before publishing a complete file.
    let staging = dir.join(".incoming");
    let mut file = File::create(&staging)?;
    file.write_all(bytes)?;
    drop(file);
    fs::rename(staging, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disk_budget_evicts_the_oldest_file_and_replaces_atomically() {
        let dir = tempfile::tempdir().unwrap();
        let [a, b, c] = ["a.art", "b.art", "c.art"].map(|name| dir.path().join(name));
        store(&a, b"aaaa", 10).unwrap();
        store(&b, b"bbbb", 10).unwrap();
        let past = SystemTime::now() - Duration::from_secs(7200);
        File::options()
            .write(true)
            .open(&a)
            .unwrap()
            .set_modified(past)
            .unwrap();
        File::options()
            .write(true)
            .open(&b)
            .unwrap()
            .set_modified(past)
            .unwrap();
        assert_eq!(read(&a).unwrap(), b"aaaa");
        store(&c, b"cccc", 10).unwrap();
        assert!(!b.exists());
        store(&a, b"newest", 10).unwrap();
        assert_eq!(read(&a).unwrap(), b"newest");
        assert_eq!(read(&c).unwrap(), b"cccc");
    }
}
