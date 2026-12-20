#!/usr/bin/env python3
"""Writes the emoji's names and search words in each of the apps' languages, from Unicode's
CLDR (its annotations: a name for each emoji, "tts", and words it is known by):

    scripts/make-emoji-names.py cldr-common-49.zip

The zip is CLDR's own, https://unicode.org/Public/cldr/49/cldr-common-49.zip; this checks it
against the SHA-512 that Unicode publishes beside it (hashes/SHASUM512.txt), written below.
CLDR 49 is the release with the names of Emoji 18.0, the version of emoji-test.txt that
scripts/make-emoji.py made the apps' list from. For a newer list, a newer CLDR: its version
and checksum below, then this again.

Made from the list the apps already have (android/app/src/main/assets/emoji.txt, which
scripts/make-emoji.py writes), in its order, one file for each language:

  android/app/src/main/assets/emoji-LANG.txt  (iOS reads the same, through ios/Smaltino/emoji-LANG.txt)
  web/src/emoji-names/LANG.ts                 (the same lines as one string, fetched by the web
                                               client for its language only)

Each line is `emoji<TAB>name<TAB>words`: the name in that language, and the words a search
finds it by, separated by `|` (those that are already part of the name, or of another of its
words, left out: a search matches parts of words). For English the name is left empty: it
is emoji.txt's, from Unicode's emoji-test.txt, as before. After the emoji come the five
skin tones (U+1F3FB to U+1F3FF), with their names in every language, English too: a
reaction in a skin tone is called by its emoji's name and its tone's ("thumbs up: medium
skin tone"), as CLDR names them. The names come from annotations/LANG.xml and, for the
sequences (flags, keycaps, families), from annotationsDerived/LANG.xml. Every emoji of the
list has a name in each language; this stops where one has none.

CLDR's data is under the Unicode License V3 (NOTICE).
"""

import hashlib
import json
import sys
import unicodedata
import xml.etree.ElementTree as ET
import zipfile
from pathlib import Path

CLDR_VERSION = "49"
SHA512 = (
    "c704a2baf9ce4e28f40e242f8b2fbd0123579bb2c56daaaf8a92d72abd02485a"
    "1f60095c3cc4fe89eaf2d5c9f5fd07954c2eaee88839f97e18b1ff37cd62e2d8"
)
LANGUAGES = ("en", "nl", "es")
TONES = ["\U0001f3fb", "\U0001f3fc", "\U0001f3fd", "\U0001f3fe", "\U0001f3ff"]
ROOT = Path(__file__).resolve().parent.parent


def plain(emoji: str) -> str:
    """CLDR writes every emoji without its variation selectors (U+FE0F)."""
    return emoji.replace("\ufe0f", "")


def folded(words: str) -> str:
    """Small letters without accents: how a search compares (as the apps do)."""
    return "".join(c for c in unicodedata.normalize("NFD", words.lower()) if not unicodedata.combining(c))


def annotations(cldr: zipfile.ZipFile, language: str) -> tuple[dict[str, str], dict[str, list[str]]]:
    """The names ("tts") and the words of every emoji CLDR has for `language`."""
    names: dict[str, str] = {}
    words: dict[str, list[str]] = {}
    for folder in ("annotations", "annotationsDerived"):
        root = ET.fromstring(cldr.read(f"common/{folder}/{language}.xml"))
        for annotation in root.iter("annotation"):
            emoji, text = annotation.get("cp"), (annotation.text or "").strip()
            if not emoji or not text or text == "↑↑↑":
                continue
            if annotation.get("type") == "tts":
                names.setdefault(emoji, text)
            else:
                words.setdefault(emoji, [w.strip() for w in text.split("|") if w.strip()])
    return names, words


def search_words(name: str, words: list[str]) -> list[str]:
    """The words worth keeping beside the name: not part of it, nor of a longer one kept."""
    kept: list[str] = []
    for word in sorted({w.lower() for w in words}, key=lambda w: (-len(w), w)):
        if folded(word) in folded(name) or any(folded(word) in folded(other) for other in kept):
            continue
        kept.append(word)
    return sorted(kept)


def main() -> None:
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    source = Path(sys.argv[1])
    digest = hashlib.sha512(source.read_bytes()).hexdigest()
    if digest != SHA512:
        sys.exit(f"{source}: not CLDR {CLDR_VERSION}'s cldr-common zip (SHA-512 {digest})")
    listed = ROOT / "android/app/src/main/assets/emoji.txt"
    emoji = [line.split("\t", 1)[0] for line in listed.read_text(encoding="utf-8").splitlines() if "\t" in line and not line.startswith("# ")]
    with zipfile.ZipFile(source) as cldr:
        for language in LANGUAGES:
            names, words = annotations(cldr, language)
            lines = []
            for e in emoji + TONES:
                name = names.get(plain(e))
                if name is None:
                    sys.exit(f"CLDR {CLDR_VERSION} has no {language} name for {e} ({' '.join(f'U+{ord(c):04X}' for c in e)})")
                # English keeps emoji-test.txt's names (emoji.txt), but for the tones.
                shown = "" if language == "en" and e not in TONES else name
                lines.append(f"{e}\t{shown}\t{'|'.join(search_words(name, words.get(plain(e), [])))}\n")
            text = "".join(lines)
            asset = ROOT / f"android/app/src/main/assets/emoji-{language}.txt"
            asset.write_text(text, encoding="utf-8")
            link = ROOT / f"ios/Smaltino/emoji-{language}.txt"
            if not link.is_symlink():
                link.symlink_to(f"../../android/app/src/main/assets/emoji-{language}.txt")
            module = ROOT / f"web/src/emoji-names/{language}.ts"
            module.parent.mkdir(parents=True, exist_ok=True)
            module.write_text(
                f"// Made by scripts/make-emoji-names.py from Unicode's CLDR {CLDR_VERSION} ({language}). Not written by hand.\n"
                "// Lines of emoji<TAB>name<TAB>words|words, as android/app/src/main/assets/emoji-"
                f"{language}.txt.\n"
                f"export default {json.dumps(text, ensure_ascii=False)};\n",
                encoding="utf-8",
            )
            print(f"{language}: {len(lines)} emoji, {len(text.encode())} bytes")


if __name__ == "__main__":
    main()
