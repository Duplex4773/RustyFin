"""Regression checks for the publication gate."""

import io
import struct
import tarfile
import tempfile
import unittest
import zipfile
from pathlib import Path

from release_privacy import CHUNK_SIZE, LUA_TEMP_NAME, PrivacyScan, ReleaseError, check_source, git


def elf64(payload=b"", *, abi=None, debug=False, alignment=16384):
    ident = b"\x7fELF\x02\x01\x01" + bytes(9)
    names = b"\0.shstrtab\0.debug_info\0"
    program = 64 if abi else 0
    sections = 64 if debug else 0
    machine = 183 if abi == "arm64-v8a" else 62
    header = struct.pack("<16sHHIQQQIHHHHHH", ident, 3, machine, 1, 0, program, sections,
                         0, 64, 56, int(bool(abi)), 64, 3 if debug else 0, int(debug))
    if abi:
        header += struct.pack("<II6Q", 1, 5, 0, 0, 0, 64, 64, alignment)
    if debug:
        section = "<II6QII"  # Only the fields used by the verifier need to be populated.
        header += bytes(64)
        header += struct.pack(section, 1, 3, 0, 0, 256, len(names), 0, 0, 0, 0)
        header += struct.pack(section, 11, 1, 0, 0, 0, 0, 0, 0, 0, 0)
        header += names
    return header + payload


class PrivacyTests(unittest.TestCase):
    def setUp(self):
        self.scan = PrivacyScan()
        self.private_path = "C:" + r"\TestBuilder\example\src.rs"

    def test_only_the_readme_example_allows_the_documented_sample_path(self):
        separator = bytes([92])
        sample = b'"C:' + separator + b'Media' + separator + b'sample.mp4"'
        self.scan.stream("README.md", io.BytesIO(sample), source=True)
        for name in ("notes.md", "README.md"):
            with self.subTest(name=name), self.assertRaisesRegex(ReleaseError, "machine path"):
                self.scan.stream(name, io.BytesIO(sample), source=name != "README.md")
        with self.assertRaisesRegex(ReleaseError, "machine path"):
            self.scan.stream("README.md", io.BytesIO(sample.replace(b"sample.mp4", b"private.mp4")), source=True)

    def test_rust_path_remapping_and_unicode_path_detection(self):
        self.scan.inspect(b"rustyfin-src/src/main.rs")
        for encoding in ("utf-8", "utf-16-le", "utf-16-be"):
            with self.subTest(encoding=encoding), self.assertRaisesRegex(ReleaseError, "machine path"):
                self.scan.inspect(self.private_path.encode(encoding))

    def test_scan_reads_compressed_native_payloads(self):
        apk = io.BytesIO()
        with zipfile.ZipFile(apk, "w", compression=zipfile.ZIP_DEFLATED) as archive:
            archive.writestr("AndroidManifest.xml", b"manifest")
            archive.writestr("lib/arm64-v8a/librustyfin_android.so",
                             elf64(self.private_path.encode("utf-16-le"), abi="arm64-v8a"))
        apk.seek(0)
        with self.assertRaisesRegex(ReleaseError, "machine path"):
            self.scan.stream("RustyFin-1.0.0-android.apk", apk)

    def test_clean_linux_archive_passes_and_named_owner_fails(self):
        for owner in ("", "TestBuilder"):
            with self.subTest(owner=owner):
                package = io.BytesIO()
                data = elf64(b"rustyfin-src/src/main.rs")
                with tarfile.open(fileobj=package, mode="w:gz") as archive:
                    file = tarfile.TarInfo("rustyfin")
                    file.size = len(data)
                    file.uname = owner
                    archive.addfile(file, io.BytesIO(data))
                package.seek(0)
                if owner:
                    with self.assertRaisesRegex(ReleaseError, "non-neutral"):
                        self.scan.stream("RustyFin-linux-x86_64.tar.gz", package)
                else:
                    self.scan.stream("RustyFin-linux-x86_64.tar.gz", package)

    def test_native_pem_delimiters_still_block_key_material(self):
        marker = b"-----BEGIN " + b"ENCRYPTED PRIVATE KEY-----"
        self.scan.inspect(b"\0" + marker + b"\0")
        self.scan.inspect(b"\0" + marker + b"\r\n\0")
        with self.assertRaisesRegex(ReleaseError, "private key"):
            self.scan.inspect(marker + b"\nMIIExampleEncodedKeyData\n")
        with self.assertRaisesRegex(ReleaseError, "private key"):
            self.scan.inspect(marker)

    def test_runtime_template_still_blocks_build_paths(self):
        self.scan.inspect(b"\0" + LUA_TEMP_NAME + b"\0")
        for nested in (b"/home" + b"/builder" + LUA_TEMP_NAME, LUA_TEMP_NAME + b"/extra"):
            with self.subTest(nested=nested), self.assertRaisesRegex(ReleaseError, "machine path"):
                self.scan.inspect(b"\0" + nested + b"\0")

    def test_native_constants_cross_scan_window_boundary(self):
        padding = elf64(b"\0" * (CHUNK_SIZE - 74))
        pem = b"-----BEGIN " + b"PRIVATE KEY-----"
        for literal in (LUA_TEMP_NAME + b"\0", pem + b"\n\0"):
            with self.subTest(literal=literal):
                self.scan.stream("libexample.so", io.BytesIO(padding + literal))
        with self.assertRaisesRegex(ReleaseError, "private key"):
            self.scan.stream("libexample.so", io.BytesIO(padding + pem + b"\nMIIExample\n"))

    def test_debug_sidecars_fail(self):
        with self.assertRaisesRegex(ReleaseError, "private sidecar"):
            self.scan.stream("rustyfin.trim-paths.json", io.BytesIO(b"{}"))
        elf = elf64(debug=True)
        with self.assertRaisesRegex(ReleaseError, "ELF debug information"):
            self.scan.stream("rustyfin", io.BytesIO(elf))

    def test_source_gate_checks_preceding_commits(self):
        with tempfile.TemporaryDirectory(prefix="rustyfin-gate-test-") as directory:
            root = Path(directory)
            git(root, "init", "-q")
            git(root, "config", "user.name", "TestProject")
            git(root, "config", "user.email", "test-project@users.noreply.github.com")
            git(root, "config", "commit.gpgsign", "false")
            git(root, "commit", "-q", "--allow-empty", "-m", "Base")
            base = git(root, "rev-parse", "HEAD").decode().strip()
            source = root / "README.md"
            source.write_text("Use the public runtime.", encoding="utf-8")
            git(root, "add", "README.md")
            git(root, "commit", "-qm", "Clean documentation")
            check_source(root, base, "HEAD", {"TestProject"}, self.scan)
            source.write_text(self.private_path, encoding="utf-8")
            git(root, "commit", "-qam", "Add a local path")
            git(root, "revert", "--no-edit", "HEAD")
            with self.assertRaisesRegex(ReleaseError, "machine path"):
                check_source(root, base, "HEAD", {"TestProject"}, self.scan)
            with self.assertRaisesRegex(ReleaseError, "reviewed public Git identity"):
                check_source(root, base, "HEAD", {"OtherProject"}, self.scan)


if __name__ == "__main__":
    unittest.main()
