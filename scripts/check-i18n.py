#!/usr/bin/env python3
"""Checks the translation tables against the texts the clients use.

Every text given to t("…") or tx("…") in the web client, the Android app or the iOS app must have a translation in each
table of web/src/i18n, with the same {names} in it (as must what a command does, which the
core says, and what a notification says on Apple's devices, which the push gateway names); a table must hold nothing that is no
longer used. No text names one kind of device ("this phone"): the apps are on all kinds.
With --list, prints the texts that are used, as JSON, one object to fill in.
"""

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TABLES = ROOT / "web" / "src" / "i18n"
USED = re.compile(r'\bt[x]?\(\s*("(?:[^"\\]|\\.)*")')
NAMES = re.compile(r"\{(\w+)\}")


def swift() -> list[Path]:
    """The Swift of the iOS app, of its extension for notifications, and of what both share."""
    folders = ("Smaltino", "Shared", "SmaltinoNotifications")
    return [source for folder in folders for source in sorted((ROOT / "ios" / folder).rglob("*.swift"))]


def kotlin() -> list[Path]:
    """The Kotlin of the Android app: what both builds share, and what each has alone (website, play)."""
    folders = ("main", "website", "play")
    return [source for folder in folders for source in sorted((ROOT / "android" / "app" / "src" / folder).rglob("*.kt"))]


def used() -> dict[str, str]:
    """Each text that is used, with one place where it is."""
    found: dict[str, str] = {}
    for source in sorted((ROOT / "web" / "src").glob("*.ts*")):
        for number, line in enumerate(source.read_text().splitlines(), 1):
            for match in USED.finditer(line):
                found.setdefault(json.loads(match.group(1)), f"{source.relative_to(ROOT)}:{number}")
    for source in kotlin():
        for number, line in enumerate(source.read_text().splitlines(), 1):
            for match in USED.finditer(line):
                # Kotlin writes a dollar sign in a text as \\$, which JSON does not know.
                found.setdefault(json.loads(match.group(1).replace("\\$", "$")), f"{source.relative_to(ROOT)}:{number}")
    for source in swift():
        for number, line in enumerate(source.read_text().splitlines(), 1):
            for match in USED.finditer(line):
                found.setdefault(json.loads(match.group(1)), f"{source.relative_to(ROOT)}:{number}")
    # What each command does, which the core says in English and the clients translate.
    commands = ROOT / "crates" / "smaltino-core" / "src" / "commands.rs"
    table = re.search(r"const COMMANDS[^=]*=\s*\[(.*?)\n\];", commands.read_text(), re.S)
    if table is None:
        sys.exit("check-i18n: the table of commands is not where it was")
    strings = [json.loads(one) for one in re.findall(r'"(?:[^"\\]|\\.)*"', table.group(1))]
    for does in strings[1::2]:
        found.setdefault(does, "crates/smaltino-core/src/commands.rs")
    # What a notification says on Apple's devices: the push gateway names it by its English
    # (`loc-key`), and iOS looks it up in what scripts/ios-strings.py makes of the tables.
    gateway = ROOT / "crates" / "smaltino-push" / "src" / "lib.rs"
    named = re.findall(r'"loc-key":\s*("(?:[^"\\]|\\.)*")', gateway.read_text())
    if not named:
        sys.exit("check-i18n: the push gateway's loc-key is not where it was")
    for text in named:
        found.setdefault(json.loads(text), "crates/smaltino-push/src/lib.rs")
    # What iOS says when the app first asks for something of the user's (the microphone):
    # written in the project, and translated the same way.
    project = ROOT / "ios" / "Smaltino.xcodeproj" / "project.pbxproj"
    for text in re.findall(r'INFOPLIST_KEY_NS\w+UsageDescription = ("(?:[^"\\]|\\.)*");', project.read_text()):
        found.setdefault(json.loads(text), "ios/Smaltino.xcodeproj/project.pbxproj")
    # The example phrases Siri shows for the app (scripts/ios-strings.py writes them into
    # AppIntentVocabulary.plist), in each language the app has.
    for intent, examples in json.loads((ROOT / "ios" / "SiriPhrases.json").read_text()).items():
        if intent.startswith("IN"):
            for example in examples:
                found.setdefault(example, "ios/SiriPhrases.json")
    return found


# A text that is shown is not what a thing is known by: in another language it reads
# otherwise. `name == "GIFs"`, where "GIFs" is also given to t(), holds in English only.
COMPARED = re.compile(r'(?:===?|!==?)\s*("(?:[^"\\]|\\.)*")|("(?:[^"\\]|\\.)*")\s*(?:===?|!==?)')
# Words that are both shown and, elsewhere, the name of something that is not shown
# (a key on the keyboard, a kind of thing in the core). Compared in that other sense.
NOT_SHOWN_HERE = {"Tab", "Enter", "Home", "End", "Delete", "File", "Video", "Sound", "Picture"}


def compared(texts: dict[str, str]) -> list[str]:
    """Places where something is compared with the English wording of a text."""
    found = []
    sources = (
        sorted((ROOT / "web" / "src").glob("*.ts*"))
        + kotlin()
        + swift()
    )
    for source in sources:
        for number, line in enumerate(source.read_text().splitlines(), 1):
            if line.lstrip().startswith(("//", "*", "/*")):
                continue
            for match in COMPARED.finditer(line):
                try:
                    text = json.loads((match.group(1) or match.group(2)).replace("\\$", "$"))
                except ValueError:
                    continue
                # One word in small letters is a key or a kind, as the core names them.
                if text in texts and text not in NOT_SHOWN_HERE and not re.fullmatch(r"[a-z_.-]+", text):
                    found.append(f"{source.relative_to(ROOT)}:{number}: compares with the wording {text!r}; compare with t({text!r}), or with what it stands for")
    return found


# Use “device” in copy shared across device types.
ONE_KIND_OF_DEVICE = re.compile(
    r"\b(?:(?:smart|i)?phones?|ipads?|tablets?|telefoons?|tel[eé]fonos?|m[oó]vil(?:es)?|tabletas?)\b",
    re.IGNORECASE,
)
# The texts that mean that kind of device and no other (a phone number, say), as they are
# written in English: none so far. Think twice before adding one.
MEANS_THAT_KIND: set[str] = set()


def one_kind_of_device(said: str) -> str | None:
    """The word in `said` that names one kind of device, if there is one."""
    found = ONE_KIND_OF_DEVICE.search(said)
    return found.group(0) if found else None


def main() -> int:
    texts = used()
    if "--list" in sys.argv:
        json.dump({text: "" for text in texts}, sys.stdout, ensure_ascii=False, indent=2)
        return 0
    faults = compared(texts)
    kinds = "the apps are on phones, tablets and computers alike: say \"device\""
    for text, where in texts.items():
        if text not in MEANS_THAT_KIND and (word := one_kind_of_device(text)):
            faults.append(f"{where}: {text!r} names one kind of device ({word!r}); {kinds}")
    for table in sorted(TABLES.glob("*.json")):
        words = json.loads(table.read_text())
        for text, where in texts.items():
            said = words.get(text)
            if not said:
                faults.append(f"{table.name}: no translation of {text!r} ({where})")
            elif sorted(set(NAMES.findall(said))) != sorted(set(NAMES.findall(text))):
                faults.append(f"{table.name}: other names in braces than {text!r}: {said!r}")
            elif text not in MEANS_THAT_KIND and (word := one_kind_of_device(said)):
                faults.append(f"{table.name}: what it makes of {text!r} names one kind of device ({word!r}); {kinds}")
        faults += [f"{table.name}: translates a text nothing uses: {text!r}" for text in words if text not in texts]
    for fault in faults[:400]:
        print(fault, file=sys.stderr)
    if len(faults) > 400:
        print(f"… and {len(faults) - 400} more", file=sys.stderr)
    print(f"i18n: {len(texts)} texts, {len(faults)} faults")
    return 1 if faults else 0


if __name__ == "__main__":
    sys.exit(main())
