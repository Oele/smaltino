#!/usr/bin/env python3
"""Tests of the production log collector, on made-up nginx and journal records (documentation addresses,
example names, invented tokens): never real data.

    python3 scripts/prodlog/test_collect.py
"""
import calendar
import contextlib
import gzip
import importlib.util
import io
import json
import os
import pathlib
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

HERE = pathlib.Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("collect", HERE / "collect.py")
collect = importlib.util.module_from_spec(spec)
spec.loader.exec_module(collect)

NOW = calendar.timegm((2026, 11, 27, 12, 0, 0))
MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"]

FIREFOX = "Mozilla/5.0 (X11; Linux x86_64; rv:140.0) Gecko/20100101 Firefox/140.0"
WEB = "https://chat.cluephone.org"
SLIDING = "/_matrix/client/unstable/org.matrix.simplified_msc3575/sync"
TOKEN = "syt_c2VjcmV0dXNlcg_ZmFrZXRva2VuZmFrZQ_1a2b3c"
ROOM = "!fakeRoomAbcdef:example.org"
USER = "@alice:example.org"
# Everything a line may carry that must never come out.
SECRETS = [
    "192.0.2.", "198.51.100.", "203.0.113.", "2001:db8", TOKEN, "syt_", "access_token", "alice", "example.org",
    "fakeRoom", "example.net", "Firefox", "Synapse/", "curl/", "pos=", "since=", "?", "holiday", "chat.cluephone.org",
]


def stamp(epoch, offset_minutes=0):
    """$time_local for `epoch`, written in a zone `offset_minutes` east of UTC."""
    y, mo, d, h, mi, s = __import__("time").gmtime(epoch + offset_minutes * 60)[:6]
    sign = "+" if offset_minutes >= 0 else "-"
    off = abs(offset_minutes)
    return "%02d/%s/%04d:%02d:%02d:%02d %s%02d%02d" % (d, MONTHS[mo - 1], y, h, mi, s, sign, off // 60, off % 60)


def line(addr, epoch, request, status, referer="-", agent="-", extra="", offset=0):
    return '%s - - [%s] "%s HTTP/1.1" %d 512 "%s" "%s"%s\n' % (addr, stamp(epoch, offset), request, status, referer, agent, extra)


def fixture(folder):
    """Writes access.log and its rotated copies; returns the config for them."""
    current, one, two, three = [], [], [], []
    # smaltino web, with $request_time and $http_origin logged (the suggested log_format).
    for i in range(10):
        current.append(line("192.0.2.10", NOW - 3000 + i * 60, "POST %s?pos=12&timeout=30000" % SLIDING, 200,
                            agent=FIREFOX, extra=' 30.012 "%s"' % WEB))
    # smaltino web as it would be with a Referer (were the site to send one).
    current.append(line("192.0.2.11", NOW - 2900, "GET /_matrix/client/v3/account/whoami", 200,
                        referer=WEB + "/", agent=FIREFOX))
    # The Android app (its core's HTTP client says "smaltino"), in a zone east of UTC.
    for i in range(5):
        current.append(line("198.51.100.7", NOW - 2800 + i, "GET /_matrix/client/v3/rooms/%s/messages?access_token=%s&from=t1-2"
                            % (ROOM.replace("!", "%21").replace(":", "%3A"), TOKEN), 200, agent="smaltino", offset=60))
    current.append(line("198.51.100.7", NOW - 2700, "GET /_matrix/client/v3/profile/%s/displayname" % USER, 404, agent="smaltino"))
    current.append(line("198.51.100.7", NOW - 2700, "PUT /_matrix/client/v3/rooms/%s/send/m.room.message/m1764.0" % ROOM,
                        200, agent="smaltino"))
    current.append(line("198.51.100.7", NOW - 2690, "GET /_matrix/client/v1/media/download/example.net/AbCdEfGhIjKlMn/holiday.jpg",
                        200, agent="smaltino"))
    # A smaltino device stuck in a loop: 50 syncs in one minute, the last ones failing.
    for i in range(50):
        current.append(line("203.0.113.5", NOW - 1800 + i, "POST %s?pos=%d" % (SLIDING, i), 200 if i < 45 else 502,
                            agent="smaltino"))
    # Another one, busy but under the threshold: 20 a minute for three minutes.
    for i in range(60):
        current.append(line("2001:db8::42", NOW - 1500 + i * 3, "POST %s" % SLIDING, 200, agent="smaltino"))
    # The SDK's own user agent (smaltino on iOS, or another matrix-rust-sdk client).
    current.append(line("203.0.113.9", NOW - 1200, "GET /_matrix/client/v3/keys/query", 200, agent="matrix-rust-sdk"))
    # Another web client (with a referer of its own) and a browser with neither.
    current.append(line("192.0.2.20", NOW - 1100, "GET /_matrix/client/versions", 200,
                        referer="https://app.example.net/", agent=FIREFOX))
    current.append(line("192.0.2.21", NOW - 1000, "GET /.well-known/matrix/client", 200, agent=FIREFOX))
    # Federation, other tools, other sites in a shared log, and a line that is not one.
    current.append(line("198.51.100.30", NOW - 900, "PUT /_matrix/federation/v1/send/1764230000123", 200,
                        agent="Synapse/1.140.0"))
    current.append(line("198.51.100.31", NOW - 800, "GET /_matrix/client/v3/login", 200, agent="curl/8.5.0"))
    current.append(line("198.51.100.31", NOW - 700, "GET /index.html", 200, agent="curl/8.5.0"))
    current.append("this is not a log line\n")

    # access.log.1: earlier today.
    for i in range(3):
        one.append(line("198.51.100.7", NOW - 10 * 3600 + i, "GET /_matrix/client/v3/account/whoami", 401, agent="smaltino"))
    # access.log.2.gz: one line inside a 24 h window, one before it.
    two.append(line("198.51.100.7", NOW - 26 * 3600, "GET /_matrix/client/v3/pushrules/", 200, agent="smaltino"))
    two.append(line("198.51.100.7", NOW - 23 * 3600, "GET /_matrix/client/v3/pushrules/", 200, agent="smaltino"))
    # access.log.3.gz: two days ago, only in a 72 h window.
    three.append(line("198.51.100.7", NOW - 50 * 3600, "GET /_matrix/client/v3/capabilities", 200, agent="smaltino"))

    log = os.path.join(folder, "access.log")
    with open(log, "w") as f:
        f.writelines(current)
    with open(log + ".1", "w") as f:
        f.writelines(one)
    with gzip.open(log + ".2.gz", "wt") as f:
        f.writelines(two)
    with gzip.open(log + ".3.gz", "wt") as f:
        f.writelines(three)
    # Unrelated files in the folder are left alone.
    with open(os.path.join(folder, "access.log.bak"), "w") as f:
        f.write(line("192.0.2.99", NOW - 60, "GET /_matrix/client/v3/sync", 200, agent="smaltino"))
    for name, age in (("access.log", 60), ("access.log.1", 2 * 3600), ("access.log.2.gz", 22 * 3600),
                      ("access.log.3.gz", 49 * 3600), ("access.log.bak", 60)):
        os.utime(os.path.join(folder, name), (NOW - age, NOW - age))
    config = json.loads(json.dumps(collect.DEFAULTS))
    config["logs"] = [log]
    return config


def endpoint(result, kind, name):
    for e in result["endpoints"]:
        if e["kind"] == kind and e["endpoint"] == name:
            return e
    return None


class Collect(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.TemporaryDirectory()
        cls.config = fixture(cls.tmp.name)
        cls.day = collect.collect(cls.config, 24, NOW)
        cls.three_days = collect.collect(cls.config, 72, NOW)

    @classmethod
    def tearDownClass(cls):
        cls.tmp.cleanup()

    def test_kinds(self):
        kinds = {k: v["requests"] for k, v in self.day["kinds"].items()}
        self.assertEqual(kinds["smaltino-web"], 11)
        self.assertEqual(kinds["smaltino-native"], 5 + 1 + 1 + 1 + 50 + 60 + 3 + 1)
        self.assertEqual(kinds["sdk"], 1)
        self.assertEqual(kinds["browser-other"], 1)
        self.assertEqual(kinds["browser-noref"], 1)
        self.assertEqual(kinds["federation"], 1)
        self.assertEqual(kinds["other"], 1)
        self.assertEqual(self.day["kinds"]["smaltino-web"]["clients"], 2)

    def test_the_apps_user_agents(self):
        # What the apps send since December 2026 (docs/PRODLOG.md), and what they sent before.
        sync = "/_matrix/client/v4/sync"
        for agent in (
            "smaltino/1351 (Android 15)",
            "smaltino/1327 (iOS 26.1)",
            "smaltino/1327 (iOS 26.1; notifications)",
            "Smaltino/1327 CFNetwork/3860.100.1 Darwin/25.1.0",
            "smaltino",
        ):
            self.assertEqual(collect.kind_of(sync, "-", agent, None, {WEB}), "smaltino-native", agent)
        self.assertEqual(collect.kind_of(sync, "-", "matrix-rust-sdk", None, {WEB}), "sdk")

    def test_the_core_on_a_computer(self):
        # The agents' Matrix bridges name themselves as a process of the core on a computer;
        # the core's own tests and tools say `desktop` too. No app does.
        sync = "/_matrix/client/v4/sync"
        for agent in (
            "smaltino/0.1.0+a3f40d4bf (desktop Linux 7.0; bridge)",
            "smaltino/0.1.0+a3f40d4bf (desktop; bridge)",
            "smaltino/dev (desktop)",
        ):
            self.assertEqual(collect.kind_of(sync, "-", agent, None, {WEB}), "smaltino-desktop", agent)

    def test_normalised_endpoints(self):
        names = {(e["kind"], e["endpoint"]) for e in self.day["endpoints"]}
        for expected in [
            ("smaltino-web", "POST " + SLIDING),
            ("smaltino-native", "GET /_matrix/client/v3/rooms/{id}/messages"),
            ("smaltino-native", "GET /_matrix/client/v3/profile/{id}/displayname"),
            ("smaltino-native", "PUT /_matrix/client/v3/rooms/{id}/send/m.room.message/{id}"),
            ("smaltino-native", "GET /_matrix/client/v1/media/download/{server}/{media}/{file}"),
            ("federation", "PUT /_matrix/federation/v1/send/{id}"),
            ("browser-noref", "GET /.well-known/matrix/client"),
        ]:
            self.assertIn(expected, names)
        cases = {
            "/_matrix/client/v3/user/@a:example.org/rooms/!r:example.org/tags/u.secret": "/_matrix/client/v3/user/{id}/rooms/{id}/tags/{tag}",
            "/_matrix/client/v3/pushrules/global/content/mykeyword/enabled": "/_matrix/client/v3/pushrules/global/content/{rule}/enabled",
            "/_matrix/client/v3/rooms/!r:x/state/m.room.member/@a:x": "/_matrix/client/v3/rooms/{id}/state/m.room.member/{id}",
            "/_matrix/client/v3/sendToDevice/m.room.encrypted/abcdef": "/_matrix/client/v3/sendToDevice/m.room.encrypted/{id}",
            "/_matrix/client/v3/user/@a:x/account_data/private_thing": "/_matrix/client/v3/user/{id}/account_data/{type}",
            "/_matrix/client/v3/user/@a:x/filter/12": "/_matrix/client/v3/user/{id}/filter/{n}",
            "/_matrix/client/v3/devices/ABCDEFGHIJ": "/_matrix/client/v3/devices/{id}",
            "/_matrix/key/v2/query/matrix.example.org:8448": "/_matrix/key/v2/query/{server}",
            "/_matrix/client/v3/rooms/%23alias%3Aexample.org/join": "/_matrix/client/v3/rooms/{id}/join",
            "/_matrix/client/v3/createRoom": "/_matrix/client/v3/createRoom",
            "/_matrix/client/v3/rooms/!r:x/receipt/m.read/$e": "/_matrix/client/v3/rooms/{id}/receipt/m.read/{id}",
        }
        for path, expected in cases.items():
            self.assertEqual(collect.normalise_path(path), expected, path)

    def test_status_and_top_errors(self):
        sync = endpoint(self.day, "smaltino-native", "POST " + SLIDING)
        self.assertEqual(sync["status"], {"2xx": 105, "5xx": 5})
        self.assertIn({"kind": "smaltino-native", "endpoint": "POST " + SLIDING, "status": 502, "count": 5}, self.day["top_5xx"])
        self.assertIn({"kind": "smaltino-native", "endpoint": "GET /_matrix/client/v3/account/whoami", "status": 401, "count": 3},
                      self.day["top_4xx"])

    def test_rotated_and_gzipped(self):
        # access.log, .1 and .2.gz in a day (.3.gz was last written before it); all four in three.
        self.assertEqual(self.day["log"]["files"], 3)
        self.assertEqual(self.three_days["log"]["files"], 4)
        pushrules = endpoint(self.day, "smaltino-native", "GET /_matrix/client/v3/pushrules/")
        self.assertEqual(pushrules["requests"], 1)
        self.assertEqual(endpoint(self.three_days, "smaltino-native", "GET /_matrix/client/v3/pushrules/")["requests"], 2)
        self.assertIsNone(endpoint(self.day, "smaltino-native", "GET /_matrix/client/v3/capabilities"))
        self.assertIsNotNone(endpoint(self.three_days, "smaltino-native", "GET /_matrix/client/v3/capabilities"))
        self.assertEqual(self.day["log"]["unparsed"], 1)
        self.assertEqual(self.day["log"]["other_paths"], 1)

    def test_loop(self):
        self.assertEqual(len(self.day["loops"]), 1)
        loop = self.day["loops"][0]
        self.assertEqual(loop["kind"], "smaltino-native")
        self.assertEqual(loop["endpoint"], "POST " + SLIDING)
        self.assertEqual(loop["clients_over"], 1)
        self.assertEqual(loop["max_per_minute"], 50)
        self.assertEqual(loop["minutes_over"], 1)
        self.assertEqual(loop["threshold"], 30)
        self.assertEqual(loop["clients"], 2)

    def test_durations_and_fields(self):
        self.assertTrue(self.day["log"]["fields"]["request_time"])
        self.assertTrue(self.day["log"]["fields"]["origin"])
        web = endpoint(self.day, "smaltino-web", "POST " + SLIDING)
        self.assertEqual(web["duration_counts"], [0, 0, 0, 0, 0, 10, 0, 0])
        self.assertEqual(web["duration_max"], 30.012)
        self.assertNotIn("duration_counts", endpoint(self.day, "smaltino-native", "POST " + SLIDING))

    def test_nothing_personal(self):
        for result in (self.day, self.three_days):
            text = json.dumps(result)
            for secret in SECRETS:
                self.assertNotIn(secret, text)
            for e in result["endpoints"]:
                self.assertNotRegex(e["endpoint"], r"[@!$#%:?=]")

    def test_time_zones(self):
        with tempfile.TemporaryDirectory() as folder:
            log = os.path.join(folder, "access.log")
            with open(log, "w") as f:
                f.write(line("192.0.2.1", NOW - 100, "GET /_matrix/client/versions", 200, offset=60))
                f.write(line("192.0.2.1", NOW - 200, "GET /_matrix/client/versions", 200, offset=-330))
                f.write(line("192.0.2.1", NOW - 25 * 3600, "GET /_matrix/client/versions", 200, offset=120))
            config = json.loads(json.dumps(collect.DEFAULTS))
            config["logs"] = [log]
            result = collect.collect(config, 24, NOW)
            self.assertEqual((result["log"]["first"], result["log"]["last"]), (NOW - 200, NOW - 100))
            self.assertEqual(result["log"]["matrix_requests"], 2)

    def test_corrupt_gzip(self):
        with tempfile.TemporaryDirectory() as folder:
            log = os.path.join(folder, "access.log")
            with open(log, "w") as f:
                f.write(line("192.0.2.1", NOW - 60, "GET /_matrix/client/versions", 200, agent="smaltino"))
            with open(log + ".2.gz", "wb") as f:
                f.write(gzip.compress(line("192.0.2.1", NOW - 600, "GET /_matrix/client/versions", 200).encode())[:20])
            config = json.loads(json.dumps(collect.DEFAULTS))
            config["logs"] = [log, os.path.join(folder, "missing.log")]
            result = collect.collect(config, 24, NOW)
            self.assertEqual(result["kinds"]["smaltino-native"]["requests"], 1)
            self.assertTrue(any("access.log.2.gz" in e for e in result["log"]["errors"]))
            self.assertTrue(any("missing.log" in e for e in result["log"]["errors"]))
            self.assertNotIn(folder, json.dumps(result))


def envelope(message, t=NOW - 60):
    return json.dumps({"MESSAGE": message, "__REALTIME_TIMESTAMP": str(t * 1_000_000)})


def native_event(**kwargs):
    fields = dict(message="request", method="POST", route="/_matrix/client/v4/sync",
                  status=400, ms=50, agent="smaltino", errcode="M_UNKNOWN_POS")
    fields.update(kwargs)
    return json.dumps({"target": "asaroton::request", "level": "INFO", "fields": fields})


def run_journal(records, exitcode=0, *, command="1", scoped=False, **options):
    """Run the collector's forced-command entry point with a synthetic journalctl executable."""
    with tempfile.TemporaryDirectory() as folder:
        root = pathlib.Path(folder)
        config = root / "config.json"
        config.write_text(json.dumps({"source": "asaroton-journal", "thresholds": {"sync": 2}, **options}))
        data = root / "entries"
        data.write_text("\n".join(records) + "\n")
        reader = root / "journalctl"
        expected = (["-n", "/usr/local/sbin/agents-journal", "asaroton", "--since", f"@{NOW-3600}",
                     "--until", f"@{NOW}", "-o", "json"] if scoped else
                    ["--no-pager", "--output=json", "--output-fields=MESSAGE", f"--since=@{NOW-3600}",
                     f"--until=@{NOW}", "_SYSTEMD_UNIT=asaroton.service"])
        reader.write_text(
            f"#!{sys.executable}\nimport sys\n"
            f"assert sys.argv[1:] == {expected!r}\n"
            f"with open({str(data)!r}) as f:\n    sys.stdout.write(f.read())\n"
            "print('private journal diagnostic', file=sys.stderr)\n"
            f"sys.exit({exitcode})\n"
        )
        reader.chmod(0o700)
        with mock.patch.object(collect, "SUDO" if scoped else "JOURNALCTL", str(reader)), contextlib.redirect_stdout(io.StringIO()) as out:
            if scoped:
                return collect.collect(collect.load_config(config), 1, NOW, scoped_journal=True)
            collect.main(["collect.py", "--config", str(config), "--now", str(NOW)], {"SSH_ORIGINAL_COMMAND": command})
        return json.loads(out.getvalue())


class NativeJournal(unittest.TestCase):
    def test_requests_and_identities(self):
        # The same device moves address and agent. Another device, a server and anonymous
        # requests with a real address have separate identities. A UA alone has none.
        records = [envelope(native_event(user=USER, device="secretdevice", client="192.0.2.1")),
                   envelope(native_event(user=USER, device="secretdevice", client="192.0.2.2")),
                   envelope(native_event(user=USER, device="secretdevice", agent="Smaltino/2")),
                   envelope(native_event(user=USER, device="newdevice")),
                   envelope(native_event(client="192.0.2.1")), envelope(native_event(client="192.0.2.1")),
                   envelope(native_event(client="-")), envelope(native_event(client="invalid"))]
        records.extend([envelope(native_event())] * 30)
        records.extend([
            envelope(native_event(method="GET", route="/_matrix/federation/v1/version", agent="Synapse/1",
                                  server="private.example.net", status=200, ms=70000)),
            envelope(native_event(method="GET", route="/_matrix/federation/v1/version", agent="Synapse/2",
                                  server="private.example.net", status=200, ms=70))])
        result = run_journal(records)
        self.assertEqual(result["log"]["source"], "asaroton-journal")
        self.assertEqual(result["log"]["fields"], {"request_time": True, "origin": False})
        self.assertEqual(result["log"]["matrix_requests"], 40)
        self.assertEqual(result["log"]["unidentified_requests"], 32)
        sync = endpoint(result, "smaltino-native", "POST /_matrix/client/v4/sync")
        self.assertEqual((sync["clients"], sync["max_per_minute"], sync["clients_over"]), (3, 3, 1))
        self.assertEqual(sync["duration_counts"][0], 38)
        self.assertEqual(sync["matrix_errors"], {"400": {"M_UNKNOWN_POS": 38}})
        self.assertEqual(result["top_4xx"][0]["matrix_errors"], {"M_UNKNOWN_POS": 38})
        self.assertEqual(len(result["loops"]), 1)
        fed = endpoint(result, "federation", "GET /_matrix/federation/v1/version")
        self.assertEqual((fed["clients"], fed["duration_counts"][-1], fed["duration_max"]), (1, 1, 70))
        for secret in SECRETS + ["secretdevice", "newdevice", "Smaltino/2", "private journal diagnostic"]:
            self.assertNotIn(secret, json.dumps(result))

    def test_text_formats_and_untrusted_fields(self):
        route = "/_matrix/client/v3/rooms/{room_id}/messages"
        header = "2026-11-27T11:59:00Z  INFO asaroton::request: request "
        text = header + f'method=GET route={route} status=403 ms=9 bytes=88 user={USER} device=secretdevice ' + (
            r'errcode=M_FORBIDDEN agent="Mozilla/5.0 (with \"quotes\" and errcode=M_PRIVATE)"')
        coloured = text.replace("INFO", "\x1b[32mINFO\x1b[0m")
        secret_route = "/_matrix/client/v3/alice/private/secret"
        secret_type = "/_matrix/client/v3/rooms/{secret}/messages"
        errors = [envelope(native_event(method="PRIVATE", route=path, status=404, errcode=err))
                  for path, err in [(secret_route, "M_ALICE"), (secret_type, "custom.example.org"),
                                    ("/_matrix/client/v3/login?access_token=" + TOKEN, "M_NOT_FOUND")]]
        result = run_journal([envelope(text), envelope(list(coloured.encode())), *errors,
                              envelope(native_event(route="/private.example.org/raw")),
                              envelope("WARN other: somebody said " + text),
                              envelope(native_event().replace("asaroton::request", "other")),
                              envelope(native_event(), NOW - 3601), envelope(native_event(), NOW + 1),
                              envelope(text + " status=401"), envelope(None), envelope([256]),
                              envelope(native_event(ms={})), "[]", "broken raw private record"])
        self.assertEqual(result["log"]["matrix_requests"], 5)
        self.assertEqual(result["log"]["other_paths"], 1)
        self.assertEqual(result["log"]["unparsed"], 6)
        self.assertEqual(result["log"]["first"], NOW - 60)
        matched = endpoint(result, "browser-noref", "GET " + route)
        self.assertEqual((matched["requests"], matched["clients"]), (2, 1))
        self.assertEqual(matched["matrix_errors"], {"403": {"M_FORBIDDEN": 2}})
        unmatched = endpoint(result, "smaltino-native", "OTHER {other-route}")
        self.assertEqual(unmatched["matrix_errors"], {"404": {"M_NOT_FOUND": 1, "{other}": 2}})
        for secret in SECRETS + ["secret", "private", "M_ALICE", "M_PRIVATE", "PRIVATE"]:
            self.assertNotIn(secret, json.dumps(result))

    def test_journal_web_origin_and_preflight(self):
        route = "/_matrix/client/v3/sync"
        preflight = f'INFO asaroton::request: request method=OPTIONS route={route} status=204 ms=12'
        text = f'{preflight} agent="Mozilla/5.0" client=192.0.2.1'
        def event(**extra):
            return envelope(native_event(method="OPTIONS", route=route, status=204, ms=12, agent="Mozilla/5.0", **extra))

        web = "https://chat.example.net:8443"
        records = [event(origin=web), envelope(f'{text} origin="{web}"'), event(), envelope(text),
                   event(origin="http://[::1]:8080"), event(origin=web + ".private"),
                   event(origin="https://chat.example.net.evil.example:8443"),
                   event(origin=web + "/private?token=secret"), event(origin="https://name:secret@chat.example.net:8443"),
                   event(origin="null"), envelope(f'{text} origin="{web}" origin="{web}"')]
        result = run_journal(records, web_origins=["HTTPS://CHAT.EXAMPLE.NET:8443/"])
        self.assertEqual(result["log"]["matrix_requests"], len(records))
        self.assertEqual(result["log"]["fields"], {"request_time": True, "origin": True})
        label = "OPTIONS " + route
        self.assertEqual(endpoint(result, "smaltino-web", label)["requests"], 2)
        self.assertEqual(endpoint(result, "browser-other", label)["requests"], 2)
        self.assertEqual(endpoint(result, "browser-noref", label)["requests"], 6)
        self.assertEqual(endpoint(result, "other", label)["requests"], 1)
        for private in [web, "example.net", "evil.example", "private", "secret", "[::1]", "Mozilla/5.0"]:
            self.assertNotIn(private, json.dumps(result))

    def test_embedded_oauth_routes_use_public_templates(self):
        regular = "/_lithostroton"
        private = "/deployment/secret-mount"
        templates = ["/", "/oauth2/authorize", "/oauth2/token", "/oidc/{provider}/callback",
                     "/rendezvous/{id}", "/.well-known/openid-configuration"]
        for mount in [regular, private]:
            with self.subTest(mount=mount):
                options = {} if mount == regular else {"oauth_path": mount + "/"}
                records = [envelope(native_event(route=mount + suffix)) for suffix in templates]
                unknown = ["/oidc/secret-provider/callback", "/rendezvous/secret-code", "/{*rest}", "/other"]
                records.extend(envelope(native_event(route=mount + suffix)) for suffix in unknown)
                records.append(envelope(native_event(route=mount + "-else/oauth2/token")))
                result = run_journal(records, **options)
                for suffix in templates:
                    self.assertEqual(endpoint(result, "smaltino-native", "POST " + regular + suffix)["requests"], 1)
                self.assertEqual(endpoint(result, "smaltino-native", "POST {other-route}")["requests"], len(unknown))
                self.assertEqual(result["log"]["other_paths"], 1)
                for name in [private, "secret-provider", "secret-code"]:
                    self.assertNotIn(name, json.dumps(result))

    def test_opaque_device_with_whitespace(self):
        header = "INFO asaroton::request: request method=POST route=/_matrix/client/v4/sync status=400 ms=50"
        text = f'{header} user={USER} device=my private phone errcode=M_UNKNOWN_POS agent="smaltino"'
        structured = native_event(user=USER, device="my private phone")
        result = run_journal([envelope(text)] * 4 + [envelope(structured)] * 4 + [
            envelope(text + " status=401"), envelope(structured.replace('"ms": 50', '"ms": 2, "ms": 50')),
            envelope(f'{header} user={USER} device=my server=private.example.org agent="smaltino"')])
        self.assertEqual(result["log"]["unparsed"], 2)
        self.assertEqual(result["log"]["matrix_requests"], 9)
        self.assertEqual(result["log"]["unidentified_requests"], 5)
        coarse = endpoint(result, "other", "POST /_matrix/client/v4/sync")
        self.assertEqual((coarse["clients"], coarse["codes"], coarse["duration_counts"][0]), (0, {"400": 5}, 5))
        complete = endpoint(result, "smaltino-native", "POST /_matrix/client/v4/sync")
        self.assertEqual((complete["clients"], complete["clients_over"], complete["matrix_errors"]),
                         (1, 1, {"400": {"M_UNKNOWN_POS": 4}}))
        self.assertNotIn("private", json.dumps(result))

    def test_anonymous_traffic_has_no_loops(self):
        result = run_journal([envelope(native_event())] * 90)
        sync = endpoint(result, "smaltino-native", "POST /_matrix/client/v4/sync")
        self.assertEqual((sync["requests"], sync["clients"], sync["max_per_minute"]), (90, 0, 0))
        self.assertEqual(result["loops"], [])

    def test_different_unmatched_routes_cannot_form_an_endpoint_loop(self):
        requests = [envelope(native_event(user=USER, route=f"/_matrix/client/v3/private{i}")) for i in range(75)]
        result = run_journal(requests)
        entry = endpoint(result, "smaltino-native", "POST {other-route}")
        self.assertEqual((entry["requests"], entry["clients"], entry["clients_over"]), (75, 1, 0))
        self.assertEqual(result["loops"], [])

    def test_scoped_desktop_reader_and_source_requirement(self):
        records = [envelope(native_event(user=USER, device="testdevice"))]
        direct = run_journal(records, command="journal 1")
        self.assertEqual(direct["log"]["matrix_requests"], 1)
        self.assertEqual(run_journal(records, scoped=True), direct)
        with mock.patch.object(collect, "nginx_requests", side_effect=AssertionError("unexpected nginx read")):
            with self.assertRaisesRegex(collect.Refused, "^asaroton-journal source required$"):
                run_journal(records, command="journal 1", source="nginx")
            with self.assertRaisesRegex(collect.Refused, "^asaroton-journal source required$"):
                run_journal(records, scoped=True, source="nginx")
        for command in ["journal", "journal 0", "journal 73", "journal 01", "journal +1", "journal  1",
                        " journal 1", "journal 1 ", "journal 1\n", "journal 1 2", "journal 1; ls"]:
            with self.subTest(command=command), self.assertRaisesRegex(collect.Refused, "^usage:"):
                run_journal(records, command=command)

    def test_journal_failure_after_partial_output(self):
        with self.assertRaisesRegex(collect.Refused, r"^journalctl failed.*\(exit 7\)$"):
            run_journal([envelope(native_event())], exitcode=7)

    def test_unknown_source_is_refused(self):
        with tempfile.TemporaryDirectory() as folder:
            config = pathlib.Path(folder) / "config.json"
            config.write_text('{"source": "some-private-command"}')
            with self.assertRaisesRegex(collect.Refused, "^config source must be nginx or asaroton-journal$"):
                collect.load_config(config)


class Arguments(unittest.TestCase):
    def test_hours(self):
        self.assertEqual(collect.parse_hours(None), 24)
        self.assertEqual(collect.parse_hours(""), 24)
        self.assertEqual(collect.parse_hours("  "), 24)
        self.assertEqual(collect.parse_hours("1"), 1)
        self.assertEqual(collect.parse_hours("24"), 24)
        self.assertEqual(collect.parse_hours(" 72\n"), 72)
        for bad in ["0", "73", "99", "100", "-1", "+5", "05", "1.5", "1e1", "24 25", "24;id", "$(id)", "`id`",
                    "24 && cat /etc/shadow", "--config /etc/shadow", "٢٤", "0x10", "twenty", "24\n25"]:
            with self.assertRaises(collect.Refused, msg=repr(bad)):
                collect.parse_hours(bad)

    def run_script(self, command, *args):
        env = {"PATH": os.environ.get("PATH", "/usr/bin:/bin")}
        if command is not None:
            env["SSH_ORIGINAL_COMMAND"] = command
        return subprocess.run([sys.executable, str(HERE / "collect.py"), *args], env=env, capture_output=True, text=True,
                              timeout=60)

    def test_forced_command(self):
        with tempfile.TemporaryDirectory() as folder:
            config = fixture(folder)
            path = os.path.join(folder, "collect.json")
            with open(path, "w") as f:
                json.dump({"logs": config["logs"]}, f)
            os.chmod(path, 0o644)
            ok = self.run_script("24", "--config", path, "--now", str(NOW))
            self.assertEqual(ok.returncode, 0, ok.stderr)
            self.assertEqual(json.loads(ok.stdout)["hours"], 24)
            # The caller's words override nothing but the hours, and anything else is refused.
            for bad in ["24 --config /etc/shadow", "100", "24; id", "abc"]:
                refused = self.run_script(bad, "--config", path, "--now", str(NOW))
                self.assertEqual(refused.returncode, 2, bad)
                self.assertEqual(refused.stdout, "", bad)
            # A config file others may write is not used.
            os.chmod(path, 0o666)
            refused = self.run_script("24", "--config", path, "--now", str(NOW))
            self.assertEqual(refused.returncode, 2)
            self.assertEqual(refused.stdout, "")


if __name__ == "__main__":
    unittest.main()
