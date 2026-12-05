#!/usr/bin/env python3
"""Does a homeserver tell A about B's devices once B joins a room they share?

usage: probe-device-list-on-join.py BASE_URL [--classic] [--invite-late]

B gets a device with keys while only invited to A's encrypted room, then joins. A is
long-polling: an e2ee-only sliding sync connection, as matrix-rust-sdk keeps, or classic
/sync with --classic. The specification says B belongs in A's `device_lists.changed` from
the moment they share the room. Needs open registration (scripts/lab.sh).

By default the invitation is sent before A starts syncing. With --invite-late it is sent
while A is already syncing, which shows whether the invitation itself is announced.
Afterwards the script asks `/keys/changes` over the same period.

Found with it on 2026-11-06: asaroton reports B on both kinds of sync; Synapse 1.164.2
reports B on classic sync and never on sliding sync.
"""
import json, sys, threading, time, urllib.parse, urllib.request

BASE = sys.argv[1].rstrip("/")
CLASSIC = "--classic" in sys.argv[2:]
INVITE_LATE = "--invite-late" in sys.argv[2:]


def call(method, path, body=None, token=None):
    headers = {"Content-Type": "application/json"}
    if token:
        headers["Authorization"] = "Bearer " + token
    data = None if body is None else json.dumps(body).encode()
    request = urllib.request.Request(BASE + path, data=data, method=method, headers=headers)
    with urllib.request.urlopen(request, timeout=60) as response:
        return json.load(response)


def register(name):
    body = {"username": name, "password": "pw-" + name, "inhibit_login": True, "auth": {"type": "m.login.dummy"}}
    return call("POST", "/_matrix/client/v3/register", body)["user_id"]


def login(name):
    body = {"type": "m.login.password", "identifier": {"type": "m.id.user", "user": name}, "password": "pw-" + name}
    return call("POST", "/_matrix/client/v3/login", body)


def upload_keys(user_id, session):
    device = session["device_id"]
    keys = {
        "user_id": user_id,
        "device_id": device,
        "algorithms": ["m.olm.v1.curve25519-aes-sha2", "m.megolm.v1.aes-sha2"],
        "keys": {f"curve25519:{device}": "c" * 43, f"ed25519:{device}": "e" * 43},
        "signatures": {user_id: {f"ed25519:{device}": "s" * 86}},
    }
    call("POST", "/_matrix/client/v3/keys/upload", {"device_keys": keys}, session["access_token"])


def sync(token, position, timeout_ms):
    """Returns (next position, users in device_lists.changed, seconds waited)."""
    started = time.time()
    if CLASSIC:
        query = f"?timeout={timeout_ms}" + (f"&since={position}" if position else "")
        r = call("GET", "/_matrix/client/v3/sync" + query, None, token)
        return r["next_batch"], r.get("device_lists", {}).get("changed", []), time.time() - started
    body = {"conn_id": "encryption", "extensions": {"e2ee": {"enabled": True}, "to_device": {"enabled": True}}}
    query = f"?timeout={timeout_ms}" + (f"&pos={position}" if position else "")
    r = call("POST", "/_matrix/client/unstable/org.matrix.simplified_msc3575/sync" + query, body, token)
    changed = r.get("extensions", {}).get("e2ee", {}).get("device_lists", {}).get("changed", [])
    return r["pos"], changed, time.time() - started


run = hex(int(time.time() * 10))[2:]
a_id, b_id = register("a" + run), register("b" + run)
a = login("a" + run)
upload_keys(a_id, a)
ROOM = {
    "preset": "private_chat",
    "initial_state": [{"type": "m.room.encryption", "state_key": "", "content": {"algorithm": "m.megolm.v1.aes-sha2"}}],
}
room = call("POST", "/_matrix/client/v3/createRoom", ROOM, a["access_token"])["room_id"]
room_path = f"/_matrix/client/v3/rooms/{urllib.parse.quote(room)}"
if not INVITE_LATE:
    call("POST", room_path + "/invite", {"user_id": b_id}, a["access_token"])
position, _, _ = sync(a["access_token"], None, 0)
position, _, _ = sync(a["access_token"], position, 0)
# A classic sync token for the same moment, for /keys/changes at the end.
keys_from = call("GET", "/_matrix/client/v3/sync?timeout=0", None, a["access_token"])["next_batch"]
timeline = []


def b_arrives():
    time.sleep(1.0)
    if INVITE_LATE:
        call("POST", room_path + "/invite", {"user_id": b_id}, a["access_token"])
        timeline.append("t≈1s: A invites B")
        time.sleep(2.0)
    b = login("b" + run)
    upload_keys(b_id, b)  # B's device appears while B is only invited
    timeline.append(f"t≈{time.time() - started:.0f}s: B, only invited, uploads device keys")
    time.sleep(2.0)
    call("POST", room_path + "/join", {}, b["access_token"])
    timeline.append(f"t≈{time.time() - started:.0f}s: B joins")


started = time.time()
threading.Thread(target=b_arrives).start()
told_at = []
kind = "classic sync" if CLASSIC else "sliding sync"
while time.time() - started < 14:
    position, changed, waited = sync(a["access_token"], position, 5000)
    names = ["B" if user == b_id else "A" if user == a_id else user for user in changed]
    print(f"A's {kind} returned at t={time.time() - started:4.1f}s  device_lists.changed={names}")
    if b_id in changed:
        told_at.append(time.time() - started)
for line in timeline:
    print(line)
keys_to = call("GET", "/_matrix/client/v3/sync?timeout=0", None, a["access_token"])["next_batch"]
query = urllib.parse.urlencode({"from": keys_from, "to": keys_to})
changes = call("GET", "/_matrix/client/v3/keys/changes?" + query, None, a["access_token"]).get("changed", [])
print(f"/keys/changes over the whole period lists B: {'yes' if b_id in changes else 'NO'}")
if told_at:
    print("A was told about B at " + ", ".join(f"t={t:.1f}s" for t in told_at) + ".")
else:
    print("A was never told about B.")
# Success means A heard about B once B's device existed and B had joined.
sys.exit(0 if told_at and told_at[-1] >= 3.0 else 1)
