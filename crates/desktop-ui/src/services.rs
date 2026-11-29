use anyhow::{Context, Result, ensure};
use discord_rich_presence::{
    DiscordIpc, DiscordIpcClient,
    activity::{Activity, ActivityType},
};
pub use rustyfin_core::services::mdblist::{Rating, Ratings};
use std::{
    sync::mpsc::{self, RecvTimeoutError, Sender},
    time::Duration,
};

#[derive(Clone, PartialEq, Eq)]
pub struct ActivityInfo {
    pub title: String,
    pub state: String,
    pub music: bool,
}
pub struct Presence {
    sender: Sender<Option<ActivityInfo>>,
    last: Option<ActivityInfo>,
}
impl Presence {
    pub fn connect(id: &str) -> Result<Self> {
        ensure!(
            id.len() >= 16 && id.len() <= 20 && id.bytes().all(|c| c.is_ascii_digit()),
            "Enter the numeric application ID from the Discord Developer Portal."
        );
        let id = id.to_owned();
        let (sender, receiver) = mpsc::channel::<Option<ActivityInfo>>();
        std::thread::Builder::new()
            .name("Discord presence".into())
            .spawn(move || {
                let mut ipc: Option<DiscordIpcClient> = None;
                let mut activity: Option<ActivityInfo> = None;
                loop {
                    match receiver.recv_timeout(Duration::from_secs(20)) {
                        Ok(value) => {
                            activity = value;
                            while let Ok(latest) = receiver.try_recv() {
                                activity = latest;
                            }
                        }
                        Err(RecvTimeoutError::Disconnected) => break,
                        Err(RecvTimeoutError::Timeout) if activity.is_none() => continue,
                        Err(RecvTimeoutError::Timeout) => {}
                    }
                    let Some(a) = &activity else {
                        if let Some(mut c) = ipc.take() {
                            let _ = c.clear_activity();
                            let _ = c.close();
                        }
                        continue;
                    };
                    if ipc.is_none() {
                        let mut c = DiscordIpcClient::new(&id);
                        if c.connect().is_err() {
                            continue;
                        }
                        ipc = Some(c);
                    }
                    let note = Activity::new()
                        .details(&*a.title)
                        .state(&*a.state)
                        .activity_type(if a.music {
                            ActivityType::Listening
                        } else {
                            ActivityType::Watching
                        });
                    if ipc.as_mut().unwrap().set_activity(note).is_err()
                        && let Some(mut c) = ipc.take()
                    {
                        let _ = c.close();
                    }
                }
                if let Some(mut c) = ipc {
                    let _ = c.clear_activity();
                    let _ = c.close();
                }
            })
            .context("Starting Discord Rich Presence")?;
        Ok(Self { sender, last: None })
    }
    pub fn update(&mut self, activity: Option<ActivityInfo>) {
        if self.last != activity {
            let _ = self.sender.send(activity.clone());
            self.last = activity;
        }
    }
}
