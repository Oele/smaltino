#!/usr/bin/env python3
"""When does a homeserver tell someone who joins a room about the devices of who invited them?

usage: probe-joiner-learns-inviter.py BASE_URL [--classic]

A has a device with keys, makes an encrypted room and invites B. B signs in, uploads keys and
looks at the invitation the way matrix-rust-sdk does over sliding sync (a room list with a
list): which stripped state events come with it, B's own membership among them or not.
Then B long-polls an e2ee-only sliding sync connection (classic /sync with --classic), as
the SDK's encryption sync does, and joins two seconds in. The specification puts A in B's
`device_lists.changed` from the moment they share an encrypted room ("users who now share
an encrypted room with the client"); this says when B's long poll returns with A in it.
Afterwards it asks `/keys/changes` over the same period. Needs open registration
(scripts/lab.sh).

Found with it on 2026-12-02: Synapse 1.166.0 and asaroton both have B's own membership in
the invitation's stripped state, and both return B's long poll at the join with A in
`device_lists.changed`, over sliding and classic sync alike. So the thirty seconds a joining
smaltino took on Synapse to learn the inviter's devices were the client's own (see
`App::learn_devices` in crates/smaltino-core/src/rooms.rs).
"""
import json, sys, threading, time, urllib.parse, urllib.request

BASE = sys.argv[1].rstrip("/")
CLASSIC = "--classic" in sys.argv[2:]
POLL_MS = 20000
SLIDING = "/_matrix/client/unstable/org.matrix.simplified_msc3575/sync"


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
    """Returns (next position, users in device_lists.changed)."""
    if CLASSIC:
        query = f"?timeout={timeout_ms}" + (f"&since={position}" if position else "")
        r = call("GET", "/_matrix/client/v3/sync" + query, None, token)
        return r["next_batch"], r.get("device_lists", {}).get("changed", [])
    body = {"conn_id": "encryption", "extensions": {"e2ee": {"enabled": True}, "to_device": {"enabled": True}}}
    query = f"?timeout={timeout_ms}" + (f"&pos={position}" if position else "")
    r = call("POST", SLIDING + query, body, token)
    changed = r.get("extensions", {}).get("e2ee", {}).get("device_lists", {}).get("changed", [])
    return r["pos"], changed


run = hex(int(time.time() * 10))[2:]
a_id, b_id = register("a" + run), register("b" + run)
a = login("a" + run)
upload_keys(a_id, a)
ROOM = {
    "preset": "private_chat",
    "invite": [b_id],
    "initial_state": [{"type": "m.room.encryption", "state_key": "", "content": {"algorithm": "m.megolm.v1.aes-sha2"}}],
}
room = call("POST", "/_matrix/client/v3/createRoom", ROOM, a["access_token"])["room_id"]
b = login("b" + run)
upload_keys(b_id, b)

# The invitation as a room list sees it.
listing = {
    "conn_id": "room-list",
    "lists": {"all": {"ranges": [[0, 20]], "timeline_limit": 1,
                      "required_state": [["m.room.encryption", ""], ["m.room.member", "$LAZY"], ["m.room.member", "$ME"]]}},
}
invited = call("POST", SLIDING + "?timeout=0", listing, b["access_token"]).get("rooms", {}).get(room, {})
stripped = invited.get("invite_state", [])
kinds = [e.get("type") + ("(" + e.get("state_key", "") + ")" if e.get("type") == "m.room.member" else "") for e in stripped]
print(f"B's room list, the invitation: invite_state = {kinds}")
own = [e for e in stripped if e.get("type") == "m.room.member" and e.get("state_key") == b_id]
if own:
    print(f"  B's own membership is there: membership={own[0].get('content', {}).get('membership')}, sender is A: {own[0].get('sender') == a_id}")
else:
    print("  B's own membership is NOT there: who invited B cannot be told from it")

# What B is told while long-polling, and when.
position, _ = sync(b["access_token"], None, 0)
position, _ = sync(b["access_token"], position, 0)
keys_from = call("GET", "/_matrix/client/v3/sync?timeout=0", None, b["access_token"])["next_batch"]
timeline = []


def b_joins():
    time.sleep(2.0)
    call("POST", f"/_matrix/client/v3/rooms/{urllib.parse.quote(room)}/join", {}, b["access_token"])
    timeline.append(f"t≈{time.time() - started:.1f}s: B joins")


started = time.time()
threading.Thread(target=b_joins).start()
told_at = []
kind = "classic sync" if CLASSIC else "e2ee-only sliding sync"
while time.time() - started < 2 * POLL_MS / 1000 + 1:
    position, changed = sync(b["access_token"], position, POLL_MS)
    names = ["A" if user == a_id else "B" if user == b_id else user for user in changed]
    print(f"B's {kind} returned at t={time.time() - started:4.1f}s  device_lists.changed={names}")
    if a_id in changed:
        told_at.append(time.time() - started)
for line in timeline:
    print(line)
keys_to = call("GET", "/_matrix/client/v3/sync?timeout=0", None, b["access_token"])["next_batch"]
query = urllib.parse.urlencode({"from": keys_from, "to": keys_to})
changes = call("GET", "/_matrix/client/v3/keys/changes?" + query, None, b["access_token"]).get("changed", [])
print(f"/keys/changes over the whole period lists A: {'yes' if a_id in changes else 'NO'}")
if told_at:
    print("B was told about A at " + ", ".join(f"t={t:.1f}s" for t in told_at) + f" (long poll {POLL_MS / 1000:.0f} s).")
else:
    print("B was never told about A.")
# Success means B heard about A within a few seconds of joining, not when the poll gave up.
sys.exit(0 if told_at and told_at[0] < 5.0 else 1)
