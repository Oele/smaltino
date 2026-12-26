# Vendored dependencies

Nearly all of Smaltino's Matrix work comes from the Matrix Rust SDK, which its makers
maintain at their pace and which takes no pull requests written by an AI. So since
2026-11-22 the whole SDK is here, at a pinned version: every
matrix-rust-sdk crate the workspace builds, and the ruma-client-api it uses. Each is the
crate as published on crates.io, swapped in by `[patch.crates-io]` in the root
`Cargo.toml`. Our own changes on top are kept small, and each is listed below with why it
is there and when it can go. Changes to encryption (matrix-sdk-crypto, vodozemac) only
where they must be.

| Folder | Version | Licence | Changed by us |
| - | - | - | - |
| `matrix-sdk/` | 0.21.0 | Apache-2.0 | yes, below |
| `matrix-sdk-base/` | 0.21.0 | Apache-2.0 | yes, below |
| `matrix-sdk-common/` | 0.21.0 | Apache-2.0 | yes, below |
| `matrix-sdk-crypto/` | 0.21.0 | Apache-2.0 | yes, below |
| `matrix-sdk-indexeddb/` | 0.21.0 | Apache-2.0 | no |
| `matrix-sdk-sqlite/` | 0.21.0 | Apache-2.0 | yes, below |
| `matrix-sdk-store-encryption/` | 0.21.0 | Apache-2.0 | no |
| `matrix-sdk-ui/` | 0.21.0 | Apache-2.0 | yes, below |
| `ruma-client-api/` | 0.26.0 | MIT | no |

What a copy holds: the published crate as cargo unpacks it into its registry, without its
tests, benches, examples, unreleased changelog fragments (`changelog.d/`), proptest
regressions, and cargo's own files (`.cargo-ok`, `.cargo_vcs_info.json`, `Cargo.lock`,
`Cargo.toml.orig`); its manifest without the `[[test]]`, `[[bench]]` and `[[example]]`
sections that would point at what is left out. Nothing else is touched. The copies are not
members of the workspace (`exclude` in the root `Cargo.toml`), so their own tests,
formatting and lints are not ours to run.

Our changes to a crate are also kept as a diff beside it, `NAME.patch`, to be applied with
`patch -p1` in `NAME/`. A file with a change of our own says so at its top and points here;
an upstream commit taken over as it is does not.

## Rooms left while the app was closed

A fresh sliding sync can omit rooms the account left while the app was closed.
The SDK then keeps the joined membership from disk. After the first successful
sync of a restored account, Smaltino compares its cached joined rooms with the
server's joined list. For rooms missing there, a filtered initial sync can return
the account's departure event. The SDK saves that event and the new membership
together if the cached membership still matches the one checked. The local
change can go when the upstream SDK reconciles these rooms on a fresh sliding sync.

## Retrying a picture download

`matrix-sdk/src/media.rs` adds `refresh_media_content` for a picture the browser
cannot decode. A retry fetches fresh bytes and updates the same cache entry on
success. An older in-flight response for the same cache key cannot overwrite
the retry, even if it arrives after the new image is displayed. The browser
tracks this order only while downloads are active. Media awaiting upload
keeps its local copy. Since 0.21.0, where `get_media_content` gives a
`GetMediaContentRequest` to await (#7593), the refresh is a flag of that request,
and `refresh_media_content` gives one with the flag set. This change can go when
the upstream media API supports refreshing a single cached file.

## MatrixRTC membership on Lattice

In the room timeline Lattice v0.2.40 marks a retained membership with
`sticky.duration_ms` and reports its remaining lifetime in
`unsigned.sticky_duration_remaining_ms`. The matrix-sdk-base patch reads these
fields as well as their MSC4354 names so the room's sticky map includes the
participant until expiry. This patch can go once the upstream SDK reads both spellings.

The matrix-sdk-ui room list and full room subscriptions request `m.rtc.slot` and
`org.matrix.msc4143.rtc.slot` with both room-call keys, `m.call#room` and
`m.call#ROOM`. This lets a client with an empty cache recognize an explicitly
closed call slot even when its state event is older than the timeline it receives.
The local change can go once the SDK requests these states by default.

## Moving to a new release

`scripts/vendor-sdk.sh VERSION` does the copying: it takes the SDK's crates at `VERSION`
from crates.io (checked against the checksums of crates.io's index), and the newest
ruma-client-api that the ruma of the new matrix-sdk-base accepts, copies them over the
folders here as described above, applies each `NAME.patch`, raises the versions our
manifests ask for, lets cargo resolve the lock file, and says which patches did not apply.
It refuses to start while anything here or in a manifest is not committed, because it
overwrites it.

Then:

1. For each patch that did not apply: mend the change by hand in `NAME/` (the hunks that
   failed are in `.rej` files beside the files they were for; delete those when done), and
   run `scripts/vendor-sdk.sh diff`, which makes every `NAME.patch` anew from what the
   copies have that the published crates of the same version have not.
2. A patch the script says looks applied already is probably in the release: check, and
   if so delete the patch and its entry below.
3. Look through the entries below for changes whose "when it can go" has come.
4. Build, mend our own code where the SDK changed, and run `scripts/check.sh`.
5. Update the table above.

`scripts/vendor-sdk.sh diff` is also what keeps the patches true after changing a copy
here: run it before committing such a change.

Learnt on the move to 0.20.0 (2026-12-01):

- "It looks applied already" is said of a whole crate when one file's hunks were found
  applied; the crate's other files can have hunks that failed (their `.rej` files) or that
  went in. Look at every `.rej`, and at each file's diff against the published crate.
- A file our patch adds that the new release has too is not refused: `patch` puts our copy
  in front of the release's, in the same file. Look at each file a patch adds.
- A hunk that went in "with fuzz" can sit in the wrong place: read it.
- vermiculatum (`vermiculatum-matrix-sdk`, a dependency of the core) asks for matrix-sdk
  itself, at one release: it has to move to the new release before this repository can.

### The move to 0.20.1 (2026-12-18)

0.20.1 (published 2026-12-17) is 0.20.0 with six security fixes and nothing else; ruma,
vodozemac and ruma-client-api stay where they were, and vermiculatum's `^0.20.0` takes it as
it is. Each fix is about what a malicious homeserver could do:

| Advisory | Crate | What 0.20.0 let a server do |
| - | - | - |
| [GHSA-45gv-27rj-p9hg](https://github.com/matrix-org/matrix-rust-sdk/security/advisories/GHSA-45gv-27rj-p9hg) (critical) | crypto, `verification/requests.rs` | swap a comparison of emoji under way for one of its own, with a second beginning in the same request |
| [GHSA-847h-2gmw-xp5h](https://github.com/matrix-org/matrix-rust-sdk/security/advisories/GHSA-847h-2gmw-xp5h) (critical) | crypto, `verification/qrcode.rs`, `requests.rs` | have its own master key trusted in a QR verification between the account's devices |
| [GHSA-5wm5-prvm-whmh](https://github.com/matrix-org/matrix-rust-sdk/security/advisories/GHSA-5wm5-prvm-whmh) (critical) | matrix-sdk, `encryption/identities/users.rs`, `room/mod.rs` | have a room's history handed over (MSC4268) by the invitation the SDK sends with a request to verify someone |
| [GHSA-88h7-52fr-r3r8](https://github.com/matrix-org/matrix-rust-sdk/security/advisories/GHSA-88h7-52fr-r3r8) (critical) | crypto, `types/cross_signing/` | add a key of its own to an identity's master key, which a comparison of emoji then trusted |
| [GHSA-f7mj-mq4w-h54w](https://github.com/matrix-org/matrix-rust-sdk/security/advisories/GHSA-f7mj-mq4w-h54w) (critical) | crypto, `store/mod.rs` | have the identity it gives trusted when the recovery key is entered, by keeping the identity's keys back |
| [GHSA-pmx6-3xfv-mh87](https://github.com/matrix-org/matrix-rust-sdk/security/advisories/GHSA-pmx6-3xfv-mh87) (medium) | matrix-sdk, `client/mod.rs` | have a new encrypted room taken for an unencrypted one, by keeping its encryption back |

Besides, the crypto crate's `VerificationStore::get_identities` now refuses to start or go
on with a verification while this device's private cross-signing keys do not match the
account's identity, and a device shows a QR code that vouches for the identity only when it
holds the identity's master key.

`scripts/vendor-sdk.sh 0.20.1` applied every patch here as it was: no hunk failed or needed
fuzz; two of matrix-sdk's (`client/mod.rs`) and two of the crypto crate's (`store/mod.rs`,
`verification/mod.rs`) went in a few lines further down. Those are the three files that
0.20.1 changes and our patches change too, each in another function: in `client/mod.rs`
0.20.1 changes `create_room`, ours the client's fields, `send_inner` and `pause`; in
`store/mod.rs` 0.20.1 changes `import_cross_signing_keys`, ours `import_secrets_bundle`
(the backup key's mark); in `verification/mod.rs` 0.20.1 changes `get_identities`, ours
`request_missing_secrets` (the same mark). None of our changes overlaps a fix, so none was
adapted. The fix for the second beginning sits beside ours for a beginning in a request that
has ended (below): 0.20.1 ignores a beginning in a request that is still kept once its
comparison has gone past the start, ours one that comes after the request was removed.
The patch files were made anew (`scripts/vendor-sdk.sh diff`), which also writes back the
blank context lines that a hand edit had taken out of `matrix-sdk-base.patch` and
`matrix-sdk.patch`; applied to the published crates they give the copies here exactly.
Every "when it can go" below still stands: 0.20.1 changes nothing that any of them waits
for (looked at on 2026-12-18).

What it changes for Smaltino, each with a test that fails on 0.20.0
(`crates/smaltino-core/tests/faults.rs` and `lab.rs`):

- `App::recover` fails with `Error::RecoveryWithoutIdentity` where the key is right but the
  identity's keys did not come with it, since the SDK no longer trusts the identity then
  and says nothing of it (`a_recovery_key_without_its_identity_proves_nothing`).
- A second beginning in a comparison under way is ignored
  (`a_second_beginning_does_not_replace_a_comparison_under_way`; on 0.20.0 the comparison
  never came to an end).
- A new encrypted room is encrypted here whatever the server says of it
  (`a_new_room_is_encrypted_when_the_server_keeps_its_encryption_back`); the core's own
  wait for the room's encryption (`confirm_encrypted`) now returns at once. Smaltino sent
  nothing unencrypted on 0.20.0 either: that wait refused the message after ten seconds
  with `Error::EncryptionUnconfirmed`, where 0.20.1 sends it encrypted.
- Asking someone who left the direct chat to verify asks them back without the chat's
  history (`asked_back_to_verify_without_the_history`; on 0.20.0 the room's keys were
  uploaded with the invitation).

Smaltino verifies by emoji only, so the QR fix does not reach it; the fix for a master key
with more than one key works inside the SDK's handling of identities, with nothing of
Smaltino's in between.

### The move to 0.21.0 (2026-12-18)

0.21.0 (published 2026-12-17, the same day as 0.20.1) holds 0.20.1's six security fixes: the
diff from the published 0.20.0 to 0.20.1 finds every one of its hunks applied already in
0.21.0. Beside them it brings what upstream's `main` gathered since 0.20.0. Of the companion
crates, ruma stays at 0.18.0 and ruma-client-api at 0.26.0; vodozemac goes from 0.11.2 to
0.12.0 (matrix-sdk-crypto asks for it), and rusqlite from 0.41.1 to 0.43.0 (libsqlite3-sys
0.40.0, with SQLite 3.54.1 as before). vermiculatum moved first: the core pins its revision
218b987, which asks for `^0.21.0`.

`scripts/vendor-sdk.sh 0.21.0` applied the patches of matrix-sdk-base and matrix-sdk-common as
they were, and found the hunks of four upstream pull requests that we had taken over applied
already: #7570 (matrix-sdk-ui), #7551 and #7511 (matrix-sdk), and #7580 (matrix-sdk-indexeddb,
with its part in matrix-sdk-crypto's tests). Each is in 0.21.0 as we had it, and its entry
went ("Gone with the move to 0.21.0", below); matrix-sdk-indexeddb is as published now. As
their entries foresaw, two of their files would have come in twice: `patch` put our copy of
`src/timeline/tests/tasks.rs` in front of the release's (in the later form upstream gave the
test), and the hunk that adds `StateLock::clear_and_remove` to `event_cache/states/mod.rs`
went in a second time beside the release's; both were taken out.

Three changes of ours were mended where 0.21.0 changed what they build on:

- `src/media.rs` (a picture's retry, at the top): `Media::get_media_content` is no longer an
  `async fn` but gives a `GetMediaContentRequest`, whose `IntoFuture` does the work (#7593,
  download progress); the three hunks in its body failed. The refresh is now a flag of that
  request, and `refresh_media_content` gives a request with it set; callers still `.await`
  it.
- `src/client/archived_rooms.rs` (rooms left while the app was closed, at the top):
  `RoomMembersUpdate::Partial` is a struct variant (#7611); it is sent with
  `power_levels_changed: false`.
- `src/event_cache/caches/thread/pagination.rs` (a thread's history): `BackPaginationOutcome`
  says whether it came from the network (#7620); the outcome of our page of known events
  does.

No other hunk failed. Three went in with fuzz, each read and in its place: the note at the top
of matrix-sdk-base's `client.rs`, a test's in matrix-sdk's `send_queue/mod.rs` (its sender is
`User::Bob` now), and the room list's in matrix-sdk-ui's `room_list_service/mod.rs`, where a
list's one range is set with `range` (#7522; `add_range` is gone). Every other "when it can go"
below still stands: each of those patches applied with none of its hunks found applied
already, and 0.21.0's changelogs name none of the issues and pull requests they wait for
(looked at on 2026-12-18; also jiff 1.1.1 still has no monotonic clock in a browser). The
patch files were made anew (`scripts/vendor-sdk.sh diff`).

Smaltino's own code needed two changes: `woken.rs` makes the media request a future for its
timeout (`into_future`), and `tests/sliding_sync_v4.rs` gives its lists their range with
`range`. The apps' bindings are unchanged.

QR sign-in: 0.21.0 drops `with_msc4388_support()` (which Smaltino never called) and picks the
variant of a generated code itself (#7420): MSC4388 where the homeserver offers it, MSC4108
otherwise. It does so only with the feature `unstable-msc4388`, which neither the core nor
vermiculatum switched on at first; without it, as on 0.20, a generated code is MSC4108's, and a
code of MSC4388 is read but not taken: the core said one shown by a device signed in is no
sign-in code, and the SDK gives up on one shown by a new device (`UnsupportedQrCodeType`).

Since then the core switches the feature on (its `Cargo.toml`; the browser's build has it too),
and takes a code of MSC4388 shown by a device signed in (`qrlogin.rs`: the homeserver is the
code's base URL, as the SDK's own tests have it). A code shown here is then MSC4388's where the
server's rendezvous says it can be created (`GET .../io.element.msc4388/rendezvous`), and
MSC4108's where the server answers that it does not know it (404, 403 or `M_UNRECOGNIZED`); where
that question fails otherwise, the SDK falls back to MSC4108 only if `/versions` offers it.
`crates/smaltino-core/tests/qr.rs` signs in both ways round with each: MSC4388 against the OAuth
lab, MSC4108 through a proxy in front of it that answers MSC4388's requests as such a server.

Renewals: a request refused with an access token the client no longer holds (a renewal came
between the request and its answer) goes again with the current one, where 0.20 renewed once
more for it (#7576, `handle_unknown_token_error` in `src/client/futures.rs`). The core's own
requests past the SDK do the same (`renewals::renewed_since` in smaltino-core), and
`crates/smaltino-core/tests/renewing` holds both to it, against the OAuth lab and MAS: such a
late refusal costs no second renewal, and requests refused at the same moment make one. A
later SDK that changes this fails those tests.

## matrix-sdk-ui 0.21.0 + waiting for the room list page size

The dynamic room list polls its page limit on every list update. In 0.20.0 an unchanged
`eyeball::Subscriber<usize>` appends the same task's waker on every pending poll and keeps
those references until the limit changes. Smaltino sets the SDK limit once and paginates
its filtered list itself. In a Chromium lab run over five rooms, the SDK's waker buffer
grew from 16 to 32 KiB between switches 600 and 1,200 and kept that capacity after a
minute idle.

`src/room_list_service/room_list.rs` uses a Tokio watch receiver for this limit. Each
filter starts with its initial page, then receives the latest change to the limit. The
watch stream retains one waiter and releases it when the filter drops its adapter. The
same workload showed no growth from the page-limit waiter. A native test polled the
list 513 times while it was waiting, then requested one more page. The task woke once
with this patch and 513 times with the original code. Remove this patch when a
released SDK handles repeated polls with one waiter. Upstream still used the original
observable on 2026-12-04. [Upstream room list at 190527d7f](https://github.com/matrix-org/matrix-rust-sdk/blob/190527d7f31d5b5b75b23f3fc03ef9210a4c50ae/crates/matrix-sdk-ui/src/room_list_service/room_list.rs)

## matrix-sdk-ui 0.21.0 + a sync that keeps failing waits before it starts again

Ours, added on 2026-11-23, in `src/sync_service.rs` (which says so at its top); about a hundred
lines in `matrix-sdk-ui.patch`. Not upstream: 0.20.0 restarts the same way (it only waits
longer, a second, between failed `/versions` requests, #7484, and no longer goes offline on
an access token that was revoked, #7425, which this change leaves as it is).

Why it is needed: in offline mode, which Smaltino uses, the sync service's supervisor stops
both syncs (the room list's and the encryption sync) when one fails, waits for `/versions`
to answer, and starts both again. After a network failure that is right: the sync's
requests were retried with a growing wait before the failure came through. But a failure
the server gives every time while `/versions` works was a tight loop: an answer that cannot
be read (no retries for that) ended the sync at once, `/versions` answered at once, and the
same request went out again, hundreds of times a second for each client. Seen with the
lab's Lattice 0.2.5, whose answers to the encryption sync could not be read: 554 requests
in 15 seconds from one client; the room list's connection, stopped each time with its
request still out, sent the same `pos` with `timeout=0` again and again (its timeout while
it starts over).

What it does (`Restarts`): a sync that fails again without having taken in an answer since
the last start waits before the next start: a second after the second such failure in a
row, twice as long after each one after that, up to a minute. A failure after an answer
starts the count anew (so a network failure after a good while waits no longer than
before). An expired session (`M_UNKNOWN_POS`) is no failure: it did not count, and since
2026-12-22 the supervisor begins it anew at once (#7650, the entry below), unless it keeps
expiring: from the third expiry in a row with no answer in between it counts as a failure
here (our guard, also below). The wait is part of the offline mode's wait for `/versions`, so
stopping the service is not held up by it. `a_sync_whose_answers_cannot_be_read_backs_off`
in `crates/smaltino-core/tests/sliding_sync_v4.rs` counts the requests (about 2,700 in five
seconds without the change, four with it).

When it can go: when a release of matrix-sdk-ui waits before starting a failing sync again
by itself. Upstream on 2026-12-04: not yet. `main` of 2026-12-03 (f039892ab) restarts as 0.20.0
does (`sync_service.rs` unchanged since). The maintainers agreed to add such a wait, as a state of
the sync service, in [#6505](https://github.com/matrix-org/matrix-rust-sdk/issues/6505) ("Sync
service exponential backoff", open since 2026-04-27), with no pull request yet.
[#7370](https://github.com/matrix-org/matrix-rust-sdk/issues/7370) (open) reports a loop of the
same shape from Element X, the same `pos` sent several times a second for days, with another
cause suspected; a wait would slow such a loop, not end it.
Looked at again on 2026-12-22: `main` (0b5a3e131) has changed `sync_service.rs` only by #7650
since (the entry below), and #6505 is still open.

## matrix-sdk-ui 0.21.0 + matrix-org/matrix-rust-sdk#7650: an expired sync session is begun anew at once

Upstream pull request 7650, merged on 2026-12-18, the day after 0.21.0 was published, and in no
release yet (crates.io's newest is still 0.21.0 on 2026-12-22); taken over on 2026-12-22. Its
hunk in `src/sync_service.rs` is word for word upstream's (`main` has it as 91dd45e5a); its
changelog fragment and its integration tests are left out (the copies have none).
`matrix-sdk-ui.patch` holds it beside `Restarts` (the entry above), whose loop it changes.

What it does: when one of the two syncs is told that the server no longer knows its session
(`M_UNKNOWN_POS`), the supervisor stops both and expires both sessions, as before, and then
starts both again at once, without touching the service's state; a stop asked for meanwhile
is still heard. Before, an expiry went the way of a failure: in offline mode, which Smaltino
uses, the state went to `Offline`, the supervisor asked `/versions`, and the state went back to
`Running` once that answered (without offline mode it ended in `Error`). An expiry begun anew
at once no longer reaches `Restarts`, so `Restarts::after`'s own check for one went.

Ours beside it, not upstream's (added on 2026-12-22, `Restarts::expired_at_once`): a session
that keeps expiring is not begun anew at once for ever. Two expiries in a row are, as
upstream has it; from the third in a row in which the sync whose session expired took in no
answer since the start before, the expiry goes the way of a failure as before #7650:
`Restarts` counts it and waits (none, then one, two, four seconds and so on, up to a minute),
and in offline mode the state goes to `Offline` and the supervisor asks `/versions`. An answer
of that sync starts the count anew; only its answers count, since the other sync's new
session is answered at once every time. Why: a server that says the session expired even to
a new session's first request, which has no `pos` to be unknown, made #7650 a loop without a
pause; a homeserver that is still being worked on can, and a production server expired
sessions every few minutes when this came. In the lab, with every
request of the room list told so, the room list's sync asked 72 times in 0.1 seconds without
the guard (asaroton; 68 on Synapse), the encryption sync reaching the server just as often;
with it, seven times in ten seconds (`a_session_that_keeps_expiring_is_not_begun_anew_in_a_loop`
in `crates/smaltino-core/tests/faults.rs`, which also has the sync go on once the server
answers again). A server that answers one request of each new session and then says it
expired again is not caught by this: that sync took in an answer each time.

Why it is needed: the core passes the state on to the apps as it is (`SyncState::Offline`),
which then said "Offline. Reconnecting…" for at least a round trip to `/versions`, and a call
took it for an outage, patient with the other's absence for twelve seconds after it
(`calls.rs`, `BACK_AFTER_AN_OUTAGE`). A server forgets a session when it restarts, or when it
lets go of a connection; since the evening of 2026-12-21 a production server did so about every
eight minutes for each app. `an_expired_sync_session_is_no_outage` in
`crates/smaltino-core/tests/faults.rs` has the room list's session expire and then the
encryption sync's, with `/versions` answering two seconds late; without the change it fails on
both lab servers, the state going to `Offline` and back to `Running` after each expiry.

The core asked for the rooms it wants in full again on the change of state that this takes
away, so the change goes with one in matrix-sdk (the next entry), without which a new session
went on without them.

When it can go: at the move to the first release of matrix-sdk-ui that holds #7650 (its
changelog: "`SyncService` now restarts straight away when the sliding sync session
expires"). `scripts/vendor-sdk.sh` will then find this hunk applied already, but for its
`if`, where our guard asks `Restarts::expired_at_once` too: that line and the hunks of
`Restarts` in the same loop have to go in around upstream's: read them. The guard can go when
upstream waits before beginning a session that keeps expiring anew (#6505's back-off, if it
covers expiries), or when no server Smaltino meets says a new session expired.

## matrix-sdk 0.21.0 + an expired sliding sync session keeps its room subscriptions

Ours, added on 2026-12-22, in `src/sliding_sync/mod.rs` (which says so at its top):
`SlidingSync::expire_session`, and its unit test about that
(`test_room_subscriptions_are_kept_when_session_expires`); about thirty lines in
`matrix-sdk.patch`. Not upstream: `main` of 2026-12-21 (0b5a3e131) clears the room
subscriptions on an expiry, as 0.21.0 does, and leaves it to the app to subscribe again.

Why it is needed: the core asks for a few rooms in full (the conversation that is open, those
read just before it, a call's, one that rings: `full_rooms.rs`). An expired session forgot
them, and the core asked for them again whenever the sync service's state changed, which an
expiry made it do (offline, then running) while the syncs were stopped: the new session's
first request had them. With #7650 (the entry above) the state no longer changes, and the
syncs start again at once. Without this change the new session went on without those rooms,
and the open conversation came as a room of the list only, its newest event alone and
"limited", which the event cache can take for a gap and drop the rest for (see
`an_expired_sync_session_leaves_the_open_conversation_whole`). The core asking again on
another sign would come after the new session's first request, and the answer to that one is
what counts. Now an expiry keeps the subscriptions, so that the new session asks for those
rooms from its first request on; their rooms' members are marked as missing, so that they are
fetched again, as when the core subscribed to them anew after an expiry. The core still asks
for them whenever the sync stops or starts, which changes nothing where nothing changed.
`an_expired_sync_session_is_no_outage` looks at the first request of each new session: with
#7650 alone it asked for no room in full (`room_subscriptions` null) on both lab servers;
with this change it asks for the open conversation.

When it can go: when a release of matrix-sdk keeps room subscriptions through an expiry, or
gives an app a way to have rooms asked for in a new session's first request. Upstream on
2026-12-22: no issue or pull request about it found.

## matrix-sdk-crypto 0.21.0 + a mark on the key of a backup that was switched off

`matrix-sdk-crypto/` has this change of our own, which is not upstream. There is no upstream
fix yet (none in 0.20.0); the fault is reported as matrix-org/matrix-rust-sdk#7493, so that issue is the one to follow. `matrix-sdk-crypto.patch` beside it is that
change as a diff: about fifty lines in `src/backups/mod.rs`, `src/store/mod.rs` and
`src/verification/mod.rs`, each of which says at its top that it was changed.

Why it is needed: a device whose backup was replaced from elsewhere keeps the old backup's
key, and after a verification the SDK asks the other device for the backup's key only if it
holds none, so comparing emoji with a device that has the new key changed nothing
(matrix-org/matrix-rust-sdk#7493). The stores cannot delete a
backup key. So the change marks the stored key, with a custom value in the crypto store,
when the backup it belongs to is switched off; takes the mark away when a key is saved; and
counts a marked key as missing when a finished verification asks for secrets. The SDK then
gets the new key from the other device and switches the backup on, as it does for a device
that never had one. `a_backup_replaced_by_another_client` in
`crates/smaltino-core/tests/lab.rs` fails without the change.

When it can go: when the SDK asks for the key of a replaced backup by itself (#7493 fixed in
a release, and the test passes without the change). Upstream on 2026-12-04: #7493 is open, with
no answer and no pull request, and `backups/mod.rs` in `main` of 2026-12-03 is as in 0.20.0. Two
other files of the change have moved on there, and the patch still applies to them (a dry run):
`verification/mod.rs`, where 2ca597a72 (2026-12-02) asks for the dehydration key's secret in
`request_missing_secrets` right below the backup key, the lines this change edits; and
`store/mod.rs` (the dehydration key in secret export and import).
Looked at again on 0.21.0 (2026-12-19): its `request_missing_secrets` still asks for the
backup's key only where none is held. With the change taken out,
`a_backup_replaced_by_another_client` failed on both lab servers (the recovery of the device
that held the old key stays incomplete after the emoji); with it, it passes. #7493 is still
open, with no pull request.

## matrix-sdk-crypto 0.21.0 + a done that arrives before the MAC it follows

Ours, added on 2026-12-01, in `src/verification/sas/inner_sas.rs` and
`src/verification/sas/sas_state.rs` (each says so at its top); about a hundred lines in
`matrix-sdk-crypto.patch`, beside the change above. Not upstream: 0.20.0 and its `main` drop
such a done as well (looked at on 2026-12-01), and no issue about it was found; not reported yet
(`docs/upstream/sdk-verification-done-before-its-mac.md`).

Why it is needed: in a comparison of emoji, a device sends its MAC the moment its user
confirms. When the other device's MAC reaches it while its own is still on the way, the
SDK queues its `m.key.verification.done` and sends it with the next batch of queued
requests, beside the MAC, and the two can reach the server in either order. The SDK on the
other side dropped a done that came before the MAC, and after the MAC waited for one for
good: that device stayed at "waiting for the other device" (the core's `Confirmed`) until
the SDK gave the verification up as timed out a minute later, while the first device said
done, and it never got the account's secrets. The change keeps such a done in the
`Confirmed` state and counts it once the MAC has come and checks out; this device's own
done still goes out. `a_verification_done_that_arrives_before_its_mac_still_ends_it` in
`crates/smaltino-core/tests/faults.rs` forces that order and fails without the change;
`verification_request_from_a_device_the_receiver_was_not_told_of` met it now and then on a
busy machine.

When it can go: when a release of matrix-sdk-crypto keeps a done that comes before the MAC
(the test passes without the change). Upstream on 2026-12-04: not yet (`inner_sas.rs` and
`sas_state.rs` in `main` of 2026-12-03 as in 0.20.0); no issue or pull request about it found.
Our own SDK sending its done only after its MAC (the
entry below) is not enough: other apps on the same SDK, Element X among them, send the way
described.

## matrix-sdk-crypto and matrix-sdk 0.21.0 + our done goes out behind our MAC

Ours, added on 2026-12-01, in matrix-sdk-crypto's `src/verification/sas/mod.rs` and
`src/verification/machine.rs`, and matrix-sdk's `src/encryption/verification/sas.rs` (each
says so at its top); about 140 lines in `matrix-sdk-crypto.patch` and 60 in
`matrix-sdk.patch`. Not upstream: 0.20.0 and its `main` send the done the same way (looked
at on 2026-12-01); not reported yet (`docs/upstream/sdk-verification-done-before-its-mac.md`).

Why it is needed: the other half of the entry above. When the other device's MAC reaches
ours while our MAC is still on its way, the crypto machine queues our
`m.key.verification.done` with its outgoing requests, and a sync sends those beside the MAC
that `SasVerification::confirm` sends by itself, so the done can reach the other device
first. The entry above has Smaltino take such a done; other apps on matrix-sdk-crypto,
Element X among them, drop it, and then wait for good at "waiting for the other device".
Now `SasVerification::confirm` asks the SAS to keep what comes due for the other side
(`Sas::hold_until_mac_sent`); while it does, the crypto machine puts our done (or a
cancellation) aside in the SAS instead of queueing it, and `confirm` sends what was put
aside once the server has taken the MAC (`Sas::mac_sent`); nothing goes out behind a MAC
that failed. `confirm` does this in a task of its own, so that a caller that stops waiting
does not keep the done back for good. `Sas::confirm` in the crypto crate is unchanged: the
hold is only on for a caller that asks for it, so the crate's other users and its own tests
see no difference. It covers verification in a room as well as between devices.
`a_verification_done_goes_out_behind_its_mac` in `crates/smaltino-core/tests/faults.rs`
keeps our MAC at the lab proxy after the other's MAC has come, and fails without the change
("the laptop sent its done while its MAC was still on its way").

When it can go: when a release of the SDK sends a SAS's done only once its MAC is sent (the
test passes without the change). Upstream on 2026-12-04: not yet (the crypto crate's
`verification/sas/mod.rs` and `verification/machine.rs`, and matrix-sdk's
`encryption/verification/sas.rs`, in `main` of 2026-12-03 as in 0.20.0); no issue or pull request
about it found.

## matrix-sdk-crypto 0.21.0 + a start in a request that has ended is ignored

Ours, added on 2026-12-01, in `src/verification/machine.rs` (which says so at its top);
about 60 lines in `matrix-sdk-crypto.patch`. Not upstream: 0.20.0 and its `main` handle such
a start the same way (looked at on 2026-12-01, at 10c366f); not reported.

Why it is needed: when a device cancels a verification request and sends a new one while
the other device is accepting the first (the user asks again; a test that asks until it is
heard), the other device's `m.key.verification.start` in the first request arrives after
that request has ended here. While the request is kept, `VerificationRequest::receive_start`
ignores it. But `VerificationMachine::garbage_collect` removes ended requests at the start
of every sync response, and after that the start was taken for one without a request (the
kind MSC3122 deprecated) and a SAS was made of it. That SAS counted as a verification going
on with the user: when the start in the new request came in the same sync response, as it
does when the other device accepts and starts at once, `VerificationCache::insert` cancelled
both, and the new request was over before it began ("Both devices began comparing at the
same moment" in Smaltino; the core cancels such a stray SAS itself, `drop_stray_start`, but
only after the SDK is through the whole response). Now the machine remembers the flow IDs of
the last 64 requests it removed as done or cancelled, and ignores a start in one of them as
`receive_start` would. A start for a flow it never knew is still taken as before.
`a_beginning_in_a_request_given_up_does_not_end_the_next` in
`crates/smaltino-core/tests/faults.rs` forces that order and fails without the change;
`verifying_with_an_app_that_begins_the_comparison_itself` met it in the nightly soak
(2026-11-25).

When it can go: when a release of matrix-sdk-crypto ignores a start in a request that has
ended, or no longer makes a SAS of a to-device start without a request (the test passes
without the change). Upstream on 2026-12-04: not yet (`verification/machine.rs` in `main` of
2026-12-03 as in 0.20.0); no issue or pull request about it found. 0.20.1's fix for
GHSA-45gv-27rj-p9hg is not it: it ignores a second beginning in a request that is still
kept, once the comparison has gone past its start, and leaves `machine.rs` as it was.

The crate's own unit tests build again with this change since 2026-12-18: the
`VerificationMachine` that the tests in `machine.rs` make by hand has the new field too. Run
from the SDK's `matrix-sdk-crypto-0.21.0` tag with all of `matrix-sdk-crypto.patch` applied
(`cargo test -p matrix-sdk-crypto --lib`), its 484 unit tests passed then, one ignored.

## matrix-sdk-crypto, matrix-sdk-base and matrix-sdk 0.21.0 + a request to verify waits for the keys of who asks

Ours, added on 2026-12-26, in matrix-sdk-crypto's `src/verification/early_requests.rs` (new),
`src/verification/machine.rs`, `src/verification/requests.rs`, `src/verification/cache.rs`,
`src/verification/mod.rs` and `src/machine/mod.rs`, in matrix-sdk-base's `src/client.rs`, and in
matrix-sdk's `src/encryption/mod.rs` (each says so at its top); about 580 lines in
`matrix-sdk-crypto.patch`, five in `matrix-sdk-base.patch` and 60 in `matrix-sdk.patch`. Not
upstream: the fault is reported as matrix-org/matrix-rust-sdk#5007 (May 2025, open), and `main`
of 2026-12-26 still ignores such a request.

Why it is needed: the crypto machine takes a request to verify only from a device whose keys it
has, and ignored any other ("Could not retrieve the device data for the incoming verification
request"), for good: a message is handed to it once. That is what someone meets who has started
over, with a new identity on a new device, the best reason there is to verify them again: the
new device does not know the devices of the one who verified them yet. So it is for a new
device that asks the user's others to verify it, where the server is late in telling them of it.
The core fetched the keys, so that asking again worked, but nobody was told to.

What is different now:

- A request from a device that is not known is kept, for as long as a request stands (ten
  minutes from when it was sent), and taken up when a `/keys/query` response has brought the
  device. The machine asks for no keys itself: the core does (`Verifier::learn_who_asks`), for
  as long as `is_verification_request_waiting` says that the request waits. (That looks first
  whether the device is known by now: the SDK's news of devices is sent out just before the
  machine takes requests up.) Of one device the latest request is kept, and one that waited is
  called off if a verification with its sender is going on by then, which it would end.
- Anybody can have a request kept, so few are: four of one person, and 32 of all but our user
  together. Our user's own make room for nobody. Of the others one that was sent in a room, which
  takes being in one with our user, makes no room for one that was sent to the device.
- One that waits is let go of by whatever message follows it, from the one who asked or from our
  user: it was called off, or our user has answered it on another device. That it is over is
  remembered as well: in a room the request itself can still be read late. It is so in a list of
  its own, as short as that of the requests, for anybody can say it of requests that never were.
- A request that this device has, and that our user answers or declines in the room from another
  device, ends here with `m.accepted`. The machine looked for the request under our user, and it
  is kept under the one who asked, so it stayed open.
- A request that has ended here is ignored when it comes by again, for as long as it is
  remembered: the last eight with one person, and 64 of all but our user together. (It was 64 of
  all, which one stranger could fill. Now that takes eight of them.) The sync brings a room's
  messages a second time when the room is opened, and the machine, which removes what has ended
  (`garbage_collect`), made a new request of it. If the sender had asked again since, as a
  Smaltino does by itself when an answer could not be read in time, `insert_request` called both
  off: "The verification was called off". (It also called off a new request, and
  `VerificationCache::insert` a new comparison, over one that was done and not removed yet.)
- So is a request in a room that is older than the last one of the same device that was taken up,
  or waits; also where it waited itself, and the device became known in another way than by a
  `/keys/query` response here.
- What waits and what is remembered is in memory, and `BaseClient::regenerate_olm` makes the
  machine anew where another process had the store meanwhile, as the extension that shows
  notifications on an iPhone does. The new machine takes both over
  (`OlmMachine::take_over_verification_requests`). Not a request that was taken up already: it
  works with the store of the machine it is of. That is as in the published SDK. Such a request
  stays on screen, but what the other side says after that is not matched to it, and it has to
  be asked again.
- `Encryption::receive_late_verification_event` hands the machine a message of a room that could
  be decrypted only after it had arrived. The SDK shows such a message but does not hand it over
  (its event cache decrypts it, and the crypto machine is not told). The core used to turn such
  a request away, to be asked again, which is how the first one came by again after the second.
- `Encryption::get_verification_requests` tells of all the requests there are with a person, for
  the core to end those before it makes one itself: `insert_request` would end both.

The tests: `src/verification_early_tests.rs` of the core has two crypto machines meet each of
these without a server; `src/verification_server_tests.rs` has the core before a server that says
what the test wants, for what a real one cannot be brought to (another process on the store is
there); and `crates/smaltino-core/tests/early_request/` has the whole of it with a lab server, as
`verification_request_from_a_device_the_receiver_was_not_told_of` in `faults.rs` has for the
devices of one person. Each was seen to fail without the part of the change that it is about,
those with a lab server on both, but for two that say what must stay as it was:
`a_request_that_waits_for_its_askers_keys_is_forgotten_when_it_is_over` and
`a_request_that_an_older_smaltino_turns_away_is_asked_again`.

When it can go: when a release of the SDK keeps a request until it knows the device (#5007) and
hands over what its event cache decrypts late, and a request that comes by again does not end
the one after it. (The first of the core's tests would then fail to build, for want of
`is_verification_request_waiting`; the lab's say whether it works.)

## matrix-sdk-crypto and matrix-sdk 0.21.0 + a done that arrives before our user confirms the scan of our QR code

Ours, added on 2026-12-25, in matrix-sdk-crypto's `src/verification/qrcode.rs` and
`src/verification/requests.rs`, and matrix-sdk's `src/encryption/verification/qrcode.rs` and
`src/encryption/verification/requests.rs` (each says so at its top). Not looked for upstream
yet, and not reported.

Why it is needed: in a verification by QR code, the device that scanned the code has checked
everything by then, and the specification (step 11 of "Verification by scanning QR codes",
"both devices send an `m.key.verification.done` message") lets it send its done right behind
the `m.key.verification.start` that says it scanned. The device that showed the code first
asks its user whether the other one says it worked. A done that came before the answer was
dropped by the QR verification, while the request it is in was marked as done; after "yes"
the QR verification waited for a done for good, and the keys of the other side were never
signed. The change keeps such a done, leaves the request as it is, and counts the done once
the user has confirmed: `QrVerification::confirm` in matrix-sdk sends our done first, then
concludes (`QrVerification::conclude_with_early_done` in the crypto crate), and our secret
requests wait behind our done, as after comparing emoji (`Confirming`). It is never counted
before the user's "yes". `a_done_before_the_yes_counts_after_it` in
`crates/smaltino-core/tests/codes.rs` sends that early done, between devices and in a
person's room, and fails without the change.

Two smaller things in the same files. `VerificationRequest::cancel_with_code`, private in the
crypto crate, is public there and in matrix-sdk: a code that somebody scanned with the wrong
keys in it ends the request with `m.key_mismatch`, not with `m.user`, so that the other
side's user can be told what that may mean too. And `QrVerification` no longer prints the
code's data and its states' secret: the SDK logs the whole object at the debug level, and
whoever has the secret can claim to have scanned the code
(`the_secret_in_a_code_is_in_no_log`).

When it can go: when a release of matrix-sdk-crypto keeps a done that comes before
`confirm_scanning` (the test passes without the change), has a way to end a request with a
code, and leaves the secret out of `Debug`.

## matrix-sdk-crypto 0.21.0 + a backed up key whose forwarding chain is null

Ours, added on 2026-12-18: one line in `src/types/mod.rs` (`deserialize_curve_key_vec`), and
unit tests in `src/olm/group_sessions/mod.rs` (each says so at its top). Not upstream: reported
by someone else as [matrix-org/matrix-rust-sdk#7629](https://github.com/matrix-org/matrix-rust-sdk/issues/7629)
(open since 2026-12-12, no answer, no pull request); 0.21.0 and `main` at 9d1a09c (2026-12-18)
read the chain as before. Facts for the owner's own notes on it:
`docs/upstream/sdk-null-forwarding-chain-and-wedged-sender.md`.

Why it is needed: the spec has `forwarding_curve25519_key_chain` as a list, but mautrix-go
(behind Beeper and gomuks) wrote `null` for a key that was never forwarded, until its fix of
May 2025, and nothing rewrites the keys it put in people's backups then. The SDK refused such a
key ("invalid type: null, expected a sequence"), the download from the backup skipped it with
a warning (`matrix-sdk/src/encryption/backups/mod.rs`), and its messages stayed unreadable on a
device that recovered. A chain left out was already taken (`#[serde(default)]`); now a null one
is too, as an empty list, as the issue proposes. What a chain holds is still checked: something
that is not a Curve25519 key, a null inside the list, or a chain that is not a list is refused
as before. The same function reads the chain of key export files (`ExportedRoomKey`) and of
`m.forwarded_room_key` contents, which take a null chain now too; a key always goes out with a
list. `test_deserialize_backed_up_key_with_each_kind_of_chain` (left out, null, empty, two keys)
and `test_deserialize_exported_key_with_a_null_chain` fail without the change;
`test_deserialize_backed_up_key_refuses_a_chain_that_is_not_keys` passes with and without it.
`keys_that_other_apps_backed_up_are_read_after_recovery` in `crates/smaltino-core/tests/faults.rs`
puts a key with each kind of chain into an account's backup through the API, as another app
would, and recovers a new device from it: without the change the message whose key has a null
chain stayed unreadable, on both lab servers.

When it can go: when a release of matrix-sdk-crypto takes a null forwarding chain (#7629 fixed,
and the two unit tests pass without the change).

## matrix-sdk-crypto 0.21.0 + a wedged Olm session with another account's device is mended

Ours, added on 2026-12-18: one line in `src/olm/account.rs` (`Account::decrypt_olm_message`),
and unit tests in `src/machine/tests/olm_encryption.rs` (each says so at its top). Not
upstream: reported by someone else as
[matrix-org/matrix-rust-sdk#7631](https://github.com/matrix-org/matrix-rust-sdk/issues/7631)
(open since 2026-12-13, no answer, no pull request), who had not shown it in a test; `main` at
9d1a09c (2026-12-18) has the same line. Facts for the owner's own notes on it:
`docs/upstream/sdk-null-forwarding-chain-and-wedged-sender.md`.

Why it is needed: when a pre-key message belongs to an Olm session this device has but does
not decrypt with it, `OlmError::SessionWedged` carried our own user ID instead of the
sender's. The machine then looked for the sender's device by its Curve25519 key in our own
account (`SessionManager::mark_device_as_wedged`), found none, and did nothing, without a
word in the log: no new Olm session with that device, so what it sent over the broken one
(room keys among it) kept failing until it made a new session by itself, and the messages
those keys were for stayed unreadable. For another device of our own account the lookup
found the device all the same. Now the error names the sender, as the function's two other
`SessionWedged` errors do. `test_a_wedged_pre_key_message_from_another_account_is_unwedged`
gives the receiving machine, through `receive_sync_changes`, a damaged second pre-key message
of a session it already has (an hour old, past the interval in which a device is not
unwedged again), and fails without the change ("the sender's device is not marked as
wedged"); `test_a_wedged_pre_key_message_from_our_other_device_is_unwedged` does the same
for a device of the same account and passes with and without it. No lab test: the fault
needs an Olm message damaged on its way to a session that was already made.

When it can go: when a release of matrix-sdk-crypto names the sender in that error (#7631
fixed, and the first test passes without the change).

## matrix-sdk 0.21.0 + sliding sync as MSC4186 was accepted

This change supports servers implementing sliding sync as
[MSC4186](https://github.com/matrix-org/matrix-spec-proposals/pull/4186) was accepted:
`POST /_matrix/client/v4/sync`, everything in the JSON body, `required_state` as an object
with `include`, `exclude` and `lazy_members`, one `range` per list, `is_invited`,
`stripped_state` in the answer, and no `notification_count` or `highlight_count`. The SDK
0.20.0 knows of that form (`sliding_sync::Version::Stable`, found by the flag
`org.matrix.simplified_msc3575.stable`, #7479) but still sends every request in the form
Synapse implemented before the proposal was accepted
(`POST /_matrix/client/unstable/org.matrix.simplified_msc3575/sync`, with `pos`, `timeout`
and `set_presence` in the query), which is what Synapse speaks; the lab's asaroton advertises
both forms since late November 2026. The extensions keep their keys (`to_device`, `e2ee`,
`account_data`, `receipts`, `typing`), as the accepted MSCs that define them (MSC4508,
MSC4538, MSC4543, MSC4548, MSC4551) do; their contents follow those MSCs. The sticky events
extension ([MSC4480](https://github.com/matrix-org/matrix-spec-proposals/pull/4480), for
MSC4354's sticky events), which matrix-sdk-ui's room list asks for with `unstable-msc4354`
(on in the core since 2026-12-01), has no key of the accepted form yet: it goes under its
unstable one, `org.matrix.msc4354.sticky_events`, in both forms, which is how the lab's
asaroton reads it on `/v4/sync` and answers it (since 2026-12-01; before, the accepted form
left it out, and a room's sticky events came in its timeline only, so that of a room asked
for with its latest event alone, a sticky event with more after it in the same answer was
never seen, such as a call membership that the room list's mark of a call reads).

Until the move to 0.20.0 (2026-12-01) `ruma-client-api.patch` added the module
`sync_events::v4`, taken over from ruma-client-api 0.26.0; the SDK is on 0.26.0 now, which
has it, and the patch is gone. ruma's module goes to `/v4/sync` only for a server that
advertises the `.stable` flag; `v4.rs` sends its request there whatever the server
advertises (`V4Request`, a path of its own), as whether a server speaks the form is found out
as below.

`matrix-sdk.patch`: `src/sliding_sync/v4.rs` is new; `src/sliding_sync/mod.rs`,
`src/client/mod.rs` and `src/client/builder/mod.rs` each change a few lines, and say so at
their top. (`src/sliding_sync/client.rs` is as published since 0.20.0: its
`VersionBuilder::Discover` takes a server that advertises either form, which our change had
made `DiscoverNative` do.) The SDK goes on making its requests, and taking in answers, in the
unstable form (ruma's `sync_events::msc4186`, `v5` before ruma 0.18); `v4.rs` turns a request
into the accepted form on its way out, and the answer back, for a server that speaks it:

- Which form: the accepted one if `/versions` advertises
  `org.matrix.simplified_msc3575.stable` (the convention MSC4508 states for a stable
  endpoint before a spec release has it; ruma's `FeatureFlag::Msc4186Stable`); the
  unstable one if it advertises `org.matrix.simplified_msc3575` only, so that Synapse gets
  exactly the requests it got before, and nothing more; the accepted one if it advertises
  neither. If the server answers the form it got with 404 or 405 and `M_UNRECOGNIZED`, the
  same request goes out in the other form at once, and the form that was answered is kept
  for as long as the client lives. This is chosen here and not by the client's
  `sliding_sync::Version`, which a resumed session sets without asking the server (the core
  gives `VersionBuilder::Unstable` there, `Native` before 0.20.0), and which the SDK does not
  act on. At sign-in (the core's `VersionBuilder::Discover`), a server that advertises
  sliding sync in either way is taken; one that advertises neither is asked
  `POST /_matrix/client/v4/sync` without a token, and taken, as `Version::Stable`, if it
  answers 401 (the accepted MSC itself names no flag).
- The request: `$LAZY` becomes `lazy_members`, `$ME` the user's ID, `*` an element without
  type or state key; the ranges of a list become the one range that holds them; `is_invite`
  becomes `is_invited`; `*` among an extension's rooms becomes no `rooms` (all
  subscriptions).
- The answer: `stripped_state` becomes the `invite_state` the SDK reads for invitations
  and knocks. A room with stripped state whose `membership` is neither invite nor knock (an
  invitation declined or taken back elsewhere) is left out of what the SDK takes in, and
  marked left if the client has it as invited or knocked. A deleted state entry (only type
  and state key) is passed over, as the SDK has no way to take one in. To-device messages
  come under `messages` (were `events`), receipts and typing as bare content (were whole
  events), and are put back the way the SDK reads them. An answer without an `e2ee` section
  leaves the key counts as they were, as the SDK reads counts that are not there in sliding
  sync; a section that leaves out `signed_curve25519` means no keys are left, and is passed
  on as a count of 0.

Which form was answered: `Client::sliding_sync_is_v4()` (in `src/client/mod.rs`) says so
(`None` until the server answered one). The core's counting of what is unread asked it until
2026-12-11, when it stopped differing between the two (below); nothing asks it now, and it
can go when this patch is next made anew.

Unread counts: Smaltino's room list shows the SDK's own counts (`Room::read_receipts()`),
which the SDK works out from the events and receipts it holds and from the push rules. Where
the device does not hold the event the user's read receipt is on (a fresh sign-in, which
brings each room's newest event alone; a limited answer after a while away), the filling of
gaps (`crates/smaltino-core/src/unread_gaps.rs`) pages the room back until it does, at most
four pages of thirty, one room at a time; until then, and where the receipt lies further
back, the server's `notification_count` and `highlight_count`
(`Room::unread_notification_counts()`) stand in where they are larger (`unread` in
`crates/smaltino-core/src/rooms.rs`, since 2026-11-24). The accepted form has neither:
MSC4186 dropped them (item 15 of its changelog), and they stay at zero there, as with
Synapse's sliding sync. So the filling also pages a room in which the device knows no
receipt of the user's back to the user's own latest event (their joining, at least), which
the SDK counts from as from a receipt, and under which the timeline draws the line above
what is new where the room has no `m.fully_read`: on the accepted form since 2026-11-28, on
both since 2026-12-11 (before, a fresh sign-in against Synapse counted one and drew no
line). The receipts extension gives a room that comes for the first time all the user's own
receipts, as MSC4551 has it for the accepted form and as Synapse does in the unstable one, so
a room without one has none. (A server need not do so in the unstable form, whose rooms may
come with only the receipts on the events they bring, as the lab asaroton's once did: there
the user's own latest event could lie before a receipt the device was not told of, and
what was read would count as unread until the receipt came.) A receipt given up on keeps
what the device counted then, which the list adds once the next gap has made the SDK let go
of it. Reading out what waits pages back the same way. The lab tests know which servers
give counts (`server_counts_unread` in `crates/smaltino-core/tests/common/mod.rs`).

Lenient reading (added 2026-11-23): an answer in the accepted form is read as the MSCs have
it first. Only if that fails is it mended, where what the server meant leaves no doubt, and
read again (the first error stands if it still cannot be read), so a server that follows
the MSCs costs nothing more. What is mended, each said once in the log as the server's
fault: `null` where a list or a map belongs (Go writes an empty slice or map that was never
made that way), read as an empty one or, where the MSC lets the field out, as none; to-device
messages under `events` (MSC4538 has `messages`); typing as a whole `m.typing` event
(MSC4508 has the bare `{"user_ids": [...]}`). Receipts as a whole `m.receipt` event (MSC4551
has the bare content) can be read as they are, wrongly, so every answer is looked at for
those. All four are what the lab's Lattice 0.2.5 sent; the first three failed whole answers
(and with them the sync), the fourth lost the receipts. Why mend rather than refuse: an
answer that cannot be read stops the sync, which asks again and gets the same answer, so
one such fault makes a server unusable; each of these is cheap, cannot be mistaken for
anything else, and the faults are still reported to the server's makers. `null` for a
number, a string or a flag is not mended: no server was seen to send one, and there it
would be a guess.

Tested in `crates/smaltino-core/tests/sliding_sync_v4.rs`, against a stand-in homeserver
(the lab's Lattice speaks the accepted form, but is not in the checks), and the sticky events
extension also in `crates/smaltino-core/tests/faults.rs`
(`a_sticky_membership_beside_more_in_one_answer_shows_in_the_list`, against the lab's asaroton,
which the core speaks the accepted form with).

When it can go: when a release of matrix-sdk speaks the accepted form itself. Upstream on
2026-12-04: begun, not done, and in no release. In `main` of 2026-12-03 a list has one range
([#7522](https://github.com/matrix-org/matrix-rust-sdk/pull/7522), merged 2026-11-30), and
`Client::has_encrypted_rooms` sends the accepted form's request (ruma's `v4::Request`) where the
version is `Stable` ([#7571](https://github.com/matrix-org/matrix-rust-sdk/pull/7571), merged
2026-11-30); the sync itself (`SlidingSync::send_sync_request`) still sends ruma's `msc4186`
request, the unstable form, whatever the version. Both touch `sliding_sync/mod.rs` and
`sliding_sync/client.rs`; our patch still applies to `main` (a dry run), but the next move needs
care here. In 0.21.0 both are released, and the sync itself still sends ruma's `msc4186` request
whatever the version; our patch applied to it as it was (2026-12-18). Looked at again on
2026-12-19: 0.21.0's `SlidingSync::send_sync_request` sends that request with `client.send`, so
no part of this change is done by the release. Two small things can go when the patch is next
made anew: `sliding_sync_is_v4`, which nothing asks, and the merging of a list's ranges in
`v4.rs`, as a list has one range since #7522. Upstream,
[#7578](https://github.com/matrix-org/matrix-rust-sdk/pull/7578) (open) would have the SDK take
in answers as the accepted form's types, but still sends and reads the unstable form on the
wire (a step of [#7465](https://github.com/matrix-org/matrix-rust-sdk/issues/7465)).

## matrix-sdk and matrix-sdk-ui 0.21.0 + a focused timeline that shows answers in threads when asked

Ours, added on 2026-11-26, in `src/event_cache/caches/event_focused/mod.rs` of `matrix-sdk/`
and `src/timeline/mod.rs` of `matrix-sdk-ui/` (each says so at its top): the event cache's
`EventFocusThreadMode::Automatic` carries `hide_thread_events`, and the timeline's
`TimelineEventFocusThreadMode::Automatic { hide_threaded_events }` passes its choice on. In
0.19.1 and 0.20.0 the cache hides the events of threads around a focused event that is not
in one, whatever the timeline asks: `hide_threaded_events: false` shows them in a live
timeline and not in a focused one. A few lines, in `matrix-sdk.patch` and
`matrix-sdk-ui.patch`.

Why it is needed: exporting a conversation goes through a timeline focused on the room's
last event, which keeps the events it pages through in a store of its own. The room's own
store holds a gap for each answer of the sync that brought less than had come, and going
back through it pages back from each gap the whole way again (the SDK puts a page that
overlaps what it holds in order at the cost of all below it): 26 times for 157 events on
the lab asaroton, whose sync answers quickly, and a big room's export took very long. The export also has the answers in threads, in their
place among the rest, which the focused timeline hid. `a_conversation_is_exported_from_its_start`
in `crates/smaltino-core/tests/lab.rs` fails without the change (its answer in a thread is
missing); `a_room_busy_out_of_sight_is_exported_going_back_once` counts the pages.

When it can go: when a release lets a focused timeline show the events of threads when
asked (0.20.0 does not, nor does `main` of 2026-12-03: its `EventFocusThreadMode::Automatic`
still carries nothing, and the timeline drops `hide_threaded_events` when it maps its mode to
it; no issue or pull request about it found on 2026-12-04).

## matrix-sdk-common 0.21.0 + release cancelled task handles

In the browser lab, opening the same five rooms in turn 600 times increased the number of
entries in `TaskMonitor` from 12 to 2,896. A minute at rest left the same entries. Closing a
timeline cancels several SDK tasks. The monitor used to remove each handle after awaiting the
task's future, a line it never reached on cancellation. A task that completed before the
monitor inserted its handle could also leave an entry behind.

`src/task_monitor.rs` now registers a task before spawning it and has its future own the
registration. Dropping the future releases its entry, including when a task is cancelled before
its first poll. In the same browser run, the registry held 16 entries after 50 switches and
still held 16 after 600 and a minute at rest. The vendored test
`test_cancelled_tasks_leave_the_active_list` covers both an explicit abort and a handle set
to abort on drop. Remove this patch when that test passes
against a released SDK. On 2026-12-04, upstream `main` still had the original 0.20.0 file.
[Upstream task monitor at 190527d7f](https://github.com/matrix-org/matrix-rust-sdk/blob/190527d7f31d5b5b75b23f3fc03ef9210a4c50ae/crates/matrix-sdk-common/src/task_monitor.rs)

## matrix-sdk-common and matrix-sdk 0.21.0 + a pause gives the key store's lock back

Ours, added on 2026-11-26, in `src/cross_process_lock.rs` of `matrix-sdk-common/` and
`src/client/mod.rs` of `matrix-sdk/` (each says so at its top): `CrossProcessLock::let_go`
gives a lock's lease back at once when no guard of it is held (it stops the task that renews
the lease, and takes the lock with a lease of no length, as that task does when it finds no
holders left), and `Client::pause` calls it for the crypto store's lock before it closes the
stores. About fifty lines, in `matrix-sdk-common.patch` and `matrix-sdk.patch`.

Why it is needed: Smaltino pauses an app that leaves the screen (`crates/smaltino-core/src/pause.rs`),
and the process woken for a notification takes the key store's lock while the app sleeps.
In 0.19.1 and 0.20.0 a lease goes back only at its renewal task's next round, 50 ms and two
writes after the last guard went; a store closed before that keeps the lease, and the woken
process out, until it runs out (half a second). Smaltino waited 100 ms for it by the clock, and the
soak of 26 November, on a busy machine, closed the stores before the lease went back
(`pausing_and_resuming_twice_and_out_of_order`: "a paused app holds the lock on its keys").
With that wait taken out, the test failed in 8 of 48 runs without the change and in none of
36 with it.

When it can go: when a release of the SDK gives a lock's lease back by the time
`Client::pause` returns (0.20.0 does not, nor does `main` of 2026-12-03: `Client::pause` closes
the stores without giving the lease back first, and `cross_process_lock.rs` is as in 0.20.0; no
issue or pull request about it found on 2026-12-04).

## matrix-sdk-sqlite 0.21.0 + a lock's lease is written without waiting for the disk

Ours, added on 2026-12-25, in `src/utils.rs`, `src/crypto_store.rs`, `src/event_cache_store.rs`
and `src/media_store.rs` (each says so at its top): `with_lease_transaction` writes the lease of
a cross-process lock with `PRAGMA synchronous = NORMAL`, for that transaction alone, and puts the
store's own setting back. About fifty lines, in `matrix-sdk-sqlite.patch`.

Why it is needed: a client that syncs holds the lock on its key store all the while, and renews
its lease every 50 ms (`matrix-sdk-common`, `EXTEND_LEASE_EVERY_MS`). Each renewal is a
transaction of its own, which waits until the disk has it (`FULL`, the store's default): twenty
waits a second for as long as the app is open, with nothing happening. Fourteen programs on this
library kept one desktop's disk at 250 of them a second, and everything else on it waited
(2026-12-25). A lease holds for half a second and is worth nothing after a power loss, and in WAL
mode `NORMAL` can lose the last transactions then, never damage the file. What the store writes
next with its own setting takes the whole WAL to the disk, the leases in it too. Of an app that
signs in and is left alone for 30 seconds (`an_app_at_rest` in `crates/smaltino-core/tests/stores.rs`,
under strace), `fsync` was called 723 times without this and 171 with it at asaroton, 733 and 158
at Synapse.

In a browser the lock is not used at all (`build_client` in `crates/smaltino-core/src/app.rs`):
the browser's own locks keep tabs and the service worker apart. Natively it is needed, for the
process or service that a push wakes.

When it can go: when a release writes its leases so, or holds a lock without writing twenty times
a second (0.21.0 does neither).

## matrix-sdk and matrix-sdk-ui 0.21.0 + a pause waits for the sync's last answer

Ours, added on 2026-12-19, in `src/sliding_sync/mod.rs` of `matrix-sdk/` and
`src/room_list_service/mod.rs` of `matrix-sdk-ui/` (each says so at its top):
`SlidingSync::wait_until_answer_taken_in` takes the lock on the sync's position and lets go
of it, and `RoomListService::wait_until_answer_taken_in` calls it for the room list's sync.
About twenty lines, in `matrix-sdk.patch` and `matrix-sdk-ui.patch`. The core's pause waits on
it, once syncing has stopped, before it closes the stores (`crates/smaltino-core/src/pause.rs`).

Why it is needed: a sliding sync answer is taken in by a task of its own, which goes on after
the sync loop was stopped and holds the position lock until it is done; nothing outside the
crate could wait for it (matrix-org/matrix-rust-sdk#7302). A pause that closed the stores
under that task failed its writes; the position did not move on, the server sent the answer
again after the resume, and the event cache, which had taken the answer's events into memory
the first time, held them twice (`pausing_and_resuming_twice_and_out_of_order`: an event twice
in the conversation, or seven rounds where six were written). Eight copies of that test at a
time, again and again beside the whole lab program on both servers, against asaroton: 12 of
1217 runs failed so without the change (all in one stretch of heavy load), none of 1175 with
it. With the event cache made to wait 300 ms between taking an answer's events into memory
and writing them down (a build for that alone), 6 of 8 runs failed so without the change and
none of 8 with it.

When it can go: when a release of the SDK has `SyncService::stop` or `Client::pause` wait for
the answer being taken in, as #7302 proposes (open on 2026-12-19, `main` 9d1a09c has neither).

## matrix-sdk 0.21.0 + a room that did not open at an event can be opened there again

Ours, added on 2026-11-27, in `src/event_cache/caches/mod.rs` and `src/event_cache/states/mod.rs`
of `matrix-sdk/` (each says so at its top): when an event-focused cache cannot be started (its
`/context` request fails), the state it inserted for that event is taken away again
(`StateLock::forget_event_focused`). About twenty lines, in `matrix-sdk.patch`.

Why it is needed: `RoomEventCaches::event_focused` inserts the new cache's state under its key
(the room, the event and the thread mode) before the start asks the server, and only keeps the
cache itself when the start succeeds. A start that failed left the state behind, and every
later try at the same event failed at once, without asking the server, with
`CacheStateAlreadyExists` ("The state of a cache is not found"), until the app was started
again: the "Try again" of a conversation that could not be opened at a message did nothing, on
Android and on the web (design step 7b). `a_room_that_did_not_open_at_a_message_opens_there_when_asked_again`
in `crates/smaltino-core/tests/faults.rs` and the Android `StatesLookTest` fail without the
change.

When it can go: when a release takes the state of a failed event-focused cache away, or makes
the cache anew over it (upstream's `main` of 27 November 2026 still inserts it first and keeps
it, and so does 0.20.0: its #7313 mends a half-made cache of a room or a thread, not this).
On 2026-12-04 `main` of 2026-12-03 still does (`caches/mod.rs` as in 0.20.0). Someone else
proposed the same fix upstream, with a test, as
[#7173](https://github.com/matrix-org/matrix-rust-sdk/pull/7173) ("Allow an event-focused cache
to be created again after a failed start", opened 2026-10-01); it was closed unmerged for
inactivity on 2026-11-14. No issue about it.

## matrix-sdk 0.21.0 + a part of a room that is opened again is as the room is now

Ours, added on 2026-12-26, in `src/event_cache/caches/event_focused/mod.rs` and
`src/event_cache/caches/mod.rs` of `matrix-sdk/` (each says so at its top):
`RoomEventCaches::event_focused` asks the server for the events around the message once more
where it holds them from before and nobody looks at them (`EventFocusedCache::refresh`). It
waits five seconds at most; without an answer they stay what they were. And `/context` is asked
before the lock on the state of the caches is taken for writing, not while it is held; so are the
older and newer events around it (`paginate_backwards`, `paginate_forwards`), which are taken in
only where the gap they were asked for is still there. About a hundred and fifty lines, in
`matrix-sdk.patch`.

Why it is needed: an event-focused cache is kept for as long as the app runs, and "isn't
listening to live update" (`handle_joined_room_update`). A timeline that is open hears of
corrections and deletions by itself, but one opened again at a message took the kept events: a
message corrected in between had its old words, was forwarded with them, and one that was deleted
in between was there again. The lock is one for all the caches of all the rooms: a slow answer
held up every room. `a_part_of_a_room_opened_again_is_as_it_is_now` in
`crates/smaltino-core/tests/lab.rs` and `a_page_around_a_message_on_its_way_holds_no_conversation_up`
in its `faults.rs` fail without the change.

What it leaves: two timelines at the same message at once share the events of the first.

When it can go: when a release tells event-focused caches of what happens in the room, or lets go
of one that nobody looks at. Not upstream: 0.21.0 does neither.

## matrix-sdk 0.21.0 + a request refused because the account is locked or suspended is told

Ours, added on 2026-11-28, in `src/client/mod.rs` and `src/lib.rs` of `matrix-sdk/` (each says
so at its top): `Client::send_inner`, through which every request of the client goes, tells of
each answer `M_USER_LOCKED` (Matrix v1.12) or `M_USER_SUSPENDED` (v1.13), with the server's
words, on a channel of its own (`Client::subscribe_to_account_restrictions`, the type
`AccountRestriction`). About forty lines, in `matrix-sdk.patch`. Not upstream: the SDK does
nothing with either code.

Why it is needed: an account that the server's admin locked can do nothing but sign out, and
one that is suspended can read but not send, join, invite, change its profile or upload. The
apps say so (`crates/smaltino-core/src/restricted.rs`) instead of failing in many places for
no reason the user is told. Whichever request meets the refusal first (the sync for a lock; a
message, a reaction, a typing notice or an upload for a suspension) is the one to tell of it,
and many of those go out from inside the SDK (the sync, the send queue), where nothing else
of their answer reaches the core. A channel apart from `subscribe_to_session_changes`, whose
broadcast keeps one change: a refusal, which comes with every sync while an account is locked,
would push out a sign-out (`M_UNKNOWN_TOKEN`) that came just before it.
`a_suspended_or_locked_account_is_told_so_and_goes_on_after` in
`crates/smaltino-core/tests/lab.rs` fails without the change.

When it can go: when a release of the SDK tells of locked and suspended accounts itself.
Upstream on 2026-12-04: not yet; `main` of 2026-12-03 knows the two codes only among the FFI's
error kinds (`bindings/matrix-sdk-ffi/src/error.rs`), and nothing in the client tells of them; no
issue or pull request about it found.

## matrix-sdk-ui 0.21.0 + a thread's count that its cache does not know

Ours, added on 2026-12-01, in `src/timeline/controller/state_transaction.rs` (which says so at
its top); about thirty lines in `matrix-sdk-ui.patch`. Not upstream: 0.20.0 and its `main` take
the count the same way (looked at on 2026-12-01); not reported.

Why it is needed: since 0.20.0 a timeline takes what it says of the thread under a message from
the event cache's `ThreadInfo` of that thread wherever there is one, and the message's own
summary from the server (its bundled `m.thread`) only where there is none. The thread's cache
makes its `ThreadInfo` when the thread is opened, counting no answers, and counts them again
only when a sync brings one into the thread: answers that came by paging back through the thread
(`/relations`), or from before what the device holds, are not counted. So a thread answered
before the reader came, once opened, said "0 replies", without its latest answer, under its
message in every timeline made after that, and the store keeps the `ThreadInfo`. A find said in
such a thread opens the thread first and then the room at the message it hangs under: iOS's
`ThreadTests.testAFindSaidInAThreadOpensThatThread` failed on both servers after the move. Now a
`ThreadInfo` that counts no answer is passed over (so a thread opened and left without one is
no thread either), and the message's own summary is taken where it counts more answers than the
`ThreadInfo`. `a_thread_read_first_still_counts_its_answers_under_its_message` in
`crates/smaltino-core/tests/lab.rs` fails without the change.

When it can go: when a release counts the answers that paging back through a thread brings, or
no longer takes a `ThreadInfo` that knows fewer answers over the message's own summary (the test
passes without the change). Upstream on 2026-12-04: `main` of 2026-12-03 takes the count as 0.20.0
does (`state_transaction.rs` unchanged). The fault is known: item 3 of
[#7200](https://github.com/matrix-org/matrix-rust-sdk/issues/7200) ("Wrong reply counts", open
since 2026-10-05: a thread's count begun before any answer was seen, a busy thread showing 0 or
1). [#7516](https://github.com/matrix-org/matrix-rust-sdk/pull/7516) (an open pull request since
2026-11-19, last changed 2026-12-03) counts the answers that a back-pagination of the room
brings, for a thread that has a latest answer already; answers paged in through the thread
itself, as in our test, are not in it, so it may not be enough (not tried).

## matrix-sdk-ui 0.21.0 + the system's time zone is kept in a browser too

Ours, added on 2026-12-03, in `src/timeline/date_dividers.rs` (which says so at its top); about
twenty lines in `matrix-sdk-ui.patch`. Not upstream, not reported.

Why it is needed: a timeline puts its date dividers right at every change, comparing the day of
each of its items with the one before it, and finds the day with jiff in the system's time zone
(`TimeZone::system()`). Jiff keeps that zone for five minutes, counted on a monotonic clock; in a
WebAssembly build for the browser it has none (`monotonic_time()` is `None` with its `js` feature,
in 1.0.3 and in 1.1.0), so the zone it kept was always out of date, and each comparison made the
browser a new `Intl.DateTimeFormat` to read the zone off. In a conversation of 600 messages that
eight others wrote, reacted and read in, that was three quarters of the web core's work (2.5 of
3.4 busy seconds in a profile of 10 seconds), and the core's worker took a third to two thirds of
a CPU, the longer the tab was open the more (a report of 2 December 2026 of a tab at 147%, back to
nothing on a reload; `web/perf/`). Now the zone is kept for a minute, counted on the clock of the
day. The apps on Android and iOS have a monotonic clock, and jiff's own keeping worked there; the
change costs them a reading of the clock per comparison.

When it can go: when jiff keeps the system's time zone in a browser (a monotonic clock from
JavaScript), or the timeline no longer asks for it at every comparison. Upstream on 2026-12-04:
neither. `date_dividers.rs` in matrix-rust-sdk's `main` of 2026-12-03 is as in 0.20.0; jiff 1.1.0
(2026-12-02) is its newest release, and no issue about this was found in jiff's tracker.

## matrix-sdk-ui 0.21.0 + a poll is ended only by who may end it

Ours, added on 2026-12-25, in `src/timeline/event_handler.rs`, `src/timeline/traits.rs` and
`src/timeline/controller/aggregations.rs`, each saying so at its top.

Why it is needed: the specification has clients ignore an `m.poll.end` from anyone but the
one who asked the poll and those who may redact the events of others in the room (homeservers
do not look at it). The timeline ended a poll at the first event that said so, whoever sent
it. Now the end carries its sender and whether they may redact the events of others by the
room's power levels as they are, and is left alone where they are neither.
(`crates/smaltino-core/src/polls.rs`, the list of a room's polls, goes by the same.)

`a_poll_is_ended_only_by_who_may_end_it` in `crates/smaltino-core/tests/lab.rs` has somebody
else end a poll, and then the room's maker.

When it can go: when a release of matrix-sdk-ui looks at who ends a poll, and the test passes
without the change.

## matrix-sdk-ui 0.21.0 + MSC4075's call invitation is an item

Ours, added on 2026-12-08, in `src/timeline/event_handler.rs` (which says so at its top); some
thirty lines in `matrix-sdk-ui.patch`. Not upstream, not reported.

Why it is needed: MSC4075 now names the word that a call has started `m.rtc.invite`, a sticky
event without `notification_type`, `m.call.intent` or a relation. ruma 0.36 knows only the first
form (`org.matrix.msc4075.rtc.notification`, with `m.rtc.notification` as its stable alias), so the
timeline made an `m.rtc.invite` an item of an unknown kind ("Unsupported message"), or none behind
the default filter. Now one that invites (it has `m.mentions`) is an `RtcNotification` item, as
the first form is, which the core's words of calls (`call_items.rs`) take up; one that takes an
invitation back (nothing but its `sticky_key`) is no item. Whether such an item is shown at all is
the core's filter's to say (`timeline::call_invitation`): not where the homeserver keeps no sticky
events.

When it can go: when ruma knows `m.rtc.invite` and the SDK makes an item of it. Upstream on
2026-12-08: neither; ruma 0.36's `rtc` module has only `notification` and `decline`.

## matrix-sdk-ui and matrix-sdk 0.21.0 + MSC4075's call invitation under its older name

Ours, added on 2026-12-08, in a new `src/rtc_invitation.rs` of matrix-sdk-ui, which
`src/timeline/controller/state_transaction.rs`, `src/timeline/event_item/content/mod.rs` and
`src/notification_client.rs` read events through, and in matrix-sdk's
`src/latest_events/latest_event/builder.rs` (each says so at its top); some hundred and eighty
lines in `matrix-sdk-ui.patch` and some seventy in `matrix-sdk.patch`. Not upstream, not reported.

Why it is needed: until MSC4075 is accepted, a call app may send its invitation in the shape the
MSC has now under the older, unstable name (`org.matrix.msc4075.rtc.notification`: sticky, keyed
on its slot, with `slot_id`, `sender_ts` and `lifetime` but no `notification_type`). ruma's
`RtcNotificationEventContent` requires `notification_type`, so such an event failed to
deserialize: an "Unsupported message" item in the timeline, no latest event in the room list,
and nothing at all for a notification (`InvalidRumaEvent`). `rtc_invitation::deserialize` reads
an event as ruma does, and where that fails for an event of the older name in the newer shape
(it has `m.mentions` and no `notification_type`, or nothing but its sticky key), reads it again
as `m.rtc.invite`, so that the previous section makes the same item of it. The core does the same
(`rings::readable`).

The latest-event builder took no `m.rtc.invite` either (an unknown kind, skipped), nor an event it
could not read. Now an invitation of the newer shape under either name is the room's latest when
it came sticky and invites (`m.mentions`); one that takes an invitation back, or that came as an
ordinary event (a homeserver that keeps no sticky events: never active, MSC4075), is passed over.
The room list's text for it is the core's, as for the first form ("Call").

And the notification client asks for the room's call slots (`m.rtc.slot` and
`org.matrix.msc4143.rtc.slot`, every key) with the rest of a room's state it needs: an invitation
of the newer shape is active only while its slot is open (MSC4075), which a device woken for one
reads from that state.

When it can go: when ruma reads the newer shape (or the older name goes out of use), and the
SDK makes a latest event of it and asks for slots itself. Upstream on 2026-12-08: none of these.

## matrix-sdk 0.21.0 + what the send queue put in stays behind what the sync brings

Ours, added on 2026-12-02, in `src/event_cache/caches/room/state.rs`,
`src/event_cache/caches/room/mod.rs` and `src/event_cache/caches/room/pagination.rs` of
`matrix-sdk/` (each says so at its top); about a hundred lines in `matrix-sdk.patch`. Not
upstream: it is matrix-org/matrix-rust-sdk#6398 ("Sending a message in the timeline makes it
'bounce' on screen", open; fix pending in #7418), which 0.20.0 has as 0.19.1 did.

Why it is needed: the send queue puts each event it sent into the room's event cache, at the
end, as soon as the server has taken it (`insert_sent_event_from_send_queue`), and the sync
brings it again. An answer whose events are all known is left alone only when someone else's is
among them, so the cache takes the user's own events out and pushes them at the end once more.
When the sync brings an earlier one after the send queue put in a later one, the later one
stands above it: two pictures and a message written right after them, where each picture is
uploaded before its event goes and the sync's answer with the pictures came after the message
was in. (In a room just made it is the same without the pictures being put in at all: the send
queue puts in nothing while the room's cache is empty, and the message, sent once it no longer
was, stood above the pictures as the sync brought them.) That lasted until the next answer brought the message as well, and for good when none
did but a limited answer with only what came after it, which is what a room gets that is no
longer on screen (`full_rooms.rs`): going back over that gap finds nothing new (all of it known,
someone else's among it) and leaves the order as it is. Opened again, the conversation had the
message above the pictures, often on asaroton (2 December 2026); while it was open, the core's
`SentOrder` (`crates/smaltino-core/src/timeline.rs`) had kept it right on screen.

What it does: the room's state keeps in mind the IDs of the events the send queue sent, in the
order in which it sent them, until the sync or a back-pagination brings them (at most 64); also
those it did not put in because the room's cache was still empty, as in a room just made. When
an answer of the sync brings events, those of the send queue's that are in memory and that the
answer does not bring are taken out with the answer's duplicates and pushed behind what it
brings, in their order: behind an answer that is not limited, all of them, as such an answer has
everything up to where it ends and they are not in it, so on the server they come after it;
behind a limited answer, only those sent after one that it brings (the send queue sends a room's
events one at a time, so the server has them after that one), as the gap before the answer may
hold others. And the send queue no longer puts in an event that the sync brought before the
server's answer to the send came: it stays where the sync put it, instead of going to the end,
behind what came after it.

Tested by `a_message_sent_after_pictures_stays_after_them_before_the_sync_brings_it` in
`crates/smaltino-core/tests/faults.rs`, where the proxy holds the sync's answer with the pictures
until the message is in, and the answer with the message while the conversation is opened again
(failed in 6 of 6 runs without the change, on both servers), and by
`pictures_files_and_words_reach_the_room_in_the_order_sent` in `crates/smaltino-core/tests/lab.rs`
(two pictures, words, a file and words sent at once, the room left as soon as they are sent and
someone else writing in it: failed in 10 of 10 runs on asaroton without the change, and passed
on Synapse, whose sync answered at other moments; with it, 10 of 10 on both).

When it can go: when a release of matrix-sdk keeps what the send queue put in behind what the
sync brings (#6398 fixed, and the faults test passes without the change). Upstream on 2026-12-04:
#6398 is open, and [#7418](https://github.com/matrix-org/matrix-rust-sdk/pull/7418), an open pull
request since 2026-11-03 (changes asked for in review on 2026-12-01, rewritten on 2026-12-03),
does by its description much of what this change does: when the send queue puts in an event the
sync brought already, the sync's copy stays where it is, and the send queue's events that the
sync has not brought stay behind what it brings. It tells them apart by a flag kept in memory on
the event (`TimelineEvent::from_send_queue`), where we keep their IDs in the room's state. Not
tried against our tests. It changes `room/mod.rs` and `room/state.rs`, where most of our
event-cache changes are: a release with it means mending those by hand.

## matrix-sdk 0.21.0 + a limited answer that goes on from what the cache holds is not a gap

Ours, added on 2026-12-02, in `src/event_cache/caches/room/state.rs`,
`src/event_cache/caches/room/mod.rs` and `src/event_cache/caches/mod.rs` of `matrix-sdk/` (each
says so at its top); about 160 lines in `matrix-sdk.patch`, beside the entry above, whose
lines in `state.rs` it touches. Not upstream: 0.20.0 and its `main` take such an answer for a
gap (looked at on 2026-12-02, at a1064b04); not reported
(`docs/upstream/sdk-limited-answer-that-goes-on-is-taken-for-a-gap.md`).

Why it is needed: an answer of the sync that is "limited", with a token to page back from,
and brings anything new, made the room's event cache put a gap before what it brought and let
go of all it held in memory but the last chunk, which is what timelines show. The first answer
of a new sliding sync session is such an answer whenever something came since the last one:
the room's latest twenty events (the room subscription's limit), most of them known. A new
session comes when the server forgot the old one (a restart, a connection idle too long), at a
start of the app, and when a resume begins the sync anew (`pause.rs`); the core asks for the
open conversation again (`full_rooms.rs`), and it then dropped to those twenty events until the
user scrolled up. An open thread the same, to the answers in it that the room's answer
brought. Found by the faults test `an_expired_sync_session_leaves_the_open_conversation_whole`
("ada's conversation lost its start"), which failed now and then on both lab servers, whenever
the message that ended the waiting request reached the app after the expiry.

What it does: in `handle_sync` of the room's state, a limited answer with a token "goes on"
from what the cache holds (`goes_on_from_memory`) when its oldest event is in memory with no
gap after it, and every event held after it is in the answer too or is one the send queue put
in and the sync has not brought yet; and when that oldest event is not such a send queue's
event, and someone else's event is among those found again (as for the deduplicator's
`non_empty_all_duplicates`: the send queue puts the user's own events at the end without
knowing what came before them). Such an answer has no hole before it: it is taken as one that
is not limited, without a gap and without letting go of anything; the send queue's events held
after its oldest event go behind it (the entry above, `sent_left_behind`), as the server has
everything after that event in the answer, and they are not among it. `handle_sync` says so,
and `Caches::handle_joined_room_update` (and its twin for a left room) passes the room's
timeline to the threads as not limited then: a thread still puts a gap before what came, as
for any answer with a token, but does not let go of what it holds. An answer after a true hole,
such as the room list's single latest event after a burst, is taken as before. The crate's own
`test_room_ordering` (in `room/mod.rs`) had its limited answer go on from the cache; it now
brings the event before the newest as the one known, so that it still goes through a gap and
the shrink it checks.

Tested by `crates/smaltino-core/tests/event_cache.rs`, which feeds the event cache answers
from a stand-in homeserver: an answer that goes on lets go of nothing and puts no gap in, an
answer after a hole still does; an open thread keeps its answers; the send queue's message goes
behind an answer that goes on; and an answer that begins with the send queue's message, or that
goes on from the user's own events alone, is still taken as after a hole (three of the four fail
without the change; the last is as before). And by
`a_message_in_a_new_sync_sessions_first_answer_leaves_the_open_conversation_whole` in
`crates/smaltino-core/tests/faults.rs`, where Bob writes while Ada's sync stands still and the
lab proxy tells her first request after it that the session expired, so that the message always
comes in the new session's first answer: without the change it failed in all 5 runs on each lab
server (3 alone, 2 in the whole faults program), with it it passed in all 9 on each (5 alone, 4
in the whole program). The crate's own tests of its event cache (98, run
from a copy of the crate with the other copies here patched in) pass with the change.

When it can go: when a release of matrix-sdk no longer takes a limited answer that goes on from
what the cache holds for a gap (the tests above pass without the change). Upstream on 2026-12-04:
not yet (`room/state.rs` in `main` of 2026-12-03 as in 0.20.0); no issue or pull request about it
found.

## matrix-sdk 0.21.0 + a key the backup lacks is not asked for again soon

Ours, added on 2026-12-02, in `src/encryption/tasks.rs` of `matrix-sdk/` (which says so at its
top); about 150 lines in `matrix-sdk.patch`. Not upstream: 0.20.0 and its `main` keep the
backup's answer in memory only, and for a minute (looked at on 2026-12-02); no issue about it
was found; not reported (`docs/upstream/sdk-backup-lookups-of-missing-keys-repeat.md`).

Why it is needed: the core has the SDK look a message key up in the backup when a message cannot
be decrypted (`BackupDownloadStrategy::AfterDecryptionFailure`, in `app.rs`):
`GET /room_keys/keys/{roomId}/{sessionId}`, one request per key, from the SDK's
`BackupDownloadTask`. For a key the backup does not have (a message from before the device was
let in that nobody shared with it, one whose sender never shared its key with any of the
account's devices) the server answers 404. The task keeps that answer only in its
`FailuresCache`, in memory, for a minute at first and twice as long after each further 404. So
every start of the app asked for every such key again, as soon as the conversation was opened
or the sync brought one of its messages, and so did every opening of the conversation and every
page back through it once the minute was over: the timeline asks for every message that cannot
be read to be tried again whenever it takes events from the store. The production server saw
bursts of about 172 of these 404s a minute from our clients (2 December 2026).

What it does: a 404 (and only that: an answer that did not come, or any other error, is left to
the `FailuresCache` as before) is kept as a custom value in the crypto store, one per key
(`MissingRoomKey`: the backup version that did not have it, until when not to ask, and how
long that wait was), and read back, once per key and run, by `should_download`, which asks no
more while the mark holds for the backup version in use. The key may be asked for again after
as long as the message that needed it had been waiting when the backup answered, and at least
twice as long as the wait before: a minute at the soonest, a week at the latest. A key of a new
message that is not in the backup yet may come there soon, from one of the account's devices
that has not uploaded it yet, and is asked for again after a minute as before; a key that was
missing for days hardly comes at all, and is asked for again after days. A new backup version
is asked at once, and a key found in the backup takes its mark away. A mark stays in the store
when the key comes by other means (shared by the sender, forwarded): the stores have no way to
list custom values, so marks of keys found otherwise, and of old backup versions, stay behind,
some 150 bytes each.

`a_key_the_backup_lacks_is_asked_for_once` in `crates/smaltino-core/tests/faults.rs`: someone
writes 18 messages with 6 keys he shares with no one; the conversation opened asks for each key
once (6 lookups), opened again asks for none, and after a new start of the app, with one
message more in a seventh key, the 6 were asked for again without the change (13 lookups on
both lab servers) and are not with it (7). `a_key_put_in_the_backup_later_is_still_found` puts
the key into the backup after the 404: opened again at once the conversation does not ask, and
opened after the minute it finds the key and reads the messages.

When it can go: when a release of matrix-sdk keeps the backup's answer that it does not have a
key beyond a run, or asks no more often than this (the test above passes without the change).
Upstream on 2026-12-04: not yet (`encryption/tasks.rs` in `main` of 2026-12-03 as in 0.20.0); no
issue or pull request about it found.

## matrix-sdk 0.21.0 + a gap right before another one is taken away

Ours, added on 2026-12-03, in `src/event_cache/caches/room/state.rs`,
`src/event_cache/caches/room/pagination.rs` and `src/event_cache/caches/event_linked_chunk.rs`
of `matrix-sdk/` (each says so at its top); about 170 lines in `matrix-sdk.patch`, beside
the entries above, whose lines in those files it touches. Not upstream: 0.20.0 and its `main`
leave a gap where it is when another is put in right after it (looked at on 2026-12-03 and
2026-12-04); reported by others as
[#7168](https://github.com/matrix-org/matrix-rust-sdk/issues/7168), which a search on 2026-12-03
missed (`docs/upstream/sdk-gap-right-before-another-pages-the-room-twice.md`).

Why it is needed: a room opened from the list holds the list's newest event with a gap before
it; the room's subscription then brings its newest twenty again, limited, with a gap before
those. The newest event is taken out of its place as a duplicate, which leaves the list's gap
right before the subscription's, with nothing between them. Paging back filled the second gap
to the room's start, said the start was not reached, and went on over the first: the whole room
a second time, and on the way the user's own events (which the deduplicator does not take for
all known) were moved to where the first gap was, before the room's creation. The web test
"scrolling back goes on past a stretch of history that has nothing to show" saw it on both lab
servers: the room's first events between "line 39" and "line 40", and the `/messages` tokens
starting over from the list's gap once the start had been reached. The same comes about when a
page over the second gap takes away the one event that stood between the two.

What it does: `forget_gaps_right_before` (in `src/event_cache/persistence.rs` since 2026-12-24,
when threads got it too: the entry on a thread's latest answers below) removes the gaps that stand
right before a chunk (empty chunks of events aside): in memory, and before the first chunk in memory
from the store, loaded as a back-pagination loads a chunk and then removed through the linked
chunk (`EventLinkedChunk::remove_gap`), so that the store and the order tracker hear of it.
`handle_sync` calls it for the gap it put in; a back-pagination for the new gap it put in, or,
when the server gave no token to go on from (the start of the room), for the chunk of the
oldest events it brought, and then works out anew whether the start is reached. A gap right
before another is covered by it: going back from the later one brings everything before the
events after it, and the earlier one was about what lies before the events that followed it,
which now stand after the later one.

Tested by `paging_back_a_room_opened_from_the_list_ends_at_its_start` and
`paging_back_ends_at_the_start_when_a_page_leaves_two_gaps_together` in
`crates/smaltino-core/tests/event_cache.rs` (a stand-in homeserver; both fail without the
change, with the room's creation among the later messages), and by
`paging_back_a_room_opened_from_the_list_stops_at_its_start` in
`crates/smaltino-core/tests/lab.rs`, a room of 40 lines after 80 state events opened from the
list and paged back to its start: without the change it failed on both lab servers, with the
room's first message between "line 19" and "line 20" after five pages; with it it passes on
both.

When it can go: when a release of matrix-sdk drops a gap that a new one follows (the tests
above pass without the change). Upstream on 2026-12-04: known as #7168 ("Timeline back
paginations can loop", open since 2026-10-01, assigned to a maintainer, no pull request), the
same second pass reported from Element X Android; `room/state.rs`, `room/pagination.rs` and
`event_linked_chunk.rs` in `main` of 2026-12-03 as in 0.20.0. One of the SDK's own tests expects
the old behaviour, `event_cache::test_no_gap_stored_after_deduplicated_backpagination`: the
write-up says what it would expect instead.

## matrix-sdk 0.21.0 + a room that is open keeps what it holds through a limited answer

Ours, added on 2026-12-03, in `src/event_cache/caches/room/state.rs`,
`src/event_cache/caches/room/mod.rs`, `src/event_cache/caches/room/pagination.rs`,
`src/event_cache/caches/room/updates.rs` and `src/event_cache/caches/event_linked_chunk.rs` of
`matrix-sdk/` (each says so at its top); about 480 lines in `matrix-sdk.patch`. Not upstream:
0.20.0 and its `main` let go of all a room's cache holds in memory but the last chunk at every
limited answer with a gap (looked at on 2026-12-03); not reported
(`docs/upstream/sdk-limited-answer-lets-go-of-the-open-room.md`).

Why it is needed: the room on screen is subscribed to with matrix-sdk-ui's room subscription,
which asks for 20 events an answer (`DEFAULT_ROOM_SUBSCRIPTION_TIMELINE_LIMIT`). Where more came
between two answers (a burst, or a slow device), the answer is limited, with a gap before its
twenty, and `handle_sync` let go of everything else (`shrink_to_last_reloaded_chunk`): the
timeline got a `Clear` and the twenty, and a reader who was further up lost their place and
what they had loaded. Covered by the web's tail window test. Raising the subscription's limit was measured
instead (2026-12-03, a room of 200 messages): the steady answer
with one new message is the same at any limit (0.8 KB plain, 1.5 KB with encrypted-sized
events), but every room opened, and every subscribed room at each new sync session, gets the
limit's events: 24 KB at 20, 54 KB at 50, 105 KB at 100 with encrypted-sized events, on
both lab servers. A burst longer than the limit, or a pause, still lets go of everything.
Filling the hole costs nothing until there is one, and then a page or two.

What it does: `handle_sync` keeps what is held when the answer is limited with a gap, the cache
has subscribers (a timeline is open), and events are held before the gap
(`EventLinkedChunk::holds_a_hole`): the gap stays between them and the answer, which goes after
them, and no `Clear` goes out. `RoomEventCache::handle_joined_room_update` (and its twin for a
left room) then starts `fill_hole`, one task per room at a time: it pages back from the newest
gap (as every back-pagination does) until no gap stands after held events, at most 5 pages of
30 events. A hole still there after that, or a page that failed, has what is held before it let
go of as before (`let_go_before_a_hole`), and the subscribers are told. Where the reader had
paged back to the room's start, the pagination's status said so, and a back-pagination answered
that at once without asking the server: the status is set back, as the shrink does.

Meanwhile what the room's subscribers are told is held back (`RoomEventCacheUpdateSender::hold`,
in `updates.rs`), the answer's events too, and told in one update once the hole is filled or
let go of, or after 2 seconds at most (then the rest as it comes); a new subscriber is told
what was held back first. Told of the answer's events at once, a timeline shows them right
under what was held before the hole (it shows no gap), with the line above what is new over
them: a reader at the end sees that line, and every app offers the way up to what is new only
until its line has been seen, so once the hole was filled none would lead up to it.

And a back-pagination whose page comes down to the events held right before its gap and goes no
further closes that gap (`meets_what_is_held` in `conclude_backwards_pagination_from_network`): only the new events
go in, the held ones stay where they are, and no new gap is put in. Those events must be the
page's oldest, held in the same order with no gap among them, and someone else's must be among
them (the send queue puts the user's own at the end without knowing what came before them).
Without that, the held ones were taken out and put in again (a timeline shows them go and come
back), and a further page was asked for to find them all known. A room that is not open lets go
of what it holds as before; so does an open one when its timeline is closed (the auto-shrink).

Tested by `a_burst_into_the_open_room_keeps_what_it_holds`,
`a_hole_too_long_to_fill_lets_go_of_what_is_held` and
`a_hole_slow_to_fill_holds_back_what_came_for_two_seconds` in
`crates/smaltino-core/tests/event_cache.rs` (the first fails without the change: without
keeping, what was held is let go of; without the rule for a page that comes down to what is
held, a second page is asked for, which the stand-in server does not have; without setting the
status back, a reader who had reached the room's start has the hole let go of), and by
`a_burst_into_the_open_conversation_keeps_the_readers_place` in
`crates/smaltino-core/tests/lab.rs`, where 60 messages come while the reader's sync answer is
held at the lab proxy: without the change the list was made anew from the newest twenty on both
lab servers; with it every line keeps its item and the burst goes in after them. And by
`a_night_away_from_an_open_conversation_comes_in_whole_under_the_line` there, where 80 messages
come while the reader's device does not sync: the conversation gets them in one update, all
under the line; without the hold-back the newest twenty stood right under the line first, and
without the change the conversation was made anew from them (both on both lab servers). Three
earlier tests in `event_cache.rs` see an answer after a hole with the conversation closed now.

When it can go: when a release of matrix-sdk keeps what an open room holds through a limited
answer and fills the gap (the tests above pass without the change). Upstream on 2026-12-04: not
yet (`room/state.rs`, `room/mod.rs`, `room/pagination.rs` and `room/updates.rs` in `main` of
2026-12-03 as in 0.20.0); no open issue or pull request about it found. Letting go at a limited
answer is upstream's choice since #4694 (2025), as a timeline shows no gap; an earlier report of
the symptom, #4956, was closed as not planned. Three of the SDK's own tests expect the old
behaviour (`event_cache::test_reset_while_backpaginating`,
`send_queue::test_sending_event_still_saves_sync_gap`, and matrix-sdk-ui's
`timeline::pagination::test_timeline_reset_while_paginating`): the write-up says what each would
expect instead.

## matrix-sdk 0.21.0 + what the send queue puts in the cache says which transaction it was sent under

Ours, added on 2026-12-04, in `src/send_queue/mod.rs` of `matrix-sdk/` (which says so at its
top); about 30 lines in `matrix-sdk.patch`. Not upstream: 0.20.0 builds that event without it
(`build_timeline_event`); not reported
(`docs/upstream/sdk-send-queue-copy-has-no-transaction-id.md`).

Why it is needed: once the server has taken an event, the send queue does two things: it tells
the room's timelines that it was sent (`SentEvent`, through the send queue's updates), and it
puts the event into the room's event cache without waiting for the sync
(`insert_sent_event_from_send_queue`), which tells the timelines through the cache's updates. A
timeline hears the two in two tasks of its own, in either order. When the cache's copy came
first, the timeline could not take it for the local echo it stood for: the echo had no event ID
yet, and the copy no transaction ID (the server's own copy has it in `unsigned` for the device
that sent it, the send queue's had not). So it showed both, the message and its echo, until
`SentEvent` came and took the echo out ("Message echo got duplicated, removing the local one").
In WebKit that was 7 of 20 runs of the web's "a button leads to the first unread message" (one
of them failed, its strict locator finding the message twice), as in one run of 84 before. The core's `snapshot` (timeline.rs)
leaves out an echo whose transaction ID a sent event carries, but this copy carried none.

What it does: the event the send queue puts in carries `unsigned.transaction_id`, as the server's
copy does for this device. Whichever word comes first, the timeline turns the echo into the sent
event (`recycle_local_or_create_item`), and the core would leave a leftover echo out.

Tested by `what_the_send_queue_puts_in_the_cache_knows_the_copy_being_sent` in
`crates/smaltino-core/tests/faults.rs`, where the sync's answer with the message is held at the
lab proxy, so the cache's copy is the send queue's (fails without the change), and by counting
that warning in WebKit runs of the web test: 7 of 20 before, none in 40 after (20 on each lab
server).

When it can go: when a release of matrix-sdk gives what the send queue puts in the cache the
transaction ID it was sent under (the faults test passes without the change). Upstream on
2026-12-04: not yet; `main` of 2026-12-03 builds the event the same way, and no issue or pull
request about it was found. #7418 (in the entry on the send queue's order above) marks the send
queue's copy with a flag, but gives it no transaction ID. `send_queue/mod.rs` changed in `main`
on 2026-12-03 elsewhere in the file (extra content kept apart from the queued event); the patch
applies there with offsets (a dry run). None of the SDK's own tests fails because of this change
(their integration and unit tests, run from the 0.20.0 tag with our patches, fail the same with it
as without it).

## matrix-sdk 0.21.0 + a thread's history goes back to its root, in as many pages as it is long

Ours, added on 2026-12-18, in `src/event_cache/caches/mod.rs`,
`src/event_cache/caches/event_linked_chunk.rs` and `src/event_cache/caches/thread/mod.rs`,
`thread/state.rs` and `thread/pagination.rs` of `matrix-sdk/` (each says so at its top); about
500 lines in `matrix-sdk.patch`. Not upstream: 0.20.0 has both faults below. The first is
matrix-org/matrix-rust-sdk#7036 (open, no pull request), the second #7625 (open), for which
#7633 (open) mends only the part from the store (looked at on 2026-12-18). Facts for the owner
to add there: `docs/upstream/sdk-thread-history-gaps-and-start.md`.

Why it is needed: a thread is paged back while the reader goes up, until the SDK says its
start is reached. Two things went wrong with the answers that came by sync while the room was
open, as a thread's answers mostly do.

- A gap before every answer. A thread put the room's previous-batch token before every sync
  answer with events of it, as a gap (the room's own cache does not, for an answer that is not
  limited). Both lab servers give every answer a token. Each gap was paged back to the root
  again before the start counted as reached, a request for events the thread had: 24 pages of
  30 for a thread of 25 answers read while the app ran, and after a restart, with a gap and a
  chunk from the store for each answer, 132, 82 and 57 pages for threads of 70, 70 and 55
  answers on asaroton, 138, 90 and 81 on Synapse. The apps go on loading while the reader is at
  the top, so it shows as a thread that keeps loading.
- The start without the root. A server that gives no token with an answer that is not limited
  (the report's) leaves the answers with no gap before them. Of a thread in more than one chunk
  in the store, the first counted as the start after a restart because nothing came before it.
  Of one that the cache held whole, with nothing to page back, the SDK asked the server from
  the thread's end; the page brought only answers the cache held, so the server's token was
  dropped and the start counted as reached, with or without a restart. The thread was read
  without its root and the answers before those that came by sync, on both lab servers once
  the lab proxy took the token out.

What it does:

- `Caches` counts the sync answers of the room that may leave a hole (limited, and not going on
  from what the room's cache holds, the entry above on limited answers), and each thread notes
  the count when it last had events (`had_every_answer`, `had_events`). An answer that is not
  limited, for a thread that holds events and had every such answer since its own last one,
  goes on from what the thread holds: `handle_sync` puts no gap before it. A thread hears only
  of the answers with events of its own, and a limited one without any can leave a hole in it;
  that is why the room's rule alone would not do. A thread that is loaded anew (at a start of
  the app) keeps the gap of its first answer.
- In `thread/pagination.rs`, a first chunk from the store is the start only if it begins with
  the root (as #7633 has it), and a page of events the cache holds ends back-pagination only
  where the thread's chunks in the store hold the root, or the server gave no token. A page
  asked for from the thread's end while the cache holds part of it (no gap, no root) went
  before all the cache held. Now, of known events alone, it stays where it is, with the
  server's token before it as a gap; else it goes where its newest answer stood, before what
  came by sync meanwhile, what is held and older staying before it
  (`EventLinkedChunk::insert_events_before`); with none of it held, at the end with its gap,
  unless it reaches the root, then before all, as before.

Tested by `crates/smaltino-core/tests/thread_history.rs`, through the core's own API:
`a_thread_read_after_a_restart_goes_back_to_its_message` (three threads of 70, 70 and 55
answers that come by sync while the room is open, one read while the app runs, a restart, each
read back to its start, which must hold the root and every answer once and in order within a
page for every 30 answers and three more) and
`a_thread_whose_answers_came_without_a_token_goes_back_to_its_message` (the lab proxy takes the
room's token out of the sync answers while 70 answers come). Without the change both failed on
both lab servers (24 pages for the thread read while the app ran; the root missing after one
page); with it the threads took 1, 1, 1 and 3 pages, and 1 without a token, in each of 5 runs
on each lab server. The core's event cache tests and the thread tests in `lab.rs` pass with it.
The SDK's own event cache tests (75 integration tests, 23 of them on threads, and 112 unit
tests, run from the `matrix-sdk-0.20.0` tag with the patches here) fail the same with it as
without it: two integration tests that the entries above name, and the unit test
`sliding_sync::tests::pos_and_event_cache::test_pos_is_persisted_after_the_event_cache`. A
first version put a page that brought only the root at the end;
`test_thread_contains_its_root_event` caught it.

When it can go: when a release of matrix-sdk passes both tests without it, that is with
#7036 and #7625 fixed for both the store and the network. #7633 alone is not enough: the
whole thread fits in the store's first chunk, and the request from the end ends it.

## matrix-sdk 0.21.0 + a thread's latest answers are not put above its root

Ours, added on 2026-12-24, in `src/event_cache/caches/thread/state.rs` and
`src/event_cache/caches/thread/pagination.rs` of `matrix-sdk/`, with the room's
`forget_gaps_right_before` moved from `src/event_cache/caches/room/state.rs` to
`src/event_cache/persistence.rs` for both to use (each says so at its top); about 170 new lines
in `matrix-sdk.patch`. Not upstream: a thread's cache in 0.21.0 leaves a gap where it is when
another is put in right after it, as a room's does (matrix-org/matrix-rust-sdk#7168, the entry
on that above).

Why it is needed: on a device just signed in, the room list brings a thread's latest answer with
a gap before it, and the room, once open, its latest twenty events with a gap before those, that
answer among them. The answer is taken out of its first place as a duplicate, which leaves the
two gaps together in the thread, as in the room. Paging back filled the later gap down to the
thread's root, said the start was not reached, and went on over the earlier: its page is the
thread's latest answers once more. Where someone else wrote one of them, the deduplicator took
the page for known and nothing went wrong; the user's own alone it never does
(`non_empty_all_duplicates`), and they were taken out and put in where the gap was, above the
root. A reader who stayed near the top had the whole thread paged back a second time, which put
it in order again; one who had gone to a message near the start saw the thread's end above its
beginning, in all three apps.

What it does:

- Before a gap of a thread is paged back over (`load_more_events_backwards`),
  `forget_needless_gaps` takes away the gaps that stand right before it, and the gap itself
  where the thread's root comes right after it: nothing of a thread comes before its root. Not
  when a gap is put in, as in a room: a thread's gaps are paged back over from the latest to the
  earliest, so nothing comes between two that stand together until the later one is asked for,
  and the gaps a store holds from before this change are seen as well.
- A page over a gap goes before what is held between the page's newest answer and the gap. That
  came after the page: the gap stood behind it, at the end, after a first page with a token and
  no events in it. This widens the place the entry above gives a page asked for from the
  thread's end (`place_before`).

Tested by the thread tests in `crates/smaltino-core/tests/event_cache.rs` (a stand-in
homeserver), which look at the order after every page and at which tokens were asked for: of the
20 that came with it, seven fail without the change, five on the first point and two on the
second. One more looks at a thread that was left in the wrong order before this change: it is
put right when it is read to its start. And by
`a_thread_of_ones_own_read_on_a_new_device_goes_back_to_its_message` in
`crates/smaltino-core/tests/thread_history.rs`, two threads of 130 answers on a lab server, one
of which gets more while it is read, in order at every step. In the apps: iOS
`ThreadTests/testOlderQuotedAnswerOpensInTheSameThread`, Android
`LinkedMessageTest#aQuoteOfAnOldThreadReplyOpensThatReplyInItsThread` and the web's "a long
thread read back from a quoted answer has its first message on top".

When it can go: when a release of matrix-sdk drops a thread's gap that a new one follows (#7168
mended for threads too) and the tests above pass without it.

## matrix-sdk-ui 0.21.0 + a timeline takes its senders' profiles anew when the members are loaded

Ours, added on 2026-12-18, in `src/timeline/builder.rs`, `tasks.rs`, `controller/mod.rs` and
`mod.rs` (each says so at its top); about 200 lines in `matrix-sdk-ui.patch`. Not upstream:
the timeline of 0.21.0, and of matrix-rust-sdk's `main` of 2026-12-17, takes a sender's profile
anew only when a sync reports a change of who goes by which name
(`RoomEventCacheUpdate::UpdateMembers`), or, for a profile it has none of, from
`Timeline::fetch_members`. No issue about it was found (looked at on 2026-12-18); not reported.

Why it is needed: members are loaded lazily, so a room's member list is fetched whole when the
room opens (`Room::sync_members`, which the core calls). `BaseClient::receive_all_members` then
writes every member and the room's map of display names to the store, and says so only on the
room's `room_member_updates_sender` (`RoomMembersUpdate::FullReload`); no sync reports it, so no
`UpdateMembers` reaches the timeline. Items made before that kept the profile they were made
with. A sync that brings a member the list had already brought reports no change either. So,
where the answer came after the conversation was on the screen:

- someone who had taken the name of a member the sync had not named was shown by that name
  alone, without the Matrix ID that tells them apart (`display_name_ambiguous` false), until the
  room was opened again: the web test "names that run the other way ... two of the same name
  are told apart" failed now and then on Synapse (2 and 4 of 6 runs on 2026-12-18) with the
  second twin's name alone, where the server's answer came before the sync told of the first
  twin;
- a sender whose message came with older messages (whose members' events the SDK does not keep)
  before the answer had no profile at all, and kept none: their user name stood there for good.

Now the timeline listens to `room_member_updates_sender` from before its first items take their
profiles (`members_reload_task`, beside the task for calls), and on a `FullReload`, or on an
update it missed, takes the profile of every sender it holds anew
(`TimelineController::force_update_all_sender_profiles`; an item whose profile is the same is
left as it is). Each sender's profile is looked up once, before the items are locked for
writing, and not item by item under the lock as `force_update_sender_profiles` does, so that
the timeline's other updates (a page of older messages) do not wait for the lookups. (With
the change, the web test "a message that comes while older ones load leaves what is read where
it is" failed now and then on Synapse, 6 of 161 runs against 0 of 80 without it: the web app
left older messages undrawn above a view that did not move; `web/src/RoomView.tsx` now draws
or loads them as a scroll would.) Tested by the web
tests "names, and who is who, follow the room's members where they come after its messages" and
"one who takes the name of a member who keeps quiet is told apart" (`web/e2e/chat.spec.ts`),
which hold the server's answers back to come in that order: without the change each failed in
3 of 3 runs on both lab servers. And in the core, for Android and iOS, by
`a_name_taken_from_a_quiet_member_is_told_apart_when_the_members_come_late`
(`crates/smaltino-core/tests/faults.rs`), which holds the answer to who is in the room at the
lab proxy: without the change it failed on both lab servers.

When it can go: when a release of matrix-sdk-ui takes the senders' profiles anew after a whole
member list was loaded, or `receive_all_members` reports the changes of who goes by which name
as a sync does (the three tests pass without the change).

## matrix-sdk-ui 0.21.0 + no receipt of a thread for its first message

Ours, added on 2026-12-25, in `TimelineController::should_send_receipt`
(`src/timeline/controller/mod.rs`); about 20 lines in `matrix-sdk-ui.patch`. No issue about it
upstream was looked for yet; not reported.

A thread's timeline shows the message it hangs under at its head, but that message is in the
main timeline, and read there. The SDK pointed a read receipt with the thread's `thread_id` at
it in two cases: marked as read while the thread had no answers (yet: before they were loaded
too), and while its latest one was the reader's own, where the SDK looks back for the latest
message of someone else. Synapse answers such a receipt with HTTP 400, so that marking the
thread as read failed. Now such a receipt is not sent; with only answers of the reader's own the
receipt goes to the latest of those where the thread is marked as read, as it does in a room.
The main timeline's receipt for the same message goes as ever.

Tested by `a_threads_first_message_gets_no_receipt_of_the_thread`
(`crates/smaltino-core/tests/faults.rs`), which counts at the lab proxy: without the change it
failed on Synapse with that 400.

When it can go: when that test passes without the change.

## Gone with the move to 0.21.0

On 2026-12-18 these changes went, as 0.21.0 has each of them as we had taken it over (and as
each entry's "when it can go" said):

- matrix-sdk-ui + #7570 (issue #7533): a timeline whose task fell more than 32 changes behind
  its event cache subscribes again when it reloads, instead of reading the lagged channel on,
  whose changes were already in the reloaded events (events shown twice, or a change landing
  on the wrong item). For a room's, the pinned events', an event-focused and a thread's
  timeline. Its regression test is in the release, in the later form upstream gave it.
- matrix-sdk + #7551: `Recovery::reset_identity` resets cross-signing first, and deletes the
  backup, switches recovery off and makes a new backup only once the server allowed that
  (`CrossSigningResetHandle::auth` says whether its call finished the reset). Before, a reset
  given up at the password left the old identity without its backup and recovery
  (`an_identity_reset_given_up_at_the_password_keeps_the_backup` in `lab.rs`).
- matrix-sdk + #7511 (issue #7442): forgetting a room removes its event cache's state
  (`StateLock::clear_and_remove`) with its caches, so a room forgotten and joined again can be
  set up anew (`a_room_left_is_listed_and_forgotten` in `lab.rs`). Our
  `forget_event_focused`, beside it in `states/mod.rs`, stays (its own entry above).
- matrix-sdk-indexeddb + #7580 (issue #7395): the browser's key store commits the transaction
  that writes its lease, so the SDK's lock on it between the page and the service worker holds
  ("only one tab uses the session at a time" in `web/e2e/chat.spec.ts`); with its test's part
  in matrix-sdk-crypto (`cryptostore_integration_tests_time!` in a browser).

## Gone with the move to 0.20.0

On 2026-12-01 these changes went, as 0.20.0 has what they did:

- matrix-sdk-ui + #7248 (commit e3a21fd8): a live timeline is built from the events its
  subscription to the room's event cache gave, so that nothing reaches it twice. In 0.20.0
  (#7284 in its changelog).
- matrix-sdk + #7468: the event cache sends its changes by position before it lets go of its
  lock, for a sync and for loading from disk. In 0.20.0.
- matrix-sdk + a thread's summary sent before the lock is let go (ours,
  `update_thread_summary`): 0.20.0 keeps a thread's summary apart from its root (#7034) and
  sends `UpdateThreadSummary`, no change by position.
- matrix-sdk-sqlite + rusqlite 0.41.1, for SQLite 3.54 (RUSTSEC-2026-0459): 0.20.0 asks for
  rusqlite 0.41.1 itself (libsqlite3-sys 0.39.1, SQLite 3.54.1). `crates/smaltino-core/tests/stores.rs`
  still opens the store made by the build before that change
  (`tests/fixtures/stores-sdk-0.19.1-sqlite-3.53.2/`).
- ruma-client-api 0.25.2 + `sync_events::v4`: ruma-client-api 0.26.0 has it (see the entry on
  sliding sync above).

## matrix-sdk-base and matrix-sdk 0.21.0 notification timing

Sliding sync can send a room's recent history and new messages in the same response.
The server marks the last `num_live` timeline events as live. The published SDK evaluates
push rules for each event, then discards that distinction. Our copy carries it through to
the notification handler together with the monotonic start of the sync request. This lets
the app announce a live message even if the device clock is ahead. For a history event,
the server's `unsigned.age` and the session duration when the request went out can establish
that it was sent during the session, including after a pause. A delayed response cannot
make pre-session history eligible.

Remove these changes when a released SDK exposes the same information or equivalent
notification filtering. The session-boundary tests in `crates/smaltino-core/src/announcements.rs`
and the `announcements` lab test cover the behavior.

## matrix-sdk 0.21.0 + a thread that only an own read receipt brings is not limited

Taken from manuroe's commit e891fb80b ("Don't push a gap in a thread for a read receipt
alone"), the first fix in [manuroe/matrix-rust-sdk#1](https://github.com/manuroe/matrix-rust-sdk/pull/1),
an open pull request in a fork of matrix-rust-sdk (Apache-2.0) that its author marks as
indicative, not to be merged as it is. Added on 2026-12-08, in
`src/event_cache/caches/aggregator.rs` of `matrix-sdk/` (which says so at its top); about
twenty lines in `matrix-sdk.patch`. For [#7590](https://github.com/matrix-org/matrix-rust-sdk/issues/7590),
open; `docs/upstream/sdk-own-thread-receipts-slow-sync.md` has the numbers.

Why it is needed: the first answer of every sliding sync connection, which Smaltino begins at
every sign-in and every start of the app, carries the account's own read receipt in every
thread it has read. The event cache gave each of those threads an empty timeline that took the
room's `limited` and `prev_batch`, and so each thread put a gap holding the room's token in its
store and let go of what it held, one thread after the other, before the sync took its next
answer. Now such a thread's timeline is not limited and has no token: the receipt is handled
and nothing else changes. On the Android emulator, with 629 read threads, the first answer of
the lab asaroton took 1.27 s instead of 1.96 s after a sign-in and 0.76 s instead of 1.21 s
after a start of the app (each build by turns, medians of three); that of the lab Synapse
1.33 s instead of 1.37 s and 0.78 s instead of 0.86 s. The core's tests ran against both lab
servers with it: 363 and 364 of 366 passed, the `a_thread_*` tests among them; the five that
failed (a registration the lab refused, and three that wait on timing) fail now and then without
it too, and each passed twice by itself.

Not taken from that pull request: its second fix, which makes no thread cache only to carry a
receipt, and would take most of what is left (0.6 to 1.1 s on the emulator). It needs two more
of its commits to keep a thread's count and a receipt that moved while the thread was not
loaded, those overlap our count patch above, and its author lists open points.

When it can go: when a release settles #7590 (`crates/smaltino-core/tests/thread_receipts.rs`
measures it on the desktop).

## matrix-sdk 0.21.0 + the recovery's state without asking again for what is not there

Ours, added on 2026-12-12, in `src/encryption/recovery/mod.rs`, `src/account.rs`,
`src/client/mod.rs` and `src/sync.rs` of `matrix-sdk/` (each says so at its top); about
three hundred lines in `matrix-sdk.patch`. Not upstream: 0.20.0 asks the server each time
(looked at on 2026-12-12); not reported.

Why it is needed: the SDK works out whether the account's recovery is on (`RecoveryState`)
at every start of a client, after every query of the account's own keys that brings its
identity, whenever the backup's state changes, and when sync or another device sends
something about secret storage. Each time it asked the server for the account's default
key, `GET /user/{userId}/account_data/m.secret_storage.default_key`, and for an account
without recovery, which has none, the server answered with a 404. In a day the production
server answered 53 requests for single events of the account's data with a 404 (December
2026); three minutes of a session in the web app and a reload asked for the default key
ten times, on each lab server (none now).

What it does: `Account::fetch_account_data_unless_synced_absent` asks the server for a
global account data event, as `fetch_account_data` does, unless it is known that the
account has none, which is as good as asking; then it gives none without asking. Known,
where this client has not written one since sync last brought it, and either sync showed
it (the store has had the account's data from sync, as it holds `m.push_rules`, which
servers send with the rest, so not before the first sync of a new sign-in; and it holds no
event of that type), or the server said so in this run, to a request here or through sync,
and nothing changed since (`ClientLocks::account_data_not_found`). An event written empty
counts as not there: account data cannot be deleted otherwise, and some servers (asaroton)
then say it is not found, others (Synapse) give the empty content. `set_account_data` and
`set_account_data_raw` note each type written (`ClientLocks::account_data_written_here`)
and take it out of what is not there; `call_sync_response_handlers` takes each type that
sync brings out of what was written here, and counts it as not there where it comes empty,
as there where it does not, before the handlers run. Checks at the same time (at the start
there are several) ask once: one asks at a time (`ClientLocks::account_data_asking`). The recovery's state is worked out
with it (the default key, and where it matters whether backups were switched off on
purpose, `m.key_backup` and its older name) when nothing was done here: at the start, from
the event handlers, after a change of the backup's state or a query of keys. After
something done here (switching recovery on or off, a new key, recovering, a reset) the
server is asked, as before; and so it is before backups are switched on by themselves,
which acts on the answer.

An event that the store holds is asked for otherwise, as before, and not read from the
store: the store may no longer have it as the server does. The base client keeps no event
that it cannot read, and an event deleted by writing it empty, as the recovery does with
the default key at a reset of the identity, cannot be read, so that the store keeps the key
before it, for good. (A first version, on 2026-12-12, read the store's copy; after a reset
of the identity recovery then seemed on, and the identity reset tests in `faults.rs`
failed.) An account with recovery is therefore asked for its default key as often as
before, and the server finds it; an account without recovery is not asked, nor, after the
first request of a run, one whose recovery was taken away.

`recovery_that_is_not_there_is_not_asked_for_again` in
`crates/smaltino-core/tests/faults.rs` counts the requests: at most two at a sign-in, none
after a new start and a query of the account's keys; recovery set up elsewhere is seen
through sync; recovery taken away elsewhere (written empty) is off after a new start,
asked for once then and not after a query of keys.
`recovery_set_up_here_stays_set_up_until_sync_brings_it_back` delays the sync that brings
back the default key this device wrote, has a query of keys happen meanwhile, and checks
that the state stays on. The identity reset tests in `faults.rs` check that recovery is off
after a reset. The web test "a session asks once for account data and statuses that are
not there" counts a whole session in the browser.

When it can go: when a release of matrix-sdk works the recovery's state out without asking
for what sync showed is not there: when the tests above pass without this change.

## matrix-sdk 0.21.0 + an access token given up goes out no more

Ours, added on 2026-12-21, in `src/client/mod.rs` and `src/authentication/mod.rs` of
`matrix-sdk/` (each says so at its top); about fifty lines in `matrix-sdk.patch`. Not
upstream: 0.21.0 sends every request with the access token it holds, also one the server has
refused for good (looked at on 2026-12-21); not reported.

Why it is needed: when the server ends a session (`M_UNKNOWN_TOKEN` that no refresh mends: the
device was deleted, or signed out from elsewhere), the core stops the sync and the send queue
(`crates/smaltino-core/src/session_end.rs`). What the SDK does by itself went on: right after a
sign-in it sets up encryption, one request after another (cross-signing, then the backup and
the recovery), and each step that failed with the refusal was followed by the next, refused
again. On a slow network a device deleted that early asked twice more after the end; a device
whose session the server ended while the app was closed meets the same at its next start.
`Client::give_up_access_token` marks the access token held now as given up, until new tokens
are set (a sign-in, a refresh). `Client::send_inner`, through which the client's requests go,
then sends nothing that needs the token: such a request fails at once, before anything goes
out (also before the supported versions are asked for its path), with the error a request
made without a token gets (`IntoHttpError::Authentication`); one that can do without goes out
without it. The core gives the token up the moment it takes the session as ended.
`session_end_while_encryption_is_set_up_asks_nothing_more` in
`crates/smaltino-core/tests/faults.rs` keeps the upload of the cross-signing keys at the lab
proxy until the session has ended, and fails without the change;
`session_end_device_deleted_is_signed_out_and_asks_nothing_more` failed without it with the
lab proxy slowed (`LAB_PROXY_SLOW_MS=300`, `scripts/lab-proxy.py`).

When it can go: when a release of matrix-sdk stops sending with a token the app has given up,
or has a way to end a session locally that does the same (the tests pass without the change).

## matrix-sdk-crypto 0.21.0 + a secret request from a device verified a moment later is answered

Ours, added on 2026-12-21, in `src/gossiping/machine.rs` (which says so at its top); about
85 lines in `matrix-sdk-crypto.patch`, with the switch for tests below. Not upstream: 0.21.0
answers a secret request only from one of the account's devices that is verified when the
request is handled, and drops it otherwise (looked at on 2026-12-21; the file's own TODO at
its top says as much); not reported.

Why it is needed: a device that is done comparing emoji asks the account's other devices for
its secrets (the keys of cross-signing and of the backup) at once, in the same batch of
requests as its own `m.key.verification.done`. The batch goes out side by side, each request
on a connection of its own over HTTP/1.1, and a request can reach the server before the done.
The batch holds both when the other device's MAC and done come in together, or the done first
(`a_verification_done_that_arrives_before_its_mac_still_ends_it`). The other device then had
the requests before the done that makes the new device verified for it, dropped them, and was
never asked again: the new device was verified, but without the backup's key (it did not back
up, nor read older messages from the backup) and without the keys to verify others with. Now
a secret request from one of the account's own devices that is not verified yet is kept
(`waiting_for_verification`, at most 64, for ten minutes, as long as a verification may last)
and looked at again each time incoming requests are handled, after each sync answer: once its
device is verified it is answered as if it had come then. A request that comes again, or is
cancelled, takes the place of the kept one. A request from another account's device, or one
the SDK does not know, is dropped as before.
`a_secret_request_that_overtakes_its_done_is_answered_once_verified` in
`crates/smaltino-core/tests/faults.rs` keeps the new device's done at the lab proxy until the
other device has had the requests, and fails without the change ("the phone trusted": verified,
not backing up); `a_verification_done_that_arrives_before_its_mac_still_ends_it` failed so
without it with the lab proxy slowed (`LAB_PROXY_SLOW_MS=300`).

Apps on matrix-sdk-crypto without the change, Element X among them, drop such requests from a
new device; a new Smaltino device sends its requests only behind its done since (the next
entry). Since that test's phone is a Smaltino device too, it plays an app without the next
entry's change (`Encryption::send_secret_requests_behind_done(false)`).

A switch for tests turns the keeping off, for a test to play an app without the change:
`OlmMachine::keep_secret_requests_until_verified(false)` (in `src/machine/mod.rs`, which says
so at its top), or `Encryption::keep_secret_requests_until_verified(false)` in matrix-sdk.
Both are `#[doc(hidden)]`; nothing but the tests turns them.

When it can go: when a release of matrix-sdk-crypto answers a secret request whose device is
verified a moment after it came (the test passes without the change). The next entry is no
reason to take it out: it mends what a Smaltino device sends, this what it receives from
other apps.

## matrix-sdk 0.21.0 + our secret requests go out behind our done

Ours, added on 2026-12-21, in `src/encryption/secrets_behind_done.rs` (new),
`src/encryption/mod.rs` and `src/encryption/verification/sas.rs` (each says so at its top);
about 270 lines in `matrix-sdk.patch`, with a switch for tests. Not upstream: 0.21.0 sends a
verification's secret requests in the same batch of outgoing requests as its done, or while
`SasVerification::confirm` is still sending the done (looked at on 2026-12-21); not reported.

Why it is needed: the other side of the entry above. A new device that is done verifying
asks the account's other devices for the secrets it lacks at once; the crypto machine stores
the requests as it marks the verification done, and they went out with the next batch of
outgoing requests, side by side with our `m.key.verification.done`, or while
`SasVerification::confirm` was still sending our MAC and done (when the other side's MAC came
while ours was on its way). A request could reach the other device before the done, and an
app on matrix-sdk-crypto without the entry above, Element X among them, drops a secret request
from a device that it has not verified yet: the new Smaltino device was verified there, but
without the backup's key (it did not back up, nor read older messages from the backup) and
without the keys to verify others with. Now `Client::send_outgoing_requests` takes the secret
requests out of a batch that carries a done and sends them once every done in it is through
(the server answered it); if a done is not, they stay in the crypto store, unsent, and go out
behind it when the next batch sends it again. While a `SasVerification::confirm` is sending
our MAC and done itself (`Confirming`), they stay in the store, and `confirm` sends what
waited once it has finished. The crypto crate is unchanged for this: the requests are still
made and stored as before, only sent later, and a restart sends them as it did.

`secret_requests_go_out_behind_their_done` in `crates/smaltino-core/tests/faults.rs` has
the other device drop early requests as such an app does (the entry above's switch), keeps
the new device's done at the lab proxy for three seconds, and then checks that no secret
request left the new device meanwhile. Without the change it timed out at "the phone trusted",
the new device verified but not backing up (2026-12-21, against asaroton and Synapse). A
switch for tests turns the change off, for a test to play an app without it:
`Encryption::send_secret_requests_behind_done(false)` (`#[doc(hidden)]`); the red run above
had it off on the new device.

When it can go: when a release of the SDK sends a verification's secret requests only once
its done is through (the test passes without the change).

## matrix-sdk-crypto 0.21.0 + a new Olm session is stored with its room key

Ours, added on 2026-12-22, in `src/olm/account.rs` (`Account::decrypt_olm_message`),
`src/machine/mod.rs` (`OlmMachine::decrypt_to_device_event`) and
`src/store/crypto_store_wrapper.rs` (`cache_session`), each saying so at its top, with unit
tests in `src/machine/tests/olm_encryption.rs` and a switch for tests. Not upstream: reported
by someone else as [matrix-org/matrix-rust-sdk#7653](https://github.com/matrix-org/matrix-rust-sdk/issues/7653)
(open since 2026-12-19, no answer, no pull request, looked at on 2026-12-22); `main` at
0b5a3e1 (2026-12-21) stores the session on its own as 0.21.0 does, under the same TODO.

Why it is needed: a pre-key Olm message that carries a room key (the first message of a new
Olm session, as a rule the first key another device sends to this one) was stored in three
transactions. `decrypt_olm_message` wrote the new Olm session as it made it, on its own; the
room key, the message's hash and the rest of the sync answer came with the next
`save_changes`; the account, its one-time key used, after that. A process that ended between
the first two (a notification extension stopped by the system, a woken process killed, a
crash) kept the session and lost the key. The server sends that sync answer again, since its
token was not stored either; the session could not decrypt the same message a second time
("Failed to decrypt a pre-key message with the corresponding session"), and the key was gone,
with every message written with it, until the sender happened to send it again. Now the new
session is only put in the cache of sessions (so that a message after it in the same answer
finds it), and the machine puts it in the answer's changes as soon as the message is
decrypted: it is stored in the same `save_changes` as the room key and the message's hash. A
process that ends before that stores none of them, and the next one makes the session again
from the one-time key, which the account still has. The account is still committed right
after, in a transaction of its own, as before: ended in between, the session and the key are
stored, and the message that comes again is known as one already taken in.

What did not change: when what follows the decryption fails (a room key that is not taken, a
message from a dehydrated device, an error while it is handled), the new session is still
stored, with the answer's changes; when the message does not parse once decrypted, it is
stored at once, as before, since nothing else of that message is. The sender's device, whose
Olm wedging index a new session raises, is still written at once and on its own, as before:
stored without the rest it only shares our room keys with that device once more, and keeping
it there leaves no window in which an older copy of the device could be written back over a
newer one. And a whole answer whose `save_changes` fails while the process goes on (a store
closed under it by a pause) still leaves the cache ahead of the store, for this session as for
every session the answer moved on; that is why `crates/smaltino-core/src/pause.rs` still waits
until no keys are being taken in before it closes the stores.

`a_key_store_ended_right_after_a_new_olm_session_still_gets_its_key` in
`crates/smaltino-core/tests/faults.rs` closes the receiving device's key store right after the
new session was made, as a process that ends there leaves it, puts the app away and makes it
anew on the same store, and waits until the message whose key came in that session can be
read. Without the change it failed against asaroton and Synapse (2026-12-22): the restored app
logged "Failed to decrypt a pre-key message with the corresponding session" and the message
stayed unreadable. The switch: `Account::close_the_store_after_the_next_new_session(user_id)`
(`#[doc(hidden)]`; nothing but the tests calls it). The unit test
`test_a_new_olm_session_is_stored_with_the_room_key_it_brought` drops the transaction and the
changes after the decryption, starts a new machine on the same store and gives it the message
again; it failed without the change (the session stored on its own, the message not decrypted
again). `test_a_new_olm_session_is_kept_when_what_its_message_brought_is_not_taken` passes
with and without it.

When it can go: when a release of matrix-sdk-crypto stores a new Olm session together with
what its message brought (#7653 fixed, and both tests pass without the change); the switch
goes with it.

## matrix-sdk-ui 0.21.0 + the sync for keys takes up the position another process left

Ours, added on 2026-12-22, in `src/encryption_sync_service.rs`, which says so at its top:
`EncryptionSyncService::new` builds its sliding sync with `share_pos()`, the line upstream
has commented out ("TODO: This is racy, needs cross-process lock"), and each instance begins
its connection anew at its first request (`begin_anew_once`, under the store lock where
there is one), as it did before. About thirty lines, in `matrix-sdk-ui.patch`.

Why it is needed: the app's sync for keys and the one a process woken for a push runs to
fetch a missing key (iOS's notification extension, the web app's service worker:
`NotificationClient::retry_decryption`) are on one connection, `encryption`, and the woken
one begins it anew. The app, suspended meanwhile (`crates/smaltino-core/src/pause.rs`), then
went on from its own position, one from before that. Synapse takes such a position; Asaroton
refuses it (`M_UNKNOWN_POS`, "the connection was started over"), and the app began both its
connections anew, the room list's too: once for every resume that followed such a fetch.
Looked for when a production server counted some hundred `M_UNKNOWN_POS` an hour from
Smaltino's apps since the evening of 2026-12-21, nearly all "started over". With `share_pos`
every request takes up the position the connection stands at in the key store, where every
answer leaves it, so the app goes on from the woken process's last answer. The race upstream
feared is closed by the store lock between processes: the app's loop holds it across each
request and the storing of its answer's position (`next_sync_with_lock`), the woken
process's for its whole run (`run_iterations`); without such a lock there is one process,
which runs one of these at a time (the permit). A woken process ended by the system between
beginning the connection anew and storing its first answer leaves no position in the store
(`expire_session` clears it there too), so the app begins anew as well, unrefused. What is
left: an answer whose handling goes on after its loop was stopped (it is not cut short)
stores its position after the lock was let go, over a newer one; that is refused once and
begun anew, as before.

What it costs: nothing that was not there. The lock is taken as upstream takes it: the app's
loop holds it for a whole request, a long poll included (in the lab, an idle app's sync for
keys waited at the server about half a minute at a time), and a woken process that finds it taken tries
once more half a second later and then leaves the keys to the app, without waiting for the
poll; a process woken beside the idle app read its message in 125 to 142 ms, beside a busy one
in 79 to 91 (71 to 90 without the change). Within one process the lock is taken again at once
(it counts its holders). The position read before each request comes with the state that the
sync for keys already read from the store at every request (its to-device token), and the
first request's `expire_session` is one write. In a browser the change does nothing: the
service worker reads only while no page has the stores open (`web/public/sw.js`), and a page
begins its connections anew. It is for iOS's extension, and for Android none: it has no second
process.

`a_devices_life_never_loses_its_sync_positions` in `crates/smaltino-core/tests/lab.rs` lets a
device sync, rest, pause and resume, and be woken for pushes beside its app and while the app
is paused, and counts through the lab proxy what the server refused. Without the change it
failed on both lab servers (2026-12-22): after the resume the app's sync for keys went on from
a position it had used before the pause, which Asaroton refused (and the room list began
anew); Synapse took it. With it, the app went on from the woken process's position, and
nothing was refused.

When it can go: when a release of matrix-sdk-ui shares the sync for keys' position between
processes (the `share_pos` line no longer commented out), or another way keeps the app from
going on from a position a notification process made old.

## matrix-sdk 0.21.0 + a room is joined with a request configuration of its own

`matrix-sdk.patch`, ours, 2026-12-24. `Client::join_room_by_id_with_config` and
`Client::join_room_by_id_or_alias_with_config` in `src/client/mod.rs`: the SDK's
`join_room_by_id` and `join_room_by_id_or_alias`, which now call them, with an optional
`RequestConfig` for the request to the server.

Joining a large room on another server can keep the user's own server busy for minutes, and
the request with it. The SDK gives every request the client's time limit (30 seconds unless
set otherwise), and joining had no way to say otherwise: such a join failed in the apps after
half a minute, while the server went on with it and the room came into the list later all the
same. Its retries fit no better: a proxy's 504 was asked again by the SDK for up to fifteen
minutes, unseen by the core. The core now asks with a limit of its own and without the SDK's
retries, and decides itself what an answer means (`crates/smaltino-core/src/joins.rs`). A
limit for the whole client would have let every other request wait as long; sending the
request past the SDK would have left out what it does with the answer (the room's state, and
which chats are direct).

`a_slow_join_is_waited_for` in `crates/smaltino-core/tests/joins.rs` lets a join wait 34
seconds: it failed on both lab servers without the change.

When it can go: when a release of matrix-sdk takes a request configuration for joining a room.

## matrix-sdk 0.21.0 + no new identity where the account shows signs of having had one

Ours, added on 2026-12-25, in `src/encryption/mod.rs` and `src/encryption/backups/mod.rs`
(each says so at its top); about eighty lines in `matrix-sdk.patch`. Not upstream: 0.21.0
makes a new identity whenever the server gives none (looked at on 2026-12-25); not reported.

Why it is needed: right after a login the SDK asks the server for the account's own keys, and
where the answer holds no cross-signing identity it makes a new one
(`Encryption::bootstrap_cross_signing_if_needed`). For a new account that is right. For an
account that had an identity which the server does not give at that moment (a fault, a server
moved or restored without it) it replaces the identity unasked: the password is at hand right
after a login, so the server allows it, every other device of the account is no longer
confirmed, and everybody who verified the user is told that their identity changed.

What it does: before a new identity is made this way, the account is looked at for signs of an
older one: secret storage (`m.secret_storage.default_key`), or a key backup on the server that
this device did not make itself (it lacks the backup's key, or has another version). Where
there is one, no identity is made; `EncryptionData::identity_missing` remembers it, and the
device's verification state is then `Unverified` instead of `Unknown`, so that the app shows
its ways to confirm the device rather than waiting without end. Only this unasked making of an
identity is held back: starting over by the user's own choice
(`Recovery::reset_identity`) goes on as before. This device's own backup is no sign: where
uploading the identity failed on an account's very first start, the backup was made all the
same, and the next start tries the identity again.

`crates/smaltino-core/tests/identity.rs` has it: `a_sign_in_makes_no_new_identity_for_an_account_with_a_recovery_key`
and `…_with_a_backup` (the lab proxy takes the identity out of the server's answers to the new
device), and `a_first_device_whose_identity_did_not_get_there_tries_again`.

When it can go: when a release of the SDK leaves the making of an identity to the app in this
case, or makes none itself (the tests pass without the change).

## matrix-sdk-base and matrix-sdk 0.21.0 + a room marked as direct is one at once

`matrix-sdk-base.patch` and `matrix-sdk.patch`, ours, 2026-12-25. When the SDK marks a room as
a conversation of two (`Account::mark_as_dm` for a room just made with `create_dm`,
`Room::set_is_direct` after joining one), it writes the account's `m.direct` with the
homeserver, and the client itself knew of it only once a sync brought that back. Now the same
content is taken over at once where the server took it: `BaseClient::receive_direct_rooms` in
`src/client.rs` does with it what a sync does (saves it among the account's data and applies it
to the rooms), called by `Client::took_direct_rooms` from both places. It is saved too, and not
only set on the room, because a sync without account data applies what is saved anew: the mark
would be gone again.

Until then an app showed a conversation of two that it had just made as a room, with the
settings of one, and `get_dm_room` did not find it: asked for a conversation with the same
person again, the core made a second one. And `set_is_direct` starts from what is saved: within
that moment it wrote an `m.direct` without the conversation made just before, which was then
none on the server either (an invitation accepted right after starting a conversation).

`crates/smaltino-core/tests/direct.rs` tests it without a homeserver, and
`a_conversation_of_two_is_one_before_sync_says_so` in `crates/smaltino-core/tests/joins.rs` with
one whose sync is held.

When it can go: when a release of matrix-sdk applies its own change of `m.direct`.

## matrix-sdk and matrix-sdk-ui 0.21.0 + an answer quotes the message as it is now

Ours, 2026-12-26: `matrix-sdk.patch` (`Room::load_or_fetch_event_as_it_is` in
`src/room/mod.rs`, `find_event_as_it_is` and `lies_before_a_gap` in
`src/event_cache/caches/room/`) and `matrix-sdk-ui.patch` (`src/timeline/event_item/content/reply.rs`,
`event_handler.rs`, `traits.rs`, `controller/`). Not reported upstream.

Why it is needed: an answer whose message is not in the timeline quotes what
`fetch_details_for_event` loads of it, and that was the event as it was first written:

- A correction of it was not looked at, neither one this device holds nor one the server bundles
  in its answer. The quote had the old words until somebody scrolled up to the message.
- A message that this device holds from before a gap in what the sync brought is as it was then.
  One deleted in the gap was still quoted, with its words.
- A correction that came while the conversation was open changed the quote only where the message
  itself was in the timeline.

What it does: the event is loaded with the corrections that the event cache holds, and the latest
valid one counts (`check_validity_of_replacement_events`, by when it was made, as the
specification says). Where a gap lies between the event and the newest one, or its place is not
known, the server is asked for it, once and for three seconds at most; without an answer it is as
the device has it, and so it is where this device cannot read the server's. The corrections that the
sync brought since the gap (`events_since_a_gap`) count with the server's answer, also those that
came while it was waited for; those held from before it do not: one may have been deleted in the
gap, and the server bundles the one that counts. The latest answer under a thread is shown with its corrections too, those this
device holds: the timeline waits for that one, so the server is not asked. And a correction that
comes at the end of a timeline without the message in it is taken over by the answers that quote it,
where its sender is the message's, and it is encrypted if the room is.

`crates/smaltino-core/tests/faults.rs` has it: `an_answer_quotes_what_the_message_says_now` and
`an_answer_quotes_a_corrected_message_that_this_device_holds_without_asking`.

When it can go: when a release of matrix-sdk-ui applies corrections to an embedded event and
does not take an event from before a gap for what it is now (the tests pass without the change).

## matrix-sdk-ui 0.21.0 + a message whose formatting is without end is taken without it

Ours, 2026-12-26: `matrix-sdk-ui.patch` (`src/html_bounds.rs`, a file of ours, and its calls in
`src/timeline/event_item/content/message.rs` and `src/notification_client.rs`; and `html5ever`
in its `Cargo.toml`, the version that ruma-html has). Not reported upstream.

Why it is needed: matrix-sdk-ui sanitizes the HTML of every message with ruma-html, whose tree is
taken apart by functions that call themselves for every level. An event has room for fifteen
thousand `<b>`, which took the app out of its stack: in WebAssembly from some ten thousand levels
on, and natively from some twenty thousand for each megabyte of stack. And as HTML has formatting
go on in the paragraphs after it, four hundred elements and five thousand paragraphs made two
million.

What it does: where the number of tags cannot say that it is all right, the same parser is run
once without making the tree, and what is deeper than five hundred or larger than an event can be
by itself is dropped: the message has its plain text. The core asks the same wherever it reads the
HTML of a message itself: for what is shown (`safe_html`: a caption too), searched and announced.

`crates/smaltino-core/src/timeline.rs` has it (`a_message_too_deep_to_be_read_has_no_formatting`
and its neighbours), and `tests/faults.rs`
(`a_message_formatted_without_end_is_shown_in_plain_words`).

When it can go: when ruma-html bounds what it makes of a string, and takes it apart without
calling itself.

## matrix-sdk 0.21.0 + a request to verify is a room's latest event

Ours, 2026-12-26: `matrix-sdk.patch` (`filter_any_message_like_event_content` in
`src/latest_events/latest_event/builder.rs`, and the crate's own test of it). Not reported upstream.

Why it is needed: matrix-sdk passes over an `m.key.verification.request` when it looks for a
room's latest event, while the room counts it as unread and the timeline has it. In the list a
conversation with nothing else in it said "Room updated" with an unread message beside it, and any
other showed the message before it as if that were the unread one.

`crates/smaltino-core/tests/faults.rs` has it:
`two_who_share_no_encrypted_room_see_each_other_verified`.

When it can go: when a release of matrix-sdk takes it for a latest event too.

## matrix-sdk 0.21.0 + whether a person's identity is the one remembered

Ours, 2026-12-26: `matrix-sdk.patch` (`UserIdentity::has_pin_violation` in
`src/encryption/identities/users.rs`). Not reported upstream.

Why it is needed: a person who was verified and no longer is (`has_verification_violation`) may
have another identity, or the user may have one: a new identity of one's own never vouched for
them. matrix-sdk tells the two not apart, so the app said "Alice's identity has changed since you
verified them" of everybody the user had verified, after starting over themselves. That theirs is
not the one remembered is known to matrix-sdk-crypto (`identity_needs_user_approval`), and this
hands it on.

`crates/smaltino-core/tests/lab.rs` has it: `shields_and_identities_that_changed`.

When it can go: when a release of matrix-sdk tells the pin violation of an identity.

## matrix-sdk-base and matrix-sdk 0.21.0 + a thread's count is kept as the server said it

Ours, 2026-12-26: `matrix-sdk-base.patch` (`ThreadInfo::from_server` in
`src/event_cache/thread.rs`) and `matrix-sdk.patch` (`src/event_cache/caches/thread_count.rs`, a
file of ours, and its calls in `caches/room/state.rs` and `caches/thread/state.rs`). Not reported
upstream; item 3 of [#7200](https://github.com/matrix-org/matrix-rust-sdk/issues/7200) is near it.

Why it is needed: the server says how many answers a thread has with its root, in `m.relations`,
and the event cache takes that off every event it stores. A root that came by paging back had its
"3 replies" for as long as the app ran; read from the store at the next start, it had none. And an
answer that came to such a thread had it counted from what the store holds, the latest from the
server and the new one: "2 replies" where there were four.

What it does: what the server said (how many, which was the latest and when that was sent) is kept
in the thread's `ThreadInfo`, and the answers that are newer count with it; where more are held
than that, those are counted, as before. (When the latest was sent is read from its JSON: the
event that matrix-sdk-common makes of it says that it was sent no later than the thread's root.) An answer that is deleted goes off it, where this device
holds that answer; else it does with the next word of the server. An answer from a device whose
clock is behind counts with the next word of the server too: it seems older than the latest one.

`crates/smaltino-core/tests/lab.rs` has it:
`a_thread_from_before_keeps_its_count_when_the_app_starts_again`.

When it can go: when a release of matrix-sdk keeps the count that comes with a thread's root (the
test passes without the change).

## matrix-sdk-ui 0.21.0 + how far a room is read, without its mark "unread"

Ours, 2026-12-26: `matrix-sdk-ui.patch` (`Timeline::send_fully_read` in `src/timeline/mod.rs`).
Not reported upstream.

Why it is needed: `Timeline::send_single_receipt` with `m.fully_read` also takes the user's mark
"unread" (`m.marked_unread`) off the room, sent or not. A room that the user marks as unread from
its open conversation is left at that moment, which notes how far it was read: the mark was gone
again a tenth of a second after it was set. The core knows which marks are newer than the
conversation, and takes the others away itself (`crates/smaltino-core/src/marks.rs`).

What it does: the same request where `send_single_receipt` would send one, and nothing else.

`crates/smaltino-core/tests/lab.rs` has it: `a_mark_set_while_the_conversation_is_open_stays`.

When it can go: when a release of matrix-sdk-ui sends `m.fully_read` without unsetting the flag,
or lets the caller say so.

## matrix-sdk-base 0.21.0 + the OlmMachine made anew waits for nobody without end

Ours, 2026-12-26: `matrix-sdk-base.patch` (`BaseClient::regenerate_olm` in `src/client.rs`, some
twelve lines). Not reported upstream yet; the code there was the same in 0.21.0.

Why it is needed: when another process had the key store (on iOS the extension that is woken for a
notification), the app reads its keys anew as soon as it has the store back: `regenerate_olm`
takes the write lock on the `OlmMachine`. Several functions of the SDK hold a read guard of it
while they ask the server something, and take a second one to put the answer away
(`Encryption::request_user_identity`, `query_own_keys`, `ensure_initial_key_query` and
`ensure_device_keys_upload` among them). Tokio's lock is fair: once a writer waits, no reader gets
in any more. So the second guard waited for the writer and the writer for the first guard, for
good, and until the app was ended nothing encrypted was sent or read.

What it does: the writer waits a quarter of a second at a time, and gives up its place in the
queue in between, in which who holds a guard gets the second one and is done. One place, and not
every function that holds a guard too long: the next one would be forgotten.

`crates/smaltino-core/tests/two_processes.rs` tests it, without a homeserver of the lab.

When it can go: when a release of matrix-sdk holds no guard of the `OlmMachine` over a request.

## matrix-sdk-crypto and matrix-sdk-base 0.21.0 + a new OlmMachine takes over who listened to the old one

Ours, 2026-12-26: in matrix-sdk-crypto `src/store/crypto_store_wrapper.rs` (`News`,
`take_over_news`), `src/store/mod.rs` and `src/machine/mod.rs` (`OlmMachine::take_over_news`),
and in matrix-sdk-base two lines of `BaseClient::regenerate_olm` in `src/client.rs`; about a
hundred lines. Not reported upstream yet.

Why it is needed: where another process had the key store (on iOS the extension that is woken for
a notification), the app makes its `OlmMachine` anew. Those who listen to the machine are to
notice by the end of their stream: the redecryptor then tries what is unreadable once more, for the
other process can have fetched its key, and listens to the new machine. A stream ends when the old
machine's store is gone. But `Store::devices_stream` and `Store::user_identities_stream` hold on to
it themselves (each has the machine's `VerificationMachine`), so for as long as anybody follows
devices or identities (the account's security, an open conversation, whoever waits for the keys of
who asks to verify) no stream ended, and none told anything any more. The app heard of no key from
then on: a message whose key came after it stayed "Waiting for this message" until the app was
started again. And of the identities and devices it heard nothing either.

What it does: the new machine tells its news of identities, devices, secrets and key bundles where
the old one told it, so that who listens goes on listening; and the old one's streams of room keys
end at once, whoever holds on to it, for their readers are made for that. (Key bundles: the SDK's
own task that takes them in listens once and for all; a note there says that this is not enough on
iOS.) What a followed device or identity can do itself (`Device::request_verification`, say) still
goes by the machine it was asked of; the core uses none of that.

`src/machine_anew_tests.rs` of the core tests it on two machines, and
`a_key_that_comes_late_is_heard_of_after_another_process_had_the_store` in
`crates/smaltino-core/tests/lab.rs` with an app, a server and another process.

When it can go: when a release of the SDK has those streams end, or go on, by itself where the
machine is made anew.

## matrix-sdk and matrix-sdk-base 0.21.0 + a correction deleted with its message says so

Ours, 2026-12-26: `matrix-sdk.patch` (`src/room/redact_correction.rs`, which is new, and
`Room::redact_correction` in `src/room/mod.rs`; `RoomSendQueue::redact_correction` in
`src/send_queue/mod.rs`) and `matrix-sdk-base.patch` (`corrects` in `QueuedRequestKind::Redaction`
and `SentRequestKey::Redaction`, `src/store/send_queue.rs`). Not reported upstream: the field is
our own.

Why it is needed: a message that is deleted takes its corrections along
(`crates/smaltino-core/src/deleted_whole.rs`). What is left of a deleted correction does not say
that it was one, so whoever loads the history later sees one more deleted message. The deletion
says it, in `net.oele.smaltino.correction_of` (the ID of the message), where the server keeps a
field of the request that the specification does not name: Synapse does (looked at on
2026-12-26). The request of ruma has no room for another field, and what the send queue holds
had none for it either; and a deletion should go through that queue, as the message's own does,
to be sent also when there is no connection at the moment.

What it does: the same request with one more field, where the queue was told that what is
deleted is a correction. What an older version of the app left in the queue is read as it was,
and an older version reads what this one left there, without the field.

`crates/smaltino-core/tests/lab.rs` has it: `a_deleted_message_takes_its_corrections_along`.

When it can go: when Matrix has a way to delete a message with all that belongs to it (MSC3912
proposes one) and the servers have it, or when matrix-sdk lets a deletion carry more fields.

## matrix-sdk 0.21.0 + a file is sent as the kind its info is of

Ours, 2026-12-26: `matrix-sdk.patch` (`make_media_type!` in `src/room/mod.rs`, some ten lines).
Not reported upstream.

Why it is needed: an attachment became a picture, a video, sound or a file by its media type
alone. A picture that was sent as a file (`m.file` with `image/png`), or sound whose media type
is `application/ogg`, was another kind of message once it was sent on, and lost what it was sent
with: `AttachmentConfig::extra_content` cannot say it, as the fields the SDK writes itself win.

What it does: where an `AttachmentInfo` is given, its kind is the message's. Without one the media
type says it, as before; and so it comes to the same for a new attachment, whose info
`FileParts::of` makes by its media type.

`crates/smaltino-core/tests/forwarding.rs` has it: `a_file_goes_on_with_all_that_was_said_of_it`.

When it can go: when a release of matrix-sdk lets the caller say what kind of message a file is.

## matrix-sdk 0.21.0 + nothing is sent to someone verified whose identity changed

Ours, added on 2026-12-26, in `src/room/futures.rs`, `src/room/mod.rs`,
`src/send_queue/mod.rs` and `src/encryption/mod.rs` of `matrix-sdk/` (each says so at its top):
`SendRawMessageLikeEvent`,
which every message, reaction, edit, poll, place and custom event goes through, is refused in an
encrypted room where somebody the user had verified has another identity since
(`Room::refuse_for_changed_identities`), until the user has verified them again or withdrawn the
verification. The error is the SDK's own for it
(`SessionRecipientCollectionError::VerifiedUserChangedIdentity`). The send queue takes it for one
that passes: the request keeps its place and the room's queue stops, until the core sets it going
again (`crates/smaltino-core/src/held.rs`). What waited there for thirty seconds or more has the
keys of the verified members asked for first, and a file is refused before it is sent up. About a
hundred and fifty lines, in `matrix-sdk.patch`.

What goes encrypted straight to devices, which is how a call hands out the key to one's sound and
picture (`Encryption::encrypt_and_send_raw_to_device`, called by Vermiculatum with every strategy
of the SDK's that lets a call go on), leaves out the devices of such a person, and the others get
it. What it kept from whom is told to whoever listens (`Encryption::held_back_to_devices`, a
`HeldBackToDevices`): the core does while it is in a call (`crates/smaltino-core/src/call_unheard.rs`),
has the apps say who cannot hear or see us, and sends them that key as soon as it is settled. With
nobody listening they come back among the devices it did not reach, as one does with which no
session could be made, and Vermiculatum tries those again by itself, a minute apart at most. Without
all this a device of the new identity that joined a call going on was handed the key: the SDK's
strategies either give it to everybody, or give it to nobody in the call while one such person is in
it, or leave out everybody who was never verified.

What goes out all the same: what verifies them again (`m.key.verification.*` and its request, which
are messages in that very room), what says who is in a call and that a ring is declined
(`goes_all_the_same`), a redaction, a receipt, and the room's state.

What the SDK does by itself, and why that was not enough. By default (`CollectStrategy::AllDevices`)
nothing: it shares the room's keys with the new identity's devices. Told to use
`CollectStrategy::ErrorOnVerifiedUserProblem`, sharing a room key fails with that error, but (1) a verified person's new device that is not signed yet fails it too,
which happens at every sign-in of theirs; (2) it stands only where a room key is about to be
shared, so that what is not encrypted (a reaction) goes, as does what is sent with a key that was
shared just before; (3) it keeps back the very messages that verify them again; (4) it counts as
changed also those whose identity is the one that was verified, where the user has another one of
their own; and (5) the send queue gives such a request up for good.

`crates/smaltino-core/tests/held_back.rs` fails without the change:
`what_waited_without_a_connection_waits_on_and_goes_when_verified_again` for the queue, the
core refusing the rest before it gets here, and for what goes to devices
`what_goes_to_devices_leaves_out_whoever_changed`, `a_call_going_on_gives_a_new_identity_no_key`
and `whoever_changes_in_a_call_is_unheard_from_the_next_key_on`.

When it can go: when the SDK has a strategy that refuses only for a changed identity, for all that
goes to the room, lets verification through, and has the send queue wait for it; and one that
leaves such a person out of what goes to devices.
