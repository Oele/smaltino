#!/usr/bin/env bash
# Shows and changes who the Matrix channel (docs/CHANNEL.md) hears as a guest or a peer, so
# that its configuration need not be edited by hand.
#
#   scripts/channel-guests.sh                             shows the owners, guests and peers
#   scripts/channel-guests.sh add @name:server            hears that person as a guest from now on
#   scripts/channel-guests.sh remove @name:server         no longer hears them
#   scripts/channel-guests.sh peer add @bridge:server     hears another session's bridge as a peer
#   scripts/channel-guests.sh peer remove @bridge:server  no longer hears it
#
# A peer is heard only where it mentions this bridge (docs/CHANNEL.md, "Two sessions in one
# room"); an ID is a guest or a peer, not both.
#
# The configuration is ~/.config/smaltino/channel.json, or SMALTINO_CHANNEL_CONFIG. The
# file is written whole and then moved into place, with the same permissions, and the
# version before is kept beside it as channel.json.before. The bridge reads the file when it
# starts: a change takes effect when the channel is started again, and the bridge then asks
# a new guest or peer into the room (if it made the room).
set -euo pipefail
config=${SMALTINO_CHANNEL_CONFIG:-$HOME/.config/smaltino/channel.json}
[ -f "$config" ] || { echo "no configuration at $config" >&2; exit 1; }

show() {
    jq -r '"owners:", (.owners // [] | map("  " + .)[]),
           "guests:", (.guests // [] | map("  " + .)[]),
           "peers:", (.peers // [] | map("  " + .)[])' "$config"
}

usage() {
    sed -n '5,9p' "$0" | sed 's/^# *//' >&2
    exit 1
}

# Whether $who stands in the list $1 of the configuration.
listed() {
    jq -e --arg who "$who" --arg list "$1" '.[$list] // [] | index($who)' "$config" > /dev/null
}

if [ $# -eq 0 ]; then
    show
    exit 0
fi
# Guests by default; `peer` in front for peers.
list=guests kind=guest
if [ "$1" = peer ]; then
    list=peers kind=peer
    shift
fi
[ $# -eq 2 ] || usage
action=$1 who=$2
# A Matrix ID: @, a name, a colon, a server (with a port, perhaps).
[[ "$who" =~ ^@[^:[:space:]]+:[A-Za-z0-9.-]+(:[0-9]+)?$ ]] \
    || { echo "not a Matrix ID: $who (it looks like @name:server)" >&2; exit 1; }

case "$action" in
    add)
        if listed owners; then
            echo "$who is an owner already" >&2
            exit 1
        fi
        # One or the other: a peer is heard only where it mentions this bridge, a guest
        # always.
        for other in guests peers; do
            if [ "$other" != "$list" ] && listed "$other"; then
                echo "$who is among the $other already: remove them there first" >&2
                exit 1
            fi
        done
        if listed "$list"; then
            echo "$who is a $kind already"
            show
            exit 0
        fi
        change='.[$list] = ((.[$list] // []) + [$who])'
        ;;
    remove)
        if ! listed "$list"; then
            echo "$who is not a $kind" >&2
            exit 1
        fi
        change='.[$list] = ((.[$list] // []) - [$who])'
        ;;
    *)
        usage
        ;;
esac

new=$(mktemp "$config.XXXXXX")
trap 'rm -f "$new"' EXIT
jq --arg who "$who" --arg list "$list" "$change" "$config" > "$new"
chmod --reference="$config" "$new"
cp -p "$config" "$config.before"
mv "$new" "$config"
trap - EXIT
show
echo "The channel hears this from its next start."
