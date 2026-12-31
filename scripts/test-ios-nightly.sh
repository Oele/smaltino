#!/usr/bin/env bash
# Run both iOS scripts in a temporary checkout with local substitutes for the Mac and labs.
set -euo pipefail
scripts=$(dirname "$0")
sandbox=$(mktemp -d)
trap 'rm -rf -- "$sandbox"' EXIT
trap 'echo "iOS nightly fixture failed on line $LINENO" >&2' ERR
fixture_home=$sandbox/home
bin=$fixture_home/.local/bin
mkdir -p "$bin" "$fixture_home/.cargo/git/db/vermiculatum-fixture" "$sandbox/scripts"
cp "$scripts"/{ios,ios-nightly}.sh "$scripts"/ios-rounds.py "$sandbox/scripts/"
cd "$sandbox"
cat > "$bin/git" <<'GIT'
#!/bin/sh
case "$1" in ls-files) echo scripts/ios.sh;; rev-parse) echo test-commit;; esac
GIT

# Freeze the calendar date so that repeat runs are on the same day even at midnight.
cat > "$bin/date" <<'DATE'
#!/bin/sh
if [ "$1" = +%F ]; then echo 2026-12-05; else exec /bin/date "$@"; fi
DATE
# The SSH substitute never executes the command it receives. The filesystem plan says
# which simulator boots, what xcodebuild writes and whether the first attempt needs a retry.
cat > "$bin/ssh" <<'SSH'
#!/usr/bin/env bash
set -eu
command=${!#}
step=plan/first
[ ! -e plan/retried ] || step=plan/retry
server=asaroton
case "$command" in *'smaltino-2'*|*'results-synapse'*) server=synapse;; esac
case "$command" in
    *'&& rm -rf ios/build '*) touch plan/retried ;;
    *'xcodebuild build-for-testing '*)
        if [ -f "$step/build-error" ]; then cat "$step/build-error" >&2; exit 1; fi ;;
    *'simctl'*'bootstatus'*)
        if [ ! -f "$step/$server.log" ]; then
            if [ -f "$step/error" ]; then cat "$step/error" >&2; fi
            exit 1
        fi ;;
    *'xcodebuild test-without-building '*)
        grep -oE 'SmaltinoUITests/[A-Za-z]+' <<< "$command" > "plan/$server.only" || true
        case "$command" in *' -retry-tests-on-failure -test-iterations 2 '*) touch "plan/$server.retried-tests";; esac
        cat "$step/$server.log"
        passed=$(cat "$step/$server.count" 2>/dev/null || echo 1)
        failed=0
        if [ -f "$step/$server.failed" ]; then passed=0; failed=1; fi
        printf '{"finishTime":%s,"totalTestCount":%s,"passedTests":%s,"failedTests":%s}\n' \
            "$(date +%s)" "$((passed + failed))" "$passed" "$failed" > "plan/$server.result"
        exit "$failed" ;;
    *'xcresulttool get test-results summary '*)
        # A numbered round is read before the report. Save the simulated errors for that report.
        case "$command" in
            *"results-$server."*".xcresult"*) cat "plan/$server.result"; exit ;;
        esac
        # A previous attempt's bundle may still be on the Mac.
        touch "$step/$server.queried"
        if [ -f "$step/$server.summary-error-once" ]; then
            cat "$step/$server.summary-error-once" >&2
            rm "$step/$server.summary-error-once"
            exit 64
        fi
        # A successful test driver also checks for an empty suite before reporting.
        if [ -z "${SMALTINO_IOS_NIGHTLY_LOG_PREFIX:-}" ] && [ -f "$step/$server.summary-once" ]; then
            sed "s/@now@/$(date +%s)/" "$step/$server.summary-once"
            rm "$step/$server.summary-once"
            exit 0
        fi
        if [ -f "$step/$server.summary-error" ]; then
            cat "$step/$server.summary-error"
            echo 'Error: missing Info.plist' >&2
            exit 64
        fi
        if [ -f "$step/$server.summary" ]; then sed "s/@now@/$(date +%s)/" "$step/$server.summary"
        else cat "plan/$server.result" 2>/dev/null || echo '{}'; fi ;;
    *'xcresulttool get test-results tests '*)
        touch "$step/$server.tests-queried"
        if [ -f "$step/$server.tests-error" ]; then cat "$step/$server.tests-error" >&2; exit 64; fi
        cat "$step/$server.tests" 2>/dev/null || echo '{"testNodes":[]}' ;;
esac
SSH
for name in scp rsync; do printf '#!/bin/sh\nexit 0\n' > "$bin/$name"; done
chmod +x "$bin"/{date,git,ssh,scp,rsync}
printf '#!/bin/sh\n[ "$1" != url ] || echo http://localhost:8110\n' > scripts/lab.sh
chmod +x scripts/lab.sh
printf 'timing_note() { :; }\n' > scripts/timing.sh
touch Cargo.lock
printf '#!/bin/sh\necho 1401\n' > scripts/mobile-build-number.sh
for service in oauth mas; do printf '#!/bin/sh\necho stopped\n' > scripts/lab-$service.sh; done
chmod +x scripts/mobile-build-number.sh scripts/lab-{oauth,mas}.sh
printf 'import sys\nprint("127.0.0.1:45000", flush=True)\nsys.stdin.read()\n' > scripts/lab-proxy.py
package=ios/Smaltino.xcodeproj/project.xcworkspace/xcshareddata/swiftpm/Package.resolved
mkdir -p "$(dirname "$package")"
touch "$package"
mkdir -p ios/SmaltinoUITests
printf 'final class AbcTests: AppTest {\n    func testOne() {}\n}\n\nclass RoomTest: AppTest {\n}\n' > ios/SmaltinoUITests/Abc.swift
printf 'final class KilnTests: RoomTest {\n    func testOne() {}\n}\n\nfinal class WheelTests: RoomTest {\n    func testOne() {}\n}\n' > ios/SmaltinoUITests/Kiln.swift
out=.lab/ios-nightly
day=$out/2026-12-05
mkdir -p .lab/ios "$out" plan/{first,retry}
echo yesterday > "$out/2026-12-04-asaroton.log"

# (Arguments: more of the environment, as NAME=VALUE.)
run() {
    rm -f plan/{first,retry}/*.queried plan/{first,retry}/*.tests-queried plan/*.retried-tests
    env -i HOME="$fixture_home" PATH=/usr/bin:/bin SMALTINO_MAC=fixture SMALTINO_IOS_TREE= "$@" \
        scripts/ios-nightly.sh > cron-output 2>&1
    [ ! -s cron-output ]
    [ "$(cat "$out/2026-12-04-asaroton.log")" = yesterday ]
    cmp "$out/latest.txt" "$day.txt"
}

# Boot failure before xcodebuild, with one rolling log present and the other missing.
echo stale > .lab/ios/test-asaroton.log
echo 'simulator boot failed' > plan/first/error
run
[ ! -e "$day-asaroton.log" ]
[ ! -e "$day-synapse.log" ]
[ "$(cat .lab/ios/test-asaroton.log)" = stale ]
grep -Fq 'FAILED (exit 1)' "$out/latest.txt"
grep -Fq 'asaroton: no results from tonight' "$out/latest.txt"

# Fresh logs, including empty output from a quiet xcodebuild.
rm plan/first/error
echo current > plan/first/asaroton.log
: > plan/first/synapse.log
run
cmp plan/first/asaroton.log "$day-asaroton.log"
cmp plan/first/synapse.log "$day-synapse.log"
cmp "$day-asaroton.log" .lab/ios/test-asaroton.log
grep -Fq ': clean' "$out/latest.txt"

# Synapse takes every other class a night, and the rest the night after; Asaroton all.
only() { sed 's#.*/##' "plan/$1.only" | paste -sd' '; }
run SMALTINO_IOS_SYNAPSE_HALF=1
[ "$(only asaroton)" = "" ]
[ "$(only synapse)" = "AbcTests WheelTests" ]
grep -Fxq '  (synapse: half 1 of the classes, the rest tomorrow)' "$day.txt"
run SMALTINO_IOS_SYNAPSE_HALF=0
[ "$(only synapse)" = "KilnTests" ]
run SMALTINO_IOS_SYNAPSE_HALF=whole
[ "$(only synapse)" = "" ]
[ "$(grep -c 'synapse: half' "$day.txt")" = 0 ]
run
[ -n "$(only synapse)" ]
grep -Fq ': clean' "$out/latest.txt"

# A failed test run's bundle becomes readable, then acquires its finish time.
# The final counts and method come from the fresh bundle while the run stays red.
touch plan/first/synapse.failed
echo 'Error: summary is not available yet' > plan/first/synapse.summary-error-once
echo '{}' > plan/first/synapse.summary-once
cat > plan/first/synapse.summary <<'JSON'
{"finishTime":@now@,"totalTestCount":259,"passedTests":225,"failedTests":1,"skippedTests":33,
 "testFailures":[{"testIdentifierString":"CallNotificationTests/testARingThatComesWhileTheAppIsNotActiveIsShownAndMissed()"}]}
JSON
run
grep -Fxq 'synapse: 225 passed, 1 failed, 33 skipped' "$day.txt"
grep -Fxq '  failed: CallNotificationTests/testARingThatComesWhileTheAppIsNotActiveIsShownAndMissed()' "$day.txt"
grep -Fq 'FAILED (exit 1)' "$day.txt"
for file in "$day.txt" "$day.log"; do
    grep -Fq 'synapse XCResult summary read 1/3: command exited 64: Error: summary is not available yet' "$file"
    grep -Fq 'synapse XCResult summary read 2/3: missing or invalid finishTime' "$file"
done
rm plan/first/synapse.failed
# An exit of zero from the driver cannot hide a failure in the recovered bundle.
run
grep -Fq 'FAILED (test failures)' "$day.txt"
rm plan/first/synapse.summary

# If the result was initially unknown, a later complete pass may be reported clean.
echo '{"finishTime":@now@,"result":"unknown"}' > plan/first/synapse.summary-once
run
grep -Fq ': clean' "$day.txt"
grep -Fxq 'synapse: 1 passed, 0 failed, 0 skipped' "$day.txt"
grep -Fq 'synapse XCResult summary read 1/3: result is unknown' "$day.txt"

# Xcode can keep an action with an unknown result and no test nodes. Its current
# log has individual outcomes; the list of failing tests can repeat assertions.
cat > plan/first/asaroton.log <<'LOG'
Failing tests:
	FieldsLookTests.testLock()
	FieldsLookTests.testLock()

** TEST EXECUTE FAILED **
Test case 'RoomListTests.testRoom()' passed on 'Clone 1'
Test case 'FieldsLookTests.testLock()' failed on 'Clone 2'
Test case 'AppleTests.testSignIn()' skipped on 'Clone 3'
LOG
touch plan/first/asaroton.failed
echo '{"finishTime":@now@,"result":"unknown","totalTestCount":0}' > plan/first/asaroton.summary
run
grep -Fxq 'asaroton: incomplete XCResult (unknown)' "$out/latest.txt"
grep -Fxq '  test log recorded 1 passed, 1 failed, 1 skipped' "$out/latest.txt"
[ "$(grep -Fxc '  failed: FieldsLookTests.testLock()' "$out/latest.txt")" -eq 1 ]
grep -Fxq 'synapse: 1 passed, 0 failed, 0 skipped' "$out/latest.txt"
grep -Fq 'FAILED (exit 1)' "$out/latest.txt"

# Even a zero exit from the test driver cannot make an unknown report clean.
# No console outcomes can be inferred from a count in an incomplete bundle.
rm plan/first/asaroton.failed
printf 'Failing tests:\n\tRoomListTests.testRoom()\n' > plan/first/asaroton.log
echo '{"finishTime":@now@,"result":"unknown","totalTestCount":1}' > plan/first/asaroton.summary
run
grep -Fq 'FAILED (incomplete test results)' "$out/latest.txt"
grep -Fxq "  no per-test outcomes recorded in this attempt's log" "$out/latest.txt"
grep -Fxq '  failed: RoomListTests.testRoom()' "$out/latest.txt"

# A stale unknown summary cannot use this attempt's log to report a result.
echo '{"finishTime":1,"result":"unknown","totalTestCount":1}' > plan/first/asaroton.summary
run
grep -Fxq 'asaroton: no results from tonight' "$out/latest.txt"
grep -Fq 'FAILED (incomplete test results)' "$out/latest.txt"
if grep -Fq 'RoomListTests.testRoom' "$out/latest.txt"; then exit 1; fi
if grep -Fq 'asaroton XCResult summary read' "$day.log"; then exit 1; fi
rm plan/first/asaroton.summary

# xcresulttool exited 64 on a bundle missing its Info.plist. Count only the
# finished cases in this attempt's log, even if the command produced output.
echo '{"finishTime":1}' > plan/first/asaroton.summary-error
cat > plan/first/asaroton.log <<'LOG'
Test case 'ChatTests.testSend()' passed on 'Clone 1'
Test case 'ChatTests.testPin()' failed on 'Clone 2'
Failing tests:
    ChatTests.testPin()
LOG
run
grep -Fxq 'asaroton: incomplete XCResult (missing or unreadable)' "$out/latest.txt"
grep -Fq 'asaroton XCResult summary read 3/3: command exited 64: Error: missing Info.plist' "$day.txt"
[ "$(grep -c 'asaroton XCResult summary read' "$day.log")" -eq 3 ]
grep -Fxq '  test log recorded 1 passed, 1 failed, 0 skipped' "$out/latest.txt"
[ "$(grep -Fxc '  failed: ChatTests.testPin()' "$out/latest.txt")" -eq 1 ]
grep -Fq 'FAILED (exit 1)' "$out/latest.txt"
rm plan/first/asaroton.summary-error

# A successful query with invalid output and an empty log proves no counts.
echo 'not JSON' > plan/first/asaroton.summary
: > plan/first/asaroton.log
run
grep -Fxq 'asaroton: incomplete XCResult (missing or unreadable)' "$out/latest.txt"
grep -Fq 'asaroton XCResult summary read 3/3: invalid JSON:' "$day.txt"
grep -Fxq "  no per-test outcomes recorded in this attempt's log" "$out/latest.txt"
grep -Fq 'FAILED (incomplete test results)' "$out/latest.txt"
rm plan/first/asaroton.summary

# A same-day repeat reaches only Synapse. Its failing xcodebuild still has a useful log.
rm plan/first/asaroton.log
echo 'test failure' > plan/first/synapse.log
touch plan/first/synapse.failed
run
[ ! -e "$day-asaroton.log" ]
cmp plan/first/synapse.log "$day-synapse.log"

# An xcodebuild failure can produce no console output and still have a result bundle.
: > plan/first/synapse.log
run
cmp plan/first/synapse.log "$day-synapse.log"
[ -f plan/first/synapse.queried ]
grep -Fxq 'synapse: 0 passed, 1 failed, 0 skipped' "$out/latest.txt"
grep -Fq 'FAILED (exit 1)' "$out/latest.txt"

# The diagnostic appended after a zero-test run belongs in both copies.
echo current > plan/first/asaroton.log
rm plan/first/synapse.failed
echo 0 > plan/first/synapse.count
run
grep -Fxq 'ios-synapse: no test ran' "$day-synapse.log"
cmp "$day-synapse.log" .lab/ios/test-synapse.log
grep -Fq 'FAILED (exit 1)' "$out/latest.txt"

# Only the final attempt supplies the archived logs when the module cache is retried.
rm plan/first/synapse.count plan/first/synapse.log
echo 'first attempt' > plan/first/asaroton.log
echo 37 > plan/first/asaroton.count
echo 'has been modified since the module file' > plan/first/error
echo retry > plan/retry/synapse.log
run
[ -f plan/retried ]
[ ! -e "$day-asaroton.log" ]
grep -Fq '"passedTests":37' plan/asaroton.result
grep -Fxq 'asaroton: no results from tonight' "$out/latest.txt"
[ ! -e plan/retry/asaroton.queried ]
cmp plan/retry/synapse.log "$day-synapse.log"
grep -Fxq 'synapse: 1 passed, 0 failed, 0 skipped' "$out/latest.txt"
grep -Fq 'FAILED (exit 1)' "$out/latest.txt"

# The usual module-cache failure is during build-for-testing, before either test log.
rm plan/retried
mv plan/first/error plan/first/build-error
: > plan/retry/asaroton.log
run
[ -f plan/retried ]
cmp plan/retry/asaroton.log "$day-asaroton.log"
cmp plan/retry/synapse.log "$day-synapse.log"
grep -Fq ': clean' "$out/latest.txt"

[ ! -e plan/asaroton.retried-tests ]

# With SMALTINO_IOS_RETRY=1 a failed test runs once more. One that then passed counts as
# passed (Xcode's counts say so already) and has a line of its own with its first failure;
# one that failed again stays failed, and is not flaky.
rm plan/retried plan/first/build-error
rm -r plan/retry
mkdir plan/retry
echo current > plan/first/asaroton.log
echo current > plan/first/synapse.log
cat > plan/first/asaroton.summary <<'JSON'
{"finishTime":@now@,"result":"Passed","totalTestCount":3,"passedTests":3,"failedTests":0,"skippedTests":0,"testFailures":[]}
JSON
# (As Xcode 27.3 keeps them: the runs of a test are its "Repetition" children.)
cat > plan/first/asaroton.tests <<'JSON'
{"testNodes":[{"nodeType":"Test Plan","name":"Smaltino","result":"Passed","children":[
 {"nodeType":"UI test bundle","name":"SmaltinoUITests","result":"Passed","children":[
  {"nodeType":"Test Suite","name":"ChatTests","result":"Passed","children":[
   {"nodeType":"Test Case","name":"testSend()","nodeIdentifier":"ChatTests/testSend()","result":"Passed",
    "details":"Passed after 1 retry","children":[
     {"nodeType":"Repetition","name":"First Run","result":"Failed","children":[
      {"nodeType":"Failure Message","name":"XCTAssertTrue failed - the message\nwas not sent",
       "sourceLocation":{"filePath":"/Users/x/src/smaltino/ios/SmaltinoUITests/ChatTests.swift","lineNumber":42}},
      {"nodeType":"Failure Message","name":"a second failure in the same run"}]},
     {"nodeType":"Repetition","name":"Retry 1","result":"Passed"}]},
   {"nodeType":"Test Case","name":"testPin()","nodeIdentifier":"ChatTests/testPin()","result":"Passed","children":[
     {"nodeType":"Repetition","name":"First Run","result":"Passed"}]},
   {"nodeType":"Test Case","name":"testQuote()","nodeIdentifier":"ChatTests/testQuote()","result":"Passed"}]}]}]}]}
JSON
run SMALTINO_IOS_RETRY=1
[ -f plan/asaroton.retried-tests ]
[ -f plan/synapse.retried-tests ]
grep -Fq ': clean' "$out/latest.txt"
grep -Fxq 'asaroton: 3 passed, 0 failed, 0 skipped' "$out/latest.txt"
grep -Fxq '  flaky: ChatTests/testSend(), first failure: XCTAssertTrue failed - the message was not sent (ChatTests.swift:42)' "$out/latest.txt"
[ "$(grep -c 'flaky' "$out/latest.txt")" -eq 1 ]
grep -Fxq 'synapse: 1 passed, 0 failed, 0 skipped' "$out/latest.txt"
[ -f plan/first/synapse.tests-queried ]

# Without it nothing is run again, and the list of tests is not read.
run
[ ! -e plan/asaroton.retried-tests ]
[ ! -e plan/first/asaroton.tests-queried ]
grep -Fq ': clean' "$out/latest.txt"
if grep -Fq 'flaky' "$out/latest.txt"; then exit 1; fi

# A test that failed on its retry too is a failure, as before, whatever its first run. (Were
# Xcode to list the failed first run of a flaky test among the failures, that is no failure.)
touch plan/first/asaroton.failed
cat > plan/first/asaroton.summary <<'JSON'
{"finishTime":@now@,"result":"Failed","totalTestCount":3,"passedTests":2,"failedTests":1,"skippedTests":0,
 "testFailures":[{"testIdentifierString":"ChatTests/testPin()","failureText":"failed - try 1"},
                  {"testIdentifierString":"ChatTests/testSend()","failureText":"its first run"}]}
JSON
sed -i 's/"nodeIdentifier":"ChatTests\/testPin()","result":"Passed","children":\[/&\
     {"nodeType":"Repetition","name":"Retry 1","result":"Failed"},/; s/"First Run","result":"Passed"/"First Run","result":"Failed"/' \
    plan/first/asaroton.tests
sed -i 's/"nodeIdentifier":"ChatTests\/testPin()","result":"Passed"/"nodeIdentifier":"ChatTests\/testPin()","result":"Failed"/' \
    plan/first/asaroton.tests
[ "$(grep -c '"result":"Failed"' plan/first/asaroton.tests)" -eq 4 ]
run SMALTINO_IOS_RETRY=1
grep -Fq 'FAILED (exit 1)' "$out/latest.txt"
grep -Fxq 'asaroton: 2 passed, 1 failed, 0 skipped' "$out/latest.txt"
[ "$(grep -Fxc '  failed: ChatTests/testPin()' "$out/latest.txt")" -eq 1 ]
if grep -Fq 'failed: ChatTests/testSend()' "$out/latest.txt"; then exit 1; fi
grep -Fxq '  flaky: ChatTests/testSend(), first failure: XCTAssertTrue failed - the message was not sent (ChatTests.swift:42)' "$out/latest.txt"
if grep -Fq 'flaky: ChatTests/testPin()' "$out/latest.txt"; then exit 1; fi
rm plan/first/asaroton.failed

# A list of tests that cannot be read says so; the counts still decide the verdict.
cat > plan/first/asaroton.summary <<'JSON'
{"finishTime":@now@,"result":"Passed","totalTestCount":3,"passedTests":3,"failedTests":0,"skippedTests":0,"testFailures":[]}
JSON
echo 'Error: no tests' > plan/first/asaroton.tests-error
run SMALTINO_IOS_RETRY=1
grep -Fq ': clean' "$out/latest.txt"
grep -Fxq '  flaky: not known (the XCResult'"'"'s list of tests could not be read)' "$out/latest.txt"
grep -Fq 'asaroton XCResult test list read 3/3: command exited 64: Error: no tests' "$day.txt"
rm plan/first/asaroton.tests-error

# An incomplete bundle with retries: each run of a test has a line in the log, and the last
# one is what it came to. Xcode's list of failing tests names the first run of a flaky one.
cat > plan/first/asaroton.log <<'LOG'
Failing tests:
	ChatTests.testPin()
	ChatTests.testPin()
	ChatTests.testSend()

** TEST EXECUTE FAILED **
Test case 'ChatTests.testPin()' failed on 'Clone 1'
Test case 'ChatTests.testPin()' failed on 'Clone 1'
Test case 'ChatTests.testSend()' failed on 'Clone 2'
Test case 'ChatTests.testSend()' passed on 'Clone 2'
Test case 'ChatTests.testQuote()' passed on 'Clone 3'
LOG
touch plan/first/asaroton.failed
echo '{"finishTime":@now@,"result":"unknown","totalTestCount":0}' > plan/first/asaroton.summary
run SMALTINO_IOS_RETRY=1
grep -Fxq 'asaroton: incomplete XCResult (unknown)' "$out/latest.txt"
grep -Fxq '  test log recorded 2 passed, 1 failed, 0 skipped' "$out/latest.txt"
[ "$(grep -Fxc '  failed: ChatTests.testPin()' "$out/latest.txt")" -eq 1 ]
if grep -Fq 'failed: ChatTests.testSend()' "$out/latest.txt"; then exit 1; fi
grep -Fxq '  flaky: ChatTests.testSend(), first failure: not in the log' "$out/latest.txt"
rm plan/first/asaroton.failed plan/first/asaroton.summary plan/first/asaroton.tests

# A retry count that makes no sense, or one beside SMALTINO_IOS_ITERATIONS, stops before the build.
for wrong in 'SMALTINO_IOS_RETRY=x' 'SMALTINO_IOS_RETRY=1 SMALTINO_IOS_ITERATIONS=3'; do
    # shellcheck disable=SC2086
    if env -i HOME="$fixture_home" PATH=/usr/bin:/bin SMALTINO_MAC=fixture SMALTINO_IOS_TREE= SMALTINO_IOS_TEST=ChatTests \
        $wrong scripts/ios.sh test > wrong-output 2>&1; then exit 1; else [ $? -eq 2 ]; fi
    grep -q '^SMALTINO_IOS_RETRY' wrong-output
done
