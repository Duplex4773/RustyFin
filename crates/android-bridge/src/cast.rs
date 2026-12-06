use super::{BridgeError, Client, Selection, TitleKey, action, failure};
use anyhow::{Context, Result, ensure};
use rustyfin_core::{
    jellyfin::{Account, AccountProfile, Item, MediaChoice},
    preferences,
    timeline::seconds_from_ticks,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;

#[derive(uniffi::Enum)]
pub enum CastCommand {
    Identify,
    PlayNow,
    Pause,
    Unpause,
    Seek { seconds: f64 },
    Stop,
}

// The vault token stays in this opaque handle until the verified receiver needs a message.
// Keep it out of UniFFI records, UI state and debug representations.
#[derive(uniffi::Object)]
pub struct CastLoad {
    server_address: String,
    user_id: String,
    device_id: String,
    token: String,
    source_id: String,
    start_ticks: u64,
    item: Value,
    audio: Option<i32>,
    subtitle: Option<i32>,
}

#[derive(Deserialize)]
struct VaultToken {
    token: String,
}

fn token_for(records: impl IntoIterator<Item = Vec<u8>>, owner: &AccountProfile) -> Result<String> {
    for record in records {
        let account = Account::decode_from_vault(&record)?;
        if account.profile().key == owner.key {
            let token = serde_json::from_slice::<VaultToken>(&record)?.token;
            ensure!(!token.is_empty());
            return Ok(token);
        }
    }
    anyhow::bail!("The account is unavailable in the vault.")
}

impl CastLoad {
    fn new(
        owner: &AccountProfile,
        device_id: String,
        token: String,
        item: Item,
        choice: MediaChoice,
        from_beginning: bool,
    ) -> Result<Self> {
        ensure!(matches!(
            item.kind.as_str(),
            "Movie" | "Episode" | "Video" | "MusicVideo"
        ));
        let source = item
            .detail_source(choice.source.as_deref())
            .filter(|source| !source.id.is_empty())
            .context("The selected edition is unavailable.")?;
        source.selected_audio(choice.audio)?;
        let subtitle = choice
            .subtitle
            .filter(|&index| index == -1 || source.subtitle_track(index).is_some());
        Ok(Self {
            server_address: owner.server.trim_end_matches('/').to_owned(),
            user_id: owner.user.clone(),
            device_id,
            token,
            source_id: source.id.clone(),
            start_ticks: if from_beginning { 0 } else { item.position() },
            item: json!({ "Id": item.id, "Name": item.name, "Type": item.kind, "MediaType": "Video", "IsFolder": false }),
            audio: choice.audio,
            subtitle,
        })
    }
}

#[uniffi::export]
impl CastLoad {
    pub fn source_id(&self) -> String {
        self.source_id.clone()
    }

    pub fn start_seconds(&self) -> f64 {
        seconds_from_ticks(self.start_ticks)
    }

    pub fn receiver_message(
        &self,
        receiver_name: String,
        command: CastCommand,
    ) -> Result<String, BridgeError> {
        let (name, options) = match command {
            CastCommand::Identify => ("Identify", json!({})),
            CastCommand::PlayNow => {
                let mut options = json!({
                    "items": [&self.item], "startPositionTicks": self.start_ticks, "mediaSourceId": self.source_id,
                });
                if let Some(audio) = self.audio {
                    options["audioStreamIndex"] = json!(audio);
                }
                if let Some(subtitle) = self.subtitle {
                    options["subtitleStreamIndex"] = json!(subtitle);
                }
                ("PlayNow", options)
            }
            CastCommand::Pause => ("Pause", json!({})),
            CastCommand::Unpause => ("Unpause", json!({})),
            CastCommand::Stop => ("Stop", json!({})),
            CastCommand::Seek { seconds } if seconds.is_finite() && seconds >= 0.0 => {
                ("Seek", json!({ "position": seconds }))
            }
            CastCommand::Seek { .. } => return Err(failure("Invalid Cast seek position.")),
        };
        Ok(json!({
            "command": name, "options": options, "userId": self.user_id, "deviceId": self.device_id,
            "accessToken": self.token, "serverAddress": self.server_address, "receiverName": receiver_name,
        }).to_string())
    }
}

#[uniffi::export]
impl Client {
    pub fn prepare_cast(
        &self,
        key: TitleKey,
        from_beginning: bool,
        selection: Option<Selection>,
        chapter: Option<u32>,
    ) -> Result<Arc<CastLoad>, BridgeError> {
        let server = self.owner(Some(&key.origin))?;
        action(
            (|| {
                let owner = server
                    .identity()
                    .context("The title has no owning account.")?;
                let item = server.item(&key.id)?;
                let choice = match selection {
                    Some(selection) => selection.into(),
                    None => preferences::load(&preferences::item_path(
                        &server.profile_path()?,
                        &item.id,
                    ))?,
                };
                let active = self.vault.0.read()?;
                let token = token_for(
                    active.into_iter().chain(self.vault.0.read_profiles()?),
                    owner,
                )?;
                // The receiver negotiates playback and reports it to Jellyfin. There is no phone playback request.
                let ticks = chapter.map(|index| item.chapters.as_deref().unwrap_or_default()
                    .get(index as usize).map(|cue| cue.start_position_ticks)
                    .context("The chapter is unavailable.")).transpose()?;
                let mut load = CastLoad::new(
                    owner,
                    self.config.installation_id.clone(),
                    token,
                    item,
                    choice,
                    from_beginning,
                )?;
                if let Some(ticks) = ticks { load.start_ticks = ticks; }
                Ok(Arc::new(load))
            })(),
            "Could not prepare this title for the Cast receiver. Check the edition and tracks.",
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AndroidVault;
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        thread,
    };

    struct FixtureVault {
        east: Vec<u8>,
        west: Vec<u8>,
    }

    impl AndroidVault for FixtureVault {
        fn read(&self) -> Result<Option<Vec<u8>>, BridgeError> {
            Ok(Some(self.east.clone()))
        }
        fn read_profiles(&self) -> Result<Vec<Vec<u8>>, BridgeError> {
            Ok(vec![self.west.clone()])
        }
        fn write(&self, _: Vec<u8>) -> Result<(), BridgeError> {
            Ok(())
        }
        fn write_profile(&self, _: String, _: Vec<u8>) -> Result<(), BridgeError> {
            Ok(())
        }
        fn delete(&self) -> Result<(), BridgeError> {
            Ok(())
        }
    }

    fn record(server: &str, user: &str, token: &str) -> Vec<u8> {
        serde_json::to_vec(
            &json!({"server": server, "device": "fixture", "user": user, "token": token}),
        )
        .unwrap()
    }

    #[test]
    fn cast_commands_keep_the_selected_origin_edition_and_resume_ticks() {
        let east = TcpListener::bind("127.0.0.1:0").unwrap();
        let west = TcpListener::bind("127.0.0.1:0").unwrap();
        let east_url = format!("http://{}/east", east.local_addr().unwrap());
        let west_url = format!("http://{}/jellyfin", west.local_addr().unwrap());
        let vault = FixtureVault {
            east: record(&east_url, "east-user", "east-fixture-auth"),
            west: record(&west_url, "west-user", "west-fixture-auth"),
        };
        let origin = Account::decode_from_vault(&vault.west)
            .unwrap()
            .profile()
            .key;
        let server = thread::spawn(move || {
            for _ in 0..3 {
                let (mut stream, _) = west.accept().unwrap();
                let mut reader = BufReader::new(&mut stream);
                let mut lines = Vec::new();
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                        break;
                    }
                    lines.push(line);
                }
                assert_eq!(
                    lines[0]
                        .split(' ')
                        .nth(1)
                        .and_then(|path| path.split('?').next()),
                    Some("/jellyfin/Items/colliding-id")
                );
                assert!(lines.iter().any(|line| line.contains("west-fixture-auth")));
                let body = json!({"Id":"colliding-id", "Name":"West episode", "Type":"Episode",
                    "UserData":{"PlaybackPositionTicks":240000000},
                    "Chapters":[{"Name":"The pier","StartPositionTicks":380000000}],
                    "MediaSources":[{"Id":"main","SupportsDirectPlay":true}, {"Id":"commentary-cut",
                    "MediaStreams":[{"Type":"Audio","Index":2}]}]})
                .to_string();
                write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            }
        });
        let temp = tempfile::tempdir().unwrap();
        let client = Client::new(
            "Android fixture".into(),
            "installation".into(),
            "test".into(),
            temp.path().join("data").to_string_lossy().into_owned(),
            temp.path().join("cache").to_string_lossy().into_owned(),
            Box::new(vault),
        );
        assert_eq!(client.restore().unwrap().unwrap().server, format!("{east_url}/"));
        let key = TitleKey {
            origin,
            id: "colliding-id".into(),
        };
        let selected = Selection {
            edition: Some("commentary-cut".into()),
            audio: Some(2),
            subtitle: Some(-1),
        };
        let load = client
            .prepare_cast(key.clone(), false, Some(selected.clone()), None)
            .unwrap();
        let parse = |load: &CastLoad, command| -> Value {
            serde_json::from_str(
                &load
                    .receiver_message("Test receiver".into(), command)
                    .unwrap(),
            )
            .unwrap()
        };
        let play = parse(&load, CastCommand::PlayNow);
        assert_eq!(play["command"], "PlayNow");
        assert_eq!(play["options"]["items"][0]["Id"], key.id);
        assert_eq!(play["options"]["items"][0]["Type"], "Episode");
        assert_eq!(play["options"]["mediaSourceId"], "commentary-cut");
        assert_eq!(play["options"]["startPositionTicks"], 240000000);
        assert_eq!(play["options"]["audioStreamIndex"], 2);
        assert_eq!(play["options"]["subtitleStreamIndex"], -1);
        assert_eq!(load.start_seconds(), 24.0);
        for (command, name) in [
            (CastCommand::Identify, "Identify"),
            (CastCommand::PlayNow, "PlayNow"),
            (CastCommand::Pause, "Pause"),
            (CastCommand::Unpause, "Unpause"),
            (CastCommand::Seek { seconds: 12.5 }, "Seek"),
            (CastCommand::Stop, "Stop"),
        ] {
            let message = parse(&load, command);
            assert_eq!(message["command"], name);
            assert_eq!(message["serverAddress"], west_url);
            assert_eq!(message["userId"], "west-user");
            assert!(message["accessToken"] == "west-fixture-auth");
            if name == "Seek" {
                assert_eq!(message["options"]["position"], 12.5);
            }
        }
        assert!(
            load.receiver_message("Receiver".into(), CastCommand::Seek { seconds: f64::NAN })
                .is_err()
        );
        let chapter = client.prepare_cast(key.clone(), true, Some(selected.clone()), Some(0)).unwrap();
        let chapter_play = parse(&chapter, CastCommand::PlayNow);
        assert_eq!(chapter_play["options"]["startPositionTicks"], 380000000);
        assert_eq!(chapter_play["options"]["mediaSourceId"], "commentary-cut");
        assert_eq!(chapter_play["userId"], "west-user");
        let restart = client.prepare_cast(key, true, Some(selected), None).unwrap();
        assert_eq!(
            parse(&restart, CastCommand::PlayNow)["options"]["startPositionTicks"],
            0
        );
        server.join().unwrap();
    }
}
