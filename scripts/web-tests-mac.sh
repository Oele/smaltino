#!/usr/bin/env bash
# Runs the browser tests (web/e2e) on the Mac rather than here: a second lane for them, so
# that they need not wait behind the Android suites for this machine's heavy-test lock.
#
#   scripts/web-tests-mac.sh [PATTERN] [SERVER...]
#
# PATTERN is Playwright's -g, a regular expression on the tests' titles ("" or none: every
# test). The servers are the lab servers here, asaroton and synapse (both unless named),
# one after the other. BROWSER=webkit runs the tests in Playwright's WebKit, Safari's
# engine, instead of Chromium (BROWSER=firefox: Firefox; BROWSER=chrome: Google's Chrome as
# installed on the Mac, with the codecs Playwright's Chromium leaves out). A11Y=1 looks the screens over as
# well, as scripts/check.sh does against its first server. SMALTINO_MAC_WEB_WORKERS=N: so
# many tests side by side (2 unless said).
#
# What a server's run says is in .lab/web-mac/BROWSER-SERVER.log as it goes; at its end its
# results are in BROWSER-SERVER.json, and the traces and pictures of the tests that failed
# in BROWSER-SERVER/. (.lab/web-mac-NAME/ for a checkout beside the main one, NAME as
# scripts/ios.sh takes it.) How long the whole run took goes into .lab/rounds.log.
#
# How. The web app's sources go to a copy on the Mac (~/src/smaltino-web-lane, one for every
# checkout, under the lock below; with deploy/ and tests/, which the dev server and the tests
# read), with the core as this checkout has built it: web/src/wasm and web/public/core, from
# scripts/build-web.sh (SMALTINO_WEB_CORE=CHECKOUT takes another checkout's, for a checkout
# beside the main one that has not built its own). A Vite dev server there serves the app,
# and Playwright there drives it against the lab servers here, through ssh tunnels as
# scripts/ios.sh has them (localhost:PORT on the Mac leads to localhost:PORT here; one per
# port, left standing for everyone). The calls' media goes over the lab SFU's TCP port,
# through its tunnel. The mail the lab asaroton sends (scripts/lab.sh mail) is copied to the
# Mac as it comes, for the test that reads a code from it.
#
# Left out on the Mac: the tests whose stand-in push gateway the lab server must call (it
# listens on 127.0.0.2, which macOS has not without sudo, and where the lab server here
# could not reach it anyway), and the one that takes the device's fonts away through
# Chromium's fontconfig, which Chromium on macOS does not read.
#
# One such run at a time on the Mac (a lock in ~/smaltino-lanes there; the next one waits),
# none while scripts/ios-nightly.sh has the Mac or in the hour before it starts, and none
# while the Mac is short of memory. iOS runs go beside it. What the Mac needs, all in
# the build user's home directory: Node in ~/.local/node (the version this machine
# runs), pnpm in it, ffmpeg and ffprobe in ~/.local/bin (for the tests of videos), and
# Playwright's browsers (fetched when missing). docs/ARCHITECTURE.md says how.
set -euo pipefail
cd "$(dirname "$0")/.."
# Stopped, it still cleans up after itself (the trap on EXIT below).
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM
mac=${SMALTINO_MAC:-mac}
browser=${BROWSER:-chromium}
case "$browser" in
    chromium | webkit | firefox | chrome) ;;
    *) echo "BROWSER is chromium, webkit, firefox or chrome" >&2; exit 2 ;;
esac
pattern=${1:-}
[ $# -eq 0 ] || shift
servers=("$@")
[ ${#servers[@]} -gt 0 ] || servers=(asaroton synapse)
for server in "${servers[@]}"; do
    # (The server "restarts" is for the tests that restart it, from this machine.)
    case "$server" in
        asaroton | synapse) ;;
        *) echo "the servers are asaroton and synapse, not $server" >&2; exit 2 ;;
    esac
done
workers=${SMALTINO_MAC_WEB_WORKERS:-2}
core=${SMALTINO_WEB_CORE:-.}
# On the Mac, from its home folder.
copy=src/smaltino-web-lane
lanes=smaltino-lanes

# This checkout's name, if it is one beside the main one (as scripts/ios.sh takes it).
tree=${SMALTINO_IOS_TREE-}
if [ -z "${SMALTINO_IOS_TREE+set}" ] \
    && [ "$(git rev-parse --absolute-git-dir)" != "$(realpath "$(git rev-parse --git-common-dir)")" ]; then
    tree=$(basename "$PWD" | sed 's/^agent-//' | tr -cd 'A-Za-z0-9' | cut -c1-8)
fi
kept=.lab/web-mac${tree:+-$tree}

# The iOS nightly has the Mac from 00:50 until about three: no run while it runs, and none
# that begins in the hour before it, which a whole run could last into. (Its lock is tried
# for a moment only, and never in the minutes in which cron starts it.)
nightly() {
    local now lock=.lab/ios-nightly/lock
    now=$((10#$(date +%H%M)))
    if [ "$now" -ge 2350 ] || [ "$now" -lt 50 ]; then
        echo "not now: the iOS nightly takes the Mac at 00:50 (scripts/ios-nightly.sh)" >&2
        exit 75
    fi
    if [ -e "$lock" ] && ! flock -n "$lock" true; then
        echo "not now: the iOS nightly is running on the Mac (scripts/ios-nightly.sh)" >&2
        exit 75
    fi
}
nightly

for file in web/src/wasm/smaltino_web_bg.wasm web/public/core/core.js; do
    [ -s "$core/$file" ] || { echo "no $core/$file: build the core (scripts/build-web.sh), or name a checkout that has, in SMALTINO_WEB_CORE" >&2; exit 2; }
done
declare -A lab_urls=()
for server in "${servers[@]}"; do
    url=$(LAB_SERVER=$server scripts/lab.sh url)
    lab_urls[$server]=$url
    curl -fsS -o /dev/null "$url/_matrix/client/versions" \
        || { echo "the lab $server is not up at $url: LAB_SERVER=$server scripts/lab.sh start" >&2; exit 1; }
done

# How long this run took goes into .lab/rounds.log.
. scripts/timing.sh
timing_what="web-tests-mac.sh${browser:+ BROWSER=$browser}${pattern:+ -g '$pattern'}${*:+ $*}"

mac_home=$(ssh -o BatchMode=yes "$mac" 'echo $HOME')
node_path="$mac_home/.local/node/bin"
ssh -o BatchMode=yes "$mac" "[ -x $node_path/node ] && [ -x $node_path/pnpm ]" \
    || { echo "no Node or pnpm on the Mac in ~/.local/node: see docs/ARCHITECTURE.md (The browser tests on the Mac)" >&2; exit 1; }
# (The tests of videos make theirs with ffmpeg, and read them with ffprobe.)
ssh -o BatchMode=yes "$mac" "[ -x .local/bin/ffmpeg ] && [ -x .local/bin/ffprobe ]" \
    || echo "no ffmpeg or ffprobe on the Mac in ~/.local/bin: the tests of videos will fail" >&2

# Memory: the iOS suites' simulators take much of the Mac's 24 GB. Below a fifth free this
# waits, up to half an hour.
free_memory() {
    ssh -o BatchMode=yes "$mac" memory_pressure | sed -n 's/.*free percentage: *\([0-9]*\)%.*/\1/p'
}
for _ in $(seq 60); do
    free=$(free_memory)
    [ "${free:-0}" -lt 20 ] || break
    [ -n "${told_memory:-}" ] || echo "waiting: only ${free:-?}% of the Mac's memory is free" >&2
    told_memory=1
    sleep 30
done
[ "${free:-0}" -ge 20 ] || { echo "the Mac stayed short of memory (${free:-?}% free)" >&2; exit 75; }

# The lane: one run at a time, held by a session of ssh's for as long as this script runs.
# When this script ends, however it ends, that session's input ends, and with it what the
# run left running on the Mac (its Vite, its Playwright) and the lock. Told to go on, the
# session starts Vite on a port that is free there, and says "ready PORT" once Vite answers.
holder='
echo held
read -r go || exit 0
lane=$HOME/'"$copy"'/lane
mkdir -p "$lane"
cd "$HOME/'"$copy"'/web"
port=$(python3 -c "import socket; s = socket.socket(); s.bind((\"127.0.0.1\", 0)); print(s.getsockname()[1])")
PATH='"$node_path"':$PATH VITE_SMALTINO_VERSION=test-built VITE_SMALTINO_DRAFT_RESTS_AFTER=4000 \
    VITE_SMALTINO_MAP_TILES="/apple-touch-icon.png?z={z}&x={x}&y={y}" \
    ./node_modules/.bin/vite --port "$port" --strictPort > "$lane/vite.log" 2>&1 &
vite=$!
up=
for _ in $(seq 150); do
    curl -fsS -o /dev/null "http://localhost:$port/" 2> /dev/null && { up=1; break; }
    kill -0 "$vite" 2> /dev/null || break
    sleep 0.2
done
if [ -n "$up" ]; then echo "ready $port"; else echo "Vite did not start:"; tail -20 "$lane/vite.log"; fi
cat > /dev/null
for pid in "$lane"/run-*.pid; do
    [ -f "$pid" ] && kill "$(cat "$pid")" 2> /dev/null
    rm -f "$pid"
done
kill "$vite" 2> /dev/null
wait
'
take_lane() {
    local wait=$1 line
    coproc LANE {
        exec ssh -o BatchMode=yes "$mac" "mkdir -p $lanes && exec lockf -k -s $wait $lanes/web.lock sh -c $(printf %q "$holder")"
    }
    # (Taken at once: bash forgets them when the coprocess ends.)
    lane_in=${LANE[1]}
    lane_out=${LANE[0]}
    lane_pid=$LANE_PID
    read -r line <&"$lane_out" && [ "$line" = held ]
}
# (Until the lane is ours, all there is to stop is the asking for it.)
trap '[ -z "${lane_pid:-}" ] || kill "$lane_pid" 2> /dev/null || true' EXIT
if ! take_lane "-t 0"; then
    # (lockf says 75 when another holds the lock.)
    lane_status=0
    wait "$lane_pid" 2> /dev/null || lane_status=$?
    [ "$lane_status" -eq 75 ] || { echo "could not take the web lane on the Mac" >&2; exit 1; }
    echo "waiting for the web lane on the Mac: another run has it" >&2
    take_lane "" || { echo "could not take the web lane on the Mac" >&2; exit 1; }
    nightly
fi
mail_pid=
runs=()
end() {
    local status=$?
    [ -z "$mail_pid" ] || kill "$mail_pid" 2> /dev/null || true
    [ ${#runs[@]} -eq 0 ] || kill "${runs[@]}" 2> /dev/null || true
    # Its input ended, the holder stops what is left on the Mac and lets the lane go.
    exec {lane_in}>&-
    wait "$lane_pid" 2> /dev/null || true
    timing_note "$status"
}
trap end EXIT

# The copy is on a disk image of its own, case-sensitive as this machine's disk is: on the
# Mac's own disk, web/src/Map.tsx and web/src/map.ts are one name to Vite, and the app does
# not load. It is made once, and attached again after the Mac has restarted.
image=$lanes/web-lane.sparseimage
ssh -o BatchMode=yes "$mac" "mount | grep -q ' on $mac_home/$copy (' || { [ -e $image ] \
    || hdiutil create -quiet -size 8g -type SPARSE -fs 'Case-sensitive APFS' -volname smaltino-web-lane $image; \
    mkdir -p $copy && hdiutil attach -quiet -nobrowse -mountpoint $copy $image; }; \
    mount | grep -q ' on $mac_home/$copy ('" 2> /dev/null \
    || { echo "could not attach the lane's disk image on the Mac (~/$image at ~/$copy)" >&2; exit 1; }

# The sources, as they are here, removals too; what is built or fetched on the Mac stays.
# (And deploy/, whose site config web/vite.config.ts reads, and tests/, with the files the
# tests send.) Then the core, as built.
rsync -a --delete --exclude=/node_modules/ --exclude=/dist/ --exclude=/test-results/ \
    --exclude=/playwright-report/ --exclude=/.loops/ --exclude=/src/wasm/ --exclude=/public/core/ \
    --exclude=.DS_Store web/ "$mac:$copy/web/"
rsync -a --delete deploy/ "$mac:$copy/deploy/"
rsync -a --delete tests/ "$mac:$copy/tests/"
rsync -a --delete "$core/web/src/wasm/" "$mac:$copy/web/src/wasm/"
rsync -a --delete "$core/web/public/core/" "$mac:$copy/web/public/core/"
# (On this machine a copy of a file just written can come out as zeroes: compared.)
[ "$(sha256sum < "$core/web/src/wasm/smaltino_web_bg.wasm" | cut -c1-64)" \
    = "$(ssh -o BatchMode=yes "$mac" "shasum -a 256 < $copy/web/src/wasm/smaltino_web_bg.wasm" | cut -c1-64)" ] \
    || { echo "the core's copy on the Mac is not the core here" >&2; exit 1; }
[ "$core" = . ] || echo "the core from $core"

# The packages as the lock file has them (nothing to do when they are), and the browser.
on_lane() {
    ssh -o BatchMode=yes "$mac" "cd $copy/web && PATH=$node_path:\$PATH $*"
}
on_lane pnpm install --frozen-lockfile --reporter=silent
# (Google's Chrome is not Playwright's to install: it is the Mac's own, in /Applications.)
[ "$browser" = chrome ] || on_lane ./node_modules/.bin/playwright install "$browser" > /dev/null

# The tunnels: each lab server's port, and the lab asaroton's SFU (its port, and its TCP
# port for the media).
tunnel() {
    local port=$1
    ! ssh -o BatchMode=yes "$mac" nc -z localhost "$port" 2> /dev/null || return 0
    setsid nohup ssh -o BatchMode=yes -o ExitOnForwardFailure=yes -N -R "$port:localhost:$port" "$mac" \
        > /dev/null 2>&1 < /dev/null &
    sleep 2
    ssh -o BatchMode=yes "$mac" nc -z localhost "$port" 2> /dev/null \
        || { echo "no tunnel to the Mac for port $port" >&2; return 1; }
}
for server in "${servers[@]}"; do
    url=$(LAB_SERVER=$server scripts/lab.sh url)
    if [[ $url != "${lab_urls[$server]}" ]]; then
        echo "The $server lab URL changed while waiting for the Mac" >&2
        exit 1
    fi
    tunnel "${url##*:}"
    if [ "$server" = asaroton ]; then
        tunnel $((${url##*:} + 880))
        tunnel $((${url##*:} + 881))
    fi
done

# The tests that cannot run on the Mac (see above): found by what they do, a stand-in push
# gateway or a fontconfig of their own, and left out by their titles.
left_out=$(python3 - web/e2e/*.spec.ts << 'PY'
import re, sys
titles = []
for name in sys.argv[1:]:
    title = None
    for line in open(name, encoding="utf-8"):
        found = re.match(r'\s*test(?:\.\w+)?\(\s*"((?:[^"\\]|\\.)*)"', line)
        if found:
            title = found.group(1).replace('\\"', '"')
        if ("await standInGateway()" in line or "FONTCONFIG_FILE" in line) and title and title not in titles:
            titles.append(title)
print(len(titles), "|".join(re.sub(r"([\\^$.|?*+()\[\]{}/])", r"\\\1", t) for t in titles))
PY
)
echo "left out on the Mac: ${left_out%% *} tests (the script's head says which)"
left_out=${left_out#* }

echo "$(date +%T) the lane on the Mac is ours; Vite starting"
echo go >&"$lane_in"
read -r line port <&"$lane_out" || line=
if [ "$line" != ready ]; then
    echo "$line $port" >&2
    timeout 2 cat <&"$lane_out" >&2 || true
    exit 1
fi

mkdir -p "$kept"
# The lab asaroton's mail, to the Mac as it comes: copied again whenever the folder here
# changes (a file added, or one still being written grown). It stops with this script.
push_mail() {
    local from=$1 to=$2 seen= now
    while kill -0 $$ 2> /dev/null; do
        now=$(ls -l --time-style=full-iso "$from" 2> /dev/null | md5sum)
        if [ "$now" != "$seen" ]; then
            rsync -a "$from/" "$mac:$to/" 2> /dev/null && seen=$now
        fi
        sleep 0.3
    done
}

lane=$mac_home/$copy/lane
status=0
summary=()
for server in "${servers[@]}"; do
    # Check before copying mail or starting the client. A failed
    # substitution inside the SSH command would still run the tests.
    url=${lab_urls[$server]}
    issues=$(LAB_SERVER=$server scripts/lab.sh --expect-url "$url" issues)
    mail=$(LAB_SERVER=$server scripts/lab.sh --expect-url "$url" mail)
    mail_there=
    if [ -n "$mail" ]; then
        mail_there=$lane/mail-$server
        ssh -o BatchMode=yes "$mac" "rm -rf $mail_there && mkdir -p $mail_there"
        push_mail "$mail" "$mail_there" &
        mail_pid=$!
    fi
    name=$browser-$server
    log=$kept/$name.log
    out=$lane/out/$name
    ssh -o BatchMode=yes "$mac" "rm -rf $out $out.json && mkdir -p $lane/out"
    args=(test --workers="$workers" --reporter=list,json --output "$out")
    [ -z "$pattern" ] || args+=(-g "$pattern")
    [ -z "$left_out" ] || args+=(--grep-invert "$left_out")
    echo "$(date +%T) $name: $log"
    began=$(date +%s)
    printf -v command '%q ' ./node_modules/.bin/playwright "${args[@]}"
    ssh -o BatchMode=yes "$mac" "cd $copy/web && export PATH=$node_path:$mac_home/.local/bin:\$PATH \
        LAB_SERVER=$(printf %q "$server") \
        SMALTINO_LAB_URL=$(printf %q "$url") \
        SMALTINO_KNOWN_ISSUES=$(printf %q "$issues") \
        SMALTINO_LAB_MAIL=$(printf %q "$mail_there") \
        SMALTINO_WEB_URL=http://localhost:$port SMALTINO_E2E_BROWSER=$browser A11Y=$(printf %q "${A11Y:-}") \
        PLAYWRIGHT_JSON_OUTPUT_NAME=$out.json && \
        { $command & echo \$! > $lane/run-$server.pid; wait \$!; s=\$?; rm -f $lane/run-$server.pid; exit \$s; }" \
        > "$log" 2>&1 &
    runs=($!)
    wait "${runs[0]}" && run_status=0 || run_status=$?
    runs=()
    if [ -n "$mail_pid" ]; then
        kill "$mail_pid" 2> /dev/null || true
        wait "$mail_pid" 2> /dev/null || true
        mail_pid=
    fi
    [ "$run_status" -eq 0 ] || status=1
    rm -rf "${kept:?}/$name" "$kept/$name.json"
    rsync -a "$mac:$out/" "$kept/$name/" 2> /dev/null || true
    rsync -a "$mac:$out.json" "$kept/$name.json" 2> /dev/null || true
    took=$(($(date +%s) - began))
    line=$(grep -E '^ +[0-9]+ (passed|failed|flaky|skipped|did not run)' "$log" | sed 's/^ *//' | paste -sd, - || true)
    summary+=("$(printf '%-18s %s (%dm%02ds)' "$name" "${line:-no results}" $((took / 60)) $((took % 60)))")
    echo "${summary[-1]}"
done

[ "$status" -eq 0 ] || {
    echo "failed:" >&2
    for server in "${servers[@]}"; do
        grep -E '^ +[0-9]+\) ' "$kept/$browser-$server.log" | sed "s/^ */  $server: /" >&2 || true
    done
}
exit "$status"
