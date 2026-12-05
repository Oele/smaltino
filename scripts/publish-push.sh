#!/usr/bin/env bash
# Publishes the push gateway (crates/smaltino-push) to its server: builds what is committed,
# tests it, and hands the build to the server's deploy tool, which puts it in place, checks that
# it works and goes back to the previous build if it does not (deploy/push/smaltino-push-deploy.sh).
#
#   scripts/publish-push.sh             build, test, deploy
#   scripts/publish-push.sh status      what runs there
#   scripts/publish-push.sh rollback    the previous build back
#
# The key (~/.config/smaltino-push-deploy/id_ed25519) can do nothing on the server but run that
# tool: a person put it there with deploy/push/allow-deploys.sh. The first install, and every
# change to the service file, the keys or nginx's site, stay deploy/push/install.sh's, run by
# that person.
set -euo pipefail
cd "$(dirname "$0")/.."
. scripts/timing.sh
trap 'timing_note $?' EXIT
host=${SMALTINO_PUSH_HOST:?Set SMALTINO_PUSH_HOST to the gateway SSH target}
key=${SMALTINO_PUSH_DEPLOY_KEY:-$HOME/.config/smaltino-push-deploy/id_ed25519}
[ -s "$key" ] || { echo "publish-push: no deploy key at $key" >&2; exit 1; }
server() { ssh -i "$key" -o IdentitiesOnly=yes -o IdentityAgent=none -o BatchMode=yes "$host" "$@"; }

case "${1:-deploy}" in
    status) server status; exit ;;
    rollback) server rollback; exit ;;
    deploy) ;;
    *) echo "usage: scripts/publish-push.sh [status|rollback]" >&2; exit 64 ;;
esac

# Other work happens in this checkout: only what has been committed, and pushed, goes out.
git diff --quiet HEAD -- crates/smaltino-push Cargo.toml Cargo.lock \
    || { echo "publish-push: the gateway has uncommitted changes" >&2; exit 1; }
git merge-base --is-ancestor HEAD origin/main \
    || { echo "publish-push: $(git rev-parse --short HEAD) is not on origin/main yet" >&2; exit 1; }

cargo test -p smaltino-push
cargo build --release -p smaltino-push
binary=target/release/smaltino-push
# A program copied or read right after linking can come out as zeroes on this machine: on disk
# first.
sync "$binary"
"$binary" --version | grep -q '^smaltino-push ' || { echo "publish-push: the build does not say what it is" >&2; exit 1; }
sum=$(sha256sum < "$binary" | cut -d' ' -f1)
echo "publish-push: $(git rev-parse --short HEAD), ${sum:0:12}, to $host"
server deploy "$sum" < "$binary"
