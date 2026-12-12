#!/usr/bin/env bash
# Google Play's feature graphic (1024 by 500, PNG without alpha) and its icon (512 by 512), drawn
# with HTML in a headless browser from the app's own icon (web/public/favicon.svg), in its gold:
# into $OUT/play/feature-graphic.png and $OUT/play/icon-512.png (lib.sh says where $OUT is).
#
#   scripts/store-shots/play.sh
. "$(dirname "$0")/lib.sh"
(cd web && pnpm install --frozen-lockfile > /dev/null)
(cd web && node ../scripts/store-shots/render.mjs play "$OUT/play")
identify -format '%f: %wx%h %[channels]\n' "$OUT/play/feature-graphic.png" "$OUT/play/icon-512.png"
