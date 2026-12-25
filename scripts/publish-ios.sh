#!/usr/bin/env bash
# Puts a build of the iOS app on TestFlight, from this desktop through the Mac that builds
# it (scripts/ios.sh), as scripts/publish-android.sh does for Android:
#   1. copies the tree to the Mac and builds an optimised core for phones there;
#   2. archives the app there, its build number from scripts/mobile-build-number.sh (as Android's
#      versionCode), unsigned, and then signed as no one in particular with what it asks
#      leave for: first the extensions inside it, for notifications, for sharing and for
#      showing the screen in a call (ios/generated/SmaltinoNotifications.entitlements, made
#      from ios/SmaltinoNotifications.entitlements with Apple's leave to show nothing for a
#      push unless SMALTINO_IOS_NSE_FILTERING=0: scripts/ios-nse-entitlements.py;
#      ios/SmaltinoShare.entitlements, ios/SmaltinoBroadcast.entitlements: the app group),
#      then the app around it
#      (ios/generated/Smaltino.entitlements, made from ios/Smaltino.entitlements);
#   3. exports it for the App Store, signed as the team by Apple's cloud signing, and uploads
#      it to App Store Connect. Apple processes it (10 to 30 minutes), and TestFlight then
#      offers it to the team's testers.
#
#   scripts/publish-ios.sh
#   scripts/publish-ios.sh --export-only   stops short of uploading: the app as it would go
#                                          out is left on the Mac (ios/build/export), and
#                                          what it and its extension are signed for is
#                                          shown. For trying a change to the signing; the
#                                          only form a checkout beside the main one may use.
#
# With SMALTINO_IOS_WHAT_TO_TEST=1, once the upload has gone through, TestFlight's "What to
# Test" of the build is written from docs/changes (scripts/testflight-what-to-test.py): it waits
# for Apple to process the build. Whatever becomes of that, the upload stands.
#
# Before it: the test classes the change touches pass on both lab servers (at least
# ChatTests, plus the classes nearest the change). The whole suite runs every night
# (scripts/ios-nightly.sh).
#
# Needed, outside the repository:
#   - here, ~/.config/smaltino/app-store-connect, lines TEAM_ID=…, KEY_ID=… and ISSUER_ID=…
#     (the developer team, and the App Store Connect API key below);
#   - on the Mac, that key itself: ~/.appstoreconnect/private_keys/AuthKey_<KEY_ID>.p8
#     (App Store Connect → Users and Access → Integrations, role Admin). xcodebuild signs in
#     with it. The keychain of the Mac's user is locked to an ssh session, so nothing here
#     signs with a certificate of its own: the archive is unsigned, and the export has Apple
#     sign it with a certificate Apple keeps ("Cloud Managed Apple Distribution", which the
#     Admin role allows). An unsigned archive says nothing of what the app asks leave for,
#     and the export then leaves it out: so the archive is signed ad hoc, which takes no
#     certificate, with the app's entitlements, and the export carries them over (its
#     "development" push becomes "production", and Apple's profile for the app has it).
#     The export also asks Apple for whatever the signing needs and is not there yet
#     (-allowProvisioningUpdates): an App ID, a profile.
set -euo pipefail
cd "$(dirname "$0")/.."
# How long this run took goes into .lab/rounds.log.
. scripts/timing.sh
trap 'timing_note $?' EXIT
mac=${SMALTINO_MAC:-mac}
only_export=
case "${1:-}" in
    "") ;;
    --export-only) only_export=1 ;;
    *) sed -n '2,19p' "$0" >&2; exit 2 ;;
esac
# This checkout's copy on the Mac (scripts/ios.sh: the main one's, or one of its own).
copy=$(scripts/ios.sh copy)
[ -n "$only_export" ] || [ "$copy" = src/smaltino ] \
    || { echo "publish-ios: only the main checkout uploads; here, --export-only" >&2; exit 1; }

config=$HOME/.config/smaltino/app-store-connect
[ -s "$config" ] || { echo "publish-ios: no $config (TEAM_ID, KEY_ID, ISSUER_ID)" >&2; exit 1; }
TEAM_ID=$(sed -n 's/^TEAM_ID=//p' "$config")
KEY_ID=$(sed -n 's/^KEY_ID=//p' "$config")
ISSUER_ID=$(sed -n 's/^ISSUER_ID=//p' "$config")
[ -n "$TEAM_ID" ] && [ -n "$KEY_ID" ] && [ -n "$ISSUER_ID" ] \
    || { echo "publish-ios: $config needs TEAM_ID, KEY_ID and ISSUER_ID" >&2; exit 1; }

git diff --quiet HEAD -- ios crates Cargo.lock \
    || { echo "publish-ios: ios/ or crates/ has uncommitted changes" >&2; exit 1; }
build=$(scripts/mobile-build-number.sh)
commit=$(git rev-parse --short HEAD)
home=
[ ! -s ~/.config/smaltino/home-url ] || home=$(tr -d '[:space:]' < ~/.config/smaltino/home-url)
push=
[ ! -s ~/.config/smaltino/push-url ] || push=$(tr -d '[:space:]' < ~/.config/smaltino/push-url)
# A key for Giphy, where there is one: the app then offers a search for GIFs.
giphy=
[ ! -s ~/.config/smaltino/giphy.key ] || giphy=$(tr -d '[:space:]' < ~/.config/smaltino/giphy.key)

# The site and its Apple association are verified before opting a release in.
sign_in_links=${SMALTINO_IOS_SIGN_IN_LINKS:-0}
case "$sign_in_links" in
    0|1) ;;
    *) echo "publish-ios: SMALTINO_IOS_SIGN_IN_LINKS must be 0 or 1" >&2; exit 2 ;;
esac
# The extension's leave to show nothing for a push the app would say nothing of: claimed
# unless SMALTINO_IOS_NSE_FILTERING=0, the way out should the App ID's profile lack it.
nse_filtering=${SMALTINO_IOS_NSE_FILTERING:-1}
case "$nse_filtering" in
    0|1) ;;
    *) echo "publish-ios: SMALTINO_IOS_NSE_FILTERING must be 0 or 1" >&2; exit 2 ;;
esac
what_to_test=${SMALTINO_IOS_WHAT_TO_TEST:-0}
case "$what_to_test" in
    0|1) ;;
    *) echo "publish-ios: SMALTINO_IOS_WHAT_TO_TEST must be 0 or 1" >&2; exit 2 ;;
esac
scripts/ios.sh sync
key="\$HOME/.appstoreconnect/private_keys/AuthKey_$KEY_ID.p8"
# Everything on the Mac in one go: a dropped connection leaves nothing half-uploaded behind
# that a second run would trip over (the archive and export are made anew each time).
ssh -o BatchMode=yes "$mac" "set -e; cd $copy
    [ -s $key ] || { echo 'publish-ios: the API key is not on the Mac: $key' >&2; exit 1; }
    env SMALTINO_TEAM='$TEAM_ID' SMALTINO_IOS_SIGN_IN_LINKS='$sign_in_links' SMALTINO_IOS_NSE_FILTERING='$nse_filtering' SMALTINO_HOME='$home' SMALTINO_PUSH='$push' SMALTINO_GIPHY='$giphy' SMALTINO_VERSION='$commit' scripts/build-ios.sh --release --device-only
    auth=(-allowProvisioningUpdates -authenticationKeyPath $key
          -authenticationKeyID '$KEY_ID' -authenticationKeyIssuerID '$ISSUER_ID')
    rm -rf ios/build/Smaltino.xcarchive ios/build/export
    xcodebuild archive -project ios/Smaltino.xcodeproj -scheme Smaltino -configuration Release \\
        -destination generic/platform=iOS -archivePath ios/build/Smaltino.xcarchive \\
        -derivedDataPath ios/build/release -quiet CODE_SIGNING_ALLOWED=NO \\
        -clonedSourcePackagesDirPath ../smaltino.packages-$(sha256sum ios/Smaltino.xcodeproj/project.xcworkspace/xcshareddata/swiftpm/Package.resolved | cut -c1-12) -disableAutomaticPackageResolution \\
        DEVELOPMENT_TEAM='$TEAM_ID' CURRENT_PROJECT_VERSION='$build'
    app=ios/build/Smaltino.xcarchive/Products/Applications/Smaltino.app
    # From the inside out: the app's signature covers the extensions', and all cover the
    # frameworks the app carries (LiveKit's WebRTC and its Rust part, for calls), which
    # are signed first, as they are, with nothing to ask leave for.
    # (The Mac's shell is zsh, which takes a pattern that finds nothing for an error.)
    [ ! -d \$app/Frameworks ] || find \$app/Frameworks -maxdepth 1 -name '*.framework' \\
        -exec codesign --force --sign - {} \\;
    codesign --force --sign - --entitlements ios/generated/SmaltinoNotifications.entitlements --generate-entitlement-der \\
        \$app/PlugIns/SmaltinoNotifications.appex
    # (Where the app's Release configuration embeds it: not until Apple knows its App ID.)
    [ ! -d \$app/PlugIns/SmaltinoShare.appex ] || codesign --force --sign - \\
        --entitlements ios/SmaltinoShare.entitlements --generate-entitlement-der \$app/PlugIns/SmaltinoShare.appex
    # (The one that broadcasts the screen carries LiveKit's code, linked in, and uses the
    # frameworks of the app around it: it has none of its own to sign.)
    [ ! -d \$app/PlugIns/SmaltinoBroadcast.appex ] || codesign --force --sign - \\
        --entitlements ios/SmaltinoBroadcast.entitlements --generate-entitlement-der \$app/PlugIns/SmaltinoBroadcast.appex
    codesign --force --sign - --entitlements ios/generated/Smaltino.entitlements --generate-entitlement-der \$app
    sed -e 's/TEAM_ID/$TEAM_ID/' ${only_export:+-e 's|<string>upload</string>|<string>export</string>|'} \\
        ios/ExportOptions.plist > ios/build/ExportOptions.plist
    xcodebuild -exportArchive -archivePath ios/build/Smaltino.xcarchive \\
        -exportOptionsPlist ios/build/ExportOptions.plist -exportPath ios/build/export \\
        \"\${auth[@]}\" -quiet
    # Xcode leaves what it worked on in the Mac's temp folder, nearly half a GB at every upload
    #: what this one left goes, and what one before it that
    # failed left a day ago or more. Only the app's own, and never a reason to fail.
    find \"\$(getconf DARWIN_USER_TEMP_DIR)\" -maxdepth 1 -type d -name 'XcodeDistPipeline.*' \\
        \\( -newer ios/build/ExportOptions.plist -o -mtime +1 \\) \\
        -exec test -d {}/Root/Payload/Smaltino.app \\; -exec rm -rf {} + || true"
if [ -n "$only_export" ]; then
    # What came out, taken apart: what each part is signed for, and by which of Apple's
    # profiles.
    ssh -o BatchMode=yes "$mac" "set -e; cd $copy/ios/build/export
        rm -rf taken-apart && mkdir taken-apart && unzip -q *.ipa -d taken-apart
        for part in taken-apart/Payload/Smaltino.app taken-apart/Payload/Smaltino.app/PlugIns/*.appex; do
            echo \"== \$part\"
            codesign -d --entitlements - --xml \"\$part\" 2> /dev/null | plutil -p - || true
            security cms -D -i \"\$part/embedded.mobileprovision\" 2> /dev/null | plutil -extract Name raw - || true
        done"
    echo "exported $build ($commit) on the Mac, not uploaded: $copy/ios/build/export"
else
    echo "uploaded $build ($commit) to App Store Connect: TestFlight offers it once Apple has processed it"
    if [ "$what_to_test" = 1 ]; then
        scripts/testflight-what-to-test.py "$build" \
            || echo "publish-ios: $build is uploaded, but its What to Test is not written: scripts/testflight-what-to-test.py $build" >&2
    fi
fi
