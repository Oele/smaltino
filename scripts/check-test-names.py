#!/usr/bin/env python3
"""Checks that no two tests of one test program make the same name for the lab server.

The core's lab tests make their users (and anything else the server must find free) unique
with `common::run()`: a few letters that are new with every run of a test program, but the
same for all the tests in it. So a name such as `format!("zoe{run}")` is free once per
program: a second test of the same program that registers "zoe" with the same letters is
refused (`M_USER_IN_USE`), as happened when two branches each added such a test.

For each test program (crates/smaltino-core/tests/*.rs, with the modules it declares) this
finds every `format!` whose string has the run's letters in it, as `{run}` or as a `{}`
filled with `run` or `common::run()`, and nothing else that changes: the name is then the
same wherever it is made. It works out which tests make each name, themselves or through
the functions they call, and exits 1 for a name that two tests make. A name that is made
by more than one test and is free all the same (registered once per program, or by a test
that runs in a process of its own) has a comment before the statement that makes it, which
starts with "check-test-names:" and says why.
"""

import re
import sys
from collections import defaultdict
from pathlib import Path

TESTS = Path(__file__).resolve().parent.parent / "crates" / "smaltino-core" / "tests"

# The parts of Rust source a brace or a call within does not count in.
SKIP = re.compile(
    r"""//[^\n]*"""  # a line comment
    r"""|/\*.*?\*/"""  # a block comment
    r"""|r(?P<hashes>\#*)".*?"(?P=hashes)"""  # a raw string
    r"""|b?"(?:[^"\\]|\\.)*\""""  # a string
    r"""|b?'(?:\\(?:x[0-9a-fA-F]{2}|u\{[0-9a-fA-F]+\}|.)|[^\\'\n])'""",  # a character
    re.DOTALL,
)
FN = re.compile(r"\bfn\s+(\w+)")
# A call of a function, not of a method.
CALL = re.compile(r"(?<![.\w])(\w+)\s*(?:::<[^>]*>)?\(")
EXEMPT = "check-test-names:"
TEST_ATTRIBUTE = re.compile(r"#\[(?:tokio::)?test\b")
FORMAT = re.compile(r'\bformat!\(\s*"((?:[^"\\]|\\.)*)"')
PLACEHOLDER = re.compile(r"\{([^{}]*)\}")
RUN_ARGUMENT = re.compile(r"^(?:common::)?run(?:\(\))?$")


def blanked(source: str) -> str:
    """The source with comments, strings and characters blanked out, at the same offsets."""
    return SKIP.sub(lambda m: re.sub(r"[^\n]", " ", m.group(0)), source)


def functions(source: str):
    """Each function with a body, outermost ones only: (name, is_test, body)."""
    plain = blanked(source)
    found = []
    at = 0
    while True:
        m = FN.search(plain, at)
        if not m:
            return found
        brace = plain.find("{", m.end())
        semicolon = plain.find(";", m.end())
        if brace < 0 or (0 <= semicolon < brace):
            at = m.end()  # a declaration without a body
            continue
        depth, end = 0, brace
        for end in range(brace, len(plain)):
            depth += {"{": 1, "}": -1}.get(plain[end], 0)
            if depth == 0:
                break
        line_start = plain.rfind("\n", 0, m.start()) + 1
        before = source[max(0, line_start - 400) : line_start]
        attributes = before.rstrip().split("\n")
        is_test = False
        for line in reversed(attributes):
            stripped = line.strip()
            if not (stripped.startswith("#[") or stripped.startswith("///") or stripped.startswith("//")):
                break
            if TEST_ATTRIBUTE.match(stripped):
                is_test = True
        found.append((m.group(1), is_test, source[brace : end + 1], plain[brace : end + 1]))
        at = end + 1


def arguments(text: str, start: int):
    """The arguments of a macro call after its first one, from `start` on."""
    depth, current, args = 0, "", []
    for ch in text[start:]:
        if ch in "([{":
            depth += 1
        elif ch in ")]}":
            if depth == 0:
                break
            depth -= 1
        if ch == "," and depth == 0:
            args.append(current.strip())
            current = ""
        else:
            current += ch
    args.append(current.strip())
    return [a for a in args if a]


def names(body: str):
    """The names made with the run's letters in `body` that are the same wherever made."""
    made = set()
    # From each such comment to the end of the statement after it.
    exempt = []
    for m in re.finditer(re.escape(EXEMPT), body):
        end = body.find(";\n", m.end())
        exempt.append((m.start(), len(body) if end < 0 else end))
    for m in FORMAT.finditer(body):
        if any(start <= m.start() <= end for start, end in exempt):
            continue
        text = m.group(1)
        given = iter(arguments(body, m.end()))
        uses_run, fixed = False, True
        for placeholder in PLACEHOLDER.findall(text.replace("{{", "").replace("}}", "")):
            name = placeholder.split(":")[0]
            if name == "":
                name = next(given, "")
            if RUN_ARGUMENT.match(name):
                uses_run = True
            else:
                fixed = False
        if uses_run and fixed:
            made.add(PLACEHOLDER.sub("{run}", text))
    return made


def program(path: Path):
    """The functions of a test program: its file and the modules it declares."""
    source = path.read_text()
    found = functions(source)
    for module in re.findall(r"^mod (\w+);", source, re.M):
        for candidate in (TESTS / f"{module}.rs", TESTS / module / "mod.rs"):
            if candidate.exists():
                found += functions(candidate.read_text())
    return found


def collisions(path: Path):
    found = program(path)
    by_name = {}
    for name, is_test, body, plain in found:
        by_name.setdefault(name, []).append((is_test, body, plain))
    calls = {
        name: {c for _, _, plain in bodies for c in CALL.findall(plain) if c in by_name and c != name}
        for name, bodies in by_name.items()
    }
    own = {name: set().union(*(names(body) for _, body, _ in bodies)) for name, bodies in by_name.items()}

    def made_by(name, seen):
        seen.add(name)
        made = set(own[name])
        for callee in calls[name] - seen:
            made |= made_by(callee, seen)
        return made

    makers = defaultdict(set)
    for name, bodies in by_name.items():
        if any(is_test for is_test, _, _ in bodies):
            for made in made_by(name, set()):
                makers[made].add(name)
    return {made: tests for made, tests in makers.items() if len(tests) > 1}


def main() -> int:
    faults = 0
    for path in sorted(TESTS.glob("*.rs")):
        for made, tests in sorted(collisions(path).items()):
            faults += 1
            print(
                f"{path.name}: \"{made}\" is made by {len(tests)} tests of one program: "
                + ", ".join(sorted(tests)),
                file=sys.stderr,
            )
    print(f"test names: {faults} made twice in one test program")
    return 1 if faults else 0


if __name__ == "__main__":
    sys.exit(main())
