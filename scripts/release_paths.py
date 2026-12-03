"""Build-path settings shared by the Rust and native public release builds."""

import os
import shlex
import shutil
from pathlib import Path

from release_privacy import ReleaseError, run

BUILD_ENVIRONMENT = frozenset("""
    ALLUSERSPROFILE ANDROID_HOME ANDROID_NDK_HOME ANDROID_SDK_ROOT APPDATA CARGO_HOME
    COMMONPROGRAMFILES COMMONPROGRAMFILES(X86) COMSPEC GRADLE_USER_HOME HOME
    HOMEDRIVE HOMEPATH JAVA_HOME LANG LC_ALL LOCALAPPDATA NUMBER_OF_PROCESSORS OS PATH PATHEXT
    PROCESSOR_ARCHITECTURE PROGRAMDATA PROGRAMFILES PROGRAMFILES(X86) PROGRAMW6432 RUSTUP_HOME
    SYSTEMDRIVE SYSTEMROOT TEMP TMP TMPDIR USERPROFILE WINDIR
""".split())


def path_aliases(path):
    plain = os.fspath(path)
    if os.name != "nt":
        return {plain}
    native = plain.replace("/", "\\")
    forward = native.replace("\\", "/")
    aliases = {native, forward, "\\\\?\\" + native, "//?/" + forward}
    if len(native) >= 2 and native[1] == ":":
        for prefix in tuple(aliases):
            drive = prefix.index(":") - 1
            aliases.add(prefix[:drive] + prefix[drive].swapcase() + prefix[drive + 1:])
    return aliases


def release_roots(checkout, env, sysroot, *, repository=None, work=None, sdk_tools=None):
    cargo = Path(env.get("CARGO_HOME", Path.home() / ".cargo"))
    rustup = Path(env.get("RUSTUP_HOME", Path.home() / ".rustup"))
    gradle = Path(env.get("GRADLE_USER_HOME", Path.home() / ".gradle"))
    roots = {}

    def add(path, name):
        if path:
            location = Path(path).absolute()
            for alias_from in (location, location.resolve()):
                roots[alias_from] = "/rustyfin/" + name

    add(Path.home(), "builder")
    add(repository, "workspace")
    add(work, "build")
    add(checkout, "source")
    add(checkout / "target", "build-out")
    add(checkout / "android/.gradle/rust-target", "android-rust-out")
    add(checkout / "android/app/build", "android-generated")
    add(cargo, "cargo")
    add(cargo / "registry", "cargo-registry")
    add(cargo / "git", "cargo-git")
    add(rustup, "rustup")
    add(sysroot, "toolchain")
    add(gradle, "gradle")
    sdk = env.get("ANDROID_HOME") or env.get("ANDROID_SDK_ROOT")
    if not sdk and os.name == "nt" and env.get("LOCALAPPDATA"):
        sdk = Path(env["LOCALAPPDATA"]) / "Android/Sdk"
    ndk = env.get("ANDROID_NDK_HOME") or (Path(sdk) / "ndk/27.2.12479018" if sdk else None)
    add(sdk, "android-sdk")
    add(ndk, "android-ndk")
    add(sdk_tools, "android-build-tools")
    add(env.get("JAVA_HOME"), "jdk")
    for name, target in (("ProgramFiles", "program-files"),
                         ("ProgramFiles(x86)", "program-files-x86")):
        # Use a distinct label for each known installation root.
        add(env.get(name.upper()), target)
    return roots


def windows_clang(env):
    clang = shutil.which(os.environ.get("RUSTYFIN_CLANG_CL", "clang-cl"))
    if not clang and env.get("PROGRAMFILES"):
        standard = Path(env["PROGRAMFILES"]) / "LLVM/bin/clang-cl.exe"
        if standard.is_file():
            clang = str(standard)
    if not clang:
        raise ReleaseError("Install clang-cl or set RUSTYFIN_CLANG_CL for the Windows release build.")
    return str(Path(clang).resolve())


def rust_environment(checkout, kind, *, repository=None, work=None, sdk_tools=None):
    env = {name.upper(): value for name, value in os.environ.items() if name.upper() in BUILD_ENVIRONMENT}
    target = checkout / "target"
    env.update(
        CARGO_TARGET_DIR=str(target),
        CARGO_BUILD_BUILD_DIR=str(target),
        CARGO_PROFILE_RELEASE_DEBUG="0",
        CARGO_PROFILE_RELEASE_STRIP="symbols",
        CARGO_PROFILE_RELEASE_INCREMENTAL="false",
    )
    sysroot = run(["rustc", "--print", "sysroot"], cwd=checkout, env=env, capture=True,
                  label="Pinned Rust toolchain lookup").decode().strip()
    roots = release_roots(checkout, env, sysroot, repository=repository, work=work,
                          sdk_tools=sdk_tools)
    clang = windows_clang(env) if kind == "windows" else None
    if clang:
        clang_root = Path(clang).parent
        if clang_root.name.lower() == "bin":
            clang_root = clang_root.parent
        if clang_root.parent != clang_root:
            roots[clang_root] = "/rustyfin/clang"
    remaps = [(alias, replacement) for path, replacement in roots.items()
              for alias in path_aliases(path)]
    # rustc uses the last matching prefix. Keep a target/cache-specific mapping
    # ahead of a broad home or workspace mapping when both apply.
    remaps.sort(key=lambda pair: (len(pair[0]), pair[0]))
    flags = [f"--remap-path-prefix={source}={target}" for source, target in remaps]
    if kind == "windows":
        flags.extend(f"-Clink-arg={arg}" for arg in
                     ("/DEBUG:NONE", "/PDBALTPATH:%_PDB%", "/INCREMENTAL:NO", "/OPT:REF", "/OPT:ICF"))
        native = [f'/clang:-ffile-prefix-map={source}={target}' for source, target in remaps]
        # clang-cl accepts the GNU mapping through /clang: and emits MSVC-ABI objects.
        env.update(CC=clang, CXX=clang, RUSTYFIN_NATIVE_PATH_FLAGS="\x1f".join(native),
                   CC_SHELL_ESCAPED_FLAGS="1")
    else:
        native = [f"-ffile-prefix-map={source}={target}" for source, target in remaps]
        env["CC_SHELL_ESCAPED_FLAGS"] = "1"
    env["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join(flags)
    env["CFLAGS"] = env["CXXFLAGS"] = shlex.join(native)
    return env, roots
