#!/usr/bin/env python3
"""Check lab selection before any account, network or database operation."""
import os
import runpy
import subprocess
import unittest
from pathlib import Path
from unittest.mock import Mock, patch
from urllib.parse import urlsplit

scripts = Path(__file__).resolve().parent
which_server = runpy.run_path(str(scripts / "lab-admin.py"))["which_server"]
admin = runpy.run_path(str(scripts / "lab-proxy.py"))["Handler"].admin


class Selection(unittest.TestCase):
    def setUp(self):
        env = patch.dict(os.environ, {}, clear=True)
        env.start()
        self.addCleanup(env.stop)
        self.rejected = set()
        commands = patch("subprocess.run", side_effect=self.lookup)
        commands.start()
        self.addCleanup(commands.stop)

    def lookup(self, args, *, env, **options):
        self.assertEqual(args, [str(scripts / "lab.sh"), "url"])
        server = env["LAB_SERVER"]
        if server in self.rejected:
            raise subprocess.CalledProcessError(1, args)
        port = env.get("LAB_PORT", "1234")
        return subprocess.CompletedProcess(args, 0, stdout=f"http://{server}.invalid:{port}\n")

    def test_infer_server(self):
        for server in ("asaroton", "synapse", "restarts", "next", "trial"):
            with self.subTest(server=server):
                url = f"http://{server}.invalid:1234"
                os.environ["SMALTINO_LAB_URL"] = url + "/"
                self.assertEqual(which_server(), (server, url))

    def test_unavailable_candidate(self):
        self.rejected.add("restarts")
        os.environ["SMALTINO_LAB_URL"] = "http://next.invalid:1234"
        self.assertEqual(which_server()[0], "next")
        os.environ["SMALTINO_LAB_URL"] = "http://restarts.invalid:1234"
        with self.assertRaises(SystemExit):
            which_server()

    def test_override_needs_name(self):
        os.environ.update(LAB_PORT="4567", SMALTINO_LAB_URL="http://asaroton.invalid:4567")
        with self.assertRaises(SystemExit):
            which_server()
        os.environ["LAB_SERVER"] = "asaroton"
        self.assertEqual(which_server(), ("asaroton", "http://asaroton.invalid:4567"))

    def test_named_server(self):
        os.environ["LAB_SERVER"] = "trial"
        self.assertEqual(which_server()[0], "trial")
        for wrong in ("http://next.invalid:1234", "/", ""):
            with self.subTest(wrong=wrong), self.assertRaises(SystemExit):
                os.environ["SMALTINO_LAB_URL"] = wrong
                which_server()

    def test_proxy_supplies_its_upstream(self):
        url = "http://trial.invalid:1234"
        os.environ.update(LAB_SERVER="next", SMALTINO_LAB_URL="http://next.invalid:1234")
        with patch.dict(admin.__globals__, LAB="trial", UPSTREAM=urlsplit(url)), \
                patch("subprocess.run", return_value=subprocess.CompletedProcess([], 0, "", "")) as call:
            admin(Mock(), b'{"do":"lock","user":"@test:invalid"}')
            env = call.call_args.kwargs["env"]
            self.assertEqual((env["LAB_SERVER"], env["SMALTINO_LAB_URL"]), ("trial", url))


if __name__ == "__main__":
    unittest.main()
