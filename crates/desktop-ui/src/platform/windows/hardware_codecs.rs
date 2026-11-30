use super::{Adapter, Codec};
use windows::{
    Win32::{
        Foundation::HMODULE,
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_UNKNOWN,
            Direct3D11::*,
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
    let video: ID3D11VideoDevice = device
        .ok_or_else(|| anyhow::anyhow!("Direct3D did not return a device"))?
        .cast()?;
    let count = unsafe { video.GetVideoDecoderProfileCount() };
    let available = (0..count)
        .map(|index| unsafe { video.GetVideoDecoderProfile(index) })
        .collect::<windows::core::Result<Vec<_>>>()?;

    let mut result = Vec::new();
    for &(guid, codec, name) in PROFILES {
        if available.contains(&guid) && !result.contains(&(codec, name)) {
            result.push((codec, name));
        }
    }
    Ok(result)
}
