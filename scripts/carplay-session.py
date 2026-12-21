#!/usr/bin/env python3
"""Holds Smaltino open on the test iPhone for Apple's CarPlay Simulator, and steers it.

The test iPhone runs PhoneCarPlayTests/testHoldForTheCarPlaySimulator (scripts/ios-device.sh)
while someone drives the CarPlay Simulator's window on the Mac (docs/IOS-DEVICE.md, "CarPlay
Simulator"). The test signs in to the lab, makes conversations with something unread, and then
holds: it reads what to do next from the lab account `carsim` (account data
`net.oele.smaltino.carsim`) and writes what the app shows, and what Siri asked of the app,
to `net.oele.smaltino.carsim.state`. This script writes the one and reads the other.

  scripts/carplay-session.py SERVER hold [MINUTES]   ask for a session (default 40 minutes);
                                                     then start the device run
  scripts/carplay-session.py SERVER send AS ROOM TEXT
                                                     a message from AS (tom, jan, kim) in ROOM
                                                     (direct, kiln, station)
  scripts/carplay-session.py SERVER siri TEXT        TEXT said to Siri on the iPhone
  scripts/carplay-session.py SERVER lock|wake|activate|home
                                                     the iPhone locked, woken, Smaltino brought
                                                     to the front, or the home screen
  scripts/carplay-session.py SERVER shot NAME        a picture of Smaltino (only if it is alone
                                                     in front), kept with the test's results
  scripts/carplay-session.py SERVER state [KEY]      what the test said last (or one key of it)
  scripts/carplay-session.py SERVER receipts ROOM    Cara's read receipt in ROOM, as Tom sees it
  scripts/carplay-session.py SERVER end              ends the hold: the test finishes

SERVER is asaroton or synapse (scripts/lab.sh url). The lab accounts are throwaway ones.
"""
import json
import subprocess
import sys
import time
import urllib.parse
import urllib.request

CONTROL = "net.oele.smaltino.carsim"
USER, PASSWORD = "carsim", "carsim-control-1"


def call(base, method, path, body=None, token=None):
    request = urllib.request.Request(base + path, method=method)
    if token:
        request.add_header("Authorization", "Bearer " + token)
    data = None
    if body is not None:
        data = json.dumps(body).encode()
        request.add_header("Content-Type", "application/json")
    try:
        with urllib.request.urlopen(request, data, timeout=20) as answer:
            return json.load(answer)
    except urllib.error.HTTPError as error:
        raise SystemExit(f"{method} {path}: {error.code} {error.read()[:300].decode(errors='replace')}")


def signed_in(base):
    login = {"type": "m.login.password", "identifier": {"type": "m.id.user", "user": USER}, "password": PASSWORD}
    request = urllib.request.Request(base + "/_matrix/client/v3/login", data=json.dumps(login).encode(),
                                     headers={"Content-Type": "application/json"}, method="POST")
    try:
        with urllib.request.urlopen(request, timeout=20) as answer:
            got = json.load(answer)
    except urllib.error.HTTPError:
        got = call(base, "POST", "/_matrix/client/v3/register",
                   {"username": USER, "password": PASSWORD, "auth": {"type": "m.login.dummy"}})
    return got["user_id"], got["access_token"]


def data_path(user, kind):
    return f"/_matrix/client/v3/user/{urllib.parse.quote(user, safe='')}/account_data/{kind}"


def main():
    if len(sys.argv) < 3:
        sys.exit(__doc__)
    server, verb, rest = sys.argv[1], sys.argv[2], sys.argv[3:]
    base = subprocess.run(["scripts/lab.sh", "url"], env={**__import__("os").environ, "LAB_SERVER": server},
                          check=True, capture_output=True, text=True).stdout.strip()
    user, token = signed_in(base)

    def control():
        try:
            return call(base, "GET", data_path(user, CONTROL), token=token)
        except SystemExit:
            return {}

    def state():
        try:
            return call(base, "GET", data_path(user, CONTROL + ".state"), token=token)
        except SystemExit:
            return {}

    def ask(command):
        now = control()
        commands = now.get("commands", [])
        command["id"] = max([c.get("id", 0) for c in commands] + [0]) + 1
        now["commands"] = commands + [command]
        call(base, "PUT", data_path(user, CONTROL), now, token=token)
        print(f"asked {command['id']}: {command}")

    if verb == "hold":
        minutes = float(rest[0]) if rest else 40
        call(base, "PUT", data_path(user, CONTROL),
             {"hold": True, "until": time.time() + minutes * 60, "commands": []}, token=token)
        call(base, "PUT", data_path(user, CONTROL + ".state"), {}, token=token)
        print(f"a session asked for at {base} for {minutes:g} minutes: now "
              f"SMALTINO_IPHONE=... scripts/ios-device.sh test {server} PhoneCarPlayTests")
    elif verb == "end":
        now = control()
        now["hold"] = False
        call(base, "PUT", data_path(user, CONTROL), now, token=token)
        print("the hold ends")
    elif verb == "send" and len(rest) >= 3:
        ask({"op": "send", "as": rest[0], "room": rest[1], "text": " ".join(rest[2:])})
    elif verb in ("siri", "shot") and rest:
        ask({"op": verb, "text": " ".join(rest)})
    elif verb in ("lock", "wake", "activate", "home"):
        ask({"op": verb})
    elif verb == "state":
        said = state()
        print(json.dumps(said.get(rest[0]) if rest else said, indent=1, ensure_ascii=False))
    elif verb == "receipts" and rest:
        said = state()
        room = said.get("rooms", {}).get(rest[0], rest[0])
        tom = said.get("tokens", {}).get("tom")
        sync = call(base, "GET", "/_matrix/client/v3/sync?timeout=0&filter=" + urllib.parse.quote(json.dumps(
            {"room": {"rooms": [room], "timeline": {"limit": 1}, "state": {"types": []}}})), token=tom)
        events = sync.get("rooms", {}).get("join", {}).get(room, {}).get("ephemeral", {}).get("events", [])
        print(json.dumps([e for e in events if e.get("type") == "m.receipt"], indent=1))
    else:
        sys.exit(__doc__)


if __name__ == "__main__":
    main()
