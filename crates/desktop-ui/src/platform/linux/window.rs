use gpui::{AnyWindowHandle, Pixels, Size, Window};
use std::{cell::RefCell, collections::HashMap};

thread_local! {
    static WINDOWED: RefCell<HashMap<AnyWindowHandle, Windowed>> = RefCell::default();
}

struct Windowed {
    size: Size<Pixels>,
    entered: bool,
}

pub(crate) fn toggle_fullscreen(window: &mut Window) {
    if !window.is_fullscreen() && !window.is_maximized() {
        WINDOWED.with_borrow_mut(|windows| {
            windows.insert(
                window.window_handle(),
                Windowed {
                    size: window.viewport_size(),
                    entered: false,
                },
            );
        });
    }
    window.toggle_fullscreen();
}

/// Some Wayland compositors leave the fullscreen size in their exit configure.
pub(crate) fn restore_windowed_size(window: &mut Window) -> bool {
    let size = WINDOWED.with_borrow_mut(|windows| {
        let id = window.window_handle();
        let state = windows.get_mut(&id)?;
        if window.is_fullscreen() {
            state.entered = true;
            return None;
        }
        let size = state.entered.then_some(state.size)?;
        windows.remove(&id);
        Some(size)
    });
    if let Some(size) = size.filter(|size| *size != window.viewport_size()) {
        window.resize(size);
        return true;
    }
    false
}

pub(crate) fn forget(window: &Window) {
    WINDOWED.with_borrow_mut(|windows| windows.remove(&window.window_handle()));
}
