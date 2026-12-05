#!/usr/bin/env python3
"""Element X for Android as the other party of a call in the lab: driven on the emulator ex2
through its screen, as a person would, so that tests can have it call us, hang up, cancel,
answer and decline. docs/EXPEER.md says more.

    scripts/ex-peer.py setup                ex2 up (scripts/android-emulators.sh), awake, and the
                                            lab servers' ports reachable from it (adb reverse);
                                            the ntfy server running here (see NTFY_VERSION)
    scripts/ex-peer.py install [--force]    the pinned releases of Element X and of the ntfy
                                            app, fetched once into ~/.cache/smaltino-expeer and
                                            checked, put on ex2; ntfy's server made ours
    scripts/ex-peer.py check                whether ex2 runs and has Element X: exit 0, or 1 and why
    scripts/ex-peer.py login SERVER USER PASSWORD
                                            Element X wiped and signed in; SERVER is asaroton,
                                            synapse (through a lab proxy: see proxied()) or a
                                            URL (http://localhost:PORT)
    scripts/ex-peer.py open-dm USER [NAME]  the conversation with USER (a Matrix ID) open, its
                                            invitation accepted where there is one; NAME is how
                                            the room list shows it (the other's display name,
                                            looked up when left out)
    scripts/ex-peer.py call [--voice]       a call started in the open conversation: until it
                                            rings out ("Calling…") or someone is in it
    scripts/ex-peer.py hangup               the call ended, from the call's screen
    scripts/ex-peer.py cancel               the same while it still rings out: fails once
                                            someone has answered
    scripts/ex-peer.py answer | decline     a call that rings here answered or declined, from
                                            Element X's screen of it or from its notification
    scripts/ex-peer.py pusher               Element X's pusher pointed at ntfy as the lab server
                                            reaches it (Element X makes it anew as it starts)
    scripts/ex-peer.py ring-gone [SECONDS]  until no call rings here, on the screen or in a
                                            notification
    scripts/ex-peer.py no-ring SECONDS      fails when a call rings here within SECONDS
    scripts/ex-peer.py send TEXT            a message sent in the open conversation
    scripts/ex-peer.py home                 back to the room list, whatever was on the screen:
                                            a call there is ended, a ring declined
    scripts/ex-peer.py state                what Element X shows: ringing, calling (ringing
                                            out), in-call, call-ended, conversation, home,
                                            signed-out, or other
    scripts/ex-peer.py wait STATE [SECONDS] until it shows that (several: a,b)
    scripts/ex-peer.py background           Element X out of sight (the device's home screen)
    scripts/ex-peer.py screen-off | wake    the screen off, as a device put away; on again
    scripts/ex-peer.py notifications        Element X's notifications: category, channel,
                                            title and text
    scripts/ex-peer.py notified CATEGORY [SECONDS]
                                            until Element X has a notification of CATEGORY
                                            (missed_call), and how it shows
    scripts/ex-peer.py dump | shot NAME     what is on the screen, for looking into something

Each command waits until what it did shows on the screen. When it does not, it says so and
keeps the screen as it was (the uiautomator dump and a screenshot) in .lab/expeer/.

Element X is AGPL: here it is a black box, its released and signed APK and nothing else.
Nothing in this repository is taken from its source, which is not to be read for this
work either; what this script knows of it, it knows from its screens. The APK stays out of
the repository, in ~/.cache/smaltino-expeer.

Only ever on ex2 (emulator-5556), or on the device named in EXPEER_SERIAL: never on ex
(emulator-5554), where the app's own tests run.
"""
import fcntl
import hashlib
import json
import os
import re
import shlex
import subprocess
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
import xml.etree.ElementTree as ET

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LAB = os.path.join(ROOT, ".lab", "expeer")
SERIAL = os.environ.get("EXPEER_SERIAL", "emulator-5556")
ADB = os.path.join(os.environ.get("ANDROID_HOME", os.path.expanduser("~/android-sdk")), "platform-tools", "adb")
PACKAGE = "io.element.android.x"

# The release this is made for and tried with: its screens are what the commands look for.
VERSION = "26.11.1"
APK_NAME = "app-fdroid-x86_64-release-signed.apk"
APK_URL = f"https://github.com/element-hq/element-x-android/releases/download/v{VERSION}/{APK_NAME}"
APK_SHA256 = "9da04411a2b6cd0b2bef7e3208e7ac8f3bf72276265894b9476757e2ace3e91a"
CACHE = os.path.expanduser(os.environ.get("EXPEER_CACHE", "~/.cache/smaltino-expeer"))
PERMISSIONS = ("android.permission.POST_NOTIFICATIONS", "android.permission.CAMERA", "android.permission.RECORD_AUDIO")

# The lab servers (scripts/lab.sh), and the ports of theirs that the device reaches through
# adb reverse: on the device, localhost:PORT is then this machine's. The lab asaroton has
# an SFU inside it, whose signalling goes through the server's own port and whose media
# goes over TCP on PORT + 881 (it tells the device 127.0.0.1); PORT + 880 as the Android
# tests have it. The lab Synapse has no SFU: no calls there.
SERVERS = {"asaroton": 38008, "synapse": 38009}
# The lab Synapse's port, and the port of the proxy in front of it that Element X uses
# (see proxied()).
VIA_PROXY = {38009: 38590}

# How long a command waits for what it did to show.
PATIENCE = float(os.environ.get("EXPEER_PATIENCE", "30"))

# ntfy (Apache-2.0/GPLv2), through which Element X is rung: its F-Droid build has no Google
# push, and wakes only through a UnifiedPush distributor. The ntfy server runs on this
# machine, on loopback only, and is the Matrix push gateway the lab server pushes to; the
# ntfy app on the device is the distributor, and hands the push on to Element X. Both are
# their projects' released binaries, fetched into ~/.cache/smaltino-expeer/ntfy and checked
# against these SHA-256 sums (the server's from the release's checksums.txt, the app's from
# GitHub's digest of the release asset; the app is signed by CN=Philipp Heckel, certificate
# SHA-256 6e145d7a…489d). docs/EXPEER.md has the route.
NTFY_VERSION = "2.38.3"
NTFY_DIR = f"ntfy_{NTFY_VERSION}_linux_amd64"
NTFY_TARBALL = f"{NTFY_DIR}.tar.gz"
NTFY_TARBALL_URL = f"https://github.com/binwiederhier/ntfy/releases/download/v{NTFY_VERSION}/{NTFY_TARBALL}"
NTFY_TARBALL_SHA256 = "b47bbfb7f93f0993aa19fc0412a686f11ea350644fcea598b8c37bcae3ced9e8"
NTFY_PACKAGE = "io.heckel.ntfy"
NTFY_APP_VERSION = "1.25.2"
NTFY_APK = f"ntfy-{NTFY_APP_VERSION}-fdroid-release.apk"
NTFY_APK_URL = f"https://github.com/binwiederhier/ntfy-android/releases/download/v{NTFY_APP_VERSION}/{NTFY_APK}"
NTFY_APK_SHA256 = "8a1075c0963caa1e0dc404996531bc641cb2b982f92a4bc692d4999f9eb53f39"
NTFY_PORT = 38480
# The ntfy app's server, and so the address Element X's pushes are said to go to: on the
# device, through adb reverse, it is the ntfy server here. Element X talks plain http to
# localhost only, and finds its push gateway at the same address.
NTFY_ON_DEVICE = f"http://localhost:{NTFY_PORT}"
# The push gateway as the lab server reaches it: the lab asaroton calls no other address of
# this machine than 127.0.0.2 (scripts/lab.sh), so the ntfy server listens there too, and
# Element X's pusher is pointed there once it has made it (point_pusher()).
NTFY_GATEWAY = f"http://127.0.0.2:{NTFY_PORT}/_matrix/push/v1/notify"
NTFY_UNIT = os.environ.get("EXPEER_NTFY_UNIT", "smaltino-expeer-ntfy")
NTFY_LAB = os.path.join(LAB, "ntfy")


class Failed(Exception):
    pass


def adb(*args, check=False, timeout=60):
    done = subprocess.run([ADB, "-s", SERIAL, *args], capture_output=True, timeout=timeout)
    if check and done.returncode != 0:
        raise Failed(f"adb {' '.join(args)}: {done.stderr.decode(errors='replace').strip()}")
    return done


def shell(command, timeout=60):
    return adb("shell", command, timeout=timeout).stdout.decode("utf-8", "replace")


# --- the screen ----------------------------------------------------------------------------


class Node:
    """One thing on the screen, as uiautomator tells of it."""

    def __init__(self, element, parent):
        a = element.attrib
        self.parent = parent
        self.children = []
        self.cls = a.get("class", "").rsplit(".", 1)[-1]
        self.text = a.get("text", "")
        self.desc = a.get("content-desc", "")
        rid = a.get("resource-id", "")
        # Element X's own tags come as they are ("login-continue"); Android's as package:id/name.
        self.rid = rid.split(":id/", 1)[-1]
        self.clickable = a.get("clickable") == "true"
        self.checked = a.get("checked") == "true"
        x1, y1, x2, y2 = map(int, re.findall(r"\d+", a.get("bounds", "[0,0][0,0]")))
        self.box = (x1, y1, x2, y2)
        self.center = ((x1 + x2) // 2, (y1 + y2) // 2)

    def says(self, words):
        return words in (self.text, self.desc)

    def walk(self):
        yield self
        for child in self.children:
            yield from child.walk()

    def tappable(self):
        """Itself or the nearest one around it that takes a tap."""
        node = self
        while node is not None and not node.clickable:
            node = node.parent
        return node or self

    def __repr__(self):
        return f"{self.cls} {self.text!r} {self.desc!r} {self.rid} {'tap' if self.clickable else ''} {self.box}"


class Screen:
    """What is on the screen: `nodes`, the window that has the focus (an app's, or a dialog
    of the system's), which is what the commands look at; and `around`, the other windows
    on it, the system's notification that pops up over the app among them."""

    def __init__(self, xml):
        self.xml = xml
        self.nodes = []
        self.around = []
        try:
            tree = ET.fromstring(xml)
        except ET.ParseError:
            tree = None

        def add(element, parent, into):
            for child in element:
                if child.tag != "node":
                    continue
                node = Node(child, parent)
                into.append(node)
                if parent is not None:
                    parent.children.append(node)
                add(child, node, into)

        if tree is not None:
            windows = list(tree.iter("window"))
            for window in windows:
                into = self.nodes if window.get("active") == "true" else self.around
                for hierarchy in window.iter("hierarchy"):
                    add(hierarchy, None, into)
            if not windows:
                add(tree, None, self.nodes)

    def find(self, words=None, rid=None, cls=None, within=None):
        for node in within.walk() if within else self.nodes:
            if words is not None and not node.says(words):
                continue
            if rid is not None and node.rid != rid:
                continue
            if cls is not None and node.cls != cls:
                continue
            return node
        return None

    def has(self, words=None, rid=None, cls=None):
        return self.find(words, rid, cls) is not None

    def call_view(self):
        """The web view of Element Call, when a call's screen is up."""
        for node in self.nodes:
            if node.cls == "WebView" and node.text.startswith("Element Call"):
                return node
        return None

    def state(self):
        if self.has(rid="permission_allow_button") or self.has(rid="permission_allow_foreground_only_button"):
            return "permission"
        if self.ring_buttons():
            return "ringing"
        view = self.call_view()
        if view is not None:
            if self.find("Calling…", within=view) or self.find("Calling...", within=view):
                return "calling"
            if self.find("End call", within=view):
                return "in-call"
            return "call-ended"
        if self.has(rid="text_editor") or self.has("Start a call"):
            return "conversation"
        if self.has(rid="home_screen-settings"):
            return "home"
        if self.has(rid="onboarding-sign_in"):
            return "signed-out"
        return "other"

    def ring_buttons(self):
        """A call that rings at Element X: its buttons to answer and to decline it, or None.
        It rings in one of two ways (Element X 26.11.1, through ntfy):
        - with the screen off, it wakes the device to a screen of its own, which says who
          calls, "Incoming Element Call", with "Accept" and "Reject";
        - otherwise, in the foreground or not, the system's notification pops up over the
          screen (another window: `around`), "📹 Incoming call" under who calls, with
          "Decline" and "Video" (the call's kind) as its buttons. It stays until the call is
          answered or declined, or rings out."""
        # ("Reject": an invitation in the room list has "Accept" and "Decline".)
        incoming = any(n.text.startswith("Incoming") for n in self.nodes)
        accept, reject = self.find("Accept"), self.find("Reject")
        if incoming and accept and reject:
            return accept, reject
        # (The notification is in the window with the focus where the notification shade is
        # pulled down.)
        for pool in (self.around, self.nodes):
            if not any(n.text.endswith("Incoming call") for n in pool) or not any(n.says("Element X") for n in pool):
                continue
            actions = [n for n in pool if n.rid == "action0"]
            reject = next((n for n in actions if n.desc == "Decline"), None)
            accept = next((n for n in actions if n.desc in ("Video", "Voice", "Answer", "Accept")), None)
            if accept and reject:
                return accept, reject
        return None

    def lines(self):
        for node in self.nodes:
            if node.text or node.desc or node.rid or node.clickable:
                yield repr(node)
        # Of the other windows only what says something.
        for node in self.around:
            if node.text or node.desc:
                yield "(around) " + repr(node)


def raw_dump():
    for _ in range(5):
        # (Every window: the one with the focus, and what pops up over it.)
        done = adb("shell", "uiautomator dump --windows /sdcard/expeer-ui.xml >/dev/null 2>&1; cat /sdcard/expeer-ui.xml", timeout=40)
        xml = done.stdout.decode("utf-8", "replace")
        if "<hierarchy" in xml:
            return xml
        if not device_up():
            raise Gone()
        time.sleep(0.5)
    return ""


class Gone(Failed):
    """The device went away in the middle of a command: the emulators on this machine die
    now and then (gfxstream's "null ctx" in .lab/emulator-ex2.log). From the snapshot it
    starts from again, Element X is gone too."""

    def __str__(self):
        return (f"{SERIAL} is gone (the emulator died: see .lab/emulator-ex2.log); `scripts/ex-peer.py setup` "
                "starts it again, `install` puts Element X back, and `login` signs it in")


def look():
    """The screen as it is now. A web view tells uiautomator what is in it only once
    something has asked: the first look at a call's screen sees an empty web view, the next
    one its buttons. When the machine is busy, Android may find Element X slow and offer to
    close it ("Element X isn't responding"): it is told to wait, as a tester would."""
    screen = Screen(raw_dump())
    for _ in range(4):
        wait_button = screen.find(rid="aerr_wait")
        if wait_button is None and any(n.text.endswith("isn't responding") for n in screen.nodes):
            wait_button = screen.find("Wait")
        if wait_button is not None:
            tap(wait_button)
            time.sleep(1)
            screen = Screen(raw_dump())
            continue
        view = next((n for n in screen.nodes if n.cls == "WebView"), None)
        if view is None or view.children:
            break
        time.sleep(0.4)
        screen = Screen(raw_dump())
    return screen


def keep(what, screen=None):
    """The screen kept for whoever looks into a failure: its dump and a picture."""
    os.makedirs(LAB, exist_ok=True)
    stem = os.path.join(LAB, f"fail-{time.strftime('%Y%m%d-%H%M%S')}-{what}")
    screen = screen or look()
    with open(stem + ".xml", "w") as file:
        file.write(screen.xml)
    with open(stem + ".png", "wb") as file:
        file.write(adb("exec-out", "screencap", "-p").stdout)
    return stem


def tap(node):
    x, y = node.tappable().center
    adb("shell", "input", "tap", str(x), str(y), check=True)


def typed(text):
    """Text as `input text` takes it through the device's shell."""
    return shlex.quote(text.replace("%", "\\%").replace(" ", "%s"))


def type_text(text):
    adb("shell", "input text " + typed(text), check=True)


def wait(what, check, seconds=PATIENCE, every=0.5):
    """Looks at the screen until `check` finds what it wants there, and returns that."""
    until = time.monotonic() + seconds
    screen = None
    while True:
        screen = look()
        found = check(screen)
        if found:
            return found
        if time.monotonic() > until:
            stem = keep(re.sub(r"[^a-z0-9]+", "-", what.lower())[:40], screen)
            raise Failed(f"{what}: not on the screen after {seconds:.0f} s (it shows {screen.state()}); kept as {stem}.xml/.png")
        time.sleep(every)


def tap_settled(what, finder, seconds=PATIENCE):
    """Taps what `finder` finds once it stands still: a keyboard that comes up moves the
    buttons under it, and a tap where one was a moment ago goes nowhere."""
    last = None

    def settled(screen):
        nonlocal last
        node = finder(screen)
        if node is None:
            last = None
            return None
        if last is not None and last == node.box:
            return node
        last = node.box
        return None

    tap(wait(what, settled, seconds, every=0.3))


def wait_state(*states, seconds=PATIENCE):
    return wait(" or ".join(states), lambda s: s.state() if s.state() in states else None, seconds)


# --- the device ----------------------------------------------------------------------------


def device_up():
    listed = subprocess.run([ADB, "devices"], capture_output=True, text=True).stdout
    return any(line.split() == [SERIAL, "device"] for line in listed.splitlines())


def installed_version(package=PACKAGE):
    out = shell(f"dumpsys package {package} | grep -m1 versionName")
    found = re.search(r"versionName=(\S+)", out)
    return found.group(1) if found else None


def wake():
    shell("input keyevent KEYCODE_WAKEUP; svc power stayon true; wm dismiss-keyguard; "
          "settings put secure show_ime_with_hard_keyboard 0; "
          "am broadcast -a android.intent.action.CLOSE_SYSTEM_DIALOGS >/dev/null")


def server_url(server):
    """The address Element X is given for SERVER: the lab Synapse's through its proxy."""
    if server in SERVERS:
        url = f"http://localhost:{SERVERS[server]}"
    elif re.match(r"^https?://", server):
        url = server.rstrip("/")
    else:
        raise Failed(f"SERVER is asaroton, synapse or a URL, not {server!r}")
    return proxied(url)


def proxied(url):
    """Element X never gets through to the lab Synapse at its own port: nothing arrives
    there, and Element X spins on the account provider's address. Through a lab proxy
    (scripts/lab-proxy.py, which also names itself in the server's .well-known) it signs in
    at once. The proxy is started here where it is not running, and left running for the
    commands after this one; its log is .lab/expeer/synapse-proxy.log."""
    port = urllib.parse.urlsplit(url).port
    if port not in VIA_PROXY:
        return url
    mine = f"http://localhost:{VIA_PROXY[port]}"

    def answers():
        try:
            with urllib.request.urlopen(f"{mine}/_proxy/rules", timeout=3):
                return True
        except (OSError, ValueError):
            return False

    if not answers():
        os.makedirs(LAB, exist_ok=True)
        with open(os.path.join(LAB, "synapse-proxy.log"), "a") as log:
            subprocess.Popen([sys.executable, os.path.join(ROOT, "scripts", "lab-proxy.py"), url, str(VIA_PROXY[port])],
                             stdin=subprocess.DEVNULL, stdout=log, stderr=log, start_new_session=True)
        until = time.monotonic() + 15
        while not answers():
            if time.monotonic() > until:
                raise Failed(f"the proxy in front of {url} did not start: .lab/expeer/synapse-proxy.log")
            time.sleep(0.3)
    return mine


def reach(url):
    """The lab server at `url` reachable from the device at the same address, and the SFU
    inside it where it names one (a lab asaroton: scripts/lab.sh has its ports); and the
    ntfy server, at NTFY_ON_DEVICE."""
    port = urllib.parse.urlsplit(url).port
    ports = [port, NTFY_PORT]
    try:
        with urllib.request.urlopen(f"{url}/.well-known/matrix/client", timeout=10) as answer:
            if json.load(answer).get("org.matrix.msc4143.rtc_foci"):
                ports += [port + 880, port + 881]
    except (OSError, ValueError):
        pass
    for p in ports:
        adb("reverse", f"tcp:{p}", f"tcp:{p}", check=True)


def setup():
    if SERIAL == "emulator-5554":
        raise Failed("never on ex (emulator-5554): its tests run there")
    if not device_up():
        if SERIAL != "emulator-5556":
            raise Failed(f"{SERIAL} is not there")
        subprocess.run([os.path.join(ROOT, "scripts", "android-emulators.sh"), "start", "ex2"], check=True)
    wake()
    ntfy_server()
    for port in SERVERS.values():
        reach(proxied(f"http://localhost:{port}"))
    print(f"{SERIAL}: up, awake, lab ports reversed; ntfy on port {NTFY_PORT}")


def fetch(url, path, digest):
    """A release file, fetched once into a folder of its own, and refused unless its SHA-256
    is `digest`."""
    if not os.path.exists(path):
        os.makedirs(os.path.dirname(path), exist_ok=True)
        print(f"fetching {url}")
        subprocess.run(["curl", "-fsSL", "-o", path + ".part", url], check=True)
        os.replace(path + ".part", path)
    found = sha256(path)
    if found != digest:
        raise Failed(f"{path}: SHA-256 {found}, not the release's {digest}")
    return path


def ntfy_answers(host):
    try:
        with urllib.request.urlopen(f"http://{host}:{NTFY_PORT}/v1/health", timeout=3) as answer:
            return json.load(answer).get("healthy") is True
    except (OSError, ValueError):
        return False


def ntfy_server():
    """The ntfy server, started where it does not answer, as a user unit of its own
    (NTFY_UNIT) that outlives this script; it is left running. It listens on 127.0.0.1, for
    the device (adb reverse), and on 127.0.0.2, for the lab server; nowhere else. Its
    config, store and log are in .lab/expeer/ntfy/."""
    if ntfy_answers("127.0.0.1") and ntfy_answers("127.0.0.2"):
        return
    folder = os.path.join(CACHE, "ntfy", f"server-v{NTFY_VERSION}")
    binary = os.path.join(folder, NTFY_DIR, "ntfy")
    if not os.path.exists(binary):
        tarball = fetch(NTFY_TARBALL_URL, os.path.join(folder, NTFY_TARBALL), NTFY_TARBALL_SHA256)
        subprocess.run(["tar", "-xzf", tarball, "-C", folder, f"{NTFY_DIR}/ntfy"], check=True)
    os.makedirs(NTFY_LAB, exist_ok=True)
    # (The real folder: a checkout that started it may go before the server does.)
    lab = os.path.realpath(NTFY_LAB)
    config = os.path.join(lab, "server.yml")
    with open(config, "w") as file:
        file.write(f"""# Written by scripts/ex-peer.py: the push gateway and UnifiedPush server through which
# Element X on ex2 is rung (docs/EXPEER.md). Loopback only; nothing reaches out from here.
# The base URL is the one the device knows it by: a push's pushkey has to begin with it.
base-url: "{NTFY_ON_DEVICE}"
listen-http: "127.0.0.1:{NTFY_PORT},127.0.0.2:{NTFY_PORT}"
cache-file: "{os.path.join(lab, 'cache.db')}"
cache-duration: "1h"
attachment-expiry-duration: "1h"
web-root: "disable"
visitor-request-limit-exempt-hosts: "127.0.0.0/8"
log-level: debug
log-file: "{os.path.join(lab, 'ntfy.log')}"
""")
    active = subprocess.run(["systemctl", "--user", "is-active", "--quiet", NTFY_UNIT]).returncode == 0
    if not active:
        subprocess.run(["systemctl", "--user", "reset-failed", NTFY_UNIT], capture_output=True)
        subprocess.run(["systemd-run", "--user", "--quiet", "--collect", f"--unit={NTFY_UNIT}", "-p", "KillMode=process",
                        binary, "serve", "--config", config], check=True)
    until = time.monotonic() + 20
    while not (ntfy_answers("127.0.0.1") and ntfy_answers("127.0.0.2")):
        if time.monotonic() > until:
            raise Failed(f"ntfy does not answer on port {NTFY_PORT}: `journalctl --user -u {NTFY_UNIT}`, .lab/expeer/ntfy/ntfy.log")
        time.sleep(0.3)
    print(f"ntfy {NTFY_VERSION} started ({NTFY_UNIT})")


def apk_path():
    return os.environ.get("EXPEER_APK") or os.path.join(CACHE, f"v{VERSION}", APK_NAME)


def sha256(path):
    digest = hashlib.sha256()
    with open(path, "rb") as file:
        for block in iter(lambda: file.read(1 << 20), b""):
            digest.update(block)
    return digest.hexdigest()


def install(force=False):
    if not device_up():
        setup()
    install_ntfy(force)
    have = installed_version()
    if have == VERSION and not force:
        print(f"Element X {have} is on {SERIAL}")
        grant()
        return
    path = apk_path()
    if os.environ.get("EXPEER_APK"):
        if not os.path.exists(path):
            raise Failed(f"EXPEER_APK: {path} is not there")
    else:
        fetch(APK_URL, path, APK_SHA256)
    adb("install", "-r", path, check=True, timeout=300)
    grant()
    print(f"Element X {installed_version()} installed on {SERIAL} from {path}")


def grant():
    for permission in PERMISSIONS:
        shell(f"pm grant {PACKAGE} {permission}")
    # The screen of a call that comes in, over the lock screen and a screen that is off.
    shell(f"appops set {PACKAGE} USE_FULL_SCREEN_INTENT allow")


def install_ntfy(force=False):
    """The ntfy app on the device, as Element X's UnifiedPush distributor, with its server
    ours (see ntfy_point()); and the ntfy server here."""
    ntfy_server()
    have = installed_version(NTFY_PACKAGE)
    if have != NTFY_APP_VERSION or force:
        path = fetch(NTFY_APK_URL, os.path.join(CACHE, "ntfy", f"android-v{NTFY_APP_VERSION}", NTFY_APK), NTFY_APK_SHA256)
        adb("install", "-r", path, check=True, timeout=300)
        print(f"ntfy {installed_version(NTFY_PACKAGE)} installed on {SERIAL} from {path}")
    ntfy_point()


def ntfy_allow():
    """What the ntfy app needs to keep its connection: its notification (a foreground
    service holds the connection), and no battery optimisation."""
    shell(f"pm grant {NTFY_PACKAGE} android.permission.POST_NOTIFICATIONS; "
          f"dumpsys deviceidle whitelist +{NTFY_PACKAGE} >/dev/null; "
          f"cmd appops set {NTFY_PACKAGE} RUN_ANY_IN_BACKGROUND allow")


def ntfy_point(fresh=False):
    """The ntfy app's default server made ours (NTFY_ON_DEVICE), through its settings, as a
    person would: a UnifiedPush registration goes to the default server. `fresh`: its data
    wiped first, the registrations of every Element X before with it, each one a topic that
    it would keep listening to."""
    # (Stopped first, so that it opens on its first screen, not on whichever was left.)
    shell(f"am force-stop {NTFY_PACKAGE}" + (f"; pm clear {NTFY_PACKAGE}" if fresh else ""))
    ntfy_allow()
    launch(NTFY_PACKAGE)
    tap_settled("ntfy's menu", lambda s: s.find("More options"))
    tap(wait("ntfy's settings in its menu", lambda s: s.find("Settings", cls="TextView")))

    def default_server(screen):
        title = screen.find("Default server")
        if title is None:
            return None
        row = title.tappable()
        summary = screen.find(rid="summary", within=row)
        return row, (summary.text if summary is not None else "")

    row, now = wait("ntfy's default server", default_server)
    if now != NTFY_ON_DEVICE:
        tap(row)
        field = wait("ntfy's field for its default server", lambda s: s.find(rid="default_server_dialog_url"))
        tap(field)
        adb("shell", "input keyevent KEYCODE_MOVE_END" + " KEYCODE_DEL" * (len(field.text) + 2), check=True)
        type_text(NTFY_ON_DEVICE)
        wait("the address typed", lambda s: (s.find(rid="default_server_dialog_url") or Node(ET.Element("x"), None)).text == NTFY_ON_DEVICE)
        tap(wait("ntfy's save", lambda s: s.find(rid="default_server_dialog_action_save")))
        wait("ntfy's default server saved", lambda s: (default_server(s) or (None, ""))[1] == NTFY_ON_DEVICE)
    shell("input keyevent KEYCODE_HOME")
    print(f"ntfy on {SERIAL}: its server is {NTFY_ON_DEVICE}" + (" (wiped first)" if fresh else ""))


def check():
    if SERIAL == "emulator-5554":
        raise Failed("never on ex (emulator-5554)")
    if not device_up():
        raise Failed(f"{SERIAL} is not running (scripts/ex-peer.py setup)")
    have = installed_version()
    if have is None:
        raise Failed(f"Element X is not on {SERIAL} (scripts/ex-peer.py install)")
    print(f"{SERIAL}: Element X {have}")


def launch(package=PACKAGE):
    shell(f"monkey -p {package} -c android.intent.category.LAUNCHER 1 >/dev/null 2>&1")


# --- what a person does in Element X -------------------------------------------------------

SESSION = os.path.join(LAB, "session.json")


def remembered():
    try:
        with open(SESSION) as file:
            return json.load(file)
    except (OSError, ValueError):
        return {}


def remember(**values):
    os.makedirs(LAB, exist_ok=True)
    session = remembered()
    session.update(values)
    with open(SESSION, "w") as file:
        json.dump(session, file)


def clear_interstitials(screen, password=None):
    """What Element X puts in the way after a sign-in, answered as a tester would: no
    analytics, notifications allowed, the warning that there is no push provider not shown
    again; and for an account that has an identity already (signed in before, here or
    elsewhere), that identity reset with the password, as there is no other device to
    confirm this one with. Returns whether it did something."""
    allow = screen.find(rid="permission_allow_button") or screen.find(rid="permission_allow_foreground_only_button")
    if allow:
        tap(allow)
        return True
    if password is not None:
        if screen.has("Confirm your digital identity") and screen.has("Can't confirm?"):
            tap(screen.find("Can't confirm?"))
            return True
        # (Asked from the screen before, or straight away where the account has no device
        # left to confirm with.)
        if any(n.text.startswith("Can't confirm? You") or n.text == "You need to reset your digital identity" for n in screen.nodes):
            tap(screen.find("Continue"))
            return True
        if screen.has("Are you sure you want to reset your digital identity?"):
            tap(screen.find(rid="dialog-positive"))
            return True
        if screen.has("Enter your account password to continue"):
            field = screen.find(cls="EditText")
            if not field.text:
                tap(field)
                type_text(password)
            tap_settled("the button to reset the identity", lambda s: s.find("Reset identity"))
            return True
    if screen.has("Help improve Element X"):
        tap(screen.find("Not now"))
        return True
    if screen.has("Allow notifications and never miss a message"):
        tap(screen.find("OK"))
        return True
    if any("No distributors available" in n.text for n in screen.nodes):
        box = screen.find(cls="CheckBox")
        if box is not None and not box.checked:
            tap(box)
            time.sleep(0.3)
        tap(screen.find(rid="dialog-positive"))
        return True
    return False


def api(url, method, path, body=None, token=None):
    request = urllib.request.Request(url + path, method=method, data=None if body is None else json.dumps(body).encode(),
                                     headers={"Content-Type": "application/json", **({"Authorization": "Bearer " + token} if token else {})})
    try:
        with urllib.request.urlopen(request, timeout=30) as answer:
            return answer.status, json.load(answer)
    except urllib.error.HTTPError as error:
        return error.code, json.loads(error.read() or b"{}")


def api_login(url, user, password, name):
    """A token of the account's, from a device of its own that has no keys (so Element X's
    encryption never hears of it)."""
    identifier = {"type": "m.id.user", "user": user}
    status, signed_in = api(url, "POST", "/_matrix/client/v3/login",
                            {"type": "m.login.password", "identifier": identifier, "password": password,
                             "initial_device_display_name": name})
    if status != 200:
        raise Failed(f"{user} cannot sign in on {url}: {signed_in}")
    return signed_in["access_token"]


def pushers(url, token):
    return api(url, "GET", "/_matrix/client/v3/pushers", token=token)[1].get("pushers", [])


def forget_devices(url, user, password):
    """Signs the account out everywhere, through the API: an Element X wiped here leaves its
    device on the server, and an account with devices it never verified has Element X refuse
    to send ("you have not verified one or more of your devices"). And its pushers gone:
    the lab asaroton keeps those of a device it signed out, and would go on pushing to the
    topics of an ntfy app that is wiped as well."""
    identifier = {"type": "m.id.user", "user": user}
    token = api_login(url, user, password, "ex-peer")
    for pusher in pushers(url, token):
        api(url, "POST", "/_matrix/client/v3/pushers/set",
            {"app_id": pusher["app_id"], "pushkey": pusher["pushkey"], "kind": None}, token)
    devices = [d["device_id"] for d in api(url, "GET", "/_matrix/client/v3/devices", token=token)[1].get("devices", [])]
    body = {"devices": devices}
    status, asked = api(url, "POST", "/_matrix/client/v3/delete_devices", body, token)
    if status == 401:
        body["auth"] = {"type": "m.login.password", "identifier": identifier, "password": password, "session": asked.get("session")}
        status, asked = api(url, "POST", "/_matrix/client/v3/delete_devices", body, token)
    if status != 200:
        raise Failed(f"the devices of {user} were not signed out: {status} {asked}")


def point_pusher(seconds=30):
    """Element X's pusher pointed at the push gateway as the lab server reaches it. Element X
    makes its pusher with the ntfy app's address (NTFY_ON_DEVICE), where it finds ntfy's
    gateway, as it talks plain http to localhost only; the lab asaroton calls 127.0.0.2
    only, where ntfy listens as well. The pushkey stays as Element X made it: ntfy takes a
    push only for a pushkey that begins with its base URL. A pusher of any other gateway
    (Element X's fallback when it finds none: a public one) is taken away, as the lab server
    is not to push to anything off this machine.

    Element X makes its pusher anew each time it starts, to localhost again: so `login`
    points it, and the tests do before every call of ours (`pusher`). Through a device of
    the account's own (api_login()), made once per sign-in and left signed in (a server may
    take a pusher away with the device that set it last); its token is kept in
    .lab/expeer/session.json with the account's password, the lab's own."""
    session = remembered()
    url, user, password, token = (session.get(key) for key in ("server", "user", "password", "push_token"))
    if not (url and user and password):
        raise Failed("Element X was not signed in here (scripts/ex-peer.py login)")
    if token is None or api(url, "GET", "/_matrix/client/v3/pushers", token=token)[0] != 200:
        token = api_login(url, user, password, "ex-peer push")
        remember(push_token=token)
    until = time.monotonic() + seconds
    while not any(p["pushkey"].startswith(NTFY_ON_DEVICE + "/") for p in pushers(url, token)):
        if time.monotonic() > until:
            raise Failed(f"Element X has no pusher through the ntfy app after {seconds} s (is ntfy its "
                         "distributor? `scripts/ex-peer.py install`; its notification settings, Troubleshoot)")
        time.sleep(1)
    changed = 0
    for pusher in pushers(url, token):
        if not pusher["pushkey"].startswith(NTFY_ON_DEVICE + "/"):
            body = {"app_id": pusher["app_id"], "pushkey": pusher["pushkey"], "kind": None}
        elif pusher["data"].get("url") != NTFY_GATEWAY:
            body = {key: value for key, value in pusher.items()
                    if key in ("pushkey", "kind", "app_id", "app_display_name", "device_display_name", "profile_tag", "lang")}
            body["data"] = {**pusher["data"], "url": NTFY_GATEWAY}
        else:
            continue
        status, said = api(url, "POST", "/_matrix/client/v3/pushers/set", body, token)
        if status != 200:
            raise Failed(f"Element X's pusher {pusher['pushkey']} could not be changed: {status} {said}")
        changed += 1
    return f"Element X's pushes go to {NTFY_GATEWAY}" + (f" (pusher changed: {changed})" if changed else "")


def login(server, user, password):
    """Signed in anew; once more from the start where the first try got stuck (on a busy
    machine Element X can hang on its sign-in, spinning, until Android offers to close it)."""
    url = server_url(server)
    if not device_up():
        setup()
    check()
    wake()
    reach(url)
    try:
        sign_in(url, user, password)
    except Failed as stuck:
        print(f"the sign-in again, from the start: {stuck}", file=sys.stderr)
        if not device_up():
            # (Died: started again, with Element X put back.)
            setup()
            install()
            reach(url)
        sign_in(url, user, password)


def sign_in(url, user, password):
    forget_devices(url, user, password)
    # Anew: whoever was signed in before is gone with all Element X had, and so are the
    # registrations of the ntfy app, which has its server made ours again before Element
    # X asks it for one.
    shell(f"am force-stop {PACKAGE}; pm clear {PACKAGE}")
    ntfy_point(fresh=True)
    grant()
    launch()
    tap(wait("the start screen", lambda s: s.find(rid="onboarding-sign_in"), seconds=60))
    field = wait("the account provider's field", lambda s: s.find(rid="change_server-server"))
    if field.text != url:
        clear = look().find("Clear")
        if clear is not None:
            tap(clear)
        tap(field)
        type_text(url)
    wait("the address typed", lambda s: (s.find(rid="change_server-server") or Node(ET.Element("x"), None)).text == url)
    tap_settled("the button to go on", lambda s: s.find(rid="login-continue"))
    tap(wait("the sign-in form", lambda s: s.find(rid="login-email_username"), seconds=45))
    type_text(user)
    tap_settled("the password's field", lambda s: s.find(rid="login-password"))
    type_text(password)
    tap_settled("the button to sign in", lambda s: s.find(rid="login-continue"))
    until = time.monotonic() + 90
    tapped_at = time.monotonic()
    while time.monotonic() < until:
        screen = look()
        if screen.state() == "home":
            remember(server=url, user=user, password=password, push_token=None)
            print(point_pusher())
            print(f"signed in as {user} on {url}")
            return
        if clear_interstitials(screen, password):
            time.sleep(1)
            continue
        # Still the form, with nothing said: the tap went where the button no longer was.
        if screen.has(rid="login-password") and time.monotonic() - tapped_at > 10:
            tap_settled("the button to sign in", lambda s: s.find(rid="login-continue"))
            tapped_at = time.monotonic()
        problem = next((n.text for n in screen.nodes if "rror" in n.text or "ncorrect" in n.text), None)
        if problem and screen.has(rid="login-password"):
            stem = keep("login", screen)
            raise Failed(f"the sign-in was refused: {problem}; kept as {stem}.png")
        time.sleep(1)
    stem = keep("login")
    raise Failed(f"never reached the room list after signing in; kept as {stem}.xml/.png")


def display_name(user):
    server = remembered().get("server")
    if server:
        try:
            with urllib.request.urlopen(f"{server}/_matrix/client/v3/profile/{urllib.parse.quote(user)}/displayname", timeout=10) as answer:
                name = json.load(answer).get("displayname")
                if name:
                    return name
        except (OSError, ValueError):
            pass
    return user[1:].split(":", 1)[0]


def go_home(end_calls=False):
    """Back to the room list. A call on the screen is in the way: ended (or a ring
    declined) where `end_calls` says so, a failure otherwise."""
    # (A screen that is off takes no taps.)
    wake()
    for _ in range(8):
        screen = look()
        state = screen.state()
        if state == "home":
            return screen
        if state in ("calling", "in-call", "ringing"):
            if not end_calls:
                raise Failed(f"a call is on the screen ({state}): hang it up first")
            if state == "ringing":
                tap(screen.ring_buttons()[1])
            else:
                tap(screen.find("End call", within=screen.call_view()))
        elif state == "other" and not screen.has(rid="action_bar_root"):
            launch()
        else:
            adb("shell", "input keyevent KEYCODE_BACK")
        time.sleep(1)
    launch()
    return wait("the room list", lambda s: s if s.state() == "home" else None)


def row_of(screen, words):
    """The room list's row that says `words`: the tappable thing around them."""
    node = screen.find(words)
    if node is None:
        return None
    return node.tappable()


def open_dm(user, name=None):
    name = name or display_name(user)
    go_home()

    def found(screen):
        # An invitation names the one who invites by their Matrix ID, with its buttons.
        mxid = screen.find(user)
        if mxid is not None:
            row = mxid.parent
            while row is not None and not row.clickable:
                row = row.parent
            box = row.parent if row is not None and row.parent is not None else None
            accept = screen.find("Accept", within=box) if box is not None else None
            if accept is not None:
                return ("invite", accept)
        row = row_of(screen, name)
        if row is not None and row.box[1] > 280:
            return ("room", row)
        return None

    kind, node = wait(f"the conversation with {name} in the room list", found, seconds=45)
    tap(node)
    wait(f"the conversation with {name}", lambda s: s.state() == "conversation" and s.has(name))
    print(f"open: the conversation with {user} ({'invitation accepted' if kind == 'invite' else 'joined before'})")


def need(*states):
    screen = look()
    if screen.state() not in states:
        stem = keep("not-" + "-".join(states), screen)
        raise Failed(f"Element X shows {screen.state()}, not {' or '.join(states)}; kept as {stem}.png")
    return screen


def call(voice=False):
    screen = need("conversation")
    button = screen.find("Start a voice call" if voice else "Start a call")
    if button is None:
        stem = keep("call", screen)
        raise Failed(f"no button to start a call here; kept as {stem}.png")
    tap(button)

    def started(s):
        state = s.state()
        if state == "permission":
            clear_interstitials(s)
            return None
        return state if state in ("calling", "in-call") else None

    print(wait("the call's screen", started, seconds=45))


def end_call(only_ringing):
    screen = need("calling", "in-call") if not only_ringing else need("calling")
    tap(screen.find("End call", within=screen.call_view()))
    print(wait("the call gone from the screen", lambda s: s.state() if s.state() not in ("calling", "in-call") else None))


def rings_unseen():
    """Whether Element X has the notification of a call that rings, seen on the screen or
    not."""
    return any(shown["category"] == "call" for shown in notifications())


def ring_gone(seconds=PATIENCE):
    """Until no call rings at Element X, on the screen or in its notifications: how long
    that took."""
    began = time.monotonic()

    def gone(screen):
        return screen.state() != "ringing" and not rings_unseen()

    wait("the ring gone", gone, seconds)
    return time.monotonic() - began


def no_ring(seconds):
    """Watches Element X for `seconds`: a call that rings there, on the screen or in its
    notifications, fails the command, and the screen is kept."""
    until = time.monotonic() + seconds
    while time.monotonic() < until:
        screen = look()
        if screen.state() == "ringing" or rings_unseen():
            stem = keep("rang", screen)
            raise Failed(f"a call rings at Element X ({len(notifications())} notifications: {notifications()}); kept as {stem}.xml/.png")
        time.sleep(0.5)


def answer(accept):
    """A call that rings answered (with its own kind: "Video" for a video call) or declined,
    as a person would: from Element X's screen of it, or from its notification. Where the
    notification rings but is not on the screen, the notification shade is pulled down."""
    def ringing(screen):
        if screen.state() == "ringing":
            return screen
        if rings_unseen():
            shell("cmd statusbar expand-notifications")
        return None

    screen = wait("a call that rings", ringing)
    accept_button, decline_button = screen.ring_buttons()
    tap(accept_button if accept else decline_button)
    if accept:
        print(wait("the call's screen", lambda s: s.state() if s.state() in ("calling", "in-call") else None, seconds=45))
    else:
        ring_gone()
        print(look().state())


def notifications():
    """Element X's notifications as the system has them: each one's channel, category (a
    call that rings: "call"; one missed: "missed_call"), title and text."""
    found = {}
    current = None
    for line in shell("dumpsys notification --noredact").splitlines():
        record = re.search(r"NotificationRecord\(\S+: pkg=(\S+) .*?key=(\S+): Notification\(channel=(\S+)", line)
        if record:
            current = None
            if record.group(1) == PACKAGE:
                category = re.search(r" category=(\S+)", line)
                current = found.setdefault(record.group(2), {
                    "channel": record.group(3), "category": category.group(1) if category else "", "title": "", "text": ""})
            continue
        said = re.match(r"android\.(title|text)=\S+ \((.*)\)$", line.strip())
        if said and current is not None:
            current[said.group(1)] = said.group(2)
    return list(found.values())


def shown_as(notification):
    return f"{notification['category'] or '-'} ({notification['channel']}): {notification['title']}: {notification['text']}"


def notified(category, seconds=PATIENCE):
    """Until Element X has a notification of that category (`missed_call`): how it shows."""
    until = time.monotonic() + seconds
    while True:
        found = [shown for shown in notifications() if shown["category"] == category]
        if found:
            return "\n".join(shown_as(shown) for shown in found)
        if time.monotonic() > until:
            stem = keep("notified-" + category)
            raise Failed(f"no notification {category} from Element X after {seconds:.0f} s "
                         f"(it has: {[shown_as(shown) for shown in notifications()]}); kept as {stem}.png")
        time.sleep(0.5)


def screen_off():
    """The screen off, as when the device is put away: Element X is then out of sight, and a
    call that comes in has to wake it."""
    shell("input keyevent KEYCODE_SLEEP")
    until = time.monotonic() + 10
    while "mWakefulness=Awake" in shell("dumpsys power | grep -m1 mWakefulness="):
        if time.monotonic() > until:
            raise Failed("the screen did not go off")
        time.sleep(0.3)


def send(text):
    screen = need("conversation")
    field = screen.find(rid="text_editor")
    field = screen.find(cls="EditText", within=field) if field is not None else None
    tap(field or screen.find("Message…"))
    type_text(text)
    tap_settled("the button to send", lambda s: s.find("Send message") or s.find("Send"), seconds=10)

    def delivered(screen):
        said = [n for n in screen.nodes if n.text == text and n.cls == "TextView"]
        if not said:
            return None
        top = said[-1].box[1]
        # What it says of the message's delivery, under it: sent, failed, or (once the
        # other has seen it) who read it.
        marks = [n.desc for n in screen.nodes if n.desc and n.box[3] >= top]
        if "Sending failed" in marks:
            stem = keep("send", screen)
            raise Failed(f"Element X says the message was not sent; kept as {stem}.png")
        return any(mark == "Sent" or mark.startswith("Read by") for mark in marks)

    wait("the message sent", delivered)
    print(f"sent: {text}")


def main(argv):
    if not argv or argv[0] in ("-h", "--help", "help"):
        print(__doc__)
        return 0
    what, rest = argv[0], argv[1:]
    if SERIAL == "emulator-5554":
        raise Failed("never on ex (emulator-5554): its tests run there")
    os.makedirs(LAB, exist_ok=True)
    # One command at a time drives the device.
    with open(os.path.join(LAB, f"ex-peer-{SERIAL}.lock"), "w") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        if what == "setup":
            setup()
        elif what == "install":
            install(force="--force" in rest)
        elif what == "check":
            check()
        elif what == "login" and len(rest) == 3:
            login(*rest)
        elif what == "open-dm" and len(rest) in (1, 2):
            open_dm(*rest)
        elif what == "call":
            call(voice="--voice" in rest)
        elif what == "hangup":
            end_call(only_ringing=False)
        elif what == "cancel":
            end_call(only_ringing=True)
        elif what in ("answer", "decline"):
            answer(what == "answer")
        elif what == "send" and len(rest) == 1:
            send(rest[0])
        elif what == "home":
            go_home(end_calls=True)
            print("home")
        elif what == "state":
            print(look().state())
        elif what == "wait" and rest:
            states = rest[0].split(",")
            print(wait_state(*states, seconds=float(rest[1]) if len(rest) > 1 else PATIENCE))
        elif what == "background":
            shell("input keyevent KEYCODE_HOME")
            print("background")
        elif what == "screen-off":
            screen_off()
            print("screen off")
        elif what == "wake":
            wake()
            print("awake")
        elif what == "notifications":
            for shown in notifications():
                print(shown_as(shown))
        elif what == "pusher":
            print(point_pusher())
        elif what == "notified" and rest:
            print(notified(rest[0], float(rest[1]) if len(rest) > 1 else PATIENCE))
        elif what == "ring-gone":
            print(f"no ring after {ring_gone(float(rest[0]) if rest else PATIENCE) * 1000:.0f} ms")
        elif what == "no-ring" and len(rest) == 1:
            no_ring(float(rest[0]))
            print(f"no ring in {rest[0]} s")
        elif what == "dump":
            screen = look()
            print("\n".join(screen.lines()))
            print("state:", screen.state())
        elif what == "shot" and len(rest) == 1:
            path = rest[0] if rest[0].endswith(".png") else os.path.join(LAB, rest[0] + ".png")
            with open(path, "wb") as file:
                file.write(adb("exec-out", "screencap", "-p").stdout)
            print(path)
        else:
            print(__doc__, file=sys.stderr)
            return 2
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main(sys.argv[1:]))
    except Failed as failure:
        print(f"ex-peer {' '.join(sys.argv[1:2])}: {failure}", file=sys.stderr)
        sys.exit(1)
