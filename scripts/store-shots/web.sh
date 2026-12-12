#!/usr/bin/env bash
# The web app's screenshots for the website: a desktop's window (1440 by 900, at twice the
# pixels) and a device's (390 by 844, at three times), light and dark, in a new demo world on
# the lab asaroton. Into $OUT/web/desktop/ and $OUT/web/mobile/ (lib.sh says where
# $OUT is). Builds what it needs first (scripts/build-web.sh --dev, unless STORE_SHOTS_NO_BUILD=1).
#
#   scripts/store-shots/web.sh
. "$(dirname "$0")/lib.sh"
port=${STORE_SHOTS_WEB_PORT:-5381}

# With the locks held (this script again): the world, and the pictures of it.
if [ "${1:-}" = --locked ]; then
    seed web 2
    status=0
    (cd web && env STORE_SHOTS="$WORLD" STORE_SHOTS_OUT="$OUT" STORE_SHOTS_TZ="$(morning_zone)" \
        SMALTINO_WEB_URL="http://localhost:$port" SMALTINO_LAB_URL="$LAB_URL" \
        pnpm exec playwright test e2e/storeshots.spec.ts --workers 1 --reporter list) || status=1
    seed_done || status=1
    exit "$status"
fi

if [ -n "${STORE_SHOTS_NO_BUILD:-}" ]; then
    (cd web && pnpm install --frozen-lockfile > /dev/null)
else
    scripts/build-web.sh --dev
fi
make_assets

# The app, served from this checkout on a port of its own (another checkout's on the usual one
# would be pictured otherwise).
(cd web && exec pnpm exec vite --port "$port" --strictPort > "$OUT/vite.log" 2>&1) &
vite=$!
trap 'kill $vite 2> /dev/null || true' EXIT
until curl -fs "http://localhost:$port/" > /dev/null; do
    kill -0 "$vite" 2> /dev/null || { echo "vite did not start: $OUT/vite.log" >&2; exit 1; }
    sleep 1
done
status=0
locked "$0" --locked || status=1
[ "$status" -eq 0 ] && echo "pictures: $OUT/web/desktop/ $OUT/web/mobile/"
exit "$status"
