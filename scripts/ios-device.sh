#!/usr/bin/env bash
# Runs the iOS UI tests on the test iPhone, a real one, cabled to the Mac that builds the app
# (scripts/ios.sh runs them in simulators): what a simulator never shows, such as a ring on
# the lock screen or a notification through Apple to a device. docs/IOS-DEVICE.md says how
# the phone is set up, and why this is as it is.
#
#   scripts/ios-device.sh check                 says whether the phone is there and ready
#                                               (cabled, its developer disk image, no
#                                               passcode) and whether the Mac can sign for it
#   scripts/ios-device.sh build                 builds the app and its tests for the phone,
#                                               signed for it
#   scripts/ios-device.sh test SERVER [TEST...] builds, and runs the UI tests on the phone
#                                               against the lab server SERVER (asaroton or
#                                               synapse). TEST as SMALTINO_IOS_TEST has them
#                                               (Class, or Class/test; SMALTINO_IOS_TEST is
#                                               read too); all of them where none is named.
#                                               Only the tests cleared for the phone run
#                                               there (Phone.cleared); the others skip.
#   scripts/ios-device.sh forget                takes this checkout's copy for the phone off
#                                               the Mac
#
# One run at a time on the phone, whichever checkout's: the lock is .lab/iphone.lock, held
# for the whole run (with `-o`: nothing this starts keeps it). What xcodebuild said is in
# .lab/ios-device/test-SERVER.log (build.log for the build), the tests' own attachments
# (pictures of smaltino's screen, "app-…", and the tests' notes) in
# .lab/ios-device/shots-SERVER/, and the results summed up in
# .lab/ios-device/summary-SERVER.txt. The results bundle on the Mac is deleted once those
# are out of it. SMALTINO_IPHONE_KEEP_RESULTS=1 keeps a copy of it first, as
# .lab/ios-device/device-results-SERVER.xcresult, but only where every attachment in it is
# the tests' own (none of XCTest's, see below).
#
# The app claims the project's links to rooms, https://links.smaltino.org/#/…, as the
# opted-in Release build does (applinks:links.smaltino.org, scripts/ios-sign-in-entitlements.py;
# its sign-in stays that of any development build): iOS hands such a link to it on the
# phone (PhoneLinkTests). The build log says what the signed app claims.
# SMALTINO_IOS_APP_LINKS=0 builds it without.
#
# On a physical device, nothing of the system screens or of
# another app is kept (docs/IOS-DEVICE.md, "Privacy"). No film or picture by XCTest itself,
# no diagnostics of the phone, and only the tests' own attachments are fetched.
#
# The tests know they are on a phone by SMALTINO_DEVICE (ios/SmaltinoUITests/Phone.swift):
# the tests of what only a phone can tell skip without it, and every test wakes the phone
# first. The lab is reached over the test network (scripts/lab-lan.sh, for the time of the
# run), at this desktop's address there.
#
# SMALTINO_IOS_APPLE=ADDRESS has Apple deliver real notifications, as for scripts/ios.sh: a
# push gateway with Apple's key that the lab asaroton reaches. SMALTINO_IOS_APPLE=local
# starts one here for the run (on 127.0.0.2:38479, the gateway of this tree built for it,
# with the key from ~/.config/smaltino: apns-key.p8, apns, app-store-connect), stopped
# again at the end. A development build on a phone has a token of Apple's sandbox, as the
# simulator does: the gateway sends it there (the app says it is net.oele.smaltino.ios.dev).
#
# SMALTINO_SIRI_OPEN_WAIT=MINUTES[,MINUTES AGAIN] runs PhoneSiriTests' probe that asks Siri to
# open the app by its name that long after the install (skipped without it: it waits).
# SMALTINO_SIRI_OPEN_CONTROL=1 with it makes that probe a control: it first asks Siri to open
# two of Apple's apps (Settings, Clock), only noting whether each came to the front.
# SMALTINO_SIRI_OPEN_PHRASES="A;B;…" gives the control other phrases, and
# SMALTINO_SIRI_OPEN_READ=1 signs in first and asks Siri to read out a new message at the end.
#
# SMALTINO_IOS_UITESTS_NAME=NAME builds the UI tests as NAME (letters and digits), so that the
# runner XCTest puts on the phone is called NAME-Runner rather than SmaltinoUITests-Runner: no
# second app with "Smaltino" in its name for Siri to weigh (PhoneSiriTests' probe). The app
# itself is built as always.
#
# SMALTINO_IPHONE=NAME is the phone's name, as `xcrun devicectl list devices` shows it
# (set this to select a dedicated test device). The Mac is shared: a run waits, as the helpers' rules for
# the Mac have it, while two other checkouts run `scripts/ios.sh test` or one publishes to
# TestFlight or runs the nightly suite, and never starts between 00:15 and 04:00 or after
# 23:30. The copy on the Mac is one of its own beside the checkout's own
# (~/src/smaltino-NAMEphone, ~/src/smaltino-phone for the main checkout), so that a build
# for the phone and one for the simulators never write over each other.
set -euo pipefail
cd "$(dirname "$0")/.."
mac=${SMALTINO_MAC:-mac}
phone=${SMALTINO_IPHONE:-}
lab=$(readlink -f .lab)
kept=$lab/ios-device
mkdir -p "$kept"

# This checkout's own copy for the phone: scripts/ios.sh's name for the checkout, and "phone".
tree=$(env -u SMALTINO_IOS_TREE scripts/ios.sh copy | sed -n 's|^src/smaltino-\{0,1\}||p')
export SMALTINO_IOS_TREE=${tree}phone
copy=src/smaltino-$SMALTINO_IOS_TREE
keychain='$HOME/Library/Keychains/smaltino-device.keychain-db'

on_mac() {
    local line
    printf -v line '%q ' "$@"
    ssh -o BatchMode=yes "$mac" "cd $copy && $line"
}

# The phone's identifier, where it is connected; fails, saying why, where it is not.
udid() {
    local row
    : "${SMALTINO_IPHONE:?Set SMALTINO_IPHONE to a dedicated test device listed by devicectl}"
    row=$(ssh -o BatchMode=yes "$mac" xcrun devicectl list devices 2> /dev/null | awk -v n="$phone" '$1 == n && /physical/')
    [ -n "$row" ] || { echo "ios-device: no phone named $phone at the Mac (xcrun devicectl list devices)" >&2; return 1; }
    case "$row" in
        *unavailable*|*disconnected*)
            echo "ios-device: $phone is known to the Mac but not connected: is its cable in, and is it on?" >&2
            return 1 ;;
    esac
    awk '{ print $2 }' <<< "$row"
}

# Whether the phone is ready for a run: connected, and no passcode. (Asleep is no matter:
# every test wakes it, Phone.swift.)
ready() {
    local id state
    id=$(udid) || return 1
    state=$(ssh -o BatchMode=yes "$mac" xcrun devicectl list devices 2> /dev/null | awk -v n="$phone" '$1 == n')
    # Without its developer disk image xcodebuild mounts it as a run begins; said all the same.
    [[ "$state" != *"no DDI"* ]] || echo "ios-device: $phone has no developer disk image mounted yet: xcodebuild mounts it" >&2
    state=$(ssh -o BatchMode=yes "$mac" xcrun devicectl device info lockState --device "$id" 2>&1) \
        || { echo "ios-device: the Mac cannot ask $phone whether it is locked: $state" >&2; return 1; }
    if grep -q 'passcodeRequired: true' <<< "$state"; then
        echo "ios-device: $phone has a passcode (or is locked with one): a test cannot open it. Turn the passcode off on the phone (Settings → Face ID & Passcode)." >&2
        return 1
    fi
    echo "$id"
}

# Whether the Mac can sign for the phone (scripts/ios-device-signing.sh made its keychain).
signing() {
    ssh -o BatchMode=yes "$mac" "[ -s $keychain ] && [ -s .config/smaltino-device/keychain.password ]" \
        || { echo "ios-device: the Mac has no keychain to sign for the phone with: scripts/ios-device-signing.sh says what is missing" >&2; return 1; }
}

# Waits until the Mac may be used, by the helpers' rules for it; fails at 23:30 or later.
mac_free() {
    local now others busy said=
    while :; do
        now=$(date +%H%M)
        [[ "$now" < "2330" ]] || { echo "ios-device: 23:30 or later: nothing is started on the Mac now" >&2; return 1; }
        if [[ "$now" > "0014" && "$now" < "0400" ]]; then sleep 60; continue; fi
        # (Each run of ios.sh is several processes in one folder.)
        others=$(for p in $(pgrep -f '^bash [^ ]*scripts/ios[.]sh test' || true); do readlink "/proc/$p/cwd" || true; done \
            | sort -u | grep -cvx "$PWD" || true)
        busy=$(pgrep -fc '^bash [^ ]*scripts/(publish-ios|ios-nightly)[.]sh' || true)
        [ "${others:-0}" -gt 1 ] || [ "${busy:-0}" -gt 0 ] || return 0
        [ -n "$said" ] || echo "ios-device: waiting for the Mac ($others other iOS test runs, $busy publishing or nightly)" >&2
        said=1
        sleep 30
    done
}

# The keychain that signs for the phone, among the Mac's user's keychains for the time of a
# build (and open), and out of them again after it.
# (In bash there: the Mac's own shell is zsh, which splits no words.)
keychain_in() {
    ssh -o BatchMode=yes "$mac" bash -s <<'MAC'
set -e
kc=$HOME/Library/Keychains/smaltino-device.keychain-db
security unlock-keychain -p "$(cat "$HOME/.config/smaltino-device/keychain.password")" "$kc"
list=$(security list-keychains -d user | tr -d '"' | xargs)
case " $list " in *" $kc "*) ;; *) security list-keychains -d user -s $list "$kc" ;; esac
MAC
}
keychain_out() {
    ssh -o BatchMode=yes "$mac" bash -s <<'MAC' || true
kc=$HOME/Library/Keychains/smaltino-device.keychain-db
list=$(security list-keychains -d user | tr -d '"' | xargs -n1 | grep -vx "$kc" | xargs)
[ -z "$list" ] || security list-keychains -d user -s $list
security lock-keychain "$kc"
MAC
}

# The build itself, into $kept/build.log (see `build`). Each step's failure is the end of it.
build_steps() {
    local id=$1 config team key_id issuer home packages attempt status build_number domains signed siri
    local links=${SMALTINO_IOS_APP_LINKS:-1}
    local runner=${SMALTINO_IOS_UITESTS_NAME:-}
    [[ "$runner" =~ ^[A-Za-z0-9]*$ ]] || { echo "ios-device: SMALTINO_IOS_UITESTS_NAME: letters and digits only"; return 2; }
    local filtering=${SMALTINO_IOS_NSE_FILTERING:-1}
    build_number=$(scripts/mobile-build-number.sh) || return
    config=$HOME/.config/smaltino/app-store-connect
    [ -s "$config" ] || { echo "ios-device: no $config (TEAM_ID, KEY_ID, ISSUER_ID)"; return 1; }
    team=$(sed -n 's/^TEAM_ID=//p' "$config")
    key_id=$(sed -n 's/^KEY_ID=//p' "$config")
    issuer=$(sed -n 's/^ISSUER_ID=//p' "$config")
    home=
    [ ! -s ~/.config/smaltino/home-url ] || home=$(tr -d '[:space:]' < ~/.config/smaltino/home-url)
    scripts/ios.sh sync || return
    # The core for phones, and the bindings and Swift packages with it; and the app's
    # entitlements, with the project's links to rooms unless SMALTINO_IOS_APP_LINKS=0, and the
    # extension's, with Apple's leave to show nothing for a push unless
    # SMALTINO_IOS_NSE_FILTERING=0 (scripts/ios-nse-entitlements.py).
    on_mac env SMALTINO_HOME="$home" SMALTINO_TEAM="$team" SMALTINO_VERSION="$(git rev-parse --short HEAD)" \
        SMALTINO_IOS_APP_LINKS="$links" SMALTINO_IOS_NSE_FILTERING="$filtering" scripts/build-ios.sh --device-only || return
    on_mac sh -c 'rm -f ios/build/device/Build/Products/*.xctestrun' || return
    keychain_in || return
    # The app and its tests, for the phone, signed by the keychain above; the profiles (and
    # the phone among the team's devices) are made on the way through the API key, as
    # scripts/publish-ios.sh has Apple sign for TestFlight.
    packages=../smaltino.packages-$(sha256sum ios/Smaltino.xcodeproj/project.xcworkspace/xcshareddata/swiftpm/Package.resolved | cut -c1-12)
    for attempt in 1 2; do
        status=0
        # (The keychain opened again in the same ssh session as the build: opened in another,
        # codesign could not use its key, errSecInternalComponent, 2026-12-03.)
        ssh -o BatchMode=yes "$mac" "cd $copy \
            && security unlock-keychain -p \"\$(cat \$HOME/.config/smaltino-device/keychain.password)\" $keychain \
            && xcodebuild build-for-testing -project ios/Smaltino.xcodeproj -scheme Smaltino \
            -configuration Debug -destination 'platform=iOS,id=$id' -derivedDataPath ios/build/device \
            -clonedSourcePackagesDirPath $packages -disableAutomaticPackageResolution \
            DEVELOPMENT_TEAM=$team CURRENT_PROJECT_VERSION=$build_number ${runner:+SMALTINO_UITESTS_NAME=$runner} -allowProvisioningUpdates -allowProvisioningDeviceRegistration \
            -authenticationKeyPath \$HOME/.appstoreconnect/private_keys/AuthKey_$key_id.p8 \
            -authenticationKeyID $key_id -authenticationKeyIssuerID $issuer -quiet" || status=$?
        # Once more from nothing where a module of an earlier build stands in the way.
        [ "$status" -ne 0 ] && [ "$attempt" = 1 ] \
            && tail -50 "$kept/build.log" | grep -q 'has been modified since the module file' || break
        on_mac rm -rf ios/build/device
    done
    keychain_out
    [ "$status" -eq 0 ] || return "$status"
    # The associated domains the app was signed with, in the log; a build that was to claim the
    # project's links fails without them.
    domains=$(on_mac codesign -d --entitlements - --xml ios/build/device/Build/Products/Debug-iphoneos/Smaltino.app \
        | python3 -c 'import plistlib, sys; print(" ".join(plistlib.loads(sys.stdin.buffer.read()).get("com.apple.developer.associated-domains", [])))') \
        || { echo "ios-device: the signed app's entitlements could not be read"; return 1; }
    echo "ios-device: the app is signed with associated domains: ${domains:-none}"
    [ "$links" = 0 ] || [[ " $domains " == *" applinks:links.smaltino.org "* ]] \
        || { echo "ios-device: the app was not signed with applinks:links.smaltino.org"; return 1; }
    # And whether the extension for notifications was signed with the leave to show nothing.
    signed=$(on_mac codesign -d --entitlements - --xml \
        ios/build/device/Build/Products/Debug-iphoneos/Smaltino.app/PlugIns/SmaltinoNotifications.appex \
        | python3 -c 'import plistlib, sys; print(int(plistlib.loads(sys.stdin.buffer.read()).get("com.apple.developer.usernotifications.filtering", False)))') \
        || { echo "ios-device: the extension's entitlements could not be read"; return 1; }
    echo "ios-device: the extension is signed with notification filtering: $([ "$signed" = 1 ] && echo yes || echo no)"
    [ "$signed" = "$filtering" ] \
        || { echo "ios-device: the extension's filtering ($signed) is not what was asked ($filtering)"; return 1; }
    # And whether the app may be asked by Siri (PhoneSiriTests): said, not required.
    siri=$(on_mac codesign -d --entitlements - --xml ios/build/device/Build/Products/Debug-iphoneos/Smaltino.app \
        | python3 -c 'import plistlib, sys; print(int(plistlib.loads(sys.stdin.buffer.read()).get("com.apple.developer.siri", False)))') \
        || siri=unreadable
    echo "ios-device: the app is signed with Siri: $([ "$siri" = 1 ] && echo yes || echo "no ($siri)")"
    # And what the UI tests' runner is called on the phone.
    echo "ios-device: the UI tests' runner is called: $(on_mac plutil -extract CFBundleName raw \
        "ios/build/device/Build/Products/Debug-iphoneos/${runner:-SmaltinoUITests}-Runner.app/Info.plist" || echo unreadable)"
}

# Builds the app and its tests for the phone (whose identifier is $1), signed for it.
build() {
    echo "building for $phone: $kept/build.log"
    : > "$kept/build.log"
    cleanup+=(keychain_out)
    build_steps "$1" >> "$kept/build.log" 2>&1 \
        || { tail -30 "$kept/build.log" >&2; echo "ios-device: the build failed: $kept/build.log" >&2; return 1; }
}

command=${1:-}
[ $# -eq 0 ] || shift
case "$command" in
    check)
        id=$(ready)
        echo "$phone ($id): connected, no passcode"
        if signing; then echo "the Mac can sign for it"; else exit 1; fi
        ;;
    build|test)
        # One run at a time on the phone (and not two builds into the same copy either).
        if [ -z "${SMALTINO_IPHONE_LOCKED:-}" ]; then
            flock -n "$lab/iphone.lock" true || echo "ios-device: waiting for another run on the phone to end ($lab/iphone.lock)" >&2
            SMALTINO_IPHONE_LOCKED=1 exec flock -o "$lab/iphone.lock" "$PWD/scripts/ios-device.sh" "$command" "$@"
        fi
        . scripts/timing.sh
        timing_what="ios-device.sh $command${*:+ $*}"
        if [ "$command" = test ]; then
            server=${1:-}
            [ -n "$server" ] || { echo "ios-device: test SERVER [TEST...]: asaroton or synapse" >&2; exit 2; }
            shift
        fi
        cleanup=()
        finish() {
            local status=$?
            for step in "${cleanup[@]}"; do eval "$step" || true; done
            timing_note "$status"
        }
        trap finish EXIT
        mac_free
        id=$(ready)
        signing
        build "$id"
        [ "$command" = test ] || { echo "built for $phone"; exit 0; }

        # What the tests run: the names given, or SMALTINO_IOS_TEST's.
        # (Named for the UI tests' target in the build's .xctestrun, below.)
        wanted=("$@")
        [ $# -gt 0 ] || IFS=, read -ra wanted <<< "${SMALTINO_IOS_TEST:-}"

        test_on_phone() {
        # The lab server, and the way to it from the phone: this desktop's address on the
        # network the Mac (and the phone, on the same Wi-Fi) is on.
        url=$(LAB_SERVER=$server scripts/lab.sh url)
        port=${url##*:}
        LAB_SERVER=$server scripts/lab.sh start > /dev/null
        mac_address=$(ssh -o BatchMode=yes "$mac" ipconfig getifaddr en0 || ssh -o BatchMode=yes "$mac" ipconfig getifaddr en1)
        address=$(ip -4 route get "$mac_address" | sed -n 's/.* src \([0-9.]*\).*/\1/p')
        [ -n "$address" ] || { echo "ios-device: no address of this desktop toward the Mac ($mac_address)" >&2; exit 1; }
        # The lab proxy, for what a test cannot get at from the phone (the mail the lab
        # server sent; /_proxy/lab, /_proxy/admin), as scripts/ios.sh has it for a simulator.
        coproc PROXY { exec python3 scripts/lab-proxy.py "$url" 0 --follow-stdin "--lab=$server"; }
        read -r proxy <&"${PROXY[0]}"
        cleanup+=("kill $PROXY_PID")
        lan=$kept/lan
        rm -f "$lan/access.log"
        scripts/lab-lan.sh start "$lan" "$address" "$port" "${proxy##*:}"
        cleanup+=("scripts/lab-lan.sh stop $lan")
        sfu=
        { [ "$server" != asaroton ] && [ "$server" != restarts ]; } || sfu=$((port + 880))

        # Apple's real notifications, through a gateway of the run's own where asked.
        apple=${SMALTINO_IOS_APPLE:-}
        if [ "$apple" = local ]; then
            [ "$server" = asaroton ] || { echo "ios-device: SMALTINO_IOS_APPLE is for the lab asaroton only" >&2; exit 2; }
            CARGO_PROFILE_DEV_DEBUG=0 cargo build -q -p smaltino-push
            gateway=127.0.0.2:38479
            (
                export SMALTINO_PUSH_SERVICE_ACCOUNT=$HOME/.config/smaltino/firebase-service-account.json
                export SMALTINO_PUSH_LISTEN=$gateway
                export SMALTINO_PUSH_APNS_KEY=$HOME/.config/smaltino/apns-key.p8
                SMALTINO_PUSH_APNS_KEY_ID=$(sed -n 's/^KEY_ID=//p' "$HOME/.config/smaltino/apns")
                SMALTINO_PUSH_APNS_TEAM_ID=$(sed -n 's/^TEAM_ID=//p' "$HOME/.config/smaltino/app-store-connect")
                export SMALTINO_PUSH_APNS_KEY_ID SMALTINO_PUSH_APNS_TEAM_ID
                export SMALTINO_PUSH_LOG=smaltino_push=debug,info
                exec target/debug/smaltino-push
            ) > "$kept/push-gateway.log" 2>&1 < /dev/null &
            cleanup+=("kill $!")
            for _ in $(seq 50); do curl -s -o /dev/null "http://$gateway/" && break; sleep 0.2; done
            apple=http://$gateway/_matrix/push/v1/notify
        fi
        [ "$server" = asaroton ] || apple=

        log=$kept/test-$server.log
        echo "ios-$server on $phone, the lab at http://$address:$port"
        echo "what xcodebuild says: $log"
        xctestrun=$(on_mac sh -c 'ls ios/build/device/Build/Products/*iphoneos*.xctestrun')
        # The UI tests' name there: SmaltinoUITests, or SMALTINO_IOS_UITESTS_NAME's.
        suite=$(on_mac plutil -convert json -o - "$xctestrun" | python3 -c 'import json, sys
print(next(k for k, v in json.load(sys.stdin).items() if isinstance(v, dict) and v.get("IsUITestBundle")))') \
            || { echo "ios-device: no UI tests in $xctestrun" >&2; exit 1; }
        only=()
        for test in "${wanted[@]}"; do only+=(-only-testing:"$suite/$test"); done
        # Nothing of the phone's screen is kept by XCTest itself (docs/IOS-DEVICE.md,
        # "Privacy"): the screen shows whatever comes to it, other apps' notifications and the
        # lock screen among it. No film of each test (Xcode 27's screenRecording: pictures in
        # its place), none of XCTest's own pictures kept (SystemAttachmentLifetime; and
        # UserAttachmentLifetime, the tests' own say keepAlways), and no sysdiagnose of the
        # phone when a test fails (-collect-test-diagnostics never). What XCTest attaches to a
        # failure whatever these say ("App UI hierarchy" of springboard among it) the tests
        # take off themselves (AppTest.record), and the tests' own pictures are of smaltino
        # alone (AppTest.shot). What is left goes no further than the Mac (below).
        on_mac plutil -replace "$suite".SystemAttachmentLifetime -string keepNever "$xctestrun"
        on_mac plutil -replace "$suite".UserAttachmentLifetime -string keepNever "$xctestrun"
        on_mac plutil -replace "$suite".PreferredScreenCaptureFormat -string screenshots "$xctestrun"
        on_mac rm -rf "ios/build/device-results-$server.xcresult" ios/build/device-shots ios/build/device-run/Logs
        status=0
        # TEST_RUNNER_X reaches the tests as X. (No folder for pictures: the runner is on the
        # phone; they come from the results' attachments.)
        on_mac env TEST_RUNNER_SMALTINO_LAB="http://$address:$port" TEST_RUNNER_SMALTINO_DEVICE=1 \
            TEST_RUNNER_SMALTINO_SFU="$sfu" TEST_RUNNER_SMALTINO_APPLE="$apple" \
            TEST_RUNNER_SMALTINO_RESTARTS="$([ "$server" != restarts ] || echo 1)" \
            TEST_RUNNER_SMALTINO_PROXY="http://$address:${proxy##*:}" \
            TEST_RUNNER_SMALTINO_SIRI_OPEN_WAIT="${SMALTINO_SIRI_OPEN_WAIT:-}" \
            TEST_RUNNER_SMALTINO_SIRI_OPEN_CONTROL="${SMALTINO_SIRI_OPEN_CONTROL:-}" \
            TEST_RUNNER_SMALTINO_SIRI_OPEN_PHRASES="${SMALTINO_SIRI_OPEN_PHRASES:-}" \
            TEST_RUNNER_SMALTINO_SIRI_OPEN_READ="${SMALTINO_SIRI_OPEN_READ:-}" \
            xcodebuild test-without-building -xctestrun "$xctestrun" -destination "platform=iOS,id=$id" \
            -derivedDataPath ios/build/device-run -resultBundlePath "ios/build/device-results-$server.xcresult" \
            -collect-test-diagnostics never -quiet "${only[@]}" > "$log" 2>&1 || status=1
        summary=$kept/summary-$server.txt
        on_mac xcrun xcresulttool get test-results summary --path "ios/build/device-results-$server.xcresult" \
            > "$summary" 2> /dev/null || true
        count=$(python3 -c 'import json, sys; print(json.load(open(sys.argv[1])).get("totalTestCount", 0))' "$summary" 2> /dev/null || echo 0)
        if [ "$status" -eq 0 ] && [ "$count" = 0 ]; then
            echo "ios-$server: no test ran" >> "$log"
            status=1
        fi
        # The tests' own attachments, as files: only those the tests on the phone make (the
        # app's pictures, "app-…", and their notes), chosen by the list of them before
        # anything leaves the Mac. Anything else is XCTest's own and may show the phone's
        # screen: not fetched, and the results on the Mac go with it.
        shots=$kept/shots-$server
        rm -rf "$shots" "$kept/device-results-$server.xcresult"
        mkdir -p "$shots"
        if on_mac sh -c "xcrun xcresulttool export attachments \
            --path ios/build/device-results-$server.xcresult --output-path ios/build/device-shots > /dev/null 2>&1" \
            && scp -q -o BatchMode=yes "$mac:$copy/ios/build/device-shots/manifest.json" "$shots/all.json"; then
            mapfile -t ours < <(python3 - "$shots/all.json" "$shots/manifest.json" "$shots/dropped" <<'PY'
import collections, json, re, sys
ours = re.compile(r"^(app-.+|seen|local-network|phone-settings|banner-check|notification-words|notification-filter|link-route|siri-[a-z0-9-]+)_[0-9]+_[0-9A-Fa-f-]+(\.[a-z]+)?$")
tests, dropped = json.load(open(sys.argv[1])), collections.Counter()
for test in tests:
    kept = [a for a in test.get("attachments", []) if ours.match(a.get("suggestedHumanReadableName", ""))]
    # (Only what kind they are is said: their names up to the first "_", XCTest's own.)
    for a in test.get("attachments", []):
        if a not in kept:
            kind = a.get("suggestedHumanReadableName", "?").split("_")[0]
            dropped[kind + (" (with a failure)" if a.get("isAssociatedWithFailure") else "")] += 1
    test["attachments"] = kept
    for a in kept:
        print(a["exportedFileName"])
json.dump(tests, open(sys.argv[2], "w"), indent=1)
open(sys.argv[3], "w").write("%d\n" % sum(dropped.values()))
if dropped:
    print("ios-device: %d attachment(s) not of the tests' own left behind and deleted on the Mac: %s"
          % (sum(dropped.values()), ", ".join("%s x%d" % kv for kv in sorted(dropped.items()))), file=sys.stderr)
PY
            )
            rm -f "$shots/all.json"
            if [ "${#ours[@]}" -gt 0 ]; then
                ssh -o BatchMode=yes "$mac" "cd $copy/ios/build/device-shots && tar cf - $(printf '%q ' "${ours[@]}")" | tar xf - -C "$shots"
            fi
            echo "the tests' attachments: $shots/ (${#ours[@]})"
            # The results bundle as well, where asked, and only where every attachment in it
            # is the tests' own (nothing was left behind above).
            if [ -n "${SMALTINO_IPHONE_KEEP_RESULTS:-}" ]; then
                if [ "$(cat "$shots/dropped" 2> /dev/null)" = 0 ]; then
                    ssh -o BatchMode=yes "$mac" "cd $copy/ios/build && tar cf - device-results-$server.xcresult" | tar xf - -C "$kept"
                    echo "the results bundle: $kept/device-results-$server.xcresult"
                else
                    echo "ios-device: the results bundle holds attachments of XCTest's own: not kept" >&2
                fi
            fi
            rm -f "$shots/dropped"
        fi
        on_mac rm -rf ios/build/device-shots "ios/build/device-results-$server.xcresult" ios/build/device-run/Logs
        # Whether the phone reached the lab at all: a request from an address other than the
        # Mac's and this desktop's.
        if ! awk -v a="$address" -v m="$mac_address" '$1 != a && $1 != m { found = 1 } END { exit !found }' "$lan/access.log" 2> /dev/null; then
            echo "ios-$server: nothing reached the lab from the phone: is $phone on the same Wi-Fi as the Mac ($mac_address)?" | tee -a "$log" >&2
        fi
        python3 -c 'import json, sys
s = json.load(open(sys.argv[1]))
print("passed %s, failed %s, skipped %s" % (s.get("passedTests"), s.get("failedTests"), s.get("skippedTests")))
for f in s.get("testFailures", []):
    print("FAILED %s: %s" % (f.get("testIdentifierString"), f.get("failureText", "").splitlines()[0] if f.get("failureText") else ""))' "$summary" 2> /dev/null || true
        [ "$status" -eq 0 ] || echo "ios-$server on $phone failed: $log" >&2
        exit "$status"
        }
        if [ "$server" = restarts ]; then
            # Share the restart fixture through EXIT cleanup. Only this shell
            # keeps the descriptor, even when the lab starts a lasting process.
            exec {restart_fd}>"$lab/test-android-restarts.lock"
            trap 'finish {restart_fd}>&-' EXIT
            flock "$restart_fd"
            test_on_phone {restart_fd}>&-
        else
            test_on_phone
        fi
        ;;
    forget) scripts/ios.sh forget ;;
    *) sed -n '2,20p' "$0" >&2; exit 2 ;;
esac
