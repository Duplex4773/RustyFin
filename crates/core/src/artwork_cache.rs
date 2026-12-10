//! Profile-scoped disk storage for encoded Jellyfin artwork.
use crate::jellyfin::{Art, Server};
use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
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
        Some(self.entry_key(&key))
    }

    // Keep the existing Android chapter key readable across an offline upgrade.
    pub fn chapter_preview(
        &self,
        server: &Server,
        item: &str,
        index: usize,
        edition: Option<&str>,
    ) -> Option<ArtworkEntry> {
        let origin = server.identity()?.key();
        let key = crate::preferences::item_key(&format!(
            "chapter:{origin}:{item}:{index}:{}",
            edition.unwrap_or_default()
        ));
        Some(self.entry_key(&key))
    }

    fn entry_key(&self, key: &str) -> ArtworkEntry {
        ArtworkEntry {
            path: self.root.join(&key[..1]).join(format!("{key}.art")),
            budget: self.budget / BUCKETS,
        }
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

    /// Read the old flat cache on an offline upgrade. New writes use the
    /// budgeted buckets and the old files never grow.
    pub fn read_with_legacy(&self) -> Option<Vec<u8>> {
        self.read().or_else(|| {
            let key = self.path.file_stem()?;
            let root = self.path.parent()?.parent()?;
            read(&root.join(key))
        })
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

struct CachedImage<T> {
    image: T,
    bytes: usize,
    used: Cell<u64>,
}

pub struct DecodedArtwork<T> {
    images: HashMap<Art, CachedImage<T>>,
    failed: HashSet<Art>,
    bytes: usize,
    clock: Cell<u64>,
    checked_plan: Option<(Vec<Art>, usize)>,
}

impl<T> Default for DecodedArtwork<T> {
    fn default() -> Self {
        Self {
            images: HashMap::new(),
            failed: HashSet::new(),
            bytes: 0,
            clock: Cell::new(0),
            checked_plan: None,
        }
    }
}

impl<T> DecodedArtwork<T> {
    fn tick(&self) -> u64 {
        let next = self.clock.get() + 1;
        self.clock.set(next);
        next
    }

    pub fn get(&self, key: &Art) -> Option<T>
    where
        T: Clone,
    {
        let entry = self.images.get(key)?;
        entry.used.set(self.tick());
        Some(entry.image.clone())
    }

    pub fn contains(&self, key: &Art) -> bool {
        self.images.contains_key(key) || self.failed.contains(key)
    }

    pub fn insert(&mut self, key: Art, image: Option<(T, usize)>) {
        debug_assert!(
            !self.contains(&key),
            "artwork requests are deduplicated while pending"
        );
        self.checked_plan = None;
        if let Some((image, bytes)) = image {
            let used = Cell::new(self.tick());
            self.bytes += bytes;
            self.images.insert(key, CachedImage { image, bytes, used });
        } else {
            self.failed.insert(key);
        }
    }

    pub fn clear(&mut self) -> impl Iterator<Item = T> + use<T> {
        std::mem::take(self)
            .images
            .into_values()
            .map(|entry| entry.image)
    }

    pub fn retry(&mut self) {
        self.failed.clear();
    }

    pub fn failed(&self, key: &Art) -> bool {
        self.failed.contains(key)
    }

    pub fn resident(&self, key: &Art) -> bool {
        self.images.contains_key(key)
    }

    pub fn trim(&mut self, plan: &[Art], budget: usize, mut release: impl FnMut(T)) {
        if (self.bytes <= budget && self.failed.is_empty())
            || self
                .checked_plan
                .as_ref()
                .is_some_and(|(previous, limit)| *limit == budget && previous == plan)
        {
            return;
        }
        let active: HashSet<_> = plan.iter().collect();
        self.failed.retain(|key| active.contains(key));
        if self.bytes > budget {
            let mut idle: Vec<_> = self
                .images
                .iter()
                .filter(|(key, _)| !active.contains(key))
                .map(|(key, entry)| (entry.used.get(), key.clone()))
                .collect();
            idle.sort_unstable_by_key(|(used, _)| *used);
            for (_, key) in idle {
                let entry = self.images.remove(&key).unwrap();
                self.bytes -= entry.bytes;
                release(entry.image);
                if self.bytes <= budget {
                    break;
                }
            }
        }
        // The current view can exceed the budget. Keep its images resident and
        // recheck when the plan or cache changes, rather than evicting and decoding in a loop.
        if self.bytes > budget || !self.failed.is_empty() {
            self.checked_plan = Some((plan.to_vec(), budget));
        }
    }
}

/// Limit artwork downloads and ignore completed requests from a cleared account.
#[derive(Default)]
pub struct ArtworkRequests {
    pending: HashSet<Art>,
    generation: u64,
}

pub struct ArtworkRequest {
    key: Art,
    generation: u64,
}

impl ArtworkRequests {
    pub fn has_capacity(&self) -> bool {
        self.pending.len() < 5
    }

    pub fn contains(&self, key: &Art) -> bool {
        self.pending.contains(key)
    }

    pub fn loading(&self) -> bool {
        !self.pending.is_empty()
    }

    pub fn clear(&mut self) {
        self.pending.clear();
        self.generation += 1;
    }

    pub fn begin(&mut self, key: Art) -> Option<ArtworkRequest> {
        if self.has_capacity() && self.pending.insert(key.clone()) {
            Some(ArtworkRequest {
                key,
                generation: self.generation,
            })
        } else {
            None
        }
    }

    pub fn complete(&mut self, request: ArtworkRequest) -> Option<Art> {
        (request.generation == self.generation && self.pending.remove(&request.key))
            .then_some(request.key)
    }
}

#[cfg(test)]
mod decoded_tests {
    use super::*;
    use crate::jellyfin::{ArtKind, Item};

    fn poster(id: &str) -> Art {
        let item: Item = serde_json::from_value(serde_json::json!({
            "Id": id, "Type": "Movie", "Name": id, "ImageTags": { "Primary": "tag" }
        }))
        .unwrap();
        item.art(ArtKind::Poster).unwrap()
    }

    #[test]
    fn navigation_retains_posters_and_evicts_by_decoded_bytes_and_last_use() {
        let mut cache = DecodedArtwork::default();
        let [a, b, c, d] = ["a", "b", "c", "d"].map(poster);
        for (key, width) in [(&a, 3), (&b, 1), (&c, 1), (&d, 1)] {
            cache.insert(key.clone(), Some((width, width * 4)));
        }
        assert_eq!(cache.bytes, 24);
        cache.trim(std::slice::from_ref(&c), 24, |_| panic!("under budget"));
        assert!(cache.get(&a).is_some());
        cache.trim(std::slice::from_ref(&c), 20, |_| ());
        assert!(!cache.contains(&b));
        assert_eq!(cache.bytes, 20);
        assert!(cache.get(&d).is_some());
        // C is on screen, D was just accessed, and evicting A frees 12 bytes.
        cache.trim(std::slice::from_ref(&c), 12, |_| ());
        assert_eq!(cache.bytes, 8);
        assert!(!cache.contains(&a));
        // Pin C even when one image needs more than this test budget.
        cache.trim(std::slice::from_ref(&c), 2, |_| ());
        assert_eq!(cache.bytes, 4);
        assert!(cache.contains(&c));
        cache.trim(&[], 2, |_| ());
        assert_eq!(cache.bytes, 0);
    }

    #[test]
    fn a_late_request_cannot_complete_in_a_new_account_generation() {
        let key = poster("shared-id");
        let mut requests = ArtworkRequests::default();
        let first = requests.begin(key.clone()).unwrap();
        assert!(requests.begin(key.clone()).is_none());
        requests.clear();
        let second = requests.begin(key.clone()).unwrap();
        assert!(requests.complete(first).is_none());
        assert!(requests.loading());
        assert_eq!(requests.complete(second), Some(key));
        assert!(!requests.loading());
    }

    #[test]
    fn disk_keys_distinguish_accounts_and_image_variants() {
        let art = poster("same-item");
        let key = art.cache_key("account-a").unwrap();
        assert_ne!(art.cache_key("account-b").unwrap(), key);
        let mut resized = art.clone();
        resized.max_width += 1;
        assert_ne!(resized.cache_key("account-a").unwrap(), key);
        let mut chapter = art.clone();
        chapter.kind = ArtKind::Chapter(2);
        assert_ne!(chapter.cache_key("account-a").unwrap(), key);
        chapter.kind = ArtKind::Chapter(3);
        let mut other_chapter = chapter.clone();
        other_chapter.kind = ArtKind::Chapter(4);
        assert_ne!(
            chapter.cache_key("account-a"),
            other_chapter.cache_key("account-a")
        );
    }
}

#[cfg(test)]
mod legacy_tests {
    use super::*;

    #[test]
    fn old_flat_artwork_is_readable_and_new_writes_use_budgeted_storage() {
        let dir = tempfile::tempdir().unwrap();
        let cache = ArtworkCache::new(dir.path(), 4096);
        let entry = cache.entry_key("01234");
        fs::write(dir.path().join("01234"), b"saved").unwrap();
        assert_eq!(
            entry.read_with_legacy().as_deref(),
            Some(b"saved".as_slice())
        );
        entry.store(b"latest").unwrap();
        assert_eq!(
            entry.read_with_legacy().as_deref(),
            Some(b"latest".as_slice())
        );
        let oversized = cache.entry_key("12345");
        oversized.store(&[0; 257]).unwrap();
        assert!(oversized.read_with_legacy().is_none());
    }
}
