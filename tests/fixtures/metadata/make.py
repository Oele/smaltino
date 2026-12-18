#!/usr/bin/env python3
"""Makes the sample files that the metadata tests of the three apps strip.

Every file is small and made from nothing (a gradient, a tone, a test picture), with
metadata that names nobody: each text field holds PRIVATE-MARKER, GPS points at the sea
(12.3456 N, 65.4321 E) and dates are 2001-02-03. expected.json says for each file what it is,
how large it is shown, how many frames it has and how long it plays, which bytes must be gone
after stripping and which must stay.

Run it again only to change the samples (it needs Pillow, ffmpeg, exiftool and ImageMagick
with HEIC/AVIF); the tests read the files as they are committed.

    python3 -I tests/fixtures/metadata/make.py
"""

import io
import json
import os
import struct
import subprocess
import sys
import tempfile
import zlib
from pathlib import Path

from PIL import Image, ImageCms, PngImagePlugin

HERE = Path(__file__).resolve().parent
MARK = "PRIVATE-MARKER"
W, H = 64, 48


def run(*args: str) -> str:
    done = subprocess.run(args, capture_output=True, text=True)
    if done.returncode != 0:
        sys.exit(f"{args[0]} failed: {done.stderr}")
    return done.stdout


def exiftool(path: Path, *tags: str) -> None:
    run("exiftool", "-q", "-overwrite_original", *tags, str(path))


IMAGE_TAGS = [
    f"-Artist={MARK} Artist",
    f"-Make={MARK} Make",
    f"-Model={MARK} Model",
    f"-Software={MARK} Software",
    f"-ImageDescription={MARK} Description",
    f"-Copyright={MARK} Copyright",
    "-DateTimeOriginal=2001:02:03 04:05:06",
    "-GPSLatitude=12.3456",
    "-GPSLatitudeRef=N",
    "-GPSLongitude=65.4321",
    "-GPSLongitudeRef=E",
    "-GPSAltitude=7",
    f"-GPSAreaInformation={MARK} Area",
    f"-XMP-dc:Creator={MARK} Creator",
    f"-XMP-photoshop:City={MARK} City",
]


def gradient(alpha: bool = False, shade: int = 0) -> Image.Image:
    picture = Image.new("RGBA" if alpha else "RGB", (W, H))
    for y in range(H):
        for x in range(W):
            colour = (x * 4 % 256, y * 5 % 256, (x + y + shade) * 3 % 256)
            picture.putpixel((x, y), colour + ((255 if x < W // 2 else 96),) if alpha else colour)
    return picture


SRGB = ImageCms.ImageCmsProfile(ImageCms.createProfile("sRGB")).tobytes()


def chunk(kind: bytes, data: bytes) -> bytes:
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))


def jpegs(expected: dict) -> tuple[bytes, bytes]:
    exif = HERE / "exif.jpg"
    gradient().save(exif, quality=85, icc_profile=SRGB)
    with tempfile.TemporaryDirectory() as scratch:
        thumb = Path(scratch) / "thumb.jpg"
        gradient().resize((16, 12)).save(thumb, quality=70)
        exiftool(exif, *IMAGE_TAGS, f"-IPTC:By-line={MARK} Byline", f"-Comment={MARK} Comment", f"-ThumbnailImage<={thumb}")
    forbidden = [MARK, "Exif\0\0", "http://ns.adobe.com/xap/1.0/", "Photoshop 3.0"]
    expected["exif.jpg"] = {"mime": "image/jpeg", "width": W, "height": H, "frames": 1, "forbidden": forbidden, "kept": ["ICC_PROFILE"]}
    turned = HERE / "turned.jpg"
    turned.write_bytes(exif.read_bytes())
    exiftool(turned, "-Orientation#=6")
    # Turned a quarter by its note, it is shown 48 wide and 64 high; the note stays, alone.
    expected["turned.jpg"] = {
        "mime": "image/jpeg", "width": H, "height": W, "frames": 1, "orientation": 6,
        "forbidden": [MARK, "http://ns.adobe.com/xap/1.0/", "Photoshop 3.0"], "kept": ["ICC_PROFILE", "Exif\0\0"],
    }
    tiff = subprocess.run(["exiftool", "-b", "-EXIF", str(exif)], capture_output=True).stdout
    xmp = subprocess.run(["exiftool", "-b", "-XMP", str(exif)], capture_output=True).stdout
    assert tiff[:2] in (b"II", b"MM") and b"x:xmpmeta" in xmp
    return tiff, xmp


def pngs(expected: dict, tiff: bytes, xmp: bytes) -> None:
    raw = gradient(alpha=True).tobytes()
    rows = b"".join(b"\0" + raw[y * W * 4 : (y + 1) * W * 4] for y in range(H))
    out = b"\x89PNG\r\n\x1a\n"
    out += chunk(b"IHDR", struct.pack(">IIBBBBB", W, H, 8, 6, 0, 0, 0))
    out += chunk(b"iCCP", b"sRGB\0\0" + zlib.compress(SRGB))
    out += chunk(b"pHYs", struct.pack(">IIB", 2835, 2835, 1))
    out += chunk(b"tEXt", b"Author\0" + f"{MARK} Author".encode())
    out += chunk(b"zTXt", b"Comment\0\0" + zlib.compress(f"{MARK} Comment".encode()))
    out += chunk(b"iTXt", b"XML:com.adobe.xmp\0\0\0\0\0" + xmp)
    out += chunk(b"eXIf", tiff)
    out += chunk(b"tIME", struct.pack(">HBBBBB", 2001, 2, 3, 4, 5, 6))
    out += chunk(b"IDAT", zlib.compress(rows, 9))
    out += chunk(b"tEXt", b"Title\0" + f"{MARK} after the picture".encode())
    out += chunk(b"IEND", b"")
    (HERE / "text.png").write_bytes(out)
    expected["text.png"] = {
        "mime": "image/png", "width": W, "height": H, "frames": 1,
        "forbidden": [MARK, "tEXt", "zTXt", "iTXt", "eXIf", "tIME"], "kept": ["iCCP", "pHYs"],
    }

    frames = [gradient(alpha=True, shade=s) for s in (0, 40, 80)]
    info = PngImagePlugin.PngInfo()
    info.add_text("Author", f"{MARK} Author")
    info.add_itxt("Description", f"{MARK} Description")
    moving = io.BytesIO()
    frames[0].save(moving, "PNG", save_all=True, append_images=frames[1:], duration=[100, 200, 300], loop=0, pnginfo=info)
    (HERE / "moving.png").write_bytes(moving.getvalue())
    expected["moving.png"] = {
        "mime": "image/png", "width": W, "height": H, "frames": 3,
        "forbidden": [MARK, "tEXt", "iTXt"], "kept": ["acTL", "fcTL", "fdAT"],
    }


def gif(expected: dict) -> None:
    frames = [gradient(shade=s).quantize(64) for s in (0, 40, 80)]
    made = io.BytesIO()
    frames[0].save(made, "GIF", save_all=True, append_images=frames[1:], duration=[100, 200, 300], loop=0, comment=f"{MARK} Comment")
    data = made.getvalue()
    # An XMP packet as Adobe's programs write one (an application extension whose sub-blocks
    # are the packet itself, ended by the "magic trailer"), before the first frame.
    packet = f'<x:xmpmeta xmlns:x="adobe:ns:meta/"><dc:creator>{MARK} Creator</dc:creator></x:xmpmeta>'.encode()
    xmp = b"\x21\xff\x0bXMP DataXMP" + packet + bytes([1] + list(range(255, -1, -1))) + b"\0"
    first = data.index(b"\x2c")  # (the first image descriptor: PIL writes no 0x2c earlier)
    first = data.rfind(b"\x21\xf9", 0, first)  # before its graphic control extension
    data = data[:first] + xmp + data[first:]
    (HERE / "comment.gif").write_bytes(data)
    expected["comment.gif"] = {
        "mime": "image/gif", "width": W, "height": H, "frames": 3, "durationMs": 600,
        "forbidden": [MARK, "XMP DataXMP"], "kept": ["NETSCAPE2.0"],
    }


def webps(expected: dict, tiff: bytes, xmp: bytes) -> None:
    gradient(alpha=True).save(HERE / "still.webp", quality=80, exif=tiff, xmp=xmp.decode())
    expected["still.webp"] = {
        "mime": "image/webp", "width": W, "height": H, "frames": 1,
        "forbidden": [MARK, "EXIF", "XMP "], "kept": ["VP8X", "ALPH"],
    }
    frames = [gradient(alpha=True, shade=s) for s in (0, 40, 80)]
    frames[0].save(HERE / "moving.webp", save_all=True, append_images=frames[1:], duration=[100, 200, 300], loop=0,
                   quality=80, exif=tiff, xmp=xmp.decode())
    expected["moving.webp"] = {
        "mime": "image/webp", "width": W, "height": H, "frames": 3, "durationMs": 600,
        "forbidden": [MARK, "EXIF", "XMP "], "kept": ["VP8X", "ANIM", "ANMF"],
    }


def heifs(expected: dict) -> None:
    with tempfile.TemporaryDirectory() as scratch:
        base = Path(scratch) / "base.png"
        gradient().save(base)
        for name, mime in (("photo.heic", "image/heic"), ("photo.avif", "image/avif")):
            path = HERE / name
            run("magick", str(base), "-strip", "-quality", "60", str(path))
            exiftool(path, *IMAGE_TAGS)
            expected[name] = {
                "mime": mime, "width": W, "height": H, "frames": 1,
                "forbidden": [MARK, "http://ns.adobe.com/xap/1.0/"], "kept": ["ftyp", "iloc"],
            }


def bmps(expected: dict) -> None:
    """A BMP of the fifth version whose colour profile is "linked": a path to a file, which
    names a user. (A BMP holds nothing else of the kind.)"""
    rows = b""
    for y in range(H - 1, -1, -1):
        rows += b"".join(bytes((x * 3 % 256, y * 5 % 256, x * 4 % 256)) for x in range(W))
    link = f"C:\\Users\\{MARK}\\Pictures\\profile.icc\0".encode()
    header = 14 + 124
    profile_at = 124 + len(rows)  # (from the start of the info header)
    info = struct.pack("<IiiHHIIiiII", 124, W, H, 1, 24, 0, len(rows), 2835, 2835, 0, 0)
    info += struct.pack("<IIII", 0, 0, 0, 0)  # masks (none for 24 bits)
    info += b"KNIL"  # LCS_PROFILE_LINKED, 'LINK' as a little-endian number
    info += bytes(36) + struct.pack("<III", 0, 0, 0)  # endpoints, gamma
    info += struct.pack("<IIII", 4, profile_at, len(link), 0)  # intent, profile data, size, reserved
    assert len(info) == 124
    data = b"BM" + struct.pack("<IHHI", header + len(rows) + len(link), 0, 0, header) + info + rows + link
    (HERE / "linked.bmp").write_bytes(data)
    expected["linked.bmp"] = {"mime": "image/bmp", "width": W, "height": H, "frames": 1, "forbidden": [MARK, "KNIL"], "kept": []}


def ffmpeg(*args: str) -> None:
    run("ffmpeg", "-v", "error", "-y", *args)


def id3v2(frames: dict[str, str]) -> bytes:
    body = b""
    for name, text in frames.items():
        value = b"\0" + text.encode("latin-1")
        body += name.encode() + struct.pack(">I", len(value)) + b"\0\0" + value
    size = len(body)
    synchsafe = bytes([(size >> 21) & 0x7F, (size >> 14) & 0x7F, (size >> 7) & 0x7F, size & 0x7F])
    return b"ID3\x03\x00\x00" + synchsafe + body


def sounds(expected: dict) -> None:
    tags = ["-metadata", f"artist={MARK} Artist", "-metadata", f"title={MARK} Title", "-metadata", f"comment={MARK} Comment",
            "-metadata", "date=2001-02-03"]
    tone = ["-f", "lavfi", "-i", "sine=frequency=440:sample_rate=8000:duration=0.5"]

    wav = HERE / "tags.wav"
    ffmpeg(*tone, "-ac", "1", "-c:a", "pcm_s16le", *tags, "-write_bext", "1", "-metadata", f"originator={MARK} Originator", str(wav))
    data = bytearray(wav.read_bytes())
    tag = id3v2({"TPE1": f"{MARK} Artist"})
    data += b"id3 " + struct.pack("<I", len(tag)) + tag + (b"\0" if len(tag) % 2 else b"")
    data[4:8] = struct.pack("<I", len(data) - 8)
    wav.write_bytes(bytes(data))
    expected["tags.wav"] = {"mime": "audio/wav", "durationMs": 500, "forbidden": [MARK, "LIST", "bext", "id3 "], "kept": ["fmt ", "data"]}

    mp3 = HERE / "tags.mp3"
    ffmpeg(*tone, "-ac", "1", "-c:a", "libmp3lame", "-b:a", "16k", *tags, "-id3v2_version", "3", "-write_id3v1", "1", str(mp3))
    expected["tags.mp3"] = {"mime": "audio/mpeg", "durationMs": 500, "forbidden": [MARK, "ID3", "TAG"], "kept": []}

    opus = HERE / "tags.ogg"
    # One comment so long that the comment header goes over two pages, as a cover picture does.
    ffmpeg("-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:duration=0.5", "-ac", "1", "-c:a", "libopus", "-b:a", "16k",
           *tags, "-metadata", "description=" + "x" * 70000, str(opus))
    expected["tags.ogg"] = {"mime": "audio/ogg", "durationMs": 500, "forbidden": [MARK, "xxxxxxxx"], "kept": ["OpusHead", "OpusTags"]}

    vorbis = HERE / "vorbis.ogg"
    ffmpeg("-f", "lavfi", "-i", "sine=frequency=440:sample_rate=22050:duration=0.5", "-ac", "1", "-c:a", "libvorbis", "-q:a", "0",
           *tags, str(vorbis))
    expected["vorbis.ogg"] = {"mime": "audio/ogg", "durationMs": 500, "forbidden": [MARK], "kept": ["\x01vorbis", "\x03vorbis", "\x05vorbis"]}

    flac = HERE / "tags.flac"
    ffmpeg(*tone, "-ac", "1", "-c:a", "flac", *tags, str(flac))
    expected["tags.flac"] = {"mime": "audio/flac", "durationMs": 500, "forbidden": [MARK], "kept": ["fLaC"]}

    m4a = HERE / "tags.m4a"
    ffmpeg("-f", "lavfi", "-i", "sine=frequency=440:sample_rate=22050:duration=0.5", "-ac", "1", "-c:a", "aac", "-b:a", "16k",
           *tags, "-metadata", "creation_time=2001-02-03T04:05:06Z", str(m4a))
    expected["tags.m4a"] = {"mime": "audio/mp4", "durationMs": 500, "forbidden": [MARK, "udta", "Lavf"], "kept": ["moov", "mdat"]}


XMP_UUID = bytes.fromhex("BE7ACFCB97A942E89C71999491E3AFAC")


def videos(expected: dict) -> None:
    picture = ["-f", "lavfi", "-i", f"testsrc2=size={W}x{H}:rate=10:duration=0.5"]
    tone = ["-f", "lavfi", "-i", "sine=frequency=440:sample_rate=22050:duration=0.5"]
    tags = ["-metadata", f"title={MARK} Title", "-metadata", f"artist={MARK} Artist", "-metadata", "creation_time=2001-02-03T04:05:06Z"]

    mp4 = HERE / "located.mp4"
    ffmpeg(*picture, *tone, "-c:v", "libx264", "-preset", "veryfast", "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "16k", "-ac", "1",
           *tags, "-metadata", "location=+12.3456+065.4321/", str(mp4))
    # XMP in a box of its own at the end, as Adobe's programs add it.
    packet = f'<x:xmpmeta xmlns:x="adobe:ns:meta/"><dc:creator>{MARK} Creator</dc:creator></x:xmpmeta>'.encode()
    with open(mp4, "ab") as out:
        out.write(struct.pack(">I", 8 + 16 + len(packet)) + b"uuid" + XMP_UUID + packet)
    expected["located.mp4"] = {
        "mime": "video/mp4", "width": W, "height": H, "durationMs": 500,
        "forbidden": [MARK, "+12.3456+065.4321", "udta", "Lavf"], "kept": ["moov", "mdat", "avcC"],
    }

    mov = HERE / "located.mov"
    ffmpeg(*picture, *tone, "-c:v", "libx264", "-preset", "veryfast", "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "16k", "-ac", "1",
           "-movflags", "use_metadata_tags", *tags,
           "-metadata", "com.apple.quicktime.location.ISO6709=+12.3456+065.4321+007.000/",
           "-metadata", f"com.apple.quicktime.make={MARK} Make", "-metadata", f"com.apple.quicktime.model={MARK} Model",
           "-metadata", f"com.apple.quicktime.software={MARK} Software", "-f", "mov", str(mov))
    expected["located.mov"] = {
        "mime": "video/quicktime", "width": W, "height": H, "durationMs": 500,
        "forbidden": [MARK, "+12.3456+065.4321", "com.apple.quicktime", "Lavf"], "kept": ["moov", "mdat", "avcC"],
    }

    webm = HERE / "tags.webm"
    ffmpeg(*picture, "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:duration=0.5", "-c:v", "libvpx", "-b:v", "50k",
           "-c:a", "libopus", "-b:a", "16k", "-ac", "1", *tags, str(webm))
    expected["tags.webm"] = {"mime": "video/webm", "width": W, "height": H, "durationMs": 500, "forbidden": [MARK], "kept": ["webm"]}


def main() -> None:
    os.chdir(HERE)
    expected: dict = {}
    tiff, xmp = jpegs(expected)
    pngs(expected, tiff, xmp)
    gif(expected)
    webps(expected, tiff, xmp)
    heifs(expected)
    bmps(expected)
    sounds(expected)
    videos(expected)
    # Every sample has what it is to lose: checked here, so that a test never passes on a
    # sample that had nothing to strip.
    for name, about in expected.items():
        data = (HERE / name).read_bytes()
        assert MARK.encode() in data, name
        for kept in about["kept"]:
            assert kept.encode("latin-1") in data, (name, kept)
    (HERE / "expected.json").write_text(json.dumps(expected, indent=1, sort_keys=True) + "\n")


if __name__ == "__main__":
    main()
