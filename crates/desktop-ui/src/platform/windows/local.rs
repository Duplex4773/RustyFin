use anyhow::{Context, Result};
use libloading::os::windows::Library;
use std::{ffi::c_void, ptr, sync::OnceLock};
use windows::{
    Win32::Media::MediaFoundation::IMFMediaEngineExtension,
    core::{HRESULT, Interface},
};

type Create = unsafe extern "C" fn(
    *const u16,
    *const u16,
    i32,
    i32,
    Option<super::mel::Convert>,
    u32,
    *const u16,
    *mut *mut c_void,
) -> HRESULT;
type Clock = unsafe extern "C" fn(*mut c_void, f64, i32) -> i32;
type Close = unsafe extern "C" fn(*mut c_void);
type CaptionSink = unsafe extern "C" fn(*mut c_void, *const u8, usize);
type ReadText =
    unsafe extern "C" fn(*mut c_void, i32, f64, Option<CaptionSink>, *mut c_void) -> i32;

struct Api {
    create: Create,
    probe: unsafe extern "C" fn(*const u16, super::mel::Convert, *mut i32) -> HRESULT,
    mel_error: unsafe extern "C" fn(*mut c_void) -> i32,
    clock: Clock,
    buffered_end: unsafe extern "C" fn(*mut c_void, f64) -> f64,
    close: Close,
    changed: unsafe extern "C" fn(*mut c_void) -> i32,
    read_text: Option<ReadText>,
    _library: Library,
}

fn api() -> Result<&'static Api> {
    // Media Foundation may release its last COM callback after a player is closed.
    // Keep the module mapped for the lifetime of the process.
    static API: OnceLock<Api> = OnceLock::new();
    if let Some(api) = API.get() {
        return Ok(api);
    }
    let path = std::env::current_exe()?
        .with_file_name("media")
        .join("rustyfin-media.dll");
    unsafe {
        // LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32
        let library = Library::load_with_flags(&path, 0x100 | 0x800).context(
            "Opening the local media backend. Run scripts/Get-NativeMedia.ps1 for this build.",
        )?;
        let loaded = Api {
            create: *library
                .get(b"rf_create_v5\0")
                .context("Update the local media backend with scripts/Get-NativeMedia.ps1.")?,
            mel_error: *library.get(b"rf_mel_error\0")?,
            probe: *library
                .get(b"rf_probe_layer\0")
                .context("Update the local media backend with scripts/Get-NativeMedia.ps1.")?,
            clock: *library.get(b"rf_clock\0")?,
            buffered_end: *library.get(b"rf_buffered_end\0")?,
            close: *library.get(b"rf_close\0")?,
            changed: *library.get(b"rf_endpoint_changed\0")?,
            read_text: library.get::<ReadText>(b"rf_read_text\0").ok().map(|s| *s),
            _library: library,
        };
        let _ = API.set(loaded);
    }
    Ok(API.get().expect("media module initialized"))
}

pub(super) fn profile7_is_fel(url: &str) -> Result<bool> {
    use windows::Win32::{
        Foundation::RPC_E_CHANGED_MODE,
        System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
    };
    let api = api()?;
    let wide: Vec<_> = url.encode_utf16().chain(Some(0)).collect();
    let apartment = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
    if let Err(e) = &apartment
        && e.code() != RPC_E_CHANGED_MODE
    {
        return Err(e.clone().into());
    }
    let result = (|| {
        let _mf = super::native::Foundation::start()?;
        let mut code = 0;
        unsafe { (api.probe)(wide.as_ptr(), super::mel::packet, &mut code).ok() }
            .context("Reading the Profile 7 enhancement layer")?;
        match super::mel::LayerError::from_code(code) {
            Some(e) if e.is_fel() => Ok(true),
            Some(e) => Err(e.into()),
            None => Ok(false),
        }
    })();
    if apartment.is_ok() {
        unsafe { RoUninitialize() };
    }
    result
}

pub(crate) struct LocalSource {
    pub mel: bool,
    pub extension: IMFMediaEngineExtension,
    api: &'static Api,
}

impl LocalSource {
    pub fn has_text(&self, index: i32) -> bool {
        self.api.read_text.is_some_and(|read| unsafe {
            read(self.extension.as_raw(), index, -1., None, ptr::null_mut()) != 0
        })
    }

    pub fn seek_missed_text(&self, index: i32, position: f64) -> bool {
        self.api.read_text.is_some_and(|read| unsafe {
            read(
                self.extension.as_raw(),
                index,
                position,
                None,
                ptr::null_mut(),
            ) == 2
        })
    }

    pub fn text_at(&self, index: i32, at: f64) -> String {
        unsafe extern "C" fn append(context: *mut c_void, data: *const u8, len: usize) {
            // The backend lends one cue for the duration of this synchronous call.
            let text = unsafe { &mut *context.cast::<String>() };
            let bytes = unsafe { std::slice::from_raw_parts(data, len) };
            if !text.is_empty() {
                text.push('\n');
            }
            if bytes.starts_with(&[0xfe, 0xff]) || bytes.starts_with(&[0xff, 0xfe]) {
                let utf16 = bytes[2..].as_chunks::<2>().0.iter().map(|pair| {
                    let word = [pair[0], pair[1]];
                    if bytes[0] == 0xfe {
                        u16::from_be_bytes(word)
                    } else {
                        u16::from_le_bytes(word)
                    }
                });
                text.extend(
                    char::decode_utf16(utf16).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)),
                );
            } else {
                text.push_str(String::from_utf8_lossy(bytes).trim_start_matches('\u{feff}'));
            }
        }
        let mut text = String::new();
        if let Some(read) = self.api.read_text {
            unsafe {
                read(
                    self.extension.as_raw(),
                    index,
                    at,
                    Some(append),
                    (&raw mut text).cast(),
                )
            };
        }
        text
    }

    pub fn open(
        url: &str,
        profile: &str,
        index: Option<i32>,
        passthrough: bool,
        mel: bool,
        buffer_seconds: u32,
        endpoint: Option<&str>,
    ) -> Result<Self> {
        let api = api()?;
        let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
        let mut ptr = ptr::null_mut();
        unsafe {
            (api.create)(
                wide(url).as_ptr(),
                wide(profile).as_ptr(),
                index.unwrap_or(-1),
                passthrough.into(),
                mel.then_some(super::mel::packet),
                buffer_seconds,
                wide(endpoint.unwrap_or_default()).as_ptr(),
                &mut ptr,
            )
            .ok()?;
            Ok(Self {
                mel,
                extension: IMFMediaEngineExtension::from_raw(ptr),
                api,
            })
        }
    }
    pub fn mel_error(&self) -> Option<super::mel::LayerError> {
        super::mel::LayerError::from_code(unsafe { (self.api.mel_error)(self.extension.as_raw()) })
    }
    pub fn clock(&self, position: f64, active: bool) -> i32 {
        unsafe { (self.api.clock)(self.extension.as_raw(), position, active.into()) }
    }
    pub fn buffered_end(&self, position: f64) -> Option<f64> {
        let end = unsafe { (self.api.buffered_end)(self.extension.as_raw(), position) };
        (end.is_finite() && end >= position && position >= 0.).then_some(end)
    }
    pub fn endpoint_changed(&self) -> bool {
        unsafe { (self.api.changed)(self.extension.as_raw()) != 0 }
    }
    pub fn close(&self) {
        unsafe { (self.api.close)(self.extension.as_raw()) }
    }
}
