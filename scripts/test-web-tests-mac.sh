#!/usr/bin/env bash
# Run the Mac web driver with a local stand-in for the SSH lane and its clients.
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
mkdir -p "$tmp"/{scripts,bin,web/src/wasm,web/public/core,web/e2e}
cp "$(dirname "$0")/web-tests-mac.sh" "$tmp/scripts/"
cd "$tmp"
for tool in bash cat cut dirname grep mkdir paste python3 rm sed seq sha256sum; do
    ln -s "$(type -P "$tool")" "bin/$tool"
done
for tool in curl rsync; do ln -s "$(type -P true)" "bin/$tool"; done
echo core > web/public/core/core.js
echo wasm > web/src/wasm/smaltino_web_bg.wasm
: > web/e2e/empty.spec.ts
echo 'timing_note() { echo "$1" >> timing; }' > scripts/timing.sh
printf '#!/bin/sh\necho 1200\n' > bin/date
cat > bin/ssh <<'STUB'
#!/bin/bash
set -eu
shift 3
case "$*" in
    'echo $HOME') echo /fake ;;
    memory_pressure) echo 'free percentage: 80%' ;;
    *'exec lockf '*)
        echo held
        read -r go || exit 0
        echo ready 3001
        cat >/dev/null ;;
    'shasum '*) sha256sum < web/src/wasm/smaltino_web_bg.wasm ;;
    'nc -z localhost '*) echo "$4" >> ports ;;
    *'PLAYWRIGHT_JSON_OUTPUT_NAME='*)
        echo "$*" >> clients
        echo '  1 passed' ;;
esac
STUB
cat > scripts/lab.sh <<'STUB'
#!/bin/bash
set -eu
url="http://localhost:38008"
if [[ $LAB_SERVER == synapse ]]; then url="http://localhost:38009"; fi
case "$1" in
    url)
        if [[ $fault == drift && -e "seen-$LAB_SERVER" ]]; then echo http://localhost:39000; exit; fi
        : > "seen-$LAB_SERVER"
        echo "$url"
        exit 0 ;;
    --expect-url)
        [[ $2 == "$url" && ( $3 == mail || $3 == issues ) ]] || exit 95
        if [[ $fault == late && $LAB_SERVER == synapse ]]; then exit 23; fi
        shift 2 ;;
    *) exit 96 ;;
esac
if [[ $fault == "$1" ]]; then echo partial; exit 23; fi
if [[ $1 == issues && $LAB_SERVER == synapse ]]; then echo known; fi
STUB
chmod +x scripts/lab.sh bin/{date,ssh}
run() {
    local rc=0
    : > clients
    : > ports
    : > timing
    rm -f seen-*
    timeout 10 env -i PATH="$PWD/bin" SMALTINO_IOS_TREE= fault="$1" \
        /bin/bash scripts/web-tests-mac.sh >out 2>err || rc=$?
    if [[ $rc != "$2" || $(<timing) != "$2" ]]; then
        echo "$1 returned $rc, expected $2" >&2
        cat out err timing >&2
        exit 1
    fi
}
run none 0
grep -Fq 'SMALTINO_LAB_URL=http://localhost:38008' clients
grep -F 'SMALTINO_LAB_URL=http://localhost:38009' clients | grep -Fq 'SMALTINO_KNOWN_ISSUES=known'
[[ $(<ports) == $'38008\n38888\n38889\n38009' ]]
for fault in issues mail; do
    run "$fault" 23
    [[ ! -s clients ]]
done
# Drift while waiting for the lane must stop even the tunnel setup.
run drift 1
[[ ! -s clients && ! -s ports ]]
# Drift after setup on the second server must stop its browser only.
run late 23
grep -Fq 'LAB_SERVER=asaroton' clients
if grep -Fq 'LAB_SERVER=synapse' clients; then exit 1; fi
