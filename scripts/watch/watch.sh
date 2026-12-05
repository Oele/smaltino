#!/usr/bin/env bash
# The smaltino watch job: once a week, what changed around smaltino, read against its code.
# Run it from a user crontab; see README.md beside it.
#
#   watch.sh                      a full run
#   watch.sh --dry-run            analyse and print the digest; keep no findings, move no cursor
#   watch.sh --skip deps,soak     leave sources out (comma separated)
#   watch.sh --resume RUN_DIR     analyse material already collected there
#
# Quiet when it goes well: cron mails what it prints, so only a failure reaches the owner.
# The digest waits in $STATE/latest/digest.md.
set -uo pipefail
export PATH="$HOME/.local/bin:$HOME/.cargo/bin:/usr/local/bin:/usr/bin:/bin"
export LANG=C.UTF-8
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../.." && pwd)
export SMALTINO_WATCH_STATE=${SMALTINO_WATCH_STATE:-$HOME/.local/state/smaltino-watch}
state=$SMALTINO_WATCH_STATE
dry=""; skip=""; run=""
while [ $# -gt 0 ]; do
    case "$1" in
        --dry-run) dry=--dry-run ;;
        --skip) skip=$2; shift ;;
        --resume) run=$2; shift ;;
        *) echo "unknown argument: $1" >&2; exit 2 ;;
    esac
    shift
done
mkdir -p "$state/runs"
exec 9> "$state/lock"
flock -n 9 || { echo "smaltino watch: a run is already going" >&2; exit 0; }

resumed=$run
[ -n "$run" ] || run=$state/runs/$(date +%Y-%m-%d_%H%M)
mkdir -p "$run"
log=$run/watch.log
fail() {
    echo "smaltino watch failed: $1" | tee -a "$log" >&2
    tail -n 15 "$log" >&2
    exit 1
}

echo "== run $(date -Is) $dry skip=$skip" >> "$log"
# From the last run that was kept, or a week back.
since=$(python3 -c 'import json, sys; print(json.load(open(sys.argv[1]))["since"])' "$state/state.json" 2> /dev/null \
    || date -u -d '7 days ago' +%Y-%m-%dT%H:%M:%SZ)
if [ -z "$resumed" ]; then
    python3 "$here/collect.py" "$run" "$since" "$skip" >> "$log" 2>&1 || fail "the collector crashed; see $log"
fi
[ -s "$run/status.json" ] || fail "nothing was collected"
python3 "$here/findings.py" known > "$run/material/known.md" || fail "the known findings could not be read"

prompt=$(sed -e "s|{repo}|$repo|g" -e "s|{run_dir}|$run|g" -e "s|{since}|${since:0:10}|g" \
    -e "s|{until}|$(date +%Y-%m-%d)|g" -e "s|{max_findings}|12|g" "$here/analyst-prompt.md")
timeout 40m python3 "$here/analyse.py" --session "${SMALTINO_CHANNEL_NAME:-smaltino}" \
    --repo "$repo" --run "$run" --schema "$here/findings.schema.json" \
    --claude-budget "${SMALTINO_WATCH_BUDGET:-8}" --claude-model "${SMALTINO_WATCH_MODEL:-}" \
    --codex-model "${SMALTINO_WATCH_CODEX_MODEL:-}" <<< "$prompt" >> "$log" 2>&1 \
    || fail "the selected analyst failed; see $log"

python3 "$here/findings.py" publish "$run" $dry >> "$log" 2>&1 || fail "the findings could not be kept; see $log"
if [ -n "$dry" ]; then
    cat "$run/digest.md"
    exit 0
fi
# Kept: the next run starts where this one's material was gathered, and the digest waits.
python3 -c 'import json, sys; json.dump({"since": json.load(open(sys.argv[1]))["collected"]}, open(sys.argv[2], "w"))' \
    "$run/status.json" "$state/state.json"
ln -sfn "$run" "$state/latest"
# A quarter of a year of runs is enough.
ls -1d "$state"/runs/20* 2> /dev/null | head -n -13 | xargs -r rm -rf --
echo "== done $(date -Is)" >> "$log"
