#!/usr/bin/env bash
# Run the standalone clients with a private lab, fake devices and no network.
set -euo pipefail
tmp=$(mktemp -d)
tmp=$(cd "$tmp" && pwd -P)
trap 'rm -rf -- "$tmp"' EXIT
mkdir -p "$tmp"/{.lab,bin,scripts,web,crates/smaltino-core}
cp "$(dirname "$0")"/{loop,fuzz,ex-peer-tests}.sh "$tmp/scripts/"
cd "$tmp"
for tool in bash basename cat cmp cp date dirname find flock grep head mkdir mv rm sed seq sort sync tail wc awk true env; do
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
        echo "$LAB_SERVER $1" >> "$ROOT/calls"
        if [[ $1 == url ]]; then echo "http://$LAB_SERVER.invalid"; fi ;;
    curl) echo '{}' ;;
    python3) cat >/dev/null; echo test ;;
    ex-peer.py) ;;
    cargo)
        if [[ $RUNNER == loop ]]; then echo 'Executable tests (probe)'
        elif [[ " $* " != *' --no-run '* ]]; then echo "$SMALTINO_LAB_URL" >> "$ROOT/calls"; fi ;;
    pnpm) echo 'seed 1'; echo "$SMALTINO_LAB_URL" >> "$ROOT/calls" ;;
    probe) echo "$SMALTINO_LAB_URL" >> "$ROOT/calls" ;;
    *) exit 99 ;;
esac
STUB
chmod +x probe
for cmd in scripts/lab.sh scripts/ex-peer.py bin/{cargo,pnpm,curl,python3}; do ln -s ../probe "$cmd"; done
for server in restarts trial; do
    expected=0
    if [[ $server == restarts ]]; then expected=42; fi
    for runner in loop fuzz ex-peer-tests; do
        case $runner in
            loop) args=(core 1) ;;
            fuzz) args=(web 1) ;;
            ex-peer-tests) args=("$server") ;;
        esac
        : > calls
        timeout 10 env -i PATH="$PWD/bin" ROOT="$PWD" EXPECTED="$expected" RUNNER="$runner" \
            LAB_SERVER="$server" SMALTINO_LOOP_SERVERS="$server" SMALTINO_LOOP_STRANDS=1 SMALTINO_SOAK=1 \
            /bin/bash "scripts/$runner.sh" "${args[@]}" >out 2>err || { cat out err >&2; exit 1; }
        grep -Fxq "$server start" calls
        grep -Fxq "http://$server.invalid" calls
        flock -n .lab/test-android-restarts.lock true
        flock -n .lab/test-android-emulator-5556.lock true
    done
done
if [[ -s errors ]]; then cat errors >&2; exit 1; fi
