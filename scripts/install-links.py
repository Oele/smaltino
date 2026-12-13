#!/usr/bin/env python3
"""Upgrade the existing links.smaltino.org sign-in site. Preview unless passed --apply."""
import argparse
import fcntl
import hashlib
import http.client
import os
from pathlib import Path
import re
import shlex
import shutil
import signal
import stat
import subprocess
import sys
import tempfile
import time
from urllib.parse import urlsplit

HOST = "links.smaltino.org"
CONF = HOST + ".conf"
SITE = "sign-in-links"
ROOT = Path("/var/www-smaltino-links")
ANDROID = ".well-known/assetlinks.json"
APPLE = ".well-known/apple-app-site-association"
TYPES = {
    "links.js": "text/javascript",
    "links.css": "text/css",
    "favicon.svg": "image/svg+xml",
    "index.html": "text/html",
    ANDROID: "application/json",
    APPLE: "application/json",
}
# This script can be copied to the host on its own. Only install these reviewed bytes,
# whether from the checkout or fetched from the public repository.
SOURCE = "https://raw.githubusercontent.com/Oele/smaltino/f8462013d84bc1ccf00f614d12654134ab9e71f4/deploy/"
SHA256 = {
    CONF: "b3771b80d5114b6e9b3fb45e54b40414ad46efde61bd6bc77ecfa316326b93e3",
    "index.html": "19cf12a1d26edc8380e4e0bf42a8061775a6acd7ff86966da839345b921ccd73",
    "links.js": "7adb9952c1096fe5b882e569a9484ece0a7c5cf976abe484493d88d11b1e372a",
    "links.css": "79a52d90738606d03fcb05fc1bf7897a49354cac3f07bfbc9598f704d46b654c",
    "favicon.svg": "bda4db384674f76cf1109d689b846875e9cd7937593c8c2b3d82d01e0a96a3d3",
    APPLE: "9f4b75f3d26af900b1bf7e1d7d5ce3d921eda37f8d4670ddc1f9bb8167a69893",
    ANDROID: "6a004c83e7e4c0dbb3c8e71a8c6c3f322302d771de96f31eeea789442b123797",
}
# The sign-in-only site. Replacing other versions requires explicit opt-in.
PREVIOUS = {
    CONF: "bf74a95f27c54e4aa316eb8a8043b6f307895650f69ccd0cf9a21f6df0982c33",
    ANDROID: "6419ec34d16852cc7557d4887430bc6ab62fa9ebf784d9c8d5f146b9f03c3df5",
    APPLE: "03d0d6dad7f46786f812ff0429e4efd462663483be96bd1f70b008b2044017d6",
}
ALTERNATE_PAGE = "smaltino-links.html"
ALTERNATE_CONF_SHA256 = "6a650af3e97a3b965a6a9bbffa05d7232bc2afca51d4896dfaf33471c39f4c5b"


def alternate_config(deploy):
    """Keep an unrelated index.html in place. Only change the file served at /."""
    data = (deploy / CONF).read_bytes().replace(
        b"try_files /index.html =404;", f"try_files /{ALTERNATE_PAGE} =404;".encode())
    if hashlib.sha256(data).hexdigest() != ALTERNATE_CONF_SHA256:
        raise RuntimeError("Unexpected nginx configuration for the alternate page")
    return data


def fetch(url):
    """Require a direct, bounded HTTPS response. Never follow a callback redirect."""
    parts = urlsplit(url)
    connection = http.client.HTTPSConnection(parts.netloc, timeout=10)
    try:
        connection.request("GET", parts.path + ("?" + parts.query if parts.query else ""))
        response = connection.getresponse()
        if response.status != 200:
            raise RuntimeError(f"{parts.netloc}{parts.path}: HTTP {response.status}")
        if parts.path == "/oauth" and "no-store" not in response.getheader("Cache-Control", ""):
            raise RuntimeError("Missing no-store on /oauth")
        body = response.read(65537)
        if len(body) > 65536:
            raise RuntimeError(f"Oversized response for {parts.path}")
        return body, response.getheader("Content-Type", "").partition(";")[0].strip().lower()
    finally:
        connection.close()


def stage(deploy, local):
    for name, digest in SHA256.items():
        relative = Path(name) if name == CONF else Path(SITE) / name
        data = (local / relative).read_bytes() if local else fetch(SOURCE + str(relative))[0]
        if hashlib.sha256(data).hexdigest() != digest:
            raise RuntimeError(f"SHA-256 mismatch for {relative}")
        dest = deploy / relative
        dest.parent.mkdir(parents=True, exist_ok=True)
        dest.write_bytes(data)


def verify(deploy):
    for name, media in TYPES.items():
        path = "/" if name == "index.html" else "/" + name
        if fetch("https://" + HOST + path) != ((deploy / SITE / name).read_bytes(), media):
            raise RuntimeError(f"Unexpected content or type at {path}")
    if fetch(f"https://{HOST}/oauth?code=example&state=example") != (
            b"Open Smaltino and start signing in again.\n", "text/plain"):
        raise RuntimeError("Unexpected sign-in callback response")
    print(f"HTTPS OK: {HOST}, all six files and /oauth")


def find_site(dump):
    # nginx -T lists the stream TLS frontend alongside the HTTP sites. Both
    # use server_name for this host, but only the HTTP site serves the files.
    sections = re.split(r"^# configuration file (/.+):$", dump, flags=re.M)
    sites = {}
    for name, body in zip(sections[1::2], sections[2::2]):
        path = Path(name)
        if "stream.d" in path.parts:
            continue
        if re.search(rf"^\s*server_name\s+{re.escape(HOST)}\s*;", body, re.M):
            sites[path] = body
    if len(sites) != 1:
        paths = ", ".join(map(str, sorted(sites))) or "none"
        raise RuntimeError(f"Expected one active HTTP site for {HOST}, found {len(sites)} ({paths})")
    path, body = sites.popitem()
    if not re.search(rf"^\s*root\s+{re.escape(str(ROOT))}\s*;", body, re.M):
        raise RuntimeError(f"Expected root {ROOT} in {path}, refusing to install")
    return path


def dedicated_site(data):
    """Only replace a locally edited file consisting of this host's server blocks.

    nginx -T already checked syntax. One matching server_name in a shared
    file is sufficient for discovery, but cannot authorize replacing the file.
    """
    try:
        tokens = shlex.shlex(data.decode())
        tokens.wordchars += "./-"
        depth = 0
        named = has_root = False
        directive = []
        for token in tokens:
            if token not in ("{", "}", ";"):
                directive.append(token)
                continue
            if token == "{":
                if depth == 0:
                    if directive != ["server"]:
                        return False
                    named = False
                depth += 1
            elif token == "}":
                if not depth or directive or (depth == 1 and not named):
                    return False
                depth -= 1
            elif depth == 0:
                return False
            elif depth == 1 and directive[:1] == ["server_name"]:
                if named or directive[1:] != [HOST]:
                    return False
                named = True
            elif depth == 1 and directive[:1] == ["root"]:
                if directive[1:] != [str(ROOT)]:
                    return False
                has_root = True
            directive.clear()
        return depth == 0 and not directive and has_root
    except ValueError:  # Unknown encoding or unrecognised quoting.
        return False


def nginx_test():
    subprocess.run(["nginx", "-t"], check=True)


def reload_nginx():
    subprocess.run(["systemctl", "reload", "nginx"], check=True)


def replace(data, target, mode, owner=None):
    """Rename on the target filesystem, including for restores from /var/backups."""
    with tempfile.NamedTemporaryFile(dir=target.parent, prefix=".links-", delete=False) as out:
        tmp = Path(out.name)
        try:
            out.write(data)
            out.flush()
            if owner:
                os.fchown(out.fileno(), owner.st_uid, owner.st_gid)
            os.fchmod(out.fileno(), mode)
            os.fsync(out.fileno())
            os.replace(tmp, target)
        finally:
            tmp.unlink(missing_ok=True)


def install(deploy, root, conf, backup_dir, apply, *, overwrite_local=False):
    conf = conf.resolve(strict=True)  # Keep the sites-enabled symlink.
    directories = {}
    for folder in (root, root / ".well-known"):
        if folder.is_symlink() or (folder.exists() and not folder.is_dir()):
            raise RuntimeError(f"Expected a real directory at {folder}")
        if folder.exists():
            info = folder.stat()
            if info.st_uid != os.geteuid() or info.st_mode & 0o022:
                raise RuntimeError(f"Unsafe owner or write permissions on {folder}")
            if stat.S_IMODE(info.st_mode) != 0o755:
                directories[folder] = stat.S_IMODE(info.st_mode)
        else:
            directories[folder] = None

    # The original sign-in site serves no index. Never bypass a changed page
    # on a site that already serves it, or switch back if the old file goes away.
    if not conf.is_file():
        raise RuntimeError(f"Expected a regular nginx site at {conf}")
    installed = hashlib.sha256(conf.read_bytes()).hexdigest()
    index = root / "index.html"
    alternate = installed == ALTERNATE_CONF_SHA256 or (
        not overwrite_local and installed == PREVIOUS[CONF] and not index.is_symlink() and index.is_file())
    changes = {}
    edits = set()
    conflicts = []
    for name in [*TYPES, CONF]:
        filename = ALTERNATE_PAGE if alternate and name == "index.html" else name
        path = conf if name == CONF else root / filename
        if path.is_symlink() or (path.exists() and not path.is_file()):
            conflicts.append(f"Unexpected file at {path}")
            continue
        old = path.stat() if path.exists() else None
        mode = stat.S_IMODE(old.st_mode) if name == CONF else 0o644
        expected = ALTERNATE_CONF_SHA256 if alternate and name == CONF else SHA256[name]
        if old:
            current = path.read_bytes()
            digest = hashlib.sha256(current).hexdigest()
            if digest not in (PREVIOUS.get(name), expected):
                if not overwrite_local:
                    conflicts.append(f"Local changes at {path} (SHA-256 {digest})")
                    continue
                if name == CONF and not dedicated_site(current):
                    conflicts.append(f"Cannot confirm {path} is dedicated to {HOST}")
                    continue
                edits.add(path)
            if digest == expected and stat.S_IMODE(old.st_mode) == mode:
                continue
        if name == CONF:
            data = alternate_config(deploy) if alternate else (deploy / CONF).read_bytes()
        else:
            data = (deploy / SITE / name).read_bytes()
        changes[path] = (data, mode, old)

    if conflicts:
        raise RuntimeError("Refusing to overwrite local files:\n" + "\n".join(conflicts))

    print(f"Active site: {conf}")
    if alternate:
        print(f"Page file: {root / ALTERNATE_PAGE} (leaving {index} untouched)")
    for path in [*directories, *changes]:
        print("Replace local edits" if path in edits else "Update", path)
    if not apply:
        print("Preview only. Add --apply to install and check HTTPS.")
        return
    if not changes and not directories:
        verify(deploy)
        return

    backup_dir.mkdir(parents=True, exist_ok=True)
    backup = Path(tempfile.mkdtemp(prefix="smaltino-links-", dir=backup_dir))
    print("Backup:", backup, flush=True)
    saved = {}
    for path, (_, _, old) in changes.items():
        if old:
            saved[path] = backup / (CONF if path == conf else path.name)
            shutil.copy2(path, saved[path])
    applied, made = [], []
    reloading = False
    try:
        for folder, mode in directories.items():
            if mode is None:
                folder.mkdir()
            made.append(folder)
            folder.chmod(0o755)
        for path, (data, mode, old) in changes.items():
            applied.append(path)
            replace(data, path, mode, old if path == conf else None)
        nginx_test()
        if conf in changes:
            reloading = True
            reload_nginx()
        # systemctl may return before the new workers serve the first request.
        for attempt in range(3):
            try:
                verify(deploy)
                break
            except (OSError, http.client.HTTPException, RuntimeError):
                if attempt == 2:
                    raise
                time.sleep(1)
    except BaseException as failure:
        # A failed write must not prevent restoration of the other files. The
        # original inode is still there if the atomic rename never took place.
        errors = []
        for path in reversed(applied):
            old = changes[path][2]
            try:
                if not old:
                    path.unlink(missing_ok=True)
                elif not path.exists() or not os.path.samestat(old, path.stat()):
                    replace(saved[path].read_bytes(), path, stat.S_IMODE(old.st_mode), old)
            except OSError as error:
                errors.append(f"{path}: {error}")
        for folder in reversed(made):
            try:
                if directories[folder] is None:
                    folder.rmdir()
                else:
                    folder.chmod(directories[folder])
            except OSError as error:
                errors.append(f"{folder}: {error}")
        if reloading and not errors:
            try:
                nginx_test()
                reload_nginx()
            except (OSError, subprocess.CalledProcessError) as error:
                errors.append(str(error))
        if errors:
            raise RuntimeError(f"{failure}. Incomplete rollback. Backup {backup}: " +
                               ", ".join(errors)) from failure
        print("Previous site restored.", file=sys.stderr)
        raise


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--apply", action="store_true", help="install, test nginx, reload and verify")
    mode.add_argument("--check", action="store_true", help="only check public HTTPS from any machine")
    parser.add_argument("--overwrite-local", action="store_true",
                        help="replace local edits to the six site files (including app associations) "
                             "and the dedicated nginx site, after backup")
    parser.add_argument("--deploy", type=Path, help="read pinned files from a local deploy/ directory")
    args = parser.parse_args()
    if args.check and args.overwrite_local:
        parser.error("--overwrite-local cannot be combined with --check")
    if not args.check and os.geteuid() != 0:
        parser.error("Run the preview and --apply as root on the nginx host.")
    with tempfile.TemporaryDirectory() as tmp:
        deploy = Path(tmp)
        stage(deploy, args.deploy)
        if args.check:
            verify(deploy)
            return
        os.environ["PATH"] = "/usr/sbin:/usr/bin:/sbin:/bin"
        lock = os.open("/etc/nginx", os.O_DIRECTORY)
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            dump = subprocess.check_output(["nginx", "-T"], text=True, errors="replace")
            install(deploy, ROOT, find_site(dump), Path("/var/backups"), args.apply,
                    overwrite_local=args.overwrite_local)
        finally:
            os.close(lock)


def interrupted(signum, frame):
    # Give the rollback a chance to finish even if the SSH session disappears.
    for sig in (signal.SIGHUP, signal.SIGTERM, signal.SIGINT):
        signal.signal(sig, signal.SIG_IGN)
    raise KeyboardInterrupt


if __name__ == "__main__":
    for sig in (signal.SIGHUP, signal.SIGTERM, signal.SIGINT):
        signal.signal(sig, interrupted)
    try:
        main()
    except KeyboardInterrupt:
        sys.exit("install-links: interrupted")
    except (OSError, http.client.HTTPException, RuntimeError, subprocess.CalledProcessError) as error:
        sys.exit(f"install-links: {error}")
