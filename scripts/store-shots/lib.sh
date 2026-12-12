# What the store-shot scripts share (sourced, not run). See README.md beside it.
#
# Sets ROOT (the checkout), LAB (its lab folder, resolved), OUT (where this run's pictures go:
# .lab/storeshots/DATE/, or STORE_SHOTS_OUT), ASSETS (the demo world's pictures) and LAB_URL
# (the lab asaroton: the world is never made anywhere else).

set -euo pipefail
ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
cd "$ROOT"
LAB=$(cd .lab && pwd -P)
OUT=${STORE_SHOTS_OUT:-$LAB/storeshots/$(date +%F)}
ASSETS=$LAB/storeshots/assets
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
# The lab asaroton, as the tests have it.
export LAB_ASAROTON_DIR=${LAB_ASAROTON_DIR:-$LAB/publication/public-main/.lab}
[ -d "$LAB_ASAROTON_DIR" ] || LAB_ASAROTON_DIR=$LAB
LAB_URL=$(LAB_SERVER=asaroton scripts/lab.sh url)
case "$LAB_URL" in
    http://localhost:* | http://127.0.0.1:*) ;;
    *) echo "not a lab server: $LAB_URL" >&2; exit 1 ;;
esac
mkdir -p "$OUT" "$ASSETS"

# The demo world's pictures, drawn anew (scripts/store-shots/assets/*.svg), and a voice message
# of fourteen seconds: a soft hum, as nobody listens to it in a picture.
make_assets() {
    (cd web && node ../scripts/store-shots/render.mjs assets "$ASSETS")
    ffmpeg -loglevel error -y -f lavfi -i "sine=frequency=196:duration=14" \
        -af "volume=0.15,tremolo=f=3:d=0.6" -c:a libopus -b:a 24k "$ASSETS/voice.ogg"
}

# The time zone in which it is about twenty to ten in the morning now (Etc/GMT-N is N hours
# east of UTC): the world is said in a few minutes, and its times then read as a morning's,
# as the status bars' 9:41 does.
morning_zone() {
    local hour minute east
    hour=$(date -u +%-H)
    minute=$(date -u +%-M)
    east=$(( 9 - hour ))
    # (Past the forty-first minute, an hour earlier: the messages are not to be newer than the clock.)
    [ "$minute" -lt 41 ] || east=$(( east - 1 ))
    [ "$east" -ge -12 ] || east=$(( east + 24 ))
    [ "$east" -le 14 ] || east=$(( east - 24 ))
    if [ "$east" -ge 0 ]; then echo "Etc/GMT-$east"; else echo "Etc/GMT+$(( -east ))"; fi
}

# seed NAME DEVICES: makes a new demo world on the lab asaroton, in the background; returns once
# step 1 is done and $WORLD (its JSON) is there. Step 2 waits for DEVICES verified devices of
# Maya's. $SEED is the process, $SEED_LOG what it says.
seed() {
    local name=$1 devices=$2
    cargo build -q -p smaltino-core --example store_shots
    WORLD=$OUT/world-$name.json
    SEED_LOG=$OUT/world-$name.log
    rm -f "$WORLD"
    target/debug/examples/store_shots "$LAB_URL" "$ASSETS" "$WORLD" "$devices" > "$SEED_LOG" 2>&1 &
    SEED=$!
    until [ -s "$WORLD" ]; do
        kill -0 "$SEED" 2> /dev/null || { echo "the world's maker stopped: $SEED_LOG" >&2; tail -n 20 "$SEED_LOG" >&2; exit 1; }
        sleep 2
    done
    echo "world: $WORLD (as $(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["user_id"])' "$WORLD"))"
}

# Waits for the world's maker, which is done once everything is said; stops it where the run
# under the camera ended without its devices ever coming.
seed_done() {
    if python3 -c 'import json,sys; sys.exit(0 if json.load(open(sys.argv[1]))["said"] else 1)' "$WORLD"; then
        wait "$SEED" || true
    else
        kill "$SEED" 2> /dev/null || true
        wait "$SEED" 2> /dev/null || true
        echo "the world was never said: see $SEED_LOG" >&2
        return 1
    fi
}

# world FIELD: a field of the world's JSON.
world() {
    python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))[sys.argv[2]])' "$WORLD" "$1"
}

# The locks every heavy run on this desktop takes (.lab/helper-rules.md): the heavy-test lock,
# and the lab's users' lock shared.
locked() {
    flock -o "$LAB/heavy-test.lock" flock -s -o "$LAB/lab-users.lock" "$@"
}
