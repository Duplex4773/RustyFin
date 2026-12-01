use super::{Renderer, surfaces, window_id};
use crate::{BridgeError, Client, TitleKey, action, destinations::load_preferences, failure};
use anyhow::Result;
use jni::objects::GlobalRef;
use libloading::Library;
use rustyfin_core::{
    jellyfin::{DetailThemeMedia, OriginalPlayback},
    preferences::MpvSettings,
};
use rustyfin_mpv::{Mpv, OutputOptions};
use std::sync::{Arc, Mutex};

struct Backdrop {
    token: u64,
    renderer: Renderer,
    _surface: GlobalRef,
}

struct Ambient {
    media: DetailThemeMedia,
    song: Option<Renderer>,
    backdrop: Option<Backdrop>,
    video_active: bool,
    song_active: bool,
}

#[derive(uniffi::Object)]
pub struct ThemePlayback(Mutex<Ambient>);

fn open_theme(
    request: &OriginalPlayback,
    surface: Option<&GlobalRef>,
    hardware: bool,
) -> Result<Renderer> {
    let mut options = vec![
        ("msg-level".into(), "all=no".into()),
        ("load-scripts".into(), "no".into()),
        ("ytdl".into(), "no".into()),
        ("loop-file".into(), "inf".into()),
    ];
    if let Some(surface) = surface {
        options.extend([
            ("vo".into(), "gpu".into()),
            ("gpu-context".into(), "android".into()),
            ("gpu-api".into(), "opengl".into()),
            ("wid".into(), window_id(surface)),
            ("ao".into(), "null".into()),
            ("mute".into(), "yes".into()),
            (
                "hwdec".into(),
                if hardware {
                    "mediacodec,mediacodec-copy"
                } else {
                    "no"
                }
                .into(),
            ),
        ]);
    } else {
        options.extend([("vo".into(), "null".into()), ("vid".into(), "no".into())]);
    }
    // Android owns the Surface and player thread. Ambient requests deliberately have no reporter.
    let mut player = unsafe {
        Mpv::initialize(
            Library::new("libmpv.so")?,
            request,
            &MpvSettings::default(),
            OutputOptions {
                renderer_options: options,
                shader_directory: Default::default(),
                audio_device: "auto".into(),
                buffer_seconds: Some(3),
                allow_passthrough: false,
                start_paused: true,
                subtitle_size: 32,
                profile7_fel: None,
            },
        )?
    };
    player.load_with_shader_support(false)?;
    Ok(Renderer(player))
}

fn tick(renderer: &mut Renderer, changed: bool, active: bool) -> Result<()> {
    if changed {
        renderer.0.set_paused(!active)?;
    }
    renderer.0.poll(false)?;
    Ok(())
}

#[uniffi::export]
impl Client {
    pub fn prepare_detail_theme(
        &self,
        key: TitleKey,
    ) -> Result<Option<Arc<ThemePlayback>>, BridgeError> {
        let owner = self.owner(Some(&key.origin))?;
        action(
            (|| {
                let prefs = load_preferences(&owner.profile_path()?)?;
                if !prefs.detail_theme_songs && !prefs.detail_theme_backdrops {
                    return Ok(None);
                }
                let item = owner.item(&key.id)?;
                let media = owner.detail_theme_media(
                    &item,
                    prefs.detail_theme_songs,
                    prefs.detail_theme_backdrops,
                )?;
                Ok((media.song.is_some() || media.backdrop.is_some()).then(|| {
                    Arc::new(ThemePlayback(Mutex::new(Ambient {
                        media,
                        song: None,
                        backdrop: None,
                        video_active: false,
                        song_active: false,
                    })))
                }))
            })(),
            "Could not load media for this Details page.",
        )
    }
}

#[uniffi::export]
impl ThemePlayback {
    pub fn has_song(&self) -> bool {
        let theme = self.0.lock().unwrap();
        theme.song.is_some() || theme.media.song.is_some()
    }

    pub fn has_backdrop(&self) -> bool {
        self.0.lock().unwrap().media.backdrop.is_some()
    }

    pub fn attach_backdrop(
        &self,
        token: u64,
        width: u32,
        height: u32,
        hardware: bool,
    ) -> Result<(), BridgeError> {
        let mut theme = self.0.lock().unwrap();
        let size = format!("{width}x{height}");
        if let Some(backdrop) = theme
            .backdrop
            .as_ref()
            .filter(|backdrop| backdrop.token == token)
        {
            return action(
                backdrop.renderer.property(c"android-surface-size", &size),
                "Could not resize the theme backdrop.",
            );
        }
        theme.backdrop = None;
        let Some(request) = &theme.media.backdrop else {
            return Ok(());
        };
        let surface = surfaces()
            .lock()
            .unwrap()
            .get(&token)
            .cloned()
            .ok_or_else(|| failure("The Details video surface was released."))?;
        let renderer = action(
            (|| {
                let renderer = open_theme(request, Some(&surface), hardware)?;
                renderer.property(c"android-surface-size", &size)?;
                renderer.0.set_paused(!theme.video_active)?;
                Ok(renderer)
            })(),
            "Could not display the theme backdrop.",
        )?;
        theme.backdrop = Some(Backdrop {
            token,
            renderer,
            _surface: surface,
        });
        Ok(())
    }

    pub fn detach_backdrop(&self, token: u64) {
        let mut theme = self.0.lock().unwrap();
        if theme
            .backdrop
            .as_ref()
            .is_some_and(|backdrop| backdrop.token == token)
        {
            theme.backdrop = None;
        }
    }

    pub fn poll(&self, video_active: bool, song_active: bool) {
        let mut theme = self.0.lock().unwrap();
        if song_active
            && theme.song.is_none()
            && let Some(request) = theme.media.song.take()
        {
            theme.song = open_theme(&request, None, false).ok();
        }
        let changed = video_active != theme.video_active;
        if theme
            .backdrop
            .as_mut()
            .is_some_and(|backdrop| tick(&mut backdrop.renderer, changed, video_active).is_err())
        {
            theme.backdrop = None;
            theme.media.backdrop = None;
        }
        let changed = song_active != theme.song_active;
        if theme
            .song
            .as_mut()
            .is_some_and(|song| tick(song, changed, song_active).is_err())
        {
            theme.song = None;
        }
        theme.video_active = video_active;
        theme.song_active = song_active;
    }

    pub fn stop(&self) {
        let mut theme = self.0.lock().unwrap();
        theme.song = None;
        theme.backdrop = None;
        theme.media = DetailThemeMedia::default();
    }
}
