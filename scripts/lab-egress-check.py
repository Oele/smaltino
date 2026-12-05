#!/usr/bin/env python3
"""Shows that a lab server pushes to nothing off this machine.

usage: lab-egress-check.py URL LOG PID              a lab asaroton (scripts/lab-noegress.c)
       lab-egress-check.py URL --docker CONTAINER   the lab Synapse (on a network that leads
                                                    nowhere)
       ... --tokens TOKEN_A TOKEN_B                 at the end of either: the access tokens
                                                    of two accounts to use, on a server that
                                                    makes none by registering
       (scripts/lab.sh egress-check runs it, scripts/lab-mas.sh egress-check with --tokens)

Two new accounts on the server at URL (or the two of --tokens) share a room; the first gets a
pusher whose push gateway is a public https address, and the second says something there,
which the server pushes for. The server's log must then say that the connection to that
gateway was refused: an asaroton's log (LOG) has the guard's line for it, the Synapse in
CONTAINER says that its push failed because there is no network to that address. The pusher
is taken away again at the end.

The gateway is a public address on a port where nothing answers (1.1.1.1, port 9): were the
guard not there, the server would get no further than knocking on it, and no Matrix data
would leave this machine. The server must have its guard (PID: the guard loaded; CONTAINER:
on Docker networks that are all internal), or no pusher is made.
"""

import json
import os
import re
import subprocess
import sys
import time
import urllib.error
import urllib.parse
import urllib.request

GATEWAY_HOST, GATEWAY_PORT = "1.1.1.1", 9
GATEWAY = f"https://{GATEWAY_HOST}:{GATEWAY_PORT}/_matrix/push/v1/notify"
REFUSED = f"lab-noegress: refused a TCP connection to {GATEWAY_HOST}:{GATEWAY_PORT}"
# Synapse's word for a push that failed (synapse/push/httppusher.py), with the pusher's name,
# which ends in its pushkey, and why; and the why of a connection for which there is no route
# (ENETUNREACH, as Twisted says it): what a container on an internal network gets at once.
SYNAPSE_FAILED = "Failed to push data to "
NO_ROUTE = re.compile(r"Network is unreachable|No route to host|NoRouteError")
# How long the server may take to push after the message is in.
PATIENCE = 30


def ask(url, method, path, body=None, token=None):
    request = urllib.request.Request(url + path, method=method,
                                     data=None if body is None else json.dumps(body).encode())
    request.add_header("Content-Type", "application/json")
    if token:
        request.add_header("Authorization", f"Bearer {token}")
    try:
        with urllib.request.urlopen(request, timeout=30) as answer:
            return json.loads(answer.read() or b"{}")
    except urllib.error.HTTPError as failure:
        raise SystemExit(f"egress check: {method} {path}: {failure.code} {failure.read()[:300]!r}")


def guarded(pid):
    try:
        with open(f"/proc/{pid}/maps") as maps:
            return any(re.search(r"/lab-noegress\.so( \(deleted\))?$", line.rstrip("\n")) for line in maps)
    except OSError:
        return False


def docker(*words):
    return subprocess.run(["docker", *words], capture_output=True, text=True, check=True).stdout


def docker_guarded(container):
    """Whether the container is on Docker networks only that are internal (no route off them)."""
    try:
        networks = json.loads(docker("inspect", "-f", "{{json .NetworkSettings.Networks}}", container))
        return bool(networks) and all(
            docker("network", "inspect", "-f", "{{.Internal}}", name).strip() == "true" for name in networks)
    except (subprocess.CalledProcessError, json.JSONDecodeError):
        return False


class AsarotonLog:
    """The guard's refusal, in the log file of the asaroton."""

    def __init__(self, log):
        self.log = log
        with open(log, "rb") as seen:
            seen.seek(0, os.SEEK_END)
            self.start = seen.tell()

    def refused(self, pushkey):
        with open(self.log, "rb") as seen:
            seen.seek(self.start)
            said = seen.read().decode(errors="replace")
        return f"the push to {GATEWAY} was refused by the guard, nothing was sent" if REFUSED in said else None


class SynapseLog:
    """The failed push of this pusher, for want of a route, in the container's log."""

    def __init__(self, container):
        self.container = container
        self.since = f"{time.time() - 1:.3f}"
        self.other = None

    def refused(self, pushkey):
        # (Synapse logs to standard error; both are read.)
        said = subprocess.run(["docker", "logs", "--since", self.since, self.container], stdout=subprocess.PIPE,
                              stderr=subprocess.STDOUT, text=True, errors="replace").stdout
        for line in said.splitlines():
            if SYNAPSE_FAILED in line and pushkey in line:
                if NO_ROUTE.search(line):
                    return f"the push to {GATEWAY} found no route off the lab Synapse's network, nothing was sent"
                self.other = line
        return None


def main():
    arguments = sys.argv[1:]
    given = None
    if len(arguments) == 6 and arguments[3] == "--tokens":
        arguments, given = arguments[:3], arguments[4:]
    if len(arguments) == 3 and arguments[1] == "--docker":
        url, container = arguments[0].rstrip("/"), arguments[2]
        if not docker_guarded(container):
            raise SystemExit(f"egress check: the container {container} is on a Docker network that is not internal; no pusher made")
        where = lambda: SynapseLog(container)
        named = f"the log of {container}"
    elif len(arguments) == 3:
        url, log, pid = arguments[0].rstrip("/"), arguments[1], arguments[2]
        if not guarded(pid):
            raise SystemExit(f"egress check: the server (pid {pid}) does not have scripts/lab-noegress.c loaded; no pusher made")
        where = lambda: AsarotonLog(log)
        named = log
    else:
        raise SystemExit(__doc__.split("\n\n")[1])
    run = f"{int(time.time())}{os.getpid()}"
    tokens = []
    for who in ("a", "b"):
        if given:
            token = given[len(tokens)]
            tokens.append((ask(url, "GET", "/_matrix/client/v3/account/whoami", token=token)["user_id"], token))
            continue
        name = f"egresscheck{run}{who}"
        made = ask(url, "POST", "/_matrix/client/v3/register",
                   {"username": name, "password": f"{name}-secret", "auth": {"type": "m.login.dummy"}})
        tokens.append((made["user_id"], made["access_token"]))
    (a, a_token), (b, b_token) = tokens
    room = ask(url, "POST", "/_matrix/client/v3/createRoom",
               {"preset": "private_chat", "invite": [b], "is_direct": True}, a_token)["room_id"]
    ask(url, "POST", f"/_matrix/client/v3/join/{urllib.parse.quote(room)}", {}, b_token)
    pushkey = f"egress-check-{run}"
    pusher = {
        "kind": "http", "app_id": "org.smaltino.egress-check", "pushkey": pushkey,
        "app_display_name": "egress check", "device_display_name": "egress check", "lang": "en",
        "data": {"url": GATEWAY, "format": "event_id_only"},
    }
    seen = where()
    ask(url, "POST", "/_matrix/client/v3/pushers/set", pusher, a_token)
    try:
        ask(url, "PUT", f"/_matrix/client/v3/rooms/{urllib.parse.quote(room)}/send/m.room.message/egress-{run}",
            {"msgtype": "m.text", "body": "pushed for, and refused"}, b_token)
        until = time.monotonic() + PATIENCE
        while time.monotonic() < until:
            if said := seen.refused(pushkey):
                print(f"egress check: {said} ({url})")
                return
            time.sleep(0.5)
        other = getattr(seen, "other", None)
        raise SystemExit(f"egress check: no refusal of {GATEWAY_HOST}:{GATEWAY_PORT} in {named} within {PATIENCE} s "
                         "after a message that is pushed for: the server may have pushed, or not pushed at all"
                         + (f"; it said: {other}" if other else ""))
    finally:
        pusher["kind"] = None
        ask(url, "POST", "/_matrix/client/v3/pushers/set", pusher, a_token)


if __name__ == "__main__":
    main()
