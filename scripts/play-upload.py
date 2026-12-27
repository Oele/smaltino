#!/usr/bin/env python3
"""Checks a bundle of Google Play's build and hands it to Google Play (scripts/publish-play.sh).

    scripts/play-upload.py BUNDLE.aab --version-code N [--track internal] [--status draft]
                           [--credentials FILE] [--dry-run]

First the bundle is read, on this machine: it must be the app (net.oele.smaltino) of version
N, and its manifest must ask for none of what Play forbids or limits, which only the website
build asks for (REQUEST_INSTALL_PACKAGES, FOREGROUND_SERVICE_SPECIAL_USE, the device's photos
and videos), and must not be debuggable. With --dry-run that is all, and nothing leaves the
machine: what would be sent, and where, is said.

Otherwise it goes to the Google Play Developer API (androidpublisher v3), as a service
account (FILE, by default ~/.config/smaltino/play-service-account.json): an edit is opened,
the bundle uploaded into it, the track given a release of that one version with the status
asked for, and the edit committed. Anything that fails on the way takes the edit back, and
nothing changes on Play. The release says what is new since the version that was on the track
(docs/changes, through scripts/changes.py), as far as Play's 500 characters go.

  --track    internal (the default), alpha, beta, production, or a track of one's own
  --status   draft (the default: Play Console holds it until someone rolls it out) or
             completed (out to the track's testers or users at once; on the internal track
             also for an app that Play has not reviewed yet)

The service account's key never leaves this process except to `openssl`, which signs the
request for a token with it through a pipe; nothing of the file is written or said. Plain
REST and the standard library, so that nothing needs installing: the API's calls are few.
"""

import argparse
import base64
import importlib.util
import json
import os
import pathlib
import subprocess
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
import zipfile

PACKAGE = "net.oele.smaltino"
CREDENTIALS = pathlib.Path.home() / ".config" / "smaltino" / "play-service-account.json"
API = "https://androidpublisher.googleapis.com/androidpublisher/v3/applications"
UPLOAD = "https://androidpublisher.googleapis.com/upload/androidpublisher/v3/applications"
SCOPE = "https://www.googleapis.com/auth/androidpublisher"
# Each language of a release's notes in Play, and that of the entries it gets.
LOCALES = {"en-US": "en", "nl-NL": "nl", "es-ES": "es"}
# What Play takes for the notes of a release in one language.
LONGEST = 500
MORE = {
    "en": "And {n} more.",
    "nl": "En nog {n} andere.",
    "es": "Y {n} más.",
}
# What only the website build may ask for: Play forbids an app to install others (it updates
# its apps itself), limits services of the "special use" kind, and lets an app read the
# device's photos and videos only where Android's photo picker cannot do.
FORBIDDEN = [
    "android.permission.REQUEST_INSTALL_PACKAGES",
    "android.permission.FOREGROUND_SERVICE_SPECIAL_USE",
    "android.permission.READ_MEDIA_IMAGES",
    "android.permission.READ_MEDIA_VIDEO",
    "android.permission.READ_MEDIA_VISUAL_USER_SELECTED",
    "android.permission.READ_EXTERNAL_STORAGE",
    "android.permission.WRITE_EXTERNAL_STORAGE",
]


class Refused(Exception):
    """Something that stops the upload, said in one line."""


# ── The bundle ─────────────────────────────────────────────────────────────────────────

def fields(data: bytes):
    """The fields of one protocol buffer message: (number, wire type, value)."""
    at = 0

    def varint() -> int:
        nonlocal at
        value = shift = 0
        while True:
            byte = data[at]
            at += 1
            value |= (byte & 0x7F) << shift
            shift += 7
            if byte < 0x80:
                return value

    while at < len(data):
        key = varint()
        number, kind = key >> 3, key & 7
        if kind == 0:
            yield number, kind, varint()
        elif kind == 1:
            yield number, kind, data[at:at + 8]
            at += 8
        elif kind == 2:
            size = varint()
            yield number, kind, data[at:at + size]
            at += size
        elif kind == 5:
            yield number, kind, data[at:at + 4]
            at += 4
        else:
            raise Refused(f"the bundle's manifest cannot be read (wire type {kind})")


def element(node: bytes):
    """An XmlNode of aapt2's Resources.proto as (name, {attribute: value}, [children]), or None for text."""
    for number, _, value in fields(node):
        if number == 1:  # XmlNode.element
            name, attributes, children = "", {}, []
            for field, _, part in fields(value):
                if field == 3:  # XmlElement.name
                    name = part.decode()
                elif field == 4:  # XmlElement.attribute
                    said = {f: v for f, _, v in fields(part) if f in (2, 3)}
                    attributes[said.get(2, b"").decode()] = said.get(3, b"").decode()
                elif field == 5:  # XmlElement.child
                    child = element(part)
                    if child:
                        children.append(child)
            return name, attributes, children
    return None


def check(bundle: pathlib.Path, code: int) -> dict:
    """What the bundle is, once it has passed; Refused where it does not."""
    try:
        with zipfile.ZipFile(bundle) as zipped:
            names = set(zipped.namelist())
            for needed in ("BundleConfig.pb", "base/manifest/AndroidManifest.xml"):
                if needed not in names:
                    raise Refused(f"{bundle} is not an app bundle: it has no {needed}")
            manifest = element(zipped.read("base/manifest/AndroidManifest.xml"))
    except zipfile.BadZipFile:
        raise Refused(f"{bundle} is not an app bundle")
    if not manifest or manifest[0] != "manifest":
        raise Refused("the bundle's manifest cannot be read")
    _, said, children = manifest
    if said.get("package") != PACKAGE:
        raise Refused(f"the bundle is {said.get('package')!r}, not {PACKAGE}")
    if said.get("versionCode") != str(code):
        raise Refused(f"the bundle is version {said.get('versionCode')!r}, not {code}")
    asked = sorted(a.get("name", "") for n, a, _ in children if n.startswith("uses-permission"))
    wrong = [p for p in FORBIDDEN if p in asked]
    if wrong:
        raise Refused("the bundle asks for what Play does not allow it: " + ", ".join(wrong))
    application = next((a for n, a, _ in children if n == "application"), {})
    if application.get("debuggable") == "true":
        raise Refused("the bundle is debuggable")
    abis = sorted({n.split("/")[2] for n in names if n.startswith("base/lib/") and n.count("/") >= 3})
    return {"version": said.get("versionName", "?"), "code": code, "permissions": asked, "abis": abis}


# ── Google Play ────────────────────────────────────────────────────────────────────────

def b64(data: bytes) -> str:
    return base64.urlsafe_b64encode(data).rstrip(b"=").decode()


def account(path: pathlib.Path) -> dict:
    """The service account's file, read and checked; never said."""
    if not path.is_file():
        raise Refused(f"no service account at {path}: Play Console, Users and permissions, after a key from Google Cloud")
    try:
        said = json.loads(path.read_text())
    except ValueError:
        raise Refused(f"{path} is not JSON")
    missing = [k for k in ("client_email", "private_key", "token_uri") if not said.get(k)]
    if said.get("type") != "service_account" or missing:
        raise Refused(f"{path} is not a service account's key file (missing: {', '.join(missing) or 'its type'})")
    return said


def token(said: dict) -> str:
    """An access token for the API: a JWT signed with the account's key, traded at its token_uri."""
    now = int(time.time())
    head = b64(json.dumps({"alg": "RS256", "typ": "JWT"}).encode())
    claims = b64(json.dumps({"iss": said["client_email"], "scope": SCOPE, "aud": said["token_uri"],
                             "iat": now, "exp": now + 3600}).encode())
    signing = f"{head}.{claims}".encode()
    # The key goes to openssl through a pipe: never in a file, nor on a command line.
    read, write = os.pipe()
    try:
        os.write(write, said["private_key"].encode())
    finally:
        os.close(write)
    try:
        signed = subprocess.run(["openssl", "dgst", "-sha256", "-sign", f"/dev/fd/{read}"], input=signing,
                                capture_output=True, pass_fds=(read,))
    finally:
        os.close(read)
    if signed.returncode or not signed.stdout:
        raise Refused("openssl could not sign with the service account's key")
    assertion = f"{head}.{claims}.{b64(signed.stdout)}"
    body = urllib.parse.urlencode({"grant_type": "urn:ietf:params:oauth:grant-type:jwt-bearer",
                                   "assertion": assertion}).encode()
    answer = call("POST", said["token_uri"], body, {"Content-Type": "application/x-www-form-urlencoded"})
    if not answer.get("access_token"):
        raise Refused("Google gave no access token")
    return answer["access_token"]


def call(method: str, url: str, body: bytes | None = None, headers: dict | None = None, timeout: int = 120) -> dict:
    request = urllib.request.Request(url, body, headers or {}, method=method)
    try:
        with urllib.request.urlopen(request, timeout=timeout) as answer:
            text = answer.read()
    except urllib.error.HTTPError as e:
        # Google's own words on what went wrong, and nothing of what was sent.
        try:
            why = json.loads(e.read()).get("error", {})
            why = why.get("message") if isinstance(why, dict) else why
        except ValueError:
            why = None
        raise Refused(f"{method} {url.split('?')[0]}: {e.code} {why or e.reason}")
    return json.loads(text) if text.strip() else {}


def notes(placed: list, code: int, previous: int, small: dict[str, str]) -> list[dict]:
    """A release's notes: the entries for Android ([placed], newest first) after build [previous]
    and up to [code], a line each for as long as they fit, then how many more there are; the
    line for small things ([small]) where there are none."""
    chosen = [e for e in placed if "android" in e.platforms and previous < e.first <= code]
    told = []
    for locale, language in LOCALES.items():
        lines = ["• " + e.words[language] for e in chosen]
        kept = len(lines)
        while True:
            left = len(lines) - kept
            text = "\n".join(lines[:kept] + ([MORE[language].format(n=left)] if left else []))
            if len(text) <= LONGEST or kept == 0:
                break
            kept -= 1
        told.append({"language": locale, "text": text or small[language]})
    return told


def notes_since(code: int, previous: int) -> list[dict]:
    """[notes] from this checkout's docs/changes."""
    spec = importlib.util.spec_from_file_location("changes", pathlib.Path(__file__).resolve().parent / "changes.py")
    changes = sys.modules["changes"] = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(changes)
    return notes(changes.History().place(changes.entries()), code, previous, changes.SMALL_FIXES)


def upload(bundle: pathlib.Path, code: int, name: str, track: str, status: str, said: dict) -> None:
    bearer = token(said)
    auth = {"Authorization": f"Bearer {bearer}"}
    json_auth = {**auth, "Content-Type": "application/json"}
    edit = call("POST", f"{API}/{PACKAGE}/edits", b"{}", json_auth)["id"]
    print(f"publish-play: edit {edit} opened", flush=True)
    done = False
    try:
        sent = call("POST", f"{UPLOAD}/{PACKAGE}/edits/{edit}/bundles?uploadType=media", bundle.read_bytes(),
                    {**auth, "Content-Type": "application/octet-stream"}, timeout=1800)
        if int(sent.get("versionCode", -1)) != code:
            raise Refused(f"Play read the bundle as version {sent.get('versionCode')}, not {code}")
        print(f"publish-play: bundle {code} uploaded (sha256 {sent.get('sha256', '?')})", flush=True)
        there = f"{API}/{PACKAGE}/edits/{edit}/tracks/{urllib.parse.quote(track)}"
        before = [int(v) for r in call("GET", there, None, auth).get("releases", []) for v in r.get("versionCodes", [])]
        release = {"name": name, "versionCodes": [str(code)], "status": status,
                   "releaseNotes": notes_since(code, max(before, default=0))}
        call("PUT", there, json.dumps({"track": track, "releases": [release]}).encode(), json_auth)
        call("POST", f"{API}/{PACKAGE}/edits/{edit}:commit", b"", auth)
        done = True
    finally:
        if not done:
            try:
                call("DELETE", f"{API}/{PACKAGE}/edits/{edit}", None, auth)
                print(f"publish-play: edit {edit} taken back", file=sys.stderr)
            except Refused:
                pass


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("bundle", type=pathlib.Path)
    parser.add_argument("--version-code", type=int, required=True)
    parser.add_argument("--name", help="the release's name in Play Console (default: the bundle's versionName)")
    parser.add_argument("--track", default="internal")
    parser.add_argument("--status", default="draft", choices=["draft", "completed"])
    parser.add_argument("--credentials", type=pathlib.Path, default=CREDENTIALS)
    parser.add_argument("--dry-run", action="store_true")
    asked = parser.parse_args()
    try:
        found = check(asked.bundle, asked.version_code)
        name = asked.name or found["version"]
        size = asked.bundle.stat().st_size / 1048576
        print(f"publish-play: {PACKAGE} {name}, {size:.1f} MB, for {', '.join(found['abis']) or 'no processor'};"
              f" {len(found['permissions'])} permissions, none that Play forbids", flush=True)
        if asked.dry_run:
            there = "there" if asked.credentials.is_file() else "NOT there yet"
            print(f"publish-play: dry run: would send it to the track '{asked.track}' as {asked.status}"
                  f" (service account {asked.credentials}: {there}); nothing sent")
            return 0
        upload(asked.bundle, asked.version_code, name, asked.track, asked.status, account(asked.credentials))
        print(f"publish-play: {name} is on the track '{asked.track}' as {asked.status}")
        return 0
    except Refused as e:
        print(f"publish-play: {e}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
