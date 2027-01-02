#!/usr/bin/env python3
"""What a run of the Android tests found, as the XML that Gradle used to write.

    adb -s SERIAL shell am instrument -w -r … 2>&1 | scripts/android-results.py NAME SERIAL OUT.xml [CLASS#METHOD]

Reads what `am instrument -r` says as it goes (a block of `INSTRUMENTATION_STATUS: key=value`
lines for each test's start and for its end, closed by `INSTRUMENTATION_STATUS_CODE`), says
each failure at once, with its stack trace, and one line at the end, and writes OUT.xml:

    <testsuites tests=".." failures=".." errors=".." skipped=".." …>
      <testsuite name="CLASS" …>
        <testcase name="METHOD" classname="CLASS" time=".."/>
        <testcase …><failure>the stack trace</failure></testcase>
        <testcase …><skipped>why</skipped></testcase>

scripts/test-android.sh runs the tests this way, not through Gradle, because two Gradle runs
cannot share one project folder and two devices are to run at the same time. NAME is what
the lines said here begin with (android-asaroton). The exit status is 0 only when the run
came to its end, ran at least one test, and none failed: a run that stops halfway (the app
crashed, the device went away) counts as a failure of the test it stopped in.
"""

import sys
import time
from xml.sax.saxutils import escape, quoteattr

# What `am instrument -r` gives as a test's status (android.app.Instrumentation and
# androidx.test's InstrumentationResultPrinter).
STARTED, PASSED, ERROR, FAILED, IGNORED, ASSUMED = 1, 0, -1, -2, -3, -4


def clean(text):
    """Without what XML 1.0 has no place for (a stack trace may quote anything)."""

    def allowed(c):
        n = ord(c)
        return n in (0x9, 0xA, 0xD) or 0x20 <= n <= 0xD7FF or 0xE000 <= n <= 0xFFFD or n >= 0x10000

    return "".join(c if allowed(c) else "?" for c in text)


def main():
    name, serial, out = sys.argv[1:4]
    expected = sys.argv[4] if len(sys.argv) > 4 else ""
    observed = []
    # (A stack trace may quote bytes that are no text at all.)
    sys.stdin.reconfigure(encoding="utf-8", errors="replace")
    tests = []  # each: class, test, time, outcome (passed, failed, skipped), text
    began = time.time()
    stamp = time.strftime("%Y-%m-%dT%H:%M:%S", time.gmtime(began))
    block = {}  # the status being read
    key = None  # the key whose value the next lines go on with
    result = {}  # what the run said of itself at its end
    into = block
    current = None  # the test that has started and not ended: (class, test, when)
    numtests = None  # how many tests the run said it has
    code = None  # INSTRUMENTATION_CODE: -1 says the run came to its end
    other = []  # lines that belong to nothing: what adb or am said when it went wrong

    def say(text):
        sys.stdout.write(text)
        sys.stdout.flush()

    def ended(status):
        nonlocal current, numtests
        cls, test = block.get("class", "?"), block.get("test", "?")
        numtests = block.get("numtests", numtests)
        if expected:
            observed.append((f"{cls}#{test}", status))
        if status == STARTED:
            current = (cls, test, time.time())
            return
        took = time.time() - current[2] if current and current[:2] == (cls, test) else 0.0
        current = None
        stack = block.get("stack", "").strip("\n")
        if status == PASSED:
            tests.append((cls, test, took, "passed", ""))
        elif status in (IGNORED, ASSUMED):
            tests.append((cls, test, took, "skipped", stack))
        else:
            tests.append((cls, test, took, "failed", stack or f"failed (status {status}) without saying why"))
            say(f"{name}: FAILED {cls}#{test}\n{stack}\n")

    for raw in sys.stdin:
        line = raw.rstrip("\r\n")
        if line.startswith("INSTRUMENTATION_STATUS_CODE: "):
            try:
                ended(int(line.split(": ", 1)[1]))
            except ValueError:
                other.append(line)
            block, key = {}, None
            into = block
        elif line.startswith("INSTRUMENTATION_STATUS: ") or line.startswith("INSTRUMENTATION_RESULT: "):
            into = block if line.startswith("INSTRUMENTATION_STATUS: ") else result
            key, _, value = line.split(": ", 1)[1].partition("=")
            into[key] = value
        elif line.startswith("INSTRUMENTATION_CODE: "):
            code = line.split(": ", 1)[1].strip()
            key = None
        elif key is not None:
            into[key] += "\n" + line
        elif line.strip():
            other.append(line)

    # A run that did not come to its end, or ended saying something went wrong.
    said = "\n".join(
        [f"{k}: {v.strip()}" for k, v in result.items() if k != "stream" and v.strip()]
        + [f"{k}: {v.strip()}" for k, v in block.items() if k in ("Error", "shortMsg", "longMsg")]
        + other
    )
    stream = result.get("stream", "")
    if code != "-1" or not tests:
        if code == "-1":
            why = "the run found no test"
        else:
            why = f"the run did not come to its end: {len(tests) + bool(current)} of {numtests or 'its'} tests had begun"
            why += f" (INSTRUMENTATION_CODE {code})" if code is not None else ""
        text = "\n".join(part for part in (why, said, stream.strip()) if part)
        if current:
            tests.append((current[0], current[1], time.time() - current[2], "failed", text))
            say(f"{name}: FAILED {current[0]}#{current[1]}\n{text}\n")
        else:
            tests.append(("am instrument", "theRun", 0.0, "failed", text))
            say(f"{name}: FAILED\n{text}\n")

    failed = sum(1 for t in tests if t[3] == "failed")
    skipped = sum(1 for t in tests if t[3] == "skipped")
    classes = {}
    for t in tests:
        classes.setdefault(t[0], []).append(t)
    lines = ["<?xml version='1.0' encoding='UTF-8' ?>"]
    lines.append(
        f'<testsuites tests="{len(tests)}" failures="{failed}" errors="0" skipped="{skipped}" '
        f'time="{time.time() - began:.3f}" timestamp="{stamp}" hostname="localhost">'
    )
    for cls, its in classes.items():
        lines.append(
            f'  <testsuite name={quoteattr(cls)} tests="{len(its)}" failures="{sum(1 for t in its if t[3] == "failed")}" '
            f'errors="0" skipped="{sum(1 for t in its if t[3] == "skipped")}" time="{sum(t[2] for t in its):.3f}" '
            f'timestamp="{stamp}" hostname="localhost">'
        )
        lines.append("    <properties>")
        lines.append(f'      <property name="device" value={quoteattr(serial)} />')
        lines.append("    </properties>")
        for _, test, took, outcome, text in its:
            head = f'    <testcase name={quoteattr(test)} classname={quoteattr(cls)} time="{took:.3f}"'
            if outcome == "passed":
                lines.append(head + " />")
            else:
                tag = "failure" if outcome == "failed" else "skipped"
                lines.append(f"{head}>\n      <{tag}>{escape(clean(text))}</{tag}>\n    </testcase>")
        lines.append("  </testsuite>")
    lines.append("</testsuites>")
    with open(out, "w", encoding="utf-8") as f:
        f.write("\n".join(lines) + "\n")

    say(f"{name}: {len(tests)} tests, {failed} failed, {skipped} skipped, in {time.time() - began:.0f} s on {serial}\n")
    # Preserve the actual outcome (including a skip) in the XML above.
    if expected and observed != [(expected, STARTED), (expected, PASSED)]:
        say(f"{name}: FAILED expected one start and pass for {expected}\n")
        sys.exit(1)
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
