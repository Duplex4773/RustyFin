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
fn cold_start_recovers_unvisited_libraries_and_saved_rendition_checkpoints() {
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
    let (initial, profile) = restore(data.path(), &record(&format!("{authority}/")));
    for library in BrowseLibrary::ALL {
        initial.cache_library(profile.key.clone(), library).unwrap();
    }
    let storage = initial
        .owner(Some(&profile.key))
        .unwrap()
        .profile_path()
        .unwrap();
    save_copy(&storage, optimized, DownloadQuality::P720, 670_000_000);
    save_copy(&storage, original, DownloadQuality::Original, 830_000_000);
    fixture.join().unwrap();
    drop(initial);

    let (cold, restored) = restore(data.path(), &record(&authority));
    let origin = restored.key;
    assert_eq!(origin, profile.key);
    assert_eq!(cold.owner(Some(&origin)).unwrap().profile_path().unwrap(), storage);
    assert_eq!(cold.connection_available(origin.clone()), Some(false));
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
    assert!(
        !fs::read_dir(storage.join("android-catalog-v1"))
            .unwrap()
            .any(|entry| entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with("view-"))
    );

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
