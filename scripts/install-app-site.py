#!/usr/bin/env python3
"""Put the web app on https://app.smaltino.org, beside https://chat.cluephone.org, on the same host.

Run as root on the nginx host. Without --apply it only says what it would do. With it: asks
for the certificate as links.smaltino.org's was asked for, adds the site and its TLS frontend,
adds the Cross-Origin-Opener-Policy line to chat.cluephone.org where that is missing (and says
so where it cannot), tests nginx, reloads it and checks both sites over HTTPS. If anything fails, the files are put back.
--check does the last step alone, from any machine."""
import argparse
import configparser
import fcntl
import http.client
import os
from pathlib import Path
import re
import shutil
import signal
import socket
import stat
import subprocess
import sys
import tempfile
import time

APP = "app.smaltino.org"
CHAT = "chat.cluephone.org"
LINKS = "links.smaltino.org"  # The example: a site of this host that is served as APP will be.
ROOT = "/var/www-chat"
OPENER = 'add_header Cross-Origin-Opener-Policy "same-origin" always;'
HEADERS = ("Content-Security-Policy", "Cross-Origin-Opener-Policy", "X-Content-Type-Options",
           "Referrer-Policy", "Strict-Transport-Security", "Cache-Control")
# deploy/app.smaltino.org.conf, word for word (scripts/test-install-app-site.py compares them),
# so that this script can be copied to the host on its own.
SITE = r"""# The site of the Smaltino web app for everyone, https://app.smaltino.org, for nginx on the
# cluephone.org host. It serves the files of https://chat.cluephone.org, so that one run of
# scripts/publish-web.sh updates both; what differs is said below. The stream frontend ends TLS
# and sends a PROXY header before the decrypted HTTP. scripts/install-app-site.py puts this
# file on the host.
map $uri $smaltino_app_cache {
    ~^/assets/  "public, max-age=31536000, immutable";
    default     "no-cache";
}

server {
    include snippets/oele-https-listen.conf;
    server_name app.smaltino.org;
    root /var/www-chat;

    # Nothing is kept about who uses the app here.
    access_log off;
    error_log /dev/null;

    # This copy suggests no server at sign-in: config.json is chat.cluephone.org's own.
    location = /config.json { return 404; }
    # The folder with the Android app's builds is not part of the web app.
    location ~ ^/app- { return 404; }

    # The same as chat.cluephone.org.conf sends, which says why (a test compares the two).
    add_header Content-Security-Policy "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self'; connect-src 'self' https: wss:; img-src 'self' blob: data:; media-src blob:; style-src 'self'; font-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'" always;
    add_header Cross-Origin-Opener-Policy "same-origin" always;
    add_header X-Content-Type-Options "nosniff" always;
    add_header Referrer-Policy "no-referrer" always;
    add_header Strict-Transport-Security "max-age=31536000" always;
    add_header Cache-Control $smaltino_app_cache;

    gzip on;
    gzip_types application/wasm text/javascript application/javascript text/css application/json image/svg+xml;
}

# Plain HTTP goes to HTTPS, as on the host's other names, but is not written down either.
server {
    listen 80;
    server_name app.smaltino.org;
    access_log off;
    error_log /dev/null;

    include snippets/oele-acme.conf;
    location / { return 301 https://app.smaltino.org$request_uri; }
}
"""


def files_of(dump):
    """The configuration nginx -T printed, by file."""
    parts = re.split(r"^# configuration file (/.+):$", dump, flags=re.M)
    return dict(zip(map(Path, parts[1::2]), parts[2::2]))


def blocks(text, kind="server"):
    """Where each `kind { ... }` stands in text, comments and quoted braces left aside."""
    # The same length as text, so that the places found count for both.
    plain = re.sub(r"#[^\n]*|\"[^\"\n]*\"|'[^'\n]*'", lambda found: " " * len(found[0]), text)
    for start in re.finditer(rf"^[ \t]*{kind}\s*{{", plain, re.M):
        depth = 0
        for at in range(start.end() - 1, len(plain)):
            depth += {"{": 1, "}": -1}.get(plain[at], 0)
            if depth == 0:
                yield start.start(), at + 1
                break


def names(block):
    found = re.search(r"^\s*server_name\s+([^;]+);", block, re.M)
    return found[1].split() if found else []


def http_site(files, host):
    """The one file outside stream.d with a site for host, and that site's text."""
    found = [(path, text[a:b]) for path, text in files.items() if "stream.d" not in path.parts
             for a, b in blocks(text) if host in names(text[a:b])]
    if len(found) > 1:  # A block that only redirects serves no files.
        found = [(path, block) for path, block in found if re.search(r"^\s*root\s", block, re.M)]
    if len(found) != 1:
        raise RuntimeError(f"Expected one HTTP site for {host}, found {len(found)}")
    return found[0]


def with_frontend(text):
    """The TLS frontend's file with APP added the way LINKS stands in it; None if it is not there."""
    for start, end in blocks(text):
        block = text[start:end]
        if names(block) == [LINKS]:
            added = block.replace(LINKS, APP)
            certificates = re.findall(r"^\s*ssl_certificate(?:_key)?\s+([^;]+);", added, re.M)
            if not certificates or not all(f"/{APP}/" in path for path in certificates):
                raise RuntimeError(f"The TLS frontend of {LINKS} does not use a certificate of its own name")
            return text[:end] + "\n" + added + text[end:]
    # Or names mapped to what is theirs (a folder with their certificate), one on a line.
    lines = text.splitlines(keepends=True)
    out = [added for line in lines for added in
           ([line, line.replace(LINKS, APP)] if re.match(rf"\s*{re.escape(LINKS)}\s+\S*{re.escape(LINKS)}\S*;", line) else [line])]
    return "".join(out) if len(out) > len(lines) else None


POLICY = re.compile(r"""^([ \t]*)add_header\s+["']?Content-Security-Policy["']?\s+(?:"[^"]*"|'[^']*'|[^\s;"']+)(?:\s+always)?\s*;[^\n]*""",
                    re.M | re.I)


def with_opener(text, files=None):
    """The chat site's file with the missing line beside its Content-Security-Policy, which it
    may also take from a file it includes. None where that policy cannot be found."""
    elsewhere = [path for path, other in (files or {}).items() if POLICY.search(other)]

    def included(line):
        wanted = line[2].strip("\"'")
        return any(path.match(wanted.lstrip("/")) for path in elsewhere)

    for start, end in blocks(text):
        block = text[start:end]
        if CHAT not in names(block) or not re.search(r"^\s*root\s", block, re.M):
            continue  # Another site, or one that only redirects to this.
        if "cross-origin-opener-policy" in block.lower():
            return text
        spots = list(POLICY.finditer(block)) or [
            line for line in re.finditer(r"^([ \t]*)include\s+([^;\s]+)\s*;[^\n]*", block, re.M) if included(line)]
        for spot in reversed(spots):
            block = f"{block[:spot.end()]}\n{spot[1]}{OPENER}{block[spot.end():]}"
        return text[:start] + block + text[end:] if spots else None
    return None


def plan(files):
    """What changes: {real path: new text}; the link to make in sites-enabled, if any; and
    whether the chat site then sends the opener line."""
    links_path, _ = http_site(files, LINKS)
    chat_path, chat = http_site(files, CHAT)
    if not re.search(rf"^\s*root\s+{re.escape(ROOT)}\s*;", chat, re.M):
        raise RuntimeError(f"{CHAT} is not served from {ROOT}")
    if any(APP in names(text[a:b]) for text in files.values() for a, b in blocks(text)):
        raise RuntimeError(f"{APP} already has a site; use --check")
    if LINKS not in links_path.name:
        raise RuntimeError(f"Cannot name the new site after {links_path}")
    changes, link = {}, None
    enabled = links_path.with_name(links_path.name.replace(LINKS, APP))
    real = links_path.resolve(strict=True)
    if links_path.is_symlink():
        available = real.with_name(enabled.name)
        link = (enabled, Path(os.readlink(links_path)).with_name(enabled.name))
        if (enabled.parent / link[1]).resolve() != available.resolve():
            raise RuntimeError(f"Cannot follow the link {links_path}")
    else:
        available = enabled
    for path in {available, enabled}:
        if path.is_symlink() or path.exists():
            raise RuntimeError(f"{path} already exists")
    changes[available] = SITE
    frontends = {path.resolve(strict=True): new for path, text in files.items() if "stream.d" in path.parts
                 and (new := with_frontend(path.read_text())) is not None}
    if len(frontends) != 1:
        raise RuntimeError(f"Expected one TLS frontend naming {LINKS}, found {len(frontends)}")
    changes.update(frontends)
    chat_real = chat_path.resolve(strict=True)
    text = chat_real.read_text()
    new = with_opener(text, {path: other for path, other in files.items() if path != chat_path})
    if new is None:
        print(f"Not done: {chat_real} is left as it is, its Content-Security-Policy was not found.\n"
              f"  Beside that line, wherever it is, belongs: {OPENER}")
    elif new != text:
        changes[chat_real] = new
    return changes, link, new is not None


def certificate(letsencrypt, apply):
    """Ask for APP's certificate the way LINKS's is renewed."""
    if (letsencrypt / "live" / APP / "fullchain.pem").exists():
        print(f"Certificate for {APP}: there already")
        return
    renewal = configparser.ConfigParser(interpolation=None, strict=False)
    renewal.read_string("[top]\n" + (letsencrypt / "renewal" / f"{LINKS}.conf").read_text().replace("[[", "[").replace("]]", "]"))
    how = renewal["renewalparams"]
    webroot = how.get("webroot_path", "").strip(" ,") or renewal.get("webroot_map", LINKS, fallback="")
    if how.get("authenticator") != "webroot" or not webroot or not Path(webroot).is_dir():
        raise RuntimeError(f"Expected {LINKS}'s certificate to be renewed through a webroot")
    command = ["certbot", "certonly", "--webroot", "-w", webroot, "-d", APP, "--non-interactive"]
    if how.get("renew_hook"):
        command += ["--deploy-hook", how["renew_hook"]]
    print("Certificate:", " ".join(command))
    if apply:
        run(*command)


def fetch(host, path):
    connection = http.client.HTTPSConnection(host, timeout=10)
    try:
        connection.request("GET", path)
        response = connection.getresponse()
        return response.status, response.headers, response.read()
    finally:
        connection.close()


def verify(opener=True):
    """Both sites as they should be; without `opener`, chat's lack of that one line is let pass."""
    pages = {}
    for host in (APP, CHAT):
        status, headers, body = fetch(host, "/")
        if status != 200 or b"<html" not in body.lower():
            raise RuntimeError(f"{host} does not serve the app (HTTP {status})")
        asked = [name for name in HEADERS if opener or host == APP or name != "Cross-Origin-Opener-Policy"]
        missing = [name for name in asked if not headers.get(name)]
        if missing:
            raise RuntimeError(f"{host} does not send {', '.join(missing)}")
        pages[host] = {name: headers.get_all(name) for name in asked}, body
        if fetch(host, "/version.txt")[0] != 200:
            raise RuntimeError(f"{host} does not serve version.txt")
    if pages[APP][1] != pages[CHAT][1]:
        raise RuntimeError(f"{APP} and {CHAT} do not serve the same page")
    for name, value in pages[CHAT][0].items():
        if pages[APP][0][name] != value:
            raise RuntimeError(f"{APP} and {CHAT} send a different {name}")
    for path in ("/config.json", "/app-example/version.json"):
        if (status := fetch(APP, path)[0]) != 404:
            raise RuntimeError(f"{APP}{path}: HTTP {status}, expected 404")
    print(f"HTTPS OK: {APP} and {CHAT} serve the same app"
          + (" with the same headers" if opener else f"; {CHAT} still lacks Cross-Origin-Opener-Policy"))


def addresses(host):
    return {info[4][0] for info in socket.getaddrinfo(host, 443, type=socket.SOCK_STREAM)}


def replace(path, text, like=None):
    """Write beside the file and rename, keeping owner and mode where it was there."""
    fd, tmp = tempfile.mkstemp(dir=path.parent, prefix=".app-site-")
    try:
        with os.fdopen(fd, "w") as out:
            out.write(text)
            if like:
                os.fchown(out.fileno(), like.st_uid, like.st_gid)
            os.fchmod(out.fileno(), stat.S_IMODE(like.st_mode) if like else 0o644)
            out.flush()
            os.fsync(out.fileno())
        os.replace(tmp, path)
    finally:
        Path(tmp).unlink(missing_ok=True)


def run(*command):
    subprocess.run(command, check=True)


def install(files, letsencrypt, backups, apply):
    changes, link, opener = plan(files)
    for path in changes:
        print("Change" if path.exists() else "New file", path)
    if link:
        print("New link", link[0], "->", link[1])
    certificate(letsencrypt, apply)
    if not apply:
        print("Preview only: nothing was changed. Add --apply to do it.")
        return
    backups.mkdir(parents=True, exist_ok=True)
    backup = Path(tempfile.mkdtemp(prefix="smaltino-app-", dir=backups))
    old = {path: (path.read_text(), path.stat()) if path.exists() else None for path in changes}
    for path in (path for path in changes if old[path]):
        shutil.copy2(path, backup / path.name)
    print("Backup:", backup, flush=True)
    try:
        for path, text in changes.items():
            replace(path, text, old[path] and old[path][1])
        if link:
            link[0].symlink_to(link[1])
        run("nginx", "-t")
        run("systemctl", "reload", "nginx")
        # systemctl may return before the new workers answer.
        for attempt in range(5):
            try:
                verify(opener)
                break
            except (OSError, http.client.HTTPException, RuntimeError):
                if attempt == 4:
                    raise
                time.sleep(1)
    except BaseException:
        if link and link[0].is_symlink():
            link[0].unlink()
        for path, before in old.items():
            if before:
                replace(path, *before)
            else:
                path.unlink(missing_ok=True)
        run("nginx", "-t")
        run("systemctl", "reload", "nginx")
        print("Everything was put back as it was (the certificate stays).", file=sys.stderr)
        raise


def interrupted(signum, frame):
    # Let the files be put back even if the SSH session disappears.
    for sig in (signal.SIGHUP, signal.SIGTERM, signal.SIGINT):
        signal.signal(sig, signal.SIG_IGN)
    raise KeyboardInterrupt


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False,
                                     formatter_class=argparse.RawDescriptionHelpFormatter)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--apply", action="store_true", help="do it, and check the result")
    mode.add_argument("--check", action="store_true", help="only check both sites over HTTPS")
    args = parser.parse_args()
    if args.check:
        verify()
        return
    if os.geteuid() != 0:
        parser.error("Run this as root on the nginx host.")
    os.environ["PATH"] = "/usr/sbin:/usr/bin:/sbin:/bin:/snap/bin"
    if addresses(APP) != addresses(LINKS):
        raise RuntimeError(f"{APP} does not point at the same address as {LINKS} yet")
    lock = os.open("/etc/nginx", os.O_DIRECTORY)
    try:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        dump = subprocess.check_output(["nginx", "-T"], text=True, errors="replace", stderr=subprocess.DEVNULL)
        install(files_of(dump), Path("/etc/letsencrypt"), Path("/var/backups"), args.apply)
    finally:
        os.close(lock)


if __name__ == "__main__":
    for sig in (signal.SIGHUP, signal.SIGTERM, signal.SIGINT):
        signal.signal(sig, interrupted)
    try:
        main()
    except KeyboardInterrupt:
        sys.exit("install-app-site: interrupted")
    except (OSError, KeyError, http.client.HTTPException, RuntimeError, subprocess.CalledProcessError) as error:
        sys.exit(f"install-app-site: {error}")
