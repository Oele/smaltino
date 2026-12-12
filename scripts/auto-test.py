#!/usr/bin/env python3
"""smaltino in Android Auto, tested through Google's desktop head unit (scripts/auto-dhu.py)
on the emulator `auto`, against the lab asaroton. docs/ANDROID-AUTO-LAB.md says more.

    scripts/auto-test.py [CASE…]        the cases named (a b c d), or all of them

    a   a message from someone else pops up on the car's screen
    b   "Play aloud" in the car reads it out, and Android Auto then marks it as read: the
        room is read on the server, and the notification is gone from the phone
    c   an answer spoken in the car arrives in the room (the head unit's microphone, fed
        spoken WAVs: "yes" to "reply?", then the answer; then "Send" on the car's screen)
    d   a message that comes seconds after an answer from the car, in that same
        conversation, still pops up: the one fault seen in a real car (2026-11-22)

Opt-in: it runs only where `auto` (emulator-5558, or AUTO_SERIAL) is up with Android Auto
on it, and says "skipped" and why otherwise (exit 0). The head unit is started where it is
not running. smaltino is put on `auto` where it is not there, from
android/app/build/outputs/apk/website/debug/app-website-debug.apk (scripts/build-android.sh --dev
--only x86_64) or the APK in SMALTINO_AUTO_APK, and signed in anew for each run as a new lab user;
the other party is a second lab user, through the server's API.

    AUTO_D_DELAY=SECONDS     how long after the answer (the tap on "Send") case d's message
                             is sent (default 4)

What the car shows is seen two ways: Android Auto's log on the phone (a heads-up
notification is a window it attaches, `CAR.WM.CW: HUN.onWindowAttached`; reading out is
`GH.Assistant.Controller: readMessage`), and the head unit's own screenshot, where the
heads-up's colours are looked for. Every step's screenshot, Android Auto's log of the run,
and on a failure the phone's screen and notifications, are kept in .lab/auto/run-TIME/.
"""
import importlib.util
import json
import os
import re
import secrets
import shlex
import subprocess
import sys
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
import xml.etree.ElementTree as ET

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SDK = os.environ.get("ANDROID_HOME", os.path.expanduser("~/android-sdk"))
ADB = os.path.join(SDK, "platform-tools", "adb")
SERIAL = os.environ.get("AUTO_SERIAL", "emulator-5558")
PACKAGE = "net.oele.smaltino"
GEARHEAD = "com.google.android.projection.gearhead"
APK = os.environ.get("SMALTINO_AUTO_APK", os.path.join(ROOT, "android/app/build/outputs/apk/website/debug/app-website-debug.apk"))
PATIENCE = float(os.environ.get("AUTO_PATIENCE", "30"))
D_DELAY = float(os.environ.get("AUTO_D_DELAY", "4"))
LAB = os.path.join(ROOT, ".lab", "auto")
RUN = os.path.join(LAB, "run-" + time.strftime("%Y%m%d-%H%M%S"))
VOICE = os.path.join(LAB, "voice")

_spec = importlib.util.spec_from_file_location("auto_dhu", os.path.join(ROOT, "scripts", "auto-dhu.py"))
dhu = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(dhu)
dhu.SERIAL = SERIAL

# Where things are on the car's screen (the head unit's default 800×480): the heads-up of a
# message lies across the top, its buttons "Play aloud", "Reply" and "Mute" in a row; the
# Assistant's card with an answer to send has "Send" low on the right.
PLAY_ALOUD = (145, 152)
SEND = (636, 350)


class Failed(Exception):
    pass


class Skipped(Exception):
    pass


def adb(*args, check=True, timeout=60):
    done = subprocess.run([ADB, "-s", SERIAL, *args], capture_output=True, timeout=timeout)
    if check and done.returncode != 0:
        raise Failed(f"adb {' '.join(args)}: {done.stderr.decode(errors='replace').strip()}")
    return done


def shell(command, timeout=60):
    return adb("shell", command, timeout=timeout, check=False).stdout.decode("utf-8", "replace")


def lab(*args):
    done = subprocess.run([os.path.join(ROOT, "scripts", "lab.sh"), *args], capture_output=True, text=True,
                          env=dict(os.environ, LAB_SERVER="asaroton"), cwd=ROOT, timeout=300)
    if done.returncode != 0:
        raise Failed(f"scripts/lab.sh {' '.join(args)}: {done.stderr.strip()}")
    return done.stdout.strip()


def wait(what, check, seconds=PATIENCE, every=0.5):
    until = time.monotonic() + seconds
    while True:
        found = check()
        if found:
            return found
        if time.monotonic() > until:
            raise Failed(f"{what}: not after {seconds:.0f} s")
        time.sleep(every)


# --- the server, as the other party and as a witness ---------------------------------------


class User:
    def __init__(self, base, name, password):
        self.base = base
        self.name = name
        self.password = password
        body = self.call("POST", "/_matrix/client/v3/register",
                         {"username": name, "password": password, "auth": {"type": "m.login.dummy"},
                          "initial_device_display_name": "auto-test"}, token=False)
        self.token = body["access_token"]
        self.user_id = body["user_id"]
        self.since = None

    def call(self, method, path, body=None, token=True, timeout=60):
        data = None if body is None else json.dumps(body).encode()
        request = urllib.request.Request(self.base + path, data=data, method=method)
        request.add_header("Content-Type", "application/json")
        if token:
            request.add_header("Authorization", f"Bearer {self.token}")
        try:
            with urllib.request.urlopen(request, timeout=timeout) as response:
                return json.loads(response.read() or b"{}")
        except urllib.error.HTTPError as e:
            raise Failed(f"{method} {path}: {e.code} {e.read().decode(errors='replace')[:300]}") from e

    def room_path(self, room, rest):
        return f"/_matrix/client/v3/rooms/{urllib.parse.quote(room, safe='')}{rest}"

    def send(self, room, text):
        txn = secrets.token_hex(8)
        body = self.call("PUT", self.room_path(room, f"/send/m.room.message/{txn}"), {"msgtype": "m.text", "body": text})
        return body["event_id"]

    def sync(self, timeout_ms=0):
        query = {"timeout": str(timeout_ms)}
        if self.since:
            query["since"] = self.since
        body = self.call("GET", "/_matrix/client/v3/sync?" + urllib.parse.urlencode(query), timeout=timeout_ms / 1000 + 30)
        self.since = body.get("next_batch")
        return body

    def said(self, room, sender):
        """What `sender` wrote in `room` lately, newest first."""
        body = self.call("GET", self.room_path(room, "/messages?dir=b&limit=20"))
        return [e["content"].get("body", "") for e in body.get("chunk", [])
                if e.get("type") == "m.room.message" and e.get("sender") == sender]

    def logout(self):
        self.call("POST", "/_matrix/client/v3/logout", {})


def read_by(witness, room, user_id, event_id, seconds=PATIENCE):
    """Whether `witness`'s sync shows `user_id`'s read receipt at `event_id` in `room`
    within `seconds`."""
    until = time.monotonic() + seconds
    while time.monotonic() < until:
        body = witness.sync(timeout_ms=3000)
        joined = body.get("rooms", {}).get("join", {}).get(room, {})
        for event in joined.get("ephemeral", {}).get("events", []):
            if event.get("type") != "m.receipt":
                continue
            for eid, kinds in event.get("content", {}).items():
                if user_id in kinds.get("m.read", {}) and eid == event_id:
                    return True
    return False


# --- the phone ------------------------------------------------------------------------------


class Node:
    def __init__(self, element, parent):
        a = element.attrib
        self.parent = parent
        self.cls = a.get("class", "").rsplit(".", 1)[-1]
        self.text = a.get("text", "")
        self.desc = a.get("content-desc", "")
        self.rid = a.get("resource-id", "").split(":id/", 1)[-1]
        self.clickable = a.get("clickable") == "true"
        x1, y1, x2, y2 = map(int, re.findall(r"-?\d+", a.get("bounds", "[0,0][0,0]")))
        self.box = (x1, y1, x2, y2)
        self.center = ((x1 + x2) // 2, (y1 + y2) // 2)

    def tappable(self):
        node = self
        while node is not None and not node.clickable:
            node = node.parent
        return node or self


def screen():
    """What the phone shows, as uiautomator tells it: its nodes in order."""
    for _ in range(5):
        xml = shell("uiautomator dump /sdcard/auto-ui.xml >/dev/null 2>&1; cat /sdcard/auto-ui.xml", timeout=40)
        if "<hierarchy" in xml:
            break
        time.sleep(0.5)
    else:
        return []
    nodes = []

    def add(element, parent):
        for child in element:
            if child.tag == "node":
                node = Node(child, parent)
                nodes.append(node)
                add(child, node)

    try:
        add(ET.fromstring(xml[xml.index("<hierarchy"):]), None)
    except ET.ParseError:
        return []
    return nodes


def find(nodes, words=None, cls=None, rid=None):
    for node in nodes:
        if words is not None and words not in (node.text, node.desc):
            continue
        if cls is not None and node.cls != cls:
            continue
        if rid is not None and node.rid != rid:
            continue
        return node
    return None


def tap(node):
    x, y = node.tappable().center
    adb("shell", "input", "tap", str(x), str(y))


def type_text(text):
    adb("shell", "input text " + shlex.quote(text.replace(" ", "%s")))


def notifications():
    """smaltino's notifications on the phone, as `dumpsys notification` tells them: one
    string for each, with its text."""
    out = shell("dumpsys notification --noredact", timeout=60)
    return [block for block in re.split(r"\n(?=\s*NotificationRecord\()", out) if f"pkg={PACKAGE}" in block]


def notified(text):
    return any(text in block for block in notifications())


def app_signed_in(server, name, password):
    """smaltino on the phone, new, signed in as NAME, allowed to notify, and sent to the
    background, as it is in a car: the phone in a pocket."""
    if adb("shell", "pm", "path", PACKAGE, check=False).returncode != 0:
        if not os.path.exists(APK):
            raise Skipped(f"smaltino is not on {SERIAL} and there is no APK at {APK} (scripts/build-android.sh --dev --only x86_64)")
        adb("install", "-r", "-t", APK, timeout=300)
    adb("shell", "pm", "clear", PACKAGE)
    adb("shell", "am", "start", "-W", "-n", f"{PACKAGE}/.MainActivity", timeout=60)
    wait("the sign-in form", lambda: len([n for n in screen() if n.cls == "EditText"]) >= 3, seconds=60)
    # Each field typed into until it holds what it should: a keyboard that comes up in the
    # middle of `input text` can swallow the end of it (a server address of
    # "http://localhos", once). The password field shows dots: only how many is compared.
    for i, value in enumerate((server, name, password)):
        for _ in range(3):
            field = [n for n in screen() if n.cls == "EditText"][i]
            if field.text == value or (i == 2 and len(field.text) == len(value)):
                break
            tap(field)
            time.sleep(0.5)
            adb("shell", "input", "keycombination", "KEYCODE_CTRL_LEFT", "KEYCODE_A")
            adb("shell", "input", "keyevent", "KEYCODE_DEL")
            type_text(value)
            time.sleep(0.5)
        else:
            keep("sign-in")
            raise Failed(f"the sign-in form's field {i + 1} does not take what is typed")
    adb("shell", "input", "keyevent", "KEYCODE_BACK")
    wait("the Sign in button", lambda: find(screen(), "Sign in"))
    tap(find(screen(), "Sign in"))
    # The room list offers notifications ("Turn on"), and Android then asks whether smaltino
    # may notify: yes. That also turns on "Stay connected", which keeps the app hearing from
    # the server in the background, as a phone without push needs (StayConnected.kt).
    try:
        wait("the offer of notifications on the room list", lambda: find(screen(), "Turn on"), seconds=90)
    except Failed:
        keep("signed-in")
        raise
    tap(find(screen(), "Turn on"))
    tap(wait("Android's question whether smaltino may notify", lambda: find(screen(), rid="permission_allow_button")))
    wait("smaltino staying connected", lambda: any("stays connected" in block for block in notifications()))
    adb("shell", "input", "keyevent", "KEYCODE_HOME")


def keep(stem):
    """The phone's screen and notifications, for whoever looks into a failure."""
    os.makedirs(RUN, exist_ok=True)
    path = os.path.join(RUN, f"phone-{stem}")
    with open(path + ".png", "wb") as file:
        file.write(adb("exec-out", "screencap", "-p", check=False).stdout)
    with open(path + ".notifications.txt", "w") as file:
        file.write("\n\n".join(notifications()))
    return path


# --- the car --------------------------------------------------------------------------------


class Car:
    """The head unit, and Android Auto's log on the phone as it comes (kept in RUN too)."""

    HEADS_UP = "CAR.WM.CW: HUN.onWindowAttached"
    READING = "GH.Assistant.Controller: readMessage("
    LISTENING = "GH.CarMicRecorder: Start new recording."
    VOICE_DONE = "GH.Assistant.Controller: onVoiceSessionEnd"
    FROM_US = f"GH.NotifMsgAppConn: Processing notification from package: {PACKAGE}"

    def __init__(self):
        os.makedirs(RUN, exist_ok=True)
        self.lines = []
        self.shots = 0
        adb("logcat", "-c", check=False)
        self.reader = subprocess.Popen([ADB, "-s", SERIAL, "logcat", "-v", "threadtime", "-s", "GH.*:I", "CAR.WM.CW:I",
                                        "GH.Assistant.Controller:I", "GH.CarMicRecorder:I", "GH.NotifMsgAppConn:I",
                                        "GH.MsgNotifParser:W", "GH.MsgStyleParser:W"],
                                       stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True, errors="replace")
        threading.Thread(target=self._read, daemon=True).start()
        dhu.send("day")

    def _read(self):
        with open(os.path.join(RUN, "android-auto.log"), "w") as log:
            for line in self.reader.stdout:
                self.lines.append(line)
                log.write(line)
                log.flush()

    def close(self):
        self.reader.terminate()

    def mark(self):
        return len(self.lines)

    def count(self, what, since):
        return sum(1 for line in self.lines[since:] if what in line)

    def wait_for(self, what, since, seconds, after=0):
        """Until the log has more than `after` lines with `what` since `since`; the number."""
        until = time.monotonic() + seconds
        while time.monotonic() < until:
            n = self.count(what, since)
            if n > after:
                return n
            time.sleep(0.2)
        return 0

    def shot(self, name):
        self.shots += 1
        return dhu.shot(os.path.join(RUN, f"car-{self.shots:02d}-{name}.png"))

    def tap(self, where):
        dhu.send(f"tap {where[0]} {where[1]}")

    def say(self, words):
        dhu.send(f"mic play {voice(words)}")

    def heads_up_shown(self, name):
        """A screenshot of the car while a message's heads-up is up (kept), or None when it
        does not come on the screen within some seconds."""
        for _ in range(6):
            path = self.shot(name)
            if heads_up_in(path):
                return path
            os.unlink(path)
            self.shots -= 1
            time.sleep(0.4)
        self.shot(f"{name}-not-seen")
        return None

    def at_rest(self, seconds=30):
        """Until the car shows no heads-up (or `seconds` have gone)."""
        path = os.path.join(RUN, "car-now.png")
        until = time.monotonic() + seconds
        while time.monotonic() < until:
            if not heads_up_in(dhu.shot(path)):
                break
            time.sleep(1)
        if os.path.exists(path):
            os.unlink(path)


def heads_up_in(path):
    """Whether the car's screen (a head unit screenshot, day mode) shows a message's
    heads-up: a dark band across the top, with the light blue "Play aloud" button low on its
    left and the dark "Reply" button beside it."""
    from PIL import Image, ImageStat
    image = Image.open(path).convert("RGB")

    def mean(box):
        return ImageStat.Stat(image.crop(box)).mean

    band, play, reply = mean((20, 20, 700, 110)), mean((40, 130, 250, 175)), mean((290, 130, 510, 175))
    return max(band) < 100 and play[2] > 200 and play[2] > play[0] + 25 and max(reply) < 120


def voice(words):
    """A WAV of `words` as the head unit's microphone takes it (16 kHz, mono), spoken by
    espeak; made once, kept in .lab/auto/voice/."""
    os.makedirs(VOICE, exist_ok=True)
    path = os.path.join(VOICE, re.sub(r"[^a-z0-9]+", "-", words.lower()).strip("-") + ".wav")
    if not os.path.exists(path):
        raw = path + ".raw.wav"
        subprocess.run(["espeak", "-s", "140", "-w", raw, words], check=True)
        # A little quiet before and after: the start of a recording, and its end, are not cut.
        subprocess.run(["ffmpeg", "-loglevel", "error", "-y", "-i", raw, "-af", "adelay=300|300,apad=pad_dur=0.7",
                        "-ar", "16000", "-ac", "1", "-sample_fmt", "s16", path], check=True)
        os.unlink(raw)
    return path


# --- the cases --------------------------------------------------------------------------------


class World:
    """Two new lab users in a conversation of two: ole, signed in to smaltino on the phone
    (and nowhere else), and pam, through the server's API, who writes to him."""

    def __init__(self):
        lab("start")
        self.url = lab("url")
        port = self.url.rsplit(":", 1)[1]
        adb("reverse", f"tcp:{port}", f"tcp:{port}")
        run = time.strftime("%H%M%S") + secrets.token_hex(2)
        self.ole = User(self.url, f"ole{run}", "ole-secret-1")
        self.pam = User(self.url, f"pam{run}", "pam-secret-1")
        self.pam.call("PUT", f"/_matrix/client/v3/profile/{urllib.parse.quote(self.pam.user_id)}/displayname",
                      {"displayname": "Pam"})
        self.room = self.pam.call("POST", "/_matrix/client/v3/createRoom",
                                  {"preset": "trusted_private_chat", "is_direct": True, "invite": [self.ole.user_id]})["room_id"]
        self.ole.call("POST", f"/_matrix/client/v3/join/{urllib.parse.quote(self.room, safe='')}", {})
        # The phone is ole's one device: this one, made by registering, goes.
        self.ole.logout()
        self.pam.sync()
        app_signed_in(self.url, self.ole.name, self.ole.password)
        self.count = 0
        self.answered_at = None

    def message(self, car, what):
        """A message from pam, and the heads-up it brings in the car (as Android Auto logs it,
        and on the car's screen): its event ID."""
        self.count += 1
        text = f"{what} ({self.count}) from Pam at {time.strftime('%H:%M:%S')}"
        mark = car.mark()
        event = self.pam.send(self.room, text)
        if not car.wait_for(Car.HEADS_UP, mark, 20):
            seen = "has" if notified(text) else "does not have"
            keep(f"no-heads-up-{self.count}")
            car.shot(f"no-heads-up-{self.count}")
            raise Failed(f"no heads-up in the car for “{text}” in 20 s (the phone {seen} its notification; Android Auto "
                         f"{'took' if car.count(Car.FROM_US, mark) else 'did not take'} a notification of smaltino's)")
        if not car.heads_up_shown(f"heads-up-{self.count}"):
            raise Failed(f"Android Auto put up a heads-up for “{text}”, but the car's screen does not show it")
        return event

    def settle(self, car):
        """The car back at rest: no Assistant, no heads-up."""
        time.sleep(1)
        car.at_rest()


def case_a(world, car):
    world.message(car, "Hello")
    world.settle(car)


def case_b(world, car):
    event = world.message(car, "Read me")
    mark = car.mark()
    car.tap(PLAY_ALOUD)
    if not car.wait_for(Car.READING, mark, 10):
        raise Failed("“Play aloud” on the heads-up did not start reading the message out")
    car.shot("reading")
    if not read_by(world.pam, world.room, world.ole.user_id, event, seconds=45):
        keep("not-read")
        raise Failed("read out in the car, the message was not marked as read on the server")
    wait("the notification gone from the phone once read", lambda: not notified("Read me"), seconds=15)
    # Then the Assistant asks whether to answer: no.
    if car.wait_for(Car.LISTENING, mark, 30):
        time.sleep(0.8)
        car.say("no")
    car.wait_for(Car.VOICE_DONE, mark, 30)
    world.settle(car)


def answer_from_car(world, car, words="see you at five"):
    """A message read out in the car and answered there by voice, as in a car: "Play aloud",
    "yes" to the question whether to answer, the answer, then "Send" on the car's screen.
    Returns when the answer is in the room, and when "Send" was touched. Speech on a
    recording is not always taken: up to three tries, each with a message of its own."""
    problems = []
    for attempt in range(3):
        world.message(car, "Answer me")
        before = len(world.pam.said(world.room, world.ole.user_id))
        mark = car.mark()
        car.tap(PLAY_ALOUD)
        steps = (("the question whether to answer", "yes"), ("the question what to answer", words), ("the question whether to send", None))
        for n, (what, say) in enumerate(steps, start=1):
            if not car.wait_for(Car.LISTENING, mark, 40, after=n - 1):
                problems.append(f"try {attempt + 1}: the Assistant did not get to {what}")
                car.shot(f"try-{attempt + 1}-no-{n}")
                break
            time.sleep(0.8)
            if say:
                car.say(say)
        else:
            car.shot("send")
            car.tap(SEND)
            sent = time.monotonic()
            try:
                def answered():
                    now = world.pam.said(world.room, world.ole.user_id)
                    return now if len(now) > before else None
                said = wait("the answer in the room", answered, seconds=30)
                print(f"  (the car sent “{said[0]}”)")
                return sent
            except Failed as e:
                problems.append(f"try {attempt + 1}: {e}")
        car.wait_for(Car.VOICE_DONE, mark, 30)
        world.settle(car)
    raise Failed("no answer from the car arrived: " + "; ".join(problems))


def case_c(world, car):
    world.answered_at = answer_from_car(world, car)


def case_d(world, car):
    if world.answered_at is None or time.monotonic() - world.answered_at > 5:
        world.answered_at = answer_from_car(world, car)
    time.sleep(max(0.0, world.answered_at + D_DELAY - time.monotonic()))
    after = time.monotonic() - world.answered_at
    try:
        world.message(car, "Right after your answer")
    except Failed as e:
        # As in the car: then a minute later.
        time.sleep(60)
        try:
            world.message(car, "A minute later")
            later = "a message a minute later did pop up"
        except Failed:
            later = "a message a minute later did not pop up either"
        raise Failed(f"{after:.1f} s after the answer: {e}; {later}")
    print(f"  (d's message came {after:.1f} s after the tap on Send)")
    world.settle(car)


CASES = {"a": case_a, "b": case_b, "c": case_c, "d": case_d}


def main(argv):
    cases = argv or ["a", "b", "c", "d"]
    if any(case not in CASES for case in cases):
        print(__doc__.strip().split("\n\n")[1], file=sys.stderr)
        return 2
    try:
        if not dhu.device_up():
            raise Skipped(f"{SERIAL} (the emulator auto) is not up: scripts/android-emulators.sh start auto")
        # (The system image has a stub of it, which the real one replaces.)
        version = re.search(r"versionName=(\S+)", shell(f"dumpsys package {GEARHEAD} | grep versionName"))
        if not version or "stub" in version.group(1):
            raise Skipped(f"Android Auto is not on {SERIAL}: docs/ANDROID-AUTO-LAB.md, set-up")
    except Skipped as e:
        print(f"auto-test: skipped: {e}")
        return 0
    if not dhu.running():
        dhu.start()
    elif not dhu.connected():
        raise Failed("the head unit runs but is not connected: scripts/auto-dhu.py stop, then start")
    os.makedirs(RUN, exist_ok=True)
    print(f"auto-test: Android Auto {version.group(1)} on {SERIAL}; what it saw goes to {os.path.relpath(RUN, ROOT)}/")
    car = Car()
    failed = 0
    try:
        world = World()
        print(f"auto-test: {world.ole.user_id} on the phone, {world.pam.user_id} writing to him")
        for case in cases:
            began = time.monotonic()
            try:
                CASES[case](world, car)
                print(f"auto-test {case}: passed in {time.monotonic() - began:.0f} s")
            except Failed as e:
                failed += 1
                print(f"auto-test {case}: FAILED: {e}")
                world.settle(car)
    finally:
        car.close()
    return 1 if failed else 0


if __name__ == "__main__":
    try:
        sys.exit(main(sys.argv[1:]))
    except Skipped as e:
        print(f"auto-test: skipped: {e}")
        sys.exit(0)
    except (Failed, dhu.Failed) as e:
        print(f"auto-test: FAILED: {e}", file=sys.stderr)
        sys.exit(1)
