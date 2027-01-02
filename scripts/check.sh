#!/usr/bin/env bash
# Everything that must be green before a commit: format, lint (native and browser builds), the
# web type check, the Kotlin bindings, and then the core's end-to-end tests and the browser
# tests against each lab homeserver. A test that passes on one server and fails on the other
# is a finding about one of them, so both runs matter. SMALTINO_SKIP_SYNAPSE=1 leaves out
# Synapse (it needs Docker); SMALTINO_CHECK_SERVERS="synapse" names the servers to run against.
#
# Things that do not depend on each other run side by side: the servers, and the core's tests
# beside the browser build. Each of those writes to a log under target/check/; what is shown
# here is one line per result, and the whole log of whatever failed.
#
# A test that fails once does not fail the check yet. Every core test program runs against
# every server, whatever the programs before it did (each also into a log of its own,
# target/check/core-SERVER/PROGRAM.log). Once a server's run is over, each test that failed
# in it runs once more, alone, against the same server: a core test as `PROGRAM TEST --exact`,
# the browser's with Playwright's --last-failed, one at a time (that run's output also in
# target/check/browser-SERVER-retry.log). In the logs, the lines of a second run are headed
# "retry: ". A test that passes the second time is listed in the summary as "flaky (passed on
# retry)", never left out; one that fails twice fails the check, and the summary names it
# (and, for the core's, its program: "lab › its_name"). A program that hangs (stopped after
# half an hour) or dies is not run again, and fails the check; so do more than ten failed
# tests in one program or one browser run: that is no flake.
set -euo pipefail
# Only restart_tests may enable the browser test that restarts a server.
unset SMALTINO_LAB_RESTARTS
cd "$(dirname "$0")/.."
root=$PWD
# How long this run took goes into .lab/rounds.log.
. scripts/timing.sh
declare -A running=()
vite=
finish_check() {
    local status=$? pid
    # The browser build can fail while core tests are still using the lab.
    for pid in "${running[@]}"; do wait "$pid" || true; done
    # Vite may have exited while the tests were running.
    if [[ -n $vite ]] && grep -Fxq "$vite" <<< "$(jobs -pr; jobs -ps)"; then
        kill "$vite" 2> /dev/null || true
    fi
    timing_note "$status"
}
trap finish_check EXIT
logs=target/check
rm -rf "$logs"
mkdir -p "$logs"
# How many failed tests of one test program, or of one browser run, are run again at most.
retry_at_most=10

servers=(asaroton)
[ -n "${SMALTINO_SKIP_SYNAPSE:-}" ] || servers+=(synapse)
# Or the servers named, for one after the other on a machine that both at once make too hot.
[ -z "${SMALTINO_CHECK_SERVERS:-}" ] || read -r -a servers <<< "$SMALTINO_CHECK_SERVERS"
# A second job under the same name would hide the first job's exit status.
if (( ! ${#servers[@]} )); then echo 'no check servers selected' >&2; exit 2; fi
declare -A selected=()
for server in "${servers[@]}"; do
    if [[ -n ${selected[$server]:-} ]]; then echo "duplicate check server: $server" >&2; exit 2; fi
    selected[$server]=1
    # Even a single selected server shares this run with the restarts fixture.
    if [[ -n ${LAB_PORT:-} && $server != restarts ]]; then
        echo "LAB_PORT would give $server and restarts the same port. Unset LAB_PORT or select only restarts." >&2
        exit 2
    fi
done
start_lab() {
    if [ "$1" = restarts ]; then
        mkdir -p .lab
        LAB_SERVER=restarts flock -o .lab/test-android-restarts.lock scripts/lab.sh start > /dev/null
    else
        LAB_SERVER=$1 scripts/lab.sh start > /dev/null
    fi
}
for server in "${servers[@]}"; do
    start_lab "$server"
done
# This server has its own calls, separate from the primary labs.
start_lab restarts
# And the third one, where sign-ins are an authentication service's (scripts/lab-mas.sh):
# for the tests of signing in at a server's own page. It is the same for every run of
# the core's tests; among the browser's runs the first one has it.
scripts/lab-mas.sh start > /dev/null
SMALTINO_MAS_URL=$(scripts/lab-mas.sh url)
SMALTINO_SSO_URL=$(scripts/lab-mas.sh sso-url)
export SMALTINO_MAS_URL SMALTINO_SSO_URL
# And the fourth, an asaroton with its own OAuth 2.0 server (scripts/lab-oauth.sh): for
# signing in with a QR code. Only the first server's runs have it, the core's and the
# browser's: the tests are the same whichever server the others are against.
scripts/lab-oauth.sh start > /dev/null
SMALTINO_OAUTH_LAB_URL=$(scripts/lab-oauth.sh url)
export SMALTINO_OAUTH_LAB_URL

# Runs "$@" with the environment of one lab server.
# Hold the same lock as the mobile runners until the command and its
# retries finish. A restarted server must never inherit the lock.
against() {
    if [ "$1" != restarts ]; then
        on_lab "$@"
        return
    fi
    (
        exec 8> .lab/test-android-restarts.lock || exit 1
        flock 8 || exit 1
        on_lab "$@" 8>&-
    )
}
on_lab() {
    local server=$1
    shift
    local -x LAB_SERVER="$server" SMALTINO_LAB_URL SMALTINO_KNOWN_ISSUES SMALTINO_LAB_MAIL
    # Another caller may have restarted this fixture since the early check.
    if [ "$server" = restarts ]; then
        scripts/lab.sh start > /dev/null || return $?
    fi
    SMALTINO_LAB_URL=$(scripts/lab.sh url) || return $?
    SMALTINO_KNOWN_ISSUES=$(scripts/lab.sh --expect-url "$SMALTINO_LAB_URL" issues) || return $?
    SMALTINO_LAB_MAIL=$(scripts/lab.sh --expect-url "$SMALTINO_LAB_URL" mail) || return $?
    "$@"
}

# Every text the clients show has its Dutch and its Spanish (and so has every entry of what
# changed, docs/changes).
scripts/check-i18n.py
# What changed, as the release scripts read it (scripts/changes.py): the build each entry
# first came in, version.json and TestFlight's What to Test. Needs no server.
scripts/test-changes.py
# Publishing the Android app's website build, on the site and as a GitHub release, with
# stand-ins for all it calls: nothing is built or sent. Needs no server.
scripts/test-publish-android.py
# No file of the three apps gains a spacing or a corner off the design system's scale.
scripts/check-design.py
# No screen of the Android app has a loop that stops it (Compose and a way out in the loop's line).
scripts/check-compose.py
# Every theme's words and edges stand out from their grounds (scripts/make-theme.sh made them so).
scripts/check-theme.py
# The page at links.smaltino.org reads a link to a room as the apps do (deploy/sign-in-links).
node --test scripts/test-links-page.cjs
# The web app's second address, and the script that puts it on the host.
python3 -I scripts/test-install-app-site.py
# No two lab tests of one test program make the same user name (the run's letters are the
# program's, so the second is refused).
scripts/check-test-names.py
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
# The two sets of bindings offer the same calls, and the feature table answers for both clients.
scripts/check-bindings.py
# The push gateway, against its stand-in for Google: needs no server.
cargo test -q -p smaltino-push
# A recording of Apple's made into a voice message: needs no server either.
cargo test -q -p smaltino-sound

# The core's tests: built once, then run against every server at the same time, in the
# background. Cargo names each test program in a line "Executable ... (path)". With them
# goes the test of smaltino-notify, the way into the core of iOS's extension for
# notifications (only what is in its library: built as a test, it links nothing else).
mapfile -t programs < <({ cargo test -p smaltino-core --no-run 2>&1
                          cargo test -p smaltino-notify --lib --no-run 2>&1; } \
    | tee "$logs/build-tests.log" | sed -n 's/^ *Executable .*(\(.*\))$/\1/p')
[ "${#programs[@]}" -gt 0 ] && [[ "${programs[*]}" == *smaltino_notify* ]] \
    || { cat "$logs/build-tests.log" >&2; exit 1; }
core_tests() {
    # Each test opens several clients, with their own databases and sockets. A user
    # service's default of 1024 descriptors can run out partway through the suite.
    # Only the background process running these tests needs the higher limit.
    ulimit -Sn "$(ulimit -Hn)" || return 1
    cd crates/smaltino-core # where cargo runs them from
    # The lab's Synapse kept its data in SQLite once, which takes one writer at a time: a
    # room creation took 5 to 30 seconds with every test creating its rooms in the same
    # moment, and the tests had to be held back to a few at a time. On PostgreSQL (see
    # scripts/lab.sh) all of them pass with sixteen at once; the number can still be set.
    [ "$1" != synapse ] || [ -z "${SMALTINO_SYNAPSE_TEST_THREADS:-}" ] || export RUST_TEST_THREADS="$SMALTINO_SYNAPSE_TEST_THREADS"
    [ "$1" = "${servers[0]}" ] || unset SMALTINO_OAUTH_LAB_URL
    # A program that hangs is stopped after half an hour: on 28 November one test waited
    # ninety minutes on asaroton and held up every other run behind the heavy-test lock.
    local limit=${SMALTINO_CORE_PROGRAM_TIMEOUT:-1800} own=$root/$logs/core-$1
    local program name status tests test entry again=() flaky=() failed=()
    mkdir -p "$own"
    for program in "${programs[@]}"; do
        name=${program##*/} # target/debug/deps/lab-0123456789abcdef: lab
        name=${name%-*}
        # With what passing tests printed, for the lines that start with "NOTED:". Into the
        # program's own log as well, which its failed tests are read from.
        timeout --kill-after=30 "$limit" "$root/$program" --show-output 2>&1 | tee "$own/$name.log"
        status=${PIPESTATUS[0]}
        tests=$(sed -n 's/^test \(.*\) \.\.\. FAILED$/\1/p' "$own/$name.log" | paste -sd ' ')
        if [ "$status" -eq 0 ]; then
            continue
        elif [ "$status" -eq 101 ] && [ -n "$tests" ] && [ "$(wc -w <<< "$tests")" -le "$retry_at_most" ]; then
            for test in $tests; do again+=("$name $program $test"); done
        elif [ "$status" -eq 124 ] || [ "$status" -eq 137 ]; then
            failed+=("$name (stopped after $limit s)${tests:+; failed before that: $tests}")
        else
            failed+=("$name (exit $status)${tests:+: $tests}")
        fi
    done
    # Then each test that failed, once more and alone.
    for entry in "${again[@]}"; do
        read -r name program test <<< "$entry"
        echo "=== $name › $test failed; once more, alone:"
        timeout --kill-after=30 "$limit" "$root/$program" "$test" --exact --show-output 2>&1 \
            | tee -a "$own/$name.log" | sed -u 's/^/retry: /'
        if [ "${PIPESTATUS[0]}" -eq 0 ]; then
            flaky+=("$name › $test")
        else
            failed+=("$name › $test (twice)")
        fi
    done
    # The lines for the summary.
    for test in "${flaky[@]}"; do echo "check.sh: flaky (passed on retry): $test"; done
    for test in "${failed[@]}"; do echo "check.sh: FAILED: $test"; done
    [ "${#failed[@]}" -eq 0 ]
}
for server in "${servers[@]}"; do
    # The mark at the end says that this server is done with the core's tests, passed or not.
    # (By its full path: the tests run from another folder.)
    (against "$server" core_tests "$server" && result=0 || result=$?
     : > "$root/$logs/core-$server.done"; exit "$result") \
        > "$logs/core-$server.log" 2>&1 &
    running[core-$server]=$!
done

# Meanwhile: the browser build and what else needs compiling.
cargo clippy -p smaltino-web --target wasm32-unknown-unknown -- -D warnings
scripts/build-web.sh
git diff --exit-code --stat -- web/src/core/generated \
    || { echo "generated TypeScript definitions were out of date; commit the update" >&2; exit 1; }
(cd web && pnpm typecheck)

# The Kotlin bindings must generate; no Android app is built from them yet.
scripts/build-bindings.sh
# The bindings' own tests (that every async call runs in the core's runtime): no server, and
# here, after the build above, only their test program is left to compile.
cargo test -q -p smaltino-ffi

# The browser tests: one development server for all of them, and every lab server's run
# beside the others, each with its own folder for traces and screenshots.
port=$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')
# (A draft left alone is passed over by a reload after two minutes; the tests wait four seconds.)
# (Map tiles from the development server itself: tests never ask OpenStreetMap, whose
# rules forbid tiles fetched by machines.)
(cd web && VITE_SMALTINO_VERSION=test-built VITE_SMALTINO_DRAFT_RESTS_AFTER=4000 \
    VITE_SMALTINO_MAP_TILES='/apple-touch-icon.png?z={z}&x={x}&y={y}' exec pnpm exec vite --port "$port" --strictPort) > "$logs/vite.log" 2>&1 &
vite=$!
for _ in $(seq 150); do
    curl -fsS "http://localhost:$port/" > /dev/null 2>&1 && break
    kill -0 "$vite" 2> /dev/null || { vite=; cat "$logs/vite.log" >&2; exit 1; }
    python3 -c 'import time; time.sleep(0.2)'
done
# Playwright with "$@", traces and screenshots in test-results/$1. Then the tests that failed
# once more, one at a time, against the same server, into test-results/$1-retry.
playwright_tests() {
    local out=test-results/$1 retry_log=$root/$logs/browser-$1-retry.log count status
    shift
    rm -f "$out/.last-run.json" # (one left by an earlier run would name its failures)
    SMALTINO_WEB_URL="http://localhost:$port" pnpm exec playwright test --output "$out" "$@" \
        && return 0 || status=$?
    # Those that failed (or did not run), as Playwright noted them for --last-failed.
    count=$(node -p "require('./$out/.last-run.json').failedTests.length" 2> /dev/null) || count=0
    if [ "$count" -eq 0 ]; then
        echo "check.sh: FAILED: the run itself (exit $status), with no failed test to run again"
        return 1
    elif [ "$count" -gt "$retry_at_most" ]; then
        echo "check.sh: FAILED: $count tests, too many to run again (named above)"
        return 1
    fi
    echo "=== $count failed; once more, one at a time:"
    SMALTINO_WEB_URL="http://localhost:$port" pnpm exec playwright test --output "$out-retry" "$@" \
        --last-failed --last-failed-file "$out/.last-run.json" --workers 1 > "$retry_log" 2>&1 \
        && status=0 || status=$?
    sed 's/^/retry: /' "$retry_log"
    # The lines for the summary, from each test's line: "  ✓  2 [chromium] › e2e/chat.spec.ts:411:1
    # › its title (3.0s)" (or ✘).
    sed -n 's/^ *✓ *[0-9]* \(.*\) ([^()]*)$/check.sh: flaky (passed on retry): \1/p' "$retry_log"
    sed -n 's/^ *✘ *[0-9]* \(.*\) ([^()]*)$/check.sh: FAILED: \1 (twice)/p' "$retry_log"
    [ "$status" -eq 0 ] || grep -q '^ *✘' "$retry_log" \
        || echo "check.sh: FAILED: the second run itself (exit $status)"
    return "$status"
}
browser_tests() {
    cd web
    [ "$1" = "${servers[0]}" ] || unset SMALTINO_MAS_URL SMALTINO_SSO_URL SMALTINO_OAUTH_LAB_URL
    # The screens are looked over for accessibility once, against the first server.
    [ "$1" != "${servers[0]}" ] || export A11Y=1
    playwright_tests "$2"
}
start_browser() {
    local server=$1 group=$1
    # Keep an explicit regular run on restarts separate from @lab-restart.
    if [ "$server" = restarts ]; then group=restarts-regular; fi
    (
        if [[ $server == synapse && ! -f $logs/core-synapse.done ]]; then
            echo 'check.sh: FAILED: core job exited without recording completion'
            exit 1
        fi
        against "$server" browser_tests "$server" "$group"
    ) > "$logs/browser-$group.log" 2>&1 &
    running[browser-$group]=$!
}
for server in "${servers[@]}"; do
    if [ "$server" != synapse ]; then start_browser "$server"; fi
done
# The browser tests that take a homeserver, and the SFU inside it, down and up again in the
# middle of a call: against the lab's server for that (scripts/lab.sh, "restarts"), one
# after another, beside everything else. (They ran last and alone while they shared the
# lab asaroton with the other tests, whose calls they cut.) A failed one runs once more, as
# every browser test does: beside the rest of the check the media came back later than the
# test waits for (twice on the night of 25 November, each time passing alone right after, six
# out of six).
restart_tests() {
    cd web
    SMALTINO_LAB_RESTARTS=restarts playwright_tests restarts --grep @lab-restart --workers 1
}
(against restarts restart_tests) > "$logs/browser-restarts.log" 2>&1 &
running[browser-restarts]=$!

# Synapse gets one kind of test at a time. Wait for its core job only
# after starting the other browsers. Polling a file would hang if the
# job died before writing it.
if [[ -n ${selected[synapse]:-} ]]; then
    synapse_status=0
    wait "${running[core-synapse]}" || synapse_status=$?
    start_browser synapse
fi

job_result() {
    if [ "$1" = core-synapse ]; then return "$synapse_status"; fi
    wait "${running[$1]}"
}
failed=()
for name in $(printf '%s\n' "${!running[@]}" | sort); do
    status=0
    job_result "$name" || status=$?
    unset 'running[$name]'
    # A failed redirection may leave no log. Still collect every other job.
    details=
    if [[ -f $logs/$name.log ]]; then
        details=$(sed -n "s/^check\.sh: /$name: /p" "$logs/$name.log") || status=1
    else
        status=1
    fi
    if [ "$status" -eq 0 ]; then
        # The line that sums it up: "test result: ok. 10 passed" or "8 passed (17.3s)" (of the
        # first run: a second run's lines are headed "retry: "). None when every test of the
        # first run failed, as the restarts suite's one can: then they all passed the second time.
        summary=$(grep -E '^test result: ok\. [1-9]|^ +[0-9]+ passed' "$logs/$name.log" | tail -1 | sed 's/^ *//' || true)
        printf '%-18s %s\n' "$name" "${summary:-passed on retry}"
    else
        printf '%-18s %s\n' "$name" FAILED
        failed+=("$name")
    fi
    if [[ -n $details ]]; then printf '%s\n' "$details"; fi
done
# What a test met that it does not judge but wants seen.
grep -H '^NOTED:' "$logs"/core-*.log 2> /dev/null | sed "s|^$logs/||; s|\.log:| |" | cut -c1-400 || true
for name in "${failed[@]}"; do
    echo "=== $name FAILED; its log, $logs/$name.log, without the development server's chatter:"
    if [[ -f $logs/$name.log ]]; then
        sed '/^\[WebServer\]/d; /^$/d' "$logs/$name.log" | tail -150 || true
    else
        echo "$name: no log available"
    fi
done
[ "${#failed[@]}" -eq 0 ]
