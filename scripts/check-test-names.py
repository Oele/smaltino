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
same wherever it is made; or that has, besides, something the function is given
(`format!("{who}{run}")`), and is then looked for with the text that each call gives; or
that is made for each of a few (`for name in ["abe", "bea"]`). It works out which tests make
each name, themselves or through the functions they call, and exits 1 for a name that two
tests make. A name that is made
by more than one test and is free all the same (registered once per program, or by a test
that runs in a process of its own) has a comment before the statement that makes it, which
starts with "check-test-names:" and says why.
"""

import re
import sys
from collections import defaultdict
from itertools import product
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
LITERAL = re.compile(r'^&?"((?:[^"\\{}]|\\.)*)"$')


# A loop over texts, and those.
EACH_OF = re.compile(r'\bfor\s+(\w+)\s+in\s+\[((?:\s*"(?:[^"\\]|\\.)*"\s*,?)+)\s*\]')


def blanked(source: str) -> str:
    """The source with comments, strings and characters blanked out, at the same offsets."""
    return SKIP.sub(lambda m: re.sub(r"[^\n]", " ", m.group(0)), source)


def functions(source: str):
    """Each function with a body, outermost ones only: its name, whether it is a test, the names
    of what it is given, its body and that body blanked out."""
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
        opens = plain.find("(", m.end())
        given = [re.match(r"(?:mut\s+)?(\w+)\s*:", part) for part in arguments(plain, plain, opens + 1)]
        given = [one.group(1) if one else "" for one in given]
        found.append((m.group(1), is_test, given, source[brace : end + 1], plain[brace : end + 1]))
        at = end + 1


def arguments(source: str, plain: str, start: int):
    """What stands between the brackets of a call or a declaration from `start` on, by the commas."""
    depth, begins, args = 0, start, []
    end = start
    for end in range(start, len(plain)):
        ch = plain[end]
        if ch in "([{":
            depth += 1
        elif ch in ")]}":
            if depth == 0:
                break
            depth -= 1
        if ch == "," and depth == 0:
            args.append(source[begins:end].strip())
            begins = end + 1
    args.append(source[begins:end].strip())
    return [a for a in args if a]


def names(given: list[str], body: str, plain: str):
    """The names made with the run's letters in `body` that are the same wherever made, but for
    what the function is `given`: that stands in them as `{@}` with its place."""
    made = set()
    each_of = {m.group(1): re.findall(r'"((?:[^"\\{}]|\\.)*)"', m.group(2)) for m in EACH_OF.finditer(body)}
    # From each such comment to the end of the statement after it.
    exempt = []
    for m in re.finditer(re.escape(EXEMPT), body):
        end = body.find(";\n", m.end())
        exempt.append((m.start(), len(body) if end < 0 else end))
    for m in FORMAT.finditer(body):
        if any(start <= m.start() <= end for start, end in exempt):
            continue
        text = m.group(1)
        # (Its first argument, the text, has been read; a comma stands before the next.)
        rest = iter(arguments(body, plain, m.end() + 1) if plain[m.end() : m.end() + 1] == "," else [])
        parts, uses_run = [], False
        for placeholder in PLACEHOLDER.findall(text.replace("{{", "").replace("}}", "")):
            name = placeholder.split(":")[0]
            if name == "":
                name = next(rest, "")
            if RUN_ARGUMENT.match(name):
                uses_run = True
                parts.append(["{run}"])
            elif name in given:
                parts.append(["{@%d}" % given.index(name)])
            elif name in each_of:
                parts.append(each_of[name])
            else:
                parts.append([])
        if uses_run:
            for chosen in product(*parts):
                each = iter(chosen)
                made.add(PLACEHOLDER.sub(lambda _: next(each), text))
    return made


def as_called(name: str, given: list[str], args: list[str]):
    """A name that a function makes as a call with `args` has it made, in a function that is
    itself `given` something; none where the call does not say in so many words."""
    for place in {int(n) for n in re.findall(r"\{@(\d+)\}", name)}:
        said = args[place] if place < len(args) else ""
        literal = LITERAL.match(said)
        if literal:
            text = literal.group(1)
        elif said.lstrip("&") in given:
            text = "{@@%d}" % given.index(said.lstrip("&"))
        else:
            return None
        name = name.replace("{@%d}" % place, text)
    return name.replace("{@@", "{@")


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
    by_name = defaultdict(list)
    for name, *rest in found:
        by_name[name].append(rest)

    def made_by(name, seen):
        made = set()
        for _, given, body, plain in by_name[name]:
            made |= names(given, body, plain)
            for call in CALL.finditer(plain):
                callee = call.group(1)
                if callee in seen or callee not in by_name:
                    continue
                args = arguments(body, plain, call.end())
                made |= {as_called(one, given, args) for one in cached(callee, seen | {callee})}
        return made - {None}

    kept = {}

    def cached(name, seen):
        if name not in kept:
            kept[name] = made_by(name, seen)
        return kept[name]

    makers = defaultdict(set)
    for name, bodies in list(by_name.items()):
        if any(is_test for is_test, *_ in bodies):
            for made in made_by(name, {name}):
                if "{@" not in made:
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
