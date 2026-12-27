#!/usr/bin/env python3
"""Makes the sticker pack beside this script, locked as Signal's are, without anything of the
app's: HMAC from Python, AES from openssl. What the store has at /stickers/ID/ is written as
`manifest.proto`, `0` and `1` (two pictures) and `2`, which opens but is no picture.

The link: #pack_id=0123456789abcdef0123456789abcdef&pack_key= and 32 times `a1`.
"""

import hashlib
import hmac
import pathlib
import struct
import subprocess
import zlib

KEY = bytes.fromhex("a1" * 32)
HERE = pathlib.Path(__file__).parent


def mac(key, said):
    return hmac.new(key, said, hashlib.sha256).digest()


# HKDF (RFC 5869): one HMAC to extract, then one for each 32 bytes.
extracted = mac(bytes(32), KEY)
first = mac(extracted, b"Sticker Pack\x01")
second = mac(extracted, first + b"Sticker Pack\x02")


def lock(name, inside):
    iv = hashlib.sha256(name.encode()).digest()[:16]
    aes = ["openssl", "enc", "-aes-256-cbc", "-K", first.hex(), "-iv", iv.hex()]
    sealed = iv + subprocess.run(aes, input=inside, stdout=subprocess.PIPE, check=True).stdout
    (HERE / name).write_bytes(sealed + mac(second, sealed))


def field(number, value):
    if isinstance(value, int):
        return bytes([number << 3, value])
    value = value.encode() if isinstance(value, str) else value
    return bytes([number << 3 | 2, len(value)]) + value


def picture(colour):
    """32 by 32 pixels of one colour, with a clear edge."""

    def part(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

    edge = range(4, 28)
    rows = b"".join(
        b"\0" + b"".join(bytes(colour) + (b"\xff" if x in edge and y in edge else b"\0") for x in range(32))
        for y in range(32)
    )
    head = struct.pack(">IIBBBBB", 32, 32, 8, 6, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + part(b"IHDR", head) + part(b"IDAT", zlib.compress(rows, 9)) + part(b"IEND", b"")


stickers = [(0, "\u2615"), (1, "\U0001f431"), (2, "\u2615")]
listed = b"".join(field(4, field(1, number) + field(2, emoji)) for number, emoji in stickers)
lock("manifest.proto", field(1, "Clay cups") + field(2, "Ada Potter") + field(3, field(1, 0)) + listed)
lock("0", picture((184, 92, 56)))
lock("1", picture((56, 120, 184)))
lock("2", b"no picture")
