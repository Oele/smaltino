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
for cmd in bin/{git,curl} scripts/{lab,lab-mas,lab-oauth,build-web,build-bindings}.sh \
    scripts/{check-i18n,test-changes,test-publish-android,check-design,check-compose,check-theme,check-test-names,check-bindings}.py; do
    ln -s "$(type -P true)" "$cmd"
done
echo 'timing_note() { :; }' > scripts/timing.sh
cat > stub <<'STUB'
#!/bin/bash
set -eu
case ${0##*/} in
    cargo)
        if [[ $* == *smaltino-notify* ]]; then
            case $fault in
                log) mkdir target/check/core-synapse.log ;;
                marker) mkdir target/check/core-synapse.done ;;
            esac
            echo 'Executable tests (bin/smaltino_notify)'
        fi ;;
    smaltino_notify)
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
for cmd in cargo smaltino_notify python3 node pnpm; do ln -s ../stub "bin/$cmd"; done

check_jobs() {
    local rc=0
    : > calls
    # No preview server. Just reap the stub during teardown.
    timeout 10 env -i PATH="$PWD/bin" ROOT="$PWD" SMALTINO_CHECK_SERVERS="$1" fault="$2" \
        /bin/bash -c 'kill() { wait "$1"; }; source scripts/check.sh' scripts/check.sh >out 2>err || rc=$?
    if [[ $rc != "$3" ]]; then cat out err >&2; exit 1; fi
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
check_jobs 'synapse synapse' none 2
check_jobs '   ' none 2
