#!/usr/bin/env python3
"""Pack the two original Inter faces as a byte-preserving TTC v1."""

import argparse
from pathlib import Path
import struct


ROOT = Path(__file__).resolve().parent
FACES = ("Inter-Regular.ttf", "Inter-Bold.ttf")
TABLE = struct.Struct(">4sIII")
SFNT_HEADER_BYTES = 12
TTC_HEADER_BYTES = 12 + 4 * len(FACES)


def table_count(font, offset=0):
    return struct.unpack_from(">H", font, offset + 4)[0]


def tables(font, offset=0):
    start = offset + SFNT_HEADER_BYTES
    end = start + TABLE.size * table_count(font, offset)
    for tag, checksum, address, size in TABLE.iter_unpack(font[start:end]):
        value = bytes(font[address:address + size])
        if len(value) != size:
            raise ValueError(f"Truncated {tag!r} table")
        yield tag, checksum, value


def pack(fonts):
    # A TTC relocates each directory's offsets to the start of the file.
    # Table checksums, hinting, metrics, naming and outline bytes stay intact.
    offsets = []
    cursor = TTC_HEADER_BYTES
    for font in fonts:
        if font[:4] != b"\0\1\0\0":
            raise ValueError("Expected a standalone TrueType face")
        offsets.append(cursor)
        cursor += SFNT_HEADER_BYTES + TABLE.size * table_count(font)

    out = bytearray(cursor)
    struct.pack_into(">4sHHI", out, 0, b"ttcf", 1, 0, len(fonts))
    struct.pack_into(f">{len(offsets)}I", out, 12, *offsets)
    shared = {}
    for font, offset in zip(fonts, offsets, strict=True):
        out[offset:offset + SFNT_HEADER_BYTES] = font[:SFNT_HEADER_BYTES]
        for i, (tag, checksum, value) in enumerate(tables(font)):
            if tag == b"DSIG":
                raise ValueError("Cannot relocate a signed font")
            entry = (tag, value)
            address = shared.get(entry)
            if address is None:
                address = shared[entry] = len(out)
                out.extend(value)
                out.extend(b"\0" * (-len(out) % 4))
            TABLE.pack_into(out, offset + SFNT_HEADER_BYTES + i * TABLE.size,
                            tag, checksum, address, len(value))

    for font, offset in zip(fonts, offsets, strict=True):
        if list(tables(font)) != list(tables(out, offset)):
            raise ValueError("Collection did not preserve the original tables")
    return out


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true",
                        help="verify the checked-in collection instead of rewriting it")
    options = parser.parse_args()
    fonts = [(ROOT / face).read_bytes() for face in FACES]
    package = pack(fonts)
    output = ROOT / "Inter.ttc"
    if options.check:
        if output.read_bytes() != package:
            raise SystemExit("Inter.ttc is out of date; rerun pack-inter.py")
    else:
        output.write_bytes(package)
    print(f"{sum(map(len, fonts)):,} → {len(package):,} bytes")


if __name__ == "__main__":
    main()
