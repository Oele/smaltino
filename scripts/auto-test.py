#!/usr/bin/env python3
"""smaltino in Android Auto, tested through Google's desktop head unit (scripts/auto-dhu.py)
on the emulator `auto`, against a lab server. docs/ANDROID-AUTO-LAB.md says more.

    scripts/auto-test.py [CASE…]        the cases named (a b c d e g h i r), or all of them

    a   a message from someone else pops up on the car's screen
    b   "Play aloud" in the car reads it out, and Android Auto then marks it as read: the
        room is read on the server, and the notification is gone from the phone
    c   an answer spoken in the car arrives in the room (the head unit's microphone, fed
        spoken WAVs: "yes" to "reply?", then the answer; then "Send" on the car's screen)
    d   a message that comes seconds after an answer from the car, in that same
        conversation, still pops up: the one fault seen in a real car (2026-11-22)
    e   with "Show in notifications: Name only", the car is told who wrote and "New
        message", never the words: it pops up, reads that out, and marks it as read
    g   a group of three: three messages from two people are one conversation in the car
        (the room's name, the messages in order), read out together, and an answer from
        the car goes to that room
    h   read on another device: the notification goes from the phone; what the car's
        notification list does then is said (Android Auto keeps it there: see the doc)
    i   an answer from the car that the server refuses (a room where ole may not write):
        the phone says "Your answer was not sent"; what the car shows is said
    r   "Reply" on the heads-up: Android Auto starts a reply; whether the Assistant then
        listens is said (in this lab it does not: see the doc)

Opt-in: it runs only where `auto` (emulator-5558, or AUTO_SERIAL) is up with Android Auto
on it, and says "skipped" and why otherwise (exit 0). The head unit is started where it is
not running, and Android Auto's head unit server with it. smaltino is put on `auto` anew for
each run (`install -r`, so that what is tested is the build at hand), from
android/app/build/outputs/apk/website/debug/app-website-debug.apk (scripts/build-android.sh --dev
--only x86_64) or the APK in SMALTINO_AUTO_APK, and signed in anew as a new lab user; the other
parties are more lab users, through the server's API.

    LAB_SERVER=asaroton|synapse  the lab server (scripts/lab.sh) the run is against (asaroton)
    AUTO_LIGHT=day|night     the car's screen in day or night mode (day)
    AUTO_D_DELAY=SECONDS     how long after the answer (the tap on "Send") case d's message
                             is sent (default 4)

What the car shows is seen three ways: Android Auto's log on the phone (a heads-up
notification is a window it attaches, `CAR.WM.CW: HUN.onWindowAttached`; reading out is
`GH.Assistant.Controller: readMessage`), the head unit's own screenshots, in which the
buttons to touch are found by their colours (not at fixed places), and what the car says,
recorded from this machine's sound output where the head unit plays it (as seconds of
sound: no words are made of it). Every step's screenshot, Android Auto's log of the run,
the recordings, and on a failure the phone's screen and notifications, are kept in
.lab/auto/run-TIME-SERVER/. At the end, Android Auto's complaints about smaltino's
notifications (its parser's warnings) are matched to the notifications that drew them: one
drawn by a message's notification fails the run.
"""
import contextlib
import datetime
import importlib.util
import io
import json
import os
import re
import secrets
import shlex
import shutil
import subprocess
import sys
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
import wave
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
SERVER = os.environ.get("LAB_SERVER", "asaroton")
LIGHT = os.environ.get("AUTO_LIGHT", "day")
LAB = os.path.join(ROOT, ".lab", "auto")
RUN = os.path.join(LAB, f"run-{time.strftime('%Y%m%d-%H%M%S')}-{SERVER}" + ("" if LIGHT == "day" else f"-{LIGHT}"))
VOICE = os.path.join(LAB, "voice")
# (The sound server, for the recordings, also from a unit that was not given it.)
os.environ.setdefault("XDG_RUNTIME_DIR", f"/run/user/{os.getuid()}")

_spec = importlib.util.spec_from_file_location("auto_dhu", os.path.join(ROOT, "scripts", "auto-dhu.py"))
dhu = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(dhu)
dhu.SERIAL = SERIAL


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
                          env=dict(os.environ, LAB_SERVER=SERVER), cwd=ROOT, timeout=300)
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

    @classmethod
    def login(cls, base, name, password, device):
        """Another device of an existing user, signed in through the API."""
        user = cls.__new__(cls)
        user.base, user.name, user.password, user.since = base, name, password, None
        body = user.call("POST", "/_matrix/client/v3/login",
                         {"type": "m.login.password", "identifier": {"type": "m.id.user", "user": name},
                          "password": password, "initial_device_display_name": device}, token=False)
        user.token, user.user_id = body["access_token"], body["user_id"]
        return user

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
    install()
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


def install():
    """The build at hand on the phone, over whatever was there: a run that found smaltino
    already there once tested the build of weeks before."""
    if not os.path.exists(APK):
        raise Skipped(f"no APK to test at {APK} (scripts/build-android.sh --dev --only x86_64, or SMALTINO_AUTO_APK)")
    done = adb("install", "-r", "-t", APK, timeout=300, check=False)
    said = (done.stdout + done.stderr).decode(errors="replace")
    if done.returncode != 0 and "INSTALL_FAILED_UPDATE_INCOMPATIBLE" in said:
        # Signed by another key than the one there (another machine's debug key): out with it.
        adb("uninstall", PACKAGE, timeout=120)
        done = adb("install", "-t", APK, timeout=300, check=False)
        said = (done.stdout + done.stderr).decode(errors="replace")
    if done.returncode != 0:
        raise Failed(f"installing {APK}: {said.strip()[-300:]}")
    print(f"auto-test: smaltino from {os.path.relpath(APK, ROOT)} ({time.strftime('%Y-%m-%d %H:%M', time.localtime(os.path.getmtime(APK)))}) put on {SERIAL}")


def keep(stem):
    """The phone's screen and notifications, for whoever looks into a failure."""
    os.makedirs(RUN, exist_ok=True)
    path = os.path.join(RUN, f"phone-{stem}")
    with open(path + ".png", "wb") as file:
        file.write(adb("exec-out", "screencap", "-p", check=False).stdout)
    with open(path + ".notifications.txt", "w") as file:
        file.write("\n\n".join(notifications()))
    return path


def notifications_show(choice, says):
    """smaltino's "Show in notifications" set to `choice` ("Everything", "Name only" or
    "Nothing") as a person does it: the room list's Account, its Settings, the choice, which
    then `says` what it means; then the phone goes back to the home screen."""
    adb("shell", "am", "start", "-W", "-n", f"{PACKAGE}/.MainActivity", timeout=60)
    tap(wait("the room list's Account", lambda: find(screen(), "Account")))
    tap(wait("the account's Settings", lambda: find(screen(), "Settings")))
    tap(wait(f"“{choice}” in Show in notifications", lambda: find(screen(), choice)))
    wait(f"“{choice}” chosen", lambda: find(screen(), says), seconds=10)
    adb("shell", "input", "keyevent", "KEYCODE_HOME")


def room_notification(words):
    """smaltino's notification on the phone that has `words` in it (dumpsys's account of it), or None."""
    return next((block for block in notifications() if words in block), None)


def senders(block):
    """Who wrote each message of a MessagingStyle notification, in its order."""
    return re.findall(r"sender=([^,}\]]+)", block)


# --- the car --------------------------------------------------------------------------------


class Car:
    """The head unit, and Android Auto's log on the phone as it comes (kept in RUN too)."""

    HEADS_UP = "CAR.WM.CW: HUN.onWindowAttached"
    READING = "GH.Assistant.Controller: readMessage("
    REPLYING = "GH.Assistant.Controller: directReplyMessage("
    LISTENING = "GH.CarMicRecorder: Start new recording."
    VOICE_DONE = "GH.Assistant.Controller: onVoiceSessionEnd"
    OPENED_MIC = "Event: ASSISTANT_TO_GEARHEAD_OPEN_MICROPHONE"
    FROM_US = f"GH.NotifMsgAppConn: Processing notification from package: {PACKAGE}"

    def __init__(self):
        os.makedirs(RUN, exist_ok=True)
        self.lines = []
        self.shots = 0
        self.began = time.time()
        adb("logcat", "-c", check=False)
        self.reader = subprocess.Popen([ADB, "-s", SERIAL, "logcat", "-v", "threadtime", "-s", "CAR.WM.CW:I",
                                        "GH.Assistant.Controller:I", "GH.CarMicRecorder:I", "GH.NotifMsgAppConn:I",
                                        "GH.AssistantUtils:I", "GH.MsgNotifParser:W", "GH.MsgStyleParser:W"],
                                       stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True, errors="replace")
        threading.Thread(target=self._read, daemon=True).start()
        dhu.send(LIGHT)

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

    def first(self, what, since):
        return next((line for line in self.lines[since:] if what in line), None)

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
        """The buttons of a message's heads-up on the car's screen ({"play": (x, y),
        "reply": (x, y)}), with its screenshot kept; or None when none comes on the screen
        within some seconds.

        Only buttons that stay put between two screenshots count. A heads-up can come as a
        small card in the column on the right, with two round buttons, and widen a second
        later into the bar across the top with "Play aloud", "Reply" and "Mute". Where the
        small card's play button was, the wide one has "Mute": a touch at that moment mutes
        the conversation in Android Auto, which then pops up nothing more of it."""
        seen = None
        for _ in range(10):
            path = self.shot(name)
            buttons = heads_up_in(path)
            if buttons and buttons_near(buttons, seen):
                return buttons
            seen = buttons
            os.unlink(path)
            self.shots -= 1
            time.sleep(0.3)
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

    def corner(self):
        """Where the notification list opens and closes: the right end of the car's rail
        along the bottom (the clock), wherever the screen's size puts it."""
        path = os.path.join(RUN, "car-now.png")
        height, width = pixels(dhu.shot(path)).shape[:2]
        os.unlink(path)
        return (width - 40, height - 40)

    def list_shot(self, name):
        """The car's notification list, opened, seen (its screenshot kept) and closed again."""
        where = self.corner()
        self.tap(where)
        time.sleep(1.5)
        path = self.shot(name)
        self.tap(where)
        time.sleep(1)
        return path

    def record(self, name):
        """What the car says from now on, recorded: the head unit plays it on this machine's
        default sound output, whose monitor is recorded into RUN/NAME.wav. Returns what
        stops it, which says how many seconds of it were sound (None where nothing can be
        recorded here)."""
        sink = ""
        if shutil.which("parec") and shutil.which("pactl"):
            sink = subprocess.run(["pactl", "get-default-sink"], capture_output=True, text=True).stdout.strip()
        if not sink:
            return lambda: None
        path = os.path.join(RUN, f"{name}.wav")
        recorder = subprocess.Popen(["parec", "-d", f"{sink}.monitor", "--format=s16le", "--rate=16000", "--channels=1",
                                     "--file-format=wav", path], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

        def stop():
            recorder.terminate()
            try:
                recorder.wait(10)
            except subprocess.TimeoutExpired:
                recorder.kill()
            return sound_in(path)
        return stop


def buttons_near(these, those):
    """Whether two findings of a heads-up's buttons are the same places, give or take the
    few pixels a card moves at the end of its sliding in."""
    return bool(these and those) and all(
        abs(these[k][0] - those[k][0]) <= 8 and abs(these[k][1] - those[k][1]) <= 8 for k in these)


def sound_in(path):
    """How many seconds of a recording are sound rather than quiet (in 50 ms steps)."""
    import numpy
    try:
        with wave.open(path) as recording:
            rate = recording.getframerate()
            samples = numpy.frombuffer(recording.readframes(recording.getnframes()), dtype=numpy.int16).astype(float)
    except (OSError, EOFError, wave.Error):
        return None
    step = int(rate * 0.05)
    steps = len(samples) // step
    if not steps:
        return 0.0
    loudness = numpy.sqrt((samples[:steps * step].reshape(steps, step) ** 2).mean(axis=1))
    return round(float((loudness > 300).sum()) * 0.05, 2)


# Where things are on the car's screen: found in the head unit's screenshot, not at places
# fixed for one size of screen. Android Auto lays a heads-up out across the top of the car's
# screen, its buttons in a row: the first, "Play aloud", filled in its light blue, then
# "Reply" and "Mute", grey on the dark card. The Assistant's card with an answer to send has
# "Send" filled in that blue too. The same in day and night mode (2026-12-20).


def pixels(path):
    import numpy
    from PIL import Image
    with Image.open(path) as image:
        return numpy.asarray(image.convert("RGB")).astype(int)


def filled_buttons(px):
    """Android Auto's filled (light blue) buttons on the car's screen, as boxes (left, top,
    right, bottom), the largest first. Small things in that blue (a count, a hint's edge)
    are left out."""
    from scipy import ndimage
    r, g, b = px[..., 0], px[..., 1], px[..., 2]
    blue = (b > 225) & (r > 160) & (b - r > 30) & (g >= r - 5) & (b - g > 20)
    labels, _ = ndimage.label(blue)
    height, width = blue.shape
    found = []
    for i, (ys, xs) in enumerate(ndimage.find_objects(labels), start=1):
        w, h = xs.stop - xs.start, ys.stop - ys.start
        if w >= width * 0.12 and h >= height * 0.06 and (labels[ys, xs] == i).sum() > 0.6 * w * h:
            found.append((xs.start, ys.start, xs.stop, ys.stop))
    return sorted(found, key=lambda box: -(box[2] - box[0]) * (box[3] - box[1]))


def row_of(px, box):
    """The buttons in the row of the button `box`, left to right, as (left, right); and the
    colour of what is behind them."""
    x1, y1, x2, y2 = box
    behind = px[max(0, y1 - 6), x1 + 10]
    band = px[y1 + 4:y2 - 4]
    differs = (abs(band - behind).sum(axis=2) > 24).mean(axis=0) > 0.6
    runs, start = [], None
    for x, on in enumerate(list(differs) + [False]):
        if on and start is None:
            start = x
        elif not on and start is not None:
            if x - start > (x2 - x1) * 0.5:
                runs.append((start, x))
            start = None
    return runs, behind


def heads_up_in(path):
    """Where the buttons of a message's heads-up are on the car's screen ({"play": (x, y),
    "reply": (x, y)}), or None when it shows none: a filled button in the upper part of the
    screen, first in a row of buttons on a dark card."""
    px = pixels(path)
    for box in filled_buttons(px):
        if box[3] > px.shape[0] * 0.6:
            continue
        runs, behind = row_of(px, box)
        if max(behind) < 90 and len(runs) >= 2 and abs(runs[0][0] - box[0]) <= 8:
            y = (box[1] + box[3]) // 2
            return {"play": ((box[0] + box[2]) // 2, y), "reply": ((runs[1][0] + runs[1][1]) // 2, y)}
    return None


def send_in(path):
    """Where "Send" is on the Assistant's card with an answer to send, or None: the lowest
    filled button on a dark card."""
    px = pixels(path)
    found = [box for box in filled_buttons(px) if max(row_of(px, box)[1]) < 90]
    if not found:
        return None
    box = max(found, key=lambda box: box[3])
    return ((box[0] + box[2]) // 2, (box[1] + box[3]) // 2)


def newest_in_list(path):
    """The line under the name of the newest conversation in the car's notification list (a
    piece of its screenshot: the last message's words), or None when the list is empty. The
    list's cards each have a row of wide grey buttons ("Play aloud", "Reply"); the line is
    above the first row, right of the picture, left of the count."""
    import numpy
    from scipy import ndimage
    px = pixels(path)
    height, width = px.shape[:2]
    grey = abs(px - numpy.array([57, 63, 59])).sum(axis=2) < 18
    labels, _ = ndimage.label(grey)
    rows = [(ys.start, xs.start) for ys, xs in ndimage.find_objects(labels)
            if xs.stop - xs.start >= width * 0.22 and ys.stop - ys.start >= height * 0.08]
    if not rows:
        return None
    top, left = min(rows)
    return px[max(0, top - 56):max(1, top - 22), left + 80:int(width * 0.8)]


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
    """New lab users: ole, signed in to smaltino on the phone (and nowhere else), and pam,
    through the server's API, who writes to him in a conversation of two; with quinn, a group
    of three ("Weekend plans"), and pam's "Notices", where ole may read but not write."""

    def __init__(self):
        lab("start")
        self.url = lab("url")
        port = self.url.rsplit(":", 1)[1]
        adb("reverse", f"tcp:{port}", f"tcp:{port}")
        run = time.strftime("%H%M%S") + secrets.token_hex(2)
        self.ole, self.pam, self.quinn = (User(self.url, f"{who}{run}", f"{who}-secret-1") for who in ("ole", "pam", "quinn"))
        for user, name in ((self.pam, "Pam"), (self.quinn, "Quinn")):
            user.call("PUT", f"/_matrix/client/v3/profile/{urllib.parse.quote(user.user_id)}/displayname", {"displayname": name})
        self.room = self.pam.call("POST", "/_matrix/client/v3/createRoom",
                                  {"preset": "trusted_private_chat", "is_direct": True, "invite": [self.ole.user_id]})["room_id"]
        self.group = self.pam.call("POST", "/_matrix/client/v3/createRoom",
                                   {"preset": "private_chat", "name": "Weekend plans",
                                    "invite": [self.ole.user_id, self.quinn.user_id]})["room_id"]
        # (Messages there take a power ole has not: an answer from him is refused.)
        self.notices = self.pam.call("POST", "/_matrix/client/v3/createRoom",
                                     {"preset": "private_chat", "name": "Notices", "invite": [self.ole.user_id],
                                      "power_level_content_override": {"events_default": 50}})["room_id"]
        for room in (self.room, self.group, self.notices):
            self.ole.call("POST", f"/_matrix/client/v3/join/{urllib.parse.quote(room, safe='')}", {})
        self.quinn.call("POST", f"/_matrix/client/v3/join/{urllib.parse.quote(self.group, safe='')}", {})
        # The phone is ole's one device: this one, made by registering, goes.
        self.ole.logout()
        self.pam.sync()
        app_signed_in(self.url, self.ole.name, self.ole.password)
        self.count = 0
        self.answered_at = None
        self.buttons = None
        self.elsewhere = None

    def message(self, car, what, room=None, by=None):
        """A message from pam (or `by`), in the conversation of two (or `room`), and the
        heads-up it brings in the car (as Android Auto logs it, and on the car's screen,
        where its buttons are found: self.buttons): its event ID."""
        room, by = room or self.room, by or self.pam
        self.count += 1
        text = f"{what} ({self.count}) at {time.strftime('%H:%M:%S')}"
        mark = car.mark()
        event = by.send(room, text)
        if not car.wait_for(Car.HEADS_UP, mark, 20):
            seen = "has" if notified(text) else "does not have"
            keep(f"no-heads-up-{self.count}")
            car.shot(f"no-heads-up-{self.count}")
            raise Failed(f"no heads-up in the car for “{text}” in 20 s (the phone {seen} its notification; Android Auto "
                         f"{'took' if car.count(Car.FROM_US, mark) else 'did not take'} a notification of smaltino's)")
        self.buttons = car.heads_up_shown(f"heads-up-{self.count}")
        if not self.buttons:
            raise Failed(f"Android Auto put up a heads-up for “{text}”, but the car's screen does not show it")
        return event

    def read_elsewhere(self, room, event):
        """`room` read up to `event` on another device of ole's (signed in through the API)."""
        if self.elsewhere is None:
            self.elsewhere = User.login(self.url, self.ole.name, self.ole.password, "another device")
        self.elsewhere.call("POST", self.elsewhere.room_path(room, "/read_markers"), {"m.fully_read": event, "m.read": event})

    def settle(self, car):
        """The car back at rest: no Assistant, no heads-up."""
        time.sleep(1)
        car.at_rest()


def messages_read(car, since):
    """How many messages Android Auto read out (or answered) in its first reading since `since`."""
    line = car.first(Car.READING, since) or car.first(Car.REPLYING, since) or ""
    found = re.search(r"Messages: (\d+)", line)
    return int(found.group(1)) if found else None


def play_aloud(world, car, name, answer="no"):
    """“Play aloud” on the heads-up that is up: Android Auto reads the conversation out, then
    the Assistant asks whether to answer: `answer`. Returns how many messages it read, and how
    many seconds the car spoke from the touch until it listened for the answer."""
    mark = car.mark()
    stop = car.record(f"{name}-reading")
    car.tap(world.buttons["play"])
    if not car.wait_for(Car.READING, mark, 10):
        stop()
        raise Failed("“Play aloud” on the heads-up did not start reading the message out")
    car.shot(f"{name}-reading")
    asked = car.wait_for(Car.LISTENING, mark, 40)
    spoke = stop()
    if asked:
        time.sleep(0.8)
        car.say(answer)
    car.wait_for(Car.VOICE_DONE, mark, 30)
    return messages_read(car, mark), spoke


def case_a(world, car):
    world.message(car, "Hello")
    world.settle(car)


def case_b(world, car):
    event = world.message(car, "Read me")
    read, spoke = play_aloud(world, car, "b")
    if not read_by(world.pam, world.room, world.ole.user_id, event, seconds=45):
        keep("not-read")
        raise Failed("read out in the car, the message was not marked as read on the server")
    wait("the notification gone from the phone once read", lambda: not notified("Read me"), seconds=15)
    print(f"  (the car read {read} message(s); it spoke {spoke} s until it listened for an answer)")
    world.settle(car)


def answer_from_car(world, car, words="see you at five", room=None, by=None, what="Answer me", refused=False):
    """A message read out in the car and answered there by voice, as in a car: "Play aloud",
    "yes" to the question whether to answer, the answer, then "Send" on the car's screen.
    Returns, once the answer is in the room, what came of it: when "Send" was touched, how
    many messages the first reading had, and what arrived. With `refused`, the server is to
    refuse the answer: it returns once the phone says so, with what the car did meanwhile.
    Speech on a recording is not always taken: up to three tries, each with a message of its
    own."""
    room = room or world.room
    problems = []
    first_read = None
    for attempt in range(3):
        world.message(car, what, room=room, by=by)
        before = len(world.pam.said(room, world.ole.user_id))
        mark = car.mark()
        car.tap(world.buttons["play"])
        steps = (("the question whether to answer", "yes"), ("the question what to answer", words), ("the question whether to send", None))
        for n, (step, say) in enumerate(steps, start=1):
            if not car.wait_for(Car.LISTENING, mark, 40, after=n - 1):
                problems.append(f"try {attempt + 1}: the Assistant did not get to {step}")
                car.shot(f"try-{attempt + 1}-no-{n}")
                break
            if first_read is None:
                first_read = messages_read(car, mark)
            time.sleep(0.8)
            if say:
                car.say(say)
        else:
            where = None
            for _ in range(6):
                where = send_in(car.shot("send"))
                if where:
                    break
                time.sleep(0.5)
            if where is None:
                problems.append(f"try {attempt + 1}: no “Send” on the car's screen")
            else:
                done = {"read": first_read}
                after = car.mark()
                stop = car.record("after-send") if refused else None
                car.tap(where)
                done["sent"] = time.monotonic()
                try:
                    if refused:
                        block = wait("the phone's “Your answer was not sent”", lambda: room_notification("Your answer was not sent"),
                                     seconds=30)
                        time.sleep(3)
                        car.shot("after-refusal")
                        done["spoke"] = stop()
                        done["problem"] = (re.findall(r"android\.text=String \((.*)\)", block) or ["?"])[0]
                        done["heads_up"] = car.count(Car.HEADS_UP, after)
                        done["taken"] = car.count(Car.FROM_US, after)
                        car.wait_for(Car.VOICE_DONE, mark, 20)
                        return done

                    def answered():
                        now = world.pam.said(room, world.ole.user_id)
                        return now if len(now) > before else None
                    done["said"] = wait("the answer in the room", answered, seconds=30)[0]
                    print(f"  (the car sent “{done['said']}”)")
                    return done
                except Failed as e:
                    if stop:
                        stop()
                    problems.append(f"try {attempt + 1}: {e}")
        car.wait_for(Car.VOICE_DONE, mark, 30)
        world.settle(car)
    raise Failed("no answer from the car came through: " + "; ".join(problems))


def case_c(world, car):
    world.answered_at = answer_from_car(world, car)["sent"]


def case_d(world, car):
    if world.answered_at is None or time.monotonic() - world.answered_at > 5:
        world.answered_at = answer_from_car(world, car)["sent"]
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


def case_e(world, car):
    notifications_show("Name only", "Notifications on this device say who wrote and where, but not what.")
    try:
        event = world.message(car, "The secret words are tangerine, lighthouse and forty-two")
        # What Android Auto is given is what the phone's notification holds.
        if room_notification("tangerine"):
            keep("names-only")
            raise Failed("with “Name only”, the phone's notification (what Android Auto is given) has the message's words")
        block = room_notification("New message")
        if not block or "Pam" not in senders(block):
            keep("names-only")
            raise Failed("with “Name only”, the phone has no notification from Pam that says “New message”")
        read, spoke = play_aloud(world, car, "e")
        if not read_by(world.pam, world.room, world.ole.user_id, event, seconds=45):
            raise Failed("read out in the car, the message was not marked as read on the server")
        wait("the notification gone from the phone once read", lambda: not room_notification("New message"), seconds=15)
        print(f"  (the car was given “{', '.join(senders(block))}: New message”; it read {read} message(s) and spoke "
              f"{spoke} s until it listened for an answer)")
        world.settle(car)
    finally:
        try:
            notifications_show("Everything", "Notifications on this device say who wrote, where, and what.")
        except Failed as e:
            print(f"  (could not set “Everything” again: {e})")


def case_g(world, car):
    world.message(car, "Shall we go cycling on Saturday?", room=world.group)
    world.quinn.send(world.group, "Yes, if it stays dry")
    time.sleep(1)
    world.pam.send(world.group, "Then at ten at the station")
    block = wait("the group's notification with its three messages",
                 lambda: next((b for b in notifications() if "Weekend plans" in b and len(senders(b)) >= 3), None), seconds=20)
    order = senders(block)[-3:]
    if order != ["Pam", "Quinn", "Pam"]:
        raise Failed(f"the group's notification has its messages from {', '.join(order)}, not Pam, Quinn, Pam")
    world.settle(car)
    car.list_shot("group-in-list")
    done = answer_from_car(world, car, words="see you at ten", room=world.group, by=world.quinn, what="Who brings lunch?")
    if (done["read"] or 0) < 4:
        raise Failed(f"the car read {done['read']} message(s) of the group's four as one conversation")
    print(f"  (the car read the group's {done['read']} messages as one conversation, and the answer went to it)")
    world.settle(car)


def case_h(world, car):
    event = world.message(car, "Read me on your other device")
    world.settle(car)
    before = newest_in_list(car.list_shot("list-before"))
    if before is None:
        raise Failed("after its heads-up, the message is not in the car's notification list")
    world.read_elsewhere(world.room, event)
    wait("the notification gone from the phone once read on another device",
         lambda: not notified("Read me on your other device"), seconds=15)
    time.sleep(2)
    after = newest_in_list(car.list_shot("list-after"))
    kept = after is not None and after.shape == before.shape and abs(after - before).mean() < 3
    print(f"  (gone from the phone; the car's notification list {'still shows it: Android Auto keeps it' if kept else 'no longer shows it'})")


def case_i(world, car):
    done = answer_from_car(world, car, room=world.notices, what="Notice: the meeting moves to Friday", refused=True)
    print(f"  (the phone says “Your answer was not sent: {done['problem']}”; the car meanwhile: {done['heads_up']} heads-up, "
          f"Android Auto took {done['taken']} notification(s) of smaltino's, and spoke {done['spoke']} s after Send)")
    world.settle(car)


def case_r(world, car):
    world.message(car, "Answer me with Reply")
    mark = car.mark()
    # (What the Assistant says then is kept, to be listened to: the test makes no words of it.)
    stop = car.record("r-reply")
    car.tap(world.buttons["reply"])
    if not car.wait_for(Car.REPLYING, mark, 10):
        stop()
        car.shot("reply-not-started")
        raise Failed("“Reply” on the heads-up did not start a reply in Android Auto")
    car.shot("replying")
    car.wait_for(Car.VOICE_DONE, mark, 40)
    spoke = stop()
    time.sleep(1)
    opened = car.count(Car.OPENED_MIC, mark) + car.count(Car.LISTENING, mark)
    lasted = re.search(r"Session Duration Millis: (\d+)", "".join(car.lines[mark:]))
    print(f"  (Android Auto started a reply to {messages_read(car, mark)} message(s); the Assistant "
          f"{'opened the microphone' if opened else 'never opened the microphone'}, spoke {spoke} s, and the reply ended "
          f"after {int(lasted.group(1)) / 1000 if lasted else '?'} s)")
    world.settle(car)


CASES = {"a": case_a, "b": case_b, "c": case_c, "d": case_d, "e": case_e, "g": case_g, "h": case_h, "i": case_i, "r": case_r}


def when(line):
    """The time in a line of the phone's log (threadtime), in seconds."""
    found = re.match(r"(\d\d)-(\d\d) (\d\d):(\d\d):(\d\d)\.(\d{3})", line)
    if not found:
        return None
    month, day, hour, minute, second, milli = map(int, found.groups())
    return datetime.datetime(datetime.date.today().year, month, day, hour, minute, second, milli * 1000).timestamp()


def complaints(car):
    """Android Auto's parser warnings about smaltino's notifications in this run, each matched
    to what smaltino put up or took away in the second before it (Android's event log): a
    summary, and the warnings that only a message's notification can have drawn (a fault)."""
    events = []
    for line in shell("logcat -b events -d -v threadtime -s notification_enqueue notification_canceled", timeout=60).splitlines():
        if PACKAGE not in line or when(line) is None:
            continue
        kind = "taken" if "notification_canceled" in line else "message" if "category=msg actions=2" in line else "other"
        events.append((when(line), kind))
    counts, faults = {}, []
    for line in car.lines:
        what = ("no reply action" if "No semantic reply action" in line else "no mark-as-read action" if "No semantic mark-as-read" in line
                else "no messages" if "MessagingStyle has no messages" in line else None)
        if what is None or when(line) is None:
            continue
        near = [kind for at, kind in events if 0 <= when(line) - at <= 1.0]
        if what == "no messages":
            cause = "a notification taken away" if "taken" in near else "unmatched"
        elif near and all(kind == "message" for kind in near):
            cause = "a message's notification"
            faults.append(line.strip())
        else:
            cause = "another notification" if "other" in near else "unmatched"
        counts[(what, cause)] = counts.get((what, cause), 0) + 1
    summary = "; ".join(f"{n}× {what} (after {cause})" for (what, cause), n in sorted(counts.items())) or "none"
    return summary, faults


def main(argv):
    cases = argv or list(CASES)
    if any(case not in CASES for case in cases):
        print(__doc__.strip().split("\n\n")[1], file=sys.stderr)
        return 2
    if SERVER not in ("asaroton", "synapse") or LIGHT not in ("day", "night"):
        print("auto-test: LAB_SERVER is asaroton or synapse, AUTO_LIGHT day or night", file=sys.stderr)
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
    print(f"auto-test: Android Auto {version.group(1)} on {SERIAL}, the lab {SERVER}, {LIGHT} mode; what it saw goes to "
          f"{os.path.relpath(RUN, ROOT)}/")
    car = Car()
    failed = 0
    try:
        world = World()
        print(f"auto-test: {world.ole.user_id} on the phone; {world.pam.user_id} and {world.quinn.user_id} writing to him")
        for case in cases:
            began = time.monotonic()
            said = io.StringIO()
            try:
                with contextlib.redirect_stdout(said):
                    CASES[case](world, car)
                print(f"auto-test {case}: passed in {time.monotonic() - began:.0f} s")
            except Failed as e:
                failed += 1
                print(f"auto-test {case}: FAILED: {e}")
                world.settle(car)
            finally:
                # What the case said of the car, under its own line.
                sys.stdout.write(said.getvalue())
        summary, faults = complaints(car)
        print(f"auto-test: Android Auto's warnings about smaltino's notifications: {summary}")
        if faults:
            failed += 1
            print("auto-test: FAILED: a message's notification drew Android Auto's warning:\n  " + "\n  ".join(faults))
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
