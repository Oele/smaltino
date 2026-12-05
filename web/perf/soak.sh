#!/usr/bin/env bash
# Builds the web app as it is published, serves it on a free port, and runs perf/soak.mjs
# against it: soak.sh OUT-FOLDER [LAB_SERVER]. The core's WebAssembly must be built
# (scripts/build-web.sh). See README.md beside this file.
set -euo pipefail
out=$(realpath -m "$1")
server=${2:-asaroton}
cd "$(dirname "$0")/.."
mkdir -p "$out"
# (With source maps: the profiles name what was minified.) With SOAK_DIST, the build in that
# folder is measured, made earlier with SOAK_BUILD_ONLY=1: one version, while the sources change.
dist=${SOAK_DIST:-dist}
if [ -n "${SOAK_BUILD_ONLY:-}" ] || [ -z "${SOAK_DIST:-}" ]; then
    { pnpm exec tsc --noEmit && pnpm exec vite build --sourcemap --outDir "$dist" --emptyOutDir; } > "$out/build.log" 2>&1
    [ -z "${SOAK_BUILD_ONLY:-}" ] || exit 0
fi
port=$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')
pnpm exec vite preview --outDir "$dist" --host 127.0.0.1 --port "$port" --strictPort > "$out/preview.log" 2>&1 &
preview=$!
trap 'kill "$preview" 2> /dev/null || true' EXIT
for _ in $(seq 100); do
    curl -fsS "http://127.0.0.1:$port/" > /dev/null 2>&1 && break
    python3 -c 'import time; time.sleep(0.2)'
done
SMALTINO_WEB_URL="http://localhost:$port" \
SMALTINO_LAB_URL=$(LAB_SERVER=$server ../scripts/lab.sh url) \
SOAK_OUT="$out" node perf/soak.mjs
