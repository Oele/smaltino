#!/usr/bin/env bash
# The Android app's screenshots, for Google Play and the website: a phone of 1080 by 2160 (the
# emulator emulator-5554 set to that size for the run: Google Play takes no side longer than
# twice the other), with a clean status bar (the system's demo mode: 9:41, full battery and
# Wi-Fi, no notifications), light and dark, in a new demo world on the lab asaroton. Into
# $OUT/play/phone/ (lib.sh says where $OUT is). The emulator's size and status bar are put back
# afterwards, and the app taken off it again.
#
#   scripts/store-shots/android.sh
#
# Builds the app first (scripts/build-android.sh --dev --only x86_64), unless
# STORE_SHOTS_NO_BUILD=1. Takes the desktop's test locks and emulator-5554's, as
# scripts/test-android.sh does.
. "$(dirname "$0")/lib.sh"
export ANDROID_HOME="${ANDROID_HOME:-$HOME/android-sdk}"
if [ -z "${JAVA_HOME:-}" ] && [ -x "$ANDROID_HOME/jdk/bin/java" ]; then
    export JAVA_HOME="$ANDROID_HOME/jdk"
fi
export ANDROID_SERIAL=emulator-5554
adb=$ANDROID_HOME/platform-tools/adb

# What runs on the emulator, with the locks held (this script again, so that the world's maker
# runs beside it outside them).
if [ "${1:-}" = --on-emulator ]; then
    seed android 1
    ZONE=$(morning_zone)
    said=/data/local/tmp/store-shots-said
    shots=/sdcard/Download/smaltino-store-shots
    port=${LAB_URL##*:}
    demo() { "$adb" shell am broadcast -a com.android.systemui.demo -e command "$@" > /dev/null; }
    put_back() {
        [ -z "${watcher:-}" ] || kill "$watcher" 2> /dev/null || true
        demo exit || true
        "$adb" shell settings put global sysui_demo_allowed 0 || true
        "$adb" shell wm size reset || true
        "$adb" shell rm -f "$said" || true
        "$adb" shell rm -rf "$shots" || true
        "$adb" reverse --remove "tcp:$port" 2> /dev/null || true
        "$adb" uninstall net.oele.smaltino.test > /dev/null 2>&1 || true
        "$adb" uninstall net.oele.smaltino > /dev/null 2>&1 || true
    }
    trap 'put_back; seed_done || true' EXIT
    trap 'exit 1' INT TERM
    # Awake, without a keyboard on the screen, and with no system dialog over it (as
    # scripts/test-android.sh has it).
    "$adb" shell 'input keyevent KEYCODE_WAKEUP; svc power stayon true; wm dismiss-keyguard
        settings put secure show_ime_with_hard_keyboard 0
        am broadcast -a android.intent.action.CLOSE_SYSTEM_DIALOGS' > /dev/null 2>&1 || true
    (cd android && ./gradlew --console=plain -q -Psmaltino.abis=x86_64 assembleWebsiteDebug assembleWebsiteDebugAndroidTest)
    "$adb" install -r -t android/app/build/outputs/apk/website/debug/app-website-debug.apk > /dev/null
    "$adb" install -r -t android/app/build/outputs/apk/androidTest/website/debug/app-website-debug-androidTest.apk > /dev/null
    "$adb" shell 'pm clear net.oele.smaltino; pm clear net.oele.smaltino.test' > /dev/null
    "$adb" reverse "tcp:$port" "tcp:$port" > /dev/null
    "$adb" shell "rm -f $said; rm -rf $shots"
    # A phone's proportions, and a status bar as in every store's pictures.
    "$adb" shell wm size 1080x2160
    "$adb" shell settings put global sysui_demo_allowed 1
    demo enter
    demo clock -e hhmm 0941
    demo battery -e level 100 -e plugged false
    demo network -e wifi show -e level 4 -e fully true
    demo network -e mobile hide
    demo notifications -e visible false
    # Word to the test once everything is said.
    (
        until python3 -c 'import json,sys; sys.exit(0 if json.load(open(sys.argv[1]))["said"] else 1)' "$WORLD" 2> /dev/null; do sleep 2; done
        "$adb" shell touch "$said"
    ) &
    watcher=$!
    command="am instrument -w -r"
    for word in -e class net.oele.smaltino.StoreShotsTest -e smaltinoLab "$LAB_URL" -e smaltinoA11y off \
        -e storeShotsUser "$(world username)" -e storeShotsPassword "$(world password)" \
        -e storeShotsKey "$(world recovery_key)" -e storeShotsZone "$ZONE" \
        net.oele.smaltino.test/net.oele.smaltino.Runner; do
        command+=" '${word//\'/\'\\\'\'}'"
    done
    "$adb" shell -n "$command" 2>&1 | tee "$OUT/android-instrument.txt"
    # (What was taken, also where the test failed: the screen then is among them.)
    rm -rf "$OUT/play/phone"
    mkdir -p "$OUT/play"
    "$adb" pull "$shots" "$OUT/play/phone" > /dev/null || true
    # (Google Play takes PNGs of 24 bits: the screen's alpha channel, all opaque, taken off.)
    for shot in "$OUT"/play/phone/*.png; do
        [ -e "$shot" ] && magick "$shot" -background white -alpha remove -alpha off "$shot"
    done
    grep -q '^OK (1 test)' "$OUT/android-instrument.txt" || { echo "the test did not pass: $OUT/android-instrument.txt" >&2; exit 1; }
    exit 0
fi

[ -n "${STORE_SHOTS_NO_BUILD:-}" ] || scripts/build-android.sh --dev --only x86_64
(cd web && pnpm install --frozen-lockfile > /dev/null)
make_assets
status=0
locked flock -o "$LAB/test-android.lock" "$0" --on-emulator || status=1
[ "$status" -eq 0 ] && echo "pictures: $OUT/play/phone/"
exit "$status"
