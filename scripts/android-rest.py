#!/usr/bin/env python3
"""After a run of the Android tests that the emulator's death cut off: what to run once more.

    scripts/android-rest.py RUN.txt LISTING.txt RUN.xml

RUN.txt is what `am instrument -r` said during the run (scripts/test-android.sh keeps it as
NAME.txt), LISTING.txt what it says for the same run with `-e log true` (every test named,
none run), RUN.xml what scripts/android-results.py made of the run.

Prints three lines:
    the tests to run once more, as `-e class` takes them (CLASS#TEST,CLASS#TEST,…) in the
        order the run takes them: the one the run was cut off in, and every one that had
        not begun; empty when none is left
    where the run was cut off: CLASS#TEST, or "between tests"
    how many tests had begun, of how many: "100 of 142"
Exits 1 when a test that ended before the cut failed: that failure stands, whatever the
second run finds. Else 0.
"""

import sys
import xml.etree.ElementTree as ET

STARTED = 1


def statuses(path):
    """(class, test, code) for each status block, in order."""
    out = []
    block = {}
    with open(path, encoding="utf-8", errors="replace") as f:
        for raw in f:
            line = raw.rstrip("\r\n")
            if line.startswith("INSTRUMENTATION_STATUS_CODE: "):
                try:
                    code = int(line.split(": ", 1)[1])
                except ValueError:
                    code = None
                if "class" in block and "test" in block and code is not None:
                    out.append((block["class"], block["test"], code))
                block = {}
            elif line.startswith("INSTRUMENTATION_STATUS: "):
                key, _, value = line.split(": ", 1)[1].partition("=")
                if key in ("class", "test"):
                    block[key] = value.strip()
    return out


def main():
    run, listing, xml = sys.argv[1:4]
    ran = statuses(run)
    begun = [(c, t) for c, t, code in ran if code == STARTED]
    ended = {(c, t) for c, t, code in ran if code != STARTED}
    cut = [ct for ct in begun if ct not in ended]
    every = []
    for c, t, code in statuses(listing):
        if code == STARTED and (c, t) not in every:
            every.append((c, t))
    again = list(cut) + [ct for ct in every if ct not in begun]
    print(",".join(f"{c}#{t}" for c, t in again))
    print(f"{cut[0][0]}#{cut[0][1]}" if cut else "between tests")
    print(f"{len(begun)} of {len(every) or '?'}")
    failed_before = 0
    try:
        for case in ET.parse(xml).getroot().iter("testcase"):
            ct = (case.get("classname"), case.get("name"))
            if case.find("failure") is not None and ct not in cut and ct[0] != "am instrument":
                failed_before += 1
    except (OSError, ET.ParseError):
        pass
    sys.exit(1 if failed_before else 0)


if __name__ == "__main__":
    main()
