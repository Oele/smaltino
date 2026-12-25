#!/usr/bin/env python3
"""Refuses a way out of the function in the line of a loop, in the Android app's screens.

    for (list in own.lists ?: return) {

compiles, and in a @Composable stops the app where it is taken: Compose has begun the loop's
group by then, and the way out does not end it ("Start/end imbalance"). It did so at every
start on 2026-12-25, and neither the compiler nor a type check says a word about it. Instead:

    val lists = own.lists ?: return
    for (list in lists) {

Looked for in the text, in all of the app's ui folders, whether the function is a @Composable
or not: which it is cannot be told from the line, and the other way of writing it is as good.
"""

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
LOOP = re.compile(r"\b(?:for|while)\s*\(.*\?:\s*(?:return|break|continue)\b")


def found(text: str) -> list[int]:
    """The numbers of the lines with such a loop; what stands after // is no code."""
    return [n for n, line in enumerate(text.split("\n"), 1) if LOOP.search(line.split("//")[0])]


def main() -> int:
    assert found("for (a in b ?: return) {\nfor (a in b) {\nval b = c ?: return\n// for (a in b ?: return)") == [1]
    wrong = 0
    for path in sorted((ROOT / "android" / "app" / "src").glob("*/kotlin/**/ui/**/*.kt")):
        for line in found(path.read_text()):
            print(f"{path.relative_to(ROOT)}:{line}: a way out in a loop's own line stops the app in Compose; put it in a line before", file=sys.stderr)
            wrong += 1
    print(f"compose: {wrong} loops with a way out in their own line")
    return 1 if wrong else 0


if __name__ == "__main__":
    sys.exit(main())
