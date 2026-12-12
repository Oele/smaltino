#!/usr/bin/env bash
# Installs the web packages and builds what the web app needs from the Rust side:
#   web/src/core/generated/  TypeScript definitions of the core's view models
#   web/src/wasm/            the core compiled to WebAssembly, with its JavaScript glue
#   web/public/core/         the same for the service worker (public/sw.js), as a plain script;
#                            and licences.json, what the client holds that others made, with
#                            their licences (scripts/licences.py), for its "Open-source licences"
# Pass --dev for a faster, larger, unoptimised build.
set -euo pipefail
cd "$(dirname "$0")/.."
profile=web
[ "${1:-}" = "--dev" ] && profile=dev
dir=$profile
[ "$profile" = dev ] && dir=debug

# The definitions are made anew in a folder of their own and then brought over: the tree is
# never without them, and one that did not change is not written again. (They were deleted
# first and made in place once; a copy of the tree taken in between, as scripts/ios.sh takes
# one for the Mac, found them gone and stopped: 2026-11-21, a web and an iOS build publishing
# at the same time.)
fresh=target/generated-ts
rm -rf "$fresh"
TS_RS_EXPORT_DIR="$PWD/$fresh" \
    cargo test -q -p smaltino-core --features ts --lib export_bindings >/dev/null
mkdir -p web/src/core/generated
rsync -rc --delete "$fresh/" web/src/core/generated/

cargo build -p smaltino-web --target wasm32-unknown-unknown --profile "$profile"
wasm-bindgen --target web --remove-name-section --remove-producers-section \
    --out-dir web/src/wasm \
    "target/wasm32-unknown-unknown/$dir/smaltino_web.wasm"

# The service worker reads a message with the core when no page of the site is open, and
# loads it with importScripts, which takes no modules: the same WebAssembly, with its glue
# made for a plain script. core.js is the glue and the name of its WebAssembly, which is
# named after what is in it: a service worker installed with one core.js (the browser keeps
# what it imported) never loads another build's WebAssembly with it.
wasm-bindgen --target no-modules --remove-name-section --remove-producers-section \
    --out-dir target/sw-core \
    "target/wasm32-unknown-unknown/$dir/smaltino_web.wasm"
wasm=smaltino_web_bg-$(sha256sum target/sw-core/smaltino_web_bg.wasm | cut -c1-16).wasm
mkdir -p web/public/core
{
    cat target/sw-core/smaltino_web.js
    echo
    echo "// The WebAssembly of this glue (scripts/build-web.sh)."
    echo "self.smaltinoCoreWasm = \"$wasm\";"
} > target/sw-core/core.js
# (A copy made right after a file is written can come out as zeroes on this machine.)
sync target/sw-core/core.js target/sw-core/smaltino_web_bg.wasm
rsync -c target/sw-core/core.js web/public/core/core.js
rsync -c target/sw-core/smaltino_web_bg.wasm "web/public/core/$wasm"
find web/public/core -name 'smaltino_web_bg-*.wasm' ! -name "$wasm" -delete

# What the client holds that others made, from the lists the build itself goes by (the core's
# crates for WebAssembly, the packages of package.json), for the client's "Open-source licences".
# Install here so a new checkout has the packages and existing checkouts have the right versions.
(cd web && pnpm install --frozen-lockfile)
python3 scripts/licences.py web web/public/core/licences.json

ls -l web/src/wasm/smaltino_web_bg.wasm | awk '{printf "wasm: %.1f MB\n", $5/1048576}'
