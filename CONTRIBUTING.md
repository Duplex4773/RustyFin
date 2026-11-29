# Developing RustyFin across three platforms

Windows is the primary target. Windows and Linux run the same GPUI application from `crates/desktop-ui`. Android uses Compose and shares `crates/core` with both desktop clients. Each platform owner decides when to adopt a revision and release it.

| Owner | Responsibilities |
| --- | --- |
| Main / Windows | Shared Jellyfin behavior, ranking, public Rust API and the shared GPUI screens, assets, typography, focus paths and controls. Owns Windows integrations, numbered builds, changelog and installer. |
| Linux | Linux windowing, compositor, libmpv surface, audio and display integration, desktop accessibility and input, credential service, packaging, native tests and releases. Tests the shared screens under Wayland and X11. |
| Android | Kotlin and Compose UI, Rust bindings, Keystore integration, libmpv and Surface lifecycle, APKs, device tests and releases. |

Assign a bug by where the behavior originates. If “Apply to this series” chooses the wrong subtitle language, the Main / Windows chat owns the shared track-selection rule. If core chooses the correct track and captions disappear when Android recreates its Surface, the Android chat owns the fix. Platform owners can fix local issues directly.

## Sharing the desktop UI

Implement new desktop screens and interactions once in `crates/desktop-ui/src/ui`. A layout or glyph issue on both platforms belongs here. A Wayland surface that stays black while its player controls render belongs to Linux. The target-specific adapters live in `crates/desktop-ui/src/platform/{windows,linux}`; the shared player calls the appropriate backend. Keep Linux host changes in that boundary wherever possible. Bring a shared-screen change to Main / Windows with a screenshot, logical viewport, scale and reproduction.

Linux adopts the full desktop Git revision, including its matching core, GPUI patches and workspace lockfile. Use the [desktop integration and parity guide](crates/desktop-ui/README.md). A Linux branch in this repository can merge the handoff commit and use the workspace path dependency. A separate repository must pin the shared crate and reproduce the workspace patches. The Android chat continues to pin core independently.

## Shared player and downloads

Main / Windows owns the playback rules and offline policy in `rustyfin-core`, the shared libmpv command and event client in `rustyfin-mpv`, and the development-only `rustyfin-jellyfin-fixture`. Pin these to the **same commit**. Windows also owns the Media Foundation adapter. Linux owns EGL/render contexts, device selection and compositor integration. Android owns the Kotlin bridge, Surface, audio focus and background scheduling. The fixture runs as a standalone loopback server or inside Rust tests.

The [playback and downloads handoff](crates/mpv/README.md) includes the API contract, test commands and fixture accounts. Run the two-account credits regression on each adoption that affects playback. For a renderer change, also run the real libmpv smoke and exercise the native surface on the target.

## Requesting a shared change

Bring the request to the Main / Windows chat, or link it to an issue or proposed patch in this repository. Include:

- The consuming client, its full core commit SHA, and the user flow that needs the change.
- The public API call or missing capability, the observed result and the expected result.
- A minimal example or sanitized Jellyfin fixture that reproduces it. Include an account or edition collision if that is part of the failure. Replace credentials and authenticated media URLs with fixture values.
- Any known effect on other clients, saved profiles, downloads or playback progress.

The platform owner can supply a failing test or implementation. The core owner integrates the shared fix and its regression test, checks the Windows consumer, and publishes the handoff. This keeps portable behavior in one implementation.

## Publishing a core revision

From the repository root, the core owner runs the locked suites and builds the Windows consumer:

```sh
cargo test --locked --manifest-path crates/core/Cargo.toml
cargo test --locked --manifest-path crates/recommendations/Cargo.toml
cargo test --locked
cargo build --locked --release --bin rustyfin
```

The core suite includes the [external playback fixture](crates/core/tests/client_handoff.rs). When dependencies, TLS or platform-specific code change, inspect the dependency tree and cross-build the core for both consumer targets. Record the target and toolchain used.

Push the tested commit to GitHub. Give both platform chats its full SHA, the previous revision, the changed behavior or API, any migration steps, and verification results. Identify which tests ran on a host, which binaries were only cross-compiled, and which playback paths were exercised on a device. Windows build numbers such as `0.1.3` identify Windows releases. The Git SHA identifies a core handoff.

## Adopting a revision on Linux or Android

1. In the consuming Rust package (the bridge crate on Android), set `rev` to the full SHA from the handoff. The first published handoff is a working example:

   ```toml
   [dependencies]
   rustyfin-core = { git = "https://github.com/Duplex4773/RustyFin.git", rev = "dd60cd6255c67716acf38147ab15061883144588" }
   ```

2. From the consumer workspace, run `cargo metadata --format-version 1` to resolve the edited manifest. Inspect the `rustyfin-core` entry in the consumer's `Cargo.lock`: its Git source should end in `#` followed by that exact SHA. Review the lockfile diff and commit it with the manifest and any client adaptations. Use `--locked` for subsequent Cargo tests and builds.
3. Check out the same SHA in a separate RustyFin worktree to run the core's own tests. Cargo does not run dependency test suites when testing a consuming application. Use the [core integration guide](crates/core/README.md) for the host inputs and playback contract.
4. Test the consuming client on its platform. If adoption fails, keep its previous working pin and send the core owner the failing fixture or platform reproduction.

| Client | Verification for an adoption |
| --- | --- |
| Linux | On native Linux, run `cargo test --locked --manifest-path crates/core/Cargo.toml` in the pinned RustyFin checkout. Run the Linux client's locked tests and build, then exercise the affected flow in its desktop session. For playback changes, verify track selection, fullscreen exit and resume after reopening. |
| Android | Run the pinned core suite on the development host. With the Android NDK toolchain configured, run `cargo test --locked --manifest-path crates/core/Cargo.toml --target aarch64-linux-android --no-run` in the pinned checkout. Build the consuming Rust bridge and APK, run the Android tests, and exercise the affected flow on an emulator or phone. For playback changes, verify Surface recreation, Back navigation and resume. |

For either client, record the adopted SHA, OS or Android API/ABI, test and build results, and what ran with a real renderer. A successful cross-link establishes target compatibility at build time. Device or desktop playback needs its own result.
