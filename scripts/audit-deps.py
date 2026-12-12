#!/usr/bin/env python3
"""Published advisories against what each platform of smaltino ships.

    scripts/audit-deps.py cargo      cargo audit over Cargo.lock, the SDK in vendor/ included
    scripts/audit-deps.py android    the app's resolved release dependencies, against OSV
    scripts/audit-deps.py ios        the Swift packages in the iOS project's Package.resolved,
                                     against OSV and GitHub's advisory database
    scripts/audit-deps.py list android|ios
                                     only the list: one "ecosystem name version" a line

Exits 1 when something is affected, 2 when it could not look.

cargo: `cargo audit` checks only crates that come from a registry. The SDK's crates in
vendor/ are path dependencies in Cargo.lock (`[patch.crates-io]` in the root Cargo.toml),
and plain `cargo audit` passes them over without a word: a vendored matrix-sdk-crypto 0.7.0
would not be reported. Each copy is the published crate of its version with a few changes of
ours (vendor/README.md), so this audits a copy of Cargo.lock in which they count as the
published crates they are.

android, ios: osv.dev is told package names and versions, nothing else. The Gradle part runs
`gradlew :app:dependencies` for the release builds of both flavors (the website one that
publish-android.sh ships, and Google Play's that publish-play.sh ships), with the environment
build-android.sh sets up.
"""

import json
import os
import pathlib
import re
import subprocess
import sys
import tempfile
import tomllib
import urllib.request

ROOT = pathlib.Path(__file__).resolve().parents[1]
RESOLVED = ROOT / "ios/Smaltino.xcodeproj/project.xcworkspace/xcshareddata/swiftpm/Package.resolved"
CRATES_IO = "registry+https://github.com/rust-lang/crates.io-index"


def vendored() -> list[str]:
    """The crates that the root Cargo.toml takes from vendor/."""
    manifest = tomllib.loads((ROOT / "Cargo.toml").read_text())
    return [name for name, spec in manifest.get("patch", {}).get("crates-io", {}).items()
            if str(spec.get("path", "")).startswith("vendor/")]


def as_published(lock: str, names: list[str]) -> str:
    """Cargo.lock with the vendored crates given crates.io as their source."""
    for name in names:
        lock, count = re.subn(r'(\nname = "%s"\nversion = "[^"]+"\n)(?!source = )' % re.escape(name),
                              r'\1source = "%s"\n' % CRATES_IO, lock)
        if count != 1:
            sys.exit(f"{name}: expected one entry without a source in Cargo.lock, found {count}")
    return lock


def cargo() -> int:
    names = vendored()
    with tempfile.TemporaryDirectory() as work:
        lock = pathlib.Path(work) / "Cargo.lock"
        lock.write_text(as_published((ROOT / "Cargo.lock").read_text(), names))
        print(f"(cargo audit, with vendor/'s {', '.join(names)} counted as the published crates)",
              flush=True)
        return subprocess.run(["cargo", "audit", "--color", "never", "-f", str(lock)]).returncode


def android_list() -> list[tuple[str, str, str]]:
    env = dict(os.environ)
    env.setdefault("ANDROID_HOME", str(pathlib.Path.home() / "android-sdk"))
    if "JAVA_HOME" not in env and (pathlib.Path(env["ANDROID_HOME"]) / "jdk/bin/java").exists():
        env["JAVA_HOME"] = str(pathlib.Path(env["ANDROID_HOME"]) / "jdk")
    found = set()
    # "+--- group:name:requested -> resolved (*)", "\--- group:name -> resolved" (from a BOM),
    # or "+--- group:name:version".
    line_re = re.compile(r"[+\\]--- ([\w.\-]+):([\w.\-]+)(?::([\w.\-+]+))?(?: -> ([\w.\-+]+))?")
    lines = []
    for flavor in ("website", "play"):
        out = subprocess.run(["./gradlew", "--console=plain", "-q", ":app:dependencies",
                              "--configuration", f"{flavor}ReleaseRuntimeClasspath"],
                             cwd=ROOT / "android", env=env, capture_output=True, text=True)
        if out.returncode:
            sys.stderr.write(out.stdout + out.stderr)
            sys.exit(2)
        lines += out.stdout.splitlines()
    for line in lines:
        match = line_re.search(line)
        if match and not line.rstrip().endswith("(n)"):
            group, name, requested, resolved = match.groups()
            version = resolved or requested
            if version:
                found.add(("Maven", f"{group}:{name}", version))
    return sorted(found)


def ios_list() -> list[tuple[str, str, str]]:
    found = []
    for pin in json.loads(RESOLVED.read_text())["pins"]:
        url = re.sub(r"^https?://", "", pin["location"]).removesuffix(".git")
        version = pin["state"].get("version")
        if version:
            found.append(("SwiftURL", url, version))
    return found


def post(url: str, body: dict) -> dict:
    request = urllib.request.Request(url, json.dumps(body).encode(), {"Content-Type": "application/json"})
    with urllib.request.urlopen(request, timeout=60) as answer:
        return json.load(answer)


def osv(packages: list[tuple[str, str, str]]) -> int:
    """Asks osv.dev about each package; prints what affects one. 1 if anything does."""
    hits = 0
    for start in range(0, len(packages), 500):
        batch = packages[start:start + 500]
        answer = post("https://api.osv.dev/v1/querybatch", {"queries": [
            {"package": {"ecosystem": eco, "name": name}, "version": version} for eco, name, version in batch]})
        for (eco, name, version), result in zip(batch, answer["results"]):
            for vuln in result.get("vulns", []):
                with urllib.request.urlopen(f"https://api.osv.dev/v1/vulns/{vuln['id']}", timeout=60) as r:
                    detail = json.load(r)
                fixed = sorted({event["fixed"] for affected in detail.get("affected", [])
                                if affected.get("package", {}).get("name") == name
                                for ranges in affected.get("ranges", []) for event in ranges.get("events", [])
                                if "fixed" in event})
                aliases = ",".join(detail.get("aliases", []))
                print(f"{name} {version}: {vuln['id']} ({aliases}) {detail.get('summary', '')}"
                      f" | fixed in {', '.join(fixed) or 'nothing yet'}")
                hits += 1
    print(f"{len(packages)} packages asked about, {hits} advisories")
    return 1 if hits else 0


def github_swift(packages: list[tuple[str, str, str]]) -> int:
    """GitHub's advisory database for the Swift packages (through the gh tool)."""
    hits = 0
    for _, name, version in packages:
        out = subprocess.run(["gh", "api", "-X", "GET", "/advisories", "-f", "ecosystem=swift",
                              "-f", f"affects={name}@{version}"], capture_output=True, text=True)
        if out.returncode:
            sys.stderr.write(out.stderr)
            return 2
        for advisory in json.loads(out.stdout):
            print(f"{name} {version}: {advisory['ghsa_id']} {advisory['summary']}")
            hits += 1
    print(f"GitHub: {len(packages)} Swift packages asked about, {hits} advisories")
    return 1 if hits else 0


def main() -> int:
    args = sys.argv[1:]
    if args == ["cargo"]:
        return cargo()
    if args in (["list", "android"], ["list", "ios"]):
        for eco, name, version in android_list() if args[1] == "android" else ios_list():
            print(eco, name, version)
        return 0
    if args == ["android"]:
        return osv(android_list())
    if args == ["ios"]:
        packages = ios_list()
        return max(osv(packages), github_swift(packages))
    sys.stderr.write(__doc__)
    return 2


if __name__ == "__main__":
    sys.exit(main())
