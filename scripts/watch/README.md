# The watch job

Once a week it gathers what changed around smaltino, has the selected analyst check it against the code,
and saves a digest for the maintainer. The job only reads the sources and writes a local report.

## What it reads

| Source | From | Why |
|---|---|---|
| `sdk` | matrix-rust-sdk: releases, merged pull requests (those touching a file we patch first, with their text), new issues, advisories | when a patch of ours in `vendor/` can go, what a new release fixes or breaks |
| `spec` | matrix-spec releases; proposals in, or through, their final comment period; merged ones | what a client must do differently |
| `synapse` | release notes and that release's part of the changelog, never code | changes clients see; the soak already runs the newest release |
| `element` | release notes of Element X and Element Web, never code (AGPL) | what users of the other apps just got |
| `deps` | `cargo audit`, `pnpm audit --prod`, LiveKit's Android and Swift releases | advisories for what we ship |
| `deadlines` | Google Play's target API page, Apple's upcoming requirements, Xcode on the Mac | store rules with a date |
| `soak` | the week's soak reports and the failures in the kept loop logs, counted per test | flakes that one night does not show |

## A run

1. `collect.py` writes one Markdown file per source into
   `~/.local/state/smaltino-watch/runs/<date>/material/`, without a model. A source that
   fails writes its error, and the digest says so.
2. At the start of analysis, `analyse.py` reads `agents-sessions backend smaltino`.
   Claude uses its read, search and file-list tools. Codex reads collected Markdown,
   collection status and committed source through the local tools in `evidence.py`.
   Both answer the same `analyst-prompt.md` and the runner validates the answer against
   `findings.schema.json` before it is handed to the publisher. A failed analysis leaves
   the cursor in place and the material available for a retry.
3. `findings.py publish` keeps the findings in `~/.local/state/smaltino-watch/findings.json`
   (outside git; a finding seen again gets the week's news added) and writes `digest.md`.
   Only then does the next run's starting point move. `latest` points at the run.

Read `latest/digest.md` and manage findings with `findings.py list`, `show KEY` and `close KEY why`.

## Running it

    scripts/watch/watch.sh                   # a full run
    scripts/watch/watch.sh --dry-run         # preview the digest
    scripts/watch/watch.sh --skip deps       # leave sources out (comma separated)
    scripts/watch/watch.sh --resume RUN_DIR  # analyse material already collected

A dry run keeps the collected material, log and digest in the run directory.
Only a full run updates the saved findings, the collection cursor and `latest`.

Use `agents-sessions switch smaltino codex` or `agents-sessions switch smaltino claude`.
The next analysis, including a retry with `--resume`, follows the session. A standalone
installation without the manager uses Claude. Both paths need Python's `jsonschema` package
and have a 40-minute timeout. `SMALTINO_WATCH_BUDGET` (USD, default 8) and
`SMALTINO_WATCH_MODEL` configure Claude. Codex uses its account quota and CLI default
model, or `SMALTINO_WATCH_CODEX_MODEL` when set. Cron mails a failure to the owner.
