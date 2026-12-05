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
summary='
import json, sys
server, since = sys.argv[1], float(sys.argv[2])
try:
    d = json.load(sys.stdin)
except ValueError:
    d = {}
if d.get("finishTime", 0) < since:
    print(server + ": no results from tonight")
    sys.exit()
failed = "".join("\n  failed: " + f.get("testIdentifierString", "?") for f in d.get("testFailures", []))
print("%s: %d passed, %d failed, %d skipped%s" % (server, d.get("passedTests", 0),
      d.get("failedTests", 0), d.get("skippedTests", 0), failed))
'
lines=()
for server in asaroton synapse; do
    if [ ! -f "$attempt-$server.log" ]; then
        # A previous invocation on the same day may have reached this server. Even the
        # first attempt of tonight's retry may have left a recent result bundle on the Mac.
        rm -f "$out/$day-$server.log" || exit 1
        lines+=("$server: no results from tonight")
        continue
    fi
    mv "$attempt-$server.log" "$out/$day-$server.log" || exit 1
    lines+=("$(scripts/ios.sh mac xcrun xcresulttool get test-results summary \
        --path "ios/build/results-$server.xcresult" 2> /dev/null \
        | python3 -c "$summary" "$server" "$since")")
done

{
    if [ "$status" -eq 0 ]; then verdict=clean; else verdict="FAILED (exit $status)"; fi
    echo "iOS nightly $day $began-$ended, $commit: $verdict"
    printf '%s\n' "${lines[@]}"
    [ "$status" -eq 0 ] || { echo "last lines of $log:"; tail -5 "$log" | sed 's/^/  /'; }
} > "$out/latest.txt.new" && mv "$out/latest.txt.new" "$out/latest.txt"
cp "$out/latest.txt" "$out/$day.txt"

# A fortnight is kept.
find "$out" -maxdepth 1 -type f -name '20*' -mtime +14 -delete
exit 0
