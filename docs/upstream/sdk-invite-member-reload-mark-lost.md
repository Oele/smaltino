# The member reload marked after an invitation can be undone, and the next message is not encrypted for the invitee

**Status 2026-12-19** (checked against matrix-rust-sdk `main` 9d1a09c and its issues): Not reported. Nearest: #6384 (closed by #6478, which put the writers of `RoomInfo` under the state store lock; this mark was left out). Not fixed. Priority: medium.
matrix-rust-sdk's CONTRIBUTING (AI policy) forbids issues and comments generated with AI: these are facts
for Sander to write up in his own words.

**What.** After an invitation the SDK marks the room's members as missing, so that they are
loaded again before the next message is sent and that message is encrypted for the invitee
too, also before `/sync` has brought the invitation (the comment says it is there to prevent
UTDs). That mark can be lost, and then the next message is not encrypted for the invitee.

**Where** (line numbers of `main` 9d1a09c; the same code in 0.21.0, which Smaltino vendors).
`Room::invite_user_by_id_without_sharing_history` (also the end of `invite_user_by_id`) and
`Room::invite_user_by_3pid` in `crates/matrix-sdk/src/room/mod.rs` (2170, 2190) call
`Room::mark_members_missing` in `crates/matrix-sdk-base/src/room/members.rs` (68), which sets
`members_synced = false` with `self.info.update_if(..)`, without the state store lock.

**Why it races.** The other writers of `RoomInfo` follow the copy-on-write pattern under that
lock: `update_and_save_room_info_with_store_guard` (`room_info.rs`, 155) takes `clone_info()`,
awaits `save_changes_with_guard`, then sets the copy; the sync processing does the same.
Among them the latest event (`latest_events/latest_event/mod.rs`, 284) and the read receipts
(`event_cache/caches/room/state.rs`, 902), which run on every new event in the room. A mark
made while one of them awaits the store is overwritten when it sets its copy, which still
says `members_synced = true`. The lock is no help to the mark, which never takes it.
`upsert_room_subscriptions` in `crates/matrix-sdk/src/sliding_sync/mod.rs` (954) marks a
newly subscribed room the same way.

**Seen.** In Smaltino's core lab test `someone_is_asked_in_from_a_device_not_verified_yet`:
an invitation while another device of the inviter talks in the room (a message every 20 ms
or so over the plain API), the inviter's `members_synced` and member list read once the
state store lock is free again, with the whole lab test program running beside it on two
homeservers. Against asaroton the mark was lost, with the invitation not yet synced, in
36 of 360 invitations. In a build that only logged that and went on, the message the
inviter sent right after each of the 17 lost marks of 120 runs was undecryptable for the
invitee once joined; it was readable in all the other runs. Against Synapse, where
the invitation took some 1.4 s under that load and fewer events came meanwhile, in none of
120. With the mark taken under the lock, none in 240 under load, nor in 40 alone.

**Suggested fix.** Make the mark take the lock, like every other writer of `RoomInfo`:
for instance an async `Room::mark_members_missing` that does
`self.update_room_info(|mut info| { info.mark_members_missing(); (info, RoomInfoNotableUpdateReasons::empty()) }).await`
(or with the guard the caller already holds), used by both invite functions. The synchronous
`upsert_room_subscriptions` would need to defer its mark, or have the sync processing mark
rooms that are newly subscribed.

**In Smaltino.** The vendored SDK is not changed: the core marks the reload again under the
lock after each invitation it sends (`mark_members_missing` in
[rooms.rs](../../crates/smaltino-core/src/rooms.rs)).
