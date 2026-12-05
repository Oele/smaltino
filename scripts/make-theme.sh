#!/usr/bin/env bash
# Makes the colours of the three clients, for every theme that can be chosen: see
# scripts/theme/make-theme.mjs. What it made is checked again at once (scripts/check-theme.py).
set -euo pipefail
cd "$(dirname "$0")/../web"
pnpm install --frozen-lockfile > /dev/null
# Run from web/, where Material's colour utilities are installed.
cp ../scripts/theme/make-theme.mjs .make-theme.mjs
trap 'rm -f .make-theme.mjs' EXIT
sed -i 's|new URL("../../|new URL("../|g' .make-theme.mjs
node --import ../scripts/theme/register.mjs .make-theme.mjs
../scripts/check-theme.py
