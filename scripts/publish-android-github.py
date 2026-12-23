#!/usr/bin/env python3
"""Makes the GitHub release of the Android version that scripts/publish-android.sh published
last: the same APK, byte for byte, where installed copies look for a newer version first
(GitHubReleases in android/.../UpdateSources.kt). Run it after that script, on the same commit.

    scripts/publish-android-github.py [--dry-run] [--site-address-may-be-known]

One release for each version, tagged `android-` and its number, with three files:

    smaltino.apk          the APK, as publish-android.sh kept it in .lab/android
    smaltino.apk.sha256   its SHA-256, as `sha256sum -c` reads it
    version.json          what the site's says (scripts/changes.py), with this file's name

It is made as a draft, which nobody else sees. Only when GitHub holds all three files whole is
it made public, and "latest" in the same step, so no device ever finds half a release. A run
that was cut off is finished by running it again: the draft it left is completed. A version
that is out already stays as it is: the same files are said to be there, other files are
refused, and so is a version older than the newest one out.

Installed copies ask for the repository's *latest* release. So every release of something
else in that repository has to be made with `gh release create --latest=false`.

--dry-run   checks the APK and says exactly what would be sent, and sends nothing: GitHub is
            not asked anything either
--site-address-may-be-known
            also releases an APK that holds the address of the folder on the project's own site
            (.lab/android/updates-url). Whoever downloads an APK can read that address in it,
            and so it is refused without this. Build it without: SMALTINO_SITE_FALLBACK= (set
            and empty) for scripts/publish-android.sh.

Needs `gh`, signed in with the right to make releases, and the SDK's build tools.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
REPO = "Oele/smaltino"
RELEASES = f"https://github.com/{REPO}/releases"
API = f"repos/{REPO}/releases"
KEPT = Path(".lab/android")
APK = "smaltino.apk"


def stop(why: str):
    sys.exit(f"publish-android-github: {why}")


def run(*command: str | Path) -> str:
    """What [command] says. Where it fails: which one it was, and its own words for why."""
    done = subprocess.run([str(c) for c in command], capture_output=True, text=True)
    if done.returncode:
        words = done.stderr.strip().splitlines()
        stop(f"{Path(command[0]).name} {command[1]} failed: {words[-1] if words else done.returncode}")
    return done.stdout.strip()


def sha256(path: Path) -> str:
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


class Version:
    """The version of this commit, as publish-android.sh left it."""

    def __init__(self):
        self.commit = run("git", "rev-parse", "HEAD")
        self.name = run("git", "rev-parse", "--short", "HEAD")
        self.code = int(run("scripts/mobile-build-number.sh"))
        self.tag = f"android-{self.code}"
        self.apk = KEPT / f"smaltino-{self.name}-arm64.apk"
        said = KEPT / f"smaltino-{self.name}-version.json"
        if not self.apk.is_file() or not said.is_file():
            stop(f"{self.code} ({self.name}) is not in {KEPT}: publish it with scripts/publish-android.sh first")
        self.sum = sha256(self.apk)
        self.said = json.loads(said.read_text())
        if (self.said["code"], self.said["name"], self.said["sha256"]) != (self.code, self.name, self.sum):
            stop(f"{said} is of another version or file than {self.apk}")

    def files(self, folder: Path) -> dict[str, Path]:
        """The release's files, laid ready in [folder] under their names."""
        apk, sum_, version = (folder / name for name in (APK, f"{APK}.sha256", "version.json"))
        os.link(self.apk, apk)
        sum_.write_text(f"{self.sum}  {APK}\n")
        version.write_text(json.dumps({**self.said, "file": APK}, ensure_ascii=False, indent=1) + "\n")
        return {file.name: file for file in (apk, sum_, version)}

    def notes(self) -> str:
        """What the release's page says: what changed for Android in this version, and what its file is."""
        changes = [f"- {change['en']}" for change in self.said.get("changes", []) if change["build"] == self.code]
        lines = [
            f"Smaltino for Android, version {self.code} ({self.name}).",
            *(["", *changes] if changes else []),
            "",
            f"`{APK}` is for devices with Android 7 or later and a 64-bit ARM processor. Once installed, "
            "the app looks here for newer versions itself.",
            "",
            f"SHA-256: `{self.sum}`",
        ]
        return "\n".join(lines)


def faults(version: Version, address_may_be_known: bool) -> list[str]:
    """What is wrong with the APK as one to release: who signed it, what it is, what it holds."""
    found = []
    sdk = Path(os.environ.get("ANDROID_HOME") or Path.home() / "android-sdk")
    if "JAVA_HOME" not in os.environ and (sdk / "jdk/bin/java").exists():
        os.environ["PATH"] = f"{sdk / 'jdk/bin'}:{os.environ['PATH']}"
    tools = sorted(path.parent for path in sdk.glob("build-tools/*/apksigner"))
    if not tools:
        stop(f"no build tools in {sdk}")
    # The key Android knows the app by: links.smaltino.org names the same one.
    links = json.loads((ROOT / "deploy/sign-in-links/.well-known/assetlinks.json").read_text())
    ours = [cert.replace(":", "").lower() for cert in links[0]["target"]["sha256_cert_fingerprints"]]
    signers = re.findall(r"^Signer #\d+ certificate SHA-256 digest: (\w+)$", run(tools[-1] / "apksigner", "verify", "--print-certs", version.apk), re.M)
    if len(signers) != 1 or signers[0].lower() not in ours:
        found.append("the APK is not signed with smaltino's key")
    badging = run(tools[-1] / "aapt", "dump", "badging", version.apk)
    if not badging.startswith(f"package: name='net.oele.smaltino' versionCode='{version.code}' versionName='{version.code} ({version.name})'"):
        found.append(f"the APK is not {version.code} ({version.name})")
    if "application-debuggable" in badging or "android.permission.REQUEST_INSTALL_PACKAGES" not in badging:
        found.append("the APK is not the website release build")
    address = (KEPT / "updates-url").read_text().strip()
    private = address.rstrip("/").rsplit("/", 1)[1].encode()
    looks, holds = False, private in version.apk.read_bytes()
    with zipfile.ZipFile(version.apk) as archive:
        for entry in archive.infolist():
            data = archive.read(entry)
            looks = looks or (entry.filename.endswith(".dex") and RELEASES.encode() in data)
            holds = holds or private in data or private.decode().encode("utf-16-le") in data
    if not looks:
        found.append("the APK does not look for newer versions at GitHub: build it with -Psmaltino.releases, as publish-android.sh does")
    if holds and not address_may_be_known:
        found.append(
            "the APK holds the address of the folder on the project's own site, which is not to be known: "
            "build it with SMALTINO_SITE_FALLBACK= (set and empty), or say --site-address-may-be-known"
        )
    return found


def releases() -> list[dict]:
    """The repository's releases, the drafts too, which only its own people are shown."""
    return [json.loads(line) for line in run("gh", "api", API, "--paginate", "--jq", ".[] | @json").splitlines()]


def whole(asset: dict, file: Path) -> bool:
    """Whether GitHub holds [file] as [asset]: all of it, and the same bytes."""
    if asset["state"] != "uploaded" or asset["size"] != file.stat().st_size:
        return False
    if asset.get("digest"):
        return asset["digest"] == f"sha256:{sha256(file)}"
    with tempfile.TemporaryFile(dir=KEPT) as got:
        # GitHub did not say its sum: fetched back, and looked at.
        fetched = subprocess.run(["gh", "api", f"{API}/assets/{asset['id']}", "-H", "Accept: application/octet-stream"], stdout=got)
        got.seek(0)
        return fetched.returncode == 0 and hashlib.file_digest(got, "sha256").hexdigest() == sha256(file)


def lacking(release: dict, files: dict[str, Path]) -> list[str]:
    """The files that [release] has not, or not whole."""
    there = {asset["name"]: asset for asset in release["assets"]}
    if strangers := sorted(set(there) - set(files)):
        stop(f"{release['tag_name']} holds other files as well: {', '.join(strangers)}. Look at it on GitHub")
    return [name for name, file in files.items() if name not in there or not whole(there[name], file)]


def pause(seconds: int):
    """Gives GitHub a moment for what was just done to show (the tests' own needs none)."""
    time.sleep(0 if "SMALTINO_GITHUB" in os.environ else seconds)


def draft(version: Version) -> dict | None:
    """The draft of [version], if there is one."""
    drafts = [r for r in releases() if r["tag_name"] == version.tag and r["draft"]]
    if len(drafts) > 1:
        stop(f"{len(drafts)} drafts for {version.tag}: delete all but one on GitHub")
    return drafts[0] if drafts else None


def as_a_device_finds_it(version: Version, files: dict[str, Path]):
    """Asks for the latest version the way an installed copy does, without `gh`."""
    # (For the tests, a GitHub of their own.)
    web = os.environ.get("SMALTINO_GITHUB", "https://github.com") + f"/{REPO}/releases"

    def ask(path: str, method: str = "GET"):
        return urllib.request.urlopen(urllib.request.Request(f"{web}/{path}", method=method, headers={"User-Agent": "smaltino-publish"}), timeout=60)

    wrong = ""
    for wait in (0, 2, 5, 10, 20, 30):
        pause(wait)
        try:
            with ask("latest/download/version.json") as answer:
                same = answer.read() == files["version.json"].read_bytes()
            wrong = "" if same else "another version is the latest there"
            if same:
                with ask(f"download/{version.tag}/{APK}", "HEAD") as answer:
                    if int(answer.headers["Content-Length"]) == files[APK].stat().st_size:
                        return
                wrong = "the APK there has another size"
        except urllib.error.URLError as error:
            wrong = str(error)
    stop(f"{version.tag} is public, but a device does not find it: {wrong}")


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--dry-run", action="store_true")
    parser.add_argument("--site-address-may-be-known", action="store_true")
    said = parser.parse_args()
    os.chdir(ROOT)

    version = Version()
    wrong = faults(version, said.site_address_may_be_known)
    title = f"Smaltino for Android {version.code}"
    # (On the disk the APK is on, which then needs no copy of it.)
    folder = Path(tempfile.mkdtemp(prefix="github-", dir=KEPT))
    try:
        files = version.files(folder)
        notes = version.notes()
        create = ["release", "create", version.tag, "--repo", REPO, "--draft", "--target", version.commit, "--title", title, "--notes", notes]
        publish = ["release", "edit", version.tag, "--repo", REPO, "--draft=false", "--latest"]
        if said.dry_run:
            print(f"Would make this release at {RELEASES}/tag/{version.tag}, and nothing was sent:")
            print(f"  tag     {version.tag}, on commit {version.commit}")
            print(f"  title   {title}")
            print("  notes")
            print("".join(f"    | {line}\n" for line in notes.splitlines()), end="")
            for name, file in files.items():
                print(f"  file    {name}, {file.stat().st_size} bytes, sha256 {sha256(file)}")
            print("  version.json")
            print("".join(f"    | {line}\n" for line in files["version.json"].read_text().splitlines()), end="")
            print("with")
            print(f"  gh {' '.join(create[:-1])} (the notes) {' '.join(files)}")
            print(f"  gh {' '.join(publish)}")
        if wrong:
            stop("not released:\n" + "\n".join(f"  - {fault}" for fault in wrong))
        if said.dry_run:
            return

        # (The tag is made by GitHub, on a commit it has to have.)
        if run("gh", "api", f"repos/{REPO}/compare/{version.commit}...main", "--jq", ".status") not in ("identical", "ahead"):
            stop(f"{version.name} is not on GitHub's main: push it first")
        out = {int(m[1]): r for r in releases() if not r["draft"] and (m := re.fullmatch(r"android-(\d+)", r["tag_name"]))}
        if version.code in out:
            if lacking(out[version.code], files):
                stop(f"{version.tag} is out with other files: a version is never replaced, commit and publish a newer one")
            if max(out) > version.code:
                print(f"{version.code} ({version.name}) is out already, and so is a newer one, {max(out)}")
                return
        elif out and max(out) > version.code:
            stop(f"android-{max(out)} is out already, which is newer than {version.code}")
        else:
            begun = draft(version)
            if begun is None:
                run("gh", *create, *files.values())
            else:
                print(f"finishing the draft of {version.tag} that an earlier run left")
                run("gh", "release", "edit", version.tag, "--repo", REPO, "--target", version.commit, "--title", title, "--notes", notes)
                if missing := lacking(begun, files):
                    run("gh", "release", "upload", version.tag, "--repo", REPO, "--clobber", *(files[name] for name in missing))
            for wait in (0, 2, 5, 10):
                pause(wait)
                if begun := draft(version):
                    break
            if begun is None or begun["target_commitish"] != version.commit or lacking(begun, files):
                stop(f"the draft of {version.tag} is not whole on GitHub: it stays a draft, run this again")
            run("gh", *publish)
        as_a_device_finds_it(version, files)
        print(f"{version.code} ({version.name}) is the latest release: {RELEASES}/tag/{version.tag}")
    finally:
        shutil.rmtree(folder)


if __name__ == "__main__":
    main()
