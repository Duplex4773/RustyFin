use super::*;
use crate::jellyfin::offline::Download;
use crate::preferences::Shader;
use serde_json::json;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HWND;

#[test]
#[ignore = "requires an RTX GPU, an active HDR playback HWND, and local SDR/HDR fixtures"]
fn windows_rtx_hdr_playback() -> Result<()> {
    let hwnd = HWND(std::env::var("RUSTYFIN_TEST_HDR_HWND")?.parse::<usize>()? as *mut _);
    let mode = crate::player::display::HdrSettings::read(hwnd)?;
    println!("{}: {}", mode.name, mode.description);
    anyhow::ensure!(
        crate::player::display::PlaybackHdrDisplay::default().active(hwnd),
        "The test window requires active Windows HDR"
    );

    for (fixture, range, hdr, shader) in [
        ("RUSTYFIN_TEST_HDR_MEDIA", "SDR", false, Shader::Off),
        ("RUSTYFIN_TEST_HDR_MEDIA", "SDR", true, Shader::RtxVsr),
        ("RUSTYFIN_TEST_UHD_SDR", "SDR", true, Shader::Off),
        ("RUSTYFIN_TEST_PQ_MEDIA", "HDR10", true, Shader::Off),
    ] {
        let record: Download = serde_json::from_value(json!({
            "item":{"Id":"fixture","Name":"RTX fixture","Type":"Movie"},
            "source":{"Id":"fixture","Container":"mkv","MediaStreams":[{"Type":"Video","Index":0,
            "Codec":if range == "SDR" { "h264" } else { "hevc" },"VideoRangeType":range}]}, "format":range,"queued":0
        }))?;
        let temp = tempfile::tempdir()?;
        let dir = record.dir(temp.path());
        std::fs::create_dir_all(&dir)?;
        std::fs::copy(std::env::var(fixture)?, dir.join("original"))?;
        let (_, original, _) = record.local(temp.path())?;
        let request = PlayRequest::try_from(original)?;
        let settings = MpvSettings {
            rtx_video_hdr: hdr,
            shader: shader.clone(),
            ..Default::default()
        };
        let mut player = Mpv::open(hwnd, &request, &settings, &MpvConfig::default(), None, None)?;
        let expect_hdr = hdr && range == "SDR";
        let vsr = shader == Shader::RtxVsr;
        anyhow::ensure!(player.hdr_display.is_some() == (range == "SDR"));
        let wait = |player: &mut Mpv,
                    display_enabled: bool,
                    want_hdr: bool,
                    want_vsr: bool|
         -> Result<()> {
            let start = Instant::now();
            loop {
                if display_enabled {
                    player.update_hdr_display(hwnd);
                } else {
                    // Exercise the same host signal as moving playback to an SDR output.
                    player.set_rtx_hdr_display(false);
                }
                let status = player.poll(true)?;
                let upscaled = matches!(
                    player.shader_status,
                    ShaderStatus::RtxRunning {
                        driver_accepted: true,
                        ..
                    }
                );
                if status.video_presented
                    && status.position > 0.5
                    && status.rtx_hdr_active == want_hdr
                    && upscaled == want_vsr
                    && start.elapsed() >= Duration::from_millis(1200)
                {
                    let transfer = if range == "SDR" {
                        rustyfin_mpv::Transfer::Sdr
                    } else {
                        rustyfin_mpv::Transfer::Pq
                    };
                    anyhow::ensure!(status.video_format.input == Some(transfer));
                    println!(
                        "Source {range}, option {hdr}, HDR monitor signal {display_enabled}: {:?}, RTX HDR {}, VSR {upscaled}",
                        status.video_format, status.rtx_hdr_active
                    );
                    return Ok(());
                }
                anyhow::ensure!(
                    start.elapsed() < Duration::from_secs(10),
                    "Expected HDR {want_hdr}, VSR {want_vsr}: {:?}, HDR active {}, shader {:?}, adapter {:?}",
                    status.video_format,
                    status.rtx_hdr_active,
                    player.shader_status,
                    player.rtx_support()
                );
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        wait(&mut player, true, expect_hdr, vsr)?;
        if range == "SDR" {
            anyhow::ensure!(player.hdr_switch() == Ok(hdr));
            player.toggle_hdr(hwnd)?;
            wait(&mut player, true, !hdr, vsr)?;
            player.toggle_hdr(hwnd)?;
            wait(&mut player, true, hdr, vsr)?;
        } else {
            anyhow::ensure!(player.hdr_switch().is_err() && player.toggle_hdr(hwnd).is_err());
        }
        if vsr {
            wait(&mut player, false, false, true)?;
            wait(&mut player, true, true, true)?;
            player.set_shader(Shader::Off)?;
            wait(&mut player, true, true, false)?;
        }
    }
    Ok(())
}
