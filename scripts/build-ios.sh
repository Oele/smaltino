#!/usr/bin/env bash
# Builds the iOS app with the core inside it, on a Mac (from this desktop: scripts/ios.sh,
# which copies the tree there first and runs this):
#   ios/generated/lib/PLATFORM/libsmaltino_ffi.a  smaltino-ffi for the simulator (and phones)
#   ios/generated/lib/PLATFORM/libsmaltino_notify.a  smaltino-notify: the core's one call
#                                              for the extension for notifications
#   ios/generated/include/                     the C side of their bindings, one module map
#   ios/generated/swift/                       the app's Swift side of them, Build.swift, the
#                                              words iOS itself says for the app
#                                              (LANGUAGE.lproj), and licences.json (the
#                                              open-source licences, scripts/licences.py)
#   ios/generated/notify/                      the extension's Swift side of them
#   ios/build/                                 Xcode's: the app, for the simulator
#   ~/src/smaltino.packages-HASH/              the Swift packages the app is built with (per Package.resolved)
#                                              (LiveKit's SDK for calls, and WebRTC with
#                                              it), one folder for every copy of the tree
#                                              on the Mac: see `packages` below
#
#   scripts/build-ios.sh [--release] [--device | --device-only] [--core-only]
#
# --release builds an optimised core (slow; the app is then built in Release as well).
# SMALTINO_IOS_NSE_FILTERING=0 builds the extension for notifications without Apple's leave to
# show nothing for a push the app would say nothing of (scripts/ios-nse-entitlements.py): for
# signing that does not have it. By default a build claims it.
# --device also builds the core for phones (aarch64-apple-ios); --device-only builds it for
# phones alone, and stops after the bindings (scripts/publish-ios.sh archives the app).
# The app itself is built here for the simulator. --core-only stops after the bindings.
#
# Needed on the Mac: Xcode, and Rust through rustup with the targets aarch64-apple-ios-sim
# and aarch64-apple-ios. If present, the build uses a vermiculatum mirror at
# ~/src/mirrors/vermiculatum.git (scripts/ios.sh can populate it).
set -euo pipefail
cd "$(dirname "$0")/.."
[ "$(uname)" = Darwin ] || { echo "build-ios.sh runs on a Mac; scripts/ios.sh runs it there" >&2; exit 1; }
# A shell that ssh starts reads no profile.
[ ! -f "$HOME/.cargo/env" ] || . "$HOME/.cargo/env"

profile=dev
configuration=Debug
device=
simulator=1
core_only=
while [ $# -gt 0 ]; do
    case "$1" in
        --release) profile=release; configuration=Release ;;
        --device) device=1 ;;
        --device-only) device=1; simulator=; core_only=1 ;;
        --core-only) core_only=1 ;;
        *) echo "usage: $0 [--release] [--device | --device-only] [--core-only]" >&2; exit 2 ;;
    esac
    shift
done
[ "$profile" = release ] && dir=release || dir=debug

# What the project says (IPHONEOS_DEPLOYMENT_TARGET), so that the core and the app agree.
export IPHONEOS_DEPLOYMENT_TARGET=17.0
# Without what a debugger wants the unoptimised core is a fraction of the size, and a
# panic still says where it happened.
[ "$profile" != dev ] || export CARGO_PROFILE_DEV_DEBUG=0

mirror=$HOME/src/mirrors/vermiculatum.git
if [ -d "$mirror" ]; then
    export GIT_CONFIG_COUNT=1
    export GIT_CONFIG_KEY_0="url.$mirror.insteadOf"
    export GIT_CONFIG_VALUE_0=https://github.com/Oele/vermiculatum.git
fi

generated=ios/generated
mkdir -p "$generated"
verified_sign_in=$(python3 scripts/ios-sign-in-entitlements.py "$configuration" "$generated/Smaltino.entitlements")
nse_filtering=$(python3 scripts/ios-nse-entitlements.py "$generated/SmaltinoNotifications.entitlements")
rm -rf "$generated/include" "$generated/swift" "$generated/notify"

targets=()
platforms=()
if [ -n "$simulator" ]; then
    targets+=(aarch64-apple-ios-sim)
    platforms+=(iphonesimulator)
fi
if [ -n "$device" ]; then
    targets+=(aarch64-apple-ios)
    platforms+=(iphoneos)
fi
for i in "${!targets[@]}"; do
    # Both in one go: the core is then built once, the same for the two.
    cargo build -p smaltino-ffi -p smaltino-notify --target "${targets[$i]}" --profile "$profile"
    mkdir -p "$generated/lib/${platforms[$i]}"
    # Only the static libraries: beside a .dylib of the same name the linker would take that
    # one. cp -c clones on APFS, which costs nothing however large a library is.
    for library in libsmaltino_ffi.a libsmaltino_notify.a; do
        rm -f "$generated/lib/${platforms[$i]}/$library"
        cp -c "target/${targets[$i]}/$dir/$library" "$generated/lib/${platforms[$i]}/"
    done
done

# The bindings, read out of the library just built, so that the Swift side cannot be of
# another version than the library it calls. The generator itself runs on the Mac.
bindings=$(mktemp -d)
trap 'rm -rf "$bindings"' EXIT
cargo run -q -p smaltino-bindgen -- generate \
    --library "target/${targets[0]}/$dir/libsmaltino_ffi.dylib" \
    --language swift --no-format --out-dir "$bindings"
mkdir -p "$generated/include" "$generated/swift" "$generated/notify"
mv "$bindings"/*.swift "$generated/swift/"
mv "$bindings"/*.h "$generated/include/"
# The extension's, out of its own library, into a folder of their own: what is in
# generated/swift the app and the UI tests compile, all of it. The core's records are in
# both sets (smaltino_core.swift), and their C side is the one file in generated/include
# for both: so the two must say the same of it.
mkdir "$bindings/notify"
cargo run -q -p smaltino-bindgen -- generate \
    --library "target/${targets[0]}/$dir/libsmaltino_notify.dylib" \
    --language swift --no-format --out-dir "$bindings/notify"
cmp "$generated/include/smaltino_coreFFI.h" "$bindings/notify/smaltino_coreFFI.h" \
    || { echo "build-ios: the two libraries were built from two different cores" >&2; exit 1; }
mv "$bindings/notify"/*.swift "$generated/notify/"
mv "$bindings/notify/smaltino_notifyFFI.h" "$generated/include/"
# One module map for all the crates' C sides: Swift finds it on SWIFT_INCLUDE_PATHS.
cat "$bindings"/*.modulemap "$bindings/notify/smaltino_notifyFFI.modulemap" > "$generated/include/module.modulemap"
[ -s "$generated/swift/smaltino_ffi.swift" ] && [ -s "$generated/swift/smaltino_core.swift" ]
[ -s "$generated/notify/smaltino_notify.swift" ] && [ -s "$generated/notify/smaltino_core.swift" ]

# What the build knows of itself: the app's address on the web (for a sign-in at the
# server's own page), its version, the push gateway's address for notifications (none:
# the app is not woken, and does not offer it), and a key for Giphy (none: the app offers
# no search for GIFs).
swift_string() { printf '"%s"' "$(printf '%s' "$1" | sed 's/\\/\\\\/g; s/"/\\"/g')"; }
cat > "$generated/swift/Build.swift" <<EOF
// Written by scripts/build-ios.sh.
enum Build {
    static let verifiedSignIn = $verified_sign_in
    static let notificationFiltering = $nse_filtering
    static let home = $(swift_string "${SMALTINO_HOME:-https://smaltino.invalid/}")
    static let version = $(swift_string "${SMALTINO_VERSION:-dev}")
    static let push = $(swift_string "${SMALTINO_PUSH:-}")
    static let giphy = $(swift_string "${SMALTINO_GIPHY:-}")
}
EOF
# And to the extension for notifications: whether it claims Apple's leave to show nothing
# for a push (ios/Shared/NotificationFilter.swift), as its entitlements, written above, say.
cat > "$generated/notify/Filtering.swift" <<EOF
// Written by scripts/build-ios.sh.
enum Filtering {
    static let claimed = $nse_filtering
}
EOF

# What iOS says for the app while the app is not running: a notification's words, which
# the push gateway names by their English (`loc-key`) and iOS looks up in the bundle, in
# the device's language. Made from the same tables the app's own words come from.
python3 scripts/ios-strings.py "$generated/swift"

# What the app holds that others made, with their licences, for its "Open-source licences"
# page (Licences.swift): from the crates the core is built from and Package.resolved, made
# anew with every build. In generated/swift, which the app takes whole: so it is in the bundle.
python3 scripts/licences.py ios "$generated/swift/licences.json"

# The Swift packages, at the versions ios/Smaltino.xcodeproj/project.xcworkspace/
# xcshareddata/swiftpm/Package.resolved names (it is in git: scripts/ios.sh would delete it
# on the Mac otherwise). WebRTC alone is some 700 MB to fetch, and Xcode fetches it anew for
# every folder of derived data: so there is one folder of packages for all of them, outside
# every copy of the tree, which each `xcodebuild` is pointed at
# (-clonedSourcePackagesDirPath, scripts/ios.sh and scripts/publish-ios.sh too). It is
# fetched into here, one copy at a time (several build at once), and the builds only read
# it (-disableAutomaticPackageResolution). One folder per Package.resolved (its hash in the name):
# copies of the tree at different package versions (a helper's bump beside the others) would
# otherwise fetch the folder back and forth under each other's builds.
packages=$HOME/src/smaltino.packages-$(shasum -a 256 ios/Smaltino.xcodeproj/project.xcworkspace/xcshareddata/swiftpm/Package.resolved | cut -c1-12)
if [ -z "$core_only" ] || [ -n "$device" ]; then
    mkdir -p "$packages"
    lockf "$packages.lock" xcodebuild -resolvePackageDependencies -project ios/Smaltino.xcodeproj \
        -clonedSourcePackagesDirPath "$packages" -onlyUsePackageVersionsFromResolvedFile -quiet
fi

[ -z "$core_only" ] || exit 0

# The developer team, where it is known: a build for the simulator is signed by no one, and
# says whose it is all the same (see scripts/ios.sh, `team`).
team=()
[ -z "${SMALTINO_TEAM:-}" ] || team=("DEVELOPMENT_TEAM=$SMALTINO_TEAM")
xcodebuild -project ios/Smaltino.xcodeproj -scheme Smaltino -configuration "$configuration" \
    -destination "generic/platform=iOS Simulator" -derivedDataPath ios/build \
    -clonedSourcePackagesDirPath "$packages" -disableAutomaticPackageResolution \
    -quiet build "CURRENT_PROJECT_VERSION=${SMALTINO_BUILD_NUMBER:-1}" "${team[@]}"
app="ios/build/Build/Products/$configuration-iphonesimulator/Smaltino.app"
# The phrases of the app's App Shortcuts (ios/Smaltino/Shortcuts.swift), by which Siri opens
# the app, in each language: Xcode makes them into LANGUAGE.lproj/nlu.appintents, English's
# from the code and the others' from AppShortcuts.strings (scripts/ios-strings.py, above).
# Where one is missing, Siri in that language does not know them.
for language in en $(ls web/src/i18n | sed -n 's/\.json$//p'); do
    [ -s "$app/$language.lproj/nlu.appintents/nlu.lzfse" ] \
        || { echo "build-ios: the App Shortcuts' phrases are not in the app in $language ($language.lproj/nlu.appintents)" >&2; exit 1; }
done
ls -d "$app"
