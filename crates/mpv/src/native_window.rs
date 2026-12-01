use super::*;

#[derive(Debug)]
pub struct NativeWindowClosed;

impl std::fmt::Display for NativeWindowClosed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("The mpv playback window closed.")
    }
}

impl std::error::Error for NativeWindowClosed {}

#[derive(Default)]
pub(super) struct NativeWindow {
    gpu: Option<String>,
}

impl NativeWindow {
    pub(super) fn on_log(&mut self, prefix: &[u8], message: &str) {
        if prefix != b"vo/gpu-next/opengl" {
            return;
        }
        if let Some(gpu) = message
            .trim_end()
            .strip_prefix("GL_RENDERER='")
            .and_then(|name| name.strip_suffix('\''))
            .filter(|name| {
                !name.is_empty()
                    && name.len() <= 160
                    && name
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b" ()[].,-_+&".contains(&b))
            })
        {
            self.gpu = Some(gpu.to_owned());
        }
    }
}

impl Mpv {
    /// Attach normal playback controls and cached properties to an mpv-owned window.
    /// Call after configuring a native video output and before loading the stream.
    pub fn enable_native_window(&mut self, paused: bool) -> Result<()> {
        ensure!(
            self.observed.is_none(),
            "mpv already has a playback observer."
        );
        for (key, command) in [
            ("SPACE", "cycle pause"),
            ("LEFT", "seek -10 relative exact"),
            ("RIGHT", "seek 10 relative exact"),
            ("f", "cycle fullscreen"),
            ("F11", "cycle fullscreen"),
            ("ESC", "set fullscreen no"),
            ("MBTN_LEFT_DBL", "cycle fullscreen"),
            ("a", "cycle audio"),
            ("v", "cycle sub"),
            ("m", "cycle mute"),
            ("9", "add volume -2"),
            ("0", "add volume 2"),
            ("BS", "stop"),
            ("q", "stop"),
            ("CLOSE_WIN", "stop"),
        ] {
            self.run(&["keybind", key, command])
                .context("Setting native mpv playback controls")?;
        }
        self.observed = Some(ObservedPlayback::register(
            self.handle.as_ptr(),
            &self._library,
            paused,
        )?);
        self.native_window = Some(NativeWindow::default());
        Ok(())
    }

    pub fn native_window_gpu(&self) -> Option<&str> {
        self.native_window.as_ref()?.gpu.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_output_only_retains_a_safe_renderer_name() {
        let mut window = NativeWindow::default();
        window.on_log(b"stream", "GL_RENDERER='https://example.com'");
        window.on_log(b"vo/gpu-next/opengl", "GL_RENDERER='https://example.com'");
        assert!(window.gpu.is_none());
        window.on_log(
            b"vo/gpu-next/opengl",
            "GL_RENDERER='Mesa Intel(R) HD Graphics 630 (KBL GT2)'\n",
        );
        assert_eq!(
            window.gpu.as_deref(),
            Some("Mesa Intel(R) HD Graphics 630 (KBL GT2)")
        );
    }
}
