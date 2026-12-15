# RustyFin for Android

The phone app uses Kotlin and Compose Material 3 with the shared Rust client and libmpv. An additional Jellyfin account can be added from the library menu or **Settings → Profiles** and browsed independently of the active account. Playback and saved downloads follow the owning account.

For internet access, enter your Jellyfin server's reachable HTTPS base address, including any reverse-proxy prefix. For example, `https://media.example.com/jellyfin`. Jellyfin must allow remote access for the account. [Jellyfin networking](https://jellyfin.org/docs/general/post-install/networking/)

Android runs one libmpv instance at a time. The GPU player parks its video output during Surface recreation and rebinds the replacement Surface with the active decoder and subtitle cue. The native MediaCodec path rebinds the video and subtitle surfaces through libmpv, keeping the loaded file, selected tracks and playback state. The shared session keeps its Jellyfin reporter, Watch credits choice, and sleep setting. Android drains the old session's ordered reports before opening the next episode.

Set **Settings → Video playback → Maximum remote bitrate** to cap finite video on connections Jellyfin confirms are remote. Automatic quality can lower the bitrate after six seconds of confirmed stalls within thirty seconds. In **Playback Settings → Quality**, choose Automatic, Original, or a bitrate for the current session. Original requires Direct Play within the profile's remote cap. Stream changes preserve position, pause state and tracks. When Android exhausts the local video decoders on an eligible original stream, it tries one Jellyfin H.264 SDR stream. The player displays the active stream and its bitrate or limit. Quality also shows the source transfer, active output, decoder and renderer target transfer when available.

Use **Save offline** on a video to pick Original, 1080p or 720p for the selected edition. The quality picker shows estimated sizes when Jellyfin provides enough information. **Settings → Download destination → Download codec** sets H.265 or H.264 for new conversions. Each rendition has its own queue entry, and renditions of an edition share offline watch progress. Series and season downloads queue original files.

Open **Automatic downloads** on series Details to maintain a queue of unwatched episodes, optionally include specials and remove watched automatic copies after their replacements finish. **Keep offline** protects a downloaded episode from that cleanup. Downloads that start in the app can continue in the background through Android's download service. **Sync offline progress** flushes the selected library's pending checkpoints on demand.

Use **More → Downloaded library** to browse saved movies and episodes grouped by series and filter the grid to **Movies** or **Shows**. The download icon opens **Download activity**, including live progress and transfer speed. **Clear completed** clears activity entries while keeping the saved files. **Settings → Download destination** lets each profile select app storage or another available Android app-specific storage volume for future downloads. The app shows when a copy's storage is unavailable.

Sign in separately at your LAN and remote addresses. Once Jellyfin verifies the same server and user at both addresses, existing downloads and offline resume points are available from either library. If you signed in before address linking was introduced, open the library at the original address while connected so RustyFin can verify it. A user pause applies across both addresses. An endpoint failure leaves the other verified address eligible to retry. Original files resume with a valid range validator, and a conversion restarts for the current episode.

While connected, RustyFin caches bounded Movies, Shows and Collections lists for the selected library, including tabs you have yet to open. On an offline restart, it opens an available cached library or the Downloaded library. Cached cards show **Downloaded** or **Unavailable offline** where playback availability is known. Streaming-only titles can still open their cached Details.

Offline play and resume open a ready local copy, including Original and optimized renditions. RustyFin prefers the selected edition when it is saved and falls back to another ready copy when needed. Playback saves progress in the account's local checkpoint and syncs it when Jellyfin returns.

## Discover, Search, Collections and Settings

The Android Cinema Dark theme uses locally bundled Manrope throughout the UI, including Settings and the player. The variable font and SIL Open Font License come from [Google Fonts](https://github.com/google/fonts/tree/b31870aff700ab7a1d74fa0c6887d95beb9e0037/ofl/manrope).

Movie and TV Details show library artwork, synopsis and playback progress. Series open on the season of the next episode when its number is known. Choose a season by its poster to browse episodes inline. **Hide unwatched previews** saves a preference for the title's profile and hides episode names and stills until playback has started. Movie chapters show stills, timestamps and the current chapter at the saved position. Tap a chapter to play from its start with the selected edition and tracks. Play or Resume stays in the top bar as you scroll past the main action. Movie and series Details support personal thumbs ratings. **More like this** opens related titles in the same Jellyfin library. Episode Details use the owning series for these suggestions. Collection Details use member artwork when the collection has none. Poster columns adapt to the device text size. Jellyfin intro markers expose **Skip intro** during the marked interval. The portrait player has direct framing controls beneath the video and the landscape player keeps its transparent transport controls.

Discover shows featured artwork and shelves from the shared Home feeds, including direct resume from **Continue Watching**. Use **See all** to open a shelf. Search covers movies, shows, episodes, people and videos. **All servers** groups hits by their library, including when servers use the same item IDs. Collections shows the selected library's Jellyfin box sets and opens their member titles.

Enable **Use RustyFin recommendations** under **Settings → Customize Home** to use the shared ranking engine. Discover cards show a recommendation reason when the engine supplies one.

In **Settings → Appearance**, preview OLED Black, Artwork Halo and Artwork Wash. Adaptive light and Live backdrops start off for each profile. Reduce motion and Android’s animation setting stop background motion and automatic Featured rotation. Tap a format badge to see the reported streams and episode groups. Saved conversions show their quality and codec without inheriting source HDR labels.

Tap a Continue Watching card for Details or use its Resume button for playback. **Continue offline** shows partially watched movies and episodes with a complete local file. Series Details keeps the real Resume episode while previewing a different season. Switch a collection between **Release timeline** and **Film spotlight**. Play the selected film independently of the collection queue. Collections display films in release order. **Start collection** or **Continue collection** plays unwatched films in order and resumes any saved position.

Profile settings include autoplay, subtitle size, poster density, Discover shelves and search scope. **External services** validates Seerr, AniList and MDBList connections and saves their credentials with Android Keystore encryption. **Export settings** and **Import settings** use Android's document picker and the version 1 RustyFin preferences format. Account and service credentials stay in the device's private storage.

**Settings → Video playback → Title details** enables theme songs and theme backdrops separately for the selected profile. Details uses assigned theme media from the title's owning library. The backdrop plays muted, and the song observes Android audio focus. Theme media stops when the Details view closes or playback starts and creates no watch-progress reports.

## Playback controls

**Settings → Video playback → Resume rewind** can replay 5, 10, or 15 seconds of a saved position, including for downloaded video. RustyFin keeps the saved checkpoint until playback catches up or you explicitly seek. **Apply to this series** saves the current audio and subtitle choices for that Jellyfin account, matching tracks by language and role on later episodes.

The transport groups play, pause and skips on the left, with audio, captions, chapters, episodes and settings on the right. Each icon has an accessibility label, including the selected audio or subtitle track. Compact windows can move the shortcuts to a second row. **Episodes** also provides previous and next actions.

The slim timeline shows played progress, cached ranges and chapter marks with a 48 dp touch target. A bottom fade keeps fullscreen controls readable, and portrait controls sit below the picture. Tap to seek, or drag to preview the timestamp and chapter before releasing. Left and right on a connected keyboard or D-pad skip ten seconds when the timeline has focus. **Chapters** opens the chapter list and highlights the current chapter.

Tap the picture to hide or reveal controls. Double-tap the left or right side to skip ten seconds on seekable media. Keep tapping that side to add more skips. Double-tap with two fingers to move between chapters. Hold the picture for temporary 2× playback, or hold and drag sideways to scrub. Swipe down to keep watching in portrait and swipe up to return to fullscreen. The fullscreen button provides the same view change.

Pinch the fullscreen picture to zoom on the GPU renderer, or pinch out in portrait to enter fullscreen. Slide up from the seek bar and drag sideways for finer seeking. Preview frames appear when Jellyfin provides Trickplay for the selected edition. To cancel a scrub, return to the starting position before releasing. When touch lock is on, tap the picture to reveal **Unlock controls**.

Open **Settings** during playback for speed, framing, audio and subtitle sync, volume, the sleep timer, original-file details and playback metrics. The GPU renderer supports the bundled Sharpen and Soften shaders. The native MediaCodec route supports Fit, Fill, zoom and Crop bars with the subtitle overlay aligned to the video. Crop bars samples a decoded frame and trims only clearly detected symmetric top and bottom bars. Use **Save frame** in the player settings to export a PNG. The export samples the video Surface and composites the native subtitle layer when available. Opening or dismissing the sheet preserves the current pause state.

Under **Settings → Video playback → Video decoder**, choose **Prefer hardware** or **Software only** for new playback sessions. This preference is saved on the device and applies to all accounts. **Prefer hardware** asks libmpv to try MediaCodec direct output, then MediaCodec copy-back or software when needed. **Software only** uses the GPU renderer with the software decoder. **Codec compatibility** compares the handset's advertised hardware codecs with the decoders bundled in RustyFin. Android versions below 10 show unknown hardware status for codecs the app can send to MediaCodec. [libmpv hardware decoding options](https://mpv.io/manual/stable/#options-hwdec)

**Quality** shows the active decoder once video is ready. The optional performance overlay shows separate libmpv output and decoder drop counters when available.

Dolby Vision Profile 5 uses software decoding with libmpv's libplacebo renderer. The player uses the Dolby Vision metadata to reshape the image and sends tone-mapped SDR to the Surface. **Quality** reports **Dolby Vision → SDR** when that output is active, including when the native MediaCodec prototype was requested.

## Google Cast

Use the Cast button in the library or Details to select the official stable Jellyfin receiver. Start or resume the title with the desired edition selected. The phone provides play, pause, seek and stop controls. The receiver opens the source on the title's owning Jellyfin server and reports its own playback progress. The phone uses local libmpv playback when the route is disconnected. The receiver needs its own network access to the server address, including any reverse-proxy base path. Disconnect Cast to play an offline download on the phone. [Jellyfin receiver](https://github.com/jellyfin/jellyfin-chromecast) · [Jellyfin Web sender](https://github.com/jellyfin/jellyfin-web/tree/master/src/plugins/chromecastPlayer)

RustyFin sends the owning account's authorization only over the confirmed Jellyfin Cast session and keeps credentials and message contents out of sender logs. The official receiver's v1.3.2 source logs incoming messages in its receiver console. [Jellyfin receiver message handler](https://github.com/jellyfin/jellyfin-chromecast/blob/v1.3.2/src/components/maincontroller.ts)

**Episodes** opens the current season and playback queue. Play an episode immediately, or add it to **Up next**. An explicitly queued episode can advance with autoplay off. **End of title** takes precedence over both. When playing a download, the list uses ready downloads from the owning profile. Android media buttons control the same playback session.

## Build and install on Windows

Install JDK 21, Android SDK Platform 36 with platform tools, NDK r27c, and Python 3. Install the Rust targets with `rustup target add aarch64-linux-android x86_64-linux-android`. Set `JAVA_HOME` and, if needed, `ANDROID_HOME`. Set `ANDROID_NDK_HOME` to your NDK r27c directory for the commands below. From the Android worktree root:

```powershell
.\android\Build-Android.ps1 -Ndk $env:ANDROID_NDK_HOME
adb install -r android/app/build/outputs/apk/debug/app-debug.apk
```

The build defaults to arm64-v8a and x86_64. For a single device architecture, use `-Abi arm64-v8a` or `-Abi x86_64`. The script verifies the upstream mpv-android release archive, extracts its native player libraries, cross-compiles the bridge, generates the UniFFI Kotlin sources, and assembles the debug APK. Build outputs and generated sources are under `android/app/build`.

The APK's `versionName` comes from the shared `VERSION` file. Add `-Hotfix 1` for the first Android-only build on a shared base. The Android `versionCode` orders major, minor, patch and hotfix numerically within the Android integer limit. The build allocates two digits to minor, four to patch and two to hotfix. The base release uses hotfix zero in the code, and the calculation reserves the legacy version code `1`. See the [publishing handoff](../CONTRIBUTING.md#github-publishing) for the required version and commit details.

In the standard app, open **Settings → App updates → Check for updates**. The [shared updater API](../crates/core/README.md#github-releases-updater) selects the newest stable `android-v<version>` release with a matching APK, including Android hotfix releases. Select **Download and install** to download and verify the package in private storage. If Android asks for permission to install apps from RustyFin, use the system settings link, then return to the update. **Open Android installer** shows the system confirmation. An in-place update requires the same application ID and signing certificate as the installed copy and a higher version code. Android preserves the app's files and account data during the upgrade.

The Android bridge pins rustyfin-core and rustyfin-mpv together at shared 0.1.139 revision c4978f243647b7221db5805d1eece59a35549944. The lockfile resolves rustyfin-recommendations through the same source. Android owns its decoder, audio focus and video output. [Cross-platform workflow](../CONTRIBUTING.md)

When updating the bridge to a newer shared revision, advance both pins together. The [Rust integration guide](../crates/core/README.md#shared-policies) lists the APIs that can be adopted by flow. Keep Surface lifecycle, audio focus and secure storage in Android. Verify embedded track switching and episode transitions on a phone or emulator after adopting playback changes.

Native player source, build scripts, and library notices are available upstream. [mpv-android 2026-09-17](https://github.com/mpv-android/mpv-android/tree/2026-09-17) · [Library notices](https://github.com/mpv-android/mpv-android/blob/2026-09-17/docs/licenses.html)

## Release JNA input

The verified release build expects `jna-5.17.0-rustyfin-release.aar` in the `RustyFinAndroidTools` cache under `LOCALAPPDATA`. It retains the Maven Central AAR contents except for `jni/x86_64/libjnidispatch.so`, which was rebuilt from the JNA 5.17.0 tag with NDK r27c, API 26, 16 KiB ELF alignment, and a neutral library name. The build checks the prepared AAR's SHA-256 before packaging. The release handoff records the native rebuild and repack procedure. [JNA 5.17.0 source](https://github.com/java-native-access/jna/tree/695ae749e7bfd92f88324147c5d96b7129efec3e)

## Exercise the phone flow

Use a disposable emulator or test phone with ADB enabled. The test takes Python with Pillow and an FFmpeg executable. It generates short original files locally and serves them from an in-process Jellyfin fixture through `adb reverse`.

```powershell
python android/verification/phone_flow.py --apk android/app/build/outputs/apk/debug/app-debug.apk --output android/app/build/verification/password
python android/verification/phone_flow.py --apk android/app/build/outputs/apk/debug/app-debug.apk --output android/app/build/verification/quick --method quick --reset-fixture-app
```

Use `--adb`, `--serial`, or `--ffmpeg` when those tools or the target need explicit selection. `--reset-fixture-app` clears only the RustyFin app's data on the selected test device. The fixture records original-file requests and report payloads. Screenshots check the selected edition's decoded video, including after the surface is recreated.

On a fixture emulator with Google Play services, the shared-media probe opens the Cast route chooser, exercises local playback after dismissing it, and checks Details themes and original and optimized downloads for one edition. It verifies the shared offline checkpoint. A Chromecast is required for an end-to-end Cast playback check.

```powershell
python -B android/verification/shared_media.py --serial emulator-5554 --output android/app/build/verification/shared-media
```

### Shared policy adoption

Android uses the [shared core policies](../crates/core/README.md#shared-policies) for library recovery, offline Browse and Details, saved-copy selection, automatic remote quality, and track renegotiation. The shared catalog reads existing Android snapshots during an offline upgrade. When Jellyfin rejects an expired sign-in, the cached library stays accessible and **Sign in again** renews the selected address and user. Compose also uses shared delivery and video summaries, episode progress, chapter images and Trickplay tiles. Android owns the Surface, audio focus, secure credentials, foreground services and permissions.

Android uses the [shared workflow contracts](../crates/core/README.md#download-activity-settings-and-artwork) for download file status and speed, completed history, Settings backups and artwork colour. The Android activity file remains readable across upgrades. The system picker reads and writes portable backups while RustyFin keeps the receiving device's local settings. Android checks the display, packaged mpv renderer and MediaCodec before choosing native HDR. During a quality or track replacement, playback reports stay with the previous request until a new frame is presented. A failed replacement reopens the previous stream, preserving the paused playhead and report session.

The bridge also uses the shared [retry, grouping, pairing and playback adjustment rules](../crates/core/README.md#transfer-retries-downloaded-groups-and-pairing). The Android foreground service schedules transfer retries per account, and the phone passes the current pairing attempt through the bridge before committing a sign-in. The shared artwork cache accepts earlier cached posters and chapter images during offline upgrades.

## Exercise shared playback and downloads

Install the debug APK on a test device. From a checkout of the pinned shared revision, run `cargo run --locked -p rustyfin-jellyfin-fixture -- 48097`. Run the Android probe from the Android worktree and pass the pinned fixture's episode asset. The probe sets up `adb reverse tcp:48096 tcp:48096`, switches audio and embedded captions during playback, and checks paused position and decoded frames across Surface recreation. It also checks account-scoped report order, Back navigation, byte-range download resume and offline reconciliation.

```powershell
python -B android/verification/shared_playback.py --adb adb --serial emulator-5554 --media '<pinned-checkout>/crates/jellyfin-fixture/assets/episode.mkv' --images android/app/build/verification/shared-playback
```

With the same fixture running, the landscape probe exercises speed, sync, Back, MediaSession commands, the player lock and queued episode transitions:

```powershell
python -B android/verification/player_settings.py --adb adb --serial emulator-5554 --images android/app/build/verification/player-settings
```

The timeline probe adds chapter marks to the fixture and checks tap and drag seeking, keyboard focus and skips, paused Surface recreation, and reopening at the reported checkpoint.

```powershell
python -B android/verification/player_timeline.py --adb adb --serial emulator-5554 --images android/app/build/verification/player-timeline
```

The destinations probe uses the two-account fixture plus local search, collection and Seerr responses. It exercises decoded Discover resume, account-scoped search and collection navigation, Home settings, profile switching and portable settings on a test emulator. Use an emulator reserved for the East and West fixture accounts.

```powershell
python -B android/verification/destinations.py --adb adb --serial emulator-5554 --images android/app/build/verification/destinations
```

The hardware decoding probe serves a color-bar MKV in a local Jellyfin fixture. It checks the decoder shown in **Quality**, the rendered paused frame after Surface recreation, and one Direct Play start and stop. Use a physical Android device to confirm hardware decoding. Pass `--software` with a software-only codec such as FFV1 to verify fallback.

```powershell
ffmpeg -f lavfi -i smptebars=size=640x360:rate=24 -t 65 -c:v libx264 -pix_fmt yuv420p h264.mkv
python -B android/verification/hardware_decode.py --serial <phone-serial> --media h264.mkv --codec h264 --seconds 65 --output android/app/build/verification/hardware-decode
```

## Compare the Stitch screens

Install the local debug APK on a fixture emulator and start the pinned two-account fixture. The layout probe captures Discover, Movies, Settings and the three landscape player states at compact and medium sizes. It also runs the compact layout at 200% font scale with an emulated corner cutout. The probe checks labeled controls, representative 48 dp targets, Back, visible captions and the fitted video's side bars. It temporarily changes the emulator's dimensions and accessibility display settings and restores them on exit. [Android accessibility testing guidance](https://developer.android.com/codelabs/basic-android-kotlin-compose-test-accessibility)

```powershell
python -B android/verification/phone_layout.py --adb adb --serial emulator-5554 --images android/app/build/verification/layout --references '<main-checkout>/stitch_rustyfin_android_ui_design'
```

Use `--profile compact`, `--profile medium` or `--profile large-text` to repeat one layout. With the references supplied, a full run saves a side-by-side comparison with the two standard-text layouts. Use the real TalkBack service for focus and activation checks. The layout probe inspects Android's accessibility nodes for labels and touch bounds.

## Native HLG, HDR10 and HDR10+ in the standard APK

In both debug and release APKs, **Native HLG**, **Native HDR10** or **Native HDR10+** starts on in Details when the selected online HEVC edition matches the phone display, hardware decoding is selected, and the native renderer is available. Play and Resume respect the switch. Continue Watching, series and collection playback check the prepared edition against the current display when starting an online item. Turn it off on that edition to use the regular GPU renderer, including if a subtitle cue disappears on the native path. The switch controls local playback. On the Pixel 9 Pro XL, the hardware composer presented HEVC HLG as BT.2020 HLG, and HDR10 and HDR10+ sources as BT.2020 PQ. The HLG plane stayed active through paused Surface replacement. Per-scene HDR10+ processing by the panel remains unverified.

## Native HDR10+ prototype

Build the separate `org.rustyfin.app.hdr` debug app. On a compatible HDR title's Details page, **Native MediaCodec** starts on. The prototype also allows manual testing of other formats. Video goes from libmpv's `mediacodec_embed` output to the video SurfaceView. A transparent SurfaceView above it receives libmpv's ASS and PGS rendering. The **Captions** menu switches embedded tracks in the same playback session. The video and subtitle surfaces share the fitted picture bounds. The player header reports the active mpv output and decoder, the transfer function, and the display's advertised HDR10+ capability.

```powershell
.\android\Build-Android.ps1 -Ndk $env:ANDROID_NDK_HOME -Abi arm64-v8a -NativeHdrPrototype
python -B android/verification/hdr10plus_probe.py --serial <phone-serial> --apk android/app/build/outputs/prototype/rustyfin-native-hdr-debug.apk --output android/app/build/verification/native-hdr-pixel --require-hdr-evidence
```

The probe needs an FFmpeg build with x265 HDR10+ encoding enabled. It generates a PQ/BT.2020 10-bit HEVC clip with changing ST 2094-40 payloads, a styled ASS vector cue and a Blu-ray PGS bitmap. It streams the original clip through the local Jellyfin fixture and captures captions off, ASS, PGS and captions off again, all within one Jellyfin playback session. Pass `--reset-prototype` when rerunning on a phone that already has fixture data in the prototype app.

On the Pixel 9 Pro XL, `--require-hdr-evidence` checks the app's own device-composed PQ SurfaceView on the internal display, a P010 BT.2020/ST 2084 scanout plane with matching bounds, and the default display controller's current HDR layer and HDR brightness mode. A stored HDR/SDR ratio or a display capability alone cannot satisfy this check. The test separately checks for a new MediaCodec record with `hdr10-plus-info=1`. This confirms dynamic metadata reached the decoder. Verifying which curve the panel applied requires separate display-side evidence. [Android HDR playback](https://source.android.com/docs/core/display/hdr)

The prototype uses the FongMi native profile from [mpvRx v3.2.0](https://github.com/Riteshp2001/mpvRx/releases/tag/v3.2.0). The build script verifies the release archive SHA-256 and extracts its three native dependencies. The release pins version 1.1.8.9 of [mpvlib Android](https://github.com/Riteshp2001/mpvlibAndroid). The separate [FongMi subtitle surface implementation](https://github.com/FongMi/mpv/commit/62648ab) underlies this output path.
