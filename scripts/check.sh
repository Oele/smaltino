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
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD
# How long this run took goes into .lab/rounds.log.
. scripts/timing.sh
trap 'timing_note $?' EXIT
logs=target/check
rm -rf "$logs"
mkdir -p "$logs"

servers=(asaroton)
[ -n "${SMALTINO_SKIP_SYNAPSE:-}" ] || servers+=(synapse)
# Or the servers named, for one after the other on a machine that both at once make too hot.
[ -z "${SMALTINO_CHECK_SERVERS:-}" ] || read -r -a servers <<< "$SMALTINO_CHECK_SERVERS"
for server in "${servers[@]}"; do
    LAB_SERVER=$server scripts/lab.sh start > /dev/null
done
# And an asaroton of their own for the tests that take the homeserver down in the middle of
# a call: there they cut nobody else's calls, and run beside the rest.
LAB_SERVER=restarts scripts/lab.sh start > /dev/null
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
against() {
    local server=$1
    shift
    SMALTINO_LAB_URL=$(LAB_SERVER=$server scripts/lab.sh url) \
    SMALTINO_KNOWN_ISSUES=$(LAB_SERVER=$server scripts/lab.sh issues) \
    SMALTINO_LAB_MAIL=$(LAB_SERVER=$server scripts/lab.sh mail) \
        "$@"
}

# Every text the clients show has its Dutch and its Spanish.
scripts/check-i18n.py
# No file of the three apps gains a spacing or a corner off the design system's scale.
scripts/check-design.py
# Every theme's words and edges stand out from their grounds (scripts/make-theme.sh made them so).
scripts/check-theme.py
# The page at links.smaltino.org reads a link to a room as the apps do (deploy/sign-in-links).
node --test scripts/test-links-page.cjs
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
    for program in "${programs[@]}"; do
        # With what passing tests printed, for the lines that start with "NOTED:". A program
        # that hangs is stopped after half an hour: on 28 November one test waited ninety
        # minutes on asaroton and held up every other run behind the heavy-test lock.
        timeout --kill-after=30 "${SMALTINO_CORE_PROGRAM_TIMEOUT:-1800}" "$root/$program" --show-output || return 1
    done
}
declare -A running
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
(cd web && pnpm install --frozen-lockfile && pnpm typecheck)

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
trap 'status=$?; kill "$vite" 2> /dev/null || true; timing_note "$status"' EXIT
for _ in $(seq 150); do
    curl -fsS "http://localhost:$port/" > /dev/null 2>&1 && break
    kill -0 "$vite" 2> /dev/null || { cat "$logs/vite.log" >&2; exit 1; }
    python3 -c 'import time; time.sleep(0.2)'
done
browser_tests() {
    # Synapse gets one kind of test at a time: with the core's tests and the browser's
    # at it together, its SQLite could take nine seconds to register a user.
    while [ "$1" = synapse ] && [ ! -e "$root/$logs/core-$1.done" ]; do
        python3 -c 'import time; time.sleep(0.5)'
    done
    cd web
    [ "$1" = "${servers[0]}" ] || unset SMALTINO_MAS_URL SMALTINO_SSO_URL SMALTINO_OAUTH_LAB_URL
    # The screens are looked over for accessibility once, against the first server.
    [ "$1" != "${servers[0]}" ] || export A11Y=1
    SMALTINO_WEB_URL="http://localhost:$port" pnpm exec playwright test --output "test-results/$1"
}
for server in "${servers[@]}"; do
    against "$server" browser_tests "$server" > "$logs/browser-$server.log" 2>&1 &
    running[browser-$server]=$!
done
# The browser tests that take a homeserver, and the SFU inside it, down and up again in the
# middle of a call: against the lab's server for that (scripts/lab.sh, "restarts"), one
# after another, beside everything else. (They ran last and alone while they shared the
# lab asaroton with the other tests, whose calls they cut.) Once more if one fails: beside the
# rest of the check the media came back later than the test waits for (twice on the night of
# 25 November, each time passing alone right after, six out of six); a pass the second time is
# said below as flaky, and two failures in a row still fail the check.
restart_tests() {
    cd web
    SMALTINO_LAB_RESTARTS=restarts SMALTINO_WEB_URL="http://localhost:$port" \
        pnpm exec playwright test --grep @lab-restart --workers 1 --retries 1 --output test-results/restarts
}
(against restarts restart_tests) > "$logs/browser-restarts.log" 2>&1 &
running[browser-restarts]=$!

failed=()
for name in $(printf '%s\n' "${!running[@]}" | sort); do
    if wait "${running[$name]}"; then
        # The line that sums it up: "test result: ok. 10 passed" or "8 passed (17.3s)".
        printf '%-18s %s\n' "$name" "$(grep -E 'test result: ok\. [1-9]|^ +[0-9]+ passed' "$logs/$name.log" | tail -1 | sed 's/^ *//')"
        # (Passed only the second time: seen, not hidden.)
        grep -E '^ +[0-9]+ flaky' "$logs/$name.log" | sed "s/^ */$name: /" || true
    else
        failed+=("$name")
    fi
done
# What a test met that it does not judge but wants seen.
grep -H '^NOTED:' "$logs"/core-*.log 2> /dev/null | sed "s|^$logs/||; s|\.log:| |" | cut -c1-400 || true
for name in "${failed[@]}"; do
    echo "=== $name FAILED; its log, $logs/$name.log, without the development server's chatter:"
    grep -v '^\[WebServer\]' "$logs/$name.log" | grep -v '^$' | tail -150
done
[ "${#failed[@]}" -eq 0 ]
