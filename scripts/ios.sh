#!/usr/bin/env bash
# Works on the iOS app from this desktop, through the Mac that builds it (the ssh host
# "mac", or $SMALTINO_MAC; the tree is copied to ~/src/smaltino there):
#
#   scripts/ios.sh sync               copies the tree to the Mac
#   scripts/ios.sh forget             takes this checkout's copy and simulators off the Mac
#                                     again (a checkout beside the main one: see below)
#   scripts/ios.sh build [ARGS]       copies, then runs scripts/build-ios.sh ARGS there
#   scripts/ios.sh run                builds, and starts the app in the simulator
#   scripts/ios.sh shot [NAME]        a picture of the simulator's screen: .lab/ios/NAME.png
#   scripts/ios.sh test [SERVER...]   builds, and runs the UI tests against the lab servers
#                                     here: asaroton, and Synapse unless SMALTINO_SKIP_SYNAPSE=1.
#                                     Each server's run has a simulator to itself, and the runs
#                                     go at the same time. Of the run against SERVER, what
#                                     xcodebuild said is in .lab/ios/test-SERVER.log, the
#                                     pictures of the screen in .lab/ios/shots-SERVER/, and the
#                                     results on the Mac in ios/build/results-SERVER.xcresult.
#                                     (.lab/ios-NAME/ for a checkout beside the main one.)
#                                     SMALTINO_IOS_TEST=Class/test runs one, and
#                                     SMALTINO_IOS_TEST=A/a,B,C/c those (one after another).
#                                     The tests of signing in with a QR code (QrTests) run
#                                     where the lab with OAuth 2.0 (scripts/lab-oauth.sh) is
#                                     running, through a tunnel to its port as the others';
#                                     that of making an account at a server's own page, where
#                                     the one with an authentication service (lab-mas.sh) is.
#                                     The server `restarts` is the lab asaroton of its own that
#                                     the test of a call losing its homeserver and SFU restarts
#                                     (CallTests); one such run at a time on this machine, as
#                                     scripts/test-android.sh's: name that test with it.
#                                     The whole suite runs its classes several at a time,
#                                     each on a copy of the run's simulator that Xcode makes
#                                     for it and clears away again: three in the main
#                                     checkout, two in one beside it. SMALTINO_IOS_WORKERS=N
#                                     says otherwise (1: one after the other).
#                                     It goes in rounds of some 60 tests, an xcodebuild each
#                                     (scripts/ios-rounds.py), whose results are put together
#                                     at the end. SMALTINO_IOS_ROUND=N says otherwise (0: all
#                                     in one).
#                                     SMALTINO_IOS_SYNAPSE_HALF=0 or 1 has Synapse take every
#                                     other class of the whole suite, by their names: 0 and 1
#                                     are each other's rest (scripts/ios-nightly.sh).
#                                     SMALTINO_IOS_ITERATIONS=N runs what was chosen N times
#                                     over, for a test that fails now and then; a test that
#                                     failed is not run again.
#                                     SMALTINO_IOS_RETRY=N runs a test that failed again, up to
#                                     N times, until it passes (xcodebuild's
#                                     -retry-tests-on-failure): one that passed on a retry
#                                     counts as passed, and its failures stay in the results
#                                     (scripts/ios-nightly.sh lists such a test as flaky). Not
#                                     together with SMALTINO_IOS_ITERATIONS.
#                                     SMALTINO_IOS_APPLE=ADDRESS also has Apple deliver a real
#                                     notification (PushTests): the address, for notifications,
#                                     of a push gateway that has Apple's key and that the lab
#                                     server reaches (the lab asaroton calls 127.0.0.2 only).
#                                     Given to the lab asaroton's run only: the lab Synapse, in
#                                     its container, reaches nothing on this machine.
#                                     SMALTINO_IOS_A11Y=off leaves out the accessibility audits
#                                     of the screens the tests of the app's looks picture
#                                     (ios/SmaltinoUITests/Audit.swift).
#                                     SMALTINO_IOS_DEVICE=MODEL runs on simulators of that model
#                                     instead of iPhones ("iPad Pro 13-inch (M5)", as `xcrun
#                                     simctl list devicetypes` names it): see below.
#   scripts/ios.sh mac CMD...         runs CMD in the Mac's copy of the tree
#   scripts/ios.sh copy               says where that copy is, from the Mac's home folder
#
# The simulators are our own, named "smaltino" and "smaltino-2" (iPhones), each made on first
# use. `run` and `shot` are about the first; the second is there for the tests alone, so that
# two servers' runs need not wait for each other. A simulator reaches a lab server here
# through an ssh tunnel: localhost:PORT on the Mac, which is where a simulator's localhost
# goes, leads to localhost:PORT on this desktop. The tunnel is one for everyone and is left
# standing: a run that took it down at its end would take it from under another.
#
# A checkout beside the main one (a git worktree, as a helper works in) has a copy on the
# Mac, simulators and a folder here of its own, all named after it (~/src/smaltino-NAME,
# "smaltino-NAME" and "smaltino-NAME-2", .lab/ios-NAME/), so that several checkouts are built
# and tested at the same time without one writing over another. NAME is taken from the
# checkout's folder, or is $SMALTINO_IOS_TREE. Its first copy starts from the main copy's
# built core (cloned, which costs no room), so that it need not build everything again.
# `forget` takes all of it off the Mac when the checkout is done with.
#
# SMALTINO_IOS_DEVICE=MODEL (an iPad, for the wide layout's tests) has simulators of that
# model, named after it as well ("smaltino-ipadpro13inchm5", "smaltino-NAME-ipadpro13inchm5-2"),
# beside the iPhones, which stay as they are, and a folder here of their own (.lab/ios-KIND/,
# .lab/ios-NAME-KIND/). `forget` with the same SMALTINO_IOS_DEVICE takes those away, and
# without it the iPhones.
set -euo pipefail
cd "$(dirname "$0")/.."
mac=${SMALTINO_MAC:-mac}
model=${SMALTINO_IOS_DEVICE:-"iPhone 18 Pro"}
# (Of "iPad Pro 13-inch (M5)": "ipadpro13inchm5". None for the iPhones.)
kind=
[ -z "${SMALTINO_IOS_DEVICE:-}" ] || kind=$(printf %s "$model" | tr -cd 'A-Za-z0-9' | tr 'A-Z' 'a-z' | cut -c1-16)

# The name of this checkout, if it is one beside the main one: of the folder
# "agent-0123456789abcdef0", for example, gives "01234567". Empty for the main one.
tree=${SMALTINO_IOS_TREE-}
if [ -z "${SMALTINO_IOS_TREE+set}" ] \
    && [ "$(git rev-parse --absolute-git-dir)" != "$(realpath "$(git rev-parse --git-common-dir)")" ]; then
    tree=$(basename "$PWD" | sed 's/^agent-//' | tr -cd 'A-Za-z0-9' | cut -c1-8)
    [ -n "$tree" ] || { echo "no name for this checkout: set SMALTINO_IOS_TREE" >&2; exit 2; }
fi
[[ "$tree" =~ ^[A-Za-z0-9]*$ ]] || { echo "SMALTINO_IOS_TREE: letters and digits only" >&2; exit 2; }
copy=src/smaltino${tree:+-$tree}
# The developer team, where this machine knows it (the file scripts/publish-ios.sh reads).
team=
[ ! -s ~/.config/smaltino/app-store-connect ] || team=$(sed -n 's/^TEAM_ID=//p' ~/.config/smaltino/app-store-connect)
simulators=("smaltino${tree:+-$tree}${kind:+-$kind}" "smaltino${tree:+-$tree}${kind:+-$kind}-2")
kept=.lab/ios${tree:+-$tree}${kind:+-$kind}

# Runs a command line in the Mac's copy of the tree. Arguments are quoted for its shell.
on_mac() {
    local line
    printf -v line '%q ' "$@"
    ssh -o BatchMode=yes "$mac" "cd $copy && $line"
}

sync() {
    ssh -o BatchMode=yes "$mac" "mkdir -p $copy src/mirrors"
    # A new copy beside the main one starts from what the main one has built of the core.
    [ -z "$tree" ] || ssh -o BatchMode=yes "$mac" \
        "[ -e $copy/target ] || [ ! -d src/smaltino/target ] || cp -Rc src/smaltino/target $copy/target"
    # What git keeps, and new files it does not ignore; never the channel's own script,
    # which is this machine's alone.
    local files
    files=$(mktemp)
    git ls-files -co --exclude-standard | grep -v '^scripts/channel\.sh$' > "$files"
    # A different checkout can have older sources, or the same sizes and timestamps.
    # Compare contents in both passes and leave changed files at the Mac's write time
    # so Cargo and Xcode notice them. Identical files keep their existing timestamps.
    rsync -ac --no-times --files-from="$files" ./ "$mac:$copy/"
    rm -f "$files"
    # The app's sources as they are here, removals too: Xcode builds whatever is in the
    # folders, and a file left behind there would still be compiled.
    rsync -ac --no-times --delete --exclude generated/ --exclude build/ --exclude xcuserdata/ ios/ "$mac:$copy/ios/"
    # Reuse a local Cargo checkout of vermiculatum on the remote builder when one has the
    # revision that is asked for: there can be several, one of them left from an older address,
    # and a copy without the revision stood between the builder and GitHub, which has it.
    local mirror revision had=
    revision=$(sed -n 's/^source = "git+.*vermiculatum\.git?rev=[0-9a-f]*#\([0-9a-f]*\)"$/\1/p' Cargo.lock | head -1)
    for mirror in "$HOME"/.cargo/git/db/vermiculatum-*/; do
        if [ -d "$mirror" ] && git -C "$mirror" cat-file -e "$revision^{commit}" 2>/dev/null; then
            # (All the trees share this one, and two that wrote it at once ended each other's copy.)
            flock "$HOME/.cargo/.smaltino-mirror.lock" rsync -a --delete "$mirror" "$mac:src/mirrors/vermiculatum.git/"
            had=1
            break
        fi
    done
    [ -n "$had" ] || ssh -o BatchMode=yes "$mac" "rm -rf src/mirrors/vermiculatum.git"
}

build() {
    sync
    local home=
    build_number=$(scripts/mobile-build-number.sh)
    [ ! -s ~/.config/smaltino/home-url ] || home=$(tr -d '[:space:]' < ~/.config/smaltino/home-url)
    on_mac env SMALTINO_HOME="$home" SMALTINO_TEAM="$team" SMALTINO_VERSION="$(git rev-parse --short HEAD)" SMALTINO_BUILD_NUMBER="$build_number" \
        SMALTINO_IOS_SIGN_IN_LINKS="${SMALTINO_IOS_SIGN_IN_LINKS:-0}" SMALTINO_IOS_NSE_FILTERING="${SMALTINO_IOS_NSE_FILTERING:-1}" \
        scripts/build-ios.sh "$@"
}

# Makes the simulator of that name if there is none yet, and starts it; waits until it has
# started. A new one is started once, left to set itself up and shut down again first: one
# whose first start fell in a test run dropped every notification (iOS asked "Allow?" only at
# the next start, and threw away local ones and Apple's alike) until it was started anew.
simulator() {
    local name=$1
    on_mac sh -c "xcrun simctl list devices available | grep -q '^ *$name (' \
        || { xcrun simctl create $name '$model' > /dev/null && xcrun simctl bootstatus $name -b > /dev/null \
             && sleep 90 && xcrun simctl shutdown $name; }; xcrun simctl bootstatus $name -b > /dev/null"
    # A photo of ours in its library, once (for MediaTests): large, to be sent smaller. And,
    # for ShareTests, a HEIC photo and a Live Photo (a HEIC and a video), once: taken on days
    # in 2025, so that the newest photo is still the one above. Once in the simulator's life:
    # the marks that say they are there are kept in its own data, which goes with them when
    # it is erased or deleted. (In ios/build they went whenever that was cleared away, and
    # each run after put the photos in again: by 22 December 2026 the nightly's simulators
    # held each four times, and the first Meadow that XCUITest found in iOS's sheet to choose
    # photos from was out of sight, AttachPanelTests. A mark still in ios/build is taken over.)
    on_mac sh -c "udid=\$(xcrun simctl list devices available | sed -n 's/^ *$name (\([0-9A-F-]*\)).*/\1/p' | head -1); \
        data=\$HOME/Library/Developer/CoreSimulator/Devices/\$udid/data; \
        { [ -e \$data/smaltino-photo ] || [ -e ios/build/photo-\$udid ] \
          || xcrun simctl addmedia $name ios/TestMedia/Kiln.jpg; } && touch \$data/smaltino-photo; \
        { [ -e \$data/smaltino-photos-shared ] || [ -e ios/build/photos-shared-\$udid ] \
          || { xcrun simctl addmedia $name ios/TestMedia/Meadow.heic \
               && xcrun simctl addmedia $name ios/TestMedia/Pond.heic ios/TestMedia/Pond.mov; }; } \
        && touch \$data/smaltino-photos-shared"
}

# The way from the Mac to a port here: localhost:PORT there leads to localhost:PORT here (or
# to HOST:PORT here, for a second argument HOST). One that stands already (another run's, of
# this checkout or of another) is used as it is.
tunnel() {
    local port=$1 here=${2:-localhost}
    ! on_mac nc -z localhost "$port" 2> /dev/null || return 0
    setsid nohup ssh -o BatchMode=yes -o ExitOnForwardFailure=yes -N -R "$port:$here:$port" "$mac" \
        > /dev/null 2>&1 < /dev/null &
    sleep 2
    on_mac nc -z localhost "$port" 2> /dev/null \
        || { echo "no tunnel to the Mac for port $port" >&2; return 1; }
}

# Hold the Android restart lock from startup through this simulator's cleanup.
# Only the supervising shell keeps it. The lab and persistent tunnels must not.
lock_restarts() {
    if [ "$1" = restarts ] && [ -z "${restarts_locked:-}" ]; then
        exec 8> .lab/test-android-restarts.lock
        flock 8
        restarts_locked=1
    fi
}

launch_tests() {
    if [ "$1" = restarts ]; then
        # The child inherits the startup lock. A second such run takes its own turn.
        (
            lock_restarts "$1"
            (exec 8>&-; run_tests "$@")
            exec 8>&-
        ) &
        exec 8>&-
        restarts_locked=
    else
        (exec 8>&-; run_tests "$@") &
    fi
}

# Runs the tests against one lab server in one simulator, and fetches their pictures. Several
# of these go at the same time, so what xcodebuild says goes to a file of the run's own.
# Needs $xctestrun, $mac_home and $only, as `test` below sets them.
run_tests() {
    local server=$1 name=$2 url port shots log status=0 proxy way sfu=
    # A whole suite on a simulator started anew: half a minute; single tests keep it running.
    # It was begun for notifications that a whole suite lost now and then, though they came in
    # a test run alone (2026-11-22); it does not prevent that. Xcode's copies of the simulator,
    # one for each class run side by side, lose them: they boot all at once and load the Mac,
    # and on a copy where xcodebuild installed the app before the copy's service for
    # notifications had started, iOS refuses for good every notification asked for with a time
    # trigger (UNErrorDomain 2003, "Source is not authorized"), while it still shows those
    # asked for at once. About one copy in six came up so in runs of 2026-12-09, and a night
    # lost thirteen tests to it. Since then the tests' stand-ins for Apple no longer depend on
    # a time trigger (StandInSoon, ios/Smaltino/Push.swift). Such a copy's service can also
    # start a minute or more late, and a test that asks for notifications first thing there
    # can still run out of time waiting for it.
    [ -n "${SMALTINO_IOS_TEST:-}" ] || on_mac xcrun simctl shutdown "$name" 2> /dev/null || true
    simulator "$name"
    # The store screenshots' status bar (scripts/store-shots/ios.sh): 9:41, full battery and signal.
    if [ -n "${SMALTINO_IOS_STATUS_BAR:-}" ]; then
        on_mac xcrun simctl status_bar "$name" override --time 9:41 --dataNetwork wifi --wifiMode active \
            --wifiBars 3 --cellularMode active --cellularBars 4 --operatorName "" --batteryState charged --batteryLevel 100
    fi
    # The whole photo library allowed to the app, every time: the panel behind the plus
    # (AttachPanel.swift) asks for it when it first opens, and iOS's question would stand over
    # whatever a test does there next. AttachPanelTests take it back to be asked themselves.
    on_mac xcrun simctl privacy "$name" grant photos net.oele.smaltino
    url=$(LAB_SERVER=$server scripts/lab.sh url)
    port=${url##*:}
    tunnel "$port"
    # The lab asaroton with OAuth 2.0 (scripts/lab-oauth.sh start), if it is running: for the
    # tests of signing in with a QR code (QrTests), as scripts/test-android.sh has it. On its
    # own port, as the addresses it gives out (its pages, its rendezvous) are on that one.
    local oauth=
    if [ "$(scripts/lab-oauth.sh status)" != stopped ]; then
        oauth=$(scripts/lab-oauth.sh url)
        tunnel "${oauth##*:}"
    fi
    # The lab server that leaves its accounts to an authentication service (scripts/lab-mas.sh
    # start), if it is running: for the test of making an account at a server's own page
    # (SignInAgainTests), as scripts/test-android.sh has it.
    local mas=
    if [ "$(scripts/lab-mas.sh status)" != stopped ]; then
        mas=$(scripts/lab-mas.sh url)
        tunnel "${mas##*:}"
        local auth
        auth=$(scripts/lab-mas.sh auth-url)
        tunnel "${auth##*:}"
    fi
    # Calls: the lab asaroton has an SFU inside it (scripts/lab.sh says on which ports). Its
    # signalling goes through the homeserver's own port; its media finds its way by ICE:
    # straight over the network where the Mac reaches this desktop (UDP, as seen on
    # 2026-11-22), otherwise over TCP through these tunnels (which carry no UDP). The tests
    # of calls with sound are left out where there is no SFU.
    # All four Asaroton fixtures enable the embedded SFU in lab.sh.
    if [[ $server == asaroton || $server == restarts || $server == next || $server == trial ]]; then
        sfu=$((port + 880))
        tunnel "$sfu"
        tunnel $((port + 881))
    fi
    # The push gateway of SMALTINO_IOS_APPLE: the settings' test notification goes to it from
    # the device itself (PushStatusTests), at localhost:PORT on the Mac. Without this way the
    # test only ever saw "could not be reached" (2026-11-24).
    if [ "$server" = asaroton ] && [ -n "${SMALTINO_IOS_APPLE:-}" ]; then
        local gateway=${SMALTINO_IOS_APPLE#*://}
        gateway=${gateway%%/*}
        tunnel "${gateway##*:}" "${gateway%:*}"
    fi
    # The lab proxy, on a port of its own choosing, for what a test cannot get at from the
    # Mac: the mail the lab server sent (the code for an email address), as the Android
    # tests have it. It is this run's alone, and so is the way to it: both go when the run
    # is over.
    coproc PROXY { exec python3 scripts/lab-proxy.py "$url" 0 --follow-stdin "--lab=$server"; }
    read -r proxy <&"${PROXY[0]}"
    ssh -o BatchMode=yes -o ExitOnForwardFailure=yes -N -R "${proxy##*:}:localhost:${proxy##*:}" "$mac" &
    way=$!
    log=$kept/test-$server.log
    # The nightly keeps a second copy, specific to this attempt, as xcodebuild writes.
    local nightly_log=()
    if [ -n "${SMALTINO_IOS_NIGHTLY_LOG_PREFIX:-}" ]; then
        nightly_log+=("$SMALTINO_IOS_NIGHTLY_LOG_PREFIX-$server.log")
    fi
    echo "ios-$server on $name"
    echo "what xcodebuild says: $log"
    # The tests' pictures of the screen go to a folder on the Mac (the simulator
    # writes to the Mac's disk) and come here: .lab/ios/shots-SERVER/.
    shots="$mac_home/$copy/ios/build/shots-$server"
    on_mac sh -c "rm -rf ios/build/results-$server.xcresult ios/build/results-$server.*.xcresult '$shots'"
    # TEST_RUNNER_X reaches the tests as X. What Xcode keeps of a run for itself goes to a
    # folder of the run's own (ios/build/run-SERVER): in ios/build two runs would write the
    # same file (TestResults/metadata.db), and without a folder named each run leaves a new
    # one in ~/Library/Developer/Xcode/DerivedData.
    # The whole suite goes in rounds, an xcodebuild each. One over all of it grows by some 60 MB
    # a test: 13 GB after 220 of them, when the Mac swapped and every test took twice as long
    # (2026-12-25), and in the night before it ended by itself with 230 still to go. (`only`:
    # half of the classes, SMALTINO_IOS_SYNAPSE_HALF.)
    local rounds=("${only[*]}") round=0 words told parts=()
    if [ -z "${SMALTINO_IOS_TEST:-}" ] && [ "${SMALTINO_IOS_ROUND:-60}" != 0 ]; then
        mapfile -t rounds < <(python3 scripts/ios-rounds.py "${SMALTINO_IOS_ROUND:-60}" "${only[@]##*/}")
        [ ${#rounds[@]} -gt 0 ] || { echo "ios-$server: no rounds" >&2; return 1; }
    fi
    : | tee "${nightly_log[@]}" > "$log"
    for words in "${rounds[@]}"; do
        round=$((round + 1))
        # (Names of classes and tests: no spaces in them.)
        read -ra told <<< "$words"
        [ ${#rounds[@]} -eq 1 ] || echo "ios-$server: round $round of ${#rounds[@]}, $(date +%T)"
        on_mac env TEST_RUNNER_SMALTINO_LAB="$url" TEST_RUNNER_SMALTINO_SHOTS="$shots" TEST_RUNNER_SMALTINO_SFU="$sfu" \
            TEST_RUNNER_SMALTINO_RESTARTS="$([ "$server" != restarts ] || echo 1)" \
            TEST_RUNNER_SMALTINO_APPLE="$([ "$server" = asaroton ] && echo "${SMALTINO_IOS_APPLE:-}")" \
            TEST_RUNNER_SMALTINO_PROXY="http://localhost:${proxy##*:}" \
            TEST_RUNNER_SMALTINO_OAUTH_LAB="$oauth" \
            TEST_RUNNER_SMALTINO_MAS="$mas" \
            TEST_RUNNER_SMALTINO_A11Y="${SMALTINO_IOS_A11Y:-}" \
            TEST_RUNNER_SMALTINO_STORE_SHOTS="${SMALTINO_STORE_SHOTS:-}" \
            xcodebuild test-without-building -xctestrun "$xctestrun" \
            -destination "platform=iOS Simulator,name=$name" -derivedDataPath "ios/build/run-$server" \
            -resultBundlePath "ios/build/results-$server.$round.xcresult" -quiet "${workers[@]}" "${told[@]}" "${iterations[@]}" 2>&1 \
            | tee -a "${nightly_log[@]}" >> "$log" || status=1
        if on_mac xcrun xcresulttool get test-results summary \
            --path "ios/build/results-$server.$round.xcresult" > /dev/null 2>&1; then
            parts+=("ios/build/results-$server.$round.xcresult")
        else
            echo "ios-$server: round $round of ${#rounds[@]} left no results that can be read" | tee -a "${nightly_log[@]}" "$log" >&2
            status=1
        fi
    done
    # One bundle in the end, whichever way it went.
    if [ ${#parts[@]} -eq 1 ]; then
        on_mac mv "${parts[0]}" "ios/build/results-$server.xcresult" || status=1
    elif [ ${#parts[@]} -gt 1 ]; then
        if on_mac xcrun xcresulttool merge --output-path "ios/build/results-$server.xcresult" "${parts[@]}" > /dev/null; then
            on_mac rm -rf "${parts[@]}"
        else
            echo "ios-$server: the rounds' results could not be put together" >&2
            status=1
        fi
    fi
    kill "$way" "$PROXY_PID" 2> /dev/null || true
    wait "$way" "$PROXY_PID" 2> /dev/null || true
    # A run in which no test ran is no pass: xcodebuild says nothing of a SMALTINO_IOS_TEST
    # that names no test (one with the target's name in front) and ends well (2026-11-24).
    if [ "$status" -eq 0 ] && [ "$(on_mac xcrun xcresulttool get test-results summary \
        --path "ios/build/results-$server.xcresult" 2> /dev/null \
        | python3 -c 'import json, sys; print(json.load(sys.stdin).get("totalTestCount", 0))' 2> /dev/null)" = 0 ]; then
        echo "ios-$server: no test ran" | tee -a "${nightly_log[@]}" >> "$log"
        status=1
    fi
    rm -rf "${kept:?}/shots-$server"
    scp -q -r -o BatchMode=yes "$mac:$shots" "$kept/shots-$server" 2> /dev/null \
        && echo "pictures: $kept/shots-$server/" || true
    [ "$status" -eq 0 ] || echo "ios-$server failed: $log" >&2
    return "$status"
}

command=${1:-}
[ $# -eq 0 ] || shift
case "$command" in
    sync) sync ;;
    build) build "$@" ;;
    run)
        build
        simulator "${simulators[0]}"
        on_mac xcrun simctl install "${simulators[0]}" ios/build/Build/Products/Debug-iphonesimulator/Smaltino.app
        on_mac xcrun simctl launch "${simulators[0]}" net.oele.smaltino
        ;;
    shot)
        mkdir -p "$kept"
        name=${1:-$(date +%Y%m%d-%H%M%S)}
        on_mac xcrun simctl io "${simulators[0]}" screenshot --type=png --display=primary "/tmp/${simulators[0]}-shot.png" > /dev/null
        scp -q -o BatchMode=yes "$mac:/tmp/${simulators[0]}-shot.png" "$kept/$name.png"
        echo "$kept/$name.png"
        ;;
    test)
        # A whole suite waits for any other checkout's whole suite to end: the Mac is shared,
        # and several at a time (each with copies of its simulators) loaded it so far that
        # the system's own services in the simulators stopped answering in time (2026-11-22,
        # a load of 785 on twelve cores). The lock is in the lab's folder, which every
        # checkout links to. Single classes and tests do not wait.
        if [ -z "${SMALTINO_IOS_TEST:-}" ] && [ -z "${SMALTINO_IOS_LOCKED:-}" ]; then
            lock=$(readlink -f .lab)/ios-whole-suite.lock
            flock -n "$lock" true || echo "waiting for another whole iOS suite to end ($lock)" >&2
            SMALTINO_IOS_LOCKED=1 exec flock -o "$lock" "$PWD/scripts/ios.sh" test "$@"
        fi
        # How long this run took goes into .lab/rounds.log.
        . scripts/timing.sh
        timing_what="ios.sh test${*:+ $*}"
        trap 'timing_note $?' EXIT
        if [ $# -gt 0 ]; then
            servers=("$@")
        else
            servers=(asaroton)
            [ -n "${SMALTINO_SKIP_SYNAPSE:-}" ] || servers+=(synapse)
        fi
        [ ${#servers[@]} -le ${#simulators[@]} ] \
            || { echo "${#simulators[@]} servers at most: each has a simulator to itself" >&2; exit 2; }
        for server in "${servers[@]}"; do
            if [[ -n ${LAB_PORT:-} && $server != "${servers[0]}" ]]; then
                echo "LAB_PORT would give different labs the same port. Unset it or select one lab." >&2
                exit 2
            fi
        done
        # (xcodebuild's -test-iterations and -retry-tests-on-failure: see the top.)
        iterations=()
        [ -z "${SMALTINO_IOS_ITERATIONS:-}" ] || iterations=(-test-iterations "$SMALTINO_IOS_ITERATIONS")
        if [ -n "${SMALTINO_IOS_RETRY:-}" ] && [ "$SMALTINO_IOS_RETRY" != 0 ]; then
            [[ "$SMALTINO_IOS_RETRY" =~ ^[1-9][0-9]?$ ]] \
                || { echo "SMALTINO_IOS_RETRY: how many retries, 1 to 99" >&2; exit 2; }
            [ -z "${SMALTINO_IOS_ITERATIONS:-}" ] \
                || { echo "SMALTINO_IOS_RETRY or SMALTINO_IOS_ITERATIONS, not both" >&2; exit 2; }
            iterations=(-retry-tests-on-failure -test-iterations $((SMALTINO_IOS_RETRY + 1)))
        fi
        build
        # The tests are built once, and every run then only runs what was built: from the
        # file that says what there is to run (.xctestrun), without the project, so that two
        # runs at the same time have nothing of Xcode's build to share. The file's name has
        # the simulators' version in it; one of an earlier version is not to be picked up.
        on_mac sh -c 'rm -f ios/build/Build/Products/*.xctestrun'
        # (With the Swift packages that build-ios.sh fetched, in their one folder on the Mac.)
        on_mac xcodebuild build-for-testing -project ios/Smaltino.xcodeproj -scheme Smaltino \
            -destination "generic/platform=iOS Simulator" -derivedDataPath ios/build -quiet \
            -clonedSourcePackagesDirPath "../smaltino.packages-$(sha256sum ios/Smaltino.xcodeproj/project.xcworkspace/xcshareddata/swiftpm/Package.resolved | cut -c1-12)" \
            -disableAutomaticPackageResolution "CURRENT_PROJECT_VERSION=$build_number" \
            ${team:+"DEVELOPMENT_TEAM=$team"}
        xctestrun=$(on_mac sh -c 'ls ios/build/Build/Products/*.xctestrun')
        mac_home=$(ssh -o BatchMode=yes "$mac" 'echo $HOME')
        only=()
        # (Several, separated by commas: the tests a run before failed, run again.)
        IFS=, read -ra wanted <<< "${SMALTINO_IOS_TEST:-}"
        for test in "${wanted[@]}"; do only+=(-only-testing:"SmaltinoUITests/$test"); done
        # Several classes at a time when it is the whole suite: Xcode runs each on a copy
        # of the simulator. (The tests keep out of each other's way at the lab server: every
        # test has names of its own.) Fifty tests took fifty minutes one after the other, and
        # twenty with three at a time on a Mac that five helpers were building on as well.
        # A checkout beside the main one takes two: there may be several of those.
        count=${SMALTINO_IOS_WORKERS:-}
        if [ -z "$count" ] && [ -z "${SMALTINO_IOS_TEST:-}" ]; then
            [ -z "$tree" ] && count=3 || count=2
        fi
        workers=()
        [ "${count:-1}" -le 1 ] || workers=(-parallel-testing-enabled YES -parallel-testing-worker-count "$count")
        mkdir -p "$kept"
        # The lab servers first, one after the other: one that does not start stops this
        # here, before any run is under way.
        restarts_locked=
        for server in "${servers[@]}"; do
            lock_restarts "$server"
            LAB_SERVER=$server scripts/lab.sh start 8>&- > /dev/null
        done
        # A whole suite runs its servers one after the other. Side by side (two simulators,
        # each with its copies for the workers) took 52 to 59 minutes and failed four whole
        # suites of four on 23 and 24 November, always the notification tests in Synapse's run;
        # one at a time took 11 to 23 (asaroton) and 10 to 15 minutes (Synapse), and passed.
        # Chosen tests are few: their servers still run side by side.
        status=0
        if [ -z "${SMALTINO_IOS_TEST:-}" ]; then
            for i in "${!servers[@]}"; do
                only=()
                if [ "${servers[$i]}" = synapse ] && [ -n "${SMALTINO_IOS_SYNAPSE_HALF:-}" ]; then
                    mapfile -t wanted < <(grep -hoE '^(final )?class [A-Za-z0-9]+Tests:' ios/SmaltinoUITests/*.swift \
                        | sed -E 's/.*class //; s/:$//' | LC_ALL=C sort -u | awk -v half="$SMALTINO_IOS_SYNAPSE_HALF" 'NR % 2 == half')
                    [ "${#wanted[@]}" -gt 0 ] || { echo "no half $SMALTINO_IOS_SYNAPSE_HALF of the classes" >&2; exit 2; }
                    for test in "${wanted[@]}"; do only+=(-only-testing:"SmaltinoUITests/$test"); done
                    echo "ios-synapse takes ${#wanted[@]} classes, half $SMALTINO_IOS_SYNAPSE_HALF"
                fi
                # (In the background and waited for at once: as part of `||` the function
                # would run without `set -e`, and go on past a step that failed.)
                launch_tests "${servers[$i]}" "${simulators[$i]}"
                wait $! || status=1
            done
            exit "$status"
        fi
        runs=()
        for i in "${!servers[@]}"; do
            launch_tests "${servers[$i]}" "${simulators[$i]}"
            runs+=($!)
        done
        for run in "${runs[@]}"; do
            wait "$run" || status=1
        done
        exit "$status"
        ;;
    mac) on_mac "$@" ;;
    copy) echo "$copy" ;;
    forget)
        [ -n "$tree" ] || { echo "the main checkout's copy on the Mac stays" >&2; exit 2; }
        # (Shut down first: one that is running is not deleted.)
        for name in "${simulators[@]}"; do
            ssh -o BatchMode=yes "$mac" "xcrun simctl shutdown $name; xcrun simctl delete $name" 2> /dev/null || true
        done
        ssh -o BatchMode=yes "$mac" "rm -rf src/smaltino-$tree"
        ;;
    *) sed -n '2,25p' "$0" >&2; exit 2 ;;
esac
