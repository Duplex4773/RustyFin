use crate::jellyfin::{PlaybackEvent, PlaybackReporter};
use std::sync::{OnceLock, mpsc};

enum Message {
    Report(PlaybackReporter, PlaybackEvent, f64, bool),
    Flush(async_channel::Sender<()>),
}

static QUEUE: OnceLock<mpsc::Sender<Message>> = OnceLock::new();

pub(super) fn report(
    reporter: PlaybackReporter,
    event: PlaybackEvent,
    position: f64,
    paused: bool,
) {
    let queue = QUEUE.get_or_init(|| {
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            for message in receiver {
                match message {
                    Message::Report(reporter, event, position, paused) => {
                        if reporter.report(event, position, paused).is_err() {
                            eprintln!("Jellyfin playback report failed.");
                        }
                    }
                    Message::Flush(done) => {
                        let _ = done.try_send(());
                    }
                }
            }
        });
        sender
    });
    let _ = queue.send(Message::Report(reporter, event, position, paused));
}

pub async fn flush() {
    if let Some(queue) = QUEUE.get() {
        let (done, pending) = async_channel::bounded(1);
        if queue.send(Message::Flush(done)).is_ok() {
            let _ = pending.recv().await;
        }
    }
}
