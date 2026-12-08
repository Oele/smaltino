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
# It prints nothing, so that cron mails nothing: a failure is in latest.txt.
set -uo pipefail
export PATH="$HOME/.local/bin:$HOME/.cargo/bin:/usr/local/bin:/usr/bin:/bin"
cd "$(dirname "$0")/.."

out=.lab/ios-nightly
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
import collections, json, math, re, subprocess, sys, time
server, since, log = sys.argv[1:]
since = float(since)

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

# Give Xcode a moment to finish the bundle. A dated result from another run is final.
cmd = ["timeout", "-k", "2", "20", "scripts/ios.sh", "mac", "xcrun", "xcresulttool",
       "get", "test-results", "summary", "--path", f"ios/build/results-{server}.xcresult"]
for attempt in range(1, 4):
    read = subprocess.run(cmd, capture_output=True, text=True, errors="replace")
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
    if cases:
        counts = collections.Counter(outcome for _, outcome in cases)
        print("  test log recorded {passed} passed, {failed} failed, {skipped} skipped".format_map(counts))
    else:
        print("  no per-test outcomes recorded in this attempt's log")
    failures = [name for name, outcome in cases if outcome == "failed"]
    for block in re.findall(r"^Failing tests:\n((?:[ \t]+[^\n]+\n?)+)", output, re.M):
        failures.extend(line.strip() for line in block.splitlines() if line.strip())
    for name in dict.fromkeys(failures):
        print("  failed: " + name)
    sys.exit(1)
failed = "".join("\n  failed: " + f.get("testIdentifierString", "?") for f in d.get("testFailures", []))
print("%s: %d passed, %d failed, %d skipped%s" % (server, d.get("passedTests", 0),
      d.get("failedTests", 0), d.get("skippedTests", 0), failed))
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
