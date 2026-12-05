#!/usr/bin/env python3
"""SessionStart hook of the channel session (scripts/channel.sh passes it with --settings).

A Claude Code session acts only when something wakes it: a message, a background task that
ends, or one of its own scheduled prompts. Those scheduled prompts live in the session and
are gone after a restart; a compaction can leave the session thinking there is nothing to
do. So at every start, resume and compaction this hook puts the standing work back into
the session's context:

- the work queue, `.lab/backlog.md`, and the rule never to sit idle while it has work that
  can be started;
- the session's scheduled prompts, from `.lab/channel/crons.json` (local, not in git:
  a list of {"cron", "prompt"}), with the instruction to create any that CronList does
  not show.

It prints the hook's JSON answer (hookSpecificOutput.additionalContext) and always ends
with status 0: a broken hook must not keep the session from starting.
"""

import json
import pathlib
import sys

REPO = pathlib.Path(__file__).resolve().parent.parent
LAB = REPO / ".lab"


def context(source: str) -> str:
    lines = [
        f"Channel session ({source}). Standing work, put back by scripts/channel-session-start.py:",
        f"- The work queue is {LAB / 'backlog.md'} (Running / Next / Waiting / Done)."
        " Never end a turn with nothing running while its Next has an item that can be"
        " started; keep it current at every start, merge and release.",
    ]
    lines.append(
        "- A host scheduler can use scripts/channel-tick.sh to deliver replan or morning"
        " instructions from .lab/channel/ to this session."
    )
    crons_file = LAB / "channel" / "crons.json"
    try:
        crons = json.loads(crons_file.read_text())
    except (OSError, ValueError) as error:
        lines.append(f"- Could not read {crons_file} ({error}): say so in the room.")
        return "\n".join(lines)
    if not crons:
        return "\n".join(lines)
    lines.append(
        "- Scheduled prompts die with the session. Run CronList now. For each job below"
        " that CronList does not show (same cron expression, prompt starting with the same"
        " words), create it with CronCreate, recurring, with exactly this cron and prompt."
        " Don't create a second copy of one that exists."
    )
    for job in crons:
        lines.append(f"  * cron {job['cron']!r}: {job['prompt']}")
    return "\n".join(lines)


def main() -> None:
    try:
        source = json.load(sys.stdin).get("source", "startup")
    except ValueError:
        source = "startup"
    try:
        text = context(source)
    except Exception as error:  # the session must start anyway
        text = f"scripts/channel-session-start.py failed ({error!r}): say so in the room."
    print(
        json.dumps(
            {
                "hookSpecificOutput": {
                    "hookEventName": "SessionStart",
                    "additionalContext": text,
                }
            }
        )
    )


if __name__ == "__main__":
    main()
