// Made for smaltino on 2026-12-26, under the licence of the rest of this crate (Apache-2.0). See
// vendor/README.md and vendor/matrix-sdk.patch in the smaltino repository.

//! How many replies a thread has, where the cache does not hold them all.
//!
//! The server says it with the thread's root (`m.relations`), and that is taken
//! off the root as it is stored. So it is kept in the thread's `ThreadInfo`.

use matrix_sdk_base::{
    event_cache::{
        Event,
        store::{EventCacheStoreLockGuard, extract_event_relation},
        thread::{ThreadFromServer, ThreadInfo},
    },
    linked_chunk::Position,
};
use matrix_sdk_common::serde_helpers::extract_timestamp;
use ruma::{EventId, MilliSecondsSinceUnixEpoch, RoomId, events::relation::RelationType};

use super::Result;

/// When each of a thread's replies that are held was sent. The one that the
/// server named as the latest was sent when it said so: what an event says of
/// it is no later than when it was taken in, which can differ (a clock ahead).
fn sent_at(
    said: Option<&ThreadFromServer>,
    held: &[(Event, Option<Position>)],
) -> Vec<MilliSecondsSinceUnixEpoch> {
    let latest = said.and_then(|said| Some((said.latest_event.as_deref()?, said.latest_at)));
    held.iter()
        .filter_map(|(reply, _)| match latest {
            Some((id, at)) if reply.event_id() == Some(id) => Some(at),
            _ => reply.timestamp(),
        })
        .collect()
}

/// Keeps what the server says of the thread under `root`, an event it just
/// gave. `latest` is the reply that came with it, if it is in `root`.
pub(super) async fn keep_from_server(
    store: &EventCacheStoreLockGuard,
    room_id: &RoomId,
    root: &Event,
    latest: &Event,
) -> Result<()> {
    // (Of its JSON: the bundled event itself says that it was sent no later than
    // the root, by which every reply that is held would be newer.)
    let latest_at = extract_timestamp(latest.raw(), MilliSecondsSinceUnixEpoch::now());
    let (Some(root_id), Some(summary), Some(latest_at)) =
        (root.event_id(), root.thread_summary(), latest_at)
    else {
        return Ok(());
    };
    let said = ThreadFromServer {
        number_of_replies: summary.num_replies,
        latest_event: summary.latest_reply,
        latest_at,
    };
    change(store, room_id, root_id, |info| {
        let news = info.from_server.as_ref() != Some(&said);
        info.from_server = Some(said);
        news
    })
    .await
}

/// Takes a reply that is redacted off what the server said of its thread.
/// `reply` is as it was before; called once it is stored as redacted.
pub(super) async fn forget_redacted(
    store: &EventCacheStoreLockGuard,
    room_id: &RoomId,
    reply: &Event,
) -> Result<()> {
    let Some((root_id, relation)) = extract_event_relation(reply.raw()) else { return Ok(()) };
    if relation != RelationType::Thread.as_str() {
        return Ok(());
    }
    change(store, room_id, &root_id, |info| {
        let Some(said) = &mut info.from_server else { return false };
        if reply.timestamp().is_none_or(|at| at > said.latest_at) {
            return false;
        }
        said.number_of_replies = said.number_of_replies.saturating_sub(1);
        if said.latest_event.as_deref() == reply.event_id() {
            said.latest_event = None;
        }
        true
    })
    .await
}

/// Changes what is kept of a thread, where `with` says that there is news, and
/// counts its replies again.
async fn change(
    store: &EventCacheStoreLockGuard,
    room_id: &RoomId,
    root_id: &EventId,
    with: impl FnOnce(&mut ThreadInfo) -> bool,
) -> Result<()> {
    let mut info = store.load_thread_info(room_id, root_id, true).await?.unwrap_or_default();
    if !with(&mut info) {
        return Ok(());
    }
    let held =
        store.find_event_relations(room_id, root_id, Some(&[RelationType::Thread])).await?;
    info.number_of_replies = info.count_replies(&sent_at(info.from_server.as_ref(), &held));
    let newest = held
        .iter()
        .filter_map(|(reply, _)| Some((reply.timestamp()?, reply.event_id()?)))
        .max_by_key(|(at, _)| *at);
    let said = info.from_server.as_ref();
    info.latest_event = match newest {
        Some((at, id)) if said.is_none_or(|said| at > said.latest_at) => Some(id.to_owned()),
        _ => said.and_then(|said| said.latest_event.clone()),
    }
    .or_else(|| newest.map(|(_, id)| id.to_owned()));
    store.update_thread_info(room_id, root_id, &info).await?;
    Ok(())
}

/// How many replies a thread has, of which `held` are held; and the latest the
/// server told of, where none of them is newer.
pub(super) fn count(
    info: &ThreadInfo,
    held: &[(Event, Option<Position>)],
) -> (u32, Option<ruma::OwnedEventId>) {
    let held = sent_at(info.from_server.as_ref(), held);
    let latest = info
        .from_server
        .as_ref()
        .filter(|said| held.iter().all(|at| *at <= said.latest_at))
        .and_then(|said| said.latest_event.clone());
    (info.count_replies(&held), latest)
}
