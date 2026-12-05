# A limited sync answer that goes on from what the event cache holds is taken for a gap

A limited sync response can overlap the newest cached events. The vendored event cache checks the overlap before adding a gap, while retaining real gaps in room and thread timelines. The [event-cache tests](../../crates/smaltino-core/tests/event_cache.rs) cover both cases.
