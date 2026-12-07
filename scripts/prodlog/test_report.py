#!/usr/bin/env python3
"""Tests of the morning digest's comparisons, on the collector's output for the made-up log
of test_collect.py.

    python3 scripts/prodlog/test_report.py
"""
import contextlib
import copy
import datetime as dt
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

    def test_remote_collector_requires_the_journal_before_any_read(self):
        private_detail = "root@private.example and private details from the forced command"
        host = {"name": "first", "ssh": "root@private.example", "port": 2200}
        with mock.patch.object(subprocess, "run", return_value=subprocess.CompletedProcess([], 2, "", private_detail)) as invoke:
            data, message = report.run_collector(host, 48, "/key")
        self.assertIsNone(data)
        self.assertEqual(invoke.call_args.args[0][-6:], ["-p", "2200", "--", host["ssh"], "journal", "48"])
        self.assertEqual(invoke.call_args.kwargs["stdin"], subprocess.DEVNULL)
        self.assertIn("Asaroton journal unavailable (collector exit 2)", message)
        self.assertNotIn(private_detail, message)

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

    def run_report(self, folder, **sources):
        args = [sys.executable, str(HERE / "report.py"), "--config", str(folder / "none.toml"),
                "--state-dir", str(folder / "state")]
        for name, data in sources.items():
            path = folder / f"{name}.json"
            path.write_text(json.dumps(data))
            args.extend(["--from", f"{name}={path}"])
        return subprocess.run(args, capture_output=True, text=True, timeout=60)

    def test_only_observed_journal_requests_can_replace_todays_report(self):
        journal = tests.run_journal([tests.envelope(tests.native_event())])
        old = copy.deepcopy(self.day)
        old["log"].pop("source", None)
        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp)
            days = root / "state" / "first"
            days.mkdir(parents=True)
            today = days / f"{dt.date.today()}.json"
            old_bytes = json.dumps(old, indent=2).encode()
            today.write_bytes(old_bytes)
            for name, candidate in [
                ("nginx", self.day),
                ("unmarked", old),
                ("unrecognised", {"log": {"source": "not-a-known-source"}}),
                ("unreadable", tests.run_journal(["malformed"])),
                ("no request records", tests.run_journal([tests.envelope("service started")])),
                ("no count", {"log": {"source": "asaroton-journal"}}),
                ("count without a read", {**journal, "log": {**journal["log"], "lines": 0}}),
                ("read error", {**journal, "log": {**journal["log"], "errors": ["read error"]}}),
            ]:
                with self.subTest(name=name):
                    run = self.run_report(root, first=candidate)
                    self.assertNotEqual(run.returncode, 0)
                    self.assertIn("first: collector failed:", run.stdout)
                    self.assertNotIn("Matrix requests", run.stdout)
                    self.assertNotIn("nothing stands out", run.stdout)
                    self.assertEqual(list(days.iterdir()), [today])
                    self.assertEqual(today.read_bytes(), old_bytes)
            run = self.run_report(root, first=journal, second=old)
            self.assertNotEqual(run.returncode, 0)
            self.assertIn("first: 1 Matrix requests", run.stdout)
            self.assertIn("second: collector failed:", run.stdout)
            self.assertEqual(json.loads(today.read_bytes()), journal)
            retained, = days.glob(f"{dt.date.today()}.previous-*.json")
            self.assertEqual(retained.read_bytes(), old_bytes)
            self.assertFalse((root / "state" / "second").exists())
            with mock.patch.object(report, "KEEP_DAYS", 1):
                report.keep(days, (dt.date.today() + dt.timedelta(days=1)).isoformat(), journal)
            self.assertFalse(retained.exists())

    def test_only_other_requests_in_a_readable_journal(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp)
            day = tests.run_journal([tests.envelope(tests.native_event(route="/health"))])
            run = self.run_report(root, first=day)
            self.assertEqual(run.returncode, 0, run.stderr)
            self.assertIn("first: 0 Matrix requests", run.stdout)
            self.assertIn("[asaroton-journal]", run.stdout)
            self.assertIn("no usable Origin observed in this window", run.stdout)
            self.assertEqual(json.loads((root / "state" / "first" / f"{dt.date.today()}.json").read_bytes()), day)

    def test_mixed_origin_windows_label_the_unattributed_browser_traffic(self):
        day = tests.run_journal([tests.envelope(tests.native_event(agent=tests.FIREFOX, origin=tests.WEB)),
                                 tests.envelope(tests.native_event(agent=tests.FIREFOX))])
        text = report.summary(day)
        self.assertIn("smaltino-web 1", text)
        self.assertIn("browser-noref 1", text)
        self.assertIn("cannot be attributed to an app", text)
        self.assertNotIn("no usable Origin observed in this window", text)

    def test_local_command_receives_only_hours_and_no_input(self):
        journal = tests.run_journal([tests.envelope(tests.native_event())])
        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp)
            command = root / "collector ; literal name"
            command.write_text(f"#!{sys.executable}\nimport sys\n"
                               "assert sys.argv[1:] == ['7'] and not sys.stdin.read()\n"
                               f"print({json.dumps(journal)!r})\n")
            command.chmod(0o700)
            config = root / "hosts.toml"
            config.write_text('[[host]]\nname="first"\ncommand = ' + json.dumps([str(command)]) + '\n')
            args = [sys.executable, str(HERE / "report.py"), "--config", str(config), "--state-dir", str(root / "state"), "--hours", "7"]
            run = subprocess.run(args, input="not for the collector", capture_output=True, text=True, timeout=60)
            self.assertEqual(run.returncode, 0, run.stderr)
            self.assertIn("first: 1 Matrix requests", run.stdout)
            for entry in ['command = "echo hello"', 'command = ["relative"]', 'command = []',
                          'command = ["/path"]\nssh="root@example.org"', '']:
                with self.subTest(entry=entry):
                    config.write_text('[[host]]\nname="first"\n' + entry)
                    with self.assertRaises(SystemExit):
                        report.load_hosts(config)


if __name__ == "__main__":
    unittest.main()
