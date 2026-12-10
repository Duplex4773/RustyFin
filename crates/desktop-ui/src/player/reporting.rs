use rustyfin_core::session::{PendingReport, ReportQueue};
use std::sync::OnceLock;

static QUEUE: OnceLock<ReportQueue> = OnceLock::new();

pub(crate) fn report(report: PendingReport) {
    let queue = QUEUE.get_or_init(|| {
        ReportQueue::new(|| {
            eprintln!("Jellyfin playback report failed.");
        })
    });
    queue.submit(report);
}

#[cfg(target_os = "linux")]
pub async fn flush() {
    if let Some(queue) = QUEUE.get() {
        let (done, pending) = async_channel::bounded(1);
        if queue.after_pending(move || {
            let _ = done.try_send(());
        }) {
            let _ = pending.recv().await;
        }
    }
}
