"""Give the companion ELF a distinct SONAME without moving load segments."""

from pathlib import Path
import struct
import sys


def rename(path: Path) -> None:
    data = bytearray(path.read_bytes())
    if data[:7] != b"\x7fELF\x02\x01\x01":
        raise ValueError("Expected a little-endian ELF64 shared library")
    section_offset, section_size, section_count = (
        struct.unpack_from("<Q", data, 40)[0],
        *struct.unpack_from("<HH", data, 58),
    )
    section_header = struct.Struct("<IIQQQQIIQQ")
    if section_size != section_header.size:
        raise ValueError("Unexpected ELF section header size")
    sections = [
        section_header.unpack_from(data, section_offset + index * section_size)
        for index in range(section_count)
    ]
    dynamic, = (section for section in sections if section[1] == 6)  # SHT_DYNAMIC
    strings = sections[dynamic[6]]
    if strings[1] != 3:  # SHT_STRTAB
        raise ValueError("Dynamic section has no linked string table")
    offset, = (
        value
        for tag, value in struct.iter_unpack("<qQ", data[dynamic[4]:dynamic[4] + dynamic[5]])
        if tag == 14  # DT_SONAME
    )
    original = b"libmpv.so\x00"
    start = strings[4] + offset
    if offset + len(original) > strings[5] or data[start:start + len(original)] != original:
        raise ValueError("Unexpected HDR companion SONAME")
    data[start:start + len(original)] = b"libhdr.so\x00"
    path.write_bytes(data)


if __name__ == "__main__":
    rename(Path(sys.argv[1]))
