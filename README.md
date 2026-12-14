<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/brand/waterline.png">
    <img src="assets/brand/waterline-on-light.png" alt="RustyFin" width="320">
  </picture>
</h1>

RustyFin is a Jellyfin player for Windows, Linux and Android. Watch movies and shows from your server, listen to music or catch live TV.

Start an episode on your desktop and pick it up on your phone. If you take a few episodes with you offline, RustyFin saves your place and syncs it with Jellyfin when you reconnect.

[Downloads](https://github.com/Duplex4773/RustyFin/releases) · [What’s new](CHANGELOG.md) · [Keyboard and controller shortcuts](#default-controls) · [Playback](#playback) · [Build from source](#build-from-source)

## Get started

You’ll need a Jellyfin server address and an account on that server. Windows x64 is the primary desktop version. Linux and Android are in development. Each platform has its own release schedule, so check the files attached to the release for your device.

### Windows installer

1. Install or update the [Microsoft Visual C++ Redistributable for x64](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist). The retail installer checks for version `14.51.36247.0` or newer before installing or upgrading.
2. Download `RustyFin-<version>-windows-x64-setup.exe` from [GitHub Releases](https://github.com/Duplex4773/RustyFin/releases) and run it. Setup installs RustyFin for your Windows account and offers a desktop shortcut.
3. Open RustyFin from the Start menu. The installer includes libmpv, FFmpeg, the Media Foundation playback components and shaders. Your graphics driver supplies the Vulkan runtime. Windows N editions also need the Media Feature Pack for Media Foundation playback.

To update, open **Settings → App updates** or run a newer installer. On a signed release, RustyFin checks for stable updates, verifies the download and opens Setup for you to confirm. You can uninstall RustyFin under **Windows Settings → Apps → Installed apps**. Profiles, cached artwork and sign-in data live separately from the program files.

### Linux and Android

The Linux app shares the Windows desktop layout. It supports Wayland and X11. On compatible Wayland systems, RustyFin’s build of libmpv can present video directly beneath the player controls. See the [Linux build and playback requirements](crates/desktop-ui/README.md#linux-host-boundary).

The Android app has a phone layout with touch controls. The [Android guide](android/README.md) covers installation, gestures, Google Cast and native HDR playback.

### Connect to Jellyfin

Enter your server address or choose **Find local servers** on your home network. Include the base path if your server uses one, for example `https://media.example.com/jellyfin`.

- **Quick Connect** — Choose **Get pairing code**, then enter the code in a Jellyfin client where you’re already signed in. [Quick Connect help](https://jellyfin.org/docs/general/server/quick-connect/)
- **Password** — Choose **Use username and password**. RustyFin opens this form automatically if your server has disabled Quick Connect.

If you use one address at home and another when you’re away, choose **Add connection** and sign in at both with the same Jellyfin account. Use HTTPS for the remote address and make sure your account has remote access. For older downloads, open the library once at the original address after upgrading so RustyFin can link the saved files. [Jellyfin networking](https://jellyfin.org/docs/general/post-install/networking/)

## Using RustyFin

The steps below follow the desktop app. Your libraries sit across the top of the window. If a tab doesn’t fit, look under **More**, alongside **All libraries**, **Explore** and **Live TV**. Search, Downloads, Settings and Profiles are on the right.

### Find something to watch

**Discover** opens with featured movies and series. Select a series to see its details, or pick an episode in **Continue Watching** to resume it straight away. To start over, open the card’s **⋯** menu and choose **Play from beginning**. You can also open that menu with `Shift+F10` or the controller’s X button. It includes shortcuts to the title, series and watched status.

Hover over a **Top Pick** to see why it was suggested. Unwatched favourites and titles on **Watch Later** can appear here too. Scroll down for **Recently Added TV** and **Recently Added Movies**. If a refresh fails, you can keep browsing the titles already on screen while you retry.

Press `/` to **Search**. Select the best match’s artwork for details, or use **Play** or **Resume**. Back takes you to the same query and result. Recent searches belong to the current profile. To remove them, clear the search box and choose **Clear history**. To search across servers, enable **Discover and search all servers** in Settings.

### Movies, series and collections

- **Movies** show the edition and format beside Play. Choose an edition, browse chapter previews or open **More** for tracks, downloads, watched status and metadata editing. Select a cast portrait to see more of that person’s work, or a trailer to open its details.
- **Series** show the episode you’re watching, your resume time and how much is left. Press `Enter` to play, or `Down` to browse seasons. Use `Left` and `Right` to switch seasons, then `Down` to choose an episode. You can browse ahead without losing your spot on the main Resume button.
- **Collections** arrange films by release date with artwork, runtime, ratings and a synopsis when available. Open **Cast & crew** for credits. **Start collection** and **Continue collection** play unwatched films in order and use your saved position.

To find similar titles on the same server, browse **More like this**. On an episode page, suggestions come from the series.

### Make Discover your own

Use the thumbs beside **More** to rate a movie or series. Select the same thumb again to clear your vote. Jellyfin saves your rating and RustyFin uses it for recommendations. The heart adds a favourite. If you prefer Jellyfin’s **Because You Watched** shelf, turn off **Use RustyFin recommendations** in **Settings → Customise Home**.

In the same menu, **Featured on Discover** lets you mix **For You**, **Recently Added** and **Current Mix**. The banner rotates through up to six different titles. Turn off all three to hide it. You can prioritise genres and 4K HDR Blu-ray editions in **For You**. Open the banner’s **⋯** menu to hide a title or ask for more like it. Choose **Undo** on Discover or revisit your feedback in **Customise Home**.

### Artwork and idle screens

Under **Settings → Appearance**, preview **OLED Black**, **Artwork Halo** and **Artwork Wash** on the same image. **Adaptive light** carries artwork colours into the banner and shelf. With **Live backdrops**, a highlight moves across the image. Both start off, and each has its own strength setting. **Reduce motion** keeps the highlight still. [Desktop appearance options](crates/desktop-ui/README.md#discover-and-details-appearance)

**Gallery Mode** fills the screen with movie and TV artwork, logos and details. Start it yourself or let it open after two idle minutes on a library page. **Artwork then black** fades to black after five minutes. Move the pointer, click or press a key to return to where you were.

**Details theme media** lets you enable theme songs and silent video backdrops separately. Both stop when you leave the page or start playback.

### Music and live TV

Browse artists and albums, shuffle tracks or start an **Instant Mix**. Jellyfin can supply synced lyrics. Choose **Back to library** in Now Playing to keep the mini-player open. Windows media controls show the title and let you pause, resume, stop, restart or skip ahead.

**More → Live TV** opens channels, favourites, the programme guide and recordings for the selected server. You can schedule a single programme or a series if your server has a DVR and your account has recording permission.

## Watch offline

Open a movie or episode and choose **More → Download**. Choose **Original** to keep the source file, **Source resolution (compressed)** to keep the picture dimensions with a smaller target bitrate, or **1080p** or **720p** for a smaller MP4. RustyFin shows a size estimate for conversions. Under **Settings → Downloads → Download codec**, choose H.265 (the default) or H.264. Converted video uses AAC audio.

The **Downloads** menu shows the queue, transfer speed and completed activity. You can pause and resume transfers here. Original downloads can resume from a verified byte range. An interrupted conversion restarts the current file. RustyFin saves a separate subtitle file when needed for local playback.

Once a download finishes, open **More → Downloaded library**. **Continue offline** resumes a partially watched movie or episode at your saved position. **Ready to watch** groups episodes by series. **Clear history** removes completed activity and keeps your files.

If Jellyfin goes offline, you can still browse cached library pages and title details for your profile. Look for the download icon to see what you can play. Titles that need the server appear dimmed. RustyFin saves your progress locally until you reconnect.

<details>
<summary>Choose a drive and keep the next few episodes ready</summary>

Under **Settings → Downloads → Download destination**, choose a folder or another drive. RustyFin creates a **RustyFin Downloads** subfolder for your profile. Existing and queued downloads keep their locations. **Use default folder** sends future downloads back to app storage.

On a series page, queue the next three or five unwatched episodes and choose whether to include specials. Automatic download rules run while RustyFin is open. You can let RustyFin remove a watched episode once its replacement is ready. This is off by default for each series.

Choose **Keep offline** in Downloads to pin an automatic copy. RustyFin also keeps manually saved copies and files saved before it began tracking automatic downloads.

</details>

## Playback

Open **Playback Settings** to change audio or subtitles, jump to a chapter, adjust speed, manage the queue or set a sleep timer. Select the playback badges to compare the source with what’s playing and see why Jellyfin converted a stream.

When Jellyfin supplies intro or credit markers, you can skip those sections or enable automatic skipping. At the end of an episode, **Play next** starts the next one. **Watch credits** keeps the current episode playing to the end and cancels autoplay for that episode.

If you like a little context when you return, set **Settings → Playback → Playback behaviour → Resume rewind** to 5, 10 or 15 seconds. This works offline too. RustyFin keeps your original checkpoint until you catch up or seek manually.

### Streaming away from home

If a video keeps buffering, try a lower rate in **Playback Settings → Quality**. For a limit that applies to every remote video, go to **Settings → Playback → Streaming and buffer → Maximum remote bitrate**. The default is **Unlimited**. When a source exceeds the limit, RustyFin asks Jellyfin for a stream at or below it.

You can leave the limit in place when you get home. It applies only to connections Jellyfin marks as remote. If the cap applies in the wrong place, check that your reverse proxy forwards the client IP. [Jellyfin reverse proxy configuration](https://jellyfin.org/docs/general/post-install/networking/reverse-proxy/)

With **Automatic quality**, six seconds of buffering in a 30-second window can trigger one step down on a remote stream. RustyFin keeps your position, edition and tracks and respects your bitrate limit. Selecting a quality manually disables the automatic step for that stream.

<details>
<summary>Direct Play, hardware decoding and transcoding</summary>

Windows and Linux try to play the original file using hardware decoding. If the hardware cannot play it, Jellyfin declines Direct Play, or the player cannot decode or render it, RustyFin can request one SDR transcode for an online movie or episode. The desktop mpv player needs hardware decoding for both the original and converted stream.

Under **Settings → Playback → Video quality → Jellyfin transcoding**, choose H.264 (default) or H.265 with AAC. The AV1 and HEVC overrides let you request conversion before playback starts. Check **Quality** or the **Performance overlay** to see which stream is active. [Desktop playback fallback](crates/desktop-ui/README.md#playback-fallback)

Fullscreen refresh-rate matching selects a rate advertised by the playback display at its current resolution. RustyFin restores the previous rate when you leave fullscreen.

</details>

### Picture quality and shaders

Choose **Standard**, **High** or **Ultra High** under **Settings → Playback → Video quality → mpv scaling**. The panel lists the filters each preset changes and, on Windows, the display depth. The new preset takes effect with the next video. The **Performance overlay** shows the active preset and dither depth.

During mpv playback, open **Playback Settings → Shaders** to try a shader on the current video. RustyFin remembers your choice for the profile. A shader or RTX Video Super Resolution takes priority over the scaling preset. Choose **Off** to restore the preset immediately.

<details>
<summary>Which shader should I try?</summary>

| For | Try |
| --- | --- |
| Live action | Start with **FSRCNNX 8**. Try **FSRCNNX 16** on clean footage if your GPU can keep up. |
| Ringing around sharp edges | **RAVU Lite AR** limits bright or dark outlines. |
| Compressed footage | **ArtCNN C4F16 DS** denoises and sharpens while upscaling. It can also soften intentional film grain. |
| Animation | Compare **ArtCNN C4F16**, **C4F32** and **Anime4K ×2**. |

Each upscaler has a minimum difference between the source and display sizes. Your GPU driver may take a little time to compile a preset on first use. **Add shader file…** accepts a local mpv `.glsl` or `.hook` file. Keep the file in place because RustyFin saves its path. Native Windows Dolby Vision playback uses the Windows renderer. [Bundled shader sources and licences](assets/shaders/README.md)

</details>

### HDR and Dolby Vision on Windows

Open **Settings → Playback → Playback display** to see which monitor RustyFin is using, the Windows HDR preference and the active colour mode. The HDR button changes the preference for that monitor. If playback fails, **Retry** reopens the video at your saved position.

A title’s format badge describes the file. To check what reaches your screen, look at the display’s signal information. For example, an HDR10+ file can play in HDR10. When Windows reports SDR, RustyFin tone-maps supported HDR and Dolby Vision video to SDR and shows a brief notice.

On a supported NVIDIA GPU, turn on **Automatically apply RTX Video HDR** under **Settings → Playback → Video quality** to enhance SDR video on an HDR display. It starts off for each profile and works alongside RTX Video Super Resolution. The **RTX Video HDR** switch in the player’s **Shaders** menu lasts for the current video. Open the playback badges to check whether it’s active. Native HDR and Dolby Vision bypass this effect.

<details>
<summary>How RustyFin chooses a Windows playback path</summary>

| Source and display | Playback path |
| --- | --- |
| SDR, HDR10, HDR10+ or HLG | Embedded libmpv negotiates the output colour space with the active display. |
| HDR or supported Dolby Vision on an SDR display | mpv tone-maps to SDR, including reconstructed Profile 7 FEL. |
| Supported Dolby Vision on a compatible Dolby Vision display | Windows Media Foundation when **Use Windows Dolby Vision output** is on. Turn it off to use mpv. |
| Dolby Vision on a confirmed HDR10-only display | RustyFin uses a compatible HDR10 base layer when available. Otherwise mpv renders the Dolby Vision source. |
| Profile 7 MEL on a compatible Dolby Vision display | With Windows Dolby Vision output and **Use Dolby Vision metadata for Profile 7 MEL** enabled, RustyFin adapts the stream locally to Profile 8.1. With MEL metadata disabled, mpv uses the HDR10 base layer. |
| Profile 7 FEL | mpv reconstructs both layers and retries with the HDR10 base layer if reconstruction fails. |

For single-track HEVC Profile 7 remuxes, RustyFin checks the enhancement-layer metadata before playback. If it encounters FEL during MEL conversion, it switches to mpv at the current position. If the selected profile or display cannot be verified for a supported playback path, RustyFin stops and explains why in the library. [Dolby Vision profiles](https://ott.dolby.com/OnDelKits/Dolby_Vision_Online_Delivery_Kit/v1/Documentation/Specs/Visio_Profiles/help_files/topics/c_dovi_profiles.html) · [mpv FEL support](https://github.com/mpv-player/mpv/pull/17932)

For native Dolby Vision, Windows provides a seekable input stream. RustyFin demuxes the file and passes the original compressed video and timestamps to the Windows decoder and Dolby renderer. It checks the Dolby configuration, uses one compressed picture in memory to obtain the renderer profile and decoder attributes from the Windows MP4 demuxer, then verifies the selected Media Engine stream.

The output check follows the window between monitors. It accepts an active low-latency Dolby Vision signal, or active PQ HDR when the monitor explicitly reports Dolby Vision support in HDR mode. The latter can report HDR10 on the wire. The Dolby indicator in the player identifies the processing in use. Windows and Dolby can still map the picture to the display. [Windows display wire formats](https://learn.microsoft.com/en-us/uwp/api/windows.devices.display.core.displaywireformathdrmetadata) · [Dolby Vision in HDR mode](https://learn.microsoft.com/en-us/uwp/api/windows.devices.display.displaymonitor.isdolbyvisionsupportedinhdrmode)

</details>

<details>
<summary>Surround sound, Atmos and subtitles on Windows</summary>

RustyFin follows the Windows multimedia output. During native Dolby Vision playback, it checks whether the selected digital output accepts AC-3, E-AC-3, TrueHD, DTS or DTS-HD, depending on the track. **Audio bitstream** means RustyFin has opened the output in WASAPI exclusive mode for the original encoded audio. An Atmos receiver can then render the objects carried in E-AC-3 or TrueHD.

For headphones, speakers, an unsupported format or a busy exclusive output, RustyFin decodes to PCM and mixes for the available channels. **PCM 2 ch** means stereo. A conventional PCM downmix loses Atmos object positioning. Both paths use the original file and timestamps. The mpv player also supports WASAPI passthrough with PCM fallback.

Native Dolby Vision playback reads embedded SubRip, Matroska WebVTT and MP4 timed text directly from the file. Jellyfin supplies external subtitles and other supported text tracks.

</details>

### Check a Dolby Vision setup

Install Dolby Vision Extensions and the decoder your source needs, such as HEVC Video Extensions. In **Windows Settings → System → Display → HDR**, select your playback monitor and enable Dolby Vision mode if available. [Microsoft HDR settings](https://support.microsoft.com/en-us/windows/hardware/display-graphics/hdr-settings-in-windows)

<details>
<summary>Run the display and file diagnostics</summary>

From PowerShell in the folder containing `rustyfin.exe`, replace the sample path with your file. For a debug build, the executable is in `target\debug`.

```powershell
.\rustyfin.exe --diagnostics
.\rustyfin.exe --diagnostics "C:\Media\sample.mp4"
.\rustyfin.exe --probe-output "C:\Media\sample.mp4"
```

The first command lists installed renderer profiles and the primary display state. The second shows which profile Windows detects on the selected streams. The third plays a short sample through RustyFin’s local media source with muted PCM audio and reports the output channel count, native frame count and display state. Use normal playback to check HDMI bitstream output.

For Profile 7 MEL, `--probe-mel FILE` inspects the native Profile 8.1 descriptor and `--probe-mel-output FILE` tests native rendering. Jellyfin provides Profile 5 and other [sample videos](https://repo.jellyfin.org/test-videos/).

</details>

## Default controls

| Action | Keyboard |
| --- | --- |
| Search or open a title | `/` to search, `Enter` to open the selection |
| Move through a library | Arrow keys, `Page Up`, `Page Down`, `Home` and `End`. When sorted by title, type a letter to jump to it. |
| Move between buttons | `Tab` or `Shift+Tab` |
| Pause or resume | `Space` or `Enter` |
| Skip ten seconds | `Left` or `Right` |
| Preview a seek | Press `T`, move with `Left` or `Right`, then press `Enter` to seek or `Esc` to cancel. |
| Adjust volume or mute | `Up` or `Down`, `M` to mute |
| Open playback options | `O` |
| Adjust mpv zoom | `[` and `]` |
| Toggle fullscreen | `F` or `F11` |
| Leave fullscreen or return to the title | `Esc` |

<details>
<summary>Xbox and DualSense controls</summary>

Use the D-pad or left stick to navigate. The shoulder buttons move focus. On Windows, connect your DualSense over Bluetooth and bring RustyFin to the foreground. Tilt the right stick up or down to scroll. Tilt further to move faster and release to stop. This also works with XInput and other controllers that expose a mapped right stick through Windows Gaming Input.

| Action | Xbox / XInput | DualSense |
| --- | --- | --- |
| Select or open the search keyboard | A | Cross |
| Go back | B | Circle |
| Delete in Search or preview a seek during playback | X | Square |
| Open playback settings | Y | Triangle |
| Submit a search | Start | Options |
| Move focus | LB / RB | L1 / R1 |
| Open the controller guide while browsing on Windows | View | Create |

To jump to a letter, move right from the last column of posters, choose a letter with the D-pad and press A or Cross. In Settings, Back returns focus to the setting you opened.

The Windows controller notification offers a button guide. **Dismiss** hides it for that controller layout on your profile. You can reopen either guide under **Settings → Playback → Controls**.

</details>

## Profiles and connected services

On Windows, Credential Manager stores account tokens and service keys. New installations use `%LOCALAPPDATA%\RustyFin` for preferences, track choices and default downloads. Upgrades reuse an existing `%LOCALAPPDATA%\RustFin` folder and sign-in.

Use **Settings backup** to move playback and navigation preferences between devices. The receiving device keeps its download folder, audio output, display and custom shader choices.

<details>
<summary>Set up Seerr, AniList, MDBList or Discord</summary>

Open **Settings → Services** on the profile that will use the service.

- **Seerr** — Enter the server URL and API key. In Explore, request a whole show or selected seasons and choose a 4K destination.
- **AniList** — Browse anime without signing in. To manage your watchlist, ratings and watched progress, register a PIN application with `https://anilist.co/api/v2/oauth/pin` as its redirect URL. Authorise it and paste the returned token into RustyFin. Automatic completion sync is optional and uses matching catalogue IDs.
- **MDBList** — Add your API key to see ratings on matching movie and series pages.
- **Discord** — Supply your desktop application ID to share activity through Rich Presence.

</details>

## Build from source

### Run

For Windows x64, install rustup with the MSVC target, Visual Studio C++ build tools and a Windows SDK. The repository pins Rust 1.100.0 in `rust-toolchain.toml`. From the project directory, run these commands in PowerShell.

```powershell
.\scripts\Build.ps1 -Configuration Debug
.\scripts\Get-Mpv.ps1
.\scripts\Get-NativeMedia.ps1
.\target\debug\rustyfin.exe
```

The dependency scripts verify both downloads by SHA-256, install libmpv and build the x64 C++/WinRT Media Foundation components against a pinned FFmpeg development package. Keep `media` and `shaders` beside `rustyfin.exe`.

For an optimised build, run `.\scripts\Build.ps1` and pass `-OutputDirectory .\target\release` to both dependency scripts. For other platforms, see the [Linux host guide](crates/desktop-ui/README.md#linux-host-boundary) and [Android build instructions](android/README.md#build-and-install-on-windows).

### Build versions

Check your version in desktop Settings or run `rustyfin --version`. Regular builds use the three-part version in `VERSION`. Linux and Android can each add a fourth number for a platform hotfix. For example, the first Android hotfix for `0.1.13` is `0.1.13.1`.

<details>
<summary>Packaging, versioning and release checks</summary>

To package a local Windows release, install Inno Setup 6.3 or newer and run `.\scripts\Build-Installer.ps1`. The installer goes to `target\installer` and takes its version from the release executable. Packaging an existing build keeps its build number. Local development installers can bundle the Visual C++ runtime. Retail builds check the system runtime.

Main / Windows advances the shared patch number for each fix, including Windows-only fixes. Run `.\scripts\Build.ps1 -NextPatch` and commit the updated `VERSION`. The script records the version after a successful build and executable version check. Use `-Version <new-base>` for a milestone.

For publication, provide the tested commit, package version, build instructions and verification results to Git Control. Follow the [publishing workflow](CONTRIBUTING.md#github-publishing) and [release privacy checks](CONTRIBUTING.md#release-builds-and-privacy).

</details>

<details>
<summary>How the clients share code</summary>

Windows and Linux share the [GPUI desktop UI](crates/desktop-ui/README.md). Android uses Jetpack Compose and a Rust bridge. The [Rust core](crates/core/README.md) handles library data, Discover, account routing, connection recovery, offline state and playback sessions. Its [shared policies](crates/core/README.md#shared-policies) also cover [download activity, artwork and portable settings](crates/core/README.md#download-activity-settings-and-artwork). Each client manages its display, audio devices, credentials and playback surface.

The [libmpv client](crates/mpv/README.md) handles embedded tracks, rendering and shader diagnostics. The desktop UI and widgets share one GPUI renderer. Cargo locks the [Sonora GPUI revision](https://github.com/sonorahq/gpui/tree/848bff5841bcd87266adf68d297c18d2000e4321). The vendored GPUI Component 0.11.0 preserves letter spacing in input gutters. The Windows backend draws the GPUI overlay above native video windows.

</details>

[Feature comparison](FEATURES.md) · [Contributing](CONTRIBUTING.md) · [Changelog](CHANGELOG.md)
