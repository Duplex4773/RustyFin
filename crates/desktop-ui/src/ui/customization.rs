use super::*;
use std::{collections::HashSet, path::PathBuf};

pub(super) const SHORTCUTS: &[(&str, &str, &str)] = &[
    ("pause", "Play or pause", "space"),
    ("back", "Seek back 10 seconds", "left"),
    ("forward", "Seek forward 10 seconds", "right"),
    ("mute", "Mute or unmute", "m"),
    ("louder", "Volume up", "up"),
    ("quieter", "Volume down", "down"),
    ("fullscreen", "Toggle fullscreen", "f"),
    ("zoom-in", "Zoom in", "]"),
    ("zoom-out", "Zoom out", "["),
    ("options", "Playback options", "o"),
    ("episodes", "Browse episodes", "e"),
    ("preview", "Preview seek position", "t"),
];

enum SettingsFileResult {
    Exported,
    Imported(DesktopSettings),
}

trait ValidateShortcuts {
    fn validate(&self) -> Result<()>;
}
impl ValidateShortcuts for DesktopSettings {
    fn validate(&self) -> Result<()> {
        anyhow::ensure!(
            (16..=72).contains(&self.playback.subtitle_size),
            "Subtitle size must be between 16 and 72."
        );
        let mut used = HashSet::new();
        for &(id, _, default) in SHORTCUTS {
            let key = self.binding(id, default);
            anyhow::ensure!(
                gpui::Keystroke::parse_with_os(&key, crate::DESKTOP_OS).is_ok()
                    && !matches!(
                        key.as_str(),
                        "escape" | "backspace" | "tab" | "enter" | "f11"
                    )
                    && used.insert(key),
                "The settings contain an invalid, reserved or duplicate keyboard shortcut."
            );
        }
        Ok(())
    }
}

impl Library {
    pub(super) fn capture_shortcut(&mut self, key: &Keystroke, cx: &mut Context<Self>) -> bool {
        let Some(action) = self.rebind else {
            return false;
        };
        if key.key == "escape" {
            self.rebind = None;
        } else {
            let mut prefs = self.prefs.clone();
            prefs.rotate = self.rotate;
            prefs
                .shortcuts
                .insert(action.to_owned(), key.unparse(crate::DESKTOP_OS));
            match prefs.validate().and_then(|_| self.commit_settings(prefs)) {
                Ok(()) => {
                    self.rebind = None;
                    self.message.clear();
                }
                Err(e) => self.message = e.to_string(),
            }
        }
        cx.stop_propagation();
        cx.notify();
        true
    }

    pub(super) fn read_display(&mut self, w: &Window, cx: &mut Context<Self>) {
        self.hdr = crate::player::hdr_settings(w);
        self.busy = false;
        cx.notify();
    }
    pub(super) fn change_hdr(&mut self, w: &Window, cx: &mut Context<Self>) {
        let Some(settings) = &self.hdr else { return };
        let result = settings.set(!settings.enabled);
        if let Err(e) = result {
            self.message = e.to_string();
        } else {
            self.message.clear();
            self.read_display(w, cx);
        }
        cx.notify();
    }
    pub(super) fn settings_file(&mut self, export: bool, w: &mut Window, cx: &mut Context<Self>) {
        use gpui_component::{WindowExt as _, notification::Notification};

        let profile = self
            .server
            .as_ref()
            .and_then(Server::identity)
            .map(|a| a.key());
        let settings = self.prefs.clone();
        let save = export.then(|| {
            let start = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"));
            cx.prompt_for_new_path(
                &start.map_or_else(|| PathBuf::from("."), PathBuf::from),
                Some("rustyfin-settings.json"),
            )
        });
        let open = (!export).then(|| {
            cx.prompt_for_paths(PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some("Import RustyFin settings".into()),
            })
        });
        cx.spawn_in(w, async move |view, cx| {
            let result: Result<Option<SettingsFileResult>> = async {
                if let Some(save) = save {
                    let Some(path) = save.await?? else {
                        return Ok(None);
                    };
                    cx.background_executor()
                        .spawn(async move { settings.export(&path) })
                        .await?;
                    return Ok(Some(SettingsFileResult::Exported));
                }
                let Some(path) = open.unwrap().await??.and_then(|v| v.into_iter().next()) else {
                    return Ok(None);
                };
                let settings = cx
                    .background_executor()
                    .spawn(async move { DesktopSettings::import(&path) })
                    .await?;
                settings.validate()?;
                Ok(Some(SettingsFileResult::Imported(settings)))
            }
            .await;
            let _ = view.update_in(cx, |s, w, cx| {
                if s.server
                    .as_ref()
                    .and_then(Server::identity)
                    .map(|a| a.key())
                    != profile
                {
                    return;
                }
                match result {
                    Ok(Some(SettingsFileResult::Exported)) => {
                        s.message.clear();
                        w.push_notification(Notification::success("Settings exported."), cx);
                    }
                    Ok(Some(SettingsFileResult::Imported(mut settings))) => {
                        settings.restore_device_settings(&s.prefs);
                        match s.commit_settings(settings) {
                            Ok(()) => {
                                s.reset_home_cache();
                                s.dwell.reset();
                                s.message.clear();
                                w.push_notification(
                                    Notification::success("Settings imported."),
                                    cx,
                                );
                            }
                            Err(error) => {
                                s.message = format!("Could not apply settings. {error:#}")
                            }
                        }
                    }
                    Ok(None) => return,
                    Err(error) => s.message = format!("Settings file error. {error:#}"),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::{DesktopSettings, ValidateShortcuts};
    #[test]
    fn older_settings_fill_defaults_and_ambiguous_shortcuts_are_rejected() {
        use crate::preferences::ScalingQuality;
        let mut settings: DesktopSettings =
            serde_json::from_str(r#"{"rotate":false,"mpv":{"normalize":true}}"#).unwrap();
        assert_eq!(settings.video.mpv.scaling, ScalingQuality::Standard);
        assert!(settings.video.mpv.normalize);
        assert!(!settings.rotate && settings.playback.autoplay && settings.playback.passthrough);
        assert!(settings.video.mel_to_81 && settings.video.windows_dolby);
        assert_eq!(settings.poster_size, crate::preferences::PosterSize::Medium);
        settings.poster_size = crate::preferences::PosterSize::Large;
        settings.video.mel_to_81 = false;
        settings.video.mpv.scaling = ScalingQuality::UltraHigh;
        settings.video.windows_dolby = false;
        let saved: DesktopSettings =
            serde_json::from_value(serde_json::to_value(&settings).unwrap()).unwrap();
        assert!(!saved.video.mel_to_81 && !saved.video.windows_dolby);
        assert_eq!(saved.video.mpv.scaling, ScalingQuality::UltraHigh);
        assert_eq!(saved.poster_size, crate::preferences::PosterSize::Large);
        assert!(settings.validate().is_ok());
        settings.shortcuts.insert("pause".into(), "left".into());
        assert!(settings.validate().is_err());
        settings.shortcuts.insert("pause".into(), "ctrl-p".into());
        assert!(settings.validate().is_ok());
    }
}
