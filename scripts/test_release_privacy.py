"""Regression checks for the publication gate."""

import io
import tarfile
import tempfile
import unittest
import zipfile
from pathlib import Path

from release_privacy import PrivacyScan, ReleaseError, check_source, git


class PrivacyTests(unittest.TestCase):
    def setUp(self):
        self.scan = PrivacyScan()
        self.private_path = "C:" + r"\TestBuilder\example\src.rs"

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
                             b"\x7fELF" + self.private_path.encode("utf-16-le"))
        apk.seek(0)
        with self.assertRaisesRegex(ReleaseError, "machine path"):
            self.scan.stream("RustyFin-1.0.0-android.apk", apk)

    def test_clean_linux_archive_passes_and_named_owner_fails(self):
        for owner in ("", "TestBuilder"):
            with self.subTest(owner=owner):
                package = io.BytesIO()
                data = b"\x7fELF" + b"rustyfin-src/src/main.rs"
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

    def test_debug_sidecars_fail(self):
        with self.assertRaisesRegex(ReleaseError, "private sidecar"):
            self.scan.stream("rustyfin.trim-paths.json", io.BytesIO(b"{}"))
        elf = b"\x7fELF\x00.debug_info\x00"
        with self.assertRaisesRegex(ReleaseError, "debug section"):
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
