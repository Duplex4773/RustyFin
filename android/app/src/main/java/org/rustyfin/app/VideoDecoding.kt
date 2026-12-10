package org.rustyfin.app

import android.content.SharedPreferences
import android.media.MediaCodecInfo.CodecProfileLevel as Profile
import android.media.MediaCodecList
import android.media.MediaFormat
import android.os.Build
import org.rustyfin.bridge.NativeHdrVideo
import org.rustyfin.bridge.softwareVideoDecoders

internal enum class VideoDecodeMode(val label: String) {
    HARDWARE("Prefer hardware"),
    SOFTWARE("Software only");

    companion object {
        const val KEY = "video-decoder"

        fun read(preferences: SharedPreferences): VideoDecodeMode {
            val stored = preferences.getString(KEY, null)
            return entries.firstOrNull { it.name == stored } ?: HARDWARE
        }
    }
}

internal data class VideoDecoderSupport(val label: String, val hardware: Boolean?, val software: Boolean?)

private data class VideoFormat(
    val label: String,
    val mime: String?,
    val software: List<String>,
    val profiles: Set<Int> = emptySet(),
)

private val videoFormats = listOf(
    VideoFormat("H.264", MediaFormat.MIMETYPE_VIDEO_AVC, listOf("h264")),
    VideoFormat("H.264 High 4:4:4", MediaFormat.MIMETYPE_VIDEO_AVC, listOf("h264"), setOf(Profile.AVCProfileHigh444)),
    VideoFormat("HEVC", MediaFormat.MIMETYPE_VIDEO_HEVC, listOf("hevc")),
    VideoFormat("HEVC Main 10", MediaFormat.MIMETYPE_VIDEO_HEVC, listOf("hevc"), setOf(
        Profile.HEVCProfileMain10, Profile.HEVCProfileMain10HDR10, Profile.HEVCProfileMain10HDR10Plus,
    )),
    VideoFormat("AV1 Main 8-bit", MediaFormat.MIMETYPE_VIDEO_AV1, listOf("libdav1d", "libaom-av1", "av1"),
        setOf(Profile.AV1ProfileMain8)),
    VideoFormat("AV1 Main 10-bit", MediaFormat.MIMETYPE_VIDEO_AV1, listOf("libdav1d", "libaom-av1", "av1"), setOf(
        Profile.AV1ProfileMain10, Profile.AV1ProfileMain10HDR10, Profile.AV1ProfileMain10HDR10Plus,
    )),
    VideoFormat("VP9", MediaFormat.MIMETYPE_VIDEO_VP9, listOf("vp9")),
    VideoFormat("VP9 Profile 2", MediaFormat.MIMETYPE_VIDEO_VP9, listOf("vp9"), setOf(
        Profile.VP9Profile2, Profile.VP9Profile2HDR, Profile.VP9Profile2HDR10Plus,
    )),
    VideoFormat("VP8", MediaFormat.MIMETYPE_VIDEO_VP8, listOf("vp8")),
    VideoFormat("MPEG-4 Part 2", MediaFormat.MIMETYPE_VIDEO_MPEG4, listOf("mpeg4")),
    VideoFormat("MPEG-2", MediaFormat.MIMETYPE_VIDEO_MPEG2, listOf("mpeg2video")),
    VideoFormat("FFV1", null, listOf("ffv1")),
    VideoFormat("Dolby Vision Profile 5", null, listOf("hevc")),
)

internal fun queryVideoDecoderSupport(): List<VideoDecoderSupport> {
    val hardware = hardwareVideoDecoders()
    val software = runCatching {
        softwareVideoDecoders(videoFormats.flatMap(VideoFormat::software).distinct())?.toSet()
    }.getOrNull()

    return videoFormats.map { format ->
        val mime = format.mime
        val supported = if (mime == null) false else hardware?.any { decoder ->
            if (decoder.supportedTypes.none { it.equals(mime, ignoreCase = true) }) return@any false
            format.profiles.isEmpty() || runCatching {
                decoder.getCapabilitiesForType(mime).profileLevels.any { it.profile in format.profiles }
            }.getOrDefault(false)
        }
        VideoDecoderSupport(format.label, supported, software?.let { decoders -> format.software.any(decoders::contains) })
    }
}

private fun hardwareVideoDecoders() = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
    runCatching {
        MediaCodecList(MediaCodecList.REGULAR_CODECS).codecInfos.filter {
            !it.isEncoder && it.isHardwareAccelerated && !it.isSoftwareOnly
        }
    }.getOrNull()
} else null

internal fun NativeHdrVideo.hasNativeDecoder(): Boolean {
    val mime = MediaFormat.MIMETYPE_VIDEO_HEVC
    val profiles = setOf(Profile.HEVCProfileMain10, Profile.HEVCProfileMain10HDR10, Profile.HEVCProfileMain10HDR10Plus)
    val width = width?.toInt()
    val height = height?.toInt()
    return hardwareVideoDecoders()?.any { decoder ->
        if (decoder.supportedTypes.none { it.equals(mime, ignoreCase = true) }) return@any false
        runCatching {
            val caps = decoder.getCapabilitiesForType(mime)
            caps.profileLevels.any { it.profile in profiles } &&
                (width == null || height == null || caps.videoCapabilities.isSizeSupported(width, height))
        }.getOrDefault(false)
    } == true
}
