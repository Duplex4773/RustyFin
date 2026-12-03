"""Inspect release-native headers without running untrusted binaries."""

import re
import struct


class NativeError(ValueError):
    pass


def unpack(stream, fmt, offset):
    stream.seek(offset)
    return struct.unpack(fmt, stream.read(struct.calcsize(fmt)))


def pe_info(stream, *, stripped, normalize=False):
    try:
        (header,) = unpack(stream, "<I", 60)
        if unpack(stream, "<4s", header)[0] != b"PE\0\0":
            raise NativeError("Invalid PE signature.")
        _, count, _, symbols, nsyms, size, _ = unpack(stream, "<HHIIIHH", header + 4)
        optional = header + 24
        magic, = unpack(stream, "<H", optional)
        if magic not in (0x10B, 0x20B):
            raise NativeError("Unsupported PE format.")
        dirs = 96 if magic == 0x10B else 112
        num_dirs, = unpack(stream, "<I", optional + dirs - 4)
        if size < dirs + 8 * min(num_dirs, 7) or not 1 <= count <= 96:
            raise NativeError("Invalid PE directories or section count.")
        signed = num_dirs > 4 and bool(unpack(stream, "<II", optional + dirs + 32)[1])
        if not stripped:
            return signed
        if symbols or nsyms:
            raise NativeError("PE COFF symbol table was shipped.")
        sections = []
        for index in range(count):
            name, vsize, rva, raw_size, raw = unpack(stream, "<8sIIII", optional + size + 40 * index)
            if name.startswith((b".debug", b".zdebug", b".stab", b"/")):
                raise NativeError("PE debug section was shipped.")
            sections.append((rva, raw_size, raw))

        def file_offset(rva, length):
            for start, raw_size, raw in sections:
                if start <= rva and rva + length <= start + raw_size:
                    return raw + rva - start
            raise NativeError("Unreadable PE debug directory.")

        changes = []
        if num_dirs > 6:
            rva, size = unpack(stream, "<II", optional + dirs + 48)
            if bool(rva) != bool(size) or size % 28 or size > 65536:
                raise NativeError("Invalid PE debug directory.")
            if size:
                start = file_offset(rva, size)
                for offset in range(start, start + size, 28):
                    _, _, _, _, kind, length, _, data = unpack(stream, "<IIHHIIII", offset)
                    # Linker feature flags, PGO instrumentation, reproducible-build
                    # identifiers and CET flags are not private debug sections.
                    if kind in (12, 13, 16, 20):
                        continue
                    if kind != 2 or not 16 <= length <= 4096 or not data:
                        raise NativeError("Unsupported or embedded PE debug record.")
                    stream.seek(data)
                    record = stream.read(length)
                    skip = {b"RSDS": 24, b"NB10": 16}.get(record[:4])
                    if skip is None or len(record) != length:
                        raise NativeError("Unreadable PE CodeView record.")
                    filename, nul, padding = record[skip:].partition(b"\0")
                    if not nul or any(padding):
                        raise NativeError("Unreadable PE CodeView filename.")
                    basename = re.split(rb"[\\/]", filename)[-1]
                    if not re.fullmatch(rb"[^\\/:<>*?|\"\x00-\x1f]+\.pdb", basename, re.IGNORECASE):
                        raise NativeError("Invalid PE CodeView PDB basename.")
                    if basename != filename:
                        if signed or not normalize:
                            raise NativeError("PE CodeView PDB reference must be a basename.")
                        changes.append((data + skip, basename.ljust(len(record) - skip, b"\0")))
        if changes:
            for offset, value in changes:
                stream.seek(offset)
                stream.write(value)
            update_pe_checksum(stream, optional + 64)
        return signed
    except (struct.error, OverflowError) as error:
        raise NativeError("Unreadable PE metadata.") from error


def update_pe_checksum(stream, offset):
    # Keep a populated checksum valid after changing unsigned CodeView text.
    previous, = unpack(stream, "<I", offset)
    if not previous:
        return
    stream.seek(offset)
    stream.write(bytes(4))
    stream.seek(0)
    data = stream.read()
    words = data if len(data) % 2 == 0 else data + b"\0"
    checksum = sum(word for (word,) in struct.iter_unpack("<H", words))
    while checksum > 0xffff:
        checksum = (checksum & 0xffff) + (checksum >> 16)
    stream.seek(offset)
    stream.write(struct.pack("<I", (checksum + len(data)) & 0xffffffff))


def verify_elf(stream, *, android_abi=None):
    try:
        encoding, = unpack(stream, "<B", 5)
        word, = unpack(stream, "<B", 4)
        if word not in (1, 2) or encoding not in (1, 2):
            raise NativeError("Unsupported ELF header.")
        order = "<" if encoding == 1 else ">"
        address = "I" if word == 1 else "Q"
        kind, machine, _, _, program, sections, _, _, phsize, phcount, shsize, shcount, strings = unpack(
            stream, order + "HHI" + address * 3 + "IHHHHHH", 16
        )
        if kind not in (2, 3):
            raise NativeError("Expected a linked ELF executable or shared library.")
        if android_abi is not None:
            expected = {"arm64-v8a": (2, 183), "x86_64": (2, 62),
                        "armeabi-v7a": (1, 40), "x86": (1, 3)}
            if expected.get(android_abi) != (word, machine) or encoding != 1 or kind != 3:
                raise NativeError("Android ELF platform or ABI mismatch.")
            if not program or not phcount or phcount >= 65535 or phsize < (32 if word == 1 else 56):
                raise NativeError("Unreadable Android ELF load segments.")
            loads = 0
            for index in range(phcount):
                fmt = "IIIIIIII" if word == 1 else "IIQQQQQQ"
                values = unpack(stream, order + fmt, program + index * phsize)
                if values[0] == 1:
                    loads += 1
                    offset, vaddr = values[1:3] if word == 1 else values[2:4]
                    if values[-1] < 16384 or (offset - vaddr) % 16384:
                        raise NativeError("Android ELF load segment is not 16 KiB aligned.")
            if not loads:
                raise NativeError("Android ELF has no load segments.")
        if not sections and not shcount and not strings:
            return
        if not sections or not 0 < strings < shcount or shsize < (40 if word == 1 else 64):
            raise NativeError("Unreadable ELF section table.")
        fmt = order + "II" + address * 4

        def section(index):
            return unpack(stream, fmt, sections + shsize * index)

        _, table_type, _, _, table_offset, table_size = section(strings)
        if table_type != 3 or not 1 <= table_size <= 1024 * 1024:
            raise NativeError("Unreadable ELF section names.")
        stream.seek(table_offset)
        names = stream.read(table_size)
        if len(names) != table_size or not names.endswith(b"\0"):
            raise NativeError("Unreadable ELF section names.")
        for index in range(shcount):
            name_offset, section_type, *_ = section(index)
            if name_offset >= table_size:
                raise NativeError("Invalid ELF section name.")
            name = names[name_offset:names.index(b"\0", name_offset)]
            if section_type == 2 or name.startswith(
                (b".debug", b".zdebug", b".stab", b".gnu_debug", b".gdb_index", b".ctf", b".BTF")
            ):
                raise NativeError("ELF debug information or static symbols were shipped.")
    except (struct.error, OverflowError) as error:
        raise NativeError("Unreadable ELF metadata.") from error
