#!/usr/bin/env bash
# Builds Google Play's build of the Android app (the `play` flavor: android/app/build.gradle.kts)
# as an app bundle, signed with the same key as the APK on the site, and hands it to Google
# Play on one of its tracks (scripts/play-upload.py, through the Google Play Developer API).
#
#   scripts/publish-play.sh [--track internal] [--status draft|completed] [--dry-run]
#
# --track    the track to put it on: internal (the default), alpha, beta, production, or a
#            track of one's own
# --status   draft (the default: it waits in Play Console until it is rolled out there) or
#            completed (out to the track at once; the internal track takes it from an app that
#            Play has not reviewed yet, too)
# --dry-run  builds and checks the bundle as for an upload, and says what would be sent and
#            where; nothing leaves the machine, and no service account is needed
#
# Needed, beside what scripts/build-android.sh needs:
#   - the release key: ~/.config/smaltino/android-release.jks, with its password in the file
#     beside it (as for scripts/publish-android.sh). Both builds are signed with it, and so
#     each can update the other on a device. In Play it is the upload key, and Play App
#     Signing is given the same key to sign what it delivers (Play Console, at the app's
#     creation: "Use a key from Java keystore").
#   - for an upload: a Google Cloud service account with access to the app in Play Console
#     (Users and permissions), its key file at ~/.config/smaltino/play-service-account.json.
#     Not in the repository; never said by this script.
#   - the app created in Play Console, and its very first bundle uploaded there by hand:
#     the API can add releases to an app, not create one.
#
# The version is the same number as the site's APK of the same commit
# (scripts/mobile-build-number.sh), so a device moves from one build to the other only to a
# newer commit. Play takes each version once: a commit already sent is refused there.
set -euo pipefail
cd "$(dirname "$0")/.."
# How long this run took goes into .lab/rounds.log.
. scripts/timing.sh
trap 'timing_note $?' EXIT

track=internal
status=draft
dry=()
while [ $# -gt 0 ]; do
    case "$1" in
        --track) track=${2:?--track needs a track, such as internal}; shift ;;
        --status) status=${2:?--status needs draft or completed}; shift ;;
        --dry-run) dry=(--dry-run) ;;
        *) echo "usage: $0 [--track internal] [--status draft|completed] [--dry-run]" >&2; exit 2 ;;
    esac
    shift
done
case "$status" in
    draft | completed) ;;
    *) echo "publish-play: --status is draft or completed, not $status" >&2; exit 2 ;;
esac

git diff --quiet HEAD -- android crates \
    || { echo "publish-play: android/ or crates/ has uncommitted changes" >&2; exit 1; }
key=$HOME/.config/smaltino/android-release.jks
[ -s "$key" ] && [ -s "${key%.jks}.password" ] \
    || { echo "publish-play: the signing key or its password is not in ~/.config/smaltino" >&2; exit 1; }

export ANDROID_HOME="${ANDROID_HOME:-$HOME/android-sdk}"
if [ -z "${JAVA_HOME:-}" ] && [ -x "$ANDROID_HOME/jdk/bin/java" ]; then
    export JAVA_HOME="$ANDROID_HOME/jdk"
fi
# The core for each processor that android/gradle.properties names: Play hands each device
# the part for its own.
SMALTINO_ANDROID_FLAVOR=play scripts/build-android.sh
abis=$(sed -n 's/^smaltino.abis=//p' android/gradle.properties)
name=$(git rev-parse --short HEAD)
code=$(scripts/mobile-build-number.sh)
# As scripts/publish-android.sh builds the site's APK, less what only that one has: no
# address to look for newer versions at (Play brings them).
more=()
[ ! -s ~/.config/smaltino/home-url ] || more+=("-Psmaltino.home=$(tr -d '[:space:]' < ~/.config/smaltino/home-url)")
if [ -s ~/.config/smaltino/google-services.json ] && [ -s ~/.config/smaltino/push-url ]; then
    more+=("-Psmaltino.firebase=$HOME/.config/smaltino/google-services.json" "-Psmaltino.push=$(tr -d '[:space:]' < ~/.config/smaltino/push-url)")
fi
(cd android && ./gradlew --console=plain -q "-Psmaltino.abis=$abis" "-Psmaltino.versionCode=$code" \
    "-Psmaltino.versionName=$name" "-Psmaltino.keystore=$key" \
    "-Psmaltino.giphy=$(tr -d '[:space:]' < ~/.config/smaltino/giphy.key 2>/dev/null || true)" "${more[@]}" bundlePlayRelease)
aab=android/app/build/outputs/bundle/playRelease/app-play-release.aab
sync "$aab"
# Signed with smaltino's key, as the site's APK is: Play would refuse another upload key.
signer=$("$JAVA_HOME/bin/keytool" -printcert -jarfile "$aab" | sed -n 's/^Owner: //p' | head -1)
[ "$signer" = "CN=smalt, O=Oele" ] || { echo "publish-play: signed by '$signer', not by smaltino's key" >&2; exit 1; }

# With the mapping file in it, by which Play Console reads the stack traces it shows (R8 made
# the build small and renamed things; the Android Gradle plugin puts the file in the bundle).
unzip -l "$aab" | grep -F BUNDLE-METADATA/com.android.tools.build.obfuscation/proguard.map > /dev/null \
    || { echo "publish-play: R8's mapping file is not in the bundle" >&2; exit 1; }

mkdir -p .lab/android
cp "$aab" ".lab/android/smaltino-$name-play.aab"
python3 scripts/play-upload.py ".lab/android/smaltino-$name-play.aab" --version-code "$code" \
    --track "$track" --status "$status" "${dry[@]}"
