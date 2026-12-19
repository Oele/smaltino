# Upstream notes

Facts about bugs found in the projects Smaltino builds on, for Sander to report in his own words.
matrix-rust-sdk and ruma forbid issues and comments written by AI; Element asks for short text
written by the reporter. So nothing here is posted as it stands, and no agent posts it.

Reviewed 2026-12-08. Each note says at the top whether it is reported, whether it is fixed on the
project's `main`, and how much it matters. Notes whose bug was fixed, already reported with nothing
to add, taken up by someone else, or not reportable as they stood were removed then; they are in git history. Of those, the
reported ones are matrix-org/matrix-rust-sdk#7442 (fixed by #7511), #7445 (fixed by #7468, in 0.20.0),
#7490, #7491, #7492, #7493 and #7494 (open), #6398 (fix pending in #7418), and
element-hq/synapse#20486 (fixed in 1.166.0).

High first: `sdk-backup-lookups-of-missing-keys-repeat.md`, `sdk-verification-done-before-its-mac.md`;
then the medium ones: `msc-search-filters.md`, `sdk-gap-right-before-another-pages-the-room-twice.md`
(a comment on #7168), `sdk-in-room-verification-waits-for-long-poll.md` (a comment on #7424),
`sdk-invite-member-reload-mark-lost.md` (added 2026-12-19),
`sdk-limited-answer-that-goes-on-is-taken-for-a-gap.md`,
`sdk-null-forwarding-chain-and-wedged-sender.md` (comments on #7629 and #7631),
`sdk-pause-under-an-answer-holds-events-twice.md` (a comment on #7302; added 2026-12-19),
`sdk-send-queue-copy-has-no-transaction-id.md`,
`sdk-thread-history-gaps-and-start.md` (comments on #7036 and on #7625 or its pull request #7633);
low: `sdk-add-recent-emoji-without-a-list.md`, `sdk-limited-answer-lets-go-of-the-open-room.md`,
`sdk-forgotten-room-comes-back-with-the-leave.md` (added 2026-12-19),
`sdk-oauth-logout-refuses-http.md`, and `sdk-own-thread-receipts-slow-sync.md` (reported as #7590 by
the SDK's makers; our measurements, should Sander want to add them).

`sdk-timeline-newest-event-twice.md` (a timeline holding an event twice for a moment, never reported)
was removed on 2026-12-08: on 0.20.0 it was not seen again. The core's three export tests and its
rebuilt-timeline test ran 30 times against each lab server, six processes at a time, with a count of
the events held twice in every reading of an export's timeline (each page and the settled whole): 1200
readings, no event twice, no local echo. The core's own check for an event held twice
(`open_timeline_checked`) did not fire either. On 0.19.1 the first export test had shown it in about
one run in three, under a heavier load (load average 15 to 19, against 2 to 10 now).
