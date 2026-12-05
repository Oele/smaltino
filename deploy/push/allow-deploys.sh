#!/usr/bin/env bash
# Once, by a person whose ssh reaches the gateway's server as root: lets the user that builds
# smaltino on this machine put new builds of the push gateway in place there, and nothing more.
#
#   deploy/push/allow-deploys.sh          puts the tool and the key in place (again: harmless)
#   deploy/push/allow-deploys.sh remove   takes the key away again (the tool may stay)
#
# On the server: deploy/push/smaltino-push-deploy.sh as /usr/local/sbin/smaltino-push-deploy,
# and in root's authorized_keys the builder's public key, bound to that tool alone (`restrict`:
# no shell, no forwarding, no terminal). The tool replaces only the gateway's program, and puts
# the previous one back if the new one does not work; see its own first lines.
#
# SMALTINO_PUSH_HOST selects the gateway SSH target; SMALTINO_PUSH_DEPLOY_KEY the public key
# ($HOME/.config/smaltino-push-deploy/id_ed25519.pub).
set -euo pipefail
cd "$(dirname "$0")/../.."

HOST="${SMALTINO_PUSH_HOST:?Set SMALTINO_PUSH_HOST to the gateway SSH target}"
PUB="${SMALTINO_PUSH_DEPLOY_KEY:-$HOME/.config/smaltino-push-deploy/id_ed25519.pub}"
TOOL=/usr/local/sbin/smaltino-push-deploy

key=$(cat "$PUB")
case "$key" in
    "ssh-ed25519 "*" smaltino-push-deploy") ;;
    *) echo "$PUB is not the key this is for" >&2; exit 1 ;;
esac
# The key's own part, which is what marks its line in authorized_keys.
blob=$(cut -d' ' -f2 <<<"$key")

ssh "$HOST" true || { echo "ssh $HOST does not work from this shell" >&2; exit 1; }

if [ "${1:-}" = remove ]; then
    ssh "$HOST" "f=~/.ssh/authorized_keys; grep -vF '$blob' \"\$f\" > \"\$f.new\" || true; chmod 600 \"\$f.new\"; mv \"\$f.new\" \"\$f\""
    echo "The key is gone from $HOST. The tool is still at $TOOL; remove it there if you like."
    exit 0
fi

echo "== The tool, as $TOOL on $HOST"
scp -q deploy/push/smaltino-push-deploy.sh "$HOST:$TOOL.new"
ssh "$HOST" "chown root:root $TOOL.new && chmod 755 $TOOL.new && mv $TOOL.new $TOOL"

echo "== The key, in root's authorized_keys there, bound to the tool"
line="restrict,command=\"$TOOL\" $key"
ssh "$HOST" "install -d -m 700 ~/.ssh && touch ~/.ssh/authorized_keys && chmod 600 ~/.ssh/authorized_keys
    if grep -qF '$blob' ~/.ssh/authorized_keys; then echo 'there already'; else printf '%s\n' '$line' >> ~/.ssh/authorized_keys; echo added; fi"

echo "== What the tool says"
ssh "$HOST" "$TOOL status"
