use super::{
    Adapter, Codec, nvdec,
    preflight::{Chroma, Profile, Support, Video},
};
use windows::{
    Win32::{
        Foundation::HMODULE,
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_UNKNOWN,
            Direct3D11::*,
            Dxgi::Common::*,
            Dxgi::{CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIAdapter1, IDXGIFactory1},
        },
    },
    core::{GUID, Interface},
};

use Codec::*;

const PROFILES: &[(GUID, Codec, &str)] = &[
    (
        D3D11_DECODER_PROFILE_H264_VLD_NOFGT,
        H264,
        "Bitstream decode",
    ),
    (D3D11_DECODER_PROFILE_H264_VLD_FGT, H264, "Bitstream decode"),
    (
        D3D11_DECODER_PROFILE_H264_VLD_WITHFMOASO_NOFGT,
        H264,
        "FMO / ASO",
    ),
    (D3D11_DECODER_PROFILE_H264_VLD_STEREO_NOFGT, H264, "Stereo"),
    (
        D3D11_DECODER_PROFILE_H264_VLD_STEREO_PROGRESSIVE_NOFGT,
        H264,
        "Stereo",
    ),
    (
        D3D11_DECODER_PROFILE_H264_VLD_MULTIVIEW_NOFGT,
        H264,
        "Multiview",
    ),
    (D3D11_DECODER_PROFILE_HEVC_VLD_MAIN, Hevc, "Main (8-bit)"),
    (D3D11_DECODER_PROFILE_HEVC_VLD_MAIN10, Hevc, "Main 10"),
    (D3D11_DECODER_PROFILE_AV1_VLD_PROFILE0, Av1, "Main (4:2:0)"),
    (D3D11_DECODER_PROFILE_AV1_VLD_PROFILE1, Av1, "High (4:4:4)"),
    (D3D11_DECODER_PROFILE_AV1_VLD_PROFILE2, Av1, "Professional"),
    (
        D3D11_DECODER_PROFILE_AV1_VLD_12BIT_PROFILE2,
        Av1,
        "Professional (12-bit)",
    ),
    (
        D3D11_DECODER_PROFILE_AV1_VLD_12BIT_PROFILE2_420,
        Av1,
        "Professional (12-bit 4:2:0)",
    ),
    (
        D3D11_DECODER_PROFILE_VP9_VLD_PROFILE0,
        Vp9,
        "Profile 0 (8-bit)",
    ),
    (
        D3D11_DECODER_PROFILE_VP9_VLD_10BIT_PROFILE2,
        Vp9,
        "Profile 2 (10-bit)",
    ),
    (D3D11_DECODER_PROFILE_VP8_VLD, Vp8, "Bitstream decode"),
    (D3D11_DECODER_PROFILE_MPEG2_VLD, Mpeg2, "Bitstream decode"),
    (
        D3D11_DECODER_PROFILE_MPEG2and1_VLD,
        Mpeg2,
        "Bitstream decode",
    ),
    (D3D11_DECODER_PROFILE_MPEG4PT2_VLD_SIMPLE, Mpeg4, "Simple"),
    (
        D3D11_DECODER_PROFILE_MPEG4PT2_VLD_ADVSIMPLE_NOGMC,
        Mpeg4,
        "Advanced Simple",
    ),
    (
        D3D11_DECODER_PROFILE_MPEG4PT2_VLD_ADVSIMPLE_GMC,
        Mpeg4,
        "Advanced Simple",
    ),
    (D3D11_DECODER_PROFILE_VC1_VLD, Vc1, "Bitstream decode"),
    (D3D11_DECODER_PROFILE_VC1_D2010, Vc1, "Bitstream decode"),
];

pub(crate) fn scan() -> Vec<Adapter> {
    let Ok(factory) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else {
        return Vec::new();
    };
    (0..)
        .map_while(|index| unsafe { factory.EnumAdapters1(index).ok() })
        .filter_map(|adapter| {
            let desc = unsafe { adapter.GetDesc1().ok()? };
            if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
                return None;
            }
            let name = String::from_utf16_lossy(&desc.Description);
            Some(Adapter {
                name: name.trim_end_matches('\0').trim().to_owned(),
                api: "Direct3D 11",
                profiles: profiles(&adapter).ok(),
            })
        })
        .collect()
}

fn profiles(adapter: &IDXGIAdapter1) -> anyhow::Result<Vec<(Codec, &'static str)>> {
    let video = video_device(adapter)?;
    let available = decoder_profiles(&video)?;
    let mut result = Vec::new();
    for &(guid, codec, name) in PROFILES {
        if available.contains(&guid) && !result.contains(&(codec, name)) {
            result.push((codec, name));
        }
    }
    Ok(result)
}

fn video_device(adapter: &IDXGIAdapter1) -> anyhow::Result<ID3D11VideoDevice> {
    let mut device = None;
    // Specify the actual adapter so the scan never falls back to Microsoft WARP.
    unsafe {
        D3D11CreateDevice(
            adapter,
            D3D_DRIVER_TYPE_UNKNOWN,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            None,
        )?;
    }
    Ok(device
        .ok_or_else(|| anyhow::anyhow!("Direct3D did not return a device"))?
        .cast()?)
}

fn decoder_profiles(video: &ID3D11VideoDevice) -> anyhow::Result<Vec<GUID>> {
    let count = unsafe { video.GetVideoDecoderProfileCount() };
    Ok((0..count)
        .map(|index| unsafe { video.GetVideoDecoderProfile(index) })
        .collect::<windows::core::Result<_>>()?)
}

pub(super) fn probe(video: Video) -> Support {
    let d3d = d3d11_probe(video).unwrap_or(Support::Unknown);
    if d3d == Support::Supported {
        return d3d;
    }
    // Windows mpv uses auto-safe. NVIDIA can also decode via NVDEC on a
    // different adapter. Ordinary 4:2:0 AVC/HEVC can have a legacy DXVA2 path.
    let support = d3d.max(nvdec::probe(video));
    if support == Support::Unsupported && video.codec != Av1 {
        return Support::Unknown;
    }
    support
}

fn d3d11_probe(video: Video) -> anyhow::Result<Support> {
    let guids: &[GUID] = match (video.codec, video.profile) {
        (Av1, Profile::Main) => &[D3D11_DECODER_PROFILE_AV1_VLD_PROFILE0],
        (Av1, Profile::High) => &[D3D11_DECODER_PROFILE_AV1_VLD_PROFILE1],
        (Av1, Profile::Professional) => &[
            D3D11_DECODER_PROFILE_AV1_VLD_PROFILE2,
            D3D11_DECODER_PROFILE_AV1_VLD_12BIT_PROFILE2,
            D3D11_DECODER_PROFILE_AV1_VLD_12BIT_PROFILE2_420,
        ],
        (H264, _) => &[
            D3D11_DECODER_PROFILE_H264_VLD_NOFGT,
            D3D11_DECODER_PROFILE_H264_VLD_FGT,
        ],
        (Hevc, Profile::Main) => &[D3D11_DECODER_PROFILE_HEVC_VLD_MAIN],
        (Hevc, Profile::Main10) => &[D3D11_DECODER_PROFILE_HEVC_VLD_MAIN10],
        _ => return Ok(Support::Unknown),
    };
    let format = match (video.chroma, video.depth) {
        (Chroma::Yuv420, 8) => DXGI_FORMAT_NV12,
        (Chroma::Yuv420, 10) => DXGI_FORMAT_P010,
        (Chroma::Yuv420, 12) => DXGI_FORMAT_P016,
        (Chroma::Yuv444, 8) => DXGI_FORMAT_AYUV,
        (Chroma::Yuv444, 10) => DXGI_FORMAT_Y410,
        (Chroma::Yuv444, 12) => DXGI_FORMAT_Y416,
        _ => return Ok(Support::Unknown),
    };
    let factory = unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }?;
    let mut result = Support::Unsupported;
    for index in 0.. {
        let adapter = match unsafe { factory.EnumAdapters1(index) } {
            Ok(adapter) => adapter,
            Err(error) if error.code() == windows::Win32::Graphics::Dxgi::DXGI_ERROR_NOT_FOUND => {
                break;
            }
            Err(error) => return Err(error.into()),
        };
        if unsafe { adapter.GetDesc1() }?.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
            continue;
        }
        let probe_adapter = || -> anyhow::Result<Support> {
            let device = video_device(&adapter)?;
            let profiles = decoder_profiles(&device)?;
            for &guid in guids.iter().filter(|guid| profiles.contains(guid)) {
                let config = D3D11_VIDEO_DECODER_DESC {
                    Guid: guid,
                    SampleWidth: video.width,
                    SampleHeight: video.height,
                    OutputFormat: format,
                };
                if unsafe { device.CheckVideoDecoderFormat(&guid, format) }?.as_bool()
                    && unsafe { device.GetVideoDecoderConfigCount(&config) }? != 0
                {
                    return Ok(Support::Supported);
                }
            }
            Ok(Support::Unsupported)
        };
        result = result.max(probe_adapter().unwrap_or(Support::Unknown));
        if result == Support::Supported {
            break;
        }
    }
    Ok(result)
}
