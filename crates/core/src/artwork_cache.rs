//! Profile-scoped disk storage for encoded Jellyfin artwork.
use crate::jellyfin::{Art, Server};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

const MAX_FILE_BYTES: u64 = 12 * 1024 * 1024;
const BUCKETS: u64 = 16;

/// A disk cache under a host-supplied app-private root. Budget is divided among
/// the 16 hash buckets. The host owns decoding and any decoded image cache.
pub struct ArtworkCache<'a> {
    root: &'a Path,
    budget: u64,
}

impl<'a> ArtworkCache<'a> {
    pub fn new(root: &'a Path, budget: u64) -> Self {
        Self { root, budget }
    }

    /// Artwork with no revision tag cannot be cached.
    pub fn entry(&self, server: &Server, art: &Art) -> Option<ArtworkEntry> {
        let key = art.cache_key(&server.identity()?.key())?;
        Some(ArtworkEntry {
            path: self.root.join(&key[..1]).join(format!("{key}.art")),
            budget: self.budget / BUCKETS,
        })
    }
}

pub struct ArtworkEntry {
    path: PathBuf,
    budget: u64,
}

impl ArtworkEntry {
    pub fn read(&self) -> Option<Vec<u8>> {
        read(&self.path)
    }

    /// Store validated encoded image bytes. A host can display the fetched image
    /// when the cache write fails or the file is too large for its budget.
    pub fn store(&self, bytes: &[u8]) -> io::Result<()> {
        store(&self.path, bytes, self.budget)
    }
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
