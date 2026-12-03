"""Stage pinned Windows x64 inputs and account for the exact Inno payload."""

import argparse
import hashlib
import json
import re
import shutil
import tempfile
from pathlib import Path

from remap_inno_loader import has_remapped_loader
from release_privacy import ReleaseError, file_hash, git, run

MANIFEST = Path("installer/windows-x64-retail-inputs.json")
INNO_MEMBERS = {
    "embedded/CompiledCode.bin",
    "embedded/WizardImage0.png",
    "embedded/WizardSmallImage0.png",
    "embedded/default.isl",
    "install_script.iss",
}


def input_manifest(checkout):
    return json.loads((checkout / MANIFEST).read_text(encoding="utf-8"))


def require_bytes(path, digest, label):
    if path.is_symlink() or path.is_junction() or not path.is_file():
        raise ReleaseError(f"{label} is missing or is a filesystem link.")
    if file_hash(path) != digest:
        raise ReleaseError(f"{label} does not match the approved SHA-256.")


def checked_media(checkout, inputs):
    pins = input_manifest(checkout)
    tree = git(checkout, "rev-parse", "HEAD:native").decode().strip()
    if tree != pins["provenance"]["bridge"]["native_source_tree"]:
        raise ReleaseError("The source-built bridge needs an updated native source and digest pin.")
    root = inputs.resolve(strict=True)
    for relative, digest in pins["media"].items():
        source = root / relative
        if not source.resolve().is_relative_to(root):
            raise ReleaseError("A pinned media input escapes the staging folder.")
        require_bytes(source, digest, relative)
    return pins, root


def stage(checkout, inputs, compiler):
    pins, inputs = checked_media(checkout, inputs)
    compiler = compiler.resolve(strict=True)
    if compiler.name.lower() != "iscc.exe":
        raise ReleaseError("Use the pinned Windows retail ISCC.exe.")
    for name, digest in pins["inno"]["compiler_inputs"].items():
        require_bytes(compiler.parent / name, digest, name)
    output = checkout / "target/release"
    if not output.resolve().is_relative_to(checkout.resolve()):
        raise ReleaseError("The retail output escapes the checkout.")
    for relative, digest in pins["media"].items():
        destination = output / relative
        if destination.is_symlink() or destination.is_junction() or not destination.parent.resolve().is_relative_to(output.resolve()):
            raise ReleaseError("A media staging destination is a filesystem link.")
        destination.parent.mkdir(parents=True, exist_ok=True)
        with tempfile.NamedTemporaryFile(dir=destination.parent, delete=False) as staged:
            staged_path = Path(staged.name)
        try:
            shutil.copyfile(inputs / relative, staged_path)
            require_bytes(staged_path, digest, relative)
            staged_path.replace(destination)
        finally:
            staged_path.unlink(missing_ok=True)
    found_notices = {path.name for path in (output / "media/licenses").glob("*.txt")}
    if found_notices != {
        Path(name).name for name in pins["media"] if name.startswith("media/licenses/")
    }:
        raise ReleaseError("The media notice staging contains unapproved files.")
    return pins["minimum_system_crt"]


def expected_payload(checkout, *, launcher_digest=None):
    pins = input_manifest(checkout)
    payload = {"{app}/rustyfin.exe": ("RustyFin build", launcher_digest)}
    for name, digest in pins["media"].items():
        origin = "Source-built libmpv" if name == "libmpv-2.dll" else (
            "Source-built RustyFin bridge" if name == "media/rustyfin-media.dll" else "FFmpeg build or notice"
        )
        payload["{app}/" + name] = (origin, digest)
    paths = {
        "licenses/RustyFin.txt": "LICENSE",
        "licenses/mpv/Copyright": "installer/licenses/mpv/Copyright",
        "licenses/mpv/SOURCE.txt": "installer/licenses/windows-mpv-source.txt",
        "licenses/windows-native-provenance.json": MANIFEST,
        "licenses/gpui-windows/LICENSE": "vendor/gpui-windows/LICENSE",
        "licenses/gpui-component/LICENSE-APACHE": "vendor/gpui-component/LICENSE-APACHE",
    }
    for pattern, destination in (
        ("assets/shaders/*", "shaders"),
        ("crates/desktop-ui/assets/fonts/*-LICENSE.txt", "licenses/fonts"),
        ("installer/licenses/mpv/LICENSE.*", "licenses/mpv"),
        ("vendor/accesskit_windows/LICENSE*", "licenses/accesskit"),
    ):
        files = sorted(path for path in checkout.glob(pattern) if path.is_file())
        if not files:
            raise ReleaseError(f"The retail source is missing inputs for {destination}.")
        paths.update((f"{destination}/{path.name}", path.relative_to(checkout)) for path in files)
    for name, source in paths.items():
        source = Path(source).as_posix()
        approved = git(checkout, "show", f"HEAD:{source}")
        payload["{app}/" + name] = (source, hashlib.sha256(approved).hexdigest())
    return payload


def listed_members(unpacker, installer):
    output = run([unpacker, "-s", "-a", "-b", "-m", "-n", installer],
                 capture=True, label="Inno archive inventory").decode("utf-8")
    lines = output.splitlines()
    marker = next((i for i, line in enumerate(lines) if line.startswith("Inno Setup version detected:")), None)
    if marker is None:
        raise ReleaseError("Inno archive listing format is unreadable.")
    members = [line.strip().replace("\\", "/") for line in lines[marker + 1:] if line.strip()]
    if not members or len(members) != len({member.casefold() for member in members}):
        raise ReleaseError("The Inno archive listing is empty or contains duplicate paths.")
    return set(members)


def verify_payload(checkout, installer, unpacker, scan, verify_signatures, launcher_digest=None):
    pins = input_manifest(checkout)
    require_bytes(unpacker, pins["inno"]["unpacker_sha256"], "Inno unpacker")
    expected = expected_payload(checkout, launcher_digest=launcher_digest)
    expected_names = set(expected) | INNO_MEMBERS
    start_digest = file_hash(installer)
    findings = []
    records = []

    def inspect(member, name):
        try:
            scan.file(member, name)
            verify_signatures(member, name)
        except ReleaseError as error:
            findings.append(str(error))

    inspect(installer, installer.name)
    with installer.open("rb") as stream:
        if not has_remapped_loader(stream):
            findings.append("The installer does not use the approved remapped Inno loader.")
    listed = listed_members(unpacker, installer)
    for name in sorted(listed):
        scan.name(name)
    if listed != expected_names:
        findings.append("The installer listing is incomplete or contains unexpected members.")
        raise ReleaseError("\n".join(findings))
    run([unpacker, "-t", "-a", "-b", "-m", "-n", "-q", installer],
        quiet=True, label="Inno archive integrity")
    with tempfile.TemporaryDirectory(prefix="rustyfin-inspect-") as temporary:
        root = Path(temporary)
        run([unpacker, "-x", "-a", "-b", "-m", "-n", "-q", installer],
            cwd=root, quiet=True, label="Inno installer extraction")
        actual = set()
        for member in sorted(root.rglob("*")):
            if member.is_symlink() or member.is_junction() or not member.resolve().is_relative_to(root.resolve()):
                raise ReleaseError("The installer extracted an unsafe filesystem member.")
            if member.is_dir():
                continue
            if not member.is_file():
                raise ReleaseError("The installer extracted an unsupported filesystem member.")
            name = member.relative_to(root).as_posix()
            actual.add(name)
            inspect(member, name)
            digest = file_hash(member)
            origin, wanted_digest = expected.get(name, ("Inno internal entry", None))
            if wanted_digest and digest != wanted_digest:
                findings.append(f"{scan.label(name)}. The extracted bytes differ from the approved input.")
            records.append({"path": name, "sha256": digest, "origin": origin, "size": member.stat().st_size})
    if actual != listed:
        findings.append("The installer inventory is incomplete or contains unexpected members.")
    if start_digest != file_hash(installer):
        findings.append("The installer bytes changed during verification.")
    if findings:
        raise ReleaseError("\n".join(findings))
    return start_digest, records


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--inputs", type=Path, required=True)
    cli.add_argument("--iscc", type=Path, required=True)
    args = cli.parse_args()
    try:
        version = stage(Path(__file__).resolve().parents[1], args.inputs, args.iscc)
        if not re.fullmatch(r"\d+(?:\.\d+){3}", version):
            raise ReleaseError("The Windows input manifest has an invalid CRT version.")
        print(version)
    except ReleaseError as error:
        cli.exit(1, f"Retail input validation failed. {error}\n")
    except (OSError, ValueError, KeyError) as error:
        cli.exit(1, f"Retail input validation failed ({type(error).__name__}).\n")


if __name__ == "__main__":
    main()
