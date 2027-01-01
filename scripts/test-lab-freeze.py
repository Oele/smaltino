#!/usr/bin/env python3
"""Check the freeze branch on disposable children only. Linux, no lab or network."""
import contextlib
import ctypes
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile
import time

if not __debug__ or __name__ != "__main__":
    raise SystemExit("run as a standalone test with assertions on")

source = Path(__file__).with_name("lab.sh").read_text()
start = source.index("\n        freeze)\n", source.index("asaroton_restart_server() {"))
freeze = source[start:source.index('        *) echo "restart-server', start)]
# Never run a delayed numeric signal against a process that may already be gone.
assert "kill " not in freeze and "os.pidfd_open(" in freeze
assert ctypes.CDLL(None).prctl(36, 1, 0, 0, 0) == 0  # adopt and reap detached test callbacks


@contextlib.contextmanager
def child(folder, config_name="restarts.toml"):
    config = folder / config_name
    record = folder / "restarts.pid"
    code = "import os; os.write(1, b'R'); os.read(0, 1)"
    with subprocess.Popen([sys.executable, "-IB", "-c", code, "--config", config],
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE) as proc:
        assert proc.stdout.read(1) == b"R"
        fd = os.pidfd_open(proc.pid)
        try:
            record.write_text(f"{proc.pid}\n")
            yield proc, fd
        finally:
            if proc.poll() is None:
                signal.pidfd_send_signal(fd, signal.SIGCONT)
                proc.stdin.close()
                proc.wait(timeout=3)
            os.close(fd)


def state(fd, mode, expected):
    for _ in range(200):
        event = os.waitid(os.P_PIDFD, fd, mode | os.WNOHANG)
        if event is not None:
            assert event.si_status == expected
            return
        time.sleep(0.005)
    raise AssertionError("missing process transition")


def reap():
    for _ in range(300):
        pid, status = os.waitpid(-1, os.WNOHANG)
        if pid:
            assert os.waitstatus_to_exitcode(status) == 0
            return
        time.sleep(0.005)
    raise AssertionError("callback did not exit after its target")


def request(folder, seconds):
    return subprocess.run(
        ["/bin/bash", "scripts/lab.sh", "--proxy-url", "http://localhost:19001",
         "restart-server", "freeze", seconds],
        env={"PATH": os.defpath, "LAB_SERVER": "restarts", "LAB_PORT": "19001"},
        cwd=folder.parent, capture_output=True, timeout=4,
    )


def lose_watcher(target):
    # The helper has exited. The detached watcher is now our direct child.
    children = Path(f"/proc/self/task/{os.getpid()}/children")
    pid, = set(map(int, children.read_text().split())) - {target.pid}
    fd = os.pidfd_open(pid)
    try:
        assert os.waitid(os.P_PIDFD, fd, os.WEXITED | os.WNOHANG | os.WNOWAIT) is None
        signal.pidfd_send_signal(fd, signal.SIGKILL)
        assert os.waitstatus_to_exitcode(os.waitpid(pid, 0)[1]) == -signal.SIGKILL
    finally:
        os.close(fd)


with tempfile.TemporaryDirectory() as root:
    folder = Path(root).resolve() / ".lab"
    folder.mkdir()
    scripts = folder.parent / "scripts"
    scripts.mkdir()
    (scripts / "lab.sh").write_text(source)
    (scripts / "lab-noegress.sh").write_text("NOEGRESS=unused\n")
    (scripts / "at-work.sh").write_text("#!/bin/sh\nexit 0\n")
    (scripts / "at-work.sh").chmod(0o700)
    (folder / "restarts.toml").write_text('[listeners.client]\nbind = "127.0.0.1:19001"\n')
    with child(folder, "other.toml") as (proc, fd):
        result = request(folder, "0.5")
        assert result.returncode != 0 and b"does not match" in result.stderr
        assert os.waitid(os.P_PIDFD, fd, os.WSTOPPED | os.WNOHANG) is None
    with child(folder) as (proc, fd):
        assert request(folder, "0").returncode == 0
        state(fd, os.WSTOPPED, signal.SIGSTOP)
        lose_watcher(proc)
        state(fd, os.WCONTINUED, signal.SIGCONT)
        reap()  # the backup

        signal.pidfd_send_signal(fd, signal.SIGSTOP)
        state(fd, os.WSTOPPED, signal.SIGSTOP)
        result = request(folder, "0")
        assert result.returncode != 0 and b"already stopped" in result.stderr
        assert os.waitid(os.P_PIDFD, fd, os.WCONTINUED | os.WNOHANG) is None
        signal.pidfd_send_signal(fd, signal.SIGCONT)
        state(fd, os.WCONTINUED, signal.SIGCONT)
        assert request(folder, "-1").returncode != 0
        assert os.waitid(os.P_PIDFD, fd, os.WSTOPPED | os.WNOHANG) is None
        assert request(folder, "0.5").returncode == 0
        state(fd, os.WSTOPPED, signal.SIGSTOP)
        state(fd, os.WCONTINUED, signal.SIGCONT)
        reap()
    with child(folder) as (proc, fd):
        assert request(folder, "0").returncode == 0
        state(fd, os.WSTOPPED, signal.SIGSTOP)
        # An earlier watcher must never wake a second freeze.
        result = request(folder, "0")
        assert result.returncode != 0 and b"already in progress" in result.stderr
        signal.pidfd_send_signal(fd, signal.SIGKILL)
        assert proc.wait(timeout=3) == -signal.SIGKILL
        with child(folder) as (replacement, other):
            signal.pidfd_send_signal(other, signal.SIGSTOP)
            state(other, os.WSTOPPED, signal.SIGSTOP)
            reap()
            assert os.waitid(os.P_PIDFD, other, os.WCONTINUED | os.WNOHANG) is None
            signal.pidfd_send_signal(other, signal.SIGCONT)
            state(other, os.WCONTINUED, signal.SIGCONT)
