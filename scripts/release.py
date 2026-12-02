#!/usr/bin/env python3
"""Build and verify GitHub release packages. This command never uploads files."""

import argparse
import gzip
import os
import platform
import re
import shutil
import struct
import sys
import tarfile
import tempfile
import zipfile
from pathlib import Path

sys.dont_write_bytecode = True

from release_privacy import PrivacyScan, ReleaseError, SHA, check_source, file_hash, full_commit, run

VERSION = re.compile(r"(?:0|[1-9][0-9]*)(?:\.(?:0|[1-9][0-9]*)){2}")
HOTFIX = re.compile(r"[1-9][0-9]*")
FINGERPRINT = re.compile(r"[0-9a-f]{64}")
ROOT = Path(__file__).resolve().parents[1]
BUILD_ENVIRONMENT = frozenset("""
    ALLUSERSPROFILE ANDROID_HOME ANDROID_NDK_HOME ANDROID_SDK_ROOT APPDATA CARGO_HOME
    COMMONPROGRAMFILES COMMONPROGRAMFILES(X86) COMSPEC GRADLE_USER_HOME HOME
    HOMEDRIVE HOMEPATH JAVA_HOME LANG LC_ALL LOCALAPPDATA NUMBER_OF_PROCESSORS OS PATH PATHEXT
    PROCESSOR_ARCHITECTURE PROGRAMDATA PROGRAMFILES PROGRAMFILES(X86) PROGRAMW6432 RUSTUP_HOME
    SYSTEMDRIVE SYSTEMROOT TEMP TMP TMPDIR USERPROFILE WINDIR
""".split())


def required(name):
    value = os.environ.get(name)
    if not value:
        raise ReleaseError(f"Set {name} for this release step.")
    return value


def tool(value):
    result = shutil.which(value)
    if not result:
        raise ReleaseError(f"A required tool is missing ({Path(value).name}).")
    return result


def signing_fingerprint(variable):
    fingerprint = required(variable).replace(":", "").lower()
    if not FINGERPRINT.fullmatch(fingerprint):
        raise ReleaseError(f"{variable} must contain an approved SHA-256 certificate fingerprint.")
    return fingerprint


def read_pe_header(path):
    with path.open("rb") as stream:
        header = stream.read(64)
        if len(header) < 64 or header[:2] != b"MZ":
            raise ReleaseError("A Windows release file is missing its PE header.")
        stream.seek(struct.unpack_from("<I", header, 60)[0])
        if stream.read(4) != b"PE\0\0":
            raise ReleaseError("A Windows release file has an invalid PE signature.")
        coff = stream.read(20)
        optional = stream.read(struct.unpack_from("<H", coff, 16)[0])
    magic = struct.unpack_from("<H", optional)[0]
    if magic not in (0x10B, 0x20B):
        raise ReleaseError("Unsupported PE format.")
    directories = 96 if magic == 0x10B else 112
    return len(optional) >= directories + 40 and bool(struct.unpack_from("<II", optional, directories + 32)[1])


def verify_windows_identity(file):
    if read_pe_header(file):
        expected = signing_fingerprint("RUSTYFIN_AUTHENTICODE_SHA256")
        env = {**os.environ, "RUSTYFIN_VERIFY_PE": str(file)}
        command = (
            "$s = Get-AuthenticodeSignature -LiteralPath $env:RUSTYFIN_VERIFY_PE; "
            "if ($s.Status -ne 'Valid' -or $null -eq $s.SignerCertificate) { exit 1 }; "
            "[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($s.SignerCertificate.RawData))"
        )
        digest = run(["pwsh", "-NoProfile", "-NonInteractive", "-Command", command],
                     capture=True, env=env, label="Authenticode validation").decode().strip().lower()
        if digest != expected:
            raise ReleaseError("A first-party Windows file uses an unapproved signing certificate.")


def android_tools():
    build_tools = Path(required("ANDROID_BUILD_TOOLS")).resolve()
    suffix = ".exe" if os.name == "nt" else ""
    java_home = os.environ.get("JAVA_HOME")
    java = tool(str(Path(java_home) / "bin" / f"java{suffix}") if java_home else f"java{suffix}")
    signer = build_tools / "lib" / "apksigner.jar"
    if not signer.is_file():
        raise ReleaseError("ANDROID_BUILD_TOOLS must point to the selected Android SDK Build Tools folder.")
    return [java, "-jar", signer], build_tools / f"zipalign{suffix}", build_tools / f"aapt{suffix}"


def verify_android(file, version=None):
    sign, zipalign, aapt = android_tools()
    expected = signing_fingerprint("RUSTYFIN_ANDROID_SIGNER_SHA256")
    info = run([*sign, "verify", "--print-certs", file], capture=True, label="APK signature verification")
    signers = re.findall(rb"(?m)^Signer #\d+ certificate SHA-256 digest:\s*([0-9a-fA-F]{64})", info)
    if [value.lower() for value in signers] != [expected.encode()]:
        raise ReleaseError("The APK must have exactly one approved project signer.")
    badging = run([aapt, "dump", "badging", file], capture=True, label="APK manifest verification")
    if b"application-debuggable" in badging or not badging.startswith(b"package: name='org.rustyfin.app' "):
        raise ReleaseError("The APK is debuggable or uses a non-release application ID.")
    if version is not None and f" versionName='{version}'".encode() not in badging.splitlines()[0]:
        raise ReleaseError("The APK versionName does not match the requested version.")
    run([zipalign, "-c", "-P", "16", "4", file], quiet=True, label="APK alignment verification")


def verify_artifact(kind, file, scan, version=None):
    suffix = {"windows": "-windows-x64-setup.exe", "linux": ".tar.gz", "android": ".apk"}[kind]
    if not file.is_file() or not file.name.endswith(suffix):
        raise ReleaseError("The artifact name or format does not match the selected platform.")
    scan.file(file)
    if kind == "android":
        verify_android(file, version)
    if kind == "windows":
        verify_windows_identity(file)
        unpacker = tool(os.environ.get("RUSTYFIN_INNOUNP", "innounp"))
        with tempfile.TemporaryDirectory(prefix="rustyfin-inspect-") as temporary:
            destination = Path(temporary)
            run([unpacker, "-x", "-a", "-b", "-m", "-n", "-q", file],
                cwd=destination, quiet=True, label="Inno installer extraction")
            binary_names = set()
            for entry in sorted(destination.rglob("*")):
                relative = entry.relative_to(destination).as_posix()
                if entry.is_symlink() or entry.is_junction():
                    raise ReleaseError("An installer contains a filesystem link.")
                if entry.is_file():
                    scan.file(entry, relative)
                    binary_names.add(entry.name.lower())
                    if entry.name.lower() in {"rustyfin.exe", "rustyfin-media.dll"}:
                        verify_windows_identity(entry)
            if not {"rustyfin.exe", "rustyfin-media.dll", "libmpv-2.dll"} <= binary_names:
                raise ReleaseError("The installer could not be fully unpacked into the expected payload.")
    return file_hash(file)


def rust_environment(checkout, kind):
    env = {name: value for name, value in os.environ.items() if name.upper() in BUILD_ENVIRONMENT}
    env.update(
        CARGO_TARGET_DIR=str(checkout / "target"),
        CARGO_PROFILE_RELEASE_DEBUG="0",
        CARGO_PROFILE_RELEASE_STRIP="symbols",
        CARGO_PROFILE_RELEASE_INCREMENTAL="false",
    )
    sysroot = Path(run(["rustc", "--print", "sysroot"], cwd=checkout, env=env,
                       capture=True, label="Pinned Rust toolchain lookup").decode().strip())
    roots = {
        checkout: "rustyfin-src",
        Path(env.get("CARGO_HOME", Path.home() / ".cargo")).resolve(): "rustyfin-dependencies",
        sysroot: "rust-toolchain",
    }
    flags = []
    for source, replacement in sorted(roots.items(), key=lambda item: len(str(item[0]))):
        aliases = {str(source), source.as_posix()}
        if os.name == "nt":
            aliases.add("\\\\?\\" + str(source))
        flags.extend(f"--remap-path-prefix={alias}={replacement}" for alias in sorted(aliases))
    if kind == "windows":
        flags.append("-Clink-arg=/DEBUG:NONE")
    env["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join(flags)
    if kind == "linux":
        # GCC and Clang use this for C/C++ compiled by Rust dependencies.
        native_flags = f'-ffile-prefix-map="{checkout}"=rustyfin-src'
        env["CFLAGS"] = env["CXXFLAGS"] = native_flags
    return env


def package_linux(checkout, artifact):
    target = checkout / "target/release"
    files = {
        "rustyfin": target / "rustyfin",
        "libmpv-rustyfin.so.2": target / "libmpv-rustyfin.so.2",
        "LICENSE": checkout / "LICENSE",
    }
    mpv_recipe = checkout / "vendor/mpv-wayland"
    files.update((f"vendor/mpv-wayland/{file.name}", file) for file in mpv_recipe.iterdir() if file.is_file())
    assets = checkout / "assets"
    shaders = assets / "shaders"
    if not shaders.is_dir():
        raise ReleaseError("The release source is missing its shaders directory.")
    files.update((file.relative_to(assets).as_posix(), file) for file in shaders.rglob("*") if file.is_file())
    with artifact.open("wb") as destination, gzip.GzipFile(fileobj=destination, filename="", mode="wb", mtime=0) as gzip_file:
        with tarfile.open(fileobj=gzip_file, mode="w", format=tarfile.USTAR_FORMAT) as package:
            for name, file in sorted(files.items()):
                entry = tarfile.TarInfo(name)
                entry.mode = 0o755 if name == "rustyfin" else 0o644
                entry.size = file.stat().st_size
                with file.open("rb") as content:
                    package.addfile(entry, content)


def release_version(kind, checkout, hotfix, base_commit):
    base = (checkout / "VERSION").read_text(encoding="utf-8").strip()
    if not VERSION.fullmatch(base) or any(int(part) > 65535 for part in base.split('.')):
        raise ReleaseError("The committed VERSION must have three components that fit in 16 bits.")
    if hotfix is None:
        if base_commit is not None:
            raise ReleaseError("Use --base-commit with --hotfix.")
        return base
    if kind == "windows" or not HOTFIX.fullmatch(hotfix):
        raise ReleaseError("Use a positive --hotfix counter without leading zeros for Linux or Android.")
    if base_commit is None or not SHA.fullmatch(base_commit) or full_commit(checkout, base_commit) != base_commit:
        raise ReleaseError("Use the full shared base commit SHA with --base-commit.")
    committed_base = run(["git", "show", f"{base_commit}:VERSION"], cwd=checkout,
                         capture=True, label="Shared base version lookup").decode().strip()
    if committed_base != base:
        raise ReleaseError("The shared base commit and platform commit must have the same VERSION.")
    return f"{base}.{hotfix}"


def build_package(kind, checkout, temporary, env, version, hotfix):
    env["SOURCE_DATE_EPOCH"] = run(["git", "show", "-s", "--format=%ct", "HEAD"], cwd=checkout,
                                   capture=True, label="Source timestamp lookup").decode().strip()
    if kind == "android":
        signing_fingerprint("RUSTYFIN_ANDROID_SIGNER_SHA256")
        sign, zipalign, _ = android_tools()
        keystore = Path(required("RUSTYFIN_ANDROID_KEYSTORE")).resolve(strict=True)
        alias = required("RUSTYFIN_ANDROID_KEY_ALIAS")
        required("RUSTYFIN_ANDROID_STORE_PASSWORD")
        source_scan = PrivacyScan(roots=(checkout,))
        for name in ("Cargo.toml", "Cargo.lock"):
            source_scan.file(checkout / "crates/android-bridge" / name, name)
        command = ["pwsh", "-NoProfile", "-NonInteractive", "-File", "android/Build-Android.ps1", "-Release"]
        if hotfix is not None:
            command.extend(("-Hotfix", hotfix))
        run(command, cwd=checkout, env=env, label="Android release build")
        unsigned = checkout / "android/app/build/outputs/apk/release/app-release-unsigned.apk"
        aligned = temporary / "aligned.apk"
        artifact = temporary / f"RustyFin-{version}-android.apk"
        run([zipalign, "-P", "16", "-f", "4", unsigned, aligned], quiet=True, label="APK alignment")
        command = [*sign, "sign", "--ks", keystore, "--ks-key-alias", alias,
                   "--ks-pass", "env:RUSTYFIN_ANDROID_STORE_PASSWORD", "--out", artifact]
        if os.environ.get("RUSTYFIN_ANDROID_KEY_PASSWORD"):
            command.extend(("--key-pass", "env:RUSTYFIN_ANDROID_KEY_PASSWORD"))
        run([*command, aligned], quiet=True, label="Project APK signing")
        return artifact
    if kind == "linux":
        env["RUSTYFIN_BUILD_VERSION"] = version
    run(["cargo", "build", "--locked", "--release", "--bin", "rustyfin"], cwd=checkout,
        env=env, label=f"{kind} release build")
    if kind == "windows":
        for script in ("Get-Mpv.ps1", "Get-NativeMedia.ps1", "Build-Installer.ps1"):
            args = [] if script == "Build-Installer.ps1" else ["-OutputDirectory", str(checkout / "target/release")]
            run(["pwsh", "-NoProfile", "-NonInteractive", "-File", f"scripts/{script}", *args],
                cwd=checkout, env=env, label=script)
        return checkout / "target/installer" / f"RustyFin-{version}-windows-x64-setup.exe"
    actual = run([checkout / "target/release/rustyfin", "--version"], cwd=checkout, env=env,
                 capture=True, label="Linux executable version check").decode().strip()
    if actual != f"RustyFin {version}":
        raise ReleaseError("The Linux executable does not report the requested version.")
    run(["bash", "vendor/mpv-wayland/build.sh", checkout / "target/release"], cwd=checkout,
        env=env, label="RustyFin Wayland libmpv build")
    artifact = temporary / f"RustyFin-{version}-linux-x86_64.tar.gz"
    package_linux(checkout, artifact)
    return artifact


def build(kind, commit, output, markers_file, hotfix=None, base_commit=None):
    if not SHA.fullmatch(commit) or full_commit(ROOT, commit) != commit:
        raise ReleaseError("Use the full release commit SHA.")
    expected_host = "Linux" if kind == "linux" else "Windows"
    if platform.system() != expected_host or platform.machine().lower() not in {"amd64", "x86_64"}:
        raise ReleaseError(f"Use an x64 {expected_host} build host.")
    if kind == "windows":
        tool(os.environ.get("RUSTYFIN_INNOUNP", "innounp"))
    output = output.resolve()
    with tempfile.TemporaryDirectory(prefix="rustyfin-release-") as folder:
        temporary = Path(folder)
        checkout = temporary / "source"
        run(["git", "clone", "--quiet", "--shared", "--no-checkout", ROOT, checkout],
            quiet=True, label="Isolated source checkout")
        run(["git", "checkout", "--quiet", "--detach", commit], cwd=checkout,
            quiet=True, label="Exact release commit checkout")
        version = release_version(kind, checkout, hotfix, base_commit)
        artifact = build_package(kind, checkout, temporary, rust_environment(checkout, kind), version, hotfix)
        scan = PrivacyScan(markers_file, (ROOT, temporary))
        digest = verify_artifact(kind, artifact, scan, version)
        output.mkdir(parents=True, exist_ok=True)
        destination = output / artifact.name
        if destination.exists():
            raise ReleaseError("A package with this release filename already exists.")
        with tempfile.NamedTemporaryFile(dir=output, prefix=".rustyfin-", suffix=".partial", delete=False) as staged:
            staging_file = Path(staged.name)
            try:
                with artifact.open("rb") as source:
                    shutil.copyfileobj(source, staged)
            except BaseException:
                staged.close()
                staging_file.unlink(missing_ok=True)
                raise
        try:
            if file_hash(staging_file) != digest:
                raise ReleaseError("The copied artifact hash changed.")
            # Link the verified bytes into place atomically and refuse to overwrite an existing package.
            os.link(staging_file, destination)
        finally:
            staging_file.unlink(missing_ok=True)
        print(f"{digest}  {artifact.name}")
        print(f"Verified {kind} {version} from commit {commit}.")
        if base_commit is not None:
            print(f"Shared base {version.rsplit('.', 1)[0]} from commit {base_commit}.")


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--private-markers", type=Path, help="private local text file, one prohibited marker per line")
    actions = cli.add_subparsers(dest="action", required=True)
    source = actions.add_parser("source", help="check every commit in a proposed source push")
    source.add_argument("base")
    source.add_argument("tip")
    source.add_argument("--public-name", required=True, action="append")
    platforms = ("windows", "linux", "android")
    compile_release = actions.add_parser("build", help="build and verify a package from the exact commit")
    compile_release.add_argument("platform", choices=platforms)
    compile_release.add_argument("--commit", required=True)
    compile_release.add_argument("--hotfix", help="positive platform hotfix counter for Linux or Android")
    compile_release.add_argument("--base-commit", help="full shared base commit SHA for a hotfix")
    compile_release.add_argument("--out", type=Path, required=True)
    verify = actions.add_parser("verify", help="inspect a final package and print its SHA-256")
    verify.add_argument("platform", choices=platforms)
    verify.add_argument("artifact", type=Path)
    args = cli.parse_args()
    try:
        if args.action == "build":
            build(args.platform, args.commit, args.out, args.private_markers, args.hotfix, args.base_commit)
        else:
            scan = PrivacyScan(args.private_markers, (ROOT,))
            if args.action == "source":
                check_source(ROOT, args.base, args.tip, set(args.public_name), scan)
            else:
                artifact = args.artifact.resolve(strict=True)
                print(f"{verify_artifact(args.platform, artifact, scan)}  {artifact.name}")
        return 0
    except ReleaseError as error:
        print(f"Release blocked. {error}", file=sys.stderr)
    except (OSError, ValueError, UnicodeError, struct.error, zipfile.BadZipFile, tarfile.TarError) as error:
        print(f"Release blocked. Could not read or inspect input ({type(error).__name__}).", file=sys.stderr)
    return 1


if __name__ == "__main__":
    sys.exit(main())
