use anyhow::{Context, Result, ensure};
use rustyfin_core::{
    jellyfin::{ClientConfig, Server},
    preferences::{MpvSettings, StorageRoots},
    session::{EndAction, SessionReports, SessionRules},
};
use rustyfin_jellyfin_fixture::{Fixture, playback as fixture_media};
use rustyfin_mpv::{Mpv, OutputOptions};
use std::time::{Duration, Instant};

// Keep libmpv property values out of assertion output.
fn property_bytes(player: &Mpv, property: &std::ffi::CStr) -> Result<Vec<u8>> {
    use std::ffi::{CStr, c_char, c_void};
    let (handle, library) = player.render_context_inputs();
    unsafe {
        let get = library.get::<unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_char>(
            b"mpv_get_property_string\0",
        )?;
        let free = library.get::<unsafe extern "C" fn(*mut c_void)>(b"mpv_free\0")?;
        let value = get(handle, property.as_ptr());
        ensure!(!value.is_null(), "Expected a libmpv property");
        let bytes = CStr::from_ptr(value).to_bytes().to_vec();
        free(value.cast());
        Ok(bytes)
    }
}

fn expect_property(player: &Mpv, property: &std::ffi::CStr, expected: &[u8]) -> Result<()> {
    ensure!(
        property_bytes(player, property)? == expected,
        "Unexpected libmpv property value"
    );
    Ok(())
}

fn safe_titles(player: &Mpv) -> Result<()> {
    expect_property(player, c"options/title", b"RustyFin Player")?;
    expect_property(player, c"media-title", b"RustyFin Player")
}

#[test]
#[ignore = "set RUSTYFIN_TEST_MPV to a trusted libmpv v2 library"]
fn cached_seeks_keep_read_ahead_and_move_by_ten_seconds() -> Result<()> {
    let library = std::env::var_os("RUSTYFIN_TEST_MPV").context("Set RUSTYFIN_TEST_MPV")?;
    let root = tempfile::tempdir()?;
    let fixture = Fixture::start()?;
    let config = ClientConfig {
        device_name: "Buffered seek test".into(),
        installation_id: "fixture-seek".into(),
        app_version: "1".into(),
        storage: StorageRoots {
            data: root.path().join("data"),
            cache: root.path().join("cache"),
        },
    };
    let server = Server::new(&fixture.url("west"), config.clone())?;
    let server = Server::restore(
        server.authenticate_by_name("west", "fixture-password")?,
        config,
    )?;
    let media = server.prepare_original(server.item("episode-1")?, Some(42.), None)?;
    let mut player = unsafe {
        Mpv::initialize(
            libloading::Library::new(&library)?,
            &media.request,
            &MpvSettings::default(),
            OutputOptions {
                renderer_options: vec![("vo".into(), "null".into()), ("ao".into(), "null".into())],
                shader_directory: root.path().into(),
                audio_device: "auto".into(),
                buffer_seconds: Some(75),
                allow_passthrough: false,
                start_paused: true,
                subtitle_size: 40,
                profile7_fel: None,
            },
        )?
    };
    player.load_with_shader_support(false)?;
    let wait = |player: &mut Mpv, at: f64, min_end: f64| -> Result<f64> {
        let started = Instant::now();
        loop {
            let status = player.poll(false)?;
            if status.ready
                && status.video_presented
                && status.paused
                && (status.position - at).abs() <= 0.08
                && expect_property(player, c"seeking", b"no").is_ok()
                && let Some(&(_, end)) = status
                    .buffered_ranges
                    .iter()
                    .find(|&&(start, end)| start <= status.position + 0.25 && end >= min_end)
            {
                return Ok(end);
            }
            ensure!(
                started.elapsed() < Duration::from_secs(6),
                "Seek to {at:.3} did not retain a range ending at {min_end:.3} (position {:.3}, ranges {:?})",
                status.position,
                status.buffered_ranges
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    let end = wait(&mut player, 42., 108.)?;
    let original_reads = || {
        fixture
            .calls()
            .iter()
            .filter(|call| call.account == "west" && call.route == "Videos/episode-1/stream.mkv")
            .count()
    };
    let reads = original_reads();
    assert!(reads > 0);
    player.seek_to(55.17)?;
    wait(&mut player, 55.17, end - 0.1)?;
    player.seek(-10.)?;
    wait(&mut player, 45.17, end - 0.1)?;
    player.seek(10.)?;
    wait(&mut player, 55.17, end - 0.1)?;
    assert_eq!(
        original_reads(),
        reads,
        "Cached seeks should not reopen the original file"
    );
    Ok(())
}

#[test]
#[ignore = "set RUSTYFIN_TEST_MPV to a trusted libmpv v2 library"]
fn high_bitrate_prefill_applies_only_to_eligible_linux_originals() -> Result<()> {
    let library = std::env::var_os("RUSTYFIN_TEST_MPV").context("Set RUSTYFIN_TEST_MPV")?;
    let root = tempfile::tempdir()?;
    let fixture = Fixture::start()?;
    let config = ClientConfig {
        device_name: "Cache prefill test".into(),
        installation_id: "fixture-prefill".into(),
        app_version: "1".into(),
        storage: StorageRoots {
            data: root.path().join("data"),
            cache: root.path().join("cache"),
        },
    };
    let server = Server::new(&fixture.url("west"), config.clone())?;
    let server = Server::restore(
        server.authenticate_by_name("west", "fixture-password")?,
        config,
    )?;
    let mut original = server
        .prepare_original(
            server.item("episode-1")?,
            Some(42.),
            Some(rustyfin_core::jellyfin::MediaChoice {
                audio: Some(fixture_media::SPANISH_AUDIO),
                subtitle: Some(-1),
                ..Default::default()
            }),
        )?
        .request;
    original.source.bitrate = Some(50_000_000);
    let mut low_bitrate = original.clone();
    low_bitrate.source.bitrate = Some(49_999_999);
    let mut unknown_bitrate = original.clone();
    unknown_bitrate.source.bitrate = None;
    let mut local = original.clone();
    local.url = local.url.join("file:///rustyfin-cache-prefill-test.mkv")?;
    let mut streaming = original.clone();
    streaming.seekable = false;
    let mut requires_opening = original.clone();
    requires_opening.source.requires_opening = true;
    let mut audio = original.clone();
    audio.audio_only = true;
    let mut transcode = original.request_server_sdr()?.into_renderer_input();
    transcode.source.bitrate = original.source.bitrate;

    for (request, read_ahead, linux_prefill) in [
        (&original, None, 8),
        (&original, Some(3), 3),
        (&low_bitrate, None, 0),
        (&unknown_bitrate, None, 0),
        (&local, None, 0),
        (&streaming, None, 0),
        (&requires_opening, None, 0),
        (&audio, None, 0),
        (&transcode, None, 0),
    ] {
        let player = unsafe {
            Mpv::initialize(
                libloading::Library::new(&library)?,
                request,
                &MpvSettings::default(),
                OutputOptions {
                    renderer_options: vec![
                        ("vo".into(), "null".into()),
                        ("ao".into(), "null".into()),
                    ],
                    shader_directory: root.path().into(),
                    audio_device: "auto".into(),
                    buffer_seconds: read_ahead,
                    allow_passthrough: false,
                    start_paused: true,
                    subtitle_size: 40,
                    profile7_fel: None,
                },
            )?
        };
        let prefill = if cfg!(target_os = "linux") {
            linux_prefill
        } else {
            0
        };
        expect_property(
            &player,
            c"options/cache-pause-initial",
            if prefill > 0 { b"yes" } else { b"no" },
        )?;
        let wait = property_bytes(&player, c"options/cache-pause-wait")?;
        assert_eq!(
            std::str::from_utf8(&wait)?.parse::<f64>()?,
            f64::from(prefill.max(1))
        );
    }
    Ok(())
}

#[test]
#[ignore = "set RUSTYFIN_TEST_MPV to a trusted libmpv v2 library"]
fn decoder_exhaustion_is_distinct_from_an_http_failure() -> Result<()> {
    use rustyfin_core::jellyfin::MediaChoice;
    use rustyfin_mpv::{HardwareVideoDecoderUnavailable, VideoDecoderUnavailable};

    let library = std::env::var_os("RUSTYFIN_TEST_MPV").context("Set RUSTYFIN_TEST_MPV")?;
    let root = tempfile::tempdir()?;
    let fixture = Fixture::start()?;
    let config = ClientConfig {
        device_name: "Decoder fallback test".into(),
        installation_id: "fixture-host".into(),
        app_version: "1".into(),
        storage: StorageRoots {
            data: root.path().join("data"),
            cache: root.path().join("cache"),
        },
    };
    let west = Server::new(&fixture.url("west"), config.clone())?;
    let west = Server::restore(
        west.authenticate_by_name("west", "fixture-password")?,
        config,
    )?;
    let media = west.prepare_original(
        west.item("episode-1")?,
        Some(42.),
        Some(MediaChoice {
            audio: Some(fixture_media::SPANISH_AUDIO),
            subtitle: Some(-1),
            ..Default::default()
        }),
    )?;
    for (disable_all_decoders, missing_hardware, missing_file, transcode) in [
        (true, false, false, false),
        (false, true, false, false),
        (false, false, true, false),
        (false, false, true, true),
    ] {
        let mut request = if transcode {
            media.request.request_server_sdr()?.into_renderer_input()
        } else {
            media.request.clone()
        };
        let mut renderer_options = vec![("vo".into(), "null".into()), ("ao".into(), "null".into())];
        if disable_all_decoders {
            // Make libmpv exhaust its video decoder list while the media itself stays valid.
            renderer_options.push(("vd".into(), "-".into()));
        }
        if missing_hardware {
            // Pick a backend from the other OS so software is the only available decoder.
            let unavailable = if cfg!(windows) {
                "vaapi-copy"
            } else {
                "d3d11va-copy"
            };
            renderer_options.push(("hwdec".into(), unavailable.into()));
        }
        if missing_file {
            request.url.set_path("/west/fixture-404");
        }
        let output = OutputOptions {
            renderer_options,
            shader_directory: root.path().into(),
            audio_device: "auto".into(),
            buffer_seconds: Some(10),
            allow_passthrough: false,
            start_paused: false,
            subtitle_size: 40,
            profile7_fel: None,
        };
        let mut player = unsafe {
            let lib = libloading::Library::new(&library)?;
            if disable_all_decoders {
                Mpv::initialize(lib, &request, &MpvSettings::default(), output)?
            } else {
                Mpv::initialize_hardware_video(lib, &request, &MpvSettings::default(), output)?
            }
        };
        player.load_with_shader_support(false)?;
        let started = Instant::now();
        let failure = loop {
            match player.poll(false) {
                Err(error) => break error,
                Ok(status) => assert!(!status.ready && !status.video_presented),
            }
            ensure!(
                started.elapsed() < Duration::from_secs(8),
                "mpv did not classify the fixture failure"
            );
            std::thread::sleep(Duration::from_millis(20));
        };
        assert_eq!(
            failure.is::<VideoDecoderUnavailable>(),
            disable_all_decoders,
            "{failure:#}"
        );
        assert_eq!(
            failure.is::<HardwareVideoDecoderUnavailable>(),
            missing_hardware,
            "{failure:#}"
        );
        if transcode {
            let summary = failure.to_string();
            assert!(
                summary.contains("Jellyfin transcode") && summary.contains("HTTP 404"),
                "{summary}"
            );
            assert!(!summary.contains("api_key"));
        }
        if missing_hardware {
            let fallback = request.request_server_sdr()?.into_renderer_input();
            assert_eq!(fallback.audio_index, Some(fixture_media::SPANISH_AUDIO));
            assert_eq!(fallback.resume, 42.);
            assert!(!fallback.can_request_server_sdr());
        }
    }
    assert!(fixture.reports().is_empty());
    Ok(())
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
    let east = login(fixture_media::OTHER_ACCOUNT)?;
    let west = login(fixture_media::ACCOUNT)?;
    let seasons = west.seasons("series")?;
    assert_eq!(seasons.len(), 1);
    let episodes = west.season_episodes("series", Some(&seasons[0].id))?;
    assert_eq!(episodes.len(), 2);
    let ep = west.item(&episodes[0].id)?;
    let owner = east
        .source_server(std::slice::from_ref(&west), &[], ep.origin.as_deref())
        .unwrap();
    let choice = rustyfin_core::jellyfin::MediaChoice {
        audio: Some(fixture_media::SPANISH_AUDIO),
        ..Default::default()
    };
    let media = owner.prepare_original(ep, Some(110.), Some(choice))?;
    assert_eq!(
        media.request.audio_index,
        Some(fixture_media::SPANISH_AUDIO)
    );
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
            player.select_audio(fixture_media::ENGLISH_AUDIO)?;
            expect_property(&player, c"aid", b"1")?;
            player.select_audio(fixture_media::SPANISH_AUDIO)?;
            assert!(player.select_audio(99).is_err());
            expect_property(&player, c"aid", b"2")?;
            player.select_subtitle(Some(fixture_media::EMBEDDED_SUBTITLE))?;
            expect_property(&player, c"sid", b"1")?;
            assert!(
                player
                    .select_subtitle(Some(fixture_media::EXTERNAL_SUBTITLE))
                    .is_err()
            );
            expect_property(&player, c"sid", b"1")?;
            player.select_subtitle(None)?;
            expect_property(&player, c"sid", b"no")?;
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

#[test]
#[ignore = "set RUSTYFIN_TEST_MPV to a trusted libmpv v2 library"]
fn embedded_renderer_stays_responsive_and_finishes_without_an_audio_device() -> Result<()> {
    use rustyfin_mpv::render::RenderContext;

    let library = std::env::var_os("RUSTYFIN_TEST_MPV").context("Set RUSTYFIN_TEST_MPV")?;
    let root = tempfile::tempdir()?;
    let fixture = Fixture::start()?;
    let config = ClientConfig {
        device_name: "Software renderer test".into(),
        installation_id: "fixture-host".into(),
        app_version: "1".into(),
        storage: StorageRoots {
            data: root.path().join("data"),
            cache: root.path().join("cache"),
        },
    };
    let address = fixture_media::ACCOUNT;
    let server = Server::new(&fixture.url(address), config.clone())?;
    let server = Server::restore(
        server.authenticate_by_name(address, "fixture-password")?,
        config,
    )?;
    let item = server.item(fixture_media::EPISODE)?;
    let media = server.prepare_original(item, Some(42.), None)?;
    let mut player = unsafe {
        Mpv::initialize(
            libloading::Library::new(&library)?,
            &media.request,
            &MpvSettings::default(),
            OutputOptions {
                renderer_options: vec![
                    ("vo".into(), "libmpv".into()),
                    ("audio-fallback-to-null".into(), "yes".into()),
                ],
                shader_directory: root.path().into(),
                audio_device: "rustyfin-unavailable/fixture".into(),
                buffer_seconds: Some(10),
                allow_passthrough: false,
                start_paused: true,
                subtitle_size: 40,
                profile7_fel: None,
            },
        )?
    };
    let (wake, updates) = std::sync::mpsc::sync_channel(1);
    let mut render = {
        let (handle, library) = player.render_context_inputs();
        unsafe {
            RenderContext::software_with_updates(handle, library, move || {
                let _ = wake.try_send(());
            })?
        }
    };
    player.load_with_shader_support(false)?;
    const WIDTH: usize = 640;
    const HEIGHT: usize = 360;
    const STRIDE: usize = WIDTH * 4;
    #[repr(align(64))]
    #[derive(Clone, Copy)]
    struct PixelBlock([u8; 64]);
    let mut image = vec![PixelBlock([0; 64]); STRIDE * HEIGHT / 64];
    let mut play_until = |player: &mut Mpv,
                          ready: &dyn Fn(&rustyfin_mpv::Status, bool) -> bool,
                          failure|
     -> Result<()> {
        let time = Instant::now();
        let mut rendered = false;
        loop {
            let status = player.poll(false)?;
            if updates.try_recv().is_ok() && render.frame_changed() {
                unsafe {
                    render.render_software(
                        [WIDTH as i32, HEIGHT as i32],
                        STRIDE,
                        c"bgr0",
                        image.as_mut_ptr().cast(),
                        false,
                    )?;
                }
                rendered = true;
            }
            ensure!(
                player.track_warning.is_none(),
                "mpv reported a playback command failure"
            );
            // The synthetic video is solid blue. Bright neutral pixels
            // come from the white text of the embedded SRT cue.
            let has_cue = image
                .iter()
                .flat_map(|block| block.0.as_chunks::<4>().0.iter())
                .any(|pixel| pixel[..3].iter().all(|channel| *channel >= 190));
            if rendered && ready(&status, has_cue) {
                return Ok(());
            }
            ensure!(
                time.elapsed() < Duration::from_secs(5),
                "{failure} (position {:.2}, paused {}, rendered {}, cue {})",
                status.position,
                status.paused,
                rendered,
                has_cue,
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    play_until(
        &mut player,
        &|status, _| status.ready && status.paused && status.video_presented,
        "No paused video frame",
    )?;
    player.select_audio(fixture_media::SPANISH_AUDIO)?;
    player.select_subtitle(Some(fixture_media::EMBEDDED_SUBTITLE))?;
    assert!(
        player
            .select_subtitle(Some(fixture_media::EXTERNAL_SUBTITLE))
            .is_err()
    );

    let defaults = [
        c"sub-scale",
        c"sub-border-style",
        c"sub-back-color",
        c"sub-ass-override",
    ]
    .map(|name| property_bytes(&player, name).map(|value| (name, value)));
    player.adjust_subtitle_style(140, Some(60))?;
    expect_property(&player, c"sub-border-style", b"background-box")?;
    let scale = String::from_utf8(property_bytes(&player, c"sub-scale")?)?.parse::<f64>()?;
    ensure!(
        (scale - 1.4).abs() < 0.001,
        "Live subtitle size did not apply"
    );
    player.set_numeric(rustyfin_mpv::NumericProperty::SubtitleDelay, 0.1)?;

    for (position, expected_cue) in [(fixture_media::SUBTITLE_SEEK_SECONDS, true), (11., false)] {
        player.seek_to(position)?;
        play_until(
            &mut player,
            &|status, has_cue| {
                status.paused
                    && (status.position - position).abs() < 0.15
                    && has_cue == expected_cue
            },
            "Paused seek did not complete with the expected subtitle",
        )?;
    }

    player.adjust_subtitle_style(100, None)?;
    for entry in defaults {
        let (name, value) = entry?;
        expect_property(&player, name, &value)?;
    }
    player.set_numeric(rustyfin_mpv::NumericProperty::SubtitleDelay, 0.)?;
    player.toggle()?;
    play_until(
        &mut player,
        &|status, _| !status.paused && status.position > 11.2,
        "Playback did not resume after the paused seeks",
    )?;
    assert!(player.silent_audio_output());
    assert!(!player.has_pcm_output());
    player.seek_to(118.)?;
    play_until(
        &mut player,
        &|status, _| status.ended,
        "The embedded renderer did not reach natural EOF without an audio device",
    )?;
    drop(render);
    Ok(())
}

/// Supply a synthetic seekable Matroska clip with video and E-AC-3, DTS and
/// AAC audio tracks in that order. The default test uses a PCM-only Pulse
/// sink. Set RUSTYFIN_TEST_BITSTREAM_SINK to the mpv device name for an
/// output that accepts E-AC-3 and DTS passthrough.
#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires a PulseAudio sink and RUSTYFIN_TEST_PASSTHROUGH_MKV"]
fn embedded_audio_respects_sink_support() -> Result<()> {
    use rustyfin_mpv::render::RenderContext;

    let library = std::env::var_os("RUSTYFIN_TEST_MPV").context("Set RUSTYFIN_TEST_MPV")?;
    let clip = std::env::var_os("RUSTYFIN_TEST_PASSTHROUGH_MKV")
        .context("Set RUSTYFIN_TEST_PASSTHROUGH_MKV to a synthetic video path")?;
    let root = tempfile::tempdir()?;
    let fixture = Fixture::start()?;
    let config = ClientConfig {
        device_name: "Audio recovery test".into(),
        installation_id: "fixture-audio".into(),
        app_version: "1".into(),
        storage: StorageRoots {
            data: root.path().join("data"),
            cache: root.path().join("cache"),
        },
    };
    let server = Server::new(&fixture.url("west"), config.clone())?;
    let server = Server::restore(
        server.authenticate_by_name("west", "fixture-password")?,
        config,
    )?;
    let mut request = server
        .prepare_original(server.item("episode-1")?, Some(3.), None)?
        .request;
    request.url = url::Url::from_file_path(clip)
        .ok()
        .context("Use an absolute fixture path")?;
    request.audio_index = None;
    request.subtitle_index = None;

    let bitstream_sink = std::env::var("RUSTYFIN_TEST_BITSTREAM_SINK").ok();
    request.source.media_streams = Some(serde_json::from_str(
        r#"[{"Type":"Audio","Index":1},{"Type":"Audio","Index":2},{"Type":"Audio","Index":3}]"#,
    )?);
    for (aid, name) in [("1", "E-AC-3"), ("2", "DTS"), ("3", "AAC")] {
        let mut player = unsafe {
            Mpv::initialize(
                libloading::Library::new(&library)?,
                &request,
                &MpvSettings::default(),
                OutputOptions {
                    renderer_options: vec![
                        ("vo".into(), "libmpv".into()),
                        (
                            "ao".into(),
                            bitstream_sink
                                .as_deref()
                                .and_then(|sink| sink.split_once('/'))
                                .map_or("pulse", |(ao, _)| ao)
                                .into(),
                        ),
                        ("aid".into(), aid.into()),
                        ("audio-fallback-to-null".into(), "yes".into()),
                    ],
                    shader_directory: root.path().into(),
                    audio_device: bitstream_sink.clone().unwrap_or_else(|| "auto".into()),
                    buffer_seconds: Some(10),
                    allow_passthrough: true,
                    start_paused: false,
                    subtitle_size: 40,
                    profile7_fel: None,
                },
            )?
        };
        let mut render = {
            let (handle, lib) = player.render_context_inputs();
            unsafe { RenderContext::software(handle, lib)? }
        };
        player.load_with_shader_support(false)?;
        #[repr(align(64))]
        #[derive(Clone, Copy)]
        struct PixelBlock([u8; 64]);
        const STRIDE: usize = 320 * 4;
        let mut image = vec![PixelBlock([0; 64]); STRIDE * 180 / 64];
        let started = Instant::now();
        let mut switched = false;
        loop {
            let status = player.poll(false)?;
            if render.frame_changed() {
                unsafe {
                    render.render_software(
                        [320, 180],
                        STRIDE,
                        c"bgr0",
                        image[0].0.as_mut_ptr().cast(),
                        false,
                    )?;
                }
            }
            let bitstream_codec = aid != "3" || switched;
            let use_bitstream = bitstream_sink.is_some() && bitstream_codec;
            let actual = player.audio_output();
            let output_ready = if use_bitstream {
                actual.as_deref() == Some("Digital bitstream")
            } else {
                player.has_pcm_output()
            };
            let target = if switched { 4. } else { 3.5 };
            if output_ready && status.position >= target {
                let expected = if bitstream_codec && bitstream_sink.is_none() {
                    b"".as_slice()
                } else {
                    b"ac3,eac3,dts,dts-hd,truehd"
                };
                expect_property(&player, c"options/audio-spdif", expected)?;
                let label = if switched { "AAC → E-AC-3" } else { name };
                println!(
                    "{label}: {} at {:.3}s",
                    actual.unwrap_or_default(),
                    status.position
                );
                if aid == "3" && !switched {
                    player.select_audio(1)?;
                    switched = true;
                    continue;
                }
                if switched {
                    expect_property(&player, c"aid", b"1")?;
                }
                break;
            }
            ensure!(
                started.elapsed() < Duration::from_secs(4),
                "{name}: expected {} output (got {actual:?}, position {:.3}s)",
                if use_bitstream { "encoded" } else { "PCM" },
                status.position
            );
            std::thread::sleep(Duration::from_millis(15));
        }
    }
    Ok(())
}

#[cfg(any(windows, target_os = "linux"))]
#[test]
#[ignore = "requires a display, a compute-capable GPU and RUSTYFIN_TEST_MPV"]
fn artcnn_presets_render_on_startup_and_after_live_switches() -> Result<()> {
    use rustyfin_core::preferences::Shader;

    let library = std::env::var_os("RUSTYFIN_TEST_MPV").context("Set RUSTYFIN_TEST_MPV")?;
    let root = tempfile::tempdir()?;
    let fixture = Fixture::start()?;
    let config = ClientConfig {
        device_name: "ArtCNN test".into(),
        installation_id: "fixture-artcnn".into(),
        app_version: "1".into(),
        storage: StorageRoots {
            data: root.path().join("data"),
            cache: root.path().join("cache"),
        },
    };
    let server = Server::new(&fixture.url("west"), config.clone())?;
    let server = Server::restore(
        server.authenticate_by_name("west", "fixture-password")?,
        config,
    )?;
    let media = server.prepare_original(server.item("episode-1")?, None, None)?;
    let shader_directory = std::env::var_os("RUSTYFIN_TEST_SHADER_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("../../assets/shaders"))
        .canonicalize()?;
    let output = OutputOptions {
        renderer_options: vec![
            ("vo".into(), "gpu-next".into()),
            ("ao".into(), "null".into()),
            ("geometry".into(), "640x360".into()),
            (
                "gpu-shader-cache-dir".into(),
                root.path().to_string_lossy().into_owned(),
            ),
        ],
        shader_directory,
        audio_device: "auto".into(),
        buffer_seconds: None,
        allow_passthrough: false,
        start_paused: false,
        subtitle_size: 40,
        profile7_fel: None,
    };
    let settings = MpvSettings {
        shader: Shader::ArtCnn32,
        ..Default::default()
    };
    let mut player = unsafe {
        Mpv::initialize(
            libloading::Library::new(library)?,
            &media.request,
            &settings,
            output,
        )?
    };
    player.load()?;
    assert_eq!(player.shader, Shader::ArtCnn32);
    for preset in [
        Shader::ArtCnn32,
        Shader::ArtCnn16,
        Shader::ArtCnn16Ds,
        Shader::ArtCnn32,
    ] {
        if preset != player.shader {
            player.set_shader(preset.clone())?;
        }
        let started = Instant::now();
        loop {
            let status = player.poll(true)?;
            ensure!(
                player.shader_error.is_none(),
                "Renderer rejected {}",
                preset.label()
            );
            if status.video_presented
                && player.shader_passes().len() == 8
                && player
                    .shader_passes()
                    .iter()
                    .all(|pass| pass.description.contains(preset.label()))
            {
                // The badge uses decoded dimensions, even when an upscaler is active.
                let format = status.video_format;
                assert!(format.width > 0 && format.height > 0);
                expect_property(
                    &player,
                    c"video-params/w",
                    format.width.to_string().as_bytes(),
                )?;
                expect_property(
                    &player,
                    c"video-params/h",
                    format.height.to_string().as_bytes(),
                )?;
                assert_eq!(format.input, Some(rustyfin_mpv::Transfer::Sdr));
                break;
            }
            ensure!(
                started.elapsed() < Duration::from_secs(10),
                "Timed out waiting for eight {} passes: {:?}",
                preset.label(),
                player.shader_status
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    player.set_shader(Shader::Off)?;
    assert!(player.shader_passes().is_empty());
    Ok(())
}
