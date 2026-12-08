# Own thread read receipts hold up the first room list

**Status 2026-12-08** (matrix-rust-sdk issues and pull requests): Reported by its own makers as
[#7590](https://github.com/matrix-org/matrix-rust-sdk/issues/7590), open; the only pull request
naming it is the benchmark #7591, open. Not fixed in 0.20.0. Smaltino carries the first of the
fixes in manuroe/matrix-rust-sdk#1 (`vendor/README.md`); the rest waits for #7590. Nothing to
report. Priority: low on the lab's numbers, more on a slow phone. Watch finding
`sdk-own-thread-receipts-slow-sync`, closed as measured.
matrix-rust-sdk's CONTRIBUTING (AI policy) forbids issues and comments generated with AI: these are facts
for Sander to write up in his own words, should he want to add them to #7590.

The first answer of every sliding sync connection carries the account's own read receipt in
every thread it has read, and smaltino begins a new connection at every sign-in and every start
of the app. The event cache handles them one thread at a time before the sync takes its next
answer, so the rooms of the first answer show late with their last messages, and the rest of
the list after them.

Measured on 2026-12-08 with an account that has read 629 threads (one room of 600 at the top of
its 30 rooms) beside one in the same rooms without thread receipts, each against the other:

- Desktop, the core built for release: 0.37 s more until the whole list on both lab servers,
  0.27 to 0.43 s more at a restore (`crates/smaltino-core/tests/thread_receipts.rs`).
- Android emulator (x86_64, on the same desktop), the app built for release as published,
  medians of three. "Ready" is from the sign-in's request (cold: fresh store) or the start of
  the process (warm: the app started again) until the list is whole; "first answer" is how long
  the room list's first answer took to handle.

  | Server | Run | Ready, with / without | First answer, with / without |
  | - | - | - | - |
  | asaroton | cold | 2.46 / 0.68 s | 1.96 / 0.26 s |
  | asaroton | warm | 2.05 / 1.07 s | 1.21 / 0.10 s |
  | Synapse | cold | 1.80 / 0.73 s | 1.37 / 0.25 s |
  | Synapse | warm | 1.62 / 0.63 s | 0.86 / 0.06 s |

  About 1 to 1.8 s more, 2 to 3 ms a thread. Under load from other work on the desktop single
  runs took up to 13 s, and 39 s once (a load average of 29 on 16 cores), where the account
  without thread receipts stayed under 4 s. Element X measured about 50 ms a thread on a phone.
- With the vendored fix (no gap and no shrink for a thread that only a receipt brings), on the
  same emulator, each build by turns: the first answer of asaroton took 1.27 s cold and 0.76 s
  warm (against 1.96 and 1.21 s), that of Synapse 1.33 and 0.78 s (against 1.37 and 0.86 s).
  The whole list came 0.9 s (cold) and 0.6 s (warm) after that of the account without thread
  receipts on asaroton, 1.0 and 0.4 s on Synapse. What is left is the thread caches that the
  receipts make, which the second fix of manuroe/matrix-rust-sdk#1 leaves out.
