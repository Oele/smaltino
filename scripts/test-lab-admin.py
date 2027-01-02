#!/usr/bin/env python3
"""Check lab selection before account, restart or mail operations."""
import os
import runpy
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import Mock, patch
from urllib.parse import urlsplit

scripts = Path(__file__).resolve().parent
lab_admin = runpy.run_path(str(scripts / "lab-admin.py"))
which_server = lab_admin["which_server"]
fixture_dir = lab_admin["fixture_dir"]
Handler = runpy.run_path(str(scripts / "lab-proxy.py"))["Handler"]
admin = Handler.admin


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

    def test_fixture_selection(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp).resolve()
            local, primary = root / "local", root / "primary"
            local.mkdir()
            primary.mkdir()
            alias = root / "linked lab"
            alias.symlink_to(primary, target_is_directory=True)
            with patch.dict(fixture_dir.__globals__, LAB=str(local)):
                for server in ("asaroton", "synapse", "restarts", "next", "trial"):
                    for named in ("", server):
                        for override in ("", str(alias)):
                            with self.subTest(server=server, named=named, override=override):
                                os.environ.update(LAB_SERVER=named, LAB_ASAROTON_DIR=override,
                                                  SMALTINO_LAB_URL=f"http://{server}.invalid:1234")
                                selected, _ = which_server()
                                expected = primary if server == "asaroton" and override else local
                                self.assertEqual(fixture_dir(selected), str(expected))

    def test_unavailable_primary_directory(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp).resolve()
            (root / "file").touch()
            (root / "link").symlink_to(root / "absent")
            with patch.dict(fixture_dir.__globals__, LAB=str(root)):
                for override in ("relative", root / "absent", root / "link", root / "file"):
                    with self.subTest(override=override):
                        os.environ["LAB_ASAROTON_DIR"] = str(override)
                        with self.assertRaises(SystemExit):
                            fixture_dir("asaroton")
                        self.assertEqual(fixture_dir("next"), str(root))
                self.assertFalse((root / "absent").exists())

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


class ProxyTarget(unittest.TestCase):
    def test_restart_and_mail_use_the_proxy_address(self):
        url = "http://localhost:17001"
        with patch.dict(Handler.lab.__globals__, LAB="trial", UPSTREAM=urlsplit(url + "/")), \
                patch("subprocess.run", return_value=subprocess.CompletedProcess([], 0, "", "")) as call:
            handler = Mock(path="/_proxy/mail?to=test")
            prefix = [str(scripts / "lab.sh"), "--proxy-url", url]
            Handler.lab(handler, b'{"restart":["restart-server","freeze","5"]}')
            self.assertEqual(call.call_args.args[0], [*prefix, "restart-server", "freeze", "5"])
            self.assertEqual(call.call_args.kwargs["env"]["LAB_SERVER"], "trial")
            Handler.mail(handler)
            self.assertEqual(call.call_args.args[0], [*prefix, "mail"])
            self.assertEqual(call.call_args.kwargs["env"]["LAB_SERVER"], "trial")
            self.assertEqual(handler.answer_json.call_args.args[0], 501)

    def test_failed_mail_lookup_never_reads_its_output(self):
        handler = Mock(path="/_proxy/mail?to=test")
        with patch.dict(Handler.mail.__globals__, LAB="next", UPSTREAM=urlsplit("http://localhost:17001")), \
                patch("subprocess.run", return_value=subprocess.CompletedProcess([], 1, "/unused", "")), \
                patch("os.path.isdir", return_value=False) as directory:
            Handler.mail(handler)
            directory.assert_not_called()
            self.assertEqual(handler.answer_json.call_args.args[0], 500)


if __name__ == "__main__":
    unittest.main()
