//! A room's conversation exported, from its first message to its last or over a stretch of
//! time, for keeping elsewhere (as Element offers it): what each one said and when, as this
//! device can read it (an encrypted message only where it has the key), the latest version
//! of what was changed, what was said in threads in its place among the rest. The clients
//! write it as text, in the user's language and time; or it is had as JSON
//! (`export_room_json`), as the core describes messages everywhere else.
//!
//! The events are gathered from now back, a page at a time, until the room's start or the
//! stretch's. How many there are no server says, so how far it has come is told in time:
//! the moment the gathering has come back to, of the way from now to where it stops (the
//! stretch's start, or the room's first event, which the server names: MSC3030). A busy
//! room asked for its last month stops after that month.

use std::collections::HashSet;

use matrix_sdk::ruma::{
    MilliSecondsSinceUnixEpoch, OwnedEventId, UInt,
    api::{Direction, client::room::get_event_by_timestamp},
};
use matrix_sdk_ui::timeline::{
    MsgLikeContent, RoomExt, TimelineEventFocusThreadMode, TimelineFocus, TimelineItemContent,
    default_event_filter,
};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{App, Callback, Error, EventBody, Result, TimelineItem, timeline};

/// One event of an exported conversation.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ExportedEvent {
    pub event_id: Option<String>,
    pub sender: String,
    /// The name the sender went by in the room, where known.
    pub sender_name: Option<String>,
    /// When it was sent, in milliseconds since the Unix epoch.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub timestamp: u64,
    pub body: EventBody,
    /// Whether what is here was changed after it was sent (this is the latest version).
    pub edited: bool,
    /// Whether it was said in a thread, rather than in the room's own conversation.
    pub in_thread: bool,
}

/// The stretch of time to export, in milliseconds since the Unix epoch, both ends included;
/// an end not given is the room's start, or now. Nothing given: the whole conversation.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportPeriod {
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    #[serde(default)]
    pub from: Option<u64>,
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    #[serde(default)]
    pub until: Option<u64>,
}

/// How far an export has come, as it goes.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct ExportProgress {
    /// How many events of the stretch have been gathered.
    pub gathered: u32,
    /// The moment it has come back to: the time of the oldest event gathered so far, in
    /// milliseconds since the Unix epoch.
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub reached: Option<u64>,
    /// How much of the way from now back to where it stops is behind it, from 0 to 1; none
    /// where the server does not say when the room began (and no start was chosen).
    pub done: Option<f64>,
}

/// How many events are asked of the server at a time while going back to the start.
const PAGE: u16 = 100;

impl App {
    /// The room's conversation over `period` (all of it where nothing is given), oldest
    /// first. `on_progress` is told how far it has come, as it goes: a long one takes a while.
    pub async fn export_room(
        &self,
        room_id: &str,
        period: ExportPeriod,
        on_progress: Callback<ExportProgress>,
    ) -> Result<Vec<ExportedEvent>> {
        let room = self.room(room_id)?;
        // The way back: from now to the stretch's start, or to the room's first event.
        let now = u64::from(MilliSecondsSinceUnixEpoch::now().0);
        let stop = match period.from {
            Some(from) => Some(from),
            None => self.first_moment(&room).await,
        };
        let me = self.client.user_id().ok_or(Error::NotSignedIn)?.to_owned();
        let ignored = self.ignored.clone();
        let invitations = crate::rings::sticky_events_kept(&room.client()).await;
        // A timeline of its own, with what was said in threads among the rest, and without
        // what the user chose not to see (an ignored person's), as the conversation's
        // (`timeline::build`).
        let builder = room.timeline_builder().event_filter(move |event, rules| {
            (default_event_filter(event, rules)
                || timeline::left_out_message(event)
                || (invitations && timeline::call_invitation(event)))
                && ignored.shows(event)
                && !crate::deleted_whole::went_along(event)
        });
        // Focused on the stretch's last event, the timeline has a store of its own, which it
        // fills from the server going forwards and back: the room's own (the live timeline's)
        // holds a gap for each answer of the sync that brought less than had come, and going
        // back through it went the whole way back from each gap again (the SDK puts what one
        // page brings back in order, at the cost of all below it). In a busy room on a
        // server that answers the sync quickly, that was the room's history over and over
        // (26 times for 157 events on the lab asaroton). The live one only where no event
        // can be focused on.
        let focused = match self.last_event(&room, period.until.unwrap_or(now)).await {
            Some(target) => builder
                .with_focus(TimelineFocus::Event {
                    target,
                    num_context_events: 20,
                    thread_mode: TimelineEventFocusThreadMode::Automatic {
                        hide_threaded_events: false,
                    },
                })
                .build()
                .await
                .inspect_err(
                    |e| tracing::debug!(room = %room_id, "no focused timeline to export: {e}"),
                )
                .ok(),
            None => None,
        };
        let timeline = match focused {
            Some(timeline) => {
                // Up to the stretch's end, or the room's latest.
                while !timeline.paginate_forwards(PAGE).await? {
                    let newest = times(&timeline.items().await).into_iter().max();
                    if period
                        .until
                        .is_some_and(|until| newest.is_some_and(|newest| newest > until))
                    {
                        break;
                    }
                }
                timeline
            }
            None => {
                room.timeline_builder()
                    .with_focus(TimelineFocus::Live {
                        hide_threaded_events: false,
                    })
                    .event_filter({
                        let ignored = self.ignored.clone();
                        move |event, rules| {
                            (default_event_filter(event, rules)
                                || timeline::left_out_message(event))
                                && ignored.shows(event)
                                && !crate::deleted_whole::went_along(event)
                        }
                    })
                    .build()
                    .await?
            }
        };
        loop {
            let at_start = timeline.paginate_backwards(PAGE).await?;
            let times = times(&timeline.items().await);
            let reached = times.iter().copied().min();
            let gathered = times.iter().filter(|&&time| period.holds(time)).count();
            // Back past the stretch's start: what is further back is not wanted.
            let past = period
                .from
                .is_some_and(|from| reached.is_some_and(|reached| reached < from));
            if at_start || past {
                break;
            }
            on_progress(ExportProgress {
                gathered: u32::try_from(gathered).unwrap_or(u32::MAX),
                reached,
                done: share(now, stop, reached),
            });
        }
        let items = settled(&timeline).await;
        let events = exported(&items, &me, period);
        on_progress(ExportProgress {
            gathered: u32::try_from(events.len()).unwrap_or(u32::MAX),
            reached: times(&items).into_iter().min(),
            done: Some(1.0),
        });
        Ok(events)
    }

    /// The room's conversation over `period` as JSON: the room, when it was exported, the
    /// stretch where one was chosen, and its events as `export_room` gives them.
    pub async fn export_room_json(
        &self,
        room_id: &str,
        period: ExportPeriod,
        on_progress: Callback<ExportProgress>,
    ) -> Result<String> {
        let room = self.room(room_id)?;
        let events = self.export_room(room_id, period, on_progress).await?;
        let name = room.display_name().await.ok().map(|name| name.to_string());
        let now = MilliSecondsSinceUnixEpoch::now();
        let mut exported = json!({
            "room_id": room_id,
            "name": name,
            "exported_at": u64::from(now.0),
            "exported_by": self.client.user_id().map(ToString::to_string),
        });
        if period != ExportPeriod::default() {
            exported["period"] = json!(period);
        }
        exported["events"] = json!(events);
        Ok(serde_json::to_string_pretty(&exported)?)
    }

    /// The room's last event at or before `moment`, as the server says (MSC3030), to focus
    /// an export on; for an answer in a thread, the thread's root, which is among the rest of
    /// the conversation (focused on an answer, a timeline holds its thread alone). None where
    /// the server cannot say.
    async fn last_event(&self, room: &matrix_sdk::Room, moment: u64) -> Option<OwnedEventId> {
        let request = get_event_by_timestamp::v1::Request::new(
            room.room_id().to_owned(),
            MilliSecondsSinceUnixEpoch(UInt::new_saturating(moment)),
            Direction::Backward,
        );
        let found = match self.client.send(request).await {
            Ok(found) => found.event_id,
            Err(e) => {
                tracing::debug!(room = %room.room_id(), "no event to focus the export on: {e}");
                return None;
            }
        };
        let event = room.load_or_fetch_event(&found, None).await.ok()?;
        let relation = event
            .raw()
            .get_field::<serde_json::Value>("content")
            .ok()
            .flatten()
            .and_then(|content| content.get("m.relates_to").cloned());
        let thread_root = relation
            .filter(|relation| relation["rel_type"] == "m.thread")
            .and_then(|relation| relation["event_id"].as_str().map(str::to_owned))
            .and_then(|id| OwnedEventId::try_from(id).ok());
        Some(thread_root.unwrap_or(found))
    }

    /// When the room's first event was sent, as the server says (MSC3030); none where it
    /// cannot say.
    async fn first_moment(&self, room: &matrix_sdk::Room) -> Option<u64> {
        let request = get_event_by_timestamp::v1::Request::new(
            room.room_id().to_owned(),
            MilliSecondsSinceUnixEpoch(UInt::MIN),
            Direction::Forward,
        );
        match self.client.send(request).await {
            Ok(found) => Some(found.origin_server_ts.0.into()),
            Err(e) => {
                tracing::debug!(room = %room.room_id(), "no first moment for the export's progress: {e}");
                None
            }
        }
    }
}

impl ExportPeriod {
    /// Whether a moment lies in the stretch.
    fn holds(self, timestamp: u64) -> bool {
        self.from.is_none_or(|from| timestamp >= from)
            && self.until.is_none_or(|until| timestamp <= until)
    }
}

/// How much of the way back from `now` to `stop` lies behind `reached`, from 0 to 1.
// (Milliseconds since 1970 stay far below the 2^52 that an f64 holds exactly.)
#[allow(clippy::cast_precision_loss)]
fn share(now: u64, stop: Option<u64>, reached: Option<u64>) -> Option<f64> {
    let (stop, reached) = (stop?, reached?);
    let way = now.saturating_sub(stop);
    Some(if way == 0 {
        1.0
    } else {
        (now.saturating_sub(reached) as f64 / way as f64).clamp(0.0, 1.0)
    })
}

/// The events of what was gathered that lie in `period`, in the order they were sent.
fn exported<'a>(
    items: impl IntoIterator<Item = &'a std::sync::Arc<matrix_sdk_ui::timeline::TimelineItem>>,
    me: &matrix_sdk::ruma::UserId,
    period: ExportPeriod,
) -> Vec<ExportedEvent> {
    let known = timeline::Known::default();
    // Each event once: the timeline can hold one twice for a moment, once as sync brought it
    // and once as going back did (seen under load in the checks), and the first of the two
    // can stand out of place.
    let mut seen = HashSet::new();
    let mut exported: Vec<ExportedEvent> = items
        .into_iter()
        .filter(|item| {
            item.as_event()
                .and_then(|event| event.event_id())
                .is_none_or(|id| seen.insert(id.to_owned()))
        })
        .filter_map(|item| {
            let in_thread = item.as_event().is_some_and(|event| {
                matches!(
                    event.content(),
                    TimelineItemContent::MsgLike(MsgLikeContent {
                        thread_root: Some(_),
                        ..
                    })
                )
            });
            match timeline::view(item, me, &known) {
                // What the server has: not this device's own copy of something on its way
                // there (or never sent), which can stand beside the server's copy of the same
                // message for a moment.
                TimelineItem::Event {
                    event_id,
                    sender,
                    sender_name,
                    timestamp,
                    body,
                    links,
                    typed,
                    edited,
                    send_state: None,
                    ..
                } if period.holds(timestamp) => Some(ExportedEvent {
                    event_id,
                    sender,
                    sender_name,
                    timestamp,
                    // (What a message hides is not in every one's plain text, and what is kept
                    // elsewhere is to say all: with the marks that say what is hidden.)
                    body: match links.and(typed) {
                        Some(typed) => body.saying(typed),
                        None => body,
                    },
                    edited,
                    in_thread,
                }),
                _ => None,
            }
        })
        .collect();
    // In the order they were sent, whatever stood out of place (a stable sort: events of the
    // same moment keep the timeline's order).
    exported.sort_by_key(|event| event.timestamp);
    exported
}

/// When each event of what was gathered was sent.
fn times<'a>(
    items: impl IntoIterator<Item = &'a std::sync::Arc<matrix_sdk_ui::timeline::TimelineItem>>,
) -> Vec<u64> {
    items
        .into_iter()
        .filter_map(|item| item.as_event())
        .map(|event| event.timestamp().0.into())
        .collect()
}

/// The timeline's items once it has taken in all that its last page brought: a focused
/// timeline takes them in from its own store a moment after the page is in (on the lab's
/// Lattice an export once held 43 more events than its last count of them). Read again
/// every tenth of a second until two readings agree, for three seconds at most.
async fn settled(
    timeline: &matrix_sdk_ui::Timeline,
) -> Vec<std::sync::Arc<matrix_sdk_ui::timeline::TimelineItem>> {
    let mut items: Vec<_> = timeline.items().await.into_iter().collect();
    for _ in 0..30 {
        matrix_sdk::sleep::sleep(std::time::Duration::from_millis(100)).await;
        let again: Vec<_> = timeline.items().await.into_iter().collect();
        if again.len() == items.len() {
            return again;
        }
        items = again;
    }
    items
}
