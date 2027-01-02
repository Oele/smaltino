#!/usr/bin/env bash
# Runs the Android app's tests on a device or emulator, or on two at the same time, against
# the lab homeservers on this machine.
#
#   scripts/test-android.sh              against asaroton, and Synapse unless SMALTINO_SKIP_SYNAPSE=1
#   scripts/test-android.sh asaroton     against one of them
#   scripts/test-android.sh --minified   the same tests against the app as it is published,
#                                        made small by R8 (below)
#
# The test that restarts a lab server in the middle of a call runs last, against the lab's
# server for that (see `restart_test`). By itself, as on iOS (scripts/ios.sh test restarts):
#   SMALTINO_ANDROID_RESTARTS=1 SMALTINO_ANDROID_CLASS=net.oele.smaltino.CallsTest#aCallComesBackAfterTheServerOrTheSfuRestarts \
#       scripts/test-android.sh restarts
#
# SMALTINO_ANDROID_REQUIRE_PASS=1 with SMALTINO_ANDROID_CLASS=CLASS#METHOD requires
# that one method to pass on each selected server. A skip does not suffice.
#
# Build first: scripts/build-android.sh (for an emulator, `--dev --only x86_64` is enough
# and quick).
#
# Which of the app's two builds is tested (android/app/build.gradle.kts): the website one,
# which updates itself, or with SMALTINO_ANDROID_FLAVOR=play Google Play's. Each has tests
# of its own besides the shared ones (src/androidTestWebsite, src/androidTestPlay). The
# play build's results are kept as SERVER-play.xml and so on, beside the website build's.
#
# --minified (or SMALTINO_ANDROID_MINIFIED=1): the tests run against the build type `minified`
# instead of the debug build, which is what a user gets, with code and resources that nothing
# uses taken out (android/app/minify.pro). Whatever R8 took out that was used all the same shows
# here, and not in the usual run: so before a release that changed a library, the bindings or
# those rules. Build it first with scripts/build-android.sh --minified (--dev --only x86_64).
# Its results are SERVER-minified.xml and SERVER-play-minified.xml. What the tests alone use of
# the app is kept in that build besides (KeptForTests in android/app/build.gradle.kts;
# android/app/build/intermediates/kept-for-tests says what).
#
# The device must be there already; this script starts none. The two emulators
# the tests run on here, with no window: scripts/android-emulators.sh start.
#
# On which device:
#   - the one named in ANDROID_SERIAL;
#   - without that, the one device adb shows (not counting `auto`, emulator-5558, which is
#     for Android Auto alone: docs/ANDROID-AUTO-LAB.md);
#   - where adb shows more, the test emulators among them (emulator-5554 and emulator-5556,
#     those of scripts/android-emulators.sh). No other device is taken without being named:
#     other projects' emulators run on this machine too.
# With both test emulators up, the two servers' tests run at the same time, asaroton's on
# the first and Synapse's on the second, in about half the time; the tests of one server
# go to the first of the two that no other run is using.
#
# SMALTINO_ANDROID_TLS=1 adds the check that the device's certificate store is asked: it
# needs the internet, and two sites outside our hands (see TlsTest.kt).
# The check of a link's preview (LinkTest.kt) reaches its server through the lab proxy,
# which this script starts beside each server and stops again.
#
# What a run found is kept in android/app/build/outputs/androidTest-results, until the next
# run against the same server writes over it: SERVER.xml (the tests, each failure with its
# stack trace), SERVER.txt (what the device said, as it said it) and SERVER.logcat.txt (the
# device's log during the run); the same for SERVER-nl and SERVER-restarts, the two runs
# that follow the first server's and asaroton's.
set -euo pipefail
cd "$(dirname "$0")/.."
export ANDROID_HOME="${ANDROID_HOME:-$HOME/android-sdk}"
if [ -z "${JAVA_HOME:-}" ] && [ -x "$ANDROID_HOME/jdk/bin/java" ]; then
    export JAVA_HOME="$ANDROID_HOME/jdk"
fi
adb=$ANDROID_HOME/platform-tools/adb

if [ "${1:-}" = --minified ]; then
    export SMALTINO_ANDROID_MINIFIED=1
    shift
fi
flavor=${SMALTINO_ANDROID_FLAVOR:-website}
case "$flavor" in
    website) suffix= ;;
    play) suffix=-play ;;
    *) echo "SMALTINO_ANDROID_FLAVOR: website or play, not $flavor" >&2; exit 2 ;;
esac
kind=debug
tested=()
if [ -n "${SMALTINO_ANDROID_MINIFIED:-}" ]; then
    kind=minified
    suffix+=-minified
    tested=(-Psmaltino.tested=minified)
fi
apk=android/app/build/outputs/apk/$flavor/$kind/app-$flavor-$kind.apk
test_apk=android/app/build/outputs/apk/androidTest/$flavor/$kind/app-$flavor-$kind-androidTest.apk

if [ $# -gt 0 ]; then
    servers=("$@")
else
    servers=(asaroton)
    [ -n "${SMALTINO_SKIP_SYNAPSE:-}" ] || servers+=(synapse)
fi

# Check the whole selection before splitting it between devices. The separate
# restart_test for an unfiltered asaroton run always uses its own server.
if [[ -n ${LAB_PORT:-} ]]; then
    for server in "${servers[@]}"; do
        if [[ $server != "${servers[0]}" || ( $server == asaroton && -z ${SMALTINO_ANDROID_CLASS:-} ) ]]; then
            echo "LAB_PORT would give different labs the same port. Unset it or select one lab without an extra restart run." >&2
            exit 2
        fi
    done
fi
expected_test=
case "${SMALTINO_ANDROID_REQUIRE_PASS:-}" in
    ""|0) ;;
    1)
        expected_test=${SMALTINO_ANDROID_CLASS:-}
        if [[ ! $expected_test =~ ^[^,#[:space:]]+#[^,#[:space:]]+$ ]]; then
            echo "SMALTINO_ANDROID_REQUIRE_PASS=1 requires SMALTINO_ANDROID_CLASS=CLASS#METHOD" >&2
            exit 2
        fi ;;
    *) echo "SMALTINO_ANDROID_REQUIRE_PASS must be 0 or 1" >&2; exit 2 ;;
esac
case "${SMALTINO_ANDROID_RESTARTS:-}" in
    ""|0) ;;
    1)
        for server in "${servers[@]}"; do
            if [ "$server" != restarts ]; then
                echo "SMALTINO_ANDROID_RESTARTS=1 requires the restarts server (got $server)" >&2
                exit 2
            fi
        done ;;
    *) echo "SMALTINO_ANDROID_RESTARTS must be 0 or 1" >&2; exit 2 ;;
esac

# One run at a time on a device: a second run for the same device waits for the first,
# and runs on different devices do not wait for each other. flock itself holds the lock
# (-o), not what this script starts: a lab server started here lives on after it.
# (emulator-5554 keeps the name the lock had while there was one device and one lock, so
# that a checkout from before this cannot run on it at the same time.)
lock_of() {
    if [ "$1" = emulator-5554 ]; then
        echo .lab/test-android.lock
    else
        echo ".lab/test-android-${1//[^A-Za-z0-9._-]/_}.lock"
    fi
}

if [ -z "${SMALTINO_ANDROID_LOCKED:-}" ]; then
    mkdir -p .lab
    if [ -n "${ANDROID_SERIAL:-}" ]; then
        devices=("$ANDROID_SERIAL")
    else
        # (Never the emulator `auto`, emulator-5558, unless it is named: it is there for
        # Android Auto's head unit, with a Google account on it; docs/ANDROID-AUTO-LAB.md.)
        mapfile -t devices < <("$adb" devices | awk 'NR > 1 && $2 == "device" && $1 != "emulator-5558" { print $1 }' | sort)
        if [ "${#devices[@]}" -ne 1 ]; then
            shown=${#devices[@]}
            mapfile -t devices < <(printf '%s\n' "${devices[@]}" | grep -x -e emulator-5554 -e emulator-5556 || true)
            [ "${#devices[@]}" -gt 0 ] || {
                echo "expected one device, adb shows $shown: start an emulator (scripts/android-emulators.sh start), or set ANDROID_SERIAL" >&2
                exit 1
            }
        fi
    fi

    # Two devices and two servers: each server's tests on a device of its own, at the same
    # time. Each is this script again, for one device and what runs there, with that
    # device's lock and results of its own; this one waits for them. The first also runs
    # what follows the first server's tests (SMALTINO_ANDROID_PART says which one a run is).
    if [ "${#devices[@]}" -gt 1 ] && [ "${#servers[@]}" -gt 1 ]; then
        # How long it took goes into .lab/rounds.log, counted from when the first of them
        # had its device (each says when, in a file here).
        . scripts/timing.sh
        began=$(mktemp -d)
        trap 'status=$?; first=$(cat "$began"/* 2> /dev/null | sort -n | head -1); timing_began=${first:-$timing_began}; rm -rf "$began"; timing_note "$status"' EXIT
        parts=()
        for d in "${!devices[@]}"; do
            there=()
            for s in "${!servers[@]}"; do
                [ $((s % ${#devices[@]})) -ne "$d" ] || there+=("${servers[$s]}")
            done
            [ "${#there[@]}" -gt 0 ] || continue
            ANDROID_SERIAL=${devices[$d]} SMALTINO_ANDROID_PART=$d SMALTINO_ANDROID_BEGAN=$began/$d \
                scripts/test-android.sh "${there[@]}" &
            parts+=($!)
        done
        status=0
        for part in "${parts[@]}"; do wait "$part" || status=1; done
        exit "$status"
    fi

    # One device, or one server: everything on one device, one thing after the other. Of
    # two devices, the first that is free; when neither is, the first.
    export SMALTINO_ANDROID_LOCKED=1
    for device in "${devices[@]}"; do
        status=0
        # A worker may also exit 75. Try another device only if flock never
        # started it. Keep flock as the separate holder and forward the
        # worker's own output directly, apart from this private marker.
        exec {worker_output}>&1
        started=$(ANDROID_SERIAL=$device flock -n -E 75 -o "$(lock_of "$device")" bash -c '
            echo started || exit 1
            out=$1
            shift
            exec "$@" >&"$out" {out}>&-
        ' bash "$worker_output" scripts/test-android.sh "$@") || status=$?
        exec {worker_output}>&-
        [ "$status" -eq 75 ] && [ -z "$started" ] || exit "$status"
    done
    echo "another test-android.sh is running on ${devices[0]}; waiting for it" >&2
    ANDROID_SERIAL=${devices[0]} exec flock -o "$(lock_of "${devices[0]}")" scripts/test-android.sh "$@"
fi

# From here on: one device, named in ANDROID_SERIAL (which adb goes by), and its lock held.
# How long this run took goes into .lab/rounds.log; for one of two side by side, the one
# that waits for both notes it, and is told here when this one began.
. scripts/timing.sh
[ -z "${SMALTINO_ANDROID_PART:-}" ] || date +%s > "$SMALTINO_ANDROID_BEGAN"
status=0
installed=
logcat=
watching=
restart_lock_open=
reversed=()
declare -A own_reverse=()
PROXY_PID=
stop_proxy() {
    local pid=${PROXY_PID:-}
    [ -n "$pid" ] || return 0
    kill "$pid" 2> /dev/null || true
    wait "$pid" 2> /dev/null || true
    PROXY_PID=
}
finish() {
    local ended=$?
    # A setup or instrument failure may have skipped the usual cleanup.
    stop_proxy 7>&-
    clear_reverses 7>&- || echo "android: could not clean up every reverse on $ANDROID_SERIAL" >&2
    # A failed setup leaves the lock open when errexit runs this trap.
    [ -z "$restart_lock_open" ] || exec 7>&-
    # (Stopped in the middle of a run, its reader of the device's log would live on.)
    [ -z "$logcat" ] || kill "$logcat" 2> /dev/null || true
    [ -z "$watching" ] || kill "$watching" 2> /dev/null || true
    # Gradle took the app off the device after every run, with all it had kept. So here.
    if [ -n "$installed" ]; then
        "$adb" uninstall net.oele.smaltino.test > /dev/null 2>&1 || true
        "$adb" uninstall net.oele.smaltino > /dev/null 2>&1 || true
    fi
    [ -n "${SMALTINO_ANDROID_PART:-}" ] || timing_note "$ended"
}
trap finish EXIT

# The emulators here die now and then in the middle of a run: gfxstream, which draws for them
# on the graphics card, loses a thread's GL context and crashes (.lab/emustab/). Each death
# used to cost the whole run. Now an emulator of ours (ex or ex2, never another device) that
# is gone is started again, once in a run (`revive`), and what the run had not finished runs
# once more, said as such (`instrument`).
revived=
# Remember all ports for an emulator started anew, but only remove mappings
# this test added. A peer can already have set up the same port (e.g. ntfy).
reverse_target() {
    "$adb" reverse --list | awk -v port="tcp:$1" 'NF >= 2 && $(NF-1) == port { print $NF }'
}
reverse() {
    local target
    [[ "$1" =~ ^[0-9]+$ ]] || return 1
    target=$(reverse_target "$1") || return 1
    if [ -z "$target" ]; then
        "$adb" reverse --no-rebind "tcp:$1" "tcp:$1" > /dev/null || return 1
        # A previously borrowed mapping stays borrowed across a reboot.
        [[ " ${reversed[*]} " == *" $1 "* ]] || own_reverse[$1]=1
    elif [ "$target" != "tcp:$1" ]; then
        echo "android: tcp:$1 on $ANDROID_SERIAL already leads elsewhere" >&2
        return 1
    fi
    [[ " ${reversed[*]} " == *" $1 "* ]] || reversed+=("$1")
}
clear_reverses() {
    local p target failed=() changed=
    for p in "${reversed[@]}"; do
        [ -n "${own_reverse[$p]:-}" ] || continue
        if ! target=$(reverse_target "$p") ||
           { [ "$target" = "tcp:$p" ] && ! "$adb" reverse --remove "tcp:$p" > /dev/null; }; then
            echo "android: could not release tcp:$p on $ANDROID_SERIAL" >&2
            failed+=("$p")
        else
            unset 'own_reverse[$p]'
            if [ -n "$target" ] && [ "$target" != "tcp:$p" ]; then
                echo "android: tcp:$p on $ANDROID_SERIAL was remapped, leaving it alone" >&2
                changed=1
            fi
        fi
    done
    reversed=("${failed[@]}")
    [ "${#failed[@]}" -eq 0 ] && [ -z "$changed" ]
}
alive() {
    [ "$("$adb" get-state 2> /dev/null)" = device ] \
        && [ "$("$adb" shell getprop sys.boot_completed 2> /dev/null | tr -d '\r')" = 1 ]
}
# The device gone or no longer booted: if it is one of our emulators, and none was started
# again yet in this run, it is started again (scripts/android-emulators.sh restart, which
# wakes it, and keeps the dead one's log in .lab/emulator-deaths/ once it has its EXIT
# line), and the app is put back on it with the ports reversed as before: it comes back
# from its snapshot, without them.
revive() {
    local name
    case "$ANDROID_SERIAL" in
        emulator-5554) name=ex ;;
        emulator-5556) name=ex2 ;;
        *) return 1 ;;
    esac
    [ -z "$revived" ] || { echo "android: $ANDROID_SERIAL ($name) died a second time in this run: not started again" >&2; return 1; }
    revived=1
    echo "android: $ANDROID_SERIAL ($name) is gone; starting it again (its log goes to .lab/emulator-deaths/)" >&2
    # Ownership ends with the old emulator. Restore borrowed ports first,
    # even if a different port now leads somewhere else.
    local p failed= borrowed=() ours=()
    for p in "${reversed[@]}"; do
        if [ -n "${own_reverse[$p]:-}" ]; then ours+=("$p"); else borrowed+=("$p"); fi
    done
    own_reverse=()
    reversed=("${borrowed[@]}")
    scripts/android-emulators.sh restart "$name" >&2 || return 1
    for p in "${borrowed[@]}"; do reverse "$p" || failed=1; done
    [ -z "$failed" ] || return 1
    if [ -n "$installed" ]; then
        # (Under the build folder's lock: another run may be building the APKs just now.)
        exec 9> android/app/build/test-android.lock
        flock 9
        "$adb" install -r -t "$apk" > /dev/null \
            && "$adb" install -r -t "$test_apk" > /dev/null \
            || { exec 9>&-; return 1; }
        exec 9>&-
    fi
    for p in "${ours[@]}"; do reverse "$p" || return 1; done
}
alive || revive || { echo "$ANDROID_SERIAL is not there, or has not booted" >&2; exit 1; }

# What the device was built for, so that Gradle packs the core for that processor alone.
abi=$("$adb" shell getprop ro.product.cpu.abi | tr -d '\r')
# An emulator as the tests need it, whoever started it (scripts/android-emulators.sh says
# more): awake, as one that has just booted can be asleep, and then every test fails with
# "No compose hierarchies found"; without a keyboard on the screen; and with no system dialog
# over it: a launcher that once stopped answering leaves "not responding" standing, which
# holds the window's focus, so the app reads no clipboard, the back key closes no sheet and
# every wait for focus runs out (a whole round, 2026-11-26).
case "$ANDROID_SERIAL" in
    emulator-*)
        "$adb" shell 'input keyevent KEYCODE_WAKEUP; svc power stayon true; wm dismiss-keyguard
            settings put secure show_ime_with_hard_keyboard 0
            am broadcast -a android.intent.action.CLOSE_SYSTEM_DIALOGS' > /dev/null 2>&1 || true
        ;;
esac

# Whether a window has the focus on one of our emulators, with its home screen up; if none has,
# SystemUI is started anew. It can leave every window unseen (the home screen empty, the app's
# window at alpha 0): no window then gets the focus, and the first key a test presses ends the app
# after a minute, "Application does not have a focused window" (25 December 2026: the first test,
# and the same again in its second run). Its own su, not `adb root`: that starts adb's side of the
# device anew, and the reversed ports are gone.
focus() {
    local try wait
    case "$ANDROID_SERIAL" in emulator-5554|emulator-5556) ;; *) return 0 ;; esac
    for try in 1 2 3; do
        "$adb" shell input keyevent KEYCODE_HOME > /dev/null 2>&1 || true
        for wait in 1 2 3 4 5 6; do
            sleep 0.5
            # (Read to its end, not cut short by `grep -q`: pipefail would take that for a failure.)
            ! "$adb" shell dumpsys input 2> /dev/null | awk '/FocusedWindows:/ && !past { getline; past = 1; seen = /displayId=0, name=/ } END { exit !seen }' || return 0
        done
        [ "$try" -lt 3 ] || break
        echo "android: no window has the focus on $ANDROID_SERIAL; starting its SystemUI anew" >&2
        "$adb" shell "su 0 sh -c 'kill \$(pidof com.android.systemui)'" > /dev/null 2>&1 || true
        sleep 12
    done
    echo "android: still no window has the focus on $ANDROID_SERIAL" >&2
}
focus

kept=android/app/build/outputs/androidTest-results
# The port of the lab's ntfy server: NTFY_PORT in scripts/ex-peer.py.
ntfy_port=38480
mkdir -p "$kept"

# The app and its tests, built and put on the device. Gradle does no more than this: it
# cannot run its own `connectedDebugAndroidTest` twice at the same time in one folder, and
# so the tests are started on the device directly (see `instrument`). One run at a time
# builds and installs, as runs on other devices share the build folder; where nothing
# changed, Gradle is done in seconds.
put_on_device() {
    (cd android && ./gradlew --console=plain -q "-Psmaltino.abis=$abi" "${tested[@]}" "assemble${flavor^}${kind^}" "assemble${flavor^}${kind^}AndroidTest")
    installed=1
    "$adb" install -r -t "$apk" > /dev/null
    "$adb" install -r -t "$test_apk" > /dev/null
}
# (The lock is this script's, not for what it starts: Gradle's daemon lives on after it.)
exec 9> android/app/build/test-android.lock
flock 9
put_on_device 9>&-
exec 9>&-

# instrument NAME [-e ARGUMENT VALUE]…: one run of tests on the device, as Gradle would
# start it. What it found is said here as it goes and written to $kept/NAME.xml by
# scripts/android-results.py, which fails when a test did: this script then ends in
# failure. The app is as new before each run, as it was when Gradle installed it for each.
#
# When the emulator died in the middle of it, it is started again (`revive`) and the rest
# runs once more, as NAME-rerun: the test the run was cut off in and every test it had not
# begun (scripts/android-rest.py). That is said in NAME.died and in the line at the end, and
# NAME.xml stays as the cut run left it. The run then fails only for what failed in the
# second, or for a test that failed before the cut.
#
# Where it was the app that died, with the emulator well, the rest runs once more in the same
# way, but the run fails whatever comes of it: an app that dies is to be looked into.
quoted() {
    local command="am instrument -w -r" word
    # (Each word quoted for the device's shell: a test's name has a # in it.)
    for word in "$@" net.oele.smaltino.test/net.oele.smaltino.Runner; do
        command+=" '${word//\'/\'\\\'\'}'"
    done
    echo "$command"
}
# A test that hangs would hold the run for good: Compose waits without an end for an app that does
# not come to rest (2026-12-25: 47 minutes, on both emulators). When nothing was heard of a run
# for a quarter of an hour, what the app was doing is kept as NAME.stuck.txt and the app is
# ended: the run then goes on as after any app that died, with the tests that are left.
unstick() {
    local file=$kept/$1.txt minutes=${SMALTINO_ANDROID_STUCK:-15} nap= pid trace
    # (The nap goes with it: left behind, it would hold the locks this script was started under.)
    trap 'kill "$nap" 2> /dev/null; exit 0' TERM
    rm -f "$kept/$1.stuck.txt"
    while :; do
        sleep 30 & nap=$!
        wait "$nap"
        [ -n "$(find "$file" -mmin "+$minutes" 2> /dev/null)" ] || continue
        echo "android-$1: nothing heard for $minutes minutes, in $(sed -n 's/^INSTRUMENTATION_STATUS: test=//p' "$file" | tail -1): the app is ended"
        pid=$("$adb" shell pidof net.oele.smaltino 2> /dev/null | tr -d '\r' || true)
        if [ -n "$pid" ] && "$adb" shell "su 0 rm -f /data/anr/trace_*; su 0 kill -3 $pid" > /dev/null 2>&1; then
            # (Of this app and to its end: a busy one takes its time, and the newest trace there
            # was yesterday's once.)
            for _ in $(seq 30); do
                sleep 2
                trace=$("$adb" shell "su 0 grep -l -e '----- end $pid -----' /data/anr/trace_*" 2> /dev/null | tr -d '\r' | head -1 || true)
                [ -z "$trace" ] || break
            done
            [ -z "$trace" ] || "$adb" shell "su 0 cat $trace" > "$kept/$1.stuck.txt" 2> /dev/null || true
        fi
        "$adb" shell am force-stop net.oele.smaltino > /dev/null 2>&1 || true
        return 0
    done
}
last_ok=
instrument() {
    local name=$1$suffix ok=1 before=0 rest=() others=() died= earlier=
    shift
    # (One that died since the last run, between runs, is started again first.)
    # A reboot may leave a working device with only some mappings restored.
    # Do not run any more tests on it if recovery failed.
    alive || revive || { echo "android-$name: $ANDROID_SERIAL could not be restored" >&2; return 1; }
    "$adb" shell 'pm clear net.oele.smaltino; pm clear net.oele.smaltino.test' > /dev/null || true
    # (What a test that was cut off had set on the device, it never set back: large text, another
    # screen. The rest found the buttons of the bar under "More", 2026-12-26.)
    [ -z "${SMALTINO_ANDROID_RERUN:-}" ] \
        || "$adb" shell 'settings put system font_scale 1.0; wm size reset; wm density reset' > /dev/null || true
    # The device's log from here on: what the app said, and how it died if it did.
    "$adb" logcat -T 1 > "$kept/$name.logcat.txt" 2> /dev/null &
    logcat=$!
    unstick "$name" &
    watching=$!
    "$adb" shell -n "$(quoted "$@")" 2>&1 | tee "$kept/$name.txt" \
        | python3 scripts/android-results.py "android-$name" "$ANDROID_SERIAL" "$kept/$name.xml" "$expected_test" || ok=
    kill "$watching" 2> /dev/null || true
    wait "$watching" 2> /dev/null || true
    watching=
    kill "$logcat" 2> /dev/null || true
    wait "$logcat" 2> /dev/null || true
    logcat=
    if [ -z "$ok" ] && [ -z "${SMALTINO_ANDROID_RERUN:-}" ]; then
        if ! alive; then
            revive || { echo "android-$name: $ANDROID_SERIAL could not be restored" >&2; return 1; }
            died="the emulator ($ANDROID_SERIAL)"
        # (A run that came to its end says -1, whatever it found; one with no test begun, such
        # as of a class that is not there, has no rest.)
        elif ! grep -q '^INSTRUMENTATION_CODE: -1' "$kept/$name.txt" && grep -q '^INSTRUMENTATION_STATUS_CODE: 1' "$kept/$name.txt"; then
            died="the app"
            before=1
            focus
        fi
    fi
    if [ -n "$died" ]; then
        # Every test the run would have run, none of them run (-e log true), to know which
        # had not begun; then the same arguments without the run's own -e class, as the
        # second run names its classes itself.
        "$adb" shell -n "$(quoted -e log true "$@")" > "$kept/$name.listing.txt" 2>&1 || true
        while [ $# -gt 0 ]; do
            if [ "$1" = -e ] && [ "${2:-}" = class ]; then shift 3; continue; fi
            others+=("$1")
            shift
        done
        python3 scripts/android-rest.py "$kept/$name.txt" "$kept/$name.listing.txt" "$kept/$name.xml" \
            > "$kept/$name.rest" || { before=1; earlier=1; }
        mapfile -t rest < "$kept/$name.rest"
        # An empty listing after a disconnect can otherwise turn a failed
        # run into a success. Never retry a different test in its place.
        if [[ -n $expected_test && ${rest[0]:-} != "$expected_test" ]]; then
            echo "android-$name: $died died and could not confirm $expected_test for rerun" \
                | tee "$kept/$name.died" >&2
            status=1
            last_ok=
            return 0
        fi
        {
            echo "$died died in the middle of this run, cut off in ${rest[1]:-?} (${rest[2]:-?} tests had begun)"
            if [ -n "${rest[0]:-}" ]; then
                echo "it was started again; run once more as $name-rerun: the test cut off and those that had not begun, $(( $(tr -cd , <<< "${rest[0]}" | wc -c) + 1 )) in all"
            else
                echo "it was started again; no test was left to run once more"
            fi
            [ -z "$earlier" ] || echo "a test had failed before the cut: that failure stands"
        } | tee "$kept/$name.died" | sed "s/^/android-$name: /"
        # (Which ones, in the file alone.)
        [ -z "${rest[0]:-}" ] || tr , '\n' <<< "${rest[0]}" >> "$kept/$name.died"
        if [ -n "${rest[0]:-}" ]; then
            SMALTINO_ANDROID_RERUN=1 instrument "${name%"$suffix"}-rerun" "${others[@]}" -e class "${rest[0]}"
            ok=$last_ok
        else
            ok=1
        fi
        echo "android-$name: ${died^^} DIED IN THIS RUN; the rest ran once more and $([ -n "$ok" ] && echo passed || echo FAILED) (see $kept/$name.died)"
        [ "$before" -eq 0 ] || ok=
    fi
    [ -n "$ok" ] || status=1
    last_ok=$ok
}

# The test that takes a homeserver, and the SFU inside it, down and up again in the middle
# of a call. Against the lab's server for that (scripts/lab.sh, "restarts"), with a proxy
# of its own that restarts that one: the lab asaroton, which other runs may be using at the
# same time, is left alone.
restart_test() {
    local restarts rport rproxy reached p
    LAB_SERVER=restarts scripts/lab.sh start > /dev/null
    restarts=$(LAB_SERVER=restarts scripts/lab.sh url)
    rport=${restarts##*:}
    coproc PROXY { exec python3 scripts/lab-proxy.py "$restarts" 0 --follow-stdin --lab=restarts; }
    read -r rproxy <&"${PROXY[0]}"
    reached=("$rport" "$((rport + 880))" "$((rport + 881))" "${rproxy##*:}")
    for p in "${reached[@]}"; do reverse "$p"; done
    instrument "$1-restarts" -e smaltinoLab "$restarts" -e smaltinoSfu "$((rport + 880))" \
        -e smaltinoProxy "http://localhost:${rproxy##*:}" -e smaltinoRestarts 1 \
        -e class "net.oele.smaltino.CallsTest#aCallComesBackAfterTheServerOrTheSfuRestarts"
    stop_proxy
    clear_reverses
}

# Hold the shared restart lock in this shell across setup, both test runs
# and cleanup. Close its descriptor in everything the test starts.
with_restart_lock() {
    exec 7> .lab/test-android-restarts.lock
    restart_lock_open=1
    flock 7
    "$@" 7>&-
    exec 7>&-
    restart_lock_open=
}

run_server() {
    local server=$1
    LAB_SERVER=$server scripts/lab.sh start > /dev/null
    url=$(LAB_SERVER=$server scripts/lab.sh url)
    port=${url##*:}
    # The server listens on this machine. On the device the same address then leads here.
    reverse "$port"
    echo "android-$server on $ANDROID_SERIAL ($abi)"
    arguments=(-e smaltinoLab "$url")
    [ -z "${SMALTINO_ANDROID_TLS:-}" ] || arguments+=(-e smaltinoTls 1)
    # Pictures of the screens the tests pass through, kept on the device in
    # /sdcard/Download/smaltino-shots: adb pull fetches them.
    [ -z "${SMALTINO_ANDROID_SHOTS:-}" ] || arguments+=(-e smaltinoShots 1)
    # Every screen the tests act on is looked over for accessibility (see AppTest.kt); what
    # is found is in the device's log, `adb logcat -d -s smaltino-a11y`. SMALTINO_ANDROID_A11Y=off
    # leaves that out.
    [ "${SMALTINO_ANDROID_A11Y:-}" != off ] || arguments+=(-e smaltinoA11y off)
    # The test that restarts the lab's SFU and homeserver in the middle of a call runs only
    # when asked for: by itself, at the end (below), or with this when one class is asked for.
    if [ "$server" = restarts ] && [ "${SMALTINO_ANDROID_RESTARTS:-}" = 1 ]; then
        arguments+=(-e smaltinoRestarts 1)
    fi
    # One class of tests only, by its full name, for looking into one of them.
    [ -z "${SMALTINO_ANDROID_CLASS:-}" ] || arguments+=(-e class "$SMALTINO_ANDROID_CLASS")
    # The app started in another language (nl, es), as LanguageWalkTest's run below has it:
    # for a test that finds what it checks by the app's own words (`t`), with one class.
    [ -z "${SMALTINO_ANDROID_LANGUAGE:-}" ] || arguments+=(-e smaltinoLanguage "$SMALTINO_ANDROID_LANGUAGE")
    # The lab server that leaves sign-ins to an authentication service, if it is running
    # (scripts/lab-mas.sh start): for the test of what the sign-in form makes of it.
    if [ "$(scripts/lab-mas.sh status)" != stopped ]; then
        mas=$(scripts/lab-mas.sh url)
        auth=$(scripts/lab-mas.sh auth-url)
        reverse "${mas##*:}"
        reverse "${auth##*:}"
        arguments+=(-e smaltinoMas "$mas")
    fi
    # The lab asaroton with OAuth 2.0 (scripts/lab-oauth.sh start), if it is running: for the
    # tests of signing in with a QR code.
    if [ "$(scripts/lab-oauth.sh status)" != stopped ]; then
        oauth=$(scripts/lab-oauth.sh url)
        reverse "${oauth##*:}"
        arguments+=(-e smaltinoOauthLab "$oauth")
    fi
    # Calls: the lab asaroton has an SFU inside it (lab.sh says on which ports), which the
    # device reaches the same way: its signalling through the server's own port, its media
    # over TCP. The test of a call is left out where there is none.
    sfu=()
    # All four Asaroton fixtures enable the embedded SFU in lab.sh.
    if [[ $server == asaroton || $server == restarts || $server == next || $server == trial ]]; then
        sfu=("$((port + 880))" "$((port + 881))")
        for p in "${sfu[@]}"; do reverse "$p"; done
        arguments+=(-e smaltinoSfu "${sfu[0]}")
    fi
    # The lab proxy, on a port of its own choosing, for the test that needs a server
    # answered for.
    # (It also restarts the lab server for a test, which cannot do that from the device.)
    coproc PROXY { exec python3 scripts/lab-proxy.py "$url" 0 --follow-stdin "--lab=$server"; }
    read -r proxy <&"${PROXY[0]}"
    proxy_port=${proxy##*:}
    reverse "$proxy_port"
    arguments+=(-e smaltinoProxy "http://localhost:$proxy_port")
    # The lab's ntfy server (scripts/ex-peer.py starts it), where it runs, on a device that
    # has the ntfy app: for the test with a real UnifiedPush distributor (NtfyTest). The device
    # reaches it at the same address. The lab asaroton reaches it at 127.0.0.2, the one
    # address of this machine that it calls (lab.sh); the lab Synapse reaches nothing here,
    # and the test plays its part. A reversal that was there before (ex-peer.py's) stays.
    if [ -n "$("$adb" shell pm path io.heckel.ntfy 2> /dev/null)" ] \
        && curl -fsS -m 3 -o /dev/null "http://127.0.0.1:$ntfy_port/v1/health" 2> /dev/null; then
        reverse "$ntfy_port"
        arguments+=(-e smaltinoNtfy "http://localhost:$ntfy_port")
        [ "$server" != asaroton ] || arguments+=(-e smaltinoNtfyGateway "http://127.0.0.2:$ntfy_port/_matrix/push/v1/notify")
    fi
    instrument "$server" "${arguments[@]}"
    # And once more, the app started in another language, for the one test that walks
    # through everything that switches (LanguageWalkTest): unless one class was asked for.
    # (Where two devices share the servers, on the first of them.)
    if [ -z "${SMALTINO_ANDROID_CLASS:-}" ] && [ "$server" = "${servers[0]}" ] && [ "${SMALTINO_ANDROID_PART:-0}" = 0 ]; then
        instrument "$server-nl" -e smaltinoLab "$url" -e smaltinoLanguage nl \
            -e class net.oele.smaltino.LanguageWalkTest
    fi
    stop_proxy
    clear_reverses
}

for server in "${servers[@]}"; do
    if [ "$server" = restarts ]; then
        with_restart_lock run_server "$server"
    else
        run_server "$server"
    fi
    # Last: the test that restarts a server (see `restart_test`). One at a time on the
    # whole machine, whatever the device: there is one such server.
    if [ -z "${SMALTINO_ANDROID_CLASS:-}" ] && [ "$server" = asaroton ]; then
        with_restart_lock restart_test "$server"
    fi
done
exit "$status"
