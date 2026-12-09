use super::*;
use crate::player::{Metric, ShaderStatus, Status};
use rustyfin_core::{
    buffering::{fraction, range_to_duration},
    timeline::{ChapterNavigation, chapter_navigation},
};

// A live decoder usually supplies another frame before the next 200 ms status poll.
const VIDEO_FRAME_GRACE: Duration = Duration::from_millis(200);

#[derive(Default)]
pub(in crate::ui) struct PollRedraw {
    last: Option<Overlay>,
    timeline: Option<Timeline>,
    waiting_for_frame_after: Option<Instant>,
}

#[derive(PartialEq)]
struct Overlay {
    ready: bool,
    presented: bool,
    format: Option<rustyfin_mpv::VideoFormat>,
    paused: bool,
    buffering_notice: bool,
    volume: Option<f64>,
    silent: bool,
    caption: String,
    notice: Option<&'static str>,
    skip: Option<u64>,
    credits: Option<Option<CreditsCountdown>>,
    preview: Option<EpisodeDirection>,
    mini_clock: Option<(u64, u64)>,
    lyric: Option<usize>,
    menu_notice: Option<String>,
    sleep_left: Option<u64>,
    audio_output: Option<String>,
    chapter: Option<ChapterNavigation>,
    shader: Option<ShaderStatus>,
    performance: Option<Performance>,
}

#[derive(PartialEq)]
struct Performance {
    values: Vec<Option<String>>,
    ui_fps_tenths: Option<u64>,
    shader_passes: Vec<rustyfin_mpv::ShaderPass>,
}

impl Performance {
    fn visible(p: &Player) -> Self {
        use Metric::*;
        let values = [
            VideoCodec,
            Width,
            Height,
            SourceFps,
            Decoder,
            AspectName,
            Aspect,
            AudioCodec,
            SampleRate,
            Channels,
            AudioBitrate,
            PixelFormat,
            HardwareFormat,
            Matrix,
            Primaries,
            Transfer,
            DitherDepth,
            FilterFps,
            DisplayFps,
            AvSync,
            DroppedFrames,
            BufferDuration,
            CacheUsed,
            CacheReadAhead,
            CacheLimit,
            BackCacheLimit,
            CacheSpeed,
        ];
        Self {
            values: values
                .into_iter()
                .map(|key| p.metric(key).map(str::to_owned))
                .collect(),
            ui_fps_tenths: p.performance.ui_fps.map(|fps| (fps * 10.).round() as u64),
            shader_passes: p.shader_passes().to_vec(),
        }
    }
}

#[derive(PartialEq)]
struct Timeline {
    elapsed: u64,
    remaining: u64,
    thumb: u32,
    buffered: Vec<(u32, u32)>,
}

impl Timeline {
    fn visible(status: &Status, width: f32) -> Self {
        let pixel = |seconds| (width * fraction(seconds, status.duration)).round() as u32;
        let thumb = pixel(status.position);
        let buffered = if status.buffered_ranges.is_empty() {
            let end = pixel(status.buffered_end);
            (end > thumb).then_some((thumb, end)).into_iter().collect()
        } else {
            status
                .buffered_ranges
                .iter()
                .filter_map(|&(a, b)| range_to_duration(a, b, status.duration))
                .map(|(a, b)| (pixel(a), pixel(b)))
                .filter(|(a, b)| a < b)
                .collect()
        };
        Self {
            elapsed: status.position as u64,
            remaining: (status.duration - status.position).max(0.) as u64,
            thumb,
            buffered,
        }
    }
}

impl PollRedraw {
    pub(in crate::ui) fn update(&mut self, s: &Library, p: &Player, w: &Window) -> bool {
        let now = Instant::now();
        let mini = s.controls.mini;
        let dock = !mini && p.dock_visible();
        let status = &p.status;
        let menu = (!mini && p.panel_open).then_some(s.controls.menu);
        let credits = s.credits_prompt().map(|_| s.credits_countdown(p));
        let perf = !mini && p.performance.enabled;
        let overlay = Overlay {
            ready: status.ready,
            presented: status.video_presented,
            format: dock.then_some(status.video_format),
            paused: status.paused,
            buffering_notice: !mini && buffering_notice_visible(status),
            volume: dock.then_some(p.pcm_volume).flatten(),
            silent: dock && p.silent_audio_output(),
            caption: if !mini && p.caption_height > 0. {
                s.active_caption(p)
            } else {
                String::new()
            },
            notice: (!mini).then(|| s.active_profile_notice(now)).flatten(),
            skip: if !mini && credits.is_none() && s.seek_preview_fraction(p, w).is_none() {
                s.active_skip_segment(p, dock)
                    .map(|(segment, _)| segment.start_ticks)
            } else {
                None
            },
            credits,
            preview: if dock && menu.is_none() {
                s.active_episode_preview().map(|(direction, _)| direction)
            } else {
                None
            },
            mini_clock: mini.then_some((status.position as u64, status.duration as u64)),
            lyric: if mini { None } else { s.controls.lyric_line },
            menu_notice: menu.map(|page| s.player_menu_notice(page).to_owned()),
            sleep_left: if menu == Some(PlayerMenu::Settings) {
                s.controls
                    .sleep
                    .map(|end| end.saturating_duration_since(now).as_secs())
            } else {
                None
            },
            audio_output: (menu == Some(PlayerMenu::Audio))
                .then(|| p.audio_output())
                .flatten(),
            chapter: (menu == Some(PlayerMenu::Chapters)).then(|| {
                let chapters = s
                    .playing
                    .as_ref()
                    .and_then(|item| item.chapters.as_deref())
                    .unwrap_or_default();
                chapter_navigation(chapters, status.position)
            }),
            shader: (menu == Some(PlayerMenu::Shaders) || perf)
                .then(|| p.shader_status())
                .flatten(),
            performance: perf.then(|| Performance::visible(p)),
        };
        let urgent = self.last.as_ref() != Some(&overlay) || (!mini && p.dock_transition_due(now));
        self.last = Some(overlay);
        let timeline = (dock && p.seekable && status.duration > 0.).then(|| {
            let width = s.controls.seek_rail.bounds().map_or_else(
                || (rail(f32::from(w.viewport_size().width)).1 - SEEK_THUMB).max(0.),
                |bounds| f32::from(bounds.size.width),
            );
            Timeline::visible(status, width * w.scale_factor())
        });
        let timeline_changed = self.timeline != timeline;
        self.timeline = timeline;
        self.schedule(
            now,
            p.last_video_frame,
            status.ready && !status.paused && !p.audio_only,
            urgent,
            timeline_changed,
        )
    }

    fn schedule(
        &mut self,
        now: Instant,
        last_video_frame: Option<Instant>,
        playing_video: bool,
        urgent: bool,
        timeline_changed: bool,
    ) -> bool {
        if self.waiting_for_frame_after.is_some()
            && self.waiting_for_frame_after != last_video_frame
        {
            self.waiting_for_frame_after = None;
        }
        let can_wait = playing_video
            && last_video_frame
                .is_some_and(|at| now.saturating_duration_since(at) < VIDEO_FRAME_GRACE);
        if urgent || (!can_wait && (timeline_changed || self.waiting_for_frame_after.is_some())) {
            self.waiting_for_frame_after = None;
            return true;
        }
        if timeline_changed {
            self.waiting_for_frame_after = last_video_frame;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::{PollRedraw, Status, Timeline, VIDEO_FRAME_GRACE};
    use std::time::{Duration, Instant};

    #[test]
    fn timeline_ignores_subpixel_motion_but_tracks_visible_time_and_buffer() {
        let mut status = Status {
            position: 20.1,
            duration: 3600.,
            buffered_end: 100.,
            ..Default::default()
        };
        let before = Timeline::visible(&status, 1000.);
        status.position = 20.2;
        assert!(Timeline::visible(&status, 1000.) == before);
        status.position = 21.1;
        assert!(Timeline::visible(&status, 1000.) != before);
        status.position = 20.2;
        status.buffered_end = 110.;
        assert!(Timeline::visible(&status, 1000.) != before);
    }

    #[test]
    fn timeline_coalesces_with_video_and_redraws_when_the_decoder_goes_quiet() {
        let mut redraw = PollRedraw::default();
        let frame = Instant::now();
        assert!(!redraw.schedule(frame, Some(frame), true, false, true));
        let next = frame + Duration::from_millis(40);
        assert!(!redraw.schedule(next, Some(next), true, false, false));
        let idle = next + VIDEO_FRAME_GRACE;
        assert!(!redraw.schedule(idle, Some(next), true, false, false));

        assert!(!redraw.schedule(next, Some(next), true, false, true));
        assert!(redraw.schedule(idle, Some(next), true, false, false));
        assert!(!redraw.schedule(idle, Some(next), true, false, false));
        assert!(redraw.schedule(next, Some(next), true, true, false));
        assert!(redraw.schedule(next, Some(next), false, false, true));
    }
}
