//! What could be read only after it had arrived.
//!
//! In an encrypted room an event and the key to it travel on two connections. The first thing
//! somebody says there comes with a new key, and when it is there before its key, an event
//! handler gets something it cannot read, and is not called again when the SDK reads it after
//! all: the one called was then never rung, though the room showed the caller in the call (once
//! in three or four full checks, and in a soak, on 2026-11-14), and an emoji shown in a call was
//! never seen by the others (2026-12-26). The SDK reports what it could decrypt late; this hands
//! it on.

use futures_util::{StreamExt, pin_mut};
use matrix_sdk::{
    Client, Room, event_cache::RedecryptorReport, ruma::events::AnySyncTimelineEvent,
    ruma::serde::Raw,
};

/// Calls `on` with every event that is read late, and its room, for as long as it is polled.
pub(crate) async fn each(client: Client, on: impl Fn(&Raw<AnySyncTimelineEvent>, &Room)) {
    let Some(cache) = client.event_cache() else {
        return;
    };
    let reports = cache.subscribe_to_decryption_reports();
    pin_mut!(reports);
    while let Some(report) = reports.next().await {
        let Ok(RedecryptorReport::ResolvedUtds { room_id, events }) = report else {
            continue;
        };
        let Some(room) = client.get_room(&room_id) else {
            continue;
        };
        let Ok((cache, _handles)) = crate::rooms::event_cache(&room).await else {
            continue;
        };
        for event_id in &events {
            let Ok(Some(event)) = cache.find_event(event_id).await else {
                continue;
            };
            tracing::debug!(%event_id, "an event could be read only late");
            on(event.raw(), &room);
        }
    }
}
