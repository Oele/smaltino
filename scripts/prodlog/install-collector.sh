#!/bin/sh
# Run once as root on a homeserver host whose request log the morning check should read.
# Installs the read-only collector (collect.py) and allows the check's key to run that, and
# only that. Run it again to update the collector, the key or the logs.
#
#   install-collector.sh /path/to/collect.py 'ssh-ed25519 AAAA… smaltino-prodlog' LOG [LOG…]
#   install-collector.sh /path/to/collect.py 'ssh-ed25519 AAAA… smaltino-prodlog' --asaroton-journal
#
# LOG: the access log(s) of the Matrix site (the access_log of its server block); the
# rotated copies next to them are found by the collector. See docs/PRODLOG.md.
set -eu
if [ "$#" -lt 3 ]; then
    echo "usage: $0 COLLECT.PY 'ssh-ed25519 AAAA… smaltino-prodlog' {--asaroton-journal | LOG [LOG…]}" >&2
    exit 2
fi
if [ "$(id -u)" -ne 0 ]; then
    echo "run this as root" >&2
    exit 2
fi
SRC=$1
KEY=$2
shift 2

# One line, an ed25519 public key, with the comment the old line is found by.
case "$KEY" in
    "ssh-ed25519 "*" smaltino-prodlog") ;;
    *) echo "the key must be one 'ssh-ed25519 … smaltino-prodlog' line" >&2; exit 2 ;;
esac
if [ "$(printf '%s' "$KEY" | wc -l)" -ne 0 ] || [ "$(printf '%s' "$KEY" | wc -w)" -ne 3 ]; then
    echo "the key must be one 'ssh-ed25519 … smaltino-prodlog' line" >&2
    exit 2
fi

# Choose one source per host to avoid counting the same request twice.
if [ "$1" = "--asaroton-journal" ]; then
    if [ "$#" -ne 1 ]; then
        echo "--asaroton-journal takes no log paths" >&2
        exit 2
    fi
    CONFIG='{"source":"asaroton-journal"}'
else
    LOGS=""
    for LOG in "$@"; do
        case "$LOG" in
            /*) ;;
            *) echo "$LOG: give the absolute path" >&2; exit 2 ;;
        esac
        case "$LOG" in
            *[!A-Za-z0-9._/-]*) echo "$LOG: only letters, digits and . _ / - please" >&2; exit 2 ;;
        esac
        [ -f "$LOG" ] || echo "note: $LOG does not exist (yet)" >&2
        LOGS="$LOGS${LOGS:+, }\"$LOG\""
    done
    CONFIG="{\"logs\": [$LOGS]}"
fi

/usr/bin/python3 -c 'import ast, sys; ast.parse(open(sys.argv[1]).read())' "$SRC"
install -m 0755 -o root -g root "$SRC" /usr/local/sbin/smaltino-log-collect
printf '%s\n' "$CONFIG" > /etc/smaltino-log-collect.json.new
chown root:root /etc/smaltino-log-collect.json.new
chmod 0644 /etc/smaltino-log-collect.json.new
mv /etc/smaltino-log-collect.json.new /etc/smaltino-log-collect.json

mkdir -p /root/.ssh && chmod 700 /root/.ssh
touch /root/.ssh/authorized_keys && chmod 600 /root/.ssh/authorized_keys
grep -v ' smaltino-prodlog$' /root/.ssh/authorized_keys > /root/.ssh/authorized_keys.new || true
echo "restrict,command=\"/usr/bin/python3 /usr/local/sbin/smaltino-log-collect\" $KEY" >> /root/.ssh/authorized_keys.new
chmod 600 /root/.ssh/authorized_keys.new && mv /root/.ssh/authorized_keys.new /root/.ssh/authorized_keys

# A first run over the last hour, to show that the logs are found and read.
SSH_ORIGINAL_COMMAND=1 /usr/bin/python3 /usr/local/sbin/smaltino-log-collect |
    /usr/bin/python3 -c 'import json, sys; log = json.load(sys.stdin)["log"]; print("last hour:", json.dumps(log))'
echo "installed; the key can only run /usr/local/sbin/smaltino-log-collect"
