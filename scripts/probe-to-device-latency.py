#!/usr/bin/env python3
"""How long does a to-device message take from one device to another?

A room key travels as a to-device message. When a message in a room stays unreadable, the
key was late or never came, and from inside a client it cannot be told whether the server
or the client was slow. This asks the server alone, with plain HTTP.

    scripts/probe-to-device-latency.py BASE_URL [messages] [pairs at once]

Each pair is a user with two devices. Device B long-polls an e2ee-only sliding sync
connection, as matrix-rust-sdk keeps one; device A sends it numbered to-device messages,
a fraction of a second apart. For every message the time is taken from the moment the
server has answered A's request to the moment a sync answer carries it to B. Run it beside
whatever load is of interest (scripts/loop.sh). Needs open registration (scripts/lab.sh).
"""
import json, random, sys, threading, time, urllib.request

BASE = sys.argv[1].rstrip("/")
MESSAGES = int(sys.argv[2]) if len(sys.argv) > 2 else 50
AT_ONCE = int(sys.argv[3]) if len(sys.argv) > 3 else 6
SYNC = "/_matrix/client/unstable/org.matrix.simplified_msc3575/sync"
POLL_MS = 8000
# How long after the last message B goes on looking for what has not come.
LAST_WAIT = 20


def call(method, path, body=None, token=None):
    headers = {"Content-Type": "application/json"}
    if token:
        headers["Authorization"] = "Bearer " + token
    data = None if body is None else json.dumps(body).encode()
    request = urllib.request.Request(BASE + path, data=data, method=method, headers=headers)
    with urllib.request.urlopen(request, timeout=60) as response:
        return json.load(response)


def login(name):
    body = {"type": "m.login.password", "identifier": {"type": "m.id.user", "user": name}, "password": "pw-" + name}
    return call("POST", "/_matrix/client/v3/login", body)


def sync(token, position, since, timeout_ms):
    """Returns (next position, next to-device token, to-device events)."""
    to_device = {"enabled": True}
    if since:
        to_device["since"] = since
    # With the e2ee extension too, as matrix-rust-sdk asks: the SDK's connection was seen
    # waiting out its long poll on Synapse (2026-11-16) while one without it never did.
    body = {"conn_id": "encryption", "extensions": {"to_device": to_device, "e2ee": {"enabled": True}}}
    query = (f"?pos={position}&" if position else "?") + f"timeout={timeout_ms}"
    answer = call("POST", SYNC + query, body, token)
    carried = answer.get("extensions", {}).get("to_device", {})
    return answer["pos"], carried.get("next_batch", since), carried.get("events", [])


def pair(number, results):
    name = f"probe{RUN}n{number}"
    body = {"username": name, "password": "pw-" + name, "inhibit_login": True, "auth": {"type": "m.login.dummy"}}
    user_id = call("POST", "/_matrix/client/v3/register", body)["user_id"]
    a, b = login(name), login(name)
    position, since, _ = sync(b["access_token"], None, None, 0)
    arrived, done = {}, threading.Event()

    def receive():
        nonlocal position, since
        while not done.is_set():
            position, since, events = sync(b["access_token"], position, since, POLL_MS)
            now = time.monotonic()
            for event in events:
                n = event.get("content", {}).get("n")
                if n is not None:
                    arrived.setdefault(n, now)

    receiving = threading.Thread(target=receive)
    receiving.start()
    sent = {}
    for n in range(MESSAGES):
        time.sleep(random.uniform(0.05, 0.4))
        messages = {user_id: {b["device_id"]: {"n": n}}}
        call("PUT", f"/_matrix/client/v3/sendToDevice/net.oele.smaltino.probe/{RUN}p{number}m{n}", {"messages": messages}, a["access_token"])
        sent[n] = time.monotonic()
    deadline = time.monotonic() + LAST_WAIT
    while len(arrived) < MESSAGES and time.monotonic() < deadline:
        time.sleep(0.05)
    done.set()
    receiving.join()
    for n, at in sent.items():
        results.append(None if n not in arrived else max(0.0, arrived[n] - at))


RUN = hex(int(time.time() * 10))[2:]
results, threads = [], []
for number in range(AT_ONCE):
    thread = threading.Thread(target=pair, args=(number, results))
    thread.start()
    threads.append(thread)
for thread in threads:
    thread.join()

came = sorted(r for r in results if r is not None)
never = len(results) - len(came)
print(f"{len(results)} to-device messages between {AT_ONCE} pairs of devices")
if came:
    at = lambda share: came[min(len(came) - 1, int(len(came) * share))]
    print(f"  arrived: {len(came)}; median {at(0.5) * 1000:.0f} ms, 99 in 100 within {at(0.99) * 1000:.0f} ms, slowest {came[-1] * 1000:.0f} ms")
    for limit in (0.5, 1, 3.6):
        print(f"  later than {limit} s: {sum(1 for r in came if r > limit)}")
print(f"  not arrived {LAST_WAIT} s after the last one was sent: {never}")
