#!/usr/bin/env bash
# The core's tests with Element X as the one who calls, and as the one called
# (crates/smaltino-core/tests/expeer.rs): Element X on the emulator ex2, driven through its
# screen by scripts/ex-peer.py, against a lab server, and rung through ntfy. docs/EXPEER.md
# says more.
#
#   scripts/ex-peer-tests.sh [asaroton|synapse] [NAME]   all of them, or those whose name
#                                                        has NAME in it
#
# ex2 is started where it is not running, Element X and the ntfy app put on it where they
# are not there, and the ntfy server started here where it does not answer.
# The tests run one at a time (there is one Element X), and the run holds ex2's lock of
# scripts/test-android.sh: the app's own tests do not land on ex2 in the middle of it, but
# wait, and a run here waits for theirs. Against Synapse only the test without a call runs:
# the lab Synapse has no SFU.
#
# Build first under the machine's heavy-test lock where others' tests run:
#   flock -o .lab/heavy-test.lock cargo test -p smaltino-core --test expeer --no-run
set -euo pipefail
cd "$(dirname "$0")/.."
server=${1:-asaroton}
filter=${2:-}
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0

run_expeer() {
    local url issues
    LAB_SERVER=$server scripts/lab.sh start > /dev/null
    url=$(LAB_SERVER=$server scripts/lab.sh url)
    issues=$(LAB_SERVER=$server scripts/lab.sh --expect-url "$url" issues)
    scripts/ex-peer.py setup
    scripts/ex-peer.py install
    cargo test -q -p smaltino-core --test expeer --no-run
    cd crates/smaltino-core
    env SMALTINO_EXPEER=1 SMALTINO_LAB_URL="$url" SMALTINO_KNOWN_ISSUES="$issues" \
        cargo test -q -p smaltino-core --test expeer -- --test-threads=1 --nocapture ${filter:+"$filter"}
}

# Setup and install already touch ex2. Take its lock first, as in
# test-android.sh, and keep both descriptors out of all children.
mkdir -p .lab/expeer
exec 9> .lab/test-android-emulator-5556.lock
flock 9
if [ "$server" = restarts ]; then
    exec 8> .lab/test-android-restarts.lock
    flock 8
    run_expeer 9>&- 8>&-
else
    run_expeer 9>&-
fi
