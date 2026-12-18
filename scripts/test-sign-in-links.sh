#!/usr/bin/env bash
# Serve the link site through isolated nginx Unix sockets and a throwaway TLS certificate:
# the sign-in's return, the association files, and the page for links to rooms, messages
# and people (whose reading of a link scripts/test-links-page.cjs tests, run here first).
set -euo pipefail
cd "$(dirname "$0")/.."
python3 -I scripts/test-install-links.py
python3 -I scripts/test-links-http.py
node --test scripts/test-links-page.cjs
site=links.smaltino.org
files=$PWD/deploy/sign-in-links/.well-known
fixture=$(mktemp -d)
pid=
cleanup() {
    if [ -n "$pid" ]; then kill "$pid" 2>/dev/null || true; wait "$pid" || true; fi
    rm -rf -- "$fixture"
}
trap cleanup EXIT
mkdir -p "$fixture/snippets" "$fixture/acme/.well-known/acme-challenge"
# Exercise the installed files and configuration together. The first site
# has manual edits and no index, the second keeps its own index in place.
python3 -I - "$fixture" <<'PY'
import runpy
import sys
from pathlib import Path
from unittest.mock import DEFAULT, patch

fixture = Path(sys.argv[1])
tests = runpy.run_path("scripts/test-install-links.py")
links = tests["links"]
for layout, overwrite in (("root", True), ("custom", False)):
    root = fixture / layout
    root.mkdir(mode=0o755)
    (root / ".well-known").mkdir(mode=0o755)
    for name, data in tests["OLD_ASSOCIATIONS"].items():
        (root / name).write_bytes(data + (b"\n" if overwrite else b""))
    conf = fixture / (layout + ".conf")
    conf.write_bytes((b"# Manual edit\n" if overwrite else b"") + tests["OLD_CONF"])
    if overwrite:
        (root / "links.js").write_bytes(b"// local script")
    else:
        (root / "index.html").write_bytes(b"private local page")
    with patch.multiple(links, nginx_test=DEFAULT, reload_nginx=DEFAULT, verify=DEFAULT):
        links.install(tests["DEPLOY"], root, conf, fixture / "backups", True, overwrite_local=overwrite)
    if not overwrite:
        assert (root / "index.html").read_bytes() == b"private local page"
PY
cmp "$fixture/root.conf" deploy/links.smaltino.org.conf
printf 'challenge-response\n' > "$fixture/acme/.well-known/acme-challenge/test-token"
openssl req -x509 -newkey rsa:2048 -nodes -days 1 -subj "/CN=$site" -addext "subjectAltName=DNS:$site" \
    -keyout "$fixture/key.pem" -out "$fixture/cert.pem" > /dev/null 2>&1
# Supply equivalents of the host's two snippets inside this private nginx prefix.
printf 'listen unix:%s/backend.sock proxy_protocol;\n' "$fixture" > "$fixture/snippets/oele-https-listen.conf"
printf 'location /.well-known/acme-challenge/ { root %s/acme; }\n' "$fixture" > "$fixture/snippets/oele-acme.conf"
module_config=
nginx_build=$(nginx -V 2>&1)
if [[ "$nginx_build" == *--with-stream=dynamic* ]]; then
    modules=$(sed -n 's/.* --modules-path=\([^ ]*\).*/\1/p' <<< "$nginx_build")
    module_config="load_module $modules/ngx_stream_module.so;"
fi
cat > "$fixture/nginx.conf" <<CONF
$module_config
daemon off;
master_process off;
pid nginx.pid;
events {}
stream {
    server {
        listen unix:$fixture/https.sock ssl;
        ssl_certificate $fixture/cert.pem;
        ssl_certificate_key $fixture/key.pem;
        proxy_pass unix:$fixture/backend.sock;
        proxy_protocol on;
    }
}
http {
    access_log $fixture/access.log;
    error_log $fixture/error.log info;
    client_body_temp_path body;
    proxy_temp_path proxy;
    fastcgi_temp_path fastcgi;
    uwsgi_temp_path uwsgi;
    scgi_temp_path scgi;
    include $fixture/site.conf;
}
CONF

start_nginx() {
    local config=$1 root=$2
    sed -e "s|listen 80;|listen unix:$fixture/http.sock;|" \
        -e "s|root /var/www-smaltino-links;|root $root;|" \
        "$config" > "$fixture/site.conf"
    if grep '^[[:space:]]*listen ' "$fixture/site.conf" | grep -qv 'listen unix:'; then exit 1; fi
    local nginx=(nginx -p "$fixture/" -c "$fixture/nginx.conf" -e "$fixture/error.log")
    "${nginx[@]}" -t
    "${nginx[@]}" >> "$fixture/output" 2>&1 &
    pid=$!
    for _ in {1..100}; do [ ! -S "$fixture/https.sock" ] || break; sleep 0.02; done
}

stop_nginx() {
    kill -QUIT "$pid"
    wait "$pid"
    pid=
}

request() {
    local scheme=$1 path=$2
    curl -sS --max-time 3 --noproxy '*' --unix-socket "$fixture/$scheme.sock" --cacert "$fixture/cert.pem" \
        -D "$fixture/headers" -o "$fixture/body.out" -w '%{http_code}' "$scheme://$site$path"
}
start_nginx "$fixture/root.conf" "$fixture/root"
for name in assetlinks.json apple-app-site-association; do
    [ "$(request https "/.well-known/$name")" = 200 ]
    grep -iq $'^Content-Type: application/json\r$' "$fixture/headers"
    cmp "$fixture/body.out" "$files/$name"
done

relation=delegate_permission/common.handle_all_urls
# Certificate of the distributed APK, checked with apksigner.
fingerprint=C5:C4:50:99:CC:F4:A4:42:53:95:DD:C3:A9:33:B7:31:7B:E4:D6:2C:77:FB:C4:5F:E9:3C:BB:B5:E5:E6:4E:DD
# The older Android versions enforce this path in the app manifest. New versions can
# also check the site's dynamic rule. Apple matches only the specified component.
# Besides the sign-in's return, the links to rooms, messages and people: the root, with a
# fragment as matrix.to's ("/" and at least one more character), which the page reads.
jq -e --arg relation "$relation" --arg fingerprint "$fingerprint" '
    length == 1 and (.[0] | .relation == [$relation] and .target.namespace == "android_app" and
    .target.package_name == "net.oele.smaltino" and .target.sha256_cert_fingerprints == [$fingerprint] and
    .relation_extensions[$relation].dynamic_app_link_components == [{"/": "/oauth"}, {"/": "/", "#": "/?*"}])' \
    "$files/assetlinks.json" > /dev/null
jq -e --arg id 'Y5U8QWXW6P.net.oele.smaltino' '
    .applinks.details == [{"appIDs": [$id], "components": [{"/": "/oauth"}, {"/": "/", "#": "/?*"}]}] and
    .webcredentials.apps == [$id]' "$files/apple-app-site-association" > /dev/null
# The distributed Android build claims both, verified; Android 12 and later check each host
# by itself, so the unverified matrix.to beside them changes nothing there.
python3 - <<'PY'
import xml.etree.ElementTree as ET

ns = "{http://schemas.android.com/apk/res/android}"
claimed = set()
for intent in ET.parse("android/app/src/official/AndroidManifest.xml").iter("intent-filter"):
    if intent.get(ns + "autoVerify") != "true":
        continue
    for data in intent.iter("data"):
        claimed.add((data.get(ns + "scheme"), data.get(ns + "host"), data.get(ns + "path")))
assert claimed == {("https", "links.smaltino.org", "/oauth"), ("https", "links.smaltino.org", "/")}, claimed
PY

# Only the opted-in, officially signed Release build requests the host's two capabilities.
entitlements=(python3 scripts/ios-sign-in-entitlements.py)
app="$fixture/app.entitlements"
for configuration in Debug Release; do
    [ "$(env -u SMALTINO_IOS_SIGN_IN_LINKS -u SMALTINO_IOS_APP_LINKS "${entitlements[@]}" "$configuration" "$app")" = false ]
    cmp ios/Smaltino.entitlements "$app"
done
official=(env SMALTINO_IOS_SIGN_IN_LINKS=1 SMALTINO_TEAM=Y5U8QWXW6P)
[ "$("${official[@]}" "${entitlements[@]}" Release "$app")" = true ]
python3 - "$site" "$app" <<'PY'
import plistlib
import sys
from pathlib import Path

site, generated = sys.argv[1:]
expected = plistlib.loads(Path("ios/Smaltino.entitlements").read_bytes())
expected["com.apple.developer.associated-domains"] = [f"applinks:{site}", f"webcredentials:{site}"]
assert plistlib.loads(Path(generated).read_bytes()) == expected
PY
if "${official[@]}" "${entitlements[@]}" Debug "$app" 2>/dev/null; then exit 1; fi
if SMALTINO_TEAM=OTHER SMALTINO_IOS_SIGN_IN_LINKS=1 "${entitlements[@]}" Release "$app" 2>/dev/null; then exit 1; fi
if SMALTINO_IOS_SIGN_IN_LINKS=yes "${entitlements[@]}" Release "$app" 2>/dev/null; then exit 1; fi
# The device test build (scripts/ios-device.sh) claims the universal links alone, in Debug as in
# Release, and keeps the app's own sign-in callback (Build.verifiedSignIn false).
domains() {
    python3 - "$1" <<'PY'
import plistlib
import sys
from pathlib import Path

generated = plistlib.loads(Path(sys.argv[1]).read_bytes())
domains = generated.pop("com.apple.developer.associated-domains", [])
assert generated == plistlib.loads(Path("ios/Smaltino.entitlements").read_bytes())
print(" ".join(domains))
PY
}
for configuration in Debug Release; do
    [ "$(env -u SMALTINO_IOS_SIGN_IN_LINKS SMALTINO_IOS_APP_LINKS=1 SMALTINO_TEAM=Y5U8QWXW6P "${entitlements[@]}" "$configuration" "$app")" = false ]
    [ "$(domains "$app")" = "applinks:$site" ]
done
# With both, the opted-in Release build is as without the second.
[ "$(SMALTINO_IOS_APP_LINKS=1 "${official[@]}" "${entitlements[@]}" Release "$app")" = true ]
[ "$(domains "$app")" = "applinks:$site webcredentials:$site" ]
if SMALTINO_TEAM=OTHER SMALTINO_IOS_APP_LINKS=1 "${entitlements[@]}" Debug "$app" 2>/dev/null; then exit 1; fi
if env -u SMALTINO_TEAM SMALTINO_IOS_APP_LINKS=1 "${entitlements[@]}" Debug "$app" 2>/dev/null; then exit 1; fi
if SMALTINO_TEAM=Y5U8QWXW6P SMALTINO_IOS_APP_LINKS=yes "${entitlements[@]}" Debug "$app" 2>/dev/null; then exit 1; fi
# Both configurations of the app sign with what the script wrote (scripts/build-ios.sh writes
# it before every build), so that a device's Debug build can carry the links too.
[ "$(grep -c 'CODE_SIGN_ENTITLEMENTS = generated/Smaltino.entitlements;' ios/Smaltino.xcodeproj/project.pbxproj)" = 2 ]
if grep -q 'CODE_SIGN_ENTITLEMENTS = Smaltino.entitlements;' ios/Smaltino.xcodeproj/project.pbxproj; then exit 1; fi

# Another HTTP Host on the same connection cannot advertise these apps.
[ "$(curl -sS --max-time 3 --noproxy '*' --unix-socket "$fixture/https.sock" --cacert "$fixture/cert.pem" \
    -H 'Host: other.smaltino.org' -o /dev/null -w '%{http_code}' "https://$site/.well-known/assetlinks.json")" = 404 ]

marker=fixture-private-value
printf '%s\n' 'Open Smaltino and start signing in again.' > "$fixture/expected"
for query in '' "?code=$marker&state=state" "?smaltino_sso=state&loginToken=$marker"; do
    [ "$(request https "/oauth$query")" = 200 ]
    grep -iq '^Content-Type: text/plain' "$fixture/headers"
    grep -iq $'^Cache-Control: no-store\r$' "$fixture/headers"
    grep -iq $'^Referrer-Policy: no-referrer\r$' "$fixture/headers"
    cmp "$fixture/expected" "$fixture/body.out"
    if grep -Fq "$marker" "$fixture/headers" "$fixture/body.out"; then exit 1; fi
done
for path in /OAuth /oauth/ /oauth/extra /oauth.html /.well-known/ /.well-known/assetlinks.json.bak \
    /index.html /r/pottery:example.org /links.json /README.md; do
    [ "$(request https "$path")" = 404 ]
done

# The page, whatever fragment the link had (the browser keeps it), and what it is made of.
for path in / '/?via=example.org'; do
    [ "$(request https "$path")" = 200 ]
    grep -iq '^Content-Type: text/html' "$fixture/headers"
    grep -iq "^Content-Security-Policy: default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self';" "$fixture/headers"
    grep -iq $'^Referrer-Policy: no-referrer\r$' "$fixture/headers"
    cmp "$fixture/body.out" deploy/sign-in-links/index.html
done
for kind in links.js:text/javascript links.css:text/css favicon.svg:image/svg+xml; do
    [ "$(request https "/${kind%%:*}")" = 200 ]
    grep -iq "^Content-Type: ${kind#*:}" "$fixture/headers"
    grep -iq $'^X-Content-Type-Options: nosniff\r$' "$fixture/headers"
    cmp "$fixture/body.out" "deploy/sign-in-links/${kind%%:*}"
done
[ "$(request http '/.well-known/acme-challenge/test-token')" = 200 ]
cmp "$fixture/acme/.well-known/acme-challenge/test-token" "$fixture/body.out"
[ "$(request http '/.well-known/acme-challenge/missing')" = 404 ]
[ "$(request http "/oauth?code=$marker")" = 404 ]
if grep -iq '^location:' "$fixture/headers"; then exit 1; fi
stop_nginx

start_nginx "$fixture/custom.conf" "$fixture/custom"
[ "$(request https /)" = 200 ]
cmp "$fixture/body.out" deploy/sign-in-links/index.html
[ "$(request https "/oauth?code=$marker")" = 200 ]
cmp "$fixture/body.out" "$fixture/expected"
for path in /index.html /smaltino-links.html; do
    [ "$(request https "$path")" = 404 ]
done
stop_nginx
if grep -Fq "$marker" "$fixture/access.log" "$fixture/error.log" "$fixture/output"; then exit 1; fi
