# Sourced by the scripts that take long (the check, the test runs, the builds that publish):
# notes in .lab/rounds.log when each run began, how long it took, how it ended, and which of
# the other long scripts ran beside it. That is what the look at throughput goes by: where
# a round from change to live spends its time, and what waited for what.
#
#   . scripts/timing.sh            near the top, once the script stands in the repository
#   trap 'timing_note $?' EXIT     or timing_note from a trap the script has already
timing_began=$(date +%s)
timing_what="$(basename "$0")${*:+ $*}"
# Record available memory and swap to help interpret build durations.
timing_memory=$(awk '/^MemAvailable:/ { a = $2 } /^SwapTotal:/ { t = $2 } /^SwapFree:/ { f = $2 }
    END { if (a) printf "%d GB free, swap %d of %d GB", a / 1048576, (t - f) / 1048576, t / 1048576 }' /proc/meminfo 2> /dev/null || true)
if [ "$(awk '/^MemAvailable:/ { print int($2 / 1048576) }' /proc/meminfo 2> /dev/null || echo 99)" -lt 8 ]; then
    echo "timing.sh: only $timing_memory as $(basename "$0") begins; it may run slow, and so may what runs beside it" >&2
fi

timing_note() {
    local status=$1 beside
    # (Each as "bash scripts/NAME.sh …": matched from the start of its command line, so that
    # nothing which only mentions a script is counted.)
    beside=$(pgrep -af '^bash scripts/(check|ios|test-android|build-android|build-web|publish-web|publish-android|publish-ios)\.sh' \
        | awk '{ print $3 }' | sed 's|^scripts/||; s|\.sh$||' | sort -u \
        | grep -vx "$(basename "$0" .sh)" | paste -sd, - || true)
    mkdir -p .lab
    # SMALTINO_RUN_PURPOSE says why a run was made where that matters for counting it, e.g. "red"
    # for a run meant to fail before a fix, so that it is not counted as a fault.
    printf '%s %6ds exit %-3d %s  beside: %s  memory: %s%s\n' "$(date -d "@$timing_began" '+%F %T')" \
        "$(($(date +%s) - timing_began))" "$status" "$timing_what" "${beside:--}" "${timing_memory:--}" \
        "${SMALTINO_RUN_PURPOSE:+  purpose: ${SMALTINO_RUN_PURPOSE//[^a-z0-9-]/}}" >> .lab/rounds.log
}
