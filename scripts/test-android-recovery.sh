#!/usr/bin/env bash
# A failed emulator recovery must stop this run, even if the device is online again.
# Exercise the full runner with a fake device, private locks and no network or builds.
set -euo pipefail
tmp=$(mktemp -d)
tmp=$(cd "$tmp" && pwd -P)
trap 'rm -rf -- "$tmp"' EXIT
mkdir -p "$tmp"/{scripts,bin,platform-tools,android/app/build}
cp "$(dirname "$0")"/{test-android.sh,android-results.py,android-rest.py} "$tmp/scripts/"
cd "$tmp"
for tool in bash dirname mkdir awk rm tr flock grep sed tee wc sleep python3; do
    ln -s "$(type -P "$tool")" "bin/$tool"
done
echo 'timing_note() { echo "$1" > ended; }' > scripts/timing.sh
cat > scripts/lab-proxy.py <<'PY'
import os
import sys
from pathlib import Path

Path("proxy.pid").write_text(str(os.getpid()))
print("http://localhost:22345", flush=True)
sys.stdin.read()
PY
cat > stub <<'STUB'
#!/bin/bash
set -eu
case ${0##*/} in
    gradlew) exit 0 ;;
    lab-mas.sh|lab-oauth.sh) echo stopped; exit 0 ;;
    lab.sh) if [[ $1 == url ]]; then echo "http://localhost:$PORT"; fi; exit 0 ;;
    android-emulators.sh)
        [[ $* == 'restart ex' && ! -f restarted ]]
        echo restart >> events
        : > restarted
        rm -f offline routes/*
        if [[ $FAULT == remap ]]; then echo 5555 > "routes/$PORT"; fi
        exit 0 ;;
esac
case "$*" in
    get-state) [[ ! -e offline ]] && echo device ;;
    'shell getprop sys.boot_completed') echo 1 ;;
    'shell getprop ro.product.cpu.abi') echo x86_64 ;;
    'shell dumpsys input') printf 'FocusedWindows:\ndisplayId=0, name=home\n' ;;
    'reverse --list')
        for f in routes/*; do
            if [[ -f $f ]]; then echo "host tcp:${f##*/} tcp:$(<"$f")"; fi
        done ;;
    'reverse --no-rebind '*)
        p=${3#tcp:}
        [[ ! -e routes/$p && $3 == "$4" ]]
        echo "$p" > "routes/$p"
        if [[ $p == 22345 && $WHEN == before && ! -e restarted ]]; then : > offline; fi ;;
    'reverse --remove '*) rm "routes/${3#tcp:}" ;;
    'install '*)
        if [[ -e restarted && $FAULT == install ]]; then exit 13; fi ;;
    'shell -n am instrument '*)
        if [[ $* == *"'log' 'true'"* ]]; then
            echo listing >> events
        else
            echo launch >> events
        fi
        if [[ $FAULT == empty ]]; then
            [[ -f restarted ]] || : > offline
            echo 'INSTRUMENTATION_CODE: -1'
            exit 0
        fi
        if [[ $FAULT == missing ]]; then echo 'INSTRUMENTATION_CODE: -1'; exit 0; fi
        method=call
        [[ $FAULT != wrong ]] || method=other
        report() {
            printf 'INSTRUMENTATION_STATUS: class=Example\nINSTRUMENTATION_STATUS: test=%s\nINSTRUMENTATION_STATUS_CODE: %s\n' "$method" "$1"
        }
        report 1
        if [[ $WHEN == during && ! -e restarted ]]; then : > offline; exit 1; fi
        case $FAULT in
            ignored) report -3 ;;
            assumed) report -4 ;;
            duplicate) report 0; report 1; report 0 ;;
            *) report 0 ;;
        esac
        echo 'INSTRUMENTATION_CODE: -1' ;;
    'shell '*|'uninstall '*|'logcat '*) ;;
    *) echo "Unexpected command: $*" >&2; exit 99 ;;
esac
STUB
chmod +x stub
for path in android/gradlew scripts/{lab,lab-mas,lab-oauth,android-emulators}.sh platform-tools/adb; do
    ln -s ../stub "$path"
done
mkdir routes
# A successful run includes the follow-up in Dutch. Recovery during a test
# must list the unfinished tests and retry them before the follow-up.
for when in before during; do
    for fault in remap install none; do
        rm -f restarted offline ended proxy.pid routes/*
        echo 19444 > routes/19444
        : > events
        rc=0
        timeout 15 env -i PATH="$PWD/bin" HOME="$PWD" ANDROID_HOME="$PWD" ANDROID_SERIAL=emulator-5554 \
            WHEN="$when" FAULT="$fault" PORT=19444 scripts/test-android.sh restarts >out 2>err || rc=$?
        want=1
        expected=restart
        [[ $when == before ]] || expected=$'launch\nrestart'
        if [[ $fault == none ]]; then
            want=0
            [[ $when == before ]] || expected+=$'\nlisting'
            expected+=$'\nlaunch\nlaunch'
        fi
        if [[ $rc != "$want" || $(<events) != "$expected" || $(<ended) != "$want" ]]; then
            echo "$when/$fault: got $rc, expected $want" >&2
            cat events out err >&2
            exit 1
        fi
        [[ -s proxy.pid ]]
        if kill -0 "$(<proxy.pid)" 2>/dev/null; then echo "proxy still running" >&2; exit 1; fi
        flock -n .lab/test-android.lock true
        flock -n .lab/test-android-restarts.lock true
        flock -n android/app/build/test-android.lock true
        ports=(routes/*)
        [[ ${#ports[@]} == 1 && -e routes/19444 ]]
        if [[ $fault == remap ]]; then
            [[ $(<routes/19444) == 5555 ]]
        else
            [[ $(<routes/19444) == 19444 ]]
        fi
        echo "$when/$fault passed"
    done
done

# A single selected test must actually pass when requested, even on a rerun.
selected() {
    local fault=$1 want=$2 when=${3:-never} require=${4:-1} class=${5:-Example#call} rc=0
    local kept=android/app/build/outputs/androidTest-results
    rm -f restarted offline ended routes/* "$kept"/restarts*.xml
    : > events
    timeout 15 env -i PATH="$PWD/bin" HOME="$PWD" ANDROID_HOME="$PWD" ANDROID_SERIAL=emulator-5554 \
        SMALTINO_ANDROID_CLASS="$class" SMALTINO_ANDROID_REQUIRE_PASS="$require" \
        WHEN="$when" FAULT="$fault" PORT=19444 scripts/test-android.sh restarts >out 2>err || rc=$?
    if [[ $rc != "$want" ]]; then
        echo "$when/$fault: got $rc, expected $want" >&2
        cat events out err >&2
        exit 1
    fi
    if [[ $want == 2 ]]; then
        [[ ! -s events && ! -e ended ]]
        return
    fi
    [[ $(<ended) == "$want" && -s $kept/restarts.xml ]]
    if [[ $when == during && ( $fault == empty || $fault == wrong ) ]]; then
        [[ $(<events) == $'launch\nrestart\nlisting' && ! -e $kept/restarts-rerun.xml ]]
    elif [[ $when == during ]]; then
        [[ $(<events) == $'launch\nrestart\nlisting\nlaunch' && -s $kept/restarts-rerun.xml ]]
    fi
    if [[ $fault == ignored ]]; then grep -q '<skipped>' "$kept/restarts.xml"; fi
}
selected none 0
selected ignored 0 never 0
for fault in ignored assumed missing wrong duplicate; do selected "$fault" 1; done
selected none 0 during
selected assumed 1 during
selected empty 1 during
selected wrong 1 during
selected none 2 never 1 Example
selected none 2 never 1 Example#call,Example#other
selected none 2 never invalid
echo "single test checks passed"
