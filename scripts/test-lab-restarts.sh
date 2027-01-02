#!/usr/bin/env bash
# Run the standalone clients with a private lab, fake devices and no network.
set -euo pipefail
tmp=$(mktemp -d)
tmp=$(cd "$tmp" && pwd -P)
# Print the case and its logs even if an assertion fails after the runner
# exits or timeout kills it before it can print its own summary.
case_name=
cleanup() {
    local file
    if [[ $1 != 0 && -n $case_name ]]; then
        set +e
        echo "$case_name: runner exit $rc, expected $want"
        echo "failed: $2"
        for file in calls out err errors waits .lab/loops/*/*.{txt,log} .lab/fuzz/*.log; do
            if [[ -f $file && -s $file ]]; then
                echo "--- $file"
                cat "$file"
            fi
        done
    fi
    rm -rf -- "$tmp"
}
trap 'cleanup "$?" "$BASH_COMMAND" >&2' EXIT
mkdir -p "$tmp"/{.lab,bin,scripts,web,crates/smaltino-core}
cp "$(dirname "$0")"/{loop,fuzz,ex-peer-tests}.sh "$tmp/scripts/"
cd "$tmp"
for tool in bash basename cat cmp cp date dirname find flock grep head mkdir mv rm sed seq sort sync tail wc awk true env sleep cut tr; do
    ln -s "$(type -P "$tool")" "bin/$tool"
done
cat > probe <<'STUB'
#!/bin/bash
set -eu
check_lock() {
    local file=$ROOT/.lab/$1 rc=0 fd
    flock -sn -E 42 "$file" true || rc=$?
    if [[ $rc != "$2" ]]; then
        echo "$RUNNER invoked $0 with status $rc for $1, expected $2" >> "$ROOT/errors"
    fi
    for fd in /proc/$$/fd/*; do
        if [[ $fd -ef $file ]]; then echo "$0 inherited $file" >> "$ROOT/errors"; fi
    done
}
# The loop builds once for all servers, outside any server lock.
if [[ $RUNNER == loop && ${0##*/} == cargo ]]; then
    check_lock test-android-restarts.lock 0
else
    check_lock test-android-restarts.lock "$EXPECTED"
fi
if [[ $RUNNER == ex-peer-tests ]]; then check_lock test-android-emulator-5556.lock 42; fi
case ${0##*/} in
    lab.sh)
        case $1 in
            --expect-url)
                [[ $2 == "http://$LAB_SERVER.invalid" && ( $3 == issues || $3 == mail ) ]] || exit 92
                shift 2 ;;
            issues | mail) exit 93 ;;
        esac
        echo "$LAB_SERVER $1" >> "$ROOT/calls"
        if [[ ${FAULT:-} == "$1" ]]; then exit 23; fi
        if [[ $1 == url ]]; then echo "http://$LAB_SERVER.invalid"; fi ;;
    curl) echo '{}' ;;
    python3)
        if [[ $* == *'import socket'* ]]; then echo 31111
        elif [[ $* == *'time.sleep'* ]]; then sleep 0.1
        else cat >/dev/null; echo test; fi ;;
    ex-peer.py) ;;
    cargo)
        if [[ $RUNNER == loop ]]; then
            # Make the core job fail before it can install its EXIT trap.
            if [[ ${FAULT:-} == log ]]; then
                dirs=("$ROOT"/.lab/loops/*)
                mkdir "${dirs[0]}/core-trial.txt"
            fi
            echo 'Executable tests (probe)'
        elif [[ " $* " != *' --no-run '* ]]; then echo "$SMALTINO_LAB_URL" >> "$ROOT/calls"; fi ;;
    pnpm)
        case "$RUNNER $*" in
            'loop exec vite build '*)
                if [[ ${FAULT:-} == vite ]]; then
                    : > "$ROOT/waits"
                    echo 'Vite build failed'
                    exit 1
                fi ;;
            'loop exec vite '*) ;;
            'loop exec playwright '*) echo "browser $SMALTINO_LAB_URL" >> "$ROOT/calls" ;;
            *) echo 'seed 1'; echo "$SMALTINO_LAB_URL" >> "$ROOT/calls" ;;
        esac ;;
    probe)
        echo "$SMALTINO_LAB_URL" >> "$ROOT/calls"
        if [[ ${FAULT:-} == test ]]; then exit 1; fi ;;
    *) exit 99 ;;
esac
STUB
chmod +x probe
for cmd in scripts/lab.sh scripts/ex-peer.py bin/{cargo,pnpm,curl,python3}; do ln -s ../probe "$cmd"; done

run_case() {
    case_name=$1 want=$2 rc=0
    shift 2
    : > calls
    : > waits
    timeout 10 env -i PATH="$PWD/bin" ROOT="$PWD" "$@" >out 2>err || rc=$?
    [[ $rc == "$want" && ! -s errors ]]
}

for server in restarts trial; do
    expected=0
    if [[ $server == restarts ]]; then expected=42; fi
    for runner in loop fuzz ex-peer-tests; do
        case $runner in
            loop) args=(core 1) ;;
            fuzz) args=(web 1) ;;
            ex-peer-tests) args=("$server") ;;
        esac
        run_case "$runner $server" 0 EXPECTED="$expected" RUNNER="$runner" \
            LAB_SERVER="$server" SMALTINO_LOOP_SERVERS="$server" SMALTINO_LOOP_STRANDS=1 SMALTINO_SOAK=1 \
            /bin/bash "scripts/$runner.sh" "${args[@]}"
        grep -Fxq "$server start" calls
        grep -Fxq "http://$server.invalid" calls
        flock -n .lab/test-android-restarts.lock true
        flock -n .lab/test-android-emulator-5556.lock true
    done
done

# The mock Vite exits immediately. Only reap it on teardown.
mkdir -p web/e2e web/src/i18n
: > web/playwright.config.ts
run_loop() {
    run_case "loop $1 servers=[$2] fault=$3 port=${5:-}" "$4" \
        EXPECTED=0 RUNNER=loop FAULT="$3" LAB_PORT="${5:-}" \
        LAB_SERVER=trial SMALTINO_LOOP_SERVERS="$2" SMALTINO_LOOP_STRANDS=1 \
        /bin/bash -c '
            kill() { wait "$1"; }
            if [[ $FAULT == vite ]]; then
                # Reap the children even if the loop installs no EXIT trap.
                trap "builtin wait" EXIT
                wait() {
                    builtin wait "$@" || return $?
                    if [[ $BASHPID == $$ ]]; then
                        local job
                        for job in "${!running[@]}"; do
                            if [[ ${running[$job]} == "$1" ]]; then echo "$job" >> "$ROOT/waits"; fi
                        done
                    fi
                }
            fi
            source scripts/loop.sh
        ' scripts/loop.sh "$1" 1 1
}

# An ordinary test failure still lets the browser run. If the core job
# disappears without reporting completion, fail promptly without a browser.
for fault in test log; do
    run_loop all trial "$fault" 1
    grep -Eq '^core-trial +FAILED' out
    if [[ $fault == test ]]; then
        grep -Eq '^browser-trial +clean' out
        grep -Fxq 'browser http://trial.invalid' calls
    else
        grep -Eq '^browser-trial +FAILED: .*without recording completion' out
        if grep -q '^browser ' calls; then exit 1; fi
    fi
    mv .lab/loops "logs-$fault"
done
# A failed lookup must stop both clients before either can use a
# default value. The successful cases above use valid empty answers.
for fault in issues mail; do
    run_loop all trial "$fault" 1
    [[ $(grep -Fxc "trial $fault" calls) == 2 ]]
    grep -Eq '^core-trial +FAILED' out
    grep -Eq '^browser-trial +FAILED' out
    if grep -Eq '^(browser |http://)' calls; then exit 1; fi
    mv .lab/loops "logs-$fault"
done

# The build failed after both core jobs started. The parent must wait for both.
run_loop all "next trial" vite 1
grep -Fxq 'Vite build failed' err
grep -Fxq 'http://next.invalid' calls
grep -Fxq 'http://trial.invalid' calls
if grep -q '^browser ' calls; then exit 1; fi
if [[ $(sort waits) != $'core-next\ncore-trial' ]]; then
    echo 'loop did not wait for both core jobs after the Vite build failed' >&2
    exit 1
fi
mv .lab/loops logs-vite

run_loop browser trial none 0
grep -Fxq 'browser http://trial.invalid' calls
for servers in 'trial trial' '   '; do
    run_loop all "$servers" none 2
    [[ ! -s calls ]]
done
run_loop all "next trial" none 2 19444
[[ ! -s calls ]]
grep -q LAB_PORT err
