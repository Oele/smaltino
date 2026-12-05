#!/usr/bin/env python3
"""Element X calls the iOS app: an iOS UI test on the Mac's simulator, and Element X on this
desktop's emulator ex2 driven by scripts/ex-peer.py, against the lab asaroton. docs/EXPEER.md.

    scripts/ex-peer-ios.py [CLASS/TEST]     default ElementXTests/testElementXGivesUpWhileTheAppIsAway

Element X is signed in to an account of its own, new with every run. The two sides meet in
the lab server's room #expeer:SERVER, made here where it is not there, and say there how far
they are, a line each:

    expeer ready @ex:server MS COPY
                                   Element X waits for a test to call (MS: when, since 1970),
                                   one of the checkout whose copy on the Mac is COPY
    ios ready !room @me            the test made the conversation, invited Element X, and the
                                   app is signed in
    expeer calling !room           Element X took the invitation and calls
    ios rung !room                 the app rings
    expeer gave up !room           Element X gave up the call
    ios done !room                 the test is through
    expeer done CODE               this run is over (CODE: how scripts/ios.sh test ended)

The iOS run is started the way any is (scripts/ios.sh test asaroton, one test), after the
Mac has room for it: at most one other checkout's run of tests there, and no upload or nightly
run. Not between 00:15 and 04:00, and not started after 23:30. What it said is in
.lab/expeer/ios-test.log; scripts/ios.sh forget clears this checkout's things off the Mac
afterwards.
"""
import fcntl
import json
import os
import re
import secrets
import subprocess
import sys
import time
import urllib.error
import urllib.parse
import urllib.request

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LAB = os.path.join(ROOT, ".lab", "expeer")
PEER = os.path.join(ROOT, "scripts", "ex-peer.py")
TEST = sys.argv[1] if len(sys.argv) > 1 else "ElementXTests/testElementXGivesUpWhileTheAppIsAway"


def say(*words):
    print(time.strftime("%H:%M:%S"), *words, flush=True)


def lab_url():
    return subprocess.run([os.path.join(ROOT, "scripts", "lab.sh"), "url"], capture_output=True, text=True,
                          env={**os.environ, "LAB_SERVER": "asaroton"}, check=True).stdout.strip()


def api(url, method, path, body=None, token=None):
    request = urllib.request.Request(url + path, method=method, data=None if body is None else json.dumps(body).encode(),
                                     headers={"Content-Type": "application/json", **({"Authorization": "Bearer " + token} if token else {})})
    try:
        with urllib.request.urlopen(request, timeout=30) as answer:
            return answer.status, json.load(answer)
    except urllib.error.HTTPError as error:
        return error.code, json.loads(error.read() or b"{}")


def register(url, name, password, signed_in):
    status, answer = api(url, "POST", "/_matrix/client/v3/register", {
        "username": name, "password": password, "inhibit_login": not signed_in, "auth": {"type": "m.login.dummy"}})
    if status != 200:
        raise SystemExit(f"register {name}: {status} {answer}")
    return answer


def peer(*args):
    say("element x:", *args)
    done = subprocess.run([PEER, *args], capture_output=True, text=True)
    out = (done.stdout + done.stderr).strip()
    say("  ->", out)
    if done.returncode != 0:
        raise RuntimeError(f"ex-peer {' '.join(args)}: {out}")
    return done.stdout.strip()


class Meeting:
    """The room #expeer:SERVER, as the conductor (an account of this script's) sees it."""

    def __init__(self, url, server):
        self.url = url
        name = f"expeerhost{secrets.token_hex(4)}"
        self.token = register(url, name, secrets.token_hex(12), True)["access_token"]
        self.me = f"@{name}:{server}"
        alias = urllib.parse.quote(f"#expeer:{server}")
        status, found = api(url, "GET", f"/_matrix/client/v3/directory/room/{alias}")
        if status == 200:
            self.room = found["room_id"]
            api(url, "POST", f"/_matrix/client/v3/join/{alias}", {}, self.token)
        else:
            status, made = api(url, "POST", "/_matrix/client/v3/createRoom", {
                "name": "Element X meets the iOS tests", "preset": "public_chat", "visibility": "private",
                "room_alias_name": "expeer"}, self.token)
            if status != 200:
                raise SystemExit(f"the meeting room: {status} {made}")
            self.room = made["room_id"]
        self.seen = set()

    def say(self, words):
        say("meeting <", words)
        room = urllib.parse.quote(self.room)
        api(self.url, "PUT", f"/_matrix/client/v3/rooms/{room}/send/m.room.message/{secrets.token_hex(8)}",
            {"msgtype": "m.text", "body": words}, self.token)

    def news(self):
        """What others said since the last look, oldest first."""
        room = urllib.parse.quote(self.room)
        status, page = api(self.url, "GET", f"/_matrix/client/v3/rooms/{room}/messages?dir=b&limit=30", token=self.token)
        new = []
        for event in reversed(page.get("chunk", []) if status == 200 else []):
            if event.get("type") != "m.room.message" or event["event_id"] in self.seen:
                continue
            self.seen.add(event["event_id"])
            if event["sender"] != self.me:
                new.append(event["content"].get("body", ""))
        return new


def mac_has_room():
    """At most one other checkout's tests on the Mac, and no upload or nightly run there."""
    def pids(pattern):
        done = subprocess.run(["pgrep", "-f", pattern], capture_output=True, text=True)
        return [p for p in done.stdout.split() if p]
    if pids(r"^bash [^ ]*scripts/publish-ios[.]sh") or pids(r"^bash [^ ]*scripts/ios-nightly[.]sh"):
        return False
    places = set()
    for pid in pids(r"^bash [^ ]*scripts/ios[.]sh test"):
        try:
            places.add(os.readlink(f"/proc/{pid}/cwd"))
        except OSError:
            pass
    return len(places) <= 1


def may_start():
    now = time.localtime()
    minutes = now.tm_hour * 60 + now.tm_min
    return 4 * 60 <= minutes < 23 * 60 + 30


def checkout():
    """The name of this checkout's copy on the Mac, as scripts/ios.sh makes it: the test
    finds it in the path of its screenshots, and takes up only an Element X that names it."""
    tree = os.environ.get("SMALTINO_IOS_TREE")
    if tree is None:
        def git(*args):
            return subprocess.run(["git", *args], cwd=ROOT, capture_output=True, text=True, check=True).stdout.strip()
        beside = git("rev-parse", "--absolute-git-dir") != os.path.realpath(os.path.join(ROOT, git("rev-parse", "--git-common-dir")))
        name = os.path.basename(ROOT)
        name = name[len("agent-"):] if name.startswith("agent-") else name
        tree = re.sub(r"[^A-Za-z0-9]", "", name)[:8] if beside else ""
    return "smaltino" + (f"-{tree}" if tree else "")


def run_ios(log):
    env = {**os.environ, "SMALTINO_IOS_TEST": TEST}
    return subprocess.Popen([os.path.join(ROOT, "scripts", "ios.sh"), "test", "asaroton"], cwd=ROOT, env=env,
                            stdout=log, stderr=subprocess.STDOUT)


def main():
    os.makedirs(LAB, exist_ok=True)
    url = lab_url()
    subprocess.run([os.path.join(ROOT, "scripts", "lab.sh"), "start"], check=True, stdout=subprocess.DEVNULL,
                   env={**os.environ, "LAB_SERVER": "asaroton"})
    peer("setup")
    peer("install")
    run = secrets.token_hex(3)
    name, password = f"exios{run}", f"ex{secrets.token_hex(6)}"
    ex_id = register(url, name, password, False)["user_id"]
    server = ex_id.split(":", 1)[1]
    peer("login", url, name, password)
    meeting = Meeting(url, server)
    meeting.news()  # (what was said before this run is not for it)
    copy = checkout()

    while True:
        if not may_start():
            raise SystemExit("not now: no iOS run is started between 23:30 and 04:00")
        if mac_has_room():
            break
        say("waiting for room on the Mac")
        time.sleep(30)

    status = 1
    for attempt in (1, 2):
        meeting.say(f"expeer ready {ex_id} {int(time.time() * 1000)} {copy}")
        with open(os.path.join(LAB, "ios-test.log"), "w") as log:
            ios = run_ios(log)
            room = None
            ready_said = time.monotonic()
            while ios.poll() is None:
                # (The build on the Mac can take longer than the test believes a word: said
                # again while nobody has taken it up.)
                if room is None and time.monotonic() - ready_said > 300:
                    meeting.say(f"expeer ready {ex_id} {int(time.time() * 1000)} {copy}")
                    ready_said = time.monotonic()
                for line in meeting.news():
                    say("meeting >", line)
                    words = line.split()
                    try:
                        if line.startswith("ios ready ") and room is None and len(words) >= 4:
                            room = words[2]
                            peer("open-dm", words[3])
                            peer("call")
                            meeting.say(f"expeer calling {room}")
                        elif line == f"ios rung {room}":
                            time.sleep(2)
                            peer("cancel")
                            meeting.say(f"expeer gave up {room}")
                    except RuntimeError as failure:
                        say("element x failed:", failure)
                time.sleep(1)
            status = ios.returncode
        with open(os.path.join(LAB, "ios-test.log")) as log:
            said = log.read()
        if attempt == 1 and status != 0 and "has been modified since the module file" in said:
            say("a stale module on the Mac: its build cleared, once more")
            subprocess.run([os.path.join(ROOT, "scripts", "ios.sh"), "mac", "rm", "-rf", "ios/build"], cwd=ROOT)
            continue
        break
    meeting.say(f"expeer done {status}")
    try:
        peer("home")
    except RuntimeError:
        pass
    # What the test said of a failure is in the results on the Mac, which `forget` takes
    # away: kept here first, its failure messages said below.
    results = subprocess.run([os.path.join(ROOT, "scripts", "ios.sh"), "mac", "xcrun", "xcresulttool", "get", "test-results",
                              "tests", "--path", "ios/build/results-asaroton.xcresult"], cwd=ROOT, capture_output=True, text=True)
    with open(os.path.join(LAB, "ios-results.json"), "w") as kept:
        kept.write(results.stdout)
    failures = []
    try:
        def walk(node):
            if node.get("nodeType") == "Failure Message":
                failures.append(node.get("name", ""))
            for child in node.get("children", []):
                walk(child)
        for node in json.loads(results.stdout).get("testNodes", []):
            walk(node)
    except ValueError:
        pass
    subprocess.run([os.path.join(ROOT, "scripts", "ios.sh"), "forget"], cwd=ROOT)
    for failure in failures:
        say("failed:", failure)
    say(f"scripts/ios.sh test ended with {status}; what it said: {os.path.join(LAB, 'ios-test.log')}")
    for line in said.splitlines():
        if re.search(r"error:|failed|passed|skipped|Test Case", line):
            print("  ", line[:300])
    return status


if __name__ == "__main__":
    # ex2 is ours for the run, as for scripts/ex-peer-tests.sh: its lock of
    # scripts/test-android.sh, which keeps the app's tests and the other script off it.
    with open(os.path.join(ROOT, ".lab", "test-android-emulator-5556.lock"), "w") as held:
        fcntl.flock(held, fcntl.LOCK_EX)
        sys.exit(main())
