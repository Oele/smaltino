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
languages from the tables. App Store Connect asks for them in every language the app has.

Run by scripts/build-ios.sh, on the Mac; scripts/check-i18n.py checks that the tables have
the texts.
"""

import json
import plistlib
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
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
        lines = ["/* Written by scripts/ios-strings.py from web/src/i18n. */"]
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
    vocabulary(Path(sys.argv[1]) / "en.lproj", lambda text: text)
    return 0


if __name__ == "__main__":
    sys.exit(main())
