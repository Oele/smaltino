#!/usr/bin/env bash
# Builds the Android app with the core inside it, from nothing:
#   android/app/generated/jniLibs/  smaltino-ffi compiled for each Android target
#   android/app/generated/kotlin/   its Kotlin bindings
#   android/app/generated/assets/   licences.json: what the app holds that others made, with
#                                   their licences (scripts/licences.py), for "Open-source licences"
#   android/app/build/outputs/apk/website/debug/app-website-debug.apk
#
#   scripts/build-android.sh [--dev] [--only ABI] [--flavor website|play] [--minified]
#
# --dev gives a faster, larger, unoptimised build of the core. --only builds it for one
# processor instead of all that android/gradle.properties names: x86_64 is all an emulator
# on this machine needs, arm64-v8a all a phone needs.
#
# --flavor says which of the app's two builds (android/app/build.gradle.kts): `website`, the
# APK on the project's own site, which updates itself (the default), or `play`, Google
# Play's (outputs/apk/play/debug/app-play-debug.apk). SMALTINO_ANDROID_FLAVOR says the same.
#
# --minified builds the app as a published one is, made small by R8 and not to be debugged, but
# signed with the debug key and for the tests (the build type `minified`):
# outputs/apk/website/minified/app-website-minified.apk, for scripts/test-android.sh
# --minified. It takes some minutes and more memory; with --dev the core inside is the quick
# one, which is all the same to R8. SMALTINO_ANDROID_MINIFIED=1 says the same.
#
# Needed:
#   - the Rust targets aarch64-linux-android and x86_64-linux-android (rustup target add)
#   - cargo-ndk (cargo install cargo-ndk)
#   - an Android SDK in $ANDROID_HOME (default ~/android-sdk) with these sdkmanager packages:
#     "platforms;android-37.0", "build-tools;36.0.0" and the "ndk;..." that
#     android/gradle.properties names
#   - a JDK, 17 or newer, in $JAVA_HOME (default: the jdk/ inside the SDK, if there is one)
# Gradle comes through the wrapper in android/, and the libraries through Gradle.
set -euo pipefail
cd "$(dirname "$0")/.."
# How long this run took goes into .lab/rounds.log.
. scripts/timing.sh
trap 'timing_note $?' EXIT
profile=release
only=
flavor=${SMALTINO_ANDROID_FLAVOR:-website}
minified=${SMALTINO_ANDROID_MINIFIED:-}
while [ $# -gt 0 ]; do
    case "$1" in
        --dev) profile=dev ;;
        --only) only=${2:?--only needs a processor, such as x86_64}; shift ;;
        --flavor) flavor=${2:?--flavor needs website or play}; shift ;;
        --minified) minified=1 ;;
        *) echo "usage: $0 [--dev] [--only ABI] [--flavor website|play] [--minified]" >&2; exit 2 ;;
    esac
    shift
done
case "$flavor" in
    website | play) ;;
    *) echo "--flavor: website or play, not $flavor" >&2; exit 2 ;;
esac
kind=debug
tested=()
if [ -n "$minified" ]; then
    # (The tests' build is this one then: what they use of the app is kept in it.)
    kind=minified
    tested=(-Psmaltino.tested=minified)
fi
task=assemble${flavor^}${kind^}

# android/gradle.properties says what the core is built for, and Gradle reads it too.
property() { sed -n "s/^$1=//p" android/gradle.properties; }
min_sdk=$(property smaltino.minSdk)
ndk=$(property smaltino.ndkVersion)
IFS=, read -ra abis <<< "${only:-$(property smaltino.abis)}"

export ANDROID_HOME="${ANDROID_HOME:-$HOME/android-sdk}"
if [ -z "${JAVA_HOME:-}" ] && [ -x "$ANDROID_HOME/jdk/bin/java" ]; then
    export JAVA_HOME="$ANDROID_HOME/jdk"
fi
# Named, because cargo-ndk otherwise takes the newest NDK that happens to be installed.
export ANDROID_NDK_HOME="$ANDROID_HOME/ndk/$ndk"
[ -d "$ANDROID_NDK_HOME" ] \
    || { echo "NDK $ndk is not in $ANDROID_HOME: sdkmanager --install 'ndk;$ndk'" >&2; exit 1; }

# An unoptimised core with all that a debugger wants to know is close to a gigabyte for
# each processor. Without that it is a seventh, and a panic still says where it happened.
[ "$profile" != dev ] || export CARGO_PROFILE_DEV_DEBUG=0

generated=android/app/generated
rm -rf "$generated"

# The core, once for each processor. cargo-ndk points cargo and the C code among the
# dependencies (SQLite, aws-lc) at the NDK's compiler, and copies each library to where an
# Android project looks for it.
targets=()
for abi in "${abis[@]}"; do targets+=(--target "$abi"); done
cargo ndk "${targets[@]}" --platform "$min_sdk" --output-dir "$generated/jniLibs" \
    build -p smaltino-ffi --profile "$profile"

# The bindings, read out of one of the libraries just built: what they describe is the same
# for every processor, and this way the Kotlin side cannot be of another version than the
# library it calls. The generator itself runs on this machine.
cargo run -q -p smaltino-bindgen -- \
    generate --library "$generated/jniLibs/${abis[0]}/libsmaltino_ffi.so" \
    --language kotlin --no-format --out-dir "$generated/kotlin"
[ -s "$generated/kotlin/net/oele/smaltino/smaltino_ffi.kt" ] \
    && [ -s "$generated/kotlin/net/oele/smaltino/core/smaltino_core.kt" ]

# What the app holds that others made, from the lists the build itself goes by: the core's
# crates for Android, and the release build's libraries as Gradle resolves them for this flavor.
python3 scripts/licences.py android "$generated/assets/licences.json" --flavor "$flavor"

# Gradle packs the processors it is told of, and checks that the core is there for each.
# A build for a phone knows which version it is and where newer ones are published
# (scripts/publish-android.sh). The update URL is kept in local release configuration.
version=()
if [ "$profile" = release ]; then
    code=$(scripts/mobile-build-number.sh)
    version=("-Psmaltino.versionCode=$code" "-Psmaltino.versionName=$(git rev-parse --short HEAD)")
    [ ! -s .lab/android/updates-url ] || version+=("-Psmaltino.updates=$(cat .lab/android/updates-url)")
    # A key for Giphy, where there is one: the app then offers a search for GIFs.
    [ ! -s ~/.config/smaltino/giphy.key ] || version+=("-Psmaltino.giphy=$(tr -d '[:space:]' < ~/.config/smaltino/giphy.key)")
    [ ! -s ~/.config/smaltino/home-url ] || version+=("-Psmaltino.home=$(tr -d '[:space:]' < ~/.config/smaltino/home-url)")
    # Push: the Firebase project the app belongs to and the gateway the homeserver is to
    # call, where there are both. Without them the app is not woken (Push.kt).
    if [ -s ~/.config/smaltino/google-services.json ] && [ -s ~/.config/smaltino/push-url ]; then
        version+=("-Psmaltino.firebase=$HOME/.config/smaltino/google-services.json" "-Psmaltino.push=$(tr -d '[:space:]' < ~/.config/smaltino/push-url)")
    fi
fi
(cd android && ./gradlew --console=plain -q "-Psmaltino.abis=$(IFS=,; echo "${abis[*]}")" "${version[@]}" "${tested[@]}" "$task")

for abi in "${abis[@]}"; do
    ls -l "$generated/jniLibs/$abi/libsmaltino_ffi.so" | awk -v abi="$abi" '{printf "%s: %.1f MB\n", abi, $5/1048576}'
done
apk=android/app/build/outputs/apk/$flavor/$kind/app-$flavor-$kind.apk
# Hardware that a permission says the app cannot do without (AndroidManifest.xml): Google Play
# would not offer the app to a device without it. (A touch screen is what every app needs.)
requires=$("$(ls -d "$ANDROID_HOME"/build-tools/*/ | tail -1)aapt2" dump badging "$apk" \
    | sed -n "s/^ *uses-implied-feature: name='\([^']*\)'.*/\1/p" | grep -vx android.hardware.faketouch || true)
[ -z "$requires" ] || { echo "build-android: the app would require $(echo $requires): say in AndroidManifest.xml that a device may lack it" >&2; exit 1; }
ls -l "$apk" | awk '{printf "apk: %.1f MB\n", $5/1048576}'
