use super::{Adapter, Codec};
use libloading::Library;
use std::ffi::{CStr, c_char, c_int, c_uint, c_void};

use Codec::*;
type Context = *mut c_void;

// The first three words are inputs. Byte 24 is the support flag. The remaining
// output is reserved here so it can be filled by the versioned NVIDIA driver.
// Layout follows CUVIDDECODECAPS from dynlink_cuviddec.h.
#[repr(C)]
#[derive(Default)]
struct DecodeCaps {
    codec: c_int,
    chroma: c_int,
    bit_depth_minus_8: c_uint,
    reserved: [c_uint; 3],
    supported: u8,
    output_flags: [u8; 3],
    output: [c_uint; 15],
}

const _: () = assert!(std::mem::size_of::<DecodeCaps>() == 88);

const CODECS: &[(c_int, Codec)] = &[
    (4, H264),
    (8, Hevc),
    (11, Av1),
    (10, Vp9),
    (9, Vp8),
    (1, Mpeg2),
    (2, Mpeg4),
    (3, Vc1),
];
const FORMATS: &[(c_int, c_uint, &str)] = &[
    (1, 0, "4:2:0 8-bit"),
    (1, 2, "4:2:0 10-bit"),
    (1, 4, "4:2:0 12-bit"),
    (2, 0, "4:2:2 8-bit"),
    (2, 2, "4:2:2 10-bit"),
    (2, 4, "4:2:2 12-bit"),
    (3, 0, "4:4:4 8-bit"),
    (3, 2, "4:4:4 10-bit"),
    (3, 4, "4:4:4 12-bit"),
];

pub(super) fn scan() -> Vec<Adapter> {
    let Ok(cuda) = (unsafe { Library::new("libcuda.so.1") }) else {
        return Vec::new();
    };
    // CUDA can enumerate attached GPUs even when the NVDEC driver is unavailable.
    let nvdec = unsafe { Library::new("libnvcuvid.so.1") }.ok();
    devices(&cuda, nvdec.as_ref()).unwrap_or_default()
}

fn devices(cuda: &Library, nvdec: Option<&Library>) -> anyhow::Result<Vec<Adapter>> {
    let mut result = Vec::new();
    unsafe {
        let init = cuda.get::<unsafe extern "C" fn(c_uint) -> c_int>(b"cuInit")?;
        let count = cuda.get::<unsafe extern "C" fn(*mut c_int) -> c_int>(b"cuDeviceGetCount")?;
        let get = cuda.get::<unsafe extern "C" fn(*mut c_int, c_int) -> c_int>(b"cuDeviceGet")?;
        let name = cuda
            .get::<unsafe extern "C" fn(*mut c_char, c_int, c_int) -> c_int>(b"cuDeviceGetName")?;
        let mut count_out = 0;
        anyhow::ensure!(
            init(0) == 0 && count(&mut count_out) == 0,
            "CUDA enumeration failed"
        );
        for index in 0..count_out {
            let mut device = 0;
            if get(&mut device, index) != 0 {
                continue;
            }
            let mut label = [0 as c_char; 128];
            let named = name(label.as_mut_ptr(), label.len() as c_int, device) == 0;
            label[127] = 0;
            result.push(Adapter {
                name: if named {
                    CStr::from_ptr(label.as_ptr())
                        .to_string_lossy()
                        .into_owned()
                } else {
                    format!("NVIDIA GPU {}", index + 1)
                },
                api: "NVIDIA NVDEC",
                profiles: nvdec.and_then(|library| profiles(cuda, library, device).ok().flatten()),
            });
        }
    }
    Ok(result)
}

fn profiles(
    cuda: &Library,
    nvdec: &Library,
    device: c_int,
) -> anyhow::Result<Option<Vec<(Codec, &'static str)>>> {
    unsafe {
        let retain = cuda.get::<unsafe extern "C" fn(*mut Context, c_int) -> c_int>(
            b"cuDevicePrimaryCtxRetain",
        )?;
        let release =
            cuda.get::<unsafe extern "C" fn(c_int) -> c_int>(b"cuDevicePrimaryCtxRelease_v2")?;
        let push = cuda.get::<unsafe extern "C" fn(Context) -> c_int>(b"cuCtxPushCurrent_v2")?;
        let pop = cuda.get::<unsafe extern "C" fn(*mut Context) -> c_int>(b"cuCtxPopCurrent_v2")?;
        let caps =
            nvdec.get::<unsafe extern "C" fn(*mut DecodeCaps) -> c_int>(b"cuvidGetDecoderCaps")?;
        let mut context = std::ptr::null_mut();
        anyhow::ensure!(
            retain(&mut context, device) == 0,
            "CUDA context unavailable"
        );
        let result = if push(context) == 0 {
            let mut result = Vec::new();
            let mut queried = false;
            for &(id, codec) in CODECS {
                for &(chroma, bit_depth_minus_8, name) in FORMATS {
                    let mut spec = DecodeCaps {
                        codec: id,
                        chroma,
                        bit_depth_minus_8,
                        ..Default::default()
                    };
                    if caps(&mut spec) == 0 {
                        queried = true;
                        if spec.supported == 1 {
                            result.push((codec, name));
                        }
                    }
                }
            }
            pop(&mut context);
            queried.then_some(result)
        } else {
            None
        };
        release(device);
        Ok(result)
    }
}
