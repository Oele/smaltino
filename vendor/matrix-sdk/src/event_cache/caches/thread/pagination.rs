// Copyright 2026 The Matrix.org Foundation C.I.C.
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.
//
// Changed for smaltino on 2026-12-18: the start of a thread is reached only with its root.
// A first chunk of events from the store is the start only if it begins with the root, a page
// of events the cache holds does not end back-pagination while the cache lacks the root, and a
// page asked for from the thread's end goes where it belongs among what the cache holds. And on
// 2026-12-24: a gap right before another one, or right before the root, is not paged back over,
// and a page goes before what is held and came after it, though its gap stands behind that. See
// vendor/README.md and vendor/matrix-sdk.patch in the smaltino repository.

use std::{collections::HashSet, fmt, iter::empty, sync::Arc};

use as_variant::as_variant;
use eyeball::SharedObservable;
use matrix_sdk_base::{
    event_cache::{Event, Gap},
    linked_chunk::{ChunkContent, LinkedChunkId, Update},
};
use ruma::{EventId, OwnedEventId, api::Direction};
use tracing::{error, trace};

use super::{
    super::{
        super::{
            EventCacheError, EventsOrigin, Result, TimelineVectorDiffs,
            deduplicator::{DeduplicationOutcome, filter_duplicate_events},
        },
        pagination::{
            BackPaginationOutcome, LoadMoreEventsBackwardsOutcome, PaginatedCache, Pagination,
            SharedPaginationStatus,
        },
        room::RoomEventCacheGenericUpdate,
    },
    ThreadEventCacheInner,
    updates::ThreadEventCacheUpdate,
};
use crate::room::{IncludeRelations, RelationsOptions};

/// Intermediate type because the `ThreadEventCache` state doesn't provide all
/// the feature for the moment.
// TODO: Remove this intermediate type.
#[derive(Clone)]
struct ThreadEventCacheWrapper {
    cache: Arc<ThreadEventCacheInner>,

    // Threads do not support pagination status for the moment but we need one,
    // so let's use a dummy one for now.
    dummy_pagination_status: SharedObservable<SharedPaginationStatus>,
}

/// An API object to run pagination queries on a `ThreadEventCache`.
#[allow(missing_debug_implementations)]
pub struct ThreadPagination(Pagination<ThreadEventCacheWrapper>);

impl ThreadPagination {
    /// Construct a new [`ThreadPagination`].
    pub(super) fn new(cache: Arc<ThreadEventCacheInner>) -> Self {
        Self(Pagination::new(ThreadEventCacheWrapper {
            cache,
            dummy_pagination_status: SharedObservable::new(SharedPaginationStatus::Idle {
                hit_timeline_start: false,
            }),
        }))
    }

    /// Starts a back-pagination for the requested number of events.
    ///
    /// This automatically takes care of waiting for a pagination token from
    /// sync, if we haven't done that before.
    ///
    /// It will run multiple back-paginations until one of these two conditions
    /// is met:
    ///
    /// - either we've reached the start of the timeline,
    /// - or we've obtained enough events to fulfill the requested number of
    ///   events.
    pub async fn run_backwards_until(
        &self,
        num_requested_events: u16,
    ) -> Result<BackPaginationOutcome> {
        self.0.run_backwards_until(num_requested_events).await
    }

    /// Run a single back-pagination for the requested number of events.
    ///
    /// This automatically takes care of waiting for a pagination token from
    /// sync, if we haven't done that before.
    pub async fn run_backwards_once(&self, batch_size: u16) -> Result<BackPaginationOutcome> {
        self.0.run_backwards_once(batch_size).await
    }
}

impl PaginatedCache for ThreadEventCacheWrapper {
    fn status(&self) -> &SharedObservable<SharedPaginationStatus> {
        &self.dummy_pagination_status
    }

    async fn load_more_events_backwards(&self) -> Result<LoadMoreEventsBackwardsOutcome> {
        let mut state = self.cache.state.write().await?;

        // If any in-memory chunk is a gap, don't load more events, and let the
        // caller resolve the gap.
        let last_gap = state.thread_linked_chunk().rchunks().find_map(|chunk| {
            as_variant!(chunk.content(), ChunkContent::Gap(gap) => (chunk.identifier(), gap.token.clone()))
        });
        if let Some((gap, prev_token)) = last_gap {
            // (smaltino) Not a gap that stands right before the root; and none
            // is left right before this one.
            if !state.forget_needless_gaps(gap).await? {
                return Ok(LoadMoreEventsBackwardsOutcome::Events {
                    events: Vec::new(),
                    reached_start: false,
                });
            }

            trace!(%prev_token, "thread chunk has at least a gap");

            return Ok(LoadMoreEventsBackwardsOutcome::Gap {
                prev_token: Some(prev_token),
                waited_for_initial_prev_token: state.waited_for_initial_prev_token(),
            });
        }

        let prev_first_chunk = state.thread_linked_chunk().first_chunk();

        // If we are here, it means all gaps have been resolved (see the `if`
        // block above). So the first chunk is not a gap, we can load its
        // previous chunk.
        let linked_chunk_id = LinkedChunkId::Thread(&state.room_id, &state.thread_id);
        let new_first_chunk = match state
            .store
            .load_previous_chunk(linked_chunk_id, prev_first_chunk.identifier())
            .await
        {
            Ok(Some(new_first_chunk)) => {
                // All good, let's continue with this chunk.
                new_first_chunk
            }

            Ok(None) => {
                // No previous chunk in the store.
                //
                // If the first in-memory event is the thread root, it's all
                // good, we have effectively reached the start of the thread.
                if let Some((_pos, first_event)) = state.thread_linked_chunk().events().next()
                    && self.cache.thread_id
                        == first_event.event_id().expect("Stored events all have an ID")
                {
                    trace!("thread chunk is fully loaded and non-empty: reached_start=true");

                    return Ok(LoadMoreEventsBackwardsOutcome::StartOfTimeline);
                }

                // Otherwise, start back-pagination from the end of the thread.
                return Ok(LoadMoreEventsBackwardsOutcome::Gap {
                    prev_token: None,
                    waited_for_initial_prev_token: state.waited_for_initial_prev_token(),
                });
            }

            Err(err) => {
                error!("error when loading the previous chunk of a linked chunk: {err}");

                // Clear storage for this room.
                state
                    .store
                    .handle_linked_chunk_updates(linked_chunk_id, vec![Update::Clear])
                    .await?;

                // Return the error.
                return Err(err.into());
            }
        };

        let new_first_chunk_id = new_first_chunk.identifier;
        let chunk_content = new_first_chunk.content.clone();

        // We've reached the start on disk, if and only if, there was no chunk
        // prior to the one we just loaded.
        //
        // This value is correct, if and only if, it is used for a chunk content
        // of kind `Items`.
        let reached_start = new_first_chunk.previous.is_none();

        if let Err(err) = state.thread_linked_chunk_mut().insert_new_chunk_as_first(new_first_chunk)
        {
            error!("error when inserting the previous chunk into its linked chunk: {err}");

            // Clear storage for this thread.
            state
                .store
                .handle_linked_chunk_updates(
                    LinkedChunkId::Thread(&state.room_id, &state.thread_id),
                    vec![Update::Clear],
                )
                .await?;

            // Return the error.
            return Err(err.into());
        }

        // ⚠️ Let's not propagate the updates to the store! We already have
        // these data in the store! Let's drain them.
        let _ = state.thread_linked_chunk_mut().store_updates().take();

        // However, we want to get updates as `VectorDiff`s.
        let timeline_event_diffs = state.thread_linked_chunk_mut().updates_as_vector_diffs();

        Ok(match chunk_content {
            ChunkContent::Gap(gap) => {
                trace!("reloaded chunk from disk (gap)");

                // (smaltino) As for a gap in memory.
                if !state.forget_needless_gaps(new_first_chunk_id).await? {
                    return Ok(LoadMoreEventsBackwardsOutcome::Events {
                        events: Vec::new(),
                        reached_start: false,
                    });
                }

                LoadMoreEventsBackwardsOutcome::Gap {
                    prev_token: Some(gap.token),
                    waited_for_initial_prev_token: state.waited_for_initial_prev_token(),
                }
            }

            ChunkContent::Items(events) => {
                // (smaltino) Only where it begins with the thread's root: the
                // answers that came by sync without a previous-batch token were
                // stored with no gap before them, and the store's first chunk
                // was taken for the start without the root and what came before
                // them (matrix-org/matrix-rust-sdk#7625). Without it, the next
                // back-pagination goes on from the end of the thread.
                let reached_start = reached_start
                    && events.first().and_then(|event| event.event_id())
                        == Some(self.cache.thread_id.as_ref());

                trace!(?reached_start, "reloaded chunk from disk ({} items)", events.len());

                // Run the post-processing: no event, no receipt event, but a
                // new event might be acknowledged by a pending receipt, in that
                // case, we want to recompute the read receipts!
                state
                    .post_process_upserted_events(
                        // We don't want to post-process these events: they
                        // are coming from the cache, they have been
                        // post-processed already!
                        empty(),
                        // A back-pagination can't include new read receipt
                        // events, as those are ephemeral events not included in
                        // /relations responses, so we can safely set the
                        // receipt event to None here.
                        //
                        // Note: read receipts may be updated anyhow in the
                        // post-processing step, as the back-pagination may have
                        // revealed the event pointed to by the latest read
                        // receipt.
                        None,
                    )
                    .await?;

                // Send the diffs while the state lock is still held: the
                // indices they carry are only valid if no other change to the
                // linked chunk is sent before them.
                if !timeline_event_diffs.is_empty() {
                    state.update_sender.send(
                        ThreadEventCacheUpdate::UpdateTimelineEvents(TimelineVectorDiffs {
                            diffs: timeline_event_diffs,
                            origin: EventsOrigin::Cache,
                        }),
                        Some(RoomEventCacheGenericUpdate { room_id: self.cache.room_id.clone() }),
                    );
                }

                LoadMoreEventsBackwardsOutcome::Events { events, reached_start }
            }
        })
    }

    async fn mark_has_waited_for_initial_prev_token(&self) -> Result<()> {
        *self.cache.state.write().await?.waited_for_initial_prev_token_mut() = true;

        Ok(())
    }

    async fn wait_for_prev_token(&self) {
        self.cache.pagination_batch_token_notifier.notified().await
    }

    async fn paginate_backwards_with_network(
        &self,
        batch_size: u16,
        prev_token: &Option<String>,
    ) -> Result<Option<(Vec<Event>, Option<String>)>> {
        let Some(room) = self.cache.weak_room.get() else {
            // The client is shutting down.
            return Ok(None);
        };

        let options = RelationsOptions {
            from: prev_token.clone(),
            dir: Direction::Backward,
            limit: Some(batch_size.into()),
            include_relations: IncludeRelations::AllRelations,
            recurse: true,
        };

        let response = room
            .relations(self.cache.thread_id.clone(), options)
            .await
            .map_err(|err| EventCacheError::PaginationError(Arc::new(err)))?;

        Ok(Some((response.chunk, response.next_batch_token)))
    }

    async fn conclude_backwards_pagination_from_network(
        &self,
        mut events: Vec<Event>,
        prev_token: Option<String>,
        mut new_token: Option<String>,
    ) -> Result<Option<BackPaginationOutcome>> {
        let Some(room) = self.cache.weak_room.get() else {
            // The client is shutting down.
            return Ok(None);
        };

        // The thread root event is **NOT** part of the `/relations` response.
        // However, we want the thread root event to be part of the thread
        // itself. It's easier in a lot of situations. Let's load it if
        // necessary.
        //
        // It is necessary to load the thread root event when `new_token` is
        // `None`, i.e. when we've reached the start of the thread usually.
        //
        // We must do this dance before acquiring the state lock because
        // `Room::load_or_fetch_event` is hitting the state lock too.
        if new_token.is_none() {
            events.push(
                room.load_or_fetch_event(&self.cache.thread_id, None)
                    .await
                    .map_err(|err| EventCacheError::PaginationError(Arc::new(err)))?,
            );
        }

        let mut state = self.cache.state.write().await?;

        // Check that the previous token still exists; otherwise it's a sign
        // that the thread's timeline has been cleared.
        let prev_gap_id = if let Some(token) = prev_token {
            // Find the corresponding gap in the in-memory linked chunk.
            let gap_chunk_id = state.thread_linked_chunk().chunk_identifier(|chunk| {
                    matches!(chunk.content(), ChunkContent::Gap(Gap { token: prev_token }) if *prev_token == token)
                });

            if gap_chunk_id.is_none() {
                // We got a previous-batch token from the linked chunk _before_
                // running the request, but it is missing _after_ completing the
                // request.
                //
                // It may be a sign the linked chunk has been reset, but it's
                // fine!
                return Ok(None);
            }

            gap_chunk_id
        } else {
            None
        };

        let DeduplicationOutcome {
            all_events: mut events,
            in_memory_duplicated_event_ids,
            in_store_duplicated_event_ids,
            non_empty_all_duplicates: all_duplicates,
        } = filter_duplicate_events(
            &state.own_user_id,
            &state.store,
            LinkedChunkId::Thread(&state.room_id, &state.thread_id),
            state.thread_linked_chunk(),
            events,
        )
        .await?;

        // (smaltino) A page of events the cache holds says that there is
        // nothing to learn before them only where the cache holds the thread's
        // root, or the server gave no token: without the root, what it holds
        // can be a stretch of the thread with no gap before it (answers that
        // came by sync without a previous-batch token), and the server's token
        // leads on to the root. Such a page was taken for the start, and the
        // thread was read without its root and what came before that stretch
        // (matrix-org/matrix-rust-sdk#7625).
        let known_page = all_duplicates
            && new_token.is_some()
            && state
                .store
                .filter_duplicated_events(
                    LinkedChunkId::Thread(&state.room_id, &state.thread_id),
                    vec![self.cache.thread_id.clone()],
                )
                .await?
                .is_empty();
        let all_duplicates = all_duplicates && !known_page;

        // (smaltino) Asked for from the end of the thread while the cache holds
        // a part of it (it has no gap and lacks the root), the page is the
        // thread's newest part. It went before all that the cache held, out of
        // order. Of known events alone, it now stays where it is, with the
        // server's token before it as a gap.
        let from_the_end =
            prev_gap_id.is_none() && state.thread_linked_chunk().events().next().is_some();
        if from_the_end && known_page {
            let oldest = events.last().and_then(|event| event.event_id()).and_then(|id| {
                state.thread_linked_chunk().find_event(&id).map(|(position, _)| position)
            });
            if let Some(oldest) = oldest {
                let new_gap = new_token.map(|prev_token| Gap { token: prev_token });
                state.thread_linked_chunk_mut().insert_events_before(Some(oldest), new_gap, &[]);
                state.state.propagate_changes(&state.store).await?;
                let timeline_event_diffs =
                    state.thread_linked_chunk_mut().updates_as_vector_diffs();
                if !timeline_event_diffs.is_empty() {
                    state.update_sender.send(
                        ThreadEventCacheUpdate::UpdateTimelineEvents(TimelineVectorDiffs {
                            diffs: timeline_event_diffs,
                            origin: EventsOrigin::Pagination,
                        }),
                        Some(RoomEventCacheGenericUpdate { room_id: state.room_id.clone() }),
                    );
                }
                return Ok(Some(BackPaginationOutcome {
                    reached_start: false,
                    events: Vec::new(),
                    from_network: true,
                }));
            }
        }

        // (smaltino) Else, where the page's newest answer is held, the page goes
        // where it stood, before what came by sync meanwhile, and what the cache
        // holds that is older stays before it; with none of it held, at the end
        // (there can be a hole between, which its token fills), unless it
        // reaches the root: then before all that is held, as it went.
        // `Some(None)`: at the end; `None`: as it went.
        //
        // A page over a gap goes where the gap is, unless what stands right
        // before the gap came after the page: an answer that is held there, but
        // not in the page, and comes after the page's newest. The gap was put
        // behind it (at the end, for a first page with no events in it), and
        // the page goes before it.
        let place_before: Option<Option<OwnedEventId>> = if !all_duplicates {
            let in_page: HashSet<&EventId> = events.iter().filter_map(|e| e.event_id()).collect();
            let thread_id: &EventId = &self.cache.thread_id;
            // Of all there is, or up to the gap.
            let held: Vec<&EventId> = state
                .thread_linked_chunk()
                .chunks()
                .take_while(|chunk| Some(chunk.identifier()) != prev_gap_id)
                .filter_map(|chunk| as_variant!(chunk.content(), ChunkContent::Items))
                .flatten()
                .filter_map(|event| event.event_id())
                .collect();
            let newest_answer = events
                .iter()
                .filter_map(|event| event.event_id())
                .find(|id| *id != thread_id)
                .filter(|id| held.contains(id));
            match newest_answer {
                Some(newest) => {
                    let next = held
                        .iter()
                        .skip_while(|id| **id != newest)
                        .find(|id| !in_page.contains(**id))
                        .map(|id| (*id).to_owned());
                    (from_the_end || next.is_some()).then_some(next)
                }
                None if !from_the_end || new_token.is_none() => None,
                None => Some(None),
            }
        } else {
            None
        };

        // If not all the events have been back-paginated, we need to remove the
        // previous ones, otherwise we can end up with misordered events.
        //
        // Consider the following scenario:
        //
        // - sync returns [D, E, F]
        // - then sync returns [] with a previous batch token PB1, so the
        //   internal linked chunk state is [D, E, F, PB1].
        // - back-paginating with PB1 may return [A, B, C, D, E, F].
        //
        // Only inserting the new events when replacing PB1 would result in a
        // timeline ordering of [D, E, F, A, B, C], which is incorrect. So we do
        // have to remove all the events, in case this happens (see also #4746).

        if !all_duplicates {
            // Let's forget all the previous events.
            state
                .remove_events(in_memory_duplicated_event_ids, in_store_duplicated_event_ids)
                .await?;
        } else {
            // All new events are duplicated, they can all be ignored.
            events.clear();
            // The gap can be ditched too, as it won't be useful to backpaginate
            // any further.
            new_token = None;
        }

        // `/relations` has been called with `dir=b` (backwards), so the events
        // are in the inverted order; reorder them.
        let topo_ordered_events = events.iter().rev().cloned().collect::<Vec<_>>();

        let new_gap = new_token.map(|prev_token| Gap { token: prev_token });
        let reached_start = if let Some(before) = place_before {
            // (smaltino) See `place_before`.
            let before = before.and_then(|id| {
                state.thread_linked_chunk().find_event(&id).map(|(position, _)| position)
            });
            let linked_chunk = state.thread_linked_chunk_mut();
            linked_chunk.insert_events_before(before, new_gap, &topo_ordered_events);
            if let Some(gap) = prev_gap_id {
                // (It is filled: `new_gap` goes on from the page.)
                linked_chunk.remove_gap(gap).expect("a gap we found just above");
            }
            !linked_chunk.chunks().any(|chunk| chunk.is_gap())
                && linked_chunk.first_chunk().is_definitive_head()
        } else {
            state.thread_linked_chunk_mut().push_backwards_pagination_events(
                prev_gap_id,
                new_gap,
                &topo_ordered_events,
            )
        };

        // Update the store.
        state.state.propagate_changes(&state.store).await?;

        // Run the post-processing: new events have been inserted, no receipt
        // event, but a new event might be acknowledged by a pending receipt, in
        // that case, we want to recompute the read receipts!
        state
            .post_process_upserted_events(
                // We do want to post-processed these events: they are coming
                // from the network, they have NOT been post-processed already!
                topo_ordered_events.iter(),
                // A back-pagination can't include new read receipt events, as
                // those are ephemeral events not included in /relations
                // responses, so we can safely set the receipt event to None
                // here.
                //
                // Note: read receipts may be updated anyhow in the
                // post-processing step, as the back-pagination may have
                // revealed the event pointed to by the latest read receipt.
                None,
            )
            .await?;

        // Notify observers about the updates.
        let timeline_event_diffs = state.thread_linked_chunk_mut().updates_as_vector_diffs();

        if !timeline_event_diffs.is_empty() {
            state.update_sender.send(
                ThreadEventCacheUpdate::UpdateTimelineEvents(TimelineVectorDiffs {
                    diffs: timeline_event_diffs,
                    origin: EventsOrigin::Pagination,
                }),
                Some(RoomEventCacheGenericUpdate { room_id: state.room_id.clone() }),
            );
        }

        Ok(Some(BackPaginationOutcome { reached_start, events, from_network: true }))
    }
}

impl fmt::Debug for ThreadPagination {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_tuple("ThreadPagination").finish_non_exhaustive()
    }
}
