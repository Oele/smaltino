#!/usr/bin/env bash
# The iOS app's screenshots for the App Store and the website, on the Mac's simulators (through
# scripts/ios.sh): an iPhone of 6.9 inches (iPhone 18 Pro Max, 1320 by 2868), one of 6.3
# (iPhone 18 Pro, 1206 by 2622) and an iPad of 13 (iPad Pro 13-inch, 2064 by 2752), each with
# the status bar Apple's pictures have (9:41, full battery and signal), light and dark, each in a
# new demo world on the lab asaroton. Into $OUT/appstore/iphone-6.9/, iphone-6.3/ and ipad-13/
# (lib.sh says where $OUT is), as PNG without alpha, as App Store Connect takes them.
#
#   scripts/store-shots/ios.sh [6.9|6.3|ipad]...     (all three without one named)
#
# One size after another, each as an iOS run that waits for its turn on the Mac
# (.lab/ioslock/tools/ios-slot.sh, where it is) inside the lab's users' lock. Afterwards
# `scripts/ios.sh forget` (with SMALTINO_IOS_DEVICE for the larger ones) takes this checkout's
# copy and simulators off the Mac again.
. "$(dirname "$0")/lib.sh"

model_of() {
    case "$1" in
        6.9) echo "iPhone 18 Pro Max" ;;
        6.3) echo "iPhone 18 Pro" ;;
        ipad) echo "iPad Pro 13-inch (M5)" ;;
        *) echo "no such size: $1 (6.9, 6.3 or ipad)" >&2; return 1 ;;
    esac
}
folder_of() {
    case "$1" in
        6.9) echo iphone-6.9 ;;
        6.3) echo iphone-6.3 ;;
        ipad) echo ipad-13 ;;
    esac
}

# One size, in its turn on the Mac (this script again): the world, the run, the pictures.
if [ "${1:-}" = --in-turn ]; then
    size=$2
    model=$(model_of "$size")
    seed "ios-$size" 1
    status=0
    SMALTINO_STORE_SHOTS="$(world username)|$(world password)|$(world recovery_key)|$(morning_zone)" \
        SMALTINO_IOS_STATUS_BAR=1 SMALTINO_IOS_A11Y=off SMALTINO_IOS_DEVICE="$model" \
        SMALTINO_IOS_TEST=StoreShotsTests/testStoreShots scripts/ios.sh test asaroton || status=1
    seed_done || status=1
    # Where scripts/ios.sh put the run's pictures: the folder of this checkout and model.
    tree=$(basename "$PWD" | sed 's/^agent-//' | tr -cd 'A-Za-z0-9' | cut -c1-8)
    kind=$(printf %s "$model" | tr -cd 'A-Za-z0-9' | tr 'A-Z' 'a-z' | cut -c1-16)
    taken=.lab/ios-$tree-$kind/shots-asaroton
    into=$OUT/appstore/$(folder_of "$size")
    rm -rf "$into"
    mkdir -p "$into"
    for shot in "$taken"/store-*.png; do
        [ -e "$shot" ] || continue
        name=$(basename "$shot" .png)
        magick "$shot" -background white -alpha remove -alpha off "$into/${name#store-}.png"
    done
    ls "$into" | grep -q . || { echo "no pictures from $taken" >&2; status=1; }
    exit "$status"
fi

sizes=("$@")
[ ${#sizes[@]} -gt 0 ] || sizes=(6.9 6.3 ipad)
for size in "${sizes[@]}"; do model_of "$size" > /dev/null; done
(cd web && pnpm install --frozen-lockfile > /dev/null)
make_assets
turn=()
[ ! -x "$LAB/ioslock/tools/ios-slot.sh" ] || turn=("$LAB/ioslock/tools/ios-slot.sh")
status=0
for size in "${sizes[@]}"; do
    flock -s -o "$LAB/lab-users.lock" "${turn[@]}" "$0" --in-turn "$size" || status=1
    [ "$status" -ne 0 ] || echo "pictures: $OUT/appstore/$(folder_of "$size")/"
done
exit "$status"
