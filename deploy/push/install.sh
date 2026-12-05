#!/usr/bin/env bash
# Installs the push gateway (crates/smaltino-push) on the server that is to run it, from the
# machine that holds the source and the Firebase service account's key. Run by a person
# whose ssh reaches the server as root: it says what it is about to do, and asks before
# the steps that touch the web server (nginx) and ask for a certificate.
#
#   deploy/push/install.sh            everything, in order; done steps are done again harmlessly
#   deploy/push/install.sh remove     takes the gateway and its site away again
#
# SMALTINO_PUSH_HOST selects the gateway SSH target, SMALTINO_PUSH_NAME the public hostname
# homeservers reach it by, which must already resolve to that server. SMALTINO_PUSH_KEY is the
# Firebase service account's key; SMALTINO_PUSH_BINARY a gateway built already, instead of
# building one here.
#
# For iPhones and iPads the gateway needs a key for Apple's push service (developer.apple.com,
# Keys, with "Apple Push Notifications service"): SMALTINO_PUSH_APNS_KEY is that key's file
# (the .p8), SMALTINO_PUSH_APNS_KEY_ID what Apple knows it by, SMALTINO_PUSH_APNS_TEAM_ID the
# developer team. Without them here, what the gateway has there already stays; with none
# there either, nothing goes to Apple's devices.
set -euo pipefail
cd "$(dirname "$0")/../.."

HOST="${SMALTINO_PUSH_HOST:?Set SMALTINO_PUSH_HOST to the gateway SSH target}"
NAME="${SMALTINO_PUSH_NAME:?Set SMALTINO_PUSH_NAME to the public push gateway hostname}"
KEY="${SMALTINO_PUSH_KEY:-$HOME/.config/smaltino/firebase-service-account.json}"
# Apple's: the key, and its two names, from where smaltino's other keys are kept unless said.
APNS_KEY="${SMALTINO_PUSH_APNS_KEY:-$HOME/.config/smaltino/apns-key.p8}"
APNS_KEY_ID="${SMALTINO_PUSH_APNS_KEY_ID:-$(sed -n 's/^KEY_ID=//p' "$HOME/.config/smaltino/apns" 2>/dev/null || true)}"
APNS_TEAM_ID="${SMALTINO_PUSH_APNS_TEAM_ID:-$(sed -n 's/^TEAM_ID=//p' "$HOME/.config/smaltino/app-store-connect" 2>/dev/null || true)}"
APNS_DROP_IN=/etc/systemd/system/smaltino-push.service.d/apns.conf
# The site is the one nginx already has for the name, whatever its file is called (a copy of
# what it was goes to /var/backups); without one, a new one in this file.
NEW_SITE="/etc/nginx/sites-available/$NAME.conf"
# Where the certificate authority's questions are answered from (certbot --webroot), unless
# the certificate's renewal names another folder.
ACME=/var/www/letsencrypt
STAMP=$(date +%Y-%m-%d-%H%M%S)
NOTIFY=/_matrix/push/v1/notify
VAPID=/_smaltino/push/vapid
PROBE='{"notification":{"event_id":"$probe","room_id":"!probe:example.org","devices":[{"app_id":"net.oele.smaltino","pushkey":"not-a-phone"}]}}'
# The same for Apple: a token as Apple's are written, of no device.
APNS_PROBE='{"notification":{"event_id":"$probe","room_id":"!probe:example.org","devices":[{"app_id":"net.oele.smaltino.ios","pushkey":"00000000000000000000000000000000000000000000000000000000000000ff"}]}}'

say() { printf '\n== %s\n' "$*"; }
ask() { local answer; read -r -p "$1 [y/N] " answer; [ "$answer" = y ] || [ "$answer" = Y ]; }
remote() { ssh "$HOST" "$@"; }

# The files of the sites nginx has that answer to the name, where they really are.
sites_for_name() {
    remote "grep -lE '^[[:space:]]*server_name[[:space:]]([^;]*[[:space:]])?${NAME//./\\.}[[:space:];]' \
        /etc/nginx/sites-enabled/* /etc/nginx/conf.d/*.conf 2>/dev/null | xargs -r readlink -f | sort -u" || true
}

# The folder of a certificate of certbot's that is valid and covers the name, by itself or as
# *.its.parent; nothing when there is none.
cert_for_name() {
    remote "certbot certificates 2>/dev/null" | awk -v name="$NAME" -v wild="*.${NAME#*.}" '
        /Certificate Name:/ { covers = 0 }
        /^ *(Domains|Identifiers):/ { for (i = 2; i <= NF; i++) if ($i == name || $i == wild) covers = 1 }
        /Expiry Date:.*INVALID/ { covers = 0 }
        /Certificate Path:/ && covers { sub(/\/[^\/]*$/, "", $3); print $3; exit }' || true
}

# The site as this script writes it, for the certificate in $live and the folder in $acme.
site_text() {
    echo "# Written by smaltino's deploy/push/install.sh, from deploy/push/push-site.conf."
    sed -e '/^#/d' -e "s|/etc/letsencrypt/live/push\\.example\\.org|$live|g" \
        -e "s|/var/www/letsencrypt|$acme|g" -e "s/push\\.example\\.org/$NAME/g" deploy/push/push-site.conf
}

# The site on stdin with a copy of its `location = /_matrix/push/v1/notify { … }` block after
# that block, for the address of the key for Web Push: the same proxying, the same headers.
# Fails when there is no such block.
with_vapid() {
    awk -v notify="$NOTIFY" -v vapid="$VAPID" '
        { print }
        !seen && $0 ~ ("^[ \t]*location[ \t]*=[ \t]*" notify "[ \t]*[{]") {
            seen = 1; inblock = 1
            match($0, /^[ \t]*/); indent = substr($0, 1, RLENGTH)
            copy = indent "# The key of the gateway for Web Push, which browsers ask for (smaltino).\n" indent "location = " vapid " {"
            next
        }
        inblock {
            copy = copy "\n" $0
            if ($0 ~ ("^" indent "}[ \t]*$")) { inblock = 0; print copy }
        }
        END { if (!seen || inblock) exit 3 }'
}

if [ "${1:-}" = remove ]; then
    sites=$(sites_for_name)
    ask "Remove the push gateway and nginx's site for $NAME (${sites:-there is none}) from $HOST?" || exit 1
    remote "systemctl disable --now smaltino-push 2>/dev/null; systemctl clean --what=state smaltino-push 2>/dev/null;
        rm -f /etc/systemd/system/smaltino-push.service /usr/local/bin/smaltino-push;
        rm -rf /etc/systemd/system/smaltino-push.service.d /etc/smaltino-push; systemctl daemon-reload"
    for site in $sites; do
        backup="/var/backups/nginx-${site##*/}.$STAMP"
        remote "cp -a '$site' '$backup' && for link in /etc/nginx/sites-enabled/*; do
            [ \"\$(readlink -f \"\$link\")\" = '$site' ] && rm -f \"\$link\"; done; rm -f '$site'"
        echo "The site $site is gone; what it was is in $backup."
    done
    remote "nginx -t -q && systemctl reload nginx"
    echo "Removed. The certificate for $NAME, if one was made, is still there: certbot delete --cert-name $NAME"
    exit 0
fi

say "Checks"
remote true || { echo "ssh $HOST does not work from this shell" >&2; exit 1; }
# Without the key here, the one the gateway has there already stays.
if [ ! -s "$KEY" ]; then
    remote "test -s /etc/smaltino-push/service-account.json" \
        || { echo "no service account key at $KEY, nor one in $HOST:/etc/smaltino-push" >&2; exit 1; }
    KEY=
    echo "The service account's key: the one in $HOST:/etc/smaltino-push already"
fi
# Apple's key: the one here with its two names, else what the gateway has there, else none.
if [ -s "$APNS_KEY" ] && [ -r "$APNS_KEY" ]; then
    [ -n "$APNS_KEY_ID" ] && [ -n "$APNS_TEAM_ID" ] || {
        echo "a key for Apple's push service is at $APNS_KEY, but not what Apple knows it by: set SMALTINO_PUSH_APNS_KEY_ID and SMALTINO_PUSH_APNS_TEAM_ID" >&2
        exit 1
    }
    case "$APNS_KEY_ID$APNS_TEAM_ID" in
        *[!A-Za-z0-9]*) echo "the key's ID and the team's are letters and digits only" >&2; exit 1 ;;
    esac
    apple=new
    echo "Apple's push service: the key at $APNS_KEY (ID $APNS_KEY_ID, team $APNS_TEAM_ID)"
elif remote "test -s /etc/smaltino-push/apns-key.p8 && test -s '$APNS_DROP_IN'"; then
    apple=kept
    echo "Apple's push service: the key in $HOST:/etc/smaltino-push already"
else
    apple=
    echo "Apple's push service: no key here ($APNS_KEY) or there, so nothing goes to iPhones and iPads"
fi
echo "ssh to $HOST works; $NAME resolves to $(getent hosts "$NAME" | awk '{print $1}' | head -1)"

say "1. Building the gateway"
if [ -n "${SMALTINO_PUSH_BINARY:-}" ]; then
    # Built already, by whoever builds smaltino on this machine (another user than the one whose
    # ssh reaches the server, here).
    binary=$SMALTINO_PUSH_BINARY
    [ -x "$binary" ] || { echo "no gateway at $binary" >&2; exit 1; }
    echo "built already: $binary ($(date -r "$binary" '+%Y-%m-%d %H:%M'))"
else
    cargo build --release -p smaltino-push
    binary=target/release/smaltino-push
fi
sync "$binary"

say "2. Binary to $HOST:/usr/local/bin/smaltino-push"
scp -q "$binary" "$HOST:/usr/local/bin/smaltino-push.new"
here=$(sha256sum < "$binary" | cut -d' ' -f1)
there=$(remote "sha256sum < /usr/local/bin/smaltino-push.new | cut -d' ' -f1")
[ "$here" = "$there" ] || { echo "the copy differs from the original; nothing was installed" >&2; exit 1; }
remote "chmod 755 /usr/local/bin/smaltino-push.new && mv /usr/local/bin/smaltino-push.new /usr/local/bin/smaltino-push"

say "3. The service account's key to /etc/smaltino-push (root only)"
remote "install -d -m 700 /etc/smaltino-push && touch /etc/smaltino-push/service-account.json && chmod 600 /etc/smaltino-push/service-account.json"
[ -z "$KEY" ] || scp -q "$KEY" "$HOST:/etc/smaltino-push/service-account.json"
remote "chmod 600 /etc/smaltino-push/service-account.json && chown root:root /etc/smaltino-push/service-account.json"

if [ "$apple" = new ]; then
    echo "And the key for Apple's push service, beside it, with what Apple knows it by for the service."
    remote "touch /etc/smaltino-push/apns-key.p8 && chmod 600 /etc/smaltino-push/apns-key.p8"
    scp -q "$APNS_KEY" "$HOST:/etc/smaltino-push/apns-key.p8"
    remote "chmod 600 /etc/smaltino-push/apns-key.p8 && chown root:root /etc/smaltino-push/apns-key.p8 && install -d -m 755 '${APNS_DROP_IN%/*}'"
    sed -e "s/=KEY_ID\$/=$APNS_KEY_ID/" -e "s/=TEAM_ID\$/=$APNS_TEAM_ID/" deploy/push/apns.conf | remote "cat > '$APNS_DROP_IN' && chmod 644 '$APNS_DROP_IN'"
fi

say "4. The service"
scp -q deploy/push/smaltino-push.service "$HOST:/etc/systemd/system/smaltino-push.service"
remote "systemctl daemon-reload && systemctl enable -q smaltino-push && systemctl restart smaltino-push && sleep 2 && systemctl is-active smaltino-push"
echo "Asking it, on the server itself, to wake a phone that does not exist:"
answer=$(remote "curl -s -m 20 -X POST -H 'content-type: application/json' -d '$PROBE' http://127.0.0.1:8468$NOTIFY")
echo "  $answer"
case "$answer" in
    *rejected*not-a-phone*) echo "  Right: Google took the key, and Firebase refused the made-up phone." ;;
    *) echo "That is not the answer of a working gateway. Its log: ssh $HOST journalctl -u smaltino-push -n 30" >&2; exit 1 ;;
esac
if [ -n "$apple" ]; then
    echo "And an iPhone that does not exist:"
    answer=$(remote "curl -s -m 20 -X POST -H 'content-type: application/json' -d '$APNS_PROBE' http://127.0.0.1:8468$NOTIFY")
    echo "  $answer"
    # A gateway that was given no key for Apple rejects the made-up iPhone as well, as an
    # app that is not its own: so its log has to say that it was Apple who refused.
    case "$answer" in
        *rejected*00000000ff*)
            if remote "journalctl -u smaltino-push --since '-2 min' --no-pager 2>/dev/null | grep -q 'Apple no longer knows this device'"; then
                echo "  Right: Apple took the gateway's key, and refused the made-up iPhone."
            else
                echo "The gateway rejected it without asking Apple: it does not have Apple's key (see $APNS_DROP_IN on $HOST). Its log: ssh $HOST journalctl -u smaltino-push -n 30" >&2
                exit 1
            fi ;;
        *) echo "That is not the answer of a gateway Apple knows. Its log: ssh $HOST journalctl -u smaltino-push -n 30" >&2; exit 1 ;;
    esac
fi
echo "Its key for Web Push (made the first time, kept in /var/lib/private/smaltino-push):"
answer=$(remote "curl -s -m 20 http://127.0.0.1:8468$VAPID")
echo "  $answer"
case "$answer" in
    *'"key":"B'*) ;;
    *) echo "The gateway has no key for Web Push. Its log: ssh $HOST journalctl -u smaltino-push -n 30" >&2; exit 1 ;;
esac

say "5. The web server"
remote "command -v nginx >/dev/null" || { echo "no nginx on $HOST" >&2; exit 1; }
sites=$(sites_for_name)
if [ "$(printf '%s' "$sites" | grep -c .)" -gt 1 ]; then
    printf 'More than one of nginx'"'"'s sites answers to %s; keep one, then run this again:\n%s\n' "$NAME" "$sites" >&2
    exit 1
fi
site=${sites:-$NEW_SITE}
live=$(cert_for_name)
acme=$ACME
authenticator=
if [ -n "$live" ]; then
    renewal=$(remote "cat '/etc/letsencrypt/renewal/${live##*/}.conf' 2>/dev/null" || true)
    authenticator=$(sed -n -E 's/^authenticator *= *//p' <<<"$renewal")
    if [ "$authenticator" = webroot ]; then
        given=$(sed -n -E "s/^${NAME//./\\.} *= *//p" <<<"$renewal" | head -1)
        [ -n "$given" ] || given=$(sed -n -E 's/^webroot_path *= *([^,]*).*/\1/p' <<<"$renewal" | head -1)
        acme=${given:-$ACME}
    fi
fi

echo "nginx's site for $NAME now: ${sites:-none}"
if [ -n "$live" ]; then echo "Its certificate: $live, renewed by certbot through ${authenticator:-what it does not say}"
else echo "Its certificate: none of certbot's yet"; fi

if [ -n "$sites" ]; then
    # A site that is there is the host's own: how it listens (a host may end TLS elsewhere,
    # in nginx's stream module, and hand its sites plain HTTP on another port), what it logs
    # and how it proxies stay as they are. Only what is missing is added: a copy of its block
    # for the notifications, for the address of the key for Web Push.
    current=$(remote "cat '$site'")
    if grep -Eq "location[[:space:]]*=[[:space:]]*${VAPID}[[:space:]]*[{]" <<<"$current"; then
        echo "It passes $VAPID on already: nothing to change."
        new=
    else
        new=$(with_vapid <<<"$current") || {
            echo "$site has no 'location = $NOTIFY { … }' block to copy for $VAPID: add one by hand as that one is, then run this again" >&2
            exit 1
        }
        echo
        echo "Next: $VAPID added to $site, as $NOTIFY is passed on there (what the site was"
        echo "goes to /var/backups); nginx checked (nginx -t), reloaded, and asked for it."
        echo
        echo "The site's changes:"
        diff -u <(printf '%s\n' "$current") <(printf '%s\n' "$new") | tail -n +3 || true
    fi
    if [ "$authenticator" = apache ]; then
        echo "Note: the certificate is still renewed by way of Apache. Switch its renewal to the way this host answers the certificate authority (certbot reconfigure)."
    fi
else
    echo
    echo "Next: a new site, $site (deploy/push/push-site.conf):"
    echo "  https://$NAME$NOTIFY and"
    echo "  https://$NAME$VAPID passed on to the gateway, 404 for everything else, and"
    echo "  plain HTTP sent to HTTPS but for the certificate authority's questions, answered from $acme;"
    echo "  it listens on port 443 itself: on a host where something else holds that port, write"
    echo "  the site by hand the way the host's others are, then run this again."
    if [ -z "$live" ]; then
        echo "- a certificate for $NAME from Let's Encrypt (certbot certonly --webroot), with nginx"
        echo "  reloaded at each renewal;"
    fi
    echo "- nginx checked (nginx -t), reloaded, and asked for the site."
fi
if [ -n "$sites" ] && [ -z "$new" ]; then
    :
else
    ask "Go on?" || { echo "Stopped before the web server. The gateway runs, reachable only on the server itself."; exit 0; }

    backup=
    if [ -n "$sites" ]; then
        backup="/var/backups/nginx-${site##*/}.$STAMP"
        remote "cp -a '$site' '$backup'"
    fi
    # Puts what comes in as the site and has nginx take it. `nginx -t` does not see all that a
    # reload can fail on (a port that the running nginx holds otherwise), and `systemctl
    # reload` says nothing of it: so what the site serves is asked for, on the server itself,
    # at $1, and has to contain $2. Otherwise the site is put back as it was before this script
    # ran, and nginx reloaded with that.
    put_site() {
        local url=$1 wanted=$2
        remote "cat > '$site'"
        [ -n "$sites" ] || remote "ln -sfn '$site' '/etc/nginx/sites-enabled/${site##*/}'"
        if remote "nginx -t -q" && remote "systemctl reload nginx" \
            && remote "sleep 2; curl -s -m 10 '$url'" | grep -qF -- "$wanted"; then
            return 0
        fi
        if [ -n "$backup" ]; then remote "cp -a '$backup' '$site'"
        else remote "rm -f '/etc/nginx/sites-enabled/${site##*/}' '$site'"; fi
        remote "nginx -t -q && systemctl reload nginx" || true
        echo "nginx did not take the site, or did not serve it (see /var/log/nginx/error.log on $HOST); it is back as it was." >&2
        exit 1
    }
    if [ -n "$sites" ]; then
        printf '%s\n' "$new" | put_site "https://$NAME$VAPID" '"key":"B'
    else
        remote "install -d -m 755 '$acme/.well-known/acme-challenge'"
        if [ -z "$live" ]; then
            remote "command -v certbot >/dev/null" || { echo "no certbot on $HOST: get a certificate for $NAME the way the other sites do, then run this again" >&2; exit 1; }
            # For the certificate authority's question the name has to be answered on port 80.
            remote "echo smaltino-push > '$acme/.well-known/acme-challenge/smaltino-push-probe'"
            put_site "http://$NAME/.well-known/acme-challenge/smaltino-push-probe" smaltino-push <<SITE80
server {
    listen 80;
    server_name $NAME;
    location /.well-known/acme-challenge/ {
        root $acme;
    }
}
SITE80
            remote "rm -f '$acme/.well-known/acme-challenge/smaltino-push-probe'"
            ssh -t "$HOST" "certbot certonly --webroot -w '$acme' -d '$NAME' --deploy-hook 'systemctl reload nginx'"
            live=$(cert_for_name)
            [ -n "$live" ] || { echo "certbot has no certificate for $NAME after all" >&2; exit 1; }
        fi
        site_text | put_site "https://$NAME$VAPID" '"key":"B'
    fi
fi

say "6. From outside"
answer=$(curl -s -m 30 -X POST -H 'content-type: application/json' -d "$PROBE" "https://$NAME$NOTIFY")
echo "  POST https://$NAME$NOTIFY -> $answer"
key=$(curl -s -m 30 -D - "https://$NAME$VAPID")
echo "  GET  https://$NAME$VAPID -> $(printf '%s' "$key" | tail -1)"
other=$(curl -s -m 30 -o /dev/null -w '%{http_code}' "https://$NAME/")
echo "  GET  https://$NAME/ -> $other"
case "$answer" in
    *rejected*not-a-phone*) ;;
    *) echo "The gateway does not answer from outside as it does on the server." >&2; exit 1 ;;
esac
# A browser asks from smaltino's own site: the answer has to say any site may read it.
case "$key" in
    *[Aa]ccess-[Cc]ontrol-[Aa]llow-[Oo]rigin:\ \**'"key":"B'*) ;;
    *) echo "The gateway's key for Web Push is not there from outside, or not for other sites." >&2; exit 1 ;;
esac
[ "$other" = 404 ] || { echo "Another address than the gateway's should answer 404, not $other." >&2; exit 1; }
printf '\nDone: the gateway is at https://%s%s\n' "$NAME" "$NOTIFY"
