#!/usr/bin/env bash
# Starts the Claude Code session that is reached through the Matrix room (docs/CHANNEL.md),
# in a `screen` of its own, and says how to look at it.
#
#   scripts/channel.sh                  start it in a screen of its own, unless it runs
#   scripts/channel.sh here [SESSION]   start it in this terminal instead: in a screen one is
#                                       in already, say. With a session's id, that
#                                       conversation is carried on (leave it first where it
#                                       is open now)
#   scripts/channel.sh stop             end the one in the screen of its own
#
# SMALTINO_CHANNEL_PERMISSIONS=auto gives it Claude Code's "auto" mode in place of "default".
#
# The launcher uses the current user’s home directory and these Claude Code options:
#
# - `--permission-mode default`: whatever needs permission is asked, and the question goes
#   to the room. In the "auto" mode nothing would be asked there.
# - `--allowedTools`: what needs no question. Writing an answer into the room; looking at
#   the repository's state; and the checks and tests, which change nothing outside it.
#   Reading and searching files need none anyway. Everything else is asked in the room:
#   changing files, committing, pushing, publishing, anything on another machine.
# - `--dangerously-load-development-channels server:matrix`: a channel that is not on Claude
#   Code's own list is loaded only this way. Claude Code asks about it once at the start,
#   in the screen: answer there.
# - `--settings` with a SessionStart hook, scripts/channel-session-start.py: at every start,
#   resume and compaction it puts the standing work back into the session's context (the
#   work queue, and the session's scheduled prompts, which die with it, to be made again).
#   `--name smaltino` is the name scripts/channel-tick.sh (the OS cron's ticks) reaches it by.
set -euo pipefail
# Include the locally installed CLI when launched from a non-login shell.
PATH=$HOME/.local/bin:$PATH
name=smaltino-channel
# The bridge is installed in ~/.local/bin (`install -m 755 target/release/smaltino-channel ~/.local/bin/`
# after a build), so that a wiped target/ does not take the channel down; the build is the fallback.
bridge=$HOME/.local/bin/smaltino-channel
[ -x "$bridge" ] || bridge=$(dirname "$0")/../target/release/smaltino-channel

if [ "${1:-}" = stop ]; then
    screen -S "$name" -X quit && echo "stopped" || echo "it was not running"
    exit 0
fi
[ -x "$bridge" ] || { echo "build it first: cargo build --release -p smaltino-channel" >&2; exit 1; }
if screen -ls | grep -q "[.]$name[[:space:]]"; then
    echo "it runs already: screen -r $name"
    # Two of them would be one Matrix account at work in two places at once.
    [ "${1:-}" != here ] || { echo "end that one first: scripts/channel.sh stop" >&2; exit 1; }
    exit 0
fi
# One started with `here` runs outside that screen, and counts as much.
if running=$(pgrep -u "$(id -u)" -f -- "--mcp-config $HOME/.config/smaltino/channel-mcp.json"); then
    echo "a channel session runs already (process $(echo $running)): leave it first, with /exit there" >&2
    exit 1
fi
allowed=(
    mcp__matrix__reply mcp__matrix__typing
    "Bash(git status)" "Bash(git status *)" "Bash(git log)" "Bash(git log *)" "Bash(git diff)" "Bash(git diff *)"
    "Bash(scripts/check.sh)" "Bash(scripts/check.sh *)" "Bash(scripts/cool.sh scripts/check.sh)"
    "Bash(scripts/test-channel.py)" "Bash(scripts/test-channel.py *)"
    "Bash(scripts/test-android.sh)" "Bash(scripts/test-android.sh *)"
)
session=(
    claude
    --mcp-config "$HOME/.config/smaltino/channel-mcp.json"
    --permission-mode "${SMALTINO_CHANNEL_PERMISSIONS:-default}"
    --allowedTools "${allowed[@]}"
    --dangerously-load-development-channels server:matrix
    --name smaltino
    --settings "{\"hooks\":{\"SessionStart\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"$(cd "$(dirname "$0")" && pwd)/channel-session-start.py\"}]}]}}"
)
cd "$HOME"
if [ "${1:-}" = here ]; then
    # In this terminal, in place of this script; a conversation that is named is taken up again.
    [ -z "${2:-}" ] || session+=(--resume "$2")
    exec "${session[@]}"
fi
screen -dmS "$name" "${session[@]}"
echo "started. Claude Code asks two things before it listens: screen -r $name"
echo "(leave it with Ctrl-A, then D)"
