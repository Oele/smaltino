#!/usr/bin/env python3
"""The entries of what changed (docs/changes) as the release scripts read them: the build each
first came in, worked out from a small Git history made here for the test (merges, a rename,
an entry written after its change shipped, one not committed); the version.json that
scripts/publish-android.sh writes from them; the rules scripts/check-i18n.py holds them to;
and TestFlight's What to Test and a Play release's notes (scripts/testflight-what-to-test.py and
scripts/play-upload.py, their words only: nothing is sent). Needs no network and no server. `scripts/test-changes.py`; scripts/check.sh runs it.
"""

import importlib.util
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import types
import unittest
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parent


def load(name: str, file: str):
    spec = importlib.util.spec_from_file_location(name, SCRIPTS / file)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


sys.path.insert(0, str(SCRIPTS))
import changes  # noqa: E402

i18n = load("check_i18n", "check-i18n.py")
testflight = load("testflight_what_to_test", "testflight-what-to-test.py")
play = load("play_upload", "play-upload.py")


def entry(en: str, platforms=None, build=None) -> str:
    lines = []
    if platforms is not None:
        lines.append(f"platforms = {json.dumps(platforms)}")
    if build is not None:
        lines.append(f"build = {build}")
    lines += [f'en = "{en}"', f'nl = "NL {en}"', f'es = "ES {en}"']
    return "\n".join(lines) + "\n"


class Repository:
    """A Git repository of its own, with this checkout's changes.py in it, where each commit
    is made on a day of its own."""

    def __init__(self, folder: Path):
        self.root = folder
        self.day = 0
        (folder / "scripts").mkdir()
        shutil.copy(SCRIPTS / "changes.py", folder / "scripts" / "changes.py")
        (folder / "docs" / "changes").mkdir(parents=True)
        self.git("init", "-q", "-b", "main")

    def git(self, *arguments: str) -> str:
        environment = {
            **os.environ,
            "GIT_AUTHOR_DATE": f"2026-01-{self.day:02d}T12:00:00+00:00",
            "GIT_COMMITTER_DATE": f"2026-01-{self.day:02d}T12:00:00+00:00",
            "GIT_CONFIG_GLOBAL": os.devnull,
            "GIT_CONFIG_NOSYSTEM": "1",
        }
        command = ["git", "-c", "user.name=Test", "-c", "user.email=test@example.invalid", "-c", "commit.gpgsign=false", *arguments]
        return subprocess.run(command, cwd=self.root, env=environment, check=True, capture_output=True, text=True).stdout

    def commit(self, message: str, **files: str) -> str:
        self.day += 1
        for name, text in files.items():
            path = self.root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(text)
            self.git("add", name)
        self.git("commit", "-q", "--allow-empty", "-m", message)
        return self.git("rev-parse", "HEAD").strip()

    def run(self, *arguments: str) -> subprocess.CompletedProcess:
        return subprocess.run([sys.executable, "scripts/changes.py", *arguments], cwd=self.root, capture_output=True, text=True)

    def version(self, code: int, *published: str) -> dict:
        run = self.run("version-json", "--code", str(code), "--name", "abc", "--file", "smaltino-abc.apk", "--sha256", "00ff", "--published", *published)
        if run.returncode:
            raise AssertionError(run.stderr)
        return json.loads(run.stdout)


E = "docs/changes/"


class History(unittest.TestCase):
    def setUp(self):
        self.folder = Path(tempfile.mkdtemp(prefix="changes-test-"))
        self.repo = repo = Repository(self.folder)
        # Build 1401 holds the scripts; 1402 brings A (Android and iOS), 1403 B (iOS only).
        self.first = repo.commit("scripts", **{"README": "x"})
        self.a = repo.commit("a", **{E + "2026-01-02-a.toml": entry("Alpha.", ["android", "ios"])})
        self.b = repo.commit("b", **{E + "2026-01-03-b.toml": entry("Bravo.", ["ios"])})
        # C on a branch of two commits (1404, 1405 there), main goes on beside it (1404), and
        # the merge that brings C is 1407: C first came in that build, not in its own commit's.
        repo.git("checkout", "-q", "-b", "side")
        self.c = repo.commit("c", **{E + "2026-01-04-c.toml": entry("Charlie.")})
        repo.commit("more on the side", **{"side": "x"})
        repo.git("checkout", "-q", "main")
        self.beside = repo.commit("main goes on", **{"main": "x"})
        repo.day += 1
        repo.git("merge", "-q", "--no-ff", "-m", "merge side", "side")
        # A renamed (1408) keeps its build; D, written after its change shipped in 1403,
        # says so (1409); E for Android (1410).
        repo.day += 1
        repo.git("mv", E + "2026-01-02-a.toml", E + "2026-01-02-alpha.toml")
        repo.git("commit", "-q", "-m", "rename a")
        repo.commit("d", **{E + "2026-01-09-d.toml": entry("Delta.", build=1403)})
        self.head = repo.commit("e", **{E + "2026-01-10-e.toml": entry("Echo.", ["android"])})

    def tearDown(self):
        shutil.rmtree(self.folder)

    def builds(self, said: dict) -> list:
        return [(c["build"], c["en"]) for c in said["changes"]]

    def test_each_entry_comes_with_the_build_of_main_that_first_held_it(self):
        said = self.repo.version(1410)
        self.assertEqual(
            self.builds(said),
            [(1410, "Echo."), (1407, "Charlie."), (1403, "Delta."), (1402, "Alpha.")],
            "Android's entries, newest first; B is for iOS alone",
        )
        self.assertEqual([c["date"] for c in said["changes"]], ["2026-01-10", "2026-01-07", "2026-01-03", "2026-01-02"])
        alpha = said["changes"][-1]
        self.assertEqual((alpha["en"], alpha["nl"], alpha["es"]), ("Alpha.", "NL Alpha.", "ES Alpha."))

    def test_version_json_keeps_its_four_fields_first(self):
        said = self.repo.version(1410)
        self.assertEqual(list(said)[:4], ["code", "name", "file", "sha256"])
        self.assertEqual((said["code"], said["name"], said["file"], said["sha256"]), (1410, "abc", "smaltino-abc.apk", "00ff"))

    def test_under_the_first_published_build_that_held_it(self):
        # Published before: 1403 and 1404 (a revision this history does not have is passed over).
        said = self.repo.version(1410, self.b[:8], self.beside[:8], "deadbeef")
        self.assertEqual(
            self.builds(said),
            [(1410, "Echo."), (1410, "Charlie."), (1403, "Delta."), (1403, "Alpha.")],
            "C and E are new in the build being published; A came out in 1403",
        )
        self.assertEqual([c["date"] for c in said["changes"]], ["2026-01-10", "2026-01-10", "2026-01-03", "2026-01-03"])

    def test_a_build_that_is_not_this_checkouts_is_refused(self):
        run = self.repo.run("version-json", "--code", "1409", "--name", "x", "--file", "x.apk", "--sha256", "0")
        self.assertNotEqual(run.returncode, 0)
        self.assertIn("1410", run.stderr)

    def test_an_entry_not_committed_is_left_out(self):
        (self.folder / E / "2026-01-11-f.toml").write_text(entry("Foxtrot."))
        run = self.repo.run("version-json", "--code", "1410", "--name", "x", "--file", "x.apk", "--sha256", "0")
        self.assertEqual(run.returncode, 0, run.stderr)
        self.assertNotIn("Foxtrot.", run.stdout)
        self.assertIn("2026-01-11-f.toml is not committed", run.stderr)

    def test_a_build_that_brings_nothing_for_android_says_small_fixes(self):
        # Published before: 1403, 1404 and 1410 (all of A, C, D, E already out); 1411 brings only a web entry.
        self.repo.commit("web only", **{f"{E}2026-01-11-w.toml": entry("Web only.", ["web"])})
        said = self.repo.version(1411)
        first = said["changes"][0]
        self.assertEqual((first["build"], first["en"], first["nl"]), (1411, "Small fixes and improvements.", "Kleine reparaties en verbeteringen."))
        self.assertNotIn("Web only.", [c["en"] for c in said["changes"]])
        self.assertEqual([c["build"] for c in said["changes"]].count(1411), 1)

    def test_no_more_than_so_many_of_the_newest(self):
        many = {f"{E}2026-01-11-n{n:03d}.toml": entry(f"Number {n}.", ["android"]) for n in range(changes.FOR_ANDROID + 5)}
        self.repo.commit("many", **many)
        said = self.repo.version(1411)
        self.assertEqual(len(said["changes"]), changes.FOR_ANDROID)
        self.assertTrue(all(c["build"] == 1411 for c in said["changes"]))

    def test_list_shows_the_builds(self):
        run = self.repo.run("list", "--platform", "ios")
        self.assertEqual(run.returncode, 0, run.stderr)
        self.assertEqual(
            [line.split()[0] + " " + line.split()[-1] for line in run.stdout.splitlines()],
            ["1407 Charlie.", "1403 Delta.", "1403 Bravo.", "1402 Alpha."],
        )


class Rules(unittest.TestCase):
    def setUp(self):
        self.folder = Path(tempfile.mkdtemp(prefix="changes-rules-"))
        (self.folder / "docs" / "changes").mkdir(parents=True)

    def tearDown(self):
        shutil.rmtree(self.folder)

    def faults(self, name: str, text: str) -> list:
        (self.folder / E / name).write_text(text)
        return changes.faults(i18n.one_kind_of_device, i18n.NAME_IN_SMALL, self.folder)

    def assertFault(self, pattern: str, name: str, text: str):
        found = self.faults(name, text)
        self.assertTrue(any(re.search(pattern, f) for f in found), f"no fault like {pattern!r} in {found}")
        (self.folder / E / name).unlink()

    def test_a_good_entry_has_no_fault(self):
        self.assertEqual(self.faults("2026-01-01-good.toml", entry("Good.", ["android"])), [])

    def test_every_rule(self):
        good = "2026-01-01-x.toml"
        self.assertFault(r"no 'es' text", good, 'en = "A."\nnl = "B."\n')
        self.assertFault(r"one kind of device \('phone'\)", good, entry("On your phone."))
        self.assertFault(r"\[nl\]: names one kind of device \('telefoon'\)", good, 'en = "A."\nnl = "Op je telefoon."\nes = "C."\n')
        self.assertFault(r"\[es\]: names one kind of device \('teléfono'\)", good, 'en = "A."\nnl = "B."\nes = "En tu teléfono."\n')
        self.assertFault(r"small letters", good, entry("Start smaltino again."))
        self.assertFault(r"at most 160", good, entry("Long " * 40 + "."))
        self.assertFault(r"full stop", good, entry("No stop"))
        self.assertFault(r"capital", good, entry("small start."))
        self.assertFault(r"unknown key 'fr'", good, entry("A.") + 'fr = "Un."\n')
        self.assertFault(r"platforms", good, entry("A.", ["watch"]))
        self.assertFault(r"build is a build number", good, entry("A.", build=12))
        self.assertFault(r"YYYY-MM-DD", "Pictures.toml", entry("A."))
        self.assertFault(r"not TOML", good, 'en = "A.\n')
        self.assertFault(r"only entries", "notes.txt", "x")

    def test_the_repositorys_own_entries_keep_the_rules(self):
        self.assertEqual(changes.faults(i18n.one_kind_of_device, i18n.NAME_IN_SMALL), [])


class WhatToTest(unittest.TestCase):
    entries = [
        {"build": b, "en": f"E{b}.", "nl": f"N{b}.", "es": f"S{b}."}
        for b in (1970, 1966, 1960, 1955, 1950, 1940, 1930)
    ]

    def test_what_changed_since_the_build_before(self):
        said = testflight.compose(self.entries, 1966, 1955)
        self.assertEqual(said, {"en-US": "• E1966.\n• E1960.", "nl-NL": "• N1966.\n• N1960.", "es-ES": "• S1966.\n• S1960."})

    def test_nothing_new_is_small_fixes(self):
        said = testflight.compose(self.entries, 1958, 1956)
        self.assertEqual(said["en-US"], "Small fixes and improvements.")
        self.assertEqual(said["nl-NL"], "Kleine reparaties en verbeteringen.")
        self.assertEqual(said["es-ES"], "Pequeñas correcciones y mejoras.")

    def test_no_build_before_is_the_last_few(self):
        said = testflight.compose(self.entries, 1966, None)
        self.assertEqual(said["en-US"].splitlines(), ["• E1966.", "• E1960.", "• E1955.", "• E1950.", "• E1940."])

    def test_no_more_than_testflight_takes(self):
        long = [{"build": 2000 - n, "en": "x" * 150 + ".", "nl": "y.", "es": "z."} for n in range(60)]
        said = testflight.compose(long, 2000, 1000)
        self.assertLessEqual(len(said["en-US"]), testflight.LONGEST)
        self.assertEqual(len(said["nl-NL"].splitlines()), 60)


class PlayNotes(unittest.TestCase):
    small = {"en": "Small.", "nl": "Klein.", "es": "Poco."}

    @staticmethod
    def placed(first: int, words: str | None = None, platforms=("android", "ios", "web")):
        return types.SimpleNamespace(first=first, platforms=platforms, words={k: words or f"{k} {first}." for k in ("en", "nl", "es")})

    def told(self, placed, code, previous):
        return {n["language"]: n["text"] for n in play.notes(placed, code, previous, self.small)}

    def test_what_is_new_for_android_since_the_version_there(self):
        placed = [self.placed(2003), self.placed(2002), self.placed(2001, platforms=("ios",)), self.placed(2000), self.placed(1999)]
        self.assertEqual(self.told(placed, 2002, 1999), {"en-US": "• en 2002.\n• en 2000.", "nl-NL": "• nl 2002.\n• nl 2000.", "es-ES": "• es 2002.\n• es 2000."})

    def test_nothing_new(self):
        self.assertEqual(self.told([self.placed(1999)], 2002, 1999), {"en-US": "Small.", "nl-NL": "Klein.", "es-ES": "Poco."})

    def test_no_more_than_play_takes_and_how_many_more(self):
        said = self.told([self.placed(2100 - n, "x" * 150 + ".") for n in range(40)], 2100, 1000)
        for text in said.values():
            self.assertLessEqual(len(text), play.LONGEST)
        self.assertEqual(said["en-US"].splitlines()[-1], "And 37 more.")
        self.assertEqual(said["nl-NL"].splitlines()[-1], "En nog 37 andere.")
        self.assertEqual(len(said["en-US"].splitlines()), 4)


if __name__ == "__main__":
    unittest.main(verbosity=2)
