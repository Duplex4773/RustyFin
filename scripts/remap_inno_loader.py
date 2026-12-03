#!/usr/bin/env python3
"""Remap assertion source filenames in the pinned unsigned Inno Setup 6.7 loader."""

import argparse
import hashlib
import struct
from pathlib import Path


# SetupLdr.e32 from Inno Setup 6.7.0 (09c563594b39646d9349c6e0c1fcfeb7a0703ed7).
# These four UTF-16 buffers are referenced by ChaCha20.pas assertion diagnostics.
# Keep the Delphi string headers, code, record lengths and terminators intact.
TEXT_SIZE = 719360
TEXT_SHA256 = "d78d21bb76d0a9e42fe0e97355ccdbacb1eb71afc1db8ca1719323b3df582a32"
REMAPPED_TEXT_SHA256 = "0296e7a1685947968c51bd1f7290688ee02a5f06114cdbd100bb8b5300c3edbf"
ASSERTION_OFFSETS = (0x259C4, 0x25C80, 0x25E3C, 0x25F90)
FILENAME_SHA256 = "6266f845626393dd5d49f79979e590fb09bacf9f9e048de36b309683c68de017"
MAPPED_FILENAME = "rustyfin/vendor/inno-6.7/Components/ChaCha20.pas".encode("utf-16-le")


def loader_code(stream):
    if stream.read(2) != b"MZ":
        raise ValueError("The Inno installer is missing its DOS header.")
    stream.seek(60)
    pe, = struct.unpack("<I", stream.read(4))
    stream.seek(pe)
    if stream.read(4) != b"PE\0\0":
        raise ValueError("The Inno installer is missing its PE signature.")
    _, count, _, _, _, optional_size, _ = struct.unpack("<HHIIIHH", stream.read(20))
    if not 1 <= count <= 96:
        raise ValueError("Invalid Inno installer section count.")
    optional = stream.read(optional_size)
    magic, = struct.unpack_from("<H", optional)
    # The pinned loader is PE32. Other loaders still go through the regular scan.
    if magic != 0x10B:
        return None
    if len(optional) < 136:
        raise ValueError("Incomplete Inno installer optional header.")
    headers = stream.read(count * 40)
    sections = [(length, offset) for name, _, _, length, offset in struct.iter_unpack("<8sIIII16x", headers)
                if name.rstrip(b"\0") == b".text"]
    if len(sections) != 1:
        raise ValueError("The Inno installer must contain one code section.")
    size, offset = sections[0]
    if size != TEXT_SIZE:
        return None
    stream.seek(offset)
    code = bytearray(stream.read(size))
    if len(code) != size:
        raise ValueError("Incomplete Inno installer code section.")
    return pe, optional, offset, code


def has_remapped_loader(stream):
    decoded = loader_code(stream)
    return decoded is not None and hashlib.sha256(decoded[3]).hexdigest() == REMAPPED_TEXT_SHA256


def remap_loader(stream):
    decoded = loader_code(stream)
    if decoded is None:
        return False
    pe, optional, offset, code = decoded
    if hashlib.sha256(code).hexdigest() != TEXT_SHA256:
        return False
    if struct.unpack_from("<II", optional, 128) != (0, 0):
        raise ValueError("Remap the Inno loader before Authenticode signing.")

    for start in ASSERTION_OFFSETS:
        end = start + len(MAPPED_FILENAME)
        if (hashlib.sha256(code[start:end]).hexdigest() != FILENAME_SHA256
                or code[end:end + 2] != b"\0\0"):
            raise ValueError("The pinned Inno assertion filename did not match.")
        code[start:end] = MAPPED_FILENAME

    if hashlib.sha256(code).hexdigest() != REMAPPED_TEXT_SHA256:
        raise ValueError("The remapped Inno code section did not match.")
    stream.seek(offset)
    stream.write(code)
    checksum_offset = pe + 24 + 64
    if struct.unpack_from("<I", optional, 64)[0]:
        stream.seek(checksum_offset)
        stream.write(b"\0" * 4)
        stream.seek(0)
        data = stream.read()
        words = data if len(data) % 2 == 0 else data + b"\0"
        checksum = sum(value for value, in struct.iter_unpack("<H", words))
        while checksum > 0xffff:
            checksum = (checksum & 0xffff) + (checksum >> 16)
        stream.seek(checksum_offset)
        stream.write(struct.pack("<I", (checksum + len(data)) & 0xffffffff))
    return True


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("installer", type=Path)
    args = parser.parse_args()
    try:
        with args.installer.open("r+b") as stream:
            remapped = remap_loader(stream)
    except ValueError as error:
        parser.exit(1, f"Inno loader remap failed. {error}\n")
    except (OSError, struct.error) as error:
        parser.exit(1, f"Inno loader remap failed ({type(error).__name__}).\n")
    if remapped:
        print("Remapped the pinned Inno loader assertion filenames.")
    else:
        parser.exit(1, "Inno loader does not match the approved code section.\n")


if __name__ == "__main__":
    main()
