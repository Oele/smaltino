#!/usr/bin/env python3
"""Is a waiting sync woken when another device of the same user uploads its keys?

Device A of a user long-polls an e2ee-only sliding sync connection, as matrix-rust-sdk keeps
one. Device B of the same user signs in and uploads device keys. A's request should come
back at once with the user in `device_lists.changed`: until it does, A does not know B, and
matrix-rust-sdk drops a verification request that B sends.

    scripts/probe-own-device-wakeup.py BASE_URL [trials] [at once]

Each trial is a user of its own. B's upload is sent between 0 and 300 ms after A's request,
to cover whatever window there is. A trial counts as woken when A's request returns within
two seconds of B's upload with the user listed. Needs open registration (scripts/lab.sh).
"""
import json, random, sys, threading, time, urllib.error, urllib.request

BASE = sys.argv[1].rstrip("/")
TRIALS = int(sys.argv[2]) if len(sys.argv) > 2 else 100
AT_ONCE = int(sys.argv[3]) if len(sys.argv) > 3 else 6
SYNC = "/_matrix/client/unstable/org.matrix.simplified_msc3575/sync"
POLL_MS = 8000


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
    body = {"conn_id": "encryption", "extensions": {"e2ee": {"enabled": True}, "to_device": {"enabled": True}}}
    query = f"?timeout={timeout_ms}" + (f"&pos={position}" if position else "")
    answer = call("POST", SYNC + query, body, token)
    return answer["pos"], answer.get("extensions", {}).get("e2ee", {}).get("device_lists", {}).get("changed", [])


def trial(number, results):
    name = f"wake{RUN}n{number}"
    body = {"username": name, "password": "pw-" + name, "inhibit_login": True, "auth": {"type": "m.login.dummy"}}
    user_id = call("POST", "/_matrix/client/v3/register", body)["user_id"]
    a = login(name)
    upload_keys(user_id, a)
    # Until A's own keys are no longer news.
    position, changed = sync(a["access_token"], None, 0)
    for _ in range(5):
        position, changed = sync(a["access_token"], position, 0)
        if not changed:
            break
    poll = {}

    def wait():
        poll["sent"] = time.monotonic()
        _, poll["changed"] = sync(a["access_token"], position, POLL_MS)
        poll["back"] = time.monotonic()

    waiting = threading.Thread(target=wait)
    waiting.start()
    gap = random.uniform(0, 0.3)
    time.sleep(gap)
    b = login(name)
    upload_keys(user_id, b)
    uploaded = time.monotonic()
    waiting.join()
    results.append({
        "gap_ms": round((uploaded - poll["sent"]) * 1000),
        "back_ms": round((poll["back"] - uploaded) * 1000),
        "listed": user_id in poll["changed"],
    })


RUN = hex(int(time.time() * 10))[2:]
results, threads = [], []
for number in range(TRIALS):
    while sum(t.is_alive() for t in threads) >= AT_ONCE:
        time.sleep(0.01)
    thread = threading.Thread(target=trial, args=(number, results))
    thread.start()
    threads.append(thread)
for thread in threads:
    thread.join()

woken = [r for r in results if r["listed"] and r["back_ms"] < 2000]
late = [r for r in results if r not in woken]
print(f"{len(woken)} of {len(results)} waiting requests came back within two seconds of the upload, with the user listed")
if woken:
    times = sorted(r["back_ms"] for r in woken)
    print(f"  those took {times[0]} to {times[-1]} ms after the upload was answered, median {times[len(times) // 2]} ms")
for r in sorted(late, key=lambda r: r["gap_ms"]):
    what = "with the user listed" if r["listed"] else "WITHOUT the user listed"
    print(f"  not woken: upload answered {r['gap_ms']} ms after the request was sent; "
          f"the request came back {r['back_ms']} ms after the upload, {what}")
