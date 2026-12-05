#!/usr/bin/env python3
"""The watch job's findings: kept between runs, written into a digest, closed by hand.

    findings.py known                  what is known already, for the analyst (Markdown)
    findings.py publish RUN_DIR        take in RUN_DIR/analysis.json, write RUN_DIR/digest.md
    findings.py publish RUN_DIR --dry-run   the same, but keep nothing
    findings.py list                   the open findings, most severe first
    findings.py show KEY               one finding in full
    findings.py close KEY NOTE...      done with it, and why (fixed in …, not for us, …)

They are kept in $SMALTINO_WATCH_STATE/findings.json (default ~/.local/state/smaltino-watch),
outside the repository: what strangers wrote, even quoted, does not go into git.
"""

import datetime as dt
import json
import os
import pathlib
import sys

STATE = pathlib.Path(os.environ.get("SMALTINO_WATCH_STATE", pathlib.Path.home() / ".local/state/smaltino-watch"))
STORE = STATE / "findings.json"
ORDER = {"high": 0, "medium": 1, "low": 2}


def load() -> dict:
    return json.loads(STORE.read_text()) if STORE.exists() else {}


def save(findings: dict) -> None:
    STATE.mkdir(parents=True, exist_ok=True)
    temporary = STORE.with_suffix(".tmp")
    temporary.write_text(json.dumps(findings, indent=1, ensure_ascii=False))
    temporary.replace(STORE)


def by_weight(findings: dict) -> list[tuple[str, dict]]:
    return sorted(findings.items(), key=lambda kv: (ORDER.get(kv[1]["severity"], 3), kv[1]["first_seen"]))


def known() -> None:
    findings = load()
    print("# Findings reported before\n")
    if not findings:
        print("None yet: this is the first run.")
    for key, f in by_weight(findings):
        state = f["status"] + (f" ({f['note']})" if f.get("note") else "")
        print(f"- `{key}` [{f['severity']}, {f['source']}, {state}]: {f['title']} (first seen {f['first_seen']})")


def publish(run: pathlib.Path, dry: bool) -> None:
    analysis = json.loads((run / "analysis.json").read_text())
    status = json.loads((run / "status.json").read_text())
    today = dt.date.today().isoformat()
    findings = load()
    new, again = [], []
    for f in analysis["findings"]:
        key = f["existing"] if f["existing"] in findings else f["key"]
        if key in findings:
            kept = findings[key]
            kept["last_seen"] = today
            if f.get("comment"):
                kept.setdefault("news", []).append({"on": today, "text": f["comment"]})
                again.append((key, kept))
            continue
        findings[key] = {k: f[k] for k in ("title", "source", "kind", "severity", "confidence", "body")} | {
            "status": "open", "first_seen": today, "last_seen": today, "run": run.name}
        new.append((key, findings[key]))

    lines = [f"**smaltino watch, {today}** (sinds {status['since'][:10]})", "", analysis["headline"], "",
             analysis["digest"].strip(), ""]
    if new:
        lines += ["**Nieuwe bevindingen**"]
        lines += [f"- [{f['severity']}] {f['title']} (`{key}`)" for key, f in sorted(new, key=lambda kf: ORDER[kf[1]["severity"]])]
        lines += [""]
    if again:
        lines += ["**Nieuws over eerdere bevindingen**"] + [f"- {f['title']} (`{key}`)" for key, f in again] + [""]
    if analysis["watching"]:
        lines += ["**In de gaten**"] + [f"- {w}" for w in analysis["watching"]] + [""]
    failed = {name: what for name, what in status["sources"].items() if what != "ok"}
    if failed:
        lines += ["**Bronnen die niet gelezen konden worden:** " + ", ".join(f"{n} ({w})" for n, w in failed.items()), ""]
    open_count = sum(1 for f in findings.values() if f["status"] == "open")
    lines += [f"Open bevindingen in totaal: {open_count}."]
    (run / "digest.md").write_text("\n".join(lines) + "\n")
    print(f"publish: {len(new)} new, {len(again)} with news, {open_count} open{' (dry run, nothing kept)' if dry else ''}")
    if not dry:
        save(findings)


def show(key: str) -> None:
    f = load()[key]
    print(f"# {f['title']}\n\n`{key}`: {f['severity']}, {f['kind']}, {f['source']}, {f['confidence']}; "
          f"{f['status']}{' (' + f['note'] + ')' if f.get('note') else ''}; first seen {f['first_seen']}, last {f['last_seen']}\n")
    print(f["body"])
    for news in f.get("news", []):
        print(f"\n## {news['on']}\n\n{news['text']}")


def main() -> None:
    args = sys.argv[1:]
    if args[:1] == ["known"]:
        known()
    elif args[:1] == ["publish"] and len(args) >= 2:
        publish(pathlib.Path(args[1]), "--dry-run" in args[2:])
    elif args[:1] == ["list"]:
        for key, f in by_weight(load()):
            if f["status"] == "open":
                print(f"{f['severity']:6} {f['source']:9} {key}: {f['title']}")
    elif args[:1] == ["show"] and len(args) == 2:
        show(args[1])
    elif args[:1] == ["close"] and len(args) >= 3:
        findings = load()
        findings[args[1]] |= {"status": "closed", "note": " ".join(args[2:]), "closed": dt.date.today().isoformat()}
        save(findings)
    else:
        sys.exit(__doc__)


if __name__ == "__main__":
    main()
