# RustyFin libmpv for Wayland

The embedded presenter patch makes mpv's `dmabuf-wayland` output embeddable below RustyFin's GPUI controls. It exports `mpv_rustyfin_wayland_host_v2`. The patch is the exact source change from upstream mpv v0.42.0 (`b0841e8c4d156b8403dc1876c4cbd9011eb583f3`) to the CachyOS handoff (`3deba9010b19ff583cef34e7198d673739e15141`, tree `c32de29996d334b4c643f6a5b81da4d5efea86f9`). Upstream and the patches retain their mpv licensing. See [Copyright](Copyright), [GPL](LICENSE.GPL) and [LGPL](LICENSE.LGPL).

The follow-up patch checks for linux-dmabuf v4, a subcompositor and shared memory before assigning hosted surface roles. On later failures, it tears down the subtitle, video and host subsurface roles before destroying their surfaces. This keeps the shared Wayland connection available for the embedded fallback. The pacing patch acquires the next VA-API surface during composition and maintains two FIFO callback slots. The raw-buffer output skips enhancement-layer decoding that it cannot composite. For high-frame-rate display-resampled playback, the audio controller uses each presented picture’s media PTS and compositor timestamp. It samples the projected picture and audio clocks together once per fresh compositor presentation, with a two-refresh age limit. The resampler absorbs small errors. A corrective drop or repeat requires a fresh sample that confirms the filtered phase and is limited to one refresh. The build recipe verifies the final source tree `d9b1911ad6db06abbe1c306e22da8335be34b73b`.

## Build and load

On Linux, use Git, Meson, Ninja, binutils and the [mpv development dependencies](https://github.com/mpv-player/mpv/blob/b0841e8c4d156b8403dc1876c4cbd9011eb583f3/README.md#compilation), including FFmpeg, Wayland, wayland-protocols, libdrm and VA-API. The laptop run used wayland-protocols 1.50. Build with the distribution or sandbox toolchain you use for the app package.

```sh
cargo build --locked --release -p rustyfin
bash vendor/mpv-wayland/build.sh target/release
./target/release/rustyfin
```

The recipe requires Wayland EGL and verifies the patched Git tree plus the exported host and shader interfaces before copying the library. The Linux tarball build invokes the same recipe. For a separate packaging layout, set `RUSTYFIN_WAYLAND_MPV` to an absolute path to the trusted package's patched library or place it beside the executable as `libmpv-rustyfin.so.2`. The system `libmpv.so.2` is still discovered when a bundled library is unavailable.

## Check the presenter

With default scaling and shaders off, verify **dmabuf-wayland · direct decoder buffers** in Playback Info on compatible Wayland hardware. Pause on a subtitle, enter and leave fullscreen, then seek beyond the cue. Select a shader while paused and check that playback opens at the same position with the same tracks. Try the ordinary image path with `RUSTYFIN_PRESENTER=opengl`. To check automatic fallback, leave that variable unset and use a Wayland compositor without linux-dmabuf, such as Labwc with its headless Pixman renderer. Starting video should leave the window usable and try the image renderer. With `WAYLAND_DEBUG=client`, check that the presenter creates no hosted subsurface roles in this case and that the display reports no protocol error.

The pacing handoff covered Intel HD 630 VA-API and KDE KWin on a 1920×1080 SDR panel at 60.02 Hz. Each of three maximized 60-second 4K59.94 runs presented all 3,596 source pictures with zero decoder or video-output drops. The largest observed absolute audio-to-picture timing error across those runs was 35.6 ms. A held picture across multiple refreshes is counted separately from a missing source picture.

HDR10-to-SDR compositor conversion and HDR description acceptance and rejection were exercised on the same hardware with the panel in SDR. Verifying the physical HDR output signal, colour and frame pacing requires an HDR display. For a timing capture, `RUSTYFIN_WAYLAND_TRACE=1` enables the libmpv presentation records.

## Shaders on the hosted surface

`RUSTYFIN_PRESENTER=wayland-shaders` enables the hosted `gpu-next` Wayland EGL renderer when a shader is selected. On the standard scaling setting, selecting a shader opens this renderer in the same GPUI window at the current position. Switching among shaders updates the active renderer directly. Selecting Off returns to direct decoder-buffer presentation. The shader route uses mpv's fast scaling profile and an SDR render target, including for HDR sources. Hardware decoding feeds the shaders, and EGL submits the shaded output to Wayland as a DMA-BUF. The route requires Wayland FIFO and presentation feedback. The ordinary embedded player remains available on initialization or hardware-decoder failure.

With both RustyFin overrides unset, the updated library tries to select a single CUDA-capable EGL device for the video surface when a shader is selected. It requires the explicit-device EGL interface and tests buffer import on a temporary Wayland connection before using the window's connection. The video renderer uses native NVDEC interop. Unsupported, ambiguous or rejected automatic routes use the embedded player. The automatic route has its own `mpv_rustyfin_wayland_shader_auto_v1` capability marker. Older bundled or system libmpv builds can still use their existing routes.

Set `RUSTYFIN_PRESENTER=opengl` to force the embedded player. `RUSTYFIN_PRESENTER=wayland-shaders` retains manual selection, with VA-API by default and NVDEC when requested. The existing NVDEC launch profile still works. Build libmpv with the FFmpeg `ffnvcodec` headers and provide the NVIDIA EGL and Wayland driver libraries for CUDA interop.

```sh
env -u RUSTYFIN_PRESENTER RUSTYFIN_WAYLAND_SHADER_HWDEC=nvdec \
__NV_PRIME_RENDER_OFFLOAD=1 __GLX_VENDOR_LIBRARY_NAME=nvidia \
__EGL_VENDOR_LIBRARY_FILENAMES=/usr/share/glvnd/egl_vendor.d/10_nvidia.json \
./target/release/rustyfin
```

The hosted shader marker is `mpv_rustyfin_wayland_shader_v1`. Confirm **Wayland DMA-BUF · GPU shaders** in Playback Info and check that a shader pass executes at the source-to-output scale. In the physical KWin SDR test, native NVDEC and NVIDIA rendering presented all 3,596 source pictures in separate 60-second 4K59.94 Sharpen and Soften runs. Absolute A/V p95 was 85.09 ms with Sharpen and 8.24 ms with Soften. Intel VA-API with Intel shader rendering missed most frames in the same scene. Record the decoder, rendering GPU, output geometry, unique presentations and A/V error when evaluating a configuration.
