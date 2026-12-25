#!/usr/bin/env python3
"""Shares the iOS test classes out over rounds, for scripts/ios.sh's whole suite.

    scripts/ios-rounds.py TESTS

One line per round: what xcodebuild is to be told of it. Each round has some TESTS tests, its
classes whole. The last one names no classes of its own but leaves out those of the others, so
that a class this script does not see (it reads the sources, it does not compile them) is run
all the same.
"""

import pathlib
import re
import sys

TARGET = "SmaltinoUITests"
CLASS = re.compile(r"^(?:final |open |public )*class +([A-Za-z0-9_]+) *:")
TEST = re.compile(r"^ +(?:@\w+ +)*(?:final |override )*func +test\w*\(\)")


def classes(folder):
    """How many tests each class has that has any, by its name."""
    found = {}
    for path in sorted(folder.glob("**/*.swift")):
        now = None
        for line in path.read_text().splitlines():
            if begins := CLASS.match(line):
                now = begins.group(1)
            elif line.startswith("}"):
                now = None
            elif now and TEST.match(line):
                found[now] = found.get(now, 0) + 1
    return found


def rounds(found, most):
    """The classes, the largest first, each where there is most room left."""
    count = max(1, -(-sum(found.values()) // most))
    shared = [(0, number, []) for number in range(count)]
    for name, tests in sorted(found.items(), key=lambda one: (-one[1], one[0])):
        held, number, names = min(shared)
        shared[number] = (held + tests, number, [*names, name])
    return [sorted(names) for _, _, names in shared if names]


def main():
    most = int(sys.argv[1])
    folder = pathlib.Path(__file__).resolve().parent.parent / "ios" / TARGET
    *before, _ = rounds(classes(folder), most)
    for names in before:
        print(*(f"-only-testing:{TARGET}/{name}" for name in names))
    print(*(f"-skip-testing:{TARGET}/{name}" for names in before for name in names))


if __name__ == "__main__":
    main()
