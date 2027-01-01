#!/usr/bin/env bash
# Touches the clients at random, to find what no written test thought of: a crash, a page
# that gives up, a screen there is no way out of. Against the lab asaroton, with accounts
# made for the purpose.
#
#   scripts/fuzz.sh web [ROUNDS] [TOUCHES]       the browser: web/e2e/fuzz.spec.ts, default 5 rounds of 400
#   scripts/fuzz.sh android [ROUNDS] [EVENTS]    Android's own `monkey` on the one device adb shows, default 3 of 5000
#   scripts/fuzz.sh all                          both, with their defaults (the Android part only if a device is there)
#
# Every round says its seed, and a failure keeps its log under .lab/fuzz/. The same touches
# again: FUZZ_SEED=... with one round. (The server's timing is not repeated with them, so a
# fault that needs a race may need a few tries.) The nightly soak runs `all`.
#
# The Android part needs a device or emulator that is there already (see test-android.sh),
# and builds and installs the app itself. The monkey is kept inside the app (the screen is
# pinned to it for the time), and what it does there it does to a lab account.
set -uo pipefail
cd "$(dirname "$0")/.."
[ -n "${SMALTINO_SOAK:-}" ] || scripts/at-work.sh 2> /dev/null || true
logs=.lab/fuzz
mkdir -p "$logs"

web() {
    local rounds=${1:-5} touches=${2:-400} n
    for n in $(seq "$rounds"); do
        local log="$logs/web-$(date +%F-%H%M%S)-$n.log"
        if (cd web && SMALTINO_LAB_URL=$url FUZZ=$touches pnpm exec playwright test fuzz --output "test-results/fuzz") > "$log" 2>&1; then
            echo "fuzz web $n/$rounds: clean ($(grep -o 'seed [0-9]*' "$log" | head -1), $touches touches)"
            rm -f "$log"
        else
            echo "fuzz web $n/$rounds: FAILED ($(grep -o 'seed [0-9]*' "$log" | head -1)), see $log"
            failed=1
        fi
    done
}

android() {
    local rounds=${1:-3} events=${2:-5000} n
    export ANDROID_HOME="${ANDROID_HOME:-$HOME/android-sdk}"
    if [ -z "${JAVA_HOME:-}" ] && [ -x "$ANDROID_HOME/jdk/bin/java" ]; then
        export JAVA_HOME="$ANDROID_HOME/jdk"
    fi
    local adb=$ANDROID_HOME/platform-tools/adb
    if [ -z "${ANDROID_SERIAL:-}" ]; then
        mapfile -t devices < <("$adb" devices | awk 'NR > 1 && $2 == "device" { print $1 }')
        # With the second test emulator up as well (scripts/android-emulators.sh), the
        # first is the one: the tests' own runs take whichever of the two is free.
        if [ "${#devices[@]}" -gt 1 ] && printf '%s\n' "${devices[@]}" | grep -qx emulator-5554; then
            devices=(emulator-5554)
        fi
        [ "${#devices[@]}" -eq 1 ] || { echo "fuzz android: expected one device, adb shows ${#devices[@]}" >&2; return 2; }
        export ANDROID_SERIAL=${devices[0]}
    fi
    local abi
    abi=$("$adb" shell getprop ro.product.cpu.abi | tr -d '\r')
    local build="$logs/android-build.log"
    scripts/build-android.sh --dev --only "$abi" > "$build" 2>&1 \
        && (cd android && ./gradlew --console=plain -q "-Psmaltino.abis=$abi" assembleWebsiteDebugAndroidTest) >> "$build" 2>&1 \
        || { echo "fuzz android: the build FAILED, see $build"; failed=1; return; }
    "$adb" install -r -t android/app/build/outputs/apk/website/debug/app-website-debug.apk > /dev/null
    "$adb" install -r -t android/app/build/outputs/apk/androidTest/website/debug/app-website-debug-androidTest.apk > /dev/null
    local port=${url##*:}
    "$adb" reverse "tcp:$port" "tcp:$port" > /dev/null
    for n in $(seq "$rounds"); do
        # An emulator can go away under the monkey: its graphics on the host ("null ctx" in
        # gfxstream, in .lab/emulator-NAME.log) fell over on 23 and 24 November, after which
        # each later round said "could not sign in". That is the emulator, not the app: said as
        # such, and not a failure of the night. The rounds after it are left out.
        if [ "$("$adb" get-state 2> /dev/null)" != device ]; then
            echo "fuzz android $n/$rounds: left out, the emulator $ANDROID_SERIAL went away (its log: .lab/emulator-*.log)"
            return
        fi
        local seed=${FUZZ_SEED:-$((RANDOM * 32768 + RANDOM))}
        local log="$logs/android-$(date +%F-%H%M%S)-$n.log"
        # Signed in, in a conversation, as a person would have left it (LeftSignedIn.kt).
        "$adb" shell am instrument -w -e smaltinoLeave 1 -e smaltinoLab "$url" -e class net.oele.smaltino.LeftSignedIn \
            net.oele.smaltino.test/net.oele.smaltino.Runner > "$log" 2>&1
        grep -q "^OK (1 test)" "$log" || { echo "fuzz android $n/$rounds: could not sign in, see $log"; failed=1; continue; }
        "$adb" shell am start -W -n net.oele.smaltino/.MainActivity >> "$log" 2>&1
        # Pinned: the monkey's fingers do not reach the status bar, the settings or other apps.
        local task
        task=$("$adb" shell am stack list 2> /dev/null | tr -d '\r' | sed -n 's/.*taskId=\([0-9]*\): net\.oele\.smaltino\/.*/\1/p' | head -1)
        [ -z "$task" ] || "$adb" shell am task lock "$task" >> "$log" 2>&1
        "$adb" logcat -c
        "$adb" shell monkey -p net.oele.smaltino -s "$seed" --throttle 40 --pct-syskeys 0 --pct-appswitch 0 --pct-anyevent 0 \
            -v "$events" >> "$log" 2>&1
        local status=$?
        "$adb" shell am task lock stop >> "$log" 2>&1
        "$adb" logcat -d -v brief 'AndroidRuntime:E' '*:S' >> "$log" 2>&1
        if [ "$status" -ne 0 ] || grep -q -E "^// (CRASH|NOT RESPONDING)|FATAL EXCEPTION|ANR in net\.oele\.smaltino" "$log"; then
            echo "fuzz android $n/$rounds: FAILED (seed $seed), see $log"
            failed=1
        else
            echo "fuzz android $n/$rounds: clean (seed $seed, $events events)"
            rm -f "$log"
        fi
    done
    # What the monkey switched on and off in the app's settings is not left for the tests
    # that come after it: the app is as new again.
    "$adb" shell pm clear net.oele.smaltino > /dev/null 2>&1 || true
}

run_fuzz() {
    local url failed
    url=$(scripts/lab.sh url) || exit $?
    scripts/lab.sh start > /dev/null || exit $?
    failed=0

    case "${1:-all}" in
        web) web "${2:-}" "${3:-}" ;;
        android) android "${2:-}" "${3:-}" ;;
        all)
            web
            if [ "$("${ANDROID_HOME:-$HOME/android-sdk}/platform-tools/adb" devices 2> /dev/null | awk 'NR > 1 && $2 == "device"' | wc -l)" -ge 1 ]; then
                android
            else
                echo "fuzz android: no device, left out"
            fi
            ;;
        *) sed -n '2,16p' "$0" >&2; exit 2 ;;
    esac
    return "$failed"
}

# Keep the server stable across all rounds, including Android cleanup.
if [ "${LAB_SERVER:-}" = restarts ]; then
    exec 8> .lab/test-android-restarts.lock || exit $?
    flock 8 || exit $?
    run_fuzz "$@" 8>&-
else
    run_fuzz "$@"
fi
