#!/usr/bin/env python3
"""Test site discovery and HTTPS verification without a running server."""
import importlib.util
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

sys.dont_write_bytecode = True
script = Path(__file__).resolve().with_name("install-links.py")
spec = importlib.util.spec_from_file_location("install_links", script)
links = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = links
spec.loader.exec_module(links)
deploy = script.parents[1] / "deploy"
site = deploy / "links.smaltino.org.conf"
other = deploy / "chat.cluephone.org.conf"


class SiteDiscovery(unittest.TestCase):
    unrelated = (f"# configuration file {other}:\n"
                 "    # server_name links.smaltino.org;\n"
                 "    server_name links.smaltino.org.example;\n")
    active = f"# configuration file {site}:\n" + site.read_text()

    def test_http_and_https_share_one_site(self):
        self.assertEqual(links.find_site(self.unrelated + self.active), site)

    def test_missing_or_ambiguous_site(self):
        with self.assertRaises(RuntimeError):
            links.find_site(self.unrelated)
        with self.assertRaises(RuntimeError):
            links.find_site(self.active + self.unrelated + "    server_name links.smaltino.org;\n")


class LocalSources(unittest.TestCase):
    def test_pinned_deploy_and_bad_checksum(self):
        with tempfile.TemporaryDirectory() as tmp, patch.object(links, "fetch") as fetch:
            target = Path(tmp)
            links.stage(target, deploy)
            files = [p for p in target.rglob("*") if p.is_file()]
            self.assertEqual(len(files), 7)
            for path in files:
                self.assertEqual(path.read_bytes(), (deploy / path.relative_to(target)).read_bytes())
            with patch.dict(links.SHA256, {site.name: "00" * 32}), self.assertRaises(RuntimeError):
                links.stage(target, deploy)
            fetch.assert_not_called()


class PublicResponses(unittest.TestCase):
    def test_redirect_is_rejected(self):
        with patch.object(links.http.client, "HTTPSConnection") as connect:
            connection = connect.return_value
            connection.getresponse.return_value.status = 302
            with self.assertRaises(RuntimeError):
                links.fetch("https://links.smaltino.org/oauth?code=example")
            connection.request.assert_called_once_with("GET", "/oauth?code=example")
            connection.close.assert_called_once()

    def setUp(self):
        files = {
            "index.html": "text/html",
            "links.js": "text/javascript",
            "links.css": "text/css",
            "favicon.svg": "image/svg+xml",
            ".well-known/assetlinks.json": "application/json",
            ".well-known/apple-app-site-association": "application/json",
        }
        self.responses = {}
        for name, media in files.items():
            path = "/" if name == "index.html" else "/" + name
            self.responses[path] = (deploy / "sign-in-links" / name).read_bytes(), media
        self.responses["/oauth"] = b"Open Smaltino and start signing in again.\n", "text/plain"
        self.seen = []

    def fetch(self, url):
        address, _, query = url.partition("?")
        host = "https://links.smaltino.org"
        self.assertTrue(address.startswith(host + "/"))
        path = address[len(host):]
        self.assertEqual(bool(query), path == "/oauth")
        self.seen.append(path)
        return self.responses[path]

    def test_all_public_files_and_callback(self):
        with patch.object(links, "fetch", self.fetch):
            links.verify(deploy)
        self.assertCountEqual(self.seen, self.responses.keys())

    def test_reject_wrong_body_or_type(self):
        for path, (body, media) in list(self.responses.items()):
            for bad in ((b"unexpected", media), (body, "application/octet-stream")):
                with self.subTest(path=path, media=bad[1]), patch.object(links, "fetch", self.fetch):
                    with patch.dict(self.responses, {path: bad}), self.assertRaises(RuntimeError):
                        links.verify(deploy)


if __name__ == "__main__":
    unittest.main()
