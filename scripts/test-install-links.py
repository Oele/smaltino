#!/usr/bin/env python3
"""Exercise the link site upgrade on disk without nginx, root or a network."""
import importlib.util
import os
from pathlib import Path
import stat
import sys
import tempfile
import unittest
from unittest.mock import DEFAULT, patch

sys.dont_write_bytecode = True
script = Path(__file__).resolve().with_name("install-links.py")
spec = importlib.util.spec_from_file_location("install_links", script)
links = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = links
spec.loader.exec_module(links)

DEPLOY = script.parent.parent / "deploy"
CONF = (DEPLOY / "links.smaltino.org.conf").read_bytes()
# Reconstruct the sign-in-only site (4ca4d24) without requiring a Git checkout.
OLD_CONF = CONF[:CONF.index(b"    # A link to a room")] + CONF[CONF.index(b"    location = /oauth"):]
SIDE_CONF = CONF.replace(b"try_files /index.html =404;", b"try_files /smaltino-links.html =404;")
ANDROID = ".well-known/assetlinks.json"
APPLE = ".well-known/apple-app-site-association"
FILES = ("index.html", "links.js", "links.css", "favicon.svg", ANDROID, APPLE)
ROOT_RULE = b'{ "/": "/", "#": "/?*" }'
OLD_ASSOCIATIONS = {
    ANDROID: (DEPLOY / "sign-in-links" / ANDROID).read_bytes().replace(b",\n          " + ROOT_RULE, b""),
    APPLE: (DEPLOY / "sign-in-links" / APPLE).read_bytes().replace(b", " + ROOT_RULE, b""),
}


def snapshot(folder):
    def content(path):
        if path.is_symlink():
            return os.readlink(path)
        if path.is_file():
            return path.read_bytes()

    return {p.relative_to(folder): (p.lstat().st_mode, content(p)) for p in folder.rglob("*")}


class Upgrade(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.host = Path(tmp.name) / "host"
        self.backups = Path(tmp.name) / "backups"
        self.root = self.host / "www"
        self.root.mkdir(mode=0o700, parents=True)
        (self.root / ".well-known").mkdir(mode=0o700)
        for name, old in OLD_ASSOCIATIONS.items():
            (self.root / name).write_bytes(old)
        (self.root / "other").write_bytes(b"untouched")
        self.conf = self.host / "enabled"
        (self.host / "available").write_bytes(OLD_CONF)
        self.conf.symlink_to("available")
        mocks = patch.multiple(links, nginx_test=DEFAULT, reload_nginx=DEFAULT,
                               verify=DEFAULT, time=DEFAULT)
        self.addCleanup(mocks.stop)
        self.calls = mocks.start()

    def install(self, apply=True, **options):
        with patch.object(links, "print", create=True):
            links.install(DEPLOY, self.root, self.conf, self.backups, apply, **options)

    def test_preview_makes_no_changes(self):
        before = snapshot(self.host.parent)
        self.install(apply=False)
        self.assertEqual(snapshot(self.host.parent), before)
        self.calls["reload_nginx"].assert_not_called()
        self.calls["verify"].assert_not_called()

    def test_upgrade_and_repeat(self):
        frontend = self.host / "stream.d" / "https.conf"
        frontend.parent.mkdir()
        tls = b"server {\n    listen 443 ssl;\n    server_name links.smaltino.org;\n    proxy_pass 127.0.0.1:10080;\n}\n"
        frontend.write_bytes(tls)

        def discover():
            return links.find_site("".join(
                f"# configuration file {path}:\n{path.read_text()}\n"
                for path in (frontend, self.conf)))

        self.assertEqual(discover(), self.conf)
        self.install()
        self.assertEqual(frontend.read_bytes(), tls)
        self.assertEqual(discover(), self.conf)
        self.assertEqual(os.readlink(self.conf), "available")
        self.assertEqual(self.conf.read_bytes(), CONF)
        for name in FILES:
            path = self.root / name
            self.assertEqual(path.read_bytes(), (DEPLOY / "sign-in-links" / name).read_bytes())
            self.assertEqual(stat.S_IMODE(path.stat().st_mode), 0o644)
            self.assertEqual(stat.S_IMODE(path.parent.stat().st_mode), 0o755)
        self.assertEqual((self.root / "other").read_bytes(), b"untouched")
        saved = {p.read_bytes() for p in self.backups.rglob("*") if p.is_file()}
        self.assertTrue({OLD_CONF, *OLD_ASSOCIATIONS.values()} <= saved)
        self.calls["verify"].assert_called_once_with(DEPLOY)
        before = snapshot(self.host.parent)
        self.install()
        self.assertEqual(snapshot(self.host.parent), before)
        self.calls["reload_nginx"].assert_called_once()
        self.assertEqual(self.calls["verify"].call_count, 2)

    def test_asset_only_update_retries_https_without_reload(self):
        self.conf.write_bytes(CONF)
        self.calls["verify"].side_effect = [OSError("temporarily unavailable"), None]
        self.install()
        self.assertEqual(self.calls["verify"].call_count, 2)
        self.calls["reload_nginx"].assert_not_called()
        self.assertEqual((self.root / ANDROID).read_bytes(), (DEPLOY / "sign-in-links" / ANDROID).read_bytes())

    def test_keep_inactive_local_index_on_upgrade_and_repeat(self):
        index = self.root / "index.html"
        index.write_bytes(b"local home page")
        index.chmod(0o640)
        original = index.stat()
        before = snapshot(self.host.parent)
        self.install(apply=False)
        self.assertEqual(snapshot(self.host.parent), before)
        self.calls["verify"].assert_not_called()
        self.install()
        self.assertEqual(self.conf.read_bytes(), SIDE_CONF)
        page = self.root / "smaltino-links.html"
        self.assertEqual(page.read_bytes(), (DEPLOY / "sign-in-links" / "index.html").read_bytes())
        self.assertEqual(stat.S_IMODE(page.stat().st_mode), 0o644)
        self.assertTrue(os.path.samestat(index.stat(), original))
        self.assertEqual(index.stat().st_mode, original.st_mode)
        self.assertEqual(index.read_bytes(), b"local home page")

        for remove in (False, True):
            if remove:
                index.unlink()
            before = snapshot(self.host.parent)
            self.install()
            self.assertEqual(snapshot(self.host.parent), before)
        self.calls["reload_nginx"].assert_called_once()
        self.assertEqual(self.calls["verify"].call_count, 3)

    def assert_refused(self, **options):
        before = snapshot(self.host.parent)
        with self.assertRaises(RuntimeError) as error:
            self.install(**options)
        self.assertEqual(snapshot(self.host.parent), before)
        self.calls["reload_nginx"].assert_not_called()
        self.calls["verify"].assert_not_called()
        return str(error.exception)

    def test_refuse_edits_to_either_active_page(self):
        for config, name in ((CONF, "index.html"), (SIDE_CONF, "smaltino-links.html")):
            with self.subTest(page=name):
                self.conf.write_bytes(config)
                page = self.root / name
                page.write_bytes(b"edited")
                self.assertIn(str(page), self.assert_refused())
                page.unlink()

    def test_report_all_conflicts_including_occupied_alternate_path(self):
        (self.root / "index.html").write_bytes(b"local home page")
        conflicts = [self.root / name for name in ("smaltino-links.html", "links.js", APPLE)]
        for path in conflicts:
            path.write_bytes(b"local edits")
        message = self.assert_refused()
        for path in conflicts:
            self.assertIn(str(path), message)

    def test_refuse_changed_config(self):
        self.conf.write_bytes(OLD_CONF.replace(b"listen 80;", b"listen 8080;"))
        self.assert_refused()

    def test_refuse_changed_app_identity(self):
        (self.root / APPLE).write_bytes(OLD_ASSOCIATIONS[APPLE].replace(b"net.oele", b"net.other"))
        self.assert_refused()

    def edit_site(self):
        edits = {
            self.conf: b"# Local settings\n" + OLD_CONF,
            self.root / "links.js": b"// local script",
            self.root / "links.css": b"/* local style */",
            self.root / ANDROID: OLD_ASSOCIATIONS[ANDROID] + b"\n",
            self.root / APPLE: OLD_ASSOCIATIONS[APPLE] + b"\n",
        }
        for path, data in edits.items():
            path.write_bytes(data)
        return edits

    def test_overwrite_local_requires_opt_in_and_backs_up_edits(self):
        edits = self.edit_site()
        self.assert_refused()
        before = snapshot(self.host.parent)
        self.install(apply=False, overwrite_local=True)
        self.assertEqual(snapshot(self.host.parent), before)
        self.calls["reload_nginx"].assert_not_called()
        self.calls["verify"].assert_not_called()

        self.install(overwrite_local=True)
        self.assertEqual(os.readlink(self.conf), "available")
        self.assertEqual(self.conf.read_bytes(), CONF)
        for name in FILES:
            self.assertEqual((self.root / name).read_bytes(), (DEPLOY / "sign-in-links" / name).read_bytes())
        self.assertEqual((self.root / "other").read_bytes(), b"untouched")
        backup, = self.backups.iterdir()
        for path, data in edits.items():
            name = links.CONF if path == self.conf else path.name
            self.assertEqual((backup / name).read_bytes(), data)
        before = snapshot(self.host.parent)
        self.install(overwrite_local=True)
        self.assertEqual(snapshot(self.host.parent), before)
        self.calls["reload_nginx"].assert_called_once()
        self.assertEqual(self.calls["verify"].call_count, 2)

    def test_overwrite_local_replaces_and_backs_up_regular_index(self):
        index = self.root / "index.html"
        index.write_bytes(b"old local page")
        self.install(overwrite_local=True)
        backup, = self.backups.iterdir()
        self.assertEqual((backup / index.name).read_bytes(), b"old local page")
        self.assertEqual(index.read_bytes(), (DEPLOY / "sign-in-links" / index.name).read_bytes())
        self.assertEqual(self.conf.read_bytes(), CONF)
        self.assertFalse((self.root / "smaltino-links.html").exists())

    def test_overwrite_local_refuses_unrelated_or_shared_nginx_config(self):
        cases = {
            "main": b"events {}\nhttp {}\n",
            "different host": OLD_CONF.replace(b"links.smaltino.org", b"other.example"),
            "shared": OLD_CONF + b"\nserver { listen 80; server_name other.example; }\n",
            "top-level directive": b"include other-sites/*.conf;\n" + OLD_CONF,
            "unnamed server": OLD_CONF + b"\nserver { listen 8100; }\n",
            "alias": OLD_CONF.replace(b"server_name links.smaltino.org;",
                                      b"server_name links.smaltino.org other.example;", 1),
        }
        for name, config in cases.items():
            with self.subTest(name=name):
                self.conf.write_bytes(config)
                self.assert_refused(overwrite_local=True)

    def test_refuse_symlink_in_webroot(self):
        for name in ("links.css", "index.html", "smaltino-links.html"):
            with self.subTest(name=name):
                if name == "smaltino-links.html":
                    (self.root / "index.html").write_bytes(b"local home page")
                path = self.root / name
                path.symlink_to("other")
                try:
                    self.assertIn(str(path), self.assert_refused())
                    if name == "smaltino-links.html":
                        self.conf.write_bytes(SIDE_CONF)
                    self.assert_refused(overwrite_local=True)
                finally:
                    path.unlink()

    def test_check_alternate_config_before_writing(self):
        (self.root / "index.html").write_bytes(b"local home page")
        with patch.object(links, "ALTERNATE_CONF_SHA256", "00" * 32):
            self.assertIn("Unexpected nginx configuration", self.assert_refused())

    def test_refuse_symlink_to_external_associations(self):
        directory = self.root / ".well-known"
        directory.rename(self.host / "elsewhere")
        directory.symlink_to("../elsewhere")
        self.assert_refused()
        self.assert_refused(overwrite_local=True)

    def test_write_refused_partway_restores_earlier_writes(self):
        rename = os.replace

        def guarded(source, target):
            if target == self.root / APPLE:
                raise PermissionError("protected file")
            rename(source, target)

        before = snapshot(self.host)
        with patch.object(os, "replace", guarded), self.assertRaises(PermissionError):
            self.install()
        self.assertEqual(snapshot(self.host), before)
        self.calls["reload_nginx"].assert_not_called()

    def test_incomplete_rollback_reports_backup_and_restores_other_files(self):
        replace = links.replace
        protected = self.root / APPLE

        def guarded(data, target, *args):
            if target == protected and data == OLD_ASSOCIATIONS[APPLE]:
                raise PermissionError("protected file")
            replace(data, target, *args)

        before = snapshot(self.host)
        self.calls["nginx_test"].side_effect = RuntimeError("invalid config")
        with patch.object(links, "replace", guarded), self.assertRaises(RuntimeError) as error:
            self.install()
        backup, = self.backups.iterdir()
        self.assertIn(str(backup), str(error.exception))
        self.assertIn(str(protected), str(error.exception))
        self.assertEqual((backup / protected.name).read_bytes(), OLD_ASSOCIATIONS[APPLE])
        after = snapshot(self.host)
        relative = protected.relative_to(self.host)
        self.assertNotEqual(before.pop(relative), after.pop(relative))
        self.assertEqual(after, before)

    def test_invalid_nginx_config_is_never_reloaded(self):
        def nginx_test():
            if self.conf.read_bytes() == CONF:
                raise RuntimeError("invalid config")

        self.calls["nginx_test"].side_effect = nginx_test
        before = snapshot(self.host)
        with self.assertRaisesRegex(RuntimeError, "invalid config"):
            self.install()
        self.assertEqual(snapshot(self.host), before)
        self.calls["reload_nginx"].assert_not_called()

    def assert_https_rollback(self, new_conf, **options):
        original = self.conf.read_bytes()
        before = snapshot(self.host)
        reloaded = []
        self.calls["reload_nginx"].side_effect = lambda: reloaded.append(self.conf.read_bytes())
        self.calls["verify"].side_effect = RuntimeError("bad response")
        with self.assertRaisesRegex(RuntimeError, "bad response"):
            self.install(**options)
        self.assertEqual(snapshot(self.host), before)
        self.assertEqual(reloaded, [new_conf, original])

    def test_https_failure_restores_overwritten_edits(self):
        self.edit_site()
        self.assert_https_rollback(CONF, overwrite_local=True)

    def test_https_failure_restores_files_and_reloads_old_config(self):
        self.assert_https_rollback(CONF)

    def test_https_failure_preserves_local_index_and_removes_new_page(self):
        (self.root / "index.html").write_bytes(b"local home page")
        self.assert_https_rollback(SIDE_CONF)

    def test_failed_reload_removes_new_directories_and_reloads_original(self):
        self.root = self.host / "new-www"
        before = snapshot(self.host)
        self.calls["reload_nginx"].side_effect = [RuntimeError("reload failed"), None]
        with self.assertRaisesRegex(RuntimeError, "reload failed"):
            self.install()
        self.assertEqual(snapshot(self.host), before)
        self.assertEqual(self.calls["reload_nginx"].call_count, 2)
        self.calls["verify"].assert_not_called()


if __name__ == "__main__":
    unittest.main()
