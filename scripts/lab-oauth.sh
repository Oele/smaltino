#!/usr/bin/env bash
# A fourth lab server, for signing in with a QR code (MSC4108): an asaroton with its own
# OAuth 2.0 server switched on (lithostroton, `[oauth]`), which brings the device
# authorization grant and the rendezvous that a QR sign-in goes through. On ports of its own,
# with a database and a folder of its own, so that the labs of scripts/lab.sh and everything
# tested against them (the nightly soak too) stay as they are. It keeps nothing: every start
# is a new server.
#
#   scripts/lab-oauth.sh start|stop|status|url|egress-check
#
# Its OAuth server's issuer is the server's address + /_lithostroton/; plain http is allowed
# there because it is on this machine's loopback. Password sign-in works beside it.
#
# Like the lab asarotons of scripts/lab.sh it reaches nothing off this machine: it runs with
# scripts/lab-noegress.c, which refuses its TCP connections to anything but loopback (a pusher
# that names a public push gateway gets nothing sent), and does not run without it.
# `egress-check` shows that on the running server.
set -euo pipefail
cd "$(dirname "$0")/.."
. scripts/lab-noegress.sh

PORT="${LAB_OAUTH_PORT:-38018}"
URL="http://localhost:$PORT"
DIR=.lab/oauth
PG="${LAB_PG:-postgres://asaroton:asaroton@127.0.0.1}"
DB=smaltino_lab_oauth
ASAROTON_BIN="${ASAROTON_BIN:-/usr/local/bin/asaroton}"

# Using the lab is being at work, which comes before the nightly soak (scripts/at-work.sh).
"$(dirname "$0")/at-work.sh"

running() { [ -f "$DIR/asaroton.pid" ] && kill -0 "$(cat "$DIR/asaroton.pid")" 2>/dev/null && cat "$DIR/asaroton.pid"; }

stop() {
    if p=$(running); then kill "$p"; while kill -0 "$p" 2>/dev/null; do sleep 0.2; done; fi
    rm -f "$DIR/asaroton.pid"
}

start() {
    if p=$(running); then
        # (Not restarted here: that would cut off whoever uses it now, and start it anew.)
        noegress_loaded "$p" || echo "the OAuth lab was started before it had scripts/lab-noegress.c, and could push off this machine: restart it when nobody uses it ($0 stop, then start)" >&2
        echo "already running (pid $p) on $URL"
        return
    fi
    # A new server every time: its database and its folder made anew.
    rm -rf "$DIR"
    mkdir -p "$DIR/data"
    psql "$PG/postgres" -qc "DROP DATABASE IF EXISTS $DB" >/dev/null
    psql "$PG/postgres" -qc "CREATE DATABASE $DB"
    # (As scripts/lab.sh does, and why.)
    psql "$PG/postgres" -qc "ALTER DATABASE $DB SET synchronous_commit = off"
    cat > "$DIR/asaroton.toml" <<TOML
server_name = "oauth.lab"
database_url = "$PG/$DB"
# (Its real path: started from a worktree, whose .lab is a link to the main checkout's, the
# server names no folder that goes when the worktree does.)
data_dir = "$(realpath "$DIR/data")"
public_base_url = "$URL"

[listeners.client]
bind = "127.0.0.1:$PORT"

[listeners.federation]
bind = "127.0.0.1:$((PORT + 440))"

[federation]
disabled = true

[registration]
enabled = true

[rate_limiting]
enabled = false

# The OAuth 2.0 server in the process, with the device authorization grant and the
# QR-login rendezvous (on by default with it).
[oauth]
enabled = true
TOML
    noegress_build
    LD_PRELOAD="$PWD/$NOEGRESS${LD_PRELOAD:+:$LD_PRELOAD}" \
        nohup "$ASAROTON_BIN" --config "$DIR/asaroton.toml" > "$DIR/asaroton.log" 2>&1 &
    echo $! > "$DIR/asaroton.pid"
    for _ in $(seq 150); do
        if curl -fsS "$URL/_matrix/client/versions" >/dev/null 2>&1; then
            # Without its guard (a binary that takes no LD_PRELOAD) it does not run at all.
            noegress_loaded "$(cat "$DIR/asaroton.pid")" || {
                echo "the OAuth lab came up without scripts/lab-noegress.c loaded, and could push off this machine: stopped" >&2
                stop
                exit 1
            }
            echo "$URL"
            return
        fi
        kill -0 "$(cat "$DIR/asaroton.pid")" 2>/dev/null || break
        sleep 0.2
    done
    echo "the OAuth lab did not come up; see $DIR/asaroton.log" >&2
    tail -15 "$DIR/asaroton.log" >&2
    exit 1
}

case "${1:-}" in
    start) start ;;
    stop) stop ;;
    status) if p=$(running); then echo "running (pid $p) on $URL"; else echo stopped; fi ;;
    url) echo "$URL" ;;
    egress-check)
        # As scripts/lab.sh egress-check: a pusher with a public https gateway, and the guard's
        # refusal in the server's log (scripts/lab-egress-check.py).
        p=$(running) || { echo "the OAuth lab is not running" >&2; exit 1; }
        noegress_loaded "$p" || { echo "the OAuth lab runs without its guard (started before it was there): restart it" >&2; exit 1; }
        exec python3 scripts/lab-egress-check.py "$URL" "$DIR/asaroton.log" "$p"
        ;;
    *) echo "usage: $0 start|stop|status|url|egress-check" >&2; exit 2 ;;
esac
