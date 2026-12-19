# A room forgotten before sync brought the leave comes back, as joined and then as left

**Status 2026-12-19** (checked against matrix-rust-sdk `main` 9d1a09c and its issues): Not reported. Nearest: #205 (closed, 2021: `forget()` did not remove the room from `Client::rooms()`), #7442 (closed by #7511: a forgotten room could not get event caches again). Not fixed. Priority: low.
matrix-rust-sdk's CONTRIBUTING (AI policy) forbids issues and comments generated with AI: these are facts
for Sander to write up in his own words.

**What.** `Room::leave` marks the room as left on the device as soon as the server accepts the
leave, before sync brings it. A room forgotten in between (with `Room::forget`, or by
`Room::leave` itself, which forgets an invitation it declines) is set up on the device again
by the sliding sync answer that brings the leave: first as joined, while that answer is taken
in, then as left. So a room the user forgot, or an invitation the user declined, is back among
the client's left rooms, with its state stored again, and `Room::forget` called on it meanwhile
is refused because the room is "joined".

**Where** (line numbers of `main` 9d1a09c; the same code in 0.21.0, which Smaltino vendors).
`Room::leave_impl` in `crates/matrix-sdk/src/room/mod.rs` calls `BaseClient::room_left` (459)
and then, for an invitation, `Room::forget` (463). `Room::forget` (3862) calls
`BaseClient::forget_room` (`crates/matrix-sdk-base/src/client.rs`, 1136), which removes the room
from the store and from the in-memory map (`store/mod.rs`, 402). Nothing remembers that the room
was forgotten. The sliding sync processor (`response_processors/room/msc4186/mod.rs`, 297)
then meets the room in the answer, does not know it, and calls
`store.get_or_create_room(room_id, RoomState::Joined)` ("a new unknown room is assumed to be
joined"), which puts it into the map as joined at once; the own leave in `required_state` makes
it left when the room info is saved at the end of the answer.

**Seen.** In Smaltino's core lab tests, sliding sync against Synapse and against asaroton:
- A room left and forgotten right away (as soon as `Room::leave` returned), the room looked at
  every 100 ms for two seconds after: back on the device, as left, in 4 runs of 4 against
  Synapse and in 3 of 4 against asaroton (in one run against each, it was seen as joined first).
- An invitation declined with `Room::leave`: back as left within 100 ms in 3 runs of 3 against
  Synapse and 1 of 3 against asaroton; in a test of its own
  (`a_declined_invitation_stays_out_of_the_rooms_left`, the room looked at every 100 ms for
  two seconds after `Room::leave` returned), back as left in 6 runs of 6 against each.
- With the whole lab test program running beside it, a second forgetting of the same room
  (expected to find no room; Smaltino looks at `Room::state` before it calls `Room::forget`)
  came while the answer was being taken in and found the room joined.
Waiting, before forgetting, until sync has brought the own leave: back in none of 8 runs
alone (4 against each server). Declining by sending the leave without `Room::leave`, and
forgetting the room once sync has brought the leave: back in none of 12 runs alone (6 against
each server), nor in 221 runs beside the whole lab program on both servers (88 against Synapse,
133 against asaroton). Sync brought the decline 150 to 250 ms after it was sent against
Synapse and 500 to 600 ms against asaroton alone; beside the whole lab program, 0.2 to 4.5 s
(half of them within 1.6 s) against Synapse, 0.1 to 2.1 s (0.3 s) against asaroton.

**Suggested fix.** Either do not let an answer set up again a room the client forgot unless the
answer brings the user back into it (the base client remembers the rooms forgotten during the
session, and drops updates for them whose own membership is leave or ban), or have
`Room::forget` wait for the leave as below; and `Room::leave` forget a declined invitation only
once sync has brought the decline. Separately, the processor could read the own
membership from `required_state` before it puts a new room into the map, so that no reader
ever sees a room it was never in as joined.

**In Smaltino.** The vendored SDK is not changed: the core's `forget_room`
([left.rs](../../crates/smaltino-core/src/left.rs)) waits up to ten seconds until the own leave
has come through sync before it forgets the room. Since 2026-12-19 an invitation is declined
there too (`decline`), not with `Room::leave`: the core sends the leave itself, leaves the room
as it is until sync has brought the decline (up to ten seconds), and forgets it then. Where the
server refuses the leave, or sync is later than that, it falls back to `Room::leave`, which can
still bring the room back.
