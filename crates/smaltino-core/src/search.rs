//! Finding messages by what they say.
//!
//! Where a search happens depends on the room. The homeserver can read an unencrypted
//! room, so it searches the room's whole history. Of an encrypted room it holds only what
//! it cannot read: there the search goes through the messages this device has stored,
//! which are the ones it received or loaded while signed in. A query is never handed to
//! the server for a room unless the room is known not to be encrypted. A search across
//! all rooms does both, each for the rooms that are its own.
//!
//! What is typed is read as the homeserver reads it (PostgreSQL's `websearch_to_tsquery`,
//! in Synapse and in asaroton alike), so that a search says the same on this device as it
//! does there: words that must all be said, `"a phrase"` said as it stands, `-word` that
//! must not be said, and `or` between two that will do either. Beside its words a search
//! can ask for who said it, when, and what kind of message it is ([`SearchFilter`]). In a
//! room the server searches, only what the server applies itself is offered
//! ([`App::search_abilities`]): the spec's `/search` knows who sent a message and whether
//! it has an attachment, and nothing of when or of links; a server that advertises
//! `net.oele.search_filters` (asaroton, tracker #82) takes the period, the kind and links
//! as well. The server's answers are not paged through here to filter them further: that
//! does not scale. For the encrypted rooms this device can load older
//! messages from the homeserver ([`App::search_further_back`]), so that a search here
//! reaches further.

use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
};

use futures_util::{StreamExt as _, stream};
use matrix_sdk::{
    EncryptionState, Room,
    deserialized_responses::{TimelineEvent, TimelineEventKind},
    ruma::{
        MilliSecondsSinceUnixEpoch, OwnedEventId, OwnedRoomId, OwnedUserId, RoomId, UInt,
        api::client::{
            filter::{RoomEventFilter, UrlFilter},
            search::search_events::v3::{
                Categories, Criteria, EventContext, OrderBy, Request, ResultRoomEvents, SearchKeys,
            },
        },
        events::{
            AnySyncMessageLikeEvent, AnySyncTimelineEvent, SyncMessageLikeEvent,
            room::message::{Relation, RoomMessageEventContentWithoutRelation},
        },
        html::{HtmlSanitizerMode, RemoveReplyFallback},
    },
};
use matrix_sdk_ui::html_bounds::drop_unbounded;
use serde::{Deserialize, Serialize};

use crate::{
    App, Error, Person, Result, one_line,
    previews::first_link,
    renewals,
    stickers::hidden,
    timeline::{EventBody, GALLERY_TYPES, MediaKind, describe_msgtype},
};

/// How many messages a search on this device returns at most, the latest ones.
const LOCAL_HITS: usize = 200;

/// What kind of message a search is for, beside what it says.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SearchKind {
    /// Pictures and videos.
    Pictures,
    /// Files and sound: an attachment that is not a picture or a video.
    Files,
    /// Messages with a link in them.
    Links,
    /// Any attachment: what the spec's `/search` can tell apart (`contains_url`), where
    /// the server knows no more.
    Attachments,
}

/// The extension of `/search` that takes the period, the kind of message and links
/// (asaroton tracker #82; `docs/upstream/msc-search-filters.md`).
const SEARCH_FILTERS: &str = "net.oele.search_filters";
/// The extension of `/search` in which an empty term means no condition on the words, so
/// that a filter alone can be searched for: "all the pictures here" (asaroton #83).
const SEARCH_WITHOUT_WORDS: &str = "net.oele.search_without_words";

/// What a search can ask of messages beside their words, where it is: all of it where this
/// device searches, and where the server takes the extension; else only what the spec's
/// `/search` takes. Who said it can always be asked.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SearchAbilities {
    /// Whether a period can be asked for.
    pub period: bool,
    /// The kinds of message that can be asked for.
    pub kinds: Vec<SearchKind>,
    /// Whether a search can be for a filter alone, without words: always where this device
    /// searches, and where the server says it takes that.
    pub without_words: bool,
}

/// What a search asks of a message beside its words. Nothing, by default.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchFilter {
    /// Only what these people said (Matrix IDs); anyone's when there are none.
    #[serde(default)]
    pub senders: Vec<String>,
    /// Only what was sent at this moment or later, in milliseconds since the Unix epoch.
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    #[serde(default)]
    pub after: Option<u64>,
    /// Only what was sent before this moment, in milliseconds since the Unix epoch.
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    #[serde(default)]
    pub before: Option<u64>,
    /// Only this kind of message.
    #[serde(default)]
    pub kind: Option<SearchKind>,
}

impl SearchFilter {
    /// Whether a message passes: who sent it, when, and what kind it is.
    fn passes(&self, found: &Found) -> bool {
        let at: u64 = found.timestamp.0.into();
        (self.senders.is_empty()
            || self
                .senders
                .iter()
                .any(|sender| sender.as_str() == found.sender.as_str()))
            && self.after.is_none_or(|after| at >= after)
            && self.before.is_none_or(|before| at < before)
            && match self.kind {
                None => true,
                Some(SearchKind::Links) => found.link,
                Some(kind) => holds(&found.said, kind),
            }
    }

    /// Whether it asks anything at all of a message beside its words.
    fn narrows(&self) -> bool {
        !self.senders.is_empty()
            || self.after.is_some()
            || self.before.is_some()
            || self.kind.is_some()
    }

    /// Whether it asks what only a server with the extension can do.
    fn needs_extension(&self) -> bool {
        self.after.is_some()
            || self.before.is_some()
            || matches!(
                self.kind,
                Some(SearchKind::Pictures | SearchKind::Files | SearchKind::Links)
            )
    }
}

/// Whether a message that says `said` has an attachment of the kind asked for: one of several
/// sent as one message (a gallery) will do.
fn holds(said: &EventBody, kind: SearchKind) -> bool {
    match said {
        EventBody::Media { media, .. } => match kind {
            SearchKind::Pictures => matches!(media, MediaKind::Image | MediaKind::Video),
            SearchKind::Files => matches!(media, MediaKind::File | MediaKind::Audio),
            SearchKind::Attachments => true,
            SearchKind::Links => false,
        },
        EventBody::Gallery { files, .. } => files.iter().any(|file| holds(file, kind)),
        _ => false,
    }
}

/// What a search asks of the text of a message, as the homeserver reads what is typed.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Query {
    /// What the text must say: of each, at least one of its words or phrases. In lower case.
    must: Vec<Vec<String>>,
    /// What the text must not say.
    must_not: Vec<String>,
}

impl Query {
    /// Reads what was typed: words, `"phrases"`, `-` before what must not be said, and
    /// `or` between two that will do either (in capitals or not, as the server takes it).
    /// An opening quote that is not closed runs to the end.
    pub(crate) fn read(text: &str) -> Self {
        let mut query = Query::default();
        let chars: Vec<char> = text.chars().collect();
        let mut at = 0;
        // Whether the last word was a bare "or", which joins what comes next to what went
        // before.
        let mut joining = false;
        while at < chars.len() {
            if chars[at].is_whitespace() {
                at += 1;
                continue;
            }
            let not = chars[at] == '-' && chars.get(at + 1).is_some_and(|c| !c.is_whitespace());
            if not {
                at += 1;
            }
            let (term, quoted) = if chars[at] == '"' {
                let start = at + 1;
                let end = chars[start..]
                    .iter()
                    .position(|&c| c == '"')
                    .map_or(chars.len(), |n| start + n);
                at = (end + 1).min(chars.len());
                (chars[start..end].iter().collect::<String>(), true)
            } else {
                let start = at;
                while at < chars.len() && !chars[at].is_whitespace() {
                    at += 1;
                }
                (chars[start..at].iter().collect::<String>(), false)
            };
            // As the server reads it, what stands around the letters is not part of it: of
            // "kiln," the comma, of a dash by itself all.
            let term = normal(&term)
                .trim_matches(|c: char| !c.is_alphanumeric())
                .to_owned();
            if term.is_empty() {
                continue;
            }
            if !quoted && !not && term == "or" {
                joining = !query.must.is_empty();
                continue;
            }
            if not {
                query.must_not.push(term);
            } else if joining && let Some(last) = query.must.last_mut() {
                last.push(term);
            } else {
                query.must.push(vec![term]);
            }
            joining = false;
        }
        query
    }

    /// Whether there is anything the text must say: a search for nothing finds nothing.
    pub(crate) fn is_empty(&self) -> bool {
        self.must.is_empty()
    }

    /// Whether `text` says it all, and nothing it must not.
    pub(crate) fn matches(&self, text: &str) -> bool {
        self.matches_between(&[text])
    }

    /// Whether `texts`, which say the same in more than one way, say it all between them, and
    /// none of them what it must not.
    fn matches_between(&self, texts: &[&str]) -> bool {
        let said: Vec<String> = texts.iter().map(|text| normal(text)).collect();
        let says = |term: &String| said.iter().any(|said| said.contains(term.as_str()));
        self.must.iter().all(|either| either.iter().any(says)) && !self.must_not.iter().any(says)
    }

    /// The words and phrases to mark where they are said: those it must say.
    pub(crate) fn marks(&self) -> Vec<String> {
        let mut marks: Vec<String> = Vec::new();
        for term in self.must.iter().flatten() {
            if !marks.contains(term) {
                marks.push(term.clone());
            }
        }
        marks
    }
}

/// What was typed, with the quotes that a phone's keyboard makes (“…”, „…”, «…») as the
/// plain ones that the server takes for a phrase.
fn plain_quotes(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '“' | '”' | '„' | '‟' | '«' | '»' | '″' => '"',
            c => c,
        })
        .collect()
}

/// `text` in lower case, with its words one space apart.
fn normal(text: &str) -> String {
    text.split_whitespace()
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ")
}

/// A message that a search found.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SearchHit {
    /// The room the message is in, and that room's name as far as it is known.
    pub room_id: String,
    pub room_name: String,
    pub event_id: String,
    pub sender: Person,
    /// Milliseconds since the Unix epoch.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub timestamp: u64,
    /// What the message says, in one line of plain text: as it reads now, if it was
    /// changed after it was sent.
    pub text: String,
    /// What to show of it: the whole text if it is short, else the places where it says
    /// what was searched for, each with some of the words around it, "…" where something
    /// is left out (see [`excerpt`]).
    pub excerpt: String,
}

/// What a search found, latest first.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct SearchResults {
    pub hits: Vec<SearchHit>,
    /// Whether the homeserver searched, through all the history of the rooms it can read.
    /// In a search of one room that is the whole search; otherwise this device searched,
    /// through the messages it holds.
    pub on_server: bool,
    /// For a search on the server that has more to give: what to hand to the next call.
    pub more: Option<String>,
    /// For a search on this device: how many messages it looked through.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub looked_through: u64,
    /// For a search on this device: when the oldest of those messages was sent, in
    /// milliseconds since the Unix epoch. Older ones were not looked at.
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub oldest: Option<u64>,
    /// How many rooms the homeserver searched.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub rooms_on_server: u64,
    /// How many rooms this device searched.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub rooms_here: u64,
    /// For a search on this device: whether it holds all the history of every room it
    /// searched, so that there is nothing further back to load for it.
    pub whole_history_here: bool,
    /// For a search on this device: whether it had yet to catch up with the server as it
    /// looked, as at the start of the app and while offline. What came meanwhile may be
    /// missing: [`App::caught_up`] says when to look again.
    pub behind: bool,
    /// The words and phrases to mark in what was found, in lower case: those the search
    /// asked to be said.
    pub marks: Vec<String>,
}

/// What the server's search gave.
struct OnServer {
    hits: Vec<SearchHit>,
    more: Option<String>,
}

/// A message as a search sees it.
pub(crate) struct Found {
    pub(crate) event_id: OwnedEventId,
    pub(crate) sender: OwnedUserId,
    pub(crate) timestamp: MilliSecondsSinceUnixEpoch,
    /// What it says in one line, as it is shown.
    pub(crate) text: String,
    /// All of what it says.
    pub(crate) said: EventBody,
    /// The message this one replaces the text of, if it is a correction.
    corrects: Option<OwnedEventId>,
    /// Whether it has a link in it.
    link: bool,
    /// Whether it came encrypted (and was decrypted): as far as [`found_in`] knows.
    encrypted: bool,
}

impl Found {
    /// Whether `correction` may give this message its text, as the specification has it
    /// (validity of replacement events): sent by the same person, and encrypted where this
    /// was. Anyone in the room can send a "correction" of anyone's message, and a homeserver
    /// one that is not encrypted, under anyone's name (GHSA-h97m-27fx-42rx, which the SDK's
    /// timeline fixed for itself).
    pub(crate) fn corrected_by(&self, correction: &Found) -> bool {
        correction.sender == self.sender && (correction.encrypted || !self.encrypted)
    }

    /// Whether it says what `query` asks: in the words shown of it, or in its plain text, which
    /// is all that the homeserver looks at. (Where it has formatting the two differ: only the
    /// plain text may have where a link leads, and only the words a phrase that is partly bold.)
    fn answers(&self, query: &Query) -> bool {
        match self.said.formatted() {
            // (What is hidden is in the formatting alone where its writer's app left it out of
            // the plain text, as ours does.)
            Some((plain, html)) if one_line::hides_something(html) => {
                query.matches_between(&[&self.text, plain, &one_line::words(html, ' ')])
            }
            Some((plain, _)) => query.matches_between(&[&self.text, plain]),
            None => query.matches(&self.text),
        }
    }
}

/// [`found`] of an event as this device holds it, knowing whether it came encrypted.
pub(crate) fn found_in(event: &TimelineEvent) -> Option<Found> {
    let mut found = found(&event.raw().deserialize().ok()?)?;
    found.encrypted = event.encryption_info().is_some();
    Some(found)
}

/// What a search sees of an event: something only for a message that still says something.
pub(crate) fn found(event: &AnySyncTimelineEvent) -> Option<Found> {
    let AnySyncTimelineEvent::MessageLike(AnySyncMessageLikeEvent::RoomMessage(
        SyncMessageLikeEvent::Original(message),
    )) = event
    else {
        return None;
    };
    let seen = |mut content: RoomMessageEventContentWithoutRelation| {
        // (Reading formatting without end takes the app out of its stack, or its memory.)
        drop_unbounded(&mut content.msgtype);
        content
            .msgtype
            .sanitize(HtmlSanitizerMode::Compat, RemoveReplyFallback::Yes);
        let has_link = first_link(content.msgtype.body()).is_some();
        let said = describe_msgtype(&content.msgtype, content.msgtype.body().to_owned());
        (said, has_link)
    };
    let ((said, link), corrects) = match &message.content.relates_to {
        Some(Relation::Replacement(correction)) => (
            seen(correction.new_content.clone()),
            Some(correction.event_id.clone()),
        ),
        _ => (seen(message.content.clone().into()), None),
    };
    Some(Found {
        event_id: message.event_id.clone(),
        sender: message.sender.clone(),
        timestamp: message.origin_server_ts,
        text: said.preview(),
        said,
        corrects,
        link,
        encrypted: false,
    })
}

/// The messages among `all` as they read now, latest first: a correction is not a message
/// of its own, it gives its text to the message it corrects (its latest that counts as one:
/// [`Found::corrected_by`]).
pub(crate) fn as_they_read_now(all: Vec<Found>) -> Vec<Found> {
    let mut corrections: HashMap<OwnedEventId, Vec<Found>> = HashMap::new();
    let mut messages = Vec::new();
    for found in all {
        match &found.corrects {
            Some(target) => corrections.entry(target.clone()).or_default().push(found),
            None => messages.push(found),
        }
    }
    for message in &mut messages {
        let latest = corrections
            .remove(&message.event_id)
            .into_iter()
            .flatten()
            .filter(|correction| message.corrected_by(correction))
            .max_by_key(|correction| correction.timestamp);
        if let Some(correction) = latest {
            message.text = correction.text;
            message.said = correction.said;
            message.link = correction.link;
        }
    }
    messages.sort_by_key(|message| Reverse(message.timestamp));
    messages.dedup_by(|a, b| a.event_id == b.event_id);
    messages
}

/// A message up to this long (in characters) is shown whole.
const WHOLE: usize = 160;
/// How much of the message stands before and after each place it says a word that was
/// searched for, in characters, give or take a word.
const AROUND: usize = 50;
/// How many such places are shown at most, of a long message.
const PLACES: usize = 4;

/// What to show of a message that a search found: the whole text if it is short; else the
/// places where it says one of `wanted` (in lower case), each with some of the words around
/// it, places close together as one, and "…" where something is left out. A search at the
/// server can match another form of a word; a text that holds none of them as typed begins
/// as it does.
pub(crate) fn excerpt(text: &str, wanted: &[String]) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= WHOLE {
        return text.to_owned();
    }
    // Compared one character for one, so that a place in the one is the place in the other.
    let lower: Vec<char> = chars
        .iter()
        .map(|c| c.to_lowercase().next().unwrap_or(*c))
        .collect();
    let mut places: Vec<(usize, usize)> = Vec::new();
    for word in wanted {
        let word: Vec<char> = word.chars().collect();
        if word.is_empty() || word.len() > lower.len() {
            continue;
        }
        for at in 0..=lower.len() - word.len() {
            if lower[at..at + word.len()] == word[..] {
                places.push((at, at + word.len()));
            }
        }
    }
    places.sort_unstable();
    // Each place with what stands around it, out to whole words, and as one with the next
    // where they touch.
    let mut parts: Vec<(usize, usize)> = Vec::new();
    for (start, end) in places {
        let mut from = start.saturating_sub(AROUND);
        while from > 0 && !chars[from - 1].is_whitespace() && from < start {
            from += 1;
        }
        let mut to = (end + AROUND).min(chars.len());
        while to < chars.len() && !chars[to].is_whitespace() && to > end {
            to -= 1;
        }
        match parts.last_mut() {
            Some(last) if from <= last.1 + 1 => last.1 = last.1.max(to),
            _ => parts.push((from, to)),
        }
    }
    if parts.is_empty() {
        // None of the words as typed: the beginning, up to a whole word.
        let mut to = WHOLE;
        while to > 0 && !chars[to].is_whitespace() {
            to -= 1;
        }
        let to = if to == 0 { WHOLE } else { to };
        return format!("{}…", chars[..to].iter().collect::<String>().trim_end());
    }
    let shown = parts.len().min(PLACES);
    let mut said = String::new();
    for (n, &(from, to)) in parts[..shown].iter().enumerate() {
        if n > 0 || from > 0 {
            said.push_str(if n == 0 { "…" } else { " … " });
        }
        said.push_str(chars[from..to].iter().collect::<String>().trim());
    }
    if parts[shown - 1].1 < chars.len() {
        said.push('…');
    }
    said
}

/// What this device found in one room.
struct Here {
    /// Latest first, [`LOCAL_HITS`] at most.
    hits: Vec<SearchHit>,
    looked_through: u64,
    oldest: Option<u64>,
    /// Whether this device holds the room's history back to its start.
    whole: bool,
}

/// How many more events a search further back loads of one room, and of each room when it
/// is for all of them.
const FURTHER_IN_ONE: usize = 1000;
const FURTHER_IN_EACH: usize = 200;
/// How many events the homeserver is asked for at a time, loading further back.
const FURTHER_BATCH: u16 = 100;
/// How many rooms load further back at the same time.
const FURTHER_AT_ONCE: usize = 4;
/// How many messages the server is asked for at a time.
const SERVER_PAGE: u32 = 50;

impl App {
    /// Finds the messages of a room that say `text` (see [`Query::read`]) and pass
    /// `filter`. `more` is what an earlier answer gave for the rest of its results.
    ///
    /// The homeserver searches an unencrypted room, through all of its history. An
    /// encrypted room is searched here, through the messages this device holds, and so
    /// is a room that is not known for certain to be unencrypted.
    pub async fn search_room(
        &self,
        room_id: &str,
        text: &str,
        filter: &SearchFilter,
        more: Option<&str>,
    ) -> Result<SearchResults> {
        let room = self.room(room_id)?;
        let text = &plain_quotes(text);
        let query = Query::read(text);
        // Without words, a filter alone is searched for; with neither, nothing.
        if query.is_empty() && !filter.narrows() {
            return Ok(SearchResults::default());
        }
        let marks = query.marks();
        if server_can_read(&room).await {
            let there = self
                .search_on_server(&[room], text, &query, filter, more)
                .await?;
            Ok(SearchResults {
                hits: there.hits,
                on_server: true,
                more: there.more,
                rooms_on_server: 1,
                marks,
                ..SearchResults::default()
            })
        } else {
            // (As it was before looking: what comes while it looks may be missed.)
            let behind = self.is_behind();
            let here = self.search_here(&room, &query, filter).await?;
            Ok(SearchResults {
                behind,
                hits: here.hits,
                looked_through: here.looked_through,
                oldest: here.oldest,
                rooms_here: 1,
                whole_history_here: here.whole,
                marks,
                ..SearchResults::default()
            })
        }
    }

    /// Finds the messages that say `text` and pass `filter`, in all the rooms this account
    /// is in: by the same rule as [`Self::search_room`], room by room. The homeserver is
    /// asked once, about the rooms it can read and no others; this device goes through
    /// what it holds of the rest. `more` is what an earlier answer gave for the rest of the
    /// server's results; the device gives all of its own with the first answer.
    pub async fn search_all(
        &self,
        text: &str,
        filter: &SearchFilter,
        more: Option<&str>,
    ) -> Result<SearchResults> {
        // Parental control: not while it holds.
        self.parental.check()?;
        let text = &plain_quotes(text);
        let query = Query::read(text);
        if query.is_empty() && !filter.narrows() {
            return Ok(SearchResults::default());
        }
        let (readable, sealed) = self.rooms_by_who_searches().await;
        let mut results = SearchResults {
            on_server: !readable.is_empty(),
            rooms_on_server: readable.len() as u64,
            rooms_here: sealed.len() as u64,
            whole_history_here: true,
            behind: !sealed.is_empty() && self.is_behind(),
            marks: query.marks(),
            ..SearchResults::default()
        };
        if more.is_none() {
            for room in &sealed {
                let here = self.search_here(room, &query, filter).await?;
                results.hits.extend(here.hits);
                results.looked_through += here.looked_through;
                results.oldest = match (results.oldest, here.oldest) {
                    (Some(a), Some(b)) => Some(a.min(b)),
                    (a, b) => a.or(b),
                };
                results.whole_history_here &= here.whole;
            }
            results.hits.sort_by_key(|hit| Reverse(hit.timestamp));
            results.hits.truncate(LOCAL_HITS);
        }
        // Without a room it may read there is nothing to ask the server, and nothing to tell it.
        if !readable.is_empty() {
            let there = self
                .search_on_server(&readable, text, &query, filter, more)
                .await?;
            results.hits.extend(there.hits);
            results.more = there.more;
            results.hits.sort_by_key(|hit| Reverse(hit.timestamp));
        }
        Ok(results)
    }

    /// Loads older messages from the homeserver into this device's store, so that a search
    /// here reaches further back: of the room `room_id`, or with none of every room that
    /// this device searches itself. A room the server can read is left alone (the server
    /// searches all of it), and so is one whose start this device already holds. Each room
    /// gets a good many more messages at a time, until it reaches its start.
    pub async fn search_further_back(&self, room_id: Option<&str>) -> Result<()> {
        let (rooms, each) = if let Some(room_id) = room_id {
            let room = self.room(room_id)?;
            if server_can_read(&room).await {
                return Ok(());
            }
            (vec![room], FURTHER_IN_ONE)
        } else {
            self.parental.check()?;
            (self.rooms_by_who_searches().await.1, FURTHER_IN_EACH)
        };
        let reached: Vec<Result<Option<OwnedRoomId>>> = stream::iter(rooms)
            .map(|room| async move {
                Ok(self
                    .load_further_back(&room, each)
                    .await?
                    .then(|| room.room_id().to_owned()))
            })
            .buffer_unordered(FURTHER_AT_ONCE)
            .collect()
            .await;
        for room in reached {
            if let Some(room) = room? {
                self.searched_to_start
                    .lock()
                    .expect("not poisoned")
                    .insert(room);
            }
        }
        Ok(())
    }

    /// Loads about `events` more of the oldest events of `room` than this device holds;
    /// says whether the room's start was reached. The event cache goes through what it has
    /// stored first, before it asks the homeserver, so what counts is what was not stored.
    async fn load_further_back(&self, room: &Room, events: usize) -> Result<bool> {
        if self.holds_start_of(room) {
            return Ok(true);
        }
        let held: HashSet<OwnedEventId> = stored_events(&self.client, room.room_id())
            .await?
            .iter()
            .filter_map(|event| event.event_id().map(ToOwned::to_owned))
            .collect();
        let (cache, _handles) = crate::rooms::event_cache(room)
            .await
            .map_err(|e| Error::Search(e.to_string()))?;
        let pagination = cache.pagination();
        // Every round brings at least one event from the store, or a batch from the server:
        // the store is gone through before this many rounds, and then some for the server.
        let rounds = held.len() + events / usize::from(FURTHER_BATCH) + 10;
        let mut new = 0;
        for _ in 0..rounds {
            let outcome = pagination
                .run_backwards_once(FURTHER_BATCH)
                .await
                .map_err(|e| Error::Search(e.to_string()))?;
            new += outcome
                .events
                .iter()
                .filter(|event| event.event_id().is_some_and(|id| !held.contains(id)))
                .count();
            if outcome.reached_start {
                return Ok(true);
            }
            if new >= events {
                break;
            }
        }
        Ok(false)
    }

    /// Whether this device holds `room` back to its start, without a gap: it loaded it
    /// that far while it searched further back. (Holding the event that made the room says
    /// nothing of what lies between it and now.)
    fn holds_start_of(&self, room: &Room) -> bool {
        self.searched_to_start
            .lock()
            .expect("not poisoned")
            .contains(room.room_id())
    }

    /// The rooms of the account, as the homeserver searches them (it can read them) and as
    /// this device does.
    async fn rooms_by_who_searches(&self) -> (Vec<Room>, Vec<Room>) {
        let (mut readable, mut sealed) = (Vec::new(), Vec::new());
        for room in self.client.joined_rooms() {
            if hidden(&room) {
                continue;
            }
            if server_can_read(&room).await {
                readable.push(room);
            } else {
                sealed.push(room);
            }
        }
        (readable, sealed)
    }

    /// What a search can ask beside its words in the room `room_id`, or with none in all
    /// rooms: see [`SearchAbilities`].
    pub async fn search_abilities(&self, room_id: Option<&str>) -> Result<SearchAbilities> {
        let server_searches = match room_id {
            Some(room_id) => server_can_read(&self.room(room_id)?).await,
            None => !self.rooms_by_who_searches().await.0.is_empty(),
        };
        if !server_searches {
            return Ok(SearchAbilities {
                period: true,
                kinds: vec![SearchKind::Pictures, SearchKind::Files, SearchKind::Links],
                without_words: true,
            });
        }
        let without_words = self.server_takes(SEARCH_WITHOUT_WORDS).await;
        Ok(if self.server_takes(SEARCH_FILTERS).await {
            SearchAbilities {
                period: true,
                kinds: vec![SearchKind::Pictures, SearchKind::Files, SearchKind::Links],
                without_words,
            }
        } else {
            SearchAbilities {
                period: false,
                kinds: vec![SearchKind::Attachments],
                without_words,
            }
        })
    }

    /// Whether the homeserver takes the unstable feature `flag` (one of the search's
    /// extensions): it says so among its unstable features. Not knowing is no. The SDK
    /// keeps the server's answer for a day; when that says no, the server is asked again,
    /// once while the app runs, so that a server that has just learned it is believed after
    /// a reload rather than a day later.
    async fn server_takes(&self, flag: &str) -> bool {
        let takes = |features: &std::collections::BTreeSet<matrix_sdk::ruma::api::FeatureFlag>| {
            features.contains(&matrix_sdk::ruma::api::FeatureFlag::from(flag))
        };
        if self
            .client
            .unstable_features()
            .await
            .is_ok_and(|f| takes(&f))
        {
            return true;
        }
        if self
            .versions_asked_again
            .swap(true, std::sync::atomic::Ordering::Relaxed)
        {
            return false;
        }
        if self.client.reset_supported_versions().await.is_err() {
            return false;
        }
        self.client
            .unstable_features()
            .await
            .is_ok_and(|f| takes(&f))
    }

    /// Asks the homeserver for the messages in `rooms` that say `text` and pass `filter`,
    /// latest first, and for what to hand it for more. The server applies all of the
    /// filter: who said it and whether it has an attachment as the spec has it, the rest
    /// through the extension, which only a server that says it takes it is asked for.
    async fn search_on_server(
        &self,
        rooms: &[Room],
        text: &str,
        query: &Query,
        filter: &SearchFilter,
        more: Option<&str>,
    ) -> Result<OnServer> {
        let mut told = RoomEventFilter::default();
        told.rooms = Some(rooms.iter().map(|room| room.room_id().to_owned()).collect());
        if !filter.senders.is_empty() {
            told.senders = Some(
                filter
                    .senders
                    .iter()
                    .map(|sender| {
                        OwnedUserId::try_from(sender.as_str()).map_err(|_| {
                            Error::Search(crate::words::t_with(
                                "not a Matrix ID: {id}",
                                &[("id", sender)],
                            ))
                        })
                    })
                    .collect::<Result<_>>()?,
            );
        }
        if filter.kind == Some(SearchKind::Attachments) {
            told.url_filter = Some(UrlFilter::EventsWithUrl);
        }
        told.limit = Some(UInt::from(SERVER_PAGE));
        // No messages from around each find: none is shown, and asaroton sends five before
        // and five after each unless told otherwise (tracker #81).
        let mut around = EventContext::default();
        around.before_limit = UInt::MIN;
        around.after_limit = UInt::MIN;
        let mut criteria = Criteria::new(text.to_owned());
        criteria.filter = told;
        criteria.order_by = Some(OrderBy::Recent);
        criteria.keys = Some(vec![SearchKeys::ContentBody]);
        criteria.event_context = around;
        if query.is_empty() && !self.server_takes(SEARCH_WITHOUT_WORDS).await {
            return Err(Error::Search(crate::words::t(
                "the server cannot search without words",
            )));
        }
        let answer = if filter.needs_extension() {
            if !self.server_takes(SEARCH_FILTERS).await {
                return Err(Error::Search(crate::words::t(
                    "the server cannot search by period, kind of message or link",
                )));
            }
            self.search_with_extension(criteria, filter, more).await?
        } else {
            let mut categories = Categories::new();
            categories.room_events = Some(criteria);
            let mut request = Request::new(categories);
            request.next_batch = more.map(ToOwned::to_owned);
            self.client
                .send(request)
                .await?
                .search_categories
                .room_events
        };

        let marks = query.marks();
        let mut hits: Vec<SearchHit> = Vec::new();
        for event in answer
            .results
            .into_iter()
            .filter_map(|result| result.result?.deserialize().ok())
        {
            // Only what was asked about: a room that was not in the filter has no
            // business in the answer.
            let Some(room) = rooms.iter().find(|room| room.room_id() == event.room_id()) else {
                continue;
            };
            let Some(found) = found(&AnySyncTimelineEvent::from(event)) else {
                continue;
            };
            // What the server was told it applies. A server that does not (asaroton's
            // contains_url, #81) gets no message past it that the user filtered out; it is
            // not asked for more in its place.
            if !filter.passes(&found) {
                continue;
            }
            // A correction that matched stands for the message it corrects, under that
            // message's ID: that is the one to show and to go to.
            let event_id = found.corrects.unwrap_or(found.event_id);
            if hits.iter().any(|hit| hit.event_id == event_id.as_str()) {
                continue;
            }
            hits.push(SearchHit {
                room_id: room.room_id().to_string(),
                room_name: name_of(room),
                event_id: event_id.to_string(),
                sender: Person::in_room(room, &found.sender).await,
                timestamp: found.timestamp.0.into(),
                excerpt: excerpt(&found.text, &marks),
                text: found.text,
            });
        }
        Ok(OnServer {
            hits,
            more: answer.next_batch,
        })
    }

    /// `/search` with the extension's fields in its filter, which Ruma's request has no
    /// room for: the same request as JSON, with them added. Sent with the session's access
    /// token, and once more if the server refuses it: after a renewal, or with the tokens a
    /// renewal gave while it was on its way (`renewals::renewed_since`).
    async fn search_with_extension(
        &self,
        criteria: Criteria,
        filter: &SearchFilter,
        more: Option<&str>,
    ) -> Result<ResultRoomEvents> {
        let failed = |e: &dyn std::fmt::Display| Error::Search(e.to_string());
        let mut criteria = serde_json::to_value(&criteria).map_err(|e| failed(&e))?;
        let told = criteria
            .get_mut("filter")
            .and_then(serde_json::Value::as_object_mut)
            .ok_or_else(|| Error::Search(crate::words::t("the search had no filter")))?;
        if let Some(after) = filter.after {
            told.insert("net.oele.after".to_owned(), after.into());
        }
        if let Some(before) = filter.before {
            told.insert("net.oele.before".to_owned(), before.into());
        }
        match filter.kind {
            // (Of several files sent as one message the server does not say what they are: that is
            // looked at here, in what it gives.)
            Some(SearchKind::Pictures) => {
                told.insert(
                    "net.oele.msgtypes".to_owned(),
                    serde_json::json!(["m.image", "m.video", GALLERY_TYPES[0], GALLERY_TYPES[1]]),
                );
            }
            Some(SearchKind::Files) => {
                told.insert(
                    "net.oele.msgtypes".to_owned(),
                    serde_json::json!(["m.file", "m.audio", GALLERY_TYPES[0], GALLERY_TYPES[1]]),
                );
            }
            Some(SearchKind::Links) => {
                told.insert("net.oele.contains_link".to_owned(), true.into());
            }
            Some(SearchKind::Attachments) | None => {}
        }
        let body = serde_json::json!({ "search_categories": { "room_events": criteria } });
        let mut url = self
            .client
            .homeserver()
            .join("_matrix/client/v3/search")
            .map_err(|e| failed(&e))?;
        if let Some(more) = more {
            url.query_pairs_mut().append_pair("next_batch", more);
        }
        let mut refreshed = false;
        loop {
            let token = self
                .client
                .access_token()
                .ok_or_else(|| Error::Search(crate::words::t("not signed in")))?;
            let response = self
                .client
                .http_client()
                .raw()
                .post(url.clone())
                .bearer_auth(&token)
                .header("content-type", "application/json")
                .body(body.to_string())
                .send()
                .await
                .map_err(|e| failed(&e))?;
            let status = response.status();
            let bytes = response.bytes().await.map_err(|e| failed(&e))?;
            let answer: serde_json::Value = serde_json::from_slice(&bytes).unwrap_or_default();
            if status.is_success() {
                let events = answer
                    .get("search_categories")
                    .and_then(|categories| categories.get("room_events"))
                    .cloned()
                    .unwrap_or_default();
                return serde_json::from_value(events).map_err(|e| failed(&e));
            }
            if status.as_u16() == 401 && !refreshed {
                refreshed = true;
                if renewals::renewed_since(&self.client, &token).await {
                    continue;
                }
            }
            let said = answer
                .get("error")
                .and_then(serde_json::Value::as_str)
                .map_or_else(|| crate::words::t("the search failed"), ToOwned::to_owned);
            return Err(Error::Search(format!("{status}: {said}")));
        }
    }

    /// Goes through the messages of `room` that this device holds, for those that say what
    /// `query` asks and pass `filter`.
    async fn search_here(&self, room: &Room, query: &Query, filter: &SearchFilter) -> Result<Here> {
        let events = stored_events(&self.client, room.room_id()).await?;
        let whole = self.holds_start_of(room);
        let messages = as_they_read_now(readable_messages(&events));
        let marks = query.marks();
        let mut hits = Vec::new();
        for message in &messages {
            if hits.len() < LOCAL_HITS && filter.passes(message) && message.answers(query) {
                hits.push(SearchHit {
                    room_id: room.room_id().to_string(),
                    room_name: name_of(room),
                    event_id: message.event_id.to_string(),
                    sender: Person::in_room(room, &message.sender).await,
                    timestamp: message.timestamp.0.into(),
                    excerpt: excerpt(&message.text, &marks),
                    text: message.text.clone(),
                });
            }
        }
        Ok(Here {
            hits,
            looked_through: messages.len() as u64,
            oldest: messages.last().map(|oldest| oldest.timestamp.0.into()),
            whole,
        })
    }
}

/// The room's name as the room list has it: what the SDK has worked out, or nothing yet.
fn name_of(room: &Room) -> String {
    room.cached_display_name()
        .map_or_default(|name| name.to_string())
}

/// Whether the homeserver can read the room's messages: only if the room is known not to
/// be encrypted. What this device does not know it asks the server, which is a question
/// about the room's state and says nothing of what is searched for.
pub(crate) async fn server_can_read(room: &Room) -> bool {
    matches!(
        room.latest_encryption_state().await,
        Ok(EncryptionState::NotEncrypted)
    )
}

/// Every event of a room that this device has stored, in no particular order.
pub(crate) async fn stored_events(
    client: &matrix_sdk::Client,
    room_id: &RoomId,
) -> Result<Vec<TimelineEvent>> {
    use matrix_sdk::cross_process_lock::MappedCrossProcessLockState::{Clean, Dirty};
    let store = match client.event_cache_store().lock().await {
        Ok(Clean(store) | Dirty(store)) => store,
        Err(e) => return Err(Error::Search(e.to_string())),
    };
    store
        .get_room_events(room_id, None, None)
        .await
        .map_err(|e| Error::Search(e.to_string()))
}

/// The messages among `events` that can be read, corrections among them.
pub(crate) fn readable_messages(events: &[TimelineEvent]) -> Vec<Found> {
    events
        .iter()
        // One that could not be decrypted says nothing to search in.
        .filter(|event| !matches!(event.kind, TimelineEventKind::UnableToDecrypt { .. }))
        .filter_map(found_in)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{
        EventBody, Found, MilliSecondsSinceUnixEpoch, Query, SearchFilter, SearchKind, UInt,
        as_they_read_now, excerpt, found,
    };

    #[test]
    fn every_word_in_any_order_and_capitals_or_not() {
        let query = Query::read("friday KILN");
        assert!(query.matches("The kiln is free on Friday"));
        assert!(!query.matches("The kiln is free"));
        assert_eq!(query.marks(), ["friday", "kiln"]);
    }

    #[test]
    fn a_phrase_is_said_as_it_stands() {
        let query = Query::read("\"kiln is  free\"");
        assert!(query.matches("The Kiln is\nfree on Friday"));
        assert!(!query.matches("Free is the kiln"));
        assert_eq!(query.marks(), ["kiln is free"]);
        // A quote that is not closed runs to the end.
        assert!(Query::read("glaze \"is free").matches("the glaze is free"));
        // A phone's quotes are quotes too.
        assert_eq!(
            Query::read(&super::plain_quotes("“kiln is free”")).marks(),
            ["kiln is free"]
        );
    }

    #[test]
    fn what_has_a_minus_must_not_be_said() {
        let query = Query::read("kiln -friday -\"on monday\"");
        assert!(query.matches("The kiln is free"));
        assert!(!query.matches("The kiln is free on Friday"));
        assert!(!query.matches("The kiln is free on Monday"));
        assert_eq!(query.marks(), ["kiln"]);
        // A minus by itself is nothing; and a search for only what must not be said
        // is a search for nothing.
        assert!(Query::read("kiln - free").matches("kiln free"));
        assert!(Query::read("kiln, (free)").matches("the kiln is free."));
        assert!(Query::read("-kiln").is_empty());
    }

    #[test]
    fn or_will_do_either() {
        let query = Query::read("kiln cobalt OR manganese");
        assert!(query.matches("the kiln and the cobalt"));
        assert!(query.matches("the kiln and the manganese"));
        assert!(!query.matches("the cobalt and the manganese"));
        assert_eq!(query.marks(), ["kiln", "cobalt", "manganese"]);
        // At the start or the end it joins nothing, and in quotes it is a word.
        assert_eq!(Query::read("or kiln or"), Query::read("kiln"));
        assert!(!Query::read("\"or\" kiln").matches("kiln"));
    }

    #[test]
    fn nothing_typed_is_nothing_searched() {
        assert!(Query::read("   ").is_empty());
        assert!(Query::read("\"\"").is_empty());
    }

    fn wanted(words: &[&str]) -> Vec<String> {
        words.iter().map(|w| (*w).to_owned()).collect()
    }

    /// Some words, `n` of them, none of which is searched for.
    fn filler(n: usize) -> String {
        vec!["glaze"; n].join(" ")
    }

    #[test]
    fn a_short_message_is_shown_whole() {
        assert_eq!(
            excerpt("The kiln is free", &wanted(&["kiln"])),
            "The kiln is free"
        );
    }

    #[test]
    fn a_long_message_is_shown_where_it_says_it() {
        let text = format!("{} The Kiln is free on Friday", filler(60));
        let shown = excerpt(&text, &wanted(&["kiln"]));
        assert!(shown.starts_with('…'), "{shown}");
        assert!(shown.contains("The Kiln is free on Friday"), "{shown}");
        assert!(shown.chars().count() < 140, "{shown}");
        // Whole words only, at either end.
        assert!(
            shown.trim_start_matches('…').starts_with("glaze"),
            "{shown}"
        );
    }

    #[test]
    fn places_far_apart_are_shown_each_with_what_is_between_left_out() {
        let text = format!(
            "The cobalt came {} and the kiln {} cobalt again at the end",
            filler(40),
            filler(40)
        );
        let shown = excerpt(&text, &wanted(&["cobalt", "kiln"]));
        assert!(shown.starts_with("The cobalt came"), "{shown}");
        assert!(shown.contains(" … "), "{shown}");
        assert!(shown.contains("the kiln"), "{shown}");
        assert!(shown.ends_with("at the end"), "{shown}");
        assert_eq!(shown.matches(" … ").count(), 2, "{shown}");
    }

    #[test]
    fn places_close_together_are_one() {
        let text = format!("{} kiln and cobalt {}", filler(40), filler(40));
        let shown = excerpt(&text, &wanted(&["kiln", "cobalt"]));
        assert!(!shown.contains(" … "), "{shown}");
        assert!(shown.starts_with('…') && shown.ends_with('…'), "{shown}");
    }

    #[test]
    fn a_text_without_the_words_as_typed_begins_as_it_does() {
        // (The server can find "languages" for "language", and so on.)
        let text = format!("Languages {}", filler(60));
        let shown = excerpt(&text, &wanted(&["tongue"]));
        assert!(shown.starts_with("Languages glaze"), "{shown}");
        assert!(shown.ends_with('…'), "{shown}");
        assert!(shown.chars().count() <= 161, "{shown}");
    }

    #[test]
    fn letters_of_more_than_one_byte_are_no_trouble() {
        let text = format!("{} café crème brûlée {}", "é".repeat(200), filler(40));
        let shown = excerpt(&text, &wanted(&["crème"]));
        assert!(shown.contains("café crème brûlée"), "{shown}");
    }

    fn message(id: &str, sender: &str, at: u64, text: &str, corrects: Option<&str>) -> Found {
        Found {
            event_id: id.try_into().unwrap(),
            sender: sender.try_into().unwrap(),
            timestamp: MilliSecondsSinceUnixEpoch(UInt::new(at).unwrap()),
            text: text.to_owned(),
            said: EventBody::Text {
                text: text.to_owned(),
                html: None,
            },
            corrects: corrects.map(|id| id.try_into().unwrap()),
            link: false,
            encrypted: false,
        }
    }

    fn sealed(found: Found) -> Found {
        Found {
            encrypted: true,
            ..found
        }
    }

    /// One whose formatting is without end is found by its plain text (reading it ran the app
    /// out of its stack, or of its memory).
    #[test]
    fn a_message_formatted_without_end_is_found_by_its_plain_text() {
        let words = crate::timeline::formatted_without_end(|event| found(event).unwrap().text);
        assert_eq!(words, ["a deep kiln"; 4]);
    }

    /// Several files sent as one message are found by the kind of each of them, as they are
    /// after a correction; one that cannot be read is of no kind.
    #[test]
    fn a_gallery_is_found_by_the_kinds_of_its_files() {
        let sent = |content: serde_json::Value| {
            let event = serde_json::json!({
                "type": "m.room.message", "sender": "@hana:example.org", "event_id": "$kiln",
                "origin_server_ts": 1, "content": content,
            });
            found(&serde_json::from_value(event).unwrap()).unwrap()
        };
        let file = |kind: &str| serde_json::json!({ "itemtype": kind, "body": "kiln", "url": "mxc://example.org/a" });
        let gallery = |files: &[serde_json::Value]| {
            serde_json::json!({
                "msgtype": "dm.filament.gallery", "body": "the kiln", "itemtypes": files,
            })
        };
        let of_kinds = |found: &Found| {
            [
                SearchKind::Pictures,
                SearchKind::Files,
                SearchKind::Attachments,
            ]
            .map(|kind| {
                let filter = SearchFilter {
                    kind: Some(kind),
                    ..SearchFilter::default()
                };
                filter.passes(found)
            })
        };
        let unread = serde_json::json!({ "itemtype": "m.file", "body": "gone.pdf" });
        for (files, kinds) in [
            (vec![file("m.image"), file("m.audio")], [true, true, true]),
            (vec![unread, file("m.video")], [true, false, true]),
            (vec![file("m.file")], [false, true, true]),
            (vec![], [false, false, false]),
        ] {
            assert_eq!(of_kinds(&sent(gallery(&files))), kinds, "{files:?}");
        }
        let alone = |kind: &str| {
            sent(serde_json::json!({
                "msgtype": kind, "body": "kiln", "url": "mxc://example.org/a",
            }))
        };
        assert_eq!(of_kinds(&alone("m.image")), [true, false, true]);
        assert_eq!(of_kinds(&alone("m.audio")), [false, true, true]);
        let correction = Found {
            event_id: "$new".try_into().unwrap(),
            corrects: Some("$kiln".try_into().unwrap()),
            ..sent(gallery(&[file("m.file")]))
        };
        let now = as_they_read_now(vec![sent(gallery(&[file("m.image")])), correction]);
        assert_eq!(of_kinds(&now[0]), [false, true, true]);
    }

    /// A formatted message is found by the words it shows, a phrase that is partly bold
    /// too, and by its plain text, as the server finds it: by where a link leads. What is shown
    /// of it are its words, in which what was searched for is marked where it is said.
    #[test]
    fn a_formatted_message_is_found_by_its_words_and_by_its_text() {
        let event = |content: serde_json::Value| {
            let event = serde_json::json!({
                "type": "m.room.message", "sender": "@hana:example.org", "event_id": "$kiln",
                "origin_server_ts": 1, "content": content,
            });
            found(&serde_json::from_value(event).unwrap()).unwrap()
        };
        let content = |body: &str, html: &str| {
            serde_json::json!({
                "msgtype": "m.text", "body": body,
                "format": "org.matrix.custom.html", "formatted_body": html,
            })
        };
        let kiln = event(content(
            "the **blue** kiln, see [the list](https://example.org/firings)",
            "the <strong>blue</strong> kiln, see <a href=\"https://example.org/firings\">the list</a>",
        ));
        assert_eq!(kiln.text, "the blue kiln, see the list");
        for (typed, finds) in [
            ("\"blue kiln\" list", true),
            ("example.org/firings", true),
            ("blue firings", true),
            ("green", false),
            ("blue -firings", false),
            ("firings -\"blue kiln\"", false),
        ] {
            assert_eq!(kiln.answers(&Query::read(typed)), finds, "{typed}");
        }
        let marks = Query::read("\"blue kiln\"").marks();
        assert!(excerpt(&kiln.text, &marks).contains(&marks[0]));
        // What a spoiler hides is found by who knows it, and not shown to them either.
        let hidden = event(content(
            "it was the cat",
            "it was <span data-mx-spoiler>the cat</span>",
        ));
        assert!(hidden.answers(&Query::read("cat")));
        assert_eq!(hidden.text, "Message with a spoiler");
        // Also where the plain text goes without it, as ours does.
        let hidden = event(content(
            "it was [Spoiler]",
            "it was <span data-mx-spoiler>the cat</span>",
        ));
        assert!(hidden.answers(&Query::read("\"the cat\"")));
        assert_eq!(hidden.text, "Message with a spoiler");
        // A correction brings both.
        let correction = Found {
            corrects: Some("$kiln".try_into().unwrap()),
            event_id: "$new".try_into().unwrap(),
            ..event(content("a *red* kiln", "a <em>red</em> kiln"))
        };
        let now = as_they_read_now(vec![kiln, correction]);
        assert_eq!(now.len(), 1);
        assert_eq!(now[0].text, "a red kiln");
        assert!(now[0].answers(&Query::read("\"red kiln\"")));
        assert!(!now[0].answers(&Query::read("firings")));
    }

    /// A correction counts only as the specification has it: by whoever sent the message.
    /// Anyone else's "correction" of it, which any member of the room can send, left the
    /// search showing the message with their words under the sender's name.
    #[test]
    fn a_message_reads_as_its_sender_corrected_it_and_as_no_one_else() {
        let read = as_they_read_now(vec![
            message("$kiln", "@hana:example.org", 1, "the kiln is free", None),
            message(
                "$own",
                "@hana:example.org",
                2,
                "the kiln is free on friday",
                Some("$kiln"),
            ),
            message(
                "$other",
                "@mallory:example.org",
                3,
                "the kiln is broken",
                Some("$kiln"),
            ),
        ]);
        assert_eq!(read.len(), 1);
        assert_eq!(read[0].sender.as_str(), "@hana:example.org");
        assert_eq!(read[0].text, "the kiln is free on friday");
    }

    /// Nor does a correction that is not encrypted count for an encrypted message: the
    /// homeserver can send one under anyone's name (GHSA-h97m-27fx-42rx).
    #[test]
    fn an_encrypted_message_is_corrected_only_encrypted() {
        let read = as_they_read_now(vec![
            sealed(message(
                "$kiln",
                "@hana:example.org",
                1,
                "the kiln is free",
                None,
            )),
            sealed(message(
                "$own",
                "@hana:example.org",
                2,
                "free on friday",
                Some("$kiln"),
            )),
            message(
                "$forged",
                "@hana:example.org",
                3,
                "the kiln is broken",
                Some("$kiln"),
            ),
        ]);
        assert_eq!(read[0].text, "free on friday");
        // A message that was not encrypted may be corrected by one that is.
        let read = as_they_read_now(vec![
            message("$kiln", "@hana:example.org", 1, "the kiln is free", None),
            sealed(message(
                "$own",
                "@hana:example.org",
                2,
                "free on friday",
                Some("$kiln"),
            )),
        ]);
        assert_eq!(read[0].text, "free on friday");
    }
}
