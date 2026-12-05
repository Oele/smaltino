#!/usr/bin/env python3
"""After a user has joined a room, does sliding sync ever present the room as an invitation again?

A is invited to B's room while long-polling a sliding sync connection shaped like
matrix-rust-sdk's room list, joins, and then subscribes to the room, as a client does when
it opens the room. Every answer after the join is looked at: a room that comes with
`invite_state` once an answer has shown it as joined makes the SDK take the user for
invited again, and it refuses to send into the room until a later answer puts that right.

    scripts/probe-invite-after-join.py BASE_URL [trials] [at once]
"""
import json, random, sys, threading, time, urllib.parse, urllib.request

BASE = sys.argv[1].rstrip("/")
TRIALS = int(sys.argv[2]) if len(sys.argv) > 2 else 100
AT_ONCE = int(sys.argv[3]) if len(sys.argv) > 3 else 8
SYNC = "/_matrix/client/unstable/org.matrix.simplified_msc3575/sync"
STATE = [["m.room.encryption", ""], ["m.room.member", "$LAZY"], ["m.room.member", "$ME"], ["m.room.name", ""], ["m.room.create", ""]]


def call(method, path, body=None, token=None):
    headers = {"Content-Type": "application/json"}
    if token:
        headers["Authorization"] = "Bearer " + token
    data = None if body is None else json.dumps(body).encode()
    request = urllib.request.Request(BASE + path, data=data, method=method, headers=headers)
    with urllib.request.urlopen(request, timeout=60) as response:
        return json.load(response)


def account(name):
    body = {"username": name, "password": "pw-" + name, "inhibit_login": True, "auth": {"type": "m.login.dummy"}}
    user_id = call("POST", "/_matrix/client/v3/register", body)["user_id"]
    body = {"type": "m.login.password", "identifier": {"type": "m.id.user", "user": name}, "password": "pw-" + name}
    return user_id, call("POST", "/_matrix/client/v3/login", body)["access_token"]


def trial(number, findings):
    a_id, a = account(f"inv{RUN}a{number}")
    _, b = account(f"inv{RUN}b{number}")
    body = {"conn_id": "room-list", "lists": {"all_rooms": {"ranges": [[0, 19]], "timeline_limit": 1, "required_state": STATE}}}
    seen = []  # (seconds since the join was answered, "invited" | "joined")
    state = {"pos": None, "joined_at": None, "room": None, "stop": False}

    def watch():
        while not state["stop"]:
            query = "?timeout=1000" + ("&pos=" + state["pos"] if state["pos"] else "")
            answer = call("POST", SYNC + query, body, a)
            state["pos"] = answer["pos"]
            data = answer.get("rooms", {}).get(state["room"]) if state["room"] else None
            if data is not None and state["joined_at"] is not None:
                kind = "invited" if "invite_state" in data else "joined"
                seen.append((time.monotonic() - state["joined_at"], kind))

    watcher = threading.Thread(target=watch, daemon=True)
    watcher.start()
    room = call("POST", "/_matrix/client/v3/createRoom", {"name": "Probe", "preset": "private_chat", "invite": [a_id]}, b)["room_id"]
    state["room"] = room
    time.sleep(0.2)
    call("POST", f"/_matrix/client/v3/rooms/{urllib.parse.quote(room)}/join", {}, a)
    state["joined_at"] = time.monotonic()
    # Opening the room, at once or a little later: the connection asks for it by name
    # from its next request on.
    time.sleep(random.uniform(0, 0.5))
    body["room_subscriptions"] = {room: {"timeline_limit": 20, "required_state": STATE}}
    time.sleep(2.5)
    state["stop"] = True
    watcher.join()
    first_joined = next((i for i, (_, kind) in enumerate(seen) if kind == "joined"), None)
    again = [] if first_joined is None else [(at, kind) for at, kind in seen[first_joined:] if kind == "invited"]
    stale = [] if first_joined is None else [(at, kind) for at, kind in seen[:first_joined]]
    findings.append({"again": again, "before": stale, "all": seen})


RUN = hex(int(time.time() * 10))[2:]
findings, threads = [], []
for number in range(TRIALS):
    while sum(t.is_alive() for t in threads) >= AT_ONCE:
        time.sleep(0.01)
    thread = threading.Thread(target=trial, args=(number, findings))
    thread.start()
    threads.append(thread)
for thread in threads:
    thread.join()

again = [f for f in findings if f["again"]]
before = [f for f in findings if f["before"]]
never = [f for f in findings if not any(kind == "joined" for _, kind in f["all"])]
print(f"{len(findings)} joins; the room came as an invitation AFTER it had come as joined in {len(again)}")
for f in again[:10]:
    print("   ", [(f"{at * 1000:.0f} ms", kind) for at, kind in f["all"]])
print(f"it came as an invitation after the join was answered, before it first came as joined, in {len(before)}")
for f in before[:5]:
    print("   ", [(f"{at * 1000:.0f} ms", kind) for at, kind in f["all"]])
if never:
    print(f"it never came as joined within 2.5 s in {len(never)}")
