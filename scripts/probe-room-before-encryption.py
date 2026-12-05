#!/usr/bin/env python3
"""Does a sync connection see a new encrypted room before its encryption is switched on?

One user creates rooms with `m.room.encryption` in `initial_state` while a sliding sync of
the same user long-polls. For each room, the first answer that mentions it is looked at:
does its required state hold `m.room.encryption`? A client that gets the room without it
takes the room for unencrypted until a later answer says otherwise, and a message sent in
between goes out in plain text.

    scripts/probe-room-before-encryption.py http://localhost:38008 [rooms]
"""
import json, sys, threading, time, urllib.error, urllib.request

BASE = sys.argv[1].rstrip("/")
ROOMS = int(sys.argv[2]) if len(sys.argv) > 2 else 20
SYNC = "/_matrix/client/unstable/org.matrix.simplified_msc3575/sync"


def call(method, path, body=None, token=None):
    headers = {"Content-Type": "application/json"}
    if token:
        headers["Authorization"] = "Bearer " + token
    data = None if body is None else json.dumps(body).encode()
    while True:
        request = urllib.request.Request(BASE + path, data=data, method=method, headers=headers)
        try:
            with urllib.request.urlopen(request, timeout=60) as response:
                return json.load(response)
        except urllib.error.HTTPError as error:
            if error.code != 429:
                raise
            # Synapse limits how fast rooms are created; it says how long to wait.
            time.sleep(json.load(error).get("retry_after_ms", 1000) / 1000)


name = "probe" + hex(int(time.time() * 10))[2:]
call("POST", "/_matrix/client/v3/register", {"username": name, "password": "pw-" + name, "inhibit_login": True, "auth": {"type": "m.login.dummy"}})
login = lambda: call("POST", "/_matrix/client/v3/login", {"type": "m.login.password", "identifier": {"type": "m.id.user", "user": name}, "password": "pw-" + name})["access_token"]
creator, watcher = login(), login()

# What the Rust SDK's room list asks for, in short.
body = {
    "conn_id": "room-list",
    "lists": {"all_rooms": {"ranges": [[0, 99]], "timeline_limit": 1, "required_state": [["m.room.encryption", ""], ["m.room.name", ""], ["m.room.create", ""]]}},
}
first_sight = {}  # room ID -> (state event types in the first answer that had the room, seconds)
done = threading.Event()


def watch():
    pos = None
    while not done.is_set():
        path = SYNC + "?timeout=1000" + ("&pos=" + pos if pos else "")
        answer = call("POST", path, body, watcher)
        pos = answer["pos"]
        for room, data in answer.get("rooms", {}).items():
            types = [event["type"] for event in data.get("required_state", [])]
            if room not in first_sight:
                first_sight[room] = (types, time.monotonic())
            elif "m.room.encryption" in types and len(first_sight[room]) == 2:
                first_sight[room] += (time.monotonic(),)


thread = threading.Thread(target=watch, daemon=True)
thread.start()
time.sleep(0.5)
created = []
for number in range(ROOMS):
    room = call("POST", "/_matrix/client/v3/createRoom", {
        "name": f"Probe {number}", "preset": "private_chat",
        "initial_state": [{"type": "m.room.encryption", "state_key": "", "content": {"algorithm": "m.megolm.v1.aes-sha2"}}],
    }, creator)["room_id"]
    created.append((room, time.monotonic()))
time.sleep(2.5)
done.set()
thread.join()

early = 0
for room, answered in created:
    seen = first_sight.get(room)
    if seen is None:
        print(room, "never seen over sync")
        continue
    types, at = seen[0], seen[1]
    if "m.room.encryption" in types:
        continue
    early += 1
    later = f"{(seen[2] - at) * 1000:.0f} ms later" if len(seen) > 2 else "not within the probe's time"
    before = (answered - at) * 1000
    print(f"{room}: first seen without m.room.encryption, with {types}; "
          f"{before:.0f} ms before createRoom answered; encryption came {later}")
print(f"{early} of {len(created)} rooms were first seen over sync without their encryption event")
