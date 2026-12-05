#!/usr/bin/env bash
# A long run of all tests against both lab servers, meant for the night. It is where
# Synapse gets its loops: during the day they run against asaroton only.
#
#   scripts/soak.sh              run now; the report goes to .lab/soak/<date>.txt
#   scripts/soak.sh install      have it run every night at 03:30 (a systemd user timer)
#   scripts/soak.sh uninstall    take that timer away again
#   scripts/soak.sh status       when it ran last and when it runs next
#
# The tests' races are a matter of numbers: a few hundred passes find what forty do not.
# It works on whatever is checked out here at that moment, through scripts/loop.sh, and
# leaves a report: one line per server and kind, and for a failure the place of its logs.
# .lab/soak/latest.txt is always the newest one, and a night that failed is also mailed to
# SMALTINO_SOAK_MAILTO (default root).
# SMALTINO_SOAK_CORE and SMALTINO_SOAK_BROWSER set the number of passes (default 100 and 40).
set -uo pipefail
cd "$(dirname "$0")/.."
root=$PWD
unit=smaltino-soak
units=${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user

case "${1:-run}" in
    run)
        # A systemd service gets a soft limit of 1024 open files, and one pass of the tests
        # needs more: then certificates and databases fail to open, which looks like the
        # tests failing (the first night, 2026-11-07: 14 of 18 pass at 1024, all at more).
        ulimit -Sn "$(ulimit -Hn)"
        mkdir -p .lab/soak
        report=.lab/soak/$(date +%F).txt
        # (One left by a soak that was killed outright says nothing about this one.)
        rm -f .lab/soak/running
        # Work comes first. The soak uses the same lab servers, the same emulator of a
        # browser and all of the machine, so it waits until nobody has been at work here
        # for SMALTINO_SOAK_QUIET minutes (default 30; scripts/at-work.sh keeps the time of
        # the last work), for up to SMALTINO_SOAK_WAIT minutes (default 180), and then lets
        # the night go by. Its own use of the lab does not count as work.
        export SMALTINO_SOAK=1
        quiet=$((${SMALTINO_SOAK_QUIET:-30} * 60))
        until=$(($(date +%s) + ${SMALTINO_SOAK_WAIT:-180} * 60))
        # Nor while tests begun earlier still run: those say they are at work only as they
        # begin, and an iOS suite takes an hour (on 25 November the soak moved the lab Synapse
        # to a new release under one, and nine tests lost their server).
        # (A shell running one, not anything that names one: Claude's own command line lists
        # scripts it may run.)
        working() { pgrep -u "$(id -u)" -f '^([^ ]*/)?bash ([^ ]*/)?scripts/(ios|test-android|check|loop|fuzz)\.sh( |$)' > /dev/null; }
        idle() { ! working && { [ ! -e .lab/at-work ] || [ $(($(date +%s) - $(stat -c %Y .lab/at-work))) -ge "$quiet" ]; }; }
        # Stopped while it waits (at-work.sh, below): said in the report too (19 November had
        # none, and so no word of why).
        trap 'echo "smaltino soak, $(date -Is): not run tonight, work began here while it waited" | tee "$report"; ln -sfn "$(basename "$report")" .lab/soak/latest.txt; exit 0' TERM
        while ! idle; do
            if [ "$(date +%s)" -ge "$until" ]; then
                if working; then
                    echo "smaltino soak, $(date -Is): not run tonight, tests begun earlier were still running" | tee "$report"
                else
                    echo "smaltino soak, $(date -Is): not run tonight, there was work going on until $(date -d "@$(stat -c %Y .lab/at-work)" +%H:%M)" | tee "$report"
                fi
                ln -sfn "$(basename "$report")" .lab/soak/latest.txt
                exit 0
            fi
            sleep 60
        done
        # And if work begins while it runs, it is stopped (at-work.sh): said in the report,
        # and not a failure of the night. at-work.sh stops it only from here on, while the
        # tests run (the file `running` says so): while it waits, it waits for work anyway.
        # (Stopped while waiting, it was once killed in the moment it started, before it had
        # a word to say, and the night of 22 November left no report at all.)
        trap 'echo "stopped $(date -Is): work began here, which comes first" >> "$report"; ln -sfn "$(basename "$report")" .lab/soak/latest.txt; rm -f .lab/soak/running; exit 0' TERM
        touch .lab/soak/running
        {
            echo "smaltino soak, started $(date -Is)"
            echo "commit $(git rev-parse --short HEAD)$(git diff --quiet HEAD || echo ', with uncommitted changes')"
            # The lab Synapse on the newest release first: what a new one changes is found
            # here, before the servers people use have it.
            scripts/lab.sh update-synapse
            # And a fresh one once it has grown slow (lab.sh says why): nobody else is at work
            # here now, or the soak would not have started.
            scripts/lab.sh shrink-synapse
            # (&& ... ||: a failed loop must get its line below, not end this script.)
            # Two hours for the core's passes, then the browser's: a hundred passes without a
            # failure would have left the browser tests no turn before the morning.
            SMALTINO_LOOP_SERVERS="asaroton synapse" SMALTINO_LOOP_CORE_MINUTES="${SMALTINO_SOAK_CORE_MINUTES:-120}" \
                scripts/loop.sh all "${SMALTINO_SOAK_CORE:-100}" "${SMALTINO_SOAK_BROWSER:-40}" \
                && status=0 || status=$?
            # And the clients touched at random (scripts/fuzz.sh says how): what that finds
            # fails the night too. The Android part runs if an emulator happens to be up.
            scripts/fuzz.sh all || status=1
            echo "finished $(date -Is): $([ "$status" -eq 0 ] && echo clean || echo FAILED)"
        } > "$report" 2>&1
        rm -f .lab/soak/running
        ln -sfn "$(basename "$report")" .lab/soak/latest.txt
        # A month of reports is enough.
        ls -1t .lab/soak/20*.txt 2> /dev/null | tail -n +31 | xargs -r rm --
        tail -n 8 "$report"
        # The night's own last line, not the "clean" of one server among several.
        grep -q "^finished .*: clean$" "$report" && exit 0
        # A failed night must reach someone; the report file alone is read too late.
        if [ -x /usr/sbin/sendmail ]; then
            {
                echo "To: ${SMALTINO_SOAK_MAILTO:-root}"
                echo "Subject: smaltino: the nightly soak found a failure"
                echo
                echo "Report: $root/$report"
                echo
                cat "$report"
            } | /usr/sbin/sendmail -t
        fi
        exit 1
        ;;
    install)
        mkdir -p "$units"
        cat > "$units/$unit.service" <<UNIT
[Unit]
Description=smaltino: nightly soak of the tests against both lab homeservers

[Service]
Type=oneshot
WorkingDirectory=$root
# The search path of the shell that installed this, so that cargo, node, pnpm and
# wasm-bindgen are the ones that work there. Install again after moving any of them.
Environment="PATH=$PATH"
ExecStart=$root/scripts/soak.sh run
Nice=10
UNIT
        cat > "$units/$unit.timer" <<UNIT
[Unit]
Description=smaltino: nightly soak of the tests

[Timer]
OnCalendar=*-*-* 03:30:00
Persistent=false

[Install]
WantedBy=timers.target
UNIT
        systemctl --user daemon-reload
        systemctl --user enable --now "$unit.timer"
        echo "installed: $units/$unit.service and $unit.timer; remove with: scripts/soak.sh uninstall"
        ;;
    uninstall)
        systemctl --user disable --now "$unit.timer" 2> /dev/null
        rm -f "$units/$unit.service" "$units/$unit.timer"
        systemctl --user daemon-reload
        echo "removed"
        ;;
    status)
        systemctl --user list-timers "$unit.timer" --no-pager 2> /dev/null | sed -n 1,3p
        [ -e .lab/soak/latest.txt ] && { echo "last report:"; cat .lab/soak/latest.txt; } || echo "no report yet"
        ;;
    *)
        echo "usage: $0 [run|install|uninstall|status]" >&2
        exit 2
        ;;
esac
