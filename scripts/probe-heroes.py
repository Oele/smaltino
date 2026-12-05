#!/usr/bin/env python3
"""What does a fresh device learn about an unnamed two-person room from its first sliding sync?"""
import json, sys, time, urllib.parse, urllib.request

BASE = sys.argv[1].rstrip("/")

def call(method, path, body=None, token=None):
    headers = {"Content-Type": "application/json"}
    if token:
        headers["Authorization"] = "Bearer " + token
    data = None if body is None else json.dumps(body).encode()
    request = urllib.request.Request(BASE + path, data=data, method=method, headers=headers)
    with urllib.request.urlopen(request, timeout=60) as response:
        return json.load(response)

def register(name):
    return call("POST", "/_matrix/client/v3/register", {"username": name, "password": "pw-" + name, "inhibit_login": True, "auth": {"type": "m.login.dummy"}})["user_id"]

def login(name):
    return call("POST", "/_matrix/client/v3/login", {"type": "m.login.password", "identifier": {"type": "m.id.user", "user": name}, "password": "pw-" + name})

run = hex(int(time.time() * 10))[2:]
a_id, b_id = register("a" + run), register("b" + run)
a, b = login("a" + run), login("b" + run)
room = call("POST", "/_matrix/client/v3/createRoom", {"preset": "trusted_private_chat", "is_direct": True, "invite": [b_id]}, a["access_token"])["room_id"]
path = "/_matrix/client/v3/rooms/" + urllib.parse.quote(room)
call("POST", path + "/join", {}, b["access_token"])
call("PUT", path + "/send/m.room.message/t1", {"msgtype": "m.text", "body": "hello"}, a["access_token"])

fresh = login("a" + run)
body = {
    "conn_id": "room-list",
    "lists": {"all_rooms": {"ranges": [[0, 19]], "timeline_limit": 1, "required_state": [["m.room.encryption", ""], ["m.room.member", "$LAZY"], ["m.room.member", "$ME"], ["m.room.name", ""], ["m.room.create", ""]]}},
}
r = call("POST", "/_matrix/client/unstable/org.matrix.simplified_msc3575/sync?timeout=0", body, fresh["access_token"])
data = r["rooms"][room]
print("name:", data.get("name"))
print("heroes:", json.dumps(data.get("heroes")))
print("joined_count:", data.get("joined_count"), "invited_count:", data.get("invited_count"), "is_dm:", data.get("is_dm"))
print("required_state:", [(e["type"], e.get("state_key")) for e in data.get("required_state", [])])
print("timeline:", [(e["type"], e.get("sender")) for e in data.get("timeline", [])])
