#!/usr/bin/env bash
# Builds the web client as it would be published and serves it on this machine only, for
# trying it against a real homeserver: http://localhost:4780 (SMALTINO_WEB_PORT for another
# port). A browser counts localhost as a secure origin, which the client needs for its
# encryption, its local databases and desktop notifications; any other address needs HTTPS.
set -euo pipefail
cd "$(dirname "$0")/.."
scripts/build-web.sh
cd web
pnpm install --frozen-lockfile
pnpm build
exec pnpm exec vite preview --host 127.0.0.1 --port "${SMALTINO_WEB_PORT:-4780}" --strictPort
