#!/usr/bin/env bash
# Check the lab's port selection without contacting or signalling any server.
set -euo pipefail
tmp=$(mktemp -d)
tmp=$(cd "$tmp" && pwd -P)
trap 'rm -rf -- "$tmp"' EXIT
trap 'echo "Port check failed on line $LINENO" >&2' ERR
mkdir "$tmp"/{.lab,bin,scripts}
cp "$(dirname "$0")"/{lab,fuzz}.sh "$tmp/scripts/"
cd "$tmp"
for tool in dirname cat awk; do ln -s "$(command -v "$tool")" "bin/$tool"; done
printf '#!/bin/sh\nexit 0\n' > scripts/at-work.sh
chmod +x scripts/at-work.sh
# Keep the fixture independent of the database and service manager.
: > scripts/lab-pg.sh
: > scripts/lab-unit.sh
printf 'NOEGRESS=unused\nnoegress_loaded() { exit 96; }\n' > scripts/lab-noegress.sh
# Only a probe of the dummy PID succeeds. Stop at the first restart signal.
cat > stub <<'STUB'
kill() {
    case "$*" in
        '-0 99999999') return 0 ;;
        '-0 '*) return 1 ;;
        '-TERM 99999999') exit 97 ;;
        *) exit 98 ;;
    esac
}
STUB

check() {
    local rc=0 prefix=()
    if [[ $# == 4 ]]; then prefix=(--proxy-url "$4"); fi
    if [[ $# == 5 ]]; then prefix=("$5" "$4"); fi
    env -i PATH="$PWD/bin" BASH_ENV="$PWD/stub" LAB_SERVER="$server" LAB_PORT="$override" \
        ASAROTON_BIN="$PWD/unused" /bin/bash scripts/lab.sh "${prefix[@]}" "$1" >out 2>err || rc=$?
    if [[ $rc != "$2" ]]; then
        echo "$server $1 returned $rc, expected $2" >&2
        cat err >&2
        exit 1
    fi
    if [[ $rc == 1 ]]; then
        [[ ! -s out ]]
        grep -Fq "$server" err
        grep -Eq 'port|listener' err
    else
        [[ $(cat out) == "${3:-}" && ! -s err ]]
    fi
}

override=
server=asaroton
echo 99999999 > .lab/asaroton.pid
check url 0 http://localhost:38008
server=synapse
check url 0 http://localhost:38009
check mail 0 '' http://localhost:38009
check mail 1 '' http://localhost:38008
for server in restarts next trial; do
    case "$server" in
        restarts) default=38308 ;;
        next) default=36008 ;;
        trial) default=35008 ;;
    esac
    config=.lab/$server.toml
    for override in '' 17001; do
        port=${override:-$default}
        url=http://localhost:$port
        rm -f ".lab/$server.pid" "$config"
        check url 0 "$url"
        check mail 1 '' http://localhost:19001
        echo 99999998 > ".lab/$server.pid"
        check url 0 "$url"
        echo 99999999 > ".lab/$server.pid"
        for bind in missing 'bind = "127.0.0.1:19001"' 'bind = "127.0.0.1:bad"' '# not a bind'; do
            if [[ $bind != missing ]]; then
                printf '[listeners.client]\n%s\n[listeners.federation]\nbind = "127.0.0.1:%s"\n' "$bind" "$port" > "$config"
            fi
            for action in url mail status start restart-server egress-check; do check "$action" 1; done
            # Plain issues is metadata. Runners also ask whether the
            # lab can still serve the URL they previously selected.
            check issues 0 ''
            check issues 1 '' "$url" --expect-url
            check restart-server 1 '' "$url" --expect-url
        done
        # A second client section, duplicate bind or stale advertised URL is ambiguous.
        printf '[listeners.client]\nbind = "127.0.0.1:%s"\n' "$port" > "$config"
        check url 0 "$url"
        echo 'bind = "127.0.0.1:19001"' >> "$config"
        check url 1
        for extra in '[listeners.client]' 'public_base_url = "http://localhost:19001"'; do
            printf '%s\n[listeners.client]\nbind = "127.0.0.1:%s"\n' "$extra" "$port" > "$config"
            check url 1
        done
        cat > "$config" <<EOF
public_base_url = "$url"
[listeners.client]
bind = "127.0.0.1:$port"
[listeners.federation]
bind = "127.0.0.1:19001"
EOF
        check url 0 "$url"
        check status 0 "asaroton running (pid 99999999) on $url"
        check start 0 "already running (pid 99999999) on $url"
        check restart-server 97
        check egress-check 96
        # A proxy can outlive a change of port. Even a consistent PID
        # and listener here do not make that proxy's old URL current.
        check restart-server 1 '' http://localhost:19001
        check mail 1 '' http://localhost:19001
        check restart-server 97 '' "$url"
        mail="$PWD/.lab/mail"
        if [[ $server == restarts ]]; then mail+=-restarts; fi
        check mail 0 "$mail" "$url"
        # Direct runners keep the URL they passed to the test.
        check restart-server 1 '' http://localhost:19001 --expect-url
        check restart-server 97 '' "$url" --expect-url
        check issues 0 '' "$url" --expect-url
        check mail 0 "$mail" "$url" --expect-url
        check issues 1 '' http://localhost:19001 --expect-url
        check mail 1 '' http://localhost:19001 --expect-url
    done
done

# Fuzzing keeps going after individual rounds fail. A refused lab, however,
# must stop it before it starts a client or tries to use another endpoint.
mkdir web
for tool in mkdir seq date grep head rm; do ln -s "$(command -v "$tool")" "bin/$tool"; done
cat > scripts/lab.sh <<'STUB'
#!/bin/sh
echo "$1" >> calls
case "$1" in
    url) echo http://localhost:19001; exit "$URL_STATUS" ;;
    start) exit "$START_STATUS" ;;
    *) exit 99 ;;
esac
STUB
cat > bin/pnpm <<'STUB'
#!/bin/sh
echo "$SMALTINO_LAB_URL" >> ../calls
echo "seed 1"
STUB
chmod +x scripts/lab.sh bin/pnpm

check_fuzz() {
    local rc=0
    : > calls
    env -i PATH="$PWD/bin" SMALTINO_SOAK=1 URL_STATUS="$1" START_STATUS="$2" \
        /bin/bash scripts/fuzz.sh web 1 >out 2>err || rc=$?
    if [[ $rc != "$3" || $(cat calls) != "$4" ]]; then
        echo "fuzz returned $rc, expected $3. Calls:" >&2
        cat calls err >&2
        exit 1
    fi
}
check_fuzz 16 0 16 url
check_fuzz 0 17 17 $'url\nstart'
check_fuzz 0 0 0 $'url\nstart\nhttp://localhost:19001'
