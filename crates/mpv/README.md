# Shared playback and downloads

The desktop player uses three layers. `rustyfin-core` prepares the original media, decides when a session advances and binds reports to its owning account. `rustyfin-mpv` runs the libmpv v2 command/event loop. The host supplies the native library, output options, render surface and thread that owns the player. Media Foundation consumes the same core session rules on Windows.

## Client integration

1. Resolve the selected item's origin using `Server::source_server` and call that server's `prepare_original`. Create `SessionRules::default()` for the title and `SessionReports::new(request.reporter.clone())` for the prepared playback session. Carry the rules across surface recreation. Associate renderer callbacks with their session so a delayed EOF from the old renderer cannot complete its successor.
2. Load the trusted native libmpv distribution and pass its handle, the prepared request, profile mpv settings and `OutputOptions` to `Mpv::initialize`. Choose the video output, audio device, initial pause, passthrough and shader directory in the host. Set `profile7_fel` to `None` for ordinary playback, `Some(false)` for a Profile 7 route without mandatory FEL confirmation, or `Some(true)` when confirmation is required. See the [desktop adapter](../desktop-ui/src/player/mpv.rs) for the Windows and Linux options.
3. If using libmpv's render API, get the inputs from `render_context_inputs` and create a `render::RenderContext` before calling `load()`. Release the render context before dropping the player. Keep the client and its callbacks on the owning thread. With `vo=libmpv`, the player reads playback state from property-change events and queues commands so the host can keep rendering while mpv seeks. Android can expose operations through its native bridge, and Linux can use the desktop adapter directly.
4. For a track switch on the current edition, call `select_audio(jellyfin_stream_index)` or `select_subtitle(Some(jellyfin_stream_index))` on the active player. Use `select_subtitle(None)` to turn captions off. Save the choice when it succeeds. Surface a returned error while keeping the session alive. During startup, poll `track_warning.take()` for nonfatal track-selection warnings. Poll the renderer. Submit each report returned by `observe(ready, position_seconds, paused, now)` to the shared `ReportQueue`. A pause change reports immediately. Regular progress is due every ten seconds. Keep authenticated URLs out of logs.
5. Use `offer_next_during_credits` when a next title is available. Call `watch_credits()` on selection. It suppresses the offer and the early outro seek. At natural EOF, dispatch `on_end(autoplay, has_explicit_queue, sleep_due)` once. On an explicit early next action use `claim_end()`. A consumed completion returns no further action. Finish reports on teardown. An unopened session produces no stop. Queue the old session's stop before starting the next renderer. All report destinations come from the prepared request.
6. Create one `downloads::Coordinator` per active profile. Use `save_rule`, `refresh_rules`, `enqueue_group`, `next_transfer`, `offline_group` and `pending` with that profile's records and storage path. Run transfers using `Server::transfer`. The coordinator controls refresh, reconciliation and checkpoint intervals. The host owns scheduling, suspension, cancellation and offline storage permissions. Flush the final checkpoint on stop and reconcile pending progress with the owning server.

The desktop also uses `StreamReplacement` from the shared session module when opening a different edition, track rendition or bitrate. The renderer reports readiness and presentation. The caller commits or restores the previous request and its reporting state. [Shared stream workflow](../core/README.md#hdr-source-facts-and-stream-replacement)

## Fixture and checks

The [core integration test](../core/tests/playback_session.rs) drives two accounts with colliding IDs through Watch credits, duplicate EOF and stop reporting. It also exercises offline sync rules and byte-range resume. The [real libmpv tests](tests/real_playback.rs) switch embedded audio and subtitles in place, check Watch credits across episodes, render through the shared software context, and verify that the host can distinguish decoder exhaustion from an HTTP failure.

~~~sh
cargo test --locked --manifest-path crates/core/Cargo.toml
cargo test --locked -p rustyfin-mpv
RUSTYFIN_TEST_MPV=/path/to/libmpv.so.2 cargo test --locked -p rustyfin-mpv --test real_playback -- --ignored
cargo run --locked -p rustyfin-jellyfin-fixture -- 48096
~~~

In PowerShell, set `$env:RUSTYFIN_TEST_MPV` to the absolute path of your trusted `libmpv-2.dll` before running the same Cargo test.

The fixture listens on loopback. Add `http://127.0.0.1:48096/east` and `http://127.0.0.1:48096/west`. Each account uses its prefix as the username and `fixture-password` as the password. For a USB-connected Android device, run `adb reverse tcp:48096 tcp:48096`. The fixture supports sign-in, catalog and episode lookup, original-file streaming, artwork, downloads and reporting. It provides two-minute synthetic clips with an outro from 100 to 120 seconds on both episodes. `GET /__fixture/reports` returns ordered playback events for assertions. Start a new fixture for an empty event history. Tests can also start an isolated server on an ephemeral port with `Fixture::start()`.

### Desktop subtitle and window-caption regression

Both fixture episodes have a 16:9 SDR video and an external two-line SRT track active from 00:13 to 00:50. The same cue is also available as an embedded SRT track. The sidecar is Jellyfin stream 0, English and Spanish audio are 2 and 3, and the embedded subtitle is 4. Direct Play the first episode, select the external subtitle, seek to 00:41.700 and pause. At 125% display scaling, check windowed and maximized at 4K. Both lines must clear the top of the dock. Resume, move the pointer outside the dock and let the controls fade while the cue is still active. Both lines must return to the normal bottom position. Repeat after switching to the second episode.

On Windows, inspect the native mpv child with UI Automation from startup through the switch. Its pane name must be `RustyFin Player` on both episodes. Compare names in memory and record only counts or a pass/fail result. A full accessibility dump may include sensitive media identifiers on old builds. The headless libmpv test also checks the media and window title properties on both loads.

A host attaching a software render context should call `load_with_shader_support(false)` and omit GPU shader controls. GPU renderers use `load()` as before.

The Windows and Linux hosts use `Mpv::initialize_hardware_video`. It disables software video decoding fallback and waits for the confirmed active hardware decoder before reporting readiness. `HardwareVideoDecoderUnavailable` tells the host it can try Jellyfin transcoding for an eligible original. A software render context can still display hardware-decoded copy-back frames. Hosts that own a different decoder policy can continue using `Mpv::initialize`.

Linux's OpenGL renderer uses `opengl_with_updates` to receive `vo-passes` diagnostics from libmpv. Its wake callback queues work for the UI thread, which services mpv even while the player is paused or hidden. To check the diagnostics, play the fixture at more than 1.3× source size, select FSRCNNX 8, then open Performance. The status should report Running with the pass count. Hover Pass timings to see the individual render passes. Timings appear when the renderer supplies them.

On Linux, video playback allows mpv to use its silent output when the selected audio device cannot open. The desktop player shows an audio warning alongside its controls while this output is active. The shared player still requires a natural EOF event before completing the session. To verify the graphical path, use an isolated session with no reachable audio device. Play East episode 1, select English (SRT), pause near 01:52.6, and choose Watch credits. Resume and check that the final episode-1 stop precedes one episode-2 start, both on East. Selecting a different subtitle can reopen the player, so count the final stop from the play session active when you choose Watch credits.
