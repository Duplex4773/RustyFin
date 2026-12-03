"""Regression checks for the Windows retail installer and input gate."""

import hashlib
import struct
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from release import build_package, verify_windows_identity
from release_privacy import PrivacyScan, ReleaseError, file_hash, git
from windows_retail import INNO_MEMBERS, expected_payload, require_bytes, verify_payload


PE_FILES = (
    "{app}/rustyfin.exe",
    "{app}/libmpv-2.dll",
    "{app}/media/rustyfin-media.dll",
    "{app}/media/avcodec-62.dll",
    "{app}/media/avformat-62.dll",
    "{app}/media/avutil-60.dll",
    "{app}/media/swresample-6.dll",
)


def minimal_pe(payload=b"", pdb=None):
    dos = bytearray(64)
    dos[:2] = b"MZ"
    struct.pack_into("<I", dos, 60, 64)
    header = b"PE\0\0" + struct.pack("<HHIIIHH", 0x8664, 1, 0, 0, 0, 240, 0)
    optional = bytearray(240)
    struct.pack_into("<H", optional, 0, 0x20B)
    section = bytearray(40)
    section[:5] = b".text"
    if pdb is None:
        return dos + header + optional + section + payload
    record = b"RSDS" + bytes(20) + pdb + b"\0"
    struct.pack_into("<I", optional, 108, 16)
    struct.pack_into("<II", optional, 112 + 48, 4096, 28)
    offset = len(dos) + len(header) + len(optional) + len(section)
    struct.pack_into("<IIII", section, 8, 28 + len(record), 4096, 28 + len(record), offset)
    debug = struct.pack("<IIHHIIII", 0, 0, 0, 0, 2, len(record), 4096 + 28, offset + 28)
    return dos + header + optional + section + debug + record


class WindowsPayloadTests(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.package = self.root / "RustyFin-0.1.83-windows-x64-setup.exe"
        self.package.write_bytes(minimal_pe())
        self.unpacker = self.root / "test-unpacker"
        self.unpacker.write_bytes(b"fixture unpacker")
        self.members = {name: minimal_pe() for name in PE_FILES}
        self.members.update({name: b"fixture metadata" for name in INNO_MEMBERS})

    def verify_fixture(self, *, listing=None, content=None, approved=None):
        if content is None:
            content = self.members

        def extract(args, *, cwd=None, **kwargs):
            self.assertIn("-a", args)
            self.assertIn("-m", args)
            if "-x" in args:
                for relative, data in content.items():
                    destination = cwd / relative
                    destination.parent.mkdir(parents=True, exist_ok=True)
                    destination.write_bytes(data)

        pins = {"inno": {"unpacker_sha256": file_hash(self.unpacker)}}
        expected = {name: ("fixture", None) for name in PE_FILES}
        expected.update(approved or {})
        with patch("windows_retail.input_manifest", return_value=pins), \
                patch("windows_retail.expected_payload", return_value=expected), \
                patch("windows_retail.has_remapped_loader", return_value=True), \
                patch("windows_retail.listed_members", return_value=set(self.members) if listing is None else listing), \
                patch("windows_retail.run", side_effect=extract):
            return verify_payload(self.root, self.package, self.unpacker, PrivacyScan(), lambda *_: None)

    def test_reports_outer_and_every_extracted_dll_path_independently(self):
        loader_path = "D:" + r"\Builder\Inno\Loader.pas"
        dll_path = "D:" + r"\Builder\Cargo\registry\generated\input.rs"
        self.package.write_bytes(minimal_pe(loader_path.encode("utf-16le")))
        for index, name in enumerate(PE_FILES):
            path = dll_path if index % 2 else dll_path.replace("\\", "/")
            self.members[name] = minimal_pe(path.encode("ascii"))
        with self.assertRaises(ReleaseError) as blocked:
            self.verify_fixture()
        report = str(blocked.exception)
        for name in (self.package.name, *PE_FILES):
            self.assertIn(name + ".", report)
        self.assertNotIn(loader_path, report)
        self.assertNotIn(dll_path, report)

    def test_system_runtime_layout_checks_inventory_and_media_hashes(self):
        digest, recorded = self.verify_fixture()
        self.assertEqual(digest, file_hash(self.package))
        self.assertEqual({entry["path"] for entry in recorded}, set(self.members))
        for name in PE_FILES[1:]:
            with self.subTest(name=name), self.assertRaisesRegex(ReleaseError, "inventory is incomplete"):
                self.verify_fixture(content={key: data for key, data in self.members.items() if key != name})
        with self.assertRaisesRegex(ReleaseError, "unexpected members"):
            self.verify_fixture(listing=set(self.members) | {"{app}/media/vcruntime140.dll"})
        with self.assertRaisesRegex(ReleaseError, "approved input"):
            self.verify_fixture(approved={PE_FILES[1]: ("libmpv build", "0" * 64)})

    def test_codeview_allows_only_a_basename(self):
        for index, file in enumerate(PE_FILES):
            name = Path(file).stem.encode() + b".pdb"
            self.members[file] = minimal_pe(pdb=name)
            self.verify_fixture()
            prefix = b"builder" + (b"/" if index % 2 else bytes([92]))
            self.members[file] = minimal_pe(pdb=prefix + name)
            with self.subTest(file=file), self.assertRaisesRegex(ReleaseError, "CodeView"):
                self.verify_fixture()
            self.members[file] = minimal_pe()

    def test_native_input_hash_and_required_signature(self):
        with self.assertRaisesRegex(ReleaseError, "required signature"):
            verify_windows_identity(self.package, "0.1.83")
        approved = hashlib.sha256(b"source-built fixture bytes").hexdigest()
        self.unpacker.write_bytes(b"stock fixture bytes")
        with self.assertRaisesRegex(ReleaseError, "approved SHA-256"):
            require_bytes(self.unpacker, approved, "Native fixture")

    def test_source_inventory_uses_committed_bytes(self):
        paths = (
            "LICENSE", "installer/licenses/mpv/Copyright", "installer/licenses/mpv/LICENSE.GPL",
            "installer/licenses/windows-mpv-source.txt", "installer/windows-x64-retail-inputs.json",
            "vendor/gpui-windows/LICENSE", "vendor/gpui-component/LICENSE-APACHE",
            "vendor/accesskit_windows/LICENSE", "assets/shaders/test.glsl",
            "crates/desktop-ui/assets/fonts/font-LICENSE.txt",
        )
        content = b"First line\nSecond line\n"
        for path in paths:
            member = self.root / path
            member.parent.mkdir(parents=True, exist_ok=True)
            member.write_bytes(content)
        git(self.root, "init", "--quiet")
        git(self.root, "-c", "core.autocrlf=false", "add", "--", *paths)
        git(self.root, "-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid",
            "commit", "--quiet", "-m", "Fixture")
        (self.root / "installer/licenses/windows-mpv-source.txt").write_bytes(
            content.replace(b"\n", b"\r\n")
        )
        with patch("windows_retail.input_manifest", return_value={"media": {}}):
            payload = expected_payload(self.root)
        for name, (origin, digest) in payload.items():
            if name != PE_FILES[0]:
                self.assertIn(origin, paths)
                self.assertEqual(digest, hashlib.sha256(content).hexdigest())

    def test_retail_build_calls_only_the_pinned_installer_route(self):
        base = self.root / "verified-media"
        with patch("release.run", return_value=b"1794876886") as runner:
            build_package("windows", self.root, self.root, {}, "0.1.83", None, base)
        commands = [call.args[0] for call in runner.call_args_list]
        self.assertEqual(len(commands), 3)
        self.assertIn("-WindowsInputs", commands[-1])
        self.assertIn(base, commands[-1])
        self.assertNotIn("scripts/Get-Mpv.ps1", [arg for command in commands for arg in command])
        self.assertNotIn("scripts/Get-NativeMedia.ps1", [arg for command in commands for arg in command])
