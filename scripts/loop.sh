#!/usr/bin/env bash
# Runs the tests many times over on a frozen copy, against asaroton, or against every lab
# server named in SMALTINO_LOOP_SERVERS ("asaroton synapse") at once.
#
#   scripts/loop.sh core [PASSES]                          default 40
#   scripts/loop.sh browser [PASSES]                       default 6
#   scripts/loop.sh all [CORE_PASSES] [BROWSER_PASSES]     the default
#
# Races that show once in forty runs are found by running forty times. That takes minutes,
# so this works on a copy: the compiled core tests, a build of the web app served on a
# port of its own, and the browser tests as they are now. Start it in the background and
# go on working; editing and rebuilding do not disturb it.
#
# A pass is every test once, against one server. The core's passes run in several strands
# side by side (SMALTINO_LOOP_STRANDS, default 3, so 40 passes are 120 runs of the suite per
# server): more load is also what brings races out. The browser tests bring their own
# workers, and wait until the core's loop against the same server is through: both at once
# is more than Synapse answers in time, and a test that only ran out of time says nothing.
#
# It stops at the first failure, per server and kind, and keeps that run's log under
# .lab/loops/<time>/; the last line printed says where. A clean run leaves nothing behind.
# The logs hold the SDK's warnings; SMALTINO_LOOP_LOG=debug (or any tracing filter) makes them
# say more, for scripts/condense-log.py to read, at the price of a slower loop.
# Exit status 1 if anything failed.
set -euo pipefail
# A browser loop must never restart a server, even when called from a restart run.
unset SMALTINO_LAB_RESTARTS
cd "$(dirname "$0")/.."
root=$PWD
what=${1:-all}
case "$what" in
    core) core_passes=${2:-40} ;;
    browser) browser_passes=${2:-6} ;;
    all) core_passes=${2:-40} browser_passes=${3:-6} ;;
    *) echo "usage: $0 [core|browser|all] [PASSES] [BROWSER_PASSES]" >&2; exit 2 ;;
esac
strands=${SMALTINO_LOOP_STRANDS:-3}
# A time for the core's passes, in minutes (SMALTINO_LOOP_CORE_MINUTES; none by default):
# once it is up, no strand begins another pass.
core_until=${SMALTINO_LOOP_CORE_MINUTES:+$(($(date +%s) + SMALTINO_LOOP_CORE_MINUTES * 60))}

# During development the loops are for asaroton: it answers several times faster than
# Synapse, which is one process and spends a loop mostly making it wait. Synapse gets its
# loops at night (scripts/soak.sh) and one pass in every scripts/check.sh.
read -r -a servers <<< "${SMALTINO_LOOP_SERVERS:-asaroton}"
# Each server has one job and one log per phase. A duplicate would
# overwrite the first job's PID and could hide its failure.
if (( ! ${#servers[@]} )); then echo 'no loop servers selected' >&2; exit 2; fi
if [[ -n ${LAB_PORT:-} && ${#servers[@]} -gt 1 ]]; then
    echo "LAB_PORT would give different labs the same port. Unset it or select one lab." >&2
    exit 2
fi
declare -A selected=()
for server in "${servers[@]}"; do
    if [[ -n ${selected[$server]:-} ]]; then echo "duplicate loop server: $server" >&2; exit 2; fi
    selected[$server]=1
done

# Only restarts needs the mobile and browser runners' lock. Close its
# descriptor in the command so the server and its clients cannot keep it.
with_lab_lock() {
    if [ "$2" != restarts ]; then
        "$@"
        return
    fi
    (
        mkdir -p .lab
        exec 8> .lab/test-android-restarts.lock
        flock 8
        "$@" 8>&-
    )
}
start_loop_lab() {
    LAB_SERVER=$1 scripts/lab.sh start > /dev/null
}
for server in "${servers[@]}"; do with_lab_lock start_loop_lab "$server"; done
# Each server woken before the strands and the browser set on it all at once: the lab
# Synapse, idle all day, took more than thirty seconds over the first rooms of three strands
# together, and the first pass of every strand failed on a createRoom timing out (the soaks
# of 20 and 23 November). A user and three rooms first; nothing here fails the loop.
warm() {
    local url name token
    url=$(LAB_SERVER=$1 scripts/lab.sh url)
    name=warm$(date +%s%N | tail -c 7)
    token=$(curl -fsS -m 120 -X POST "$url/_matrix/client/v3/register" -H 'Content-Type: application/json' \
        -d "{\"username\":\"$name\",\"password\":\"warm-secret-1\",\"auth\":{\"type\":\"m.login.dummy\"}}" \
        | python3 -c 'import json, sys; print(json.load(sys.stdin)["access_token"])') || return 0
    for _ in 1 2 3; do
        curl -fsS -m 120 -o /dev/null -X POST "$url/_matrix/client/v3/createRoom" -H "Authorization: Bearer $token" \
            -H 'Content-Type: application/json' -d '{"name":"warm","preset":"private_chat"}' || true
    done
}
for server in "${servers[@]}"; do with_lab_lock warm "$server"; done

stamp=$(date +%Y%m%d-%H%M%S)
out=$root/.lab/loops/$stamp
# Never accept another run's completion files.
mkdir -p "$root/.lab/loops"
mkdir "$out"
against() {
    local server=$1 url issues mail
    shift
    # Another test may have restarted this server since warmup.
    if [ "$server" = restarts ]; then start_loop_lab "$server" || return $?; fi
    # A failing substitution in the environment of a command would still
    # run that command. An empty value is valid when the lookup succeeds.
    url=$(LAB_SERVER=$server scripts/lab.sh url) || return $?
    issues=$(LAB_SERVER=$server scripts/lab.sh --expect-url "$url" issues) || return $?
    mail=$(LAB_SERVER=$server scripts/lab.sh --expect-url "$url" mail) || return $?
    SMALTINO_LAB_URL=$url SMALTINO_KNOWN_ISSUES=$issues SMALTINO_LAB_MAIL=$mail "$@"
}
declare -A running
# Building the browser can fail while core jobs are already using the lab.
# Keep the caller waiting for those jobs, even on an early exit.
wait_for_loop_tests() {
    local pid
    for pid in "${running[@]}"; do wait "$pid" || true; done
}
trap wait_for_loop_tests EXIT

if [ "$what" != browser ]; then
    # Freeze: copies of the test programs, which no later build can replace.
    mkdir -p "$out/bin"
    mapfile -t programs < <(cargo test -p smaltino-core --no-run 2>&1 | sed -n 's/^ *Executable .*(\(.*\))$/\1/p')
    [ "${#programs[@]}" -gt 0 ] || { echo "the core's tests did not build" >&2; exit 1; }
    # Written to disk first, and compared afterwards. On this machine (Linux 7.0, ext4, GNU
    # cp 9.7) a program copied straight after linking came out as zeroes beyond its first
    # 88 MiB: cp skips what the kernel calls a hole, and the kernel called data a hole that
    # the linker had written but that was not on disk yet.
    sync "${programs[@]}"
    cp "${programs[@]}" "$out/bin/"
    for program in "${programs[@]}"; do
        cmp -s "$program" "$out/bin/$(basename "$program")" \
            || { echo "the copy of $program differs from it" >&2; exit 1; }
    done
    # One strand: pass after pass of every test program, until one fails.
    worth_keeping='held an event twice|left out the local copy|counted as an invitation again|^NOTED:'
    strand() {
        local server=$1 strand=$2 pass log ran=0
        cd "$root/crates/smaltino-core"
        for pass in $(seq "$core_passes"); do
            # Past the time given to the core, no pass begins: the browser's turn, which
            # waits for it. (Before, only a failure ended a strand early: a hundred passes
            # without one would have run past the morning, the browser's tests not begun.)
            [ -z "$core_until" ] || [ "$(date +%s)" -lt "$core_until" ] || break
            log=$out/core-$server-$strand-$pass.log
            for program in "$out"/bin/*; do
                SMALTINO_TEST_LOG=${SMALTINO_LOOP_LOG:-warn} "$program" --nocapture >> "$log" 2>&1 \
                    || { echo "$server: pass $pass of strand $strand failed: $log"; return 1; }
            done
            # Some things fail nothing and are still worth their trace: the core stepping
            # in for the SDK (a timeline built again, a leftover local copy of a message
            # left out, a joined room that counted as an invitation for a moment), and
            # whatever a test met that it does not judge but reports in a line "NOTED: ...".
            if grep -qE "$worth_keeping" "$log"; then
                mv "$log" "$out/kept-$server-$strand-$pass.log"
            else
                rm "$log"
            fi
            ran=$pass
        done
        echo "$server: strand $strand: $ran passes"
    }
    core_loop() {
        local server=$1 pids=() failed=0 pid
        # The lab Synapse is one process. Three strands of sixteen tests each were more than
        # it answers in time, warmed or not: a room took up to thirty seconds to create, and
        # the first pass of two or all three strands failed in the soaks of 20, 23, 24 and
        # 26 November; a strand that fails ends, so those nights ran hardly any core tests
        # against it. Its strands share what one pass of scripts/check.sh has, which it does
        # answer in time (26 November, with sixteen in all: no room creation ran out).
        if [ "$server" = synapse ] && [ -z "${RUST_TEST_THREADS:-}" ]; then
            RUST_TEST_THREADS=$(($(nproc) / strands))
            export RUST_TEST_THREADS=$((RUST_TEST_THREADS > 0 ? RUST_TEST_THREADS : 1))
        fi
        for n in $(seq "$strands"); do
            strand "$server" "$n" &
            pids+=($!)
        done
        for pid in "${pids[@]}"; do wait "$pid" || failed=1; done
        return "$failed"
    }
    for server in "${servers[@]}"; do
        (
            # Release the browser loop even when the lab URL lookup fails.
            trap ': > "$out/core-$server.done"' EXIT
            with_lab_lock against "$server" core_loop "$server"
        ) > "$out/core-$server.txt" 2>&1 &
        running[core-$server]=$!
    done
    echo "core: $core_passes passes in each of $strands strands, per server${core_until:+, none begun after $(date -d "@$core_until" +%H:%M)}"
fi

if [ "$what" != core ]; then
    # Freeze: a build of the web app, served from its own folder and port, and the tests as
    # they are now. The copy sits under web/ so that it finds the test runner's packages.
    frozen=$root/web/.loops/$stamp
    mkdir -p "$frozen"
    # (Map tiles from the site itself, as in scripts/check.sh: tests never ask OpenStreetMap,
    # whose rules forbid tiles fetched by machines.)
    (cd web && VITE_SMALTINO_VERSION=test-built VITE_SMALTINO_DRAFT_RESTS_AFTER=4000 \
        VITE_SMALTINO_MAP_TILES='/apple-touch-icon.png?z={z}&x={x}&y={y}' \
        pnpm exec vite build --outDir "$frozen/dist" --emptyOutDir > "$out/vite-build.log" 2>&1) \
        || { cat "$out/vite-build.log" >&2; exit 1; }
    cp -r web/e2e web/playwright.config.ts "$frozen/"
    # (And the words of the app as it was built: a test compares the screens with them.)
    mkdir -p "$frozen/src" && cp -r web/src/i18n "$frozen/src/"
    port=$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')
    (cd web && exec pnpm exec vite preview --outDir "$frozen/dist" --port "$port" --strictPort) > "$out/vite.log" 2>&1 &
    vite=$!
    finish_loop() {
        wait_for_loop_tests
        # Vite may have exited while the tests were running.
        if grep -Fxq "$vite" <<< "$(jobs -pr; jobs -ps)"; then
            kill "$vite" 2> /dev/null || true
        fi
        rm -rf "$frozen"
    }
    trap finish_loop EXIT
    for _ in $(seq 150); do
        curl -fsS "http://localhost:$port/" > /dev/null 2>&1 && break
        python3 -c 'import time; time.sleep(0.2)'
    done
    browser_loop() {
        # From web/, where the tests expect to be and the fixtures are found.
        cd "$root/web"
        SMALTINO_WEB_URL="http://localhost:$port" pnpm exec playwright test chat --config "$frozen/playwright.config.ts" \
            --repeat-each "$browser_passes" --max-failures 1 --output "$out/browser-$1"
    }
    # Only the parent knows which core jobs are still alive. Wait outside
    # the restart lock and let each server proceed as soon as its own job
    # ends. Keep the exit statuses for the report below.
    pending=("${servers[@]}")
    while (( ${#pending[@]} )); do
        active=$(jobs -pr; jobs -ps)
        later=()
        for server in "${pending[@]}"; do
            if [[ $what == all ]] && grep -Fxq "${running[core-$server]}" <<< "$active"; then
                later+=("$server")
                continue
            fi
            (
                # A failed log redirection or a lost supervisor can bypass
                # the EXIT trap. Do not start a browser in that case.
                if [[ $what == all && ! -f $out/core-$server.done ]]; then
                    echo "failed: core loop exited without recording completion"
                    exit 1
                fi
                with_lab_lock against "$server" browser_loop "$server"
            ) > "$out/browser-$server.txt" 2>&1 &
            running[browser-$server]=$!
        done
        pending=("${later[@]}")
        if (( ${#pending[@]} )); then sleep 1; fi
    done
    echo "browser: $browser_passes passes per server, on port $port"
fi

failed=0
for name in $(printf '%s\n' "${!running[@]}" | sort); do
    if wait "${running[$name]}"; then
        # (With how many passes the core's strands ran together: a time can end them.)
        printf '%-18s clean%s\n' "$name" "$(awk '/ passes$/ { n += $(NF - 1) } END { if (n) printf ", %d passes", n }' "$out/$name.txt")"
    else
        failed=1
        printf '%-18s FAILED: %s\n' "$name" "$(grep -E 'failed:|✘' "$out/$name.txt" | head -3 | tr '\n' ' ' | cut -c1-300)"
    fi
    unset 'running[$name]'
done
# The copies of the test programs are large; what is worth keeping is the logs of a failure.
rm -rf "$out/bin"
kept=$(find "$out" -maxdepth 1 -name 'kept-*.log' | wc -l)
if [ "$failed" -eq 0 ] && [ "$kept" -eq 0 ]; then
    rm -rf "$out"
else
    if [ "$kept" -gt 0 ]; then
        # (|| true: a count of none is not a failure of this script.)
        count() { grep -l "$1" "$out"/kept-*.log | wc -l || true; }
        rebuilt=$(count "held an event twice")
        echoes=$(count "left out the local copy")
        invited=$(count "counted as an invitation again")
        [ "$rebuilt" -gt 0 ] && echo "a timeline held an event twice and was built again, in $rebuilt passes"
        [ "$echoes" -gt 0 ] && echo "a message's leftover local copy was left out, in $echoes passes"
        [ "$invited" -gt 0 ] && echo "a joined room counted as an invitation for a moment, in $invited passes"
        # What tests noted, each kind once with how often; the logs have the full lines.
        # (|| true: no such line in the kept logs is the usual case, not a failure.)
        { grep -h "^NOTED:" "$out"/kept-*.log || true; } \
            | cut -c1-110 | sort | uniq -c | sed 's/^ *\([0-9]*\) /\1 times /'
        echo "the logs of those $kept passes are kept"
    fi
    echo "logs: $out"
fi
exit "$failed"
