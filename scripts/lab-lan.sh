#!/usr/bin/env bash
# Opens the lab servers here to a device on the test network (a real iPhone, which cannot
# use the ssh tunnels that bring them to a simulator on the Mac): scripts/ios-device.sh
# runs it for the time of a run.
#
#   scripts/lab-lan.sh start DIR ADDRESS PORT...   serves each lab PORT here (127.0.0.1)
#                                                  at ADDRESS:PORT as well, until `stop`
#   scripts/lab-lan.sh stop DIR
#
# The lab servers listen on 127.0.0.1 alone, and say of themselves that they are at
# http://localhost:PORT (their public_base_url; Synapse's public_baseurl), in what they
# answer: the client's discovery (.well-known/matrix/client) and the SFU's addresses for
# calls among it. A device that followed that would knock at itself. So this is a small
# nginx of our own (not the system's: its own configuration, files and process, as this
# user), a reverse proxy that puts ADDRESS:PORT in place of localhost:PORT in what goes
# through it, and lets WebSockets (the SFU's signalling) and long polls (sync) through.
# The SFU's media needs nothing of this: its UDP ports listen on every address here.
# Ports that are no homeserver (the lab proxy's) go through the same way: there is
# nothing of theirs to put in place.
#
# What the device sends goes to DIR/access.log, which says from where: the first sign of
# a phone that is not on the test network is that nothing of it is there.
set -euo pipefail
command=${1:-}
dir=${2:-}
[ -n "$dir" ] || { sed -n '2,8p' "$0" >&2; exit 2; }
case "$command" in
    start)
        address=${3:?address}
        shift 3
        [ $# -gt 0 ] || { echo "lab-lan: no ports" >&2; exit 2; }
        mkdir -p "$dir/tmp"
        servers=
        for port in "$@"; do
            [[ "$port" =~ ^[0-9]+$ ]] || { echo "lab-lan: not a port: $port" >&2; exit 2; }
            servers+="
    server {
        listen $address:$port;
        set \$lab 'localhost:$port';
        set \$here '$address:$port';
        # What a client sends of calls (rtc/...: a token for the SFU, a delayed leave handed
        # on) names the SFU by the address it was given, ADDRESS:PORT, and the server
        # takes only its own (\"Not one of this server's SFUs\"): put back, through lan.js.
        # The SFU's signalling (a WebSocket, GET) goes on as everything else.
        location ~ /rtc/ {
            if (\$request_method = POST) { rewrite ^ /_lan_js\$uri last; }
            proxy_pass http://127.0.0.1:$port;
            proxy_http_version 1.1;
            proxy_set_header Host \$http_host;
            proxy_set_header Upgrade \$http_upgrade;
            proxy_set_header Connection \$connection_upgrade;
            proxy_set_header Accept-Encoding \"\";
            proxy_buffering off;
            proxy_read_timeout 1h;
            proxy_send_timeout 1h;
            sub_filter_types application/json text/plain;
            sub_filter_once off;
            sub_filter 'localhost:$port' '$address:$port';
        }
        location ^~ /_lan_js/ {
            internal;
            client_body_buffer_size 1m;
            client_body_in_single_buffer on;
            subrequest_output_buffer_size 1m;
            js_content lan.back;
        }
        location ^~ /_lan_up/ {
            internal;
            rewrite ^/_lan_up(/.*)\$ \$1 break;
            proxy_pass http://127.0.0.1:$port;
            proxy_http_version 1.1;
            proxy_set_header Host \$http_host;
            proxy_set_header Accept-Encoding \"\";
        }
        location / {
            proxy_pass http://127.0.0.1:$port;
            proxy_http_version 1.1;
            proxy_set_header Host \$http_host;
            proxy_set_header Upgrade \$http_upgrade;
            proxy_set_header Connection \$connection_upgrade;
            proxy_set_header Accept-Encoding \"\";
            proxy_redirect http://localhost:$port/ http://$address:$port/;
            proxy_buffering off;
            proxy_request_buffering off;
            proxy_read_timeout 1h;
            proxy_send_timeout 1h;
            sub_filter_types application/json text/plain;
            sub_filter_once off;
            sub_filter 'localhost:$port' '$address:$port';
        }
    }"
        done
        cat > "$dir/lan.js" <<'JS'
// Written by scripts/lab-lan.sh: a client's POST of calls, the address it was given put
// back to the lab's own on the way in, and the other way round on the way out.
async function back(r) {
    const lab = r.variables.lab, here = r.variables.here;
    const body = (r.requestText || '').split(here).join(lab);
    const path = r.uri.replace(/^\/_lan_js/, '');
    const reply = await r.subrequest('/_lan_up' + path, { method: r.method, args: r.variables.args || '', body: body });
    const type = reply.headersOut['Content-Type'];
    if (type) r.headersOut['Content-Type'] = type;
    r.return(reply.status, (reply.responseText || '').split(lab).join(here));
}
export default { back };
JS
        cat > "$dir/nginx.conf" <<CONF
# Written by scripts/lab-lan.sh.
load_module /usr/lib/nginx/modules/ngx_http_js_module.so;
worker_processes 1;
pid $dir/nginx.pid;
error_log $dir/error.log warn;
events { worker_connections 1024; }
http {
    access_log $dir/access.log;
    client_body_temp_path $dir/tmp/body;
    proxy_temp_path $dir/tmp/proxy;
    fastcgi_temp_path $dir/tmp/fastcgi;
    uwsgi_temp_path $dir/tmp/uwsgi;
    scgi_temp_path $dir/tmp/scgi;
    client_max_body_size 200m;
    map \$http_upgrade \$connection_upgrade { default upgrade; '' close; }
    js_import lan from $dir/lan.js;
$servers
}
CONF
        "$0" stop "$dir"
        /usr/sbin/nginx -q -p "$dir" -e "$dir/error.log" -c "$dir/nginx.conf"
        for _ in $(seq 50); do [ -s "$dir/nginx.pid" ] && break; sleep 0.1; done
        [ -s "$dir/nginx.pid" ] || { echo "lab-lan: nginx did not start; see $dir/error.log" >&2; exit 1; }
        ;;
    stop)
        if [ -s "$dir/nginx.pid" ]; then
            pid=$(cat "$dir/nginx.pid")
            # (Ours only: the master of the configuration in DIR.)
            if grep -qF -- "$dir/nginx.conf" "/proc/$pid/cmdline" 2> /dev/null; then
                kill "$pid"
                for _ in $(seq 50); do kill -0 "$pid" 2> /dev/null || break; sleep 0.1; done
            fi
            rm -f "$dir/nginx.pid"
        fi
        ;;
    *) sed -n '2,8p' "$0" >&2; exit 2 ;;
esac
