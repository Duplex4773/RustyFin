use super::*;
use crate::jellyfin::{Route, offline::Download};
use crate::player::{PlaybackOutput, display, prepare_route};
use serde_json::json;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HWND;

#[test]
#[ignore = "requires an HDR10-only playback window and local Dolby Vision fixtures"]
fn windows_dolby_on_hdr10_display() -> Result<()> {
    let hwnd = HWND(std::env::var("RUSTYFIN_TEST_HDR_HWND")?.parse::<usize>()? as *mut _);
    let mode = display::HdrSettings::read(hwnd)?;
    println!("{}: {}", mode.name, mode.description);
    anyhow::ensure!(
        display::check(hwnd)
            .unwrap_err()
            .is::<display::Hdr10Output>()
    );
    let output = display::playback_output(hwnd).context("playback display")?;
    anyhow::ensure!(matches!(output, PlaybackOutput::Hdr10));
    for (fixture, profile, id, range, expected) in [
        (
            "RUSTYFIN_TEST_P81",
            8,
            1,
            "DOVIWithHDR10",
            Route::DolbyHdr10Base,
        ),
        ("RUSTYFIN_TEST_P7", 7, 6, "DOVIWithEL", Route::FelHdr10),
        ("RUSTYFIN_TEST_P5", 5, 0, "DOVI", Route::MpvDolby),
        ("RUSTYFIN_TEST_P84", 8, 4, "DOVIWithHLG", Route::MpvDolby),
    ] {
        let record: Download = serde_json::from_value(json!({
            "item":{"Id":"fixture","Name":"DV fixture","Type":"Movie"},
            "source":{"Id":"fixture","Container":"mp4","MediaStreams":[{"Type":"Video","Index":0,
            "Codec":"hevc","VideoRangeType":range,"DvProfile":profile,"DvBlSignalCompatibilityId":id}]},
            "format":"Original","queued":0
        }))?;
        let temp = tempfile::tempdir()?;
        let dir = record.dir(temp.path());
        std::fs::create_dir_all(&dir)?;
        std::fs::copy(std::env::var(fixture)?, dir.join("original"))?;
        let (_, original, _) = record.local(temp.path())?;
        let mut request = PlayRequest::try_from(original)?;
        let prefs = crate::preferences::DesktopSettings::default();
        let mut preferred = request.clone();
        prepare_route(&mut preferred, PlaybackOutput::Default, &prefs);
        prepare_route(&mut request, output, &prefs);
        assert_eq!(request.route, expected);
        let mut player = Mpv::open(
            hwnd,
            &request,
            &prefs.video.mpv,
            &MpvConfig::default(),
            None,
            None,
        )?;
        let start = Instant::now();
        loop {
            let status = player.poll(true)?;
            if status.video_presented && status.position > 0.25 {
                println!(
                    "{fixture}: {:?}, presented at {:.2}s, {:?}",
                    request.route, status.position, status.video_format
                );
                anyhow::ensure!(
                    status.video_format.target == Some(rustyfin_mpv::Transfer::Pq),
                    "Expected PQ output"
                );
                break;
            }
            anyhow::ensure!(
                start.elapsed() < Duration::from_secs(15),
                "No video presented"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        PlaybackOutput::Default.apply(&mut request);
        assert_eq!(request.route, preferred.route);
    }
    Ok(())
}
