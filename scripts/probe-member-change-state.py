#!/usr/bin/env python3
"""When someone is invited to a room, does a member who is syncing get that membership as state?

With lazily loaded members (`["m.room.member", "$LAZY"]`) a sliding sync answer carries the
membership of the people its timeline is about. matrix-rust-sdk takes a room's state from
`required_state` only, so a membership that comes in the timeline alone never reaches its
list of members.

    scripts/probe-member-change-state.py http://localhost:38008
"""
import json, sys, time, urllib.parse, urllib.request
BASE = sys.argv[1].rstrip("/")
def call(method, path, body=None, token=None):
    headers = {"Content-Type": "application/json"}
    if token: headers["Authorization"] = "Bearer " + token
    data = None if body is None else json.dumps(body).encode()
    req = urllib.request.Request(BASE + path, data=data, method=method, headers=headers)
    with urllib.request.urlopen(req, timeout=60) as r: return json.load(r)
def register(name):
    return call("POST", "/_matrix/client/v3/register", {"username": name, "password": "pw-" + name, "inhibit_login": True, "auth": {"type": "m.login.dummy"}})["user_id"]
def login(name):
    return call("POST", "/_matrix/client/v3/login", {"type": "m.login.password", "identifier": {"type": "m.id.user", "user": name}, "password": "pw-" + name})["access_token"]
run = hex(int(time.time() * 10))[2:]
a_id, b_id, c_id = register("a" + run), register("b" + run), register("c" + run)
a, b = login("a" + run), login("b" + run)
room = call("POST", "/_matrix/client/v3/createRoom", {"name": "Probe", "preset": "private_chat", "invite": [b_id]}, a)["room_id"]
path = "/_matrix/client/v3/rooms/" + urllib.parse.quote(room)
call("POST", path + "/join", {}, b)
SYNC = "/_matrix/client/unstable/org.matrix.simplified_msc3575/sync"
state = [["m.room.encryption", ""], ["m.room.member", "$LAZY"], ["m.room.member", "$ME"], ["m.room.name", ""], ["m.room.topic", ""], ["m.room.power_levels", ""], ["m.room.create", ""]]
body = {"conn_id": "room-list",
        "lists": {"all_rooms": {"ranges": [[0, 19]], "timeline_limit": 1, "required_state": state}},
        "room_subscriptions": {room: {"timeline_limit": 20, "required_state": state}}}
r = call("POST", SYNC + "?timeout=0", body, a)
pos = r["pos"]
def show(label, r):
    d = r.get("rooms", {}).get(room)
    if d is None:
        print(label, "room not in answer"); return
    print(label, "required_state:", [(e["type"], e.get("state_key"), e["content"].get("membership")) for e in d.get("required_state", [])])
    print(label, "timeline:", [(e["type"], e.get("state_key"), e["content"].get("membership")) for e in d.get("timeline", [])])
    print(label, "joined_count:", d.get("joined_count"), "invited_count:", d.get("invited_count"))
show("first", r)
call("POST", path + "/invite", {"user_id": c_id}, a)
for i in range(3):
    r = call("POST", SYNC + "?timeout=1500&pos=" + pos, body, a)
    pos = r["pos"]
    show(f"after invite {i}", r)
members = call("GET", path + "/members", None, a)
print("/members:", [(e["state_key"], e["content"]["membership"]) for e in members["chunk"]])
