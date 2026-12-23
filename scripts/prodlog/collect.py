#!/usr/bin/env python3
"""Read-only collector of what smaltino's users meet on a production homeserver.

Reads a Matrix site's nginx access logs or Asaroton request journal and prints one JSON document:
requests per client kind, endpoint and status, the worst 4xx and 5xx, and how fast single
clients repeat a request (a client stuck in a loop). Nothing personal leaves the host: no
addresses, user agents, user, room or event ids, server names, tokens, query strings or raw
lines. Where the source identifies a client, only counts from a per-run salted hash leave the host.

On a host it is installed as /usr/local/sbin/smaltino-log-collect (install-collector.sh) and
is the only thing the morning check's ssh key may run (a forced command). Through
SSH_ORIGINAL_COMMAND a caller can request "journal HOURS" to require the Asaroton journal,
or just HOURS to read the configured source (1 to 72, default 24). It never writes. Python 3 standard library only (3.7 and later).

    smaltino-log-collect                    the last 24 hours (as the forced command)
    collect.py [HOURS] [--config FILE]      by hand; --now EPOCH for tests

Which logs it reads comes from /etc/smaltino-log-collect.json (owned by root, written by
install-collector.sh), or the defaults below. See docs/PRODLOG.md.
"""
import bisect
import calendar
import collections
import functools
import gzip
import hashlib
import ipaddress
import json
import os
import re
import secrets
import stat
import subprocess
import sys
import time
import zlib

CONFIG_FILE = "/etc/smaltino-log-collect.json"
JOURNALCTL = "/usr/bin/journalctl"
SUDO = "/usr/bin/sudo"
DEFAULT_OAUTH_PATH = "/_lithostroton"
DEFAULTS = {
    "source": "nginx",
    "oauth_path": DEFAULT_OAUTH_PATH,
    # The access log(s) of the Matrix site; rotated files next to them (NAME.1, NAME.2.gz,
    # NAME-20261127.gz) are read as far back as the window needs.
    "logs": ["/var/log/nginx/access.log"],
    # Only requests under these paths are counted; the rest of a shared log is a total.
    "path_prefixes": ["/_matrix/", "/_synapse/", "/_lithostroton/", "/.well-known/matrix/"],
    # The smaltino web app. Its pages send no Referer (Referrer-Policy: no-referrer), so it
    # is recognised by the Origin header, where the log has one (docs/PRODLOG.md).
    "web_origins": ["https://chat.cluephone.org"],
    # More requests than this from one client to one endpoint in one minute is a loop.
    "thresholds": {"sync": 30, "media": 300, "federation": 300, "default": 60},
}
MAX_HOURS = 72
DEFAULT_HOURS = 24
ENDPOINTS_PER_KIND = 60
TOP_ERRORS_PER_KIND = 15
TOP_LOOPS = 40
# Request durations (when the log has $request_time) are counted in these buckets, seconds.
DURATION_BUCKETS = [0.05, 0.25, 1, 5, 15, 35, 60]

KINDS = ["smaltino-web", "smaltino-native", "smaltino-desktop", "sdk", "browser-noref", "browser-other", "other", "federation"]

# nginx's "combined" format; whatever the log_format adds after it is looked at in `extras`.
LINE = re.compile(
    r'^(\S+) \S+ \S+ \[([^\]]+)\] "((?:[^"\\]|\\.)*)" (\d{3}) \S+ "((?:[^"\\]|\\.)*)" "((?:[^"\\]|\\.)*)"(.*)$'
)
EXTRA = re.compile(r'"((?:[^"\\]|\\.)*)"|(\S+)')
SECONDS = re.compile(r"^\d+\.\d+$")
ORIGIN = re.compile(r"^(?:https?://[^/\s\"]+|null)$")
METHOD = re.compile(r"^[A-Z]{1,12}$")
MONTHS = {m: i for i, m in enumerate(["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"], 1)}
TIME = re.compile(r"^(\d\d)/(\w{3})/(\d{4}):(\d\d):(\d\d):(\d\d) ([+-])(\d\d)(\d\d)$")
ROTATED = re.compile(r"^(?:\.\d{1,3}|-\d{8,10})(?:\.gz)?$")

# Path segments: what is kept as written, and what is blanked.
SIGIL = re.compile(r"^(?:[!$@#+]|%21|%24|%40|%23|%2[bB])")
WORD = re.compile(r"^[a-z_][a-z_]{0,39}$")
VERSION = re.compile(r"^[vr]\d{1,2}$")
SPEC_TYPE = re.compile(r"^m\.[a-z0-9_.]{1,60}$")
NAMESPACED = re.compile(r"^[a-z][a-z0-9_-]{0,20}(?:\.[a-z0-9_-]{1,40}){1,6}$")
HOSTLIKE = re.compile(r"^(?:\[[0-9A-Fa-f:.]+\]|[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.([A-Za-z]{2,24}))(?::\d{1,5})?$")
FILE_ENDINGS = {"js", "mjs", "css", "map", "json", "html", "txt", "png", "jpg", "jpeg", "gif", "svg", "webp", "ico", "woff", "woff2", "wasm"}
# Asaroton emits a canonical HTTP(S) origin in the request journal, never a full URL.
JOURNAL_ORIGIN = re.compile(r"https?://(?:[a-z0-9._-]+|\[[0-9a-f:.]+\])(?::([0-9]{1,5}))?")
# After these words the next segment is an event (or account data) type, and what follows is
# a transaction id or a state key: never kept.
TYPED = {"send", "state", "account_data", "sendToDevice", "receipt"}
# Spec words that are not all lowercase.
KNOWN_WORDS = {"createRoom", "publicRooms", "sendToDevice", "requestToken", "submitToken", "turnServer", "initialSync", "3pid"}
PUSHRULE_WORDS = {"global", "override", "content", "room", "sender", "underride", "enabled", "actions"}


# Public suffixes emitted by Asaroton's embedded OAuth request logger. Always report a
# known route under the standard mount; a private deployment path never leaves the host.
OAUTH_ROUTES = set("""
    / /.well-known/oauth-authorization-server /.well-known/openid-configuration /oauth2/registration
    /oauth2/token /oauth2/revoke /oauth2/device /oauth2/authorize /login /logout /register/captcha
    /recover /account/email /register /register/email /consent /link /assets/style.css /account
    /account/ /account/profile /account/identities /account/sessions /account/session /account/sign-out
    /account/password /account/deactivate /account/cross-signing /rendezvous/{id} /oidc/{provider}/start
    /oidc/{provider}/callback
""".split())

# Asaroton uses the same field for a matched template and an arbitrary unmatched request URI.
# Only these public templates (Ruma and Asaroton's own routes) may become journal labels.
# New endpoints count as {other-route} until added here. Keep this table in the standalone
# collector so upgrading it still takes only the installer and this file.
JOURNAL_ROUTES = {
    prefix + suffix
    for prefixes, suffixes in {
        "/": """
            .well-known/matrix/client .well-known/matrix/policy_server .well-known/matrix/server
            .well-known/matrix/support _matrix/client/versions _matrix/static/client/login/
            _synapse/mas/allow_cross_signing_reset _synapse/mas/delete_device _synapse/mas/delete_user
            _synapse/mas/is_localpart_available _synapse/mas/provision_user _synapse/mas/query_user
            _synapse/mas/reactivate_user _synapse/mas/set_displayname _synapse/mas/sync_devices
            _synapse/mas/unset_displayname _synapse/mas/update_device_display_name
            _synapse/mas/upsert_device
        """,
        "/_matrix/client/r0/ /_matrix/client/unstable/ /_matrix/client/v3/": """
            room_keys/keys room_keys/keys/{room_id} room_keys/keys/{room_id}/{session_id} room_keys/version
            room_keys/version/{version}
        """,
        "/_matrix/client/r0/ /_matrix/client/v3/": """
            account/3pid account/3pid/add account/3pid/bind account/3pid/delete
            account/3pid/email/requestToken account/3pid/msisdn/requestToken account/3pid/unbind
            account/deactivate account/password account/password/email/requestToken
            account/password/msisdn/requestToken account/whoami admin/whois/{user_id}
            auth/{auth_type}/fallback/web capabilities createRoom delete_devices devices devices/{device_id}
            directory/list/appservice/{network_id}/{room_id} directory/list/room/{room_id}
            directory/room/{room_alias} events join/{room_id_or_alias} joined_rooms keys/changes keys/claim
            keys/query keys/upload login login/sso/redirect logout logout/all notifications
            presence/{user_id}/status profile/{user_id} profile/{user_id}/avatar_url
            profile/{user_id}/displayname profile/{user_id}/{field} publicRooms pushers pushers/set
            pushrules/ pushrules/global/ pushrules/global/{kind}/{rule_id}
            pushrules/global/{kind}/{rule_id}/actions pushrules/global/{kind}/{rule_id}/enabled register
            register/available register/email/requestToken register/msisdn/requestToken
            rooms/{room_id}/aliases rooms/{room_id}/ban rooms/{room_id}/context/{event_id}
            rooms/{room_id}/event/{event_id} rooms/{room_id}/forget rooms/{room_id}/initialSync
            rooms/{room_id}/invite rooms/{room_id}/join rooms/{room_id}/joined_members rooms/{room_id}/kick
            rooms/{room_id}/leave rooms/{room_id}/members rooms/{room_id}/messages
            rooms/{room_id}/read_markers rooms/{room_id}/receipt/{receipt_type}/{event_id}
            rooms/{room_id}/redact/{event_id}/{txn_id} rooms/{room_id}/report/{event_id}
            rooms/{room_id}/send/{event_type}/{txn_id} rooms/{room_id}/state
            rooms/{room_id}/state/{event_type} rooms/{room_id}/state/{event_type}/
            rooms/{room_id}/state/{event_type}/{state_key} rooms/{room_id}/typing/{user_id}
            rooms/{room_id}/unban rooms/{room_id}/upgrade search sendToDevice/{event_type}/{txn_id}
            thirdparty/location thirdparty/location/{protocol} thirdparty/protocol/{protocol}
            thirdparty/protocols thirdparty/user thirdparty/user/{protocol}
            user/{user_id}/account_data/{event_type} user/{user_id}/filter user/{user_id}/filter/{filter_id}
            user/{user_id}/openid/request_token user/{user_id}/rooms/{room_id}/account_data/{event_type}
            user/{user_id}/rooms/{room_id}/tags user/{user_id}/rooms/{room_id}/tags/{tag}
            user_directory/search voip/turnServer
        """,
        "/_matrix/client/r0/ /_matrix/client/v3/ /_matrix/client/v4/": "sync",
        "/_matrix/client/unstable/": """
            fi.mau.msc2659/appservice/{appservice_id}/ping im.nheko.summary/rooms/{room_id_or_alias}/summary
            io.element.msc4195/rtc/livekit/delegate_delayed_leave io.element.msc4195/rtc/livekit/get_token
            io.element.msc4195/rtc/livekit/sfu/get io.element.msc4195/rtc/livekit/sfu_webhook
            io.element.msc4195/rtc/livekit/signal io.element.msc4195/rtc/livekit/signal/rtc
            io.element.msc4195/rtc/livekit/signal/rtc/v1
            io.element.msc4195/rtc/livekit/signal/rtc/v1/validate
            io.element.msc4195/rtc/livekit/signal/rtc/validate
            io.element.msc4306/rooms/{room_id}/thread/{thread_root}/subscription
            io.element.msc4308/thread_subscriptions io.element.msc4360/thread_updates
            io.element.msc4388/rendezvous io.element.msc4388/rendezvous/{id}
            io.element.msc4388/rendezvous/{id}/{txn_id}
            org.continuwuity.msc4560.stripped_state/{room_id_or_alias}
            org.matrix.msc1763/retention/configuration org.matrix.msc2432/rooms/{room_id}/aliases
            org.matrix.msc2858/login/sso/redirect/{idp_id} org.matrix.msc2918/refresh
            org.matrix.msc2946/rooms/{room_id}/hierarchy org.matrix.msc2965/auth_issuer
            org.matrix.msc2965/auth_metadata org.matrix.msc3030/rooms/{room_id}/timestamp_to_event
            org.matrix.msc3231/register/org.matrix.msc3231.login.registration_token/validity
            org.matrix.msc3391/user/{user_id}/account_data/{data_type}
            org.matrix.msc3391/user/{user_id}/rooms/{room_id}/account_data/{data_type}
            org.matrix.msc3814.v1/dehydrated_device
            org.matrix.msc3814.v1/dehydrated_device/{device_id}/events
            org.matrix.msc3856/rooms/{room_id}/threads org.matrix.msc3882/login/get_token
            org.matrix.msc3916/media/config org.matrix.msc3916/media/download/{server_name}/{media_id}
            org.matrix.msc3916/media/download/{server_name}/{media_id}/{filename}
            org.matrix.msc3916/media/preview_url org.matrix.msc3916/media/thumbnail/{server_name}/{media_id}
            org.matrix.msc3983/keys/claim org.matrix.msc4108/rendezvous org.matrix.msc4140/delayed_events
            org.matrix.msc4140/delayed_events/{delay_id}
            org.matrix.msc4140/delayed_events/{delay_id}/{action}
            org.matrix.msc4140/rooms/{room_id}/delayed_event/{event_type}/{txn_id}
            org.matrix.msc4143/rtc/transports org.matrix.msc4151/rooms/{room_id}/report
            org.matrix.msc4260/users/{user_id}/report org.matrix.msc4536/profile/query
            org.matrix.simplified_msc3575/sync uk.half-shot.msc2666/user/mutual_rooms
            uk.tcpip.msc4133/profile/{user_id}/{field} uk.tcpip.msc4133/profile/{user_id}/{key}
            uk.timedout.msc4323/admin/lock/{user_id} uk.timedout.msc4323/admin/suspend/{user_id}
            xyz.amorgan.knock/knock/{room_id_or_alias}
        """,
        "/_matrix/client/unstable/ /_matrix/client/v1/": """
            rooms/{room_id}/relations/{event_id} rooms/{room_id}/relations/{event_id}/{rel_type}
            rooms/{room_id}/relations/{event_id}/{rel_type}/{event_type}
        """,
        "/_matrix/client/unstable/ /_matrix/client/v3/": """
            keys/device_signing/upload keys/signatures/upload
        """,
        "/_matrix/client/v1/": """
            admin/lock/{user_id} admin/suspend/{user_id} appservice/{appservice_id}/ping auth_metadata
            delayed_events/{delay_id} delayed_events/{delay_id}/{action} login/get_token media/config
            media/download/{server_name}/{media_id} media/download/{server_name}/{media_id}/{filename}
            media/preview_url media/thumbnail/{server_name}/{media_id} mutual_rooms
            register/m.login.registration_token/validity room_summary/{room_id_or_alias}
            rooms/{room_id}/hierarchy rooms/{room_id}/threads rooms/{room_id}/timestamp_to_event
            rtc/livekit/delegate_delayed_leave rtc/livekit/get_token rtc/transports
        """,
        "/_matrix/client/v3/": """
            knock/{room_id_or_alias} login/sso/redirect/{idp_id} profile/{user_id}/{key} refresh
            rooms/{room_id}/delayed_event/{event_type}/{txn_id} rooms/{room_id}/report
            users/{user_id}/report
        """,
        "/_matrix/federation/unstable/": """
            io.element.msc4195/rtc/livekit/get_token org.continuwuity.msc4560.stripped_state/{room_id}
            org.continuwuity.presence_v2.msc4495/query/presence_recipients org.matrix.msc3723/versions
            org.matrix.msc3843/rooms/{room_id}/report/{event_id}
        """,
        "/_matrix/federation/v1/": """
            3pid/onbind backfill/{room_id} event/{event_id} event_auth/{room_id}/{event_id}
            exchange_third_party_invite/{room_id} get_missing_events/{room_id} hierarchy/{room_id}
            make_join/{room_id}/{user_id} make_knock/{room_id}/{user_id} make_leave/{room_id}/{user_id}
            media/download/{media_id} media/thumbnail/{media_id} openid/userinfo publicRooms query/directory
            query/profile query/{query_type} rtc/livekit/get_token send/{transaction_id}
            send_knock/{room_id}/{event_id} state/{room_id} state_ids/{room_id} timestamp_to_event/{room_id}
            user/devices/{user_id} user/keys/claim user/keys/query version
        """,
        "/_matrix/federation/v1/ /_matrix/federation/v2/": """
            invite/{room_id}/{event_id} send_join/{room_id}/{event_id} send_leave/{room_id}/{event_id}
        """,
        "/_matrix/key/v2/": "query query/{server_name} server server/ server/{key_id}",
        "/_matrix/media/r0/ /_matrix/media/v3/": """
            config download/{server_name}/{media_id} download/{server_name}/{media_id}/{filename}
            preview_url thumbnail/{server_name}/{media_id} upload
        """,
        "/_matrix/media/unstable/": "fi.mau.msc2246/create fi.mau.msc2246/upload/{server_name}/{media_id}",
        "/_matrix/media/v1/": "create",
        "/_matrix/media/v3/": "upload/{server_name}/{media_id}",
        "/_matrix/policy/v1/": "sign",
        "/_synapse/admin/v1/": """
            deactivate/{user_id} join/{room} purge_history/{room_id} purge_history/{room_id}/{event_id}
            purge_history_status/{purge_id} register reset_password/{user_id} rooms rooms/{room_id}
            rooms/{room_id}/members rooms/{room_id}/state send_server_notice send_server_notice/{txn_id}
            server_version users/{user_id}/admin users/{user_id}/joined_rooms
        """,
        "/_synapse/admin/v2/": "users users/{user_id} users/{user_id}/devices",
    }.items()
    for prefix in prefixes.split()
    for suffix in suffixes.split()
}

# Error strings can come from an upstream response. Never emit an arbitrary string even if
# it starts with M_. Keep an aggregate for codes outside this public Matrix vocabulary.
MATRIX_ERRORS = set("""
    M_APPSERVICE_LOGIN_UNSUPPORTED M_BAD_ALIAS M_BAD_JSON M_BAD_STATE M_BAD_STATUS
    M_CANNOT_LEAVE_SERVER_NOTICE_ROOM M_CANNOT_OVERWRITE_MEDIA M_CAPTCHA_INVALID M_CAPTCHA_NEEDED
    M_CONCURRENT_WRITE M_CONFLICTING_UNSUBSCRIPTION M_CONNECTION_FAILED M_CONNECTION_TIMEOUT
    M_DELAY_TOO_LARGE M_DUPLICATE_ANNOTATION M_EXCLUSIVE M_FORBIDDEN M_GUEST_ACCESS_FORBIDDEN
    M_INCOMPATIBLE_ROOM_VERSION M_INSUFFICIENT_USER_AUTHENTICATION M_INVALID_PARAM M_INVALID_ROOM_STATE
    M_INVALID_SIGNATURE M_INVALID_USERNAME M_INVITE_BLOCKED M_KEY_TOO_LARGE M_LIMIT_EXCEEDED M_MISSING_PARAM
    M_MISSING_TOKEN M_NOT_FOUND M_NOT_IN_THREAD M_NOT_JSON M_NOT_YET_UPLOADED M_PROFILE_TOO_LARGE
    M_RESOURCE_LIMIT_EXCEEDED M_ROOM_IN_USE M_SENDER_IGNORED M_SERVER_NOT_TRUSTED M_THREEPID_AUTH_FAILED
    M_THREEPID_DENIED M_THREEPID_IN_USE M_THREEPID_MEDIUM_NOT_SUPPORTED M_THREEPID_NOT_FOUND
    M_TOKEN_INCORRECT M_TOO_LARGE M_UNABLE_TO_AUTHORISE_JOIN M_UNABLE_TO_GRANT_JOIN M_UNACTIONABLE
    M_UNAUTHORIZED M_UNKNOWN M_UNKNOWN_DEVICE M_UNKNOWN_POS M_UNKNOWN_TOKEN M_UNRECOGNIZED
    M_UNSUPPORTED_ROOM_VERSION M_URL_NOT_SET M_USER_DEACTIVATED M_USER_IN_USE M_USER_LIMIT_EXCEEDED
    M_USER_LOCKED M_USER_SUSPENDED M_WEAK_PASSWORD M_WRONG_ROOM_KEYS_VERSION
""".split())


class Refused(Exception):
    pass


def parse_hours(value):
    """The caller's one argument. None or blank: the default. Else 1 to 72, digits only."""
    if value is None:
        return DEFAULT_HOURS
    value = value.strip(" \t\r\n")
    if value == "":
        return DEFAULT_HOURS
    if not re.fullmatch(r"[1-9][0-9]?", value):
        raise Refused("usage: smaltino-log-collect [HOURS], HOURS from 1 to %d" % MAX_HOURS)
    hours = int(value)
    if hours > MAX_HOURS:
        raise Refused("usage: smaltino-log-collect [HOURS], HOURS from 1 to %d" % MAX_HOURS)
    return hours


def load_config(path, required=False):
    """The defaults, with what the host's config file says over them. The file must belong to
    root (or to whoever runs this) and be writable by nobody else: as root this reads files."""
    config = json.loads(json.dumps(DEFAULTS))
    try:
        st = os.stat(path)
    except FileNotFoundError:
        if required:
            raise Refused("no config file %s" % path)
        return config
    if not stat.S_ISREG(st.st_mode) or st.st_uid not in (0, os.geteuid()) or st.st_mode & 0o022:
        raise Refused("config file %s must be a file owned by root and writable only by it" % path)
    with open(path, encoding="utf-8") as f:
        given = json.load(f)
    if not isinstance(given, dict):
        raise Refused("config file %s: not a JSON object" % path)
    if "source" in given:
        if given["source"] not in ("nginx", "asaroton-journal"):
            raise Refused("config source must be nginx or asaroton-journal")
        config["source"] = given["source"]
    for key in ("logs", "path_prefixes", "web_origins"):
        if key in given:
            value = given[key]
            if not isinstance(value, list) or not all(isinstance(v, str) and v for v in value):
                raise Refused("config file %s: %s must be a list of strings" % (path, key))
            config[key] = value
    if "oauth_path" in given:
        value = given["oauth_path"]
        if not isinstance(value, str) or not re.fullmatch(r"/(?:[^/\s?#]+/)*[^/\s?#]+/?", value) or value.startswith("/_matrix"):
            raise Refused("oauth_path must be an absolute mount path outside /_matrix")
        config["oauth_path"] = value.rstrip("/")
        # An explicit mount also enables its endpoints when using the journal source.
        if config["source"] == "asaroton-journal":
            config["path_prefixes"].append(config["oauth_path"] + "/")
    if "thresholds" in given:
        if not isinstance(given["thresholds"], dict):
            raise Refused("config file %s: thresholds must be an object" % path)
        for key, value in given["thresholds"].items():
            if key not in DEFAULTS["thresholds"] or not isinstance(value, int) or value < 1:
                raise Refused("config file %s: thresholds.%s must be a positive integer" % (path, key))
            config["thresholds"][key] = value
    for log in config["logs"]:
        if not os.path.isabs(log):
            raise Refused("config file %s: log paths must be absolute" % path)
    return config


@functools.lru_cache(maxsize=65536)
def normalise_path(path):
    """A request path with every identifier blanked, so that requests to one endpoint group.

    Kept as written: lowercase words (`rooms`, `sync`, `account_data`), versions (`v3`, `r0`),
    spec types (`m.room.message`) and, after `unstable/` or where a type goes, namespaced
    names (`org.matrix.simplified_msc3575`). Everything else becomes {id}, {n}, {server},
    {type}, {rule}, {tag}, {media} or {file}.
    """
    segments = path.split("/")[:16]
    out = []
    after = None  # what the previous segments make the next one
    for seg in segments:
        if seg == "":
            out.append("")
            continue
        if after == "type":
            out.append(seg if SPEC_TYPE.match(seg) or NAMESPACED.match(seg) else "{type}")
            after = "blank"
            continue
        if after == "blank":
            out.append("{id}")
            after = None
            continue
        if after == "media-server":
            out.append("{server}")
            after = "media-id"
            continue
        if after == "media-id":
            out.append("{media}")
            after = "media-file"
            continue
        if after == "media-file":
            out.append("{file}")
            continue
        if after == "pushrule":
            out.append(seg if seg in PUSHRULE_WORDS else "{rule}")
            continue
        if after == "tag":
            out.append("{tag}")
            after = None
            continue
        if after == "unstable":
            after = None
            if NAMESPACED.match(seg) or WORD.match(seg):
                out.append(seg)
                continue
        if SIGIL.match(seg):
            out.append("{id}")
        elif seg.isdigit() and seg.isascii():
            out.append("{n}")
        elif WORD.match(seg) or VERSION.match(seg) or SPEC_TYPE.match(seg) or seg in KNOWN_WORDS or seg == ".well-known":
            out.append(seg)
            if seg == "send" and "federation" in out:
                after = "blank"
            elif seg in TYPED:
                after = "type"
            elif seg in ("download", "thumbnail"):
                after = "media-id" if "federation" in out else "media-server"
            elif seg == "pushrules":
                after = "pushrule"
            elif seg == "tags":
                after = "tag"
            elif seg == "unstable":
                after = "unstable"
        elif HOSTLIKE.match(seg) and (HOSTLIKE.match(seg).group(1) or "").lower() not in FILE_ENDINGS:
            out.append("{server}")
        else:
            out.append("{id}")
    return "/".join(out)


def split_extras(rest):
    """The fields a log_format adds after combined: the first bare decimal is taken as
    $request_time, the first quoted URL origin (or "null") as $http_origin."""
    seconds, origin = None, None
    for quoted, bare in EXTRA.findall(rest):
        if bare and seconds is None and SECONDS.match(bare):
            seconds = float(bare)
        elif quoted and origin is None and ORIGIN.match(quoted):
            origin = quoted
    return seconds, origin


class Clock:
    """$time_local to seconds since the epoch, with the conversion of each minute cached."""

    def __init__(self):
        self.minutes = {}

    def __call__(self, text):
        key = text[:17] + text[20:]
        base = self.minutes.get(key)
        if base is None:
            m = TIME.match(text)
            if not m or m.group(2) not in MONTHS:
                return None
            day, mon, year, hour, minute, _, sign, oh, om = m.groups()
            local = calendar.timegm((int(year), MONTHS[mon], int(day), int(hour), int(minute), 0))
            offset = (int(oh) * 60 + int(om)) * 60
            base = local - offset if sign == "+" else local + offset
            if len(self.minutes) > 200000:
                self.minutes.clear()
            self.minutes[key] = base
        try:
            return base + int(text[18:20])
        except ValueError:
            return None


def log_files(path, since):
    """The log and its rotated copies that may hold lines from `since` on, oldest first."""
    folder, base = os.path.split(path)
    try:
        names = os.listdir(folder)
    except OSError as e:
        return [], ["cannot list the folder of %s: %s" % (base, e.strerror)]
    found = []
    for name in names:
        if name != base and not (name.startswith(base) and ROTATED.match(name[len(base):])):
            continue
        full = os.path.join(folder, name)
        try:
            st = os.stat(full)
        except OSError:
            continue
        # A file last written before the window began has nothing in it.
        if stat.S_ISREG(st.st_mode) and st.st_mtime >= since:
            found.append((st.st_mtime, full))
    errors = [] if any(f == path for _, f in found) or os.path.exists(path) else ["%s: no such file" % base]
    return [f for _, f in sorted(found)], errors


def open_log(path):
    if path.endswith(".gz"):
        return gzip.open(path, "rt", encoding="utf-8", errors="replace")
    return open(path, encoding="utf-8", errors="replace")


def unescape(field):
    return field.replace('\\"', '"').replace("\\\\", "\\")


def kind_of(path, referer, agent, origin, web_origins):
    if origin is not None and origin.lower() in web_origins:
        return "smaltino-web"
    lowered_referer = referer.lower()
    if any(lowered_referer == o or lowered_referer.startswith(o + "/") for o in web_origins):
        return "smaltino-web"
    lowered_agent = agent.lower()
    if "smaltino" in lowered_agent:
        # The core on a computer: the agents' Matrix bridges (`; bridge)`), the core's tests
        # and tools. None of the apps says `desktop`.
        if "(desktop" in lowered_agent or "; bridge)" in lowered_agent:
            return "smaltino-desktop"
        return "smaltino-native"
    if path.startswith(("/_matrix/federation/", "/_matrix/key/")):
        return "federation"
    if agent.startswith("matrix-rust-sdk"):
        return "sdk"
    if agent.startswith("Mozilla/"):
        if referer in ("-", "") and origin in (None, "-", "", "null"):
            return "browser-noref"
        return "browser-other"
    return "other"


def threshold_for(kind, endpoint, thresholds):
    if kind == "federation":
        return thresholds["federation"]
    path = endpoint.split(" ", 1)[-1]
    if path.endswith("/sync"):
        return thresholds["sync"]
    if "/media/" in path:
        return thresholds["media"]
    return thresholds["default"]


class Endpoint:
    __slots__ = ("requests", "codes", "clients", "durations", "slowest", "threshold", "matrix_errors")

    def __init__(self, threshold):
        self.requests = 0
        self.codes = collections.Counter()
        self.matrix_errors = collections.defaultdict(collections.Counter)
        # client -> [minute, count in that minute, highest count, minutes over the threshold]
        self.clients = {}
        self.durations = None
        self.slowest = 0.0
        self.threshold = threshold

    def close_minute(self, c):
        if c[1] > c[2]:
            c[2] = c[1]
        if self.threshold is not None and c[1] > self.threshold:
            c[3] += 1


def status_class(code):
    return "%sxx" % str(code)[0]


Request = collections.namedtuple("Request", "time identity method route status kind seconds origin errcode")
JOURNAL_METHODS = {"GET", "POST", "PUT", "DELETE", "HEAD", "OPTIONS", "PATCH", "CONNECT", "TRACE"}
SGR = re.compile(r"\x1b\[[0-9;]*m")
TEXT_HEADER = re.compile(r"^\s*(?:[0-9T:.+Z-]+\s+)?INFO\s+asaroton::request: request(?: |$)")
TEXT_CORE = re.compile(r"method=(?P<method>\S+) +route=(?P<route>\S+) +"
                       r"status=(?P<status>[0-9]+) +ms=(?P<ms>[0-9]+)(?: +|$)")
DUPLICATE_CORE = re.compile(r"(?:^|\s)(?:method|route|status|ms)=")
OPTIONAL_FIELDS = ["bytes", "user", "device", "server", "errcode", "agent", "client", "origin"]
TEXT_FIELD = re.compile(r'([a-z]+)=("(?:[^"\\]|\\.)*"|[^\s"]+)(?: +|$)')


def unique_fields(pairs):
    fields = dict(pairs)
    if len(fields) != len(pairs):
        raise ValueError
    return fields


def journal_fields(message):
    """Extract the request event from either of tracing-subscriber's log formats."""
    if message.startswith("{"):
        event = json.loads(message, object_pairs_hook=unique_fields)
        if not isinstance(event, dict) or event.get("target") != "asaroton::request" or event.get("level") != "INFO":
            return None
        fields = event.get("fields")
        if not isinstance(fields, dict):
            raise ValueError
        return fields if fields.get("message") == "request" else None
    message = SGR.sub("", message)
    header = TEXT_HEADER.match(message)
    if not header:
        return None
    core = TEXT_CORE.match(message, header.end())
    if not core:
        raise ValueError
    fields = core.groupdict()
    pos = core.end()
    previous = -1
    trusted = True
    while pos < len(message):
        item = TEXT_FIELD.match(message, pos)
        if not item:
            # Device IDs and some other optional fields are displayed without quoting.
            # An opaque value containing a space can end up looking like multiple fields.
            if DUPLICATE_CORE.search(message[pos:]):
                raise ValueError
            return core.groupdict()
        name, value = item.groups()
        if name in core.re.groupindex:
            raise ValueError
        if name in OPTIONAL_FIELDS:
            index = OPTIONAL_FIELDS.index(name)
            if index <= previous or (name == "server" and "user" in fields):
                trusted = False
            previous = index
            # Only agent and origin are emitted as quoted Rust strings. Quotes
            # around a device ID, for instance, are part of its opaque Display value.
            if name in ("agent", "origin") and value.startswith('"'):
                fields[name] = unescape(value[1:-1])
            elif name in ("agent", "origin") or value.startswith('"'):
                trusted = False
            else:
                fields[name] = value
        else:
            trusted = False
        pos = item.end()
    return fields if trusted else core.groupdict()


def journal_request(fields, t, prefixes, web_origins, oauth_path):
    method, route = fields["method"], fields["route"]
    if not isinstance(fields["status"], (int, str)) or not isinstance(fields["ms"], (int, str)):
        raise ValueError
    code, ms = str(fields["status"]), str(fields["ms"])
    if (not isinstance(method, str) or not isinstance(route, str) or not route.startswith("/")
            or not re.fullmatch(r"[1-5][0-9]{2}", code) or not re.fullmatch(r"[0-9]{1,20}", ms)):
        raise ValueError
    if not route.startswith(prefixes) and route + "/" not in prefixes:
        return None
    for name in ("agent", "user", "device", "server", "client", "errcode", "origin"):
        if fields.get(name) is not None and not isinstance(fields[name], str):
            raise ValueError
    agent = fields.get("agent") or ""
    origin = fields.get("origin")
    if origin is not None:
        match = JOURNAL_ORIGIN.fullmatch(origin) if len(origin) <= 268 else None
        if not match or (match[1] and int(match[1]) > 65535):
            origin = None
    kind = kind_of(route, "", agent, origin, web_origins)
    identity = None
    if (fields.get("user") or "").startswith("@") and ":" in fields["user"]:
        identity = ("user", fields["user"], fields.get("device") or "")
    elif fields.get("server") and fields["server"] != "-":
        identity = ("server", fields["server"])
        kind = "federation"
    elif fields.get("client"):
        try:
            address = str(ipaddress.ip_address(fields["client"]))
            identity = ("address", address, agent)
        except ValueError:
            pass  # Includes the server's '-' when it could not determine the peer.
    errcode = fields.get("errcode")
    if errcode and errcode not in MATRIX_ERRORS:
        errcode = "{other}"
    if route == oauth_path or route.startswith(oauth_path + "/"):
        suffix = route[len(oauth_path):] or "/"
        label = DEFAULT_OAUTH_PATH + suffix if suffix in OAUTH_ROUTES else "{other-route}"
    else:
        label = route if route in JOURNAL_ROUTES else "{other-route}"
    return Request(t, identity, method if method in JOURNAL_METHODS else "OTHER",
                   label, int(code), kind, int(ms) / 1000, origin, errcode)


def journal_requests(config, since, now, log, web_origins, scoped_journal):
    """Stream journalctl's JSON envelopes. Its timestamps are microseconds since the epoch."""
    prefixes = tuple(config["path_prefixes"])
    if scoped_journal:
        args = [SUDO, "-n", "/usr/local/sbin/agents-journal", "asaroton",
                "--since", "@%d" % since, "--until", "@%d" % now, "-o", "json"]
    else:
        args = [JOURNALCTL, "--no-pager", "--output=json", "--output-fields=MESSAGE",
                "--since=@%d" % since, "--until=@%d" % now, "_SYSTEMD_UNIT=asaroton.service"]
    try:
        # Diagnostics from the journal may identify the host. Only the exit code leaves it.
        with subprocess.Popen(args, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL) as reader:
            for line in reader.stdout:
                log["lines"] += 1
                try:
                    record = json.loads(line)
                    stamp = record["__REALTIME_TIMESTAMP"]
                    if not isinstance(stamp, str) or not re.fullmatch(r"[0-9]{1,20}", stamp):
                        raise ValueError
                    t = int(stamp) // 1_000_000
                    if not since <= t <= now:
                        continue
                    message = record["MESSAGE"]
                    # journalctl represents messages with non-printable bytes (e.g. ANSI)
                    # as byte arrays. A null MESSAGE is an oversized or missing field.
                    if isinstance(message, list):
                        message = bytes(message).decode("utf-8")
                    if not isinstance(message, str):
                        raise ValueError
                    fields = journal_fields(message)
                    if fields is None:
                        continue
                    log["in_window"] += 1
                    request = journal_request(fields, t, prefixes, web_origins, config["oauth_path"])
                except (KeyError, TypeError, ValueError, RecursionError, OverflowError):
                    log["unparsed"] += 1
                    continue
                if request is None:
                    log["other_paths"] += 1
                else:
                    yield request
            if reader.wait() != 0:
                raise Refused("journalctl failed reading the Asaroton request journal (exit %d)" % reader.returncode)
    except OSError:
        raise Refused("cannot read the Asaroton request journal with journalctl")


def nginx_requests(config, since, log, web_origins):
    """The Matrix requests from the configured access logs and their rotated copies."""
    prefixes = tuple(config["path_prefixes"])
    clock = Clock()
    for configured in config["logs"]:
        files, errors = log_files(configured, since)
        log["errors"].extend(errors)
        for filename in files:
            try:
                handle = open_log(filename)
            except OSError as e:
                log["errors"].append("cannot read %s: %s" % (os.path.basename(filename), e.strerror))
                continue
            log["files"] += 1
            try:
                with handle:
                    for line in handle:
                        log["lines"] += 1
                        m = LINE.match(line.rstrip("\n"))
                        t = clock(m.group(2)) if m else None
                        if t is None:
                            log["unparsed"] += 1
                            continue
                        if t < since:
                            continue
                        log["in_window"] += 1
                        address, _, request, code, referer, agent, rest = m.groups()
                        parts = request.split(" ")
                        if len(parts) < 2 or not METHOD.match(parts[0]):
                            log["other_paths"] += 1
                            continue
                        target = parts[1]
                        if target.startswith(("http://", "https://")):
                            target = "/" + target.split("/", 3)[3] if target.count("/") >= 3 else "/"
                        path = target.split("?", 1)[0].split("#", 1)[0]
                        if not path.startswith(prefixes) and path + "/" not in prefixes:
                            log["other_paths"] += 1
                            continue
                        seconds, origin = split_extras(rest)
                        agent = unescape(agent)
                        kind = kind_of(path, unescape(referer), agent, origin, web_origins)
                        yield Request(t, (address, agent), parts[0], normalise_path(path),
                                      int(code), kind, seconds, origin, None)
            except (OSError, EOFError, zlib.error) as e:
                log["errors"].append("reading %s stopped: %s" % (os.path.basename(filename), type(e).__name__))


def collect(config, hours, now=None, *, scoped_journal=False):
    """Aggregate on this host. The unprivileged desktop uses a unit-restricted reader."""
    if scoped_journal and config["source"] != "asaroton-journal":
        raise Refused("asaroton-journal source required")
    now = int(time.time()) if now is None else int(now)
    since = now - hours * 3600
    salt = secrets.token_bytes(16)
    stats = {}
    kinds = {k: {"requests": 0, "status": collections.Counter(), "clients": set()} for k in KINDS}
    log = {"files": 0, "lines": 0, "in_window": 0, "matrix_requests": 0, "other_paths": 0, "unparsed": 0,
           "first": None, "last": None, "fields": {"request_time": False, "origin": False}, "errors": []}

    log["source"] = config.get("source", "nginx")
    web_origins = {origin.rstrip("/").lower() for origin in config["web_origins"]}
    if log["source"] == "asaroton-journal":
        log["unidentified_requests"] = 0
        requests = journal_requests(config, since, now, log, web_origins, scoped_journal)
    else:
        requests = nginx_requests(config, since, log, web_origins)

    for t, identity, method, route, code, kind, seconds, origin, errcode in requests:
        log["matrix_requests"] += 1
        log["first"] = t if log["first"] is None else min(log["first"], t)
        log["last"] = t if log["last"] is None else max(log["last"], t)
        log["fields"]["request_time"] |= seconds is not None
        log["fields"]["origin"] |= origin is not None
        endpoint = method + " " + route
        e = stats.get((kind, endpoint))
        if e is None:
            # Distinct unlabelled routes sharing one bucket cannot establish an endpoint loop.
            threshold = None if route == "{other-route}" else threshold_for(kind, endpoint, config["thresholds"])
            e = stats[(kind, endpoint)] = Endpoint(threshold)
        e.requests += 1
        e.codes[code] += 1
        if errcode and code >= 400:
            e.matrix_errors[code][errcode] += 1
        if seconds is not None:
            if e.durations is None:
                e.durations = [0] * (len(DURATION_BUCKETS) + 1)
            e.durations[bisect.bisect_left(DURATION_BUCKETS, seconds)] += 1
            e.slowest = max(e.slowest, seconds)
        k = kinds[kind]
        k["requests"] += 1
        k["status"][status_class(code)] += 1
        if identity is None:
            log["unidentified_requests"] += 1
            continue
        client = hashlib.blake2b(json.dumps(identity).encode("ascii"), digest_size=8, key=salt).digest()
        k["clients"].add(client)
        minute = t // 60
        c = e.clients.get(client)
        if c is None:
            e.clients[client] = [minute, 1, 0, 0]
        elif c[0] == minute:
            c[1] += 1
        else:
            e.close_minute(c)
            c[0], c[1] = minute, 1
    log["errors"] = log["errors"][:20]

    endpoints = []
    for (kind, endpoint), e in stats.items():
        for c in e.clients.values():
            e.close_minute(c)
        status = collections.Counter()
        for code, n in e.codes.items():
            status[status_class(code)] += n
        entry = {
            "kind": kind,
            "endpoint": endpoint,
            "requests": e.requests,
            "status": dict(sorted(status.items())),
            "clients": len(e.clients),
            "max_per_minute": max((c[2] for c in e.clients.values()), default=0),
            "threshold": e.threshold,
            "clients_over": sum(1 for c in e.clients.values() if c[3]),
            "minutes_over": sum(c[3] for c in e.clients.values()),
            "codes": {str(code): n for code, n in sorted(e.codes.items())},
        }
        if e.matrix_errors:
            entry["matrix_errors"] = {str(code): dict(sorted(counts.items())) for code, counts in e.matrix_errors.items()}
        if e.durations is not None:
            entry["duration_counts"] = e.durations
            entry["duration_max"] = round(e.slowest, 3)
        endpoints.append(entry)

    # The most frequent 4xx and 5xx of each kind, so that federation's do not crowd out the rest.
    errors = {"4xx": [], "5xx": []}
    for cls in errors:
        found = collections.defaultdict(list)
        for entry in endpoints:
            for code, n in entry["codes"].items():
                if code[0] == cls[0]:
                    error = {"kind": entry["kind"], "endpoint": entry["endpoint"], "status": int(code), "count": n}
                    if code in entry.get("matrix_errors", {}):
                        error["matrix_errors"] = entry["matrix_errors"][code]
                    found[entry["kind"]].append(error)
        for kind in KINDS:
            ranked = sorted(found[kind], key=lambda x: (-x["count"], x["endpoint"], x["status"]))
            errors[cls].extend(ranked[:TOP_ERRORS_PER_KIND])

    loops = [
        {k: entry[k] for k in ("kind", "endpoint", "clients_over", "max_per_minute", "minutes_over", "threshold", "clients")}
        for entry in endpoints
        if entry["clients_over"]
    ]
    loops.sort(key=lambda x: (-x["max_per_minute"], x["kind"], x["endpoint"]))

    order = {k: i for i, k in enumerate(KINDS)}
    endpoints.sort(key=lambda x: (order[x["kind"]], -x["requests"], x["endpoint"]))
    listed, omitted, per_kind = [], 0, collections.Counter()
    for entry in endpoints:
        per_kind[entry["kind"]] += 1
        if per_kind[entry["kind"]] <= ENDPOINTS_PER_KIND:
            listed.append(entry)
        else:
            omitted += 1

    return {
        "version": 1,
        "collected_at": now,
        "hours": hours,
        "since": since,
        "log": log,
        "thresholds": config["thresholds"],
        "duration_buckets": DURATION_BUCKETS,
        "kinds": {
            k: {"requests": v["requests"], "status": dict(sorted(v["status"].items())), "clients": len(v["clients"])}
            for k, v in kinds.items()
        },
        "endpoints": listed,
        "endpoints_omitted": omitted,
        "top_4xx": errors["4xx"],
        "top_5xx": errors["5xx"],
        "loops": loops[:TOP_LOOPS],
        "loops_omitted": max(0, len(loops) - TOP_LOOPS),
    }


def main(argv, environ):
    config_path, now, hours_arg = CONFIG_FILE, None, None
    explicit_config = False
    args = list(argv[1:])
    while args:
        a = args.pop(0)
        if a == "--config" and args:
            config_path, explicit_config = args.pop(0), True
        elif a == "--now" and args and args[0].isdigit():
            now = int(args.pop(0))
        elif hours_arg is None and not a.startswith("-"):
            hours_arg = a
        else:
            raise Refused("usage: collect.py [HOURS] [--config FILE] [--now EPOCH]")
    # Over ssh the forced command fixes argv; no part of the caller's words is executed.
    require_journal = False
    if "SSH_ORIGINAL_COMMAND" in environ:
        hours_arg = environ["SSH_ORIGINAL_COMMAND"]
        request = re.fullmatch(r"journal ([1-9][0-9]?)", hours_arg)
        if request:
            require_journal = True
            hours_arg = request[1]
    hours = parse_hours(hours_arg)
    config = load_config(config_path, required=explicit_config)
    if require_journal and config["source"] != "asaroton-journal":
        raise Refused("asaroton-journal source required")
    result = collect(config, hours, now)
    json.dump(result, sys.stdout, ensure_ascii=True, separators=(",", ":"))
    sys.stdout.write("\n")


if __name__ == "__main__":
    try:
        main(sys.argv, os.environ)
    except Refused as e:
        sys.stderr.write("%s\n" % e)
        sys.exit(2)
