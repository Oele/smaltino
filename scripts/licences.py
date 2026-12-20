#!/usr/bin/env python3
"""What an app of smaltino ships that others made, with the licence each part comes under,
for the app's "Open-source licences" page.

    scripts/licences.py web|android|ios OUT.json [--flavor website|play]

Made when the app is built (build-web.sh, build-android.sh, build-ios.sh), from the lists the
builds themselves go by, so that it cannot fall behind them:

  core       the Rust crates compiled into the core for the platform: `cargo metadata` for its
             target, from smaltino-web (web) or smaltino-ffi (Android, iOS; and smaltino-notify,
             the core's part in the iOS extension for notifications), following the normal
             dependencies only: not what only builds it (build scripts, procedural macros) or
             tests it. The SDK's copies in vendor/ are among them, under their own licences.
  libraries  web: the packages of web/package.json's "dependencies" and theirs, as installed in
             web/node_modules (each package.json says its licence); Android: the release build's
             runtime classpath, as Gradle resolves it, each licence from the library's POM (or its
             parent's) in Gradle's cache; iOS: the Swift packages of Package.resolved, whose
             licences are named below (Swift packages do not say theirs): a package not named
             here stops the build, to be looked up and added.
  material   fonts, emoji and pictures that come with the app, as NOTICE lists them.

Where a list holds a little more than ends up in the app (a package's command-line half), it
says more rather than less. The full texts of the licences are with the source code (NOTICE,
and each part's own). Written as JSON: {"core": [...], "libraries": [...], "material": [...]},
each part {"name", "version", "licence"}, sorted by name. Runs on the Mac's own Python (3.9).
"""

from __future__ import annotations

import hashlib
import json
import os
import pathlib
import re
import subprocess
import sys
import xml.etree.ElementTree as ET

ROOT = pathlib.Path(__file__).resolve().parents[1]
RESOLVED = ROOT / "ios/Smaltino.xcodeproj/project.xcworkspace/xcshareddata/swiftpm/Package.resolved"

TARGETS = {"web": "wasm32-unknown-unknown", "android": "aarch64-linux-android", "ios": "aarch64-apple-ios"}
ROOTS = {"web": ["smaltino-web"], "android": ["smaltino-ffi"], "ios": ["smaltino-ffi", "smaltino-notify"]}

# The Swift packages' licences, from each one's LICENSE (NOTICE says the same).
SWIFT = {
    "client-sdk-swift": "Apache-2.0",
    "livekit-ffi-xcframework": "Apache-2.0",
    "webrtc-xcframework": "BSD-3-Clause AND MIT",
}

# Libraries whose POM names no licence (nor its parent's), from each one's own sources: the
# Kotlin half of rustls-platform-verifier comes from its crate (a Maven folder in it), as the
# crate does. A library whose licence is found nowhere stops the build, to be added here.
MAVEN = {
    "org.rustls:rustls-platform-verifier": "MIT OR Apache-2.0",
}

FONTS = [
    ("Inter", "OFL-1.1"),
    ("Roboto Flex", "OFL-1.1"),
    ("Roboto Serif", "OFL-1.1"),
    ("Roboto Mono", "OFL-1.1"),
    ("VT323", "OFL-1.1"),
]
MATERIAL = {
    # The web client has the fonts above as npm packages (among its libraries).
    "web": [
        ("Fixedsys Excelsior", "3.02", "CC0-1.0"),
        ("Noto Color Emoji (a part of it)", "", "OFL-1.1"),
        ("OpenMoji (stickers)", "16.0.0", "CC-BY-SA-4.0"),
        ("Unicode emoji data", "18.0", "Unicode-3.0"),
        ("Unicode CLDR (emoji names and search words)", "49", "Unicode-3.0"),
    ],
    "android": [(name, "", licence) for name, licence in FONTS] + [
        ("Fixedsys Excelsior", "3.02", "CC0-1.0"),
        ("OpenMoji (stickers)", "16.0.0", "CC-BY-SA-4.0"),
        ("Unicode emoji data", "18.0", "Unicode-3.0"),
        ("Unicode CLDR (emoji names and search words)", "49", "Unicode-3.0"),
    ],
}
MATERIAL["ios"] = MATERIAL["android"]


def part(name: str, version: str | None, licence: str | None) -> dict:
    return {"name": name, "version": version or "", "licence": licence or "unknown"}


def core(platform: str) -> list[dict]:
    out = subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", TARGETS[platform]],
        cwd=ROOT, capture_output=True, text=True,
    )
    if out.returncode:
        sys.exit(f"cargo metadata failed:\n{out.stderr}")
    meta = json.loads(out.stdout)
    packages = {p["id"]: p for p in meta["packages"]}
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    own = set(meta["workspace_members"])

    def macro(package: dict) -> bool:
        return all("proc-macro" in target["kind"] for target in package["targets"])

    roots = [pid for pid in own if packages[pid]["name"] in ROOTS[platform]]
    seen, todo = set(roots), list(roots)
    while todo:
        for dep in nodes[todo.pop()]["deps"]:
            normal = any(kind["kind"] is None for kind in dep["dep_kinds"])
            if normal and dep["pkg"] not in seen and not macro(packages[dep["pkg"]]):
                seen.add(dep["pkg"])
                todo.append(dep["pkg"])
    found = []
    for pid in seen - own:
        package = packages[pid]
        licence = package.get("license")
        if not licence and package.get("license_file"):
            licence = f"see {pathlib.Path(package['license_file']).name}"
        found.append(part(package["name"], package["version"], licence))
    return found


def npm() -> list[dict]:
    """The web client's packages and theirs, found as Node finds them (pnpm's links)."""
    web = ROOT / "web"
    if not (web / "node_modules").is_dir():
        sys.exit("web/node_modules is missing: run pnpm install in web/ first")

    def find(name: str, start: pathlib.Path) -> pathlib.Path | None:
        for folder in [start, *start.parents]:
            if folder.name == "node_modules":
                continue
            candidate = folder / "node_modules" / name / "package.json"
            if candidate.is_file():
                return candidate.resolve().parent
        return None

    wanted = json.loads((web / "package.json").read_text()).get("dependencies", {})
    todo = [(name, web) for name in wanted]
    seen: dict[pathlib.Path, dict] = {}
    while todo:
        name, start = todo.pop()
        folder = find(name, start)
        if folder is None or folder in seen:
            continue
        package = json.loads((folder / "package.json").read_text())
        licence = package.get("license")
        if isinstance(licence, dict):
            licence = licence.get("type")
        seen[folder] = part(package.get("name", name), package.get("version"), licence)
        todo += [(dep, folder) for dep in package.get("dependencies", {})]
    return list(seen.values())


POM = "{http://maven.apache.org/POM/4.0.0}"


def spdx(name: str) -> str:
    """The usual names in POMs, as SPDX names them; any other as it is written."""
    low = name.lower()
    if "apache" in low and "2" in low:
        return "Apache-2.0"
    if low == "mit" or "mit license" in low:
        return "MIT"
    if "bsd" in low and ("3" in low or "new" in low):
        return "BSD-3-Clause"
    if "bsd" in low and ("2" in low or "simplified" in low):
        return "BSD-2-Clause"
    if "lgpl" in low or "lesser general public" in low:
        return "LGPL-2.1-or-later" if "later" in low or "2.1+" in low else name
    return name


def gradle_list(flavor: str) -> list[tuple[str, str, str]]:
    env = dict(os.environ)
    env.setdefault("ANDROID_HOME", str(pathlib.Path.home() / "android-sdk"))
    if "JAVA_HOME" not in env and (pathlib.Path(env["ANDROID_HOME"]) / "jdk/bin/java").exists():
        env["JAVA_HOME"] = str(pathlib.Path(env["ANDROID_HOME"]) / "jdk")
    out = subprocess.run(["./gradlew", "--console=plain", "-q", ":app:dependencies",
                          "--configuration", f"{flavor}ReleaseRuntimeClasspath"],
                         cwd=ROOT / "android", env=env, capture_output=True, text=True)
    if out.returncode:
        sys.exit(f"gradlew dependencies failed:\n{out.stdout}{out.stderr}")
    # As scripts/audit-deps.py reads it: "+--- group:name:requested -> resolved".
    line_re = re.compile(r"[+\\]--- ([\w.\-]+):([\w.\-]+)(?::([\w.\-+]+))?(?: -> ([\w.\-+]+))?")
    found = set()
    for line in out.stdout.splitlines():
        match = line_re.search(line)
        if match and not line.rstrip().endswith("(n)"):
            group, name, requested, resolved = match.groups()
            if resolved or requested:
                found.add((group, name, resolved or requested))
    return sorted(found)


def pom_licence(group: str, name: str, version: str, depth: int = 0) -> str | None:
    cache = pathlib.Path(os.environ.get("GRADLE_USER_HOME", pathlib.Path.home() / ".gradle"))
    poms = sorted((cache / "caches/modules-2/files-2.1" / group / name / version).glob(f"*/{name}-{version}.pom"))
    if not poms or depth > 5:
        return None
    pom = ET.parse(poms[0]).getroot()
    # (An old POM has no namespace.)
    ns = POM if pom.tag.startswith(POM) else ""
    names = [spdx(n.text.strip()) for n in pom.findall(f"{ns}licenses/{ns}license/{ns}name") if n.text]
    if names:
        return " OR ".join(dict.fromkeys(names))
    parent = pom.find(f"{ns}parent")
    if parent is not None:
        get = lambda tag: (parent.findtext(f"{ns}{tag}") or "").strip()  # noqa: E731
        return pom_licence(get("groupId"), get("artifactId"), get("version"), depth + 1)
    return None


def android(flavor: str) -> list[dict]:
    # Asking Gradle takes a while: kept by what decides the answer.
    inputs = [ROOT / "android/app/build.gradle.kts", ROOT / "android/build.gradle.kts",
              ROOT / "android/settings.gradle.kts", ROOT / "Cargo.lock", pathlib.Path(__file__)]
    key = hashlib.sha256(flavor.encode() + b"".join(p.read_bytes() for p in inputs if p.exists())).hexdigest()[:16]
    kept = ROOT / "target/licences" / f"android-{key}.json"
    if kept.is_file():
        return json.loads(kept.read_text())
    # What each POM said, remembered beside Gradle's cache: Gradle prunes POMs it has not used for
    # a while, and a fresh checkout (or one whose target/ was cleared) must not then find nothing.
    memory_file = pathlib.Path(os.environ.get("XDG_CACHE_HOME", pathlib.Path.home() / ".cache")) / "smaltino/pom-licences.json"
    try:
        memory = json.loads(memory_file.read_text())
    except (OSError, ValueError):
        memory = {}
    found = []
    for group, name, version in gradle_list(flavor):
        coordinate = f"{group}:{name}:{version}"
        licence = pom_licence(group, name, version) or memory.get(coordinate)
        if licence:
            memory[coordinate] = licence
        found.append(part(f"{group}:{name}", version, licence or MAVEN.get(f"{group}:{name}")))
    memory_file.parent.mkdir(parents=True, exist_ok=True)
    fresh = memory_file.with_suffix(f".{os.getpid()}")
    fresh.write_text(json.dumps(memory, indent=0, sort_keys=True))
    fresh.replace(memory_file)
    # An answer with a licence not found is not kept: once Gradle's cache has the POMs again
    # (they can be pruned), the next run must ask again rather than repeat the failure.
    if all(p["licence"] != "unknown" for p in found):
        kept.parent.mkdir(parents=True, exist_ok=True)
        kept.write_text(json.dumps(found))
    return found


def swift() -> list[dict]:
    found = []
    for pin in json.loads(RESOLVED.read_text())["pins"]:
        name = pin["identity"]
        if name not in SWIFT:
            sys.exit(f"scripts/licences.py: the licence of the Swift package {name} is not known: add it to SWIFT")
        found.append(part(name, pin["state"].get("version"), SWIFT[name]))
    return found


def main() -> None:
    args = sys.argv[1:]
    flavor = "website"
    if "--flavor" in args:
        at = args.index("--flavor")
        flavor = args[at + 1]
        del args[at:at + 2]
    if len(args) != 2 or args[0] not in TARGETS:
        sys.exit("usage: scripts/licences.py web|android|ios OUT.json [--flavor website|play]")
    platform, out = args
    libraries = {"web": npm, "android": lambda: android(flavor), "ios": swift}[platform]()
    order = lambda p: (p["name"].lower(), p["version"])  # noqa: E731

    def once(parts):
        # (A package installed twice, for two sets of its peers, is one part.)
        return sorted({(p["name"], p["version"]): p for p in parts}.values(), key=order)

    listed = {
        "core": once(core(platform)),
        "libraries": once(libraries),
        "material": once(part(*m) for m in MATERIAL[platform]),
    }
    unknown = [p["name"] for group in listed.values() for p in group if p["licence"] == "unknown"]
    if unknown:
        sys.exit(f"scripts/licences.py: no licence found for {', '.join(unknown)}")
    path = pathlib.Path(out)
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(listed, ensure_ascii=False, separators=(",", ":")) + "\n")
    print(f"licences: {sum(len(group) for group in listed.values())} parts in {out}")


if __name__ == "__main__":
    main()
