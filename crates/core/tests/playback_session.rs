use anyhow::Result;
use rustyfin_core::{
    downloads::{self, Coordinator},
    jellyfin::{ClientConfig, Server, offline::Transfer},
    preferences::StorageRoots,
    session::{EndAction, ReportQueue, SessionReports, SessionRules},
};
use rustyfin_jellyfin_fixture::{Fixture, playback as fixture_media};
use std::{
    path::Path,
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};

fn login(fixture: &Fixture, root: &Path, account: &str) -> Result<Server> {
    let config = ClientConfig {
        device_name: "Session test".into(),
        installation_id: "fixture-install".into(),
        app_version: "1".into(),
        storage: StorageRoots {
            data: root.join("profiles"),
            cache: root.join("cache"),
        },
    };
    let server = Server::new(&fixture.url(account), config.clone())?;
    Server::restore(
        server.authenticate_by_name(account, "fixture-password")?,
        config,
    )
}

#[test]
fn replacing_a_stream_preserves_the_report_on_rollback_and_closes_it_on_commit() -> Result<()> {
    use rustyfin_core::{
        jellyfin::MediaChoice,
        session::{ResumeCheckpoint, ResumeState, StreamReadiness, StreamReplacement},
    };
    let fixture = Fixture::start()?;
    let root = tempfile::tempdir()?;
    let server = login(&fixture, root.path(), fixture_media::ACCOUNT)?;
    let item = server.item(fixture_media::EPISODE)?;
    let original = server
        .prepare_original(
            item,
            Some(41.7),
            Some(MediaChoice {
                source: Some("ep-cut-1".into()),
                audio: Some(fixture_media::SPANISH_AUDIO),
                subtitle: Some(-1),
            }),
        )?
        .request;
    let replacement = original.request_server_sdr()?.into_renderer_input();
    let resume = ResumeState::capture(true, 41.7, true);
    let now = Instant::now();
    let mut reports = SessionReports::new(original.reporter.clone());
    reports
        .observe(true, resume.position, true, now)
        .unwrap()
        .deliver()?;
    let attempt = StreamReplacement::new(
        original.clone(),
        reports,
        resume,
        ResumeCheckpoint::default(),
        now,
    );
    assert_eq!(
        attempt.readiness(now, false, false),
        StreamReadiness::Opening
    );
    assert_eq!(attempt.readiness(now, false, true), StreamReadiness::Failed);
    assert_eq!(
        attempt.readiness(now + Duration::from_secs(40), false, false),
        StreamReadiness::Failed
    );
    let (restored, mut reports) = attempt.rollback();
    assert_eq!(restored.session, original.session);
    assert_eq!(restored.resume, 41.7);
    assert!(
        reports
            .observe(true, 41.7, true, now + Duration::from_secs(1))
            .is_none()
    );
    assert_eq!(fixture.reports().len(), 1);

    let attempt =
        StreamReplacement::new(restored, reports, resume, ResumeCheckpoint::default(), now);
    assert_eq!(
        attempt.readiness(now, true, false),
        StreamReadiness::Presented
    );
    attempt.finish_previous().unwrap().deliver()?;
    SessionReports::new(replacement.reporter.clone())
        .observe(true, 41.7, true, now)
        .unwrap()
        .deliver()?;
    let events = fixture.reports();
    assert_eq!(
        events
            .iter()
            .map(|(_, path, _)| path.as_str())
            .collect::<Vec<_>>(),
        [
            "Sessions/Playing",
            "Sessions/Playing/Stopped",
            "Sessions/Playing"
        ]
    );
    assert_eq!(events[1].2["PlaySessionId"], original.session);
    assert_eq!(events[1].2["PositionTicks"], 417_000_000);
    assert_eq!(events[2].2["PlaySessionId"], replacement.session);
    assert_eq!(events[2].2["IsPaused"], true);
    Ok(())
}

#[test]
fn artwork_cache_reuses_desktop_entries_and_separates_accounts() -> Result<()> {
    use rustyfin_core::{artwork_cache::ArtworkCache, jellyfin::ArtKind};
    let fixture = Fixture::start()?;
    let root = tempfile::tempdir()?;
    let east = login(&fixture, root.path(), "east")?;
    let west = login(&fixture, root.path(), "west")?;
    let east_art = east.item("film")?.art(ArtKind::Poster).unwrap();
    let west_art = west.item("film")?.art(ArtKind::Poster).unwrap();
    let cache = ArtworkCache::new(root.path(), 1024 * 1024);
    let key = east_art.cache_key(&east.identity().unwrap().key()).unwrap();
    let legacy = root.path().join(&key[..1]).join(format!("{key}.art"));
    std::fs::create_dir_all(legacy.parent().unwrap())?;
    let image = east.artwork(&east_art)?;
    std::fs::write(legacy, &image)?;
    let calls = fixture.calls().len();
    assert_eq!(cache.entry(&east, &east_art).unwrap().read(), Some(image));
    assert!(cache.entry(&west, &west_art).unwrap().read().is_none());
    assert_eq!(fixture.calls().len(), calls);
    Ok(())
}

#[test]
fn seasons_from_different_accounts_keep_their_origin_when_ids_collide() -> Result<()> {
    let fixture = Fixture::start()?;
    let root = tempfile::tempdir()?;
    let east = login(&fixture, root.path(), fixture_media::OTHER_ACCOUNT)?;
    let west = login(&fixture, root.path(), fixture_media::ACCOUNT)?;
    let east_seasons = east.seasons("series")?;
    let west_seasons = west.seasons("series")?;
    assert_eq!(east_seasons.len(), 1);
    assert_eq!(west_seasons.len(), 1);
    let (east_season, west_season) = (&east_seasons[0], &west_seasons[0]);
    assert_eq!(east_season.id, "season-1");
    assert_eq!(east_season.id, west_season.id);
    assert_eq!(
        east_season.origin.as_deref(),
        Some(east.identity().unwrap().key().as_str())
    );
    assert_eq!(
        west_season.origin.as_deref(),
        Some(west.identity().unwrap().key().as_str())
    );
    assert_ne!(east_season.origin, west_season.origin);
    Ok(())
}

#[test]
fn episode_group_resolves_the_current_season_without_losing_the_account() -> Result<()> {
    let fixture = Fixture::start()?;
    let root = tempfile::tempdir()?;
    let server = login(&fixture, root.path(), "west")?;
    let mut episode = server.item("episode-2")?;
    episode.season_id = None;
    let group = server.episode_group(&episode, vec![], 0)?;
    assert_eq!(
        group.seasons[group.selected].id.as_deref(),
        Some("season-1")
    );
    assert!(group.episodes.iter().all(|e| e.origin == episode.origin));
    assert_eq!(
        group
            .episodes
            .iter()
            .map(|e| e.id.as_str())
            .collect::<Vec<_>>(),
        ["episode-1", "episode-2"]
    );
    assert!(server.episode_group(&episode, group.seasons, 1).is_err());
    Ok(())
}

#[test]
fn stale_subtitle_preferences_recover_but_explicit_selections_stay_strict() -> Result<()> {
    use rustyfin_core::{
        jellyfin::{MediaChoice, PlaybackSelection, PlaybackWarning},
        preferences::{item_path, save},
    };
    let fixture = Fixture::start()?;
    let root = tempfile::tempdir()?;
    let server = login(&fixture, root.path(), "west")?;
    let episode = server.item("episode-1")?;
    let stale = MediaChoice {
        source: Some("ep-cut-1".into()),
        audio: Some(3),
        subtitle: Some(2), // Subtitle was renumbered to index 0 by Jellyfin.
    };
    let path = item_path(&server.profile_path()?, &episode.id);
    save(&path, &stale)?;
    let recovered = server.prepare_original(episode.clone(), Some(41.7), None)?;
    assert_eq!(
        recovered.warning,
        Some(PlaybackWarning::SavedSubtitleUnavailable)
    );
    assert_eq!(recovered.choice.subtitle, Some(-1));
    assert_eq!(recovered.request.subtitle_index, None);
    assert_eq!(recovered.request.source.id, "ep-cut-1");
    assert_eq!(recovered.request.audio_index, Some(3));
    assert_eq!(recovered.request.resume, 41.7);
    assert!(recovered.request.source.subtitle_track(0).is_some());
    assert!(
        server
            .prepare_original(episode.clone(), None, Some(stale.clone()))
            .is_err()
    );

    server.save_series_tracks(&episode, &recovered.request.source, None, Some(0))?;
    let recovered =
        server.prepare_original_with_selection(episode, None, PlaybackSelection::Saved(stale))?;
    assert_eq!(
        recovered.warning,
        Some(PlaybackWarning::SavedSubtitleUnavailable)
    );
    assert_eq!(recovered.choice.subtitle, None);
    assert_eq!(recovered.request.subtitle_index, Some(0));
    assert!(recovered.request.external_subtitle.is_some());
    Ok(())
}

#[test]
fn watch_credits_advances_once_and_reports_to_the_episode_owner() -> Result<()> {
    let fixture = Fixture::start()?;
    let root = tempfile::tempdir()?;
    let active = login(&fixture, root.path(), "east")?;
    let other = login(&fixture, root.path(), "west")?;
    let collision = active.item(fixture_media::EPISODE)?;
    let selected = other.item(fixture_media::EPISODE)?;
    assert_eq!(collision.id, selected.id);
    assert_ne!(collision.origin, selected.origin);
    let owner = active
        .source_server(
            std::slice::from_ref(&other),
            &[],
            selected.origin.as_deref(),
        )
        .unwrap();
    let media = owner.prepare_original(selected, None, None)?;
    let mut reports = SessionReports::new(media.request.reporter);
    let now = Instant::now();
    assert!(reports.observe(false, 0., false, now).is_none());
    let queue = ReportQueue::new(|| {});
    assert!(queue.submit(reports.observe(true, 42., false, now).unwrap()));
    assert!(
        reports
            .observe(true, 43., false, now + Duration::from_secs(1))
            .is_none()
    );
    assert!(
        queue.submit(
            reports
                .observe(true, 101., false, now + Duration::from_secs(60))
                .unwrap()
        )
    );
    let mut rules = SessionRules::default();
    assert!(rules.offer_next_during_credits(true, false, 101., 120., &media.segments));
    assert_eq!(rules.auto_skip_target(&media.segments, 101., true), None);
    rules.watch_credits();
    assert!(!rules.offer_next_during_credits(true, false, 112., 120., &media.segments));
    assert_eq!(rules.auto_skip_target(&media.segments, 119., true), None);
    let mut advances = 0;
    for _ in 0..2 {
        if let Some(action) = rules.on_end(true, false, false) {
            assert_eq!(action, EndAction::Advance);
            assert!(queue.submit(reports.finish(120., false).unwrap()));
            let next = owner.next_episode(&media.item)?.unwrap();
            assert_eq!(next.id, fixture_media::NEXT_EPISODE);
            let next = owner.prepare_original(next, None, None)?;
            assert!(
                queue.submit(
                    SessionReports::new(next.request.reporter)
                        .observe(true, 0., false, now)
                        .unwrap()
                )
            );
            advances += 1;
        }
    }
    assert_eq!(advances, 1);
    assert!(reports.finish(120., false).is_none());
    assert!(reports.observe(true, 120., false, now).is_none());
    assert!(queue.finish());
    let events = fixture.reports();
    assert_eq!(
        events
            .iter()
            .map(|(_, path, _)| path.as_str())
            .collect::<Vec<_>>(),
        [
            "Sessions/Playing",
            "Sessions/Playing/Progress",
            "Sessions/Playing/Stopped",
            "Sessions/Playing"
        ]
    );
    assert!(
        events
            .iter()
            .all(|(account, _, body)| account == "west" && body["PlaySessionId"] == "same-session")
    );
    assert_eq!(events[2].2["ItemId"], "episode-1");
    assert_eq!(events[2].2["MediaSourceId"], "ep-cut-1");
    assert_eq!(events[2].2["PositionTicks"], 1200000000);
    assert_eq!(events[3].2["ItemId"], "episode-2");
    Ok(())
}
#[test]
fn watch_credits_respects_sleep_and_explicit_queues() {
    for (autoplay, queue, sleep, expected) in [
        (false, false, false, EndAction::Stop),
        (false, true, false, EndAction::Advance),
        (true, true, true, EndAction::Stop),
    ] {
        let mut rules = SessionRules::default();
        rules.watch_credits();
        assert_eq!(rules.on_end(autoplay, queue, sleep), Some(expected));
        assert!(!rules.claim_end());
    }
    let mut rules = SessionRules::default();
    assert!(rules.claim_end());
    assert_eq!(rules.on_end(true, false, false), None);
}
#[test]
fn series_downloads_use_the_profile_rule_and_checkpoint_schedule() -> Result<()> {
    let fixture = Fixture::start()?;
    let root = tempfile::tempdir()?;
    let server = login(&fixture, root.path(), "west")?;
    let profile = server.profile_path()?;
    let series = server.item("series")?;
    let rules = downloads::save_rule(&profile, &[], &series, 1, false)?;
    let cancel = AtomicBool::new(false);
    let other = login(&fixture, root.path(), "east")?;
    assert!(downloads::enqueue_group(&other, &series, &cancel).is_err());
    let records = downloads::refresh_rules(&server, &rules, &cancel)?;
    assert_eq!(records.len(), 1);
    assert_eq!(downloads::refresh_rules(&server, &rules, &cancel)?.len(), 1);
    let d = downloads::next_transfer(&records, &profile).unwrap();
    d.set_paused(&profile, true)?;
    assert!(downloads::next_transfer(&records, &profile).is_none());
    d.set_paused(&profile, false)?;
    server.transfer(d, &Transfer::default())?;
    assert!(downloads::next_transfer(&records, &profile).is_none());
    let (all, result) = downloads::enqueue_group(&server, &series, &cancel)?;
    result?;
    assert_eq!(all.len(), 2);
    assert_eq!(downloads::offline_group(&all, d, &profile).len(), 1);
    let second = downloads::next_transfer(&all, &profile).unwrap();
    // Simulate a saved prefix from a previous run using the fixture's stable ETag.
    let original = std::fs::read(d.dir(&profile).join("original"))?;
    let folder = second.dir(&profile);
    std::fs::write(folder.join("partial"), &original[..128])?;
    std::fs::write(
        folder.join("partial.json"),
        serde_json::to_vec(&serde_json::json!({"validator":r#""fixture-v1""#}))?,
    )?;
    server.transfer(second, &Transfer::default())?;
    assert_eq!(std::fs::read(folder.join("original"))?, original);
    assert!(fixture.calls().iter().any(|c| c.account == "west"
        && c.route == "Items/ep-cut-2/Download"
        && c.byte_range == "bytes=128-"));
    assert_eq!(downloads::offline_group(&all, d, &profile).len(), 2);
    let mut with_duplicate = all.clone();
    with_duplicate.push(d.clone());
    let group = rustyfin_core::jellyfin::episodes::downloaded_episode_group(
        &profile,
        &with_duplicate,
        &d.item,
        None,
    );
    assert_eq!(group.seasons[group.selected].number, Some(1));
    assert_eq!(group.episodes.len(), 2);
    assert_eq!(group.episodes[0].id, "episode-1");
    let mut coordinator = Coordinator::default();
    let now = Instant::now();
    assert!(coordinator.begin_rules(now));
    assert!(!coordinator.begin_rules(now));
    coordinator.rules_changed();
    assert!(coordinator.begin_rules(now));
    assert!(coordinator.begin_sync(now));
    assert!(!coordinator.begin_sync(now));
    assert!(coordinator.begin_sync(now + Duration::from_secs(60)));
    coordinator.started(now);
    coordinator.checkpoint(d, &profile, 100, false, false, now)?;
    assert!(downloads::pending(&all, &profile).is_empty());
    coordinator.checkpoint(
        d,
        &profile,
        200,
        false,
        false,
        now + Duration::from_secs(10),
    )?;
    assert_eq!(downloads::pending(&all, &profile).len(), 1);
    coordinator.checkpoint(d, &profile, 300, true, true, now + Duration::from_secs(11))?;
    assert_eq!(
        d.item_with_progress(&profile)?.user_data.unwrap().played,
        Some(true)
    );
    Ok(())
}

#[test]
fn series_quality_plan_only_queues_the_selected_rendition() -> Result<()> {
    use rustyfin_core::jellyfin::{
        TranscodeCodec,
        offline::{Download, DownloadQuality},
    };
    let fixture = Fixture::start()?;
    let root = tempfile::tempdir()?;
    let server = login(&fixture, root.path(), "west")?;
    let profile = server.profile_path()?;
    let series = server.item("series")?;
    let cancel = AtomicBool::new(false);
    let plan = downloads::SeriesDownloadPlan::prepare(&server, &series, &cancel)?;
    assert_eq!(plan.episode_count(), 2);
    assert!(Download::list(&profile)?.is_empty());
    assert!(
        plan.quality_estimates(TranscodeCodec::H265)
            .iter()
            .any(|(quality, total)| {
                *quality == DownloadQuality::P720 && total.is_some_and(|bytes| bytes > 0)
            })
    );
    let (rows, outcome) = plan.enqueue(
        &server,
        DownloadQuality::P720,
        TranscodeCodec::H265,
        &cancel,
    )?;
    outcome?;
    assert_eq!(rows.len(), 2);
    assert!(
        rows.iter().all(|d| d.quality == DownloadQuality::P720
            && d.transcode_codec() == Some(TranscodeCodec::H265))
    );
    let (repeated, outcome) = plan.enqueue(
        &server,
        DownloadQuality::P720,
        TranscodeCodec::H265,
        &cancel,
    )?;
    outcome?;
    assert_eq!(repeated.len(), rows.len());
    Ok(())
}
