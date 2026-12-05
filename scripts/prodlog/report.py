#!/usr/bin/env python3
"""The morning check of the production homeservers' request logs: what stands out today.

For each host in .lab/prodlog/hosts.toml it runs the collector there through the restricted
key (ssh HOST HOURS, a forced command: see collect.py and docs/PRODLOG.md), keeps the
aggregates it gets under .lab/prodlog/state/NAME/DATE.json, compares them with the last
earlier day's, and prints a short plain-text digest: new 5xx, a 4xx that grew, a client over
a loop threshold, a log that was not read. Or "nothing stands out".

    report.py                   all hosts, the last 24 hours
    report.py --hours 48        a longer window (1 to 72)
    report.py --host NAME       one host
    report.py --dry-run         compare, but keep nothing
    report.py --from NAME=FILE  use a collector's output from a file instead of ssh

It prints aggregates only (what the collector gives contains no addresses, ids or tokens),
and never ssh's error output as is: host names in it are replaced by the host's label.
"""
import argparse
import datetime as dt
import json
import os
import pathlib
import re
import subprocess
import sys
import tomllib

ROOT = pathlib.Path(__file__).resolve().parents[2]
LAB = ROOT / ".lab" / "prodlog"
KEY = pathlib.Path("~/.config/smaltino-prodlog/id_ed25519").expanduser()
KEEP_DAYS = 30
# Client kinds that are, or may be, smaltino: their 4xx are compared day to day.
SMALTINO_KINDS = ("smaltino-web", "smaltino-native", "sdk", "browser-noref")
# A count of this many or more that at least doubled (or is new) stands out.
GREW_4XX = 20
GREW_5XX = 3
MAX_LINES_PER_PART = 8
# The log should reach this close to the time of collection.
STALE_SECONDS = 3 * 3600


def load_hosts(path):
    with open(path, "rb") as f:
        config = tomllib.load(f)
    hosts = config.get("host", [])
    if not isinstance(hosts, list) or not hosts:
        sys.exit(f"{path}: no [[host]] entries")
    for h in hosts:
        if not re.fullmatch(r"[a-z0-9][a-z0-9_-]{0,30}", str(h.get("name", ""))) or not h.get("ssh"):
            sys.exit(f"{path}: every [[host]] needs a short lowercase name and ssh = \"root@HOST\"")
    return config, hosts


def run_collector(host, hours, key):
    """The collector's JSON from one host, or an error message with the host's address hidden."""
    cmd = ["ssh", "-i", str(key), "-o", "BatchMode=yes", "-o", "IdentitiesOnly=yes", "-o", "IdentityAgent=none",
           "-o", "ConnectTimeout=20"]
    if host.get("port"):
        cmd += ["-p", str(int(host["port"]))]
    cmd += ["--", host["ssh"], str(hours)]
    try:
        p = subprocess.run(cmd, capture_output=True, text=True, timeout=900, errors="replace")
    except subprocess.TimeoutExpired:
        return None, "the collector took longer than 15 minutes"
    if p.returncode != 0 or not p.stdout.startswith("{"):
        return None, hide(host, (p.stderr.strip().splitlines() or [f"exit status {p.returncode}"])[-1])
    try:
        return json.loads(p.stdout), None
    except ValueError:
        return None, "the collector's output is not JSON"


def hide(host, message):
    target = host["ssh"].split("@")[-1]
    message = message.replace(host["ssh"], host["name"]).replace(target, host["name"])
    message = re.sub(r"\b\d{1,3}(?:\.\d{1,3}){3}\b|\b[0-9a-fA-F]{1,4}(?::[0-9a-fA-F]{0,4}){2,7}\b", "<address>", message)
    return message[:200]


def previous(folder, today):
    """The last kept day before today, as (date, data), or (None, None)."""
    days = sorted(p for p in folder.glob("*.json") if re.fullmatch(r"\d{4}-\d\d-\d\d\.json", p.name) and p.stem < today)
    if not days:
        return None, None
    try:
        return days[-1].stem, json.loads(days[-1].read_text())
    except ValueError:
        return None, None


def keep(folder, today, data):
    folder.mkdir(parents=True, exist_ok=True)
    tmp = folder / f".{today}.json.new"
    tmp.write_text(json.dumps(data, separators=(",", ":")) + "\n")
    os.replace(tmp, folder / f"{today}.json")
    days = sorted(p for p in folder.glob("*.json") if re.fullmatch(r"\d{4}-\d\d-\d\d\.json", p.name))
    for old in days[:-KEEP_DAYS]:
        old.unlink()


def per_day(count, data):
    """A count scaled to 24 hours, so windows of different lengths compare."""
    return count * 24 / max(1, data.get("hours", 24))


def errors_by_key(data, cls):
    return {(e["kind"], e["endpoint"], e["status"]): e for e in data.get(f"top_{cls}", [])}


def below_yesterdays_list(prev, cls, kind, count):
    """Whether the collector's per-kind list of the day before was full and its smallest count
    above `count` (TOP_ERRORS_PER_KIND in collect.py)."""
    counts = [e["count"] for e in prev.get(f"top_{cls}", []) if e["kind"] == kind]
    return len(counts) >= 15 and min(counts) > count


def grew(now, before, cur, prev, minimum):
    """Whether a count stands out against the day before: new or at least doubled, and big enough."""
    if now < minimum:
        return False
    if prev is None:
        return True
    return per_day(now, cur) >= 2 * per_day(before, prev)


def digest(cur, prev):
    """What stands out on one host, as lines (empty: nothing)."""
    lines = []
    log = cur.get("log", {})
    for e in log.get("errors", [])[:3]:
        lines.append(f"log: {e}")
    journal = log.get("source") == "asaroton-journal"
    if journal and log.get("unparsed"):
        lines.append(f"journal: {log['unparsed']} unreadable record(s)")
    if log.get("matrix_requests", 0) == 0:
        hint = "check the asaroton.service journal and request log filter" if journal else "check the configured log paths"
        lines.append(f"no Matrix requests in the window: {hint}")
    elif log.get("last") and cur["collected_at"] - log["last"] > STALE_SECONDS:
        hours = (cur["collected_at"] - log["last"]) // 3600
        lines.append(f"the log's last Matrix request is {hours} h old")

    loops = cur.get("loops", [])
    for x in loops[:MAX_LINES_PER_PART]:
        lines.append(
            f"loop: {x['kind']} {x['endpoint']}: {x['clients_over']} client(s) over {x['threshold']}/min,"
            f" highest {x['max_per_minute']}/min, {x['minutes_over']} minute(s) over"
        )
    if len(loops) > MAX_LINES_PER_PART or cur.get("loops_omitted"):
        lines.append(f"loop: and {len(loops) - MAX_LINES_PER_PART + cur.get('loops_omitted', 0)} more")

    # With Origin logged the web app has a kind of its own, and browser-noref is someone else.
    ours = [k for k in SMALTINO_KINDS if k != "browser-noref" or not log.get("fields", {}).get("origin")]
    for cls, minimum, kinds in (("5xx", GREW_5XX, None), ("4xx", GREW_4XX, ours)):
        now = errors_by_key(cur, cls)
        before = errors_by_key(prev, cls) if prev else {}
        found = []
        for (kind, endpoint, status), entry in sorted(now.items(), key=lambda kv: -kv[1]["count"]):
            n = entry["count"]
            if kinds and kind not in kinds:
                continue
            b = before.get((kind, endpoint, status), {}).get("count")
            if b is None and prev is not None and below_yesterdays_list(prev, cls, kind, n):
                # Yesterday's list for this kind was full and ended above this count: whether
                # it is new cannot be told.
                continue
            if grew(n, b or 0, cur, prev, minimum):
                was = "first run" if prev is None else "new" if b is None else f"day before {b}"
                details = sorted(entry.get("matrix_errors", {}).items(), key=lambda pair: (-pair[1], pair[0]))
                breakdown = ", ".join(f"{code} x{count}" for code, count in details[:3])
                line = f"{cls}: {kind} {endpoint} {status} x{n} ({was})"
                found.append(f"{line}, {breakdown}" if breakdown else line)
        lines.extend(found[:MAX_LINES_PER_PART])
        if len(found) > MAX_LINES_PER_PART:
            lines.append(f"{cls}: and {len(found) - MAX_LINES_PER_PART} more")

    if prev is None and not journal and not log.get("fields", {}).get("request_time"):
        lines.append("note: the log has no $request_time, so no durations (docs/PRODLOG.md)")
    if prev is None and journal:
        lines.append("note: Asaroton records no Origin or Referer, so web browsers count as browser-noref")
    elif prev is None and not log.get("fields", {}).get("origin"):
        lines.append("note: the log has no $http_origin, so smaltino web counts as browser-noref (docs/PRODLOG.md)")
    return lines


def summary(cur):
    kinds = cur.get("kinds", {})
    parts = [f"{k} {kinds[k]['requests']}" for k in SMALTINO_KINDS if kinds.get(k, {}).get("requests")]
    log = cur.get("log", {})
    if log.get("unidentified_requests"):
        parts.append(f"{log['unidentified_requests']} without client identity")
    total = log.get("matrix_requests", 0)
    return f"{total} Matrix requests" + (f" ({', '.join(parts)})" if parts else "")


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--hours", type=int, default=None)
    ap.add_argument("--host", action="append", default=[])
    ap.add_argument("--dry-run", action="store_true")
    ap.add_argument("--from", dest="sources", action="append", default=[], metavar="NAME=FILE")
    ap.add_argument("--config", default=str(LAB / "hosts.toml"))
    args = ap.parse_args()

    sources = dict(s.split("=", 1) for s in args.sources)
    if sources and not pathlib.Path(args.config).exists():
        config, hosts = {}, [{"name": n, "ssh": "-"} for n in sources]
    else:
        config, hosts = load_hosts(args.config)
    hours = args.hours or int(config.get("hours", 24))
    if not 1 <= hours <= 72:
        sys.exit("--hours: from 1 to 72")
    key = pathlib.Path(str(config.get("key", KEY))).expanduser()
    today = dt.date.today().isoformat()

    out, standing_out = [], False
    for host in hosts:
        name = host["name"]
        if args.host and name not in args.host:
            continue
        if name in sources:
            try:
                cur, err = json.loads(pathlib.Path(sources[name]).read_text()), None
            except (OSError, ValueError) as e:
                cur, err = None, f"cannot read {sources[name]}: {e}"
        else:
            cur, err = run_collector(host, hours, key)
        if cur is None:
            out.append(f"{name}: collector failed: {err}")
            standing_out = True
            continue
        folder = LAB / "state" / name
        prev_day, prev = previous(folder, today)
        compared = f"against {prev_day}" if prev_day else "first run, nothing to compare with"
        if prev and prev.get("log", {}).get("source", "nginx") != cur.get("log", {}).get("source", "nginx"):
            prev = None
            compared = "first run with this log source"
        lines = digest(cur, prev)
        if lines:
            standing_out = True
            out.append(f"{name}: {summary(cur)}, {compared}")
            out.extend(f"  - {line}" for line in lines)
        else:
            out.append(f"{name}: {summary(cur)}; nothing stands out")
        if not args.dry_run:
            keep(folder, today, cur)

    head = f"prodlog, last {hours} h"
    print(head + ("" if standing_out else ": nothing stands out"))
    print("\n".join(out))


if __name__ == "__main__":
    main()
