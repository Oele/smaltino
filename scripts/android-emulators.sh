#!/usr/bin/env bash
# The emulators that the Android tests run on (scripts/test-android.sh): starts them, wakes
# them, says how they are. With both up, the two lab servers' tests run at the same time.
#
#   scripts/android-emulators.sh start [NAME…]   start those that adb does not show, wait
#                                                until they have booted, wake them
#   scripts/android-emulators.sh status          one line for each
#   scripts/android-emulators.sh stop NAME       one of them down; what is on it stays, and
#                                                a start after it takes a minute or so
#   scripts/android-emulators.sh restart NAME    down and up again: for one that hangs.
#                                                Neither while a test runs on it
#
#   ex    on port 5554, to adb `emulator-5554`
#   ex2   on port 5556, to adb `emulator-5556`: made here, the first time it is started, as
#         a copy of how ex is defined (the same system image and device), with nothing on it
#   auto  on port 5558, to adb `emulator-5558`: for Android Auto's desktop head unit only
#         (docs/ANDROID-AUTO-LAB.md), and started only when named. Made here as ex is
#         defined, but with the system image that has Google Play (google_apis_playstore),
#         as Android Auto comes from there alone; a Google account is signed in on it
#
# ex itself is not made here, and never made again: it holds data that is needed. What it
# is stands in its config.ini: a Pixel 6 with Android 15 (the system image android-35,
# google_apis, x86_64), four cores, 4 GB of memory, 8 GB of storage, two cameras and a
# keyboard.
#
# An emulator has no window and draws on the graphics card, through the machine's shared
# headless display (~/.local/bin/with-emu-display, which starts that display if it is not
# there). Without that program it draws in software, slower: `-gpu swiftshader_indirect`.
# What an emulator says while it runs is in .lab/emulator-NAME.log.
#
# A freshly booted emulator can be asleep, and then every test fails with "No compose
# hierarchies found": so each one is woken, told to stay awake, and its keyguard dismissed.
# And it is told to keep the keyboard off the screen, as an emulator with a keyboard of keys
# may (`show_ime_with_hard_keyboard`). ex has it so, and the tests have only ever run that
# way: a new emulator shows Gboard over the lower half of a conversation, and on ex2's
# first run two tests that touch a picture there did not find it (21 November 2026; with
# the keyboard off they passed).
#
# The rules on a machine where others run emulators too:
#   - Never stop or restart the user unit emu-display.service: every emulator on the
#     machine draws on it, and all of them would lose their graphics.
#   - Never kill a netsimd: the emulators share one.
#   - Other projects' emulators are not ours to touch, and adb may show them: always name
#     the device that is meant (`adb -s`, ANDROID_SERIAL), as everything here does.
#   - Never wipe ex, and never make it anew.
#   - Whether an emulator runs is what `adb devices` says. Not `pgrep -f qemu-system`: that
#     also finds the shell that asks.
set -euo pipefail
cd "$(dirname "$0")/.."
export ANDROID_HOME="${ANDROID_HOME:-$HOME/android-sdk}"
# (systemd-run --user, also from cron.)
export XDG_RUNTIME_DIR=${XDG_RUNTIME_DIR:-/run/user/$(id -u)}
export DBUS_SESSION_BUS_ADDRESS=${DBUS_SESSION_BUS_ADDRESS:-unix:path=$XDG_RUNTIME_DIR/bus}
adb=$ANDROID_HOME/platform-tools/adb
avds="${ANDROID_AVD_HOME:-$HOME/.android/avd}"
display=$HOME/.local/bin/with-emu-display
# Where the emulator itself comes from: the SDK's, unless SMALTINO_EMULATOR_SDK names another
# SDK folder with the package "emulator" in it (sdkmanager --sdk_root=DIR --install emulator,
# with DIR/system-images a link to the SDK's own). Emulator 37.2.13 crashes in gfxstream
# within minutes of opening and closing apps (.lab/emustab/); 37.3.10 did not.
emulator_sdk=${SMALTINO_EMULATOR_SDK:-$ANDROID_HOME}
# What `start` starts when it is named nothing: auto is for one lab alone, and only named.
all=(ex ex2)
known=(ex ex2 auto)

port() {
    case "$1" in
        ex) echo 5554 ;;
        ex2) echo 5556 ;;
        auto) echo 5558 ;;
        *) echo "no emulator of ours is called $1 (there are: ${known[*]})" >&2; exit 2 ;;
    esac
}

# How adb has it: device, offline, or nothing when it is not there.
state() { "$adb" devices | awk -v serial="emulator-$(port "$1")" '$1 == serial { print $2 }'; }

booted() { [ "$("$adb" -s "emulator-$(port "$1")" shell getprop sys.boot_completed 2> /dev/null | tr -d '\r')" = 1 ]; }

# ex2 is ex's definition under another name: what it runs and what device it is. What is
# on ex (its data) is not copied.
define() {
    [ ! -f "$avds/$1.avd/config.ini" ] || return 0
    [ "$1" != ex ] || { echo "the AVD ex is not there, and is not made here: see the top of $0" >&2; exit 1; }
    [ -f "$avds/ex.avd/config.ini" ] || { echo "the AVD ex, which $1 is a copy of, is not there" >&2; exit 1; }
    mkdir -p "$avds/$1.avd"
    cp "$avds/ex.avd/config.ini" "$avds/$1.avd/config.ini"
    sed "s|ex\.avd|$1.avd|" "$avds/ex.ini" > "$avds/$1.ini"
    if [ "$1" = auto ]; then
        # The same Android with Google Play: its system image comes through the SDK manager.
        local image
        image=$(sed -n 's|^image\.sysdir\.1=\(.*\)/google_apis/\(.*\)$|\1/google_apis_playstore/\2|p' "$avds/ex.avd/config.ini")
        [ -n "$image" ] && [ -d "$ANDROID_HOME/$image" ] || {
            rm -rf "$avds/$1.avd" "$avds/$1.ini"
            echo "auto needs the system image with Google Play: sdkmanager --install \"$(tr / ';' <<< "${image%/}")\"" >&2
            exit 1
        }
        sed -i -e "s|^image\.sysdir\.1=.*|image.sysdir.1=$image|" -e 's/^PlayStore\.enabled=.*/PlayStore.enabled=yes/' \
            -e 's/^tag\.id=.*/tag.id=google_apis_playstore/' -e 's/^tag\.ids=.*/tag.ids=google_apis_playstore/' \
            -e 's/^tag\.display=.*/tag.display=Google Play/' -e 's/^tag\.displaynames=.*/tag.displaynames=Google Play/' \
            "$avds/$1.avd/config.ini"
        echo "$1: made, as ex is defined but with Google Play ($image)"
        return
    fi
    echo "$1: made, as a copy of how ex is defined"
}

wake() {
    local serial
    serial="emulator-$(port "$1")"
    "$adb" -s "$serial" shell input keyevent KEYCODE_WAKEUP
    "$adb" -s "$serial" shell svc power stayon true
    "$adb" -s "$serial" shell wm dismiss-keyguard
    "$adb" -s "$serial" shell settings put secure show_ime_with_hard_keyboard 0
    # A system dialog left standing ("not responding") holds the window's focus: closed.
    "$adb" -s "$serial" shell am broadcast -a android.intent.action.CLOSE_SYSTEM_DIALOGS > /dev/null
}

# How high the status bar is and how high the camera's cutout asks it to be, in pixels
# ("128 128"); nothing while the window manager does not say.
bars() {
    "$adb" -s "emulator-$(port "$1")" shell dumpsys window displays 2> /dev/null | tr -d '\r' | awk '
        !cut && match($0, /DisplayCutout\{insets=Rect\([0-9]+, [0-9]+/) { split(substr($0, RSTART, RLENGTH), c, ", "); cut = c[2] }
        !bar && match($0, /type=statusBars frame=\[0,0\]\[[0-9]+,[0-9]+/) { n = split(substr($0, RSTART, RLENGTH), b, ","); bar = b[n] }
        END { if (bar && cut) print bar, cut }' || true
}

# On a busy machine SystemUI can come up without the device's own resources: a status bar half
# as high as the camera's cutout (63 instead of 128 pixels, 24 December 2026). Then every test
# that opens a picture fails with "Compose did not get idle". SystemUI started anew has them.
# (Not `adb reboot`: the emulator crashed minutes after one. Not on auto, which has no root.)
mend_status_bar() {
    local name=$1 serial bar cut tries=0
    serial="emulator-$(port "$name")"
    [ "$name" != auto ] || return 0
    while read -r bar cut < <(bars "$name") && [ "$bar" -lt "$cut" ]; do
        [ "$tries" -lt 3 ] || { echo "$name: its status bar stays $bar high, under a camera of $cut" >&2; return 1; }
        tries=$((tries + 1))
        echo "$name: its status bar is $bar high, under a camera of $cut: SystemUI anew"
        "$adb" -s "$serial" root > /dev/null && timeout 30 "$adb" -s "$serial" wait-for-device || true
        "$adb" -s "$serial" shell 'kill $(pidof com.android.systemui)' || true
        sleep 12
        "$adb" -s "$serial" unroot > /dev/null && timeout 30 "$adb" -s "$serial" wait-for-device || true
        wake "$name"
    done
}

# What draws for it: the card's name, or SwiftShader when it fell back to software.
draws() { "$adb" -s "emulator-$(port "$1")" shell dumpsys SurfaceFlinger 2> /dev/null | tr -d '\r' | sed -n 's/^ *GLES: *//p' | head -1; }

start() {
    local name=$1 log=.lab/emulator-$1.log began=$SECONDS
    if [ -n "$(state "$name")" ]; then
        # There already: a moment for one that another start has not seen through yet.
        for _ in $(seq 60); do ! booted "$name" || break; sleep 1; done
        booted "$name" || { echo "$name: adb shows it ($(state "$name")), but it has not booted: restart it" >&2; return 1; }
        wake "$name"
        mend_status_bar "$name" || return 1
        echo "$name: was running; woken"
        return
    fi
    define "$name"
    launch "$name" || return 1
    wake "$name"
    mend_status_bar "$name" || return 1
    echo "$name: started in $((SECONDS - began)) s; woken; draws on $(draws "$name")"
}

# The emulator's own start, until it has booted.
launch() {
    local name=$1 log=.lab/emulator-$1.log began=$SECONDS
    mkdir -p .lab
    # What the last one said is kept beside it: an emulator that died tells why there, and a
    # start after it would otherwise write over it. One that did not end with "EXIT status=0"
    # (see below) died, or was killed: its log is kept in .lab/emulator-deaths/ as well,
    # under the time it ended, as .before only lasts until the next start.
    if [ -s "$log" ]; then
        if ! tail -1 "$log" | grep -q ' EXIT status=0$'; then
            mkdir -p .lab/emulator-deaths
            cp "$log" ".lab/emulator-deaths/$name-$(date -r "$log" +%Y%m%d-%H%M%S).log"
        fi
        mv -f "$log" "$log.before"
    fi
    # Always a whole start, and no memory saved when it is stopped (-no-snapshot): what was
    # saved on a busy disk did not load, three times on 25 December 2026, after which the
    # emulator crashed or hung. A whole start takes a minute or so. What is on it stays.
    local command=("$emulator_sdk/emulator/emulator" -avd "$name" -no-window -no-audio -no-boot-anim -no-snapshot -port "$(port "$name")")
    if [ -x "$display" ]; then
        command=("$display" "${command[@]}" -gpu host)
    else
        command+=(-gpu swiftshader_indirect)
    fi
    # On its own: a user unit of its own, smaltino-emulator-NAME, so that it outlives this
    # script and the session that ran it, and is no part of whatever started it (a helper's
    # unit, stopped or killed, took its processes with it, the emulator among them). The
    # journal says how it ended: `journalctl --user -u smaltino-emulator-ex2`.
    # Each line of its log begins with the time it was said, and the last line says how it
    # ended: "EXIT status=0" when it was told to stop, a signal when it died (SIGSEGV: it
    # crashed; SIGABRT: it gave up on itself, as on a thread that hangs; SIGKILL: killed).
    # (stdbuf: line by line, so that the times are right, and nothing is lost in a buffer
    # when it crashes. --expand-environment=no: systemd would otherwise put its own
    # environment in for the script's ${…}.)
    # Told to stop, it kills itself when it is not done in 20 seconds, as on a busy machine it
    # may not be: so it is given more.
    local unit=smaltino-emulator-$name
    systemctl --user reset-failed "$unit" 2> /dev/null || true
    # The netsimd that the emulators share was started by the first of them, and is in its unit.
    # It lives on when that emulator is stopped, and kept its unit loaded: the next start of it
    # failed ("was already loaded", 25 December 2026). So it is given a scope of its own.
    local pid group
    if group=$(systemctl --user show -P ControlGroup "$unit") && [ -n "$group" ] &&
        ! systemctl --user is-active --quiet "$unit"; then
        while read -r pid; do
            [ "$(cat "/proc/$pid/comm" 2> /dev/null)" = netsimd ] || continue
            busctl --user --quiet call org.freedesktop.systemd1 /org/freedesktop/systemd1 \
                org.freedesktop.systemd1.Manager StartTransientUnit 'ssa(sv)a(sa(sv))' \
                "smaltino-netsimd-$pid.scope" fail 3 PIDs au 1 "$pid" Slice s smaltino.slice \
                CollectMode s inactive-or-failed 0 || true
        done < "/sys/fs/cgroup$group/cgroup.procs"
        # (The unit goes once it is empty: after a crash that takes a while, and 4 seconds were
        # too few on 26 December 2026.)
        for _ in $(seq 150); do [ "$(systemctl --user show -P LoadState "$unit")" = loaded ] || break; sleep 0.2; done
    fi
    # In smaltino.slice with the other lab units, so that a machine shared with other work can
    # cap them all at once (`systemctl --user set-property smaltino.slice MemoryHigh=…`).
    systemd-run --user --quiet --collect --expand-environment=no --unit="$unit" -p KillMode=process \
        --slice=smaltino.slice \
        --setenv=ANDROID_HOME="$emulator_sdk" --setenv=ANDROID_SDK_ROOT="$emulator_sdk" \
        --setenv=ANDROID_EMULATOR_WAIT_TIME_BEFORE_KILL=150 \
        ${ANDROID_AVD_HOME:+--setenv=ANDROID_AVD_HOME="$ANDROID_AVD_HOME"} \
        bash -c 'log=$1; shift
            echo "$(date "+%F %T") START $*" > "$log"
            stdbuf -oL -eL "$@" < /dev/null 2>&1 | while IFS= read -r line; do printf "%(%T)T %s\n" -1 "$line"; done >> "$log"
            s=${PIPESTATUS[0]} sig=
            [ "$s" -le 128 ] || sig=" signal=SIG$(kill -l "$s")"
            echo "$(date "+%F %T") EXIT status=$s$sig" >> "$log"
            exit "$s"' emulator "$PWD/$log" "${command[@]}"
    # A first start of all takes minutes.
    for _ in $(seq 360); do
        ! booted "$name" || break
        systemctl --user is-active --quiet "$unit" || { echo "$name: the emulator gave up, see $log:" >&2; tail -5 "$log" >&2; return 1; }
        sleep 1
    done
    booted "$name" || { echo "$name: not booted after $((SECONDS - began)) s, see $log" >&2; return 1; }
}

# Down, told through its own console: never by a signal to a process found by name.
stop() {
    local name=$1 serial
    serial="emulator-$(port "$name")"
    [ -n "$(state "$name")" ] || { echo "$name: was not running"; return 0; }
    "$adb" -s "$serial" shell svc power stayon false 2> /dev/null || true
    # (What Android has not written yet, first: it goes as with the power cut.)
    timeout 60 "$adb" -s "$serial" shell sync 2> /dev/null || true
    "$adb" -s "$serial" emu kill > /dev/null 2>&1 || true
    # It holds the AVD's lock until it is gone: the lock names its process. (One that was
    # killed leaves the lock behind, of a process that is no more.)
    local lock=$avds/$name.avd/hardware-qemu.ini.lock holder
    for _ in $(seq 180); do
        if [ -z "$(state "$name")" ]; then
            holder=$(cat "$lock" 2> /dev/null || true)
            [[ "$holder" =~ ^[0-9]+$ ]] && kill -0 "$holder" 2> /dev/null || { echo "$name: stopped"; return 0; }
        fi
        sleep 1
    done
    echo "$name: still there three minutes after it was told to stop" >&2
    return 1
}

case "${1:-}" in
    start)
        shift
        [ $# -gt 0 ] || set -- "${all[@]}"
        for name in "$@"; do port "$name" > /dev/null; done
        # Side by side: a start waits most of its time.
        failed=0
        pids=()
        for name in "$@"; do start "$name" & pids+=($!); done
        for pid in "${pids[@]}"; do wait "$pid" || failed=1; done
        exit "$failed"
        ;;
    status)
        for name in "${known[@]}"; do
            case "$(state "$name")" in
                device)
                    if booted "$name"; then
                        echo "$name: running as emulator-$(port "$name"), draws on $(draws "$name")"
                    else
                        echo "$name: running as emulator-$(port "$name"), still booting"
                    fi
                    ;;
                "") if [ -f "$avds/$name.avd/config.ini" ]; then echo "$name: stopped"; else echo "$name: not made yet"; fi ;;
                *) echo "$name: adb shows emulator-$(port "$name") as $(state "$name")" ;;
            esac
        done
        ;;
    stop | restart)
        [ $# -eq 2 ] || { echo "$1 takes one name (${known[*]})" >&2; exit 2; }
        port "$2" > /dev/null
        stop "$2"
        [ "$1" = stop ] || start "$2"
        ;;
    *)
        echo "usage: $0 start [NAME…] | status | stop NAME | restart NAME" >&2
        exit 2
        ;;
esac
