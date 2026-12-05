#!/usr/bin/env bash
# Runs a command and stops it if the CPU stays too hot: a watchdog for long unattended
# jobs, in case the cooling fails. Every three seconds the CPU package temperature is read
# (lm-sensors). The command and everything it started are killed, and this script exits
# with status 75, when the temperature
#   - is at SMALTINO_COOL_LIMIT degrees (default 95) or more three readings in a row, or
#   - reaches SMALTINO_COOL_AT_ONCE degrees (default 99) once.
#
# The sustained threshold allows for a brief temperature spike while cooling ramps up.
#
#     scripts/cool.sh scripts/check.sh
set -uo pipefail
limit=${SMALTINO_COOL_LIMIT:-95}
at_once=${SMALTINO_COOL_AT_ONCE:-99}
package() { sensors 2>/dev/null | sed -n 's/^Package id 0: *+\([0-9]*\).*/\1/p' | head -1; }
[ -n "$(package)" ] || { echo "cool.sh: no CPU package temperature from sensors" >&2; exit 2; }
# Work comes before the nightly soak, which waits or makes room (scripts/at-work.sh).
here=$(dirname "$0")
"$here/at-work.sh"
setsid "$@" &
pid=$!
peak=0
hot=0
while kill -0 "$pid" 2> /dev/null; do
    python3 -c 'import time; time.sleep(3)'
    now=$(package)
    # Still at it, for as long as this runs.
    [ -n "${SMALTINO_SOAK:-}" ] || touch "$here/../.lab/at-work" 2> /dev/null
    [ "${now:-0}" -gt "$peak" ] && peak=$now
    if [ "${now:-0}" -ge "$limit" ]; then hot=$((hot + 1)); else hot=0; fi
    if [ "$hot" -ge 3 ] || [ "${now:-0}" -ge "$at_once" ]; then
        echo "cool.sh: the CPU is at $now °C and stayed hot; stopping $1" >&2
        kill -TERM -- "-$pid" 2> /dev/null
        python3 -c 'import time; time.sleep(2)'
        kill -KILL -- "-$pid" 2> /dev/null
        wait "$pid" 2> /dev/null
        exit 75
    fi
done
wait "$pid"
status=$?
echo "cool.sh: peak CPU package temperature $peak °C" >&2
exit "$status"
