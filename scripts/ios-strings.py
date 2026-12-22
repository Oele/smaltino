#!/usr/bin/env python3
"""Writes the words iOS itself says for the app, from the translation tables.

A notification from Apple's push service is shown while the app is not running: the push
gateway names its words by their English (`"loc-key": "New message"`), and iOS looks them
up in the app's bundle, in LANGUAGE.lproj/Localizable.strings, in the device's language.
This writes those files below the folder given, one for each table of web/src/i18n, with
the texts the gateway names (and no other: the app's own words stay in the tables, which
it reads itself). English needs none: a key that is not found is shown as it is.

The same for what iOS says when the app first asks for something of the user's, the
microphone say: the project has the English (INFOPLIST_KEY_NS…UsageDescription), and
LANGUAGE.lproj/InfoPlist.strings the other languages, by the name of the setting.

And the example phrases Siri shows for the app's intents for messages (ios/SiriPhrases.json):
LANGUAGE.lproj/AppIntentVocabulary.plist, English (en.lproj) as written there and the other
languages from the tables. App Store Connect asks for them in every language the app has, and
Apple's QA1950 for the development language's in Base.lproj too: English there as well.

And the app's name, in each language's InfoPlist.strings (English's in en.lproj and
Base.lproj): the name itself (CFBundleDisplayName, CFBundleName), how Siri and VoiceOver say it
(CFBundleSpokenName), and the other names Siri may know it by, with how each sounds: the
variables ios/Smaltino-Info.plist gives in INAlternativeAppNames, as ios/SiriPhrases.json has
them per language ("AppName"). QA1950 again: at most three, and never the name itself.

And the phrases of the app's App Shortcuts (ios/Smaltino/Shortcuts.swift), by which Siri opens
the app: LANGUAGE.lproj/AppShortcuts.strings, for each table, keyed by the English phrase with
the app's name as `${applicationName}` (as Apple has it); and their titles, in the same
Localizable.strings as the notifications' words. English needs neither: it is in the code.

Run by scripts/build-ios.sh, on the Mac; scripts/check-i18n.py checks that the tables have
the texts, and (`name_faults`) that each language has the app's names.
"""

import json
import plistlib
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
NAME = "Smaltino"
LOC_KEY = re.compile(r'"loc-key":\s*("(?:[^"\\]|\\.)*")')
ASKED = re.compile(r'INFOPLIST_KEY_(NS\w+UsageDescription) = ("(?:[^"\\]|\\.)*");')


def named() -> list:
    """The texts the gateway has Apple's devices say, in English."""
    source = (ROOT / "crates" / "smaltino-push" / "src" / "lib.rs").read_text()
    return sorted({json.loads(text) for text in LOC_KEY.findall(source)})


def asked() -> dict:
    """What iOS asks the user for the app, in English, by the name of its setting."""
    project = (ROOT / "ios" / "Smaltino.xcodeproj" / "project.pbxproj").read_text()
    return {name: json.loads(text) for name, text in ASKED.findall(project)}


SHORTCUTS = ROOT / "ios" / "Smaltino" / "Shortcuts.swift"
# A literal on one line, in Swift; the name of an App Shortcut's app in one, and a parameter.
SWIFT_STRING = re.compile(r'"((?:[^"\\\n]|\\.)*)"')
APP_NAME = "\\(.applicationName)"
PARAMETER = re.compile(r"\\\(\\\.\$(\w+)\)")
# An App Intent's title (`LocalizedStringResource = "…"`) and an App Shortcut's (`shortTitle:`).
TITLED = re.compile(r'(?:LocalizedStringResource\s*=\s*|shortTitle:\s*)"((?:[^"\\\n]|\\.)*)"')


def shortcut_source() -> str:
    """ios/Smaltino/Shortcuts.swift without its comments (which name phrases as well)."""
    return re.sub(r"^\s*//.*$", "", SHORTCUTS.read_text(), flags=re.MULTILINE)


def shortcut_phrases() -> list:
    """The phrases of the app's App Shortcuts, in English, as AppShortcuts.strings keys them:
    the app's name as `${applicationName}`, a parameter as `${name}`."""
    found = []
    for text in SWIFT_STRING.findall(shortcut_source()):
        if APP_NAME in text:
            text = PARAMETER.sub(r"${\1}", text.replace(APP_NAME, "${applicationName}"))
            if text not in found:
                found.append(text)
    return found


def shortcut_titles() -> list:
    """The titles of the app's App Intents and App Shortcuts, in English: iOS looks them up in
    Localizable.strings."""
    return sorted(set(TITLED.findall(shortcut_source())))


def phrases() -> dict:
    """The example phrases for Siri, in English, by the intent they are for."""
    written = json.loads((ROOT / "ios" / "SiriPhrases.json").read_text())
    return {intent: examples for intent, examples in written.items() if intent.startswith("IN")}


def vocabulary(folder: Path, translated) -> None:
    """Writes FOLDER/AppIntentVocabulary.plist, with each phrase as `translated` gives it."""
    folder.mkdir(parents=True, exist_ok=True)
    intents = [
        {"IntentName": intent, "IntentExamples": [translated(example) for example in examples]}
        for intent, examples in phrases().items()
    ]
    with open(folder / "AppIntentVocabulary.plist", "wb") as out:
        plistlib.dump({"IntentPhrases": intents}, out)


def alternatives() -> list:
    """The variables ios/Smaltino-Info.plist gives for the app's other names: each name's and
    how it sounds."""
    with open(ROOT / "ios" / "Smaltino-Info.plist", "rb") as source:
        info = plistlib.load(source)
    return [(one.get("INAlternativeAppName", ""), one.get("INAlternativeAppNamePronunciationHint", ""))
            for one in info.get("INAlternativeAppNames", [])]


def names() -> dict:
    """How the app's name is said, and its other names, by language (ios/SiriPhrases.json)."""
    written = json.loads((ROOT / "ios" / "SiriPhrases.json").read_text()).get("AppName", {})
    return {language: said for language, said in written.items() if not language.startswith("_")}


def languages() -> list:
    """The languages the app has: English, and each table's."""
    return ["en"] + [table.stem for table in sorted((ROOT / "web" / "src" / "i18n").glob("*.json"))]


def name_faults() -> list:
    """What is wrong with the app's names: a language without them, more or fewer other names
    than Info.plist has variables for (at most three), or the name itself among them."""
    faults = []
    variables = alternatives()
    if len(variables) > 3:
        faults.append(f"ios/Smaltino-Info.plist: {len(variables)} INAlternativeAppNames; Siri takes at most three")
    for name, sounds in variables:
        if not re.fullmatch(r"[A-Z][A-Z0-9_]*", name) or not re.fullmatch(r"[A-Z][A-Z0-9_]*", sounds):
            faults.append(f"ios/Smaltino-Info.plist: INAlternativeAppNames wants variables, as {name!r}, {sounds!r}")
    said = names()
    for language in languages():
        one = said.get(language)
        if not one:
            faults.append(f"ios/SiriPhrases.json: AppName has no {language!r}")
            continue
        if not one.get("spoken", "").strip():
            faults.append(f"ios/SiriPhrases.json: AppName {language!r} says not how the name is said (spoken)")
        others = one.get("alternatives", [])
        if len(others) != len(variables):
            faults.append(f"ios/SiriPhrases.json: AppName {language!r} has {len(others)} other names; "
                          f"ios/Smaltino-Info.plist has variables for {len(variables)}")
        seen = set()
        for other in others:
            name, sounds = other.get("name", "").strip(), other.get("sounds", "").strip()
            if not name or not sounds:
                faults.append(f"ios/SiriPhrases.json: AppName {language!r}: an other name without its name or its sound")
            elif name.casefold() == NAME.casefold():
                faults.append(f"ios/SiriPhrases.json: AppName {language!r}: {name!r} is the name itself, no other name")
            elif name.casefold() in seen:
                faults.append(f"ios/SiriPhrases.json: AppName {language!r}: {name!r} twice")
            seen.add(name.casefold())
    faults += [f"ios/SiriPhrases.json: AppName {language!r} is not a language the app has"
               for language in said if language not in languages()]
    return faults


def name_lines(language: str) -> list:
    """The app's names in `language`, as lines of its InfoPlist.strings."""
    one = names()[language]
    lines = [f"{quoted(key)} = {quoted(NAME)};" for key in ("CFBundleDisplayName", "CFBundleName")]
    lines.append(f"{quoted('CFBundleSpokenName')} = {quoted(one['spoken'])};")
    for (name, sounds), other in zip(alternatives(), one["alternatives"]):
        lines += [f"{quoted(name)} = {quoted(other['name'])};", f"{quoted(sounds)} = {quoted(other['sounds'])};"]
    return lines


def quoted(text: str) -> str:
    return '"' + text.replace("\\", "\\\\").replace('"', '\\"').replace("\n", "\\n") + '"'


def main() -> int:
    if len(sys.argv) != 2:
        print(f"usage: {sys.argv[0]} FOLDER", file=sys.stderr)
        return 2
    texts = named()
    if not texts:
        print("ios-strings: the gateway names no text: its loc-key is not where it was", file=sys.stderr)
        return 1
    shortcuts = shortcut_phrases()
    if not shortcuts or not shortcut_titles():
        print(f"ios-strings: no App Shortcut's phrases or titles in {SHORTCUTS.relative_to(ROOT)}", file=sys.stderr)
        return 1
    texts = texts + [title for title in shortcut_titles() if title not in texts]
    faults = name_faults()
    for fault in faults:
        print(f"ios-strings: {fault}", file=sys.stderr)
    if faults:
        return 1
    for table in sorted((ROOT / "web" / "src" / "i18n").glob("*.json")):
        words = json.loads(table.read_text())
        lines = ["/* Written by scripts/ios-strings.py from web/src/i18n. */"]
        for text in texts:
            if text not in words:
                print(f"ios-strings: {table.name} has no translation of {text!r}", file=sys.stderr)
                return 1
            lines.append(f"{quoted(text)} = {quoted(words[text])};")
        folder = Path(sys.argv[1]) / f"{table.stem}.lproj"
        folder.mkdir(parents=True, exist_ok=True)
        (folder / "Localizable.strings").write_text("\n".join(lines) + "\n")
        lines = ["/* Written by scripts/ios-strings.py from web/src/i18n and ios/SiriPhrases.json. */"]
        lines += name_lines(table.stem)
        for name, text in sorted(asked().items()):
            if text not in words:
                print(f"ios-strings: {table.name} has no translation of {text!r}", file=sys.stderr)
                return 1
            lines.append(f"{quoted(name)} = {quoted(words[text])};")
        (folder / "InfoPlist.strings").write_text("\n".join(lines) + "\n")
        missing = [one for many in phrases().values() for one in many if one not in words]
        if missing:
            print(f"ios-strings: {table.name} has no translation of {missing[0]!r}", file=sys.stderr)
            return 1
        vocabulary(folder, lambda text: words[text])
        lines = ["/* Written by scripts/ios-strings.py from web/src/i18n. */"]
        for phrase in shortcuts:
            said = words.get(phrase, "")
            if "${applicationName}" not in said:
                print(f"ios-strings: {table.name} has no translation of {phrase!r} with ${{applicationName}} in it",
                      file=sys.stderr)
                return 1
            lines.append(f"{quoted(phrase)} = {quoted(said)};")
        (folder / "AppShortcuts.strings").write_text("\n".join(lines) + "\n")
    # English: the phrases as written, and the names (what iOS asks for stays in the project).
    for english in ("en", "Base"):
        folder = Path(sys.argv[1]) / f"{english}.lproj"
        vocabulary(folder, lambda text: text)
        lines = ["/* Written by scripts/ios-strings.py from ios/SiriPhrases.json. */"] + name_lines("en")
        (folder / "InfoPlist.strings").write_text("\n".join(lines) + "\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
