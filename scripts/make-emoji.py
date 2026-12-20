#!/usr/bin/env python3
"""Writes web/src/emoji-data.ts and android/app/src/main/assets/emoji.txt (which the iOS app
reads too, through a link), the emoji the clients' pickers offer, from Unicode's emoji-test.txt:

    scripts/make-emoji.py [emoji-test.txt]

(Debian has one in the package unicode-data, /usr/share/unicode/emoji/emoji-test.txt, as new
as the system; Unicode's own are at https://www.unicode.org/Public/<version>/emoji/.)

Every fully qualified emoji with its name, in Unicode's groups and order. Left out are the
variants in a skin tone, which would more than double the list. The result is committed:
run this again only for a newer Unicode version. Each app leaves out what its device cannot
draw: Android and iOS ask the device's font about each emoji; the web, for the emoji of
Emoji 13.0 and later, by the version written beside them here (EmojiPicker.tsx). Mind
that the web's own emoji font (scripts/emoji-font.py) should be at least as new, and that
the names in the apps' other languages come from a CLDR of the same Emoji version: run
scripts/make-emoji-names.py after this."""
import json
import sys
from pathlib import Path

source = Path(sys.argv[1] if len(sys.argv) > 1 else "/usr/share/unicode/emoji/emoji-test.txt")
groups: list[tuple[str, list[list[str]]]] = []
version = ""
# The version of Emoji each emoji came with ("E17.0"), for those of 13.0 and later.
newer: dict[str, float] = {}
for line in source.read_text(encoding="utf-8").splitlines():
    if line.startswith("# Version:"):
        version = line.split(":", 1)[1].strip()
    elif line.startswith("# group:"):
        groups.append((line.split(":", 1)[1].strip(), []))
    elif "; fully-qualified" in line:
        # 1F600 ; fully-qualified # 😀 E1.0 grinning face
        emoji, since, name = line.split("#", 1)[1].strip().split(" ", 2)
        if "skin tone" not in name:
            groups[-1][1].append([emoji, name])
            newer[emoji] = float(since[1:])

groups = [(name, emoji) for name, emoji in groups if name != "Component" and emoji]
out = Path(__file__).resolve().parent.parent / "web/src/emoji-data.ts"
lines = [
    f"// Made by scripts/make-emoji.py from Unicode's emoji-test.txt, version {version}. Not written by hand.",
    "",
    "/** The emoji of one of Unicode's groups, each with its name, in Unicode's order. */",
    "export type EmojiGroup = { name: string; emoji: [emoji: string, name: string][] };",
    "",
    "export const EMOJI: EmojiGroup[] = [",
]
for name, emoji in groups:
    lines.append(f"  {{ name: {json.dumps(name)}, emoji: {json.dumps(emoji, ensure_ascii=False, separators=(',', ':'))} }},")
lines += ["];", ""]
since = {e: (int(v) if v == int(v) else v) for e, v in newer.items() if v >= 13}
lines += [
    "/** The version of Emoji that each of those of 13.0 and later came with. */",
    f"export const SINCE: Record<string, number> = {json.dumps(since, ensure_ascii=False, separators=(',', ':'))};",
    "",
]
out.write_text("\n".join(lines), encoding="utf-8")
# The same list for the Android app's picker: a line "# group" before each group, then a
# line "emoji<TAB>name" for each of its emoji.
# (ios/Smaltino/emoji.txt is a link to it: the iOS app's picker reads the same.)
asset = Path(__file__).resolve().parent.parent / "android/app/src/main/assets/emoji.txt"
asset.parent.mkdir(parents=True, exist_ok=True)
asset.write_text("".join(f"# {name}\n" + "".join(f"{e}\t{n}\n" for e, n in emoji) for name, emoji in groups), encoding="utf-8")
print(f"{sum(len(e) for _, e in groups)} emoji in {len(groups)} groups, Unicode {version}")
