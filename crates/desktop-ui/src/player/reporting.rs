use rustyfin_core::session::PendingReport;
use std::sync::{OnceLock, mpsc};

enum Message {
    Report(PendingReport),
    #[cfg(target_os = "linux")]
    Flush(async_channel::Sender<()>),
}

static QUEUE: OnceLock<mpsc::Sender<Message>> = OnceLock::new();

pub(super) fn report(report: PendingReport) {
    let queue = QUEUE.get_or_init(|| {
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            for message in receiver {
                match message {
                    Message::Report(report) => {
                        if report.deliver().is_err() {
                            eprintln!("Jellyfin playback report failed.");
                        }
                    }
                    #[cfg(target_os = "linux")]
                    Message::Flush(done) => {
                        let _ = done.try_send(());
                    }
                }
            }
        });
        sender
    });
    let _ = queue.send(Message::Report(report));
}

#[cfg(target_os = "linux")]
pub async fn flush() {
    if let Some(queue) = QUEUE.get() {
        let (done, pending) = async_channel::bounded(1);
        if queue.send(Message::Flush(done)).is_ok() {
            let _ = pending.recv().await;
        }
    }
}
