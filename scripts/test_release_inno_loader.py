import hashlib
import io
import struct
import unittest
from unittest.mock import patch

import remap_inno_loader as loader


def installer(old_filename, *, signed=False, checksum=0):
    code = b"padding" + old_filename + b"\0\0" + b"loader code"
    pe = 128
    text = 512
    optional_size = 224
    data = bytearray(text + len(code) + 16)
    data[:2] = b"MZ"
    struct.pack_into("<I", data, 60, pe)
    struct.pack_into("<4sHHIIIHH", data, pe, b"PE\0\0", 0x14c, 1, 0, 0, 0, optional_size, 0)
    optional = pe + 24
    struct.pack_into("<H", data, optional, 0x10b)
    struct.pack_into("<I", data, optional + 64, checksum)
    if signed:
        struct.pack_into("<II", data, optional + 128, text + len(code), 16)
    struct.pack_into("<8sIIII16x", data, optional + optional_size,
                     b".text", len(code), 4096, len(code), text)
    data[text:text + len(code)] = code
    return bytes(data), code, text


class InnoLoaderTests(unittest.TestCase):
    def setUp(self):
        self.old = bytes(b"x\0" * (len(loader.MAPPED_FILENAME) // 2))
        data, code, self.text = installer(self.old)
        self.fixture = data
        remapped = code.replace(self.old, loader.MAPPED_FILENAME)
        fake_pin = patch.multiple(loader, TEXT_SIZE=len(code), TEXT_SHA256=hashlib.sha256(code).hexdigest(),
                                  REMAPPED_TEXT_SHA256=hashlib.sha256(remapped).hexdigest(),
                                  ASSERTION_OFFSETS=(len(b"padding"),),
                                  FILENAME_SHA256=hashlib.sha256(self.old).hexdigest())
        fake_pin.start()
        self.addCleanup(fake_pin.stop)

    def test_remap_changes_only_assertion_filename_and_is_idempotent(self):
        file = io.BytesIO(self.fixture)
        self.assertTrue(loader.remap_loader(file))
        self.assertEqual(file.getvalue(), self.fixture.replace(self.old, loader.MAPPED_FILENAME))
        file.seek(0)
        self.assertFalse(loader.remap_loader(file))

    def test_unknown_code_is_left_untouched(self):
        unknown = bytearray(self.fixture)
        unknown[self.text] ^= 1
        file = io.BytesIO(unknown)
        self.assertFalse(loader.remap_loader(file))
        self.assertEqual(file.getvalue(), bytes(unknown))

    def test_signed_installer_is_rejected_before_changes(self):
        signed, _, _ = installer(self.old, signed=True)
        file = io.BytesIO(signed)
        with self.assertRaisesRegex(ValueError, "before Authenticode signing"):
            loader.remap_loader(file)
        self.assertEqual(file.getvalue(), signed)

    def test_unexpected_filename_digest_fails_before_changes(self):
        file = io.BytesIO(self.fixture)
        with patch.object(loader, "FILENAME_SHA256", "0" * 64):
            with self.assertRaisesRegex(ValueError, "assertion filename did not match"):
                loader.remap_loader(file)
        self.assertEqual(file.getvalue(), self.fixture)


if __name__ == "__main__":
    unittest.main()
