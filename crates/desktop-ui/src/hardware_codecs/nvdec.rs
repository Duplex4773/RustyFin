#[cfg(target_os = "linux")]
use super::Adapter;
use super::{
    Codec,
    preflight::{Chroma, Support, Video},
};
use libloading::Library;
#[cfg(target_os = "linux")]
use std::ffi::{CStr, c_char};
use std::ffi::{c_int, c_uint, c_void};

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
    num_decoders: u8,
    output_formats: u16,
    max_width: u32,
    max_height: u32,
    max_macroblocks: u32,
    min_width: u16,
    min_height: u16,
    reserved_output: [c_uint; 11],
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
#[cfg(target_os = "linux")]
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

#[cfg(target_os = "linux")]
pub(super) fn scan() -> Vec<Adapter> {
    let Ok(cuda) = (unsafe { Library::new("libcuda.so.1") }) else {
        return Vec::new();
    };
    // CUDA can enumerate attached GPUs even when the NVDEC driver is unavailable.
    let nvdec = unsafe { Library::new("libnvcuvid.so.1") }.ok();
    devices(&cuda, nvdec.as_ref()).unwrap_or_default()
}

fn for_devices<T>(
    cuda: &Library,
    mut visit: impl FnMut(c_int, c_int) -> T,
) -> anyhow::Result<Vec<Option<T>>> {
    let mut result = Vec::new();
    unsafe {
        let init = cuda.get::<unsafe extern "C" fn(c_uint) -> c_int>(b"cuInit")?;
        let count = cuda.get::<unsafe extern "C" fn(*mut c_int) -> c_int>(b"cuDeviceGetCount")?;
        let get = cuda.get::<unsafe extern "C" fn(*mut c_int, c_int) -> c_int>(b"cuDeviceGet")?;
        let mut count_out = 0;
        anyhow::ensure!(
            init(0) == 0 && count(&mut count_out) == 0,
            "CUDA enumeration failed"
        );
        for index in 0..count_out {
            let mut device = 0;
            if get(&mut device, index) != 0 {
                result.push(None);
                continue;
            }
            result.push(Some(visit(index, device)));
        }
    }
    Ok(result)
}

#[cfg(target_os = "linux")]
fn devices(cuda: &Library, nvdec: Option<&Library>) -> anyhow::Result<Vec<Adapter>> {
    unsafe {
        let name = cuda
            .get::<unsafe extern "C" fn(*mut c_char, c_int, c_int) -> c_int>(b"cuDeviceGetName")?;
        let adapters = for_devices(cuda, |index, device| {
            let mut label = [0 as c_char; 128];
            let named = name(label.as_mut_ptr(), label.len() as c_int, device) == 0;
            label[127] = 0;
            Adapter {
                name: if named {
                    CStr::from_ptr(label.as_ptr())
                        .to_string_lossy()
                        .into_owned()
                } else {
                    format!("NVIDIA GPU {}", index + 1)
                },
                api: "NVIDIA NVDEC",
                profiles: nvdec.and_then(|library| profiles(cuda, library, device).ok()),
            }
        })?;
        Ok(adapters.into_iter().flatten().collect())
    }
}

#[cfg(target_os = "linux")]
fn profiles(
    cuda: &Library,
    nvdec: &Library,
    device: c_int,
) -> anyhow::Result<Vec<(Codec, &'static str)>> {
    with_decoder(cuda, nvdec, device, |caps| {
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
                if unsafe { caps(&mut spec) } == 0 {
                    queried = true;
                    if spec.supported == 1 {
                        result.push((codec, name));
                    }
                }
            }
        }
        anyhow::ensure!(queried, "NVDEC profiles unavailable");
        Ok(result)
    })
}

type GetCaps = unsafe extern "C" fn(*mut DecodeCaps) -> c_int;

fn with_decoder<T>(
    cuda: &Library,
    nvdec: &Library,
    device: c_int,
    query: impl FnOnce(GetCaps) -> anyhow::Result<T>,
) -> anyhow::Result<T> {
    unsafe {
        let retain = cuda.get::<unsafe extern "C" fn(*mut Context, c_int) -> c_int>(
            b"cuDevicePrimaryCtxRetain",
        )?;
        let release =
            cuda.get::<unsafe extern "C" fn(c_int) -> c_int>(b"cuDevicePrimaryCtxRelease_v2")?;
        let push = cuda.get::<unsafe extern "C" fn(Context) -> c_int>(b"cuCtxPushCurrent_v2")?;
        let pop = cuda.get::<unsafe extern "C" fn(*mut Context) -> c_int>(b"cuCtxPopCurrent_v2")?;
        let caps = nvdec.get::<GetCaps>(b"cuvidGetDecoderCaps")?;
        let mut context = std::ptr::null_mut();
        anyhow::ensure!(
            retain(&mut context, device) == 0,
            "CUDA context unavailable"
        );
        let result = if push(context) == 0 {
            let result = query(*caps);
            pop(&mut context);
            result
        } else {
            Err(anyhow::anyhow!("CUDA context could not be made current"))
        };
        release(device);
        result
    }
}

pub(super) fn probe(video: Video) -> Support {
    #[cfg(windows)]
    let (cuda_name, decoder_name) = ("nvcuda.dll", "nvcuvid.dll");
    #[cfg(target_os = "linux")]
    let (cuda_name, decoder_name) = ("libcuda.so.1", "libnvcuvid.so.1");
    let (Ok(cuda), Ok(nvdec)) = (unsafe { Library::new(cuda_name) }, unsafe {
        Library::new(decoder_name)
    }) else {
        return Support::Unsupported;
    };
    let Some(&(codec, _)) = CODECS
        .iter()
        .find(|(_, candidate)| *candidate == video.codec)
    else {
        return Support::Unknown;
    };
    let chroma = match video.chroma {
        Chroma::Yuv420 => 1,
        Chroma::Yuv422 => 2,
        Chroma::Yuv444 => 3,
    };
    let devices = for_devices(&cuda, |_, device| {
        with_decoder(&cuda, &nvdec, device, |caps| {
            let mut spec = DecodeCaps {
                codec,
                chroma,
                bit_depth_minus_8: u32::from(video.depth - 8),
                ..Default::default()
            };
            anyhow::ensure!(unsafe { caps(&mut spec) } == 0, "NVDEC format query failed");
            let outside_limits = video.width < u32::from(spec.min_width)
                || video.height < u32::from(spec.min_height)
                || video.width > spec.max_width
                || video.height > spec.max_height
                || u64::from(video.width.div_ceil(16)) * u64::from(video.height.div_ceil(16))
                    > u64::from(spec.max_macroblocks);
            Ok(if spec.supported == 0 || outside_limits {
                Support::Unsupported
            } else {
                Support::Supported
            })
        })
    });
    devices.map_or(Support::Unknown, |devices| {
        devices
            .into_iter()
            .map(|result| result.and_then(Result::ok).unwrap_or(Support::Unknown))
            .max()
            .unwrap_or(Support::Unsupported)
    })
}
