use super::*;
use crate::player::software_video::SoftwareVideo;
use rustyfin_core::jellyfin::OriginalPlayback;
use rustyfin_mpv::{Mpv, OutputOptions};
use std::sync::Arc;

#[derive(Default)]
pub(super) struct ThemeMedia {
    title: Option<(String, String)>,
    task: Option<Task<()>>,
    image: Option<Arc<RenderImage>>,
    backdrop: Option<ThemePlayer>,
    song: Option<ThemePlayer>,
}

struct ThemePlayer {
    // Unbind the surface before destroying its player.
    video: Option<SoftwareVideo>,
    client: Mpv,
}

impl ThemePlayer {
    fn open(request: &OriginalPlayback) -> Result<Self> {
        let exe = std::env::current_exe()?;
        #[cfg(windows)]
        let library = ["libmpv-2.dll", "mpv-2.dll"]
            .iter()
            .map(|name| exe.with_file_name(name))
            .find(|path| path.is_file())
            .context("Missing libmpv")?;
        #[cfg(target_os = "linux")]
        let library = "libmpv.so.2";
        let mut options = vec![("loop-file".into(), "inf".into())];
        if request.audio_only {
            options.extend([("vo".into(), "null".into()), ("volume".into(), "20".into())]);
        } else {
            options.extend([
                ("vo".into(), "libmpv".into()),
                ("hwdec".into(), "auto-copy".into()),
                ("aid".into(), "no".into()),
                ("target-trc".into(), "srgb".into()),
                ("target-prim".into(), "bt.709".into()),
            ]);
        }
        let mut client = unsafe {
            Mpv::initialize_hardware_video(
                libloading::Library::new(library)?,
                request,
                &Default::default(),
                OutputOptions {
                    renderer_options: options,
                    shader_directory: exe.with_file_name("shaders"),
                    audio_device: "auto".into(),
                    buffer_seconds: Some(3),
                    allow_passthrough: false,
                    start_paused: false,
                    subtitle_size: 36,
                    profile7_fel: None,
                },
            )?
        };
        let video = if request.audio_only {
            None
        } else {
            let (handle, library) = client.render_context_inputs();
            let (wake, _updates) = async_channel::bounded(1);
            Some(SoftwareVideo::new(handle, library, wake)?)
        };
        client.load_with_shader_support(false)?;
        Ok(Self { video, client })
    }
}

impl Library {
    pub(super) fn theme_backdrop(&self) -> Option<Arc<RenderImage>> {
        self.theme_media.image.clone()
    }

    pub(super) fn stop_theme_media(&mut self, w: &mut Window, cx: &mut App) {
        if let Some(image) = self.theme_media.image.take() {
            cx.drop_image(image, Some(w));
        }
        self.theme_media = Default::default();
    }

    fn theme_media_title(&self) -> Option<&Item> {
        #[cfg(target_os = "linux")]
        if self.closing {
            return None;
        }
        // The last played item can remain available after the player has closed.
        // A real player or an in-progress foreground operation owns the window.
        if self.player.is_some()
            || self.busy
            || self.adding_connection.is_some()
            || self.gallery.session.is_some()
        {
            return None;
        }
        match &self.state.screen {
            Screen::Detail(item, _)
                if (self.prefs.detail_theme_songs || self.prefs.detail_theme_backdrops)
                    && matches!(item.kind.as_str(), "Movie" | "Series")
                    && !self.is_offline(Some(item)) =>
            {
                Some(item)
            }
            _ => None,
        }
    }

    pub(super) fn sync_theme_media(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = self.theme_media_title() else {
            self.stop_theme_media(w, cx);
            return;
        };
        let songs = self.prefs.detail_theme_songs;
        let backdrops = self.prefs.detail_theme_backdrops;
        let Some(server) = self.detail_server() else {
            return;
        };
        let Some(account) = server.identity() else {
            return;
        };
        let title = (account.key(), item.id.clone());
        if self.theme_media.title.as_ref() == Some(&title) {
            return;
        }
        let item = item.clone();
        self.stop_theme_media(w, cx);
        self.theme_media.title = Some(title.clone());
        let result = cx
            .background_executor()
            .spawn(async move { server.detail_theme_media(&item, songs, backdrops) });
        self.theme_media.task = Some(cx.spawn_in(w, async move |view, cx| {
            let Ok(media) = result.await else { return };
            let started = view.update_in(cx, |s, _, _| {
                if s.theme_media.title.as_ref() != Some(&title) {
                    return false;
                }
                if s.theme_media_title().is_none() {
                    // The response may arrive before the next render invalidates it.
                    s.theme_media.title = None;
                    return false;
                }
                s.theme_media.song = media.song.and_then(|song| ThemePlayer::open(&song).ok());
                s.theme_media.backdrop = media
                    .backdrop
                    .and_then(|video| ThemePlayer::open(&video).ok());
                s.theme_media.song.is_some() || s.theme_media.backdrop.is_some()
            });
            if !matches!(started, Ok(true)) {
                return;
            }
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(40))
                    .await;
                if !matches!(
                    view.update_in(cx, |s, w, cx| s.update_theme_media(w, cx)),
                    Ok(true)
                ) {
                    break;
                }
            }
        }));
    }

    fn update_theme_media(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if let Some(song) = self.theme_media.song.as_mut()
            && !song.client.poll(false).is_ok_and(|status| !status.ended)
        {
            self.theme_media.song = None;
        }
        if let Some(backdrop) = self.theme_media.backdrop.as_mut() {
            let frame = backdrop.client.poll(false).and_then(|status| {
                anyhow::ensure!(!status.ended, "The theme video ended.");
                let video = backdrop
                    .video
                    .as_mut()
                    .context("Missing theme video surface")?;
                if video.render_update() {
                    video.frame(960, 540)
                } else {
                    Ok(None)
                }
            });
            match frame {
                Ok(Some(frame)) => {
                    let image = Arc::new(RenderImage::new(vec![image::Frame::new(frame)]));
                    if let Some(old) = self.theme_media.image.replace(image) {
                        cx.drop_image(old, Some(w));
                    }
                    cx.notify();
                }
                Ok(None) => {}
                Err(_) => {
                    self.theme_media.backdrop = None;
                    if let Some(old) = self.theme_media.image.take() {
                        cx.drop_image(old, Some(w));
                        cx.notify();
                    }
                }
            }
        }
        self.theme_media.song.is_some() || self.theme_media.backdrop.is_some()
    }
}
