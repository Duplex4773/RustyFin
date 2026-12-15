# RustyFin desktop UI

`rustyfin-desktop-ui` owns the GPUI application used by Windows and Linux, including sign-in, Discover, Browse, Search, Settings, title details, queues, the Episodes drawer and playback overlays. The UI owns image decoding, theme, icons, fonts, animations and keyboard focus. Core supplies the artwork cache policy, Browse pagination, Discover state and playback decisions. The root binary calls its public entry point on the main thread:

```rust
fn main() -> anyhow::Result<()> {
    rustyfin_desktop_ui::run(env!("CARGO_PKG_VERSION"))
}
```

Pass the host's actual build version. Settings and the Jellyfin client identity use that value. The Windows launcher also handles native diagnostic commands and embeds its executable resources.

## App updates

Windows x64 exposes **Check for updates** under **Settings → App updates**. After finding a stable release, **Download and open installer** checks the GitHub asset's size and SHA-256. It verifies that Windows trusts the signatures on both the running app and the installer and that the signing certificates match. Setup opens interactively. For unsigned local builds or a signing certificate change, use the GitHub Releases link for manual installation. See the [shared updater contract](../core/README.md#github-releases-updater) for Linux integration.

## Collections

Open a box set to see its **Release timeline**. Select a card to change the preview, open **Cast & crew** on a card for credits or choose **Film spotlight** to browse a compact list beside the selected film. In smaller windows the list moves below the preview. RustyFin remembers the layout per profile.

**Play** or **Resume** starts the selected title. **Continue collection** starts at the first unwatched film in release order. Watch progress includes partially played films. Remaining time appears when the runtimes are known. Open a technical badge for format details.

## Discover and Details appearance

On desktop, hovering over a Top Pick shows the shared ranking reason when available. Changing Watch Later refreshes the owning profile's movie or series picks. [Shared recommendation API](../recommendations/ORCHESTRATOR.md)

**Settings → Appearance → Featured background** applies to Discover and the banners on movie, TV show and collection Details. It is saved per profile and included in settings backups. **OLED Black** is the default. **Artwork Halo** adds local colour while keeping a black perimeter. **Artwork Wash** blends colours across the banner. Each banner uses its own artwork. Both colour modes fall back to black when there is no usable artwork colour.

**Artwork colour intensity** adjusts Halo and Wash with **Subtle**, **Vivid** or **Bold** and is saved with the same profile. **Reduce motion** disables poster transitions, featured motion, season slides and playback menu motion.

**Adaptive light** extends colours from the banner edges into the first Discover shelf. **Live backdrops** slowly move a soft highlight across the artwork. Each has its own **Off** (default), **Subtle**, **Vivid** and **Bold** setting. Both work with any featured background. Reduce motion disables live highlights and leaves adaptive light available. Scrolling, playback and an inactive window pause the motion.

The Appearance page also controls OLED page backgrounds, artwork accents, shelf lighting, title logos, poster badges, reduced motion and playback dock blur. Existing profiles inherit their current appearance. Each switch is saved with the active profile and included in settings backups. Artwork accents use a 4.5:1 contrast floor for active indicators and return to white when no usable featured artwork is available.

The Settings gear opens **Appearance** over a blurred view of the current page. The tabs keep Playback categories grouped and put Settings backup under Profiles. **Backdrop blur** controls the Settings overlay independently of player dock blur. Drag the slider or focus it and use Left and Right. Existing profiles start at 7 px.

**Settings → Appearance → Background light** puts Waterline, Aurora, Beacon or Eclipse behind the desktop shelves. Profiles start with Waterline, Vivid intensity and Slow motion. Choose Subtle, Vivid or Bold for the light, or Off to remove it. Motion offers Still, Slow, Normal and Fast. Still keeps the colour. Reduce motion and system animation preferences take priority over the saved speed. OLED dark surfaces keep unlit areas black. The effect stays out of video, Gallery Mode and sign-in.

**Live preview** uses artwork already loaded in the library. Select a thumbnail or either arrow to change the sample without advancing Discover. **Compare** shows OLED Black with the light effects off. **Show changes** restores the selected look. Comparing leaves the profile untouched. **Preview motion** runs a 17-second sample of enabled motion effects when motion is allowed.

On wide screens, a short Continue Watching row puts the episode title and resume time beside the still. Selecting another season keeps the main resume point and shows the selected season’s opener or next playable episode separately. Missing posters use the title and year after artwork loading finishes.

Technical badges stay on the artwork when enabled. In Movies and Shows, ratings sit beside the year. Select a card’s format strip for the reported resolution, range and codec, or **Mixed formats** for a breakdown. Series group episodes by their actual combinations of resolution, range and codec. The Downloaded library counts completed local copies only. An empty offline library offers **Reconnect** or **Sign in again** and opens Profiles through **Switch server**.

**Gallery Mode** uses movie and series backdrops, posters and optional title logos. It can start manually or after two idle minutes on connected library pages. **Artwork then black** fades out after five minutes. Reduced motion uses direct cuts. The desktop view stores the original page, focus and fullscreen state when the gallery opens, and dismissing it returns to that view.

## Adopt a desktop revision

In a RustyFin worktree, merge the handoff SHA and build from the workspace root. The launcher already depends on `rustyfin-desktop-ui = { path = "crates/desktop-ui" }`. Port outstanding host changes against `src/platform/linux` in this crate. Check any existing edits to the old screen paths against the corresponding shared screen before resolving merge conflicts.

For a separate Linux launcher, use a Git dependency with the full handoff SHA. Copy the root manifest's GPUI and gpui-pre patches into the consuming workspace. For a Git-based gpui-pre patch, point at the RustyFin repository and the same revision as the desktop crate. Cargo applies patches from the workspace root. Keep one Sonora GPUI revision in the resolved tree and commit the consumer lockfile. Package the root `assets/shaders` directory beside the executable as `shaders`, including its licenses, as the reference launcher's build script does.

The desktop uses the [shared recovery and offline catalog APIs](../core/README.md#connection-recovery-and-offline-catalog) for both Windows and Linux. With the fixture, browse a movie and a season, open the player details badges, then switch from an unavailable address to a reachable one. Verify cached titles retain the correct owner and only a verified local copy is offered for offline playback.

The [shared workflow APIs](../core/README.md#download-activity-settings-and-artwork) supply download status and activity, settings backup validation and the palette for artwork-accented surfaces. The desktop stores the activity file in the existing profile location.

Windows and Linux use the shared [transfer, grouping, pairing and adjustment rules](../core/README.md#transfer-retries-downloaded-groups-and-pairing). The desktop schedules retries, owns its pairing UI and applies the saved playback values when reopening a renderer.

## Playback fallback

For finite online video, RustyFin checks the selected edition’s codec, profile, chroma, bit depth and dimensions against the client’s hardware decoders. A definitive rejection requests one Jellyfin SDR stream before opening the original file. A supported or uncertain result tries hardware Direct Play. libmpv’s hardware decoder failure can still trigger the server fallback. HTTP errors follow normal playback recovery. Windows checks the D3D11 device’s decoder support before opening native Dolby Vision and can try mpv if Media Foundation cannot play that route. The UI reports playback once video is ready.

**Settings → Video playback → Video quality → Jellyfin transcoding** offers H.264 (default) and H.265 for Jellyfin transcodes. Both request AAC, SDR and MPEG-TS HLS. The MPEG-TS segments keep HEVC resume and seeking compatible with older mpv builds. The server must offer the selected codec and the client must decode the result in hardware. The AV1 and HEVC overrides can also request a transcode up front.

**Transcode above display resolution** applies to finite Jellyfin video on Windows and Linux. It checks the selected edition before opening it and requests SDR video capped to the current display's physical width and height when either dimension is exceeded. The limit also applies when setting a playback bitrate. The display is sampled when preparing a stream. On **Downloads**, **Stream from Jellyfin** uses the downloaded edition and its saved resume point, with Jellyfin reporting for that stream. **Play** uses the local file.

**Settings → Video playback → Streaming and buffer → Maximum remote bitrate** applies to finite online video when Jellyfin identifies the connection as remote. It is saved per profile and defaults to **Unlimited**. Existing policy applies on the local network, when Jellyfin cannot classify the connection, and to downloaded files played offline. A confirmed remote cap also limits transcodes requested for hardware or display compatibility.

For online movies and episodes, **Player settings → Quality** offers bitrate limits from 0.5 to 20 Mbps below the source bitrate when known. A manual limit requests an SDR transcode using the configured codec and keeps the current edition, tracks and playhead. The limit stays with the current title through track or edition changes and retries. Select **Original** to clear the manual limit, or **Automatic** on a capped remote connection to let the remote setting decide. If Jellyfin declines the requested limit, the current stream keeps playing.

The seekbar follows the renderer’s buffered ranges. mpv reserves a rewind allowance for seekable streams and uses temporary disk cache when the estimated forward and rewind data exceed the memory allowance. The native Windows media source retains roughly 45 seconds of recently queued packets and seeks to a cached keyframe when the requested position is covered. A seek outside the retained range fills from the new position.

When switching a track or quality requires a new stream, the desktop prepares it while the current stream plays. If the replacement fails before it presents, the desktop reopens the previous request and restores the playhead, pause state and playback adjustments. A successful switch stops the previous Jellyfin reporting session before starting the replacement's session.

## Hardware codec support

**Settings → Video playback → Video quality → Supported codecs** displays driver-reported profiles by adapter and API. The per-video playback check uses Direct3D 11 and NVDEC on Windows and VA-API, NVDEC and Vulkan Video on Linux. It checks established AVC, HEVC and AV1 formats and treats incomplete metadata, unqueried paths and slow driver responses as uncertain. Definitive results are cached briefly.

## Linux host boundary

The preferred Linux path uses the [RustyFin libmpv build](../../vendor/mpv-wayland/README.md) to present VA-API decoder buffers directly through Wayland DMA-BUF. The compositor owns scaling and colour management. The player remains embedded below the GPUI controls. In Playback Info, look for **dmabuf-wayland · direct decoder buffers**. The presenter publishes the actual playback bounds and retires its Wayland surfaces before their GPUI parent closes.

X11, an ordinary system libmpv, unavailable compositor or decoder support, Dolby Vision reshaping, active shaders, and non-default mpv rendering overrides use the embedded fallback. On NVIDIA OpenGL it prefers direct NVDEC and can fall back to hardware copy-back. OpenGL or software rendering supplies an SDR image to GPUI. If the Wayland presenter fails during playback or the user enables a shader, RustyFin reopens the stream with its current position, tracks and pause state. Set `RUSTYFIN_PRESENTER=opengl` to compare the existing image path using the same library. Windows retains its Direct3D child window, Media Foundation Dolby Vision route, WASAPI, Credential Manager and Narrator adapter.

**Settings → Video playback → Video quality → Custom mpv settings** accepts supported `name=value` rendering, scaling and timing options, one per line. Lines starting with `#` are comments. Save to apply overrides to the next mpv video. The switch retains saved text when turned off, and overrides are kept in the local desktop profile separately from settings exports. RustyFin controls authenticated media, hardware-only video decoding, input and script loading. mpv validates the option values available in its installed build at playback startup. Specifying a custom spatial scaler takes precedence over the scaling quality preset.

RustyFin applies these settings inside its own player and selects the video output. Custom rendering options apply on the embedded OpenGL or software path, which does not use display timing feedback for mpv’s display-synced modes. When a profile still has the 0.1.34 Wayland Vulkan example saved, RustyFin skips its output and display-sync lines and applies any compatible overrides.

For Dolby Vision, Linux requests the embedded `gpu-next` backend when libmpv exposes renderer selection (client API 2.7 or newer). Legacy OpenGL can use the HDR10 base of Profile 7 and the compatible HDR10, HLG or SDR base of Profile 8. Sources that need Dolby Vision reshaping, such as Profile 5, request an H.264 SDR stream from the owning Jellyfin account if the local renderer cannot handle them. This requires video transcoding and tone mapping on that server. Offline Dolby Vision that needs reshaping requires a compatible local renderer.

Linux uses XDG data and cache directories, Secret Service through `secret-tool`, and the target-specific GPUI backends for X11 and Wayland. The Linux owner also owns AT-SPI, controller input, media keys, audio endpoint enumeration and selecting the fullscreen output. The initial adapter does not implement those integrations. Keep credential values in the platform vault and use dummy accounts for shared screenshots.

When Audio passthrough is enabled, embedded mpv keeps encoded audio on outputs that accept it. If output setup rejects that bitstream, mpv retries the same selected track as PCM in the current playback session. The volume control returns when a PCM output opens. The Stereo preset still starts in PCM.

On the Wayland DMA-BUF path, libmpv submits video and caption buffers independently of GPUI. It wakes GPUI when the first frame is available or when the parent window needs to commit a geometry change. The image fallback signals when a frame needs drawing. RustyFin continues polling and reporting progress on both paths.

### Isolate playback dock blur on Linux

Launch RustyFin with `RUSTYFIN_DOCK_BLUR=off` to omit the dock's backdrop blur. The dock keeps its fill, border, geometry and controls. The playback title and other overlays keep their own effects. Launch again with the variable unset to restore blur. For a timing comparison, keep the dock visible in both runs and use separate `GPUI_FRAME_STATS` files alongside the same mpv timing capture.

## Verify a handoff

```sh
cargo test --locked
cargo build --locked --bin rustyfin
cargo test --locked --manifest-path crates/core/Cargo.toml
cargo tree --locked -p rustyfin-desktop-ui --target x86_64-unknown-linux-gnu
```

Use a native Linux development environment with the Sonora GPUI X11 and Wayland build dependencies, EGL/OpenGL development libraries and a Vulkan-capable renderer. Build the [patched libmpv](../../vendor/mpv-wayland/README.md) for the preferred Wayland path. A system `libmpv.so.2` can run the image fallback. Persisted sign-in needs an unlocked Secret Service collection.

1. Open the same Jellyfin fixture and profile on Windows and Linux. Match the client area's logical size, desktop scale, selected item, artwork and motion state.
2. Compare sign-in, Discover, Browse, Details, Settings and the playing and paused OSD. Check text wraps, poster bounds, focus rings, menus, font weight and missing icons at a windowed size and on a maximized 4K display. Allow minor glyph antialiasing and compositor shadow differences.
3. On real Wayland and X11 sessions, exercise pointer and keyboard navigation, scrolling, video under the OSD, seeking, track switching, fullscreen exit and progress after reopening. Verify credentials and downloads under a dedicated test profile.
4. Report the Git SHA, compositor, GPU, scale, logical and physical sizes, and which checks ran with software or hardware rendering. Record platform-specific failures separately from shared layout regressions.
