# Changelog

Entries are grouped by development build, newest first. Builds tested locally and published together have separate entries. Earlier entries include their Git commit.

## 0.1.144 - 2026-12-15

- Choose Waterline, Aurora, Beacon or Eclipse behind desktop artwork and shelves. Preview the intensity and motion in Appearance, freeze the light with Reduce motion or turn it off.

## 0.1.143 - 2026-12-15

- Preview appearance changes on library artwork in Settings, compare with effects off and adjust the blur behind the overlay.
- Reach each Settings category from the top tabs, with grouped playback controls and profile backups.

## 0.1.142 - 2026-12-15

- Adapt Discover to each backdrop and add illustrated featured controls.
- Preview titles alongside the poster grid or over the previous page in Search.
- Compare available versions before playing and seek from the chapter strip in the player.

## 0.1.141 - 2026-12-15

- Restore the Waterline identity with an orange fin, turquoise wave and upright lettering across desktop and Android, the Windows installer and the README.

## 0.1.140 - 2026-12-15

- Keep newly browsed titles and library changes visible offline, including in filtered views.
- Keep technical badges for available copies when another Jellyfin account stops responding.
- Match collection years to the release timeline and ignore placeholder dates.
- Skip damaged or removed copies during offline playback and episode navigation. Re-downloading a removed title now uses the newly selected tracks and destination. Accept downloads when the server reports an unknown file size.
- Shorten long titles in Search and library names in More without clipping letters. Page Up and Page Down now scroll movie and series details when there is only one page of results.

## 0.1.139 - 2026-12-15

- Introduce the Play Fin wordmark and matching Windows and Android icons. The desktop app renders the lettering at each display's scale to keep small logos sharp.

## 0.1.138 - 2026-12-14

- Browse Collections as box sets with layered artwork, technical badges and watch progress.
- Preview a title from the release timeline or switch to **Film spotlight** for a compact list. RustyFin remembers the choice per profile.
- See the remaining viewing time when available. Resume the selected film or continue the collection in release order.

## 0.1.137 - 2026-12-14

- Keep the series resume point visible when browsing another season. Show its opener beside Up next on wide screens, with the episode list below.
- Give short Continue Watching rows room for title and resume details. Fit the last card when a shelf only just overflows.
- Use a title and year when a poster is missing. Open **Mixed formats** on a series to see which episodes share each reported format.
- Compare artwork effects with Off and preview motion in Appearance. Offer Reconnect or Switch server when the offline library is empty.

## 0.1.136 - 2026-12-14

- Choose **Adaptive light** and **Live backdrops** independently in Appearance. Both start off and offer Subtle, Vivid and Bold strengths. Reduce motion keeps backdrops still.
- Select a technical badge to see the reported format. Add colour to video range labels and carry season poster colours into the episode list.
- Refine artwork loading, card highlights, progress bars, shelf edges, Settings accents, focus indicators and navigation transitions.
- Offer next steps when a library, download list or search is empty, or when Discover cannot reach Jellyfin.

## 0.1.135 - 2026-12-14

- Give Discover a full-width backdrop and clearer shelf headings. Movies and Shows keep technical badges on the artwork and show ratings beside the year.
- Show the episode title, resume time and remaining time together. Keep the next three episodes beside the list on wide screens and above it on smaller screens.
- Centre the desktop player controls on wide screens and keep playback menus clear of the seek bar and clocks.
- Preview OLED Black, Artwork Halo and Artwork Wash with the same image in Appearance.
- Use **Continue offline** to resume partially watched movies and episodes from completed downloads. Show the formats of saved copies, separate transfers from ready titles and hide transfer rates while offline.

## 0.1.134 - 2026-12-10

- Share download retry decisions and account-scoped grouping for the Downloaded Library. Temporary network and file-lock failures keep unfinished copies queued.
- Share Quick Connect expiry and cancellation, and preserve live playback adjustments across renderer reopenings.
- Use the bounded shared artwork cache for posters and chapter previews while preserving earlier offline artwork reads.

## 0.1.133 - 2026-12-10

- Share download activity and speed, portable settings backups, HDR source compatibility and artwork colour calculation. Imported backups preserve the receiving device’s download folder, display, audio endpoint and custom shader list.
- Restore the previous desktop stream if a negotiated replacement fails before presenting. Preserve playback adjustments and confirm track changes and reporting when the replacement opens.

## 0.1.132 - 2026-12-10

- Share connection recovery, offline catalogs and saved-copy selection in rustyfin-core. Preserve existing desktop and Android cache reads.
- Share remote quality decisions, playback format summaries, season progress and chapter preview fallback. Windows and Linux use them through the desktop UI. Android adoption is pending.

## 0.1.131 - 2026-12-10

- When Jellyfin rejects a saved desktop session, Discover offers sign-in at the selected address and keeps downloaded items accessible. New LAN and remote sign-ins use separate device IDs.

## 0.1.130 - 2026-12-10

- Windows and Linux recognise completed and queued downloads when switching between authenticated LAN and remote addresses for the same Jellyfin server and user. Original files can resume from a validated byte offset.

## 0.1.129 - 2026-12-10

- Smooth out desktop mouse-wheel scrolling by carrying position and velocity across successive notches.

## 0.1.128 - 2026-12-10

- On Windows HDR10 displays, play compatible Dolby Vision titles using their HDR10 base layer and render other Dolby Vision titles with mpv.

## 0.1.127 - 2026-12-10

- Scroll lists, Settings and player menus on Windows with the right analog stick. Both controller guides show the new binding.

## 0.1.126 - 2026-12-10

- Toggle RTX Video HDR for the current video from the Windows player’s Shaders menu. Give Playback details labels enough room and reset the panel scroll position when reopened.

## 0.1.125 - 2026-12-10

- Show a dismissible controller guide on Windows when a DualSense or Xbox controller connects. Both button layouts are available in Settings under Playback → Controls.

## 0.1.124 - 2026-12-09

- Navigate the Windows desktop app with a native PlayStation 5 DualSense over Bluetooth. Cross selects, Circle goes back, and the D-pad or left stick moves focus.

## 0.1.123 - 2026-12-09

- Add optional NVIDIA RTX Video HDR for SDR playback on Windows HDR displays. It can run alongside RTX Video Super Resolution.

## 0.1.122 - 2026-12-09

- Keep keyboard focus visible on desktop navigation buttons and clear the outline after dismissing Settings or Profiles with the mouse.

## 0.1.121 - 2026-12-09

- Jump to an episode in the season list from its progress segment. Open the player badges to compare source and playback formats, or adjust subtitle timing, size and background during playback.

## 0.1.120 - 2026-12-09

- Respond immediately to mouse-wheel input on desktop pages and in Settings, and settle each notch within 100 ms. Precision touchpad scrolling continues to follow the gesture directly.

## 0.1.119 - 2026-12-09

- Show playback route icons, stream resolution and dynamic-range badges beneath the desktop player title. Highlight Jellyfin transcoding and identify downloaded playback.

## 0.1.118 - 2026-12-09

- Restore the desktop ArtCNN C4F32 upscaler and shorten shader compilation for ArtCNN C4F16 and C4F16 DS when starting playback or switching presets.

## 0.1.117 - 2026-12-08

- Smooth desktop control icons at fractional display scaling and soften the bright button focus outline.

## 0.1.116 - 2026-12-08

- Give Continue Watching a borderless shelf with a heading divider and an optional halo sampled from its first visible title.

## 0.1.115 - 2026-12-07

- Show hardware decoding support with ticks and let users show or hide the driver-reported profiles in desktop Settings.

## 0.1.114 - 2026-12-07

- Use bundled Manrope throughout the desktop and Android interfaces, with distinct weights for titles, controls, metadata and body text.

## 0.1.113 - 2026-12-07

- Cycle through library-specific Discover picks beneath the Movies and Shows grids, with manual navigation and motion-aware rotation.

## 0.1.112 - 2026-12-07

- Use a neutral charcoal fade behind the episode spotlight on Series Details so the episode artwork supplies its colour.

## 0.1.111 - 2026-12-06

- Keep artwork and shading inside rounded corners on episode spotlights, upcoming episodes, chapter previews, collection cards, search results, title thumbnails, seek previews and transitioning posters.

## 0.1.110 - 2026-12-06

- Round the Settings header and sidebar where they meet the glass panel so their backgrounds stay inside its outline.

## 0.1.109 - 2026-12-06

- Give the current episode a dedicated artwork and playback area on Series Details, and show the next three as illustrated cards that adapt to the window width.

## 0.1.108 - 2026-12-06

- Movie Details uses the selected edition’s Trickplay previews when chapter artwork is missing. Chapters without a preview have numbered cards.

## 0.1.107 - 2026-12-06

- Show upcoming episodes beside the series spotlight and the full episode list below. Keep season posters uncropped and distinguish movie resume positions from chapter start times. Respect reduced motion for artwork transitions.

## 0.1.106 - 2026-12-06

- Movie Details adds a chapter filmstrip and a compact playback header when scrolling. Series Details adds season artwork, an episode spotlight and a per-profile option to hide unwatched episode previews.

## 0.1.105 - 2026-12-06

- Fade the desktop sign-in waves into true black and show the running RustyFin version beneath the sign-in controls.

## 0.1.104 - 2026-12-06

- Honor the dock blur preference and use translucent control edges on HDR displays. Lighten the control backgrounds during native Windows Dolby Vision playback.

## 0.1.103 - 2026-12-06

- Match the player dock’s filled Play icon with two solid, softly rounded Pause bars.

## 0.1.102 - 2026-12-06

- Animate the desktop sign-in backdrop with two flowing Tidal Light ribbons. Reduced motion keeps the waves still.

## 0.1.101 - 2026-12-06

- Tint the 72% Settings overlay and its controls with the palette of the artwork on the current screen.

## 0.1.100 - 2026-12-06

- Make Seerr result cards in Explore focusable and announce their title, type, date and status to Windows accessibility tools.

## 0.1.99 - 2026-12-05

- Update Search results when Windows accessibility tools edit or clear the search field.

## 0.1.98 - 2026-12-04

- Keep Discover Featured focused on movies and series. A Continue Watching episode can feature its owning series while the episode remains available to resume on its shelf.

## 0.1.97 - 2026-12-04

- Show a brief loading screen while the first Discover artwork is prepared on desktop startup.

## 0.1.96 - 2026-12-04

- Show an ellipsis when Featured titles or collection previews exceed their available space.
- Keep Details titles and synopses readable over bright backdrops.
- Keep tall playback panels clear of the title card where they share horizontal space.
- Give poster quick-play buttons one descriptive accessibility name and keep the blurred page out of the Settings accessibility tree.
- Use the same Favourites terminology in Live TV and the library.

## 0.1.95 - 2026-12-04

- Open desktop Settings, Profiles and Customise Home in a translucent panel with grouped sidebar navigation and a softly blurred view of the current page.
- Keep Settings readable over bright artwork, distinguish active subcategories, and give the sidebar and settings pane independent scrolling.

## 0.1.94 - 2026-12-04

- Reconnect saved catalog titles to offline downloads when a stored Jellyfin address omits the trailing slash.

## 0.1.93 - 2026-12-04

- Pick a download quality for an entire series and see its estimated total size. Choose a lower-bitrate conversion at the source resolution for a movie or episode.
- Confirm a queued download cancellation inside the download menu.

## 0.1.92 - 2026-12-04

- Open and resume downloads when video-range metadata is missing. Save library pages in the background and restore cached Discover titles with clear offline availability.

## 0.1.91 - 2026-12-04

- Redesign desktop sign-in with the Midnight backdrop, a centered sign-in panel and distinct Quick Connect and password controls.

## 0.1.90.2 - 2026-12-04 (Linux)

- Use each fresh KWin presentation once for high-frame-rate A/V correction and limit corrections to one refresh.
- Prefill high-bitrate original HTTP streams within the configured cache limit and show when playback is buffering.

## 0.1.90 - 2026-12-04

- Discover can recommend an unwatched favourite or Watch Later title, including an alternate playable edition. Short, interrupted playback no longer counts against similar titles.
- Hover over a Top Pick to see the evidence behind it when available. Personal additions mode also finds the newest eligible titles with less work on large libraries.

## 0.1.89 - 2026-12-04

- Detect an offline Jellyfin server when the connection closes before the library probe receives a response.

## 0.1.88 - 2026-12-03

- Restore the download icons in the desktop navigation bar, downloaded badges and offline banner.

## 0.1.87 - 2026-12-03

- Keep Discover controls clear of the navigation bar. Organize More by destination and add a Downloaded library with movie and show posters.
- Open download activity from the navigation icon. Show live speed and progress and clear completed activity while keeping the saved files.

## 0.1.86 - 2026-12-03

- Open and resume saved downloads while Jellyfin is offline. Keep recently browsed libraries on disk and show which titles are available to play.

## 0.1.85 - 2026-12-03

- Choose the folder or drive for new desktop downloads in Settings. Existing downloads and their offline progress remain available.

## 0.1.84 - 2026-12-03

- Advance the shared version for the Windows x64 GitHub Releases updater rehearsal.

## 0.1.83 - 2026-12-03

- Build Windows x64 retail installers with verified source-built media libraries, a pinned Inno loader and a system Visual C++ runtime prerequisite. Inspect the container and every extracted file.

## 0.1.82 - 2026-12-03

- Add a shared GitHub Releases updater and a manual Windows x64 update check in Settings. Verify package size, SHA-256 and the Windows signing certificate before opening Setup.

## 0.1.81 - 2026-12-03

- Give visible navigation tabs enough room for their full labels, including Shows at large window sizes.

## 0.1.80 - 2026-12-03

- Enlarge desktop navigation labels, icons and click targets on wide windows, with matching spacing below the bar.

## 0.1.79 - 2026-12-03

- Centre the desktop navigation tabs, give Discover its own tab and add optional Artwork glass navigation under Appearance.

## 0.1.78 - 2026-12-03

- Open Details on a single card click in Collections and Favourites.

## 0.1.77 - 2026-12-03

- Open Details on a single click in Movies and Shows. The poster's Play and Resume buttons still start playback directly.

## 0.1.76 - 2026-12-03

- Wrap Discover Featured synopses to the available width, use more lines on taller layouts, and show an ellipsis when the preview runs out of room.

## 0.1.75 - 2026-12-03

- Steady the Discover feature composition and synchronize its artwork and colour fades. Align Browse and Discover card captions, badges, focus outlines and progress bars.
- Keep Play, Resume and More in place on title Details. Give synopses more space, move series technical specs below the episode list, and give collection timelines aligned widescreen art with a clearer next-title highlight.
- Unify the player dock, Settings and Episodes drawer with a consistent Clear Smoke tint. Improve the timeline and play/pause contrast.
- Reframe portrait and widescreen artwork in Gallery Mode and lengthen the dissolve between loaded images.

## 0.1.74 - 2026-12-03

- Use hosted Wayland EGL for a selected shader when native NVDEC is configured and the presenter override is unset. Preserve the raw DMA-BUF path with shaders off and the embedded fallback if hosted playback fails.
- Select a compatible CUDA EGL device for hosted Wayland shaders on a standard launch. Preserve raw DMA-BUF when shaders are off and use embedded OpenGL when automatic selection fails.

## 0.1.73 - 2026-12-03

- Add an opt-in Linux Wayland renderer that runs mpv shaders in the embedded player and presents the shaded SDR output as a DMA-BUF. Shader Off uses the direct decoder-buffer presenter when eligible.
- Use the compatible floating-point path for the ArtCNN C4F16 shaders on OpenGL.

## 0.1.72 - 2026-12-03

- Fix Windows native Dolby Vision picture stalls after seeking in buffered video with embedded subtitles. Restart decoding at a video keyframe.

## 0.1.71 - 2026-12-03

- Improve frame pacing and audio sync during high-frame-rate Linux Wayland playback with direct decoder buffers. Use compositor presentation feedback to synchronize PCM audio and retain the embedded renderer as a fallback.

## 0.1.70 - 2026-12-03

- Give collection timelines larger, aligned artwork cards with a visible synopsis, runtime, rating and expandable cast and crew.
- Refresh the Windows native Dolby Vision picture after a seek while preserving the current playback state and window mode.

## 0.1.69 - 2026-12-02

- Add Gallery Mode in desktop Appearance. Show movie and series artwork full-screen, start it on demand or after library inactivity, and optionally fade to black. Input returns to the same view.
- Give collections a panoramic cover and a numbered release-order lineup. Show viewing progress and start or continue the unwatched films in order.

## 0.1.67 - 2026-12-02

- Carry the selected poster into the Details banner with a short, bounded dissolve. Play the transition in reverse on Back and restore the original card and scroll position.

## 0.1.66 - 2026-12-02

- Animate movie and TV posters into Details and back to their original card on Discover and Browse. Add stronger card focus, animated play buttons and progress indicators.
- Add Subtle, Vivid and Bold artwork colour intensity. Synchronize featured artwork and accent changes, and animate the featured title copy.
- Highlight the next episode on series Details with artwork, progress and a play or resume action. Slide the season indicator and crossfade the episode list.
- Animate playback settings and the Episodes drawer in and out. Show a countdown ring on Up next when playback is about to advance or skip the credits.

## 0.1.65 - 2026-12-02

- Apply the profile’s Featured background setting to movie and TV show Details. OLED Black, Artwork Halo and Artwork Wash use the same banner treatment as Discover.

## 0.1.64 - 2026-12-02

- Slide More actions into the Details action row as individual buttons. Collapse with Less, and scroll the row on narrower windows without moving the page content.

## 0.1.63 - 2026-12-02

- Reduce Discover scroll work by limiting card rendering and prefetch to nearby shelves. Keep touchpad gestures on their intended axis over rows.
- Open Details actions beside More when space allows, with a close button and no page movement. Show four or five synopsis lines before offering Read more.

## 0.1.62 - 2026-12-02

- Add per-profile Appearance switches for OLED page backgrounds, artwork accent colours, technical and rating badges, shelf lighting, title logos, reduced motion, and playback dock blur. Existing profiles keep the current appearance.

## 0.1.61 - 2026-12-02

- Add Featured background under Settings → Appearance. Keep OLED Black by default, or choose Artwork Halo with black edges or Artwork Wash across the banner. Both use colours from the featured artwork.

## 0.1.60 - 2026-12-02

- Fade Discover’s featured artwork to pure black around the edges for OLED displays.

## 0.1.59 - 2026-12-02

- Show resolution, dynamic range and video codec next to the metadata on Discover’s featured titles, using the same format badge as Details.

## 0.1.58 - 2026-12-02

- Give the Linux desktop window the same application ID as its Flatpak launcher so Wayland and X11 desktops can match the running window to its icon.

## 0.1.57 - 2026-12-02

- Smooth line-based mouse-wheel input, including partial notches, in desktop pages and playback menus. Keep touchpad scrolling direct and settle wheel motion without overshooting.
- Reduce repeated artwork and media format scans while scrolling through the same poster rows, and refresh shelf artwork against the current scroll position.

## 0.1.56 - 2026-12-02

- Organise desktop playback settings into Video quality, Streaming and buffer, and Audio and subtitles. Give switches and navigation rows distinct controls, improve settings contrast, and adapt the card layout to the window.
- Use typed desktop settings for video, playback and networking. Keep existing profile JSON and version 1 backups compatible, with immediate updates after a successful save or import.

## 0.1.55 - 2026-12-02

- Fix the Linux player closing on Wayland compositors that lack DMA-BUF. Decline direct presentation before assigning surface roles when a required protocol is missing, and release each subsurface role before destroying its surface so the embedded renderer can take over.

## 0.1.54 - 2026-12-02

- Prefer direct Wayland DMA-BUF presentation on compatible Linux hardware. The new libmpv path sends VA-API decoder buffers to the compositor below the embedded GPUI controls.
- Keep caption buffers immutable while Wayland uses them, including around paused fullscreen changes. Preserve position, tracks and pause state when switching to the existing embedded renderer for shaders or presenter recovery.

## 0.1.53 - 2026-12-01

- Let Automatic playback quality step down once during sustained buffering on remote Jellyfin connections. Keep the remote bitrate cap, current edition, tracks and playback position when switching.

## 0.1.52 - 2026-12-01

- Add per-series cleanup for automatic downloads. Remove a watched automatic copy once its replacement has finished downloading, and protect manually saved and pinned copies.
- Add Resume rewind with Off, 5, 10, and 15 seconds. Keep the saved position through the replayed portion unless the viewer explicitly seeks.

## 0.1.51 - 2026-12-01

- Restart enabled theme songs and video backdrops when returning to Details after playback. Keep ambient media stopped while playback opens.

## 0.1.50 - 2026-12-01

- Add an independent download codec setting. New 1080p and 720p downloads request H.265 by default, with H.264 available in Settings. Existing queued downloads and saved files keep their codec.

## 0.1.49 - 2026-12-01

- Choose Original, 1080p, or 720p for individual movie and episode downloads and see the estimated file size. Optimized copies use Jellyfin H.264/AAC conversion and share offline progress with the original edition.
- Add independent theme song and silent video backdrop settings for movie and series Details. Theme media plays only while browsing Details and does not change Jellyfin watch progress.

## 0.1.48 - 2026-12-01

- Apply the Clear Smoke tint to the player dock, menus, previews, and messages in HDR and SDR. Keep a deeper translucent tint behind the Episodes drawer, Up next, and performance metrics.
- Show the active playback method and dynamic range beneath the video title, including Jellyfin transcodes and HDR or Dolby Vision tone-mapped to SDR.

## 0.1.47 - 2026-12-01

- Restore the translucent Playback Settings panel and submenus on Windows HDR displays while keeping the border subdued.

## 0.1.46 - 2026-12-01

- Restore transparency to the Windows HDR playback dock with a darker tint behind the transport controls and a subdued border.

## 0.1.45 - 2026-12-01

- Use a dark, opaque gradient and a subdued border for the Windows HDR playback dock so bright or saturated video cannot tint its controls. Stabilize the other player overlay surfaces in HDR using the same SDR palette.

## 0.1.44 - 2026-12-01

- Keep the Windows GPUI surface in SDR while the video renderer uses its own output mode. Compensate translucent player surfaces on active HDR displays to keep their contrast closer to the SDR appearance.

## 0.1.43 - 2026-12-01

- Sort progressive Search sections by category and server, keep focus as late results arrive, and use compact server labels.
- Keep the synopsis in the Movies and Shows details hero with a separate **Read more** control. Use **More** for title actions.
- Add Jellyfin connections without ending the active session or clearing navigation history. Rename the all-server setting to cover Discover and Search.
- Show the quality preference, active playback route, and transcode reason separately. Use a format-neutral Jellyfin transcode notice.

## 0.1.42 - 2026-12-01

- Drive Linux embedded video draws from mpv frame updates. Keep playback polling and reporting active while skipping idle redraws and showing seekbar changes with the next available video frame.

## 0.1.41 - 2026-12-01

- Add a Linux timing override that disables backdrop blur on the playback dock alone for a matched comparison.
- Ask before deleting a download or saved view, replacing an existing saved view, or cancelling a recording or series rule.
- Bind Retry to the failed operation and its original selection when it is safe to repeat. Confirm successful saves and removals with a toast.

## 0.1.40 - 2026-12-01

- Clear the Discover ellipsis tooltips while a popup is open so each menu command stays readable.

## 0.1.39 - 2026-12-01

- Use Linux system CA roots and explicitly configured CA bundles for Jellyfin HTTPS connections alongside the bundled public roots.

## 0.1.38 - 2026-12-01

- Center icons inside desktop buttons, including the three-dot menus on Discover and title details, navigation icons, Settings controls and the player dock.

## 0.1.37 - 2026-12-01

- Accept copied Jellyfin web client addresses in the shared connection code, including HTTPS addresses served under a reverse-proxy base path.
- Add **Maximum remote bitrate** to Windows and Linux. When the owning Jellyfin server identifies the connection as remote, RustyFin transcodes online video above the cap and keeps supported originals at or below it. Playback on the local network keeps its existing quality policy.

## 0.1.36 - 2026-12-01

- Prefer direct NVDEC for embedded NVIDIA OpenGL playback on Linux and retain copy-back for unsupported paths. Render frames in GPUI's row order and use opaque RGB8 readback where supported to reduce CPU work.
- Recover to PCM when PipeWire opens a passthrough stream and then rejects its audio destination.
- Hide the pointer after the fullscreen playback controls fade on Linux and restore it when playback controls reappear or the player closes.

## 0.1.35 - 2026-12-01

- Apply custom mpv settings inside RustyFin’s embedded player. Skip obsolete Wayland window and display-sync settings from existing Linux profiles while applying their compatible overrides.

## 0.1.34 - 2026-12-01

- Add an opt-in editor for custom mpv rendering and timing settings. Overrides are saved per desktop profile and apply to the next mpv video.
- Offer a Wayland Vulkan example using `gpu-next` and `display-resample`. This opt-in output uses mpv’s own window and controls while retaining RustyFin’s playback reporting and resume state.

## 0.1.33 - 2026-12-01

- Authenticate Jellyfin transcodes, original streams and external subtitles with `ApiKey` so playback works when the server disables legacy authorization.
- Show the HTTP status, when available, if Jellyfin's transcoded stream fails to open. The message omits the stream URL and credentials.

## 0.1.32 - 2026-12-01

- Restore embedded playback on Linux Wayland after frame drops persisted with the mpv-owned window.
- Add **Transcode above display resolution** to desktop Video playback settings. Jellyfin transcodes oversized streams to fit the current display in physical pixels. Downloaded videos can use **Stream from Jellyfin** or play the original offline.

## 0.1.31 - 2026-12-01

- Tested an mpv-owned Wayland playback window and presentation clock. The frame drops persisted on the affected laptop and 0.1.32 restores embedded playback.

## 0.1.30 - 2026-11-30

- Keep the seekbar’s buffered ranges visible during cached seeks. Reuse queued Media Foundation packets around the playhead and reserve rewind cache for streamed mpv playback.
- Make the ten-second controls use precise seeks in mpv. Keep playback open if a seek fails and only offer timeline scrubbing when the duration is known.

## 0.1.29 - 2026-11-30

- Refresh audio output after an in-player track switch so an earlier PCM track cannot mask a new passthrough refusal.

## 0.1.28 - 2026-11-30

- Recover to PCM when the embedded player’s audio output rejects a Dolby or DTS bitstream. Keep passthrough available on compatible receivers.

## 0.1.27 - 2026-11-30

- Use MPEG-TS HLS for Jellyfin HEVC transcodes so older mpv builds can resume and seek past the start of the stream.

## 0.1.26 - 2026-11-30

- Add bitrate limits to the player’s Quality menu. Switch to a Jellyfin transcode at the current position with the same edition and tracks, or return to Original quality.

## 0.1.25 - 2026-11-30

- Check the selected video against hardware decoder capabilities before opening it on Windows and Linux. Request a Jellyfin transcode when the known capabilities rule out the original.
- Add an H.264 or H.265 choice for Jellyfin SDR transcoding under Video playback.

## 0.1.24 - 2026-11-30

- Keep the player responsive when failing hardware decoders flood mpv’s log queue, so the startup check can request the Jellyfin fallback.

## 0.1.23 - 2026-11-30

- Add Supported codecs under Video playback. Show the hardware decoding profiles reported by each GPU driver on Windows and Linux.

## 0.1.22 - 2026-11-30

- Resume video-only AV1 through one Jellyfin transcode when Windows mpv stops after a hardware decoder failure and before producing a video frame.

## 0.1.21 - 2026-11-30

- Wait for a decoded video frame before reporting hardware playback started. If the decoder keeps failing before the first frame, try one Jellyfin transcode at the saved position.

## 0.1.20 - 2026-11-30

- Require hardware video decoding in the desktop mpv player. If the original has no usable hardware decoder, request one Jellyfin transcode and keep the edition, tracks, sidecar and saved position.
- Confirm the active decoder before reporting Direct Play. Check the GPU's decoder support before opening native Windows Dolby Vision.

## 0.1.19 - 2026-11-30

- Use a Jellyfin H.264 SDR transcode on Windows and Linux when Direct Play is incompatible or mpv exhausts its video decoders. Keep the edition, position, tracks and owning account.
- Add AV1 and HEVC transcode preferences for devices that struggle with software decoding. Original playback remains the default.

## 0.1.18 - 2026-11-30

- Enable copy-back hardware decoding in the embedded Linux player.
- Normalize Linux Stereo PCM downmix and disable passthrough in Stereo mode.

## 0.1.17 - 2026-11-30

- Open negotiated Jellyfin SDR streams in shared libmpv even when the selected edition has no Direct Play session. Keep the selected edition, resume position, sidecar and owning account's report session.
- Use the shared fallback policy on Linux. Changing editions can return to Direct Play when the new edition supports it.

## 0.1.16 - 2026-11-29

- Show Jellyfin SDR transcodes in Playback Settings and Quality, without showing the original file bitrate as the stream bitrate.

## 0.1.15 - 2026-11-29

- Use one shared three-part version for Windows, Linux and Android. Each Main / Windows fix advances the patch number. Linux and Android can append independent hotfix counters on an unchanged shared base.
- Verify the reported Linux executable or signed Android APK version before accepting a release package.

## 0.1.14 - 2026-11-29

Local Windows build from `52ccc4c`.

- Center the icons inside the video player's buttons.
- Keep the bundled Details and playback icons on Linux when installed fonts use the same private-use characters.
- Correct Linux Dolby Vision colour on SDR displays with a capable embedded mpv renderer or a Jellyfin SDR transcode. Keep compatible base layers playable through the legacy OpenGL renderer.
- Let clients opt into a Jellyfin SDR transcode when Direct Play is unavailable for the chosen edition, preserving resume and the owning account's playback reports.

## 0.1.13 - 2026-11-29

Local Windows build from `920d317`.

- Keep the top edge of posters and thumbnails visible when a card lifts on hover or focus.

## 0.1.12 - 2026-11-29

Local Windows build from `912090b`.

- Preserve the Jellyfin account on season results so titles open from the correct server when season IDs collide.
- Keep Linux playback controls responsive after track switches and paused seeks. Embedded Matroska subtitles can show a cue that began before the seek.
- Keep Linux video playing when no audio device can open. The player shows a warning and can advance after Watch credits.
- Keep the Up next card and all credits actions inside the desktop player at fractional display scaling.
- Confirm active shaders in the Linux OpenGL player and show the measured shader pass timings in the performance overlay.

## 0.1.11 - 2026-11-29

- Shared Browse paging, Discover refreshes, artwork cache policy, title actions and metadata across clients through `rustyfin-core`.
- Shared playback queue and resume rules, ordered Jellyfin reporting, buffered ranges, HDR source facts and offline integrity checks. Windows continues to use its existing output and Dolby Vision policy.
- Embedded subtitles can switch in place during mpv playback. A missing track leaves playback running. Shared libmpv bindings cover render contexts, playback controls and shader diagnostics.
- Extended the two-account fixture to exercise embedded and external subtitle choices, audio switches, and playback reports across episode changes.

## 0.1.10 - 2026-11-29

- Moved Best Match ranking, recent-search history, Discover edits and Undo, and previous and next downloaded episodes into `rustyfin-core`.
- Moved Seerr, AniList and MDBList request and response logic into `rustyfin-core`. Desktop continues to use its existing settings and credential storage.

## 0.1.9 - 2026-11-29

- Playback recovers when a saved subtitle track disappears after a Jellyfin library refresh. The player shows a warning and falls back to the default track or subtitles off.
- Moved the artwork disk cache, season and episode grouping, and File Info metadata into `rustyfin-core`. Desktop keeps using its existing artwork cache files and File Info layout.

## 0.1.8 - 2026-11-29

- Centered the navigation chevrons in their circular hover indicators on Settings rows.

## 0.1.7 - 2026-11-29

- Switching embedded audio in mpv keeps the current playback session, position and pause state. Jellyfin tracks match the original file even when an external subtitle comes first. An unmatched track leaves playback running and shows a warning.
- Discover reserves space between its heading and the featured title on compact windows.
- Cargo builds place bundled shaders and their notices beside the executable across both build-directory layouts. The performance overlay also recognizes shader timings labeled by mpv’s OpenGL renderer.
- The shared Jellyfin fixture now serves a season and its two episodes, each with English and Spanish audio and a sidecar subtitle.

## 0.1.6 - 2026-11-29

- Bottom-aligned mpv subtitles move above the desktop playback dock and return when it fades.
- Linux playback settings show the audio and video options the host supports. GPU shader upscalers remain available with OpenGL.
- Embedded mpv windows use a fixed player title throughout playback and episode changes, keeping authenticated stream URLs out of the Windows accessibility pane name.

## 0.1.5 - 2026-11-29

- Choosing **Watch credits** keeps the episode playing through the outro. At natural EOF, autoplay or an explicit queue can advance once. Sleep at end takes precedence. Jellyfin receives the stop on the account that supplied the episode.
- The desktop player now uses shared Rust session rules, ordered playback reporting, a portable libmpv command/event client and profile-scoped download coordination. Windows keeps its native Dolby Vision route and Linux keeps its native video surface.
- Added a local two-account Jellyfin fixture with playable media, artwork and range downloads for Windows, Android and Linux integration tests.

## 0.1.4 - 2026-11-29

- Windows now launches the shared GPUI desktop crate. Linux can use the same Discover, library, title details, Settings and player screens, including their focus behavior, artwork and animations.
- Both desktop clients bundle the same Selawik typefaces and Fluent control icons. Linux can render the player controls without installing Windows fonts.

## 0.1.3 - 2026-11-29

- Windows now uses `rustyfin-core` for Jellyfin sessions, Browse and Discover, track and edition choices, offline progress and Direct Play reporting. Existing Windows sign-ins, profile settings and downloads retain their locations and formats.
- Android and Linux can prepare an original file and report playback to its owning Jellyfin account through the same Rust API. Each host supplies its installation identity and storage locations and chooses its own renderer.

## 0.1.2 - 2026-11-29

- Browse can combine genre, release year, runtime, watched state, 4K and HDR. Named views save the query for the current profile and re-run it against the library.
- Watch Later is available from a title and the More menu. Create private Jellyfin playlists, add titles, reorder or remove individual entries, and save the current queue as a new playlist.
- Playback Settings can select a Windows audio output for mpv or native playback, including the option to follow the system default.
- Native Dolby Vision playback offers a switch to mpv for embedded bitmap subtitles. It carries over playback position and pause state. Available text tracks can still use native Dolby Vision.
- RustyFin remembers the window's monitor, position, size and maximized state. Playback settings can designate a separate fullscreen display.

## 0.1.1 - 2026-11-29

- Downloads request the selected original edition even when Jellyfin disables Direct Play. RustyFin checks download permission before queueing and checks playback compatibility when opening the local file.
- Episode playback now offers **Apply to this series** in Audio Tracks and Subtitles. It remembers both choices for the current server and profile, matches tracks across episodes by language and role, and honours individual episode overrides. Subtitles Off can also be saved.

## 0.1.0 - 2026-11-29

- First numbered development build. Each successful numbered build advances the patch version. Earlier builds retain their original dated entries.
- Settings, the Windows executable properties, the `--version` command and the Jellyfin client connection report the same build version.
- The first Windows x64 installer packages both playback engines and the bundled shaders. It installs for the current user and supports in-place upgrades and removal through Windows Settings.

## 2026-11-29 - Continue Watching shelf light

- A softly feathered, artwork-tinted light follows the hovered or focused card. It dims when the shelf is idle and respects the Windows animation preference.

## 2026-11-29 - Continue Watching hover

- Removed the dark oval that followed the pointer across Continue Watching. Hovering or focusing a title now highlights the card against a steady frosted shelf.

## 2026-11-29 - Browse spotlight and shared motion

- The selected Browse title has a compact glass preview with an artwork-coloured wash, feathered backdrop, synopsis, and separate Play or Resume and Details actions. Poster-only titles use their original cover proportions.
- Quality labels on artwork show resolution, dynamic range and video codec in one black strip. Mixed video editions have a compact disclosure. Full track and bitrate information is available in File Info.
- Posters and episodes lift on hover and focus. Discover artwork drifts during carousel playback, navigation indicators ease into place, and horizontal shelf gestures carry momentum. The player controls and collapsible Settings sections use the same Windows motion preference.
- The Windows build now uses the pinned Sonora GPUI renderer for native layer transforms, backdrop blur and edge feathering.
- The floating dock and Playback Settings menu are composited above the native video window. The picture shows through the transparent parts of the overlay.

## 2026-11-29 - Desktop interface and playback controls

- Discover shelves keep their card sizes and render the visible titles plus a small margin. Artwork, format requests and keyboard paging use the same range.
- Posters, episode rows and recommendations show wrapping black quality labels. Mixed editions show their reported alternatives, including audio layouts and bitrates. The series sidebar lists individual tracks and their supplied specifications.
- Browse paints resting poster ratings directly in its grid. Hover and focus expose the rating tooltips and quick playback control.
- Artwork lifts on hover or focus while the caption stays in place. Featured artwork crossfades once the next image is ready. Its progress indicator follows the carousel's pause and resume state.
- Customise Home supports dragging shelves or moving them with the keyboard and controller. The focused row exposes its reorder controls and announces its new position.
- The playback dock is more transparent, with local contrast behind clocks and controls. The timeline paints reported buffer ranges and chapter marks and uses the same measured rail for previews and scrubbing. Keyboard focus opens the same episode previews as mouse hover.

## 2026-11-29 - Shared playback buffer

- The **Playback buffer** setting now applies to mpv and Windows Media Foundation. It adds 120 seconds, 180 seconds and **Until end**. Live streams use a 180-second target when **Until end** is selected.
- Playback can start as soon as the first frames are ready. Read-ahead continues in the background, and long buffers can use temporary disk storage.

## 2026-11-29 - Windows playback buffer on the timeline

- The seekbar shows how far Windows Media Foundation has buffered. The first version of the read-ahead control offered 3, 10, 30 and 60 seconds.

## 2026-11-28 - Artwork caching across navigation and restarts

- Decoded artwork has a 192 MiB memory budget. A 1 GiB disk cache stores tagged artwork across launches and replaces corrupt entries. In the 96-poster test, returning from a show and reopening a warm library both made zero poster requests.

## 2026-11-28 - Drag the window from the top bar

- Dragging empty space in the floating navigation bar or compact title bar moves the window. The top edge remains available for resizing.

## 2026-11-28 - Rating and favourite actions beside More

- Movie and show detail pages put **Thumbs up**, **Thumbs down** and **Favourite** beside **More**. Mouse, keyboard and controller users can select or clear each rating there.

## 2026-11-28 - Thumbs feedback and recommendation provider

- Thumbs ratings are saved to the active Jellyfin account and used by RustyFin’s recommendation engine. **Customise Home** lets each profile switch back to Jellyfin’s **Because You Watched** recommendations.

## 2026-11-28 - Personalised Discover shelves

- Discover uses the recommendations crate with separate movie and series snapshots for each server and user. Watched episodes contribute to their series. Picks retain their rank through deduplication and playable-edition selection, with a single 24-title limit on the mixed shelf.
- **Prioritise my library additions** gives the first three Top Picks to the newest eligible additions, then blends freshness with watch history and favourites. Unwatched additions remain eligible.

## 2026-11-28 - Soft outline window icons

- The top-right window controls use 17 px outline icons with rounded strokes. Maximise shows a single rounded square and Restore shows two overlapping squares.

## 2026-11-28 - Window controls at the top-right corner

- Minimise, maximise or restore, and close now sit against the top-right edge on library, sign-in and playback screens. The buttons have larger icons and 48 × 36 logical-pixel targets. They stay in place as the navigation bar moves during scrolling.

## 2026-11-28 - Faster subtitles during Windows Dolby Vision playback

- Windows playback reads embedded SubRip, Matroska WebVTT and MP4 timed text alongside the video. Selecting a language can display the current cue as soon as its packet is available, including while paused. Subtitle delay and the transparent overlay apply to these cues.
- After a seek, RustyFin reuses previously read lines. If the seek jumped past the start of an unseen line, it requests the complete track from Jellyfin in the background while continuing to display incoming captions.
- External text subtitles and formats that need conversion still load from Jellyfin. The menu identifies when it is waiting for the server.

## 2026-11-28 - Combine Featured sources on Discover

- Each profile can switch **For You**, **Recently Added** and **Current Mix** on independently in **Customise Home**. Discover takes turns between the selected sources to show up to six distinct titles. Turning all three off hides the banner and keeps the shelves.
- Existing profiles and imported settings keep their previous Featured selection.

## 2026-11-28 - Featured profile and server changes

- Switching profiles, changing which servers Discover includes, or importing settings clears the previous banner and its Undo notice before Home reloads.
- Recently added movies now carry their provider IDs into Featured, so RustyFin can recognise matching copies across servers when applying banner feedback.

## 2026-11-28 - Featured recommendations across servers

- If another server is still loading after two seconds, Discover can show a first pick from a server that is ready. That title keeps its place when the rest of the lineup arrives.
- Featured uses series records and shared provider IDs to recognise the same show across servers. Hiding an episode from Featured also hides matching copies of its show.
- For You uses the latest **More like this** choice from each server and rotates through older choices daily, using up to four per server for each refresh.

## 2026-11-28 - Personalised Featured on Discover

- **Settings → Customise Home → Featured on Discover** offers **For You**, **Recently Added** and **Current Mix**. Existing profiles keep Current Mix. New profiles start with For You. Each profile can choose movies, shows or both and include or exclude Continue Watching.
- **Recently Added** orders films and shows together by when content reached the library. **Current Mix** alternates recent films, recent shows and eligible Continue Watching picks.
- For You prioritises a favourite show's next episode and explains its picks using watch history, favourites, preferred genres and explicit feedback. At equal relevance it favours landscape artwork and logos, with an optional preference for qualified 4K HDR Blu-ray editions.
- Open the banner’s **⋯** menu with the mouse, Shift+F10 or controller X to choose **More like this** or **Hide from Featured**. Both support **Undo**. Customise Home also lets you restore hidden titles and remove saved suggestions. Featured feedback preserves Jellyfin favourites and playback progress.
- Featured keeps the current slide during refreshes, checks for library and episode updates while Discover is open and rotates equally ranked suggestions daily.

## 2026-11-28 - Optional Discover shelves

- **Customise Home** lets each profile enable and reorder **Because You Watched**, **4K HDR Showcase**, **Continue a Collection**, **Under 90 Minutes**, **Top Rated Unwatched**, and **Live Now**. All six start off, load independently when enabled, and appear when they have matches.
- **Because You Watched** uses a recently watched film or show to suggest unwatched titles. **Continue a Collection** offers the next unwatched film in release order. **Under 90 Minutes** filters unwatched films by runtime, and **Top Rated Unwatched** ranks them by Jellyfin community rating across connected servers.
- **4K HDR Showcase** checks each edition for directly playable 3840-wide HEVC HDR video and Blu-ray disc or remux provenance. WEB releases, identified re-encodes and ambiguous sources are excluded. The quality strip, Details page and Play action use the qualifying edition even when Jellyfin defaults to a WEB copy.
- **Live Now** shows the current programme, channel, and minutes remaining, and tunes the channel directly. Its **Sport only** switch uses the guide’s sports flag.

## 2026-11-28 - Custom Windows title bar

- The navigation bar now includes a draggable area and Windows minimize, maximize/restore and close buttons. Hover over maximize to access Windows 11 Snap Layouts on supported configurations.
- Sign-in and windowed playback use a compact Waterline title bar. Fullscreen video uses the entire display.
- Window controls expose named actions to Windows accessibility tools. In narrower windows, extra library tabs move into **More** to leave room to drag the window.

## 2026-11-28 - mpv scaling presets and dither depth

- **Settings → Video playback** adds **High** and **Ultra High** scaling alongside the default **Standard**. The panel lists the selected preset’s mpv overrides and the output bit depth Windows reports for the current display.
- **High** uses `ewa_lanczossharp` with anti-ringing. **Ultra High** uses `ewa_lanczos4sharpest` for upscaling, `ewa_lanczos` for chroma and `spline36` for downscaling. Changing the preset takes effect on the next mpv video.
- Dither depth adapts to the video output. The player’s **Performance** overlay shows the active mpv preset and the bit depth reported by its render passes.
- A selected GLSL shader or RTX Video Super Resolution takes priority over scaling overrides. Switching shaders **Off** restores the chosen preset during playback.

## 2026-11-28 - Continue Watching removal notice

- The removal notice uses Discover’s dark glass and white **Undo** button. Long episode titles wrap above the confirmation, leaving **Undo** and dismiss available in narrow windows. Screen readers receive the full removal message.

## 2026-11-28 - Shelf and panel animations

- Discover’s shelf arrows ease between pages and respond when you reverse direction mid-scroll. Continue Watching cards close the gap after a removal, and a restored card rises and fades in when you choose **Undo**.
- Settings and Customise Home slide in beneath a stationary header. The **Mixed formats** breakdown unfolds on its card. With Windows animations turned off, each change appears immediately.

## 2026-11-28 - Remove individual episodes from Continue Watching

- Open a Continue Watching card’s **⋯** menu or right-click it to remove a film, one episode or the whole series. Removing an episode allows another eligible episode of the same show to appear. Playback progress is preserved.
- **Undo** restores the last removal. Earlier removals can be restored in **Customise Home** for the current RustyFin profile.

## 2026-11-28 - Quality labels on Discover and title pages

- Restored the black resolution, dynamic range and codec strip on Continue Watching, Recently Added TV and Movies, episode thumbnails, extras and More like this. Shows with different episode formats have an expandable **Mixed formats** label.
- Series details also show the resume or next episode’s quality beside its title when Jellyfin supplies it.

## 2026-11-28 - Smoother ambient gradients

- Dark ambient lighting now preserves fractional colour levels and uses a stationary dither at the display’s native pixel density. This smooths visible bands across large windows, including the indigo background used when artwork is unavailable.
- In a lossless capture of maximized Settings on a 4K display, the longest run of identical colour in the same 1,000-pixel sample fell from 452 pixels to two.

## 2026-11-28 - Ambient lighting and utility panels

- Settings and other browsing pages borrow two hues from the featured artwork. A softly lit obsidian and midnight-indigo background appears when artwork is unavailable.
- Settings groups playback, controls, downloads, connections and advanced options in translucent panels. Customise Home groups shelf order and visibility separately from pinned shortcuts. Both pages switch from one column to two at 1,020 logical pixels.
- Settings rows give distinct hover, press and keyboard focus feedback. Switches respect the Windows animation preference. Shelf reorder buttons identify the shelf they move and align across rows.
- Discover, Browse, search and title-detail shelves align to a shared 24 px side margin.

## 2026-11-28 - Discover shelves, title details and player controls

- Continue Watching uses smaller landscape cards. Recently Added uses larger posters, and the hero leaves room for the TV shelf captions on desktop. Discover shows the current server’s connection status in the navigation bar.
- Movie and show recommendations display the year and available star rating beneath clean poster artwork. Both detail views use the same glass back button. Cast portraits have a fine outline and a soft fade at the end of a continuing row.
- Series sidebars use compact cards and group the selected episode’s video, audio and subtitle formats into subtle badges. Episode rows pair white semibold titles with silver synopses and a muted emerald watched check.
- Playback controls share a floating translucent dock. The seekbar distinguishes played and buffered video, expands on hover and has a larger scrubber. The title header and playback notices share the dock’s glass styling.

## 2026-11-28 - Discover and series details redesign

- White Play and Resume buttons, translucent secondary actions and a floating navigation gradient sit over artwork on an obsidian background.
- Discover uses a shorter hero and up to six landscape Continue Watching cards. Episode numbers and time remaining appear below each still, with a thin progress line along its bottom edge. Recently Added uses clean poster artwork.
- Series pages pair the season and episode list with cast, episode-specific technical specs and show information. Episode rows show larger stills, runtime, synopsis and a watched checkmark. Play appears on hover or keyboard selection. The sidebar stacks below the list in narrow windows.

## 2026-11-28 - Cinematic colour and contrast

- Discover, Favourites, Collections and title details pick up a soft light from the featured artwork. The Home wash fades to a blue-black canvas by Recently Added Movies.
- Play, Resume and featured Details use electric cyan. The active navigation destination gains an underline. Settings, menus and the Browse tray use distinct surface and hover colours.
- Posters have a dark bottom fade, fine hover edges and a two-tone focus ring. White titles and silver metadata stay legible across the library and player controls.

## 2026-11-28 - Cinematic spotlight and Browse poster gallery

- Favourites and Collections feature the selected title's artwork, logo and synopsis above a compact poster grid. Browse shows the selected title in a details tray below the gallery.
- Click a poster or move with the arrow keys to preview a title. Open Details with the button, Enter or a double-click. The poster moves into the details header when Windows animations are enabled.

## 2026-11-28 - Search actions, Settings layout and series resume

- The best search result has a Details button beside Play or Resume. Windows accessibility tools identify the title for each action.
- Settings uses a centered reading column on wide displays. Video playback settings group the playback, video output, subtitle and audio controls.
- Series details show the current episode, progress and time remaining with the main playback action. Season-list Play buttons sit closer to their episodes on wide displays.

## 2026-11-28 - Title details, pairing and search

- Quick Connect exposes the pairing instructions and reads the code digit by digit to screen readers. Episode, cast and extras cards expose their names and actions to Windows accessibility tools.
- Series pages load episodes independently of Next Up. If Jellyfin cannot retrieve the resume episode, viewers can play an episode directly or retry Next Up from the header.
- Search shows each category as its server responds and keeps focus on the selected result as more arrive.
- Retrying a failed Favourite or watched-state change resubmits the original action to the title’s server.
- Movies and shows without a backdrop use a compact header with the poster when available.

## 2026-11-27 - Discover crossfades and playback menu motion

- Discover keeps the current featured artwork visible until the next image loads, then crossfades between the two. The navigation tint and artwork wash follow the incoming image.
- Playback settings rise into place and the Episodes drawer slides in from the right. Submenu content moves in the direction of navigation while the drawer header stays visible.
- Featured artwork, tint, menu and poster focus transitions respect the Windows animation setting.

## 2026-11-27 - Transparent subtitles and Windows window controls

- Windows Dolby Vision subtitles use outlined lettering on a transparent background.
- Fixed the player intercepting title bar and resize border clicks. Dragging, resizing, minimizing, maximizing, restoring and closing the window work during playback.

## 2026-11-27 - Subtitle track switching

- During Windows Dolby Vision playback, requesting subtitles from Jellyfin keeps the video playing. SubRip tracks load in their original format when available, with WebVTT as a fallback.
- The subtitle menu shows when a track is loading. If loading fails, the current track remains active. Select **Off** to disable subtitles immediately and cancel a pending selection.
- Track selections are saved to the profile on the server that owns the title.

## 2026-11-27 - Menu entrance animations

- Added short fade and slide transitions to navigation and Browse menus, Browse filters, title actions and version selection, playback menus, and the Continue Watching undo notice.

## 2026-11-27 - Playback startup

- The player covers the video area until the first frame is ready in mpv or Windows Dolby Vision, so windows behind RustyFin stay hidden while playback opens.

## 2026-11-27 - Dolby Vision playback controls

- Fixed playback controls staying visible when an accessibility client was connected. The controls now fade after inactivity in windowed and fullscreen playback, including Dolby Vision Profile 8 through the Windows renderer.
- Narrator users can select **Show playback controls** to bring back the overlay and move focus to Play or Pause.

## 2026-11-26 - Narrator headings, per-server Search and independent trailers

- Discover, Search, Browse, title details and settings expose headings with native Windows UI Automation levels. Settings and player switches report their on/off state and can be toggled using assistive technology.
- Search gives each responding server its own labelled result rows. Results from slower servers appear even when the first server has filled its initial batch, and each row can be paged independently.
- Title details and playback choices load independently of trailers and bonus features. A failed request leaves the detail page and any available extras usable, with a retry in the extras section.

## 2026-11-25 - Accessible controls and multi-server browsing

- Windows UI Automation exposes named controls for sign-in, navigation, posters, settings and playback. Assistive technology can focus posters, seek and adjust volume.
- Opening or playing a title from another Jellyfin server keeps the active RustyFin profile. Playback and progress use the title’s server, and Back returns to the original view.
- Search displays the first results while other servers are still responding. If a server fails, results from available servers stay visible and Search offers a retry.

## 2026-11-25 - Discover personalisation

- **Customise Home** lets each profile reorder or hide shelves, pin Favourites and libraries, and restore the default layout. The controls work with mouse, keyboard and controller.
- **Remove from Continue Watching** hides a title from that profile’s shelf while preserving its playback progress. **Undo** restores the title to the shelf.

## 2026-11-24 - Profile 7 FEL playback and Windows Dolby Vision

- RustyFin uses mpv to reconstruct Profile 7 FEL from both video layers. If reconstruction fails, playback resumes at the same position using the HDR10 base layer. Both paths support SDR tone mapping.
- **Use Windows Dolby Vision output** in **Settings → Video playback** is enabled by default for compatible Dolby Vision profiles. Turn it off to use mpv for those profiles as well. Profile 7 FEL uses mpv in either setting.

## 2026-11-24 - SDR tone mapping

- HDR and supported Dolby Vision sources play with mpv tone mapping when Windows reports SDR on the playback display. Native Dolby Vision playback resumes through mpv if the display switches to SDR.
- A brief player notice confirms SDR tone mapping and points to Windows HDR settings when the display supports HDR.

## 2026-11-24 - Poster and title ratings

- Discover and Browse posters and title details show Jellyfin's critic percentage with a tomato icon. This includes Rotten Tomatoes scores supplied by Jellyfin and works without an MDBList key.
- Jellyfin's community score uses a star. Title details show a labelled IMDb score when the optional MDBList integration identifies the source as IMDb.

## 2026-11-24 - Player UI builds (`0c2c47b`)

### Episode previews and performance overlay

- Previous and Next Episode buttons flank the ten-second seek controls. Hover for a little over a second to see the episode number, title, still, runtime and synopsis when available. The buttons are disabled when there is no episode in that direction.
- Toggle **Performance overlay** in Playback Settings for live video, audio, colour, timing, buffering and app metrics. The overlay shows active mpv shader passes and GPU timings when mpv reports them. RustyFin remembers the toggle per profile.

### Chapter markers, skip controls and File Info

- Double-click the video to enter or leave fullscreen. Clicking a playback control returns keyboard focus to the video so Space pauses or resumes playback.
- Chapter markers appear on the seek bar, with the chapter name in the seek preview. Translucent **Skip intro** and **Skip credits** buttons appear during the corresponding Jellyfin segments.
- The translucent **File Info** panel now scrolls through the source overview, file details and individual video, audio and subtitle tracks. Copy the source path when Jellyfin provides one.

### Episodes drawer

- Open **Episodes** during TV playback to browse seasons or play another episode while the video continues. The drawer opens on the current episode and shows episode titles, preview images, synopses, runtimes and watch progress.

## 2026-11-24 - Shader diagnostics, RTX Video Super Resolution, and fullscreen exit (`aa4f025`)

- Leaving video playback restores the window mode used before the video started, including maximized and fullscreen browsing.
- Temporarily disabled the ArtCNN C4F32 preset because shader compilation can stall playback. The Shaders menu shows a warning, and saved C4F32 selections use standard scaling.
- Added RAVU Zoom AR r3, NNEDI3, and SSimSuperRes presets. The Shaders menu shows when mpv is rendering the selected shader and when a preset is skipped because the scaling factor is too low.
- Added an RTX Video Super Resolution toggle to the mpv Shaders menu for supported NVIDIA GPUs. On unsupported hardware, the toggle is disabled and a warning tooltip explains why.

## 2026-11-24 - Floating playback controls and live shaders (`28190d0`)

- The playback timeline floats over the picture, with separate translucent groups for transport and settings. Hover or focus the timeline to preview a seek while the playhead marks the current time. The title and controls fade together during playback in mpv and the native Dolby Vision player.
- Switch mpv shaders during playback from **Playback Settings → Shaders**. Presets include FSRCNNX, RAVU Lite AR, ArtCNN and Anime4K. Add a local mpv shader file or select **Off** to restore standard scaling.
- Fixed an intermittent horizontal line across featured artwork on Discover.
- Sign in with a Jellyfin username and password when Quick Connect is unavailable, or select password sign-in directly.
- Home loads Continue Watching and recent additions independently across connected servers. A failed refresh keeps the last loaded titles visible and offers a retry for the affected feed or server. Open Downloads directly when Home is offline.
- Search has an on-screen keyboard for controllers. Use the D-pad and A to type, X to delete and Start to submit. Settings supports directional navigation and restores focus when you go back.
- Choose **Play from beginning** from title details or a Continue Watching card’s **More** menu. The choice carries through version selection.
- Discover’s Refresh, slideshow and shelf controls and the Back buttons on title artwork have a dark backing. Profiles is accessible from the floating navigation bar.
- On Windows, mpv negotiates HDR with the playback display. The seek bar, previews and menus share a transparent GPUI layer above the video, so showing or hiding controls leaves the video surface intact.
- Search shows a best match with separate details and playback actions, followed by matching movies, shows, episodes, people, music and videos. Press `/` to search. Recent searches belong to the current profile, and Back restores the query, scroll position and focused result.
- Continue Watching cards have a **More** menu for title details, opening the series and marking a title watched. Open it with the mouse, Shift+F10 or X on a controller. Selecting the card still starts playback.

## 2026-11-23 - Compact Browse toolbar (`4bd175d`)

- Browse shows the library name and matching title count in a compact toolbar. Choose a sort order directly, remove active filters, or switch between Small, Medium and Large posters. RustyFin remembers the poster size for each profile.

## 2026-11-23 - High-refresh library scrolling (`62c7d0a`)

- Library scrolling is smoother on high-refresh displays. The poster grid draws artwork, captions and format strips for the visible rows in fewer layout passes.

## 2026-11-23 - Waterline branding (`d0fa0d7`)

- Added the Waterline logo to Home, Quick Connect and the README, with a matching fin icon for the Windows app.

## 2026-11-23 - Mouse navigation and smooth scrolling (`21f5705`)

- Mouse-wheel scrolling eases into place on browsing pages and in playback menus. Fine scrolling input stays immediate, and RustyFin respects the Windows animation setting.
- Use the mouse Back and Forward buttons to revisit pages, including the selected library poster and scroll position. During playback, Back closes the current player menu or returns to browsing.

## 2026-11-23 - Discover artwork wash and TV posters (`c64f8b6`)

- Recently Added TV uses the same portrait posters as Recently Added Movies. Both rows centre titles and years beneath the artwork and show ratings when available. Series posters also show unwatched episode counts and label ongoing shows with “Present”.
- On Discover, colours from the featured artwork flow behind Continue Watching and Recently Added TV, fading to charcoal by Recently Added Movies. Only Continue Watching has a frosted background, with a soft highlight that follows the focused card.

## 2026-11-23 - Adaptive navigation and poster focus (`8a4e739`)

- Navigation floats over featured artwork and picks up its colour. Scrolling docks the bar at the top and makes it more opaque.
- Focused posters lift slightly when browsing shelves, search results, libraries and related titles with a keyboard or controller.

## 2026-11-23 - Top navigation and title details (`b90681e`)

- Moved navigation to a fixed top bar with Favourites, Collections and server library shortcuts. Additional destinations are available in More.
- Added a More like this poster shelf to movie, series and episode details, using Jellyfin’s recommendations.
- Series details now lead with the episode to resume or play next, including its still, remaining time and progress. Press Enter to play it, or use the arrow keys to browse seasons and episodes.
- Movie details show the selected edition and its media formats beside Play. Open **More** for downloads, watched status, tracks and editing. Cast portraits and trailer stills appear when Jellyfin provides them.
- Returning from title details fades back to the selected library poster.

## 2026-11-23 - Continuous library browsing (`508ccdf`)

- Scroll continuously through the library. The grid renders visible poster rows and fetches nearby titles as you browse.
- Jump to a letter when sorting by title in either direction. Click the A–Z rail, type a letter, or move right from the last poster in a row to use the rail with a controller. The index follows Jellyfin’s sort titles.
- Return from title details to the same poster and scroll position. If the window changed size, the grid keeps the selected poster visible.
- Use Page Up and Page Down to move through the grid one screen at a time, or Home and End to jump to either end.

## 2026-11-23 - Initial RustyFin app (`f0eb323`)

- Added the Windows Jellyfin client with Quick Connect, Discover, library browsing and search, title details, playback progress and saved server profiles.
- Added Direct Play through embedded mpv and a Windows Media Foundation path for Dolby Vision, with audio passthrough and refresh-rate matching.
- Added offline downloads, music playback, Live TV and DVR, and optional connections to Seerr, AniList, MDBList and Discord.
