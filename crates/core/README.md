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
| Client identity | Pass the device name, durable installation ID and application version in `jellyfin::ClientConfig`. Pass the full server URL, including any reverse-proxy prefix. |
| Directories | Supply writable, app-private `preferences::StorageRoots { data, cache }`. Keep the data root across restarts. Use `Server::profile_path()` for preferences, track rules and downloads. |
| Credentials | Implement `jellyfin::CredentialStore` using the platform vault. Persist the bytes from `Account::encode_for_vault` there and decode them on restore. Give views `Server::identity()` or `Account::profile()`. Both return token-free profile data. |
| Execution | Run network calls, disk I/O and progress reports on worker threads. Sequence Started, Progress and Stopped for each play session. |
| Playback | Supply the renderer, track switching, output/display policy and surface lifecycle. The request's stream indices are Jellyfin source indices. Hosts map those to their player's track IDs. |

## Browsing and playback

1. Construct a `Server`. Use `pair` and `claim` for Quick Connect or `authenticate_by_name` for password sign-in. Pass the returned credential record and the host configuration to `Server::restore`.
2. Browse with `Server::catalog`. For Discover, call `home_items` with each desired `federation::HomeFeed`, then use `home_shelves`, `ranked_shelves` and `lineup::lineup` to combine results. The profile's recommendation preference selects RustyFin or Jellyfin.
3. Keep the item's `origin` when passing it between screens. Resolve it with `Server::source_server` before opening the title. An item ID alone is only meaningful within its server. `Item` JSON omits the transient origin, so retain the account key separately if caching a federated result.
4. Call `prepare_original(item, position, selected)` on the owner. Passing `None` for the last two arguments uses saved playback position and track/edition preferences. The result includes refreshed item details and chapters when available, optional segments and lyrics, the selected source, tracks and the original-file URL. Keep the request alive through playback for live tuner leases. Hand credential-bearing stream and subtitle URLs only to the playback transport.
5. Use the returned `PlaybackReporter` for online sessions. Positions are seconds. The reporter retains the original account, edition and session across UI profile switches. For offline playback, use `Download::progress` with Jellyfin ticks and reconcile with the owning server's `sync_downloads`.

## Platform boundaries

Windows uses reqwest with Schannel. Android and Linux use rustls with bundled WebPKI roots. Private CAs installed only in an Android or Linux system trust store are outside that bundled trust set.

The Main / Windows chat maintains the [shared GPUI desktop UI](../desktop-ui/README.md), including its screens, interactions and assets. Linux uses that UI unchanged and maintains its platform adapters. Both desktop hosts use the shared [libmpv client](../mpv/README.md) with their own native video surfaces.

Windows supplies Credential Manager, platform directory discovery, display checks, WASAPI and Media Foundation. Linux supplies its native windowing, audio and display integration. Android supplies its Kotlin bindings and manages its playback Surface. The core has no player-library or UI dependency. Its shared preference schema retains Windows-specific fields for compatibility with version 1 settings exports.
