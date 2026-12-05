#!/usr/bin/env bash
# Says that someone is at work here now, which comes before the nightly soak: the soak
# does not start while work has gone on in the last half hour, and one whose tests are
# running is stopped to make room (scripts/soak.sh says how it waits and what it reports).
#
# Called by the scripts that work goes through (scripts/cool.sh, scripts/lab.sh), not by
# hand. The soak itself runs them with SMALTINO_SOAK set, which makes this do nothing.
[ -z "${SMALTINO_SOAK:-}" ] || exit 0
root=$(cd "$(dirname "$0")/.." && pwd)
mkdir -p "$root/.lab"
touch "$root/.lab/at-work"
# "activating" is a oneshot service while it runs. Only a soak whose tests are running is
# stopped (soak.sh marks that with .lab/soak/running): one that is still waiting for quiet
# goes on waiting, and says so in its report when the night is over.
if [ -e "$root/.lab/soak/running" ] \
    && [ "$(systemctl --user is-active smaltino-soak.service 2> /dev/null)" = activating ]; then
    echo "at-work.sh: stopping the nightly soak to make room for this" >&2
    systemctl --user stop smaltino-soak.service 2> /dev/null || true
    # Stopped is not failed: the next night starts as any other.
    systemctl --user reset-failed smaltino-soak.service 2> /dev/null || true
fi
exit 0
