#!/usr/bin/env python3
"""What does another client get to see of a deletion?

One user sends a message and deletes it; a second user in the room reads the result over
classic sync and over sliding sync. In rooms of version 11 and newer the ID of the deleted
event is in the redaction's `content.redacts`. The specification asks servers to hand
clients a copy at the top level of the event as well, for clients that only look there.
A client that misses the copy keeps showing the message until it loads the room afresh.

    scripts/probe-redaction-shape.py http://localhost:38008
"""
import json, sys, time, urllib.parse, urllib.request
BASE = sys.argv[1].rstrip("/")
def call(method, path, body=None, token=None):
    headers = {"Content-Type": "application/json"}
    if token: headers["Authorization"] = "Bearer " + token
    data = None if body is None else json.dumps(body).encode()
    req = urllib.request.Request(BASE + path, data=data, method=method, headers=headers)
    with urllib.request.urlopen(req, timeout=60) as r: return json.load(r)
def account(name):
    uid = call("POST", "/_matrix/client/v3/register", {"username": name, "password": "pw-" + name, "inhibit_login": True, "auth": {"type": "m.login.dummy"}})["user_id"]
    return uid, call("POST", "/_matrix/client/v3/login", {"type": "m.login.password", "identifier": {"type": "m.id.user", "user": name}, "password": "pw-" + name})["access_token"]
run = hex(int(time.time() * 10))[2:]
a_id, a = account("ra" + run); b_id, b = account("rb" + run)
room = call("POST", "/_matrix/client/v3/createRoom", {"preset": "private_chat", "invite": [b_id]}, a)["room_id"]
path = "/_matrix/client/v3/rooms/" + urllib.parse.quote(room)
call("POST", path + "/join", {}, b)
version = call("GET", path + "/state/m.room.create", None, a).get("room_version")
since = call("GET", "/_matrix/client/v3/sync?timeout=0", None, b)["next_batch"]
sent = call("PUT", path + "/send/m.room.message/t1", {"msgtype": "m.text", "body": "to be deleted"}, a)["event_id"]
call("PUT", path + "/redact/" + urllib.parse.quote(sent) + "/t2", {}, a)
print("room version:", version)
r = call("GET", "/_matrix/client/v3/sync?timeout=1000&since=" + since, None, b)
for e in r["rooms"]["join"][room]["timeline"]["events"]:
    if e["type"] == "m.room.redaction":
        print("classic sync, redaction: top-level redacts =", e.get("redacts"), "| content =", json.dumps(e["content"]))
    else:
        print("classic sync,", e["type"], "content keys:", sorted(e["content"]), "| unsigned keys:", sorted(e.get("unsigned", {})))
body = {"conn_id": "c", "lists": {"all": {"ranges": [[0, 9]], "timeline_limit": 5, "required_state": []}}}
r = call("POST", "/_matrix/client/unstable/org.matrix.simplified_msc3575/sync?timeout=0", body, b)
for e in r["rooms"][room]["timeline"]:
    if e["type"] == "m.room.redaction":
        print("sliding sync, redaction: top-level redacts =", e.get("redacts"), "| content =", json.dumps(e["content"]))
    elif e["type"] == "m.room.message":
        print("sliding sync, the message: content keys:", sorted(e["content"]), "| unsigned keys:", sorted(e.get("unsigned", {})))
