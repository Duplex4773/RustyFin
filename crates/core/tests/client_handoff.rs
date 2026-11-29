//! Two Jellyfin accounts behind different reverse-proxy prefixes deliberately reuse every media ID.
use anyhow::Result;
use rustyfin_core::jellyfin::{
    Account, CatalogQuery, ClientConfig, CredentialStore, MediaChoice, PlaybackEvent, Server,
};
use rustyfin_core::preferences::{self, Preferences, StorageRoots};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

#[derive(Default)]
struct Vault(RefCell<Option<Vec<u8>>>);
impl CredentialStore for Vault {
    fn load(&self) -> Result<Option<Account>> {
        self.0
            .borrow()
            .as_deref()
            .map(Account::decode_from_vault)
            .transpose()
    }
    fn save(&self, account: &Account) -> Result<()> {
        self.0.replace(Some(account.encode_for_vault()?));
        Ok(())
    }
    fn clear(&self) -> Result<()> {
        self.0.replace(None);
        Ok(())
    }
    fn profiles(&self) -> Result<Vec<Account>> {
        Ok(self.load()?.into_iter().collect())
    }
}

struct Fixture {
    address: String,
    reports: Arc<Mutex<Vec<(String, String, Value)>>>,
    stop: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
}
impl Fixture {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let reports = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let shutdown = stop.clone();
        let events = Arc::clone(&reports);
        let worker = thread::spawn(move || {
            for connection in listener.incoming() {
                let mut stream = connection.unwrap();
                if shutdown.load(Ordering::Acquire) {
                    break;
                }
                let mut reader = BufReader::new(&stream);
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let target = line.split_whitespace().nth(1).unwrap();
                let (prefix, path) = target.trim_start_matches('/').split_once('/').unwrap();
                let host = match prefix {
                    "east" => "Android",
                    "west" => "Linux",
                    _ => panic!("proxy prefix lost"),
                };
                let route = path.split('?').next().unwrap();
                let mut auth = String::new();
                let mut length = 0;
                loop {
                    let mut header = String::new();
                    reader.read_line(&mut header).unwrap();
                    if header == "\r\n" {
                        break;
                    }
                    let (name, value) = header.split_once(':').unwrap();
                    if name.eq_ignore_ascii_case("authorization") {
                        auth = value.trim().to_string();
                    }
                    if name.eq_ignore_ascii_case("content-length") {
                        length = value.trim().parse().unwrap();
                    }
                }
                for value in [
                    format!("Device=\"{host}\""),
                    format!("DeviceId=\"install-{prefix}\""),
                    "Version=\"2.1\"".into(),
                ] {
                    assert!(auth.contains(&value));
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                let body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
                if !route.starts_with("Users/Authenticate") && !route.starts_with("QuickConnect/") {
                    assert!(auth.contains(&format!("Token=\"secret-{prefix}\"")));
                }
                let item = json!({"Id":"film","Type":"Movie","Name":prefix,"UserData":{"PlaybackPositionTicks":420_000_000},"Chapters":[{"Name":"Opening","StartPositionTicks":0}]});
                let response = match route {
                    "QuickConnect/Initiate" => json!({"Code":"123456","Secret":"pairing"}),
                    "QuickConnect/Connect" => {
                        assert!(target.contains("secret=pairing"));
                        json!({"Authenticated":true})
                    }
                    "Users/AuthenticateWithQuickConnect" => {
                        assert_eq!(body["Secret"],"pairing");
                        json!({"AccessToken":format!("secret-{prefix}"),"User":{"Id":"same-user","Name":prefix}})
                    }
                    "Users/AuthenticateByName" => {
                        assert_eq!(body["Username"], prefix);
                        assert_eq!(body["Pw"], "fixture-password");
                        json!({"AccessToken":format!("secret-{prefix}"),"User":{"Id":"same-user","Name":prefix}})
                    }
                    "Items" => json!({"Items":[item], "TotalRecordCount":1}),
                    "Items/film" => item,
                    "MediaSegments/film" => json!({"Items":[]}),
                    "Items/film/PlaybackInfo" => {
                        assert!(target.contains("mediaSourceId=cut"));
                        assert_eq!(body["EnableDirectPlay"], true);
                        assert_eq!(body["EnableDirectStream"], false);
                        assert_eq!(body["EnableTranscoding"], false);
                        // Missing HEVC range metadata is sufficient for an original-file consumer.
                        json!({"PlaySessionId":"same-session", "MediaSources":[
                            {"Id":"other","Container":"mp4","SupportsDirectPlay":true},
                            {"Id":"cut","Container":"mkv","SupportsDirectPlay":true,"MediaStreams":[
                                {"Type":"Video","Codec":"hevc"},
                                {"Type":"Audio","Index":1,"Codec":"aac"},
                                {"Type":"Audio","Index":3,"Codec":"flac"}]}]})
                    }
                    "UserItems/film/UserData" => {
                        assert_eq!(prefix, "west");
                        assert_eq!(body["PlaybackPositionTicks"], 900_000_000);
                        assert_eq!(body["Played"], false);
                        Value::Null
                    }
                    "Sessions/Playing" | "Sessions/Playing/Progress" | "Sessions/Playing/Stopped" => {
                        events.lock().unwrap().push((prefix.into(), route.into(), body));
                        Value::Null
                    }
                    _ => panic!("unexpected Jellyfin path {route}"),
                }.to_string();
                write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response}",response.len()).unwrap();
            }
        });
        Self {
            address,
            reports,
            stop,
            worker: Some(worker),
        }
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let _ = TcpStream::connect(&self.address);
        if !thread::panicking() {
            self.worker.take().unwrap().join().unwrap();
        }
    }
}

#[test]
fn original_file_and_reports_follow_the_selected_account() -> Result<()> {
    let fixture = Fixture::start();
    let temp = tempfile::tempdir()?;
    let storage = StorageRoots {
        data: temp.path().join("profiles"),
        cache: temp.path().join("cache"),
    };
    let login = |prefix: &str, host: &str| -> Result<Server> {
        let config = ClientConfig {
            device_name: host.into(),
            installation_id: format!("install-{prefix}"),
            app_version: "2.1".into(),
            storage: storage.clone(),
        };
        let server = Server::new(
            &format!("http://{}/{prefix}", fixture.address),
            config.clone(),
        )?;
        let vault = Vault::default();
        let account = if prefix == "east" {
            let pairing = server.pair()?.unwrap();
            assert_eq!(pairing.code, "123456");
            server.claim(&pairing.secret)?.unwrap()
        } else {
            server.authenticate_by_name(prefix, "fixture-password")?
        };
        vault.save(&account)?;
        Server::restore(vault.load()?.unwrap(), config)
    };
    let east = login("east", "Android")?;
    let west = login("west", "Linux")?;
    assert_ne!(east.profile_path()?, west.profile_path()?);
    let browse = |server: &Server| -> Result<_> {
        Ok(server
            .catalog(&CatalogQuery::default(), None, 0, 24)?
            .items
            .remove(0))
    };
    let a = browse(&east)?;
    let b = browse(&west)?;
    assert!(east.playback(&b, &MediaChoice::default()).is_err());
    let mut sessions = Vec::new();
    for (prefix, item) in [("east", a), ("west", b)] {
        let owner = east
            .source_server(std::slice::from_ref(&west), &[], item.origin.as_deref())
            .unwrap();
        let path = owner.profile_path()?;
        let choice = MediaChoice {
            source: Some("cut".into()),
            audio: Some(3),
            subtitle: Some(-1),
        };
        preferences::save(&preferences::item_path(&path, &item.id), &choice)?;
        let prepared = owner.prepare_original(item, None, None)?;
        assert_eq!(
            prepared.item.chapters.unwrap()[0].name.as_deref(),
            Some("Opening")
        );
        let file = prepared.request;
        assert_eq!(file.resume, 42.);
        assert_eq!(file.source.id, "cut");
        assert_eq!(file.audio_index, Some(3));
        assert_eq!(file.subtitle_index, None);
        assert_eq!(file.url.path(), format!("/{prefix}/Videos/film/stream.mkv"));
        assert!(
            file.url
                .query_pairs()
                .any(|(k, v)| k == "api_key" && v == format!("secret-{prefix}"))
        );
        let export = path.join("export.json");
        Preferences::default().export(&export)?;
        Preferences::import(&export)?;
        for safe in [
            std::fs::read_to_string(export)?,
            serde_json::to_string(owner.identity().unwrap())?,
        ] {
            assert!(!safe.contains("secret-") && !safe.contains("\"token\""));
        }
        sessions.push(file.reporter.unwrap());
    }
    for (event, seconds) in [
        (PlaybackEvent::Started, 42.),
        (PlaybackEvent::Progress, 45.),
        (PlaybackEvent::Stopped, 51.),
    ] {
        for (i, report) in sessions.iter().enumerate() {
            report.report(event, seconds + i as f64, false)?;
        }
    }
    // Read an existing Windows download, including its old metadata without an origin.
    let profile = west.profile_path()?;
    let dir = profile.join("downloads").join(preferences::item_key("cut"));
    std::fs::create_dir_all(&dir)?;
    preferences::save(
        &dir.join("metadata.json"),
        &json!({
            "item":{"Id":"film","Type":"Movie","Name":"Saved film"},
            "source":{"Id":"cut","Container":"mkv"},
            "subtitle":null,"audio":null,"format":"MKV","queued":1
        }),
    )?;
    std::fs::write(dir.join("original"), b"fixture")?;
    let downloads = rustyfin_core::jellyfin::offline::Download::list(&profile)?;
    downloads[0].progress(&profile, 900_000_000, false)?;
    let (_, local, _) = downloads[0].local(&profile)?;
    assert_eq!(local.resume, 90.);
    assert_eq!(local.url.scheme(), "file");
    assert!(local.reporter.is_none());
    assert!(east.sync_downloads(&downloads).is_err());
    assert!(dir.join("pending.json").is_file());
    west.sync_downloads(&downloads)?;
    assert!(!dir.join("pending.json").exists());
    assert_eq!(
        downloads[0].item_with_progress(&profile)?.position(),
        900_000_000
    );

    let reports = fixture.reports.lock().unwrap();
    assert_eq!(reports.len(), 6);
    for (i, (prefix, path, body)) in reports.iter().enumerate() {
        assert_eq!(prefix, ["east", "west"][i % 2]);
        assert_eq!(
            path,
            [
                "Sessions/Playing",
                "Sessions/Playing/Progress",
                "Sessions/Playing/Stopped"
            ][i / 2]
        );
        assert_eq!(
            body["PositionTicks"],
            ([42, 45, 51][i / 2] + i % 2) * 10_000_000
        );
        assert_eq!(body["ItemId"], "film");
        assert_eq!(body["MediaSourceId"], "cut");
        assert_eq!(body["PlaySessionId"], "same-session");
        assert_eq!(body["PlayMethod"], "DirectPlay");
    }
    Ok(())
}
