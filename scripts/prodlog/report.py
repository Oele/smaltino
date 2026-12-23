#!/usr/bin/env python3
"""The morning check of the production homeservers' request logs: what stands out today.

For each host in .lab/prodlog/hosts.toml it runs the collector through the restricted key
(ssh HOST journal HOURS, a forced command) or the configured local command with HOURS, keeps the
Asaroton journal aggregates under .lab/prodlog/state/NAME/DATE.json, compares them with the last
earlier day's, and prints a short plain-text digest: new 5xx, a 4xx that grew, a client over
a loop threshold, a log that was not read. Or "nothing stands out".

    report.py                   all hosts, the last 24 hours
    report.py --hours 48        a longer window (1 to 72)
    report.py --host NAME       one host
    report.py --dry-run         compare, but keep nothing
    report.py --from NAME=FILE  use a collector's output from a file instead of ssh
    report.py --state-dir PATH  read and keep daily aggregates in PATH

It prints aggregates only. Collector errors identify the host by its local label.
"""
import argparse
import datetime as dt
import json
import os
import pathlib
import re
import subprocess
import sys
import tempfile
import tomllib

ROOT = pathlib.Path(__file__).resolve().parents[2]
LAB = ROOT / ".lab" / "prodlog"
KEY = pathlib.Path("~/.config/smaltino-prodlog/id_ed25519").expanduser()
KEEP_DAYS = 30
# Client kinds that are, or may be, smaltino: their 4xx are compared day to day.
SMALTINO_KINDS = ("smaltino-web", "smaltino-native", "smaltino-desktop", "sdk", "browser-noref")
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
        if not isinstance(h, dict) or not re.fullmatch(r"[a-z0-9][a-z0-9_-]{0,30}", str(h.get("name", ""))):
            sys.exit(f"{path}: every [[host]] needs a short lowercase name")
        if ("ssh" in h) == ("command" in h):
            sys.exit(f"{path}: {h['name']} needs exactly one of ssh or command")
        if "command" in h:
            cmd = h["command"]
            if not (isinstance(cmd, list) and len(cmd) == 1 and isinstance(cmd[0], str)
                    and pathlib.Path(cmd[0]).is_absolute()):
                sys.exit(f'{path}: {h["name"]} needs command = ["/absolute/path/to/collector"]')
        elif not isinstance(h["ssh"], str) or not h["ssh"]:
            sys.exit(f'{path}: {h["name"]} needs ssh = "root@HOST"')
    return config, hosts


def run_collector(host, hours, key):
    """The collector's JSON from one host, or an error message with the host's address hidden."""
    local = "command" in host
    if local:
        cmd = [*host["command"], str(hours)]
    else:
        cmd = ["ssh", "-i", str(key), "-o", "BatchMode=yes", "-o", "IdentitiesOnly=yes", "-o", "IdentityAgent=none",
               "-o", "ConnectTimeout=20"]
        if host.get("port"):
            cmd += ["-p", str(int(host["port"]))]
        cmd += ["--", host["ssh"], "journal", str(hours)]
    try:
        p = subprocess.run(cmd, stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=900, errors="replace")
    except subprocess.TimeoutExpired:
        return None, "the collector took longer than 15 minutes"
    except OSError:
        return None, "could not start the collector"
    if p.returncode != 0:
        return None, (f"Asaroton journal unavailable (collector exit {p.returncode}); "
                      "check the installed collector and its configuration")
    try:
        return json.loads(p.stdout), None
    except ValueError:
        return None, "the collector's output is not JSON"


def journal_problem(data):
    """Return a short diagnostic unless this snapshot counted requests from Asaroton's journal."""
    log = data.get("log") if isinstance(data, dict) else None
    if not isinstance(log, dict) or log.get("source") != "asaroton-journal":
        source = "nginx" if isinstance(log, dict) and log.get("source") == "nginx" else "an unknown or unmarked source"
        return f"expected asaroton-journal, received {source}; check the host's collector"
    if log.get("errors"):
        return "the Asaroton journal could not be read completely"
    matrix, other = log.get("matrix_requests"), log.get("other_paths")
    observed, lines = log.get("in_window"), log.get("lines")
    if (any(type(n) is not int or n < 0 for n in (matrix, other, observed, lines))
            or not matrix + other <= observed <= lines):
        return "Asaroton journal request counts are missing or invalid"
    if matrix + other == 0:
        return "no readable Asaroton request records; check the journal and the asaroton::request log filter"
    return None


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
    day = folder / f"{today}.json"
    if day.exists():
        old = day.read_bytes()
        try:
            preserve = journal_problem(json.loads(old)) is not None
        except ValueError:
            preserve = True
        if preserve:
            # A same-day change of source must not overwrite the old observations.
            with tempfile.NamedTemporaryFile(dir=folder, prefix=f"{today}.previous-", suffix=".json", delete=False) as archive:
                archive.write(old)
    with tempfile.NamedTemporaryFile(mode="w", dir=folder, prefix=f".{today}-", delete=False) as tmp:
        json.dump(data, tmp, separators=(",", ":"))
        tmp.write("\n")
    os.replace(tmp.name, day)
    days = sorted(p for p in folder.glob("*.json") if re.fullmatch(r"\d{4}-\d\d-\d\d\.json", p.name))
    for old in days[:-KEEP_DAYS]:
        old.unlink()
        for archive in folder.glob(f"{old.stem}.previous-*.json"):
            archive.unlink()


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

    # A journal window can contain request events both with and without a usable Origin.
    ours = [k for k in SMALTINO_KINDS if k != "browser-noref" or journal or not log.get("fields", {}).get("origin")]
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
    if prev is None and not journal and not log.get("fields", {}).get("origin"):
        lines.append("note: the log has no $http_origin, so smaltino web counts as browser-noref (docs/PRODLOG.md)")
    return lines


def summary(cur):
    kinds = cur.get("kinds", {})
    parts = [f"{k} {kinds[k]['requests']}" for k in SMALTINO_KINDS if kinds.get(k, {}).get("requests")]
    log = cur.get("log", {})
    if log.get("unidentified_requests"):
        parts.append(f"{log['unidentified_requests']} without client identity")
    total = log["matrix_requests"]
    text = f"{total} Matrix requests" + (f" ({', '.join(parts)})" if parts else "")
    text += " [asaroton-journal]"
    if not log.get("fields", {}).get("origin"):
        text += "; no usable Origin observed in this window"
    if kinds.get("browser-noref", {}).get("requests"):
        text += "; browser-noref requests have no usable Origin and cannot be attributed to an app"
    return text


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--hours", type=int, default=None)
    ap.add_argument("--host", action="append", default=[])
    ap.add_argument("--dry-run", action="store_true")
    ap.add_argument("--from", dest="sources", action="append", default=[], metavar="NAME=FILE")
    ap.add_argument("--config", default=str(LAB / "hosts.toml"))
    ap.add_argument("--state-dir", type=pathlib.Path, default=LAB / "state")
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

    out, standing_out, failed = [], False, False
    for host in hosts:
        name = host["name"]
        if args.host and name not in args.host:
            continue
        if name in sources:
            try:
                cur, err = json.loads(pathlib.Path(sources[name]).read_text()), None
            except (OSError, ValueError):
                cur, err = None, "cannot read the saved collector output"
        else:
            cur, err = run_collector(host, hours, key)
        err = err or journal_problem(cur)
        if err:
            out.append(f"{name}: collector failed: {err}")
            standing_out = failed = True
            continue
        folder = args.state_dir / name
        prev_day, prev = previous(folder, today)
        compared = f"against {prev_day}" if prev_day else "first run, nothing to compare with"
        if prev_day and journal_problem(prev):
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
    return int(failed)


if __name__ == "__main__":
    sys.exit(main())
