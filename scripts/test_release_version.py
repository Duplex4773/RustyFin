"""Regression checks for shared and platform release versions."""

import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from release import release_version, verify_android
from release_privacy import ReleaseError, git


class ReleaseVersionTests(unittest.TestCase):
    def setUp(self):
        directory = self.enterContext(tempfile.TemporaryDirectory(prefix="rustyfin-version-test-"))
        self.checkout = Path(directory)
        self.record = self.checkout / "VERSION"
        self.record.write_text("0.1.13\n", encoding="utf-8")

    def commit_shared_base(self):
        git(self.checkout, "init", "-q")
        git(self.checkout, "config", "user.name", "TestProject")
        git(self.checkout, "config", "user.email", "test-project@users.noreply.github.com")
        git(self.checkout, "config", "commit.gpgsign", "false")
        git(self.checkout, "add", "VERSION")
        git(self.checkout, "commit", "-qm", "Shared base")
        return git(self.checkout, "rev-parse", "HEAD").decode().strip()

    def test_regular_builds_use_the_same_recorded_base(self):
        for platform in ("windows", "linux", "android"):
            with self.subTest(platform=platform):
                self.assertEqual(release_version(platform, self.checkout, None, None), "0.1.13")

    def test_hotfix_counters_are_independent_and_leave_the_base_intact(self):
        base = self.commit_shared_base()
        for platform in ("linux", "android"):
            for counter in ("1", "2"):
                with self.subTest(platform=platform, counter=counter):
                    version = release_version(platform, self.checkout, counter, base)
                    self.assertEqual(version, f"0.1.13.{counter}")
        self.assertEqual(self.record.read_text(encoding="utf-8"), "0.1.13\n")

    def test_hotfix_requires_a_supported_platform_and_the_exact_shared_base(self):
        base = self.commit_shared_base()
        for platform, counter in (("windows", "1"), ("linux", "0"), ("android", "01")):
            with self.subTest(platform=platform, counter=counter), self.assertRaises(ReleaseError):
                release_version(platform, self.checkout, counter, base)
        for missing_sha in (None, base[:7]):
            with self.subTest(base_commit=missing_sha), self.assertRaisesRegex(ReleaseError, "full shared base"):
                release_version("linux", self.checkout, "1", missing_sha)
        self.record.write_text("0.1.14\n", encoding="utf-8")
        with self.assertRaisesRegex(ReleaseError, "same VERSION"):
            release_version("android", self.checkout, "1", base)

    def test_apk_badging_must_match_the_requested_version(self):
        fingerprint = "a" * 64
        signers = f"Signer #1 certificate SHA-256 digest: {fingerprint}\n".encode()
        badging = b"package: name='org.rustyfin.app' versionCode='2' versionName='0.1.13.1'\n"
        with patch("release.android_tools", return_value=(["sign"], "zipalign", "aapt")), \
                patch("release.signing_fingerprint", return_value=fingerprint), \
                patch("release.run", side_effect=[signers, badging, None, signers, badging]):
            verify_android("package.apk", "0.1.13.1")
            with self.assertRaisesRegex(ReleaseError, "versionName"):
                verify_android("package.apk", "0.1.13.2")
