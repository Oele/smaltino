#!/usr/bin/env python3
"""Publishing the Android app's website build (scripts/publish-android.sh, and
scripts/publish-android-github.py for its GitHub release), in a small Git repository made here,
with commands in the place of Gradle, the SDK, rsync, curl and `gh`, and a small web server in
the place of GitHub's site. Nothing real is built, signed, sent or asked: needs no network, no
key and no server. `scripts/test-publish-android.py`; scripts/check.sh runs it.
"""

import gzip
import hashlib
import json
import os
import shutil
import subprocess
import tempfile
import threading
import unittest
import zipfile
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parent
REPO = "Oele/smaltino"
FOLDER = "app-0123456789abcdef"  # the folder on the project's site, which nobody is to know
SITE = f"https://chat.cluephone.org/{FOLDER}"
KEY = "c5" * 32

# Every command that would reach outside, or take long. Each notes how it was called.
STANDIN = r'''#!/usr/bin/env python3
import hashlib, json, os, shutil, sys, zipfile
from pathlib import Path
home = Path(os.environ["HOME"])
fault = os.environ.get("FAULT", "")
name, args = Path(sys.argv[0]).name, sys.argv[1:]
with (home / "calls").open("a") as calls:
    print(json.dumps([name, *args]), file=calls)

if name == "gradlew":
    told = dict(a[2:].split("=", 1) for a in args if a.startswith("-P"))
    apk = Path("app/build/outputs/apk/website/release/app-website-release.apk")
    apk.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(apk, "w", zipfile.ZIP_DEFLATED) as made:
        made.writestr("classes5.dex", "\0".join([told.get("smaltino.releases", ""), told.get("smaltino.updates", "")]))
        made.writestr("said.json", json.dumps({"code": told["smaltino.versionCode"], "name": told["smaltino.versionName"]}))
    mapping = Path("app/build/outputs/mapping/websiteRelease/mapping.txt")
    mapping.parent.mkdir(parents=True, exist_ok=True)
    mapping.write_text("net.oele.smaltino.Kiln -> a.a:\n" if fault != "no mapping" else "")
elif name == "apksigner":
    print("Signer #1 certificate DN: CN=smalt, O=Oele")
    print("Signer #1 certificate SHA-256 digest: " + ("ab" if fault == "signer" else "c5") * 32)
elif name == "aapt":
    said = json.loads(zipfile.ZipFile(args[-1]).read("said.json"))
    code = "1" if fault == "version" else said["code"]
    print(f"package: name='net.oele.smaltino' versionCode='{code}' versionName='{code} ({said['name']})' platformBuildVersionName='17'")
    if fault != "play": print("uses-permission: name='android.permission.REQUEST_INSTALL_PACKAGES'")
    if fault == "debug": print("application-debuggable")
elif name == "rsync":
    *_, source, to = args
    folder = home / "site" / to.split(":", 1)[1]
    folder.mkdir(parents=True, exist_ok=True)
    if source.endswith("/"):
        for old in folder.iterdir(): old.unlink()
        for file in Path(source).iterdir(): shutil.copy(file, folder)
    else:
        shutil.copy(source, folder)
elif name == "curl":
    sys.stdout.buffer.write((home / "site" / args[-1].removeprefix("https://chat.cluephone.org/")).read_bytes())
elif name == "gh":
    # GitHub's side: the releases in a file, their assets beside it.
    state = home / "github.json"
    releases = json.loads(state.read_text())
    kept = home / "github"
    def end(status=0):
        state.write_text(json.dumps(releases))
        sys.exit(status)
    def value(flag): return args[args.index(flag) + 1]
    def hold(release, path, whole=True):
        data = Path(path).read_bytes()
        if fault == "bytes" and path.endswith(".apk"): data = data[:-1] + b"?"
        number = 1 + max([a["id"] for r in releases for a in r["assets"]], default=0)
        (kept / str(number)).write_bytes(data)
        release["assets"] = [a for a in release["assets"] if a["name"] != Path(path).name]
        release["assets"].append(dict(id=number, name=Path(path).name, size=len(data), state="uploaded" if whole else "starter",
            digest=None if fault == "no digest" else "sha256:" + hashlib.sha256(data).hexdigest()))
    if args[0] == "api":
        what = args[1].removeprefix("repos/Oele/smaltino/")
        if what.startswith("compare/"):
            print("behind" if fault == "not on main" else "ahead")
        elif what == "releases":
            for release in releases: print(json.dumps(release))
        else:
            sys.stdout.buffer.write((kept / what.removeprefix("releases/assets/")).read_bytes())
        sys.exit(0)
    kind, verb, tag, *_ = args
    assert kind == "release" and value("--repo") == "Oele/smaltino", args
    if verb == "create":
        assert "--draft" in args
        release = dict(tag_name=tag, draft=True, latest=False, target_commitish=value("--target"), assets=[])
        releases.append(release)
        files = [a for a in args[4:] if Path(a).is_absolute() or Path(a).is_file()]
        for number, file in enumerate(files):
            if fault == "cut off" and number == 1:
                hold(release, file, whole=False)
                print("HTTP 502: Bad Gateway", file=sys.stderr)
                end(1)
            hold(release, file)
    else:
        release, = [r for r in releases if r["tag_name"] == tag]
        if verb == "upload":
            assert "--clobber" in args and release["draft"], "a release that is out is not written to"
            for file in args[args.index("--clobber") + 1:]: hold(release, file)
        else:
            assert verb == "edit"
            if "--target" in args: release["target_commitish"] = value("--target")
            if "--draft=false" in args:
                if fault == "not made public":
                    print("HTTP 502: Bad Gateway", file=sys.stderr)
                    end(1)
                for other in releases: other["latest"] = False
                release.update(draft=False, latest="--latest" in args)
    end()
else:
    raise SystemExit(f"nothing stands in for {name}")
'''


class Site(BaseHTTPRequestHandler):
    """GitHub's site for whoever is not signed in: the latest release's files, by redirects."""

    home: Path
    asked: list

    def do_GET(self):
        self.asked.append(f"{self.command} {self.path}")
        releases = [r for r in json.loads((self.home / "github.json").read_text()) if not r["draft"]]
        if self.path.startswith("/kept/"):
            data = (self.home / "github" / self.path.removeprefix("/kept/")).read_bytes()
            self.send_response(200)
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            if self.command == "GET":
                self.wfile.write(data)
            return
        under = self.path.removeprefix(f"/{REPO}/releases/")
        latest = next((r for r in releases if r["latest"]), None)
        to = None
        if under.startswith("latest/download/") and latest:
            to = f"/{REPO}/releases/download/{latest['tag_name']}/{under.removeprefix('latest/download/')}"
        elif under.startswith("download/"):
            tag, name = under.removeprefix("download/").split("/")
            assets = [a for r in releases if r["tag_name"] == tag for a in r["assets"] if a["name"] == name]
            if assets:
                to = f"http://localhost:{self.server.server_address[1]}/kept/{assets[0]['id']}"
        self.send_response(302 if to else 404)
        if to:
            self.send_header("Location", to)
        self.send_header("Content-Length", "0")
        self.end_headers()

    do_HEAD = do_GET

    def log_message(self, *_):
        pass


class Publishing(unittest.TestCase):
    """A repository where scripts/publish-android.sh has published, once told to give the build
    the site's folder as its fallback (`with_folder`) and once as it does by itself (`without`)."""

    @classmethod
    def setUpClass(cls):
        cls.home = home = Path(tempfile.mkdtemp(prefix="publish-android-test-"))
        cls.addClassCleanup(shutil.rmtree, home)
        cls.checkout = checkout = home / "checkout"
        tools = home / "bin"
        sdk = home / "android-sdk/build-tools/36.0.0"
        for folder in (tools, sdk, checkout / "scripts", checkout / "android", checkout / "web/public",
                       checkout / "docs/changes", checkout / ".lab/android", home / ".config/smaltino",
                       checkout / "deploy/sign-in-links/.well-known"):
            folder.mkdir(parents=True)
        for script in ("publish-android.sh", "publish-android-github.py", "changes.py", "mobile-build-number.sh", "timing.sh"):
            shutil.copy(SCRIPTS / script, checkout / "scripts")
        (checkout / "scripts/build-android.sh").write_text("#!/bin/sh\n")
        (checkout / "scripts/build-android.sh").chmod(0o755)
        for tool in (tools / "gh", tools / "rsync", tools / "curl", sdk / "apksigner", sdk / "aapt", checkout / "android/gradlew"):
            tool.write_text(STANDIN)
            tool.chmod(0o755)
        (checkout / "web/public/map.json").write_text("{}")
        (checkout / ".gitignore").write_text(".lab\nandroid/app\n__pycache__\n")
        (checkout / "docs/changes/2026-01-01-kiln.toml").write_text('en = "The kiln."\nnl = "De oven."\nes = "El horno."\n')
        fingerprint = ":".join(KEY[i:i + 2].upper() for i in range(0, 64, 2))
        (checkout / "deploy/sign-in-links/.well-known/assetlinks.json").write_text(
            json.dumps([{"target": {"sha256_cert_fingerprints": [fingerprint]}}]))
        (checkout / ".lab/android/updates-url").write_text(SITE + "\n")
        for file in ("android-release.jks", "android-release.password", "publish-key"):
            (home / ".config/smaltino" / file).write_text("x")
        # The commit is build 1401.
        cls.git("init", "-q", "-b", "main")
        cls.git("add", "-A")
        cls.git("commit", "-q", "-m", "all")
        cls.commit = cls.git("rev-parse", "HEAD")
        cls.name = cls.git("rev-parse", "--short", "HEAD")
        cls.apk = checkout / f".lab/android/smaltino-{cls.name}-arm64.apk"
        cls.said = checkout / f".lab/android/smaltino-{cls.name}-version.json"

        (home / "github").mkdir()
        cls.asked = []
        handler = type("Here", (Site,), {"home": home, "asked": cls.asked})
        server = ThreadingHTTPServer(("127.0.0.1", 0), handler)
        cls.web = f"http://127.0.0.1:{server.server_address[1]}"
        threading.Thread(target=server.serve_forever, daemon=True).start()
        cls.addClassCleanup(server.server_close)
        cls.addClassCleanup(server.shutdown)

        cls.published = {}
        for kind, more in (("with_folder", {"SMALTINO_SITE_FALLBACK": SITE}), ("without", {})):
            (home / "calls").write_text("")
            run = cls.run_("scripts/publish-android.sh", **more)
            if run.returncode:
                raise AssertionError(run.stdout + run.stderr)
            cls.published[kind] = (cls.apk.read_bytes(), cls.said.read_text(), cls.calls(), run)

    @classmethod
    def git(cls, *arguments):
        command = ["git", "-c", "user.name=Test", "-c", "user.email=test@example.invalid", "-c", "commit.gpgsign=false", *arguments]
        return subprocess.run(command, cwd=cls.checkout, env=cls.environment(), check=True, capture_output=True, text=True).stdout.strip()

    @classmethod
    def environment(cls, **more):
        kept = {k: v for k, v in os.environ.items() if not k.startswith(("SMALTINO", "GH_", "GITHUB", "GIT_", "ANDROID", "JAVA"))}
        return {**kept, "PATH": f"{cls.home / 'bin'}:{os.environ['PATH']}", "HOME": str(cls.home), "TMPDIR": str(cls.home),
                "GIT_CONFIG_NOSYSTEM": "1", "PYTHONDONTWRITEBYTECODE": "1", "ANDROID_HOME": str(cls.home / "android-sdk"),
                "SMALTINO_PUBLISH_HOST": "stub", "SMALTINO_PUBLISH_KEY": str(cls.home / ".config/smaltino/publish-key"), **more}

    @classmethod
    def run_(cls, *command, **more):
        return subprocess.run(command, cwd=cls.checkout, env=cls.environment(SMALTINO_GITHUB=getattr(cls, "web", ""), **more),
                              capture_output=True, text=True)

    @classmethod
    def calls(cls, command=None):
        calls = [json.loads(line) for line in (cls.home / "calls").read_text().splitlines()]
        return [call[1:] for call in calls if call[0] == command] if command else calls

    def setUp(self):
        self.leave("without")
        for old in (self.home / "github").iterdir():
            old.unlink()
        self.there([])

    def leave(self, kind):
        """What publish-android.sh left in .lab/android."""
        self.apk.write_bytes(self.published[kind][0])
        self.said.write_text(self.published[kind][1])

    def there(self, releases):
        (self.home / "github.json").write_text(json.dumps(releases))

    def releases(self):
        return json.loads((self.home / "github.json").read_text())

    def release(self, *arguments, fault="", refused=None):
        """Runs the script; [refused]: what it is to say as it stops."""
        (self.home / "calls").write_text("")
        self.asked.clear()
        run = self.run_("scripts/publish-android-github.py", *arguments, FAULT=fault)
        said = run.stdout + run.stderr
        self.assertNotIn(FOLDER, said)
        self.assertNotIn(FOLDER, json.dumps(self.calls("gh")))
        self.assertEqual([p.name for p in (self.checkout / ".lab/android").glob("github-*")], [], "left lying about")
        if refused is None:
            self.assertEqual(run.returncode, 0, said)
        else:
            self.assertNotEqual(run.returncode, 0, said)
            self.assertIn(refused, said)
        return run.stdout

    def verbs(self):
        """What was asked of GitHub that changes something there."""
        return [call[1] for call in self.calls("gh") if call[0] == "release"]

    def held(self, name):
        asset, = [a for r in self.releases() if r["tag_name"] == "android-1401" for a in r["assets"] if a["name"] == name]
        return (self.home / "github" / str(asset["id"])).read_bytes()

    def test_the_build_looks_at_github_and_at_the_folder_unless_told_not_to(self):
        for kind, folder in (("with_folder", [f"-Psmaltino.updates={SITE}"]), ("without", [])):
            apk, said, calls, run = self.published[kind]
            gradle, = [call for call in calls if call[0] == "gradlew"]
            self.assertIn(f"-Psmaltino.releases=https://github.com/{REPO}/releases", gradle)
            self.assertEqual([a for a in gradle if a.startswith("-Psmaltino.updates")], folder)
            self.assertNotIn(FOLDER, run.stdout + run.stderr)
            self.assertEqual([call for call in calls if call[0] == "gh"], [], "the site's publishing leaves GitHub alone")
            version = json.loads(said)
            self.assertEqual((version["code"], version["name"], version["file"]), (1401, self.name, f"smaltino-{self.name}.apk"))
            self.assertEqual(version["sha256"], hashlib.sha256(apk).hexdigest())
        # The folder is filled either way, for the builds that know it.
        site = self.home / "site" / FOLDER
        self.assertEqual(sorted(p.name for p in site.iterdir()), ["map.json", f"smaltino-{self.name}.apk", "smaltino.apk", "version.json"])
        self.assertEqual((site / "version.json").read_text(), self.published["without"][1])

    def test_the_mapping_file_is_kept_beside_the_apk_and_goes_nowhere(self):
        mapping = self.checkout / f".lab/android/smaltino-{self.name}-mapping.txt.gz"
        self.assertEqual(gzip.decompress(mapping.read_bytes()), b"net.oele.smaltino.Kiln -> a.a:\n")
        # (What is on the site is listed above.) A build without one is not published.
        (self.home / "calls").write_text("")
        run = self.run_("scripts/publish-android.sh", FAULT="no mapping")
        self.assertNotEqual(run.returncode, 0)
        self.assertIn("no mapping file", run.stderr)
        self.assertEqual(self.calls("rsync"), [])

    def test_a_dry_run_says_what_would_be_sent_and_sends_nothing(self):
        said = self.release("--dry-run")
        self.assertEqual(self.calls("gh"), [], "GitHub was asked something")
        self.assertEqual(self.asked, [])
        self.assertEqual(self.releases(), [])
        digest = hashlib.sha256(self.apk.read_bytes()).hexdigest()
        for words in ("android-1401", self.commit, f"smaltino.apk, {self.apk.stat().st_size} bytes, sha256 {digest}", "smaltino.apk.sha256",
                      '"file": "smaltino.apk"', "- The kiln.", "gh release create android-1401", "gh release edit android-1401 --repo Oele/smaltino --draft=false --latest"):
            self.assertIn(words, said)

    def test_a_draft_first_and_public_once_it_is_whole(self):
        self.release()
        self.assertEqual(self.verbs(), ["create", "edit"])
        create, publish = [call for call in self.calls("gh") if call[0] == "release"]
        self.assertIn("--draft", create)
        self.assertEqual(create[create.index("--target") + 1], self.commit)
        self.assertEqual(publish, ["release", "edit", "android-1401", "--repo", REPO, "--draft=false", "--latest"])
        release, = self.releases()
        self.assertEqual((release["tag_name"], release["draft"], release["latest"]), ("android-1401", False, True))
        self.assertEqual(sorted(a["name"] for a in release["assets"]), ["smaltino.apk", "smaltino.apk.sha256", "version.json"])
        self.assertEqual(self.held("smaltino.apk"), self.apk.read_bytes())
        digest = hashlib.sha256(self.apk.read_bytes()).hexdigest()
        self.assertEqual(self.held("smaltino.apk.sha256").decode(), f"{digest}  smaltino.apk\n")
        # The same words as the site's, but for the name of the file.
        self.assertEqual(json.loads(self.held("version.json")), {**json.loads(self.said.read_text()), "file": "smaltino.apk"})
        # Asked for as a device asks, at the end.
        self.assertEqual(self.asked[0], f"GET /{REPO}/releases/latest/download/version.json")
        self.assertIn(f"HEAD /{REPO}/releases/download/android-1401/smaltino.apk", self.asked)

    def test_run_again_it_changes_nothing(self):
        self.release()
        before = self.releases()
        self.assertIn("is the latest release", self.release())
        self.assertEqual((self.verbs(), self.releases()), ([], before))
        # And with a newer one out since.
        newer = dict(before[0], tag_name="android-1402")
        self.there([dict(before[0], latest=False), newer])
        self.assertIn("a newer one, 1402", self.release())
        self.assertEqual(self.verbs(), [])

    def test_a_run_that_was_cut_off_is_finished_by_the_next(self):
        self.release(fault="cut off", refused="Bad Gateway")
        release, = self.releases()
        self.assertTrue(release["draft"])
        self.assertEqual([a["state"] for a in release["assets"]], ["uploaded", "starter"])
        self.release()
        self.assertEqual(self.verbs(), ["edit", "upload", "edit"])
        upload = [call for call in self.calls("gh") if call[1] == "upload"][0]
        self.assertEqual([Path(a).name for a in upload[upload.index("--clobber") + 1:]], ["smaltino.apk.sha256", "version.json"], "only what was lacking")
        release, = self.releases()
        self.assertEqual((release["draft"], len(release["assets"])), (False, 3))

        # Whole, but not made public yet.
        self.there([])
        self.release(fault="not made public", refused="Bad Gateway")
        self.assertTrue(self.releases()[0]["draft"])
        self.release()
        self.assertEqual(self.verbs(), ["edit", "edit"], "nothing uploaded again")
        self.assertFalse(self.releases()[0]["draft"])

    def test_a_file_that_github_holds_otherwise_is_not_made_public(self):
        self.release(fault="bytes", refused="not whole on GitHub")
        self.assertTrue(self.releases()[0]["draft"])
        # Where GitHub does not say a file's sum, the file is fetched back and looked at.
        self.there([])
        self.release(fault="no digest")
        self.assertFalse(self.releases()[0]["draft"])
        self.assertEqual(sum("/assets/" in call[1] for call in self.calls("gh")), 3)

    def test_what_is_out_is_never_replaced_nor_followed_by_an_older_one(self):
        self.release()
        release, = self.releases()
        other = dict(release, assets=[dict(a, digest="sha256:" + "00" * 32) for a in release["assets"]])
        self.there([other])
        self.release(refused="out with other files")
        self.assertEqual((self.verbs(), self.releases()), ([], [other]))
        self.there([dict(release, tag_name="android-1500")])
        self.release(refused="android-1500 is out already")
        self.assertEqual(self.verbs(), [])
        draft = dict(release, draft=True)
        self.there([draft, draft])
        self.release(refused="2 drafts")
        self.there([dict(draft, assets=[*release["assets"], dict(release["assets"][0], name="notes.txt")])])
        self.release(refused="notes.txt")
        self.assertTrue(self.releases()[0]["draft"])

    def test_an_apk_that_is_not_the_one_to_release_is_refused_before_github_is_asked(self):
        for fault, words in (("signer", "not signed with smaltino's key"), ("version", "not 1401"), ("play", "not the website release"), ("debug", "not the website release")):
            with self.subTest(fault):
                self.release(fault=fault, refused=words)
                self.assertEqual(self.calls("gh"), [])
        self.said.write_text(self.said.read_text().replace('"code": 1401', '"code": 1400'))
        self.release(refused="another version or file")
        self.said.unlink()
        self.release(refused="publish it with scripts/publish-android.sh first")
        self.leave("without")
        self.release(fault="not on main", refused="push it first")
        self.assertEqual(self.verbs(), [])

    def test_an_apk_that_does_not_look_at_github_is_refused(self):
        with zipfile.ZipFile(self.apk, "w") as apk:
            apk.writestr("classes5.dex", "nothing")
            apk.writestr("said.json", json.dumps({"code": "1401", "name": self.name}))
        self.said.write_text(json.dumps({**json.loads(self.said.read_text()), "sha256": hashlib.sha256(self.apk.read_bytes()).hexdigest()}))
        self.release(refused="does not look for newer versions at GitHub")

    def test_an_apk_that_names_the_sites_folder_is_refused_unless_it_may(self):
        self.leave("with_folder")
        self.release(refused="address of the folder")
        self.assertEqual(self.calls("gh"), [])
        self.release("--dry-run", refused="address of the folder")
        self.release("--site-address-may-be-known")
        self.assertFalse(self.releases()[0]["draft"])


if __name__ == "__main__":
    unittest.main()
