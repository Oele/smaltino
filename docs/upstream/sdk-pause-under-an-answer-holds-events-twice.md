# A pause that closes the stores under a sync answer leaves its events twice in the event cache

**Status 2026-12-19** (checked against matrix-rust-sdk `main` 9d1a09c and its issues): Reported as #7302 (open, "`SyncService::stop` returns while a sliding sync response may still be processed, so `Client::pause` closes the stores under it"); after #7374 its reporter took what remains for expected behaviour. What follows is a consequence #7302 does not name, for a comment there. Not fixed on `main`. Priority: medium.
matrix-rust-sdk's CONTRIBUTING (AI policy) forbids issues and comments generated with AI: these are facts
for Sander to write up in his own words.

**What.** As #7302 describes, `SyncService::stop` returns while the task that takes in the
last sliding sync answer still runs, and `Client::pause` then closes the stores under it.
Since #7374 the failed writes fail the handling, so the position does not move on and the
server sends the same answer again after the resume. The event cache took that answer's
events into memory the first time; the second time it takes them in once more, and holds
them twice in memory (once in its store). A timeline then shows those events twice, also
when it is built anew from the cache.

**Where** (line numbers of `main` 9d1a09c; the same code in 0.21.0, which Smaltino vendors).
The answer is taken in by a task of its own in `SlidingSync::send_sync_request`
(`crates/matrix-sdk/src/sliding_sync/mod.rs`, 729), which holds the position lock until it is
done; nothing outside the crate can wait for that lock. The event cache pushes an answer's
events into its linked chunk in memory before it writes them to the store, and on the second
delivery it looks for duplicates in the store only (`filter_duplicate_events`,
`crates/matrix-sdk/src/event_cache/deduplicator.rs`).

**Seen.** In Smaltino's core lab test `pausing_and_resuming_twice_and_out_of_order` (it pauses
and resumes six times in a row while another account writes, a message per pause), against
asaroton, eight copies at a time beside the whole lab test program on two homeservers (load
average 30 to 60). In the failing runs the log shows the reader's answer at one `pos` taken in
twice, the first time around the moment the stores closed (in some runs with
`Failed to save the changes ... StoreClosed`), and a dump of the room's event cache shows one
or two events twice in memory and once in the store: 12 failures in 1217 runs, all in one
stretch of heavy load. With the pause waiting for the position lock (below) before it closes
the stores: none in 1175. In a build where the event cache waits 300 ms between taking an
answer's events into memory and writing them to the store, 6 of 8 runs failed so against
asaroton without the wait and none of 8 with it (against Synapse none of 4 either way).

**Suggested fix.** The first one #7302 names: `SyncService::stop` (or `Client::pause`) waits
for the task that takes in the answer, for instance by taking the position lock of the room
list's (and the encryption sync's) `SlidingSync` once the loop has stopped. Separately, the
event cache could look for duplicates in memory too, so that an answer taken in twice never
puts an event in twice.

**In Smaltino.** A change of ours to the vendored SDK, `SlidingSync::wait_until_answer_taken_in`
and `RoomListService::wait_until_answer_taken_in` (they take the position lock and let go of
it; see [vendor/README.md](../../vendor/README.md)), and the core's pause waits on it before
it closes the stores ([pause.rs](../../crates/smaltino-core/src/pause.rs)). The encryption
sync's answer is not waited for this way.
