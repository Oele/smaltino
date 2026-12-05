#!/bin/bash
# Puts a new build of smaltino's push gateway in place of the running one on this host,
# restarts the service, checks that it works, and puts the previous build back if it does not.
#
#   smaltino-push-deploy status
#   smaltino-push-deploy deploy SHA256 < binary      the build arrives on standard input
#   smaltino-push-deploy rollback
#
# Runs as root, as the forced command of an ssh key, which can then do nothing but these three
# (deploy/push/allow-deploys.sh puts this tool and the key in place):
#   restrict,command="/usr/local/sbin/smaltino-push-deploy" ssh-ed25519 AAAA… smaltino-push-deploy
#
# Only the gateway's program changes: its service file, its keys (Firebase's, Apple's, its own
# for Web Push) and nginx's site stay as deploy/push/install.sh left them.
#
# A deploy, in order: take the build and compare its checksum with the one announced; ask it
# `--version` as an unprivileged user (never as root); keep the running one aside; put the new
# one in place; restart; wait until the service is active and answers as a working gateway does,
# twice in a row: its key for Web Push, and a made-up device refused by Firebase. If it does not,
# the one kept aside goes back.
set -u
BIN=/usr/local/bin/smaltino-push
UNIT=smaltino-push
LOCAL=http://127.0.0.1:8468
HEALTH_TIMEOUT=60
INCOMING=/var/lib/smaltino-push-deploy
LOG=/var/log/smaltino-push-deploy.log
MAX_BYTES=268435456
PROBE='{"notification":{"event_id":"$probe","room_id":"!probe:example.org","devices":[{"app_id":"net.oele.smaltino","pushkey":"not-a-phone"}]}}'

say() { echo "$*"; echo "$(date '+%F %T') $*" >> "$LOG" 2>/dev/null; }
die() { say "FAILED: $*"; exit 1; }
sha_of() { sha256sum "$1" 2>/dev/null | cut -d' ' -f1; }
short() { printf '%.12s' "${1:-none}"; }
active() { systemctl is-active --quiet "$UNIT"; }

# Answers as a working gateway: the key for Web Push it keeps, and Firebase's refusal of a
# device that does not exist (which shows that Google took the service account's key).
works() {
    curl -fsS -m 5 "$LOCAL/_smaltino/push/vapid" 2>/dev/null | grep -q '"key":"B' || return 1
    curl -sS -m 20 -X POST -H 'content-type: application/json' -d "$PROBE" \
        "$LOCAL/_matrix/push/v1/notify" 2>/dev/null | grep -q 'rejected.*not-a-phone'
}

healthy() {
    local deadline=$(( $(date +%s) + HEALTH_TIMEOUT )) streak=0
    while [ "$(date +%s)" -lt "$deadline" ]; do
        if active && works; then
            streak=$((streak + 1))
            [ "$streak" -ge 2 ] && return 0
        else
            streak=0
        fi
        sleep 2
    done
    return 1
}

status() {
    echo "host=$(hostname) running=$(short "$(sha_of "$BIN")") previous=$(short "$(sha_of "$BIN.previous")")" \
         "active=$(active && echo yes || echo no) works=$(works && echo yes || echo no)"
}

swap_in() {   # swap_in FILE: FILE becomes the gateway, and the service restarts
    install -m 0755 -o root -g root "$1" "$BIN.new" && mv -f "$BIN.new" "$BIN" || return 1
    # A unit that ran into its start limit refuses every start until that is cleared: without
    # this the restart that puts the working build back could be refused.
    systemctl reset-failed "$UNIT" >/dev/null 2>&1
    # The lock stays with this script, not with the service it starts.
    systemctl restart "$UNIT" 8>&-
}

deploy() {
    local want=$1 got old started
    [[ "$want" =~ ^[0-9a-f]{64}$ ]] || die "the checksum must be 64 hex characters"
    rm -f "$INCOMING"/smaltino-push.??????
    tmp=$(mktemp "$INCOMING/smaltino-push.XXXXXX") || die "cannot make a file in $INCOMING"
    trap 'rm -f "$tmp"' EXIT    # `tmp` is global on purpose: the trap runs after this function
    head -c "$MAX_BYTES" > "$tmp" || die "could not read the build"
    got=$(sha_of "$tmp")
    [ "$got" = "$want" ] || die "checksum mismatch: announced $(short "$want"), received $(short "$got") ($(stat -c %s "$tmp") bytes)"
    old=$(sha_of "$BIN")
    if [ "$got" = "$old" ]; then
        say "$(short "$got") is the gateway on $(hostname) already; nothing to do"; status; return 0
    fi
    chmod 755 "$tmp"
    timeout 20 runuser -u nobody -- "$tmp" --version 2>/dev/null | grep -q '^smaltino-push ' \
        || die "the upload does not run as smaltino's push gateway"
    # The running build waits aside as `.replaced`, and becomes `.previous` only once the new
    # one works, so a failed deploy does not cost the older one to go back to.
    [ -f "$BIN" ] && cp -pf "$BIN" "$BIN.replaced"
    started=$(date +%s)
    swap_in "$tmp" || die "could not install or restart; $BIN.replaced holds the build that ran"
    if healthy; then
        [ -f "$BIN.replaced" ] && mv -f "$BIN.replaced" "$BIN.previous"
        say "deployed $(short "$got") on $(hostname): works after $(( $(date +%s) - started ))s (previous $(short "$old"))"
        return 0
    fi
    if [ -f "$BIN.replaced" ] && swap_in "$BIN.replaced" && healthy; then
        rm -f "$BIN.replaced"
        say "FAILED: $(short "$got") did not work on $(hostname) within ${HEALTH_TIMEOUT}s; back to $(short "$old"), which works"
        exit 1
    fi
    say "FAILED: $(short "$got") does not work on $(hostname), and neither does $(short "$old") put back. Needs a person: journalctl -u $UNIT"
    exit 2
}

rollback() {
    [ -f "$BIN.previous" ] || die "there is no previous build on $(hostname)"
    local cur prev
    cur=$(sha_of "$BIN"); prev=$(sha_of "$BIN.previous")
    [ "$cur" = "$prev" ] && { say "the previous build is the one running"; return 0; }
    cp -pf "$BIN" "$BIN.rolledback"
    swap_in "$BIN.previous" || die "could not put the previous build back"
    mv -f "$BIN.rolledback" "$BIN.previous"
    healthy && { say "rolled back $(hostname) from $(short "$cur") to $(short "$prev"): works"; return 0; }
    say "FAILED: $(hostname) does not work after going back to $(short "$prev"). Needs a person: journalctl -u $UNIT"
    exit 2
}

# Through ssh the request is the forced command's original command line; nothing else from
# the caller is used.
set -f
if [ -n "${SSH_ORIGINAL_COMMAND:-}" ]; then
    # shellcheck disable=SC2086
    set -- $SSH_ORIGINAL_COMMAND
fi
lock() {
    mkdir -p "$INCOMING" && chmod 755 "$INCOMING" || die "cannot make $INCOMING; this has to run as root"
    exec 8>"$INCOMING/.lock" || die "cannot open the lock in $INCOMING"
    flock -n 8 || die "another deploy is running on $(hostname)"
}
case "${1:-} $#" in
    "status 1") status ;;
    "deploy 2") lock; deploy "$2" ;;
    "rollback 1") lock; rollback ;;
    *) echo "usage: smaltino-push-deploy status | deploy SHA256 < binary | rollback" >&2; exit 64 ;;
esac
