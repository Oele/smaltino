#!/usr/bin/env python3
"""Refuses two things in the Android app's screens that no compiler says a word about.

1. A way out of the function in the line of a loop.

    for (list in own.lists ?: return) {

compiles, and in a @Composable stops the app where it is taken: Compose has begun the loop's
group by then, and the way out does not end it ("Start/end imbalance"). It did so at every
start on 2026-12-25, and neither the compiler nor a type check says a word about it. Instead:

    val lists = own.lists ?: return
    for (list in lists) {

Looked for in the text, in all of the app's ui folders, whether the function is a @Composable
or not: which it is cannot be told from the line, and the other way of writing it is as good.

2. Material's or Compose's own dialogs, sheets and menus, imported or called by their full
name. Android draws them over the app's window, and so over the app lock, which is drawn
inside that: they stayed readable and touchable beside the code. ui/Windows.kt has ones of
the same names that go while the app is locked; those are taken where nothing is imported.
Only that file, and the lock screen's own (ui/Lock.kt), take the others.
"""

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
LOOP = re.compile(r"\b(?:for|while)\s*\(.*\?:\s*(?:return|break|continue)\b")

WINDOWS = "AlertDialog|BasicAlertDialog|DatePickerDialog|TimePickerDialog|ModalBottomSheet|DropdownMenu"
WINDOW = re.compile(rf"\bandroidx\.compose\.(?:material3\.(?:{WINDOWS}|\*)|ui\.window\.(?:Dialog|Popup|\*))(?!\w)")
MAY = {"Windows.kt", "Lock.kt"}


def windows(text: str) -> list[int]:
    """The numbers of the lines that take a window of Material's or Compose's own."""
    return [n for n, line in enumerate(text.split("\n"), 1) if WINDOW.search(line.split("//")[0])]


def found(text: str) -> list[int]:
    """The numbers of the lines with such a loop; what stands after // is no code."""
    return [n for n, line in enumerate(text.split("\n"), 1) if LOOP.search(line.split("//")[0])]


def main() -> int:
    assert found("for (a in b ?: return) {\nfor (a in b) {\nval b = c ?: return\n// for (a in b ?: return)") == [1]
    assert windows(
        "import androidx.compose.material3.AlertDialog\nimport androidx.compose.material3.DropdownMenuItem\n"
        "import androidx.compose.ui.window.DialogProperties\n    androidx.compose.ui.window.Dialog(gone) {\n"
        "import androidx.compose.material3.*\n// androidx.compose.material3.AlertDialog"
    ) == [1, 4, 5]
    wrong = 0
    over = 0
    for path in sorted((ROOT / "android" / "app" / "src").glob("*/kotlin/**/ui/**/*.kt")):
        for line in found(path.read_text()):
            print(f"{path.relative_to(ROOT)}:{line}: a way out in a loop's own line stops the app in Compose; put it in a line before", file=sys.stderr)
            wrong += 1
        if path.name in MAY:
            continue
        for line in windows(path.read_text()):
            print(f"{path.relative_to(ROOT)}:{line}: a window that stays over the app lock; take the one of ui/Windows.kt (no import)", file=sys.stderr)
            over += 1
    print(f"compose: {wrong} loops with a way out in their own line, {over} windows over the app lock")
    return 1 if wrong or over else 0


if __name__ == "__main__":
    sys.exit(main())
