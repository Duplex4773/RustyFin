use crate::hardware_codecs::{
    Codec,
    preflight::{Chroma, Profile, Support, Video},
};
use ash::{khr, vk};
use std::ffi::CStr;

pub(super) fn probe(video: Video) -> Support {
    let Ok(loader) = (unsafe { ash::Entry::load() }) else {
        return Support::Unsupported;
    };
    let app = vk::ApplicationInfo::default().api_version(vk::API_VERSION_1_1);
    let create = vk::InstanceCreateInfo::default().application_info(&app);
    let instance = match unsafe { loader.create_instance(&create, None) } {
        Ok(instance) => instance,
        Err(vk::Result::ERROR_INCOMPATIBLE_DRIVER) => return Support::Unsupported,
        Err(_) => return Support::Unknown,
    };
    let queue = khr::video_queue::Instance::new(&loader, &instance);
    let result =
        unsafe { instance.enumerate_physical_devices() }.map_or(Support::Unknown, |devices| {
            devices
                .into_iter()
                .map(|device| probe_device(&instance, &queue, device, video))
                .max()
                .unwrap_or(Support::Unsupported)
        });
    unsafe { instance.destroy_instance(None) };
    result
}

fn probe_device(
    instance: &ash::Instance,
    queue: &khr::video_queue::Instance,
    device: vk::PhysicalDevice,
    video: Video,
) -> Support {
    if unsafe { instance.get_physical_device_properties(device) }.device_type
        == vk::PhysicalDeviceType::CPU
    {
        return Support::Unsupported;
    }
    let Ok(extensions) = (unsafe { instance.enumerate_device_extension_properties(device) }) else {
        return Support::Unknown;
    };
    let has = |name: &CStr| {
        extensions
            .iter()
            .any(|ext| ext.extension_name_as_c_str().ok() == Some(name))
    };
    let extension = match video.codec {
        Codec::Av1 => khr::video_decode_av1::NAME,
        Codec::H264 => khr::video_decode_h264::NAME,
        Codec::Hevc => khr::video_decode_h265::NAME,
        _ => return Support::Unknown,
    };
    if !has(khr::video_queue::NAME) || !has(khr::video_decode_queue::NAME) || !has(extension) {
        return Support::Unsupported;
    }
    if video.codec != Codec::Av1 {
        return Support::Unknown;
    }
    let profile = match video.profile {
        Profile::Main => vk::native::StdVideoAV1Profile_STD_VIDEO_AV1_PROFILE_MAIN,
        Profile::High => vk::native::StdVideoAV1Profile_STD_VIDEO_AV1_PROFILE_HIGH,
        Profile::Professional => vk::native::StdVideoAV1Profile_STD_VIDEO_AV1_PROFILE_PROFESSIONAL,
        _ => return Support::Unknown,
    };
    let chroma = match video.chroma {
        Chroma::Yuv420 => vk::VideoChromaSubsamplingFlagsKHR::TYPE_420,
        Chroma::Yuv422 => vk::VideoChromaSubsamplingFlagsKHR::TYPE_422,
        Chroma::Yuv444 => vk::VideoChromaSubsamplingFlagsKHR::TYPE_444,
    };
    let depth = match video.depth {
        8 => vk::VideoComponentBitDepthFlagsKHR::TYPE_8,
        10 => vk::VideoComponentBitDepthFlagsKHR::TYPE_10,
        12 => vk::VideoComponentBitDepthFlagsKHR::TYPE_12,
        _ => return Support::Unknown,
    };
    let mut av1 = vk::VideoDecodeAV1ProfileInfoKHR::default().std_profile(profile);
    let format = vk::VideoProfileInfoKHR::default()
        .video_codec_operation(vk::VideoCodecOperationFlagsKHR::DECODE_AV1)
        .chroma_subsampling(chroma)
        .luma_bit_depth(depth)
        .chroma_bit_depth(depth)
        .push_next(&mut av1);
    let mut decode = vk::VideoDecodeCapabilitiesKHR::default();
    let mut av1_caps = vk::VideoDecodeAV1CapabilitiesKHR::default();
    let mut caps = vk::VideoCapabilitiesKHR::default()
        .push_next(&mut decode)
        .push_next(&mut av1_caps);
    let result = unsafe {
        (queue.fp().get_physical_device_video_capabilities_khr)(device, &format, &mut caps)
    };
    match result {
        vk::Result::SUCCESS => {
            if video.width < caps.min_coded_extent.width
                || video.height < caps.min_coded_extent.height
                || video.width > caps.max_coded_extent.width
                || video.height > caps.max_coded_extent.height
            {
                Support::Unsupported
            } else {
                Support::Supported
            }
        }
        vk::Result::ERROR_VIDEO_PROFILE_OPERATION_NOT_SUPPORTED_KHR
        | vk::Result::ERROR_VIDEO_PROFILE_FORMAT_NOT_SUPPORTED_KHR
        | vk::Result::ERROR_VIDEO_PROFILE_CODEC_NOT_SUPPORTED_KHR => Support::Unsupported,
        _ => Support::Unknown,
    }
}
