#!/usr/bin/env bash
# A busy device may be skipped. A worker returning the same status must never be rerun.
# Exercise only device selection with a fake adb and flock.
set -euo pipefail
tmp=$(mktemp -d)
tmp=$(cd "$tmp" && pwd -P)
trap 'rm -rf -- "$tmp"' EXIT
runner=${1:-"$(dirname "$0")/test-android.sh"}
grep -q '^# From here on: one device,' "$runner"
mkdir "$tmp"/{bin,scripts,platform-tools}
sed -e '/^# From here on: one device,/,$d' -e 's|scripts/test-android.sh|scripts/runner.sh|g' "$runner" > "$tmp/scripts/runner.sh"
cd "$tmp"
for tool in bash dirname mkdir awk sort grep; do ln -s "$(command -v "$tool")" "bin/$tool"; done
cat >> scripts/runner.sh <<'WORKER'
[[ $SMALTINO_ANDROID_LOCKED == 1 && $SMALTINO_ANDROID_MINIFIED == 1 && $# == 1 && $1 == restarts ]]
echo "$ANDROID_SERIAL" >> workers
echo started
echo diagnostic >&2
exit "$RESULT"
WORKER
cat > platform-tools/adb <<'ADB'
#!/bin/bash
[[ $* == devices ]] || exit 96
printf 'Devices attached\nemulator-5554 device\nemulator-5556 device\n'
ADB
cat > bin/flock <<'FLOCK'
#!/bin/bash
set -euo pipefail
if [[ $1 == -o ]]; then
    echo wait >> choices
    shift 2
else
    [[ "$1 $2 $3 $4" == '-n -E 75 -o' ]]
    case "$5" in
        .lab/test-android.lock) echo first >> choices; rc=$FIRST ;;
        .lab/test-android-emulator-5556.lock) echo second >> choices; rc=$SECOND ;;
        *) exit 97 ;;
    esac
    [[ $rc == 0 ]] || exit "$rc"
    shift 5
fi
exec "$@"
FLOCK
chmod +x scripts/runner.sh platform-tools/adb bin/flock

check() {
    local rc=0
    : > choices
    : > workers
    env -i HOME="$PWD" ANDROID_HOME="$PWD" PATH="$PWD/bin" ANDROID_SERIAL="$1" \
        FIRST="$2" SECOND="$3" RESULT="$4" scripts/runner.sh --minified restarts >out 2>err || rc=$?
    if [[ $rc != "$5" || $(<choices) != "$6" || $(<workers) != "$7" ]]; then
        printf 'Unexpected worker selection (status %s)\n' "$rc" >&2
        cat choices workers err >&2
        exit 1
    fi
    if [[ -n $7 ]]; then
        [[ $(<out) == started && $(grep -cx diagnostic err) == 1 ]]
    else
        [[ ! -s out ]]
    fi
}
for result in 75 1 0; do
    check emulator-5554 0 0 "$result" "$result" first emulator-5554
    check '' 0 0 "$result" "$result" first emulator-5554
    check '' 75 0 "$result" "$result" $'first\nsecond' emulator-5556
    check '' 75 75 "$result" "$result" $'first\nsecond\nwait' emulator-5554
done
check '' 69 0 0 69 first ''
