#!/usr/bin/env python3
"""Checks the translation tables against the texts the clients use.

Every text given to t("…") or tx("…") in the web client, the Android app or the iOS app must have a translation in each
table of web/src/i18n, with the same {names} in it (as must what a command does, which the
core says, what the core says itself with t("…") in its Rust, and what a notification says on Apple's devices, which the push gateway names); a table must hold nothing that is no
longer used. No text names one kind of device ("this phone"): the apps are on all kinds.
No text writes the app's name in small letters ("smaltino is locked"): where it is shown it is
"Smaltino", in the tables and in what the apps show outside them (their names on the device,
the sign-in page, the tab, a theme, a device's name), and small only where it is technical.
The entries of what changed (docs/changes, scripts/changes.py), which the apps show as they
are, are held to the same rules, and to their own: each in all three languages, and short.
The iOS app's names for Siri (ios/SiriPhrases.json, "AppName") are there in each language, as
scripts/ios-strings.py wants them, and so are its App Shortcuts' phrases (ios/Smaltino/Shortcuts.swift).
With --list, prints the texts that are used, as JSON, one object to fill in.
"""

import json
import re
import sys
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TABLES = ROOT / "web" / "src" / "i18n"
USED = re.compile(r'\bt[x]?\(\s*("(?:[^"\\]|\\.)*")')
NAMES = re.compile(r"\{(\w+)\}")
# What the core says to the user, in its Rust: `t("…")` or `t_with("…", …)`, the text maybe on the next line.
CORE_SAYS = re.compile(r'\bt(?:_with)?\(\s*("(?:[^"\\]|\\.)*")')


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
    # What the core says itself (why something could not be done, and the like): in English,
    # by `t("…")` or `t_with("…", …)` (crates/smaltino-core/src/words.rs), translated by these
    # tables, which each app hands the core as it starts; the core's bindings say a few such
    # things too. A call can take more than one line.
    for crate in ("smaltino-core", "smaltino-ffi", "smaltino-web"):
        for source in sorted((ROOT / "crates" / crate / "src").rglob("*.rs")):
            text = source.read_text()
            # (Not the tests of words.rs itself, which make up words of their own.)
            if source.name == "words.rs":
                text = text.split("#[cfg(test)]")[0]
            for match in CORE_SAYS.finditer(text):
                number = text.count("\n", 0, match.start()) + 1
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
    # The phrases of the iOS app's App Shortcuts and their titles (scripts/ios-strings.py
    # writes them into AppShortcuts.strings and Localizable.strings): `${applicationName}` in
    # a phrase is the app's name, which each translation keeps.
    strings = ios_strings()
    for text in strings.shortcut_phrases() + strings.shortcut_titles():
        found.setdefault(text, str(strings.SHORTCUTS.relative_to(ROOT)))
    return found


def ios_strings():
    """scripts/ios-strings.py, which writes the words iOS itself says for the app."""
    import importlib.util

    spec = importlib.util.spec_from_file_location("ios_strings", ROOT / "scripts" / "ios-strings.py")
    strings = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(strings)
    return strings


# A text that is shown is not what a thing is known by: in another language it reads
# otherwise. `name == "GIFs"`, where "GIFs" is also given to t(), holds in English only.
COMPARED = re.compile(r'(?:===?|!==?)\s*("(?:[^"\\]|\\.)*")|("(?:[^"\\]|\\.)*")\s*(?:===?|!==?)')
# Words that are both shown and, elsewhere, the name of something that is not shown
# (a key on the keyboard, a kind of thing in the core, or what its preview of a call says,
# which `oneLine` puts into words). Compared in that other sense.
NOT_SHOWN_HERE = {"Tab", "Enter", "Home", "End", "Delete", "File", "Video", "Sound", "Picture", "Call"}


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
    # Dutch joins words: "telefoongesprek" names the kind of device as much as "telefoon" does.
    r"\b(?:(?:smart|i)?phones?|ipads?|tablets?|telefoon\w*|tel[eé]fonos?|m[oó]vil(?:es)?|tabletas?)\b",
    re.IGNORECASE,
)
# The texts that mean that kind of device and no other (a phone number, say), as they are
# written in English: none so far. Think twice before adding one.
MEANS_THAT_KIND: set[str] = set()


def one_kind_of_device(said: str) -> str | None:
    """The word in `said` that names one kind of device, if there is one."""
    found = ONE_KIND_OF_DEVICE.search(said)
    return found.group(0) if found else None


# The app's name as a word in small letters. Where it is a part of something technical it is
# not a word of its own: an address (smaltino.org, links.smaltino.org/…, smaltino://…), an ID
# (net.oele.smaltino), a path or a repository (github.com/Oele/smaltino), a key
# (smaltino.theme), a user agent (smaltino/1791) or a crate (smaltino-core).
NAME_IN_SMALL = re.compile(r"(?<![\w./@:$-])smaltino(?![\w-]|[./:]\S)")
# A literal: in double quotes, or a template in backquotes (TypeScript's).
LITERAL = re.compile(r'"(?:[^"\\\n]|\\.)*"|`[^`\n]*`')
# What only a log says, never the user: Android's log, Apple's, a browser's console.
LOGGED = re.compile(r"\b(?:Log\.[a-z]|NSLog\(|console\.[a-z])")
# Where the name alone, as a literal of its own, is shown rather than an ID.
SHOWN_ALONE = (
    re.compile(r'\bText\(\s*("(?:[^"\\]|\\.)*")'),  # Compose's and SwiftUI's Text("…")
    re.compile(r'document\.title\s*=\s*(.+)'),  # the browser's tab
    re.compile(r'android:label="([^"]*)"'),  # the name under the icon on Android
    re.compile(r'INFOPLIST_KEY_CFBundleDisplayName = ("?[^";]*"?);'),  # and on iOS, in "Share", in "Open in …?"
    re.compile(r'^\s*"name": ("(?:[^"\\]|\\.)*"),'),  # a theme's name, on the web
    re.compile(r'\bOfferedTheme\("[^"]*", ("[^"]*")'),  # on Android
    re.compile(r'\bOffered\(id: "[^"]*", name: ("[^"]*")'),  # on iOS
)
# Words between the tags of a page: React's (a word broken where <wbr /> is joined again), and
# the web client's pages.
BETWEEN_TAGS = re.compile(r">([^<>{}]+)[<{]")


def name_in_small_letters(texts: dict[str, str]) -> list[str]:
    """Places outside the tables where an app shows its name in small letters (the texts
    in them are looked at with the tables)."""
    found = []

    def look(where: str, said: str) -> None:
        if NAME_IN_SMALL.search(said):
            found.append(f"{where}: shows the app's name in small letters ({said.strip()[:80]!r}): write \"Smaltino\"")

    sources = (
        sorted((ROOT / "web" / "src").rglob("*.ts*"))
        + sorted((ROOT / "web" / "public").glob("*.js"))
        + kotlin()
        + swift()
        + sorted(p for folder in ("SmaltinoShare", "SmaltinoBroadcast", "CallMedia") for p in (ROOT / "ios" / folder).rglob("*.swift"))
        + sorted((ROOT / "android" / "app" / "src").glob("*/AndroidManifest.xml"))
        + [ROOT / "ios" / "Smaltino.xcodeproj" / "project.pbxproj"]
    )
    for source in sources:
        tsx = source.suffix == ".tsx"
        for number, line in enumerate(source.read_text().splitlines(), 1):
            if line.lstrip().startswith(("//", "*", "/*", "<!--")):
                continue
            where = f"{source.relative_to(ROOT)}:{number}"
            # A text with words around the name (a device's name, say); one that is the name
            # alone is an ID (a theme's, a log's tag, the app's settings), unless it is shown.
            if not LOGGED.search(line):
                for literal in LITERAL.finditer(line):
                    try:
                        said = json.loads(literal.group(0).replace("\\$", "$"))
                    except ValueError:
                        said = literal.group(0)
                    if said != "smaltino" and said not in texts:
                        look(where, literal.group(0))
            for shown in SHOWN_ALONE:
                for match in shown.finditer(line):
                    look(where, match.group(1))
            if tsx:
                for words in BETWEEN_TAGS.finditer(line.replace("<wbr />", "")):
                    if not re.search(r"[\"'`=;]", words.group(1)):
                        look(where, words.group(1))
    for page in [ROOT / "web" / "index.html", *sorted((ROOT / "web" / "public").glob("*.html"))]:
        text = re.sub(r"<(script|style)\b.*?</\1>|<!--.*?-->", "", page.read_text(), flags=re.S)
        for words in BETWEEN_TAGS.finditer(text):
            look(str(page.relative_to(ROOT)), words.group(1))
    return found


def changes_faults() -> list[str]:
    """What is wrong with the entries of what changed (docs/changes): their words go to the
    user as they are written, in each language, so the rules of the tables hold for them."""
    sys.path.insert(0, str(ROOT / "scripts"))
    import changes

    return changes.faults(one_kind_of_device, NAME_IN_SMALL)


def app_name_faults() -> list[str]:
    """What is wrong with how Siri is to know the iOS app by name, in each language: what
    scripts/ios-strings.py would refuse to write (its `name_faults`), and the rules of the
    tables (no kind of device, the name not in small letters)."""
    strings = ios_strings()
    faults = strings.name_faults()
    for language, said in strings.names().items():
        texts = [said.get("spoken", "")] + [other.get("name", "") for other in said.get("alternatives", [])]
        for text in texts:
            if word := one_kind_of_device(text):
                faults.append(f"ios/SiriPhrases.json: AppName {language!r}: {text!r} names one kind of device ({word!r})")
            if NAME_IN_SMALL.search(text):
                faults.append(f"ios/SiriPhrases.json: AppName {language!r}: {text!r} writes the app's name in small letters")
    return faults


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
        if NAME_IN_SMALL.search(text):
            faults.append(f"{where}: {text!r} writes the app's name in small letters: write \"Smaltino\"")
    faults += name_in_small_letters(texts)
    faults += changes_faults()
    faults += app_name_faults()
    for table in sorted(TABLES.glob("*.json")):
        pairs = json.loads(table.read_text(), object_pairs_hook=list)
        words = dict(pairs)
        # (Two branches that each add a text leave it there twice, without a conflict.)
        faults += [f"{table.name}: translates a text more than once: {text!r}" for text, times in Counter(text for text, _ in pairs).items() if times > 1]
        for text, where in texts.items():
            said = words.get(text)
            if not said:
                faults.append(f"{table.name}: no translation of {text!r} ({where})")
            elif sorted(set(NAMES.findall(said))) != sorted(set(NAMES.findall(text))):
                faults.append(f"{table.name}: other names in braces than {text!r}: {said!r}")
            elif text not in MEANS_THAT_KIND and (word := one_kind_of_device(said)):
                faults.append(f"{table.name}: what it makes of {text!r} names one kind of device ({word!r}); {kinds}")
            elif NAME_IN_SMALL.search(said):
                faults.append(f"{table.name}: what it makes of {text!r} writes the app's name in small letters: write \"Smaltino\"")
        faults += [f"{table.name}: translates a text nothing uses: {text!r}" for text in words if text not in texts]
    for fault in faults[:400]:
        print(fault, file=sys.stderr)
    if len(faults) > 400:
        print(f"… and {len(faults) - 400} more", file=sys.stderr)
    print(f"i18n: {len(texts)} texts, {len(faults)} faults")
    return 1 if faults else 0


if __name__ == "__main__":
    sys.exit(main())
