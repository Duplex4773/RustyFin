# RustyFin libmpv for Wayland

The embedded presenter patch makes mpv's `dmabuf-wayland` output embeddable below RustyFin's GPUI controls. It exports `mpv_rustyfin_wayland_host_v2`. The patch is the exact source change from upstream mpv v0.42.0 (`b0841e8c4d156b8403dc1876c4cbd9011eb583f3`) to the CachyOS handoff (`3deba9010b19ff583cef34e7198d673739e15141`, tree `c32de29996d334b4c643f6a5b81da4d5efea86f9`). Upstream and the patches retain their mpv licensing. See [Copyright](Copyright), [GPL](LICENSE.GPL) and [LGPL](LICENSE.LGPL).

The follow-up patch checks for linux-dmabuf v4, a subcompositor and shared memory before assigning hosted surface roles. On later failures, it tears down the subtitle, video and host subsurface roles before destroying their surfaces. This keeps the shared Wayland connection available for the embedded fallback. The pacing patch acquires the next VA-API surface during composition and maintains two FIFO callback slots. The raw-buffer output skips enhancement-layer decoding that it cannot composite. For high-frame-rate display-resampled playback, the audio controller uses each presented picture’s media PTS and compositor timestamp. It ignores pre-seek feedback and lets the audio resampler correct small phase errors. The build recipe verifies the final source tree `cc0f10ad24ac53bccd69948526ca4d1c15546cf5`.

## Build and load

On Linux, use Git, Meson, Ninja, binutils and the [mpv development dependencies](https://github.com/mpv-player/mpv/blob/b0841e8c4d156b8403dc1876c4cbd9011eb583f3/README.md#compilation), including FFmpeg, Wayland, wayland-protocols, libdrm and VA-API. The laptop run used wayland-protocols 1.50. Build with the distribution or sandbox toolchain you use for the app package.

```sh
cargo build --locked --release -p rustyfin
bash vendor/mpv-wayland/build.sh target/release
./target/release/rustyfin
```

The recipe verifies the patched Git tree and exported host ABI before copying the library. The Linux tarball build invokes the same recipe. For a separate packaging layout, set `RUSTYFIN_WAYLAND_MPV` to an absolute path to the trusted package's patched library or place it beside the executable as `libmpv-rustyfin.so.2`. The system `libmpv.so.2` is still discovered when a bundled library is unavailable.

## Check the presenter

With default scaling and shaders off, verify **dmabuf-wayland · direct decoder buffers** in Playback Info on compatible Wayland hardware. Pause on a subtitle, enter and leave fullscreen, then seek beyond the cue. Select a shader while paused and check that the embedded OpenGL path opens at the same position with the same tracks. Try the ordinary image path with `RUSTYFIN_PRESENTER=opengl`. To check automatic fallback, leave that variable unset and use a Wayland compositor without linux-dmabuf, such as Labwc with its headless Pixman renderer. Starting video should leave the window usable and try the image renderer. With `WAYLAND_DEBUG=client`, check that the presenter creates no hosted subsurface roles in this case and that the display reports no protocol error.

The pacing handoff covered Intel HD 630 VA-API and KDE KWin on a 1920×1080 SDR panel at 60.02 Hz. Each of three maximized 60-second 4K59.94 runs presented all 3,596 source pictures with zero decoder or video-output drops. The largest observed absolute audio-to-picture timing error across those runs was 35.6 ms. A held picture across multiple refreshes is counted separately from a missing source picture.

HDR10-to-SDR compositor conversion and HDR description acceptance and rejection were exercised on the same hardware with the panel in SDR. Verifying the physical HDR output signal, colour and frame pacing requires an HDR display. For a timing capture, `RUSTYFIN_WAYLAND_TRACE=1` enables the libmpv presentation records.
