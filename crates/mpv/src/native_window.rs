use super::*;

#[derive(Debug)]
pub struct NativeWindowClosed;

impl std::fmt::Display for NativeWindowClosed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("The mpv playback window closed.")
    }
}

impl std::error::Error for NativeWindowClosed {}

impl Mpv {
    /// Prepare native keyboard controls and property updates before opening a stream.
    pub fn enable_native_window(&mut self, paused: bool) -> Result<()> {
        ensure!(
            self.observed.is_none(),
            "mpv playback is already being observed."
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
        self.native_window = true;
        Ok(())
    }
}
