#!/usr/bin/env bash
# Generates the Kotlin bindings of the core into target/bindings/kotlin, from a build of
# smaltino-ffi for this machine. An Android app needs the same bindings plus smaltino-ffi built
# for each Android target: scripts/build-android.sh does that, and takes much longer.
set -euo pipefail
cd "$(dirname "$0")/.."

out=target/bindings/kotlin
cargo build -p smaltino-ffi
rm -rf "$out"
cargo run -q -p smaltino-bindgen -- \
    generate --library target/debug/libsmaltino_ffi.so --language kotlin --no-format --out-dir "$out"
find "$out" -name '*.kt' -printf '%p: %s bytes\n'
# Both halves must be there: the calls, and the view models from smaltino-core.
[ -s "$out/net/oele/smaltino/smaltino_ffi.kt" ] && [ -s "$out/net/oele/smaltino/core/smaltino_core.kt" ]
