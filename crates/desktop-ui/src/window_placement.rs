use crate::preferences;
use gpui::*;
use serde::{Deserialize, Serialize};

#[cfg(target_os = "linux")]
#[path = "platform/linux/window.rs"]
pub(crate) mod linux;

#[derive(Serialize, Deserialize, Default)]
pub struct Placement {
    display: String,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    maximized: bool,
}

impl Placement {
    pub fn capture(w: &Window, cx: &App) -> Option<Self> {
        if w.is_fullscreen() {
            return None;
        }
        let display = w.display(cx)?;
        let state = w.window_bounds();
        let b = state.get_bounds();
        let origin = b.origin - display.visible_bounds().origin;
        (b.size.width >= px(200.) && b.size.height >= px(160.)).then(|| Self {
            display: display
                .uuid()
                .ok()
                .map(|v| v.to_string())
                .unwrap_or_default(),
            x: origin.x.as_f32(),
            y: origin.y.as_f32(),
            width: b.size.width.as_f32(),
            height: b.size.height.as_f32(),
            maximized: matches!(state, WindowBounds::Maximized(_)),
        })
    }
    pub fn save(&self) -> anyhow::Result<()> {
        preferences::save(&preferences::directory()?.join("window.json"), self)
    }
    pub fn restore(cx: &App) -> Option<(DisplayId, WindowBounds)> {
        let v: Self =
            preferences::load(&preferences::directory().ok()?.join("window.json")).ok()?;
        let display = cx
            .displays()
            .into_iter()
            .find(|d| d.uuid().ok().is_some_and(|u| u.to_string() == v.display))?;
        let work = display.visible_bounds();
        let width = v.width.max(650.).min(work.size.width.as_f32());
        let height = v.height.max(460.).min(work.size.height.as_f32());
        let origin = work.origin
            + point(
                px(v.x.clamp(0., (work.size.width.as_f32() - width).max(0.))),
                px(v.y.clamp(0., (work.size.height.as_f32() - height).max(0.))),
            );
        let b = Bounds::new(origin, size(px(width), px(height)));
        Some((
            display.id(),
            if v.maximized {
                WindowBounds::Maximized(b)
            } else {
                WindowBounds::Windowed(b)
            },
        ))
    }
}

#[cfg(target_os = "windows")]
pub fn fullscreen(w: &mut Window, cx: &App, preferred: Option<&str>) {
    use windows::{
        Win32::{
            Foundation::HANDLE,
            UI::WindowsAndMessaging::{RemovePropW, SetPropW},
        },
        core::w,
    };
    if let Ok(hwnd) = crate::player::parent(w) {
        unsafe {
            let key = w!("RustyFin.FullscreenMonitor");
            let _ = RemovePropW(hwnd, key);
            if !w.is_fullscreen()
                && let Some(d) = preferred.and_then(|id| {
                    cx.displays()
                        .into_iter()
                        .find(|d| d.uuid().ok().is_some_and(|v| v.to_string() == id))
                })
            {
                let _ = SetPropW(hwnd, key, Some(HANDLE(u64::from(d.id()) as _)));
            }
        }
    }
    w.toggle_fullscreen();
}

#[cfg(target_os = "linux")]
pub fn fullscreen(window: &mut Window, _: &App, _: Option<&str>) {
    linux::toggle_fullscreen(window);
}
