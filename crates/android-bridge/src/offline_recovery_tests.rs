use super::*;
use destinations::{LibraryFilter, LibrarySort};
use rustyfin_core::jellyfin::offline::{Download, DownloadQuality};
use serde_json::json;
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    path::Path,
    thread,
};

struct StoredAccount(Vec<u8>);

impl AndroidVault for StoredAccount {
    fn read(&self) -> Result<Option<Vec<u8>>, BridgeError> {
        Ok(Some(self.0.clone()))
    }

    fn write(&self, _: Vec<u8>) -> Result<(), BridgeError> {
        unreachable!("restoring an account does not rewrite credentials")
    }

    fn delete(&self) -> Result<(), BridgeError> {
        unreachable!("restoring an account does not delete credentials")
    }

    fn read_profiles(&self) -> Result<Vec<Vec<u8>>, BridgeError> {
        Ok(Vec::new())
    }

    fn write_profile(&self, _: String, _: Vec<u8>) -> Result<(), BridgeError> {
        unreachable!("restoring an account does not rewrite profiles")
    }
}

fn restore(data: &Path, record: &[u8]) -> (Arc<Client>, Profile) {
    let client = Client::new(
        "Android offline fixture".into(),
        "offline-fixture".into(),
        "0.1.92".into(),
        data.join("profiles").to_string_lossy().into_owned(),
        data.join("cache").to_string_lossy().into_owned(),
        Box::new(StoredAccount(record.to_vec())),
    );
    let profile = client.restore().unwrap().unwrap();
    (client, profile)
}

#[test]
fn library_probe_distinguishes_expired_credentials_from_forbidden_access() {
    for (status, expected) in [
        ("401 Unauthorized", ConnectionState::SignInRequired),
        ("403 Forbidden", ConnectionState::Failed),
    ] {
        let data = tempfile::tempdir().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let record = serde_json::to_vec(&json!({
            "server": format!("http://{}", listener.local_addr().unwrap()),
            "device": "fixture", "user": "west", "token": "fixture",
        })).unwrap();
        let (client, profile) = restore(data.path(), &record);
        let fixture = thread::spawn(move || {
            let (mut connection, _) = listener.accept().unwrap();
            connection.set_read_timeout(Some(Duration::from_secs(4))).unwrap();
            let mut lines = BufReader::new(&connection).lines();
            assert!(lines.next().unwrap().unwrap().starts_with("GET /UserViews?"));
            for line in lines {
                if line.unwrap().is_empty() {
                    break;
                }
            }
            write!(connection, "HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
        });
        assert_eq!(client.connection_state(profile.key), expected);
        fixture.join().unwrap();
    }
}

#[test]
fn cancelled_pairing_attempt_does_not_claim_or_open_an_address() {
    let data = tempfile::tempdir().unwrap();
    let record = serde_json::to_vec(&json!({
        "server": "http://127.0.0.1:9", "device": "fixture", "user": "west", "token": "fixture",
    }))
    .unwrap();
    let (client, profile) = restore(data.path(), &record);
    let cancelled = client.cancel_pairing();
    let current = client.cancel_pairing();
    assert_ne!(cancelled, current);
    assert!(client.begin_pairing("bad address".into(), cancelled).unwrap().is_none());
    assert!(client.claim_pairing(cancelled).unwrap().is_none());
    assert_eq!(client.profiles()[0].key, profile.key);
}

#[test]
fn reauthentication_rejects_a_different_user_before_writing_credentials() {
    let data = tempfile::tempdir().unwrap();
    let record = |user| serde_json::to_vec(&json!({
        "server": "http://127.0.0.1:9", "device": "fixture", "user": user, "token": "fixture",
    })).unwrap();
    let (client, profile) = restore(data.path(), &record("west"));
    let wrong_user = Account::decode_from_vault(&record("east")).unwrap();
    // StoredAccount fails the test if any credential write is attempted.
    assert!(client.finish_sign_in(wrong_user, Some(&profile.key)).is_err());
    assert_eq!(client.profiles().first().unwrap().key, profile.key);
}

fn save_copy(profile: &Path, item: serde_json::Value, quality: DownloadQuality, ticks: u64) {
    let bytes = b"fixture download body";
    let source = format!("saved-{}", item["Id"].as_str().unwrap());
    let download: Download = serde_json::from_value(json!({
        "item": item,
        "source": { "Id": source, "Size": bytes.len(), "Container": "mkv" },
        "quality": quality,
        "format": if quality == DownloadQuality::Original { "MKV" } else { "MP4" },
        "queued": 1
    }))
    .unwrap();
    let dir = profile.join("downloads").join(download.storage_key());
    fs::create_dir_all(&dir).unwrap();
    preferences::save(&dir.join("metadata.json"), &download).unwrap();
    fs::write(dir.join("original"), bytes).unwrap();
    download.progress(profile, ticks, false).unwrap();
}

#[test]
fn appearance_and_collection_layout_stay_with_the_browsed_profile() {
    use destinations::SettingsChange;
    use presentation::{BackgroundStyle, LightLevel};

    let root = tempfile::tempdir().unwrap();
    let record = |user| serde_json::to_vec(&json!({
        "server": "http://127.0.0.1:9", "device": "fixture", "user": user, "token": "fixture",
    })).unwrap();
    let (client, first) = restore(root.path(), &record("east"));
    let before = client.phone_settings(first.key.clone()).unwrap();
    for change in [
        SettingsChange::Background { style: BackgroundStyle::ArtworkWash },
        SettingsChange::AdaptiveLight { level: LightLevel::Vivid },
        SettingsChange::LiveBackdrops { level: LightLevel::Bold },
        SettingsChange::CollectionSpotlight { enabled: true },
        SettingsChange::ReduceMotion { enabled: true },
    ] {
        client.update_phone_settings(first.key.clone(), change).unwrap();
    }
    let (again, profile) = restore(root.path(), &record("east"));
    let current = again.phone_settings(profile.key).unwrap();
    assert!(matches!(current.background, BackgroundStyle::ArtworkWash));
    assert!(matches!(current.adaptive_light, LightLevel::Vivid));
    assert!(matches!(current.live_backdrops, LightLevel::Bold));
    assert!(current.collection_spotlight && current.reduce_motion);
    assert_eq!(current.rustyfin_recommendations, before.rustyfin_recommendations);
    let (other, second) = restore(root.path(), &record("west"));
    let fresh = other.phone_settings(second.key).unwrap();
    assert!(matches!(fresh.adaptive_light, LightLevel::Off));
    assert!(matches!(fresh.live_backdrops, LightLevel::Off));
    assert!(!fresh.collection_spotlight);
}

#[test]
fn portable_settings_keep_receiving_device_values() {
    use rustyfin_core::preferences::Preferences;
    let root = tempfile::tempdir().unwrap();
    let record = |user| serde_json::to_vec(&json!({
        "server": "http://127.0.0.1:9", "device": "fixture", "user": user, "token": "fixture",
    })).unwrap();
    let (sender, first) = restore(root.path(), &record("east"));
    let (receiver, second) = restore(root.path(), &record("west"));
    let path = |client: &Client, profile: &Profile| {
        client.owner(Some(&profile.key)).unwrap().profile_path().unwrap().join("preferences.json")
    };
    let sender_path = path(&sender, &first);
    let receiver_path = path(&receiver, &second);
    let from = Preferences {
        subtitle_size: 60,
        audio_endpoint: Some("sender-audio".into()),
        fullscreen_display: Some("sender-display".into()),
        download_destination: Some(root.path().join("sender-downloads")),
        discord_app: Some("sender-service".into()),
        ..Default::default()
    };
    let to = Preferences {
        audio_endpoint: Some("receiver-audio".into()),
        fullscreen_display: Some("receiver-display".into()),
        download_destination: Some(root.path().join("receiver-downloads")),
        discord_app: Some("receiver-service".into()),
        anime_sync: true,
        ..Default::default()
    };
    preferences::save(&sender_path, &from).unwrap();
    preferences::save(&receiver_path, &to).unwrap();
    let data = sender.export_phone_settings(first.key).unwrap();
    assert!(!String::from_utf8_lossy(&data).contains("sender-"));
    receiver.import_phone_settings(second.key, data).unwrap();
    let updated: Preferences = preferences::load(&receiver_path).unwrap();
    assert_eq!(updated.subtitle_size, 60);
    assert_eq!(updated.audio_endpoint, to.audio_endpoint);
    assert_eq!(updated.fullscreen_display, to.fullscreen_display);
    assert_eq!(updated.download_destination, to.download_destination);
    assert_eq!(updated.discord_app, to.discord_app);
    assert!(updated.anime_sync);
}

#[test]
fn clearing_activity_updates_history_and_keeps_saved_media() {
    let root = tempfile::tempdir().unwrap();
    let record = serde_json::to_vec(&json!({
        "server": "http://127.0.0.1:9", "device": "fixture", "user": "west", "token": "fixture",
    })).unwrap();
    let (client, account) = restore(root.path(), &record);
    let profile = client.owner(Some(&account.key)).unwrap().profile_path().unwrap();
    save_copy(&profile, json!({"Id":"film","Name":"Film","Type":"Movie"}),
        DownloadQuality::Original, 140_000_000);
    let key = || offline::DownloadKey {
        origin: account.key.clone(),
        source: "saved-film".into(),
        storage_key: preferences::item_key("saved-film"),
    };
    let media = profile.join("downloads").join(key().storage_key).join("original");
    let bytes = fs::read(&media).unwrap();
    client.clear_download_activity(account.key.clone(), Some(key())).unwrap();
    assert!(client.saved_downloads(account.key.clone()).unwrap()[0].show_in_activity);
    client.clear_download_activity(account.key.clone(), None).unwrap();
    let library = client.download_library(account.key.clone()).unwrap();
    assert!(library.downloads[0].ready && !library.downloads[0].show_in_activity);
    assert_eq!(library.downloads[0].resume_seconds, 14.);
    assert_eq!(library.groups.len(), 1);
    assert!(library.groups[0].movie);
    assert_eq!(library.groups[0].copies[0].storage_key, key().storage_key);
    assert_eq!(fs::read(media).unwrap(), bytes);
}

#[test]
fn cold_start_recovers_unvisited_libraries_and_saved_rendition_checkpoints() {
    check_cold_recovery(false);
}

#[test]
fn cold_start_recovers_legacy_library_and_details_without_rewriting_them() {
    check_cold_recovery(true);
}

fn check_cold_recovery(legacy: bool) {
    let data = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let authority = format!("http://{}", listener.local_addr().unwrap());
    let record = |server: &str| serde_json::to_vec(&json!({
        "server": server,
        "device": "fixture", "user": "west", "token": "fixture"
    })).unwrap();
    let optimized = json!({
        "Id": "alpha", "Name": "Alpha", "Type": "Movie", "ProductionYear": 2014,
        "RunTimeTicks": 1_200_000_000, "UserData": {"IsFavorite": true},
        "MediaSources": [{"Id": "streaming-cut", "Path": "https://fixture.invalid/private"}]
    });
    let streaming_only = json!({
        "Id": "gamma", "Name": "Gamma", "Type": "Movie", "ProductionYear": 2022,
        "UserData": {"Played": true}
    });
    let original = json!({
        "Id": "zulu", "Name": "Zulu", "Type": "Movie", "ProductionYear": 2025,
        "RunTimeTicks": 1_200_000_000
    });
    let pages = [
        (
            "Movie",
            0,
            json!({"Items":[optimized.clone()], "TotalRecordCount":3}),
        ),
        (
            "Movie",
            1,
            json!({"Items":[streaming_only, original.clone()], "TotalRecordCount":3}),
        ),
        (
            "Series",
            0,
            json!({"Items":[{"Id":"show","Name":"Show","Type":"Series"}],"TotalRecordCount":1}),
        ),
        (
            "BoxSet",
            0,
            json!({"Items":[{"Id":"set","Name":"Collection","Type":"BoxSet"}],"TotalRecordCount":1}),
        ),
    ];
    let (initial, profile) = restore(data.path(), &record(&format!("{authority}/")));
    let storage = initial
        .owner(Some(&profile.key))
        .unwrap()
        .profile_path()
        .unwrap();
    if legacy {
        drop(listener);
        let dir = storage.join("android-catalog-v1");
        for library in BrowseLibrary::ALL {
            let query = library.query();
            let key = preferences::item_key(&serde_json::to_string(&query).unwrap());
            let items: Vec<_> = pages.iter().filter(|(kind, _, _)| *kind == query.kind)
                .flat_map(|(_, _, page)| page["Items"].as_array().unwrap().iter().cloned())
                .collect();
            preferences::save(&dir.join(format!("base-{key}.json")), &items).unwrap();
        }
        let key = preferences::item_key("show");
        preferences::save(&dir.join(format!("detail-{key}.json")), &json!({
            "item": { "Id": "show", "Type": "Series", "Name": "Legacy show", "Overview": "Cached before upgrade" },
            "children": [{ "Id": "season", "Type": "Season", "Name": "Season 1", "SeriesId": "show" }]
        })).unwrap();
    } else {
        let fixture = thread::spawn(move || {
            for (kind, offset, response) in pages {
                let (mut connection, _) = listener.accept().unwrap();
                connection
                    .set_read_timeout(Some(Duration::from_secs(4)))
                    .unwrap();
                let mut lines = BufReader::new(&connection).lines();
                let request = lines.next().unwrap().unwrap();
                assert!(request.starts_with("GET /Items?"));
                assert!(request.contains(&format!("includeItemTypes={kind}")));
                assert!(request.contains(&format!("startIndex={offset}")));
                for line in lines {
                    if line.unwrap().is_empty() {
                        break;
                    }
                }
                let body = response.to_string();
                write!(
                    connection, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                ).unwrap();
            }
        });
        for library in BrowseLibrary::ALL {
            initial.cache_library(profile.key.clone(), library).unwrap();
        }
        fixture.join().unwrap();
    }
    save_copy(&storage, optimized, DownloadQuality::P720, 670_000_000);
    save_copy(&storage, original, DownloadQuality::Original, 830_000_000);
    drop(initial);

    let (cold, restored) = restore(data.path(), &record(&authority));
    let origin = restored.key;
    assert_eq!(origin, profile.key);
    assert_eq!(cold.owner(Some(&origin)).unwrap().profile_path().unwrap(), storage);
    assert_eq!(cold.connection_state(origin.clone()), ConnectionState::Offline);
    assert!(matches!(
        cold.cached_library(origin.clone()),
        Some(BrowseLibrary::Movies)
    ));
    let browse = |library, filter, sort, offset| {
        cold.catalog(library, offset, Some(origin.clone()), filter, sort, true)
            .unwrap()
    };
    for (library, id) in [
        (BrowseLibrary::Shows, "show"),
        (BrowseLibrary::Collections, "set"),
    ] {
        let page = browse(library, LibraryFilter::All, LibrarySort::Title, 0);
        assert!(page.offline);
        assert_eq!(page.titles[0].key.id, id);
        assert_eq!(page.titles[0].key.origin, origin);
    }
    let films = browse(
        BrowseLibrary::Movies,
        LibraryFilter::All,
        LibrarySort::ReleaseYear,
        0,
    );
    assert_eq!(films.total, 3);
    assert_eq!(
        films
            .titles
            .iter()
            .map(|film| film.key.id.as_str())
            .collect::<Vec<_>>(),
        ["zulu", "gamma", "alpha"]
    );
    assert_eq!(
        browse(
            BrowseLibrary::Movies,
            LibraryFilter::Favourites,
            LibrarySort::Title,
            0
        )
        .titles[0]
            .key
            .id,
        "alpha"
    );
    assert_eq!(
        browse(
            BrowseLibrary::Movies,
            LibraryFilter::Unwatched,
            LibrarySort::Title,
            1
        )
        .titles[0]
            .key
            .id,
        "zulu"
    );
    assert!(
        !cold
            .details(films.titles[1].key.clone(), true, None)
            .unwrap()
            .can_play_offline
    );
    if legacy {
        let show = cold.details(TitleKey { origin: origin.clone(), id: "show".into() }, true, None).unwrap();
        assert_eq!(show.overview.as_deref(), Some("Cached before upgrade"));
        assert_eq!(show.children[0].key.origin, origin);
        assert_eq!(show.children[0].key.id, "season");
        assert!(!storage.join("offline-catalog-v1").exists());
    } else {
        assert!(storage.join("offline-catalog-v1").is_dir());
        assert!(!storage.join("android-catalog-v1").exists());
    }

    let unavailable_edition = || {
        Some(Selection {
            edition: Some("streaming-cut".into()),
            audio: None,
            subtitle: None,
        })
    };
    for (id, seconds, format) in [("alpha", 67., "MP4"), ("zulu", 83., "MKV")] {
        let key = TitleKey {
            origin: origin.clone(),
            id: id.into(),
        };
        let details = cold
            .details(key.clone(), true, unavailable_edition())
            .unwrap();
        assert!(details.offline && details.can_play_offline);
        assert_eq!(details.resume_seconds, seconds);
        let prepared = cold
            .prepare(key.clone(), false, unavailable_edition(), true)
            .unwrap();
        assert_eq!(prepared.request.resume, seconds);
        assert_eq!(prepared.request.format, format);
        assert_eq!(prepared.request.url.scheme(), "file");
        assert!(prepared.request.reporter.is_none());
        assert_eq!(prepared.downloaded_title().unwrap().key.origin, origin);
        drop(prepared);
        let from_start = cold
            .prepare(key, true, unavailable_edition(), true)
            .unwrap();
        assert_eq!(from_start.request.resume, 0.);
    }
}
