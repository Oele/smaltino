# What a long-lived tab costs

`soak.sh` measures what the web app costs at rest in a tab that has been used much, against
what it costs in a fresh one, with others talking in its rooms all the while. It came from a
report of a tab at 147% CPU after a day of use that went back to nothing when it was loaded
again (December 2026).

    perf/soak.sh OUT-FOLDER [asaroton|synapse]     (from web/, under the heavy-test lock)

It builds the app as it is published (with source maps), serves it, and runs `soak.mjs` in
a Chromium of its own, about half an hour:

- eight others in seven rooms of nine people, one of them encrypted, one with a long history:
  a message every few seconds, typing, read receipts, reactions, now and then an answer;
- **fresh**: a conversation open, at rest (3 minutes);
- **use**: 200 room switches, with mentions chosen from the list, answers, reactions, the
  emoji picker, a message's menu, styled text pasted and edited, a picture laid ready in a
  box (and left there), and going to a far older message from the search and back;
- at rest after that: **in a room**, **at an older message** (the part of a room around a
  message found far back), and **a long room at its end** (read back to its start, then
  followed at its end, as a conversation left open for hours holds all it was told);
- **reloaded**: the page loaded again, at rest.

`SOAK_PLAN=busy` is a shorter one (about seven minutes), for what a conversation costs as it
grows: two of the others talking at once, in a short room (3 minutes), then in the long one,
read back to its start and followed at its end (3 minutes).

`SOAK_DIST=FOLDER SOAK_BUILD_ONLY=1 perf/soak.sh OUT` only builds, into FOLDER; `SOAK_DIST=FOLDER
perf/soak.sh OUT` then measures that build instead of building one: a before and an after that
stay what they were while the sources change, or while a run waits for the lock.

`SOAK_TRACE=1` adds a trace of 8 seconds at the end of the busy plan (`NAME.trace.json`, for
DevTools' Performance panel): in soak.log how often the page was laid out, over how many objects
and for how long each time, what its main thread spent its time on, and what set the layouts and
styles off. `SOAK_CSS='…'` puts style into the page over the app's own, to try what a change of
the style sheet does to the cost before making it.

Every 30 seconds a line in `soak.log` (and the numbers in `samples.jsonl`): the renderer's
CPU from `/proc` (all its threads; the busy ones by name: `CrRendererMain` is the page,
`DedicatedWorker` the core), the main thread's share from DevTools (script, layout, style),
the page's and the worker's JavaScript heap, the renderer's memory, DOM nodes, event
listeners, running animations, messages in the page, and the page's traffic with the core:
requests by kind, updates per minute, streams open and ended, and updates that still came
for a stream after the core had answered that it ended (those on their way when the page asked
to end it apart); then the object URLs kept and made (pictures, files laid ready), and the
addresses written to the tab's icons. In the middle of each phase a 10-second CPU profile of the page
and of the worker (`*.cpuprofile`, for DevTools); `node perf/hot.mjs FILE` lists its hottest
functions, read back through the build's source maps (`dist/`, or SOAK_DIST's). (The worker's
WebAssembly has no names in a published build; what it calls of JavaScript does.)
