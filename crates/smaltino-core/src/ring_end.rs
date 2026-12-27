//! What became of a ring, for a process that was woken for it and may look for a while:
//! iOS's extension for notifications, which has some thirty seconds for each push; and the
//! web app's service worker (`web/public/sw.js`), which a browser gives about as long for a
//! push, while no page of the site is open.
//!
//! The one who called giving up sends nothing that a homeserver pushes: their leave is a
//! membership of the call (in the room's state, or a sticky event), for which no push rule
//! of the spec's, of Synapse's or of asaroton's has a notification. So a device out of
//! sight hears no more of a ring than the ring itself, and its notification stood until the
//! ring's own time was up, half a minute or more after the one who called had hung up (an
//! iPhone out of sight and locked, 3 December 2026). The app hears it (`rings.rs`), but out
//! of sight the app does not run.
//!
//! The extension does, for its thirty seconds. [`ring_end`] asks the homeserver, every
//! [`LOOK_EVERY`], what the room says of the call since the ring, until something ends it or
//! the time it was given is up. It asks what any member may read, with the device's access
//! token, and nothing else:
//!
//! - the room's state, for who is in the call by a membership there (as smaltino's own calls
//!   and the reference client's are kept, MSC3401), read by vermiculatum as the app reads it,
//!   and for whether the slot of an invitation of the newer shape is closed (MSC4075);
//! - the room's latest events, for the memberships that are sticky events (MSC4354) and can
//!   be read (a leave is sent in the clear), for a decline of the ring (MSC4310) by the
//!   user, encrypted or not: its relation to the ring is in the clear either way; for a ring
//!   sent sticky in a room without encryption, for its sender taking it back; and for a
//!   redaction of the ring, which takes it back as well.
//!
//! It does not sync. A sync of the device's own would take what the app is to be sent (the
//! keys of encrypted messages come once, to whichever sync of the device asks first), and
//! one of the app's stores would keep the app out of them for as long as it lasts. So it
//! opens no store, holds no lock, and keeps nothing.
//!
//! The ring ends as the app's ends ([`crate::rings`]): given up once the one who called is
//! seen in the call no longer and sent a membership since the ring that this device reads
//! (their leave), took their invitation back, or the ring was redacted or (of the newer
//! shape) its slot closed; answered once the user is in the call, from any device; declined
//! once the user declined it elsewhere. A membership that cannot be read (encrypted, before
//! its key) says nothing either way.

use std::time::Duration;

use matrix_sdk::{ruma::time::Instant, sleep::sleep, timeout::timeout};
use serde::Serialize;
use serde_json::Value;
use vermiculatum::{
    Slot, SlotState,
    notification::{self, Received},
    room_state::{self, MemberEvent},
    sticky::{self, StickyEvent},
};

use crate::{
    Session,
    clock::{self, Ahead, now_ms},
    redactions::Named,
    rings::{self, DECLINE_TYPES, INVITE_TYPE},
    rooms::{SLOT_EVENT_TYPES, slot_keys},
};

/// How often the homeserver is asked.
const LOOK_EVERY: Duration = Duration::from_secs(1);

/// How many of the room's latest events are looked through for sticky memberships and a
/// decline: more than a conversation of two sends in the half minute a ring is looked at.
const LATEST: &str = "30";

/// The longest one question to the homeserver may take: one that takes longer is asked
/// again at the next look, within the time there is.
const ONE_QUESTION: Duration = Duration::from_secs(8);

/// What became of a ring, as far as a woken process could see within its time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum RingEnd {
    /// The one who called left the call before the user was in it: a missed call, now.
    GivenUp,
    /// The user is in the call, from this device or another: answered.
    Answered,
    /// The user declined it on a device of theirs.
    Declined,
    /// Still on when the time given was up; or what became of it could not be read.
    Unknown,
}

type Failed = Box<dyn std::error::Error + Send + Sync>;

/// What became of the ring `event_id` in `room_id`, for the user of `session`, by the
/// homeserver's word: asked every [`LOOK_EVERY`] until one of [`RingEnd::GivenUp`],
/// [`RingEnd::Answered`] or [`RingEnd::Declined`] holds, or `deadline` is up, which is
/// [`RingEnd::Unknown`]. A question that fails for a moment (no connection, no answer in
/// time, a homeserver in trouble) is asked again at the next look, the first one, for the
/// ring itself, as well: a device woken on a poor network ended at once as `Unknown` when
/// that one failed (23 December 2026). What the homeserver refuses, as it would every time (a
/// ring not there or not to be read, a token that ran out), is `Unknown` at once. Whoever
/// asks stops looking by dropping the future.
pub async fn ring_end(
    session: &Session,
    room_id: &str,
    event_id: &str,
    deadline: Duration,
) -> RingEnd {
    let until = Instant::now() + deadline;
    let looked = Box::pin(look_until_over(session, room_id, event_id, until));
    match timeout(looked, deadline).await {
        Ok(Ok(end)) => {
            tracing::debug!(room_id, event_id, ?end, "what became of a ring");
            end
        }
        Ok(Err(e)) => {
            tracing::warn!(
                room_id,
                event_id,
                "what became of a ring could not be read: {e}"
            );
            RingEnd::Unknown
        }
        Err(_) => RingEnd::Unknown,
    }
}

async fn look_until_over(
    session: &Session,
    room_id: &str,
    event_id: &str,
    until: Instant,
) -> Result<RingEnd, Failed> {
    let server = Server::new(session)?;
    let own = session.matrix.meta.user_id.as_str();
    // Who rang, and when by the homeserver's clock: what is said since then counts. (Both
    // are outside what an encrypted ring hides.) Asked again at each look while it cannot be
    // had for a moment's trouble.
    let ring = loop {
        match server
            .get(&["rooms", room_id, "event", event_id], &[])
            .await
        {
            Ok(ring) => break ring,
            Err(e) if e.again => {
                tracing::debug!(room_id, event_id, "the ring could not be had: {e}");
            }
            Err(e) => return Err(e.into()),
        }
        if !next_look(until).await {
            return Ok(RingEnd::Unknown);
        }
    };
    let caller = ring["sender"]
        .as_str()
        .ok_or("the ring names nobody")?
        .to_owned();
    let sent = ring["origin_server_ts"]
        .as_u64()
        .ok_or("the ring has no time")?;
    let ahead = clock::ahead_by(&ring);
    // Redacted already: taken back (MSC4075).
    if ring["unsigned"]["redacted_because"].is_object() {
        return Ok(RingEnd::GivenUp);
    }
    // The slot of a word that can be read: one of the caller's of the same name with that
    // sticky key and nothing else takes it back, and the slot closed ends it.
    let kind = ring["type"].as_str().unwrap_or_default();
    let (slot, newer) = match rings::received(kind, &ring["content"]) {
        Some(Received::Invite(invite)) => (
            invite.slot_id().map(str::to_owned),
            rings::newer_shape(&invite),
        ),
        _ => (None, false),
    };
    let ring = Looked {
        event_id,
        caller: &caller,
        sent,
        slot: slot.as_deref().map(|slot| (slot, kind == INVITE_TYPE)),
        newer,
        ahead,
    };
    loop {
        match look(&server, room_id, own, &ring).await {
            Ok(Some(end)) => return Ok(end),
            Ok(None) => {}
            // (Asked again at the next look: one question can fail on a moment's trouble.)
            Err(e) => tracing::debug!(room_id, event_id, "a look at a ring failed: {e}"),
        }
        if !next_look(until).await {
            return Ok(RingEnd::Unknown);
        }
    }
}

/// Waits for the next look, [`LOOK_EVERY`] from now, or less where `until` comes first;
/// whether there is time left for one.
async fn next_look(until: Instant) -> bool {
    let left = until.saturating_duration_since(Instant::now());
    if left.is_zero() {
        return false;
    }
    sleep(LOOK_EVERY.min(left)).await;
    true
}

/// The ring looked at: its event, who sent it and when, and the slot it names where it can be
/// read, with whether it came under MSC4075's stable name.
#[derive(Clone, Copy)]
struct Looked<'a> {
    event_id: &'a str,
    caller: &'a str,
    sent: u64,
    slot: Option<(&'a str, bool)>,
    /// Whether it has the shape MSC4075 has now, which a closed slot ends (`rings.rs`).
    newer: bool,
    /// How far the homeserver's clock is ahead of this device's, by what the ring says.
    ahead: Ahead,
}

/// One look at the room: what ended the ring, for the user `own`; `None` while it is on.
async fn look(
    server: &Server,
    room_id: &str,
    own: &str,
    ring: &Looked<'_>,
) -> Result<Option<RingEnd>, Failed> {
    let Looked {
        event_id,
        caller,
        sent,
        slot,
        newer,
        ahead,
    } = *ring;
    let (state_path, latest_path) = (["rooms", room_id, "state"], ["rooms", room_id, "messages"]);
    let backwards = [("dir", "b"), ("limit", LATEST)];
    let (state, latest) = tokio::join!(
        server.get(&state_path, &[]),
        server.get(&latest_path, &backwards),
    );
    let (state, latest, now) = (state?, latest?, ahead.theirs(now_ms()));

    // Who is in the call by the room's state.
    let members: Vec<MemberEvent> = state
        .as_array()
        .into_iter()
        .flatten()
        .filter(|event| event["type"] == room_state::EVENT_TYPE)
        .filter_map(member_event)
        .collect();
    let joined = room_state::memberships(&members, &Slot::room_call(), now);
    if joined.iter().any(|m| m.user_id == own) {
        return Ok(Some(RingEnd::Answered));
    }
    // Its slot closed: the invitation is no longer active (MSC4075).
    if newer && slot.is_some_and(|(slot, _)| slot_state_in(&state, slot) == SlotState::Closed) {
        return Ok(Some(RingEnd::GivenUp));
    }
    let caller_in_state = joined.iter().any(|m| m.user_id == caller);
    let caller_said_in_state = members
        .iter()
        .any(|event| event.sender == caller && event.origin_server_ts >= sent);

    // What was said since the ring, the latest first.
    let since: Vec<&Value> = latest["chunk"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|event| {
            event["origin_server_ts"]
                .as_u64()
                .is_some_and(|ts| ts >= sent)
        })
        .collect();
    let declined = since.iter().any(|event| {
        event["sender"] == own
            && match event["type"].as_str() {
                Some(kind) if DECLINE_TYPES.contains(&kind) => {
                    notification::declined_event_id(&event["content"]) == Some(event_id)
                }
                // (Encrypted, its relation is in the clear.)
                Some("m.room.encrypted") => {
                    event["content"]["m.relates_to"]["event_id"] == event_id
                }
                _ => false,
            }
    });
    if declined {
        return Ok(Some(RingEnd::Declined));
    }
    // Taken back by the one who called (with nothing but its sticky key, under the same
    // name), or redacted by anyone: given up (MSC4075).
    let taken_back = slot.is_some_and(|(slot, stable)| {
        since.iter().any(|event| {
            event["sender"] == caller
                && event["event_id"] != event_id
                && event["type"].as_str().is_some_and(|kind| {
                    rings::is_word_of_a_call(kind) && (kind == INVITE_TYPE) == stable
                })
                && matches!(
                    rings::received(event["type"].as_str().unwrap_or_default(), &event["content"]),
                    Some(Received::Withdrawn { sticky_key }) if sticky_key == slot
                )
        })
    });
    let named = Named::in_state(&state);
    let redacted = since
        .iter()
        .any(|event| event["type"] == "m.room.redaction" && named.event(event) == Some(event_id));
    if taken_back || redacted {
        return Ok(Some(RingEnd::GivenUp));
    }
    // The latest sticky membership of each that can be read: whether it puts them in the call.
    let latest_sticky = |who: &str| {
        since
            .iter()
            .filter(|event| event["sender"] == who)
            .find_map(|event| sticky_event(event))
            .map(|event| {
                matches!(
                    sticky::Membership::from_event(&event),
                    sticky::Membership::Joined(_)
                )
            })
    };
    if latest_sticky(own) == Some(true) {
        return Ok(Some(RingEnd::Answered));
    }
    let caller_sticky = latest_sticky(caller);
    let gone = !caller_in_state
        && caller_sticky != Some(true)
        && (caller_said_in_state || caller_sticky == Some(false));
    Ok(gone.then_some(RingEnd::GivenUp))
}

/// What the room's state `state` (as the homeserver lists it) says of the slot `slot_id`, as
/// the app reads it (`rooms::slot_state_of`).
fn slot_state_in(state: &Value, slot_id: &str) -> SlotState {
    let Some((slot, keys)) = slot_keys(slot_id) else {
        return SlotState::Missing;
    };
    let events = state.as_array().map_or_default(Vec::as_slice);
    for event_type in SLOT_EVENT_TYPES {
        for key in &keys {
            if let Some(event) = events
                .iter()
                .find(|event| event["type"] == event_type && event["state_key"] == *key)
            {
                return slot.state(Some(&event["content"]));
            }
        }
    }
    SlotState::Missing
}

/// A call membership in the room's state, as vermiculatum reads them.
fn member_event(event: &Value) -> Option<MemberEvent> {
    Some(MemberEvent {
        event_id: event["event_id"].as_str()?.to_owned(),
        sender: event["sender"].as_str()?.to_owned(),
        origin_server_ts: event["origin_server_ts"].as_u64()?,
        content: event["content"].clone(),
    })
}

/// A call membership that is a sticky event and can be read (not encrypted), as vermiculatum
/// reads them. How long it stays sticky does not matter here: only what it says, of someone
/// who sent it since the ring.
pub(crate) fn sticky_event(event: &Value) -> Option<StickyEvent> {
    let event_type = sticky::EventType::of(event["type"].as_str()?)?;
    Some(StickyEvent {
        event_id: event["event_id"].as_str()?.to_owned(),
        event_type,
        sender: event["sender"].as_str()?.to_owned(),
        origin_server_ts: event["origin_server_ts"].as_u64()?,
        sticky_duration_ms: sticky::MAX_STICKY_MS,
        sticky_until: u64::MAX,
        content: event["content"].clone(),
    })
}

/// The homeserver, asked with the device's access token.
struct Server {
    http: matrix_sdk::reqwest::Client,
    base: url::Url,
    token: String,
}

impl Server {
    fn new(session: &Session) -> Result<Self, Failed> {
        // Not a server on plain HTTP where the app takes HTTPS only (`transport.rs`).
        crate::transport::check_kept(&session.homeserver).map_err(|e| e.to_string())?;
        // (In a browser the browser's own `fetch`, which keeps its connections itself.)
        #[cfg(target_family = "wasm")]
        let http = matrix_sdk::reqwest::Client::new();
        #[cfg(not(target_family = "wasm"))]
        let http = crate::http::client()?;
        Ok(Self {
            http,
            base: url::Url::parse(&session.homeserver)?,
            token: session.matrix.tokens.access_token.clone(),
        })
    }

    /// What the client API answers at `path` (below `/_matrix/client/v3`, each part encoded
    /// as one segment) with `query`.
    async fn get(&self, path: &[&str], query: &[(&str, &str)]) -> Result<Value, Unanswered> {
        let mut url = self.base.clone();
        url.path_segments_mut()
            .map_err(|()| Unanswered::refused("the homeserver's address cannot take a path"))?
            .pop_if_empty()
            .extend(["_matrix", "client", "v3"])
            .extend(path);
        if !query.is_empty() {
            url.query_pairs_mut().extend_pairs(query);
        }
        let asked = async {
            let answer = self.http.get(url).bearer_auth(&self.token).send().await?;
            let status = answer.status();
            Ok::<_, matrix_sdk::reqwest::Error>((status, answer.bytes().await?))
        };
        let (status, body) = timeout(asked, ONE_QUESTION)
            .await
            .map_err(|_| Unanswered::trouble(&"the homeserver did not answer in time"))?
            .map_err(|e| Unanswered {
                // (Not one that could not be made, or a redirect refused: the same again.)
                again: !(e.is_builder() || e.is_redirect()),
                why: e.to_string(),
            })?;
        if !status.is_success() {
            return Err(Unanswered {
                // Refused as it would be every time (4xx), but for one that took too long
                // (408) or came too soon (429); a homeserver in trouble (5xx) is a moment's.
                again: !status.is_client_error() || matches!(status.as_u16(), 408 | 429),
                why: format!("{status}: {}", String::from_utf8_lossy(&body)),
            });
        }
        serde_json::from_slice(&body).map_err(|e| Unanswered::trouble(&e))
    }
}

/// A question that the homeserver did not answer with what was asked for, and why.
#[derive(Debug)]
struct Unanswered {
    why: String,
    /// Whether to ask again: for a moment's trouble (no connection, no answer in time, a
    /// homeserver in trouble), not where it refused, as it would every time (a ring not there
    /// or not to be read, a token that ran out).
    again: bool,
}

impl Unanswered {
    fn trouble(why: &dyn std::fmt::Display) -> Self {
        Self {
            why: why.to_string(),
            again: true,
        }
    }

    fn refused(why: &str) -> Self {
        Self {
            why: why.to_owned(),
            again: false,
        }
    }
}

impl std::fmt::Display for Unanswered {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.why)
    }
}

impl std::error::Error for Unanswered {}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_sticky_leave_is_read_and_an_encrypted_one_is_not() {
        let leave = json!({
            "type": sticky::EVENT_TYPE, "event_id": "$a", "sender": "@cal:x",
            "origin_server_ts": 5, "content": { "member": { "id": "m", "membership": "leave" } },
        });
        let read = sticky_event(&leave).expect("a sticky membership");
        assert_eq!(
            sticky::Membership::from_event(&read),
            sticky::Membership::Left
        );
        let hidden = json!({
            "type": "m.room.encrypted", "event_id": "$b", "sender": "@cal:x",
            "origin_server_ts": 6, "content": { "ciphertext": "…" },
        });
        assert!(sticky_event(&hidden).is_none());
    }
}
