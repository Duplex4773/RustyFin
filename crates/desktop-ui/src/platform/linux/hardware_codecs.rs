use super::{
    Adapter, Codec, nvdec,
    preflight::{Support, Video},
};
use std::{fs, path::Path};

#[path = "hardware_codecs/vaapi.rs"]
mod vaapi;
#[path = "hardware_codecs/vulkan.rs"]
mod vulkan;

pub(crate) fn scan() -> Vec<Adapter> {
    let vaapi = vaapi::Api::load().ok();
    let mut adapters: Vec<_> = fs::read_dir("/dev/dri")
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let node = entry.file_name();
            let node = node.to_str()?.strip_prefix("renderD")?;
            node.parse::<u32>().ok()?;
            let sysfs = Path::new("/sys/class/drm")
                .join(entry.file_name())
                .join("device");
            let vendor = fs::read_to_string(sysfs.join("vendor")).unwrap_or_default();
            let vendor = match vendor.trim() {
                "0x8086" => "Intel",
                "0x1002" => "AMD",
                "0x10de" => "NVIDIA",
                _ => "Graphics adapter",
            };
            let name = fs::read_to_string(sysfs.join("product_name"))
                .ok()
                .filter(|name| !name.trim().is_empty())
                .map_or_else(|| vendor.to_owned(), |name| name.trim().to_owned());
            Some(Adapter {
                name: format!("{name} · renderD{node}"),
                api: "VA-API",
                profiles: vaapi
                    .as_ref()
                    .and_then(|api| api.profiles(&entry.path()).ok()),
            })
        })
        .collect();
    adapters.sort_by(|left, right| left.name.cmp(&right.name));
    adapters.extend(nvdec::scan());
    adapters
}

pub(super) fn probe(video: Video) -> Support {
    use std::io::ErrorKind;
    let mut support = nvdec::probe(video);
    if support == Support::Supported {
        return support;
    }
    let vaapi = vaapi::Api::load().ok();
    match fs::read_dir("/dev/dri") {
        Ok(entries) => {
            for entry in entries {
                let Ok(entry) = entry else {
                    support = support.max(Support::Unknown);
                    continue;
                };
                if !entry.file_name().to_string_lossy().starts_with("renderD") {
                    continue;
                }
                support = support.max(
                    vaapi
                        .as_ref()
                        .map_or(Support::Unknown, |api| api.probe(&entry.path(), video)),
                );
            }
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(_) => support = support.max(Support::Unknown),
    }
    if support == Support::Supported {
        return support;
    }
    support = support.max(vulkan::probe(video));
    if support == Support::Unsupported && other_decoder_possible() {
        return Support::Unknown;
    }
    support
}

fn other_decoder_possible() -> bool {
    // Leave the V4L2/DRM route available on devices that expose a stateless decoder.
    if fs::read_dir("/dev").is_ok_and(|entries| {
        entries
            .flatten()
            .any(|entry| entry.file_name().to_string_lossy().starts_with("media"))
    }) {
        return true;
    }
    // VDPAU is a possible mpv backend only when its X11 device can open.
    if std::env::var_os("DISPLAY").is_none() {
        return false;
    }
    vdpau_device_available().unwrap_or(true)
}

fn vdpau_device_available() -> anyhow::Result<bool> {
    use libloading::Library;
    use std::ffi::{c_char, c_int, c_void};
    type Display = *mut c_void;
    type GetProc = unsafe extern "C" fn(u32, u32, *mut *mut c_void) -> u32;
    let Ok(vdpau) = (unsafe { Library::new("libvdpau.so.1") }) else {
        return Ok(false);
    };
    let x11 = unsafe { Library::new("libX11.so.6") }?;
    unsafe {
        let open = x11.get::<unsafe extern "C" fn(*const c_char) -> Display>(b"XOpenDisplay")?;
        let close = x11.get::<unsafe extern "C" fn(Display) -> c_int>(b"XCloseDisplay")?;
        let screen = x11.get::<unsafe extern "C" fn(Display) -> c_int>(b"XDefaultScreen")?;
        let create =
            vdpau
                .get::<unsafe extern "C" fn(Display, c_int, *mut u32, *mut Option<GetProc>) -> u32>(
                    b"vdp_device_create_x11",
                )?;
        let display = open(std::ptr::null());
        if display.is_null() {
            return Ok(false);
        }
        let (mut device, mut get_proc) = (0, None);
        let status = create(display, screen(display), &mut device, &mut get_proc);
        if let Some(get_proc) = get_proc.filter(|_| status == 0) {
            let mut destroy = std::ptr::null_mut();
            // VDP_FUNC_ID_DEVICE_DESTROY from vdpau.h.
            if get_proc(device, 5, &mut destroy) == 0 && !destroy.is_null() {
                std::mem::transmute::<*mut c_void, unsafe extern "C" fn(u32) -> u32>(destroy)(
                    device,
                );
            }
        }
        close(display);
        Ok(status == 0)
    }
}
