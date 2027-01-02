#!/usr/bin/env bash
# Exercise check.sh's scheduling and summary with no build, network or devices.
set -euo pipefail
tmp=$(mktemp -d)
tmp=$(cd "$tmp" && pwd -P)
trap 'rm -rf -- "$tmp"' EXIT
mkdir -p "$tmp"/{scripts,bin,crates/smaltino-core,web}
cp "$(dirname "$0")/check.sh" "$tmp/scripts/"
cd "$tmp"
for tool in dirname rm mkdir flock tee sed timeout paste grep sort tail cat wc sleep seq cut; do
    ln -s "$(type -P "$tool")" "bin/$tool"
done
for cmd in bin/{git,curl} scripts/{lab-mas,lab-oauth,build-web,build-bindings}.sh \
    scripts/{check-i18n,test-changes,test-publish-android,check-design,check-compose,check-theme,check-test-names,check-bindings}.py; do
    ln -s "$(type -P true)" "$cmd"
done
cat > scripts/timing.sh <<'TIMING'
# The core stubs cannot finish until the driver waits for them.
wait() {
    if [[ $fault == build ]]; then : > "$ROOT/release"; fi
    builtin wait "$@"
}
timing_note() {
    echo "$1" >> timing
    if [[ $fault == build ]]; then
        for server in asaroton synapse; do
            [[ -f target/check/core-$server.done ]] || echo "unfinished: $server" >> timing
        done
        wait # Release and reap the stubs even when testing the broken driver.
    fi
}
TIMING
cat > stub <<'STUB'
#!/bin/bash
set -eu
case ${0##*/} in
    lab.sh)
        case $1 in
            start) echo "$LAB_SERVER ${LAB_PORT:-}" >> "$ROOT/starts" ;;
            url) echo "http://$LAB_SERVER.invalid" ;;
            --expect-url)
                [[ $2 == "http://$LAB_SERVER.invalid" && ( $3 == issues || $3 == mail ) ]] || exit 92
                if [[ $LAB_SERVER == trial && $fault == "$3" ]]; then exit 23; fi ;;
            *) exit 93 ;;
        esac ;;
    cargo)
        if [[ $fault == build && $* == 'clippy -p smaltino-web '* ]]; then exit 47; fi
        if [[ $* == *smaltino-notify* ]]; then
            case $fault in
                log) mkdir target/check/core-synapse.log ;;
                marker) mkdir target/check/core-synapse.done ;;
            esac
            echo 'Executable tests (bin/smaltino_notify)'
        fi ;;
    smaltino_notify)
        if [[ $fault == build ]]; then
            for _ in {1..300}; do [[ -f $ROOT/release ]] && break; sleep 0.01; done
            [[ -f $ROOT/release ]] || exit 8
            if [[ $LAB_SERVER == synapse ]]; then exit 7; fi
        fi
        if [[ $fault == test && $LAB_SERVER == synapse ]]; then exit 7; fi
        echo 'NOTED: reached the core'
        echo 'test result: ok. 1 passed' ;;
    python3)
        if [[ $* == *'import socket'* ]]; then echo 31111
        elif [[ $* == *'time.sleep'* ]]; then sleep 0.1; fi ;;
    node) echo 0 ;;
    pnpm)
        if [[ $* == 'exec playwright '* ]]; then
            echo "$LAB_SERVER $*" >> "$ROOT/calls"
            if [[ $fault == regular && $LAB_SERVER == restarts && -z ${SMALTINO_LAB_RESTARTS:-} ]]; then exit 1; fi
            echo '  1 passed'
        fi ;;
esac
STUB
chmod +x stub
ln -s ../stub scripts/lab.sh
for cmd in cargo smaltino_notify python3 node pnpm; do ln -s ../stub "bin/$cmd"; done

check_jobs() {
    local rc=0
    : > starts
    : > calls
    : > timing
    # No preview server. Just reap the stub during teardown.
    timeout 10 env -i PATH="$PWD/bin" ROOT="$PWD" SMALTINO_CHECK_SERVERS="$1" fault="$2" ${4+"LAB_PORT=$4"} \
        /bin/bash -c 'kill() { wait "$1"; }; source scripts/check.sh' scripts/check.sh >out 2>err || rc=$?
    if [[ $rc != "$3" || $(<timing) != "$3" ]]; then cat out err timing >&2; exit 1; fi
}

check_jobs '' none 0
[[ ! -s err ]]
grep -Eq '^browser-synapse +1 passed' out
grep -Fq 'core-synapse NOTED: reached the core' out
check_jobs synapse test 1
grep -Eq '^core-synapse +FAILED' out
grep -Fq 'core-synapse: FAILED: smaltino_notify (exit 7)' out
grep -Eq '^browser-synapse +1 passed' out
for fault in marker log; do
    check_jobs 'synapse asaroton' "$fault" 1
    grep -Eq '^browser-synapse +FAILED' out
    grep -Eq '^core-synapse +FAILED' out
    grep -Eq '^browser-asaroton +1 passed' out
    grep -Eq '^browser-restarts +1 passed' out
    grep -Fq '=== core-synapse FAILED' out
    if grep -q '^synapse ' calls; then exit 1; fi
done
check_jobs restarts regular 1
grep -Eq '^browser-restarts-regular +FAILED' out
grep -Eq '^browser-restarts +1 passed' out
grep -Fq 'test-results/restarts-regular' calls
grep -Fq 'test-results/restarts --grep @lab-restart' calls
# A lab can refuse the URL between reading it and looking up the rest.
for fault in issues mail; do
    check_jobs trial "$fault" 1
    grep -Eq '^core-trial +FAILED' out
    grep -Eq '^browser-trial +FAILED' out
    if grep -Fq 'reached the core' out || grep -q '^trial ' calls; then exit 1; fi
    grep -q '^restarts ' calls
done
check_jobs 'synapse synapse' none 2
check_jobs '   ' none 2
# The separate restart job always runs, including with one regular server selected.
for servers in '' next trial 'restarts next'; do
    check_jobs "$servers" none 2 19444
    [[ ! -s starts && ! -s calls ]]
    grep -Fq 'Unset LAB_PORT' err
done
check_jobs restarts none 0 19444
grep -Fxq 'restarts 19444' starts
check_jobs next none 0 ''
grep -q '^next ' calls
check_jobs '' build 47
[[ ! -s calls && ! -s err ]]
grep -Fq 'NOTED: reached the core' target/check/core-asaroton.log
grep -Fq 'smaltino_notify (exit 7)' target/check/core-synapse.log
