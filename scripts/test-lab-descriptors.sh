#!/usr/bin/env bash
# Check descriptor inheritance during lab startup without starting a lab.
set -euo pipefail
tmp=$(mktemp -d)
tmp=$(cd "$tmp" && pwd -P)
trap 'rm -rf -- "$tmp"' EXIT
# Just the background launch and PID recording, with a substitute nohup.
sed -n '/^    noegress_build$/,/^    echo \$! > /p' "$(dirname "$0")/lab.sh" > "$tmp/launch"
grep -q 'nohup "\$ASAROTON_BIN" --config ' "$tmp/launch"
grep -q '^    echo \$! > ' "$tmp/launch"
cd "$tmp"
mkdir .lab fixture bin
mkfifo ready release
cat > bin/nohup <<'PROBE'
#!/bin/bash
set -eu
[[ $# == 3 && $1 == dummy && $2 == --config && $3 == "$expected" ]]
[[ -v LD_PRELOAD && -z $LD_PRELOAD ]]
echo "$BASHPID" >&4
read -r -t 10 end <&5
[[ $end == done ]]
PROBE
chmod +x bin/nohup
unset LD_PRELOAD
noegress_build() { NOEGRESS=; }
ASAROTON_BIN=dummy
exec 4<> ready 5<> release

busy() {
    local rc=0
    flock -n -E 42 "$@" true || rc=$?
    [[ $rc == 42 ]]
}

check() (
    LAB=$PWD/$1
    SERVER=$2
    export expected="$LAB/$SERVER.toml"
    # Two distinct lock descriptions and extra aliases on high descriptors.
    exec 7>> .lab/lab-users.lock 9>> "$LAB/test-android-restarts.lock"
    flock -sn 7
    flock -xn 9
    exec 37>&7 55>&9
    PATH=$PWD/bin source ./launch
    pid=$!
    read -r -t 5 seen <&4
    [[ $seen == "$pid" && $(<"$LAB/$SERVER.pid") == "$pid" ]]
    # Do not unlock the parent's description. The child should just close its copies.
    result=0
    busy -x .lab/lab-users.lock || result=1
    busy -s "$LAB/test-android-restarts.lock" || result=1
    exec 7>&- 9>&- 37>&- 55>&-
    flock -xn .lab/lab-users.lock true || result=1
    flock -xn "$LAB/test-android-restarts.lock" true || result=1
    echo done >&5
    wait "$pid"
    if (( result )); then
        echo "$SERVER changed a parent lock or inherited it" >&2
        exit 1
    fi
)
check .lab restarts
check fixture asaroton
