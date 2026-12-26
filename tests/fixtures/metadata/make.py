#!/usr/bin/env python3
"""Makes the sample files that the metadata tests of the three apps strip.

Every file is small and made from nothing (a gradient, a tone, a test picture), with
metadata that names nobody: each text field holds PRIVATE-MARKER, GPS points at the sea
(12.3456 N, 65.4321 E) and dates are 2001-02-03. expected.json says for each file what it is,
how large it is shown, how many frames it has and how long it plays, which bytes must be gone
after stripping and which must stay; and of a damaged one what becomes of it (`damaged`).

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


# ---- Timed metadata: a track of samples beside the pictures and the sound ------------------------
#
# ffmpeg writes no such track, so it is added here by hand to what ffmpeg made, laid out as
# ISO/IEC 14496-12 and the QuickTime File Format describe it (and, for the boxed one, as
# AVFoundation writes it when an iPhone records where it is).

CONTAINERS = {b"moov", b"trak", b"mdia", b"minf", b"stbl", b"dinf", b"edts", b"mvex", b"moof", b"traf"}


def boxes(data: bytes) -> list:
    """The boxes of a movie that ffmpeg made, as [kind, contents]; a container's contents a list of its own."""
    found, at = [], 0
    while at + 8 <= len(data):
        size, kind = struct.unpack(">I4s", data[at : at + 8])
        assert size >= 8, kind  # (ffmpeg writes no 64-bit or open-ended sizes into files this small)
        body = data[at + 8 : at + size]
        found.append([kind, boxes(body) if kind in CONTAINERS else body])
        at += size
    return found


def box(kind: bytes, contents) -> bytes:
    body = contents if isinstance(contents, bytes) else b"".join(box(k, c) for k, c in contents)
    return struct.pack(">I", 8 + len(body)) + kind + body


def inside(tree: list, *kinds: bytes) -> list:
    """The contents of the first box of each kind in turn, one inside the other."""
    for kind in kinds:
        tree = next(c for k, c in tree if k == kind)
    return tree


def table(entries: list, form: str = ">I") -> bytes:
    """A full box's body (version and flags 0) of counted entries."""
    return struct.pack(">II", 0, len(entries)) + b"".join(struct.pack(form, *(e if isinstance(e, tuple) else (e,))) for e in entries)


def bumped(moov: list, track: int) -> None:
    """The movie's next track ID made one past `track` (in mvhd, version 0)."""
    mvhd = bytearray(inside(moov, b"mvhd"))
    assert mvhd[0] == 0
    mvhd[96:100] = struct.pack(">I", track + 1)
    next(entry for entry in moov if entry[0] == b"mvhd")[1] = bytes(mvhd)


def timed_trak(track: int, handler: bytes, entry: bytes, durations: list[int], sizes: list[int] | int, chunks: list[tuple[int, int]],
               offsets: list[int], quicktime: bool, wide: bool = False) -> list:
    """A track of timed metadata, as [kind, contents], with one sample description `entry`: its
    samples' durations (at 1000 a second) and sizes (or the one size of all), its chunks as
    (first chunk, samples in each) runs and where each chunk starts (in 64 bits if `wide`:
    co64). Referring to the pictures, track 1 (cdsc). Empty tables where all is in fragments."""
    duration = sum(durations)
    identity = struct.pack(">9I", 0x10000, 0, 0, 0, 0x10000, 0, 0, 0, 0x40000000)
    tkhd = struct.pack(">IIIIII8xhhh2x", 0x0F if quicktime else 0x03, 0, 0, track, 0, duration, 0, 0, 0) + identity + struct.pack(">II", 0, 0)
    mdhd = struct.pack(">IIIIIHH", 0, 0, 0, 1000, duration, 0x55C4, 0)
    if quicktime:
        hdlr = struct.pack(">I4s4s4sII", 0, b"mhlr", handler, b"appl", 1, 0) + b"\x0eTimed metadata"
        header = [b"gmhd", [[b"gmin", struct.pack(">IHHHHHH", 0, 0x40, 0x8000, 0x8000, 0x8000, 0, 0)]]]
        data = [[b"hdlr", struct.pack(">I4s4s4sII", 0, b"dhlr", b"alis", b"appl", 0, 0) + b"\0"],
                [b"dinf", [[b"dref", struct.pack(">II", 0, 1) + box(b"alis", struct.pack(">I", 1))]]]]
    else:
        hdlr = struct.pack(">I4s4s12x", 0, b"\0\0\0\0", handler) + b"Timed metadata\0"
        header = [b"nmhd", struct.pack(">I", 0)]
        data = [[b"dinf", [[b"dref", struct.pack(">II", 0, 1) + box(b"url ", struct.pack(">I", 1))]]]]
    runs: list[tuple[int, int]] = []  # (samples, duration)
    for d in durations:
        if runs and runs[-1][1] == d:
            runs[-1] = (runs[-1][0] + 1, d)
        else:
            runs.append((1, d))
    if isinstance(sizes, int):
        stsz = struct.pack(">III", 0, sizes, len(durations))
    else:
        stsz = struct.pack(">III", 0, 0, len(sizes)) + b"".join(struct.pack(">I", s) for s in sizes)
    stbl = [
        [b"stsd", struct.pack(">II", 0, 1) + entry],
        [b"stts", table(runs, ">II")],
        [b"stsc", table([(first, count, 1) for first, count in chunks], ">III")],
        [b"stsz", stsz],
        [b"co64", table(offsets, ">Q")] if wide else [b"stco", table(offsets)],
    ]
    return [b"trak", [
        [b"tkhd", tkhd],
        [b"tref", [[b"cdsc", struct.pack(">I", 1)]]],
        [b"mdia", [[b"mdhd", mdhd], [b"hdlr", hdlr], [b"minf", [header, *data, [b"stbl", stbl]]]]],
    ]]


LOCATION_KEY = "com.apple.quicktime.location.ISO6709"


def mebx_entry() -> bytes:
    """A boxed metadata sample description (mebx) as AVFoundation writes one for an iPhone's
    place: its keys 1, the place (a type of its own, which is UTF-8 text), and 2, a description."""
    place = box(b"keyd", b"mdta" + LOCATION_KEY.encode()) + box(b"dtyp", struct.pack(">I", 1) + LOCATION_KEY.encode())
    place += box(b"ctps", box(b"dtyp", struct.pack(">II", 0, 1)))
    words = box(b"keyd", b"mdta" + b"com.apple.quicktime.description") + box(b"dtyp", struct.pack(">II", 0, 1))
    return box(b"mebx", bytes(6) + struct.pack(">H", 1) + box(b"keys", box(struct.pack(">I", 1), place) + box(struct.pack(">I", 2), words)))


def mebx_samples() -> list[bytes]:
    """Five samples of boxed metadata, a tenth of a second each: the place, moving a little,
    and every other time a description. A sample is a box per item, of its key's number."""
    def item(key: int, value: str) -> bytes:
        return struct.pack(">II", 8 + len(value.encode()), key) + value.encode()
    return [item(1, f"+12.3456+065.4321+007.{n}00/") + (item(2, f"{MARK} Description {n}") if n % 2 == 0 else b"") for n in range(5)]


# GoPro's GPMF: (lat, lon) in 1/10,000,000 degree, a GPS5 entry's first two numbers.
GPMF_PLACE = struct.pack(">ii", 123456000, 654321000)


def gpmf_sample(n: int) -> bytes:
    """A sample of GoPro's metadata (gpmd): keys, types and sizes (KLV), every one as long."""
    def klv(key: bytes, kind: bytes, size: int, values: bytes) -> bytes:
        count = len(values) // size
        return key + kind + struct.pack(">BH", size, count) + values + bytes(-len(values) % 4)
    name = klv(b"STNM", b"c", 1, f"{MARK} GPS {n}".encode())
    gps = klv(b"GPS5", b"l", 20, GPMF_PLACE + struct.pack(">iii", 7000 + n, 0, 0))
    return klv(b"DEVC", b"\0", 1, klv(b"STRM", b"\0", 1, name + gps))


def timed_mov(expected: dict, picture: list[str], tone: list[str]) -> None:
    """A QuickTime movie as an iPhone records one where it may know its place: beside the
    pictures and the sound, a track of boxed metadata (mebx) that says where it was, moment by
    moment, among other things; and, as a GoPro writes, a track of its GPS (gpmd). Their
    samples lie in chunks between those of the pictures and the sound: the boxed ones found by
    64-bit offsets (co64) in runs of two, one and two samples, each of its own size; the GPS
    ones by 32-bit offsets (stco), two in each chunk, all of the same size."""
    mov = HERE / "timed.mov"
    ffmpeg(*picture, *tone, "-c:v", "libx264", "-preset", "veryfast", "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "16k", "-ac", "1",
           "-f", "mov", str(mov))
    top = boxes(mov.read_bytes())
    assert [k for k, _ in top][-2:] == [b"mdat", b"moov"], [k for k, _ in top]
    start = sum(len(box(k, c)) for k, c in top[:-2]) + 8
    mdat, moov = top[-2][1], top[-1][1]
    traks = [c for k, c in moov if k == b"trak"]
    # The mdat cut where each chunk of the pictures and the sound starts.
    stcos = [inside(t, b"mdia", b"minf", b"stbl", b"stco") for t in traks]
    starts = sorted({o for stco in stcos for o in struct.unpack(f">{len(stco) // 4 - 2}I", stco[8:])})
    assert starts[0] == start and len(starts) >= 6, starts
    pieces = [mdat[a - start : b - start] for a, b in zip(starts, starts[1:] + [start + len(mdat)])]

    boxed = mebx_samples()
    gps = [gpmf_sample(n) for n in range(4)]
    assert len({len(s) for s in gps}) == 1
    # After so many pieces, which chunk of which track.
    after = {1: [(4, gps[0:2])], 2: [(3, boxed[0:2])], 4: [(3, boxed[2:3])], 5: [(4, gps[2:4])], 6: [(3, boxed[3:5])]}
    body, moved, offsets = b"", {}, {3: [], 4: []}
    for index, piece in enumerate(pieces):
        moved[starts[index]] = start + len(body)
        body += piece
        for track, chunk in after.get(index + 1, []):
            offsets[track].append(start + len(body))
            body += b"".join(chunk)
    for trak in traks:
        stbl = inside(trak, b"mdia", b"minf", b"stbl")
        old = inside(stbl, b"stco")
        values = struct.unpack(f">{len(old) // 4 - 2}I", old[8:])
        next(entry for entry in stbl if entry[0] == b"stco")[1] = table([moved[v] for v in values])
    gpmd = box(b"gpmd", bytes(6) + struct.pack(">H", 1))
    last = max(i for i, (k, _) in enumerate(moov) if k == b"trak")
    moov[last + 1 : last + 1] = [
        timed_trak(3, b"meta", mebx_entry(), [100] * 5, [len(s) for s in boxed], [(1, 2), (2, 1), (3, 2)], offsets[3], True, wide=True),
        timed_trak(4, b"meta", gpmd, [125] * 4, len(gps[0]), [(1, 2)], offsets[4], True),
    ]
    bumped(moov, 4)
    mov.write_bytes(b"".join(box(k, c) for k, c in top[:-2]) + box(b"mdat", body) + box(b"moov", moov))
    expected["timed.mov"] = {
        "mime": "video/quicktime", "width": W, "height": H, "durationMs": 500, "timed": 2,
        "forbidden": [MARK, "+12.3456+065.4321", "com.apple.quicktime", GPMF_PLACE.decode("latin-1"), "Lavf"],
        "kept": ["moov", "mdat", "avcC", "mebx", "keys", "co64", "gpmd"],
    }


# Google's camera motion metadata (camm), type 5: GPS, as little-endian doubles.
CAMM_PLACE = struct.pack("<dd", 12.3456, 65.4321)


def run_sizes(tfhd: bytes, trun: bytes) -> int:
    """How many bytes the samples of a track run (trun) hold together, their sizes listed or all
    as large as the track fragment's header (tfhd) says."""
    flags, count = struct.unpack(">II", trun[:8])
    at = 8 + (4 if flags & 0x1 else 0) + (4 if flags & 0x4 else 0)
    each = 4 * bin(flags & 0xF00).count("1")
    before = 4 if flags & 0x100 else 0
    if flags & 0x200:
        return sum(struct.unpack(">I", trun[at + i * each + before : at + i * each + before + 4])[0] for i in range(count))
    header = struct.unpack(">I", tfhd[:4])[0]
    assert header & 0x10, hex(header)
    field = 8 + (8 if header & 0x1 else 0) + (4 if header & 0x2 else 0) + (4 if header & 0x8 else 0)
    return count * struct.unpack(">I", tfhd[field : field + 4])[0]


# How each fragment's track fragments of the metadata say where their samples are, (boxed,
# camera motion): from the moof's start (default-base-is-moof) or from where the file says
# (base-data-offset), with the run's data offset; and their sizes: listed in the run, all as
# the track fragment's header says, or as the movie's defaults (trex) say. (The boxed samples'
# sizes differ: listed.) Left out, though the stripper knows them, as one of the three readers
# the tests ask does not find such samples where they are: a track fragment with no start of
# its own (where the one before it ended), after which AVFoundation reads no further; a run
# without a data offset at the base the header says, which Android does not read there; and a
# second run in a track fragment, going on where the first ended, which ffmpeg reads from the
# base again.
TIMED_MP4_WAYS = [(("moof", "run"), ("file", "run")), (("moof", "run"), ("moof", "header")), (("moof", "run"), ("file", "movie"))]


def timed_mp4(expected: dict, picture: list[str], tone: list[str]) -> None:
    """A fragmented MP4, as a device that writes as it goes does (moof, traf, trun): beside the
    pictures and the sound, a track of boxed metadata (mebx, of ISO's 'meta' handler) with the
    place, and a camera motion track (camm, as 360° cameras write one) with GPS positions, in
    every fragment after the pictures and the sound, found in each of the ways TIMED_MP4_WAYS
    says."""
    mp4 = HERE / "timed.mp4"
    ffmpeg(*picture, *tone, "-c:v", "libx264", "-preset", "veryfast", "-pix_fmt", "yuv420p", "-g", "2", "-c:a", "aac", "-b:a", "16k",
           "-ac", "1", "-movflags", "frag_keyframe+empty_moov+default_base_moof", str(mp4))
    top = [entry for entry in boxes(mp4.read_bytes()) if entry[0] != b"mfra"]  # (whose offsets would move)
    moov = inside(top, b"moov")
    boxed = mebx_samples()
    motion = [struct.pack("<HH", 0, 5) + CAMM_PLACE + struct.pack("<d", 7.0 + n / 10) for n in range(5)]
    assert len({len(m) for m in motion}) == 1
    camm = box(b"camm", bytes(6) + struct.pack(">H", 1))
    last = max(i for i, (k, _) in enumerate(moov) if k == b"trak")
    moov[last + 1 : last + 1] = [
        timed_trak(3, b"meta", mebx_entry(), [], [], [], [], quicktime=False),
        timed_trak(4, b"camm", camm, [], [], [], [], quicktime=False),
    ]
    bumped(moov, 4)
    inside(moov, b"mvex").extend([[b"trex", struct.pack(">IIIIII", 0, 3, 1, 100, 0, 0)],
                                  [b"trex", struct.pack(">IIIIII", 0, 4, 1, 100, len(motion[0]), 0)]])

    fragments = [i for i, (k, _) in enumerate(top) if k == b"moof"]
    assert len(fragments) == 3 and all(top[i + 1][0] == b"mdat" for i in fragments), [k for k, _ in top]
    spans = [(0, 2), (2, 4), (4, 5)]  # the samples of each fragment: 0.2 s, 0.2 s, 0.1 s
    starts = []  # (moof, its track fragment, how it says where its samples start, where in the mdat they do)
    for index, (first, end), ways in zip(fragments, spans, TIMED_MP4_WAYS):
        moof, mdat = top[index][1], top[index + 1][1]
        old = len(box(b"moof", moof))
        # The pictures' and the sound's runs fill the mdat, in that order, from the moof's start.
        ends = []
        for kind, traf in moof:
            if kind == b"traf":
                flags = struct.unpack(">I", inside(traf, b"tfhd")[:4])[0]
                assert flags & 0x020000 and not flags & 1, hex(flags)
                run = inside(traf, b"trun")
                ends.append(struct.unpack(">i", run[8:12])[0] + run_sizes(inside(traf, b"tfhd"), run))
        assert max(ends) == ends[-1] == old + 8 + len(mdat), (ends, old, len(mdat))
        added = []
        within = len(mdat)
        for track, samples, (start, sizes) in zip((3, 4), (boxed[first:end], motion[first:end]), ways):
            assert sizes == "run" or len({len(s) for s in samples}) == 1
            header = {"moof": 0x020000, "file": 0x1}[start] | (0x10 if sizes == "header" else 0)
            tfhd = struct.pack(">II", header, track) + (bytes(8) if start == "file" else b"")
            tfhd += struct.pack(">I", len(samples[0])) if sizes == "header" else b""
            trun = struct.pack(">III", 0x100 | (0x200 if sizes == "run" else 0) | 0x1, len(samples), 0)
            trun += b"".join(struct.pack(">II", 100, len(s)) if sizes == "run" else struct.pack(">I", 100) for s in samples)
            traf = [[b"tfhd", tfhd], [b"tfdt", struct.pack(">IQ", 1 << 24, first * 100)], [b"trun", trun]]
            added.append([b"traf", traf])
            starts.append((index, traf, start, within))
            mdat += b"".join(samples)
            within += sum(len(s) for s in samples)
        grown = sum(len(box(*traf)) for traf in added)
        for kind, traf in moof:
            if kind == b"traf":
                for entry in traf:
                    if entry[0] == b"trun":
                        run = bytearray(entry[1])
                        run[8:12] = struct.pack(">i", struct.unpack(">i", run[8:12])[0] + grown)
                        entry[1] = bytes(run)
        moof.extend(added)
        top[index + 1][1] = mdat
    # Where the metadata's samples start, now that the file is laid out: the first run's data
    # offset from the moof's start, or the file's own offset in the track fragment's header
    # (and the run's data offset 0).
    for index, traf, start, within in starts:
        moof_size = len(box(b"moof", top[index][1]))
        if start == "moof":
            traf[2][1] = traf[2][1][:8] + struct.pack(">i", moof_size + 8 + within) + traf[2][1][12:]
        else:
            at = sum(len(box(k, c)) for k, c in top[: index + 1]) + 8 + within
            traf[0][1] = traf[0][1][:8] + struct.pack(">Q", at) + traf[0][1][16:]
    mp4.write_bytes(b"".join(box(k, c) for k, c in top))
    expected["timed.mp4"] = {
        "mime": "video/mp4", "width": W, "height": H, "durationMs": 600, "timed": 2,
        "forbidden": [MARK, "+12.3456+065.4321", "com.apple.quicktime", CAMM_PLACE.decode("latin-1"), "Lavf"],
        "kept": ["moof", "trun", "mebx", "keys", "camm", "avcC"],
    }


def timed(expected: dict) -> None:
    picture = ["-f", "lavfi", "-i", f"testsrc2=size={W}x{H}:rate=10:duration=0.5"]
    tone = ["-f", "lavfi", "-i", "sine=frequency=440:sample_rate=22050:duration=0.5"]
    timed_mov(expected, picture, tone)
    timed_mp4(expected, picture, tone)


def jpeg_parts(data: bytes) -> list[bytes]:
    """The beginning of a JPEG, each of its parts up to its picture, and all the rest."""
    parts, at = [data[:2]], 2
    while data[at + 1] != 0xDA:
        end = at + 2 + int.from_bytes(data[at + 2 : at + 4], "big")
        parts.append(data[at:end])
        at = end
    return [*parts, data[at:]]


def damaged(expected: dict) -> None:
    """Files that are not quite as their kind should be, of samples that are: "damaged" says so,
    "anew" the kind that such a picture is written anew as, and "refused" that it moves and
    cannot be sent. And two with notes in places of their own that are not damaged."""
    exif, turned = ((HERE / name).read_bytes() for name in ("exif.jpg", "turned.jpg"))
    notes = expected["exif.jpg"]["forbidden"]

    # Bytes that belong to nothing between two parts, after the camera's notes; and a part of a
    # kind that nobody knows.
    unknown = b"\xff\xf5" + struct.pack(">H", 2 + len(MARK)) + MARK.encode()
    for name, whole, between, size in (
        ("stray.jpg", exif, b"stray", (W, H)),
        ("stray-turned.jpg", turned, b"stray", (H, W)),
        ("unknown.jpg", exif, unknown, (W, H)),
    ):
        parts = jpeg_parts(whole)
        (HERE / name).write_bytes(b"".join([*parts[:-2], between, *parts[-2:]]))
        expected[name] = {
            "mime": "image/jpeg", "width": size[0], "height": size[1], "frames": 1, "damaged": True, "anew": "image/jpeg",
            "forbidden": notes, "kept": ["ICC_PROFILE"],
        }

    # A small copy in the part that says which kind of JPEG it is: eight pixels by two.
    parts = jpeg_parts(exif)
    assert parts[1][4:9] == b"JFIF\0"
    copy = (MARK.encode() * 4)[: 8 * 2 * 3]
    jfif = parts[1][4:16] + bytes((8, 2)) + copy
    parts[1] = b"\xff\xe0" + struct.pack(">H", 2 + len(jfif)) + jfif
    (HERE / "small-copy.jpg").write_bytes(b"".join(parts))
    expected["small-copy.jpg"] = dict(expected["exif.jpg"], kept=["ICC_PROFILE", "JFIF"])

    # Broken off: a PNG just before its picture is whole, a GIF in its last frame, and a WebP
    # that moves.
    png = (HERE / "text.png").read_bytes()
    after = png.rindex(b"tEXt") - 4
    (HERE / "cut.png").write_bytes(png[: after - 40])
    expected["cut.png"] = {
        "mime": "image/png", "width": W, "height": H, "frames": 1, "damaged": True, "anew": "image/png",
        "forbidden": [MARK, "tEXt", "zTXt", "iTXt", "eXIf", "tIME"], "kept": ["iCCP"],
    }
    gif = (HERE / "comment.gif").read_bytes()
    (HERE / "cut.gif").write_bytes(gif[:-200])
    expected["cut.gif"] = dict(expected["comment.gif"], frames=2, durationMs=300, damaged=True)
    webp = (HERE / "moving.webp").read_bytes()
    # (Its notes stand at its end: here they come before its frames.)
    chunks, at = [], 12
    while at < len(webp):
        end = at + 8 + (int.from_bytes(webp[at + 4 : at + 8], "little") + 1 & ~1)
        chunks.append(webp[at:end])
        at = end
    told = [c for c in chunks if c[:4] in (b"EXIF", b"XMP ")]
    drawn = [c for c in chunks if c not in told]
    whole = b"".join([drawn[0], *told, *drawn[1:]])
    (HERE / "cut.webp").write_bytes((b"RIFF" + struct.pack("<I", len(whole) + 4) + b"WEBP" + whole)[:-100])
    expected["cut.webp"] = dict(expected["moving.webp"], damaged=True, refused=True, kept=[])

    # A part of a program's own within a frame of a WebP.
    own = b"mine" + struct.pack("<I", len(MARK)) + MARK.encode()
    for n, c in enumerate(chunks):
        if c[:4] == b"ANMF":
            size = int.from_bytes(c[4:8], "little")
            chunks[n] = b"ANMF" + struct.pack("<I", size + len(own)) + c[8:] + own
    whole = b"".join(chunks)
    (HERE / "in-frames.webp").write_bytes(b"RIFF" + struct.pack("<I", len(whole) + 4) + b"WEBP" + whole)
    expected["in-frames.webp"] = dict(expected["moving.webp"], forbidden=[*expected["moving.webp"]["forbidden"], "mine"])


GROUPS = {"jpegs": None, "pngs": None, "gif": gif, "webps": None, "heifs": heifs, "bmps": bmps, "sounds": sounds, "videos": videos,
          "timed": timed, "damaged": damaged}


def main() -> None:
    os.chdir(HERE)
    expected: dict = {}
    if len(sys.argv) > 1:
        # Only the groups named (those that need nothing of the others), the rest as they are.
        expected = json.loads((HERE / "expected.json").read_text())
        for group in sys.argv[1:]:
            assert GROUPS.get(group), f"{group}: one of {[g for g, made in GROUPS.items() if made]}"
            GROUPS[group](expected)
    else:
        tiff, xmp = jpegs(expected)
        pngs(expected, tiff, xmp)
        gif(expected)
        webps(expected, tiff, xmp)
        heifs(expected)
        bmps(expected)
        sounds(expected)
        videos(expected)
        timed(expected)
        damaged(expected)
    # Every sample has what it is to lose: checked here, so that a test never passes on a
    # sample that had nothing to strip.
    for name, about in expected.items():
        data = (HERE / name).read_bytes()
        assert MARK.encode() in data, name
        for kept in about["kept"]:
            assert about.get("damaged") or kept.encode("latin-1") in data, (name, kept)
    (HERE / "expected.json").write_text(json.dumps(expected, indent=1, sort_keys=True) + "\n")


if __name__ == "__main__":
    main()
