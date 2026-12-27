#!/usr/bin/env bash
# The whole iOS suite, against both lab servers, suitable for a nightly cron job.
#
# By day an iOS change goes to TestFlight once the test classes it touches pass on both lab
# servers (at least ChatTests, plus the classes nearest the change); the whole suite, an hour
# or more on the shared Mac, runs here at night instead. What it
# found is read with the soak's report in the morning:
#
#   .lab/ios-nightly/latest.txt        one line per server, and the tests that failed
#   .lab/ios-nightly/DATE.log          what scripts/ios.sh said
#   .lab/ios-nightly/DATE-SERVER.log   what xcodebuild said if the final attempt reached that server
#
# With SMALTINO_IOS_RETRY=N (scripts/ios.sh) a test that failed is run again, up to N times: one
# that then passed counts as passed on its server's line, and has a line of its own beneath,
# "  flaky: Class/test(), first failure: MESSAGE (File.swift:LINE)", so that a test that fails
# now and then does not turn the night red and is still seen.
# Synapse runs half of the classes a night, every other one, and the rest the night after: both
# servers whole took from 00:50 until half past six in December 2026, into the work of the
# morning. SMALTINO_IOS_SYNAPSE_HALF=0 or 1 says which half, "whole" all of them.
# SMALTINO_IOS_NIGHTLY_DIR=DIR writes all of the above to DIR instead (a trial run beside the
# real nightly; with SMALTINO_IOS_TEST, for example).
#
# It prints nothing, so that cron mails nothing: a failure is in latest.txt.
set -uo pipefail
export PATH="$HOME/.local/bin:$HOME/.cargo/bin:/usr/local/bin:/usr/bin:/bin"
cd "$(dirname "$0")/.."

out=${SMALTINO_IOS_NIGHTLY_DIR:-.lab/ios-nightly}
mkdir -p "$out"
exec 9> "$out/lock"
flock -n 9 || exit 0
day=$(date +%F)
log="$out/$day.log"
began=$(date +%H:%M)
since=$(date +%s)
commit=$(git rev-parse --short HEAD)
# (The suite runs what is in the checkout, committed or not: say when that is not HEAD.)
[ -z "$(git status --porcelain -- ios crates)" ] || commit="$commit with changes not committed"

half=${SMALTINO_IOS_SYNAPSE_HALF:-$(( since / 86400 % 2 ))}
[ "$half" != whole ] || half=
export SMALTINO_IOS_SYNAPSE_HALF=$half

# Only the xcodebuild invocations reached by this attempt write here. The rolling
# .lab/ios/test-SERVER.log files may belong to another night or a daytime run.
scratch=$(mktemp -d "$out/.logs.XXXXXXXX") || exit 1
trap 'rm -rf -- "$scratch"' EXIT
attempt="$scratch/first"
SMALTINO_IOS_NIGHTLY_LOG_PREFIX="$attempt" scripts/ios.sh test > "$log" 2>&1
status=$?
# Xcode's module cache on the Mac can go stale ("… has been modified since the module file
# … was built", seen 3 December 2026 after a day of builds in this copy): the build fails
# before any test. Built again from nothing, once, it passes.
if [ "$status" -ne 0 ] && grep -q 'has been modified since the module file' "$log"; then
    echo "the Mac's module cache was stale: ios/build removed, the suite started again" >> "$log"
    scripts/ios.sh mac rm -rf ios/build >> "$log" 2>&1
    attempt="$scratch/retry"
    SMALTINO_IOS_NIGHTLY_LOG_PREFIX="$attempt" scripts/ios.sh test >> "$log" 2>&1
    status=$?
fi
ended=$(date +%H:%M)

# One line for a server's run, from the results Xcode kept on the Mac: none when they are
# older than this run (it stopped before that server's tests began).
summary=$(cat <<'PY'
import collections, json, math, os, re, subprocess, sys, time
server, since, log = sys.argv[1:]
since = float(since)
# With SMALTINO_IOS_RETRY (scripts/ios.sh) a test that failed ran again: Xcode counts one that
# then passed as passed. It is still listed, as flaky, with what failed the first time.
retry = os.environ.get("SMALTINO_IOS_RETRY", "") not in ("", "0")

def short(text, most=300):
    text = " ".join(str(text).split())
    return text if len(text) <= most else text[:most - 3] + "..."

def parse_summary(read):
    if read.returncode:
        reason = "timed out after 20s" if read.returncode == 124 else f"command exited {read.returncode}"
        return None, reason
    try:
        d = json.loads(read.stdout)
    except ValueError as error:
        return None, f"invalid JSON: {error}"
    finished = d.get("finishTime") if isinstance(d, dict) else None
    if type(finished) not in (int, float) or not math.isfinite(finished):
        return None, "missing or invalid finishTime"
    if finished >= since and d.get("result") == "unknown":
        return d, "result is unknown"
    return d, None

def xcresult(what, seconds):
    cmd = ["timeout", "-k", "2", str(seconds), "scripts/ios.sh", "mac", "xcrun", "xcresulttool",
           "get", "test-results", what, "--path", f"ios/build/results-{server}.xcresult"]
    return subprocess.run(cmd, capture_output=True, text=True, errors="replace")

# The tests that passed only on a retry, from the bundle's tree of tests: each with the first
# message of its first run that failed. None when the tree cannot be read.
def flaky_tests():
    def below(node, kind):
        for child in node.get("children", []):
            if child.get("nodeType") == kind:
                yield child
            yield from below(child, kind)
    def first_failure(run):
        for message in below(run, "Failure Message"):
            where = message.get("sourceLocation") or {}
            place = os.path.basename(str(where.get("filePath", "")))
            if place and where.get("lineNumber"):
                place += ":%s" % where["lineNumber"]
            return short(message.get("name", "")) + (" (%s)" % place if place else "")
        return "no message recorded"
    def cases(node):
        if node.get("nodeType") == "Test Case":
            yield node
        else:
            for child in node.get("children", []):
                yield from cases(child)
    for attempt in range(1, 4):
        read = xcresult("tests", 60)
        try:
            if read.returncode:
                raise ValueError("timed out after 60s" if read.returncode == 124 else f"command exited {read.returncode}")
            tree = json.loads(read.stdout)
            found = []
            for node in (case for top in tree["testNodes"] for case in cases(top)):
                failed = [run for run in below(node, "Repetition") if run.get("result") == "Failed"]
                if node.get("result") == "Passed" and failed:
                    found.append((node.get("nodeIdentifier") or node.get("name", "?"), first_failure(failed[0])))
            return found
        except (ValueError, KeyError, TypeError, AttributeError) as error:
            detail = " ".join(read.stderr.split())[:300]
            print(f"{server} XCResult test list read {attempt}/3: {error}" + (": " + detail if detail else ""),
                  file=sys.stderr)
            if attempt < 3:
                time.sleep(2)
    return None

# Give Xcode a moment to finish the bundle. A dated result from another run is final.
for attempt in range(1, 4):
    read = xcresult("summary", 20)
    d, reason = parse_summary(read)
    if reason is None:
        break
    detail = " ".join(read.stderr.split())[:300]
    if detail:
        reason += ": " + detail
    print(f"{server} XCResult summary read {attempt}/3: {reason}", file=sys.stderr)
    if attempt < 3:
        time.sleep(2)
if d is not None and d["finishTime"] < since:
    print(server + ": no results from tonight")
    sys.exit(1)
if reason is not None:
    incomplete = "unknown" if d is not None else "missing or unreadable"
    print(f"{server}: incomplete XCResult ({incomplete})")
    with open(log, errors="replace") as stream:
        output = stream.read()
    cases = re.findall(r"^Test [Cc]ase '([^'\n]+)' (passed|failed|skipped)\b", output, re.M)
    flaky = {}
    if retry:
        # Each run of a test has a line: the last one is what the test came to.
        final = {}
        for name, outcome in cases:
            if outcome == "passed" and final.get(name) == "failed":
                flaky[name] = True
            final[name] = outcome
        cases = list(final.items())
    if cases:
        counts = collections.Counter(outcome for _, outcome in cases)
        print("  test log recorded {passed} passed, {failed} failed, {skipped} skipped".format_map(counts))
    else:
        print("  no per-test outcomes recorded in this attempt's log")
    failures = [name for name, outcome in cases if outcome == "failed"]
    for block in re.findall(r"^Failing tests:\n((?:[ \t]+[^\n]+\n?)+)", output, re.M):
        # (With retries this also names the runs that failed before a retry passed.)
        failures.extend(line.strip() for line in block.splitlines() if line.strip() and line.strip() not in flaky)
    for name in dict.fromkeys(failures):
        print("  failed: " + name)
    for name in flaky:
        print("  flaky: %s, first failure: not in the log" % name)
    sys.exit(1)
flaky = flaky_tests() if retry else []
passed_late = {name for name, _ in flaky or []}
failed = "".join("\n  failed: " + f.get("testIdentifierString", "?") for f in d.get("testFailures", [])
                 if f.get("testIdentifierString") not in passed_late)
print("%s: %d passed, %d failed, %d skipped%s" % (server, d.get("passedTests", 0),
      d.get("failedTests", 0), d.get("skippedTests", 0), failed))
if flaky is None:
    print("  flaky: not known (the XCResult's list of tests could not be read)")
for name, failure in flaky or []:
    print("  flaky: %s, first failure: %s" % (name, failure))
if d.get("failedTests", 0):
    sys.exit(2)
PY
)
lines=()
incomplete=0
test_failures=0
for server in asaroton synapse; do
    if [ ! -f "$attempt-$server.log" ]; then
        # A previous invocation on the same day may have reached this server. Even the
        # first attempt of tonight's retry may have left a recent result bundle on the Mac.
        rm -f "$out/$day-$server.log" || exit 1
        lines+=("$server: no results from tonight")
        incomplete=1
        continue
    fi
    mv "$attempt-$server.log" "$out/$day-$server.log" || exit 1
    diagnostics="$scratch/$server-summary.log"
    line=$(python3 -c "$summary" "$server" "$since" "$out/$day-$server.log" 2> "$diagnostics")
    case $? in
        0) ;;
        2) test_failures=1 ;;
        *) incomplete=1 ;;
    esac
    lines+=("$line")
    if [ -s "$diagnostics" ]; then
        lines+=("$(sed 's/^/  /' "$diagnostics")")
    fi
done

{
    if [ "$status" -ne 0 ]; then verdict="FAILED (exit $status)"
    elif [ "$incomplete" -ne 0 ]; then verdict="FAILED (incomplete test results)"
    elif [ "$test_failures" -ne 0 ]; then verdict="FAILED (test failures)"
    else verdict=clean; fi
    echo "iOS nightly $day $began-$ended, $commit: $verdict"
    printf '%s\n' "${lines[@]}"
    # (Tests that a round took with it have no line of their own above.)
    grep -hE "^ios-[a-z]+: (round [0-9]+ of [0-9]+ left no results|the rounds' results)" "$log" || true
    [ -z "$half" ] || echo "  (synapse: half $half of the classes, the rest tomorrow)"
    [ "$status" -eq 0 ] || { echo "last lines of $log:"; tail -5 "$log" | sed 's/^/  /'; }
} > "$out/latest.txt.new" && mv "$out/latest.txt.new" "$out/latest.txt"
cp "$out/latest.txt" "$out/$day.txt"
# Preserve the runner's last lines above before adding the result reader's diagnostics.
for diagnostics in "$scratch"/*-summary.log; do
    [ ! -s "$diagnostics" ] || cat "$diagnostics" >> "$log"
done

# A fortnight is kept.
find "$out" -maxdepth 1 -type f -name '20*' -mtime +14 -delete
exit 0
