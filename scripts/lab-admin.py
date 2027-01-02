#!/usr/bin/env python3
"""What a lab server's admin does to an account, for the tests of a locked or suspended one.

usage: scripts/lab-admin.py suspend|unsuspend|lock|unlock USER_ID

Use the server named in LAB_SERVER (required with LAB_PORT) or look it up by SMALTINO_LAB_URL.
If both are set, they must agree. A test on a device, which cannot run this, asks the lab proxy
(POST /_proxy/admin), which runs it for the server it was started for.

The admin is an account of the lab's own, `smaltino-lab-admin`, made once and kept: on a lab
asaroton by flagging it in the server's database (the lab's configuration, which
scripts/lab.sh writes, names no admins), on the lab Synapse with Synapse's own tool
(register_new_matrix_user, through the registration secret in the container). Its access
token is kept in lab-admin-SERVER.token in that server's fixture directory. Only the primary
asaroton uses LAB_ASAROTON_DIR when set. All others use the checkout's .lab.

The account is then locked or suspended the way each server has it: asaroton by the spec's
endpoints (Matrix v1.18, `PUT /_matrix/client/v1/admin/lock|suspend/{userId}`), Synapse,
which has none of those yet, by its admin API (`PUT /_synapse/admin/v1/suspend/{userId}`,
and `locked` in `PUT /_synapse/admin/v2/users/{userId}`).
"""
import json
import os
import re
import subprocess
import sys
import urllib.error
import urllib.parse
import urllib.request

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LAB = os.path.join(ROOT, ".lab")
SERVERS = ("asaroton", "synapse", "restarts", "next", "trial")
NAME = "smaltino-lab-admin"
PASSWORD = "smaltino-lab-admin-secret"
# scripts/lab.sh: the Synapse container and the server names.
SYNAPSE_CONTAINER = "smaltino-lab-synapse"


def lab_url(server: str) -> str:
    return subprocess.run(
        [os.path.join(ROOT, "scripts", "lab.sh"), "url"],
        env={**os.environ, "LAB_SERVER": server}, capture_output=True, text=True, check=True,
    ).stdout.strip()


def which_server() -> tuple[str, str]:
    named = os.environ.get("LAB_SERVER")
    wanted = os.environ.get("SMALTINO_LAB_URL")
    if named:
        url = lab_url(named)
        if wanted is not None and wanted.rstrip("/") != url.rstrip("/"):
            sys.exit(f"lab-admin: SMALTINO_LAB_URL does not match the {named} lab")
        return named, url
    # An override gives every candidate the same address. Taking the first
    # match would use the primary lab's admin and database for another lab.
    if os.environ.get("LAB_PORT"):
        sys.exit("lab-admin: set LAB_SERVER when using LAB_PORT")
    for server in SERVERS:
        try:
            url = lab_url(server)
        except subprocess.CalledProcessError:
            # A stale listener on a different lab need not prevent this lookup.
            continue
        if wanted and url.rstrip("/") == wanted.rstrip("/"):
            return server, url
    sys.exit(f"lab-admin: no lab server at {wanted!r}; set LAB_SERVER or SMALTINO_LAB_URL")


def fixture_dir(server: str) -> str:
    # Follow lab.sh after selection, even when the caller supplied only a URL.
    directory = (os.environ.get("LAB_ASAROTON_DIR") if server == "asaroton" else None) or LAB
    if not os.path.isabs(directory) or not os.path.isdir(directory):
        sys.exit(f"lab-admin: expected an absolute, existing fixture directory for {server}")
    return os.path.realpath(directory)


def call(method: str, url: str, body=None, token=None) -> tuple[int, dict]:
    data = None if body is None else json.dumps(body).encode()
    request = urllib.request.Request(url, data=data, method=method)
    request.add_header("Content-Type", "application/json")
    if token:
        request.add_header("Authorization", f"Bearer {token}")
    try:
        with urllib.request.urlopen(request, timeout=30) as answer:
            return answer.status, json.loads(answer.read() or b"{}")
    except urllib.error.HTTPError as answer:
        try:
            return answer.code, json.loads(answer.read() or b"{}")
        except ValueError:
            return answer.code, {}


def make_admin(server: str, url: str, directory: str) -> None:
    if server == "synapse":
        # Makes the account an admin, or says it is there already.
        subprocess.run(
            ["docker", "exec", SYNAPSE_CONTAINER, "register_new_matrix_user", "-c", "/data/homeserver.yaml",
             "-u", NAME, "-p", PASSWORD, "-a", "http://localhost:8008"],
            capture_output=True, text=True,
        )
        return
    status, answer = call("POST", f"{url}/_matrix/client/v3/register", {
        "username": NAME, "password": PASSWORD, "inhibit_login": True, "auth": {"type": "m.login.dummy"},
    })
    if status == 200:
        user_id = answer["user_id"]
    elif answer.get("errcode") == "M_USER_IN_USE":
        user_id = None
    else:
        sys.exit(f"lab-admin: could not register {NAME}: {status} {answer}")
    with open(os.path.join(directory, f"{server}.toml")) as config:
        database = re.search(r'^database_url = "([^"]+)"', config.read(), re.M).group(1)
    who = f"user_id = '{user_id}'" if user_id else f"user_id LIKE '@{NAME}:%'"
    subprocess.run(
        ["psql", database, "-Atqc", f"UPDATE users SET is_admin = true WHERE {who}"],
        check=True, capture_output=True, text=True,
    )


def admin_token(server: str, url: str) -> str:
    directory = fixture_dir(server)
    kept = os.path.join(directory, f"lab-admin-{server}.token")
    if os.path.exists(kept):
        with open(kept) as file:
            token = file.read().strip()
        if call("GET", f"{url}/_matrix/client/v3/account/whoami", token=token)[0] == 200:
            return token
    make_admin(server, url, directory)
    # A sign-in after the flag: asaroton keeps what it knew of a token from its first use.
    status, answer = call("POST", f"{url}/_matrix/client/v3/login", {
        "type": "m.login.password", "password": PASSWORD, "identifier": {"type": "m.id.user", "user": NAME},
    })
    if status != 200:
        sys.exit(f"lab-admin: could not sign in as {NAME}: {status} {answer}")
    token = answer["access_token"]
    with open(kept, "w") as file:
        file.write(token)
    return token


def main() -> None:
    if len(sys.argv) != 3 or sys.argv[1] not in ("suspend", "unsuspend", "lock", "unlock"):
        sys.exit(__doc__.split("\n\n")[1])
    what, user = sys.argv[1], sys.argv[2]
    server, url = which_server()
    token = admin_token(server, url)
    on = what in ("suspend", "lock")
    quoted = urllib.parse.quote(user, safe="")
    if server == "synapse":
        if what.endswith("suspend"):
            request = ("PUT", f"/_synapse/admin/v1/suspend/{quoted}", {"suspend": on})
        else:
            request = ("PUT", f"/_synapse/admin/v2/users/{quoted}", {"locked": on})
    elif what.endswith("suspend"):
        request = ("PUT", f"/_matrix/client/v1/admin/suspend/{quoted}", {"suspended": on})
    else:
        request = ("PUT", f"/_matrix/client/v1/admin/lock/{quoted}", {"locked": on})
    method, path, body = request
    status, answer = call(method, url + path, body, token)
    print(json.dumps({"status": status, "answer": answer}))
    sys.exit(0 if 200 <= status < 300 else 1)


if __name__ == "__main__":
    main()
