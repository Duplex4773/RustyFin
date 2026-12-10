//! Shared result policy for one attempt. The host owns timers and scheduling.
use crate::jellyfin::{
    Server,
    failure::{FailureKind, classify},
    offline::{Download, Transfer},
};
use anyhow::Result;
use std::{fs::TryLockError, path::Path, sync::atomic::Ordering, time::Duration};

#[derive(Debug)]
pub(crate) struct InterruptedTransfer;

impl std::fmt::Display for InterruptedTransfer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("The download stream ended before all bytes were read.")
    }
}

pub enum TransferOutcome {
    Complete,
    Paused,
    Failed(anyhow::Error),
    Retry {
        after: Duration,
        error: anyhow::Error,
    },
}

pub fn transfer_attempt(
    server: &Server,
    download: &Download,
    profile: &Path,
    state: &Transfer,
) -> Result<TransferOutcome> {
    let stopped = || {
        state.pause.load(Ordering::Acquire) || download.paused(profile) || download.removed(profile)
    };
    if stopped() {
        return Ok(TransferOutcome::Paused);
    }
    match server.transfer(download, state) {
        Ok(()) if download.ready(profile) => Ok(TransferOutcome::Complete),
        Ok(()) => Ok(TransferOutcome::Paused),
        Err(_) if stopped() => Ok(TransferOutcome::Paused),
        Err(error) => {
            if let Some(after) = retry_delay(&error) {
                return Ok(TransferOutcome::Retry { after, error });
            }
            // Scope the failure to this address. A verified alias can still resume the copy.
            download.mark_transfer_failed(profile)?;
            Ok(TransferOutcome::Failed(error))
        }
    }
}

fn retry_delay(error: &anyhow::Error) -> Option<Duration> {
    if matches!(
        error.downcast_ref::<TryLockError>(),
        Some(TryLockError::WouldBlock)
    ) {
        return Some(Duration::from_secs(2));
    }
    let transient = error.is::<InterruptedTransfer>()
        || matches!(
            classify(error),
            FailureKind::Connection | FailureKind::Timeout
        )
        || error.chain().any(|cause| {
            cause
                .downcast_ref::<reqwest::Error>()
                .is_some_and(|request| {
                    request.is_body()
                        || matches!(
                            request.status().map(|s| s.as_u16()),
                            Some(408 | 429 | 502..=504)
                        )
                })
        });
    transient.then_some(Duration::from_secs(15))
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::anyhow;

    #[test]
    fn temporary_http_errors_differ_from_rejected_sessions_and_failed_renditions() {
        use std::{
            io::{BufRead, BufReader, Write},
            net::TcpListener,
        };
        let client = reqwest::blocking::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(4))
            .build()
            .unwrap();
        for (status, expected) in [
            (503, Some(Duration::from_secs(15))),
            (401, None),
            (500, None),
        ] {
            let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
            let address = listener.local_addr().unwrap();
            let server = std::thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(&mut stream);
                let mut header = String::new();
                loop {
                    if reader.read_line(&mut header).unwrap() == 0 || header == "\r\n" {
                        break;
                    }
                    header.clear();
                }
                write!(
                    stream,
                    "HTTP/1.1 {status} Fixture\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                )
                .unwrap();
            });
            let error = client
                .get(format!("http://{address}/media"))
                .send()
                .unwrap()
                .error_for_status()
                .unwrap_err()
                .into();
            assert_eq!(retry_delay(&error), expected, "HTTP {status}");
            server.join().unwrap();
        }
    }

    #[test]
    fn a_held_file_retries_but_a_failed_rendition_has_no_automatic_retry() {
        let locked = anyhow!(TryLockError::WouldBlock).context("Transfer file is locked.");
        assert_eq!(retry_delay(&locked), Some(Duration::from_secs(2)));
        assert_eq!(retry_delay(&anyhow!("Invalid encoded rendition.")), None);
    }
}
