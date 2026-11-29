#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod anilist;
#[cfg_attr(target_os = "linux", path = "linux/credentials.rs")]
mod credentials;
mod jellyfin;
mod navigation_icons;
mod player;
mod preferences;
mod seerr;
mod services;
mod ui;
mod window_placement;

use gpui::{prelude::*, *};
use gpui_component::{Root, Theme, ThemeMode};

const VERSION: &str = env!("RUSTYFIN_VERSION");

fn main() -> anyhow::Result<()> {
    if let Some(arg) = std::env::args_os().nth(1) {
        // Explorer launches the player without a console. Diagnostic commands
        // can still write to the terminal that invoked them.
        #[cfg(target_os = "windows")]
        unsafe {
            use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        }
        match arg.to_str() {
            Some("--version" | "-V") => {
                println!("RustyFin {VERSION}");
                return Ok(());
            }
            #[cfg(target_os = "windows")]
            Some("--diagnostics") => {
                return player::diagnostics(std::env::args_os().nth(2), false, false);
            }
            #[cfg(target_os = "windows")]
            Some("--probe-output") => {
                return player::diagnostics(std::env::args_os().nth(2), true, false);
            }
            #[cfg(target_os = "windows")]
            Some("--probe-mel") => {
                return player::diagnostics(std::env::args_os().nth(2), false, true);
            }
            #[cfg(target_os = "windows")]
            Some("--probe-mel-output") => {
                return player::diagnostics(std::env::args_os().nth(2), true, true);
            }
            _ => anyhow::bail!(
                "Usage: rustyfin [--version | --diagnostics [FILE] | --probe-output FILE | --probe-mel FILE | --probe-mel-output FILE]"
            ),
        }
    }
    gpui_platform::application()
        .with_assets(navigation_icons::NavigationIcons)
        .run(|cx| {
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
                    show: false,
                    // The native video HWND supplies the picture under the GPUI overlay.
                    // Browsing pages and the playback startup cover paint their own backgrounds.
                    window_background: WindowBackgroundAppearance::Transparent,
                    display_id: placement.map(|p| p.0),
                    window_bounds: Some(placement.map_or(WindowBounds::Windowed(bounds), |p| p.1)),
                    window_min_size: Some(size(px(650.), px(460.))),
                    titlebar: Some(TitlebarOptions {
                        title: Some("RustyFin".into()),
                        appears_transparent: true,
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                |window, cx| {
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
