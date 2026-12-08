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
`sdk-limited-answer-that-goes-on-is-taken-for-a-gap.md`, `sdk-send-queue-copy-has-no-transaction-id.md`;
low: `sdk-add-recent-emoji-without-a-list.md`, `sdk-limited-answer-lets-go-of-the-open-room.md`,
`sdk-oauth-logout-refuses-http.md`, and `sdk-timeline-newest-event-twice.md` (probably fixed in 0.20.0:
to be checked, then removed).
