#!/usr/bin/env bash
# Wakes the channel session (scripts/channel.sh, named "smaltino") from the OS cron, so that
# it looks at its work even when nothing else woke it. A Claude Code session acts only when
# something wakes it, and its own scheduled prompts die with it; a line in the crontab does
# not. Example user crontab:
#
#   */30 * * * *   .../scripts/channel-tick.sh replan
#   0 8 * * *      .../scripts/channel-tick.sh morning
#
# It sends the session one short message, "WHAT tick: follow .lab/channel/WHAT.md", through
# Claude Code's own messages between sessions on this machine (SendMessage), handed over by a
# headless `claude -p` that may use nothing but that. It never types into the session's
# terminal: a keystroke could answer a question left open there.
#
# When no session of that name runs, it says so once (cron mails the owner) and keeps quiet
# until the session is back. Each tick is noted in .lab/channel/ticks.log.
set -uo pipefail
PATH=$HOME/.local/bin:/usr/local/bin:/usr/bin:/bin
what=${1:?usage: channel-tick.sh replan|morning}
name=${SMALTINO_CHANNEL_NAME:-smaltino}
repo=$(cd "$(dirname "$0")/.." && pwd)
dir=$repo/.lab/channel
procedure=$dir/$what.md
log=$dir/ticks.log
missed=$dir/tick-missed
[ -r "$procedure" ] || { echo "channel-tick: $procedure is missing"; exit 1; }

# The session's process, from what Claude Code keeps of each session it runs.
pid=$(python3 -I - "$name" <<'EOF'
import json, os, sys, glob
for path in glob.glob(os.path.expanduser("~/.claude/sessions/*.json")):
    try:
        session = json.load(open(path))
    except (OSError, ValueError):
        continue
    if session.get("name") == sys.argv[1] and os.path.exists("/proc/%d" % session.get("pid", 0)):
        print(session["pid"])
        break
EOF
)
if [ -z "$pid" ]; then
    echo "$(date '+%F %T') $what: no session named $name" >> "$log"
    if [ ! -e "$missed" ]; then
        date > "$missed"
        echo "channel-tick: no Claude Code session named \"$name\" runs, so nothing woke it ($what, $(date +%H:%M)). Start it with scripts/channel.sh; this is said once until it runs again."
    fi
    exit 0
fi
rm -f "$missed"

if [ -z "${CLAUDE_CODE_OAUTH_TOKEN:-}" ] && [ -r "$HOME/.config/claude-oauth-token" ]; then
    CLAUDE_CODE_OAUTH_TOKEN=$(cat "$HOME/.config/claude-oauth-token")
    export CLAUDE_CODE_OAUTH_TOKEN
fi
message="$what tick (OS cron, scripts/channel-tick.sh, $(date +%H:%M)): follow $procedure."
cd "$dir" || exit 1
if out=$(timeout 180 claude -p --model haiku --tools SendMessage,ListAgents --strict-mcp-config \
        --no-session-persistence \
        "Use SendMessage with to \"$name\" and exactly this message: \"$message\" Then stop. Do nothing else." 2>&1); then
    echo "$(date '+%F %T') $what: sent to $name ($pid): $(echo "$out" | tr '\n' ' ' | cut -c1-160)" >> "$log"
else
    echo "$(date '+%F %T') $what: FAILED: $(echo "$out" | tr '\n' ' ' | cut -c1-300)" >> "$log"
    echo "channel-tick: sending the $what tick to $name failed: $out"
    exit 1
fi
