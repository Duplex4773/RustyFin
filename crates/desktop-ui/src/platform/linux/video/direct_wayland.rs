//! Host for mpv's dmabuf-wayland VO in the RustyFin libmpv build.
//! The VO owns its Wayland child and decoder-frame leases. The app owns the
//! connection, parent, controls and Jellyfin session.
use anyhow::{Result, ensure};
use gpui::{Bounds, Canvas, Pixels, Styled as _, Window, canvas};
use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
use rustyfin_mpv::{Mpv, RenderLease};
use std::{
    cell::RefCell,
    ffi::{c_int, c_void},
    sync::{
        Arc,
        atomic::{AtomicI32, AtomicU32, Ordering},
    },
};

type Attach = unsafe extern "C" fn(*mut c_void, *const Host, usize) -> c_int;

#[repr(C)]
struct Host {
    display: *mut c_void,
    parent: *mut c_void,
    bounds_serial: AtomicU32,
    left: AtomicI32,
    top: AtomicI32,
    width: AtomicI32,
    height: AtomicI32,
    scale_120: AtomicI32,
    submitted: AtomicI32,
    failure: AtomicI32,
    notify: unsafe extern "C" fn(*const Host),
    trace: bool,
}

// GPUI owns both Wayland handles. Only libmpv uses them through libwayland's
// threaded client API, and Rust shares the remaining fields through atomics.
unsafe impl Send for Host {}
unsafe impl Sync for Host {}

#[repr(C)]
struct State {
    host: Host,
    wake: async_channel::Sender<()>,
}

unsafe extern "C" fn notify(host: *const Host) {
    // The ABI header is the first field of this State. Retirement keeps the
    // allocation alive while libmpv can invoke its callback.
    let state = unsafe { &*host.cast::<State>() };
    let _ = state.wake.try_send(());
}

impl Host {
    fn set_bounds(&self, bounds: Bounds<Pixels>, scale: f32) {
        // Subsurface positions are integer logical coordinates. Round the
        // rectangle inward so the buffer never covers the window decorations.
        let left = bounds.left().as_f32().ceil() as i32;
        let top = bounds.top().as_f32().ceil() as i32;
        let width = bounds.right().as_f32().floor() as i32 - left;
        let height = bounds.bottom().as_f32().floor() as i32 - top;
        let scale_120 = (scale * 120.).round().max(1.) as i32;
        if width <= 0 || height <= 0 {
            return;
        }
        let fields = [
            (&self.left, left),
            (&self.top, top),
            (&self.width, width),
            (&self.height, height),
            (&self.scale_120, scale_120),
        ];
        if fields
            .iter()
            .all(|(field, value)| field.load(Ordering::Relaxed) == *value)
        {
            return;
        }
        // GPUI is the only writer. The VO accepts only a complete snapshot
        // bracketed by the same even serial.
        self.bounds_serial.fetch_add(1, Ordering::SeqCst);
        for (field, value) in fields {
            field.store(value, Ordering::SeqCst);
        }
        self.bounds_serial.fetch_add(1, Ordering::SeqCst);
    }
}

pub(crate) struct DirectWayland {
    state: Arc<State>,
    attach: Attach,
}

impl DirectWayland {
    pub(crate) fn new(
        window: &Window,
        library: &libloading::Library,
        wake: async_channel::Sender<()>,
    ) -> Result<Option<Self>> {
        let Ok(attach) = (unsafe { library.get::<Attach>(b"mpv_rustyfin_wayland_host_v2\0") })
        else {
            return Ok(None);
        };
        let RawDisplayHandle::Wayland(display) = window.display_handle()?.as_raw() else {
            return Ok(None);
        };
        let RawWindowHandle::Wayland(surface) = HasWindowHandle::window_handle(window)?.as_raw()
        else {
            return Ok(None);
        };
        let state = Arc::new(State {
            host: Host {
                display: display.display.as_ptr(),
                parent: surface.surface.as_ptr(),
                bounds_serial: AtomicU32::new(0),
                left: AtomicI32::new(0),
                top: AtomicI32::new(0),
                width: AtomicI32::new(0),
                height: AtomicI32::new(0),
                scale_120: AtomicI32::new(120),
                submitted: AtomicI32::new(0),
                failure: AtomicI32::new(0),
                notify,
                trace: std::env::var_os("RUSTYFIN_WAYLAND_TRACE").is_some(),
            },
            wake,
        });
        Ok(Some(Self {
            state,
            attach: *attach,
        }))
    }

    pub(crate) fn bind(&self, client: &Mpv) -> Result<()> {
        let (handle, _) = client.render_context_inputs();
        // The enclosing player retires the libmpv client and this host
        // together. GPUI keeps the parent live until retirement completes.
        let result =
            unsafe { (self.attach)(handle, Arc::as_ptr(&self.state).cast(), size_of::<Host>()) };
        ensure!(
            result >= 0,
            "libmpv rejected the dmabuf-wayland host ({result})"
        );
        Ok(())
    }

    pub(crate) fn layout(&self) -> Canvas<()> {
        let state = Arc::clone(&self.state);
        canvas(
            move |bounds, window, _| state.host.set_bounds(bounds, window.scale_factor()),
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
    }

    pub(crate) fn visible(&self) -> bool {
        self.state.host.submitted.load(Ordering::Acquire) != 0
    }

    pub(crate) fn check_failure(&self) -> Result<()> {
        let host = &self.state.host;
        let stage = match host.failure.load(Ordering::Acquire) {
            0 => None,
            1 => Some("initialize embedded Wayland output"),
            2 => Some("match decoder format to compositor DMA-BUF feedback"),
            3 => Some("import the decoded DMA-BUF into the compositor"),
            4 => Some("the compositor did not accept the decoder color description"),
            5 => Some("synchronize the VA-API decoder surface"),
            _ => Some("unknown embedded Wayland failure"),
        };
        if let Some(stage) = stage {
            anyhow::bail!("dmabuf-wayland stage={stage}");
        }
        Ok(())
    }
}

#[derive(Debug)]
pub(crate) struct DirectWaylandFailure(pub anyhow::Error);

impl std::fmt::Display for DirectWaylandFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Wayland DMA-BUF presenter: {:#}", self.0)
    }
}

impl std::error::Error for DirectWaylandFailure {}

struct RetiredVo {
    _client: Arc<RenderLease>,
    _host: DirectWayland,
}

thread_local! {
    static RETIRING: RefCell<Vec<async_channel::Receiver<()>>> = const { RefCell::new(Vec::new()) };
}

impl DirectWayland {
    pub(crate) fn retire(self, client: Arc<RenderLease>) {
        let retired = RetiredVo {
            _client: client,
            _host: self,
        };
        let (done, completion) = async_channel::bounded(1);
        let worker = std::thread::Builder::new()
            .name("rustyfin-dmabuf-vo-retire".into())
            .spawn(move || {
                drop(retired);
                done.close();
            });
        if worker.is_ok() {
            RETIRING.with_borrow_mut(|pending| {
                pending.retain(|receiver| !receiver.is_closed());
                pending.push(completion);
            });
        }
        // If the thread could not be created, its closure was dropped
        // synchronously. The client still retires before the host.
    }
}

pub(crate) async fn wait_for_retirement() {
    let pending = RETIRING.with_borrow_mut(std::mem::take);
    for completion in pending {
        let _ = completion.recv().await;
    }
}
