<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/brand/waterline.png">
    <img src="assets/brand/waterline-on-light.png" alt="RustyFin" width="320">
  </picture>
</h1>

RustyFin is a Jellyfin player with Windows x64 as its primary target. Sign in with Quick Connect or your Jellyfin username and password, browse your libraries, and play the original media source. RustyFin reports playback progress to Jellyfin.

[Changelog](CHANGELOG.md) · [GitHub Releases](https://github.com/Duplex4773/RustyFin/releases) · [Contributing and publishing](CONTRIBUTING.md)

## Platforms

| Platform | Client | Development owner |
| --- | --- | --- |
| Windows x64 | Primary desktop client with a Windows installer, libmpv and native Media Foundation playback. | Main / Windows owns new shared features, the GPUI desktop UI and Windows integration. |
| Linux | Desktop client in development that builds the same GPUI UI crate with Linux playback and system integration. | Linux owns the Linux host, packaging and native desktop testing. |
| Android | Phone client in development that uses Jetpack Compose and shares the Rust Jellyfin core. | Android owns the phone UI, Rust bridge, APKs and device testing. |

Each platform releases on its own schedule. The implementation chats hand the GitHub publishing chat the exact commit and verification results. A release handoff also includes the versioned package and build instructions. See the [publishing handoff](CONTRIBUTING.md#github-publishing) for the required details.

On Linux, RustyFin prefers direct Wayland presentation on compatible systems when the RustyFin libmpv build is available. The video stays embedded below the player controls. [Linux playback and build requirements](crates/desktop-ui/README.md#linux-host-boundary)

On Windows and Linux, sign in at both Jellyfin addresses with the same user to access saved episodes on either connection. For downloads made before address linking, open the library once at the original address after upgrading.

On desktop, open **Settings → Appearance** to preview changes on your own artwork and adjust the blur behind Settings. Adaptive lighting and live backdrop highlights have separate strengths. Both are off by default. **Compare** shows the artwork with both effects off and an OLED Black background. [Desktop appearance options](crates/desktop-ui/README.md#discover-and-details-appearance)

Windows and Linux share the [GPUI desktop UI](crates/desktop-ui/README.md). The [Rust core](crates/core/README.md) provides the catalog, Discover feed state, account routing, offline state and playback session rules. The [shared libmpv client](crates/mpv/README.md) handles embedded track selection, render bindings and shader diagnostics. Each host owns its display, audio devices, credentials and playback surface.

## Windows installer

Run `RustyFin-<version>-windows-x64-setup.exe` to install RustyFin for your Windows account. Setup adds a Start menu shortcut and offers a desktop shortcut. Run a newer installer to upgrade in place. Uninstall through **Settings → Apps → Installed apps**. Your profiles, artwork cache and sign-in data are stored separately from the installed files.

Open **Settings → App updates** in the Windows x64 client to check GitHub for a newer stable release. From a signed release, RustyFin verifies the download and opens the installer for confirmation.

The retail Windows installer requires the [Microsoft Visual C++ Redistributable for x64](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist) at version 14.51.36247.0 or newer. Setup checks the system runtime before installing or upgrading the app.

The installer includes libmpv, the Windows Media Foundation backend, FFmpeg, Visual C++ runtime files and shaders for offline installation. The mpv build needs the Vulkan runtime supplied by your graphics driver. Windows N editions also need the Media Feature Pack for Media Foundation playback.

## Run

Install rustup with the x64 MSVC target, the Visual Studio C++ build tools and a Windows SDK. The repository pins Rust 1.100.0 in `rust-toolchain.toml`. From the project directory in PowerShell, run

```powershell
.\scripts\Build.ps1 -Configuration Debug
.\scripts\Get-Mpv.ps1
.\scripts\Get-NativeMedia.ps1
.\target\debug\rustyfin.exe
```

The dependency scripts install libmpv and build the x64 C++/WinRT Media Foundation source against a pinned FFmpeg development package. Both downloads are SHA-256 verified. Keep the `media` and `shaders` directories beside `rustyfin.exe`. For an optimized build, run `.\scripts\Build.ps1` and pass `-OutputDirectory .\target\release` to both dependency scripts.

To package that release, install Inno Setup 6.3 or newer and run `.\scripts\Build-Installer.ps1`. The installer is written to `target\installer` and takes its version from the release executable. Packaging an existing build keeps its build number.

## Build versions

Main / Windows sets the shared three-part version in `VERSION`. Regular Windows, Linux and Android builds from that shared source all use it. If Linux or Android needs a platform hotfix on that source, its build adds a fourth component. The first Android hotfix on `0.1.13` is `0.1.13.1`, and Linux has its own counter.

Every fix applied to Main / Windows advances the shared patch number by one, including Windows-only fixes. Run `.\scripts\Build.ps1 -NextPatch` when preparing the fix and commit the updated `VERSION` with it. The script records the new base after a successful build and executable version check. Use `-Version <new-base>` for a deliberate milestone. Regular rebuilds use the recorded version. The desktop app shows its version in Settings and reports it with `rustyfin --version`. See the [publishing handoff](CONTRIBUTING.md#github-publishing) for hotfix builds.

The UI and widgets in the [shared GPUI desktop crate](crates/desktop-ui/README.md) use one renderer. Cargo locks the Sonora GPUI revision, and the vendored GPUI Component 0.11.0 preserves font letter spacing when rendering input gutters. The vendored Windows backend from that revision draws the GPUI overlay above native video child windows. [Sonora GPUI source](https://github.com/sonorahq/gpui/tree/848bff5841bcd87266adf68d297c18d2000e4321)

Choose **Use username and password** to sign in directly. For Quick Connect, choose **Get pairing code** and enter the code in a signed-in Jellyfin client. If the server has disabled Quick Connect, RustyFin opens the password form automatically. [Jellyfin Quick Connect](https://jellyfin.org/docs/general/server/quick-connect/)

On Windows, Linux and Android, enter the Jellyfin address reachable from your device. For internet access, use the server’s HTTPS address, including its base path if configured. For example, `https://media.example.com/jellyfin`. When adding a home and a remote address, use **Add connection** to save both. Jellyfin must permit remote access for the account. [Jellyfin networking](https://jellyfin.org/docs/general/post-install/networking/)

Windows and Linux use the [shared Rust policies](crates/core/README.md#shared-policies) for connection recovery, offline browsing, verified downloads and playback details. The Android bridge uses the same shared APIs. Common rules also cover queued download retries, the Downloaded Library, pairing expiry and playback adjustments.

Shared [download, artwork and settings APIs](crates/core/README.md#download-activity-settings-and-artwork) provide consistent activity and portable backups. Settings imports retain the receiving device's local download, display and audio choices.

## Playback

On Windows and Linux, **Settings → Video playback → Streaming and buffer → Maximum remote bitrate** limits online video on connections Jellyfin identifies as remote. The default is **Unlimited**. A source over the limit uses a Jellyfin transcode at or below the selected rate. Local network playback keeps its existing quality settings. A reverse proxy should forward the client IP to Jellyfin so the server can classify the connection. [Jellyfin reverse proxy configuration](https://jellyfin.org/docs/general/post-install/networking/reverse-proxy/)

Choose **Standard**, **High** or **Ultra High** under **Settings → Video playback → Video quality → mpv scaling**. The panel lists the exact filter overrides and the current Windows display depth. A new preset takes effect with the next video. Selecting a shader or RTX Video Super Resolution suspends the overrides, and choosing **Off** restores them immediately. The player’s **Performance overlay** shows the preset status and the dither depth used during playback.

On Windows, enable **Automatically apply RTX Video HDR** in **Settings → Playback → Video quality** to enhance SDR video on an HDR display. The switch is off by default and saved per profile. It works independently of RTX Video Super Resolution and can run alongside it. In the player’s **Shaders** menu, toggle **RTX Video HDR** for the current video. The next video starts with the profile setting. Open the playback badges to see whether RTX Video HDR is active. Native HDR and Dolby Vision keep their existing playback routes.

During mpv video playback, open **Playback Settings → Shaders** to switch presets or turn them **Off**. Changes apply to the current video and the selected preset follows your profile. **Add shader file…** accepts a local mpv `.glsl` or `.hook` file and keeps a reference to that path. Upscalers run when the displayed video exceeds the source size by the amount specified by each shader. The first use of a preset can take time while the GPU driver compiles it. Native Dolby Vision playback uses the Windows renderer.

Start with **FSRCNNX 8** for live action. Try **FSRCNNX 16** on clean footage if your GPU can sustain the frame rate, or **RAVU Lite AR** to limit ringing around edges. **ArtCNN C4F16 DS** denoises and sharpens as it upscales, which can help compressed sources and can soften intentional film grain. For animation, try **ArtCNN C4F16**, **C4F32** or **Anime4K ×2**. [Bundled shader sources and licenses](assets/shaders/README.md)

| Source | Playback path |
| --- | --- |
| SDR, HDR10, HDR10+ or HLG | Embedded libmpv |
| Dolby Vision on a compatible HDR display | Windows Media Foundation with **Use Windows Dolby Vision output** enabled, or mpv rendering with the setting off |
| HDR or Dolby Vision on an active SDR display | Embedded libmpv with SDR tone mapping |
| Profile 7 MEL, with compatibility enabled | Local adaptation to Profile 8.1 and the Windows Dolby renderer |
| Profile 7 FEL | mpv enhancement-layer reconstruction, with HDR10 base-layer fallback |
| Profile 7 MEL with metadata disabled | HDR10 base layer via embedded libmpv |
| Unsupported Dolby profile or unverified Dolby output while HDR is active | Playback stops and the library shows the reason |

For ordinary HDR playback, mpv negotiates the output colour space with the active display. Its video surface sits beneath a transparent GPUI control layer. An HDR10+ source can play in HDR10 on Windows. The format strip identifies the source, while the display’s signal information identifies the output.

When Windows reports SDR on the playback display, RustyFin uses mpv to tone-map HDR and supported Dolby Vision sources to SDR. Profile 7 FEL reconstruction works with tone mapping. A brief player notice identifies the conversion and mentions Windows HDR when the display supports it.

RustyFin prefers hardware-decoded Direct Play on Windows and Linux. For an online movie or episode, it can request one Jellyfin SDR transcode when the hardware compatibility check rules out the selected video, Jellyfin declines Direct Play, or the client cannot decode or render the original. **Settings → Video playback → Video quality → Jellyfin transcoding** offers H.264 (default) or H.265 for the transcode, both with AAC. The AV1 and HEVC overrides can request transcoding up front. The desktop mpv player requires hardware decoding on both paths. **Playback Settings → Quality** and the Performance overlay identify the active stream. [Desktop playback fallback](crates/desktop-ui/README.md#playback-fallback)

For native Dolby Vision playback, Windows provides the seekable input stream. A client-side media source demuxes it and feeds the original compressed video and timestamps to the Windows decoder and Dolby renderer. It checks the file's Dolby configuration, obtains the renderer profile and decoder attributes from the Windows MP4 demuxer using one compressed picture in memory, and verifies the selected Media Engine stream.

For single-track HEVC Profile 7 remuxes, RustyFin inspects the enhancement-layer metadata before playback. mpv reconstructs FEL by default and retries with the HDR10 base layer if reconstruction fails. Windows playback converts MEL to Profile 8.1 when **Use Windows Dolby Vision output** and **Use Dolby Vision metadata for Profile 7 MEL** are enabled. If Windows encounters FEL during that conversion, RustyFin switches to mpv at the current position. [Dolby Vision profiles](https://ott.dolby.com/OnDelKits/Dolby_Vision_Online_Delivery_Kit/v1/Documentation/Specs/Visio_Profiles/help_files/topics/c_dovi_profiles.html) · [mpv FEL support](https://github.com/mpv-player/mpv/pull/17932)

Audio follows the selected Windows multimedia output. For AC-3, E-AC-3, TrueHD, DTS and DTS-HD, the Dolby Vision path checks the selected digital output for the track's encoded format and opens it in WASAPI exclusive mode. **Audio bitstream** indicates that RustyFin has reserved the output for the original encoded audio. An Atmos-capable receiver can render the objects carried in E-AC-3 or TrueHD. For headphones, speakers, an unsupported format or a busy exclusive endpoint, RustyFin decodes the selected track locally to PCM and mixes it to the available channel layout. **PCM 2 ch** indicates stereo. Conventional PCM downmixing discards Atmos object positioning. The video and audio use the original file and presentation timestamps on both paths. The ordinary mpv playback path also enables WASAPI passthrough with PCM fallback.

Windows owns Dolby Vision video decoding, processing and presentation. Dolby and Windows can perform display mapping. The in-video Dolby indicator identifies player-side processing. The display's input information describes the signal it receives. [Microsoft HDR settings](https://support.microsoft.com/en-us/windows/hardware/display-graphics/hdr-settings-in-windows)

Open **Settings → Playback display** in RustyFin to see the monitor name, the Windows HDR preference and the active color mode. The HDR button changes the preference for the displayed monitor. After a playback failure, the retry button reopens the source at its saved position.

The output check follows the monitor containing the playback window. It accepts an active Dolby Vision low-latency wire format, or active PQ HDR on a monitor that explicitly identifies HDR as its special Dolby Vision mode. That second configuration can report HDR10 as its wire format. A standard HDR10 display alone does not qualify. [Windows display wire formats](https://learn.microsoft.com/en-us/uwp/api/windows.devices.display.core.displaywireformathdrmetadata) · [Dolby Vision in HDR mode](https://learn.microsoft.com/en-us/uwp/api/windows.devices.display.displaymonitor.isdolbyvisionsupportedinhdrmode)

## Using RustyFin

- **Top navigation** keeps Home, Favourites, Collections and your Jellyfin libraries within reach while browsing. On smaller windows, additional libraries move into **More**, alongside All libraries, Explore and Live TV. Search, Downloads, Settings and Profiles are on the right.
- **Discover** features movies and series. A series with an episode in progress opens its Details page. Hover over a Top Pick for its recommendation reason when available. Unwatched favourites and Watch Later titles are eligible. Select a Continue Watching card to play it. Open its **More** menu with the mouse, Shift+F10 or controller X for title details, the series, watched status or **Play from beginning**. Scroll down for Recently Added TV and Recently Added Movies. If a server or feed fails to refresh, Home keeps the titles already loaded and offers a retry.
- **Gallery Mode** under **Settings → Appearance** cycles full-screen movie and TV artwork with title logos and metadata. Start it immediately or enable it after two idle minutes while browsing. **Artwork then black** fades to black after five minutes. Move the pointer, click or press a key to return to the same view.
- **Collections** shows box sets with layered covers and watch progress. Select a title on the **Release timeline** to preview it or switch to **Film spotlight** for a compact list. **Details** opens the selected title. **Start collection** and **Continue collection** play unwatched films in release order and use the saved position when available.
- **Featured on Discover** in **Settings → Customise Home** controls the banner for the active profile. Enable any combination of **For You**, **Recently Added** and **Current Mix**. The banner takes turns between the selected sources and shows up to six distinct titles. Turn all three off to hide it. For You can favour selected genres and 4K HDR Blu-ray editions. Open the banner’s **⋯** menu, press Shift+F10 or use controller X to hide a title or ask for more like it. Use **Undo** on Discover or manage your feedback in Customise Home.
- **Poster gallery** beside **Poster size** adds a preview to wide movie and TV libraries. Hover over a poster or move the selection with the arrow keys to preview it. Selecting a movie or show still opens Details. The profile remembers this choice and the grid returns to its compact layout when space is limited.
- **Search** opens with `/` and remembers recent searches for each profile. On wide windows, move through the results to preview the selected title, then use **Play**, **Resume** or **Details**. Smaller windows show the best match above the result grid. Back returns to the same query and selected result. Choose **Clear history** on the empty search screen to remove recent searches.
- **Series details** show the episode to resume or play next, its still and how much time is left. Press Enter to play it. Press Down to browse seasons, Left or Right to switch seasons, and Down again to choose an episode. Browsing another season keeps the main Resume action on your unfinished episode.
- **Details theme media** in Settings lets you independently enable theme songs and silent video backdrops supplied by Jellyfin. Each stops when you leave movie or series Details or start playback.
- **Automatic downloads** on Series Details can remove a finished automatic copy after its replacement is ready. This is off by default for each series. Choose **Keep offline** in Downloads to pin an automatic copy. Copies saved manually or before automatic download tracking are kept.
- **Automatic quality** can step down once when a confirmed remote Jellyfin stream buffers for six seconds within a 30-second window. The new stream keeps the position, edition and tracks and respects the remote bitrate cap. Local playback and manually selected quality retain their existing behavior.
- **Resume rewind** under **Settings → Video playback** can replay 5, 10, or 15 seconds of a resumed video, including offline. Your saved position is kept until playback catches up or you seek manually.
- **Download quality** is available under **More → Download** for individual movies and episodes. Original saves the source file. 1080p and 720p request a smaller MP4 with AAC audio and show an estimated size. Set **Settings → Downloads → Download codec** to H.265 (default) or H.264 for new conversions. Original supports byte-range resume. Interrupted conversions restart from the beginning when resumed.
- **Download destination** under **Settings → Downloads** lets each desktop profile choose a folder or another drive for new media downloads. RustyFin creates a **RustyFin Downloads** subfolder. Existing downloads stay in their original folders and **Use default folder** restores app storage for new downloads.

- **Movie details** show the edition and format beside Play. Use the version picker to compare format badges, bitrates and completed downloads before starting playback. The display guidance is an estimate. RustyFin checks the selected file and current display when playback starts. Open **More** for tracks, chapters, downloads, watched status and metadata editing. Select a cast portrait to explore that person's titles, or a trailer to open its details.
- Movie and show pages have **Thumbs up**, **Thumbs down** and a **Favourite** heart beside **More**. Select the active thumb again to clear your vote. Jellyfin saves it to your account, and RustyFin uses it to personalise Discover. To use Jellyfin’s **Because You Watched** shelf, turn off **Use RustyFin recommendations** in **Settings → Customise Home**.
- **More like this** shows recommendations from the current Jellyfin server beneath the title details. Select a poster to open it, or use the arrows to see more. Episode pages use their series for recommendations.
- **Chapters** in the video controls opens a strip of previews on supported titles. Select a chapter or use the arrow keys and Enter to jump there. RustyFin uses Jellyfin chapter images, then trickplay frames for the playing version, and finally numbered cards when no images are available.
- **Playback options** changes tracks while a title is playing, selects a chapter or speed, manages the queue, and sets the sleep timer. The skip button appears during Jellyfin intro or credit segments. When another episode is available, the credits card offers **Play next** and **Watch credits**. Watch credits keeps the current episode playing through the end and cancels autoplay for that episode. Use Settings to enable automatic skipping or fullscreen refresh-rate matching. Refresh matching selects an advertised mode for the playback display at the existing resolution and restores the previous rate when leaving fullscreen. Native Dolby Vision playback reads embedded SubRip, Matroska WebVTT and MP4 timed text directly from the playing file. External text tracks and other supported text formats load from Jellyfin.
- **Music** supports albums, artists, Instant Mix and synchronized lyrics when supplied by Jellyfin. Choose **Back to library** in Now Playing to keep the mini-player active. Windows media controls expose the title, play, pause, stop, restart and queue advance when available.
- **Downloads** saves the original version and selected local-playback subtitle sidecar when needed. Pause or resume transfers here. Completed items play without reaching the server. RustyFin syncs offline progress when the server becomes available. A series page can queue the next three or five unwatched episodes and include specials. Rules run while RustyFin is open.
- **Offline browsing** keeps recently browsed library pages and Details on this device for each desktop profile. Open **More → Downloaded library** to browse saved movies and shows as posters and play or resume them when Jellyfin is unreachable. Download icons identify available copies, and dimmed titles remain browsable. **Continue offline** lets you resume a partially watched movie or episode from your saved position once the download is complete. **Ready to watch** groups saved episodes by series. The navigation download icon shows active transfers, speed and completed activity. **Clear history** leaves the files in your library.
- **Live TV** opens the channels, favorites, program guide, scheduled recordings and series rules for the selected server. Recording requires a configured Jellyfin DVR and suitable account permissions.
- **Settings** manages saved profiles, playback shortcuts and settings files. **Find local servers** on the connection screen discovers Jellyfin on the LAN. Switch on **Discover and search all servers** to combine results from saved servers.
- **Services** in Settings connects Seerr with its server URL and API key. Explore can request an entire show or selected seasons and choose a 4K destination. AniList offers public anime discovery and search. To manage a watchlist, ratings or watched progress, connect your own AniList PIN application in Settings. Register its redirect URL as https://anilist.co/api/v2/oauth/pin, authorize the application, then paste the returned token into RustyFin. Automatic completion sync is opt-in and uses matching catalog IDs. An MDBList key enables ratings on matching movie and series pages. Discord activity sharing uses the desktop client and a Discord application ID you supply. Connect each service on the profile that will use it.

Account tokens and service keys are stored in Windows Credential Manager. New installations store downloads, track choices and preferences under `%LOCALAPPDATA%\RustyFin`. Upgrades reuse the existing `%LOCALAPPDATA%\RustFin` directory and sign-in. Settings exports contain playback and navigation preferences. The [feature comparison](FEATURES.md) records the scope and remaining Plezy features.

## Default controls

| Where | Controls |
| --- | --- |
| Browse | Scroll through the library continuously. Arrow keys move between posters. Page Up and Page Down move one screen, and Home and End jump to the ends. When sorting by title, select a letter on the right or type it to jump. On a controller, move right from the last column to enter the alphabet rail, choose a letter with the D-pad, and press A. Enter opens a title. Back returns to its poster. The slash key opens Search. Tab and Shift+Tab move between buttons. |
| Playback | Space or Enter pauses and resumes. Left and Right seek ten seconds. Up and Down adjust volume. T previews a seek. Left and Right move the preview, Enter seeks, and Escape cancels. M toggles mute, O opens playback options, and the square brackets adjust mpv zoom. F or F11 switches fullscreen. Escape leaves fullscreen or returns to the title. |
| DualSense on Windows | Connect the controller to Windows over Bluetooth and focus RustyFin. Use the D-pad or left stick to navigate, Cross to select, Circle to go back and L1/R1 to step through controls. Square, Triangle and Options use the X, Y and Start actions below. |
| XInput controller | D-pad or left stick navigates, A selects, B goes back and shoulders move focus. In Search, A opens the on-screen keyboard, X deletes and Start submits. In Settings, the D-pad moves between controls and B returns focus to the setting you opened. During playback, Y opens settings and X previews a seek. |

On Windows, tilt the right stick up or down to scroll. A larger tilt scrolls faster, and releasing the stick stops it. This works with native DualSense, XInput controllers and other gamepads that expose a mapped right stick through Windows Gaming Input.

On Windows, a controller notification offers a button guide. Choose **Dismiss** to hide it for that controller layout on the current profile. While browsing, press **Create** on DualSense or **View** on Xbox to reopen the guide. You can also compare both layouts in **Settings → Playback → Controls**.

## Check a Dolby Vision setup

Install Dolby Vision Extensions and the decoder required by the source, such as HEVC Video Extensions. Select the playback monitor in Windows **Settings → System → Display → HDR** and enable Dolby Vision mode when offered.

```powershell
.\target\debug\rustyfin.exe --diagnostics
.\target\debug\rustyfin.exe --diagnostics "C:\Media\sample.mp4"
.\target\debug\rustyfin.exe --probe-output "C:\Media\sample.mp4"
```

Use `--probe-mel FILE` to inspect the native 8.1 descriptor for a Profile 7 MEL source, or `--probe-mel-output FILE` to run the native rendering test for that source.

The first command reports installed renderer profiles and the primary display state. Adding a file checks which profile Windows sees on its selected streams. The output probe runs a short sample through RustyFin's local media source with muted PCM audio. It reports the output channel count, native renderer frame count and display state. HDMI bitstream output is reserved for normal playback. Jellyfin publishes profile 5 and other sample files. [Jellyfin test videos](https://repo.jellyfin.org/test-videos/)
