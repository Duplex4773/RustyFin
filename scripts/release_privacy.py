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
import zlib

from pathlib import Path, PurePosixPath

from release_native import NativeError, pe_info, verify_elf

LOCAL_PATH = re.compile(
    rb"(?i)(?<![a-z0-9])(?:[a-z]:[\\/]+(?:[a-z0-9_. -]{2,}[\\/]+[a-z0-9_.-]{2,}|"
    rb"[a-z0-9_.-]{5,}\.[a-z0-9]{1,8}\b)|"
    rb"(?<![a-z0-9_./:\\-])(?:file://)?/(?:(?:home|users|mnt/[a-z])/[a-z0-9_.-]{2,}/[a-z0-9_.-]|"
    rb"(?:root|tmp|workspace[s]?|__w|builddir|builds?|"
    rb"usr/(?:src|local/(?:cargo|rustup))|private/var/folders|opt/(?:hostedtoolcache|android(?:-sdk)?|rustup))"
    rb"/[a-z0-9_.-]))"
)
BUILD_PATH = re.compile(
    rb"(?i)(?:\\\\(?:\?[\\/]UNC[\\/])?[a-z0-9][a-z0-9_.-]+[\\/]"
    rb"[a-z0-9][a-z0-9_. $-]+[\\/]|"
    rb"(?<![a-z0-9_./:-])/(?:[a-z0-9_.-]+/)*"
    rb"(?:\.cargo/(?:registry|git)|\.rustup/toolchains|\.worktrees|"
    rb"target/(?:[^/\s\x00]+/){0,2}build/[^/\s\x00]+/out|"
    rb"Android/(?:Sdk|ndk))[/\\])"
)
APP_SECRET = re.compile(
    rb"(?i)(?:[?&](?:api_?key|access_token)=|x-emby-token:\s*|"
    rb"authorization:\s*bearer\s+)[a-z0-9_.~+/=-]{16,}"
)
# A PEM parser may embed delimiter-only C string constants, with no key data.
SECRET = re.compile(
    rb"-----BEGIN (?:[A-Z0-9]+ )*PRIVATE KEY-----(?!(?:\r?\n)?\x00)|"
    rb"\b(?:gh[pousr]_[A-Za-z0-9]{32,}|github_pat_[A-Za-z0-9_]{40,}|"
    rb"AKIA[0-9A-Z]{16})\b"
)
# Lua's fixed mkstemp template is a runtime value. Keep other temporary paths in scope.
LUA_TEMP_NAME = b"/" + b"tmp/lua_XXXXXX"
LUA_TEMP_TEMPLATE = re.compile(rb"(?<![^\x00])" + re.escape(LUA_TEMP_NAME) + rb"(?=\x00)")
# X11 specifies this socket name. It is a runtime interface, like the Lua template.
X11_SOCKET = re.compile(rb"(?<![a-zA-Z0-9_./-])" + rb"/" + rb"tmp/\.X11-unix/X[0-9]*(?=[\x00-\x1f\x7f-\xff]|$)")
UNIX_SUPERUSER_HOME = "/" + "root"
PRIVATE_ROOT_HOME = re.compile(
    rb"(?<![a-zA-Z0-9_./:-])" + UNIX_SUPERUSER_HOME.encode() + rb"(?=[/\x00\s'\"\\]|$)"
)
WIDE_TEXT = re.compile(rb"(?:[\x20-\x7e]\x00){6,}")
WIDE_BIG_TEXT = re.compile(rb"(?:\x00[\x20-\x7e]){6,}")
ANDROID_LIBRARY = re.compile(r"(?:[^/]+/)?lib/([^/]+)/[^/]+\.so")
SHA = re.compile(r"(?:[a-f0-9]{40}|[a-f0-9]{64})")
CHUNK_SIZE = 1024 * 1024
OVERLAP = 8192


class ReleaseError(Exception):
    pass


def run(args, *, cwd=None, env=None, capture=False, quiet=False, label):
    try:
        result = subprocess.run(
            [os.fspath(arg) for arg in args],
            cwd=cwd,
            env=env,
            stdout=subprocess.PIPE if capture else (subprocess.DEVNULL if quiet else None),
            stderr=subprocess.DEVNULL if capture or quiet else None,
            check=False,
        )
    except OSError as error:
        raise ReleaseError(f"{label} could not run ({type(error).__name__}).") from None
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
    def __init__(self, markers_file=None, roots=(), secrets=()):
        markers = [str(Path.home()), *(str(path) for path in roots)]
        package_markers = list(secrets)
        usernames = {
            value.casefold() for name in ("USERNAME", "USER", "LOGNAME")
            if (value := os.environ.get(name)) and len(value) >= 4 and value.casefold() != "root"
        }
        self.usernames = {name.encode("utf-8") for name in usernames}
        if markers_file:
            markers.extend(markers_file.read_text(encoding="utf-8-sig").splitlines())
        # Account names are checked as words in artifacts. This avoids matching a
        # name that happens to be a substring of a shipped locale or other table.
        self.markers = self.encode_markers(markers)
        self.check_root_home = any(value.strip() == UNIX_SUPERUSER_HOME for value in markers)
        self.package_markers = self.encode_markers(
            [value for value in markers if value.strip().casefold() not in usernames
             and value.strip() != UNIX_SUPERUSER_HOME] + package_markers
        )

    @staticmethod
    def encode_markers(markers):
        values = set()
        for value in (marker.strip() for marker in markers):
            if not value or value.startswith("#"):
                continue
            if not 4 <= len(value) <= 512:
                raise ReleaseError("Private markers must be 4–512 characters.")
            values.update({value, value.replace("\\\\", "/"), value.replace("/", "\\\\")})
        return tuple(
            value.encode(encoding).lower()
            for value in sorted(values)
            for encoding in ("utf-8", "utf-16le", "utf-16be")
        )

    def inspect(self, data, *, source=True, readme_example=False, lookahead=0):
        lowered = data.lower()
        markers = self.markers if source else self.package_markers
        if any(marker in lowered for marker in markers):
            raise ReleaseError("A private path, identity or configured secret marker was found.")
        limit = len(data) - lookahead
        wide_strings = (
            (match[0][offset::2], (limit - match.start() + 1) // 2)
            for pattern, offset in ((WIDE_TEXT, 0), (WIDE_BIG_TEXT, 1))
            for match in pattern.finditer(data)
            if match.start() < limit
        )
        for text, end in itertools.chain(((data, limit),), wide_strings):
            if not source:
                for username in self.usernames:
                    found = re.search(rb"(?<![a-z0-9])" + re.escape(username) + rb"(?![a-z0-9])",
                                      text, re.IGNORECASE)
                    if found and found.start() < end:
                        raise ReleaseError("A private account name was found.")
            if readme_example:
                # The published README uses this literal sample in its probe commands.
                example = rb'"C:' + rb'\Media\sample.mp4"'
                text = text.replace(example, b" " * len(example))
            text = LUA_TEMP_TEMPLATE.sub(b" " * len(LUA_TEMP_NAME), text)
            if not source:
                text = X11_SOCKET.sub(lambda match: b" " * len(match[0]), text)
                root_home = PRIVATE_ROOT_HOME.search(text) if self.check_root_home else None
                if root_home and root_home.start() < end:
                    raise ReleaseError("A private build home path was found.")
            for category, pattern in (
                ("An absolute machine path was found.", LOCAL_PATH),
                ("An absolute build or SDK path was found.", BUILD_PATH),
                ("Possible credential or private key material was found.", SECRET),
                ("A possible service credential was found.", APP_SECRET),
            ):
                match = pattern.search(text)
                if match and match.start() < end:
                    raise ReleaseError(category)

    def label(self, name):
        try:
            self.inspect(name.encode("utf-8", "surrogateescape"), source=False)
        except ReleaseError:
            return "member ID " + hashlib.sha256(os.fsencode(name)).hexdigest()[:12]
        if re.fullmatch(r"[A-Za-z0-9_.@+ /{}-]{1,240}", name):
            return name
        return "member ID " + hashlib.sha256(os.fsencode(name)).hexdigest()[:12]

    def name(self, name, *, source=False):
        self.inspect(name.encode("utf-8", errors="surrogateescape"), source=source)
        path = PurePosixPath(name)
        if (not name or path.is_absolute() or "\\" in name or ":" in name
                or ".." in path.parts or any(ord(c) < 32 for c in name)):
            raise ReleaseError("An unsafe package or source path was found.")
        lower = path.name.lower()
        if lower.endswith((".pdb", ".dwo", ".dwp", ".debug", ".trim-paths.json", ".jks", ".keystore",
                           ".p12", ".pfx", ".key", ".nupkg", ".7z", ".rar")):
            raise ReleaseError("A private sidecar or unsupported container was found.")
        if not source and (
            any(part.lower().endswith(".dsym") for part in path.parts)
            or any(part.lower() in {"debugsymbols", "native-debug-symbols", "obfuscation"}
                   for part in path.parts)
            or lower in {"mapping.txt", "proguard.map", "native-debug-symbols.zip"}
        ):
            raise ReleaseError("A private debug artifact was shipped.")
        if lower.startswith(".env") or lower in {"local.properties", "id_ed25519", "id_rsa"}:
            raise ReleaseError("A local configuration or identity file was found.")
        if source and lower.endswith((".apk", ".aab", ".exe", ".msi", ".dll", ".so", ".flatpak", ".appimage", ".dmg", ".deb", ".rpm")):
            raise ReleaseError("A compiled release artifact was found in the source range.")

    def stream(self, name, stream, *, source=False, depth=0, android=False):
        try:
            self.inspect_stream(name, stream, source=source, depth=depth, android=android)
        except (NativeError, ReleaseError) as error:
            if source:
                raise
            raise ReleaseError(f"{self.label(name)}. {error}") from None
        except (OSError, EOFError, ValueError, NotImplementedError, RuntimeError,
                zipfile.BadZipFile, tarfile.TarError, zlib.error) as error:
            raise ReleaseError(f"{self.label(name)}. Unreadable container or member "
                               f"({type(error).__name__}).") from None

    def inspect_stream(self, name, stream, *, source, depth, android):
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
        if not source and header.startswith((b"7z\xbc\xaf", b"\xfd7zX", b"\x28\xb5\x2f\xfd", b"MSCF")):
            raise ReleaseError("An unsupported compressed package member was found.")
        if source and header == b"\x7fELF":
            raise ReleaseError("An ELF executable or library was found in the source range.")
        if not source:
            if header == b"\x7fELF":
                abi = ANDROID_LIBRARY.fullmatch(name) if android else None
                verify_elf(stream, android_abi=abi[1] if abi else None)
            elif PurePosixPath(lower).name == "rustyfin" or re.search(r"\.so(?:\.[0-9]+)*$", lower):
                raise ReleaseError("A native package member is missing its ELF header.")
            if header.startswith(b"MZ"):
                pe_info(stream, stripped=True)
            elif lower.endswith((".exe", ".dll")):
                raise ReleaseError("A Windows package member is missing its PE header.")
            if header.startswith(b"\x89PNG"):
                self.png_metadata(stream)
        stream.seek(0)
        readme_example = source and name == "README.md"
        window = b""
        while block := stream.read(CHUNK_SIZE):
            window += block
            self.inspect(window, source=source, readme_example=readme_example, lookahead=OVERLAP)
            window = window[-OVERLAP:]
        self.inspect(window, source=source, readme_example=readme_example)
        if not archive:
            return
        stream.seek(0)
        if lower.endswith((".apk", ".aab", ".zip", ".jar")):
            with zipfile.ZipFile(stream) as package:
                self.inspect(package.comment, source=source)
                names = set()
                for entry in package.infolist():
                    self.name(entry.filename, source=source)
                    self.inspect(entry.comment + entry.extra, source=source)
                    self.inspect(entry.orig_filename.encode("utf-8", errors="surrogateescape"), source=source)
                    if entry.filename in names or stat.S_ISLNK(entry.external_attr >> 16):
                        raise ReleaseError("A ZIP contains duplicate paths or a symbolic link.")
                    names.add(entry.filename)
                    if not entry.is_dir():
                        with package.open(entry) as payload:
                            self.stream(entry.filename, payload, source=source, depth=depth + 1,
                                        android=lower.endswith((".apk", ".aab")))
                if lower.endswith((".apk", ".aab")):
                    self.android_entries(names, bundle=lower.endswith(".aab"))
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
                if not source and depth == 0 and "rustyfin" not in names:
                    raise ReleaseError("The Linux archive is missing the RustyFin executable.")

    @staticmethod
    def android_entries(names, *, bundle):
        module = "base/" if bundle else ""
        manifest = module + ("manifest/AndroidManifest.xml" if bundle else "AndroidManifest.xml")
        dex = module + ("dex/classes.dex" if bundle else "classes.dex")
        abis = {match[1] for name in names if (match := ANDROID_LIBRARY.fullmatch(name))}
        bridge_abis = {
            match[1] for name in names
            if name.startswith(module + "lib/") and name.endswith("/librustyfin_android.so")
            and (match := ANDROID_LIBRARY.fullmatch(name))
        }
        if manifest not in names or dex not in names or not abis or abis != bridge_abis:
            raise ReleaseError("Android manifest, DEX or Rust bridge missing for a packaged ABI.")
        return abis

    def png_metadata(self, stream):
        stream.seek(0)
        if stream.read(8) != b"\x89PNG\r\n\x1a\n":
            raise ReleaseError("An unreadable PNG was shipped.")
        while len(header := stream.read(8)) == 8:
            length, kind = int.from_bytes(header[:4], "big"), header[4:]
            if kind == b"IEND":
                return
            if kind in (b"zTXt", b"iTXt", b"iCCP"):
                if length > 16 * CHUNK_SIZE:
                    raise ReleaseError("PNG metadata exceeds the inspection limit.")
                content = stream.read(length)
                try:
                    rest = content.split(b"\0", 1)[1]
                    if kind == b"iTXt":
                        if not rest or rest[0] == 0:
                            stream.seek(4, io.SEEK_CUR)
                            continue
                        compressed = rest[2:].split(b"\0", 2)[2]
                    else:
                        compressed = rest[1:]
                    decoder = zlib.decompressobj()
                    data = decoder.decompress(compressed, 16 * CHUNK_SIZE)
                    if not decoder.eof:
                        raise ReleaseError("Incomplete or oversized compressed PNG metadata.")
                except (IndexError, zlib.error) as error:
                    raise ReleaseError("Unreadable compressed PNG metadata.") from error
                self.inspect(data, source=False)
                stream.seek(4, io.SEEK_CUR)
            else:
                stream.seek(length + 4, io.SEEK_CUR)
        raise ReleaseError("An incomplete PNG was shipped.")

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
