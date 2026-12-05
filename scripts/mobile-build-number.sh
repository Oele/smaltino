#!/usr/bin/env sh
# The previous mobile release history used numbers up to 1400. Continue that
# sequence for both stores, counting the public root as build 1401.
set -eu
if [ "$(git rev-parse --is-shallow-repository)" != false ]; then
    echo "mobile-build-number: a full Git checkout is required" >&2
    exit 1
fi
count=$(git rev-list --count HEAD)
echo "$((1400 + count))"
