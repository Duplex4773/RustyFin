#![cfg_attr(windows, windows_subsystem = "windows")]

const VERSION: &str = env!("RUSTYFIN_VERSION");

fn main() -> anyhow::Result<()> {
    if let Some(arg) = std::env::args_os().nth(1) {
        // Explorer launches the player without a console. Diagnostic commands
        // can still write to the terminal that invoked them.
        #[cfg(windows)]
        unsafe {
            use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        }
        match arg.to_str() {
            Some("--version" | "-V") => {
                println!("RustyFin {VERSION}");
                return Ok(());
            }
            #[cfg(windows)]
            Some("--diagnostics") => {
                return rustyfin_desktop_ui::diagnostics(std::env::args_os().nth(2), false, false);
            }
            #[cfg(windows)]
            Some("--probe-output") => {
                return rustyfin_desktop_ui::diagnostics(std::env::args_os().nth(2), true, false);
            }
            #[cfg(windows)]
            Some("--probe-mel") => {
                return rustyfin_desktop_ui::diagnostics(std::env::args_os().nth(2), false, true);
            }
            #[cfg(windows)]
            Some("--probe-mel-output") => {
                return rustyfin_desktop_ui::diagnostics(std::env::args_os().nth(2), true, true);
            }
            _ => anyhow::bail!(
                "Usage: rustyfin [--version | --diagnostics [FILE] | --probe-output FILE | --probe-mel FILE | --probe-mel-output FILE]"
            ),
        }
    }
    rustyfin_desktop_ui::run(VERSION)
}
