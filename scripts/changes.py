#!/usr/bin/env python3
"""What changed for the people who use Smaltino, as they notice it: one file per change in
docs/changes, written and committed with the change itself (docs/changes/README.md says how).
The Android app's "What's new" shows them (from version.json), and so does TestFlight's
"What to Test" (scripts/testflight-what-to-test.py).

    scripts/changes.py list [--platform android|ios|web]
        every entry that is committed, newest first, with the build it first shipped in
    scripts/changes.py version-json --code N --name REV --file NAME --sha256 SUM [--published REV ...]
        the version.json that scripts/publish-android.sh puts beside the APK: its four fields
        as before, and `changes`, the newest entries for Android (at most 120), newest first,
        each with the build it first came in, that build's date and its words in each language

An entry's build is not known when it is written: it is the build of main that first held it.
Builds are numbered as scripts/mobile-build-number.sh numbers them, 1400 + the number of
commits; the build that first held an entry is that of the first commit on HEAD's
first-parent line (main's own history) that holds the commit which added the file: that
commit itself, or the merge that brought it in. An entry written after its change had
shipped says `build = N` itself. With --published (the revisions that were published
before), an entry is put under the first of them that held it, else under the build being
published, so that every heading in the app is a version that was offered.

scripts/check-i18n.py checks every entry ([faults]).
"""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
import tomllib
from dataclasses import dataclass, field
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
FOLDER = Path("docs") / "changes"
LANGUAGES = ("en", "nl", "es")
PLATFORMS = ("android", "ios", "web")
# What scripts/mobile-build-number.sh adds to the number of commits.
FIRST = 1400
# How many entries version.json carries: enough for a device that is weeks behind, or one
# version where that one brings much. (The app reads no more than 512 KiB; these are some 60.)
FOR_ANDROID = 120
# How long one entry's words may be in any language: a line or two on a device.
LONGEST = 160
NAME = re.compile(r"\d{4}-\d{2}-\d{2}-[a-z0-9]+(?:-[a-z0-9]+)*\.toml")


@dataclass
class Entry:
    path: str  # relative to the repository, as git names it
    words: dict[str, str]
    platforms: tuple[str, ...]
    build: int | None = None  # as the file says it, for an entry written after its change shipped
    # Worked out from git (History.place):
    first: int | None = None  # the build that first held it
    shown: int | None = None  # the build it is shown under
    date: str = ""  # that build's date, YYYY-MM-DD
    faults: list[str] = field(default_factory=list)


def read(path: Path, root: Path = ROOT) -> Entry:
    """One entry as its file has it, with what is wrong with its form in `faults`."""
    where = str(path.relative_to(root))
    entry = Entry(where, {}, PLATFORMS)
    if not NAME.fullmatch(path.name):
        entry.faults.append(f"{where}: name it YYYY-MM-DD-what-changed.toml (small letters, digits and dashes)")
    try:
        said = tomllib.loads(path.read_text())
    except (tomllib.TOMLDecodeError, UnicodeDecodeError) as error:
        entry.faults.append(f"{where}: not TOML: {error}")
        return entry
    for key in said:
        if key not in (*LANGUAGES, "platforms", "build"):
            entry.faults.append(f"{where}: unknown key {key!r} (en, nl, es, platforms, build)")
    for language in LANGUAGES:
        words = said.get(language)
        if not isinstance(words, str) or not words.strip():
            entry.faults.append(f"{where}: no {language!r} text")
        else:
            entry.words[language] = words.strip()
    platforms = said.get("platforms", list(PLATFORMS))
    if (
        not isinstance(platforms, list)
        or not platforms
        or any(p not in PLATFORMS for p in platforms)
        or len(set(platforms)) != len(platforms)
    ):
        entry.faults.append(f"{where}: platforms is a list of android, ios and web, each once")
    else:
        entry.platforms = tuple(platforms)
    build = said.get("build")
    if build is not None:
        if isinstance(build, bool) or not isinstance(build, int) or build <= FIRST:
            entry.faults.append(f"{where}: build is a build number, more than {FIRST}")
        else:
            entry.build = build
    return entry


def entries(root: Path = ROOT) -> list[Entry]:
    """Every entry in the working tree, by name."""
    folder = root / FOLDER
    return [read(path, root) for path in sorted(folder.glob("*.toml"))] if folder.is_dir() else []


def text_faults(entry: Entry, device_word, small_name: re.Pattern) -> list[str]:
    """What is wrong with an entry's words: the rules of every text the apps show
    (scripts/check-i18n.py hands them in), and those of an entry's."""
    found = []
    for language, words in entry.words.items():
        where = f"{entry.path} [{language}]"
        if word := device_word(words):
            found.append(f"{where}: names one kind of device ({word!r}): say \"device\"")
        if small_name.search(words):
            found.append(f"{where}: writes the app's name in small letters: write \"Smaltino\"")
        if len(words) > LONGEST:
            found.append(f"{where}: {len(words)} characters; at most {LONGEST}: say it shorter")
        if "\n" in words:
            found.append(f"{where}: one line")
        if "{" in words or "}" in words:
            found.append(f"{where}: no braces: nothing is filled in")
        if not words[0].isupper():
            found.append(f"{where}: begins with a capital")
        if not words.endswith((".", "!", "?")):
            found.append(f"{where}: ends with a full stop")
    return found


def faults(device_word, small_name: re.Pattern, root: Path = ROOT) -> list[str]:
    """What is wrong with the entries in docs/changes, and with what else lies there."""
    folder = root / FOLDER
    if not folder.is_dir():
        return []
    found = []
    for path in sorted(folder.iterdir()):
        if path.suffix != ".toml" and path.name != "README.md":
            found.append(f"{path.relative_to(root)}: only entries (*.toml) and README.md belong in {FOLDER}")
    newest = None
    try:
        if git("rev-parse", "--is-shallow-repository", root=root).strip() == "false":
            newest = FIRST + int(git("rev-list", "--count", "HEAD", root=root))
    except (OSError, subprocess.CalledProcessError):
        pass
    for entry in entries(root):
        found += entry.faults
        found += text_faults(entry, device_word, small_name)
        if entry.build is not None and newest is not None and entry.build > newest:
            found.append(f"{entry.path}: build {entry.build} is newer than this one ({newest}): leave build out, git knows it")
    return found


def git(*arguments: str, root: Path = ROOT, given: str | None = None) -> str:
    return subprocess.run(["git", *arguments], cwd=root, input=given, check=True, capture_output=True, text=True).stdout


class History:
    """Main's builds, from HEAD's first-parent line: each commit there is a build, numbered as
    scripts/mobile-build-number.sh numbers it."""

    def __init__(self, root: Path = ROOT):
        self.root = root
        if git("rev-parse", "--is-shallow-repository", root=root).strip() != "false":
            sys.exit("changes: a full Git checkout is required")
        self.line = git("rev-list", "--first-parent", "--reverse", "HEAD", root=root).split()
        self.at = {commit: n for n, commit in enumerate(self.line)}
        merges = set(git("rev-list", "--first-parent", "--merges", "HEAD", root=root).split())
        # How many commits each holds: one more than the one before it, and a merge as many
        # more as it brings in.
        self.counts = []
        for n, commit in enumerate(self.line):
            if n == 0:
                self.counts.append(int(git("rev-list", "--count", commit, root=root)))
            elif commit in merges:
                self.counts.append(self.counts[-1] + int(git("rev-list", "--count", f"{self.line[n - 1]}..{commit}", root=root)))
            else:
                self.counts.append(self.counts[-1] + 1)
        if self.line and self.counts[-1] != int(git("rev-list", "--count", "HEAD", root=root)):
            sys.exit("changes: the builds of main do not add up")
        self.dates = dict(
            line.split()
            for line in git("log", "--first-parent", "--format=%H %cs", "HEAD", root=root).splitlines()
        )

    def build(self, n: int) -> int:
        return FIRST + self.counts[n]

    def holding(self, commit: str) -> int:
        """Where on the line [commit] first is: itself, or the first commit that holds it."""
        if commit in self.at:
            return self.at[commit]
        low, high = 0, len(self.line) - 1
        while low < high:
            middle = (low + high) // 2
            holds = subprocess.run(
                ["git", "merge-base", "--is-ancestor", commit, self.line[middle]], cwd=self.root
            ).returncode == 0
            if holds:
                high = middle
            else:
                low = middle + 1
        return low

    def at_build(self, build: int) -> int | None:
        """The first commit on the line whose build is [build] or later."""
        for n in range(len(self.line)):
            if self.build(n) >= build:
                return n
        return None

    def added(self) -> dict[str, str]:
        """The commit that added each entry in HEAD, followed through renames."""
        origin: dict[str, str] = {}
        commit = ""
        log = git("log", "--reverse", "--format=>%H", "--name-status", "-M", "--diff-filter=AR", "HEAD", "--", f"{FOLDER}/", root=self.root)
        for line in log.splitlines():
            if line.startswith(">"):
                commit = line[1:]
            elif line:
                status, *paths = line.split("\t")
                if status == "A":
                    origin[paths[0]] = commit
                elif status.startswith("R"):
                    origin[paths[1]] = origin.pop(paths[0], commit)
        return origin

    def published(self, revisions: list[str]) -> list[tuple[int, str]]:
        """The builds of [revisions] (those not known here left out), with their dates."""
        if not revisions:
            return []
        answer = git("cat-file", "--batch-check", root=self.root, given="".join(f"{r}^{{commit}}\n" for r in revisions))
        builds = set()
        for line in answer.splitlines():
            parts = line.split()
            if len(parts) == 3 and parts[1] == "commit":
                commit = parts[0]
                if commit in self.at:
                    n = self.at[commit]
                    builds.add((self.build(n), self.dates[commit]))
                else:
                    count = int(git("rev-list", "--count", commit, root=self.root))
                    date = git("show", "-s", "--format=%cs", commit, root=self.root).strip()
                    builds.add((FIRST + count, date))
        return sorted(builds)

    def place(self, all_entries: list[Entry], published: list[tuple[int, str]] | None = None, newest: tuple[int, str] | None = None) -> list[Entry]:
        """The entries in HEAD, each with its build and date; newest first. With [published],
        under the first published build that held it, else under [newest] (the build being
        published)."""
        origin = self.added()
        placed = []
        for entry in all_entries:
            if entry.faults:
                continue
            if entry.path not in origin:
                print(f"changes: {entry.path} is not committed: left out", file=sys.stderr)
                continue
            if entry.build is not None:
                n = self.at_build(entry.build)
                if n is None:
                    print(f"changes: {entry.path} says build {entry.build}, which is not here yet: left out", file=sys.stderr)
                    continue
                entry.first = entry.build
            else:
                n = self.holding(origin[entry.path])
                entry.first = self.build(n)
            entry.shown, entry.date = entry.first, self.dates[self.line[n]]
            if published is not None:
                later = [(build, date) for build, date in published if build >= entry.first]
                if later:
                    entry.shown, entry.date = later[0]
                elif newest is not None:
                    entry.shown, entry.date = newest
            placed.append(entry)
        placed.sort(key=lambda e: (e.shown, e.first, e.path), reverse=True)
        return placed


# What a version says that brings no entry of its own for Android (tests, tooling, a change on
# another platform, a colour): as TestFlight's What to Test says then. Without it the app shows
# no "What's new" at all for an update, which reads as if the notes had gone.
SMALL_FIXES = {
    "en": "Small fixes and improvements.",
    "nl": "Kleine reparaties en verbeteringen.",
    "es": "Pequeñas correcciones y mejoras.",
}


def for_android(placed: list[Entry], code: int, today: str | None = None) -> list[dict]:
    """version.json's `changes`: the newest entries for Android up to build [code], headed by
    the small-fixes line where build [code] itself brings none."""
    chosen = [e for e in placed if "android" in e.platforms and e.shown <= code][:FOR_ANDROID]
    said = [{"build": e.shown, "date": e.date, **{language: e.words[language] for language in LANGUAGES}} for e in chosen]
    if not any(c["build"] == code for c in said):
        day = today or __import__("datetime").date.today().isoformat()
        said = [{"build": code, "date": day, **SMALL_FIXES}] + said[: FOR_ANDROID - 1]
    return said


def version_json(code: int, name: str, file: str, sha256: str, changes: list[dict]) -> str:
    """version.json as installed apps read it (Updater.kt): the four fields first, as before."""
    said = {"code": code, "name": name, "file": file, "sha256": sha256, "changes": changes}
    return json.dumps(said, ensure_ascii=False, indent=1) + "\n"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    commands = parser.add_subparsers(dest="command", required=True)
    listing = commands.add_parser("list")
    listing.add_argument("--platform", choices=PLATFORMS)
    version = commands.add_parser("version-json")
    version.add_argument("--code", type=int, required=True)
    version.add_argument("--name", required=True)
    version.add_argument("--file", required=True)
    version.add_argument("--sha256", required=True)
    version.add_argument("--published", nargs="*", default=[], help="revisions published before")
    arguments = parser.parse_args()

    history = History()
    if arguments.command == "list":
        for entry in history.place(entries()):
            if arguments.platform is None or arguments.platform in entry.platforms:
                print(f"{entry.first} {entry.date} {','.join(entry.platforms):17} {entry.words['en']}")
        return 0
    head = FIRST + history.counts[-1]
    if arguments.code != head:
        sys.exit(f"changes: --code {arguments.code} is not this checkout's build ({head})")
    newest = (arguments.code, history.dates[history.line[-1]])
    # (None known, as in a checkout that never published: each under its own build.)
    published = [b for b in history.published(arguments.published or []) if b[0] < arguments.code] or None
    placed = history.place(entries(), published, newest)
    sys.stdout.write(version_json(arguments.code, arguments.name, arguments.file, arguments.sha256, for_android(placed, arguments.code)))
    return 0


if __name__ == "__main__":
    sys.exit(main())
