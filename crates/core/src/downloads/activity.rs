//! Download state and activity history independent of the host's transfer scheduler.
use crate::jellyfin::offline::{Download, LocalIntegrity};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::Path, time::Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileStatus {
    Complete(u64),
    Queued,
    Paused,
    FolderUnavailable,
    Incomplete,
}

impl Download {
    /// Return the status of a saved record. Removed copies are omitted.
    pub fn file_status(&self, profile: &Path) -> Option<FileStatus> {
        if self.removed(profile) {
            return None;
        }
        if !self.destination_available(profile) {
            return Some(FileStatus::FolderUnavailable);
        }
        Some(match self.integrity(profile) {
            Ok(LocalIntegrity::Ready { bytes }) => FileStatus::Complete(bytes),
            Ok(LocalIntegrity::Missing) if self.paused(profile) => FileStatus::Paused,
            Ok(LocalIntegrity::Missing) => FileStatus::Queued,
            _ => FileStatus::Incomplete,
        })
    }
}

/// The serialized storage-key and queue-time map used by existing clients.
#[derive(Default, Deserialize, Serialize)]
#[serde(transparent)]
pub struct ActivityHistory(BTreeMap<String, u64>);

impl ActivityHistory {
    pub fn is_cleared(&self, key: &str, download: &Download) -> bool {
        self.0.get(key) == Some(&download.queued)
    }

    /// Rebuild the history after Clear completed. Supply confirmed file status
    /// for each record, either from a fresh worker scan or the host's latest snapshot.
    /// Only activity history changes. Callers persist it alongside the profile.
    pub fn with_completed_cleared(
        &self,
        downloads: &[Download],
        active_key: Option<&str>,
        status: impl Fn(&str, &Download) -> Option<FileStatus>,
    ) -> Self {
        Self(
            downloads
                .iter()
                .filter_map(|download| {
                    let key = download.storage_key();
                    let file = status(&key, download);
                    (file.is_some()
                        && (self.is_cleared(&key, download)
                            || (active_key != Some(key.as_str())
                                && matches!(file, Some(FileStatus::Complete(_))))))
                    .then_some((key, download.queued))
                })
                .collect(),
        )
    }
}

#[derive(Default)]
pub struct TransferRate {
    previous: Option<(Instant, u64)>,
    bytes_per_second: f64,
}

impl TransferRate {
    /// The first nonzero count can come from a partial file already on disk.
    pub fn sample(&mut self, now: Instant, bytes: u64) {
        if self.previous.is_some_and(|(before, _)| now <= before) {
            return;
        }
        self.bytes_per_second = match self.previous {
            Some((before, count)) => {
                bytes.saturating_sub(count) as f64 / (now - before).as_secs_f64()
            }
            None => 0.,
        };
        self.previous = (bytes > 0).then_some((now, bytes));
    }

    pub fn bytes_per_second(&self) -> f64 {
        self.bytes_per_second
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, time::Duration};

    fn download() -> Download {
        serde_json::from_value(serde_json::json!({
            "item":{"Id":"film","Name":"Example"},
            "source":{"Id":"edition","Size":4},
            "format":"mkv", "queued":1,
        }))
        .unwrap()
    }

    #[test]
    fn zero_reported_size_means_unknown_but_an_empty_file_is_never_complete() {
        let temp = tempfile::tempdir().unwrap();
        let profile = temp.path();
        let mut record = download();
        record.source.size = Some(0);
        let dir = record.dir(profile);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("original"), []).unwrap();
        assert_eq!(record.file_status(profile), Some(FileStatus::Incomplete));
        fs::write(dir.join("original"), b"data").unwrap();
        assert_eq!(record.file_status(profile), Some(FileStatus::Complete(4)));
    }

    #[test]
    fn clearing_completed_is_bound_to_one_transfer_and_keeps_the_file() {
        let data = tempfile::tempdir().unwrap();
        let profile = data.path();
        let mut record = download();
        let key = record.storage_key();
        let status = |_: &str, d: &Download| d.file_status(profile);
        assert_eq!(record.file_status(profile), Some(FileStatus::Queued));
        let dir = record.dir(profile);
        fs::create_dir_all(&dir).unwrap();
        let media = dir.join("original");
        fs::write(&media, b"x").unwrap();
        assert_eq!(record.file_status(profile), Some(FileStatus::Incomplete));
        fs::write(&media, b"data").unwrap();
        assert_eq!(record.file_status(profile), Some(FileStatus::Complete(4)));
        let history = ActivityHistory::default();
        let active =
            history.with_completed_cleared(std::slice::from_ref(&record), Some(&key), status);
        assert!(!active.is_cleared(&key, &record));
        let cleared = history.with_completed_cleared(std::slice::from_ref(&record), None, status);
        assert_eq!(
            serde_json::to_value(&cleared).unwrap(),
            serde_json::json!({key.clone():1})
        );
        assert!(cleared.is_cleared(&key, &record));
        assert_eq!(fs::read(&media).unwrap(), b"data");
        record.queued += 1;
        assert!(!cleared.is_cleared(&key, &record));
    }

    #[test]
    fn rate_excludes_disk_bytes_and_rebaselines_after_restart() {
        let start = Instant::now();
        let mut rate = TransferRate::default();
        rate.sample(start, 0);
        rate.sample(start + Duration::from_secs(1), 50_000_000);
        assert_eq!(rate.bytes_per_second(), 0.);
        rate.sample(start + Duration::from_secs(3), 56_000_000);
        assert_eq!(rate.bytes_per_second(), 3_000_000.);
        rate.sample(start + Duration::from_secs(4), 0);
        assert_eq!(rate.bytes_per_second(), 0.);
        rate.sample(start + Duration::from_secs(5), 20_000_000);
        assert_eq!(rate.bytes_per_second(), 0.);
    }
}
