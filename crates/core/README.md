# rustyfin-core

A blocking Rust API for Jellyfin clients. The Windows app uses this crate for authentication, Browse, Discover, recommendations, preferences, downloads, playback preparation and reporting. Ranking still comes from the sibling `rustyfin-recommendations` crate.

## Integrating a host

For client ownership, shared change requests, Git pins and per-platform verification, see the [cross-platform development workflow](../../CONTRIBUTING.md).

From a Cargo package at the RustyFin repository root, declare the dependency as follows. Adjust the relative path for a package in a subdirectory.

```toml
[dependencies]
rustyfin-core = { path = "crates/core" }
```

The [external consumer test](tests/client_handoff.rs) is a complete local example. It starts a local HTTP fixture with two account prefixes, authenticates with Quick Connect and a password, round-trips both credential records, browses the same item ID on both servers, selects a saved edition and audio track, resumes, and reports start, progress and stop. It also reopens a legacy download and reconciles pending progress after a restart. Run it with `cargo test --locked --manifest-path crates/core/Cargo.toml --test client_handoff`.

| Host input | Contract |
| --- | --- |
| Client identity | Pass the device name, durable installation ID and application version in `jellyfin::ClientConfig`. Pass the full server URL, including any reverse-proxy prefix. Windows and Linux call `Server::new_for_sign_in` for a stable device session per address. Restore each saved account with its original device ID. |
| Directories | Supply writable, app-private `preferences::StorageRoots { data, cache }`. Keep the data root across restarts. Use `Server::profile_path()` for preferences, track rules and downloads. |
| Credentials | Implement `jellyfin::CredentialStore` using the platform vault. Persist the bytes from `Account::encode_for_vault` there and decode them on restore. Give views `Server::identity()` or `Account::profile()`. Both return token-free profile data. |
| Execution | Run network calls, disk I/O and progress reports on worker threads. Use `session::ReportQueue` to deliver Started, Progress and Stopped in order. |
| Playback | Supply the renderer, output/display policy and surface lifecycle. The request's stream indices are Jellyfin source indices. `rustyfin-mpv` matches embedded track choices to libmpv track IDs. |

## Browsing and playback

1. Construct a `Server`. Use `pair` and `claim` for Quick Connect or `authenticate_by_name` for password sign-in. Pass the returned credential record and the host configuration to `Server::restore`.
   Catalog ownership, `Account::key()`, and the profile directory use the same normalized Jellyfin base address and user ID. The vault record retains the original address for existing credential stores.
2. Browse with `Server::catalog`. For Discover, use `home_state::Home` with the desired `federation::HomeFeed` requests. Submit each result independently so slower accounts can finish after the first shelves appear. The profile's recommendation preference selects RustyFin or Jellyfin. On Top Picks, each returned item can carry a transient structured `recommendation_reason` and a shared caption. [Recommendation integration guide](../recommendations/ORCHESTRATOR.md)
3. Keep the item's `origin` when passing it between screens. Resolve it with `Server::source_server` before opening the title. An item ID alone is only meaningful within its server. `Item` JSON omits the transient origin, so retain the account key separately if caching a federated result.
4. Call `prepare_original(item, position, selected)` on the owner. Passing `None` for the last two arguments uses saved playback position and track/edition preferences. The result includes refreshed item details and chapters when available, optional segments and lyrics, the selected source, tracks and the original-file URL. Keep the request alive through playback for live tuner leases. Hand credential-bearing stream and subtitle URLs only to the playback transport.
5. Use the returned `PlaybackReporter` for online sessions. Positions are seconds. The reporter retains the original account, edition and session across UI profile switches. For offline playback, use `Download::progress` with Jellyfin ticks and reconcile with the owning server's `sync_downloads`.

Desktop profiles store `AppearancePreferences::adaptive_light` and `live_backdrops` independently. Missing fields default to `ArtworkEffect::Off`. Hosts own the artwork sampling, rendering and reduced motion behaviour. Neither setting changes requests or recommendation ranking.

The desktop background uses three more fields in `AppearancePreferences`. Missing `background_light`, `background_intensity` and `background_motion` default to `BackgroundLight::Waterline`, `ArtworkEffect::Vivid` and `BackgroundMotion::Slow`. Hosts should skip drawing at Off intensity and freeze motion when Still, Reduce motion or the system motion preference requires it. Keep the saved speed when motion is suppressed.

Discover Featured returns Movie or Series records. Continuations can promote a series when its parent is available on the same account. Render and open that returned title. Use the separate Continue Watching shelf for episode playback and resume position.

For a series or season, `Server::card_formats` collects `jellyfin::formats::EpisodeFormat` groups during the existing file scan. Each entry in `Formats::episode_formats()` pairs one resolution, range and codec combination with its set of season and episode numbers. A missing field is unknown. Multiple editions can put the same episode in more than one group. Hosts can check `has_unnumbered_episodes()` and use `merge_episode` with one file at a time for offline summaries. The shared desktop UI groups the numbers for display. Other clients can keep using the summary labels without adopting the breakdown.

For a Jellyfin collection, call `Server::collection_lineup` on the owning account. It reads all pages of direct members and sorts by premiere date, with a release-year fallback and undated entries last. Use `Item::collection_year` to display the same year as the sort order and omit placeholder dates. Returned items include their account and user data. Each client decides how to display the lineup or build a queue from it.

To check reachability after restoring a profile, use `Server::libraries_with_timeout` on a worker and pass its error to `jellyfin::failure::classify`. A transport failure before an HTTP status is a `Connection` failure, including when the peer closes the socket after accepting the request. Hosts can use that result to open their offline library. Handle `Unauthorized` and `Forbidden` as account or permission errors.

### Opting into server SDR

Call `Server::prepare_playback` with the owning server, `Item`, optional position in seconds, `PlaybackSelection`, and a `PlaybackPolicy`. `PreferOriginal` keeps Direct Play when available and negotiates one H.264 HLS transcode when Jellyfin denies Direct Play for the resolved edition. Use `RequireServerSdr` when the host has determined that it cannot render the original. The host owns decoder policy. The desktop clients try other available hardware decoders before transcoding.

Hosts that check local decode capabilities can use `Server::prepare_playback_with_preflight` to evaluate the resolved edition before opening its stream. The host supplies a decision for known incompatibilities and can request H.264 or H.265 SDR through `PlaybackOptions`. Both use MPEG-TS HLS for seeking compatibility. `OriginalPlayback::request_server_sdr_with_codec` applies the same codec choice to a runtime retry. The earlier APIs continue to request H.264.

`Server::prepare_playback_with_limits` also accepts an optional `VideoResolution`. Hosts can supply the active playback display's physical dimensions. When the selected finite video exceeds either limit, Jellyfin receives a forced SDR transcode request with both caps. Existing callers can continue using the same preparation APIs.

`Server::prepare_playback_with_stream_limits` additionally accepts `PlaybackLimits::remote_bitrate` in bits per second. With a cap configured, core asks the authenticated owning server whether the current connection is outside its local network. A confirmed remote source above the limit uses a capped transcode. Core can estimate a missing bitrate from file size and runtime. If neither value is available, it enforces the cap through a transcode. A local or unclassified connection follows the caller's existing playback policy. The lower limit wins when a manual bitrate is also selected. A retry from hardware Direct Play carries the confirmed remote cap forward.

`buffering::MpvBufferBudget` provides a forward byte limit and an optional `back_bytes` allowance for remote seekable media. Hosts can apply these as mpv’s forward and back demuxer limits and use the reported buffered ranges for the seekbar.

Use `PlaybackPolicy::RequireCappedServerSdr` for a user-selected bitrate limit. The limit is in bits per second across video and audio. The core forces video and audio encoding and verifies the returned bitrate parameters before adapting the stream.

Match `prepared.request` on `PlaybackRequest::Original` or `PlaybackRequest::ServerSdr`. The latter carries the original source metadata and resume position, the negotiated stream URL and the new session's `PlaybackReporter`. Open HLS at `resume`, in seconds. The audio and subtitle indices describe the Jellyfin source. HLS already contains the requested audio and any burned-in bitmap subtitle. Pass `external_subtitle` to the renderer when present. Send the URLs only to the playback transport.

Pass `sdr.into_renderer_input()` to `rustyfin_mpv::Mpv::initialize` when using the shared libmpv client. The adapter keeps the source indices, sidecar and transcode reporter. `OriginalPlayback::is_server_sdr()` identifies the adapted input. Shared libmpv uses the server's HLS track selection and loads any sidecar. For a different embedded track, prepare a new server SDR session. An adapted input rejects a second call to `request_server_sdr()`.

If the host identifies an unrecoverable codec or display incompatibility after preparing an original, check `OriginalPlayback::can_request_server_sdr()` and call `request_server_sdr()`. It uses the request's owner and edition. Set `resume` to the current position first if playback progressed. An unavailable video decoder reported by shared libmpv is a compatibility failure. HTTP and general playback errors retain their original recovery path. Create `SessionReports` for the stream that opens and observe it only once it is ready. If the original already started, finish its reporting session before starting reports for the transcode. The [two-account fixture](tests/client_handoff.rs) exercises both preparation paths.

## Download renditions and theme media

- Sign in separately at each server address. The core links download records using Jellyfin’s authenticated server ID and user ID. After a successful library probe, the core verifies an unbound profile with the authenticated `Users/Me` response. Legacy profiles without either piece of evidence stay separate until verified. A new sign-in for a linked profile must confirm the saved server ID. Credentials and catalog origins remain address-specific.
- Pass the active profile path to `Download::list`, then use the returned records for playback, progress and transfers. Each record resolves its original storage location, including custom drives. Refresh the list after the first successful library probe. Use `Download::mark_transfer_failed` for an endpoint failure and `set_paused` for a user pause. A switch retries eligible queued originals using the current endpoint and its validator. Conversions restart the current episode. Windows and Linux use this through the shared desktop UI. Separately pinned hosts need to adopt the updated core and retry behaviour.

- For a custom download destination, call `jellyfin::offline::prepare_download_destination` with the profile path and the folder the user chose. Save the folder as the local `Preferences::download_destination`. RustyFin gives each newly queued rendition its own media location under that folder. Keep the profile path when calling `Download` methods. It still contains the library, captions, and progress. The automatic and manual queues use the same setting. Portable settings exports omit the folder.
- Keep using `Server::add_download` for original-file downloads. For an individual video, show `DownloadQuality::ALL` filtered by `is_available_for_codec`, and use `estimate_bytes_with_codec` for the selected source and codec. `SourceCompressed` requests a lower-bitrate Jellyfin encode while targeting the source dimensions. It requires usable dimensions and, when the source bitrate is known, room below that bitrate without triggering Jellyfin's automatic downscaling. Queue the selection with `Server::add_download_with_codec`. `Server::add_download_with_quality` defaults to H.265. The existing `transfer` and `Download::local` methods handle every rendition. Use `Download::storage_key` to distinguish copies in the transfer list. Renditions of the same edition share the offline progress journal. A paused Original can resume by byte range when Jellyfin supplies a validator. A paused conversion restarts.
- For a manual series download, prepare a `downloads::SeriesDownloadPlan` on a worker and display its `quality_estimates`. Call `enqueue` after the user selects a quality. The plan keeps each episode’s saved edition and track selection, and exposes a quality only when every episode supports it. Keep `enqueue_group` for existing original-file group actions.
- Call `Server::detail_theme_media` with the item and separate song and backdrop preferences. Open the returned media in an ambient player that is scoped to the Details view. The requests carry no reporter. Stop the ambient player on navigation or before starting regular playback, and keep authenticated renderer URLs out of UI, logs, and persisted settings.

## Automatic download cleanup and resume rewind

- Use `downloads::save_rule_with_cleanup` to expose the per-series cleanup option. The existing `save_rule` preserves the option on edits. Continue running `refresh_rules` on a background worker. Refresh after a replacement transfer completes or offline completion sync succeeds. Only new automatic copies are eligible. Keep the `OriginalPlayback` returned by `Download::local` alive until the renderer closes so cleanup cannot remove the file during playback. `Download::set_pinned` persists the override and returns the new row.
- For a fresh saved-position video start, use `ResumeRewind::start` to get the renderer offset and a `ResumeCheckpoint`. Call `observe` with the actual ready playhead and use `position` for reports and offline saves. Keep the same checkpoint across renderer restarts and discard it when the user explicitly seeks. Explicit chapter positions and restarts from zero use their supplied position.

## Adaptive remote quality

Hosts can set `PlaybackLimits::detect_remote` to classify finite online video even when no fixed remote limit applies. Feed confirmed buffer stalls to `buffering::RemoteQuality` and use `PlaybackPolicy::AdaptRemote` with a lower bitrate and the active edition and track selection. Core checks the current server connection again and applies the tighter remote cap. Keep the current renderer while negotiating. Open the replacement at the actual playhead, retain the user’s pause state, and report stop and start through their respective session owners.

## Shared policies

| Area | API |
| --- | --- |
| Accounts and catalog | `account` for installation identity and pairing, `failure` for recovery categories, `identity` for account-scoped items and editions, `catalog_pages` for Browse paging and the alphabet index, and `search::ProgressiveSearch` for partial results. |
| Discover and artwork | `home_state::Home` for shelf state and refreshes, `carousel::DwellClock` for featured rotation, `FormatCatalog` for format requests, and `DecodedArtwork` with `ArtworkRequests` for host-owned decoded images. |
| Title details | `Item::related_id`, `DetailExtras`, `TitleFeedback`, `Server::title_organization`, metadata edit and subtitle workflows, and Seerr and AniList library matching. |
| Playback and offline | `ResumeState`, `advance_queue`, `ReportQueue`, buffered-range and read-ahead helpers, chapter and subtitle cues, HDR source facts, `downloads::Coordinator` and `Download::integrity`. |

These APIs can be adopted one flow at a time. Each host owns scheduling, focus, rendering and permission prompts.


### Connection recovery and offline catalog

- Call `Server::probe_libraries` for the selected authenticated address. `LibraryProbe::Online` includes the libraries. `Offline` means the connection timed out, failed or returned a server error. Use `SignInRequired` to renew credentials at that address while keeping saved media accessible. `Failed` retains the error category, including permission errors. Only apply a result to the address that started the probe. The host schedules probes, saves successful sign-ins and activates accounts.
- Use `jellyfin::catalog_cache` with the owning `Server::profile_path()` and `Server::identity().key()`. Cache library results with `remember_libraries`, prefill Browse with `cache_library` and record visited pages with `remember_page` and the appropriate `View`. Read using `cached_catalog` or `cached_page`. Results are bounded and restore the owning origin. For a paged phone UI, slice this local result and retain its total. The cache removes server media paths. It reads existing desktop and Android snapshots. Download address linking still comes from the authenticated server and user identity.
- Use `Download::saved_copy` with `Download::list` and the requested title. `SavedEdition::Require` enforces an edition and `SavedEdition::Prefer` allows another local copy when needed. For a series or season, the shared order favours in-progress episodes, then unwatched episodes, then replays. `playable_on_disk` checks readiness and integrity for offline badges and playback.

### Playback summaries and title progress

- Feed `RemoteQuality::step_down` an eligible automatic-quality sample after the first decoded frame, plus the estimated source bitrate, active rendition cap and confirmed remote cap. It returns an optional lower preset from `BITRATE_LIMITS`. Prepare with `PlaybackPolicy::AdaptRemote`, `OriginalPlayback::media_choice` and the current `ResumeState`. Use `PlaybackPolicy::for_track_change` to retain negotiated quality during a track change. The host owns renderer replacement and ordered reports.
- Use `playback_info::PlaybackSummary` with `Delivery`, the selected original `Source`, the renderer's `VideoFormat` and a host-confirmed `OutputColor`. Keep renderer dimensions and transfer separate from source metadata. Raw compositor output may be `Unreported`. The summary can describe the actual rendition and provide a `TranscodeReason` label. The UI provides the badge and menu.
- Build season progress from `episodes::EpisodeProgress`. Use `spotlight_index` and `following_episodes` with the current episode page and an optional next page. Render at most three following episodes. The host controls focus, scroll jumps, spoiler previews and reduced motion.
- `timeline::chapter_progress` expresses resume progress within a chapter. Use `Item::chapter_tile` with the selected edition when fetching or batching Trickplay sheets. For a synchronous image worker, `Server::chapter_preview_bytes` tries the Jellyfin still and then returns a JPEG from the matching Trickplay tile. Use cached artwork for offline requests.

Windows and Linux consume these policies in the shared desktop code. Android adopted them with its shared 0.1.132 pin.


### Download activity, settings and artwork

- Use `Download::file_status` on a worker for the file state of saved downloads. Keep the active/cancelled transfer and its lifecycle in the host. Use `downloads::activity::TransferRate` for instantaneous speed from monotonic time and cumulative bytes. Use `ActivityHistory::with_completed_cleared` to update the profile's activity file. It reads the existing storage key and enqueue-time map. Clearing the history preserves the media files.
- Use `Preferences::encode_backup` and `decode_backup` for a platform picker that works with bytes, or `export` and `import` for a path. Both use the bounded version 1 format with shared validation. Merge `restore_device_settings` against the receiving profile immediately before saving. Imports apply portable preferences and keep the receiving device's audio endpoint, display, download destination, local shader list and service settings. A custom shader selected on the exporting device is represented as Off in the backup.
- Use `ArtworkPalette::sample` with decoded, tightly packed sRGB RGBA or BGRA pixels. It returns dominant and secondary colours and a horizontal colour centre when the artwork has usable colour. Use `readable_accent` with the actual surface colour for a legible accent. The host draws the background, gradients and transitions.

### HDR source facts and stream replacement

- `jellyfin::hdr::standard_hdr` recognises ordinary HDR10, HDR10+ and HLG tracks. Dolby Vision source facts include `base_layer`, which identifies HDR10, HLG and SDR compatibility separately. Use them with the host's observed decoder, renderer and display capabilities. Windows uses the HDR10 result for its existing compatible base-layer path.
- Capture the current `ResumeState`, `ResumeCheckpoint`, playback request and `SessionReports` only after negotiation succeeds. Put the previous request and reports in `session::StreamReplacement` while the replacement renderer opens. For video, confirm on the first presented frame. Use `finish_previous` and submit its stop before the new session's start. If startup fails or ends prematurely, use `rollback` to reopen the previous request and reuse its reporting state. If the viewer exits during the attempt, finish the previous report. The host owns surfaces and reapplying the playback controls.

Windows and Linux consume these 0.1.133 APIs through the shared desktop. Android consumes them through its bridge and retains its own renderer, activity service and system picker.

### Transfer retries, downloaded groups and pairing

- Run `downloads::attempt::transfer_attempt` on the host worker. A file lock or connection interruption defers the attempt while keeping its partial bytes. A pause keeps the copy paused. A permanent failure marks that rendition at the current address. The worker schedules the returned delay and keeps its own cancellation and account scope.
- Check `Download::playable_on_disk` before offering offline playback or passing copies to `downloads::library::group_ready_downloads`. The transfer's `ready` check alone cannot detect a file that was truncated after completion. The returned groups include the owning account, a representative title, ordered renditions and a count of distinct episodes. Keep activity history independent from the downloaded library.
- Use `jellyfin::account::PairingSession` for Quick Connect polling and the monotonic expiry. Carry a `PairingGeneration` attempt through the worker and check it immediately before saving credentials. Starting another attempt or cancelling advances that generation. A reauthentication attempt also checks the expected saved profile.
- Keep live renderer settings in `session::PlaybackAdjustments`. A host reapplies the snapshot when a stream is reopened, applying only the settings supported by the active renderer. Audio and subtitle offsets are integer milliseconds. Subtitle styling has a defined reset and validated size and opacity.
- Use `ArtworkCache` for new encoded poster and chapter preview writes. The flat-cache read fallback keeps previously saved Android artwork available after an offline upgrade. The host owns decoding and decides whether to request an image from Jellyfin.

## GitHub Releases updater

Use `updater::UpdateClient::check` on a worker with the installed application version and one explicit `UpdateTarget`. The client selects the highest matching stable public GitHub release above the installed version. It compares version components numerically, including the optional positive Android or Linux hotfix counter.

| Target | Tag | Uploaded package |
| --- | --- | --- |
| `WindowsX64Inno` | `windows-v<version>` | `RustyFin-<version>-windows-x64-setup.exe` |
| `LinuxX86_64TarGz` | `linux-v<version>` | `RustyFin-<version>-linux-x86_64.tar.gz` |
| `AndroidApk` | `android-v<version>` | `RustyFin-<version>-android.apk` |

After user approval, call `download(&update, staging, progress)` on a worker. Supply an existing app-private staging directory. Progress reports transferred and expected bytes. The client streams the asset over HTTPS, checks the byte count and compares SHA-256 with the digest in GitHub's release asset metadata. Keep the returned `VerifiedPackage` alive while the platform reads its `path()`. Dropping it removes the temporary file. A failed transfer or digest check leaves no usable package.

The platform owns package identity, signing, permissions and the installer lifecycle. Windows x64 uses this API in Settings and compares Authenticode signing certificates before it opens interactive Inno Setup. Android can adopt it by accepting the release application ID, matching the APK signer to the installed application, requiring a higher `versionCode` and handing off to Android's package installer. A Linux archive adapter should validate its supported installation and archive contents before replacement. Flatpaks and distribution packages use their platform package manager. The updater has no Jellyfin account dependency.

## Platform boundaries

Windows uses reqwest with Schannel. Linux uses rustls with bundled WebPKI roots and the Linux CA store, including a PEM bundle supplied through `SSL_CERT_FILE`. Certificate and hostname verification stay enabled. Android uses rustls with bundled WebPKI roots. Installing a private CA in Android's system trust store alone does not add it to the Rust client.

The Main / Windows chat maintains the [shared GPUI desktop UI](../desktop-ui/README.md), including its screens, interactions and assets. Linux uses that UI unchanged and maintains its platform adapters. Both desktop hosts use the shared [libmpv client](../mpv/README.md) with their own native video surfaces.

Windows supplies Credential Manager, platform directory discovery, display checks, WASAPI and Media Foundation. Linux supplies its native windowing, audio and display integration. Android supplies its Kotlin bindings and manages its playback Surface. The core has no player-library or UI dependency. Its shared preference schema retains Windows-specific fields for compatibility with version 1 settings exports.
