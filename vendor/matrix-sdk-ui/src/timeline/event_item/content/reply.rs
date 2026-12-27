// Copyright 2024 The Matrix.org Foundation C.I.C.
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

// Changed for smaltino on 2026-12-26: an embedded event has the words of its latest correction.
// See vendor/README.md and vendor/matrix-sdk-ui.patch in the smaltino repository.

use std::sync::Arc;

use imbl::Vector;
use matrix_sdk::deserialized_responses::{EncryptionInfo, TimelineEvent, UnsignedEventLocation};
use matrix_sdk_base::check_validity_of_replacement_events;
use ruma::{
    MilliSecondsSinceUnixEpoch, OwnedEventId, OwnedUserId,
    events::{
        AnySyncMessageLikeEvent, AnySyncTimelineEvent, SyncMessageLikeEvent,
        poll::unstable_start::UnstablePollStartEventContent,
        room::message::Relation,
    },
    serde::Raw,
};
use tracing::{debug, instrument, warn};

use super::{TimelineItemContent, message::extract_bundled_edit_event_json};
use crate::timeline::{
    Error as TimelineError, MsgLikeContent, MsgLikeKind, PollState, TimelineEventItemId,
    TimelineItem,
    controller::{TimelineMetadata, aggregations::PendingEditKind},
    event_handler::{HandleAggregationKind, TimelineAction},
    event_item::{EventTimelineItem, Profile, TimelineDetails},
    traits::RoomDataProvider,
};

/// Details about an event being replied to.
#[derive(Clone, Debug)]
pub struct InReplyToDetails {
    /// The ID of the event.
    pub event_id: OwnedEventId,

    /// The details of the event.
    ///
    /// Use [`Timeline::fetch_details_for_event`] to fetch the data if it is
    /// unavailable.
    ///
    /// [`Timeline::fetch_details_for_event`]: crate::Timeline::fetch_details_for_event
    pub event: TimelineDetails<Box<EmbeddedEvent>>,
}

impl InReplyToDetails {
    pub fn new(
        event_id: OwnedEventId,
        timeline_items: &Vector<Arc<TimelineItem>>,
    ) -> InReplyToDetails {
        let event = timeline_items
            .iter()
            .filter_map(|it| it.as_event())
            .find(|it| it.event_id() == Some(&*event_id))
            .map(|item| Box::new(EmbeddedEvent::from_timeline_item(item)));

        InReplyToDetails { event_id, event: TimelineDetails::from_initial_value(event) }
    }
}

/// An event that is embedded in another event, such as a replied-to event, or a
/// thread latest event.
#[derive(Clone, Debug)]
pub struct EmbeddedEvent {
    /// The content of the embedded item.
    pub content: TimelineItemContent,
    /// The user ID of the sender of the related embedded event.
    pub sender: OwnedUserId,
    /// The profile of the sender of the related embedded event.
    pub sender_profile: TimelineDetails<Profile>,
    /// The timestamp of the event.
    pub timestamp: MilliSecondsSinceUnixEpoch,
    /// The unique identifier of this event.
    ///
    /// This is the transaction ID for a local echo that has not been sent and
    /// the event ID for a local echo that has been sent or a remote event.
    pub identifier: TimelineEventItemId,
}

impl EmbeddedEvent {
    /// Create a [`EmbeddedEvent`] from a loaded event timeline item.
    pub fn from_timeline_item(timeline_item: &EventTimelineItem) -> Self {
        Self {
            content: timeline_item.content.clone(),
            sender: timeline_item.sender.clone(),
            sender_profile: timeline_item.sender_profile.clone(),
            timestamp: timeline_item.timestamp,
            identifier: timeline_item.identifier(),
        }
    }

    #[instrument(skip_all)]
    pub(in crate::timeline) async fn try_from_timeline_event<P: RoomDataProvider>(
        timeline_event: TimelineEvent,
        corrections: Vec<TimelineEvent>,
        room_data_provider: &P,
        meta: &TimelineMetadata,
    ) -> Result<Option<Self>, TimelineError> {
        // smaltino: a correction is no item of its own here.
        let correction = latest_correction(&timeline_event, &corrections);

        let (raw_event, unable_to_decrypt_info) = match timeline_event.kind {
            matrix_sdk::deserialized_responses::TimelineEventKind::UnableToDecrypt {
                utd_info,
                event,
            } => (event, Some(utd_info)),
            _ => (timeline_event.kind.into_raw(), None),
        };

        let event = match raw_event.deserialize() {
            Ok(event) => event,
            Err(err) => {
                warn!("can't get details, event couldn't be deserialized: {err}");
                return Err(TimelineError::UnsupportedEvent);
            }
        };

        debug!(event_type = %event.event_type(), "got deserialized event");

        // We don't need to fill relation information or process metadata for an
        // embedded reply.
        let in_reply_to = None;
        let thread_root = None;
        let thread_summary = None;

        let sender = event.sender().to_owned();
        let timestamp = event.origin_server_ts();
        let identifier = TimelineEventItemId::EventId(event.event_id().to_owned());
        let actions = TimelineAction::from_event(
            event,
            &raw_event,
            room_data_provider,
            unable_to_decrypt_info.map(|utd_info| (utd_info, meta.unable_to_decrypt_hook.as_ref())),
            in_reply_to,
            thread_root,
            thread_summary,
        )
        .await;
        match actions.as_slice() {
            [TimelineAction::AddItem { content }] => {
                let content = content.clone();
                let sender_profile = TimelineDetails::from_initial_value(
                    room_data_provider.profile_from_user_id(&sender).await,
                );
                let event = Self { content, sender, sender_profile, timestamp, identifier };
                Ok(Some(match correction.and_then(|correction| event.corrected(correction)) {
                    Some(corrected) => corrected,
                    None => event,
                }))
            }
            [TimelineAction::HandleAggregation { kind, .. }] => {
                // As an exception, edits are allowed to be embedded events.

                // For an embedded event, we don't need to fill a few fields;
                // it's in an embedded view context, so there's no strong need
                // to show all detailed information about it.
                let thread_root = None;
                let in_reply_to = None;
                let thread_summary = None;

                let content = match kind {
                    HandleAggregationKind::Edit { replacement } => {
                        let msg = &replacement.new_content;
                        Some(TimelineItemContent::message(
                            msg.msgtype.clone(),
                            msg.mentions.clone(),
                            thread_root,
                            in_reply_to,
                            thread_summary,
                        ))
                    }

                    HandleAggregationKind::PollEdit { replacement } => {
                        let msg = &replacement.new_content;
                        let poll_state = PollState::new(msg.poll_start.clone(), msg.text.clone());
                        Some(TimelineItemContent::MsgLike(MsgLikeContent {
                            kind: MsgLikeKind::Poll(poll_state),
                            thread_root,
                            in_reply_to,
                            thread_summary,
                        }))
                    }

                    _ => {
                        // The event can't be represented as a standalone
                        // timeline item.
                        warn!("embedded event is an aggregation: {}", kind.debug_string());
                        None
                    }
                };

                if let Some(content) = content {
                    let sender_profile = TimelineDetails::from_initial_value(
                        room_data_provider.profile_from_user_id(&sender).await,
                    );
                    Ok(Some(Self { content, sender, sender_profile, timestamp, identifier }))
                } else {
                    Ok(None)
                }
            }
            [] => {
                warn!("No action for an embedded event");
                Ok(None)
            }
            [_, _, ..] => {
                // Multiple actions can happen e.g. when a beacon_info with
                // prev_content is replied to: it produces both an AddItem and a
                // HandleAggregation. There is no meaningful single content to
                // extract in that case.
                warn!("Ignoring embedded event that produced multiple timeline actions");
                Ok(None)
            }
        }
    }
}

impl EmbeddedEvent {
    /// smaltino: with the words of a correction of it, where that is one of what
    /// it is.
    pub(in crate::timeline) fn corrected(&self, correction: PendingEditKind) -> Option<Self> {
        let TimelineItemContent::MsgLike(content) = &self.content else { return None };
        let kind = match (correction, &content.kind) {
            (PendingEditKind::RoomMessage(replacement), MsgLikeKind::Message(message)) => {
                let mut message = message.clone();
                message.apply_edit(replacement.new_content);
                MsgLikeKind::Message(message)
            }
            (PendingEditKind::Poll(replacement), MsgLikeKind::Poll(poll)) => {
                MsgLikeKind::Poll(poll.edit(replacement.new_content)?)
            }
            _ => return None,
        };
        let content = TimelineItemContent::MsgLike(content.with_kind(kind));
        Some(Self { content, ..self.clone() })
    }
}

/// smaltino: the latest valid correction of an event, among `corrections` and the one its server
/// bundled in it: by when each was made, as the specification has it.
fn latest_correction(
    event: &TimelineEvent,
    corrections: &[TimelineEvent],
) -> Option<PendingEditKind> {
    let bundled = extract_bundled_edit_event_json(event.raw());
    let bundled_encryption_info = event.kind.unsigned_encryption_map().and_then(|map| {
        map.get(&UnsignedEventLocation::RelationsReplace)?.encryption_info().map(|info| &**info)
    });
    let bundled = bundled.as_ref().map(|raw| (raw, bundled_encryption_info));
    let held = corrections
        .iter()
        .map(|correction| (correction.raw(), correction.encryption_info().map(|info| &**info)));

    held.chain(bundled)
        .filter_map(|(raw, encryption_info): (&Raw<_>, Option<&EncryptionInfo>)| {
            check_validity_of_replacement_events(
                event.raw(),
                event.encryption_info().map(|info| &**info),
                raw,
                encryption_info,
            )
            .ok()?;
            let AnySyncTimelineEvent::MessageLike(correction) = raw.deserialize().ok()? else {
                return None;
            };
            let made = (correction.origin_server_ts(), correction.event_id().to_owned());
            let kind = match correction {
                AnySyncMessageLikeEvent::RoomMessage(SyncMessageLikeEvent::Original(ev)) => {
                    let Some(Relation::Replacement(replacement)) = ev.content.relates_to else {
                        return None;
                    };
                    PendingEditKind::RoomMessage(replacement)
                }
                AnySyncMessageLikeEvent::UnstablePollStart(SyncMessageLikeEvent::Original(ev)) => {
                    let UnstablePollStartEventContent::Replacement(content) = ev.content else {
                        return None;
                    };
                    PendingEditKind::Poll(content.relates_to)
                }
                _ => return None,
            };
            Some((made, kind))
        })
        .max_by(|(one, _), (other, _)| one.cmp(other))
        .map(|(_, kind)| kind)
}
