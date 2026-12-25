//! The polls of a room: every poll asked in it, latest first, with whether it has ended, as
//! Element X lists them from a room's details.
//!
//! As the files are (`files.rs`), they are asked of the homeserver a page of the room's
//! history at a time. An unencrypted room's history is asked for its polls and their ends
//! only; of an encrypted room the server cannot tell those from a message, so its messages
//! are fetched, decrypted here, and the polls kept. What this device cannot decrypt is left
//! out. The polls are those the conversation shows as polls (MSC3381 as it is sent today).
//!
//! Going back in time, a poll's end, and a change to its question, come before the poll
//! itself, possibly in an earlier call than the poll: what was seen of them goes with `more`
//! to the next call, so that a poll found there is told as ended, and as it reads now.
//!
//! And what `TimelineHandle::edit_poll` needs, which changes one: what the answers are voted for
//! with once it was changed (`keep_ids`), and whether anybody may have voted already, by what
//! the homeserver has (`may_have_votes`).

use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};

use matrix_sdk::{
    Room,
    deserialized_responses::TimelineEvent,
    room::{IncludeRelations, MessagesOptions, RelationsOptions},
    ruma::{
        EventId, OwnedUserId, TransactionId, UserId,
        api::client::filter::RoomEventFilter,
        events::{
            AnySyncMessageLikeEvent, AnySyncTimelineEvent, SyncMessageLikeEvent,
            poll::unstable_start::{
                UnstablePollAnswer, UnstablePollStartContentBlock, UnstablePollStartEventContent,
            },
            relation::RelationType,
        },
    },
    timeout::timeout,
};
use serde::{Deserialize, Serialize};

use crate::{App, Error, Person, PollAnswer, Result, search::server_can_read};

/// How many polls one call looks for: it stops at the end of the page that brought it this many.
const WANTED: usize = 24;
/// How many pages of history one call goes through at most, however few polls they held.
const PAGES: usize = 10;
/// How many events are asked for in one page.
const PAGE: u32 = 100;

/// The events of a poll's start and of its end, as polls are sent today (MSC3381).
const POLL_START: &str = "org.matrix.msc3381.poll.start";
const POLL_END: &str = "org.matrix.msc3381.poll.end";
/// The same of its end, and of a vote in it, by the names they are to have one day.
const POLL_END_TO_BE: &str = "m.poll.end";
const POLL_VOTES: [&str; 2] = ["org.matrix.msc3381.poll.response", "m.poll.response"];
/// What is encrypted, and could not be read here.
const ENCRYPTED: &str = "m.room.encrypted";

/// How many of the events that refer to a poll are looked at for a vote in it. (One vote is
/// enough, and hardly anything else refers to a poll.)
const REFERRING: u32 = 20;
/// How long the homeserver may take to say which those are: the user waits for it, and so does
/// whatever is sent in the room after the change.
const ASKED_WITHIN: Duration = Duration::from_secs(10);

/// A poll that was asked in a room.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RoomPoll {
    /// The message that asked it, to go to in the conversation.
    pub event_id: String,
    pub sender: Person,
    /// Milliseconds since the Unix epoch.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub timestamp: u64,
    /// What it asks, as it reads now.
    pub question: String,
    /// Whether it has ended: no more votes are taken, and what was chosen is shown.
    pub ended: bool,
}

/// Some of a room's polls, latest first.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct RoomPolls {
    pub polls: Vec<RoomPoll>,
    /// What to hand to the next call for older ones; nothing once the room's beginning was
    /// reached. (Not only where the history goes on: also what was seen of the polls there.)
    pub more: Option<String>,
}

/// What `RoomPolls::more` holds: where the history goes on, and what was seen of polls that
/// lie further back.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Further {
    from: String,
    /// The polls whose end was seen, each with who sent it.
    #[serde(default)]
    ended: Vec<(String, String)>,
    /// The polls whose question was changed: by whom, and to what (the latest change).
    #[serde(default)]
    changed: HashMap<String, (String, String)>,
}

/// What an event says about polls.
enum Seen {
    Poll {
        event_id: String,
        sender: OwnedUserId,
        timestamp: u64,
        question: String,
    },
    /// The poll with this ID has ended, says this sender.
    End { poll: String, sender: String },
    /// The poll with this ID asks this now, as changed by this sender.
    Change {
        poll: String,
        sender: String,
        question: String,
    },
}

impl App {
    /// The polls asked in a room, latest first: some of them, and `more` for older ones,
    /// which is handed back here to have those. A call goes through a few pages of history
    /// at most, so it may give few polls, or none, and still have `more`.
    pub async fn room_polls(&self, room_id: &str, more: Option<&str>) -> Result<RoomPolls> {
        let room = self.room(room_id)?;
        let mut types = vec![POLL_START.to_owned(), POLL_END.to_owned()];
        if !server_can_read(&room).await {
            // What was asked before the room was encrypted is among it as it was sent.
            types.push(ENCRYPTED.to_owned());
        }
        let mut filter = RoomEventFilter::default();
        filter.types = Some(types);
        // (A `more` from before it held more than where the history goes on is that alone.)
        let further = more.map(|more| {
            serde_json::from_str::<Further>(more).unwrap_or_else(|_| Further {
                from: more.to_owned(),
                ..Further::default()
            })
        });
        let mut from = further.as_ref().map(|f| f.from.clone());
        let (mut ended, mut changed): (HashSet<(String, String)>, _) =
            further.map_or_default(|f| (f.ended.into_iter().collect(), f.changed));
        let rights = room.power_levels_or_default().await;
        let mut polls = Vec::new();
        let mut people: HashMap<OwnedUserId, Person> = HashMap::new();
        for _ in 0..PAGES {
            let mut options = MessagesOptions::backward();
            options.from.clone_from(&from);
            options.limit = PAGE.into();
            options.filter = filter.clone();
            let page = room.messages(options).await?;
            for event in &page.chunk {
                match seen(event) {
                    Some(Seen::End { poll, sender }) => {
                        ended.insert((poll, sender));
                    }
                    // The latest change counts, and that is the first seen going back.
                    Some(Seen::Change {
                        poll,
                        sender,
                        question,
                    }) => {
                        changed.entry(poll).or_insert((sender, question));
                    }
                    Some(Seen::Poll {
                        event_id,
                        sender,
                        timestamp,
                        question,
                    }) => {
                        // Only the one who asked may change what it asks.
                        let question = match changed.remove(&event_id) {
                            Some((by, now)) if by == sender.as_str() => now,
                            _ => question,
                        };
                        if !people.contains_key(&sender) {
                            let person = Person::in_room(&room, &sender).await;
                            people.insert(sender.clone(), person);
                        }
                        // Only the one who asked it may end it, and who may delete what others
                        // sent.
                        let over = ended.iter().any(|(poll, by)| {
                            *poll == event_id
                                && (by == sender.as_str()
                                    || UserId::parse(by)
                                        .is_ok_and(|by| rights.user_can_redact_event_of_other(&by)))
                        });
                        ended.retain(|(poll, _)| *poll != event_id);
                        polls.push(RoomPoll {
                            ended: over,
                            event_id,
                            sender: people[&sender].clone(),
                            timestamp,
                            question,
                        });
                    }
                    None => {}
                }
            }
            // The end of a page that reached the room's beginning is not given, or is
            // where it began.
            from = page
                .end
                .filter(|end| !page.chunk.is_empty() || Some(end) != from.as_ref());
            if from.is_none() || polls.len() >= WANTED {
                break;
            }
        }
        let more = from.map(|from| {
            serde_json::to_string(&Further {
                from: from.clone(),
                ended: ended.into_iter().collect(),
                changed,
            })
            .unwrap_or(from)
        });
        Ok(RoomPolls { polls, more })
    }
}

/// What an event says about polls, if anything: a poll asked, a poll ended, or a change to
/// what a poll asks. Nothing is left of one that was removed.
fn seen(event: &TimelineEvent) -> Option<Seen> {
    let AnySyncTimelineEvent::MessageLike(event) = event.raw().deserialize().ok()? else {
        return None;
    };
    match event {
        AnySyncMessageLikeEvent::UnstablePollStart(SyncMessageLikeEvent::Original(start)) => {
            match start.content {
                UnstablePollStartEventContent::New(poll) => Some(Seen::Poll {
                    event_id: start.event_id.to_string(),
                    sender: start.sender,
                    timestamp: start.origin_server_ts.0.into(),
                    question: crate::bidi::cleaned(poll.poll_start.question.text),
                }),
                UnstablePollStartEventContent::Replacement(change) => Some(Seen::Change {
                    poll: change.relates_to.event_id.to_string(),
                    sender: start.sender.to_string(),
                    question: crate::bidi::cleaned(
                        change.relates_to.new_content.poll_start.question.text,
                    ),
                }),
                _ => None,
            }
        }
        AnySyncMessageLikeEvent::UnstablePollEnd(SyncMessageLikeEvent::Original(end)) => {
            Some(Seen::End {
                poll: end.content.relates_to.event_id.to_string(),
                sender: end.sender.to_string(),
            })
        }
        _ => None,
    }
}

/// Gives the answers of a changed poll the IDs that they are voted for with. `question` and
/// `answers` are the poll's until now.
///
/// A vote names answers by their IDs only, and can cross the change: sent before the voter had
/// it, or to be sent while the change waits for a connection. So it must never come to count
/// for something else than the voter chose:
/// - An answer whose words are unchanged keeps its ID, wherever it stands now, whatever that
///   ID looks like (a poll of another client has any text there).
/// - Any other has one that this poll never had. (Not the next free number: that may be of an
///   answer that an earlier change took away.)
/// - Where the question is another one, so has every answer: "Yes" said to the one is no "Yes"
///   to the other.
///
/// A vote with an ID that is gone counts for nothing, here and in other clients: MSC3381 has a
/// vote with any unknown answer be a spoiled one.
pub(crate) fn keep_ids(
    changed: &mut UnstablePollStartContentBlock,
    question: &str,
    answers: &[PollAnswer],
) -> Result<()> {
    // (Without the spaces around them, which the form takes off too.)
    let mut kept: Vec<&PollAnswer> = if changed.question.text.trim() == question.trim() {
        answers.iter().collect()
    } else {
        Vec::new()
    };
    let named: Vec<UnstablePollAnswer> = changed
        .answers
        .iter()
        .map(|answer| {
            // (Each once: of two answers with the same words, each keeps its own.)
            let id = kept
                .iter()
                .position(|was| was.text.trim() == answer.text.trim())
                .map_or_else(
                    || TransactionId::new().to_string(),
                    |at| kept.remove(at).id.clone(),
                );
            UnstablePollAnswer::new(id, answer.text.clone())
        })
        .collect();
    changed.answers = named.try_into().map_err(|_| Error::PollShape)?;
    Ok(())
}

/// Whether somebody may have voted in the poll `id`, or ended it, by what the homeserver has:
/// asked just before a change to it goes out, as a conversation does not hold every vote (one
/// opened at the poll, from a search or the list of polls, has only the few events after it).
/// One request; an error where the server gave no answer to it.
pub(crate) async fn may_have_votes(room: &Room, id: &EventId) -> Result<bool> {
    let options = RelationsOptions {
        limit: Some(REFERRING.into()),
        include_relations: IncludeRelations::RelationsOfType(RelationType::Reference),
        ..RelationsOptions::default()
    };
    let referring = timeout(room.relations(id.to_owned(), options), ASKED_WITHIN)
        .await
        .map_err(|_| Error::NoAnswer)??
        .chunk;
    // (As many as were asked for: there can be a vote behind them.)
    if referring.len() >= REFERRING as usize {
        return Ok(true);
    }
    let rights = room.power_levels_or_default().await;
    let own = room.own_user_id();
    Ok(referring.iter().any(|event| {
        closes(event, |by| {
            by == own || rights.user_can_redact_event_of_other(by)
        })
    }))
}

/// Whether an event that refers to a poll of the user's own closes it for a change: anything
/// by which somebody can have voted, and the poll's end, by one who may end it (`may_end`; from
/// anybody else it ends nothing).
///
/// What was encrypted has been decrypted by now. What could not be may be a vote, and counts as
/// one. A vote that was deleted does not.
fn closes(event: &TimelineEvent, may_end: impl Fn(&UserId) -> bool) -> bool {
    let Ok(event) = event.raw().deserialize() else {
        // (Not to be read as what it says it is: it may still be a vote to another client.)
        return true;
    };
    let AnySyncTimelineEvent::MessageLike(event) = event else {
        return false;
    };
    if event.is_redacted() {
        return false;
    }
    let kind = event.event_type().to_string();
    POLL_VOTES.contains(&kind.as_str())
        || kind == ENCRYPTED
        || ([POLL_END, POLL_END_TO_BE].contains(&kind.as_str()) && may_end(event.sender()))
}

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::{serde::Raw, user_id};
    use serde_json::{Value, json};

    use super::*;

    /// A poll as a conversation has it: its answers, each with its ID.
    fn asked(answers: &[(&str, &str)]) -> Vec<PollAnswer> {
        answers
            .iter()
            .map(|(id, text)| PollAnswer {
                id: (*id).to_owned(),
                text: (*text).to_owned(),
                voters: Vec::new(),
            })
            .collect()
    }

    /// The poll once it was changed to this, as it stands then.
    fn change(was: (&str, &[PollAnswer]), question: &str, answers: &[&str]) -> Vec<PollAnswer> {
        let mut start = crate::commands::poll_start(question, answers, false, false).unwrap();
        keep_ids(&mut start.poll_start, was.0, was.1).unwrap();
        start
            .poll_start
            .answers
            .iter()
            .map(|answer| PollAnswer {
                id: answer.id.clone(),
                text: answer.text.clone(),
                voters: Vec::new(),
            })
            .collect()
    }

    fn id_of<'a>(answers: &'a [PollAnswer], text: &str) -> &'a str {
        &answers.iter().find(|a| a.text == text).unwrap().id
    }

    #[test]
    fn an_answer_keeps_its_id_only_with_its_words_wherever_it_stands() {
        let was = asked(&[("1", "Blue"), ("2", "Green"), ("3", "Red")]);
        // One in front, one gone, two that changed places.
        let now = change(("Which?", &was), "Which?", &["Black", "Red", "Blue"]);
        assert_eq!(id_of(&now, "Red"), "3");
        assert_eq!(id_of(&now, "Blue"), "1");
        let black = id_of(&now, "Black");
        assert!(was.iter().all(|answer| answer.id != black), "{black}");
        // Its words changed in its place: another answer.
        let now = change(
            ("Which?", &was),
            " Which? ",
            &["Blue", "Dark green", " Red "],
        );
        assert_eq!((id_of(&now, "Blue"), id_of(&now, "Red")), ("1", "3"));
        assert_ne!(id_of(&now, "Dark green"), "2");
    }

    #[test]
    fn an_id_that_is_gone_never_comes_back_for_another_answer() {
        let mut now = asked(&[("1", "Blue"), ("2", "Green")]);
        let mut had: HashSet<String> = now.iter().map(|answer| answer.id.clone()).collect();
        for n in 0..50 {
            // The same answer goes and comes too: whoever voted for it did so before it went.
            let third = format!("Red {}", n % 3);
            for answers in [vec!["Blue", third.as_str(), "Green"], vec!["Green", "Blue"]] {
                let before: HashSet<String> = now.iter().map(|a| a.id.clone()).collect();
                now = change(("Which?", &now), "Which?", &answers);
                assert_eq!((id_of(&now, "Blue"), id_of(&now, "Green")), ("1", "2"));
                for answer in &now {
                    assert!(before.contains(&answer.id) || had.insert(answer.id.clone()));
                }
            }
        }
        assert_eq!(had.len(), 52);
    }

    #[test]
    fn ids_of_any_shape_and_answers_with_the_same_words_keep_apart() {
        // As another client named them: text of any kind, even the other's number.
        let was = asked(&[("2", "Yes"), ("a b/ü", "No"), ("", "Maybe"), ("x", "Yes")]);
        let now = change(("So?", &was), "So?", &["Maybe", "Yes", "Yes", "No", "Yes"]);
        let ids: Vec<&str> = now.iter().map(|answer| answer.id.as_str()).collect();
        assert_eq!(ids[..4], ["", "2", "x", "a b/ü"]);
        assert!(was.iter().all(|answer| answer.id != ids[4]));
    }

    #[test]
    fn another_question_takes_no_answers_along() {
        let was = asked(&[("1", "Yes"), ("2", "No")]);
        let now = change(("Do we go?", &was), "Do we stay?", &["Yes", "No"]);
        assert!(
            now.iter()
                .all(|answer| answer.id != "1" && answer.id != "2")
        );
        assert_ne!(now[0].id, now[1].id);
    }

    #[test]
    fn whatever_may_be_a_vote_closes_a_poll_for_a_change() {
        let event = |kind: &str, content: Value| {
            json!({
                "event_id": "$one", "type": kind, "sender": "@bert:lab", "origin_server_ts": 1,
                "content": content,
            })
        };
        let refers = json!({ "rel_type": "m.reference", "event_id": "$poll" });
        let closing = |event: Value, may_end: bool| {
            let event = TimelineEvent::from_plaintext(Raw::from_json(
                serde_json::value::to_raw_value(&event).unwrap(),
            ));
            closes(&event, |by| {
                assert_eq!(by, user_id!("@bert:lab"));
                may_end
            })
        };
        // A vote, one taken back too (no answers), by both names.
        for answers in [json!(["1"]), json!([])] {
            let vote = event(
                POLL_VOTES[0],
                json!({ "m.relates_to": refers, POLL_VOTES[0]: { "answers": answers } }),
            );
            assert!(closing(vote, false));
            let vote = event(
                POLL_VOTES[1],
                json!({ "m.relates_to": refers, "m.selections": answers }),
            );
            assert!(closing(vote, false));
        }
        // One that is not written as it should be, and what cannot be read here.
        assert!(closing(
            event(POLL_VOTES[0], json!({ "m.relates_to": refers })),
            false
        ));
        let locked = json!({
            "algorithm": "m.megolm.v1.aes-sha2", "ciphertext": "AwgA", "session_id": "one",
            "m.relates_to": refers,
        });
        assert!(closing(event(ENCRYPTED, locked), false));
        // Its end, by who may end it only.
        let end = event(
            POLL_END,
            json!({
                "m.relates_to": refers, POLL_END: {}, "org.matrix.msc1767.text": "Over.",
            }),
        );
        assert!(closing(end.clone(), true));
        assert!(!closing(end, false));
        // A vote that was deleted, and something else that refers to the poll.
        let mut gone = event(POLL_VOTES[0], json!({}));
        gone["unsigned"] = json!({ "redacted_because": {
            "event_id": "$two", "type": "m.room.redaction", "sender": "@bert:lab",
            "origin_server_ts": 2, "content": { "redacts": "$one" }, "redacts": "$one",
        }});
        assert!(!closing(gone, true));
        let said = json!({ "msgtype": "m.text", "body": "See the poll", "m.relates_to": refers });
        assert!(!closing(event("m.room.message", said), true));
    }
}
