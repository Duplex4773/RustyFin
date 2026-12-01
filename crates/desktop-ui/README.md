# RustyFin desktop UI

`rustyfin-desktop-ui` owns the GPUI application used by Windows and Linux, including sign-in, Discover, Browse, Search, Settings, title details, queues, the Episodes drawer and playback overlays. The UI owns image decoding, theme, icons, fonts, animations and keyboard focus. Core supplies the artwork cache policy, Browse pagination, Discover state and playback decisions. The root binary calls its public entry point on the main thread:

```rust
fn main() -> anyhow::Result<()> {
    rustyfin_desktop_ui::run(env!("CARGO_PKG_VERSION"))
}
```

Pass the host's actual build version. Settings and the Jellyfin client identity use that value. The Windows launcher also handles native diagnostic commands and embeds its executable resources.

## Adopt a desktop revision

In a RustyFin worktree, merge the handoff SHA and build from the workspace root. The launcher already depends on `rustyfin-desktop-ui = { path = "crates/desktop-ui" }`. Port outstanding host changes against `src/platform/linux` in this crate. Check any existing edits to the old screen paths against the corresponding shared screen before resolving merge conflicts.

For a separate Linux launcher, use a Git dependency with the full handoff SHA. Copy the root manifest's GPUI and gpui-pre patches into the consuming workspace. For a Git-based gpui-pre patch, point at the RustyFin repository and the same revision as the desktop crate. Cargo applies patches from the workspace root. Keep one Sonora GPUI revision in the resolved tree and commit the consumer lockfile. Package the root `assets/shaders` directory beside the executable as `shaders`, including its licenses, as the reference launcher's build script does.

## Playback fallback

For finite online video, RustyFin checks the selected edition’s codec, profile, chroma, bit depth and dimensions against the client’s hardware decoders. A definitive rejection requests one Jellyfin SDR stream before opening the original file. A supported or uncertain result tries hardware Direct Play. libmpv’s hardware decoder failure can still trigger the server fallback. HTTP errors follow normal playback recovery. Windows checks the D3D11 device’s decoder support before opening native Dolby Vision and can try mpv if Media Foundation cannot play that route. The UI reports playback once video is ready.

**Settings → Video playback → Video codecs** offers H.264 (default) and H.265 for Jellyfin transcodes. Both request AAC, SDR and MPEG-TS HLS. The MPEG-TS segments keep HEVC resume and seeking compatible with older mpv builds. The server must offer the selected codec and the client must decode the result in hardware. The AV1 and HEVC overrides can also request a transcode up front.

For online movies and episodes, **Player settings → Quality** offers **Original** and bitrate limits from 0.5 to 20 Mbps below the source bitrate when known. A limit requests an SDR transcode using the configured codec and keeps the current edition, tracks and playhead. The limit stays with the current title through track or edition changes and retries. Selecting **Original** clears it and applies the usual compatibility rules. If Jellyfin declines the requested limit, the current stream keeps playing.

The seekbar follows the renderer’s buffered ranges. mpv reserves a rewind allowance for seekable streams and uses temporary disk cache when the estimated forward and rewind data exceed the memory allowance. The native Windows media source retains roughly 45 seconds of recently queued packets and seeks to a cached keyframe when the requested position is covered. A seek outside the retained range fills from the new position.

## Hardware codec support

**Settings → Video playback → Supported codecs** displays driver-reported profiles by adapter and API. The per-video playback check uses Direct3D 11 and NVDEC on Windows and VA-API, NVDEC and Vulkan Video on Linux. It checks established AVC, HEVC and AV1 formats and treats incomplete metadata, unqueried paths and slow driver responses as uncertain. Definitive results are cached briefly.

## Linux host boundary

On Wayland, mpv owns the playback window, `gpu-next` renderer, frame clock and presentation swapchain. This keeps decoded frames on the GPU and avoids the per-frame OpenGL readback and host-driven EGL swap path. RustyFin still owns playback preparation, hardware-only decode policy, Jellyfin reporting, resume and progress, buffering, track and shader choices, and server fallback. The mpv OSC and native bindings provide mouse and keyboard controls; closing the video window returns to the shared GPUI library and saves progress. RustyFin continues polling the session without repainting the GPUI window behind the native video for every progress update.

X11 retains the embedded OpenGL/GPUI image adapter, including its software-renderer fallback. Windows retains its Direct3D child window, Media Foundation Dolby Vision route, WASAPI, Credential Manager and Narrator adapter. A future zero-copy texture import can bring Wayland video back under the shared GPUI OSD without reintroducing CPU readback or host swap timing.

For Dolby Vision, Linux requests the embedded `gpu-next` backend when libmpv exposes renderer selection (client API 2.7 or newer). Legacy OpenGL can use the HDR10 base of Profile 7 and the compatible HDR10, HLG or SDR base of Profile 8. Sources that need Dolby Vision reshaping, such as Profile 5, request an H.264 SDR stream from the owning Jellyfin account if the local renderer cannot handle them. This requires video transcoding and tone mapping on that server. Offline Dolby Vision that needs reshaping requires a compatible local renderer.

Linux uses XDG data and cache directories, Secret Service through `secret-tool`, and the target-specific GPUI backends for X11 and Wayland. The Linux owner also owns AT-SPI, controller input, media keys, audio endpoint enumeration and selecting the fullscreen output. The initial adapter does not implement those integrations. Keep credential values in the platform vault and use dummy accounts for shared screenshots.

When Audio passthrough is enabled, embedded mpv keeps encoded audio on outputs that accept it. If output setup rejects that bitstream, mpv retries the same selected track as PCM in the current playback session. The volume control returns when a PCM output opens. The Stereo preset still starts in PCM.

## Verify a handoff

```sh
cargo test --locked
cargo build --locked --bin rustyfin
cargo test --locked --manifest-path crates/core/Cargo.toml
cargo tree --locked -p rustyfin-desktop-ui --target x86_64-unknown-linux-gnu
```

Use a native Linux development environment with the Sonora GPUI X11 and Wayland build dependencies, EGL/OpenGL development libraries and a Vulkan-capable renderer. Playback needs `libmpv.so.2`; persisted sign-in needs an unlocked Secret Service collection.

1. Open the same Jellyfin fixture and profile on Windows and Linux. Match the client area's logical size, desktop scale, selected item, artwork and motion state.
2. Compare sign-in, Discover, Browse, Details, Settings and the playing and paused OSD. Check text wraps, poster bounds, focus rings, menus, font weight and missing icons at a windowed size and on a maximized 4K display. Allow minor glyph antialiasing and compositor shadow differences.
3. On real Wayland and X11 sessions, exercise pointer and keyboard navigation, scrolling, playback controls, seeking, track switching, fullscreen exit and progress after reopening. On Wayland, confirm the mpv-owned OSC and native keyboard bindings; on X11, confirm video remains aligned under the shared OSD. Verify credentials and downloads under a dedicated test profile.
4. Report the Git SHA, compositor, GPU, scale, logical and physical sizes, and which checks ran with software or hardware rendering. Record platform-specific failures separately from shared layout regressions.
