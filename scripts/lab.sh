#!/usr/bin/env bash
# Throwaway homeservers for development and tests.
#
#   scripts/lab.sh start | stop | reset | status
#   scripts/lab.sh user NAME [PASSWORD]      register a user (password defaults to NAME-secret)
#   scripts/lab.sh url                       print the server's base URL
#   scripts/lab.sh issues                    print the server's known, unfixed bugs (see below)
#   scripts/lab.sh mail                      print the folder where the server's mail lands, one
#                                            .eml file per mail (asaroton; Synapse sends none)
#   scripts/lab.sh update-synapse            fetch the newest Synapse release; restart the lab
#                                            Synapse on it if that changed it (the nightly
#                                            soak does this first, so the lab follows Synapse)
#   scripts/lab.sh restart-server [stop|kill|freeze] [SECONDS]
#                                            asaroton only: the homeserver, and the SFU inside
#                                            it, go down in the middle of what uses them and
#                                            come up again, or stop answering (see below)
#   scripts/lab.sh --expect-url URL issues | mail | restart-server ...
#                                            require the test runner's URL to match this lab
#   scripts/lab.sh --proxy-url URL mail | restart-server ...
#                                            require the proxy's upstream to match this lab
#   scripts/lab.sh egress-check              shows that the running server pushes to nothing
#                                            off this machine (see below)
#
# LAB_SERVER selects which server the command is about:
#   asaroton (default)  the homeserver smaltino is developed against; runs the installed binary
#                       on port 38008 with a database of its own
#   synapse             the reference homeserver, in Docker on port 38009, with PostgreSQL; tests that fail on
#                       asaroton and pass here point at the server, and the other way round
#   next                a third asaroton, on port 36008, for a build of asaroton's that is not
#                       installed yet (with ASAROTON_BIN): smaltino's tests against what comes
#   trial               a fourth asaroton, on port 35008, for a second build to come beside next
#   restarts            a second asaroton, on port 38308, for the tests that take the homeserver
#                       down in the middle of a call (restart-server): on a server of their own
#                       they cut nobody else's calls and sign-ins, and so run beside everything
#                       else instead of after it
#
# LAB_ASAROTON_DIR selects the absolute fixture directory (normally the checkout's .lab)
# for the default asaroton, so another checkout can use the same running server.
#
# Both have open registration, no rate limiting and no federation, and neither touches any
# other homeserver on this machine. Neither reaches anything off this machine either, so
# that a pusher that names a public push gateway gets nothing sent (Element X falls back to
# one when the lab's ntfy is down): a lab asaroton runs with scripts/lab-noegress.c, which
# refuses its TCP connections to anything but loopback, and the lab Synapse is on a Docker
# network that leads nowhere, with a door for the lab's port beside it.
set -euo pipefail
cd "$(dirname "$0")/.."
# The real directory, not a worktree's link to it: a server started from a worktree writes this
# into its config (data_dir, mail), and must keep running when that worktree is removed
# (the restarts server lost its paths that way twice, 2026-12-09).
LAB="$(cd .lab 2>/dev/null && pwd -P || echo "$PWD/.lab")"
SERVER="${LAB_SERVER:-asaroton}"
if [[ "$SERVER" == asaroton && -n "${LAB_ASAROTON_DIR:-}" ]]; then
    [[ "$LAB_ASAROTON_DIR" == /* ]] || { echo "LAB_ASAROTON_DIR must be an absolute path" >&2; exit 2; }
    LAB="$LAB_ASAROTON_DIR"
fi

# Bugs of each server that are reported and not fixed yet, comma-separated. A test may skip
# the one check that such a bug breaks, if it does so by name (`known_issue` in the tests)
# and says so in its output. Take an entry out when its issue is closed: the check then
# counts again.
#
# KIND is what runs (asaroton or synapse); an asaroton keeps its files and its database
# under names of its own, so that two of them stand beside each other.
case "$SERVER" in
    asaroton) KIND=asaroton; PORT="${LAB_PORT:-38008}"; ISSUES=""; DATA="$LAB/data"; DB=smaltino_lab ;;
    # (Its ports clear the others': the SFU inside it takes PORT + 880 to PORT + 999, and
    # vermiculatum's lab on this machine has 38108 and 38208 with what follows them.)
    restarts) KIND=asaroton; PORT="${LAB_PORT:-38308}"; ISSUES=""; DATA="$LAB/data-restarts"; DB=smaltino_lab_restarts ;;
    # A third asaroton, for a build of asaroton's not yet installed (ASAROTON_BIN=...): smaltino
    # tried against it before the build reaches the other two. Its ports, 36008 to 37007, clear
    # everything else here.
    next) KIND=asaroton; PORT="${LAB_PORT:-36008}"; ISSUES=""; DATA="$LAB/data-next"; DB=smaltino_lab_next ;;
    # A fourth, for one more build beside the third (two of asaroton's builds tried at once):
    # ports 35008 to 36007.
    trial) KIND=asaroton; PORT="${LAB_PORT:-35008}"; ISSUES=""; DATA="$LAB/data-trial"; DB=smaltino_lab_trial ;;
    # (Synapse sends mail only over SMTP, and from its container it reaches nothing here. Its
    # sliding sync says 0 unread notifications and highlights, where its /v3/sync counts them.)
    synapse) KIND=synapse; PORT="${LAB_PORT:-38009}"; ISSUES="lab-server-cannot-reach-this-machine,lab-server-sends-no-mail,sliding-sync-gives-no-unread-counts" ;;
    *) echo "LAB_SERVER must be asaroton, synapse, restarts, next or trial" >&2; exit 2 ;;
esac
URL="http://localhost:$PORT"
# Where a lab asaroton puts the mail it sends (codes for adding an address), one file each.
MAIL="$LAB/mail"
[ "$SERVER" != restarts ] || MAIL="$LAB/mail-restarts"

# A runner or a device's proxy may still be using an earlier port.
# Compare in the invocation that handles the request. Older helpers
# reject the leading option before dispatching the command.
checked_url=false
if [[ ${1:-} == --proxy-url || ${1:-} == --expect-url ]]; then
    case "$1:${3:-}" in
        --proxy-url:mail | --proxy-url:restart-server) ;;
        --expect-url:issues | --expect-url:mail | --expect-url:restart-server) ;;
        *) echo "Expected a URL and a supported lab command after $1" >&2; exit 2 ;;
    esac
    if [[ $2 != "$URL" ]]; then
        echo "The requested URL does not match the $SERVER lab on port $PORT." >&2
        exit 1
    fi
    checked_url=true
    shift 2
fi

# Using the lab is being at work, which comes before the nightly soak (scripts/at-work.sh).
# Asking what it is (status, url, issues, mail) is not: a look at the lab at night stopped
# the soak of 25 November.
case "${1:-}" in
    status | url | issues | mail) ;;
    *) "$(dirname "$0")/at-work.sh" ;;
esac

# Who Synapse runs as inside its container, so that what it writes into the lab's folders
# stays the user's own: the user's own ids under Docker run by root; root under rootless
# Docker, whose root is the user who runs it.
container_id() {
    if docker info -f '{{.SecurityOptions}}' 2>/dev/null | grep -q rootless; then echo 0; else id "$1"; fi
}

# Half a minute. With a process's ID, up to a quarter of an hour for as long as that lives: a
# new version of a server first brings its database up to date, and answers nobody until then.
wait_until_up() {
    local n=0
    while [ $n -lt 150 ] || { [ -n "${1:-}" ] && [ $n -lt 4500 ] && kill -0 "$1" 2>/dev/null; }; do
        curl -fsS "$URL/_matrix/client/versions" >/dev/null 2>&1 && return 0
        n=$((n + 1))
        [ $n != 150 ] || [ -z "${1:-}" ] || echo "no answer yet; waiting on, as the server may be bringing its database up to date" >&2
        sleep 0.2
    done
    return 1
}

# --- asaroton: the installed binary, a database of its own -----------------------------------

# asaroton's own development role; it may create databases.
PG="${LAB_PG:-postgres://asaroton:asaroton@127.0.0.1}"

ASAROTON_BIN="${ASAROTON_BIN:-/usr/local/bin/asaroton}"

asaroton_pid() { [ -f "$LAB/$SERVER.pid" ] && kill -0 "$(cat "$LAB/$SERVER.pid")" 2>/dev/null && cat "$LAB/$SERVER.pid"; }

# A lab started before its default port changed can still have a live PID.
# Check the generated client listener and advertised URL without making a
# request. A restart test may deliberately have frozen the process.
asaroton_check_endpoint() {
    case "$SERVER" in restarts | next | trial) ;; *) return 0 ;; esac
    local config="$LAB/$SERVER.toml" configured
    if [ ! -f "$config" ] || ! configured=$(awk -F '[:"]' '
        /^public_base_url[[:space:]]*=/ { base = $0; bases++ }
        /^\[/ { client = ($0 == "[listeners.client]"); sections += client }
        client && /^bind[[:space:]]*=/ {
            binds++
            if ($0 ~ /^bind = "127\.0\.0\.1:[0-9]+"$/) port = $3
        }
        END {
            if (sections != 1 || binds != 1 || port < 1 || port > 65535) exit 1
            if (bases > 1 || (bases && base != "public_base_url = \"http://localhost:" port "\"")) exit 1
            print port
        }
    ' "$config"); then
        echo "Cannot verify the running $SERVER lab (pid $1). Check the client listener in $config." >&2
        return 1
    fi
    if [ "$configured" != "$PORT" ]; then
        echo "The running $SERVER lab (pid $1) is configured for port $configured, requested $PORT." >&2
        echo "Use LAB_PORT=$configured for this lab or wait until it is idle before switching ports." >&2
        return 1
    fi
}

# The guard that keeps a lab asaroton's connections on this machine (scripts/lab-noegress.c
# says why it is this and not asaroton's configuration or systemd's IPAddressDeny=):
# NOEGRESS, noegress_build and noegress_loaded, shared with scripts/lab-oauth.sh.
. scripts/lab-noegress.sh
NOEGRESS="$LAB/${NOEGRESS##*/}"

asaroton_stop() {
    # (One left frozen, see below, takes the signal once it runs again.)
    if p=$(asaroton_pid); then kill "$p"; kill -CONT "$p"; while kill -0 "$p" 2>/dev/null; do sleep 0.2; done; fi
    rm -f "$LAB/$SERVER.pid"
}

# The homeserver goes down and comes up again, and with it the SFU inside it: every call
# through it is cut, so the tests of what a call does then run by themselves
# (scripts/check.sh runs them last).
#   stop      as for an upgrade: asaroton is told to stop, and sends everyone in a call a
#             leave with action RECONNECT on its way out (musivum's shutdown_for_restart)
#   kill      it dies at once, as a process that crashes: its participants try to resume,
#             the new one does not know them and sends them back to join again
#   freeze    it stops answering, as a process that hangs (SIGSTOP): whatever is connected
#             to it stays connected, and what is asked of it meanwhile (a microphone to be
#             published) is not answered. Not restarted: `restart-server kill` (or stop) does
#             that next. This needs Python with Linux pidfd support. The delay is a
#             positive number of seconds (default 30). It resumes automatically so that a
#             test that stopped half way leaves no server that hangs. (Not on `start`: the
#             runs that start the lab servers do so before they wait for the test that has
#             frozen it.)
# SECONDS is how long it stays down before it starts again.
asaroton_restart_server() {
    local how="${1:-stop}" down="${2:-0}" p
    p=$(asaroton_pid) || { echo "the lab server $SERVER is not running" >&2; exit 1; }
    asaroton_check_endpoint "$p" || return 1
    case "$how" in
        # (One that was frozen takes the signal once it runs again.)
        stop) kill -TERM "$p"; kill -CONT "$p" ;;
        kill) kill -KILL "$p" ;;
        freeze)
            [ "$down" != 0 ] || down=30
            # Keep one handle from STOP to CONT. A crash and replacement
            # during the pause can give the same number to a different process.
            python3 -IB - "$p" "$down" "$LAB/$SERVER.pid" <<'PY'
import fcntl, math, os, select, signal, sys
from pathlib import Path

pid, seconds, record = int(sys.argv[1]), float(sys.argv[2]), Path(sys.argv[3])
if pid <= 1 or not 0 < seconds <= 2147483:
    sys.exit("freeze needs a live server and a positive delay in seconds")
if not hasattr(os, "pidfd_open") or not hasattr(signal, "pidfd_send_signal"):
    sys.exit("freeze requires Linux pidfd support")

target = os.pidfd_open(pid)
proc = Path("/proc") / str(pid)
if (record.read_text() != f"{pid}\n" or proc.stat().st_uid != os.getuid() or
        proc.joinpath("cmdline").read_bytes().split(b"\0")[-3:] !=
        [b"--config", os.fsencode(record.with_suffix(".toml")), b""]):
    sys.exit("the process does not match the lab server")
# STOPs do not stack. Keep other freeze requests out until the last
# possible CONT, even if the caller or one of the watchers disappears.
pause = os.open(proc, os.O_RDONLY | os.O_DIRECTORY)
try:
    fcntl.flock(pause, fcntl.LOCK_EX | fcntl.LOCK_NB)
except BlockingIOError:
    sys.exit("a freeze is already in progress")
if proc.joinpath("stat").read_bytes().rsplit(b") ", 1)[1][:1] in (b"T", b"t"):
    sys.exit("the lab server is already stopped")

exited = select.poll()
exited.register(target, select.POLLIN)
ready, notify = os.pipe()
if os.fork():
    os.close(notify)
    if os.read(ready, 1) != b"1":
        sys.exit("could not freeze the lab server")
    sys.exit(0)

# The proxy must be able to finish reading as soon as STOP was sent.
os.close(ready)
with open(os.devnull, "r+b") as quiet:
    for stream in (0, 1, 2):
        os.dup2(quiet.fileno(), stream)

def cancel(*_):
    sys.exit(1)

def resume():
    try:
        signal.pidfd_send_signal(target, signal.SIGCONT)
    except ProcessLookupError:
        pass  # The test already took down this server.

interrupts = (signal.SIGHUP, signal.SIGINT, signal.SIGTERM)
signal.pthread_sigmask(signal.SIG_BLOCK, interrupts)
for sig in interrupts:
    signal.signal(sig, cancel)
# A finally block cannot run after SIGKILL. A second process holding
# the same pidfd and lock takes over on EOF between arming and resume.
monitor, report = os.pipe()
backup = os.fork()
if not backup:
    os.close(report)
    os.close(notify)
    if os.read(monitor, 1) and not os.read(monitor, 1):
        resume()
    os._exit(0)

os.close(monitor)
os.write(report, b"1")
signal.pidfd_send_signal(target, signal.SIGSTOP)
try:
    signal.pthread_sigmask(signal.SIG_UNBLOCK, interrupts)
    os.write(notify, b"1")
    os.close(notify)
    exited.poll(math.ceil(seconds * 1000))
finally:
    signal.pthread_sigmask(signal.SIG_BLOCK, interrupts)
    resume()
    try:
        os.write(report, b"1")
    except BrokenPipeError:
        pass  # The backup itself was lost.
    os.close(report)
    os.waitpid(backup, 0)
PY
            return ;;
        *) echo "restart-server [stop|kill|freeze] [SECONDS]" >&2; exit 2 ;;
    esac
    while kill -0 "$p" 2>/dev/null; do sleep 0.1; done
    rm -f "$LAB/$SERVER.pid"
    sleep "$down"
    asaroton_start > /dev/null
}

asaroton_start() {
    if p=$(asaroton_pid); then
        asaroton_check_endpoint "$p" || return 1
        echo "already running (pid $p) on $URL"
        return
    fi
    # A server that another checkout started answers on the port, though this checkout keeps
    # no pid for it (LAB_ASAROTON_DIR unset in a worktree): a second one on the same database
    # would only stop on its address in use, after writing its config and log here, and the
    # tests would read mail from the wrong place. (Helpers did that three times on 2026-12-18.)
    if curl -fsS --max-time 3 "$URL/_matrix/client/versions" > /dev/null 2>&1; then
        echo "a lab server started from another checkout already answers on $URL: set LAB_ASAROTON_DIR to its fixture directory (the checkout's .lab it was started from)" >&2
        exit 1
    fi
    mkdir -p "$DATA" "$MAIL"
    # (Mail of earlier days is of no more use to a test.)
    find "$MAIL" -name '*.eml' -mtime +1 -delete
    psql "$PG/postgres" -Atqc "SELECT 1 FROM pg_database WHERE datname='$DB'" | grep -q 1 \
        || psql "$PG/postgres" -qc "CREATE DATABASE $DB"
    # Not waiting for the disk at each write: on a busy one that took seconds, and tests that
    # go by time failed for it. A crash of PostgreSQL may cost a lab its last half second.
    psql "$PG/postgres" -qc "ALTER DATABASE $DB SET synchronous_commit = off"
    cat > "$LAB/$SERVER.toml" <<TOML
server_name = "smalt.lab"
database_url = "$PG/$DB"
# Few: three lab asarotons share this machine's PostgreSQL (100 connections) with asaroton's
# own checks and production; a lab server needs no more than this (asaroton, 28 November).
database_max_connections = ${LAB_DB_CONNECTIONS:-8}
data_dir = "$DATA"
public_base_url = "$URL"

[listeners.client]
bind = "127.0.0.1:$PORT"

[listeners.federation]
bind = "127.0.0.1:$((PORT + 440))"

[federation]
disabled = true
# Where the tests' stand-in for a push gateway listens: the server calls no other
# address of this machine.
allowed_internal_ranges = ["127.0.0.2"]

[registration]
enabled = true

[rate_limiting]
enabled = false

# Email addresses on accounts: each mail written to a file, read by the tests.
[email]
enabled = true
from = "smaltino lab <matrix@smalt.lab>"
transport = "directory"
directory = "$MAIL"

# Calls: the SFU inside the server (musivum), as in production since 2026-11-15, on ports
# that are not those of any other SFU on this machine.
[rtc.livekit]
in_process = true
api_key = "APIsmaltlab"
api_secret = "smaltino-lab-secret-that-opens-nothing-else"

[rtc.livekit.sfu]
bind = "127.0.0.1"
port = $((PORT + 880))
tcp_port = $((PORT + 881))
udp_ports = [$((PORT + 900)), $((PORT + 999))]
external_ip = false
TOML
    [ -x "$ASAROTON_BIN" ] || { echo "no asaroton binary at $ASAROTON_BIN; set ASAROTON_BIN" >&2; exit 1; }
    noegress_build
    (
        # A caller may hold either lock on any descriptor. Only the
        # server closes its copies. The parent keeps its own through
        # readiness and can release them while the server is running.
        for handle in /proc/self/fd/*; do
            if [[ $handle -ef .lab/lab-users.lock || $handle -ef .lab/test-android-restarts.lock ||
                  $handle -ef $LAB/lab-users.lock || $handle -ef $LAB/test-android-restarts.lock ]]; then
                fd=${handle##*/}
                exec {fd}>&-
            fi
        done
        LD_PRELOAD="$NOEGRESS${LD_PRELOAD:+:$LD_PRELOAD}" \
            exec nohup "$ASAROTON_BIN" --config "$LAB/$SERVER.toml"
    ) > "$LAB/$SERVER.log" 2>&1 &
    echo $! > "$LAB/$SERVER.pid"
    wait_until_up "$(cat "$LAB/$SERVER.pid")" || { echo "asaroton did not come up; see $LAB/$SERVER.log" >&2; tail -5 "$LAB/$SERVER.log" >&2; exit 1; }
    # Something answers at its address: that has to be this one, and not another server
    # that had the port already (then this one has given up by now).
    sleep 0.5
    asaroton_pid > /dev/null || { echo "asaroton gave up; see $LAB/$SERVER.log" >&2; tail -5 "$LAB/$SERVER.log" >&2; exit 1; }
    # Without its guard (a binary that takes no LD_PRELOAD, such as a static one) it does not
    # run at all.
    noegress_loaded "$(cat "$LAB/$SERVER.pid")" || {
        echo "asaroton came up without scripts/lab-noegress.c loaded, and could push off this machine: stopped" >&2
        asaroton_stop
        exit 1
    }
    echo "asaroton on $URL (pid $(cat "$LAB/$SERVER.pid"))"
}

asaroton_reset() {
    asaroton_stop
    psql "$PG/postgres" -qc "DROP DATABASE IF EXISTS $DB"
    rm -rf "$DATA"
    asaroton_start
}

asaroton_status() {
    if p=$(asaroton_pid); then
        asaroton_check_endpoint "$p" || return 1
        echo "asaroton running (pid $p) on $URL"
    else
        echo "asaroton stopped"
    fi
}

# --- Synapse: the official image, state under .lab/synapse ------------------------------------

SYNAPSE_IMAGE="${SYNAPSE_IMAGE:-ghcr.io/element-hq/synapse:latest}"
CONTAINER=smaltino-lab-synapse
# Synapse keeps its data in PostgreSQL, in a container of its own beside it. With SQLite,
# which takes one writer at a time, a room creation took 5 to 30 seconds once a few tests
# made their rooms in the same moment, and at 30 the client gives up.
DB_IMAGE="${SYNAPSE_DB_IMAGE:-postgres:16-alpine}"
DB_CONTAINER=smaltino-lab-synapse-db
DB_VOLUME=smaltino-lab-synapse-db
NETWORK=smaltino-lab
# Synapse reaches nothing off this machine either: it and its database are on a network of
# their own that leads nowhere (an internal one, with no route off it), so that a pusher
# that names a public push gateway gets nothing sent, as with a lab asaroton. Its outbound
# requests go nowhere anyway: previews are the lab proxy's, federation is not used, and it
# never reached this machine's own addresses from its container. Docker publishes no port of
# a container on such a network, so a door beside it, on both networks, takes the lab's port
# and joins each connection to one with Synapse (scripts/lab-synapse-door.py); that is all
# it does. `scripts/lab.sh egress-check` shows it.
INSIDE=smaltino-lab-synapse-inside
DOOR=smaltino-lab-synapse-door

running() { [ "$(docker inspect -f '{{.State.Running}}' "$1" 2>/dev/null)" = true ]; }
synapse_running() { running "$CONTAINER"; }
# Whether Synapse is on the network that leads nowhere, and on that alone. (One started
# before it was, from the lab's own network with a port of its own, reaches anything.)
synapse_inside() {
    [ "$(docker inspect -f '{{range $name, $_ := .NetworkSettings.Networks}}{{$name}} {{end}}' "$CONTAINER" 2>/dev/null)" = "$INSIDE " ] \
        && [ "$(docker network inspect -f '{{.Internal}}' "$INSIDE" 2>/dev/null)" = true ]
}

synapse_stop() { docker rm -f "$DOOR" "$CONTAINER" "$DB_CONTAINER" >/dev/null 2>&1 || true; }

synapse_networks() {
    docker network inspect "$NETWORK" >/dev/null 2>&1 || docker network create "$NETWORK" >/dev/null
    docker network inspect "$INSIDE" >/dev/null 2>&1 || docker network create --internal "$INSIDE" >/dev/null
    [ "$(docker network inspect -f '{{.Internal}}' "$INSIDE")" = true ] || {
        echo "the Docker network $INSIDE leads off this machine (not --internal): remove it, and start the lab Synapse again" >&2
        exit 1
    }
}

# The door: Synapse's own image, which has the Python it needs, on the lab's network (for the
# port) and on Synapse's. It goes to Synapse alone, and runs as nobody.
synapse_door_start() {
    docker rm -f "$DOOR" >/dev/null 2>&1 || true
    docker run -d --rm --name "$DOOR" --network "$NETWORK" --network "$INSIDE" -p "127.0.0.1:$PORT:8008" \
        --user 65534:65534 --entrypoint python3 "$SYNAPSE_IMAGE" \
        -c "$(cat scripts/lab-synapse-door.py)" "$CONTAINER" 8008 8008 >/dev/null
}

# The database, with the plain ordering Synapse insists on; its data outlives the
# container in a volume, until the lab is reset.
synapse_db_start() {
    docker run -d --name "$DB_CONTAINER" --network "$INSIDE" -v "$DB_VOLUME:/var/lib/postgresql/data" \
        -e POSTGRES_USER=synapse -e POSTGRES_PASSWORD=lab -e POSTGRES_DB=synapse \
        -e POSTGRES_INITDB_ARGS="--encoding=UTF8 --lc-collate=C --lc-ctype=C" \
        "$DB_IMAGE" -c fsync=off -c synchronous_commit=off -c full_page_writes=off >/dev/null
    for _ in $(seq 150); do
        docker exec "$DB_CONTAINER" pg_isready -q -U synapse -d synapse 2>/dev/null && return 0
        sleep 0.2
    done
    echo "the lab's database did not come up; see: docker logs $DB_CONTAINER" >&2
    return 1
}

synapse_start() {
    if synapse_running; then
        if ! synapse_inside; then
            # (Not restarted here: that would cut off whoever uses it now.)
            echo "the lab Synapse was started before it was kept off the internet, and could push off this machine: restart it when nobody uses it (LAB_SERVER=synapse $0 stop, then start)" >&2
        elif ! running "$DOOR"; then
            synapse_networks
            synapse_door_start
            wait_until_up || { echo "synapse's door did not open; see: docker logs $DOOR" >&2; exit 1; }
        fi
        echo "already running on $URL"
        return
    fi
    synapse_stop
    synapse_networks
    # (Its real path: started from a worktree, whose .lab is a link to the main checkout's,
    # the container names no folder that goes when the worktree does.)
    local dir="$(cd "$LAB" && pwd -P)/synapse" ids=(-e "UID=$(container_id -u)" -e "GID=$(container_id -g)")
    # A lab from before the database was PostgreSQL starts over: it is a throwaway.
    if [ -f "$dir/homeserver.yaml" ] && ! grep -q 'name: psycopg2' "$dir/homeserver.yaml"; then
        echo "the lab's Synapse was on SQLite; starting it over on PostgreSQL" >&2
        rm -rf "$dir"
        docker volume rm "$DB_VOLUME" >/dev/null 2>&1 || true
    fi
    mkdir -p "$dir"
    if [ ! -f "$dir/homeserver.yaml" ]; then
        docker run --rm -v "$dir:/data" "${ids[@]}" -e SYNAPSE_SERVER_NAME=synapse.lab \
            -e SYNAPSE_REPORT_STATS=no "$SYNAPSE_IMAGE" generate >/dev/null 2>&1
        # Out with the database that was generated (SQLite), in with the lab's own below.
        python3 - "$dir/homeserver.yaml" <<'PY'
import re, sys
path = sys.argv[1]
text = open(path).read()
text, found = re.subn(r"(?m)^database:\n(?:[ \t]+.*\n|\n)*", "", text)
assert found == 1, "no database section in the generated homeserver.yaml"
open(path, "w").write(text)
PY
        cat >> "$dir/homeserver.yaml" <<YAML

# --- smaltino lab: PostgreSQL beside it, open registration, no rate limits ---
database:
  name: psycopg2
  args:
    user: synapse
    password: lab
    dbname: synapse
    host: $DB_CONTAINER
    cp_min: 5
    cp_max: 20
public_baseurl: "$URL/"
enable_registration: true
enable_registration_without_verification: true
suppress_key_server_warning: true
rc_message: { per_second: 10000, burst_count: 10000 }
rc_registration: { per_second: 10000, burst_count: 10000 }
rc_login:
  address: { per_second: 10000, burst_count: 10000 }
  account: { per_second: 10000, burst_count: 10000 }
  failed_attempts: { per_second: 10000, burst_count: 10000 }
rc_joins:
  local: { per_second: 10000, burst_count: 10000 }
  remote: { per_second: 10000, burst_count: 10000 }
rc_invites:
  per_room: { per_second: 10000, burst_count: 10000 }
  per_user: { per_second: 10000, burst_count: 10000 }
  per_issuer: { per_second: 10000, burst_count: 10000 }
rc_room_creation: { per_second: 10000, burst_count: 10000 }
rc_joins_per_room: { per_second: 10000, burst_count: 10000 }
rc_media_create: { per_second: 10000, burst_count: 10000 }
rc_delayed_event_mgmt: { per_second: 10000, burst_count: 10000 }
rc_reports: { per_second: 10000, burst_count: 10000 }
rc_presence:
  per_user: { per_second: 10000, burst_count: 10000 }
YAML
    fi
    # A lab made before a limit was added here keeps its homeserver.yaml: give it the limits it
    # lacks (2026-12-22: room creation answered 429 after ten rooms).
    python3 - "$dir/homeserver.yaml" <<'PY'
import re, sys
path = sys.argv[1]
text = open(path).read()
wide = "{ per_second: 10000, burst_count: 10000 }"
wanted = {
    "rc_room_creation": f" {wide}",
    "rc_joins_per_room": f" {wide}",
    "rc_media_create": f" {wide}",
    "rc_delayed_event_mgmt": f" {wide}",
    "rc_reports": f" {wide}",
    "rc_presence": f"\n  per_user: {wide}",
}
missing = [key for key in wanted if not re.search(rf"(?m)^{key}:", text)]
if missing:
    text = text.rstrip("\n") + "\n" + "".join(f"{key}:{wanted[key]}\n" for key in missing)
    open(path, "w").write(text)
    print("lab synapse: added " + ", ".join(missing), file=sys.stderr)
PY
    synapse_db_start
    docker run -d --name "$CONTAINER" --network "$INSIDE" -v "$dir:/data" "${ids[@]}" "$SYNAPSE_IMAGE" >/dev/null
    synapse_door_start
    wait_until_up || { echo "synapse did not come up; see: docker logs $CONTAINER (and $DOOR)" >&2; docker logs --tail 15 "$CONTAINER" >&2; exit 1; }
    echo "synapse on $URL (container $CONTAINER behind $DOOR, database in $DB_CONTAINER)"
}

synapse_reset() {
    synapse_stop
    rm -rf "$LAB/synapse"
    docker volume rm "$DB_VOLUME" >/dev/null 2>&1 || true
    synapse_start
}

synapse_status() { if synapse_running; then echo "synapse running on $URL"; else echo "synapse stopped"; fi; }

# ----------------------------------------------------------------------------------------------

register() {
    local name="$1" password="${2:-$1-secret}"
    curl -fsS -X POST "$URL/_matrix/client/v3/register" -H 'Content-Type: application/json' \
        -d "{\"username\":\"$name\",\"password\":\"$password\",\"inhibit_login\":true,\"auth\":{\"type\":\"m.login.dummy\"}}" \
        >/dev/null
    echo "registered $name on $SERVER, password $password, server $URL"
}

# The image is "latest", but docker run uses whatever was fetched once: the lab stayed on
# 1.164.2 while 1.165.0 brought a change that broke calls (2026-11-16). So it is fetched
# again here, and the lab Synapse moved onto it when it changed. Synapse migrates its
# database itself; the database's own image is left alone.
synapse_update() {
    local before after version
    before=$(docker image inspect -f '{{.Id}}' "$SYNAPSE_IMAGE" 2>/dev/null || true)
    if ! docker pull -q "$SYNAPSE_IMAGE" >/dev/null 2>&1; then
        echo "synapse: could not fetch $SYNAPSE_IMAGE, keeping the one here" >&2
        return 0
    fi
    after=$(docker image inspect -f '{{.Id}}' "$SYNAPSE_IMAGE")
    version=$(docker image inspect -f '{{index .Config.Labels "org.opencontainers.image.version"}}' "$SYNAPSE_IMAGE")
    if [ "$before" = "$after" ]; then
        echo "synapse $version, the newest"
        return 0
    fi
    echo "synapse updated to $version"
    if synapse_running; then
        docker rm -f "$CONTAINER" >/dev/null 2>&1 || true
        synapse_start >/dev/null
    fi
}

case "${1:-}" in
    start | stop | reset | status) "${KIND}_$1" ;;
    shrink-synapse)
        # The lab Synapse slows down as tests fill it: at 6.6 GB (43,000 rooms, 64,000 users,
        # 24 November) a room took 1.5 s to create with nothing else going on, and up to 28 s
        # under the soak, where tests then timed out; after a reset 0.09 s. Reset once its
        # database is past SMALTINO_LAB_SYNAPSE_GB (default 2). Only for when nobody uses the lab.
        [ "$SERVER" = synapse ] || exec env LAB_SERVER=synapse "$0" shrink-synapse
        size=$(docker exec "$DB_CONTAINER" psql -U synapse -d synapse -Atc "select pg_database_size('synapse')" 2>/dev/null || echo 0)
        limit=$(( ${SMALTINO_LAB_SYNAPSE_GB:-2} * 1024 * 1024 * 1024 ))
        if [ "${size:-0}" -gt "$limit" ]; then
            echo "lab synapse: database at $(( size / 1024 / 1024 )) MB, reset"
            synapse_reset >/dev/null
        else
            echo "lab synapse: database at $(( ${size:-0} / 1024 / 1024 )) MB"
        fi
        ;;
    update-synapse)
        # (Its port and address are the lab Synapse's only when it is the server asked about.)
        [ "$SERVER" = synapse ] || exec env LAB_SERVER=synapse "$0" update-synapse
        synapse_update
        ;;
    url | mail | issues)
        # Plain issues just lists known bugs. When a runner supplies
        # its URL, check the current listener even for that last lookup.
        if [[ $KIND == asaroton && ( $1 != issues || $checked_url == true ) ]] && p=$(asaroton_pid); then
            asaroton_check_endpoint "$p" || exit 1
        fi
        case "$1" in
            url) echo "$URL" ;;
            issues) echo "$ISSUES" ;;
            mail) if [[ $KIND == asaroton ]]; then echo "$MAIL"; fi ;;
        esac
        ;;
    restart-server)
        [ "$KIND" = asaroton ] || { echo "only a lab asaroton has an SFU of its own" >&2; exit 2; }
        asaroton_restart_server "${2:-stop}" "${3:-0}"
        ;;
    egress-check)
        # A pusher with a public https gateway, and a message pushed for: the server's log
        # says that the connection to it was refused (scripts/lab-egress-check.py), by the
        # guard of scripts/lab-noegress.c in an asaroton, by the network that leads nowhere
        # under Synapse.
        if [ "$KIND" = synapse ]; then
            synapse_running || { echo "the lab Synapse is not running" >&2; exit 1; }
            synapse_inside || { echo "the lab Synapse can reach the internet (started before it was kept off it): restart it" >&2; exit 1; }
            exec python3 scripts/lab-egress-check.py "$URL" --docker "$CONTAINER"
        fi
        p=$(asaroton_pid) || { echo "the lab server $SERVER is not running" >&2; exit 1; }
        asaroton_check_endpoint "$p" || exit 1
        noegress_loaded "$p" || { echo "the lab server $SERVER runs without its guard (started before it was there): restart it" >&2; exit 1; }
        exec python3 scripts/lab-egress-check.py "$URL" "$LAB/$SERVER.log" "$p"
        ;;
    user)
        [ -n "${2:-}" ] || { echo "usage: $0 user NAME [PASSWORD]" >&2; exit 2; }
        "${KIND}_start" >/dev/null
        register "$2" "${3:-}"
        ;;
    *) echo "usage: [LAB_SERVER=asaroton|synapse|restarts|next|trial] $0 start|stop|reset|status|url|issues|mail|user NAME [PASSWORD]|update-synapse|shrink-synapse|restart-server [stop|kill] [SECONDS]|egress-check" >&2; exit 2 ;;
esac
