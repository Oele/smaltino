#!/usr/bin/env python3
"""A reverse proxy for the lab homeservers that makes requests go wrong on purpose.

usage: lab-proxy.py UPSTREAM_URL [PORT] [--follow-stdin] [--lab=SERVER]

Listens on 127.0.0.1 (on PORT, or on a free port when that is 0 or left out), prints its own
URL as the first line of stdout and passes every request on to UPSTREAM_URL. A test signs
its clients in through the proxy and tells it, under /_proxy/ on the same port, what to do
with which requests. An ordering that otherwise shows up once in dozens of runs then happens
on every run. `Proxy` in crates/smaltino-core/tests/common/mod.rs wraps all of this for tests.
With --follow-stdin the proxy exits when its standard input closes, so that a test that
dies takes its proxy along.

With LAB_PROXY_SLOW_MS=N in its environment (a test program's, which its proxies inherit),
a connection that has carried an answer takes its next request only N milliseconds later.
A request that goes on a connection used before reaches the homeserver late, one on a new
connection does not: requests sent side by side can arrive in another order than they were
sent, as over a slow network. For finding what in the apps or their tests counts on a quick
answer or on that order; no test sets it.

A rule says which requests it is about and what happens to them:

    POST /_proxy/rules  {"action": "hold", "method": "POST", "path": "/keys/query$",
                         "token": "...", "body": "...", "response": "...", "times": 1}
    answers {"id": 3}

    method    the request method
    path      a regular expression, searched for in the path with its query string
    token     the access token (the `Authorization: Bearer` value): it names one device
    body      a regular expression, searched for in the request body
    response  a regular expression, searched for in what the homeserver answered
    times     the rule is applied to this many requests and is spent after that

Each of these is optional, and a rule without any is about every request. Of several rules
that match, the one added first is applied. The actions:

    hold   the homeserver answers; the client gets the answer when the rule is released
    delay  the same, let go after "seconds"
    stall  the request waits at the proxy and goes on to the homeserver when the rule is
           released: the client has asked, the server does not know yet

A hold or a stall with "seconds" ends by itself after that long, unless it is released first.
    drop   the homeserver answers, and the client's connection is closed instead: the
           server did it, the client never heard
    fail   the request does not reach the homeserver and the connection is closed: offline.
           A request that is with the homeserver at that moment, such as a long poll, is
           cut off as well
    answer the request does not reach the homeserver, and the client gets the rule's "json"
           for an answer (with its "status", 200 if none is given): what a homeserver
           would say that the lab's cannot be made to, such as the preview of a page
    strip  the client gets the answer without one member of its JSON, named by the keys
           that lead to it, as in "member": ["extensions", "e2ee", "device_lists"]: the
           server knew, the client was not told
    set    the client gets the answer with one member of its JSON, named as for strip, set
           to the rule's "json" (added where it is not there): what a homeserver would say
           that the lab's does not, such as "member": ["capabilities", "m.preview_url"],
           "json": {"enabled": false}

With a "status" in the rule, drop and fail answer with that HTTP status instead of closing
the connection, with the rule's "json" for a body where it has one: a "json" that is no
object with an "errcode" is what a proxy before the homeserver says, such as a 504 when its
own time was up while the homeserver goes on. hold, delay, drop, strip and set are decided
when the homeserver has answered, so they also catch a long poll that was under way when the
rule was added.

With "wait": true, an answer or a fail keeps the request at the proxy until the rule is
released (or its "seconds" are up), as a stall does, and only then answers or cuts it off:
an answer that comes late, such as a broken download that arrives after a retry.

    GET    /_proxy/rules      the rules, with how often each was applied ("hits") and how
                              many requests it keeps waiting at the moment ("holding")
    DELETE /_proxy/rules/3    takes a rule out and lets go of what it holds
    DELETE /_proxy/rules      the same for every rule
    POST   /_proxy/release    {"rule": 3} lets go of what that rule holds now, {} of
                              everything held; the rules stay and hold what comes next
    POST   /_proxy/log        the requests so far, oldest first. The body may select them
                              the way a rule does (method, path, token, body, response)
                              and with "since", which leaves out entries up to that id;
                              with "bodies": true each entry has its request's "body" too,
                              as text
    GET    /_proxy/story      every request so far as one short line of text, for a person to
                              read after a failed test: no bodies and no tokens, the devices
                              numbered by when they came
    GET    /_proxy/tile/Z/X/Y.png  a map tile for the apps' tests (always the same small
                              picture, kept for a week as OpenStreetMap's are): tests never
                              ask OpenStreetMap, whose rules forbid tiles fetched by machines
    POST   /_proxy/lab        {"restart": ["restart-server", "kill"]} runs scripts/lab.sh with
                              those words, for the lab server named with --lab=SERVER, and
                              answers when it is done: for a test on a device, which cannot
                              run anything on this machine. Refused without --lab.
    POST   /_proxy/admin      {"do": "suspend", "user": "@ann:smalt.lab"} has the lab server's
                              admin (--lab) suspend, unsuspend, lock or unlock that account
                              (scripts/lab-admin.py), and answers when it is done: for a test
                              on a device, which cannot be the lab's admin itself
    GET    /_proxy/mail?to=ADDRESS  the newest mail the lab server (--lab) sent to that
                              address, as text (quoted-printable undone); 404 while there is
                              none, 501 where the lab server sends no mail: for a test on a
                              device, which cannot read this machine's files (lab.sh mail)

A log entry looks like this:

    {"id": 12, "method": "PUT", "path": "/_matrix/client/v3/rooms/...", "token": "...",
     "agent": "smaltino/dev (desktop)",  the User-Agent it came with, null for none
     "at": 1830,         milliseconds after the proxy started
     "state": "done",    or "upstream" (waiting for the homeserver), "held" (kept waiting
                         by a hold, delay or stall), "gone" (the client hung up first)
     "upstream": 200,    what the homeserver answered, null if it has not or was not asked
     "status": 200,      what the client got: null so far, 0 for a closed connection
     "ms": 14,           how long the client waited
     "rule": 3, "fault": "drop"}    the rule applied to it, if any
"""
import http.client
import quopri
import json
import os
import re
import select
import socket
import subprocess
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlsplit

CONTROL = "/_proxy/"
# Longer than any long poll a client asks for.
UPSTREAM_TIMEOUT = 120
# How often a request that waits for the homeserver looks whether it is to fail meanwhile.
RECHECK = 0.05
# How long a connection rests after an answer (LAB_PROXY_SLOW_MS), in seconds.
SLOW = int(os.environ.get("LAB_PROXY_SLOW_MS") or 0) / 1000
# Headers that are about one connection, not about the request or the answer. Host is set
# anew for the homeserver. Accept-Encoding is left out so that answers arrive uncompressed
# and a rule can read them.
PER_CONNECTION = {
    "connection", "keep-alive", "proxy-connection", "transfer-encoding", "upgrade", "te",
    "trailer", "content-length", "host", "accept-encoding",
}
MATCHERS = ("method", "path", "token", "body", "response")
ACTIONS = ("hold", "delay", "stall", "drop", "fail", "strip", "set", "answer")
# The two answers in which a homeserver says where it lives; see `own_address`.
NAMES_HOMESERVER = re.compile(r"^/\.well-known/matrix/client|^/_matrix/client/[^/]+/login$")

# For `story`: what is worth telling of an answer.
KIND = re.compile(rb'"type": ?"([a-z][\w.]+)"')
DEVICES_CHANGED = re.compile(rb'"device_lists": ?\{[^}]*?"changed": ?\[([^\]]*)\]')
SIGNATURE = re.compile(rb'"ed25519:[^"]+": ?"[^"]{80,}"')

lock = threading.Lock()  # guards everything below
rules = []
log = []
next_rule_id = 1
started = time.monotonic()


class ClientGone(Exception):
    """The client closed its connection while the homeserver was still working."""


def compiled(spec):
    """A rule or a log query as received, with its regular expressions compiled."""
    rule = {key: spec[key] for key in MATCHERS if spec.get(key) is not None}
    if "path" in rule:
        rule["path"] = re.compile(rule["path"])
    for key in ("body", "response"):
        if key in rule:
            rule[key] = re.compile(rule[key].encode())
    return rule


def matches(rule, entry, answer=None):
    """Whether a rule (or a log query) is about this request. Call with the lock held."""
    if "method" in rule and rule["method"] != entry["method"]:
        return False
    if "path" in rule and not rule["path"].search(entry["path"]):
        return False
    if "token" in rule and rule["token"] != entry["token"]:
        return False
    if "body" in rule and not rule["body"].search(entry["body"]):
        return False
    if "response" in rule and not (answer is not None and rule["response"].search(answer)):
        return False
    return True


def pick(entry, actions, answer=None):
    """The first rule with one of these actions that applies to the request, now used once."""
    with lock:
        for rule in rules:
            spent = rule["times"] is not None and rule["hits"] >= rule["times"]
            if rule["action"] in actions and not spent and matches(rule, entry, answer):
                rule["hits"] += 1
                entry.update(rule=rule["id"], fault=rule["action"])
                return rule
    return None


def let_go(rule_id=None):
    """Releases what one rule keeps waiting, or what all do. Call with the lock held."""
    for entry in log:
        if entry["state"] == "held" and rule_id in (None, entry["rule"]):
            entry["gate"].set()


def public(entry, body=False):
    hidden = ("body", "answer", "gate")
    shown = {key: value for key, value in entry.items() if key not in hidden}
    if body:
        shown["body"] = entry["body"].decode("utf-8", "replace")
    return shown


def without(data, member):
    """A JSON answer with one member taken out; untouched if it is not there."""
    try:
        answer = json.loads(data)
        inside = answer
        for key in member[:-1]:
            inside = inside[key]
        del inside[member[-1]]
        return json.dumps(answer).encode()
    except (ValueError, KeyError, TypeError, IndexError):
        return data


def with_member(data, member, value):
    """A JSON answer with one member set to `value`, added where it is not there; untouched
    if what leads to it is not there."""
    try:
        answer = json.loads(data)
        inside = answer
        for key in member[:-1]:
            inside = inside[key]
        inside[member[-1]] = value
        return json.dumps(answer).encode()
    except (ValueError, KeyError, TypeError, IndexError):
        return data


def told(entry):
    """What an answer said, as far as it explains what a client did next: which kinds of event
    a sync brought and whose devices changed, and how many signatures the keys came with."""
    answer = entry.get("answer") or b""
    if "/sync" in entry["path"]:
        kinds = sorted({kind.decode() for kind in KIND.findall(answer)})
        changed = DEVICES_CHANGED.search(answer)
        users = changed.group(1).decode().count('"') // 2 if changed else 0
        return " ".join(kinds + [f"(devices of {users} changed)"] if users else kinds)
    if entry["path"].endswith("/keys/query"):
        return f"{len(SIGNATURE.findall(answer))} signatures"
    return ""


def story():
    """The log as text, a line for each request. Call with the lock held."""
    devices, lines = {}, []
    for entry in log:
        token = entry["token"]
        who = f"device {devices.setdefault(token, len(devices) + 1)}" if token else "-"
        took = "" if entry["ms"] is None else f"{entry['ms']} ms"
        path = entry["path"].split("?")[0].removeprefix("/_matrix/client")
        rule = f" [rule {entry['rule']}: {entry['fault']}]" if entry["rule"] else ""
        lines.append(
            f"{entry['at']:>7} {who:<9} {entry['state']:<8} {entry['status'] or '':<3} "
            f"{took:>8}  {entry['method']} {path}{rule}  {told(entry)}".rstrip()
        )
    return "\n".join(lines) + "\n"


def run_lab(*words):
    """Keep the request bound to the URL this proxy forwards to."""
    script = os.path.join(os.path.dirname(os.path.abspath(__file__)), "lab.sh")
    return subprocess.run(
        [script, "--proxy-url", UPSTREAM.geturl().rstrip("/"), *words],
        env={**os.environ, "LAB_SERVER": LAB}, capture_output=True, text=True,
    )


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"  # clients keep their connections open
    # An answer is written in two pieces; without this the second can wait 40 ms.
    disable_nagle_algorithm = True

    def log_message(self, format, *args):
        pass

    def answer(self, status, headers, data):
        self.send_response_only(status)
        for name, value in headers:
            if name.lower() not in PER_CONNECTION:
                self.send_header(name, value)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def answer_json(self, status, value):
        self.answer(status, [("Content-Type", "application/json")], json.dumps(value).encode())

    def tile(self):
        """A map tile for the tests: the same small picture for every one."""
        here = os.path.dirname(os.path.abspath(__file__))
        with open(os.path.join(here, "..", "tests", "fixtures", "picture.png"), "rb") as file:
            picture = file.read()
        self.send_response(200)
        self.send_header("Content-Type", "image/png")
        self.send_header("Content-Length", str(len(picture)))
        self.send_header("Cache-Control", "max-age=604800")
        self.end_headers()
        self.wfile.write(picture)

    def read_body(self):
        return self.rfile.read(int(self.headers.get("Content-Length") or 0))

    def handle_any(self):
        if self.path.startswith(CONTROL):
            self.control()
        elif "Transfer-Encoding" in self.headers:
            # No client here sends a body in chunks; say so instead of guessing.
            self.answer_json(411, {"errcode": "M_UNKNOWN", "error": "lab proxy: send a length"})
        else:
            self.proxy()

    do_GET = do_POST = do_PUT = do_DELETE = do_PATCH = do_OPTIONS = handle_any

    # --- the control interface ---------------------------------------------------------

    def control(self):
        global next_rule_id
        what = self.path[len(CONTROL):].strip("/")
        body = self.read_body()
        if what == "lab" and self.command == "POST":
            return self.lab(body)
        if what == "admin" and self.command == "POST":
            return self.admin(body)
        if what.startswith("tile/") and self.command == "GET":
            return self.tile()
        if what.startswith("mail") and self.command == "GET":
            return self.mail()
        if what == "story" and self.command == "GET":
            with lock:
                text = story()
            return self.answer(200, [("Content-Type", "text/plain; charset=utf-8")], text.encode())
        try:
            spec = json.loads(body) if body else {}
            with lock:
                if what == "rules" and self.command == "POST":
                    if spec.get("action") not in ACTIONS:
                        raise ValueError("action must be one of " + ", ".join(ACTIONS))
                    if spec["action"] == "delay" and not spec.get("seconds"):
                        raise ValueError("a delay needs seconds")
                    rule = compiled(spec)
                    rule.update(
                        id=next_rule_id, action=spec["action"], times=spec.get("times"),
                        seconds=float(spec.get("seconds", 0)), status=spec.get("status"),
                        member=list(spec.get("member", [])), hits=0, json=spec.get("json"),
                        wait=bool(spec.get("wait")),
                    )
                    next_rule_id += 1
                    rules.append(rule)
                    result = {"id": rule["id"]}
                elif what == "rules" and self.command == "GET":
                    result = [
                        {
                            "id": rule["id"], "action": rule["action"], "hits": rule["hits"],
                            "holding": sum(
                                entry["state"] == "held" and entry["rule"] == rule["id"]
                                for entry in log
                            ),
                        }
                        for rule in rules
                    ]
                elif what.startswith("rules") and self.command == "DELETE":
                    only = int(what[len("rules/"):]) if "/" in what else None
                    rules[:] = [rule for rule in rules if only not in (None, rule["id"])]
                    let_go(only)
                    result = {}
                elif what == "release" and self.command == "POST":
                    let_go(spec.get("rule"))
                    result = {}
                elif what == "log":
                    query, since = compiled(spec), spec.get("since", 0)
                    result = [
                        public(entry, bool(spec.get("bodies")))
                        for entry in log
                        if entry["id"] > since and matches(query, entry, entry.get("answer"))
                    ]
                else:
                    raise ValueError(f"no such control call: {self.command} {self.path}")
        except (ValueError, KeyError, TypeError, AttributeError, re.error) as error:
            self.answer_json(400, {"error": str(error)})
            return
        self.answer_json(200, result)

    # --- passing a request on ----------------------------------------------------------

    def proxy(self):
        authorization = self.headers.get("Authorization", "")
        entry = {
            "method": self.command,
            "path": self.path,
            "token": authorization[7:] if authorization.startswith("Bearer ") else None,
            "agent": self.headers.get("User-Agent"),
            "body": self.read_body(),
            "at": round((time.monotonic() - started) * 1000),
            "state": "upstream", "upstream": None, "status": None, "ms": None,
            "rule": None, "fault": None, "answer": None,
        }
        with lock:
            entry["id"] = len(log) + 1
            log.append(entry)
        arrived = time.monotonic()

        def finish(state, status):
            waited = round((time.monotonic() - arrived) * 1000)
            with lock:
                entry.update(state=state, status=status, ms=waited)
            if SLOW:
                time.sleep(SLOW)

        try:
            rule = pick(entry, ("fail", "stall", "answer"))
            if rule and rule["wait"] and rule["action"] in ("answer", "fail"):
                self.keep_waiting(entry, rule)
            if rule and rule["action"] == "answer":
                self.answer_json(rule["status"] or 200, rule["json"])
                finish("done", rule["status"] or 200)
                return
            if rule and rule["action"] == "stall":
                self.keep_waiting(entry, rule)
                with lock:
                    entry["state"] = "upstream"
                rule = None
            if not rule:
                answer = self.forward(entry)
                if isinstance(answer, dict):
                    rule = answer
                else:
                    status, headers, data = answer
                    if NAMES_HOMESERVER.search(self.path) and status == 200:
                        data = self.own_address(data)
                    with lock:
                        entry.update(upstream=status, answer=data)
                    rule = pick(entry, ("hold", "delay", "drop", "fail", "strip", "set"), data)
            if rule and rule["action"] in ("hold", "delay"):
                self.keep_waiting(entry, rule)
            elif rule and rule["action"] == "strip":
                data = without(data, rule["member"])
            elif rule and rule["action"] == "set":
                data = with_member(data, rule["member"], rule["json"])
            elif rule and rule["status"]:
                said = {"errcode": "M_UNKNOWN", "error": "lab proxy"} if rule["json"] is None else rule["json"]
                self.answer_json(rule["status"], said)
                finish("done", rule["status"])
                return
            elif rule:
                # Closing without a word: the client sees its connection break.
                self.close_connection = True
                finish("done", 0)
                return
            self.answer(status, headers, data)
            finish("done", status)
        except ClientGone:
            self.close_connection = True
            finish("gone", None)
        except OSError as error:
            # The homeserver is not there, or the client left while its answer was written.
            self.close_connection = True
            finish("gone", None)
            print(f"lab proxy: {self.command} {self.path}: {error}", file=sys.stderr)

    def keep_waiting(self, entry, rule):
        """Returns when the rule is released or taken out, or when its "seconds" are up."""
        with lock:
            entry.update(state="held", gate=threading.Event())
            # The rule may have been taken out between the pick and here.
            if not any(rule is other for other in rules):
                entry["gate"].set()
        entry["gate"].wait(rule["seconds"] or None)

    def own_address(self, data):
        """A homeserver names its own address in `/.well-known/matrix/client` and, some of
        them, when a client signs in. A client that reads it goes there from then on: around
        the proxy. So the proxy's address, as the client knows it, takes that place."""
        try:
            answer = json.loads(data)
            named = answer.get("well_known", answer)  # signing in wraps it in this
            named["m.homeserver"]["base_url"] = "http://" + self.headers["Host"]
            return json.dumps(answer).encode()
        except (ValueError, KeyError, TypeError, AttributeError):
            return data

    def forward(self, entry):
        """Asks the homeserver and returns its answer as (status, headers, body), or the
        `fail` rule that cut the request off while the homeserver was working on it."""
        upstream = http.client.HTTPConnection(
            UPSTREAM.hostname, UPSTREAM.port, timeout=UPSTREAM_TIMEOUT
        )
        try:
            upstream.connect()
            upstream.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
            upstream.putrequest(self.command, self.path, skip_accept_encoding=True)
            for name, value in self.headers.items():
                if name.lower() not in PER_CONNECTION:
                    upstream.putheader(name, value)
            upstream.putheader("Content-Length", str(len(entry["body"])))
            upstream.endheaders(entry["body"])
            # Wait for the homeserver, and meanwhile notice a client that gives up (a
            # homeserver would notice too) and a rule that says the network is gone.
            watched = [upstream.sock, self.connection]
            deadline = time.monotonic() + UPSTREAM_TIMEOUT
            while True:
                readable, _, _ = select.select(watched, [], [], RECHECK)
                if upstream.sock in readable:
                    break
                if self.connection in readable:
                    if not self.connection.recv(1, socket.MSG_PEEK):
                        raise ClientGone
                    watched = [upstream.sock]  # a next request already; it waits its turn
                rule = pick(entry, ("fail",))
                if rule:
                    return rule
                if time.monotonic() > deadline:
                    raise TimeoutError("the homeserver did not answer")
            response = upstream.getresponse()
            return response.status, response.getheaders(), response.read()
        finally:
            upstream.close()


    def lab(self, body):
        """Runs scripts/lab.sh restart-...: outside the lock, as a restart takes seconds."""
        if not LAB:
            return self.answer_json(403, {"error": "lab proxy: started without --lab"})
        try:
            words = json.loads(body)["restart"]
            if not (isinstance(words, list) and words and all(isinstance(w, str) for w in words)):
                raise ValueError("restart is a list of words")
            if words[0] != "restart-server":
                raise ValueError("only restart-server")
        except (ValueError, KeyError, TypeError) as e:
            return self.answer_json(400, {"error": f"lab proxy: {e}"})
        done = run_lab(*words)
        self.answer_json(200 if done.returncode == 0 else 500, {"status": done.returncode, "output": done.stdout + done.stderr})


    def admin(self, body):
        """Runs scripts/lab-admin.py for the lab server (--lab): outside the lock."""
        if not LAB:
            return self.answer_json(403, {"error": "lab proxy: started without --lab"})
        try:
            spec = json.loads(body)
            what, user = spec["do"], spec["user"]
            if what not in ("suspend", "unsuspend", "lock", "unlock") or not isinstance(user, str):
                raise ValueError("do is suspend, unsuspend, lock or unlock; user a user ID")
        except (ValueError, KeyError, TypeError) as e:
            return self.answer_json(400, {"error": f"lab proxy: {e}"})
        done = subprocess.run(
            [sys.executable, os.path.join(os.path.dirname(os.path.abspath(__file__)), "lab-admin.py"), what, user],
            env={**os.environ, "LAB_SERVER": LAB, "SMALTINO_LAB_URL": UPSTREAM.geturl()},
            capture_output=True, text=True,
        )
        self.answer_json(200 if done.returncode == 0 else 500, {"status": done.returncode, "output": done.stdout + done.stderr})


    def mail(self):
        """The newest mail to an address, from the lab server's mail folder."""
        if not LAB:
            return self.answer_json(403, {"error": "lab proxy: started without --lab"})
        to = parse_qs(urlsplit(self.path).query).get("to", [""])[0]
        done = run_lab("mail")
        if done.returncode:
            return self.answer_json(500, {"error": f"lab proxy: cannot locate mail for {LAB}"})
        folder = done.stdout.strip()
        if not folder:
            return self.answer_json(501, {"error": f"lab proxy: the lab {LAB} sends no mail"})
        found = None
        if to and folder and os.path.isdir(folder):
            for name in sorted(os.listdir(folder), reverse=True):
                with open(os.path.join(folder, name), "rb") as kept:
                    text = kept.read()
                if f"To: {to}".encode() in text.splitlines():
                    found = quopri.decodestring(text).decode("utf-8", "replace")
                    break
        if found is None:
            return self.answer_json(404, {"error": f"lab proxy: no mail to {to}"})
        data = found.encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/plain; charset=utf-8")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)


# The lab server that /_proxy/lab restarts (--lab=SERVER); none without it.
LAB = None


class Server(ThreadingHTTPServer):
    daemon_threads = True
    # Tests open many connections at once.
    request_queue_size = 128


if __name__ == "__main__":
    arguments = [a for a in sys.argv[1:] if not a.startswith("--")]
    if not arguments:
        sys.exit(__doc__.split("\n\n")[1])
    UPSTREAM = urlsplit(arguments[0])
    LAB = next((a.split("=", 1)[1] for a in sys.argv if a.startswith("--lab=")), None)
    server = Server(("127.0.0.1", int(arguments[1]) if len(arguments) > 1 else 0), Handler)
    print(f"http://127.0.0.1:{server.server_address[1]}", flush=True)
    if "--follow-stdin" in sys.argv:

        def follow():
            sys.stdin.buffer.read()  # returns when the other end closes
            os._exit(0)

        threading.Thread(target=follow, daemon=True).start()
    server.serve_forever()
