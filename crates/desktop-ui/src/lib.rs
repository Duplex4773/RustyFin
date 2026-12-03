#[cfg_attr(windows, path = "platform/windows/credentials.rs")]
#[cfg_attr(target_os = "linux", path = "platform/linux/credentials.rs")]
mod credentials;
mod hardware_codecs;
mod jellyfin;
mod navigation_icons;
mod player;
mod preferences;
use rustyfin_core::services::{anilist, seerr};
mod services;
mod ui;
#[cfg(all(windows, target_arch = "x86_64"))]
#[path = "platform/windows/updater.rs"]
mod updater;
mod window_placement;

use gpui::{prelude::*, *};
use gpui_component::{Root, Theme, ThemeMode};

#[cfg(windows)]
pub use player::diagnostics;

#[cfg(windows)]
const DESKTOP_OS: OperatingSystem = OperatingSystem::Windows;
#[cfg(target_os = "linux")]
const DESKTOP_OS: OperatingSystem = OperatingSystem::Linux;

static VERSION: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();

fn app_version() -> &'static str {
    VERSION.get().copied().unwrap_or(env!("CARGO_PKG_VERSION"))
}

/// Open the shared desktop application on the platform's main thread.
/// The host supplies its release version for Settings and Jellyfin identification.
///
/// ```no_run
/// fn main() -> anyhow::Result<()> {
///     rustyfin_desktop_ui::run(env!("CARGO_PKG_VERSION"))
/// }
/// ```
pub fn run(version: &'static str) -> anyhow::Result<()> {
    VERSION
        .set(version)
        .map_err(|_| anyhow::anyhow!("RustyFin desktop is already initialized"))?;
    gpui_platform::application()
        .with_assets(navigation_icons::NavigationIcons)
        .run(|cx| {
            ui::theme::register_fonts(cx).expect("loading the bundled desktop fonts");
            gpui_component::init(cx);
            ui::bind_player_keys(cx);
            Theme::change(ThemeMode::Dark, None, cx);
            ui::theme::apply(cx);
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            let bounds = Bounds::centered(None, size(px(1080.), px(720.)), cx);
            let placement = window_placement::Placement::restore(cx);
            cx.open_window(
                WindowOptions {
                    show: cfg!(target_os = "linux"),
                    // The native video HWND supplies the picture under the GPUI overlay.
                    // Browsing pages and the playback startup cover paint their own backgrounds.
                    window_background: WindowBackgroundAppearance::Transparent,
                    display_id: placement.map(|p| p.0),
                    window_bounds: Some(placement.map_or(WindowBounds::Windowed(bounds), |p| p.1)),
                    window_min_size: Some(size(px(650.), px(460.))),
                    #[cfg(target_os = "linux")]
                    window_decorations: Some(WindowDecorations::Client),
                    titlebar: Some(TitlebarOptions {
                        title: Some("RustyFin".into()),
                        appears_transparent: true,
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                |window, cx| {
                    #[cfg(target_os = "linux")]
                    window.set_app_id("io.github.Duplex4773.RustyFin");
                    let library = cx.new(|cx| ui::Library::new(window, cx));
                    cx.new(|cx| Root::new(library, window, cx))
                },
            )
            .expect("opening the RustyFin window")
            .update(cx, |_, window, _| window.activate_window())
            .expect("showing the RustyFin window");
            cx.activate(true);
        });
    Ok(())
}
