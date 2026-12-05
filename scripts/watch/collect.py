#!/usr/bin/env python3
"""Gathers what changed around smaltino since the last run, one Markdown file per source.

No model is involved here: this only fetches and writes. The analyst (watch.sh) reads what
it writes, with read-only tools. Much of it is text written by strangers (issues, release
notes), which is why the analyst can do nothing but read.

    collect.py RUN_DIR SINCE        SINCE as an ISO date; writes RUN_DIR/material/*.md and
                                    RUN_DIR/status.json (what each source did)

A source that fails writes its error instead of its material, and the run goes on.
"""

import datetime as dt
import html
import json
import os
import pathlib
import re
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parents[2]
SDK = "matrix-org/matrix-rust-sdk"
# Long texts are cut: the analyst needs what a release or an issue is about, not all of it.
BODY = 3000


def gh(path: str, **fields: str):
    """A GET on the GitHub API, through the gh tool and its login."""
    args = ["gh", "api", "-X", "GET", path]
    for key, value in fields.items():
        args += ["-f", f"{key}={value}"]
    out = subprocess.run(args, capture_output=True, text=True, timeout=120, check=True)
    return json.loads(out.stdout)


def cut(text: str | None, limit: int = BODY) -> str:
    text = (text or "").strip()
    return text if len(text) <= limit else text[:limit] + "\n[… cut]"


def quoted(text: str | None, limit: int = BODY) -> str:
    """Someone else's text, set apart as a quotation so that it reads as material."""
    return "\n".join("> " + line for line in cut(text, limit).splitlines()) or "> (empty)"


def releases(repo: str, since: str, limit: int = BODY) -> list[str]:
    out = []
    for release in gh(f"repos/{repo}/releases", per_page="30"):
        published = release.get("published_at") or ""
        if published >= since and not release.get("draft"):
            out += [f"### {repo} {release['tag_name']} ({published[:10]})", release["html_url"], "",
                    quoted(release.get("body"), limit), ""]
    return out or [f"No release of {repo} since {since[:10]}.", ""]


def search(query: str, pages: int = 3) -> list[dict]:
    items = []
    for page in range(1, pages + 1):
        found = gh("search/issues", q=query, per_page="100", page=str(page))
        items += found.get("items", [])
        if len(found.get("items", [])) < 100:
            break
    return items


def patched_files() -> dict[str, list[str]]:
    """What we changed in the vendored SDK, as paths in its upstream repository."""
    upstream = {"ruma-client-api": "ruma/ruma"}
    files: dict[str, list[str]] = {}
    for patch in sorted((ROOT / "vendor").glob("*.patch")):
        crate = patch.stem
        repo = upstream.get(crate, SDK)
        for line in patch.read_text(errors="replace").splitlines():
            if line.startswith("+++ b/"):
                files.setdefault(repo, []).append(f"crates/{crate}/{line[6:]}")
    return files


def source_sdk(since: str) -> list[str]:
    patched = patched_files()
    ours = patched.get(SDK, [])
    folders = sorted({str(pathlib.PurePosixPath(f).parent) for f in ours})
    out = ["# matrix-rust-sdk", "",
           "smaltino vendors it at a pinned version with patches of its own; `vendor/README.md` says",
           "which version and why each patch is there.", "",
           "## Files we patch", ""] + [f"- `{f}`" for f in sorted(ours)] + [""]
    out += ["## Releases", ""] + releases(SDK, since, 8000)
    out += ["## Merged pull requests", "",
            "Those that touch a file we patch, or its folder, come first and with their text.", ""]
    merged = search(f"repo:{SDK} is:pr is:merged merged:>={since[:10]}")
    near, rest = [], []
    for pr in merged:
        try:
            changed = [f["filename"] for f in gh(f"repos/{SDK}/pulls/{pr['number']}/files", per_page="100")]
        except subprocess.CalledProcessError:
            changed = []
        hits = [f for f in changed if f in ours or str(pathlib.PurePosixPath(f).parent) in folders]
        (near if hits else rest).append((pr, hits))
    for pr, hits in near:
        out += [f"### #{pr['number']} {pr['title']}", pr["html_url"],
                "Touches: " + ", ".join(f"`{h}`" for h in hits[:12]), "", quoted(pr.get("body"), 1500), ""]
    out += ["### The others, by title", ""] + [f"- #{pr['number']} {pr['title']}" for pr, _ in rest] + [""]
    out += ["## New issues", ""]
    for issue in search(f"repo:{SDK} is:issue created:>={since[:10]}"):
        labels = ", ".join(label["name"] for label in issue.get("labels", []))
        out += [f"### #{issue['number']} {issue['title']}" + (f" [{labels}]" if labels else ""),
                issue["html_url"], "", quoted(issue.get("body"), 1200), ""]
    out += ["## Security advisories", ""]
    try:
        advisories = [a for a in gh(f"repos/{SDK}/security-advisories", per_page="30")
                      if (a.get("published_at") or "") >= since]
        out += [f"- {a['ghsa_id']} ({a.get('severity')}): {a['summary']} {a['html_url']}" for a in advisories] \
            or [f"None published since {since[:10]}."]
    except subprocess.CalledProcessError as error:
        out += [f"Could not be read: {cut(error.stderr, 300)}"]
    return out + [""]


def source_spec(since: str) -> list[str]:
    out = ["# The Matrix specification", "", "## Releases", ""] + releases("matrix-org/matrix-spec", since)
    groups = [
        ("Proposals in final comment period", "label:final-comment-period"),
        ("Proposals that finished it", "label:finished-final-comment-period"),
        ("Proposals merged", "is:merged"),
    ]
    for title, query in groups:
        out += [f"## {title}, changed since {since[:10]}", ""]
        found = search(f"repo:matrix-org/matrix-spec-proposals is:pr {query} updated:>={since[:10]}", 1)
        for pr in found:
            out += [f"### {pr['title']}", pr["html_url"], "", quoted(pr.get("body"), 1200), ""]
        if not found:
            out += ["None.", ""]
    return out


def source_synapse(since: str) -> list[str]:
    # Its release notes only: Synapse's code is under the AGPL and is never read. A release's
    # own note only points at its changelog, so that release's part of the changelog is
    # taken (a document, not code).
    out = ["# Synapse", "", "The notes of its releases (never its code). The lab runs the newest release every night.", ""]
    for release in gh("repos/element-hq/synapse/releases", per_page="20"):
        published = release.get("published_at") or ""
        if published < since or release.get("draft"):
            continue
        tag = release["tag_name"]
        changes = subprocess.run(["curl", "-fsSL", "-m", "60", f"https://raw.githubusercontent.com/element-hq/synapse/{tag}/CHANGES.md"],
                                 capture_output=True, text=True, timeout=90).stdout
        # (With its release candidates, where the changes are told: the release itself often
        # says only "no significant changes since rc1".)
        version = re.match(r"v?(\d+\.\d+\.\d+)", tag)
        sections = re.split(r"(?m)^(?=# Synapse )", changes)
        part = "".join(x for x in sections if version and x.startswith(f"# Synapse {version.group(1)}"))
        out += [f"### {tag} ({published[:10]})", release["html_url"], "", quoted(part or release.get("body"), 8000), ""]
    return out if len(out) > 4 else out + [f"No release since {since[:10]}.", ""]


def source_element(since: str) -> list[str]:
    # Release notes only, never code (AGPL): what users of the other apps get, and may ask for.
    out = ["# Element's apps", "", "Their release notes only; their code is never read.", ""]
    for repo in ("element-hq/element-x-android", "element-hq/element-x-ios", "element-hq/element-web"):
        out += releases(repo, since, 2500)
    return out


def run(args: list[str], cwd: pathlib.Path, timeout: int = 600) -> str:
    done = subprocess.run(args, cwd=cwd, capture_output=True, text=True, timeout=timeout)
    return (done.stdout + ("\n" + done.stderr if done.returncode and done.stderr else "")).strip()


def source_deps(since: str) -> list[str]:
    # (Through scripts/audit-deps.py: plain `cargo audit` passes over the SDK in vendor/.)
    out = ["# Dependencies", "", "## cargo audit (the RustSec advisories, for Cargo.lock, vendor/ included)", "", "```"]
    audit = run(["scripts/audit-deps.py", "cargo"], ROOT)
    out += [cut(audit, 8000), "```", "", "## pnpm audit (web/, what the app ships)", "", "```"]
    out += [cut(run(["pnpm", "audit", "--prod"], ROOT / "web"), 6000), "```", ""]
    out += ["## Android and iOS packages against OSV (and GitHub's advisories for Swift)", "", "```"]
    out += [cut(run(["scripts/audit-deps.py", "android"], ROOT, 1200), 4000)]
    out += [cut(run(["scripts/audit-deps.py", "ios"], ROOT, 300), 3000), "```", ""]
    out += ["## LiveKit's SDKs (calls on Android and iOS)", ""]
    for repo in ("livekit/client-sdk-android", "livekit/client-sdk-swift"):
        out += releases(repo, since, 1500)
    return out


def page_text(url: str) -> str:
    raw = subprocess.run(["curl", "-fsSL", "-m", "60", "-A", "smaltino-watch", url],
                         capture_output=True, text=True, timeout=90, check=True).stdout
    raw = re.sub(r"(?is)<(script|style|nav|header|footer)\b.*?</\1>", " ", raw)
    text = html.unescape(re.sub(r"(?s)<[^>]+>", " ", raw))
    return re.sub(r"\s+", " ", text).strip()


def source_deadlines(since: str) -> list[str]:
    out = ["# What the app stores require", "",
           "Pages as they read now; the analyst compares them with what the apps build against",
           "(`android/app/build.gradle.kts`, the iOS project, the Xcode below).", ""]
    for title, url in (("Google Play: target API level", "https://developer.android.com/google/play/requirements/target-sdk"),
                       ("Apple: upcoming requirements", "https://developer.apple.com/news/upcoming-requirements/")):
        out += [f"## {title}", url, "", quoted(page_text(url), 6000), ""]
    xcode = run(["ssh", "-o", "BatchMode=yes", "-o", "ConnectTimeout=20", os.environ.get("SMALTINO_MAC", "mac"), "xcodebuild", "-version"], ROOT, 60)
    return out + ["## Xcode on the Mac that builds the iOS app", "", "```", xcode or "(no answer)", "```", ""]


def source_soak(since: str) -> list[str]:
    """The week's nightly soaks together: what fails again and again, which one night does not show."""
    first = since[:10]
    out = ["# The week's soaks", "", "Each night's report, without the lines that only note something.", ""]
    for report in sorted((ROOT / ".lab/soak").glob("20*.txt")):
        if report.stem >= first:
            lines = [l for l in report.read_text(errors="replace").splitlines() if "NOTED:" not in l]
            out += [f"## {report.stem}", "", "```", *[l[:240] for l in lines[:40]], "```", ""]
    failed: dict[str, list[str]] = {}
    for folder in sorted((ROOT / ".lab/loops").glob("20*")):
        night = f"{folder.name[:4]}-{folder.name[4:6]}-{folder.name[6:8]}"
        if night < first:
            continue
        for log in folder.glob("core-*.log"):
            server = log.name.split("-")[1]
            for name in re.findall(r"^test (\S+) \.\.\. FAILED", log.read_text(errors="replace"), re.M):
                failed.setdefault(f"core: {name}", []).append(f"{night} {server}")
        for txt in folder.glob("browser-*.txt"):
            server = txt.stem.split("-", 1)[1]
            # (The list under "N failed" at the end: those only interrupted by a failure
            # elsewhere are listed under "interrupted", and are not counted.)
            block = re.search(r"^ +\d+ failed\n((?: +\[\w+\] › .*\n?)+)", txt.read_text(errors="replace"), re.M)
            for name in re.findall(r"› .*?\.spec\.ts:\d+:\d+ › (.+?)\s*$", block.group(1) if block else "", re.M):
                name = name.rstrip(" ─")  # (older reports drew a line after the name)
                failed.setdefault(f"browser: {name}", []).append(f"{night} {server}")
    out += ["## Failures by test, most often first", ""]
    for name, where in sorted(failed.items(), key=lambda kv: -len(kv[1])):
        out.append(f"- {len(where)}× {name}: {', '.join(sorted(set(where)))}")
    return out + ([""] if failed else ["None in the kept logs.", ""])


SOURCES = {
    "sdk": source_sdk,
    "spec": source_spec,
    "synapse": source_synapse,
    "element": source_element,
    "deps": source_deps,
    "deadlines": source_deadlines,
    "soak": source_soak,
}


def main() -> None:
    run_dir, since = pathlib.Path(sys.argv[1]), sys.argv[2]
    skip = set(sys.argv[3].split(",")) if len(sys.argv) > 3 and sys.argv[3] else set()
    material = run_dir / "material"
    material.mkdir(parents=True, exist_ok=True)
    status = {"since": since, "collected": dt.datetime.now(dt.timezone.utc).isoformat(timespec="seconds"), "sources": {}}
    for name, source in SOURCES.items():
        if name in skip:
            continue
        try:
            text = "\n".join(source(since))
            status["sources"][name] = "ok"
        except Exception as error:  # noqa: BLE001 — one source failing must not stop the others
            text = f"# {name}\n\nThis source failed: {type(error).__name__}: {cut(str(error), 1500)}\n"
            status["sources"][name] = f"failed: {type(error).__name__}"
        (material / f"{name}.md").write_text(text)
    (run_dir / "status.json").write_text(json.dumps(status, indent=1))


if __name__ == "__main__":
    main()
