#!/usr/bin/env python3
"""The emoji that the web client draws itself: the newer ones, which many systems lack.

A browser draws an emoji with an emoji font of the device's own, and that is only as new as
the system: one older than the emoji lacks it. A message with such an emoji then shows an
empty box on the web where the sender's device showed a face (a tester's 🫪, U+1FAEA, of
Unicode 17, on 25 November 2026). The Android app has EmojiCompat's font, which Google Play keeps up to date,
and iOS has Apple's, which comes with every update.

So the web client names, last in every typeface it sets (fonts.ts), a family of its own,
"Smaltino Emoji", for the emoji of Emoji 13.0 (2020) and later only (its unicode-range). In
it the device's own emoji font comes first, for its look; Google's Noto Color Emoji, cut down
to those emoji, only where that lacks one. A browser fetches that file only for an emoji that
the fonts before it cannot draw.

This makes web/public/fonts/smaltino-emoji.woff2 and web/src/emoji-font.css from pinned
downloads of Noto Emoji and of Unicode's list of emoji, and checks what it downloaded
against the hashes below. Once Unicode has new emoji and Noto draws them: new pins, and run
it again (it needs fontTools with brotli).

    scripts/emoji-font.py
"""

import hashlib
import sys
import tempfile
import urllib.request
from pathlib import Path

from fontTools import subset
from fontTools.ttLib import TTFont

NOTO_TAG = "v2026-09-24-unicode18_0"
NOTO = (
    f"https://raw.githubusercontent.com/googlefonts/noto-emoji/{NOTO_TAG}/2D/fonts/Noto-COLRv1.ttf",
    "b8e25ea68db82f9e4d0aee921f4420be2be39887bd5c893a2ad98710531f9d0c",
)
EMOJI_TEST = (
    "https://www.unicode.org/Public/18.0.0/emoji/emoji-test.txt",
    "8f3735cda1f92a779d78af67cf86066bb1f07143dc22f2ac29394d9bc57ab21a",
)
# The emoji from this version of Emoji on: what systems of the last few years may lack.
SINCE = (13, 0)
# Joiners and selectors: in the font, for the sequences, but never a reason to fetch it.
IGNORABLE = {0x200D, 0xFE0E, 0xFE0F}
# The emoji fonts of devices, by the names their systems give them. A browser tries the
# last @font-face of a family first (CSS Fonts 4, "composite fonts"): these, then ours.
LOCAL = ["Noto Color Emoji", "Segoe UI Emoji", "Apple Color Emoji"]

ROOT = Path(__file__).resolve().parent.parent
FONT = ROOT / "web/public/fonts/smaltino-emoji.woff2"
CSS = ROOT / "web/src/emoji-font.css"


def fetch(url: str, sha256: str, into: Path) -> Path:
    path = into / url.rsplit("/", 1)[1]
    with urllib.request.urlopen(url) as answer:
        path.write_bytes(answer.read())
    got = hashlib.sha256(path.read_bytes()).hexdigest()
    if got != sha256:
        sys.exit(f"{url}: sha256 {got}, expected {sha256}")
    return path


def chosen(emoji_test: Path) -> tuple[set[int], set[int]]:
    """The code points new since SINCE, and those of every sequence with one of them in it."""
    entries = []
    for line in emoji_test.read_text(encoding="utf-8").splitlines():
        if not line or line.startswith("#"):
            continue
        points, rest = line.split(";", 1)
        status, comment = rest.split("#", 1)
        if status.strip() not in ("fully-qualified", "component"):
            continue
        version = comment.split()[1]  # "E17.0"
        major, minor = version[1:].split(".")
        entries.append(([int(p, 16) for p in points.split()], (int(major), int(minor))))
    new = {points[0] for points, version in entries if len(points) == 1 and version >= SINCE}
    with_them = {p for points, _ in entries if new & set(points) for p in points}
    return new, new | with_them


def ranges(points: set[int]) -> str:
    """As a unicode-range: runs of neighbours as one."""
    runs: list[list[int]] = []
    for point in sorted(points):
        if runs and point == runs[-1][1] + 1:
            runs[-1][1] = point
        else:
            runs.append([point, point])
    return ", ".join(f"U+{a:X}" if a == b else f"U+{a:X}-{b:X}" for a, b in runs)


def main() -> None:
    with tempfile.TemporaryDirectory() as folder:
        into = Path(folder)
        noto = fetch(*NOTO, into)
        new, kept = chosen(fetch(*EMOJI_TEST, into))

        font = TTFont(noto)
        drawn = set(font.getBestCmap())
        missing = sorted(new - drawn)
        if missing:
            sys.exit("Noto does not draw " + ", ".join(f"U+{p:X}" for p in missing) + ": a newer NOTO_TAG?")
        options = subset.Options()
        options.flavor = "woff2"
        options.layout_features = ["*"]
        options.name_IDs = ["*"]
        options.name_languages = ["*"]
        options.notdef_outline = True
        options.hinting = False
        subsetter = subset.Subsetter(options)
        subsetter.populate(unicodes=sorted(kept & drawn))
        subsetter.subset(font)
        FONT.parent.mkdir(parents=True, exist_ok=True)
        font.flavor = "woff2"
        font.save(FONT)

    # What makes a browser reach for the family: the new emoji and what sequences with them
    # are made of, but not the joiners and selectors every older sequence has too.
    reach = ranges(kept - IGNORABLE)
    faces = [f'@font-face {{ font-family: "Smaltino Emoji"; src: url("/fonts/{FONT.name}") format("woff2"); font-display: swap; unicode-range: {reach}; }}']
    faces += [f'@font-face {{ font-family: "Smaltino Emoji"; src: local("{name}"); unicode-range: {reach}; }}' for name in LOCAL]
    CSS.write_text(
        "/* Made by scripts/emoji-font.py, which says why; not to be edited by hand.\n"
        f"   The emoji of Emoji {SINCE[0]}.{SINCE[1]} and later: the device's own emoji font where it\n"
        f"   draws them, Noto Color Emoji ({NOTO_TAG}) where it does not. */\n"
        + "\n".join(faces)
        + "\n"
    )
    print(f"{len(new)} new emoji, {len(kept)} code points; {FONT.relative_to(ROOT)}: {FONT.stat().st_size} bytes")


if __name__ == "__main__":
    main()
