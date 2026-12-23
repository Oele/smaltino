#!/usr/bin/env python3
"""Run install-app-site.py on a copy of the host's layout, served by a real nginx: TLS ends in
its stream module, the sites get HTTP with a PROXY header. No root, no network."""
import contextlib
import http.client
import importlib.util
import io
from pathlib import Path
import re
import shutil
import socket
import ssl
import subprocess
import sys
import tempfile
import time
import unittest
from unittest.mock import patch

sys.dont_write_bytecode = True
here = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("install_app_site", here / "install-app-site.py")
site = importlib.util.module_from_spec(spec)
spec.loader.exec_module(site)
DEPLOY = here.parent / "deploy"
NGINX = shutil.which("nginx", path="/usr/sbin:/usr/bin:/sbin:/bin")

FRONTEND = """    server {{
        listen unix:{tmp}/https.sock ssl;
        # The certificate of {host}.
        server_name {host};
        ssl_certificate {tmp}/letsencrypt/live/{host}/fullchain.pem;
        ssl_certificate_key {tmp}/letsencrypt/live/{host}/privkey.pem;
        proxy_pass unix:{tmp}/backend.sock;
        proxy_protocol on;
    }}
"""


def headers_of(conf):
    return re.findall(r"^\s*(add_header .+;)$", re.sub(r"\$smaltino_\w+_cache", "$cache", conf), re.M)


class Files(unittest.TestCase):
    def test_the_script_carries_the_committed_site(self):
        self.assertEqual(site.SITE, (DEPLOY / "app.smaltino.org.conf").read_text())

    def test_both_sites_send_the_same(self):
        app, chat = ((DEPLOY / f"{host}.conf").read_text() for host in (site.APP, site.CHAT))
        self.assertEqual(headers_of(app), headers_of(chat))
        self.assertEqual(len(headers_of(app)), len(site.HEADERS))
        for line in (r"root .*;", r"gzip_types .*;", r"~\^/assets/ .*;", r"default .*;"):
            self.assertEqual(re.findall(line, app), re.findall(line, chat))

    def test_a_frontend_that_maps_names(self):
        line = "    links.smaltino.org  /live/links.smaltino.org/;\n"
        text = "map $ssl_server_name $folder {\n" + line + "    default  other;\n}\n"
        self.assertEqual(site.with_frontend(text), text.replace(line, line + line.replace("links.", "app.")))
        self.assertIsNone(site.with_frontend("server { server_name links.smaltino.org.example; }\n"))
        self.assertIsNone(site.with_frontend("# links.smaltino.org x;\n"))
        with self.assertRaisesRegex(RuntimeError, "certificate of its own name"):
            site.with_frontend("server {\n server_name links.smaltino.org;\n ssl_certificate /live/all/fullchain.pem;\n}\n")

    def test_the_opener_line_goes_in_once(self):
        text = (DEPLOY / "chat.cluephone.org.conf").read_text()
        self.assertEqual(site.with_opener(text), text)
        without = text.replace(f"    {site.OPENER}\n", "")
        once = site.with_opener(without)
        self.assertEqual(once.count(site.OPENER), 1)
        self.assertEqual(site.with_opener(once), once)

    def test_the_opener_line_beside_other_ways_to_write_the_policy(self):
        head = "server {\n    server_name chat.cluephone.org;\n    listen 80;\n    return 301 https://$host$request_uri;\n}\n"
        body = "server {\n    server_name chat.cluephone.org;\n    root /x;\n%s\n}\n"
        for policy in ("    add_header Content-Security-Policy \"default-src 'none'; img-src 'self'\" always;",
                       "    add_header 'content-security-policy' \"a; b\" always; # why",
                       "    add_header Content-Security-Policy\n        \"default-src 'none';\n         img-src 'self'\"\n        always;"):
            with self.subTest(policy=policy):
                self.assertEqual(site.with_opener(head + body % policy), head + body % f"{policy}\n    {site.OPENER}")
        # In a file that the site includes: beside the include, so that no other site changes.
        include = "    include snippets/kept.conf;\n    include snippets/headers.conf;"
        files = {Path("/etc/nginx/snippets/headers.conf"): "add_header Content-Security-Policy \"a; b\" always;\n",
                 Path("/etc/nginx/snippets/kept.conf"): "gzip on;\n"}
        self.assertEqual(site.with_opener(head + body % include, files), head + body % f"{include}\n    {site.OPENER}")
        self.assertIsNone(site.with_opener(head + body % "", files))


@unittest.skipUnless(NGINX, "no nginx")
class Host(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.tmp = tmp = Path(folder.name)
        for name in ("sites-available", "sites-enabled", "stream.d", "snippets", "acme", "backups",
                     "www/assets", "www/app-example", "links", "letsencrypt/renewal"):
            (tmp / name).mkdir(parents=True)
        (tmp / "www/index.html").write_text("<!doctype html><html>app</html>\n")
        (tmp / "www/version.txt").write_text("abc\n")
        (tmp / "www/config.json").write_text('{"default_server": "example.org"}\n')
        (tmp / "www/assets/a.js").write_text("1;\n")
        (tmp / "www/app-example/version.json").write_text("{}\n")
        (tmp / "links/index.html").write_text("links\n")
        (tmp / "snippets/oele-https-listen.conf").write_text(f"listen unix:{tmp}/backend.sock proxy_protocol;\n")
        # The host's own file for the chat site: another listener, and without the opener line.
        chat = (DEPLOY / "chat.cluephone.org.conf").read_text().replace(f"    {site.OPENER}\n", "")
        chat = re.sub(r"    listen 443 ssl;\n", "    include snippets/oele-https-listen.conf;\n", chat)
        chat = re.sub(r"    ssl_certificate.*\n", "", chat).replace(site.ROOT, f"{tmp}/www")
        # And one that only redirects, before it.
        chat = (f"server {{\n    listen unix:{tmp}/http.sock;\n    server_name {site.CHAT};\n"
                f"    return 301 https://$host$request_uri;\n}}\n{chat}")
        links = (DEPLOY / "links.smaltino.org.conf").read_text().replace("/var/www-smaltino-links", f"{tmp}/links")
        links = links.replace("listen 80;", f"listen unix:{tmp}/http.sock;")
        for host, text in ((site.CHAT, chat), (site.LINKS, links)):
            (tmp / f"sites-available/{host}.conf").write_text(text)
            (tmp / f"sites-enabled/{host}.conf").symlink_to(f"../sites-available/{host}.conf")
            self.certificate(host)
        (tmp / "snippets/oele-acme.conf").write_text(f"location /.well-known/acme-challenge/ {{ root {tmp}/acme; }}\n")
        (tmp / "stream.d/https.conf").write_text("".join(FRONTEND.format(tmp=tmp, host=h) for h in (site.CHAT, site.LINKS)))
        (tmp / f"letsencrypt/renewal/{site.LINKS}.conf").write_text(
            "version = 2\ncert = /x\n[renewalparams]\naccount = 1\nauthenticator = webroot\n"
            f"webroot_path = {tmp}/acme,\nrenew_hook = systemctl reload nginx\n[[webroot_map]]\n{site.LINKS} = {tmp}/acme\n")
        build = subprocess.run([NGINX, "-V"], capture_output=True, text=True).stderr
        modules = re.search(r"--modules-path=(\S+)", build)
        load = f"load_module {modules[1]}/ngx_stream_module.so;" if "--with-stream=dynamic" in build else ""
        (tmp / "nginx.conf").write_text(f"""{load}
pid {tmp}/nginx.pid;
events {{}}
stream {{ include {tmp}/stream.d/*.conf; }}
http {{
    access_log {tmp}/access.log;
    error_log {tmp}/error.log info;
    client_body_temp_path {tmp}/t1; proxy_temp_path {tmp}/t2; fastcgi_temp_path {tmp}/t3;
    uwsgi_temp_path {tmp}/t4; scgi_temp_path {tmp}/t5;
    default_type text/html;
    include {tmp}/sites-enabled/*;
}}
""")
        self.ran = []
        for name, value in (("ROOT", f"{tmp}/www"), ("SITE", site.SITE.replace(site.ROOT, f"{tmp}/www").replace("listen 80;", f"listen unix:{tmp}/http.sock;")),
                            ("run", self.run_command), ("fetch", self.fetch)):
            patcher = patch.object(site, name, value)
            patcher.start()
            self.addCleanup(patcher.stop)
        self.run_nginx()
        self.addCleanup(self.run_nginx, "-s", "stop")
        self.before = self.snapshot()

    def certificate(self, host):
        folder = self.tmp / f"letsencrypt/live/{host}"
        folder.mkdir(parents=True)
        subprocess.run(["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1", "-subj", f"/CN={host}",
                        "-addext", f"subjectAltName=DNS:{host}", "-keyout", folder / "privkey.pem", "-out", folder / "fullchain.pem"],
                       check=True, capture_output=True)

    def run_nginx(self, *arguments):
        return subprocess.run([NGINX, "-p", f"{self.tmp}/", "-c", f"{self.tmp}/nginx.conf", "-e", f"{self.tmp}/start.log", *arguments],
                              check=True, capture_output=True, text=True)

    def run_command(self, *command):
        """What the script runs on the host, done here to this copy."""
        self.ran.append(command)
        if command[0] == "certbot":
            self.certificate(site.APP)
        else:
            self.run_nginx(*(["-t"] if command == ("nginx", "-t") else ["-s", "reload"]))

    def fetch(self, host, path):
        context = ssl.create_default_context(cafile=self.tmp / f"letsencrypt/live/{host}/fullchain.pem")
        plain = socket.socket(socket.AF_UNIX)
        plain.settimeout(5)
        plain.connect(f"{self.tmp}/https.sock")
        connection = http.client.HTTPSConnection(host)
        connection.sock = context.wrap_socket(plain, server_hostname=host)
        try:
            connection.request("GET", path)
            answer = connection.getresponse()
            return answer.status, answer.headers, answer.read()
        finally:
            connection.close()

    def snapshot(self):
        return {str(p.relative_to(self.tmp)): (p.lstat().st_mode, p.is_symlink(), p.read_bytes())
                for d in ("sites-available", "sites-enabled", "stream.d") for p in (self.tmp / d).iterdir()}

    def install(self, apply=True):
        files = site.files_of(self.run_nginx("-T").stdout)
        with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
            site.install(files, self.tmp / "letsencrypt", self.tmp / "backups", apply)

    def test_the_preview_changes_nothing(self):
        self.install(apply=False)
        self.assertEqual(self.snapshot(), self.before)
        self.assertEqual(list((self.tmp / "backups").iterdir()), [])
        self.assertEqual(self.ran, [])

    def test_the_site_is_served_beside_the_others(self):
        self.install()
        self.assertEqual(self.ran, [
            ("certbot", "certonly", "--webroot", "-w", f"{self.tmp}/acme", "-d", site.APP, "--non-interactive",
             "--deploy-hook", "systemctl reload nginx"),
            ("nginx", "-t"), ("systemctl", "reload", "nginx")])
        self.assertEqual(self.fetch(site.LINKS, "/")[0], 200)
        self.assertEqual(self.fetch(site.CHAT, "/config.json")[0], 200)
        self.assertEqual(self.fetch(site.APP, "/config.json")[0], 404)
        self.assertEqual(self.fetch(site.APP, "/app-example/version.json")[0], 404)
        self.assertEqual(self.fetch(site.CHAT, "/app-example/version.json")[0], 200)
        self.assertEqual(self.fetch(site.CHAT, "/")[1].get_all("Cross-Origin-Opener-Policy"), ["same-origin"])
        self.assertIn("immutable", self.fetch(site.APP, "/assets/a.js")[1]["Cache-Control"])
        answer = subprocess.run(["curl", "-sS", "--unix-socket", f"{self.tmp}/http.sock", "-o", "/dev/null", "-w",
                                 "%{http_code} %{redirect_url}", f"http://{site.APP}/marker-of-this-test"], capture_output=True, text=True)
        self.assertEqual(answer.stdout, f"301 https://{site.APP}/marker-of-this-test")
        # What is asked of the new address is written down nowhere.
        self.fetch(site.APP, "/marker-of-this-test")
        self.fetch(site.CHAT, "/marker-of-the-other")
        time.sleep(0.2)
        logs = (self.tmp / "access.log").read_text() + (self.tmp / "error.log").read_text()
        self.assertIn("marker-of-the-other", logs)
        self.assertNotIn("marker-of-this-test", logs)
        with self.assertRaisesRegex(RuntimeError, "already has a site"):
            self.install()

    def test_a_policy_that_cannot_be_found_does_not_hold_up_the_new_address(self):
        chat = self.tmp / f"sites-available/{site.CHAT}.conf"
        # A name in a variable: sent all the same, but not where the script looks.
        text = chat.read_text()
        policy = site.POLICY.search(text)[0]
        text = text.replace(policy, policy.split("add_header")[0] + "add_header $policy_name " + policy.split("Policy ", 1)[1])
        chat.write_text(f"map $uri $policy_name {{ default Content-Security-Policy; }}\n{text}")
        try:
            self.run_nginx("-s", "reload")
        except subprocess.CalledProcessError:
            self.skipTest("this nginx takes no variable there")
        for _ in range(50):
            answer = self.fetch(site.CHAT, "/")[1]
            if "$policy_name" in answer:
                break
            time.sleep(0.02)
        before = chat.read_text()
        with patch.object(site, "HEADERS", [name for name in site.HEADERS if name != "Content-Security-Policy"]):
            self.install()
        self.assertEqual(chat.read_text(), before)
        self.assertEqual(self.fetch(site.APP, "/")[0], 200)

    def test_a_failure_puts_everything_back(self):
        with patch.object(site, "verify", side_effect=RuntimeError("no")), patch.object(site.time, "sleep"):
            with self.assertRaisesRegex(RuntimeError, "no"):
                self.install()
        self.assertEqual(self.snapshot(), self.before)
        self.assertEqual(self.fetch(site.CHAT, "/")[0], 200)

    def test_a_configuration_nginx_refuses_never_goes_live(self):
        with patch.object(site, "SITE", "nonsense;\n"), self.assertRaises(subprocess.CalledProcessError):
            self.install()
        self.assertEqual(self.snapshot(), self.before)

    def test_another_root_is_refused(self):
        with patch.object(site, "ROOT", "/var/other"), self.assertRaisesRegex(RuntimeError, "not served from"):
            self.install()
        self.assertEqual(self.snapshot(), self.before)


if __name__ == "__main__":
    unittest.main()
