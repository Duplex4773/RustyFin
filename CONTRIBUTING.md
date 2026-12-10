# Developing RustyFin across three platforms

Windows is the primary target. Windows and Linux run the same GPUI application from `crates/desktop-ui`. Android uses Compose and shares `crates/core` with both desktop clients. Use one repository with `main` as the integration branch. Linux and Android develop in their own branches and worktrees. Platform owners decide when their change or package is ready for handoff.

| Chat | Responsibilities |
| --- | --- |
| Main / Windows | Leads new feature development. Owns shared Jellyfin behavior, recommendations, public Rust APIs, the shared GPUI screens and assets, playback and download policy, the shared libmpv client and test fixtures. Owns Windows-specific integrations, the shared base version, the Windows changelog, the installer and Windows validation. |
| Linux | Adopts the shared desktop revision. Owns Linux windowing, compositor and libmpv surface integration, audio and display, accessibility and input, the credential service, packaging and native testing on Wayland and X11. |
| Android | Owns Kotlin and Compose, the Rust bridge and its dependency pins, Keystore, libmpv and Surface lifecycle, audio focus and background scheduling, APK packaging and device testing. |
| GitHub publishing | Receives handoffs, verifies which source commit and package go together, and handles GitHub source pushes, tags, release notes and asset uploads. |

Assign a bug by where the behavior originates. If “Apply to this series” chooses the wrong subtitle language, the Main / Windows chat owns the shared track-selection rule. If core chooses the correct track and captions disappear when Android recreates its Surface, the Android chat owns the fix. Platform owners can fix local issues directly.

## Sharing the desktop UI

Implement new desktop screens and interactions once in `crates/desktop-ui/src/ui`. A layout or glyph issue on both platforms belongs here. A Wayland surface that stays black while its player controls render belongs to Linux. The target-specific adapters live in `crates/desktop-ui/src/platform/{windows,linux}`. The shared player calls the appropriate backend. Keep Linux host changes in that boundary wherever possible. Bring a shared-screen change to Main / Windows with a screenshot, logical viewport, scale and reproduction.

In the Linux worktree, merge the full shared desktop commit, including its core, GPUI patches and workspace lockfile. Build using the workspace path dependencies. Use the [desktop integration and parity guide](crates/desktop-ui/README.md) for native setup and the Wayland and X11 checks. Linux packages build the [pinned libmpv presenter](vendor/mpv-wayland/README.md). Keep the patch, library and Rust host ABI matched when updating it.

## Shared player and downloads

Main / Windows owns the playback rules and offline policy in `rustyfin-core`, the shared libmpv command and event client in `rustyfin-mpv`, and the development-only `rustyfin-jellyfin-fixture`. Use the same source revision for these crates. Windows also owns the Media Foundation adapter. The fixture runs as a standalone loopback server or inside Rust tests.

The [playback and downloads handoff](crates/mpv/README.md) includes the API contract, test commands and fixture accounts. Run the two-account credits regression on each adoption that affects playback. For a renderer change, also run the real libmpv smoke and exercise the native surface on the target.

The [shared policy guide](crates/core/README.md#shared-policies) covers per-address recovery, the offline catalog snapshot, verified downloads, adaptive bitrate, playback summaries and title progress. Adopt the shared rule in the host adapter and check the affected UI with the loopback Jellyfin fixture. Use a separate test profile and synthetic account.

For a stream replacement change, exercise a request that negotiates successfully but fails before presenting. Check that play resumes on the previous request with the same reporting session. For a successful replacement, verify the stop and start ordering. [Playback fixture and ownership](crates/mpv/README.md#fixture-and-checks)

When changing download retries or Quick Connect, test a transfer interrupted at one address and a pairing attempt cancelled before Jellyfin approves it. The shared policy owns the outcome. The host controls its worker and credential storage.

## Requesting a shared change

Bring the request to the Main / Windows chat, or link it to an issue or proposed patch in this repository. Include the following.

- The consuming client, its full core commit SHA, and the user flow that needs the change.
- The public API call or missing capability, the observed result and the expected result.
- A minimal example or sanitized Jellyfin fixture that reproduces it. Include an account or edition collision if that is part of the failure. Replace credentials and authenticated media URLs with fixture values.
- Any known effect on other clients, saved profiles, downloads or playback progress.

The platform owner can supply a failing test or implementation. Main / Windows integrates the shared fix and its regression test, checks the Windows consumer and prepares the shared source handoff.

## Preparing a shared source handoff

From the repository root, Main / Windows runs the locked suites and builds the Windows consumer.

```sh
cargo test --locked --manifest-path crates/core/Cargo.toml
cargo test --locked --manifest-path crates/recommendations/Cargo.toml
cargo test --locked --workspace
cargo build --locked --release --bin rustyfin
```

When validating from a second worktree on Windows, set a worktree-specific `--target-dir` for the test commands. This avoids reusing a fixture compiled from a different revision in another checkout.

The core suite includes the [external playback fixture](crates/core/tests/client_handoff.rs). When dependencies, TLS or platform-specific code change, inspect the dependency tree and cross-build the core for both consumer targets. Record the target and toolchain used.

Send the new full SHA, previous revision, changed behavior or APIs, migration steps and verification results to the GitHub publishing chat as a source handoff. Share the published SHA and the same adoption notes with Linux and Android.

## Adopting a shared revision

### Linux

From the Linux worktree, merge the chosen desktop commit as described in [Sharing the desktop UI](#sharing-the-desktop-ui). On native Linux, run the locked core suite and the Linux client's locked tests and build. Exercise the affected flow in the desktop session. For playback changes, verify track selection, fullscreen exit and resume after reopening. Record the adopted SHA, distro, architecture, compositor, GPU and which paths ran with a real renderer.

### Android

1. In the Rust bridge manifest, use `https://github.com/Duplex4773/RustyFin.git` and set `rev` to the full published shared commit SHA. When the bridge also uses `rustyfin-mpv`, use the same Git URL and revision for both crates.
2. From the bridge workspace, run `cargo metadata --format-version 1` to resolve the manifest. Check that the shared dependency entries in the bridge's `Cargo.lock` resolve to the exact SHA. Review and commit the lockfile with the manifest and any client adaptations. Use `--locked` for subsequent builds and tests.
3. Run the core suite at that SHA in a separate RustyFin worktree. Cargo does not run dependency test suites when testing a consuming application. With the Android NDK configured, run `cargo test --locked --manifest-path crates/core/Cargo.toml --target aarch64-linux-android --no-run` there. See the [core integration guide](crates/core/README.md) for the host inputs and playback contract.
4. Build the bridge and APK, run the Android tests and exercise the affected flow on an emulator or phone. For playback changes, verify Surface recreation, Back navigation and resume. Record the core SHA, device or emulator, Android API level, ABIs and which playback paths ran. Record successful cross-compilation separately from device results.

If adoption fails on either platform, keep the last working revision for that platform and send Main / Windows the failing fixture or reproduction.

## GitHub publishing

Queue tested source and package handoffs as separate turns using `codex queue --thread <chat-UUID> --message <text>`. If queuing is unavailable, save the handoff locally and report its path.

Hand off from the implementation worktree to the **GitHub publishing chat** when the source or package is ready. Source pushes and package releases can happen independently. Each platform sets its own release schedule. Published packages appear on [GitHub Releases](https://github.com/Duplex4773/RustyFin/releases).

Main / Windows owns the shared three-part `VERSION` and increments the patch number for every fix applied to Main / Windows, including Windows-only fixes. A fix on `0.1.13` advances the base to `0.1.14`. Linux and Android use `0.1.14` when they adopt that shared source. Commit the three-part `VERSION` with the Main / Windows fix and carry it into each adopting checkout.

On an unchanged shared base, Linux and Android can append their own positive hotfix counter. For example, Android can ship `0.1.13.1` and `0.1.13.2` while Linux independently ships its own `0.1.13.1`. The first hotfix for each platform on a new base starts at `1`.

Every handoff includes the following.

- **Publishing request** — source only or source and a package, the platform, the branch or ref to push, the full tested commit SHA and any shared revision the client adopts or pins. Commit the intended changes and any manifest, lockfile or version updates before handing over the SHA.
- **Build details** — for a package, give the version, exact artifact filename and path, SHA-256 checksum, target OS and architecture or ABI, and the commands needed to build and package it. Build from the source at the handed-off SHA. For a source-only handoff, give the relevant build or test commands.
- **Platform hotfix** — include the shared base version and its full commit SHA, the exact tested platform commit SHA, and the resulting four-part version.
- **Verification** — give the checks actually run, their results, the OS or device used for native testing, known gaps and a short summary for the release notes. Report cross-compilation and real playback separately.

| Platform | Include with a package handoff |
| --- | --- |
| Windows | The x64 installer, matching installer and executable versions, the committed `VERSION`, the changelog entry and the Windows install or upgrade checks performed. A direct locked Cargo build uses the committed version when rebuilding an existing release commit. |
| Linux | The package format, architecture, supported distro or runtime dependencies, installation instructions and the Wayland and X11 checks performed. |
| Android | The APK, `versionName` and `versionCode`, supported ABIs, minimum Android version, signing type and install or upgrade results. Identify a debug or prototype APK as a preview. |

The GitHub publishing chat checks the commit, version and artifact, then pushes the requested source refs. For a package release it tags the exact build commit using a platform-prefixed tag such as `windows-v0.1.13`, `linux-v0.1.13.1` or `android-v0.1.13.1`, then publishes the package, SHA-256 checksum and release notes to GitHub.

The [shared updater](crates/core/README.md#github-releases-updater) uses stable platform tags, the retail filenames and the SHA-256 digest GitHub records for each uploaded asset. For Windows in-app upgrades, the launcher and Inno installer need valid Authenticode signatures from the same approved project certificate. Mark preview releases as prereleases.

## Release builds and privacy

Main / Windows, Linux and Android can build, install and test binaries and packages privately using their platform development workflows. Local test builds may be unsigned where the platform allows it. An installable Android test APK can use the standard debug signature. Keep test artifacts private and reserve the Android project release key for packages prepared for publication.

Git Control runs this procedure for every source push and for every package headed to GitHub, including public previews. Run these commands from the RustyFin checkout with Python 3.12 or newer. Build release packages in a dedicated release environment with project-controlled tools and signing identities.

1. Before a source push, use the exact destination tip as the base and the proposed push commit as the tip.

   ~~~text
   python scripts/release.py --private-markers PRIVATE_FILE source REMOTE_BASE PROPOSED_TIP --public-name GITHUB_DISPLAY_ALIAS
   ~~~

   Supply `--public-name` once per approved public alias. Authors and committers must use their GitHub no-reply addresses. Review the commits, filenames, attachments and media metadata for information the scanner cannot infer, including personal names, account IDs and comments. Keep the marker file outside Git and list known private names, emails, machine and workspace paths, and service identifiers one per line. Preserve public license and attribution text.

2. Build from the full tested commit. The command creates an isolated checkout, uses the pinned Rust toolchain and locked dependencies, remaps Rust build paths and strips release debug data. Cargo's `trim-paths` currently requires nightly. [Rust source path remapping](https://doc.rust-lang.org/rustc/remap-source-paths.html) · [Cargo trim-paths](https://doc.rust-lang.org/cargo/reference/unstable.html#trim-paths)

   ~~~text
   python scripts/release.py --private-markers PRIVATE_FILE build PLATFORM --commit TESTED_SHA --out PRIVATE_OUTPUT
   ~~~

   Use `windows`, `linux` or `android` for `PLATFORM`.

   For a Linux or Android hotfix, add `--hotfix N --base-commit SHARED_BASE_SHA`. `--commit` still identifies the tested platform commit. For a local Linux Cargo build, set `RUSTYFIN_BUILD_VERSION` to the full four-part version. For a local Android build, pass `-Hotfix N` to `android/Build-Android.ps1`.

   - **Windows** builds with the committed `VERSION`, the locked Rust workspace, MSVC and the Inno compiler, templates and unpacker pinned in [Windows retail inputs](installer/windows-x64-retail-inputs.json). Add `--windows-inputs DIRECTORY` with the independently source-built libmpv, FFmpeg, bridge and notices in the pinned layout. Supply `RUSTYFIN_INNO_ISCC` and `RUSTYFIN_INNOUNP` for the pinned tools. Build emits an inspected unsigned installer and a local member inventory. Setup requires the separately installed Microsoft Visual C++ x64 runtime at the version in the manifest or newer.
     For signing, extract the inspected staged launcher into `target/release` of an isolated checkout of the same commit and sign it in the signing step. Rebuild Setup with `scripts/Build-Installer.ps1 -WindowsInputs DIRECTORY -IsccPath ISCC`, then sign the outer installer. Use the same approved certificate on the launcher and Setup. Set `RUSTYFIN_AUTHENTICODE_SHA256` and run final verification from the exact source checkout. Use `--inventory PRIVATE_INVENTORY` on `verify windows` to bind the extracted members, source, signer and scanner hashes to the final package SHA-256. Exact signed-package smoke testing and publication approval remain separate.
   - **Linux** builds on x86_64 Linux with the desktop build dependencies. The release is a `.tar.gz` containing the binary, shaders and licenses with neutral archive metadata. The Linux handoff identifies the distro and runtime dependencies tested.
   - **Android** builds on x64 Windows from a commit with Android release mode. Install the pinned JDK, SDK and NDK. Point `ANDROID_BUILD_TOOLS` to the selected SDK Build Tools directory. Use a project certificate with project-only identity fields and set `RUSTYFIN_ANDROID_SIGNER_SHA256` to its approved fingerprint. Set `RUSTYFIN_ANDROID_KEYSTORE`, `RUSTYFIN_ANDROID_KEY_ALIAS`, `RUSTYFIN_ANDROID_STORE_PASSWORD` and, if separate, `RUSTYFIN_ANDROID_KEY_PASSWORD` privately. The verifier checks the finished APK's signature, release app ID, debuggable flag, alignment and contents. [Android APK signing](https://developer.android.com/tools/apksigner)

3. Have the platform chat test the final package. Before publishing, recheck the exact final artifact and compare its digest with the tested package.

   ~~~text
   python scripts/release.py --private-markers PRIVATE_FILE verify PLATFORM FINAL_PACKAGE
   ~~~

   A privacy finding, an unreadable package, an unapproved signature or a changed digest blocks publication. Review release notes and extra assets for private information. Keep raw logs, credentials, signing keys, debug symbols and path-mapping files local.
