#!/usr/bin/env python3
"""Writes TestFlight's "What to Test" of an iOS build: what changed for iOS since the iOS build
before it, from docs/changes (scripts/changes.py), in English, Dutch and Spanish.

    scripts/testflight-what-to-test.py BUILD             waits until App Store Connect lists
                                                         BUILD and has processed it (an hour
                                                         at most), then writes it
    scripts/testflight-what-to-test.py BUILD --dry-run   says what it would write, and to
                                                         which of the build's localizations;
                                                         asks Apple only what it reads, and
                                                         writes nothing

scripts/publish-ios.sh runs it after an upload with SMALTINO_IOS_WHAT_TO_TEST=1.

The entries are those for iOS whose build is after the iOS build before BUILD (the newest
App Store Connect lists below it) and not after BUILD; where Apple lists no build before it,
the last few; where none changed anything for iOS, "Small fixes and improvements." Each
language goes to its localization: en-US, nl-NL, es-ES, changed where the build has it
(PATCH), else added (POST).

Apple is asked through the Mac that uploads (ssh mac), as by publish-ios.sh: it makes a
token there with `xcrun altool --generate-jwt` and the API key in its
~/.appstoreconnect/private_keys, named by KEY_ID and ISSUER_ID in
~/.config/smaltino/app-store-connect here. Neither the key nor the token is ever read,
printed or copied here. The part that runs on the Mac is this file, sent over ssh: it runs
there with the Mac's Python (3.9), and reads nothing of this repository.
"""

from __future__ import annotations

import base64
import json
import re
import shlex
import subprocess
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path

BUNDLE = "net.oele.smaltino"
API = "https://api.appstoreconnect.apple.com/v1/"
# Each localization of What to Test, and the language of the entries it gets.
LOCALES = {"en-US": "en", "nl-NL": "nl", "es-ES": "es"}
SMALL = {
    "en": "Small fixes and improvements.",
    "nl": "Kleine reparaties en verbeteringen.",
    "es": "Pequeñas correcciones y mejoras.",
}
# Where Apple knows no build before this one: the newest few entries.
LAST_FEW = 5
# What TestFlight takes for What to Test.
LONGEST = 4000
# How long a run waits for Apple to list and process the build, and how often it asks.
WAIT = 3600
EVERY = 30
# How many of the newest iOS entries go to the Mac: more than any build brings.
SENT = 80


def compose(entries: list[dict], build: int, previous: int | None) -> dict[str, str]:
    """What to Test for each locale: [entries] (newest first, each its build and its words in
    each language) after [previous] and up to [build], a line each."""
    upto = [e for e in entries if e["build"] <= build]
    chosen = upto[:LAST_FEW] if previous is None else [e for e in upto if e["build"] > previous]
    texts = {}
    for locale, language in LOCALES.items():
        lines: list[str] = []
        for entry in chosen:
            line = "• " + entry[language]
            if len("\n".join(lines + [line])) > LONGEST:
                break
            lines.append(line)
        texts[locale] = "\n".join(lines) or SMALL[language]
    return texts


class Refused(Exception):
    pass


class Apple:
    """App Store Connect's API, with a token made on this Mac and made anew before it runs out."""

    def __init__(self, key: str, issuer: str):
        self.key, self.issuer = key, issuer
        self.token: str | None = None
        self.made = 0.0

    def bearer(self, fresh: bool = False) -> str:
        # altool's tokens can run out after five minutes (a run in the release script was refused
        # with 401 seven minutes in), so make one anew after four, and at once when Apple refuses one.
        if fresh or self.token is None or time.time() - self.made > 240:
            result = subprocess.run(
                ["xcrun", "altool", "--generate-jwt", "--apiKey", self.key, "--apiIssuer", self.issuer],
                capture_output=True, text=True, timeout=45,
            )
            match = re.search(r"(?<![A-Za-z0-9_-])(eyJ[A-Za-z0-9_-]*\.[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+)", result.stdout + " " + result.stderr)
            if not match:
                raise Refused("Apple CLI did not return a usable token")
            self.token, self.made = match[1], time.time()
        return self.token

    def call(self, method: str, route: str, params: dict | None = None, body: dict | None = None) -> dict:
        try:
            return self.once(method, route, params, body, fresh=False)
        except Refused as refused:
            if " returned HTTP 401" not in str(refused):
                raise
            return self.once(method, route, params, body, fresh=True)

    def once(self, method: str, route: str, params: dict | None, body: dict | None, fresh: bool) -> dict:
        url = API + route + ("?" + urllib.parse.urlencode(params) if params else "")
        headers = {"Authorization": "Bearer " + self.bearer(fresh)}
        data = None
        if body is not None:
            data = json.dumps(body).encode()
            headers["Content-Type"] = "application/json"
        request = urllib.request.Request(url, data=data, headers=headers, method=method)
        try:
            with urllib.request.urlopen(request, timeout=25) as response:
                said = response.read()
                return json.loads(said) if said else {}
        except urllib.error.HTTPError as error:
            # Apple's own words for what it refused (they hold nothing of the key or token).
            why = ""
            try:
                errors = json.loads(error.read()).get("errors", [])
                why = "; ".join(f"{e.get('code', '')}: {e.get('detail') or e.get('title', '')}" for e in errors)[:400]
            except Exception:
                pass
            raise Refused(f"Apple {method} {route.split('/')[0]} returned HTTP {error.code}{': ' + why if why else ''}")

    def get(self, route: str, params: dict | None = None) -> dict:
        return self.call("GET", route, params)


def find_build(apple: Apple, app: str, build: int) -> dict | None:
    rows = apple.get("builds", {
        "filter[app]": app,
        "filter[version]": str(build),
        "fields[builds]": "version,processingState",
    })["data"]
    rows = [row for row in rows if row["attributes"]["version"] == str(build)]
    if len(rows) > 1:
        raise Refused(f"build {build} is listed {len(rows)} times")
    return rows[0] if rows else None


def previous_build(apple: Apple, app: str, build: int) -> int | None:
    rows = apple.get("builds", {
        "filter[app]": app,
        "sort": "-uploadedDate",
        "limit": "100",
        "fields[builds]": "version",
    })["data"]
    earlier = [int(v) for v in (row["attributes"]["version"] for row in rows) if v.isdigit() and int(v) < build]
    return max(earlier) if earlier else None


def short(text: str | None) -> str:
    if not text:
        return "(empty)"
    one = text.replace("\n", " / ")
    return repr(one if len(one) <= 70 else one[:69] + "…")


def on_mac(key: str, issuer: str, payload: str) -> None:
    said = json.loads(base64.b64decode(payload))
    build, entries, send = int(said["build"]), said["entries"], bool(said["send"])
    apple = Apple(key, issuer)
    apps = apple.get("apps", {"filter[bundleId]": BUNDLE, "fields[apps]": "bundleId"})["data"]
    if len(apps) != 1 or apps[0]["attributes"]["bundleId"] != BUNDLE:
        raise Refused("Smaltino app record not uniquely identified")
    app = apps[0]["id"]

    row = find_build(apple, app, build)
    if send:
        # Listed some minutes after the upload, and processed after that (10 to 30 minutes).
        until = time.time() + int(said.get("wait", WAIT))
        while row is None or row["attributes"]["processingState"] == "PROCESSING":
            if time.time() > until:
                raise Refused(f"build {build} " + ("not listed" if row is None else "still processing") + " after waiting")
            time.sleep(EVERY)
            row = find_build(apple, app, build)
        if row["attributes"]["processingState"] != "VALID":
            raise Refused(f"build {build} processing {row['attributes']['processingState']}")
    previous = previous_build(apple, app, build)
    texts = compose(entries, build, previous)

    print(f"build {build}: " + ("not listed (yet)" if row is None else f"processing {row['attributes']['processingState']}"))
    print(f"previous iOS build: {previous if previous is not None else 'none listed (the last few entries)'}")
    print(f"entries for iOS after it, up to {build}: {sum(1 for e in entries if e['build'] <= build and (previous is None or e['build'] > previous))}")
    there: dict[str, tuple[str, str | None]] = {}
    if row is not None:
        found = apple.get(f"builds/{row['id']}/betaBuildLocalizations", {
            "fields[betaBuildLocalizations]": "locale,whatsNew",
            "limit": "50",
        })["data"]
        there = {item["attributes"]["locale"]: (item["id"], item["attributes"].get("whatsNew")) for item in found}
        print("localizations now: " + (", ".join(f"{locale} {short(words)}" for locale, (_, words) in sorted(there.items())) or "none"))
    if not send:
        # Whether the key may read Users and Access, which only an Admin key may: a read, of
        # nothing but whether it is allowed (nothing of what it returns is shown).
        try:
            apple.get("users", {"limit": "1", "fields[users]": "roles"})
            print("key: may read Users and Access (an Admin key)")
        except Refused as refused:
            print(f"key: may not read Users and Access ({str(refused).split(' returned ')[-1][:8]}): not an Admin key")
    for locale, words in texts.items():
        how = f"PATCH betaBuildLocalizations/{there[locale][0]}" if locale in there else "POST betaBuildLocalizations"
        if locale in there and there[locale][1] == words:
            how = "already so: nothing to send"
        print(f"\n{locale}: {how}" + ("" if send else " (dry run: not sent)"))
        print("  " + words.replace("\n", "\n  "))
        if not send or how.startswith("already"):
            continue
        if locale in there:
            apple.call("PATCH", f"betaBuildLocalizations/{there[locale][0]}", body={"data": {
                "type": "betaBuildLocalizations", "id": there[locale][0], "attributes": {"whatsNew": words},
            }})
        else:
            apple.call("POST", "betaBuildLocalizations", body={"data": {
                "type": "betaBuildLocalizations",
                "attributes": {"locale": locale, "whatsNew": words},
                "relationships": {"build": {"data": {"type": "builds", "id": row["id"]}}},
            }})
        print(f"  {locale} written")


def from_desktop(build: int, send: bool) -> int:
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    import changes

    history = changes.History()
    entries = [
        {"build": e.first, **e.words}
        for e in history.place(changes.entries())
        if "ios" in e.platforms and e.first <= build
    ][:SENT]
    config = Path.home() / ".config/smaltino/app-store-connect"
    ids = {}
    for line in config.read_text().splitlines():
        name, sep, value = line.partition("=")
        if name in {"KEY_ID", "ISSUER_ID"} and sep and re.fullmatch(r"[A-Za-z0-9-]+", value):
            ids[name] = value
    if set(ids) != {"KEY_ID", "ISSUER_ID"}:
        sys.exit(f"what-to-test: {config} needs KEY_ID and ISSUER_ID")
    payload = base64.b64encode(json.dumps({"build": build, "entries": entries, "send": send, "wait": WAIT}).encode()).decode()
    command = shlex.join(["python3", "-", "--mac", ids["KEY_ID"], ids["ISSUER_ID"], payload])
    reply = subprocess.run(
        ["ssh", "-o", "BatchMode=yes", "mac", command],
        input=Path(__file__).read_text(), capture_output=True, text=True,
        timeout=(WAIT if send else 0) + 300,
    )
    sys.stdout.write(reply.stdout)
    if reply.returncode:
        # Only what the Mac's part says itself.
        known = [line for line in reply.stderr.splitlines() if line.startswith("what-to-test: ")]
        print(known[-1] if known else f"what-to-test: the Mac's part exited {reply.returncode}", file=sys.stderr)
        return 1
    return 0


def main() -> int:
    arguments = sys.argv[1:]
    if arguments[:1] == ["--mac"] and len(arguments) == 4:
        try:
            on_mac(*arguments[1:])
        except Refused as refused:
            print(f"what-to-test: {refused}", file=sys.stderr)
            return 1
        except Exception as error:
            print(f"what-to-test: failed on the Mac ({type(error).__name__})", file=sys.stderr)
            return 1
        return 0
    send = "--dry-run" not in arguments
    rest = [a for a in arguments if a != "--dry-run"]
    if len(rest) != 1 or not re.fullmatch(r"[0-9]{4,9}", rest[0]):
        print(__doc__.split("\n\n")[1], file=sys.stderr)
        return 2
    return from_desktop(int(rest[0]), send)


if __name__ == "__main__":
    sys.exit(main())
