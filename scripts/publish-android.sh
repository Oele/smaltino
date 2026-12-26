#!/usr/bin/env bash
# Builds the Android app for phones and puts it where installed copies look for a newer
# version (android/.../Updater.kt): on chat.cluephone.org, in a folder whose name is not
# written down anywhere public. The app there is offered to every phone that runs an older
# build made by this script.
#
#   scripts/publish-android.sh
#
# The build it makes looks at the releases on GitHub, which scripts/publish-android-github.py
# makes from what this leaves in .lab/android: so that script has to follow this one, for every
# version. The folder above is filled for builds from before that, which know nothing of GitHub;
# nothing in the APK names it, for anyone can read what an APK holds. A build that asks a folder
# as well, where GitHub has no answer, is made by naming it, best one that may be known:
#
#   SMALTINO_SITE_FALLBACK=ADDRESS scripts/publish-android.sh
#
# The first run creates .lab/android/updates-url. When moving the release checkout, copy
# that file privately before publishing so installed clients continue to receive updates.
# A device gets its first build by opening ADDRESS/smaltino.apk in its browser.
#
# Android accepts a newer version only if it is signed with the same key as the one that is
# installed. That key is ~/.config/smaltino/android-release.jks, with its password in the file
# beside it: without the two no phone can be updated, only set up anew. It is not in the
# repository and must be in the backups.
#
# What is published is made small by R8, which renames and moves code. With the mapping file of
# that very build a stack trace reads as it was written (docs/ANDROID-RELEASES.md, "Reading a
# stack trace"): it is kept beside the APK, .lab/android/smaltino-NAME-mapping.txt.gz, and goes
# nowhere else.
set -euo pipefail
cd "$(dirname "$0")/.."
# How long this run took goes into .lab/rounds.log.
. scripts/timing.sh
trap 'timing_note $?' EXIT
# Use a publishing key restricted to rsync within the destination web directory.
host=${SMALTINO_PUBLISH_HOST:?Set SMALTINO_PUBLISH_HOST to the SSH target for the web publication directory}
publish_key=${SMALTINO_PUBLISH_KEY:-$HOME/.ssh/smaltino-publish}
[ -s "$publish_key" ] || { echo "$(basename "$0"): no publishing key at $publish_key" >&2; exit 1; }
remote=(-e "ssh -i $publish_key -o IdentitiesOnly=yes -o BatchMode=yes")
site=https://chat.cluephone.org

git diff --quiet HEAD -- android crates docs/changes \
    || { echo "publish-android: android/, crates/ or docs/changes has uncommitted changes" >&2; exit 1; }
key=$HOME/.config/smaltino/android-release.jks
[ -s "$key" ] && [ -s "${key%.jks}.password" ] \
    || { echo "publish-android: the signing key or its password is not in ~/.config/smaltino" >&2; exit 1; }

mkdir -p .lab/android
if [ ! -s .lab/android/updates-url ]; then
    echo "$site/app-$(head -c 12 /dev/urandom | od -An -tx1 | tr -d ' \n')" > .lab/android/updates-url
fi
url=$(cat .lab/android/updates-url)
folder=${url#"$site"/}

export ANDROID_HOME="${ANDROID_HOME:-$HOME/android-sdk}"
if [ -z "${JAVA_HOME:-}" ] && [ -x "$ANDROID_HOME/jdk/bin/java" ]; then
    export JAVA_HOME="$ANDROID_HOME/jdk"
fi
# Where the build looks for newer versions, the first place first (build.gradle.kts).
# Not $url unless told: it is not to be known, and the same APK goes to GitHub.
places=("-Psmaltino.releases=https://github.com/Oele/smaltino/releases")
fallback=${SMALTINO_SITE_FALLBACK:-}
[ -z "$fallback" ] || places+=("-Psmaltino.updates=$fallback")
scripts/build-android.sh --only arm64-v8a
name=$(git rev-parse --short HEAD)
code=$(scripts/mobile-build-number.sh)
# What goes out is the release kind of build, signed with the key above: not one that can
# be taken apart with a debugger, and not signed with a key every developer has.
# Push, where there is both a Firebase project and a gateway for the homeserver to call
# (~/.config/smaltino/push-url holds the gateway's address for notifications, once it runs).
push=()
# Where the app is at home on the web (~/.config/smaltino/home-url), for signing in at a
# server's own page: the server shows it, and the address the browser comes back to is
# made from it.
[ ! -s ~/.config/smaltino/home-url ] || push+=("-Psmaltino.home=$(tr -d '[:space:]' < ~/.config/smaltino/home-url)")
if [ -s ~/.config/smaltino/google-services.json ] && [ -s ~/.config/smaltino/push-url ]; then
    push+=("-Psmaltino.firebase=$HOME/.config/smaltino/google-services.json" "-Psmaltino.push=$(tr -d '[:space:]' < ~/.config/smaltino/push-url)")
fi
(cd android && ./gradlew --console=plain -q -Psmaltino.abis=arm64-v8a "-Psmaltino.versionCode=$code" \
    "-Psmaltino.versionName=$name" "${places[@]}" "-Psmaltino.keystore=$key" \
    "-Psmaltino.giphy=$(tr -d '[:space:]' < ~/.config/smaltino/giphy.key 2>/dev/null || true)" "${push[@]}" assembleWebsiteRelease)
apk=android/app/build/outputs/apk/website/release/app-website-release.apk
sync "$apk"
signer=$(PATH="$HOME/android-sdk/jdk/bin:$PATH" "$(ls -d "$HOME"/android-sdk/build-tools/*/ | tail -1)apksigner" verify --print-certs "$apk" | sed -n 's/^Signer #1 certificate DN: //p')
[ "$signer" = "CN=smalt, O=Oele" ] || { echo "publish-android: signed by '$signer', not by smaltino's key" >&2; exit 1; }
# (Before anything goes out: it cannot be made again afterwards.)
mapping=android/app/build/outputs/mapping/websiteRelease/mapping.txt
[ -s "$mapping" ] || { echo "publish-android: R8 left no mapping file ($mapping)" >&2; exit 1; }
gzip -9 < "$mapping" > ".lab/android/smaltino-$name-mapping.txt.gz"

out=$(mktemp -d)
trap 'status=$?; rm -rf "$out"; timing_note "$status"' EXIT
cp "$apk" "$out/smaltino-$name.apk"
sync "$out/smaltino-$name.apk"
cmp "$apk" "$out/smaltino-$name.apk"
sum=$(sha256sum "$out/smaltino-$name.apk" | cut -d' ' -f1)
# The newest version's number, its file and the file's sum; and what changed for Android in
# the versions before it (docs/changes), for the app's "What's new": each entry under the
# first version published here that held it, as the APKs kept below say (scripts/changes.py).
published=()
for kept in .lab/android/smaltino-*-arm64.apk; do
    [ ! -e "$kept" ] || { kept=${kept##*/smaltino-}; published+=("${kept%-arm64.apk}"); }
done
scripts/changes.py version-json --code "$code" --name "$name" --file "smaltino-$name.apk" --sha256 "$sum" \
    --published "${published[@]}" > "$out/version.json"

ln "$out/smaltino-$name.apk" "$out/smaltino.apk"
# Where the app's maps take their tiles from, the web's own file: older builds read it here,
# newer ones ask links.smaltino.org (Map.kt).
cp web/public/map.json "$out/map.json"
copy=(rsync -rlt --chmod=D755,F644 "${remote[@]}")
# The file first (rsync makes the folder the first time), then what points at it; then the
# name a browser is given for a first install, and last the older builds go. rsync writes
# each file beside its place and then renames it, so no one gets half a file.
"${copy[@]}" "$out/smaltino-$name.apk" "$host:$folder/"
"${copy[@]}" "$out/version.json" "$host:$folder/"
"${copy[@]}" "$out/smaltino.apk" "$host:$folder/"
"${copy[@]}" "$out/map.json" "$host:$folder/"
"${copy[@]}" --delete "$out/" "$host:$folder/"

# What a phone would get, asked for the way a phone asks.
served=$(curl -fsS "$url/version.json")
[ "$served" = "$(cat "$out/version.json")" ] || { echo "publish-android: the site serves another version.json" >&2; exit 1; }
[ "$(curl -fsS "$url/smaltino-$name.apk" | sha256sum | cut -d' ' -f1)" = "$sum" ] \
    || { echo "publish-android: the site serves another file" >&2; exit 1; }
cp "$apk" ".lab/android/smaltino-$name-arm64.apk"
# (For scripts/publish-android-github.py, beside the APK it is about.)
cp "$out/version.json" ".lab/android/smaltino-$name-version.json"
echo "published $code ($name) for Android"
