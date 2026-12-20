#!/usr/bin/env python3
"""Google's Desktop Head Unit (DHU): a car's screen for Android Auto, on this machine, for the
emulator `auto` (adb emulator-5558) that runs Android Auto. docs/ANDROID-AUTO-LAB.md says more.

    scripts/auto-dhu.py start [--config NAME]   the head unit up, joined to Android Auto on
                                                `auto` over adb (forward tcp:5277), drawing on
                                                the machine's shared headless display; waits
                                                until the phone is connected
    scripts/auto-dhu.py stop                    down again (its own "quit", then a TERM)
    scripts/auto-dhu.py server [start|stop|status]
                                                Android Auto's head unit server on `auto`
                                                (its developer settings: ⋮ → "Start head unit
                                                server"), through touches on the phone's screen;
                                                `start` does this too where it is not running.
                                                It does not outlive a cold start of `auto`
    scripts/auto-dhu.py status                  running and connected, running, or stopped
    scripts/auto-dhu.py send LINE…              one line to its console (each argument a line),
                                                such as "day", "night", "keycode home"
    scripts/auto-dhu.py tap X Y                 a touch on the car's screen, in its pixels
    scripts/auto-dhu.py shot FILE               the car's screen as a PNG
    scripts/auto-dhu.py mic FILE.wav            the WAV played into the car's microphone, as if
                                                someone spoke (the DHU's "mic play")
    scripts/auto-dhu.py log [N]                 the last N lines (40) the head unit wrote
    scripts/auto-dhu.py type-file FILE          the text in FILE typed on `auto` (adb input
                                                text) into what has the focus there, without
                                                it being shown, logged or put on a command
                                                line of this machine: for a password

The head unit is in the Android SDK (sdkmanager "extras;google;auto"). Its program wants
libc++, which this machine does not have installed; the NDK's is used. It reads commands on
its console: here a named pipe in .lab/auto/ that stays open, so that each command of this
script is one line to the same head unit. What it says is in .lab/auto/dhu.log. What the car
says it plays into a sound output of its own, the null sink "smaltino_car" (made where it is
not there), whose monitor scripts/auto-test.py records.

Only ever on `auto` (or the device named in AUTO_SERIAL): never on ex or ex2, where the
app's own tests run. Android Auto must have its "head unit server" running (its developer
settings), or the head unit has nothing to join: `start` turns it on where it is off.
"""
import errno
import glob
import os
import re
import shlex
import shutil
import signal
import subprocess
import sys
import time
import xml.etree.ElementTree as ET

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LAB = os.path.join(ROOT, ".lab", "auto")
SERIAL = os.environ.get("AUTO_SERIAL", "emulator-5558")
SDK = os.environ.get("ANDROID_HOME", os.path.expanduser("~/android-sdk"))
ADB = os.path.join(SDK, "platform-tools", "adb")
DHU_DIR = os.path.join(SDK, "extras", "google", "auto")
DHU = os.path.join(DHU_DIR, "desktop-head-unit")
DISPLAY = os.path.expanduser("~/.local/bin/with-emu-display")
PORT = 5277
PID = os.path.join(LAB, "dhu.pid")
PIPE = os.path.join(LAB, "dhu.in")
LOG = os.path.join(LAB, "dhu.log")
GEARHEAD = "com.google.android.projection.gearhead"
# Android Auto's settings on the phone, where its developer menu is.
SETTINGS = f"{GEARHEAD}/.companion.settings.DefaultSettingsActivity"
# What the head unit writes once the phone has joined it and the car's screen shows.
CONNECTED = re.compile(r"(?i)(video focus|phone reported|connected to)")
# The sound output the head unit plays what the car says into: one of its own, a null sink
# of the sound server (PipeWire's Pulse), so that a recording of its monitor
# (scripts/auto-test.py) holds the car and nothing else this machine plays.
SINK = "smaltino_car"
# (The sound server, also from a unit that was not given it.)
os.environ.setdefault("XDG_RUNTIME_DIR", f"/run/user/{os.getuid()}")


class Failed(Exception):
    pass


def adb(*args, check=True, timeout=60, stdin=None):
    done = subprocess.run([ADB, "-s", SERIAL, *args], capture_output=True, timeout=timeout, input=stdin)
    if check and done.returncode != 0:
        raise Failed(f"adb {' '.join(args)}: {done.stderr.decode(errors='replace').strip()}")
    return done


def libcxx():
    """A folder with libc++.so.1 and libc++abi.so.1 for x86_64 Linux: the NDK's."""
    for folder in sorted(glob.glob(os.path.join(SDK, "ndk", "*", "toolchains", "llvm", "prebuilt", "linux-x86_64", "lib",
                                                "x86_64-unknown-linux-gnu")), reverse=True):
        if os.path.exists(os.path.join(folder, "libc++.so.1")) and os.path.exists(os.path.join(folder, "libc++abi.so.1")):
            return folder
    raise Failed("no libc++.so.1 for the head unit: the NDK (sdkmanager \"ndk;…\") has one")


def running():
    """The head unit's process ID, if it runs."""
    try:
        pid = int(open(PID).read().strip())
    except (OSError, ValueError):
        return None
    try:
        os.kill(pid, 0)
    except OSError:
        return None
    # (A process ID that came back to another program is not ours.)
    try:
        exe = os.readlink(f"/proc/{pid}/exe")
    except OSError:
        return None
    return pid if os.path.basename(exe) == "desktop-head-unit" else None


def log_text():
    try:
        with open(LOG, encoding="utf-8", errors="replace") as file:
            return file.read()
    except OSError:
        return ""


def connected():
    return running() is not None and CONNECTED.search(log_text()) is not None


def device_up():
    done = subprocess.run([ADB, "-s", SERIAL, "shell", "getprop", "sys.boot_completed"], capture_output=True, timeout=30)
    return done.returncode == 0 and done.stdout.decode().strip() == "1"


def sink():
    """The car's own sound output (SINK), made where it is not there yet; None where this
    machine has no sound server to make it in (the head unit then plays on the default one).
    It stays until the sound server stops: `pactl unload-module module-null-sink` takes it."""
    if not shutil.which("pactl"):
        return None
    listed = subprocess.run(["pactl", "list", "short", "sinks"], capture_output=True, text=True, timeout=30)
    if listed.returncode != 0:
        return None
    if not any(line.split("\t")[1:2] == [SINK] for line in listed.stdout.splitlines()):
        made = subprocess.run(["pactl", "load-module", "module-null-sink", f"sink_name={SINK}",
                               "sink_properties=device.description=smaltino-car"], capture_output=True, text=True, timeout=30)
        if made.returncode != 0:
            return None
    return SINK


def phone_screen():
    """What the phone shows, as uiautomator tells it: (text or description, centre) for each
    node that says something."""
    for _ in range(5):
        xml = adb("shell", "uiautomator dump /sdcard/auto-dhu-ui.xml >/dev/null 2>&1; cat /sdcard/auto-dhu-ui.xml",
                  check=False, timeout=40).stdout.decode("utf-8", "replace")
        if "<hierarchy" in xml:
            break
        time.sleep(0.5)
    else:
        return []
    try:
        root = ET.fromstring(xml[xml.index("<hierarchy"):])
    except ET.ParseError:
        return []
    found = []
    for node in root.iter("node"):
        words = node.get("text") or node.get("content-desc")
        if words:
            x1, y1, x2, y2 = map(int, re.findall(r"-?\d+", node.get("bounds", "[0,0][0,0]")))
            found.append((words, ((x1 + x2) // 2, (y1 + y2) // 2)))
    return found


def touch(words, seconds=15):
    """A touch on what says `words` on the phone, once it is there; False if it does not come."""
    until = time.monotonic() + seconds
    while time.monotonic() < until:
        for said, (x, y) in phone_screen():
            if said == words:
                adb("shell", "input", "tap", str(x), str(y))
                return True
        time.sleep(0.5)
    return False


def server_up():
    """Whether Android Auto's head unit server listens on the phone (its port, 5277)."""
    out = adb("shell", "ss -ltn", check=False, timeout=30).stdout.decode(errors="replace")
    return any(line.startswith("LISTEN") and re.search(rf"[:\]]{PORT}\s", line) for line in out.splitlines())


def server(action="start"):
    """Android Auto's head unit server on or off, as a person does it: its settings, the menu
    (⋮), "Start head unit server" (or "Stop …"). The menu has these only in its developer mode
    (docs/ANDROID-AUTO-LAB.md, set-up)."""
    up = server_up()
    if action == "status":
        print(f"head unit server: {'running' if up else 'not running'} on {SERIAL}")
        return
    if (action == "start") == up:
        print(f"head unit server: {'already running' if up else 'was not running'}")
        return
    item = "Start head unit server" if action == "start" else "Stop head unit server"
    adb("shell", "input", "keyevent", "KEYCODE_WAKEUP")
    adb("shell", "wm", "dismiss-keyguard", check=False)
    adb("shell", "am", "start", "-W", "-n", SETTINGS, timeout=60)
    try:
        if not touch("More options"):
            raise Failed("Android Auto's settings show no menu (⋮)")
        if not touch(item, seconds=5):
            said = [words for words, _ in phone_screen()]
            adb("shell", "input", "keyevent", "KEYCODE_BACK", check=False)
            if "Developer settings" not in said:
                raise Failed("Android Auto is not in its developer mode: its settings, \"Version\" touched ten times "
                             "(docs/ANDROID-AUTO-LAB.md)")
            raise Failed(f"Android Auto's menu has no \"{item}\": it has {', '.join(said)}")
        until = time.monotonic() + 20
        while server_up() != (action == "start"):
            if time.monotonic() > until:
                raise Failed(f"\"{item}\" touched, but the server is {'still not' if action == 'start' else 'still'} "
                             f"listening on port {PORT} after 20 s")
            time.sleep(0.5)
    finally:
        adb("shell", "input", "keyevent", "KEYCODE_HOME", check=False)
    print(f"head unit server: {'running' if action == 'start' else 'stopped'} on {SERIAL}")


def start(config="default"):
    if running():
        print(f"head unit: already running ({'connected' if connected() else 'not connected'})")
        return
    if not os.access(DHU, os.X_OK):
        raise Failed('the head unit is not installed: sdkmanager --install "extras;google;auto"')
    if not device_up():
        raise Failed(f"{SERIAL} is not up: scripts/android-emulators.sh start auto")
    os.makedirs(LAB, exist_ok=True)
    # It does not outlive a cold start of the emulator: on again, where it is off.
    if not server_up():
        server("start")
    # The phone's head unit server, on this machine's port. (Another forward of that port
    # is moved here: there is one head unit.)
    adb("forward", f"tcp:{PORT}", f"tcp:{PORT}", timeout=30)
    if os.path.exists(LOG) and os.path.getsize(LOG):
        os.replace(LOG, LOG + ".before")
    if os.path.exists(PIPE):
        os.unlink(PIPE)
    os.mkfifo(PIPE, 0o600)
    conf = config if os.path.sep in config else os.path.join(DHU_DIR, "config", f"{config}.ini")
    if not os.path.exists(conf):
        raise Failed(f"no such head unit configuration: {conf}")
    command = [DHU, "-c", conf, "-a"]
    if os.access(DISPLAY, os.X_OK):
        command = [DISPLAY, *command]
    else:
        command.insert(1, "--headless")
    env = dict(os.environ, LD_LIBRARY_PATH=libcxx())
    # What the car says, into its own sound output (the Pulse client in the head unit's
    # sound library takes it from PULSE_SINK).
    car_sink = sink()
    if car_sink:
        env["PULSE_SINK"] = car_sink
    # Its console: the pipe, opened to read and write, so that it never sees the end of it
    # when a command of this script closes its own end.
    console = os.open(PIPE, os.O_RDWR)
    with open(LOG, "ab") as out:
        process = subprocess.Popen(command, stdin=console, stdout=out, stderr=subprocess.STDOUT, cwd=LAB, env=env,
                                   start_new_session=True)
    os.close(console)
    with open(PID, "w") as file:
        file.write(f"{process.pid}\n")
    # with-emu-display execs the head unit: the process ID stays its.
    until = time.monotonic() + 60
    while time.monotonic() < until:
        if process.poll() is not None:
            raise Failed(f"the head unit ended ({process.returncode}): see {LOG}\n" + "\n".join(log_text().splitlines()[-10:]))
        if connected():
            print(f"head unit: running ({process.pid}), connected to {SERIAL}")
            return
        time.sleep(0.5)
    raise Failed(f"the head unit runs ({process.pid}) but has not connected in 60 s: is Android Auto's head unit "
                 f"server on? see {LOG}")


def send(*lines):
    if not running():
        raise Failed("the head unit is not running: scripts/auto-dhu.py start")
    try:
        fd = os.open(PIPE, os.O_WRONLY | os.O_NONBLOCK)
    except OSError as e:
        if e.errno == errno.ENXIO:
            raise Failed("the head unit's console is not open") from e
        raise
    try:
        for line in lines:
            os.write(fd, (line.rstrip("\n") + "\n").encode())
    finally:
        os.close(fd)


def stop():
    pid = running()
    if pid is None:
        print("head unit: was not running")
        return
    try:
        send("quit")
    except Failed:
        pass
    for _ in range(20):
        if running() is None:
            break
        time.sleep(0.5)
    if running() is not None:
        os.kill(pid, signal.SIGTERM)
        for _ in range(20):
            if running() is None:
                break
            time.sleep(0.5)
    if running() is not None:
        raise Failed(f"the head unit ({pid}) is still there after a TERM")
    subprocess.run([ADB, "-s", SERIAL, "forward", "--remove", f"tcp:{PORT}"], capture_output=True, timeout=30)
    print("head unit: stopped")


def shot(path):
    """The car's screen as a PNG: the head unit's own screenshot, written by it."""
    path = os.path.abspath(path)
    if os.path.exists(path):
        os.unlink(path)
    send(f"screenshot {path}")
    until = time.monotonic() + 15
    last = -1
    while time.monotonic() < until:
        size = os.path.getsize(path) if os.path.exists(path) else -1
        if size > 0 and size == last:
            return path
        last = size
        time.sleep(0.3)
    raise Failed(f"the head unit wrote no screenshot to {path}: see {LOG}")


def type_file(path):
    """What FILE holds (its first line), typed on the device: never printed or logged, and
    not on a command line here (it goes to the device's shell through adb's input)."""
    with open(path, encoding="utf-8") as file:
        secret = file.readline().rstrip("\r\n")
    if not secret:
        raise Failed(f"{path} is empty")
    # `input text` takes %s for a space, and has no way to write a % before an s; it types
    # what a keyboard of keys has (ASCII). What the device's shell would read otherwise is quoted.
    if "%s" in secret or not secret.isascii():
        raise Failed(f"what {path} holds cannot be typed by `input text` (a %s in it, or a letter outside ASCII)")
    escaped = secret.replace(" ", "%s")
    done = subprocess.run([ADB, "-s", SERIAL, "shell", "-T"], input=f"input text {shlex.quote(escaped)}\nexit\n".encode(),
                          capture_output=True, timeout=60)
    del secret, escaped
    if done.returncode != 0:
        # (What adb says back cannot hold the text: it is not echoed by a shell without a terminal.)
        raise Failed(f"typing failed ({done.returncode})")


def main(argv):
    if not argv:
        print(__doc__.strip().split("\n\n")[1])
        return 2
    command, rest = argv[0], argv[1:]
    if command == "start":
        config = "default"
        if rest[:1] == ["--config"] and len(rest) == 2:
            config = rest[1]
        elif rest:
            raise Failed("start [--config NAME]")
        start(config)
    elif command == "stop":
        stop()
    elif command == "server" and len(rest) <= 1 and rest[:1] in ([], ["start"], ["stop"], ["status"]):
        server(rest[0] if rest else "start")
    elif command == "status":
        pid = running()
        if pid is None:
            print("stopped")
        else:
            print(f"running ({pid}), {'connected' if connected() else 'not connected'}")
    elif command == "send":
        send(*rest)
    elif command == "tap" and len(rest) == 2:
        send(f"tap {int(rest[0])} {int(rest[1])}")
    elif command == "shot" and len(rest) == 1:
        print(shot(rest[0]))
    elif command == "mic" and len(rest) == 1:
        send(f"mic play {os.path.abspath(rest[0])}")
    elif command == "log":
        n = int(rest[0]) if rest else 40
        print("\n".join(log_text().splitlines()[-n:]))
    elif command == "type-file" and len(rest) == 1:
        type_file(rest[0])
    else:
        print(__doc__.strip().split("\n\n")[1], file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main(sys.argv[1:]))
    except Failed as e:
        print(f"auto-dhu: {e}", file=sys.stderr)
        sys.exit(1)
