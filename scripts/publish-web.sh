#!/usr/bin/env bash
# Publishes the web client to https://chat.cluephone.org: builds what is committed and copies
# it to the server. The site's nginx configuration is deploy/chat.cluephone.org.conf.
# https://app.smaltino.org serves the same files (deploy/app.smaltino.org.conf).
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

# Other work happens in this checkout: only what has been committed goes out.
git diff --quiet HEAD -- web crates \
    || { echo "publish-web: web/ or crates/ has uncommitted changes" >&2; exit 1; }

revision=$(git rev-parse --short HEAD)
build=$(scripts/mobile-build-number.sh)
scripts/build-web.sh
# The page is told which version it is: it compares that with version.txt (web/src/update.ts).
# With a key for Giphy at hand (~/.config/smaltino/giphy.key, not in git), it offers a search
# for GIFs; without one it does not. With the push gateway's address (~/.config/smaltino/push-url,
# as for the Android app), a browser is woken with no tab open (Web Push); without, not.
(cd web \
    && VITE_SMALTINO_VERSION="$revision" VITE_SMALTINO_BUILD="$build" \
        VITE_GIPHY_KEY=$(cat ~/.config/smaltino/giphy.key 2>/dev/null || true) \
        VITE_SMALTINO_PUSH=$(tr -d '[:space:]' < ~/.config/smaltino/push-url 2>/dev/null || true) pnpm build)
# Existing pages compare the revision alone when checking for updates.
[ "$(git rev-parse --short HEAD)" = "$revision" ] || { echo "publish-web: HEAD changed during build" >&2; exit 1; }
printf '%s\n' "$revision" > web/dist/version.txt
# What this site says to the app, such as the server its sign-in form suggests (config.json,
# README "Hosting the web app"), where this host has one: not in git, kept with this
# checkout's lab folder (or SMALTINO_WEB_CONFIG). Without it the site has none, and the
# sign-in form starts empty.
config=${SMALTINO_WEB_CONFIG:-.lab/web/config.json}
if [ -e "$config" ]; then
    python3 -c 'import json, sys; json.load(open(sys.argv[1]))' "$config" \
        || { echo "publish-web: $config is not JSON" >&2; exit 1; }
    cp "$config" web/dist/config.json
fi

# A copy made right after a file is written can come out as zeroes on this machine.
sync web/dist/assets/* web/dist/core/* web/dist/sw.js
[ ! -e web/dist/config.json ] || sync web/dist/config.json

# The new files first and the page that names them last, so no one gets a page whose files
# are missing; what the old page named goes after that.
# The Android app's builds live in a folder of their own beside the page, put there by
# scripts/publish-android.sh: not this script's to remove or to compare.
copy=(rsync -rlt --chmod=D755,F644 "${remote[@]}" --exclude '/app-*/')
"${copy[@]}" --exclude index.html web/dist/ "$host:./"
"${copy[@]}" web/dist/index.html "$host:./"
"${copy[@]}" --delete web/dist/ "$host:./"

# Every file compared by its contents, the server's against this build's: a difference would
# be one line here.
differ=$("${copy[@]}" --delete --checksum --dry-run --itemize-changes web/dist/ "$host:./")
[ -z "$differ" ] || { echo "publish-web: the server's files differ from this build:" >&2; echo "$differ" >&2; exit 1; }
echo "published $build ($revision) to https://chat.cluephone.org"
