# A thread's event cache pages back once for every sync answer, and can stop short of the root

**Status 2026-12-18** (checked against matrix-rust-sdk `main`, where `thread/state.rs` last changed on
2026-11-05 and `thread/pagination.rs` on 2026-12-09, and its issues and pull requests): two related bugs in the thread event cache. The first is reported as #7036 (open, no pull
request); what follows adds measurements and the case that makes the proposed guard unsafe on its own,
so it belongs there as a comment. The second is reported as #7625 (open); pull request #7633 (open)
fixes half of it, the half from the store; the half from the network remains, so it belongs on #7633
or #7625 as a comment. Not fixed in a release. Priority: medium.
matrix-rust-sdk's CONTRIBUTING (AI policy) forbids issues and comments generated with AI: these are facts
for Sander to write up in his own words.

## 1. A gap before every answer (#7036)

`ThreadEventCacheState::handle_sync` turns the room's `prev_batch` into a gap whenever there is one.
The room's own `handle_sync` drops it for an answer that is not limited once the room holds events.
Both lab servers (Synapse and asaroton, sliding sync) send `prev_batch` with every room answer that has
events, so a thread that is answered while the room is open gets one gap per sync answer.

Measured through Smaltino's core (pages of 30, as the apps ask; the first page of 50 when the thread
opens; `crates/smaltino-core/tests/thread_history.rs`, test
`a_thread_read_after_a_restart_goes_back_to_its_message`):

| Thread | asaroton | Synapse |
| - | - | - |
| 25 answers, read while the app ran | 24 pages | 24 pages |
| 70 answers, never opened, read after a restart | 132 pages | 138 pages |
| 70 answers, read once at 25, read after a restart | 82 pages | 90 pages |
| 55 answers, 15 of them while the app was closed, read after a restart | 57 pages | 81 pages |

Every page fills the newest gap from the network. The page reaches the root, but the older gaps stay,
so the start does not count as reached: one more `/relations` request per remaining gap, each returning
only events the cache already holds. After a restart it is about two pages per answer, one for the gap
and one for the chunk of events from the store. What the thread shows is right at the end (root, every
answer once, in order); the app keeps loading until then.

Mirroring the room's guard alone is not enough, as the reporter of #7036 noted himself: a thread is told
only about answers that have events of it. A limited answer without any can leave a hole in the thread
that it never hears of; the gap of its next answer is then the only thing that fills it. Smaltino's copy
keeps a per-room count of answers that may leave a hole (limited, after smaltino's own "goes on from
what the cache holds" check) and, per thread, the count when it last had events. A thread drops the
room's token only for an answer that is not limited, when it holds events in memory, and when no such
answer came since its own last one. After each start of the app the first answer of each thread keeps
its gap. With that, the same four threads took 1, 1, 1 and 3 pages on both servers.

## 2. The start without the root (#7625, #7633)

With a server that sends no `prev_batch` for an answer that is not limited (simulated with a proxy
that removes it from the room's sliding sync answers while the answers come), the thread's answers are
stored with no gap before them. Then two things go wrong:

- From the store: the first stored chunk counts as the start because it has no previous chunk, root or
  not. #7633 changes exactly that, and Smaltino's copy does the same.
- From the network: without a gap and without the root, `load_more_events_backwards` goes to the
  network from the end of the thread. If the cache holds more answers than one page, the page is all
  duplicates, `non_empty_all_duplicates` drops the server's token and the start counts as reached. The
  root is never fetched. (If the page holds some new events, `push_backwards_pagination_events`
  inserts them before the first event held, so the newest answers would stand before older ones.)

Measured through Smaltino's core (`a_thread_whose_answers_came_without_a_token_goes_back_to_its_message`,
70 answers, restart, then page back): on both lab servers the start counted as reached after one page,
with all 70 answers shown and the root missing. The store half alone (#7633) does not change this
case, as the whole thread fits in one chunk; the page from the end does it. The same happens without a
restart.

Smaltino's copy: in `conclude_backwards_pagination_from_network`, a page of known events ends
back-pagination only if the thread's linked chunk holds the root (checked with
`filter_duplicated_events` on the thread's chunk) or the server gave no token. A page asked for from
the end while the cache holds part of the thread stays where it is when it holds only known events,
with the server's token inserted before its oldest event as a gap. A page with new events goes where
its newest reply stood, before anything that came by sync during the request; with none of its
replies held, at the end with its gap, or, when it reaches the root, before everything, as upstream
does. With it the test reaches the root after one page on both servers.

The SDK's own event cache tests, run from the `matrix-sdk-0.20.0` tag with smaltino's patches, pass
the same with and without this change (all 23 thread tests pass). Two of them bear on it:
`event_cache::threads::test_deduplication` has a page of known events with a `next_batch` and expects
no change to what the thread shows, which still holds (only a gap is added, and the next page follows
the token); `event_cache::threads::test_thread_contains_its_root_event` expects the root before the
replies held when the page brings only the root.
