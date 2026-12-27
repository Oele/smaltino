//! What someone in a call says without a sound: a raised hand, and an emoji shown for a moment.
//!
//! They are said as Element Call says them, as seen in a room of the lab with Element Web
//! 1.12.38 in its call (25 December 2026); there is no specification of either:
//!
//! - a hand is a reaction (`m.reaction`, `m.annotation`) with the key 🖐️ to the event that puts
//!   its owner in the call, their membership; lowered, that reaction is redacted. Who leaves
//!   with a hand up redacts nothing: it is over with their membership;
//! - an emoji is an `io.element.call.reaction` that refers (`m.reference`) to that same event,
//!   with the `emoji` and a `name` for it.
//!
//! So both count only from the user whose membership it is, and for as long as that device is in
//! the call. What there is to show is worked out here, for every app alike ([`Gestures`]): a
//! hand goes with its owner, an emoji after [`SHOWN_FOR`], and only so many are shown at once.

use std::{collections::VecDeque, time::Duration};

use matrix_sdk::{
    Room,
    room::{IncludeRelations, RelationsOptions},
    ruma::{
        EventId, OwnedEventId,
        events::{AnySyncTimelineEvent, TimelineEventType, relation::RelationType},
        serde::Raw,
        time::Instant,
        uint,
    },
};
use serde_json::{Value, json};
use tokio::sync::mpsc;
use vermiculatum::Member;

use crate::{
    Error, Result,
    calls::{CallEmoji, CallUpdate},
    clock::{self, Dated},
    redactions::Named,
    status::is_one_emoji,
};

/// The key of the reaction that is a raised hand, and what is sent.
const HAND: &str = "🖐️";
const EMOJI_EVENT: &str = "io.element.call.reaction";

/// How long an emoji is shown.
const SHOWN_FOR: Duration = Duration::from_secs(3);
/// How long it is shown at least before another of the same device takes its place: somebody
/// who sends one after the other is not to make a flicker of it.
const SHOWN_AT_LEAST: Duration = Duration::from_secs(1);
/// How many are shown at once: the newest.
const MOST_SHOWN: usize = 6;
/// How old an emoji may be to be shown still: those that come with a sync after an outage are
/// over.
const FRESH_MS: u64 = 30_000;
/// How long what refers to a membership that this device has not seen (yet) is kept, and how
/// many: the two can come in either order.
const EARLY_FOR: Duration = Duration::from_secs(10);
const MOST_EARLY: usize = 32;
/// How many membership events of one device are known: each time it says anew that it is in
/// the call it has another, and its hand may refer to an earlier one.
const MOST_MEMBERSHIPS: usize = 8;
/// How many who were in the call before this device are asked about (see [`ask`]).
const MOST_ASKED: usize = 50;

/// Something a user of the app wants to say.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Wanted {
    Hand(bool),
    /// Our hand, if it is up, to our newest membership: the one that who joins now looks at.
    Renew,
    Emoji(String),
}

/// What an event of the room says, as far as it can be one of these.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Heard {
    Hand {
        event_id: String,
        by: String,
        membership: String,
        sent: u64,
    },
    Emoji {
        event_id: String,
        by: String,
        membership: String,
        emoji: String,
        /// When it was sent: by the homeserver's clock as it is read, by this device's as it
        /// is [`Heard::dated`].
        sent: u64,
    },
    /// An event was redacted: a hand lowered, maybe.
    Redacted { event_id: String },
    /// All the hands there are to a membership, as the homeserver lists them; `before` are
    /// those known here when it was asked, which are gone where they are not listed.
    Listed {
        membership: String,
        hands: Vec<Self>,
        before: Vec<String>,
    },
}

impl Heard {
    /// The same, of an event that was dated by that clock.
    fn dated(mut self, dated: Dated) -> Self {
        if let Self::Emoji { sent, .. } = &mut self {
            *sent = dated.ours(*sent);
        }
        self
    }

    /// Reads an event as the homeserver, or its decryption, gives it, in a room where
    /// redactions name the event they take away as `named` says.
    pub(crate) fn read(event: &Value, named: Named) -> Option<Self> {
        let text = |value: &Value| value.as_str().map(str::to_owned);
        let content = &event["content"];
        let relates = &content["m.relates_to"];
        let sent = event["origin_server_ts"].as_u64().unwrap_or_default();
        match event["type"].as_str()? {
            "m.room.redaction" => Some(Self::Redacted {
                event_id: named.event(event)?.to_owned(),
            }),
            "m.reaction" if relates["rel_type"] == "m.annotation" && is_hand(&relates["key"]) => {
                Some(Self::Hand {
                    event_id: text(&event["event_id"])?,
                    by: text(&event["sender"])?,
                    membership: text(&relates["event_id"])?,
                    sent,
                })
            }
            EMOJI_EVENT if relates["rel_type"] == "m.reference" => Some(Self::Emoji {
                event_id: text(&event["event_id"])?,
                by: text(&event["sender"])?,
                membership: text(&relates["event_id"])?,
                emoji: text(&content["emoji"]).filter(|emoji| is_one_emoji(emoji))?,
                sent,
            }),
            _ => None,
        }
    }
}

/// What an event of `room` says, by the clock it was `dated` by, if it is one of these.
pub(crate) fn heard(raw: &Raw<AnySyncTimelineEvent>, room: &Room, dated: Dated) -> Option<Heard> {
    let event = raw.deserialize_as_unchecked().ok()?;
    Some(Heard::read(&event, Named::of(room))?.dated(dated))
}

/// Whether the key of a reaction is the hand, with or without the sign that it is to be drawn
/// as an emoji.
fn is_hand(key: &Value) -> bool {
    key.as_str()
        .is_some_and(|key| key.trim_end_matches('\u{fe0f}') == HAND.trim_end_matches('\u{fe0f}'))
}

/// An event that puts a device in the call, now or earlier in the same stay.
struct Membership {
    event: String,
    user: String,
    member: String,
}

struct Hand {
    event_id: String,
    membership: String,
    member_id: String,
    sent: u64,
}

struct Shown {
    member_id: String,
    emoji: String,
    since: Instant,
}

/// The hands and emoji of one call, from what the room says and who is in it.
#[derive(Default)]
pub(crate) struct Gestures {
    memberships: Vec<Membership>,
    hands: Vec<Hand>,
    /// Oldest first.
    shown: Vec<Shown>,
    early: VecDeque<(Heard, Instant)>,
    /// The events that have had their say, the newest: hands that were lowered, and emoji that
    /// were shown. Each comes with the sync after it was sent here.
    done: VecDeque<String>,
    /// What the apps were told last.
    told: (Vec<String>, Vec<CallEmoji>),
}

impl Gestures {
    /// Who is in the call now. The hand of a device that is no longer goes with it, and its
    /// emoji.
    pub(crate) fn members(&mut self, now: &[Member], at: Instant) {
        let there = |id: &str| now.iter().any(|m| m.member_id == id);
        self.memberships.retain(|m| there(&m.member));
        self.hands.retain(|hand| there(&hand.member_id));
        self.shown.retain(|shown| there(&shown.member_id));
        for member in now {
            if self.memberships.iter().any(|m| m.event == member.event_id) {
                continue;
            }
            let known = |m: &Membership| m.member == member.member_id;
            if self.memberships.iter().filter(|m| known(m)).count() >= MOST_MEMBERSHIPS
                && let Some(oldest) = self.memberships.iter().position(known)
            {
                self.memberships.remove(oldest);
            }
            self.memberships.push(Membership {
                event: member.event_id.clone(),
                user: member.user_id.clone(),
                member: member.member_id.clone(),
            });
        }
        for (heard, since) in std::mem::take(&mut self.early) {
            if at.saturating_duration_since(since) < EARLY_FOR {
                self.place(heard, since, at);
            }
        }
    }

    /// The room said `heard`, now: `now_ms` by this device's clock.
    pub(crate) fn hear(&mut self, heard: Heard, at: Instant, now_ms: u64) {
        match heard {
            Heard::Redacted { event_id } => {
                self.hands.retain(|hand| hand.event_id != event_id);
                self.early.retain(|(heard, _)| {
                    !matches!(heard, Heard::Hand { event_id: id, .. } if *id == event_id)
                });
                self.done(event_id);
            }
            Heard::Listed {
                membership,
                hands,
                before,
            } => {
                self.hands.retain(|hand| {
                    hand.membership != membership
                        || !before.contains(&hand.event_id)
                        || hands.iter().any(
                            |now| matches!(now, Heard::Hand { event_id, .. } if *event_id == hand.event_id),
                        )
                });
                for hand in hands {
                    self.place(hand, at, at);
                }
            }
            Heard::Emoji { sent, .. } if sent.saturating_add(FRESH_MS) < now_ms => {}
            heard => self.place(heard, at, at),
        }
    }

    fn done(&mut self, event_id: String) {
        if self.done.len() >= MOST_EARLY {
            self.done.pop_front();
        }
        self.done.push_back(event_id);
    }

    /// Puts a hand or an emoji with the device it is of; heard at `since`, kept for a while
    /// where that device is not known (yet).
    fn place(&mut self, heard: Heard, since: Instant, at: Instant) {
        let (Heard::Hand {
            event_id,
            by,
            membership,
            ..
        }
        | Heard::Emoji {
            event_id,
            by,
            membership,
            ..
        }) = &heard
        else {
            return;
        };
        if self.done.contains(event_id) {
            return;
        }
        let Some(of) = self.memberships.iter().find(|m| m.event == *membership) else {
            if self.early.len() >= MOST_EARLY {
                self.early.pop_front();
            }
            self.early.push_back((heard, since));
            return;
        };
        // (Somebody else's reaction to it is not their hand.)
        if of.user != *by {
            return;
        }
        let member_id = of.member.clone();
        match heard {
            Heard::Hand {
                event_id,
                membership,
                sent,
                ..
            } => {
                if !self.hands.iter().any(|hand| hand.event_id == event_id) {
                    self.hands.push(Hand {
                        event_id,
                        membership,
                        member_id,
                        sent,
                    });
                }
            }
            Heard::Emoji {
                event_id, emoji, ..
            } => {
                self.done(event_id);
                if let Some(now) = self
                    .shown
                    .iter()
                    .position(|shown| shown.member_id == member_id)
                {
                    if at.saturating_duration_since(self.shown[now].since) < SHOWN_AT_LEAST {
                        return;
                    }
                    self.shown.remove(now);
                }
                if self.shown.len() >= MOST_SHOWN {
                    self.shown.remove(0);
                }
                self.shown.push(Shown {
                    member_id,
                    emoji,
                    since: at,
                });
            }
            _ => {}
        }
    }

    /// When an emoji goes, if one is shown.
    pub(crate) fn next(&self) -> Option<Instant> {
        self.shown.first().map(|shown| shown.since + SHOWN_FOR)
    }

    /// What the apps are to show, where that is something else than what they were told.
    pub(crate) fn tell(&mut self, at: Instant) -> Option<CallUpdate> {
        self.shown.retain(|shown| at < shown.since + SHOWN_FOR);
        self.hands.sort_by_key(|hand| hand.sent);
        let mut hands: Vec<String> = Vec::new();
        for hand in &self.hands {
            if !hands.contains(&hand.member_id) {
                hands.push(hand.member_id.clone());
            }
        }
        let emoji: Vec<CallEmoji> = self
            .shown
            .iter()
            .map(|shown| CallEmoji {
                member_id: shown.member_id.clone(),
                emoji: shown.emoji.clone(),
            })
            .collect();
        if self.told == (hands.clone(), emoji.clone()) {
            return None;
        }
        self.told = (hands.clone(), emoji.clone());
        Some(CallUpdate::Gestures { hands, emoji })
    }

    /// The hands of the device `member_id` that are up: more than one where it raised it to an
    /// earlier membership of its own as well.
    fn hands_of(&self, member_id: &str) -> impl Iterator<Item = &Hand> {
        self.hands
            .iter()
            .filter(move |hand| hand.member_id == member_id)
    }

    /// Whether our own hand, as `me`, is up but not to our newest membership.
    pub(crate) fn behind(&self, me: &Member) -> bool {
        let mut mine = self.hands_of(&me.member_id).peekable();
        mine.peek().is_some() && !mine.any(|hand| hand.membership == me.event_id)
    }

    /// What to send for `wanted`, as `me`.
    pub(crate) fn steps(&self, wanted: Wanted, me: &Member) -> Steps {
        let mine = || self.hands_of(&me.member_id);
        let mut steps = Steps {
            by: me.user_id.clone(),
            membership: me.event_id.clone(),
            send: None,
            redact: Vec::new(),
        };
        match wanted {
            Wanted::Emoji(emoji) => steps.send = Some(Wanted::Emoji(emoji)),
            Wanted::Renew if !self.behind(me) => {}
            Wanted::Hand(true) | Wanted::Renew => {
                if !mine().any(|hand| hand.membership == me.event_id) {
                    steps.send = Some(Wanted::Hand(true));
                }
                steps.redact = mine()
                    .filter(|hand| hand.membership != me.event_id)
                    .map(|hand| hand.event_id.clone())
                    .collect();
            }
            Wanted::Hand(false) => {
                steps.redact = mine().map(|hand| hand.event_id.clone()).collect();
            }
        }
        steps
    }

    /// The memberships of others to ask the homeserver about ([`ask`]), each with the hands
    /// known to it.
    pub(crate) fn others(
        &self,
        members: &[Member],
        me: Option<&Member>,
    ) -> Vec<(String, Vec<String>)> {
        members
            .iter()
            .filter(|m| me.is_none_or(|me| me.member_id != m.member_id))
            .take(MOST_ASKED)
            .map(|m| {
                let known = self
                    .hands
                    .iter()
                    .filter(|hand| hand.membership == m.event_id);
                (
                    m.event_id.clone(),
                    known.map(|hand| hand.event_id.clone()).collect(),
                )
            })
            .collect()
    }
}

/// What is sent for something a user wants to say: one event at most, then what it takes the
/// place of, or lowers, redacted.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Steps {
    by: String,
    membership: String,
    send: Option<Wanted>,
    redact: Vec<String>,
}

impl Steps {
    /// Sends it, and gives what the room is thereby known to say, before the sync brings it.
    pub(crate) async fn run<T>(self, room: Room, answer: T) -> (T, Vec<Heard>, Result<()>) {
        let mut heard = Vec::new();
        let done = self.send_all(&room, &mut heard).await;
        (answer, heard, done)
    }

    async fn send_all(self, room: &Room, heard: &mut Vec<Heard>) -> Result<()> {
        let clock = clock::of(&room.client());
        match self.send {
            Some(Wanted::Emoji(emoji)) => {
                let content = json!({
                    "emoji": emoji, "name": name_of(&emoji),
                    "m.relates_to": { "rel_type": "m.reference", "event_id": self.membership },
                });
                let answer = match room.send_raw(EMOJI_EVENT, content).await {
                    Ok(answer) => answer,
                    Err(e) => return Err(refused(room, e).await),
                };
                heard.push(Heard::Emoji {
                    event_id: answer.response.event_id.to_string(),
                    by: self.by,
                    membership: self.membership,
                    emoji,
                    sent: clock.here(),
                });
            }
            Some(Wanted::Hand(_) | Wanted::Renew) => {
                let content = json!({
                    "m.relates_to": { "rel_type": "m.annotation", "event_id": self.membership, "key": HAND },
                });
                let answer = match room.send_raw("m.reaction", content).await {
                    Ok(answer) => answer,
                    Err(e) => return Err(refused(room, e).await),
                };
                heard.push(Heard::Hand {
                    event_id: answer.response.event_id.to_string(),
                    by: self.by,
                    membership: self.membership,
                    sent: clock.now(),
                });
            }
            None => {}
        }
        for event_id in self.redact {
            let Ok(id) = EventId::parse(&event_id) else {
                continue;
            };
            room.redact(&id, None, None)
                .await
                .map_err(|e| Error::Call(e.to_string()))?;
            heard.push(Heard::Redacted { event_id });
        }
        Ok(())
    }
}

/// Why it was not said in `room`: whose changed identity holds it back, where that is why
/// (`held.rs`).
async fn refused(room: &Room, error: matrix_sdk::Error) -> Error {
    match crate::held::told(room, error).await {
        Error::Sdk(e) => Error::Call(e.to_string()),
        held => held,
    }
}

/// The name that goes with an emoji: Element Call's own for those it offers, as it sends them.
fn name_of(emoji: &str) -> &'static str {
    match emoji.trim_end_matches('\u{fe0f}') {
        "👍" => "thumbsup",
        "🎉" => "party",
        "👏" => "clapping",
        "🥰" => "heart",
        "😄" => "laugh",
        "👎" => "thumbsdown",
        _ => "generic",
    }
}

/// Asks the homeserver which hands are up to each of `memberships`: those raised before this
/// device came into the call, or while it was out of reach.
pub(crate) async fn ask(
    room: Room,
    memberships: Vec<(String, Vec<String>)>,
    heard: mpsc::UnboundedSender<Heard>,
) {
    for (membership, before) in memberships {
        let Ok(id) = OwnedEventId::try_from(membership.as_str()) else {
            continue;
        };
        let options = RelationsOptions {
            limit: Some(uint!(50)),
            include_relations: IncludeRelations::RelationsOfTypeAndEventType(
                RelationType::Annotation,
                TimelineEventType::Reaction,
            ),
            ..Default::default()
        };
        let named = Named::of(&room);
        match room.relations(id, options).await {
            Ok(listed) => {
                let hands = listed
                    .chunk
                    .iter()
                    .filter_map(|event| event.raw().deserialize_as_unchecked::<Value>().ok())
                    .filter_map(|event| Heard::read(&event, named))
                    .filter(|heard| matches!(heard, Heard::Hand { .. }))
                    .collect();
                let told = Heard::Listed {
                    membership,
                    hands,
                    before,
                };
                if heard.send(told).is_err() {
                    return;
                }
            }
            Err(e) => tracing::debug!("could not ask which hands are up: {e}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::{Clock, now_ms};

    const ELI: &str = "@eli:lab";
    const TOM: &str = "@tom:lab";

    fn member(user_id: &str, event_id: &str) -> Member {
        Member {
            event_id: event_id.to_owned(),
            user_id: user_id.to_owned(),
            device_id: "D".to_owned(),
            member_id: format!("{user_id}:D"),
            created_ts: 0,
            expires_ts: u64::MAX,
            transports: Vec::new(),
            format: vermiculatum::Format::RoomState,
            event_type: "org.matrix.msc3401.call.member",
        }
    }

    fn hand(event_id: &str, by: &str, membership: &str) -> Heard {
        Heard::read(&json!({
            "type": "m.reaction", "event_id": event_id, "sender": by, "origin_server_ts": 1,
            "content": { "m.relates_to": { "event_id": membership, "key": "🖐️", "rel_type": "m.annotation" } },
        }), Named::InContent)
        .unwrap()
    }

    fn emoji(event_id: &str, by: &str, membership: &str, emoji: &str) -> Heard {
        Heard::read(&json!({
            "type": "io.element.call.reaction", "event_id": event_id, "sender": by, "origin_server_ts": 1,
            "content": {
                "emoji": emoji, "name": "generic",
                "m.relates_to": { "event_id": membership, "rel_type": "m.reference" },
            },
        }), Named::InContent)
        .unwrap()
    }

    fn redaction(event_id: &str) -> Heard {
        Heard::Redacted {
            event_id: event_id.to_owned(),
        }
    }

    /// The hands up and the emoji shown at `at`; `None` where nothing changed since.
    fn told(gestures: &mut Gestures, at: Instant) -> Option<(Vec<String>, Vec<String>)> {
        match gestures.tell(at)? {
            CallUpdate::Gestures { hands, emoji } => {
                let emoji = emoji
                    .into_iter()
                    .map(|e| format!("{} {}", e.member_id, e.emoji));
                Some((hands, emoji.collect()))
            }
            other => panic!("{other:?}"),
        }
    }

    /// The events as Element Call 1.12.38's sent them in the lab, and what is none of them.
    #[test]
    fn what_element_call_sends_is_read() {
        let raised = json!({
            "type": "m.reaction", "event_id": "$hand", "sender": ELI, "origin_server_ts": 7,
            "content": { "m.relates_to": { "event_id": "$in", "key": "🖐️", "rel_type": "m.annotation" } },
        });
        let read = Heard::read(&raised, Named::InContent);
        let Some(Heard::Hand {
            event_id,
            by,
            membership,
            sent,
        }) = read
        else {
            panic!("{read:?}");
        };
        assert_eq!(
            (&*event_id, &*by, &*membership, sent),
            ("$hand", ELI, "$in", 7)
        );
        // Lowered: the same, redacted, says nothing; and its redaction, as it is from room
        // version 11 on and before.
        assert_eq!(
            Heard::read(
                &json!({ "type": "m.reaction", "event_id": "$hand", "sender": ELI, "content": {} }),
                Named::InContent
            ),
            None
        );
        let within = json!({ "type": "m.room.redaction", "content": { "redacts": "$hand" } });
        let beside = json!({ "type": "m.room.redaction", "redacts": "$hand", "content": {} });
        for (lowered, named) in [(&within, Named::InContent), (&beside, Named::Beside)] {
            assert_eq!(Heard::read(lowered, named), Some(redaction("$hand")));
        }
        // Named where no homeserver of this room looked at it, it lowers nothing.
        for (lowered, named) in [(&within, Named::Beside), (&beside, Named::InContent)] {
            assert_eq!(Heard::read(lowered, named), None);
        }
        let shown = |emoji: &str| {
            json!({
                "type": "io.element.call.reaction", "event_id": "$e", "sender": ELI, "origin_server_ts": 7,
                "content": { "emoji": emoji, "name": "thumbsup", "m.relates_to": { "event_id": "$in", "rel_type": "m.reference" } },
            })
        };
        assert!(
            matches!(Heard::read(&shown("👍"), Named::InContent), Some(Heard::Emoji { emoji, .. }) if emoji == "👍")
        );
        // One emoji, and nothing else.
        for other in ["", "ok", "👍👍", "a", "👍 come here", "1"] {
            assert_eq!(
                Heard::read(&shown(other), Named::InContent),
                None,
                "{other:?}"
            );
        }
        // An ordinary reaction to a message.
        let mut thumb = raised;
        thumb["content"]["m.relates_to"]["key"] = "👍".into();
        assert_eq!(Heard::read(&thumb, Named::InContent), None);
    }

    #[test]
    fn a_hand_is_up_until_it_is_lowered_or_its_owner_is_gone() {
        let at = Instant::now();
        let mut gestures = Gestures::default();
        gestures.members(&[member(ELI, "$eli"), member(TOM, "$tom")], at);
        assert_eq!(told(&mut gestures, at), None);

        gestures.hear(hand("$1", ELI, "$eli"), at, 1);
        gestures.hear(hand("$2", TOM, "$tom"), at, 1);
        let (eli, tom) = (format!("{ELI}:D"), format!("{TOM}:D"));
        assert_eq!(
            told(&mut gestures, at),
            Some((vec![eli.clone(), tom.clone()], vec![]))
        );
        // Heard again, as what one sent oneself is: nothing new.
        gestures.hear(hand("$1", ELI, "$eli"), at, 1);
        assert_eq!(told(&mut gestures, at), None);
        // Somebody else's reaction to a membership raises nobody's hand.
        gestures.hear(redaction("$2"), at, 1);
        gestures.hear(hand("$3", ELI, "$tom"), at, 1);
        assert_eq!(told(&mut gestures, at), Some((vec![eli.clone()], vec![])));
        // Lowered, the reaction comes late with the sync: still lowered.
        gestures.hear(hand("$2", TOM, "$tom"), at, 1);
        assert_eq!(told(&mut gestures, at), None);

        // Said to be in the call anew, for someone who joined: the hand stays up. Gone from
        // the call, by leaving or by dropping out, it goes; and does not come back with them.
        gestures.members(&[member(ELI, "$eli2"), member(TOM, "$tom")], at);
        assert_eq!(told(&mut gestures, at), None);
        gestures.members(&[member(TOM, "$tom")], at);
        assert_eq!(told(&mut gestures, at), Some((vec![], vec![])));
        gestures.members(&[member(TOM, "$tom"), member(ELI, "$eli3")], at);
        assert_eq!(told(&mut gestures, at), None);
    }

    #[test]
    fn an_emoji_shows_on_a_device_whose_clock_is_wrong() {
        let eli = member(ELI, "$eli");
        let shown = |ago: u64, wrong_by: i64| {
            let sent = now_ms() - ago;
            let event = json!({
                "type": EMOJI_EVENT, "event_id": "$1", "sender": ELI, "origin_server_ts": sent,
                "content": {
                    "m.relates_to": { "rel_type": "m.reference", "event_id": "$eli" },
                    "emoji": "👍", "name": "thumbsup",
                },
                "unsigned": { "age": ago },
            });
            let clock = Clock::wrong_by(wrong_by);
            let dated = clock.by(&Raw::<Value>::new(&event).unwrap());
            let heard = Heard::read(&event, Named::InContent).unwrap().dated(dated);
            let (at, mut gestures) = (Instant::now(), Gestures::default());
            gestures.members(std::slice::from_ref(&eli), at);
            gestures.hear(heard, at, clock.here());
            told(&mut gestures, at).is_some_and(|(_, emoji)| !emoji.is_empty())
        };
        for wrong_by in [0, 60_000, -60_000] {
            assert!(shown(300, wrong_by), "just sent, {wrong_by} ms off");
            assert!(
                !shown(FRESH_MS + 2_500, wrong_by),
                "long ago, {wrong_by} ms off"
            );
        }
    }

    #[test]
    fn an_emoji_is_shown_for_a_moment_and_only_so_many_at_once() {
        let at = Instant::now();
        let after = |ms: u64| at + Duration::from_millis(ms);
        let mut gestures = Gestures::default();
        let people: Vec<Member> = (0..9)
            .map(|n| member(&format!("@p{n}:lab"), &format!("$m{n}")))
            .collect();
        gestures.members(&people, at);
        gestures.hear(emoji("$1", "@p0:lab", "$m0", "👍"), at, 1);
        assert_eq!(
            told(&mut gestures, at),
            Some((vec![], vec!["@p0:lab:D 👍".to_owned()]))
        );
        // Another right after it makes no flicker; a second later it takes its place.
        gestures.hear(emoji("$2", "@p0:lab", "$m0", "🎉"), after(500), 1);
        assert_eq!(told(&mut gestures, after(500)), None);
        gestures.hear(emoji("$3", "@p0:lab", "$m0", "👏"), after(1500), 1);
        assert_eq!(
            told(&mut gestures, after(1500)),
            Some((vec![], vec!["@p0:lab:D 👏".to_owned()]))
        );
        // The same event again, from the sync: not shown anew.
        assert_eq!(gestures.next(), Some(after(4500)));
        gestures.hear(emoji("$3", "@p0:lab", "$m0", "👏"), after(3000), 1);
        assert_eq!(gestures.next(), Some(after(4500)));
        assert_eq!(told(&mut gestures, after(4499)), None);
        assert_eq!(told(&mut gestures, after(4500)), Some((vec![], vec![])));
        // Everybody at once: the newest.
        for n in 0..9 {
            gestures.hear(
                emoji(
                    &format!("$all{n}"),
                    &format!("@p{n}:lab"),
                    &format!("$m{n}"),
                    "👍",
                ),
                after(5000),
                1,
            );
        }
        let (_, shown) = told(&mut gestures, after(5000)).unwrap();
        assert_eq!(shown.len(), MOST_SHOWN);
        assert_eq!(shown.last().unwrap(), "@p8:lab:D 👍");
        // One that comes with the sync after an outage is over.
        let mut late = Gestures::default();
        late.members(&people, at);
        late.hear(emoji("$old", "@p0:lab", "$m0", "👍"), at, 2 + FRESH_MS);
        assert_eq!(told(&mut late, at), None);

        // When it was sent is another homeserver's word: any number at all.
        let mut ahead = emoji("$ahead", "@p0:lab", "$m0", "👍");
        if let Heard::Emoji { sent, .. } = &mut ahead {
            *sent = u64::MAX;
        }
        late.hear(ahead, at, 1);
        assert_eq!(told(&mut late, at).unwrap().1, ["@p0:lab:D 👍"]);
    }

    #[test]
    fn what_comes_before_the_membership_it_is_of_waits_for_it() {
        let at = Instant::now();
        let mut gestures = Gestures::default();
        gestures.hear(hand("$1", ELI, "$eli"), at, 1);
        gestures.hear(hand("$2", TOM, "$tom"), at, 1);
        gestures.hear(redaction("$2"), at, 1);
        assert_eq!(told(&mut gestures, at), None);
        gestures.members(&[member(ELI, "$eli"), member(TOM, "$tom")], at);
        assert_eq!(
            told(&mut gestures, at),
            Some((vec![format!("{ELI}:D")], vec![]))
        );
    }

    /// The hands that were up before, and what changed while the homeserver was out of reach.
    #[test]
    fn the_homeservers_list_of_hands_takes_the_place_of_what_was_known() {
        let at = Instant::now();
        let mut gestures = Gestures::default();
        let people = [member(ELI, "$eli"), member(TOM, "$tom")];
        gestures.members(&people, at);
        gestures.hear(hand("$1", ELI, "$eli"), at, 1);
        let asked = gestures.others(&people, Some(&people[1]));
        assert_eq!(asked, vec![("$eli".to_owned(), vec!["$1".to_owned()])]);
        // Raised anew while it was asked.
        gestures.hear(hand("$2", ELI, "$eli"), at, 1);
        let listed = |hands| Heard::Listed {
            membership: "$eli".to_owned(),
            hands,
            before: vec!["$1".to_owned()],
        };
        gestures.hear(listed(vec![]), at, 1);
        assert_eq!(
            told(&mut gestures, at),
            Some((vec![format!("{ELI}:D")], vec![]))
        );
        gestures.hear(redaction("$2"), at, 1);
        assert_eq!(told(&mut gestures, at), Some((vec![], vec![])));
        gestures.hear(
            listed(vec![hand("$3", ELI, "$eli"), hand("$4", TOM, "$eli")]),
            at,
            1,
        );
        assert_eq!(
            told(&mut gestures, at),
            Some((vec![format!("{ELI}:D")], vec![]))
        );
    }

    #[test]
    fn our_hand_is_sent_once_and_again_with_a_new_membership() {
        let at = Instant::now();
        let mut gestures = Gestures::default();
        let (first, second) = (member(TOM, "$tom"), member(TOM, "$tom2"));
        gestures.members(std::slice::from_ref(&first), at);
        let steps = gestures.steps(Wanted::Hand(true), &first);
        assert_eq!(
            (steps.send, steps.redact),
            (Some(Wanted::Hand(true)), vec![])
        );
        gestures.hear(hand("$1", TOM, "$tom"), at, 1);
        assert!(!gestures.behind(&first));
        let steps = gestures.steps(Wanted::Hand(true), &first);
        assert_eq!((steps.send, steps.redact), (None, vec![]), "it is up");

        gestures.members(std::slice::from_ref(&second), at);
        assert!(gestures.behind(&second));
        let steps = gestures.steps(Wanted::Renew, &second);
        assert_eq!(
            (steps.send, steps.redact),
            (Some(Wanted::Hand(true)), vec!["$1".to_owned()])
        );
        gestures.hear(hand("$2", TOM, "$tom2"), at, 1);
        gestures.hear(redaction("$1"), at, 1);
        assert_eq!(
            told(&mut gestures, at),
            Some((vec![format!("{TOM}:D")], vec![]))
        );
        // Lowered: all there is of it. And not raised again by a membership after that.
        let steps = gestures.steps(Wanted::Hand(false), &second);
        assert_eq!((steps.send, steps.redact), (None, vec!["$2".to_owned()]));
        gestures.hear(redaction("$2"), at, 1);
        let steps = gestures.steps(Wanted::Renew, &member(TOM, "$tom3"));
        assert_eq!((steps.send, steps.redact), (None, vec![]));
    }
}
