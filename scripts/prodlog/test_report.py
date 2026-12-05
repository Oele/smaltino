#!/usr/bin/env python3
"""Tests of the morning digest's comparisons, on the collector's output for the made-up log
of test_collect.py.

    python3 scripts/prodlog/test_report.py
"""
import contextlib
import copy
import importlib.util
import io
import json
import pathlib
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

HERE = pathlib.Path(__file__).resolve().parent


def load(name):
    spec = importlib.util.spec_from_file_location(name, HERE / f"{name}.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


report = load("report")
tests = load("test_collect")
SLIDING = "POST " + tests.SLIDING


class Digest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        with tempfile.TemporaryDirectory() as folder:
            cls.day = tests.collect.collect(tests.fixture(folder), 24, tests.NOW)

    def quiet(self):
        """Today's output without the loop, which stands out every day it happens."""
        cur = copy.deepcopy(self.day)
        cur["loops"] = []
        return cur

    def test_first_run(self):
        lines = report.digest(self.day, None)
        self.assertIn(f"loop: smaltino-native {SLIDING}: 1 client(s) over 30/min, highest 50/min, 1 minute(s) over", lines)
        self.assertIn(f"5xx: smaltino-native {SLIDING} 502 x5 (first run)", lines)
        self.assertFalse(any(line.startswith("4xx") for line in lines))  # all under 20

    def test_nothing_stands_out(self):
        self.assertEqual(report.digest(self.quiet(), self.quiet()), [])

    def test_loop_every_day(self):
        self.assertTrue(any(line.startswith("loop: ") for line in report.digest(self.day, self.day)))

    def test_new_5xx(self):
        prev = self.quiet()
        prev["top_5xx"] = []
        self.assertEqual(report.digest(self.quiet(), prev), [f"5xx: smaltino-native {SLIDING} 502 x5 (new)"])

    def test_4xx_that_grew(self):
        cur, prev = self.quiet(), self.quiet()
        entry = {"kind": "sdk", "endpoint": "GET /_matrix/client/v3/keys/query", "status": 429, "count": 50}
        cur["top_4xx"].append(entry)
        prev["top_4xx"].append(dict(entry, count=10))
        self.assertEqual(report.digest(cur, prev), ["4xx: sdk GET /_matrix/client/v3/keys/query 429 x50 (day before 10)"])
        prev["top_4xx"][-1]["count"] = 30
        self.assertEqual(report.digest(cur, prev), [])
        # Other clients' 4xx are not smaltino's users' problem.
        cur["top_4xx"][-1]["kind"] = prev["top_4xx"][-1]["kind"] = "browser-other"
        prev["top_4xx"][-1]["count"] = 1
        self.assertEqual(report.digest(cur, prev), [])

    def test_window_scaling(self):
        cur, prev = self.quiet(), self.quiet()
        entry = {"kind": "sdk", "endpoint": "GET /_matrix/client/v3/keys/query", "status": 429, "count": 50}
        cur["top_4xx"].append(entry)
        prev["top_4xx"].append(dict(entry, count=40))
        prev["hours"] = 48  # 20 a day
        self.assertIn("4xx: sdk GET /_matrix/client/v3/keys/query 429 x50 (day before 40)", report.digest(cur, prev))

    def test_empty_log(self):
        cur = self.quiet()
        cur["log"]["matrix_requests"] = 0
        self.assertTrue(report.digest(cur, self.quiet())[0].startswith("no Matrix requests"))

    def test_ssh_errors_hide_the_host(self):
        host = {"name": "first", "ssh": "root@host.example.org"}
        message = report.hide(host, "ssh: connect to host host.example.org port 22: Connection refused (192.0.2.4)")
        self.assertEqual(message, "ssh: connect to host first port 22: Connection refused (<address>)")

    def test_journal_digest_and_source_change(self):
        day = tests.run_journal([tests.envelope(tests.native_event())] * 19 + [
            tests.envelope(tests.native_event(errcode="M_FORBIDDEN")),
            tests.envelope(tests.native_event(errcode="M_PRIVATE_SECRET"))])
        with tempfile.TemporaryDirectory() as folder:
            root = pathlib.Path(folder)
            aggregate = root / "journal.json"
            aggregate.write_text(json.dumps(day))
            # Historical nginx collectors do not label their source.
            old = self.quiet()
            old["log"].pop("source", None)
            old["top_4xx"] = day["top_4xx"]
            report.keep(root / "state" / "first", "2000-01-01", old)
            args = ["report.py", "--config", str(root / "none.toml"), "--from", f"first={aggregate}", "--dry-run"]
            with mock.patch.object(report, "LAB", root), mock.patch.object(sys, "argv", args):
                with contextlib.redirect_stdout(io.StringIO()) as out:
                    report.main()
                text = out.getvalue()
                self.assertIn("first run with this log source", text)
                self.assertIn("21 without client identity", text)
                self.assertIn("400 x21 (first run), M_UNKNOWN_POS x19, M_FORBIDDEN x1, {other} x1", text)
                self.assertNotIn("M_PRIVATE_SECRET", text)
                self.assertNotIn("$http_origin", text)
                self.assertNotIn("$request_time", text)
                report.keep(root / "state" / "first", "2000-01-02", day)
                with contextlib.redirect_stdout(io.StringIO()) as out:
                    report.main()
                self.assertIn("nothing stands out", out.getvalue())

    def test_from_file(self):
        with tempfile.TemporaryDirectory() as folder:
            path = pathlib.Path(folder) / "first.json"
            path.write_text(json.dumps(self.day))
            out = subprocess.run(
                [sys.executable, str(HERE / "report.py"), "--dry-run", "--config", str(pathlib.Path(folder) / "none.toml"),
                 "--from", f"first={path}"],
                capture_output=True, text=True, timeout=60, check=True,
            ).stdout
        self.assertTrue(out.startswith("prodlog, last 24 h\nfirst: 138 Matrix requests (smaltino-web 11, smaltino-native 122,"))
        self.assertIn("  - loop: smaltino-native", out)


if __name__ == "__main__":
    unittest.main()
