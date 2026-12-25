#!/usr/bin/env bash
# A third lab server, for signing in the way matrix.org has it: a Synapse that leaves
# accounts and sign-ins to an authentication service beside it (MAS, OAuth 2.0). On ports
# of its own, so that the two labs of scripts/lab.sh and everything tested against them
# stay as they are. It keeps nothing: every start is a new server.
#
# Beside it a second homeserver that does it the older way ("single sign-on"): it keeps
# its own sessions and sends the browser to the same authentication service only to learn
# who someone is.
#
#   scripts/lab-mas.sh start|stop|status|url|auth-url|sso-url
#   scripts/lab-mas.sh user NAME PASSWORD      makes an account, as the service's own tool does
#   scripts/lab-mas.sh egress-check            shows that the running lab pushes to nothing
#                                              off this machine (see below)
#
# None of it reaches anything off this machine, as with the labs of scripts/lab.sh, so that a
# pusher that names a public push gateway gets nothing sent: the two homeservers, the service
# and their database are on a Docker network of their own that leads nowhere (an internal one,
# with no route off it), where they reach each other and nothing else. Docker publishes no
# port of a container on such a network, so a door beside them, on that network and on the
# lab's ordinary one, takes the three ports and joins each connection to one with the server
# behind it (scripts/lab-synapse-door.py); that is all it does.
set -euo pipefail
cd "$(dirname "$0")/.."

PORT="${LAB_MAS_PORT:-38010}"          # the homeserver
AUTH_PORT="${LAB_MAS_AUTH_PORT:-38011}" # the authentication service, where the browser goes
SSO_PORT="${LAB_SSO_PORT:-38012}"       # the homeserver with the older single sign-on
URL="http://localhost:$PORT"
SSO_URL="http://localhost:$SSO_PORT"
AUTH_URL="http://localhost:$AUTH_PORT"
# (Its real path: started from a worktree, whose .lab is a link to the main checkout's, the
# containers name no folder that goes when the worktree does.)
DIR="$(realpath -m .lab)/mas"
NETWORK=smaltino-lab
# The network that leads nowhere, and the door to it (see above).
INSIDE=smaltino-lab-mas-inside
DOOR=smaltino-lab-mas-door
DB=smaltino-lab-mas-db
MAS=smaltino-lab-mas
SYNAPSE=smaltino-lab-mas-synapse
SSO=smaltino-lab-sso-synapse
# What the older homeserver is known by at the authentication service.
SSO_CLIENT=0000000000000000000SYNAPSE
SYNAPSE_IMAGE="${SYNAPSE_IMAGE:-ghcr.io/element-hq/synapse:latest}"
MAS_IMAGE="${MAS_IMAGE:-ghcr.io/element-hq/matrix-authentication-service:latest}"
DB_IMAGE="${SYNAPSE_DB_IMAGE:-postgres:16-alpine}"
# Known to both: how the homeserver and the service tell each other from anyone else.
# The lab is reachable from this machine only and holds nothing.
SHARED=smaltino-lab-shared-secret

# Who Synapse runs as inside its container, so that what it writes into the lab's folders
# stays the user's own: the user's own ids under Docker run by root; root under rootless
# Docker, whose root is the user who runs it.
container_id() {
    if docker info -f '{{.SecurityOptions}}' 2>/dev/null | grep -q rootless; then echo 0; else id "$1"; fi
}

running() { [ "$(docker inspect -f '{{.State.Running}}' "$1" 2>/dev/null)" = true ]; }
stop() { docker rm -f "$DOOR" "$SSO" "$SYNAPSE" "$MAS" "$DB" >/dev/null 2>&1 || true; }

networks() {
    docker network inspect "$NETWORK" >/dev/null 2>&1 || docker network create "$NETWORK" >/dev/null
    docker network inspect "$INSIDE" >/dev/null 2>&1 || docker network create --internal "$INSIDE" >/dev/null
    [ "$(docker network inspect -f '{{.Internal}}' "$INSIDE")" = true ] || {
        echo "the Docker network $INSIDE leads off this machine (not --internal): remove it, and start the lab again" >&2
        exit 1
    }
}

# Whether the servers and their database are on the network that leads nowhere, and on that
# alone. (A lab started before they were, on the lab's own network with ports of their own,
# reaches anything.)
inside() {
    [ "$(docker network inspect -f '{{.Internal}}' "$INSIDE" 2>/dev/null)" = true ] || return 1
    local container
    for container in "$DB" "$MAS" "$SYNAPSE" "$SSO"; do
        [ "$(docker inspect -f '{{range $name, $_ := .NetworkSettings.Networks}}{{$name}} {{end}}' "$container" 2>/dev/null)" = "$INSIDE " ] || return 1
    done
}

# The door: Synapse's image, which has the Python it needs, on the lab's network (for the
# ports) and on the one that leads nowhere. It goes to the three servers alone, each port to
# its own, and runs as nobody.
door_start() {
    docker rm -f "$DOOR" >/dev/null 2>&1 || true
    docker run -d --rm --name "$DOOR" --network "$NETWORK" --network "$INSIDE" \
        -p "127.0.0.1:$PORT:$PORT" -p "127.0.0.1:$AUTH_PORT:$AUTH_PORT" -p "127.0.0.1:$SSO_PORT:$SSO_PORT" \
        --user 65534:65534 --entrypoint python3 "$SYNAPSE_IMAGE" -c "$(cat scripts/lab-synapse-door.py)" \
        "$SYNAPSE" 8008 "$PORT" "$MAS" 8080 "$AUTH_PORT" "$SSO" 8008 "$SSO_PORT" >/dev/null
}

# Whether the lab is there to be used: its servers, and the door to them where it has one
# (one started before there was a door has ports of its own).
there() { running "$SYNAPSE" && running "$MAS" && { running "$DOOR" || ! inside; }; }

# Waits until the three answer, through the door.
all_up() {
    up "$AUTH_URL/.well-known/openid-configuration" || { echo "the authentication service did not come up:" >&2; docker logs --tail 20 "$MAS" >&2; docker logs --tail 5 "$DOOR" >&2; exit 1; }
    up "$URL/_matrix/client/versions" || { echo "the homeserver did not come up:" >&2; docker logs --tail 20 "$SYNAPSE" >&2; exit 1; }
    up "$SSO_URL/_matrix/client/versions" || { echo "the homeserver with single sign-on did not come up:" >&2; docker logs --tail 20 "$SSO" >&2; exit 1; }
}

up() { # URL of something that answers 200 when the server is there
    for _ in $(seq 300); do
        [ "$(curl -s -o /dev/null -w '%{http_code}' "$1" 2>/dev/null)" = 200 ] && return 0
        sleep 0.2
    done
    return 1
}

start() {
    if running "$SYNAPSE" && running "$MAS"; then
        if ! inside; then
            # (Not restarted here: that would cut off whoever uses it now.)
            echo "the MAS lab was started before it was kept off the internet, and could push off this machine: restart it when nobody uses it ($0 stop, then start)" >&2
        elif ! running "$DOOR"; then
            networks
            door_start
            all_up
        fi
        echo "already running on $URL"
        return
    fi
    stop
    rm -rf "$DIR"
    mkdir -p "$DIR/synapse" "$DIR/mas" "$DIR/sso"
    local ids=(-e "UID=$(container_id -u)" -e "GID=$(container_id -g)")
    networks

    # One database server, a database for each of the two.
    docker run -d --name "$DB" --network "$INSIDE" --tmpfs /var/lib/postgresql/data \
        -e POSTGRES_USER=lab -e POSTGRES_PASSWORD=lab -e POSTGRES_DB=synapse \
        -e POSTGRES_INITDB_ARGS="--encoding=UTF8 --lc-collate=C --lc-ctype=C" \
        "$DB_IMAGE" -c fsync=off -c synchronous_commit=off -c full_page_writes=off >/dev/null
    for _ in $(seq 150); do
        docker exec "$DB" pg_isready -q -U lab -d synapse 2>/dev/null && break
        sleep 0.2
    done
    # (Ready is said once before the server restarts itself after setting up.)
    for _ in $(seq 50); do
        docker exec "$DB" psql -q -U lab -d synapse -c "CREATE DATABASE mas" >/dev/null 2>&1 && break
        sleep 0.2
    done
    docker exec "$DB" psql -q -U lab -d synapse -c "CREATE DATABASE sso ENCODING 'UTF8' LC_COLLATE 'C' LC_CTYPE 'C' TEMPLATE template0" >/dev/null

    # The authentication service: its own generated settings, with the lab's laid over.
    docker run --rm --network none "$MAS_IMAGE" config generate > "$DIR/mas/config.yaml" 2>/dev/null
    python3 - "$DIR/mas/config.yaml" <<PY
import sys, yaml
path = sys.argv[1]
config = yaml.safe_load(open(path))
config["http"]["public_base"] = "$AUTH_URL/"
config["http"]["issuer"] = "$AUTH_URL/"
config["database"]["uri"] = "postgresql://lab:lab@$DB/mas"
config["matrix"] = {"kind": "synapse", "homeserver": "mas.lab", "secret": "$SHARED", "endpoint": "http://$SYNAPSE:8008/"}
config["passwords"] = {"enabled": True, "minimum_complexity": 0, "schemes": [{"version": 1, "algorithm": "argon2id"}]}
# Apps register themselves, also ones that come back to an address on this machine.
config["policy"] = {"data": {"client_registration": {
    "allow_insecure_uris": True, "allow_host_mismatch": True, "allow_missing_contacts": True,
    "allow_missing_client_uri": True,
}}}
# The homeserver that signs in the older way is an app of this service like any other,
# known beforehand.
config["clients"] = [{
    "client_id": "$SSO_CLIENT", "client_auth_method": "client_secret_basic", "client_secret": "$SHARED",
    "redirect_uris": ["$SSO_URL/_synapse/client/oidc/callback"],
}]
config["account"] = {"password_registration_enabled": True, "password_registration_email_required": False}
# Tokens that last a minute, the shortest there is: a test can see one renewed.
config["experimental"] = {"access_token_ttl": 60}
# As at the homeservers, no limits: every test's browser comes from the door's one address, and
# of itself the service lets three new accounts an hour and a few sign-ins a minute through.
config["rate_limiting"] = {
    "login": {"per_ip": {"burst": 10000, "per_second": 10000}, "per_account": {"burst": 10000, "per_second": 10000}},
    "registration": {"burst": 10000, "per_second": 10000},
}
yaml.safe_dump(config, open(path, "w"), sort_keys=False)
PY
    docker run -d --name "$MAS" --network "$INSIDE" \
        -v "$DIR/mas/config.yaml:/config.yaml:ro" "$MAS_IMAGE" server --config /config.yaml >/dev/null

    # The homeserver, which asks the service who a token belongs to.
    docker run --rm --network none -v "$DIR/synapse:/data" "${ids[@]}" -e SYNAPSE_SERVER_NAME=mas.lab \
        -e SYNAPSE_REPORT_STATS=no "$SYNAPSE_IMAGE" generate >/dev/null 2>&1
    python3 - "$DIR/synapse/homeserver.yaml" <<'PY'
import re, sys
path = sys.argv[1]
text = open(path).read()
text, found = re.subn(r"(?m)^database:\n(?:[ \t]+.*\n|\n)*", "", text)
assert found == 1, "no database section in the generated homeserver.yaml"
open(path, "w").write(text)
PY
    cat >> "$DIR/synapse/homeserver.yaml" <<YAML

# --- smaltino lab: accounts and sign-ins are the authentication service's ---
database:
  name: psycopg2
  args: { user: lab, password: lab, dbname: synapse, host: $DB, cp_min: 2, cp_max: 10 }
public_baseurl: "$URL/"
suppress_key_server_warning: true
matrix_authentication_service:
  enabled: true
  endpoint: http://$MAS:8080/
  secret: "$SHARED"
rc_message: { per_second: 10000, burst_count: 10000 }
rc_login:
  address: { per_second: 10000, burst_count: 10000 }
  account: { per_second: 10000, burst_count: 10000 }
  failed_attempts: { per_second: 10000, burst_count: 10000 }
YAML
    docker run -d --name "$SYNAPSE" --network "$INSIDE" \
        -v "$DIR/synapse:/data" "${ids[@]}" "$SYNAPSE_IMAGE" >/dev/null

    # The other homeserver: sessions of its own, and the service only to say who someone is.
    docker run --rm --network none -v "$DIR/sso:/data" "${ids[@]}" -e SYNAPSE_SERVER_NAME=sso.lab \
        -e SYNAPSE_REPORT_STATS=no "$SYNAPSE_IMAGE" generate >/dev/null 2>&1
    python3 - "$DIR/sso/homeserver.yaml" <<'PY'
import re, sys
path = sys.argv[1]
text = open(path).read()
text, found = re.subn(r"(?m)^database:\n(?:[ \t]+.*\n|\n)*", "", text)
assert found == 1, "no database section in the generated homeserver.yaml"
open(path, "w").write(text)
PY
    cat >> "$DIR/sso/homeserver.yaml" <<YAML

# --- smaltino lab: single sign-on the older way, no passwords of its own ---
database:
  name: psycopg2
  args: { user: lab, password: lab, dbname: sso, host: $DB, cp_min: 2, cp_max: 10 }
public_baseurl: "$SSO_URL/"
suppress_key_server_warning: true
password_config: { enabled: false }
# The browser goes to the service at this machine's address; the homeserver itself
# reaches it beside it.
oidc_providers:
  - idp_id: lab
    idp_name: Lab accounts
    discover: false
    # The lab speaks plain HTTP on this machine, which no provider on the internet may.
    skip_verification: true
    issuer: "$AUTH_URL/"
    authorization_endpoint: "$AUTH_URL/authorize"
    token_endpoint: "http://$MAS:8080/oauth2/token"
    userinfo_endpoint: "http://$MAS:8080/oauth2/userinfo"
    jwks_uri: "http://$MAS:8080/oauth2/keys.json"
    client_id: "$SSO_CLIENT"
    client_secret: "$SHARED"
    scopes: ["openid"]
    user_profile_method: userinfo_endpoint
    # The name someone has at the service, where it says; else what it knows them by.
    user_mapping_provider:
      config:
        localpart_template: "{{ user.username or user.preferred_username or (user.sub | lower) }}"
rc_message: { per_second: 10000, burst_count: 10000 }
rc_login:
  address: { per_second: 10000, burst_count: 10000 }
  account: { per_second: 10000, burst_count: 10000 }
  failed_attempts: { per_second: 10000, burst_count: 10000 }
YAML
    docker run -d --name "$SSO" --network "$INSIDE" \
        -v "$DIR/sso:/data" "${ids[@]}" "$SYNAPSE_IMAGE" >/dev/null

    door_start
    all_up
    echo "homeserver on $URL, sign-in on $AUTH_URL, homeserver with single sign-on on $SSO_URL (behind $DOOR)"
}

user() { # NAME PASSWORD
    docker exec "$MAS" mas-cli --config /config.yaml manage register-user --yes --password "$2" "$1" >/dev/null
}

# An access token of a new account NAME at the service, issued by the service's own tool (it
# says it in its log line). Not signed in with a password: the service lets a few sign-ins
# from one address through in a short time, and all of the lab's come from the door's, so
# the browser tests that sign in right after the check were refused ("too many requests").
mas_token() {
    local said
    said=$(user "$1" "$1-secret" 2>&1) || { echo "$said" >&2; return 1; }
    said=$(docker exec "$MAS" mas-cli --config /config.yaml manage issue-compatibility-token "$1" 2>&1) \
        || { echo "$said" >&2; return 1; }
    grep -o 'Compatibility token issued: [^ ]*' <<<"$said" | cut -d' ' -f4 | grep . \
        || { echo "no token in what the service's tool said: $said" >&2; return 1; }
}

# An access token of a new account NAME at the homeserver with single sign-on, which has no
# passwords and makes accounts only for the service's: made with the homeserver's shared
# secret for registering (Synapse's admin API for it).
sso_token() {
    python3 - "$SSO_URL" "$DIR/sso/homeserver.yaml" "$1" <<'PY'
import hashlib, hmac, json, sys, urllib.request, yaml
url, config, name = sys.argv[1:]
secret = yaml.safe_load(open(config))["registration_shared_secret"]
endpoint = url + "/_synapse/admin/v1/register"
with urllib.request.urlopen(endpoint, timeout=30) as answer:
    nonce = json.load(answer)["nonce"]
password = name + "-secret"
mac = hmac.new(secret.encode(), "\0".join((nonce, name, password, "notadmin")).encode(), hashlib.sha1).hexdigest()
body = {"nonce": nonce, "username": name, "password": password, "admin": False, "mac": mac}
request = urllib.request.Request(endpoint, data=json.dumps(body).encode(), headers={"Content-Type": "application/json"})
with urllib.request.urlopen(request, timeout=30) as answer:
    print(json.load(answer)["access_token"])
PY
}

# As scripts/lab.sh egress-check does for the lab Synapse: on each homeserver a pusher with a
# public https gateway, and a message pushed for; its log must say that there was no route
# to the gateway (scripts/lab-egress-check.py). Accounts are not made by registering there,
# so the check is given two of each. The service and the database push nothing; that they
# are on the network that leads nowhere alone is checked with the rest.
egress_check() {
    running "$SYNAPSE" && running "$MAS" && running "$SSO" || { echo "the MAS lab is not running" >&2; exit 1; }
    inside || { echo "the MAS lab can reach the internet (started before it was kept off it): restart it ($0 stop, then start)" >&2; exit 1; }
    running "$DOOR" || { echo "the MAS lab's door is gone: $0 start opens it again" >&2; exit 1; }
    local run a b
    run="$(date +%s)$$"
    a=$(mas_token "egresscheck${run}a")
    b=$(mas_token "egresscheck${run}b")
    python3 scripts/lab-egress-check.py "$URL" --docker "$SYNAPSE" --tokens "$a" "$b"
    a=$(sso_token "egresscheck${run}a")
    b=$(sso_token "egresscheck${run}b")
    python3 scripts/lab-egress-check.py "$SSO_URL" --docker "$SSO" --tokens "$a" "$b"
    echo "egress check: the authentication service ($MAS) and the database ($DB) are on $INSIDE alone, which leads nowhere"
}

case "${1:-}" in
    start) start ;;
    stop) stop ;;
    status) if there; then echo "running on $URL, sign-in on $AUTH_URL"; else echo stopped; fi ;;
    url) echo "$URL" ;;
    auth-url) echo "$AUTH_URL" ;;
    sso-url) echo "$SSO_URL" ;;
    user)
        [ -n "${3:-}" ] || { echo "usage: $0 user NAME PASSWORD" >&2; exit 2; }
        user "$2" "$3"
        echo "@$2:mas.lab"
        ;;
    egress-check) egress_check ;;
    *) echo "usage: $0 start|stop|status|url|auth-url|sso-url|egress-check|user NAME PASSWORD" >&2; exit 2 ;;
esac
