//! Two Jellyfin accounts behind different reverse-proxy prefixes deliberately reuse every media ID.
use anyhow::Result;
use rustyfin_core::jellyfin::{
    Account, CatalogQuery, ClientConfig, CredentialStore, MediaChoice, PlaybackEvent,
    PlaybackLimits, PlaybackOptions, PlaybackPolicy, PlaybackRequest, PlaybackSelection, Server,
    TranscodeCodec, TranscodeReason, VideoResolution,
};
use rustyfin_core::preferences::{self, Preferences, StorageRoots};
use rustyfin_core::session::SessionReports;
use rustyfin_jellyfin_fixture::Fixture;
use serde_json::json;
use std::cell::RefCell;
use std::num::NonZeroU32;
use std::time::{Duration, Instant};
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

#[test]
fn verified_address_switch_recovers_completed_and_partial_series_downloads() -> Result<()> {
    use rustyfin_core::{
        downloads,
        jellyfin::offline::{Download, Transfer, prepare_download_destination},
    };
    use std::{fs, sync::atomic::AtomicBool};

    let lan_endpoint = Fixture::start()?;
    let remote_endpoint = Fixture::start()?;
    let root = tempfile::tempdir()?;
    let lan = fixture_login(&lan_endpoint, root.path(), "west")?;
    let lan_profile = lan.profile_path()?;
    let disk = root.path().join("external");
    fs::create_dir(&disk)?;
    prepare_download_destination(&lan_profile, &disk)?;
    preferences::save(
        &lan_profile.join("preferences.json"),
        &Preferences {
            download_destination: Some(disk.clone()),
            ..Default::default()
        },
    )?;
    let (episodes, queued) =
        downloads::enqueue_group(&lan, &lan.item("series")?, &AtomicBool::new(false))?;
    queued?;
    assert_eq!(episodes.len(), 2);
    let completed = &episodes[0];
    let partial = &episodes[1];
    lan.transfer(completed, &Transfer::default())?;
    let (_, local, _) = completed.local(&lan_profile)?;
    let original = local.url.to_file_path().unwrap();
    let bytes = fs::read(&original)?;
    assert!(original.starts_with(&disk));
    drop(local);
    completed.progress(&lan_profile, 42_000_000, false)?;
    let partial_dir = original
        .parent()
        .unwrap()
        .with_file_name(partial.storage_key());
    fs::create_dir_all(&partial_dir)?;
    fs::write(partial_dir.join("partial"), &bytes[..128])?;
    fs::write(
        partial.dir(&lan_profile).join("partial.json"),
        br#"{"validator":"\"fixture-v1\""}"#,
    )?;
    // User pauses follow the episode. Transport failures only suppress retries at the failed address.
    partial.mark_transfer_failed(&lan_profile)?;
    partial.set_paused(&lan_profile, true)?;
    assert!(downloads::next_transfer(&episodes, &lan_profile).is_none());

    // An older installation has only address-based records. Visiting the LAN
    // libraries on upgrade must establish its identity without a fresh login.
    fs::remove_file(root.path().join("profiles/download-accounts.json"))?;
    lan.libraries()?;
    drop(lan);
    drop(lan_endpoint);

    let remote = fixture_login(&remote_endpoint, root.path(), "west")?;
    let active = remote.profile_path()?;
    assert_ne!(lan_profile, active);
    let rows = Download::list(&active)?;
    assert_eq!(rows.len(), 2);
    let ready = rows.iter().find(|d| d.ready(&active)).unwrap();
    assert_eq!(
        ready.item.origin.as_deref(),
        remote.identity().map(|a| a.key.as_str())
    );
    let (item, local, _) = ready.local(&active)?;
    assert_eq!(item.position(), 42_000_000);
    assert_eq!(local.url.to_file_path().unwrap(), original);
    drop(local);
    assert!(downloads::next_transfer(&rows, &active).is_none());
    partial.set_paused(&lan_profile, false)?;
    partial.mark_transfer_failed(&lan_profile)?;
    let next = downloads::next_transfer(&rows, &active).unwrap();
    remote.transfer(next, &Transfer::default())?;
    assert_eq!(fs::read(partial_dir.join("original"))?, bytes);
    assert!(remote_endpoint.calls().iter().any(|call| call.route
        == format!("Items/{}/Download", next.source.id)
        && call.byte_range == "bytes=128-"));
    let same = remote.add_download(&remote.item(&ready.item.id)?, &MediaChoice::default())?;
    assert!(same.ready(&active));
    assert_eq!(same.dir(&active), completed.dir(&lan_profile));
    let other = fixture_login(&remote_endpoint, root.path(), "east")?;
    assert!(Download::list(&other.profile_path()?)?.is_empty());
    assert!(other.transfer(next, &Transfer::default()).is_err());
    let config = fixture_config(root.path());
    let account = Server::new(&remote_endpoint.url("west"), config.clone())?
        .authenticate_by_name("west", "fixture-password")?;
    let vault = account.encode_for_vault()?;
    drop(remote);
    drop(remote_endpoint);
    let restored = Server::restore(Account::decode_from_vault(&vault)?, config)?;
    assert_eq!(
        Download::list(&restored.profile_path()?)?
            .iter()
            .filter(|d| d.ready(&active))
            .count(),
        2
    );
    Ok(())
}

#[test]
fn automatic_downloads_are_marked_and_manually_saving_the_same_copy_protects_it() -> Result<()> {
    use rustyfin_core::{
        downloads,
        jellyfin::offline::{Transfer, prepare_download_destination},
    };
    use std::sync::atomic::AtomicBool;

    let fixture = Fixture::start()?;
    let temp = tempfile::tempdir()?;
    let west = fixture_login(&fixture, temp.path(), "west")?;
    let profile = west.profile_path()?;
    let folder = temp.path().join("media");
    std::fs::create_dir(&folder)?;
    prepare_download_destination(&profile, &folder)?;
    preferences::save(
        &profile.join("preferences.json"),
        &Preferences {
            download_destination: Some(folder.clone()),
            ..Default::default()
        },
    )?;
    let series = west.item("series")?;
    let rules = downloads::save_rule_with_cleanup(&profile, &[], &series, 1, false, true)?;
    let records = downloads::refresh_rules(&west, &rules, &AtomicBool::new(false))?;
    assert_eq!(records.len(), 1);
    let queued = &records[0];
    assert_eq!(queued.item.id, "episode-1");
    assert!(queued.automatic());
    west.transfer(queued, &Transfer::default())?;
    assert!(queued.ready(&profile));
    let (_, local, _) = queued.local(&profile)?;
    assert!(local.url.to_file_path().unwrap().starts_with(&folder));
    drop(local);
    let saved = west.add_download(&queued.item, &MediaChoice::default())?;
    assert_eq!(saved.storage_key(), queued.storage_key());
    assert!(!saved.automatic() && saved.ready(&profile));
    assert!(!rustyfin_core::jellyfin::offline::Download::list(&profile)?[0].automatic());
    Ok(())
}

#[test]
fn new_download_destinations_keep_existing_media_and_account_ownership() -> Result<()> {
    use rustyfin_core::{
        downloads,
        jellyfin::offline::{Download, Transfer, prepare_download_destination},
    };
    use std::fs;

    let fixture = Fixture::start()?;
    let temp = tempfile::tempdir()?;
    let west = fixture_login(&fixture, temp.path(), "west")?;
    let east = fixture_login(&fixture, temp.path(), "east")?;
    let west_profile = west.profile_path()?;
    let east_profile = east.profile_path()?;
    let choice = MediaChoice::default();
    let legacy = west.add_download(&west.item("episode-1")?, &choice)?;
    west.transfer(&legacy, &Transfer::default())?;
    let legacy_media = legacy.dir(&west_profile).join("original");
    assert!(legacy_media.is_file());

    let folder = temp.path().join("More media");
    fs::create_dir(&folder)?;
    for profile in [&west_profile, &east_profile] {
        prepare_download_destination(profile, &folder)?;
        preferences::save(
            &profile.join("preferences.json"),
            &Preferences {
                download_destination: Some(folder.clone()),
                ..Default::default()
            },
        )?;
    }
    let item = west.item("episode-2")?;
    let saved = west.add_download(&item, &choice)?;
    saved.set_paused(&west_profile, true)?;
    let east_saved = east.add_download(&east.item("episode-2")?, &choice)?;
    preferences::save(
        &west_profile.join("preferences.json"),
        &Preferences::default(),
    )?;
    saved.set_paused(&west_profile, false)?;
    let records = Download::list(&west_profile)?;
    let saved = downloads::next_transfer(&records, &west_profile).unwrap();
    west.transfer(saved, &Transfer::default())?;
    east.transfer(&east_saved, &Transfer::default())?;
    assert!(legacy_media.is_file());
    assert!(!saved.dir(&west_profile).join("original").exists());
    saved.progress(&west_profile, 40_000_000, false)?;
    let (offline, local, _) = saved.local(&west_profile)?;
    let west_media = local.url.to_file_path().unwrap();
    drop(local);
    let (_, local, _) = east_saved.local(&east_profile)?;
    let east_media = local.url.to_file_path().unwrap();
    drop(local);
    assert!(west_media.starts_with(&folder) && east_media.starts_with(&folder));
    assert_ne!(west_media, east_media);
    assert_eq!(offline.position(), 40_000_000);

    let disconnected = temp.path().join("Disconnected drive");
    fs::rename(&folder, &disconnected)?;
    fs::create_dir(&folder)?;
    assert!(!saved.destination_available(&west_profile));
    assert!(downloads::next_transfer(&records, &west_profile).is_none());
    assert!(saved.remove_local(&west_profile).is_err());
    assert!(!saved.removed(&west_profile));
    assert!(legacy.ready(&west_profile));
    fs::remove_dir(&folder)?;
    fs::rename(&disconnected, &folder)?;

    saved.remove_local(&west_profile)?;
    assert!(!west_media.exists() && east_media.is_file());
    let requeued = west.add_download(&item, &choice)?;
    assert!(requeued.queued > saved.queued);
    west.transfer(&requeued, &Transfer::default())?;
    assert!(requeued.dir(&west_profile).join("original").is_file());
    assert_eq!(
        requeued.item_with_progress(&west_profile)?.position(),
        40_000_000
    );
    Ok(())
}

#[test]
fn requeuing_a_removed_edition_uses_current_tracks_and_rejects_stale_removal() -> Result<()> {
    let fixture = Fixture::start()?;
    let temp = tempfile::tempdir()?;
    let server = fixture_login(&fixture, temp.path(), "west")?;
    let profile = server.profile_path()?;
    let item = server.item("episode-1")?;
    let first = server.add_download(&item, &MediaChoice::default())?;
    let choice = MediaChoice {
        audio: Some(3),
        subtitle: Some(0),
        ..Default::default()
    };
    let unchanged = server.add_download(&item, &choice)?;
    assert_eq!(unchanged.queued, first.queued);
    assert_eq!(unchanged.audio, first.audio);
    first.remove_local(&profile)?;
    let fresh = server.add_download(&item, &choice)?;
    assert_eq!((fresh.audio, fresh.subtitle), (Some(3), Some(0)));
    assert!(fresh.queued > first.queued);
    assert!(first.remove_local(&profile).is_err());
    assert!(!fresh.removed(&profile) && !fresh.paused(&profile));
    Ok(())
}

#[test]
fn server_sdr_negotiation_keeps_the_selected_edition_and_account() -> Result<()> {
    let fixture = Fixture::start()?;
    let temp = tempfile::tempdir()?;
    let east = fixture_login(&fixture, temp.path(), "east")?;
    let west = fixture_login(&fixture, temp.path(), "west")?;
    let item = west.item("episode-1")?;
    let choice = MediaChoice {
        source: Some("ep-cut-1".into()),
        audio: Some(3),
        subtitle: Some(0),
    };
    assert!(east.playback(&item, &choice).is_err());
    let source = west.playback(&item, &choice)?;
    let sdr = source.request_server_sdr()?.into_renderer_input();
    assert!(sdr.is_server_sdr());
    assert_eq!(sdr.subtitle_index, Some(0));
    assert_eq!(
        sdr.subtitle_track.as_ref().and_then(|track| track.index),
        Some(0)
    );
    assert_eq!(sdr.url.path(), "/west/Videos/episode-1/master.m3u8");
    assert!(
        sdr.url
            .query_pairs()
            .any(|(k, v)| k == "AllowVideoStreamCopy" && v == "false")
    );
    assert!(
        sdr.url
            .query_pairs()
            .any(|(k, v)| k == "ApiKey" && v == "secret-west")
    );
    assert!(
        sdr.external_subtitle
            .as_ref()
            .unwrap()
            .path()
            .starts_with("/west/Videos/episode-1/ep-cut-1/Subtitles/0/")
    );
    assert_eq!(sdr.session, "west-sdr-session");
    assert_eq!(sdr.resume, 42.);
    let reporter = sdr.reporter.as_ref().unwrap();
    reporter.report(PlaybackEvent::Started, 42., false)?;
    reporter.report(PlaybackEvent::Stopped, 47., false)?;
    let reports = fixture.reports();
    assert_eq!(reports.len(), 2);
    for (prefix, _, payload) in &reports {
        assert_eq!(prefix, "west");
        assert_eq!(payload["PlaySessionId"], sdr.session);
        assert_eq!(payload["MediaSourceId"], "ep-cut-1");
        assert_eq!(payload["PlayMethod"], "Transcode");
    }
    Ok(())
}

#[test]
fn restored_profile_opens_and_resumes_download_after_jellyfin_stops() -> Result<()> {
    use rustyfin_core::jellyfin::{
        failure::{FailureKind, classify},
        offline::{Download, Transfer, prepare_download_destination},
    };

    let fixture = Fixture::start()?;
    let root = tempfile::tempdir()?;
    let storage = StorageRoots {
        data: root.path().join("profile"),
        cache: root.path().join("cache"),
    };
    let config = ClientConfig {
        device_name: "Offline fixture".into(),
        installation_id: "offline-test".into(),
        app_version: "0.1.86".into(),
        storage,
    };
    let connection = Server::new(&fixture.url("west"), config.clone())?;
    let mut account = connection.authenticate_by_name("west", "fixture-password")?;
    let canonical_key = account.key();
    let online = Server::restore(account.clone(), config.clone())?;
    account.server = fixture.url("west");
    let saved_sign_in = account.encode_for_vault()?;
    let profile = online.profile_path()?;
    let media = root.path().join("offline media");
    std::fs::create_dir(&media)?;
    prepare_download_destination(&profile, &media)?;
    preferences::save(
        &profile.join("preferences.json"),
        &Preferences {
            download_destination: Some(media.clone()),
            ..Default::default()
        },
    )?;
    let download = online.add_download(&online.item("episode-1")?, &MediaChoice::default())?;
    online.transfer(&download, &Transfer::default())?;
    download.progress(&profile, 420_000_000, false)?;
    drop((download, online, connection, fixture));

    let account = Account::decode_from_vault(&saved_sign_in)?;
    let offline = Server::restore(account.clone(), config)?;
    let error = offline
        .libraries_with_timeout(Duration::from_millis(250))
        .err()
        .unwrap();
    assert!(matches!(
        classify(&error),
        FailureKind::Connection | FailureKind::Timeout
    ));
    let reopened = offline.profile_path()?;
    assert_eq!(reopened, profile);
    let identity = offline.identity().unwrap();
    assert_eq!(identity.key(), canonical_key);
    assert_eq!(account.key(), canonical_key);
    assert_eq!(account.encode_for_vault()?, saved_sign_in);
    let records = Download::list(&reopened)?;
    let mut items = [records[0].item.clone()];
    offline.identify_items(&mut items);
    assert_eq!(records[0].item.origin, items[0].origin);
    let (_, playback, _) = records[0].local(&reopened)?;
    assert!(playback.url.to_file_path().unwrap().starts_with(&media));
    assert_eq!(playback.resume, 42.0);
    assert!(playback.reporter.is_none());
    drop(playback);
    records[0].progress(&reopened, 490_000_000, false)?;
    let again = Download::list(&reopened)?;
    let (_, resumed, _) = again[0].local(&reopened)?;
    assert_eq!(resumed.resume, 49.0);
    Ok(())
}

#[test]
fn a_bare_saved_server_address_uses_the_existing_canonical_profile_key() -> Result<()> {
    let root = tempfile::tempdir()?;
    let config = ClientConfig {
        device_name: "Offline fixture".into(),
        installation_id: "offline-test".into(),
        app_version: "1.0".into(),
        storage: StorageRoots {
            data: root.path().join("profile"),
            cache: root.path().join("cache"),
        },
    };
    let restore = |address: &str, user: &str| -> Result<(Account, Server)> {
        let account = Account::decode_from_vault(&serde_json::to_vec(&json!({
            "server": address, "device": "fixture", "user": user, "token": "fixture"
        }))?)?;
        let server = Server::restore(account.clone(), config.clone())?;
        Ok((account, server))
    };
    let expected = config
        .storage
        .account_path("http://127.0.0.1:48096/", "west");
    let key = expected.file_name().unwrap().to_str().unwrap();
    for address in [
        "http://127.0.0.1:48096",
        "http://127.0.0.1:48096/",
        "http://127.0.0.1:48096/web/index.html#!/home",
    ] {
        let (account, server) = restore(address, "west")?;
        assert_eq!(server.profile_path()?, expected);
        assert_eq!(server.identity().unwrap().key(), key);
        assert_eq!(account.profile().server, "http://127.0.0.1:48096/");
        assert_eq!(account.profile().key(), key);
        assert_eq!(account.key(), key);
        assert_eq!(account.server, address);
    }
    let (_, other_user) = restore("http://127.0.0.1:48096", "east")?;
    let (proxy_account, proxy_server) = restore("http://127.0.0.1:48096/primary", "west")?;
    assert_ne!(other_user.profile_path()?, expected);
    assert_ne!(proxy_server.profile_path()?, expected);
    let (same_proxy, _) = restore("http://127.0.0.1:48096/primary/", "east")?;
    assert!(
        rustyfin_core::jellyfin::federation::connections(&proxy_server, &[same_proxy]).is_empty()
    );
    assert!(
        other_user
            .source_server(
                &[],
                &[proxy_account],
                Some(&proxy_server.identity().unwrap().key())
            )
            .is_some()
    );
    Ok(())
}

#[test]
fn library_probe_distinguishes_a_closed_connection_from_http_and_decode_errors() -> Result<()> {
    use rustyfin_core::jellyfin::failure::{FailureKind, classify};
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        thread,
    };

    let root = tempfile::tempdir()?;
    let config = ClientConfig {
        device_name: "Offline fixture".into(),
        installation_id: "closed-probe".into(),
        app_version: "1.0".into(),
        storage: StorageRoots {
            data: root.path().join("profile"),
            cache: root.path().join("cache"),
        },
    };
    let probe = |response: &'static [u8]| -> Result<FailureKind> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let account = Account::decode_from_vault(&serde_json::to_vec(&json!({
            "server": format!("http://{}", listener.local_addr()?),
            "device": "fixture",
            "user": "fixture",
            "token": "fixture-token",
        }))?)?;
        let server = Server::restore(account, config.clone())?;
        let reply = thread::spawn(move || -> std::io::Result<()> {
            let (mut connection, _) = listener.accept()?;
            connection.set_read_timeout(Some(Duration::from_secs(4)))?;
            let mut headers = BufReader::new(&connection).lines();
            let request = headers.next().transpose()?.unwrap_or_default();
            assert!(request.starts_with("GET /UserViews?"), "unexpected request");
            for line in headers {
                if line?.is_empty() {
                    break;
                }
            }
            connection.write_all(response)
        });
        let result = server.libraries_with_timeout(Duration::from_secs(4));
        reply.join().expect("fixture thread panicked")?;
        Ok(classify(
            &result.err().expect("expected a failed library probe"),
        ))
    };

    assert_eq!(probe(b"")?, FailureKind::Connection);
    assert_eq!(
        probe(b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")?,
        FailureKind::Unauthorized
    );
    assert_eq!(
        probe(b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\nConnection: close\r\n\r\n!")?,
        FailureKind::InvalidResponse
    );
    Ok(())
}

#[test]
fn lan_session_recovers_after_an_unreachable_remote_and_a_rejected_saved_login() -> Result<()> {
    use rustyfin_core::jellyfin::{
        failure::LibraryProbe,
        federation::{HomeFeed, HomePayload},
    };
    let root = tempfile::tempdir()?;
    let config = fixture_config(root.path());
    let remote = Fixture::start()?;
    let remote_login = Server::new_for_sign_in(&remote.url("west"), config.clone())?
        .authenticate_by_name("west", "fixture-password")?;
    let remote_device = remote_login.device.clone();
    drop(remote);
    let timeout = std::time::Duration::from_secs(4);
    assert!(matches!(
        Server::restore(remote_login, config.clone())?.probe_libraries(timeout),
        LibraryProbe::Offline
    ));

    let lan = Fixture::start()?;
    let address = lan.url("west");
    let expired = Account::decode_from_vault(&serde_json::to_vec(&json!({
        "server": address, "device": "pre-upgrade-device", "user": "same-user", "token":"revoked",
    }))?)?;
    let profile = Server::restore(expired.clone(), config.clone())?.profile_path()?;
    assert!(matches!(
        Server::restore(expired, config.clone())?.probe_libraries(timeout),
        LibraryProbe::SignInRequired
    ));

    let renewed = Server::new_for_sign_in(&address, config.clone())?
        .authenticate_by_name("west", "fixture-password")?;
    assert_ne!(renewed.device, remote_device);
    let same_address = format!("{}/web/index.html", address.trim_end_matches('/'));
    let paired = Server::new_for_sign_in(&same_address, config.clone())?
        .claim("pairing")?
        .unwrap();
    assert_eq!(renewed.device, paired.device);
    let restored = Server::restore(renewed, config)?;
    assert_eq!(restored.profile_path()?, profile);
    assert!(
        matches!(restored.probe_libraries(timeout), LibraryProbe::Online(libraries) if !libraries.is_empty())
    );
    let home = restored.home_items(
        HomeFeed::RecentTv,
        &Default::default(),
        false,
        &Default::default(),
    )?;
    assert!(matches!(home, HomePayload::Items(items) if !items.is_empty()));
    Ok(())
}

fn fixture_config(root: &std::path::Path) -> ClientConfig {
    ClientConfig {
        device_name: "Linux".into(),
        installation_id: "sdr-fixture".into(),
        app_version: "2.1".into(),
        storage: StorageRoots {
            data: root.join("profiles"),
            cache: root.join("cache"),
        },
    }
}

fn fixture_login(fixture: &Fixture, root: &std::path::Path, prefix: &str) -> Result<Server> {
    let config = fixture_config(root);
    let server = Server::new(&fixture.url(prefix), config.clone())?;
    Server::restore(
        server.authenticate_by_name(prefix, "fixture-password")?,
        config,
    )
}

#[test]
fn technical_badges_keep_the_reachable_series_when_another_account_drops() -> Result<()> {
    use rustyfin_core::jellyfin::formats::Formats;

    let root = tempfile::tempdir()?;
    let fixture = Fixture::start()?;
    let west = fixture_login(&fixture, root.path(), "west")?;
    let east = fixture_login(&fixture, root.path(), "east")?;
    let expired = Account::decode_from_vault(&serde_json::to_vec(&json!({
        "server": fixture.url("east"), "device": "fixture", "user": "same-user", "token":"revoked",
    }))?)?;
    let reachable = (west.clone(), west.item("series")?);
    let lost = (
        Server::restore(expired, fixture_config(root.path()))?,
        east.item("series")?,
    );
    let expected = west.card_formats(&reachable.1)?;
    assert!(expected.labels().next().is_some());

    assert!(Formats::for_copies([lost.clone()]).is_err());
    assert!(Formats::for_copies([lost.clone(), reachable.clone()])? == expected);
    assert!(Formats::for_copies([reachable, lost])? == expected);
    Ok(())
}

#[test]
fn season_index_matches_episode_pages_when_missing_episodes_are_visible() -> Result<()> {
    use rustyfin_core::jellyfin::PAGE_SIZE;

    let fixture = Fixture::start()?;
    let root = tempfile::tempdir()?;
    let server = fixture_login(&fixture, root.path(), "west")?;
    let series = server.item("series")?;
    let season = "season-with-missing";
    let index = server.season_episode_index(&series.id, season)?;
    let first = server.children(&series, Some(season), 0)?;
    let second = server.children(&series, Some(season), PAGE_SIZE)?;

    assert_eq!(index.len(), 38);
    assert_eq!(index[1].id, "season-episode-2");
    assert_eq!(index[PAGE_SIZE].id, "season-episode-37");
    assert!(
        index
            .iter()
            .map(|ep| &ep.id)
            .eq(first.items.iter().chain(&second.items).map(|ep| &ep.id))
    );
    let playable = server.season_episodes(&series.id, Some(season))?;
    assert_eq!(playable.len(), 37);
    assert_eq!(playable[1].id, "season-episode-3");
    Ok(())
}

#[test]
fn collection_lineup_orders_all_pages_and_keeps_account_progress() -> Result<()> {
    let fixture = Fixture::start()?;
    let root = tempfile::tempdir()?;
    let east = fixture_login(&fixture, root.path(), "east")?;
    let west = fixture_login(&fixture, root.path(), "west")?;
    let west_collection = west.item("collection")?;
    assert!(east.collection_lineup(&west_collection).is_err());
    for (server, first_is_watched) in [(east, false), (west, true)] {
        let collection = server.item("collection")?;
        let page = server.collection_lineup(&collection)?;
        assert_eq!(page.total_record_count, 3);
        assert_eq!(
            page.items
                .iter()
                .map(|item| item.id.as_str())
                .collect::<Vec<_>>(),
            ["film", "fallback-film", "series"]
        );
        assert!(
            page.items
                .iter()
                .all(|item| item.origin == collection.origin)
        );
        assert_eq!(
            page.items[0]
                .user_data
                .as_ref()
                .and_then(|data| data.played),
            Some(first_is_watched)
        );
        assert_eq!(page.items[1].position(), 420_000_000);
        assert_eq!(page.items[1].official_rating.as_deref(), Some("PG"));
        assert!(page.items[1].overview.is_some());
        assert_eq!(
            page.items[1]
                .people
                .as_deref()
                .and_then(|people| people.first())
                .map(|person| person.name.as_str()),
            Some("Fixture actor")
        );
    }
    Ok(())
}

#[test]
fn remote_bitrate_caps_only_the_owning_remote_connection() -> Result<()> {
    let fixture = Fixture::start()?;
    let temp = tempfile::tempdir()?;
    let east = fixture_login(&fixture, temp.path(), "east")?;
    let west = fixture_login(&fixture, temp.path(), "west")?;
    let options = |policy| PlaybackOptions {
        policy,
        ..Default::default()
    };
    let rate = |bits| NonZeroU32::new(bits).unwrap();
    let prepare = |server: &Server, limit, policy| {
        server.prepare_playback_with_stream_limits(
            server.item("episode-1")?,
            None,
            PlaybackSelection::Explicit(MediaChoice {
                source: Some("ep-cut-1".into()),
                audio: Some(3),
                subtitle: Some(0),
            }),
            options(policy),
            PlaybackLimits {
                remote_bitrate: Some(limit),
                ..Default::default()
            },
            |_| false,
        )
    };

    let local = prepare(&east, rate(2_000_000), PlaybackPolicy::PreferOriginal)?;
    assert!(matches!(
        local.request,
        PlaybackRequest::Original(play) if play.remote_bitrate_limit.is_none()
            && play.url.path().starts_with("/east/")
    ));
    let under = prepare(&west, rate(5_400_000), PlaybackPolicy::PreferOriginal)?;
    let PlaybackRequest::Original(direct) = under.request else {
        panic!("A source at the cap should keep Direct Play");
    };
    assert_eq!(direct.remote_bitrate_limit, Some(rate(5_400_000)));
    let fallback = direct.request_server_sdr()?;
    assert_eq!(fallback.bitrate_limit, Some(rate(5_400_000)));
    assert_eq!(fallback.reason, TranscodeReason::DeviceCompatibility);

    let remote = prepare(&west, rate(2_000_000), PlaybackPolicy::PreferOriginal)?;
    let PlaybackRequest::ServerSdr(sdr) = remote.request else {
        panic!("A remote source over the cap should transcode");
    };
    assert_eq!(sdr.bitrate_limit, Some(rate(2_000_000)));
    assert_eq!(sdr.reason, TranscodeReason::RemoteBitrate);
    assert_eq!(sdr.resume, 42.);
    assert_eq!(sdr.source.id, "ep-cut-1");
    assert_eq!(sdr.audio_index, Some(3));
    assert_eq!(sdr.subtitle_index, Some(0));
    assert!(sdr.url.path().starts_with("/west/"));
    let reporter = sdr.reporter;
    reporter.report(PlaybackEvent::Started, 42., false)?;
    reporter.report(PlaybackEvent::Stopped, 43., false)?;

    let manual = prepare(
        &west,
        rate(2_000_000),
        PlaybackPolicy::RequireCappedServerSdr(rate(3_000_000)),
    )?;
    assert!(matches!(
        manual.request,
        PlaybackRequest::ServerSdr(play) if play.bitrate_limit == Some(rate(2_000_000))
            && play.reason == TranscodeReason::RemoteBitrate
    ));
    let calls = fixture.calls();
    let transcodes: Vec<_> = calls
        .iter()
        .filter(|call| call.enable_transcoding == Some(true))
        .collect();
    assert_eq!(transcodes.len(), 3);
    for (call, expected) in transcodes
        .into_iter()
        .zip([5_400_000, 2_000_000, 2_000_000])
    {
        assert_eq!(call.account, "west");
        assert_eq!(call.max_streaming_bitrate, Some(expected));
    }
    let reports = fixture.reports();
    assert_eq!(reports.len(), 2);
    for (owner, _, report) in reports {
        assert_eq!(owner, "west");
        assert_eq!(report["PlayMethod"], "Transcode");
    }
    Ok(())
}

#[test]
fn adaptive_step_down_preserves_remote_edition_and_tracks_and_rejects_local() -> Result<()> {
    let fixture = Fixture::start()?;
    let temp = tempfile::tempdir()?;
    let west = fixture_login(&fixture, temp.path(), "west")?;
    let east = fixture_login(&fixture, temp.path(), "east")?;
    let rate = |bps| NonZeroU32::new(bps).unwrap();
    let prepare = |server: &Server, policy, cap| {
        server.prepare_playback_with_stream_limits(
            server.item("episode-1")?,
            Some(47.25),
            PlaybackSelection::Explicit(MediaChoice {
                source: Some("ep-cut-1".into()),
                audio: Some(3),
                subtitle: Some(0),
            }),
            PlaybackOptions {
                policy,
                transcode_codec: TranscodeCodec::H264,
            },
            PlaybackLimits {
                detect_remote: true,
                remote_bitrate: cap,
                ..Default::default()
            },
            |_| false,
        )
    };
    let original = prepare(&west, PlaybackPolicy::PreferOriginal, None)?;
    assert!(matches!(original.request, PlaybackRequest::Original(play)
        if play.remote_connection && play.remote_bitrate_limit.is_none()));
    let adaptive = PlaybackPolicy::AdaptRemote(rate(3_000_000));
    assert!(prepare(&east, adaptive, None).is_err());
    let reduced = prepare(&west, adaptive, Some(rate(2_000_000)))?;
    let PlaybackRequest::ServerSdr(stream) = reduced.request else {
        panic!("Expected transcode")
    };
    assert_eq!(stream.reason, TranscodeReason::RemoteBuffering);
    assert_eq!(stream.bitrate_limit, Some(rate(2_000_000)));
    assert_eq!(stream.resume, 47.25);
    assert_eq!(stream.source.id, "ep-cut-1");
    assert_eq!(stream.audio_index, Some(3));
    assert_eq!(stream.subtitle_index, Some(0));
    assert!(
        stream
            .external_subtitle
            .is_some_and(|url| url.path().starts_with("/west/"))
    );
    let calls = fixture.calls();
    let negotiated: Vec<_> = calls
        .iter()
        .filter(|c| c.enable_transcoding == Some(true))
        .collect();
    assert_eq!(negotiated.len(), 1);
    assert_eq!(negotiated[0].account, "west");
    assert_eq!(negotiated[0].max_streaming_bitrate, Some(2_000_000));
    assert!(fixture.reports().is_empty());
    Ok(())
}

#[test]
fn preflight_can_route_a_direct_play_edition_to_the_requested_codec() -> Result<()> {
    let fixture = Fixture::start()?;
    let temp = tempfile::tempdir()?;
    let west = fixture_login(&fixture, temp.path(), "west")?;
    let item = west.item("fallback-film")?;
    let choice = || {
        PlaybackSelection::Explicit(MediaChoice {
            source: Some("cut".into()),
            audio: Some(1),
            subtitle: Some(-1),
        })
    };
    let options = PlaybackOptions {
        policy: PlaybackPolicy::PreferOriginal,
        transcode_codec: TranscodeCodec::H265,
    };
    let direct =
        west.prepare_playback_with_preflight(item.clone(), Some(12.), choice(), options, |_| {
            false
        })?;
    assert!(matches!(direct.request, PlaybackRequest::Original(_)));
    assert!(
        !fixture
            .calls()
            .iter()
            .any(|call| call.enable_transcoding == Some(true))
    );
    let result =
        west.prepare_playback_with_preflight(item, Some(12.), choice(), options, |source| {
            assert_eq!(source.id, "cut");
            true
        })?;
    let PlaybackRequest::ServerSdr(sdr) = result.request else {
        panic!("preflight did not request an SDR transcode");
    };
    assert_eq!(sdr.reason, TranscodeReason::DeviceCompatibility);
    let rendition = sdr.into_renderer_input();
    assert_eq!(rendition.resume, 12.);
    assert_eq!(rendition.format, "H.265 SDR");
    assert_eq!(rendition.audio_index, Some(1));
    assert!(
        rendition
            .url
            .query_pairs()
            .any(|(key, value)| key == "VideoCodec" && value == "hevc")
    );
    assert!(
        rendition
            .url
            .query_pairs()
            .any(|(key, value)| key == "SegmentContainer" && value == "ts")
    );
    assert!(
        rendition
            .request_server_sdr_with_codec(TranscodeCodec::H264)
            .is_err()
    );
    let mut reports = SessionReports::new(rendition.reporter);
    reports
        .observe(true, 12., false, Instant::now())
        .unwrap()
        .deliver()?;
    reports.finish(14., false).unwrap().deliver()?;
    assert_eq!(fixture.reports().len(), 2);
    assert!(fixture.reports().iter().all(|(account, _, payload)| {
        account == "west"
            && payload["PlayMethod"] == "Transcode"
            && payload["MediaSourceId"] == "cut"
    }));
    let calls = fixture.calls();
    let transcodes: Vec<_> = calls
        .iter()
        .filter(|call| call.enable_transcoding == Some(true))
        .collect();
    assert_eq!(transcodes.len(), 1);
    assert!(calls.iter().all(|call| !call.route.contains("/stream.")));
    Ok(())
}

#[test]
fn playback_policy_can_negotiate_sdr_without_a_direct_play_session() -> Result<()> {
    let fixture = Fixture::start()?;
    let temp = tempfile::tempdir()?;
    let east = fixture_login(&fixture, temp.path(), "east")?;
    let west = fixture_login(&fixture, temp.path(), "west")?;
    let item = west.item("fallback-film")?;
    let choice = MediaChoice {
        source: Some("unsupported-cut".into()),
        audio: Some(3),
        subtitle: None,
    };
    let wrong_account = east.prepare_playback(
        item.clone(),
        None,
        PlaybackSelection::Explicit(choice.clone()),
        PlaybackPolicy::RequireServerSdr,
    );
    assert!(wrong_account.is_err());
    assert!(
        !fixture
            .calls()
            .iter()
            .any(|call| call.route.ends_with("/PlaybackInfo"))
    );
    let direct_only = west
        .playback(&item, &choice)
        .err()
        .expect("The original-only API should reject this edition");
    assert!(
        direct_only
            .to_string()
            .contains("Jellyfin does not allow Direct Play")
    );

    let recent_calls = || {
        fixture
            .calls()
            .into_iter()
            .filter_map(|call| {
                call.enable_transcoding
                    .map(|flag| (call.account, call.selected_source, flag))
            })
            .collect::<Vec<_>>()
    };
    let before = recent_calls().len();
    let prepared = west.prepare_playback(
        item.clone(),
        None,
        PlaybackSelection::Explicit(choice.clone()),
        PlaybackPolicy::PreferOriginal,
    )?;
    let PlaybackRequest::ServerSdr(sdr) = prepared.request else {
        panic!("Expected an SDR stream")
    };
    assert_eq!(sdr.reason, TranscodeReason::DirectPlayUnavailable);
    assert_eq!(
        &recent_calls()[before..],
        &[
            ("west".into(), Some("unsupported-cut".into()), false),
            ("west".into(), Some("unsupported-cut".into()), true),
        ]
    );
    assert_eq!(sdr.resume, 42.);
    assert_eq!(sdr.source.id, "unsupported-cut");
    assert_eq!(sdr.audio_index, Some(3));
    assert_eq!(sdr.url.path(), "/west/Videos/fallback-film/master.m3u8");
    assert!(
        sdr.url
            .query_pairs()
            .any(|(key, value)| key == "ApiKey" && value == "secret-west")
    );
    assert!(fixture.reports().is_empty());

    let renderer = sdr.into_renderer_input();
    assert!(renderer.is_server_sdr());
    assert!(!renderer.can_request_server_sdr());
    assert_eq!(renderer.source.id, "unsupported-cut");
    assert_eq!(renderer.audio_index, Some(3));
    assert!(renderer.seekable);
    let before_retry = recent_calls().len();
    assert!(renderer.request_server_sdr().is_err());
    assert_eq!(recent_calls().len(), before_retry);
    let mut reports = SessionReports::new(renderer.reporter);
    let now = Instant::now();
    assert!(
        reports
            .observe(false, renderer.resume, false, now)
            .is_none()
    );
    reports
        .observe(true, renderer.resume, false, now)
        .unwrap()
        .deliver()?;
    assert!(
        reports
            .observe(true, 43., false, now + Duration::from_secs(1))
            .is_none()
    );
    reports.finish(45., false).unwrap().deliver()?;
    assert!(reports.finish(45., false).is_none());
    let recorded = fixture.reports();
    assert_eq!(recorded.len(), 2);
    assert_eq!(recorded[0].1, "Sessions/Playing");
    assert_eq!(recorded[1].1, "Sessions/Playing/Stopped");
    for ((prefix, _, body), position) in recorded.iter().zip([420_000_000, 450_000_000]) {
        assert_eq!(prefix, "west");
        assert_eq!(body["ItemId"], "fallback-film");
        assert_eq!(body["PlaySessionId"], renderer.session);
        assert_eq!(body["MediaSourceId"], "unsupported-cut");
        assert_eq!(body["PositionTicks"], position);
        assert_eq!(body["PlayMethod"], "Transcode");
    }

    let before = recent_calls().len();
    let prepared = west.prepare_playback(
        item.clone(),
        None,
        PlaybackSelection::Explicit(MediaChoice::default()),
        PlaybackPolicy::PreferOriginal,
    )?;
    let PlaybackRequest::Original(original) = prepared.request else {
        panic!("Expected the direct-play edition")
    };
    assert!(!original.is_server_sdr());
    assert!(original.can_request_server_sdr());
    assert_eq!(original.source.id, "cut");
    assert_eq!(&recent_calls()[before..], &[("west".into(), None, false)]);

    let explicit = west.prepare_playback(
        item,
        Some(17.5),
        PlaybackSelection::Explicit(MediaChoice {
            source: Some("cut".into()),
            ..Default::default()
        }),
        PlaybackPolicy::RequireServerSdr,
    )?;
    let PlaybackRequest::ServerSdr(explicit) = explicit.request else {
        panic!("Expected the host's SDR choice")
    };
    assert_eq!(explicit.source.id, "cut");
    assert_eq!(explicit.resume, 17.5);

    let before = recent_calls().len();
    let east_item = east.item("fallback-film")?;
    let error = east
        .prepare_playback(
            east_item,
            None,
            PlaybackSelection::Explicit(choice),
            PlaybackPolicy::PreferOriginal,
        )
        .err()
        .expect("The owning server refused the transcode");
    let message = format!("{error:#}");
    assert!(message.contains("Jellyfin did not offer SDR transcoding for this edition"));
    assert!(
        !message.contains("http") && !message.contains("api_key") && !message.contains("secret-")
    );
    assert_eq!(
        &recent_calls()[before..],
        &[
            ("east".into(), Some("unsupported-cut".into()), false),
            ("east".into(), Some("unsupported-cut".into()), true),
        ]
    );
    assert_eq!(fixture.reports().len(), 2);
    Ok(())
}

#[test]
fn display_limit_only_transcodes_oversized_video_and_combines_with_bitrate() -> Result<()> {
    let fixture = Fixture::start()?;
    let temp = tempfile::tempdir()?;
    let west = fixture_login(&fixture, temp.path(), "west")?;
    let item = west.item("episode-1")?;
    let choice = || {
        PlaybackSelection::Explicit(MediaChoice {
            source: Some("ep-cut-1".into()),
            audio: Some(3),
            subtitle: Some(0),
        })
    };
    let prepare = |width, height, policy| {
        west.prepare_playback_with_limits(
            item.clone(),
            Some(42.),
            choice(),
            PlaybackOptions {
                policy,
                ..Default::default()
            },
            VideoResolution::new(width, height),
            |_| false,
        )
    };
    assert!(matches!(
        prepare(128, 72, PlaybackPolicy::PreferOriginal)?.request,
        PlaybackRequest::Original(_)
    ));
    let capped = prepare(96, 72, PlaybackPolicy::PreferOriginal)?;
    let PlaybackRequest::ServerSdr(transcode) = capped.request else {
        panic!("oversized width must transcode")
    };
    assert_eq!(transcode.resume, 42.);
    assert_eq!(transcode.audio_index, Some(3));
    assert_eq!(transcode.subtitle_index, Some(0));
    assert_eq!(transcode.resolution_limit, VideoResolution::new(96, 72));
    assert_eq!(transcode.reason, TranscodeReason::DisplayResolution);
    assert_eq!(
        transcode
            .url
            .query_pairs()
            .find(|(k, _)| k == "MaxWidth")
            .unwrap()
            .1,
        "96"
    );
    assert_eq!(
        transcode
            .url
            .query_pairs()
            .find(|(k, _)| k == "MaxHeight")
            .unwrap()
            .1,
        "72"
    );
    transcode
        .reporter
        .report(PlaybackEvent::Started, 42., false)?;
    transcode
        .reporter
        .report(PlaybackEvent::Stopped, 46., false)?;
    let rate = NonZeroU32::new(2_000_000).unwrap();
    let capped = prepare(128, 64, PlaybackPolicy::RequireCappedServerSdr(rate))?;
    let PlaybackRequest::ServerSdr(transcode) = capped.request else {
        panic!("expected a capped transcode")
    };
    assert_eq!(transcode.resolution_limit, VideoResolution::new(128, 64));
    assert_eq!(transcode.reason, TranscodeReason::SelectedBitrate);
    assert!(
        transcode
            .url
            .query_pairs()
            .any(|(k, v)| k == "VideoBitrate" && v == "1872000")
    );
    let limits: Vec<_> = fixture
        .calls()
        .into_iter()
        .filter(|call| call.enable_transcoding == Some(true))
        .map(|call| {
            (
                call.account,
                call.resolution_limit,
                call.max_streaming_bitrate,
            )
        })
        .collect();
    assert_eq!(
        limits,
        vec![
            ("west".into(), Some((96, 72)), Some(i32::MAX as u64)),
            ("west".into(), Some((128, 64)), Some(2_000_000)),
        ]
    );
    assert!(
        fixture
            .reports()
            .iter()
            .all(|(owner, _, payload)| owner == "west" && payload["PlayMethod"] == "Transcode")
    );
    Ok(())
}

#[test]
fn selecting_a_bitrate_preserves_the_episode_tracks_and_reports_the_new_route() -> Result<()> {
    let fixture = Fixture::start()?;
    let temp = tempfile::tempdir()?;
    let west = fixture_login(&fixture, temp.path(), "west")?;
    let item = west.item("episode-1")?;
    let choice = || {
        PlaybackSelection::Explicit(MediaChoice {
            source: Some("ep-cut-1".into()),
            audio: Some(3),
            subtitle: Some(0),
        })
    };
    let original = west.prepare_playback(
        item.clone(),
        Some(42.),
        choice(),
        PlaybackPolicy::PreferOriginal,
    )?;
    let PlaybackRequest::Original(original) = original.request else {
        panic!("expected Direct Play")
    };
    let reporter = original.reporter.unwrap();
    reporter.report(PlaybackEvent::Started, 42., false)?;
    reporter.report(PlaybackEvent::Stopped, 43.25, true)?;

    let limit = NonZeroU32::new(2_000_000).unwrap();
    let prepared = west.prepare_playback(
        item.clone(),
        Some(43.25),
        choice(),
        PlaybackPolicy::RequireCappedServerSdr(limit),
    )?;
    let PlaybackRequest::ServerSdr(transcode) = prepared.request else {
        panic!("bitrate selection must transcode")
    };
    assert_eq!(transcode.resume, 43.25);
    assert_eq!(transcode.audio_index, Some(3));
    assert_eq!(transcode.subtitle_index, Some(0));
    assert!(transcode.external_subtitle.is_some());
    assert!(
        transcode
            .url
            .query_pairs()
            .any(|(key, value)| key == "VideoBitrate" && value == "1872000")
    );
    transcode
        .reporter
        .report(PlaybackEvent::Started, 43.25, true)?;
    transcode
        .reporter
        .report(PlaybackEvent::Stopped, 46.0, false)?;

    let original =
        west.prepare_playback(item, Some(46.0), choice(), PlaybackPolicy::PreferOriginal)?;
    assert!(matches!(original.request, PlaybackRequest::Original(_)));
    let calls = fixture.calls();
    let transcodes: Vec<_> = calls
        .iter()
        .filter(|call| call.enable_transcoding == Some(true))
        .collect();
    assert_eq!(transcodes.len(), 1);
    assert_eq!(transcodes[0].max_streaming_bitrate, Some(2_000_000));
    let reports = fixture.reports();
    assert_eq!(reports.len(), 4);
    assert!(
        reports
            .iter()
            .all(|(owner, _, body)| owner == "west" && body["MediaSourceId"] == "ep-cut-1")
    );
    assert_eq!(reports[1].1, "Sessions/Playing/Stopped");
    assert_eq!(reports[1].2["PlayMethod"], "DirectPlay");
    assert_eq!(reports[2].1, "Sessions/Playing");
    assert_eq!(reports[2].2["PlayMethod"], "Transcode");
    assert_eq!(reports[2].2["PositionTicks"], 432_500_000);
    Ok(())
}

#[test]
fn original_file_and_reports_follow_the_selected_account() -> Result<()> {
    let fixture = Fixture::start()?;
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
        let server = Server::new(&fixture.url(prefix), config.clone())?;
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
                .any(|(k, v)| k == "ApiKey" && v == format!("secret-{prefix}"))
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

    let calls = fixture.calls();
    let sync: Vec<_> = calls
        .iter()
        .filter(|c| c.route == "UserItems/film/UserData")
        .collect();
    assert_eq!(sync.len(), 1);
    assert_eq!(sync[0].account, "west");
    assert_eq!(sync[0].progress, Some((900_000_000, false)));
    for call in calls {
        if call.route == "Items/film/PlaybackInfo" {
            assert_eq!(call.selected_source.as_deref(), Some("cut"));
        }
        assert_eq!(
            call.device,
            if call.account == "east" {
                "Android"
            } else {
                "Linux"
            }
        );
        assert_eq!(call.installation, format!("install-{}", call.account));
        assert_eq!(call.version, "2.1");
    }
    let reports = fixture.reports();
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
