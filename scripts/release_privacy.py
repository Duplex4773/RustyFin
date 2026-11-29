"""Inspect release files and new Git objects without printing matched private data."""

import hashlib
import io
import itertools
import os
import re
import stat
import subprocess
import tarfile
import zipfile
from pathlib import Path, PurePosixPath

LOCAL_PATH = re.compile(
    rb"(?i)(?<![a-z0-9])(?:[a-z]:[\\/]+(?:[a-z0-9_. -]{2,}[\\/]+[a-z0-9_.-]{2,}|"
    rb"[a-z0-9_.-]{5,}\.[a-z0-9]{1,8}\b)|"
    rb"/(?:(?:home|users|mnt/[a-z])/[a-z0-9_.-]{2,}/[a-z0-9_.-]|"
    rb"(?:root|tmp|workspace[s]?|__w|builddir|builds?|"
    rb"usr/src|private/var/folders|opt/hostedtoolcache)/[a-z0-9_.-]))"
)
SECRET = re.compile(
    rb"-----BEGIN (?:[A-Z0-9]+ )*PRIVATE KEY-----|"
    rb"\b(?:gh[pousr]_[A-Za-z0-9]{32,}|github_pat_[A-Za-z0-9_]{40,}|"
    rb"AKIA[0-9A-Z]{16})\b"
)
WIDE_TEXT = re.compile(rb"(?:[\x20-\x7e]\x00){6,}")
ELF_DEBUG = re.compile(rb"\x00\.(?:z?debug_info|gnu_debuglink)\x00")
SHA = re.compile(r"(?:[a-f0-9]{40}|[a-f0-9]{64})")
CHUNK_SIZE = 1024 * 1024
OVERLAP = 8192


class ReleaseError(Exception):
    pass


def run(args, *, cwd=None, env=None, capture=False, quiet=False, label):
    result = subprocess.run(
        [os.fspath(arg) for arg in args],
        cwd=cwd,
        env=env,
        stdout=subprocess.PIPE if capture else (subprocess.DEVNULL if quiet else None),
        stderr=subprocess.DEVNULL if capture or quiet else None,
        check=False,
    )
    if result.returncode:
        raise ReleaseError(f"{label} failed (exit {result.returncode}).")
    return result.stdout


def git(root, *args):
    return run(["git", *args], cwd=root, capture=True, label="Git inspection")


def full_commit(root, ref):
    sha = git(root, "rev-parse", "--verify", "--end-of-options", f"{ref}^{{commit}}").decode().strip()
    if not SHA.fullmatch(sha):
        raise ReleaseError("Could not resolve a full Git commit ID.")
    return sha


def file_hash(file):
    with file.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


class PrivacyScan:
    def __init__(self, markers_file=None, roots=()):
        markers = [str(Path.home()), *(str(path) for path in roots)]
        if markers_file:
            markers.extend(markers_file.read_text(encoding="utf-8-sig").splitlines())
        values = set()
        for value in (marker.strip() for marker in markers):
            if not value or value.startswith("#"):
                continue
            if not 4 <= len(value) <= 512:
                raise ReleaseError("Private markers must be 4–512 characters.")
            values.update({value, value.replace("\\", "/"), value.replace("/", "\\")})
        self.markers = tuple(
            value.encode(encoding).lower()
            for value in sorted(values)
            for encoding in ("utf-8", "utf-16le", "utf-16be")
        )

    def inspect(self, data, *, readme_example=False):
        lowered = data.lower()
        if any(marker in lowered for marker in self.markers):
            raise ReleaseError("A private marker was found.")
        wide_strings = (match[0][::2] for match in WIDE_TEXT.finditer(data))
        for text in itertools.chain((data,), wide_strings):
            if readme_example:
                # The published README uses this literal sample in its probe commands.
                text = text.replace(rb'"C:' + rb'\Media\sample.mp4"', b'""')
            if LOCAL_PATH.search(text):
                raise ReleaseError("An absolute machine path was found.")
            if SECRET.search(text):
                raise ReleaseError("Possible credential or private key material was found.")

    def name(self, name, *, source=False):
        self.inspect(name.encode("utf-8", errors="surrogateescape"))
        path = PurePosixPath(name)
        if not name or path.is_absolute() or "\\" in name or ".." in path.parts:
            raise ReleaseError("An unsafe package or source path was found.")
        lower = path.name.lower()
        if lower.endswith((".pdb", ".dwo", ".dwp", ".debug", ".trim-paths.json", ".jks", ".keystore",
                           ".p12", ".pfx", ".key", ".nupkg", ".7z", ".rar")):
            raise ReleaseError("A private sidecar or unsupported container was found.")
        if lower.startswith(".env") or lower in {"local.properties", "id_ed25519", "id_rsa"}:
            raise ReleaseError("A local configuration or identity file was found.")
        if source and lower.endswith((".apk", ".aab", ".exe", ".msi", ".dll", ".so")):
            raise ReleaseError("A compiled release artifact was found in the source range.")

    def stream(self, name, stream, *, source=False, depth=0):
        self.name(name, source=source)
        lower = name.lower()
        archive = lower.endswith((".apk", ".aab", ".zip", ".jar", ".tar.gz", ".tgz", ".tar"))
        if archive and depth >= 4:
            raise ReleaseError("A package contains more archive levels than the scanner supports.")
        header = stream.read(4)
        if header.startswith(b"PK\x03\x04") and not archive:
            raise ReleaseError("An unrecognized ZIP container was found.")
        if header.startswith(b"\x1f\x8b") and not archive:
            raise ReleaseError("An unrecognized gzip container was found.")
        if source and header == b"\x7fELF":
            raise ReleaseError("An ELF executable or library was found in the source range.")
        validate_elf = not source and header == b"\x7fELF"
        if not source and (PurePosixPath(lower).name == "rustyfin" or lower.endswith(".so")) and not validate_elf:
            raise ReleaseError("A native package member is missing its ELF header.")
        readme_example = source and name == "README.md"
        window = header
        while block := stream.read(CHUNK_SIZE):
            window += block
            self.inspect(window, readme_example=readme_example)
            if validate_elf and ELF_DEBUG.search(window):
                raise ReleaseError("An ELF debug section or debug link was found.")
            window = window[-OVERLAP:]
        self.inspect(window, readme_example=readme_example)
        if not archive:
            return
        stream.seek(0)
        if lower.endswith((".apk", ".aab", ".zip", ".jar")):
            with zipfile.ZipFile(stream) as package:
                self.inspect(package.comment)
                names = set()
                for entry in package.infolist():
                    self.name(entry.filename, source=source)
                    self.inspect(entry.comment + entry.extra)
                    self.inspect(entry.orig_filename.encode("utf-8", errors="surrogateescape"))
                    if entry.filename in names or stat.S_ISLNK(entry.external_attr >> 16):
                        raise ReleaseError("A ZIP contains duplicate paths or a symbolic link.")
                    names.add(entry.filename)
                    if not entry.is_dir():
                        with package.open(entry) as payload:
                            self.stream(entry.filename, payload, source=source, depth=depth + 1)
                if lower.endswith(".apk"):
                    if "AndroidManifest.xml" not in names or not any(
                        re.fullmatch(r"lib/[^/]+/librustyfin_android\.so", name) for name in names
                    ):
                        raise ReleaseError("The APK is missing its manifest or Rust bridge.")
        else:
            with tarfile.open(fileobj=stream, mode="r:*") as package:
                names = set()
                for entry in package:
                    self.name(entry.name, source=source)
                    if entry.name in names or not (entry.isdir() or entry.isfile()):
                        raise ReleaseError("A TAR contains duplicate paths or special files.")
                    names.add(entry.name)
                    if not source and (entry.uid or entry.gid or entry.uname or entry.gname or entry.pax_headers):
                        raise ReleaseError("A Linux archive contains non-neutral ownership or extended metadata.")
                    if entry.isfile():
                        with package.extractfile(entry) as payload:
                            self.stream(entry.name, payload, source=source, depth=depth + 1)
                if not source and "rustyfin" not in names:
                    raise ReleaseError("The Linux archive is missing the RustyFin executable.")

    def file(self, file, name=None):
        with file.open("rb") as stream:
            self.stream(name or file.name, stream)


def check_source(root, base, tip, public_names, scan):
    base = full_commit(root, base)
    tip = full_commit(root, tip)
    git(root, "merge-base", "--is-ancestor", base, tip)
    commits = git(root, "rev-list", f"{base}..{tip}").decode().splitlines()
    inspected = set()
    for sha in commits:
        author, email, committer, committer_email, message = git(
            root, "show", "-s", "--format=%an%x00%ae%x00%cn%x00%ce%x00%B", sha
        ).rstrip(b"\n").split(b"\0", 4)
        trailers = re.findall(
            rb"(?im)^(?:co-authored|signed-off|reviewed|acked|tested)-by:[ \t]*([^<\r\n]+?)"
            rb"[ \t]*<([^>\r\n]+)>[ \t]*$",
            message,
        )
        for name, address in ((author, email), (committer, committer_email), *trailers):
            if name.decode() not in public_names or not re.fullmatch(
                rb"[a-zA-Z0-9._+-]+@users\.noreply\.github\.com", address
            ):
                raise ReleaseError(f"Commit {sha[:12]} needs a reviewed public Git identity.")
        scan.inspect(message)
        paths = git(
            root, "diff-tree", "-r", "-m", "--root", "-z", "--name-only", "--no-commit-id",
            "--no-renames", "--diff-filter=ACMRT", sha,
        ).split(b"\0")
        for path in sorted(set(paths) - {b""}):
            name = path.decode("utf-8", errors="surrogateescape")
            blob = git(root, "rev-parse", "--verify", f"{sha}:{name}").decode().strip()
            if (name, blob) not in inspected:
                try:
                    scan.stream(name, io.BytesIO(git(root, "cat-file", "blob", blob)), source=True)
                except ReleaseError as error:
                    label = hashlib.sha256(path).hexdigest()[:12]
                    raise ReleaseError(f"Commit {sha[:12]}, path ID {label}. {error}") from None
                inspected.add((name, blob))
    print(f"Source privacy scan passed for {len(commits)} commit(s).")
