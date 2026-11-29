use anyhow::{Context, Result, ensure};
use rustyfin_core::{
    jellyfin::{ClientConfig, Server},
    preferences::{MpvSettings, StorageRoots},
    session::{EndAction, SessionReports, SessionRules},
};
use rustyfin_jellyfin_fixture::Fixture;
use rustyfin_mpv::{Mpv, OutputOptions};
use std::time::{Duration, Instant};

// Read the two identifying properties without recording their values in assertion output.
fn expect_property(player: &Mpv, property: &std::ffi::CStr, expected: &[u8]) -> Result<()> {
    use std::ffi::{CStr, c_char, c_void};
    let (handle, library) = player.render_context_inputs();
    unsafe {
        let get = library.get::<unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_char>(
            b"mpv_get_property_string\0",
        )?;
        let free = library.get::<unsafe extern "C" fn(*mut c_void)>(b"mpv_free\0")?;
        let value = get(handle, property.as_ptr());
        ensure!(!value.is_null(), "Expected a libmpv property");
        let safe = CStr::from_ptr(value).to_bytes() == expected;
        free(value.cast());
        ensure!(safe, "Unexpected libmpv property value");
    }
    Ok(())
}

fn safe_titles(player: &Mpv) -> Result<()> {
    expect_property(player, c"options/title", b"RustyFin Player")?;
    expect_property(player, c"media-title", b"RustyFin Player")
}

#[test]
#[ignore = "set RUSTYFIN_TEST_MPV to a trusted libmpv v2 library"]
fn watch_credits_through_libmpv() -> Result<()> {
    let library = std::env::var_os("RUSTYFIN_TEST_MPV").context("Set RUSTYFIN_TEST_MPV")?;
    let root = tempfile::tempdir()?;
    let fixture = Fixture::start()?;
    let login = |name: &str| -> Result<Server> {
        let config = ClientConfig {
            device_name: "Headless player".into(),
            installation_id: "fixture-host".into(),
            app_version: "1".into(),
            storage: StorageRoots {
                data: root.path().join("data"),
                cache: root.path().join("cache"),
            },
        };
        let s = Server::new(&fixture.url(name), config.clone())?;
        Server::restore(s.authenticate_by_name(name, "fixture-password")?, config)
    };
    let east = login("east")?;
    let west = login("west")?;
    let seasons = west.seasons("series")?;
    assert_eq!(seasons.len(), 1);
    let episodes = west.season_episodes("series", Some(&seasons[0].id))?;
    assert_eq!(episodes.len(), 2);
    let ep = west.item(&episodes[0].id)?;
    let owner = east
        .source_server(std::slice::from_ref(&west), &[], ep.origin.as_deref())
        .unwrap();
    let choice = rustyfin_core::jellyfin::MediaChoice {
        audio: Some(3),
        ..Default::default()
    };
    let media = owner.prepare_original(ep, Some(110.), Some(choice))?;
    assert_eq!(media.request.audio_index, Some(3));
    let open = |request: &rustyfin_core::jellyfin::OriginalPlayback, paused| -> Result<Mpv> {
        let output = OutputOptions {
            renderer_options: vec![("vo".into(), "null".into()), ("ao".into(), "null".into())],
            shader_directory: root.path().into(),
            audio_device: "auto".into(),
            buffer_seconds: Some(10),
            allow_passthrough: false,
            start_paused: paused,
            subtitle_size: 40,
            profile7_fel: None,
        };
        let mut player = unsafe {
            Mpv::initialize(
                libloading::Library::new(&library)?,
                request,
                &MpvSettings::default(),
                output,
            )?
        };
        player.load()?;
        Ok(player)
    };
    let mut player = open(&media.request, true)?;
    let mut reports = SessionReports::new(media.request.reporter);
    let mut rules = SessionRules::default();
    let start = Instant::now();
    let mut last = 0.;
    loop {
        ensure!(
            start.elapsed() < Duration::from_secs(18),
            "Timed out awaiting natural EOF (position {last})"
        );
        let s = player.poll(false)?;
        if s.position > 0. {
            last = s.position;
        }
        if let Some(r) = reports.observe(s.ready, last, s.paused, Instant::now()) {
            r.deliver()?;
        }
        if s.ready
            && s.paused
            && rules.offer_next_during_credits(true, false, s.position, s.duration, &media.segments)
        {
            safe_titles(&player)?;
            expect_property(&player, c"aid", b"2")?;
            player.select_audio(2)?;
            expect_property(&player, c"aid", b"1")?;
            player.select_audio(3)?;
            assert!(player.select_audio(99).is_err());
            expect_property(&player, c"aid", b"2")?;
            rules.watch_credits();
            player.seek_to(118.)?;
            player.toggle()?;
        }
        if s.ended {
            ensure!(
                rules.watching_credits(),
                "Playback ended before Watch credits was selected"
            );
            assert_eq!(rules.on_end(true, false, false), Some(EndAction::Advance));
            assert_eq!(rules.on_end(true, false, false), None);
            reports.finish(last, false).unwrap().deliver()?;
            assert!(reports.finish(last, false).is_none());
            drop(player);
            let next = owner.next_episode(&media.item)?.unwrap();
            assert_eq!(next.id, "episode-2");
            let mut next = owner.prepare_original(next, Some(0.), None)?;
            // Simulate stale server metadata advertising an audio track absent from the file.
            let streams = next.request.source.media_streams.as_mut().unwrap();
            let mut missing = streams
                .iter()
                .find(|track| track.kind == "Audio")
                .unwrap()
                .clone();
            missing.index = Some(4);
            streams.push(missing);
            next.request.audio_index = Some(4);
            let mut player = open(&next.request, false)?;
            let mut next_reports = SessionReports::new(next.request.reporter);
            let start = Instant::now();
            loop {
                let status = player.poll(false)?;
                if let Some(report) = next_reports.observe(
                    status.ready,
                    status.position,
                    status.paused,
                    Instant::now(),
                ) {
                    safe_titles(&player)?;
                    assert!(player.track_warning.is_some());
                    expect_property(&player, c"aid", b"1")?;
                    report.deliver()?;
                    break;
                }
                ensure!(
                    start.elapsed() < Duration::from_secs(8),
                    "Next episode did not open"
                );
                std::thread::sleep(Duration::from_millis(20));
            }
            next_reports.finish(0., false).unwrap().deliver()?;
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let reports = fixture.reports();
    assert!(reports.iter().all(|(scope, _, _)| scope == "west"));
    assert_eq!(
        reports
            .iter()
            .filter(|(_, path, b)| path == "Sessions/Playing" && b["ItemId"] == "episode-2")
            .count(),
        1
    );
    assert_eq!(
        reports
            .iter()
            .filter(|(_, path, b)| path.ends_with("Stopped") && b["ItemId"] == "episode-1")
            .count(),
        1
    );
    Ok(())
}
