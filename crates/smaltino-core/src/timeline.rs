use std::{
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
    fmt::Write as _,
    sync::{
        Arc, Mutex, PoisonError, Weak,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use futures_util::StreamExt;
use matrix_sdk::{
    EncryptionState, Room, RoomMemberships,
    attachment::{
        AttachmentInfo, BaseAudioInfo, BaseFileInfo, BaseImageInfo, BaseVideoInfo,
        Thumbnail as SdkThumbnail,
    },
    room::edit::{EditError, EditedContent},
    ruma::{
        EventId, OwnedEventId, OwnedRoomId, OwnedTransactionId, OwnedUserId, RoomId, UInt, UserId,
        api::client::config::get_room_account_data,
        events::AnyMessageLikeEventContent,
        events::Mentions,
        events::RoomAccountDataEventType,
        events::fully_read::FullyReadEventContent,
        events::poll::{
            start::PollKind, unstable_end::UnstablePollEndEventContent,
            unstable_response::UnstablePollResponseEventContent,
            unstable_start::UnstablePollStartEventContent,
        },
        events::room::{
            ImageInfo, MediaSource,
            message::{
                EmoteMessageEventContent, FormattedBody, MessageFormat, MessageType,
                RoomMessageEventContent, RoomMessageEventContentWithoutRelation,
                TextMessageEventContent,
            },
        },
        events::sticker::StickerEventContent,
        events::{StateEventContentChange, StateEventType},
        html::{
            Attribute, Html, ListBehavior, LocalName, Namespace, NodeRef, PropertiesNames,
            QualName, SanitizerConfig,
        },
    },
    send_queue::{RoomSendQueueUpdate, SendQueueUpdate},
    timeout::timeout,
};
use matrix_sdk_ui::{
    eyeball_im::{Vector, VectorDiff},
    timeline::{
        AttachmentConfig, AttachmentSource, EventSendState, EventTimelineItem, InReplyToDetails,
        MembershipChange, Message, MsgLikeContent, MsgLikeKind, Profile, RoomExt, Timeline,
        TimelineDetails, TimelineEventFocusThreadMode, TimelineEventShieldState,
        TimelineEventShieldStateCode, TimelineFocus, TimelineItem as SdkItem, TimelineItemContent,
        TimelineItemKind, VirtualTimelineItem, default_event_filter,
    },
};
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast::error::RecvError;

use crate::{
    App, Callback, Error, Person, Result, Subscription,
    call_items::{CallChanges, CallItems, CallStanding},
    clock::{self, Clock, Dated},
    forwarding::Queued,
    forwards::{ForwardedFrom, Origins},
    ignored::Ignored,
    marks::Opened,
    one_line,
    pause::{Pausing, cut_off_by_a_pause},
    rooms::settle,
    stickers::{EMOTICON, PackImage, Packs},
    timeline_change::{Delivery, Resend, Sink, TimelineChange},
    turns::Turn,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(rename_all = "snake_case")]
pub enum MediaKind {
    Image,
    Video,
    Audio,
    File,
}

impl MediaKind {
    fn label(self) -> &'static str {
        match self {
            Self::Image => "image",
            Self::Video => "video",
            Self::Audio => "audio",
            Self::File => "file",
        }
    }
}

/// One answer of a poll.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PollAnswer {
    /// What to vote for it with.
    pub id: String,
    pub text: String,
    /// The Matrix IDs of those who chose it.
    pub voters: Vec<String>,
}

/// What an event says, reduced to what an interface needs to draw it.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EventBody {
    /// `html` is the same message with its formatting, when it has any: HTML that is safe
    /// to put on a page as it is. It holds only the elements and attributes the Matrix
    /// specification allows, without pictures, scripts or styles; links go to `http(s)`,
    /// `mailto`, `ftp` or `magnet` addresses and say nothing about where to open.
    Text {
        text: String,
        html: Option<String>,
    },
    Emote {
        text: String,
        html: Option<String>,
    },
    Notice {
        text: String,
        html: Option<String>,
    },
    /// An attachment. `source` and `thumbnail` are handles for [`App::media`].
    Media {
        media: MediaKind,
        /// The caption, or empty.
        text: String,
        /// The caption with its formatting, when it has any (mentions among it), as `html`
        /// is for a text.
        html: Option<String>,
        filename: String,
        source: String,
        /// A smaller version, when the sender made one.
        thumbnail: Option<String>,
        mime: Option<String>,
        /// In bytes.
        #[cfg_attr(feature = "ts", ts(type = "number | null"))]
        size: Option<u64>,
        /// In pixels, for pictures and videos whose sender said so.
        width: Option<u32>,
        height: Option<u32>,
        /// How long it plays, in milliseconds, for sound and videos whose sender said so.
        #[cfg_attr(feature = "ts", ts(type = "number | null"))]
        duration: Option<u64>,
        /// Sound recorded as a message for this conversation, rather than a file.
        voice: bool,
        /// Loudness over time of a voice message, 0 to 1024, as the sender measured it;
        /// empty when not given.
        waveform: Vec<u16>,
    },
    /// Pictures, videos, sound and files sent as one message (MSC4274), in their order: each of
    /// `files` is a [`Self::Media`], whose `text` is plain words here, fit to be shown as they
    /// are. `text` is what was said of them all, or empty.
    Gallery {
        text: String,
        html: Option<String>,
        files: Vec<EventBody>,
    },
    /// A place (`m.location`): `text` is what the sender's client wrote for clients that
    /// draw no map; `place` is where it is, absent where the message names no point on the
    /// earth (or for a live location, which is not followed yet); `description` is what the
    /// sender said of it; `sender_was_there` tells where they were from a pin they placed.
    Location {
        text: String,
        place: Option<crate::Place>,
        description: Option<String>,
        sender_was_there: bool,
    },
    /// The sender's place as it changes, for a while (MSC3489, "live location"): `place` is
    /// the latest that came, at `updated` (milliseconds since the Unix epoch), none before
    /// the first; `live` is false once the sender stopped; the share ends by itself at
    /// `until`, by this device's clock (`clock.rs`), after which it is over whatever `live`
    /// says.
    LiveLocation {
        place: Option<crate::Place>,
        #[cfg_attr(feature = "ts", ts(type = "number | null"))]
        updated: Option<u64>,
        live: bool,
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        until: u64,
        description: Option<String>,
    },
    Redacted,
    /// Encrypted for a session this device has no key for (yet).
    UnableToDecrypt,
    /// `change` is the kind of membership transition in `snake_case`, such as `joined`,
    /// `left`, `invited`, `kicked`, `banned` or `invitation_accepted`. `actor` is who made
    /// it (the event's sender), with `actor_name` as the conversation knows them (as it names
    /// who sent a message): the same as `user_id` for what someone does themselves (joining,
    /// leaving, asking to join), someone else for what is done to them (an invitation, a
    /// removal, a ban). `reason` is why, where the event says so: as one line of plain text,
    /// cut short where it is very long (`reason_shown`).
    Membership {
        user_id: String,
        display_name: Option<String>,
        change: Option<String>,
        actor: String,
        actor_name: Option<String>,
        reason: Option<String>,
    },
    ProfileChange {
        user_id: String,
        name_changed: bool,
        avatar_changed: bool,
    },
    State {
        event_type: String,
    },
    /// The word that someone started a call (`m.rtc.notification`, or the older
    /// `m.call.invite`): the item is its sender's, and says how the call stands
    /// (`call_items.rs`), as far as the device can tell; that changes as the call goes on.
    Call {
        standing: CallStanding,
    },
    /// A question with answers to choose from. A sticker is not here: it is a picture.
    Poll {
        question: String,
        answers: Vec<PollAnswer>,
        /// How many answers one person may choose.
        max_selections: u32,
        /// Whether who chose what may be shown now: at once in an open poll, and only
        /// when it has ended in one that keeps the votes until then. The user's own
        /// choice is theirs to see either way.
        shows_votes: bool,
        /// Whether the poll has ended; no more votes are taken then.
        ended: bool,
    },
    /// The word that its sender asks another person to verify (`m.key.verification.request`), in
    /// the conversation with them. How that goes on is told apart ([`crate::Verification`]).
    VerificationRequest,
    Unsupported {
        event_type: Option<String>,
    },
}

/// What one line says of a message with a spoiler in it: that it is there, with the writer's
/// reason after it where they gave one ("Message with a spoiler (the ending)"). (The apps have it
/// in their languages.)
const HIDDEN: &str = "Message with a spoiler";

/// What one line says of a message, from its formatting, where a part of it is hidden.
fn hidden_line(html: &str) -> Option<String> {
    one_line::hides_something(html).then(|| match one_line::why_hidden(html) {
        Some(why) => format!("{HIDDEN} ({why})"),
        None => HIDDEN.to_owned(),
    })
}

impl EventBody {
    /// One line of plain text for room list previews, quotes and notifications: the words the
    /// conversation shows, without their formatting. (`text` is for copying and correcting:
    /// often what was typed, Markdown and all.)
    pub fn preview(&self) -> String {
        self.in_words(' ')
    }

    /// The words of its formatting on one line, or that there is a message where a part of it is
    /// hidden; `None` where its `text` can stand as it is. Without what kind of message it is,
    /// as [`Self::preview`] says: for where that is seen.
    pub(crate) fn words_unlike_text(&self) -> Option<String> {
        let (text, html) = self.formatted()?;
        let words = hidden_line(html).unwrap_or_else(|| one_line::words(html, ' '));
        (!words.is_empty() && words != text).then_some(words)
    }

    /// The links in it and what hides each, where it hides a part of itself.
    pub(crate) fn links_beside_hidden(&self) -> Option<Vec<crate::MessageLink>> {
        let (_, html) = self.formatted()?;
        one_line::hides_something(html).then(|| crate::previews::links_of(html))
    }

    /// What was typed, where its plain text does not say all of it: one that hides something,
    /// or, where its writer is to correct it (`editable`), a message in words that underlines
    /// some. (The words under a file go as they are typed, but for what they hide.)
    fn typed(&self, editable: bool, mentioned: Option<&Mentions>) -> Option<String> {
        let (text, html) = self.formatted()?;
        if one_line::hides_something(html) {
            return crate::as_typed::as_typed(html, mentioned);
        }
        match self {
            Self::Text { .. } | Self::Emote { .. } if editable => {
                crate::underline::typed(text, html)
            }
            _ => None,
        }
    }

    /// The same with these words for its `text`.
    pub(crate) fn saying(mut self, words: String) -> Self {
        if let Self::Text { text, .. }
        | Self::Notice { text, .. }
        | Self::Emote { text, .. }
        | Self::Media { text, .. } = &mut self
        {
            *text = words;
        }
        self
    }

    /// The same as [`Self::preview`] where there is room for all of it, with each paragraph on a
    /// line of its own.
    pub(crate) fn in_lines(&self) -> String {
        self.in_words('\n')
    }

    /// Whether it is a change of the room that may go into one line with others like it: who
    /// came, went or was invited, a name, a picture, a topic. Never what somebody has to be able
    /// to see at a glance: that someone was removed, banned, let back or refused, that the room
    /// became encrypted, or a change this version does not know.
    pub(crate) fn folds(&self) -> bool {
        match self {
            Self::Membership { change, .. } => matches!(
                change.as_deref(),
                Some(
                    "joined"
                        | "left"
                        | "invited"
                        | "invitation_accepted"
                        | "invitation_rejected"
                        | "invitation_revoked"
                        | "knocked"
                        | "knock_accepted"
                        | "knock_retracted"
                )
            ),
            Self::ProfileChange { .. } => true,
            Self::State { event_type } => matches!(
                event_type.as_str(),
                "m.room.create" | "m.room.name" | "m.room.topic" | "m.room.avatar"
            ),
            _ => false,
        }
    }

    /// Whether no app has a word for it, and so none shows it: a change of what is pinned, of the
    /// room's settings, of a membership in a way that this version does not know (`isVisible` and
    /// `narration` in each app).
    fn untold(&self) -> bool {
        match self {
            Self::Membership { change, .. } => change.is_none(),
            Self::State { event_type } => !matches!(
                event_type.as_str(),
                "m.room.create"
                    | "m.room.name"
                    | "m.room.topic"
                    | "m.room.avatar"
                    | "m.room.encryption"
            ),
            _ => false,
        }
    }

    /// Its plain text and its formatting, where it has any: of a file, those of its caption.
    pub(crate) fn formatted(&self) -> Option<(&str, &str)> {
        match self {
            Self::Text { text, html }
            | Self::Notice { text, html }
            | Self::Emote { text, html }
            | Self::Gallery { text, html, .. }
            | Self::Media { text, html, .. } => html.as_deref().map(|html| (text.as_str(), html)),
            _ => None,
        }
    }

    /// What it says in plain words, with `between` where a paragraph (or a thing in a list, or
    /// a line) ends.
    fn in_words(&self, between: char) -> String {
        // A line of plain text cannot hide a part of itself. What a spoiler hides is in the
        // plain text too, of an edit or a file's caption as well.
        let html = self.formatted().map(|(_, html)| html);
        if let Some(line) = html.and_then(hidden_line) {
            return line;
        }
        let words = |text: &String| {
            html.map(|html| one_line::words(html, between))
                .filter(|words| !words.is_empty())
                .unwrap_or_else(|| text.clone())
        };
        match self {
            Self::Text { text, .. } | Self::Notice { text, .. } => words(text),
            Self::Location { description, .. } => match description {
                Some(words) => format!("[Location] {words}"),
                None => "[Location]".into(),
            },
            Self::LiveLocation { .. } => "[Live location]".into(),
            Self::Emote { text, .. } => format!("* {}", words(text)),
            // Plainly, as the other one-liners that say what a message is ("Call"):
            // there is no name or caption to follow it, as a picture's follows its kind.
            Self::Media { voice: true, .. } => "Voice message".into(),
            Self::Media {
                media,
                text,
                filename,
                ..
            } => {
                let caption = words(text);
                let shown = if caption.is_empty() {
                    filename
                } else {
                    &caption
                };
                format!("[{}] {shown}", media.label())
            }
            // What was said of all of them, or else the first of them.
            Self::Gallery { text, files, .. } => match (words(text), files.first()) {
                (said, Some(first)) if said.is_empty() => first.in_words(between),
                (said, _) => said,
            },
            Self::Redacted => "Message deleted".into(),
            Self::UnableToDecrypt => "Waiting for this message".into(),
            Self::Membership { .. } | Self::ProfileChange { .. } | Self::State { .. } => {
                "Room updated".into()
            }
            Self::Call { .. } => "Call".into(),
            Self::Poll { question, .. } => format!("Poll: {question}"),
            Self::VerificationRequest => "Verification request".into(),
            Self::Unsupported { .. } => "Unsupported message".into(),
        }
    }
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum SendState {
    Sending,
    /// Not sent. What the apps say of it is `why`, in their own words for that kind of
    /// failure, with `server_said` after them where the server refused it in words of its
    /// own (`NotSent`, several.rs); `message` is how the core or the SDK put it, for what has
    /// neither (and for the logs).
    Failed {
        message: String,
        recoverable: bool,
        why: crate::NotSent,
        server_said: Option<String>,
    },
    Sent,
}

/// The thread that hangs under a message: the answers given to it apart from the rest
/// of the conversation, which are read by opening it (`App::open_thread`).
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ThreadSummary {
    /// How many answers it holds.
    pub replies: u32,
    /// Who wrote the latest one, by name or else by ID; absent until that is known.
    pub latest_sender: Option<String>,
    /// One line of the latest one; absent until that is known.
    pub latest_text: Option<String>,
}

/// A picture, or the still picture of a video, as much of it as a small copy of it beside a
/// line of words needs: in what an answer quotes, and in the list of pinned messages.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SmallPicture {
    /// What to load, for [`App::media`]: the smaller version its sender made, or the picture
    /// itself where they made none.
    pub shown: String,
    /// Of what kind `shown` is, where it is the picture itself and its sender said so.
    pub mime: Option<String>,
    /// The picture or the video itself (`source` of [`EventBody::Media`]): what the reader
    /// asked to see goes by it, where others' pictures wait to be asked for.
    pub source: String,
    /// Whether it is the user's own, which never waits.
    pub is_own: bool,
}

impl SmallPicture {
    /// The one of a message that is a picture, or a video whose sender sent a still picture of
    /// it; of several sent as one message, the first.
    pub(crate) fn of(body: &EventBody, is_own: bool) -> Option<Self> {
        let EventBody::Media {
            media,
            source,
            thumbnail,
            mime,
            ..
        } = body
        else {
            let EventBody::Gallery { files, .. } = body else {
                return None;
            };
            return files.iter().find_map(|file| Self::of(file, is_own));
        };
        let (shown, mime) = match (media, thumbnail) {
            (MediaKind::Image | MediaKind::Video, Some(smaller)) => (smaller.clone(), None),
            (MediaKind::Image, None) => (source.clone(), mime.clone()),
            _ => return None,
        };
        Some(Self {
            shown,
            mime,
            source: source.clone(),
            is_own,
        })
    }
}

/// The message that another one answers, as far as it is known here.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ReplyPreview {
    pub event_id: String,
    /// Display name of its sender, or their user ID; absent until the message is loaded.
    pub sender: Option<String>,
    /// One line of it; absent until the message is loaded.
    pub text: Option<String>,
    /// Its picture, where it is one, or a video.
    pub picture: Option<SmallPicture>,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Reaction {
    pub key: String,
    pub count: u32,
    /// Whether the signed-in user is among the senders.
    pub own: bool,
    /// Who gave it, the first first, the user included. Someone the room has not told
    /// this device about yet is there by their ID alone.
    pub by: Vec<Person>,
}

/// Someone who has read up to a message, and when: what "Read by" lists, as Element X has it.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Reader {
    /// Someone the room has not told this device about yet is there by their ID alone.
    pub person: Person,
    /// When they read it, as their read receipt says (milliseconds since the Unix epoch);
    /// absent where the receipt says no time.
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub timestamp: Option<u64>,
}

/// Why a message in an encrypted room carries a warning about who sent it: what the SDK
/// found when it looked at the keys it came with. Asked in the lenient way Element X asks
/// it, which keeps quiet about people the user never set out to verify.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Shield {
    /// Sent from a device its owner has not verified: someone with the account's password
    /// could have added it.
    UnverifiedDevice,
    /// Sent from a device this one does not know (yet), or one that was removed since.
    UnknownDevice,
    /// The sender was verified, and their identity has changed since.
    IdentityChanged,
    /// The device it came from belongs to someone other than its sender.
    WrongSender,
    /// Sent unencrypted into an encrypted room.
    NotEncrypted,
    /// Its key came by a way that cannot prove where it came from (an older backup, a key
    /// passed on by another device): not a warning so much as a doubt, shown in grey.
    NotProven,
}

impl Shield {
    /// The shield of `event`, if it needs one: only messages carry them.
    fn of(event: &EventTimelineItem) -> Option<Self> {
        if !matches!(event.content(), TimelineItemContent::MsgLike(_)) {
            return None;
        }
        let code = match event.get_shield(false) {
            TimelineEventShieldState::Red { code } | TimelineEventShieldState::Grey { code } => {
                code
            }
            TimelineEventShieldState::None => return None,
        };
        Some(match code {
            TimelineEventShieldStateCode::AuthenticityNotGuaranteed => Self::NotProven,
            TimelineEventShieldStateCode::UnknownDevice => Self::UnknownDevice,
            TimelineEventShieldStateCode::UnsignedDevice => Self::UnverifiedDevice,
            TimelineEventShieldStateCode::VerificationViolation => Self::IdentityChanged,
            TimelineEventShieldStateCode::MismatchedSender => Self::WrongSender,
            TimelineEventShieldStateCode::SentInClear => Self::NotEncrypted,
            // Not given when asked leniently.
            TimelineEventShieldStateCode::UnverifiedIdentity => return None,
        })
    }
}

/// One row of a timeline. `id` is stable for the life of the timeline and unique within
/// it, so it can key a list in the interface.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
// The core shares these rows by Arc and hands owned records to the bindings. Boxing the event
// variant would complicate the generated bindings.
#[allow(clippy::large_enum_variant)]
pub enum TimelineItem {
    Event {
        id: String,
        /// Absent while the event is a local echo the server has not acknowledged.
        event_id: Option<String>,
        sender: String,
        sender_name: Option<String>,
        /// Someone else in the room goes by the same name (the SDK's word for it): an app
        /// shows who this is by their Matrix ID beside the name, so that nobody passes for
        /// someone else by taking their name.
        sender_name_ambiguous: bool,
        /// `mxc://` URI.
        sender_avatar: Option<String>,
        /// Milliseconds since the Unix epoch.
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        timestamp: u64,
        is_own: bool,
        body: EventBody,
        edited: bool,
        /// Only for events sent from this device.
        send_state: Option<SendState>,
        reactions: Vec<Reaction>,
        /// The message this one answers.
        reply_to: Option<ReplyPreview>,
        /// Where the message was first written, if it was forwarded from there: what the
        /// forwarder's app says (MSC2723). It stays the forwarder's message all the same.
        forwarded_from: Option<ForwardedFrom>,
        /// The thread under this message, if answers were given in one.
        thread: Option<ThreadSummary>,
        /// Whether the user may change the text, caption or poll.
        editable: bool,
        /// Whether this message can be answered, reacted to and, if it is the user's own,
        /// deleted: it has reached the server.
        actionable: bool,
        /// The people who have read up to here and no further, and when: their latest read
        /// receipt is on this event. The latest first, as Element X lists them. Without the
        /// user.
        read_by: Vec<Reader>,
        /// Whether the message is aimed at the user: it names them, or their notification
        /// settings single it out.
        highlighted: bool,
        /// Whether the message is for everyone in the room (`room` in its `m.mentions`): then
        /// the "@room" in it is a mention, as a person's name is, and else only words.
        names_room: bool,
        /// The animation the message asks for, if any: played over the conversation when
        /// it arrives while that is open, or is sent from there.
        effect: Option<Effect>,
        /// Until when that animation may begin, by this device's clock (`clock.rs`): a message
        /// that is seen later than this is not new, and plays none.
        #[cfg_attr(feature = "ts", ts(type = "number | null"))]
        effect_until: Option<u64>,
        /// Whether the message is nothing but emoji, one or many: shown larger than words
        /// are, as Element shows such a message.
        emoji_only: bool,
        /// A warning about who sent it, in an encrypted room.
        shield: Option<Shield>,
        /// Who handed the user the key to it, where that is how it can be read: someone who
        /// invited them after it was sent shared the room's history with them then
        /// (MSC4268). Element X marks such a message, saying by whom.
        shared_by: Option<Person>,
        /// The preview of a link its sender sent along, or what they said of previews
        /// (MSC4095, `bundled.rs`): for messages with words, as the card under them is.
        link_preview: crate::BundledPreview,
        /// What the message (or a file's caption) says as one line of plain words, where its
        /// `text` is not that: without the Markdown it was typed in, and only that there is a
        /// message where it holds a spoiler, in the core's English as other one-liners are. For
        /// wherever an app shows or names it without its formatting: over the box when it is
        /// answered, the name of a picture. (`text` is for copying and correcting.)
        words: Option<String>,
        /// Its links, where it hides a part of itself (a spoiler): each with what hides it.
        /// Only what is in sight, or was opened, is named or asked about (in the message's menu,
        /// by the card under it, also one its sender sent along): an app takes them from here
        /// then, not from its `text`, which says what is hidden too. `None` for a message that
        /// hides nothing.
        links: Option<Vec<crate::MessageLink>>,
        /// What goes into the box to correct it, where that is not its `text`: with the marks
        /// for what is underlined, which the plain text goes without (`underline.rs`). And of
        /// any message that hides something (`links` is there), by whomever, what makes the same
        /// message, `||` around what is hidden: that is what is copied of it, as its plain text
        /// lacks what it hides, or has it with nothing that says so (`spoilers.rs`).
        typed: Option<String>,
        /// A change of the room that says little by itself (`folds`): where three or more of
        /// them follow each other, an app shows them as one line that opens.
        folds: bool,
    },
    DateDivider {
        id: String,
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        timestamp: u64,
    },
    ReadMarker {
        id: String,
    },
    /// The beginning of the room: there is nothing older to load.
    TimelineStart {
        id: String,
    },
}

impl TimelineItem {
    /// The item's `id`, whatever kind of item it is.
    pub fn id(&self) -> &str {
        match self {
            Self::Event { id, .. }
            | Self::DateDivider { id, .. }
            | Self::ReadMarker { id }
            | Self::TimelineStart { id } => id,
        }
    }
}

/// An animation over the conversation, as Element has them: asked for
/// by an emoji in a message's text, or by one of Element's own message types for them.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    Confetti,
    Fireworks,
    Snow,
    Hearts,
    /// Of smaltino's own: balloons that rise.
    Balloons,
    /// Of smaltino's own: soap bubbles that float up and burst.
    Bubbles,
}

/// Element's message types for its effects, which its `/confetti` and the like send: a
/// message of one of them is shown as text, and plays the effect if smaltino has it.
const EFFECT_TYPES: [(&str, Option<Effect>); 6] = [
    ("nic.custom.confetti", Some(Effect::Confetti)),
    ("nic.custom.fireworks", Some(Effect::Fireworks)),
    ("io.element.effect.snowfall", Some(Effect::Snow)),
    ("io.element.effect.hearts", Some(Effect::Hearts)),
    ("io.element.effect.rainfall", None),
    ("io.element.effects.space_invaders", None),
];

/// The emoji that ask for an effect, anywhere in a message's text; and the one each
/// effect's command puts after the words (the first).
const EFFECT_EMOJI: [(Effect, &[&str]); 6] = [
    (Effect::Confetti, &["🎉", "🎊"]),
    (Effect::Fireworks, &["🎆", "🎇"]),
    (Effect::Snow, &["❄️", "❄", "☃", "⛄", "🌨"]),
    (Effect::Hearts, &["💝", "💖"]),
    (Effect::Balloons, &["🎈"]),
    (Effect::Bubbles, &["🫧"]),
];

/// The effect a message of this type, with this text, asks for. Of the emoji, the one
/// that comes first in the text.
pub(crate) fn effect_of(msgtype: &MessageType) -> Option<Effect> {
    if let Some((_, effect)) = EFFECT_TYPES
        .iter()
        .find(|(name, _)| *name == msgtype.msgtype())
    {
        return *effect;
    }
    let text = match msgtype {
        MessageType::Text(c) => &c.body,
        MessageType::Emote(c) => &c.body,
        _ => return None,
    };
    EFFECT_EMOJI
        .iter()
        .filter_map(|(effect, emoji)| {
            emoji
                .iter()
                .filter_map(|one| text.find(one))
                .min()
                .map(|at| (at, *effect))
        })
        .min_by_key(|(at, _)| *at)
        .map(|(_, effect)| effect)
}

/// Whether an event is MSC4075's invitation to a call (`m.rtc.invite`), which ruma does not
/// know, and so the SDK's filter leaves out: shown as the word of a call, as the first form
/// is (`rings.rs`), where the homeserver keeps sticky events. Where it keeps none, every
/// invitation is an ordinary event that counts for nothing, and is left out. (One that takes
/// an invitation back is no item: the SDK makes none of it.)
pub(crate) fn call_invitation(event: &matrix_sdk::ruma::events::AnySyncTimelineEvent) -> bool {
    use matrix_sdk::ruma::events::AnySyncTimelineEvent;
    matches!(event, AnySyncTimelineEvent::MessageLike(message)
        if message.event_type().to_string() == crate::rings::INVITE_TYPE)
}

/// Whether an event is a message of a type that the SDK does not know, and so leaves out,
/// but this client shows: one of Element's for an effect, which is words to be read as an
/// ordinary message, or a gallery. (Not an edit of one: that changes the message it edits.)
pub(crate) fn left_out_message(event: &matrix_sdk::ruma::events::AnySyncTimelineEvent) -> bool {
    use matrix_sdk::ruma::events::{
        AnySyncMessageLikeEvent, AnySyncTimelineEvent, SyncMessageLikeEvent,
        room::message::Relation,
    };
    let AnySyncTimelineEvent::MessageLike(AnySyncMessageLikeEvent::RoomMessage(
        SyncMessageLikeEvent::Original(message),
    )) = event
    else {
        return false;
    };
    let msgtype = message.content.msgtype.msgtype();
    !matches!(message.content.relates_to, Some(Relation::Replacement(_)))
        && (GALLERY_TYPES.contains(&msgtype)
            || EFFECT_TYPES.iter().any(|(name, _)| *name == msgtype))
}

/// The effect an item of the timeline asks for: only a message can.
fn effect_of_content(content: &TimelineItemContent) -> Option<Effect> {
    match content {
        TimelineItemContent::MsgLike(MsgLikeContent {
            kind: MsgLikeKind::Message(message),
            ..
        }) => effect_of(message.msgtype()),
        _ => None,
    }
}

/// How long after it was sent a message may play its effect, in milliseconds.
const EFFECT_FRESH_MS: u64 = 60_000;

/// Until when an effect of `event` may begin, by this device's clock.
fn effect_until(event: &EventTimelineItem, clock: &Clock) -> u64 {
    let sent = event.timestamp().0.into();
    let by_us = match event.original_json() {
        Some(json) => clock.by(json).ours(sent),
        // (Not at the server yet: dated by this device itself.)
        None => sent,
    };
    by_us.saturating_add(EFFECT_FRESH_MS)
}

fn snake_case(camel: &str) -> String {
    let mut out = String::with_capacity(camel.len() + 4);
    for (i, c) in camel.chars().enumerate() {
        if c.is_ascii_uppercase() && i > 0 {
            out.push('_');
        }
        out.push(c.to_ascii_lowercase());
    }
    out
}

/// What the sender said about an attachment, in the shape all four kinds share.
struct Details<'a> {
    mime: Option<String>,
    size: Option<UInt>,
    width: Option<UInt>,
    height: Option<UInt>,
    duration: Option<Duration>,
    thumbnail: Option<&'a MediaSource>,
    voice: bool,
    waveform: Vec<u16>,
}

fn handle(source: &MediaSource) -> String {
    serde_json::to_string(source).unwrap_or_default()
}

/// The small version of a picture, where it shows what the picture does. One of quite another
/// shape is a piece cut out of it: some apps send a square, which in the place of a very wide
/// picture is a small square with nothing beside it. Then the picture itself is shown.
fn small_version(info: &ImageInfo) -> Option<&MediaSource> {
    let small = info.thumbnail_info.as_deref();
    let sides = (
        info.width.zip(info.height),
        small.and_then(|small| small.width.zip(small.height)),
    );
    let is_piece = if let (Some((width, height)), Some((small_width, small_height))) = sides {
        let area = |a: UInt, b: UInt| u128::from(u64::from(a)) * u128::from(u64::from(b));
        // (As it lies or on its side: the measures of a photo may be from before it was turned.)
        let [as_it_lies, on_its_side] = [
            (area(width, small_height), area(height, small_width)),
            (area(width, small_width), area(height, small_height)),
        ]
        .map(|(a, b)| a.max(b) * 2 <= a.min(b) * 3);
        !as_it_lies && !on_its_side
    } else {
        false
    };
    info.thumbnail_source.as_ref().filter(|_| !is_piece)
}

/// An attachment's body. `formatted` is its caption with its formatting, if it has any.
fn media(
    kind: MediaKind,
    filename: &str,
    (caption, formatted): (Option<&str>, Option<&FormattedBody>),
    source: &MediaSource,
    details: Option<Details<'_>>,
) -> EventBody {
    let pixels = |n: Option<UInt>| n.and_then(|n| u32::try_from(n).ok());
    let (mime, size, width, height, duration, thumbnail, voice, waveform) = match details {
        Some(d) => (
            d.mime,
            d.size,
            d.width,
            d.height,
            d.duration,
            d.thumbnail,
            d.voice,
            d.waveform,
        ),
        None => (None, None, None, None, None, None, false, Vec::new()),
    };
    EventBody::Media {
        media: kind,
        text: caption.unwrap_or_default().to_owned(),
        html: caption.and(safe_html(formatted)),
        filename: crate::bidi::cleaned(filename.to_owned()),
        source: handle(source),
        thumbnail: thumbnail.map(handle),
        mime,
        size: size.map(u64::from),
        width: pixels(width),
        height: pixels(height),
        duration: duration.and_then(|d| u64::try_from(d.as_millis()).ok()),
        voice,
        waveform,
    }
}

/// Elements that are dropped with everything in them. Whatever else the specification does
/// not allow is dropped too, but keeps its text.
const NOT_TEXT: [&str; 17] = [
    "script", "style", "title", "head", "textarea", "select", "option", "button", "iframe",
    "object", "embed", "noscript", "template", "svg", "math", "audio", "video",
];

/// A formatted message as HTML that an interface may show without looking at it again.
/// A picture in the text is an emoji of the sender's own (custom emoji, MSC2545): an `img`
/// with `data-mx-emoticon`, its `mxc://` address in `data-mxc` (not in `src`: the
/// interface fetches it through the media calls) and what it stands for in `alt`, shown
/// as big as the text. (Whether the sender marked it as an emoji with `data-mx-emoticon`
/// cannot be told: the SDK's timeline has cleaned that away before the core sees the
/// message. Pictures in the text are hardly ever anything else.) One from elsewhere than
/// the server is left as the words it stands for. Before something hidden (a spoiler) stands why
/// its writer hid it, where they say so ([`reasons_shown`]).
pub(crate) fn safe_html(formatted: Option<&FormattedBody>) -> Option<String> {
    let formatted = formatted.filter(|f| f.format == MessageFormat::Html)?;
    // (Its plain text is shown then.)
    if !matrix_sdk_ui::html_bounds::bounded(&formatted.body) {
        return None;
    }
    let config = SanitizerConfig::strict()
        .remove_reply_fallback()
        .remove_elements(NOT_TEXT)
        // Where a link opens is for the interface to say, not for the sender.
        .remove_attributes([PropertiesNames {
            parent: "a",
            properties: &["target"],
        }])
        // How the words in a table's cells stand: see [`cells_aligned`].
        .allow_attributes(
            ["th", "td"].map(|parent| PropertiesNames {
                parent,
                properties: &["align"],
            }),
            ListBehavior::Add,
        );
    let html = Html::parse(&formatted.body);
    cells_aligned(&html);
    links_checked(&html);
    reasons_cleaned(&html);
    html.sanitize_with(&config);
    let safe = reasons_shown(&emoticons_shown(&html.to_string()));
    (!safe.trim().is_empty()).then_some(safe)
}

/// How the words in each cell of a table stand, as the writer's app said it: in `align`, or
/// as `text-align` in the cell's `style` (which is what markdown's `:-:` becomes in
/// pulldown-cmark, the Rust SDK's markdown). Kept as `align` alone, and only as left, center
/// or right, which the interfaces read and a browser follows; nothing else of a cell's
/// attributes stays, as the specification has it (a `style` never does).
fn cells_aligned(html: &Html) {
    let mut nodes: Vec<NodeRef> = html.children().collect();
    while let Some(node) = nodes.pop() {
        nodes.extend(node.children());
        let Some(element) = node.as_element() else {
            continue;
        };
        if !matches!(element.name.local.as_ref(), "th" | "td") {
            continue;
        }
        let mut attributes = element.attrs.borrow_mut();
        let said = |name: &str| {
            attributes
                .iter()
                .find(|attribute| attribute.name.local.as_ref() == name)
                .map(|attribute| attribute.value.trim().to_ascii_lowercase())
        };
        // (A style says more than the attribute, in a browser too.)
        let styled = said("style").and_then(|style| {
            style.split(';').find_map(|rule| {
                let (property, value) = rule.split_once(':')?;
                (property.trim() == "text-align").then(|| value.trim().to_owned())
            })
        });
        let align = styled
            .or_else(|| said("align"))
            .filter(|align| matches!(align.as_str(), "left" | "center" | "right"));
        attributes.clear();
        if let Some(align) = align {
            attributes.insert(Attribute {
                name: QualName::new(None, Namespace::from(""), LocalName::from("align")),
                value: align.into(),
            });
        }
    }
}

/// Each link with nothing but its address, so that the sanitizer checks where it leads; and
/// each numbered list starting where an interface can count from.
///
/// ruma-html (0.10.0, and every release before it) checks the scheme of a link's `href`
/// only while no attribute without a rule for schemes has come before it, in the order of
/// their names: `<a class="x" href="javascript:alert(1)">` came through the strict
/// sanitizer whole, as a link that runs a script, or opens an `intent:` or any other
/// scheme on a device (ruma/ruma#2557 described it and was withdrawn; not fixed). The
/// strict sanitizer keeps nothing of a link but `href` (and `target`, which we remove), so
/// taking the rest away first changes nothing but that the check is made. A picture's
/// `src` has the same gap, and [`emoticons_shown`] shows a picture only from `mxc://`.
fn links_checked(html: &Html) {
    let mut nodes: Vec<NodeRef> = html.children().collect();
    while let Some(node) = nodes.pop() {
        nodes.extend(node.children());
        let Some(element) = node.as_element() else {
            continue;
        };
        let mut attributes = element.attrs.borrow_mut();
        match element.name.local.as_ref() {
            "a" => attributes.retain(|attribute| attribute.name.local.as_ref() == "href"),
            // (And a numbered list starts at a number an interface can count on from: the
            // sanitizer keeps any `start`, and `9223372036854775807` crashed the iOS app,
            // whose count overflowed, every time the conversation was opened.)
            "ol" => attributes.retain(|attribute| {
                attribute.name.local.as_ref() != "start"
                    || attribute
                        .value
                        .parse::<i64>()
                        .is_ok_and(|start| start.abs() <= LIST_STARTS_AT_MOST)
            }),
            _ => {}
        }
    }
}

/// How much of the reason a writer gives for hiding something is shown, in characters: it is a
/// word or a few ("the ending"), and nothing keeps them from putting a book there.
const REASON: usize = 80;

/// Where the writer of a message says why they hid a part of it (the value of a spoiler's
/// `data-mx-spoiler`): that on one line, short, and with nothing in it that turns the words
/// after it around. It is somebody else's text, in an attribute that no app of theirs has
/// looked at.
fn reasons_cleaned(html: &Html) {
    let mut nodes: Vec<NodeRef> = html.children().collect();
    while let Some(node) = nodes.pop() {
        nodes.extend(node.children());
        let Some(element) = node.as_element() else {
            continue;
        };
        let mut attributes = element.attrs.borrow_mut();
        let Some(mut attribute) = attributes
            .iter()
            .find(|attribute| attribute.name.local.as_ref() == "data-mx-spoiler")
            .cloned()
        else {
            continue;
        };
        attributes.remove(&attribute);
        let mut words = String::new();
        // (No more is read than is shown.)
        for word in attribute
            .value
            .split(|c: char| c.is_whitespace() || c.is_control())
            .filter(|word| !word.is_empty())
            .take(REASON)
        {
            if !words.is_empty() {
                words.push(' ');
            }
            words.extend(word.chars().take(REASON + 1));
        }
        if words.chars().count() > REASON {
            words = words.chars().take(REASON).collect::<String>();
            words.truncate(words.trim_end().len());
            words.push('…');
        }
        attribute.value = crate::bidi::cleaned(words).trim().into();
        attributes.insert(attribute);
    }
}

/// Safe HTML with the reason before each part that its writer hid, where they gave one, as the
/// specification asks: `(reason) ` as words, outside what is covered.
fn reasons_shown(html: &str) -> String {
    const HIDES: &str = " data-mx-spoiler=\"";
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(at) = rest.find("<span") {
        out.push_str(&rest[..at]);
        let end = rest[at..].find('>').map_or(rest.len(), |end| at + end + 1);
        let tag = &rest[at..end];
        // (Written as it stands in the attribute, where what could be markup is an entity.)
        if let Some((_, value)) = tag.split_once(HIDES)
            && let Some((why, _)) = value.split_once('"')
            && !why.is_empty()
        {
            let _ = write!(out, "({}) ", why.replace("&quot;", "\""));
        }
        out.push_str(tag);
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

/// The furthest from zero a numbered list may start (see [`links_checked`]).
const LIST_STARTS_AT_MOST: i64 = 1_000_000_000;

/// A message with a table, with how the words in its cells stand. The SDK's timeline cleans
/// a message's formatting before the core sees it, and keeps neither `align` nor `style`
/// on a cell; so the formatting is read again from the event as it came (its latest edit,
/// where it was edited), and made safe here as any is ([`safe_html`], which keeps a cell's
/// alignment). Taken only where it is the formatting the core has, but for that alignment:
/// anything else is as before.
fn with_aligned_cells(mut body: EventBody, event: &EventTimelineItem) -> EventBody {
    if let EventBody::Text {
        html: Some(html), ..
    }
    | EventBody::Notice {
        html: Some(html), ..
    }
    | EventBody::Emote {
        html: Some(html), ..
    } = &mut body
        && html.contains("<table")
        && let Some(aligned) = event
            .latest_json()
            .and_then(formatting_as_sent)
            .and_then(|sent| safe_html(Some(&FormattedBody::html(sent))))
        && ["left", "center", "right"]
            .iter()
            .fold(aligned.clone(), |rest, side| {
                rest.replace(&format!(" align=\"{side}\""), "")
            })
            == *html
    {
        *html = aligned;
    }
    body
}

/// The formatting of a message as it was sent: of the new content, in an edit.
fn formatting_as_sent(
    event: &matrix_sdk::ruma::serde::Raw<matrix_sdk::ruma::events::AnySyncTimelineEvent>,
) -> Option<String> {
    #[derive(Deserialize)]
    struct Content {
        format: Option<String>,
        formatted_body: Option<String>,
        #[serde(rename = "m.new_content")]
        edited: Option<Box<Content>>,
    }
    let mut content = event.get_field::<Content>("content").ok()??;
    if let Some(new) = content.edited.take() {
        content = *new;
    }
    (content.format.as_deref() == Some("org.matrix.custom.html"))
        .then_some(content.formatted_body)
        .flatten()
}

/// The pictures in sanitized HTML as an interface is to show them: see [`safe_html`].
fn emoticons_shown(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(at) = rest.find("<img") {
        out.push_str(&rest[..at]);
        let end = rest[at..].find('>').map_or(rest.len(), |end| at + end + 1);
        let tag = &rest[at..end];
        // (The sanitizer writes each attribute as name="value", with `"` as `&quot;`.)
        let attribute = |name: &str| {
            let start = tag.find(&format!(" {name}=\""))? + name.len() + 3;
            let length = tag[start..].find('"')?;
            Some(&tag[start..start + length])
        };
        let alt = attribute("alt")
            .or_else(|| attribute("title"))
            .unwrap_or_default();
        match attribute("src") {
            Some(src) if src.starts_with("mxc://") => {
                let _ = write!(
                    out,
                    r#"<img data-mx-emoticon="" data-mxc="{src}" alt="{alt}" title="{alt}">"#
                );
            }
            _ => out.push_str(alt),
        }
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

/// What a message of the given type says. `text` is its plain text.
pub(crate) fn describe_msgtype(msgtype: &MessageType, text: String) -> EventBody {
    match msgtype {
        MessageType::Text(c) => EventBody::Text {
            text,
            html: safe_html(c.formatted.as_ref()),
        },
        MessageType::Emote(c) => EventBody::Emote {
            text,
            html: safe_html(c.formatted.as_ref()),
        },
        MessageType::Notice(c) => EventBody::Notice {
            text,
            html: safe_html(c.formatted.as_ref()),
        },
        MessageType::ServerNotice(_) => EventBody::Notice { text, html: None },
        MessageType::Image(c) => media(
            MediaKind::Image,
            c.filename(),
            (c.caption(), c.formatted_caption()),
            &c.source,
            c.info.as_deref().map(|i| Details {
                mime: i.mimetype.clone(),
                size: i.size,
                width: i.width,
                height: i.height,
                duration: None,
                thumbnail: small_version(i),
                voice: false,
                waveform: Vec::new(),
            }),
        ),
        MessageType::Video(c) => media(
            MediaKind::Video,
            c.filename(),
            (c.caption(), c.formatted_caption()),
            &c.source,
            c.info.as_deref().map(|i| Details {
                mime: i.mimetype.clone(),
                size: i.size,
                width: i.width,
                height: i.height,
                duration: i.duration,
                thumbnail: i.thumbnail_source.as_ref(),
                voice: false,
                waveform: Vec::new(),
            }),
        ),
        MessageType::Audio(c) => {
            let info = c.info.as_deref();
            // A voice message says how long it is, and how loud, in a block of its own.
            let audio = c.audio.as_ref();
            media(
                MediaKind::Audio,
                c.filename(),
                (c.caption(), c.formatted_caption()),
                &c.source,
                Some(Details {
                    mime: info.and_then(|i| i.mimetype.clone()),
                    size: info.and_then(|i| i.size),
                    width: None,
                    height: None,
                    duration: info
                        .and_then(|i| i.duration)
                        .or_else(|| audio.map(|a| a.duration)),
                    thumbnail: None,
                    voice: c.voice.is_some(),
                    waveform: audio.map_or_default(|a| {
                        a.waveform
                            .iter()
                            .map(|v| u16::try_from(v.get()).unwrap_or(u16::MAX))
                            .collect()
                    }),
                }),
            )
        }
        MessageType::File(c) => media(
            MediaKind::File,
            c.filename(),
            (c.caption(), c.formatted_caption()),
            &c.source,
            c.info.as_deref().map(|i| Details {
                mime: i.mimetype.clone(),
                size: i.size,
                width: None,
                height: None,
                duration: None,
                thumbnail: i.thumbnail_source.as_ref(),
                voice: false,
                waveform: Vec::new(),
            }),
        ),
        MessageType::Location(c) => crate::places::body(c, text),
        MessageType::VerificationRequest(_) => EventBody::VerificationRequest,
        other => unknown_msgtype(other, text),
    }
}

/// The type of a message with several files (MSC4274): the name it has until it is part of
/// Matrix, and the one it is to have.
pub(crate) const GALLERY_TYPES: [&str; 2] = ["dm.filament.gallery", "m.gallery"];

/// How many files of one gallery are shown.
const GALLERY_SHOWN: usize = 100;

/// The files of several sent as one message (MSC4274), read here from the message as it is: ruma
/// reads it only with a feature that changes what the SDK keeps of what is being sent. Each file
/// is written as a message with that file alone is, but for the name of its type: here it is that
/// message, and what it says, after its content as it was written. None of a file that cannot be
/// read, or is of a kind this client does not know.
pub(crate) fn gallery_files(
    other: &MessageType,
) -> Vec<(
    serde_json::Map<String, serde_json::Value>,
    MessageType,
    EventBody,
)> {
    if !GALLERY_TYPES.contains(&other.msgtype()) {
        return Vec::new();
    }
    let content = other.data();
    let files = content.get("itemtypes").and_then(|files| files.as_array());
    (files.into_iter().flatten())
        .filter_map(|file| {
            let mut file = file.as_object()?.clone();
            let kind = file.remove("itemtype")?;
            file.insert("msgtype".to_owned(), kind);
            let written = file.clone();
            let file: MessageType = serde_json::from_value(file.into()).ok()?;
            let mut body = describe_msgtype(&file, file.body().to_owned());
            // What was said under one of several is shown in plain words alone, where that file
            // is looked at: without its marks, and never what it hides.
            let words = body.words_unlike_text();
            let EventBody::Media { text, html, .. } = &mut body else {
                return None;
            };
            *html = None;
            if let Some(words) = words {
                *text = words;
            }
            Some((written, file, body))
        })
        .take(GALLERY_SHOWN)
        .collect()
}

/// Several files sent as one message, as they are shown; nothing where none can be.
fn gallery(other: &MessageType, text: &str) -> Option<EventBody> {
    let files: Vec<EventBody> = (gallery_files(other).into_iter())
        .map(|(_, _, body)| body)
        .collect();
    (!files.is_empty()).then(|| {
        let content = other.data().into_owned();
        let formatted = serde_json::from_value::<FormattedBody>(content.into()).ok();
        EventBody::Gallery {
            text: text.to_owned(),
            html: safe_html(formatted.as_ref()),
            files,
        }
    })
}

/// What a file goes by that was sent with others as one message: what the message goes by, and
/// its place among those shown of it (`files` of [`EventBody::Gallery`]).
pub(crate) fn one_of_several(message: &str, at: usize) -> String {
    format!("{message} {at}")
}

/// A message of a type this client does not show as such: Element's effects as their
/// words, as an ordinary message; a gallery as its files; any other as unsupported, by its type.
fn unknown_msgtype(other: &MessageType, text: String) -> EventBody {
    if let Some(gallery) = gallery(other, &text) {
        gallery
    } else if EFFECT_TYPES
        .iter()
        .any(|(name, _)| *name == other.msgtype())
    {
        EventBody::Text { text, html: None }
    } else {
        EventBody::Unsupported {
            event_type: Some(other.msgtype().to_owned()),
        }
    }
}

/// A sticker is a picture with a few words for those who cannot see it.
pub(crate) fn describe_sticker(content: &StickerEventContent) -> EventBody {
    let info = &content.info;
    media(
        MediaKind::Image,
        &content.body,
        (None, None),
        &MediaSource::from(content.source.clone()),
        Some(Details {
            mime: info.mimetype.clone(),
            size: info.size,
            width: info.width,
            height: info.height,
            duration: None,
            thumbnail: small_version(info),
            voice: false,
            waveform: Vec::new(),
        }),
    )
}

fn describe_message(msg: &MsgLikeContent) -> EventBody {
    match &msg.kind {
        MsgLikeKind::Message(message) => {
            describe_msgtype(message.msgtype(), message.body().to_owned())
        }
        MsgLikeKind::Sticker(sticker) => describe_sticker(sticker.content()),
        MsgLikeKind::Poll(poll) => {
            let mut results = poll.results();
            let ended = results.end_time.is_some();
            EventBody::Poll {
                question: results.question,
                answers: results
                    .answers
                    .into_iter()
                    .map(|answer| PollAnswer {
                        voters: results
                            .votes
                            .remove(&answer.id)
                            .unwrap_or_default()
                            .iter()
                            .map(ToString::to_string)
                            .collect(),
                        id: answer.id,
                        text: answer.text,
                    })
                    .collect(),
                max_selections: u32::try_from(results.max_selections).unwrap_or(u32::MAX),
                shows_votes: ended || results.kind == PollKind::Disclosed,
                ended,
            }
        }
        MsgLikeKind::Redacted => EventBody::Redacted,
        MsgLikeKind::UnableToDecrypt(_) => EventBody::UnableToDecrypt,
        MsgLikeKind::Other(other) => EventBody::Unsupported {
            event_type: Some(other.event_type().to_string()),
        },
        MsgLikeKind::LiveLocation(share) => {
            let latest = share.latest_location();
            EventBody::LiveLocation {
                place: latest.and_then(|at| crate::places::place(at.geo_uri())),
                updated: latest.map(|at| u64::from(at.ts().0)),
                live: share.is_live(),
                until: u64::from(share.ts().0)
                    .saturating_add(u64::try_from(share.timeout().as_millis()).unwrap_or(u64::MAX)),
                description: share.description().map(str::to_owned),
            }
        }
    }
}

/// How long a reason given for a change of membership is shown, in characters as people see
/// them: a line or two in a conversation on a narrow screen. A longer one ends in "…"; all of
/// it is where the change itself is shown (a person's page says why they are banned).
const REASON_SHOWN: usize = 200;

/// Why a change of membership was made, as it is shown after the change: one line of plain
/// text (each run of white space and of what is not text, new lines among them, made one
/// space), cut short after [`REASON_SHOWN`] characters. `None` where nothing is said.
fn reason_shown(said: &str) -> Option<String> {
    use unicode_segmentation::UnicodeSegmentation;
    let plain: String = said
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let line = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.is_empty() {
        return None;
    }
    let mut characters = line.graphemes(true);
    let kept: String = characters.by_ref().take(REASON_SHOWN).collect();
    Some(if characters.next().is_some() {
        format!("{}…", kept.trim_end())
    } else {
        kept
    })
}

/// What an event says, as the apps show it. `sender` sent it, named `sender_name` where the
/// conversation knows them by a name: a change of membership tells who made it.
pub(crate) fn describe(
    content: &TimelineItemContent,
    sender: &UserId,
    sender_name: Option<&str>,
) -> EventBody {
    match content {
        TimelineItemContent::MsgLike(msg) => describe_message(msg),
        TimelineItemContent::MembershipChange(change) => EventBody::Membership {
            user_id: change.user_id().to_string(),
            display_name: change.display_name().map(crate::bidi::cleaned),
            change: change.change().map(|c| snake_case(&format!("{c:?}"))),
            actor: sender.to_string(),
            actor_name: sender_name.map(|name| crate::bidi::cleaned(name.to_owned())),
            reason: match change.content() {
                StateEventContentChange::Original { content, .. } => {
                    content.reason.as_deref().and_then(reason_shown)
                }
                StateEventContentChange::Redacted(_) => None,
            },
        },
        TimelineItemContent::ProfileChange(change) => EventBody::ProfileChange {
            user_id: change.user_id().to_string(),
            name_changed: change.displayname_change().is_some(),
            avatar_changed: change.avatar_url_change().is_some(),
        },
        TimelineItemContent::OtherState(state) => EventBody::State {
            event_type: state.content().event_type().to_string(),
        },
        TimelineItemContent::CallInvite | TimelineItemContent::RtcNotification { .. } => {
            EventBody::Call {
                standing: CallStanding::Started,
            }
        }
        TimelineItemContent::FailedToParseMessageLike { event_type, .. } => {
            EventBody::Unsupported {
                event_type: Some(event_type.to_string()),
            }
        }
        // A link to a space taken away: an `m.space.parent` or `m.space.child` sent again
        // without content, as clients and bridges take one away. ruma requires `via` in it,
        // so the SDK cannot read it and hands it on as a state event that failed to parse
        // (matrix-org/matrix-rust-sdk#7532). As such it stood in the conversation as
        // "Unsupported message", one for every link a room moved between spaces lost. It is
        // what the link it takes away is: a change of that kind to the room's state, which
        // no app draws. Kept among the items as that, and not left out of them, it is where
        // an app looks for it: the line above what is new can stand after it, and the way to
        // what is new finds it when the reader left there (on another device, say). Drop this
        // once ruma or the SDK reads the empty content.
        TimelineItemContent::FailedToParseState { event_type, .. }
            if matches!(
                event_type,
                StateEventType::SpaceParent | StateEventType::SpaceChild
            ) =>
        {
            EventBody::State {
                event_type: event_type.to_string(),
            }
        }
        // Any other state the SDK could not read stays unsupported: it is of a kind ruma
        // knows (one it does not know it reads whatever the content), and some of those
        // change what the room shows (an `m.room.name` without a name takes the name away),
        // which the SDK cannot take in either. Drawn as a change of its kind, it would claim
        // what nobody could read; left out, nothing would say why the room looks other than
        // elsewhere.
        TimelineItemContent::FailedToParseState { event_type, .. } => EventBody::Unsupported {
            event_type: Some(event_type.to_string()),
        },
    }
}

/// Someone as the room knows them; by their Matrix ID alone where it does not.
fn known_as(known: &Known, user: &UserId) -> Person {
    known.people.get(user).cloned().unwrap_or_else(|| Person {
        user_id: user.to_string(),
        display_name: None,
        avatar_url: None,
    })
}

/// Who shared the room's history with the user as they were invited (MSC4268), where that is
/// how this event can be read: as the room knows them, else as their profile came with it.
fn shared_by(event: &EventTimelineItem, known: &Known) -> Option<Person> {
    let forwarder = event.forwarder()?;
    if let Some(person) = known.people.get(forwarder) {
        return Some(person.clone());
    }
    let profile = match event.forwarder_profile() {
        Some(TimelineDetails::Ready(profile)) => Some(profile),
        _ => None,
    };
    Some(Person {
        user_id: forwarder.to_string(),
        display_name: profile.and_then(|p| p.display_name.clone().map(crate::bidi::cleaned)),
        avatar_url: profile.and_then(|p| p.avatar_url.as_ref().map(ToString::to_string)),
    })
}

pub(crate) fn view(item: &SdkItem, own_user: &UserId, known: &Known) -> TimelineItem {
    let id = item.unique_id().0.clone();
    match item.kind() {
        TimelineItemKind::Virtual(VirtualTimelineItem::DateDivider(ts)) => {
            TimelineItem::DateDivider {
                id,
                timestamp: ts.0.into(),
            }
        }
        TimelineItemKind::Virtual(VirtualTimelineItem::ReadMarker) => {
            TimelineItem::ReadMarker { id }
        }
        TimelineItemKind::Virtual(VirtualTimelineItem::TimelineStart) => {
            TimelineItem::TimelineStart { id }
        }
        TimelineItemKind::Event(event) => {
            let profile = match event.sender_profile() {
                TimelineDetails::Ready(profile) => Some(profile),
                _ => None,
            };
            let (edited, reactions, reply_to, names_room) = match event.content() {
                TimelineItemContent::MsgLike(msg) => (
                    matches!(&msg.kind, MsgLikeKind::Message(m) if m.is_edited()),
                    event
                        .reactions()
                        .iter()
                        .map(|(key, senders)| Reaction {
                            key: key.clone(),
                            count: u32::try_from(senders.len()).unwrap_or(u32::MAX),
                            own: senders.contains_key(own_user),
                            by: senders
                                .keys()
                                .map(|sender| known_as(known, sender))
                                .collect(),
                        })
                        .collect(),
                    msg.in_reply_to
                        .as_ref()
                        .map(|reply| reply_preview(reply, own_user)),
                    matches!(&msg.kind, MsgLikeKind::Message(m) if m.mentions().is_some_and(|m| m.room)),
                ),
                _ => (false, Vec::new(), None, false),
            };
            let body = body_now(event, known);
            let effect = effect_of_content(event.content());
            let links = body.links_beside_hidden();
            let mentioned = event.content().as_message().and_then(Message::mentions);
            let typed = body.typed(event.is_editable(), mentioned);
            TimelineItem::Event {
                id,
                event_id: event.event_id().map(ToString::to_string),
                sender: event.sender().to_string(),
                sender_name: profile.and_then(|p| p.display_name.clone().map(crate::bidi::cleaned)),
                sender_name_ambiguous: profile.is_some_and(|p| p.display_name_ambiguous),
                sender_avatar: profile.and_then(|p| p.avatar_url.as_ref().map(ToString::to_string)),
                timestamp: event.timestamp().0.into(),
                is_own: event.is_own(),
                // (Of the body, before it is moved in.)
                emoji_only: crate::emoji_only::emoji_only(&body),
                words: body.words_unlike_text(),
                link_preview: crate::bundled::of(event, &body, &known.sending),
                folds: body.folds(),
                body,
                edited,
                send_state: event.send_state().map(|state| sending(state, known)),
                reactions,
                reply_to,
                forwarded_from: known.origins.of(event),
                thread: thread_of(event),
                // (Not where what it hides cannot be put into the box: corrected from its plain
                // text it would lose that, or tell it.)
                editable: event.is_editable()
                    && (!event.content().is_poll() || event.is_remote_event())
                    && (links.is_none() || typed.is_some()),
                links,
                typed,
                actionable: event.event_id().is_some() && event.can_be_replied_to(),
                highlighted: event.is_highlighted(),
                names_room,
                effect,
                effect_until: effect.map(|_| effect_until(event, &known.clock)),
                shield: Shield::of(event),
                shared_by: shared_by(event, known),
                read_by: readers(event, own_user)
                    .into_iter()
                    .map(|(reader, timestamp)| Reader {
                        person: known_as(known, reader),
                        timestamp,
                    })
                    .collect(),
            }
        }
    }
}

/// What a message says, with what else is known now: how its call stands, and whether the place
/// it shares is still shared, by this device's clock.
fn body_now(event: &EventTimelineItem, known: &Known) -> EventBody {
    let mut body = body_of(event);
    match &mut body {
        EventBody::Call { standing } => *standing = known.calls.standing(event),
        EventBody::LiveLocation { live, until, .. } => {
            let now = known.clock.now();
            let not_stopped = *live
                || event
                    .event_id()
                    .is_some_and(|id| known.not_stopped.contains(id));
            *live = not_stopped && now < *until;
            *until = known.clock.ahead().ours(*until);
        }
        _ => {}
    }
    body
}

/// How far a message of one's own has come.
fn sending(state: &EventSendState, known: &Known) -> SendState {
    match state {
        EventSendState::NotSentYet { .. } => SendState::Sending,
        // (Cut off by a pause, it is sent after the resume: `pause.rs`. Held back for somebody's
        // changed identity, once that is settled, which is asked in the box's place: `held.rs`.)
        EventSendState::SendingFailed { error, .. }
            if cut_off_by_a_pause(error) || crate::held::held_back(error) =>
        {
            SendState::Sending
        }
        EventSendState::SendingFailed {
            error,
            is_recoverable,
        } => {
            let said = crate::NotSentSaid::of_sending(error, known.replaced);
            SendState::Failed {
                message: crate::error::refused_words(error).unwrap_or_else(|| error.to_string()),
                recoverable: *is_recoverable,
                why: said.why,
                server_said: said.server_said,
            }
        }
        EventSendState::Sent { .. } => SendState::Sent,
    }
}

/// The thread under `event`, if answers were given in one.
fn thread_of(event: &EventTimelineItem) -> Option<ThreadSummary> {
    event.content().thread_summary().map(|thread| {
        let latest = match &thread.latest_event {
            TimelineDetails::Ready(event) => Some(event),
            _ => None,
        };
        ThreadSummary {
            replies: thread.num_replies,
            latest_sender: latest.map(|event| {
                name_of(&event.sender_profile)
                    .map_or_else(|| event.sender.to_string(), str::to_owned)
            }),
            latest_text: latest.map(|event| {
                describe(
                    &event.content,
                    &event.sender,
                    name_of(&event.sender_profile),
                )
                .preview()
            }),
        }
    })
}

/// What `event` says, as the apps show it.
fn body_of(event: &EventTimelineItem) -> EventBody {
    let name = name_of(event.sender_profile());
    with_aligned_cells(describe(event.content(), event.sender(), name), event)
}

/// The name someone goes by in a conversation, where the timeline has it.
fn name_of(profile: &TimelineDetails<Profile>) -> Option<&str> {
    match profile {
        TimelineDetails::Ready(profile) => profile.display_name.as_deref(),
        _ => None,
    }
}

fn reply_preview(reply: &InReplyToDetails, own_user: &UserId) -> ReplyPreview {
    let loaded = match &reply.event {
        TimelineDetails::Ready(event) => Some(event),
        _ => None,
    };
    let body = loaded.map(|event| {
        let name = name_of(&event.sender_profile);
        describe(&event.content, &event.sender, name)
    });
    ReplyPreview {
        event_id: reply.event_id.to_string(),
        sender: loaded.map(|event| {
            name_of(&event.sender_profile).map_or_else(
                || event.sender.to_string(),
                |name| crate::bidi::cleaned(name.to_owned()),
            )
        }),
        text: body.as_ref().map(EventBody::preview),
        picture: loaded
            .zip(body.as_ref())
            .and_then(|(event, body)| SmallPicture::of(body, event.sender == own_user)),
    }
}

/// How many times the message a reply answers is asked for, at most (`load_answered_messages`).
const ANSWERED_ASKS: u8 = 3;

/// One reply can still look unavailable across several updates (e.g. read receipts)
/// before its scheduled fetch has even started. The task owns the guard until the
/// SDK has finished, so those updates do not consume the remaining attempts.
#[derive(Default)]
struct ReplyLoads {
    attempts: u8,
    running: Weak<()>,
}

impl ReplyLoads {
    fn start(&mut self) -> Option<Arc<()>> {
        if self.attempts >= ANSWERED_ASKS || self.running.strong_count() > 0 {
            return None;
        }
        let guard = Arc::new(());
        self.running = Arc::downgrade(&guard);
        self.attempts += 1;
        Some(guard)
    }
}

/// Has the SDK load the messages that replies in `items` answer, where it has not done so
/// by itself. The loaded message arrives as an update of the reply. Asked again where the
/// reply stands without it once more, up to [`ANSWERED_ASKS`] times: the SDK makes the item of
/// an event that comes again anew, without what was loaded for it. So it does with one's own
/// reply, which the send queue puts in the room's cache and the sync brings again (vendor/
/// README.md): sent from a part of the room around an older message, to that message, it stood
/// at the latest as an answer to "an earlier message" for good (asaroton, 12 December 2026).
fn load_answered_messages(
    timeline: &Arc<Timeline>,
    items: &Vector<Arc<SdkItem>>,
    asked: &mut HashMap<OwnedEventId, ReplyLoads>,
) {
    for item in items {
        let Some(event) = item.as_event() else {
            continue;
        };
        let TimelineItemContent::MsgLike(message) = event.content() else {
            continue;
        };
        let unloaded = message
            .in_reply_to
            .as_ref()
            .is_some_and(|reply| matches!(reply.event, TimelineDetails::Unavailable));
        // Not while it is the user's own sent reply that the server has not echoed back yet: the
        // SDK loads for a remote event only, and refuses the asking. (A reply
        // written in an older part of the room, to a message that the latest does not hold,
        // went without what it answers on Synapse, whose echo comes later.)
        if !event.is_remote_event() {
            continue;
        }
        let Some(event_id) = event.event_id().filter(|_| unloaded) else {
            continue;
        };
        if let Some(guard) = asked.entry(event_id.to_owned()).or_default().start() {
            let (timeline, event_id) = (timeline.clone(), event_id.to_owned());
            matrix_sdk::executor::spawn(async move {
                if let Err(e) = timeline.fetch_details_for_event(&event_id).await {
                    tracing::debug!("could not load the message {event_id} answers: {e}");
                }
                drop(guard);
            });
        }
    }
}

/// Whose read receipts on an event are shown, each with when it was given (as far as the
/// receipt says): everyone's but the user's own. That includes the sender's on their own
/// latest message, as in Element: it says how far they have come themselves, among those
/// who have read up to there. The latest first, as Element X lists them; a receipt without
/// a time after those with one, in the order the SDK has them.
fn readers<'a>(
    event: &'a EventTimelineItem,
    own_user: &UserId,
) -> Vec<(&'a OwnedUserId, Option<u64>)> {
    let mut readers: Vec<_> = event
        .read_receipts()
        .iter()
        .filter(|(reader, _)| *reader != own_user)
        .map(|(reader, receipt)| (reader, receipt.ts.map(|ts| ts.0.into())))
        .collect();
    // (Stable: those read at the same moment keep the SDK's order.)
    readers.sort_by_key(|(_, timestamp)| std::cmp::Reverse(*timestamp));
    readers
}

/// What a timeline has learned beyond what its items say: those who read or reacted to
/// them, where its forwarded messages were first written, how the calls stand that its
/// words of calls started, whether its room has been replaced by a new one (what is
/// refused there is refused because of that: `NotSentSaid::of_sending`), and how far this
/// device's clock is off, with the shared places that are over by that clock alone.
#[derive(Default)]
pub(crate) struct Known {
    people: HashMap<OwnedUserId, Person>,
    origins: Origins,
    calls: CallItems,
    sending: crate::bundled::Sending,
    replaced: bool,
    clock: Arc<Clock>,
    not_stopped: HashSet<OwnedEventId>,
}

/// The rendered rows of one open timeline. The SDK replaces an item's `Arc` on every edit,
/// including changes to receipts, profiles and encryption. Its ID can survive a replacement.
struct Views {
    own_user: OwnedUserId,
    known: Known,
    rows: HashMap<usize, CachedView>,
}

struct CachedView {
    // Keeps the allocation's address unique even if the SDK drops the item between snapshots.
    source: Weak<SdkItem>,
    shown: Arc<TimelineItem>,
    seen: bool,
}

impl Views {
    fn new(own_user: OwnedUserId) -> Self {
        Self {
            own_user,
            known: Known::default(),
            rows: HashMap::new(),
        }
    }

    async fn learn(&mut self, room: &Room, items: &Vector<Arc<SdkItem>>) {
        let known = &mut self.known;
        let previous_people = known.people.len();
        learn_readers(room, items, &self.own_user, &mut known.people).await;
        let origins_changed = known.origins.learn(room, items).await;
        let replaced = room.is_tombstoned();
        let replaced_now = replaced != known.replaced;
        known.replaced = replaced;
        if known.people.len() != previous_people || origins_changed || replaced_now {
            self.rows.clear();
        }
        known.calls.learn(room, items).await;
        known.sending.learn(room, items).await;
        known.clock = clock::of(&room.client());
        known.not_stopped = if known.clock.ahead().is_none() {
            HashSet::new()
        } else {
            let over_here = items
                .iter()
                .filter_map(|item| item.as_event())
                .filter(|event| {
                    let share = event.content().as_live_location_state();
                    share.is_some_and(|share| !share.is_live())
                })
                .filter_map(|event| Some((event.event_id()?.to_owned(), event.sender().to_owned())))
                .collect();
            crate::live_locations::not_stopped(room, over_here).await
        };
    }

    fn render(&mut self, kept: Vec<&Arc<SdkItem>>) -> Vec<Arc<TimelineItem>> {
        let mut shown = Vec::with_capacity(kept.len());
        for item in kept {
            let address = Arc::as_ptr(item).addr();
            if let Some(row) = self.rows.get_mut(&address) {
                debug_assert_eq!(row.source.as_ptr(), Arc::as_ptr(item));
                row.seen = true;
                shown.push(row.shown.clone());
                continue;
            }
            let row = Arc::new(view(item, &self.own_user, &self.known));
            // A call can end and a live location can expire without any SDK item changing.
            // Re-read both even when a resend brings exactly the same items.
            if !matches!(
                row.as_ref(),
                TimelineItem::Event {
                    body: EventBody::Call { .. } | EventBody::LiveLocation { .. },
                    ..
                }
            ) {
                self.rows.insert(
                    address,
                    CachedView {
                        source: Arc::downgrade(item),
                        shown: row.clone(),
                        seen: true,
                    },
                );
            }
            shown.push(row);
        }
        self.rows.retain(|_, row| std::mem::take(&mut row.seen));
        shown
    }
}

/// Looks up the names and pictures of people who have read something in `items` and are
/// not in `people` yet.
async fn learn_readers(
    room: &Room,
    items: &Vector<Arc<SdkItem>>,
    own_user: &UserId,
    people: &mut HashMap<OwnedUserId, Person>,
) {
    for event in items.iter().filter_map(|item| item.as_event()) {
        // And of those who reacted to it, who are named where the reaction is looked at.
        let mut wanted: Vec<OwnedUserId> = readers(event, own_user)
            .into_iter()
            .map(|(reader, _)| reader.clone())
            .collect();
        if let TimelineItemContent::MsgLike(_) = event.content() {
            for by in event.reactions().values() {
                wanted.extend(by.keys().cloned());
            }
        }
        for reader in &wanted {
            if people.contains_key(reader) {
                continue;
            }
            // Someone the room does not know yet is asked about again next time.
            if let Ok(Some(member)) = room.get_member_no_sync(reader).await {
                people.insert(reader.clone(), Person::of(&member));
            }
        }
    }
}

/// The transaction ID an event was sent under, where the server passed it back to the
/// device that sent it.
fn sent_under(event: &EventTimelineItem) -> Option<OwnedTransactionId> {
    #[derive(Deserialize)]
    struct Unsigned {
        transaction_id: Option<OwnedTransactionId>,
    }
    event
        .original_json()?
        .get_field::<Unsigned>("unsigned")
        .ok()??
        .transaction_id
}

/// What an interface gets to see of the timeline. A message of the user's own can be in
/// it twice for good: as it was sent and, still "sending", as the local copy that the sent
/// one should have replaced. The SDK's send queue and its sync both put the message in,
/// and their changes can reach the timeline in the wrong order (matrix-org/matrix-rust-sdk
/// issue 7432). Such a local copy is left out here; `hidden` remembers which ones, so
/// that each is logged once. What this device sent stands in the order in which it was
/// sent, whatever the SDK has made of it for the moment (see [`SentOrder`]).
fn snapshot(
    items: &Vector<Arc<SdkItem>>,
    views: &mut Views,
    hidden: &mut HashSet<OwnedTransactionId>,
    sent_order: &SentOrder,
    left_at: Option<&EventId>,
) -> Vec<Arc<TimelineItem>> {
    let sent: HashSet<OwnedTransactionId> = items
        .iter()
        .filter_map(|item| item.as_event().filter(|e| e.is_remote_event()))
        .filter_map(sent_under)
        .collect();
    let mut kept: Vec<&Arc<SdkItem>> = items
        .iter()
        .filter(|item| {
            let leftover = item
                .as_event()
                .and_then(EventTimelineItem::transaction_id)
                .filter(|transaction| sent.contains(*transaction));
            if let Some(transaction) = leftover
                && hidden.insert(transaction.to_owned())
            {
                tracing::warn!(%transaction, "left out the local copy of a message that is also there as sent");
            }
            leftover.is_none()
        })
        .collect();
    sent_order.restore(&mut kept);
    with_new_line(views.render(kept), left_at)
}

/// The order in which the server took what this device sent in a room, for as long as its
/// timeline is open.
///
/// The SDK's send queue sends one message at a time, so the server has them in the order
/// in which it took them, and that order is known here before sync says anything. The SDK
/// loses it for a moment: its send queue puts each message into the room's events when the
/// server has taken it, and when the same message then comes back through sync, alone or
/// with other messages of the user's own, the SDK takes it out and adds it again at the
/// end. A message that the server took after it, and that sync has not brought yet, is
/// then above it: two messages written right after each other change places until the
/// next sync answer (matrix-org/matrix-rust-sdk#6398, fix pending in #7418). Our copy of
/// the SDK keeps them in order since 2026-12-02 (vendor/README.md); this stays as a second
/// guard, and is how a message is known to be sent from here (`note_sent_here`).
#[derive(Default)]
struct SentOrder {
    /// The items that were seen as a copy of something being sent, by the SDK's ID for
    /// the item, which stays when the sent message takes the copy's place.
    echoes: HashSet<String>,
    /// The events the server took from this device, each with its place among them.
    places: HashMap<OwnedEventId, usize>,
}

impl SentOrder {
    /// Takes note of the items that a change brings into the timeline.
    fn note_change(&mut self, change: &VectorDiff<Arc<SdkItem>>) {
        match change {
            VectorDiff::Append { values } | VectorDiff::Reset { values } => self.note(values),
            VectorDiff::PushFront { value }
            | VectorDiff::PushBack { value }
            | VectorDiff::Insert { value, .. }
            | VectorDiff::Set { value, .. } => self.note(std::iter::once(value)),
            VectorDiff::Clear
            | VectorDiff::PopFront
            | VectorDiff::PopBack
            | VectorDiff::Remove { .. }
            | VectorDiff::Truncate { .. } => {}
        }
    }

    /// Takes note of items in the order in which the timeline has them: which of them are
    /// being sent, and which of those the server has taken.
    fn note<'a>(&mut self, items: impl IntoIterator<Item = &'a Arc<SdkItem>>) {
        for item in items {
            let Some(event) = item.as_event() else {
                continue;
            };
            let id = &item.unique_id().0;
            if event.is_local_echo() {
                self.echoes.insert(id.clone());
            }
            if let Some(event_id) = event.event_id()
                && self.echoes.contains(id)
                && !self.places.contains_key(event_id)
            {
                self.places.insert(event_id.to_owned(), self.places.len());
                note_sent_here(event_id);
            }
        }
    }

    /// Puts what this device sent back in the order in which the server took it. Only
    /// those items change places, among the places they have: everything else stays
    /// where the SDK has it.
    fn restore(&self, items: &mut [&Arc<SdkItem>]) {
        if self.places.is_empty() {
            return;
        }
        let place = |item: &Arc<SdkItem>| self.places.get(item.as_event()?.event_id()?).copied();
        let slots: Vec<usize> = (0..items.len())
            .filter(|at| place(items[*at]).is_some())
            .collect();
        if slots.iter().map(|at| place(items[*at])).is_sorted() {
            return;
        }
        let mut sent: Vec<&Arc<SdkItem>> = slots.iter().map(|at| items[*at]).collect();
        sent.sort_by_key(|item| place(item));
        for (at, item) in slots.into_iter().zip(sent) {
            items[at] = item;
        }
    }
}

/// The ID of the line that this core draws above what is new.
const NEW_LINE: &str = "new-line";

/// Puts the line above what is new where the reader left the conversation: right after
/// the event they had read up to, if that is among the items and something follows it;
/// and under what they wrote themselves right after it, which is never new to them.
///
/// The SDK draws such a line too, but when the event is not in the first batch of a
/// timeline it puts the line at the top of that batch and leaves it there as older
/// events are loaded above it, which is somewhere in the middle of what is new. Where
/// the place the reader left at is known, the SDK's line is taken out and this one put
/// in; where it is not (they never left this conversation yet), the SDK's stays, under
/// their latest read receipt, unless the room was opened without one: then this one goes
/// under their own latest event (`Left::under_own_latest`). (The
/// SDK's goes under the reader's own messages too. This one did not: a message of their
/// own, sent with the conversation open, came in under a line, and two pictures pushed
/// that line out of sight, where "Jump to first unread" led to it, 2 December 2026.)
fn with_new_line(
    mut shown: Vec<Arc<TimelineItem>>,
    left_at: Option<&EventId>,
) -> Vec<Arc<TimelineItem>> {
    let Some(left_at) = left_at else {
        return shown;
    };
    shown.retain(|item| !matches!(item.as_ref(), TimelineItem::ReadMarker { .. }));
    if let Some(at) = read_up_to(&shown, left_at)
        && at + 1 < shown.len()
    {
        shown.insert(
            at + 1,
            Arc::new(TimelineItem::ReadMarker {
                id: NEW_LINE.to_owned(),
            }),
        );
    }
    shown
}

/// Where among `shown` the reader has read up to, as one of them: the event they left the
/// conversation at, or the last of their own messages that follow it with nothing of
/// anyone else's in between. None where that event is not among them.
fn read_up_to(shown: &[Arc<TimelineItem>], left_at: &EventId) -> Option<usize> {
    let at = shown.iter().position(|item| {
        matches!(item.as_ref(), TimelineItem::Event { event_id: Some(id), .. } if id == left_at.as_str())
    })?;
    let mut read = at;
    for (index, item) in shown.iter().enumerate().skip(at + 1) {
        match item.as_ref() {
            TimelineItem::Event { is_own: true, .. } => read = index,
            TimelineItem::Event { .. } => break,
            _ => {}
        }
    }
    Some(read)
}

/// What the reader has seen come in, where all that stands under the line above what is new
/// came while they had the end of the conversation before them (since `since`, in
/// milliseconds since the Unix epoch): the last of `shown`, which the line goes under. None
/// where something under it was there before they looked: that stays marked as new for as
/// long as they are here, unless it is nothing they are shown ([`EventBody::untold`]: something
/// pinned meanwhile kept the line over the message that came after it). (Not a message of the reader's own that is not among the room's
/// events yet: see `Left::own_read`.)
fn seen_come_in(shown: &[Arc<TimelineItem>], since: u64) -> Option<OwnedEventId> {
    let line = shown
        .iter()
        .position(|item| matches!(item.as_ref(), TimelineItem::ReadMarker { .. }))?;
    let mut last = None;
    for item in &shown[line + 1..] {
        if let TimelineItem::Event {
            event_id: Some(event),
            timestamp,
            is_own,
            body,
            send_state: None,
            ..
        } = item.as_ref()
        {
            if !is_own && *timestamp < since && !body.untold() {
                return None;
            }
            last = Some(event);
        }
    }
    <&EventId>::try_from(last?.as_str())
        .ok()
        .map(ToOwned::to_owned)
}

/// How many users one check fetches keys for: a bound for rooms full of bridged users, who
/// have no devices at all.
const MAX_KEY_REFRESHES: usize = 10;
/// Above this many joined members the search for members without a known device is skipped.
const MAX_MEMBERS_FOR_DEVICE_CHECK: usize = 200;

/// Whose keys to fetch again before the next message is encrypted.
///
/// A sender encrypts only for the devices it knows of, and relies on its server to say when
/// someone's devices change. Synapse before 1.166 does not say so over sliding sync when a
/// user starts sharing a room with us: someone who got their device while
/// merely invited, and then joined, would be sent messages that device can never read. Asking
/// again about people who just joined, and about members we know no device of, closes
/// that gap for the price of a request or two when a conversation starts.
#[derive(Debug)]
struct Recipients {
    /// Users seen joining since the last check.
    joined: Mutex<HashSet<OwnedUserId>>,
    /// Whether to look for members without any known device; once per open timeline.
    check_members: AtomicBool,
}

impl Recipients {
    fn new() -> Self {
        Self {
            joined: Mutex::new(HashSet::new()),
            check_members: AtomicBool::new(true),
        }
    }

    /// Records the users of join events that are in `items` but not yet in `seen`.
    fn note_joins(&self, items: &Vector<Arc<SdkItem>>, seen: &mut HashSet<String>, own: &UserId) {
        for item in items {
            let Some(event) = item.as_event() else {
                continue;
            };
            let TimelineItemContent::MembershipChange(change) = event.content() else {
                continue;
            };
            let joined = matches!(
                change.change(),
                Some(
                    MembershipChange::Joined
                        | MembershipChange::InvitationAccepted
                        | MembershipChange::KnockAccepted
                )
            );
            if joined && change.user_id() != own && seen.insert(item.unique_id().0.clone()) {
                self.joined
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .insert(change.user_id().to_owned());
            }
        }
    }

    /// Fetches the keys of the users recorded since the last call, and the first time also
    /// of joined members we know no device of. Failures are logged, not returned: the
    /// message is still sent, to the devices we do know.
    async fn refresh(&self, room: &Room) {
        let mut users: Vec<OwnedUserId> = self
            .joined
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .drain()
            .collect();
        let check_members = self.check_members.swap(false, Ordering::Relaxed);
        if users.is_empty() && !check_members {
            return;
        }
        if !matches!(
            room.latest_encryption_state().await,
            Ok(EncryptionState::Encrypted)
        ) {
            return;
        }
        let client = room.client();
        let encryption = client.encryption();
        if check_members
            && let Ok(members) = room.members(RoomMemberships::JOIN).await
            && members.len() <= MAX_MEMBERS_FOR_DEVICE_CHECK
        {
            for member in &members {
                let user = member.user_id();
                if Some(user) == client.user_id() || users.iter().any(|u| u == user) {
                    continue;
                }
                let known = encryption
                    .get_user_devices(user)
                    .await
                    .map_or(0, |d| d.devices().count());
                if known == 0 {
                    users.push(user.to_owned());
                }
            }
        }
        for user in users.into_iter().take(MAX_KEY_REFRESHES) {
            if let Err(e) = encryption.request_user_identity(&user).await {
                tracing::warn!("could not refresh the device list of {user}: {e}");
            }
        }
    }
}

/// Someone a message points at: who they are, and the words that stand for them in the
/// message as written, such as `@Grace`.
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, Deserialize)]
pub struct Mention {
    pub user_id: String,
    pub text: String,
}

/// What kind of message was written.
#[derive(Debug, PartialEq)]
enum Kind {
    /// An ordinary message, its Markdown made into formatting.
    Text,
    /// Something the sender does (`/me waves`), which reads as "* Ann waves".
    Emote,
    /// The same, all of it hidden until its reader asks for it (`/spoiler`).
    Hidden,
    /// A message sent exactly as written, its Markdown left alone (`/plain`).
    Plain,
}

/// A message as it was meant: what a slash at its start asked for is done and taken off.
#[derive(Debug, PartialEq)]
struct Said {
    kind: Kind,
    /// What it reads as without formatting.
    body: String,
    /// The same, to be read as Markdown.
    markdown: String,
}

/// The faces that a command puts before what was written, as other clients have them:
/// the command, the face, and the face written so that Markdown leaves it whole.
const FACES: [(&str, &str, &str); 4] = [
    ("shrug", r"¯\_(ツ)_/¯", r"¯\\\_(ツ)\_/¯"),
    ("tableflip", "(╯°□°）╯︵ ┻━┻", "(╯°□°）╯︵ ┻━┻"),
    ("unflip", "┬──┬ ノ( ゜-゜ノ)", "┬──┬ ノ( ゜-゜ノ)"),
    ("lenny", "( ͡° ͜ʖ ͡°)", "( ͡° ͜ʖ ͡°)"),
];

/// Reads what was written as the other clients do. A message that starts with a slash
/// and a word is a command: `/me` for something one does, `/slap` for the one thing mIRC
/// had everyone do to one another, `/plain` for a message without
/// formatting, `/spoiler` for one that is hidden until its reader asks for it, `/shrug`, `/tableflip`, `/unflip` and `/lenny` for a face before the
/// words. Two slashes send what follows the first as an ordinary message, for one that
/// has to start with a slash. Any other command is refused, since sending it as written
/// is never what was meant; a path such as `/etc/hosts` is no command and is sent as it is.
fn said(text: &str) -> Result<Said> {
    let ordinary = |words: &str| Said {
        kind: Kind::Text,
        body: words.to_owned(),
        markdown: words.to_owned(),
    };
    let Some(after) = text.strip_prefix('/') else {
        return Ok(ordinary(text));
    };
    if after.starts_with('/') {
        return Ok(ordinary(after));
    }
    let (command, rest) = match after.find(char::is_whitespace) {
        Some(at) => (&after[..at], after[at..].trim_start()),
        None => (after, ""),
    };
    if command.is_empty() || !command.chars().all(|c| c.is_ascii_alphabetic()) {
        return Ok(ordinary(text));
    }
    let command = command.to_ascii_lowercase();
    if let Some((_, face, written)) = FACES.iter().find(|(name, ..)| *name == command) {
        let then = |face: &str| {
            if rest.is_empty() {
                face.to_owned()
            } else {
                format!("{face} {rest}")
            }
        };
        return Ok(Said {
            kind: Kind::Text,
            body: then(face),
            markdown: then(written),
        });
    }
    // An effect: its emoji after the words, which plays it in smaltino and in Element alike.
    if let Some(effect) = effect_command(&command) {
        let emoji = EFFECT_EMOJI
            .iter()
            .find(|(one, _)| *one == effect)
            .map_or("", |(_, emoji)| emoji[0]);
        let body = if rest.is_empty() {
            emoji.to_owned()
        } else {
            format!("{rest} {emoji}")
        };
        return Ok(Said {
            kind: Kind::Text,
            markdown: body.clone(),
            body,
        });
    }
    let kind = match command.as_str() {
        "me" | "slap" => Kind::Emote,
        "plain" => Kind::Plain,
        "spoiler" => Kind::Hidden,
        _ => return Err(Error::UnknownCommand(command)),
    };
    if rest.is_empty() {
        return Err(Error::NothingSaid(command));
    }
    // What mIRC made of it, word for word: said in English whatever the app's language,
    // as it is read by everyone in the room.
    if command == "slap" {
        let done = format!("slaps {rest} around a bit with a large trout");
        return Ok(Said {
            kind,
            body: done.clone(),
            markdown: done,
        });
    }
    Ok(Said {
        kind,
        body: rest.to_owned(),
        markdown: rest.to_owned(),
    })
}

/// The words after `/spoiler`, where `text` begins with that.
fn asks_to_hide(text: &str) -> Option<&str> {
    let after = text.strip_prefix('/')?;
    let (command, words) = after.split_at(after.find(char::is_whitespace).unwrap_or(after.len()));
    command
        .eq_ignore_ascii_case("spoiler")
        .then(|| words.trim_start())
}

/// The effect a command asks for: by its name, or by the name Element gives it.
fn effect_command(command: &str) -> Option<Effect> {
    Some(match command {
        "confetti" => Effect::Confetti,
        "fireworks" => Effect::Fireworks,
        "snow" | "snowfall" => Effect::Snow,
        "hearts" => Effect::Hearts,
        "balloons" => Effect::Balloons,
        "bubbles" => Effect::Bubbles,
        _ => return None,
    })
}

/// The content of a message that was written: a command at its start is done (see
/// [`said`]), Markdown becomes formatting, and each mention becomes an entry in the
/// message's `m.mentions`, which is what makes their client ring, and its words a link to
/// the person, which clients show as a pill: where they stand as a word of their own,
/// outside code and links (see [`chosen_html`]). A name of one of `people` written with an
/// "@" is such a mention too, though it was not chosen as one (see [`named_html`]). Each
/// `:name:` of one of `emoticons` is shown as its picture. The plain text stays as written, but
/// for what [`with_formatting`] leaves out of it.
pub(crate) fn compose(
    text: &str,
    mentions: &[Mention],
    emoticons: &[PackImage],
    people: &[Nameable],
) -> Result<RoomMessageEventContentWithoutRelation> {
    let Said {
        kind,
        body,
        markdown,
    } = said(text)?;
    // "@room" as a word of its own is meant for everyone; whether they hear of it is for
    // the room's rules to say, which ask that the sender may notify the room.
    let everyone = body
        .split(|c: char| c.is_whitespace() || matches!(c, ',' | '.' | ':' | ';' | '!' | '?' | '|'))
        .any(|word| word == "@room");
    let (body, formatted) = match kind {
        Kind::Plain => (body, None),
        Kind::Text | Kind::Emote => with_formatting(body, &markdown, false),
        Kind::Hidden => with_formatting(body, &markdown, true),
    };
    let as_written = matches!(kind, Kind::Plain);
    let msgtype = match (kind, formatted) {
        (Kind::Emote, Some(formatted)) => {
            MessageType::Emote(EmoteMessageEventContent::html(body, formatted.body))
        }
        (Kind::Emote, None) => MessageType::Emote(EmoteMessageEventContent::plain(body)),
        (_, Some(formatted)) => {
            MessageType::Text(TextMessageEventContent::html(body, formatted.body))
        }
        (_, None) => MessageType::Text(TextMessageEventContent::plain(body)),
    };
    // (What is sent as written is left as written.) The mentions that were chosen go
    // before the names that were typed: a name in one of their links is not looked at.
    let (msgtype, named) = if as_written {
        (msgtype, Vec::new())
    } else {
        let (msgtype, named) = with_names(with_chosen(msgtype, mentions), people);
        (with_emoticons(msgtype, emoticons), named)
    };
    let mut content = RoomMessageEventContentWithoutRelation::new(msgtype);
    let mentioned: Vec<OwnedUserId> = mentions
        .iter()
        .filter_map(|m| UserId::parse(&m.user_id).ok())
        .chain(named)
        .collect();
    if !mentioned.is_empty() || everyone {
        let mut mentions = Mentions::with_user_ids(mentioned);
        mentions.room = everyone;
        content = content.add_mentions(mentions);
    }
    Ok(content)
}

/// What was typed as `body` as it goes, plain and formatted: `markdown` made into formatting,
/// if it has any, and all of it hidden where that is asked for (`hide`). The plain text stays as
/// typed but for what it hides, which it does not say (`spoilers.rs`), and the marks of an
/// underlining, which Markdown has none for (`underline.rs`).
pub(crate) fn with_formatting(
    body: String,
    markdown: &str,
    hide: bool,
) -> (String, Option<FormattedBody>) {
    if let Some(hiding) = crate::spoilers::hiding(markdown, hide) {
        // (Where the two are not the same, a face stands before the same words in both.)
        let there = |at: usize| (at + body.len()).saturating_sub(markdown.len());
        let parts: Vec<_> = hiding
            .parts
            .iter()
            .map(|part| there(part.start)..there(part.end))
            .collect();
        let (mut cuts, html) = crate::underline::marked(&body, &hiding.html)
            .unwrap_or_else(|| (Vec::new(), hiding.html));
        cuts.extend(
            hiding
                .cuts
                .iter()
                .map(|cut| there(cut.start)..there(cut.end)),
        );
        let plain = crate::spoilers::replaced(&body, &parts, &cuts);
        return (plain, Some(FormattedBody::html(html)));
    }
    let Some(formatted) = FormattedBody::markdown(crate::quotes::ended(markdown)) else {
        return (body, None);
    };
    match crate::underline::sent(&body, &formatted.body) {
        Some((plain, html)) => (plain, Some(FormattedBody::html(html))),
        None => (body, Some(formatted)),
    }
}

/// The HTML an app would show of `typed` once it is sent, to see what comes of it: that of its
/// words where it has no formatting.
pub(crate) fn made_of(typed: &str) -> String {
    let (_, formatted) = with_formatting(typed.to_owned(), typed, false);
    safe_html(formatted.as_ref()).unwrap_or_else(|| plain_html(typed))
}

/// The first link in what is being written, whose page a preview may be asked of: as
/// [`first_link`](crate::previews::first_link), but none that will be hidden.
pub fn first_link_written(text: &str) -> Option<String> {
    if asks_to_hide(text).is_some() {
        return None;
    }
    crate::previews::first_link(&crate::spoilers::in_sight(text))
}

/// The emoji of one's own (custom emoji) that can be written in `room`, if `text` names
/// any as `:name:`: only then are the room's packs asked of the server. A pack that cannot
/// be read leaves the names as they were written.
pub(crate) async fn emoticons_for(text: &str, room: &matrix_sdk::Room) -> Vec<PackImage> {
    let names_one = text.split(':').skip(1).any(|part| {
        !part.is_empty()
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    });
    if !names_one {
        return Vec::new();
    }
    let client = room.client();
    match Packs(&client)
        .of_room(room.room_id().as_str(), EMOTICON)
        .await
    {
        Ok(packs) => packs.into_iter().flat_map(|pack| pack.images).collect(),
        Err(e) => {
            tracing::warn!("the emoji of {} could not be read: {e}", room.room_id());
            Vec::new()
        }
    }
}

/// A message with each `:name:` of one of `emoticons` in its formatting as that picture,
/// as MSC2545 has it: an `img` with `data-mx-emoticon`, its name as what it stands for. The
/// plain text keeps the names. Nothing changes where none is named.
fn with_emoticons(msgtype: MessageType, emoticons: &[PackImage]) -> MessageType {
    if emoticons.is_empty() {
        return msgtype;
    }
    let pictured = |body: &str, formatted: Option<&FormattedBody>| {
        let html = match formatted.filter(|f| f.format == MessageFormat::Html) {
            Some(formatted) => formatted.body.clone(),
            None => plain_html(body),
        };
        pictured_html(&html, emoticons).map(FormattedBody::html)
    };
    match msgtype {
        MessageType::Text(mut text) => {
            if let Some(html) = pictured(&text.body, text.formatted.as_ref()) {
                text.formatted = Some(html);
            }
            MessageType::Text(text)
        }
        MessageType::Emote(mut emote) => {
            if let Some(html) = pictured(&emote.body, emote.formatted.as_ref()) {
                emote.formatted = Some(html);
            }
            MessageType::Emote(emote)
        }
        other => other,
    }
}

/// Plain text as HTML that says the same.
fn plain_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\n', "<br />")
}

/// `html` with each `:name:` of one of `emoticons` in its text as that picture, but not in
/// code; nothing if there was none.
fn pictured_html(html: &str, emoticons: &[PackImage]) -> Option<String> {
    let mut out = String::with_capacity(html.len());
    let mut changed = false;
    let mut in_code = 0usize;
    let mut rest = html;
    while !rest.is_empty() {
        if rest.starts_with('<') {
            let end = rest.find('>').map_or(rest.len(), |at| at + 1);
            let tag = rest[..end].to_ascii_lowercase();
            if tag.starts_with("<code") || tag.starts_with("<pre") {
                in_code += 1;
            } else if tag.starts_with("</code") || tag.starts_with("</pre") {
                in_code = in_code.saturating_sub(1);
            }
            out.push_str(&rest[..end]);
            rest = &rest[end..];
            continue;
        }
        let end = rest.find('<').unwrap_or(rest.len());
        let (text, after) = rest.split_at(end);
        if in_code == 0 {
            changed |= pictured_text(text, emoticons, &mut out);
        } else {
            out.push_str(text);
        }
        rest = after;
    }
    changed.then_some(out)
}

/// Writes `text` to `out` with each `:name:` of one of `emoticons` as that picture; says
/// whether there was one.
fn pictured_text(text: &str, emoticons: &[PackImage], out: &mut String) -> bool {
    let mut changed = false;
    let mut rest = text;
    while let Some(colon) = rest.find(':') {
        out.push_str(&rest[..colon]);
        let after = &rest[colon + 1..];
        let length = after
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'))
            .unwrap_or(after.len());
        let name = &after[..length];
        if length > 0
            && after[length..].starts_with(':')
            && let Some(image) = emoticons.iter().find(|image| image.name == name)
        {
            let url = image.url.replace('"', "&quot;");
            let _ = write!(
                out,
                r#"<img data-mx-emoticon src="{url}" alt=":{name}:" title=":{name}:" height="32" />"#
            );
            rest = &after[length + 1..];
            changed = true;
            continue;
        }
        out.push(':');
        rest = after;
    }
    out.push_str(rest);
    changed
}

/// Someone in a room whose name may stand in a message (see [`named_html`]).
#[derive(Clone, Debug)]
pub(crate) struct Nameable {
    pub(crate) user_id: OwnedUserId,
    /// The name they go by in the room, if they chose one.
    pub(crate) name: Option<String>,
    /// The user themself: never pointed at, but a name they share with someone else is
    /// not taken for that one's.
    pub(crate) own: bool,
}

/// How long a message waits at most for the room's members to be fetched, to know which
/// names in it stand for someone: after that it goes with the members the device knows.
const MEMBERS_WAIT: Duration = Duration::from_secs(5);

/// The joined members of `room`, if `text` has an "@" before a word: only then are they
/// looked up. Those the device knows, and all of them once the server has been asked,
/// which is done the first time if need be.
pub(crate) async fn nameable_for(text: &str, room: &Room) -> Vec<Nameable> {
    let names_one = text
        .split('@')
        .skip(1)
        .any(|after| after.starts_with(|c: char| !c.is_whitespace()));
    if !names_one {
        return Vec::new();
    }
    let members = if room.are_members_synced() {
        room.members_no_sync(RoomMemberships::JOIN).await
    } else {
        match timeout(room.members(RoomMemberships::JOIN), MEMBERS_WAIT).await {
            Ok(Ok(members)) => Ok(members),
            Ok(Err(_)) | Err(_) => room.members_no_sync(RoomMemberships::JOIN).await,
        }
    };
    let own = room.own_user_id();
    match members {
        Ok(members) => members
            .iter()
            .map(|member| Nameable {
                user_id: member.user_id().to_owned(),
                name: member
                    .display_name()
                    .map(|name| crate::bidi::cleaned(name.to_owned())),
                own: member.user_id() == own,
            })
            .collect(),
        Err(e) => {
            tracing::warn!("the members of {} could not be read: {e}", room.room_id());
            Vec::new()
        }
    }
}

/// A message with the words of each of `mentions`, which were chosen from the names
/// offered while writing, made into a link to its person in its formatting (see
/// [`chosen_html`]). Unchanged where none stands as a word of its own.
fn with_chosen(msgtype: MessageType, mentions: &[Mention]) -> MessageType {
    if mentions.is_empty() {
        return msgtype;
    }
    with_mentions_in_html(msgtype, |html| chosen_html(html, mentions)).0
}

/// A message with each name of one of `people` that is written with an "@" made into a
/// mention of them, in its formatting (see [`named_html`]), and who they are. Unchanged,
/// and no one, where none is named.
fn with_names(msgtype: MessageType, people: &[Nameable]) -> (MessageType, Vec<OwnedUserId>) {
    if people.is_empty() {
        return (msgtype, Vec::new());
    }
    with_mentions_in_html(msgtype, |html| named_html(html, people))
}

/// A message with its formatting as `mentioned` makes it of the formatting it has (or of its
/// plain text as HTML, where it has none), and who that points at. Unchanged, and no one,
/// where `mentioned` finds no one.
fn with_mentions_in_html(
    msgtype: MessageType,
    mentioned: impl Fn(&str) -> Option<(String, Vec<OwnedUserId>)>,
) -> (MessageType, Vec<OwnedUserId>) {
    let named = |body: &str, formatted: Option<&FormattedBody>| {
        let html = match formatted.filter(|f| f.format == MessageFormat::Html) {
            Some(formatted) => formatted.body.clone(),
            None => plain_html(body),
        };
        mentioned(&html)
    };
    match msgtype {
        MessageType::Text(mut text) => match named(&text.body, text.formatted.as_ref()) {
            Some((html, who)) => {
                text.formatted = Some(FormattedBody::html(html));
                (MessageType::Text(text), who)
            }
            None => (MessageType::Text(text), Vec::new()),
        },
        MessageType::Emote(mut emote) => match named(&emote.body, emote.formatted.as_ref()) {
            Some((html, who)) => {
                emote.formatted = Some(FormattedBody::html(html));
                (MessageType::Emote(emote), who)
            }
            None => (MessageType::Emote(emote), Vec::new()),
        },
        other => (other, Vec::new()),
    }
}

/// The words under a file as they go: plain, as written, with each name of one of
/// `people` written with an "@" made into a mention of them (see [`named_html`]), and who
/// they are. None for no words. Only words that hide something go with their formatting, as a
/// message does: what somebody hid is not to be read under a picture either. `/spoiler` before
/// them hides them all; no other command is one here.
fn caption_with_names(
    caption: &str,
    people: &[Nameable],
) -> (Option<TextMessageEventContent>, Vec<OwnedUserId>) {
    if caption.is_empty() {
        return (None, Vec::new());
    }
    let mut text = TextMessageEventContent::plain(caption);
    let (words, all) = match asks_to_hide(caption) {
        Some(words) if !words.is_empty() => (words, true),
        _ => (caption, false),
    };
    if crate::spoilers::hiding(words, all).is_some() {
        (text.body, text.formatted) = with_formatting(words.to_owned(), words, all);
    }
    let html = match &text.formatted {
        Some(formatted) => formatted.body.clone(),
        None => plain_html(caption),
    };
    let named = match named_html(&html, people) {
        Some((html, who)) => {
            text.formatted = Some(FormattedBody::html(html));
            who
        }
        None => Vec::new(),
    };
    (Some(text), named)
}

/// `html` with each name of one of `people` written in its words with an "@" in front made
/// into a mention of them, as if it had been chosen from the names offered while writing:
/// the name they go by ("@Grace Hopper"), the first part of their ID ("@grace"), or their
/// whole ID ("@grace:example.org"). The name and the first part of the ID also in letters
/// of another case ("@grace hopper"), where that still says who: the user and everyone
/// else who goes by it in some case are counted then. Only where it stands for exactly one
/// of them, and not for the user: a name that two go by stays as written, and so does
/// "@room", which is meant for everyone. Only as a word of its own: not in the middle of a
/// word, an address or an e-mail address, and not in code or in a link (such as a mention
/// that was chosen). Nothing if there was none; else the HTML and who is meant, each once.
///
/// Recognise an unambiguous mention typed in full, even if the composer lost its selection.
pub(crate) fn named_html(html: &str, people: &[Nameable]) -> Option<(String, Vec<OwnedUserId>)> {
    fn add<'a>(whose: &mut BTreeMap<String, Vec<&'a Nameable>>, way: String, one: &'a Nameable) {
        let meant = whose.entry(way).or_default();
        if !meant.iter().any(|m| m.user_id == one.user_id) {
            meant.push(one);
        }
    }
    // How each one can be written, and by whom it can be meant: as written, and in any
    // case (by the name and the first part of the ID, in lower case).
    let mut whose: BTreeMap<String, Vec<&Nameable>> = BTreeMap::new();
    let mut whose_any_case: BTreeMap<String, Vec<&Nameable>> = BTreeMap::new();
    for one in people {
        let mut ways = vec![format!("@{}", one.user_id.localpart())];
        if let Some(name) = one.name.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
            ways.push(format!("@{name}"));
        }
        for way in &ways {
            add(&mut whose_any_case, folded(way), one);
        }
        ways.push(one.user_id.to_string());
        for way in ways {
            add(&mut whose, way, one);
        }
    }
    // Each way that stands for one other person, as it is written in HTML (with and without
    // the quotes made into entities, as Markdown leaves them and plain text has them), the
    // longer ones first: "@Ann Lee" before "@Ann"; as written before in any case.
    let mut ways: Vec<Way> = Vec::new();
    for (whose, any_case) in [(&whose, false), (&whose_any_case, true)] {
        for (way, meant) in whose {
            let [one] = meant.as_slice() else { continue };
            // (In any case the ways are in lower case already: "@Room" is "@room" there.)
            if one.own || way == "@room" {
                continue;
            }
            push_way(&mut ways, way, any_case, &one.user_id);
        }
    }
    // (Only those written somewhere in it: a room can have thousands of people.)
    let html_any_case = folded(html);
    ways.retain(|way| {
        if way.any_case {
            html_any_case.contains(&way.html)
        } else {
            html.contains(&way.html)
        }
    });
    if ways.is_empty() {
        return None;
    }
    ways.sort_by_key(|way| (std::cmp::Reverse(way.html.len()), way.any_case));
    linked_html(html, &ways)
}

/// `html` with the words of each of `mentions`, chosen from the names offered while
/// writing, made into a link to its person, the longer words first ("@Ann Lee" before
/// "@Ann"): wherever they stand as a word of their own, which is where a name that was
/// typed is found too (see [`named_html`]). So not in "hello@smaltino.org" for "@smaltino",
/// nor in code, in a link or in a web address. Nothing if there was none; else the HTML and
/// who is linked, each once.
fn chosen_html(html: &str, mentions: &[Mention]) -> Option<(String, Vec<OwnedUserId>)> {
    let chosen: Vec<(&str, OwnedUserId)> = mentions
        .iter()
        .filter(|m| !m.text.is_empty())
        .filter_map(|m| Some((m.text.as_str(), UserId::parse(&m.user_id).ok()?)))
        .collect();
    let mut ways: Vec<Way> = Vec::new();
    for (text, user) in &chosen {
        push_way(&mut ways, text, false, user);
    }
    ways.retain(|way| html.contains(&way.html));
    if ways.is_empty() {
        return None;
    }
    ways.sort_by_key(|way| std::cmp::Reverse(way.html.len()));
    linked_html(html, &ways)
}

/// Adds `written`, a way `user` can be written in a message, to `ways` as it stands in
/// HTML: with and without the quotes made into entities, as Markdown leaves them and plain
/// text has them.
fn push_way<'a>(ways: &mut Vec<Way<'a>>, written: &str, any_case: bool, user: &'a UserId) {
    let body = written
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let quoted = body.replace('"', "&quot;");
    if quoted != body {
        ways.push(Way {
            html: quoted,
            any_case,
            user,
        });
    }
    ways.push(Way {
        html: body,
        any_case,
        user,
    });
}

/// `html` with each of `ways` (in the order given: the first that is found at a place has
/// it) in its words made into a link to its person, where it stands as a word of its own,
/// but not in code or in a link. Nothing if there was none; else the HTML and who is meant,
/// each once.
fn linked_html(html: &str, ways: &[Way]) -> Option<(String, Vec<OwnedUserId>)> {
    let mut out = String::with_capacity(html.len() + 64);
    let mut meant: Vec<OwnedUserId> = Vec::new();
    let (mut in_code, mut in_link) = (0usize, 0usize);
    let mut rest = html;
    while !rest.is_empty() {
        if rest.starts_with('<') {
            let end = rest.find('>').map_or(rest.len(), |at| at + 1);
            let tag = rest[..end].to_ascii_lowercase();
            if tag.starts_with("<code") || tag.starts_with("<pre") {
                in_code += 1;
            } else if tag.starts_with("</code") || tag.starts_with("</pre") {
                in_code = in_code.saturating_sub(1);
            } else if tag.starts_with("<a ") || tag.starts_with("<a>") {
                in_link += 1;
            } else if tag.starts_with("</a>") || tag.starts_with("</a ") {
                in_link = in_link.saturating_sub(1);
            }
            out.push_str(&rest[..end]);
            rest = &rest[end..];
            continue;
        }
        let end = rest.find('<').unwrap_or(rest.len());
        let (text, after) = rest.split_at(end);
        if in_code == 0 && in_link == 0 {
            named_text(text, ways, &mut out, &mut meant);
        } else {
            out.push_str(text);
        }
        rest = after;
    }
    (!meant.is_empty()).then_some((out, meant))
}

/// One way someone can be written in a message, for [`named_html`].
struct Way<'a> {
    /// As it stands in HTML; in lower case where `any_case`.
    html: String,
    /// Whether it is found in letters of any case: "@Smaltino" for "@smaltino".
    any_case: bool,
    /// Who is meant.
    user: &'a UserId,
}

/// `text` with each letter in lower case, as [`named_html`] finds a name in any case.
fn folded(text: &str) -> String {
    text.chars().flat_map(char::to_lowercase).collect()
}

/// Where in `text` the "@" stands that `way` (in lower case, see [`folded`]) begins with,
/// followed by the rest of it in letters of any case: from where to where.
fn any_case_in(text: &str, way: &str) -> Vec<(usize, usize)> {
    let mut places = Vec::new();
    for (at, _) in text.match_indices('@') {
        let mut wanted = way.chars().peekable();
        for (i, c) in text[at..].char_indices() {
            if !c.to_lowercase().all(|lower| wanted.next() == Some(lower)) {
                break;
            }
            if wanted.peek().is_none() {
                places.push((at, at + i + c.len_utf8()));
                break;
            }
        }
    }
    places
}

/// Writes the words `text` of a piece of HTML to `out`, each of `ways` in it that stands as
/// a word of its own as a mention of its person, who is added to `meant`.
fn named_text(text: &str, ways: &[Way], out: &mut String, meant: &mut Vec<OwnedUserId>) {
    let mut found: Vec<(usize, usize, &UserId)> = Vec::new();
    for way in ways {
        let places = if way.any_case {
            any_case_in(text, &way.html)
        } else {
            (text.match_indices(way.html.as_str()))
                .map(|(at, _)| (at, at + way.html.len()))
                .collect()
        };
        for (at, end) in places {
            if stands_alone(text, at, end)
                && !found.iter().any(|&(from, to, _)| from < end && at < to)
            {
                found.push((at, end, way.user));
            }
        }
    }
    found.sort_by_key(|&(at, ..)| at);
    let mut done = 0;
    for (at, end, user) in found {
        out.push_str(&text[done..at]);
        let address = user.as_str().replace('&', "&amp;").replace('"', "&quot;");
        // The words of the link: the name as written without its "@".
        let words = &text[at..end];
        let _ = write!(
            out,
            r#"<a href="https://matrix.to/#/{address}">{}</a>"#,
            words.strip_prefix('@').unwrap_or(words)
        );
        if !meant.iter().any(|m| m.as_str() == user.as_str()) {
            meant.push(user.to_owned());
        }
        done = end;
    }
    out.push_str(&text[done..]);
}

/// Whether what stands from `at` to `end` in the HTML words `text` is a word of its own:
/// at the start or after a space or an opening bracket or quote, and at the end or before a
/// space, after as many stops, commas, closing brackets and quotes as there are; and not in
/// a web address. Not so in "ann@example.org", "<https://example.org/@ann>",
/// `https://example.org/(@ann)`, "@ann.example.org" or "@ann's".
fn stands_alone(text: &str, at: usize, end: usize) -> bool {
    const OPENING: [char; 9] = ['(', '[', '{', '"', '\'', '“', '‘', '«', '¿'];
    const CLOSING: [char; 15] = [
        ',', '.', ';', ':', '!', '?', ')', ']', '}', '"', '\'', '’', '”', '»', '…',
    ];
    const QUOTES_BEFORE: [&str; 4] = ["&quot;", "&#39;", "&#x27;", "&lt;"];
    const QUOTES_AFTER: [&str; 4] = ["&quot;", "&#39;", "&#x27;", "&gt;"];
    let before = &text[..at];
    let opens = before.is_empty()
        || before.ends_with(|c: char| c.is_whitespace() || OPENING.contains(&c))
        || QUOTES_BEFORE.iter().any(|quote| before.ends_with(quote));
    let in_address = before
        .rsplit(char::is_whitespace)
        .next()
        .is_some_and(|word| word.contains("://"));
    let mut after = &text[end..];
    loop {
        if let Some(quote) = QUOTES_AFTER.iter().find(|quote| after.starts_with(**quote)) {
            after = &after[quote.len()..];
        } else if let Some(c) = after.chars().next().filter(|c| CLOSING.contains(c)) {
            after = &after[c.len_utf8()..];
        } else {
            break;
        }
    }
    opens && !in_address && after.chars().next().is_none_or(char::is_whitespace)
}

/// A small version of a picture or a video frame, sent along with the file so that it
/// can be shown before the file itself is fetched.
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug)]
pub struct Thumbnail {
    /// The media type, such as `image/jpeg`.
    pub mime: String,
    pub bytes: Vec<u8>,
    /// In pixels.
    pub width: u32,
    pub height: u32,
}

/// A file to send into a room.
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug)]
pub struct Attachment {
    pub filename: String,
    /// The media type, such as `image/png`.
    pub mime: String,
    pub bytes: Vec<u8>,
    /// In pixels, for a picture or a video, if known.
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// How long it plays, in milliseconds, for sound or a video, if known.
    pub duration: Option<u64>,
    /// Text to go with it; shown under a picture.
    pub caption: Option<String>,
    /// A small version, for pictures and videos, if the sender made one.
    pub thumbnail: Option<Thumbnail>,
    /// For sound: makes it a voice message, recorded for this conversation rather than a
    /// file, with its loudness over time (about a hundred values from 0 to 1), which may
    /// be empty.
    pub voice: Option<Vec<f32>>,
}

/// A file as the SDK's send queue takes it: what kind it is, what it says of itself, its
/// small version and the words under it, a name written there with an "@" pointing at its
/// person. For a conversation's own file and for one sent to several rooms at once
/// (`several.rs`), which each read the names of their own room.
pub(crate) struct FileParts {
    pub(crate) filename: String,
    pub(crate) mime: mime::Mime,
    pub(crate) bytes: Vec<u8>,
    pub(crate) info: AttachmentInfo,
    pub(crate) thumbnail: Option<SdkThumbnail>,
    pub(crate) caption: Option<TextMessageEventContent>,
    pub(crate) mentions: Option<Mentions>,
}

impl FileParts {
    pub(crate) async fn of(file: Attachment, room: &Room) -> Result<Self> {
        let Attachment {
            filename,
            mime,
            bytes,
            width,
            height,
            duration,
            caption,
            thumbnail,
            voice,
        } = file;
        let mime: mime::Mime = mime.parse().map_err(|_| Error::BadMime(mime.clone()))?;
        let thumbnail = thumbnail
            .map(|small| -> Result<SdkThumbnail> {
                let content_type = small
                    .mime
                    .parse()
                    .map_err(|_| Error::BadMime(small.mime.clone()))?;
                Ok(SdkThumbnail {
                    size: UInt::try_from(small.bytes.len()).unwrap_or(UInt::MAX),
                    data: small.bytes,
                    content_type,
                    height: small.height.into(),
                    width: small.width.into(),
                })
            })
            .transpose()?;
        let size = UInt::try_from(bytes.len()).ok();
        let duration = duration.map(Duration::from_millis);
        let info = match mime.type_() {
            mime::IMAGE => AttachmentInfo::Image(BaseImageInfo {
                width: width.map(UInt::from),
                height: height.map(UInt::from),
                size,
                ..Default::default()
            }),
            mime::VIDEO => AttachmentInfo::Video(BaseVideoInfo {
                width: width.map(UInt::from),
                height: height.map(UInt::from),
                duration,
                size,
                ..Default::default()
            }),
            mime::AUDIO => {
                let info = BaseAudioInfo {
                    duration,
                    size,
                    waveform: voice.clone(),
                };
                if voice.is_some() {
                    AttachmentInfo::Voice(info)
                } else {
                    AttachmentInfo::Audio(info)
                }
            }
            _ => AttachmentInfo::File(BaseFileInfo { size }),
        };
        let caption = caption.as_deref().map_or_default(str::trim);
        // A name written with an "@" under a picture points at its person too.
        let people = nameable_for(caption, room).await;
        let (caption, named) = caption_with_names(caption, &people);
        Ok(Self {
            filename,
            mime,
            bytes,
            info,
            thumbnail,
            caption,
            mentions: (!named.is_empty()).then(|| Mentions::with_user_ids(named)),
        })
    }
}

/// An open room timeline. Updates stop when it is dropped.
#[derive(Debug)]
pub struct TimelineHandle {
    /// Replaced when the timeline had to be rebuilt; see `open_timeline`.
    timeline: Arc<Mutex<Arc<Timeline>>>,
    recipients: Arc<Recipients>,
    /// The latest changes the SDK made to the timeline, in short, to explain one that went
    /// wrong.
    changes: Arc<Mutex<VecDeque<String>>>,
    /// The event of each message by an ID the timeline no longer gives it (see [`Former`]).
    former: Arc<Former>,
    /// Where the reader left the room the last time: as it was when this was opened, and
    /// where they left it since without closing it (`mark_left_at`).
    left: Arc<Left>,
    /// Whether the app is paused: what is sent waits until it is not (`pause.rs`).
    pub(crate) pausing: Arc<Pausing>,
    /// What the user tells others, for the receipts (`privacy.rs`).
    privacy: Arc<crate::privacy::ChosenHere>,
    /// Whose turn it is to send in the room: what is sent goes out in the order in which
    /// it was sent (`turns.rs`).
    pub(crate) turn: Turn,
    /// What the app knows of links, for a message that is sent on (`previews.rs`).
    pub(crate) previews: Arc<Mutex<crate::previews::Known>>,
    /// What has the files of a deleted message deleted (`deleted_files.rs`).
    pub(crate) deleted_files: Arc<crate::deleted_files::DeletedFiles>,
    /// Asked when the interface wants the whole list again (`resend`).
    resend: Arc<Resend>,
    _updates: Subscription,
}

impl App {
    /// Opens the live timeline of a room and calls `on_update` with all loaded items, oldest
    /// first, now and on every change (new events, local echoes, decryption, edits,
    /// reactions, pagination). For an interface, `open_timeline_changes` tells only what
    /// changed.
    pub async fn open_timeline(
        &self,
        room_id: &str,
        on_update: Callback<Vec<TimelineItem>>,
    ) -> Result<TimelineHandle> {
        self.open_timeline_checked(room_id, Focus::Live, Sink::lists(on_update), false)
            .await
    }

    /// As `open_timeline`, but calls `on_changes` with what changed since it was called
    /// last (see [`TimelineChange`]): with all loaded items at first, as one `Reset`, and
    /// after that with the changes that turn the list it was given into the new one, made in
    /// order. It is not called where nothing changed. For an interface, which can keep what
    /// it made of every item no change names, and is not handed hundreds of items for every
    /// reaction; `open_timeline` stays for whoever wants the whole list every time.
    pub async fn open_timeline_changes(
        &self,
        room_id: &str,
        on_changes: Callback<Vec<TimelineChange>>,
    ) -> Result<TimelineHandle> {
        self.open_timeline_checked(room_id, Focus::Live, Sink::changes(on_changes), false)
            .await
    }

    /// Opens a room at one of its events: that event with some of what was said before
    /// and after it, oldest first, now and on every change. For going to a message that
    /// a search found or a link names, however far back it lies. More is loaded in both
    /// directions as the reader moves (`paginate_backwards`, `paginate_forwards`); what
    /// is new in the room does not come in here until the reader has moved down to it.
    pub async fn open_timeline_at(
        &self,
        room_id: &str,
        event_id: &str,
        on_update: Callback<Vec<TimelineItem>>,
    ) -> Result<TimelineHandle> {
        let at = <&EventId>::try_from(event_id)?.to_owned();
        self.open_timeline_checked(room_id, Focus::At(at), Sink::lists(on_update), false)
            .await
    }

    /// As `open_timeline_at`, telling what changed as `open_timeline_changes` does.
    pub async fn open_timeline_at_changes(
        &self,
        room_id: &str,
        event_id: &str,
        on_changes: Callback<Vec<TimelineChange>>,
    ) -> Result<TimelineHandle> {
        let at = <&EventId>::try_from(event_id)?.to_owned();
        self.open_timeline_checked(room_id, Focus::At(at), Sink::changes(on_changes), false)
            .await
    }

    /// Opens the thread under a message of a room: that message and the answers given
    /// in its thread, oldest first, now and on every change, as `open_timeline` does for
    /// the room. What is sent through the handle goes into the thread. `root_event_id`
    /// is the event ID of the message the thread hangs under; a message nobody has
    /// answered in a thread yet has one that is empty, and the first answer starts it.
    pub async fn open_thread(
        &self,
        room_id: &str,
        root_event_id: &str,
        on_update: Callback<Vec<TimelineItem>>,
    ) -> Result<TimelineHandle> {
        self.open_thread_into(room_id, root_event_id, Sink::lists(on_update))
            .await
    }

    /// As `open_thread`, telling what changed as `open_timeline_changes` does. Where the
    /// thread has to be opened anew (see there), the list starts over with a `Reset`.
    pub async fn open_thread_changes(
        &self,
        room_id: &str,
        root_event_id: &str,
        on_changes: Callback<Vec<TimelineChange>>,
    ) -> Result<TimelineHandle> {
        self.open_thread_into(room_id, root_event_id, Sink::changes(on_changes))
            .await
    }

    async fn open_thread_into(
        &self,
        room_id: &str,
        root_event_id: &str,
        sink: Sink,
    ) -> Result<TimelineHandle> {
        let root = <&EventId>::try_from(root_event_id)?.to_owned();
        let mut attempt = 0;
        loop {
            attempt += 1;
            let thread = self
                .open_timeline_checked(room_id, Focus::Thread(root.clone()), sink.clone(), false)
                .await?;
            // A thread starts out with what sync happened to bring of it, which need not
            // include the message it hangs under: the server is asked for what came
            // before. More is asked for as the reader goes up, as in a room.
            match thread.paginate_backwards(THREAD_AT_FIRST).await {
                Ok(_) => return Ok(thread),
                // The SDK now and then cannot keep the first message of a thread that has
                // no answers yet ("FOREIGN KEY constraint failed" from its store), and
                // then takes the thread for read to its start, with nothing in it. A
                // thread opened anew starts over.
                Err(e) if attempt < THREAD_ATTEMPTS => {
                    tracing::warn!(attempt, "could not ask for the start of the thread: {e}");
                    drop(thread);
                    matrix_sdk::sleep::sleep(THREAD_AGAIN_AFTER).await;
                }
                Err(e) => {
                    tracing::warn!(attempt, "could not ask for the start of the thread: {e}");
                    return Ok(thread);
                }
            }
        }
    }

    /// The thread an event of a room was said in, by the event ID of the message that
    /// thread hangs under; none for what was said in the room itself. For going to a
    /// message that a search or a link names: one said in a thread is read there.
    pub async fn thread_of(&self, room_id: &str, event_id: &str) -> Result<Option<String>> {
        let room = self.room(room_id)?;
        let event = <&EventId>::try_from(event_id)?;
        let found = room.load_or_fetch_event(event, None).await?;
        Ok(
            matrix_sdk::serde_helpers::extract_thread_root(found.raw())
                .map(|root| root.to_string()),
        )
    }

    /// As `open_timeline`, but treats the first update as if it had left the timeline
    /// inconsistent, so that tests can see a rebuilt timeline work.
    #[doc(hidden)]
    pub async fn open_timeline_rebuilding_once(
        &self,
        room_id: &str,
        on_update: Callback<Vec<TimelineItem>>,
    ) -> Result<TimelineHandle> {
        self.open_timeline_checked(room_id, Focus::Live, Sink::lists(on_update), true)
            .await
    }

    // One task, told in order from opening to every update: in parts, a dozen of its
    // values would go back and forth between them.
    #[allow(clippy::too_many_lines)]
    async fn open_timeline_checked(
        &self,
        room_id: &str,
        focus: Focus,
        sink: Sink,
        mut distrust_next: bool,
    ) -> Result<TimelineHandle> {
        let opened = Opened::now();
        let room = self.room(room_id)?;
        let own_user = self.client.user_id().ok_or(Error::NotSignedIn)?.to_owned();
        let turn = self.turns.of(room.room_id());

        // Who is in the room, asked of the server now and not at the first message. The
        // sync tells of a member only when their joining happens to be the latest event
        // it carries; of someone it never told, this device fetches no keys, and a first
        // message then has to find out who reads it, and their devices, while the user
        // waits, or goes out without one of them (seen as "never learned of the device"
        // in tests whose first message was written right after the other joined). With
        // the list in hand the keys are fetched as soon as the conversation is open.
        ask_who_is_in(&room);

        // Have the sync connection deliver this room's full state and recent events.
        self.full_rooms.open(room.room_id()).await;

        let ignored = self.ignored.clone();
        // (Before the timeline is made: a page of the room that comes in while it is may bring
        // the user's own latest event, which the SDK then takes for a receipt, too late for its
        // line above what is new.)
        let read_somewhere = receipt_known(&room);
        // (Once the app is awake, and once more if a pause closed the stores under it.)
        let built = self.pausing.through(|| build(&room, &focus, &ignored));
        let (mut timeline, mut items, updates) = built.await?;
        let mut updates = Box::pin(updates);
        let mut rebuilds = 0;
        // Twice already in the first snapshot: built in the middle of an update. Once more.
        while holds_an_event_twice(&items) && rebuilds < MAX_REBUILDS {
            rebuilds += 1;
            tracing::warn!("a new timeline held an event twice; building it again");
            let (fresh, fresh_items, fresh_updates) = build(&room, &focus, &ignored).await?;
            (timeline, items, updates) = (fresh, fresh_items, Box::pin(fresh_updates));
        }
        // In the browser nothing here is `Send`, and nothing needs to be: there is one
        // thread. `Arc` is kept there too, so that both targets run the same code.
        #[allow(clippy::arc_with_non_send_sync)]
        let shared = Arc::new(Mutex::new(timeline.clone()));
        let recipients = Arc::new(Recipients::new());
        let mut seen_joins = HashSet::new();
        let (mut asked_for, mut views) = (HashMap::new(), Views::new(own_user.clone()));
        recipients.note_joins(&items, &mut seen_joins, &own_user);
        load_answered_messages(&timeline, &items, &mut asked_for);
        views.learn(&room, &items).await;
        let calls = views.known.calls.changes();
        let (mut hidden, mut sent_order) = (HashSet::new(), SentOrder::default());
        sent_order.note(&items);
        let mut delivery = Delivery::new(sink);
        let resend = delivery.resend();
        // Where the reader left this conversation the last time: the line above what is
        // new is drawn there for as long as it is open. A thread has no such place. A part
        // of the room around an older message is not kept waiting for the server's word on
        // it: it is opened to show one message, now (a link followed took seconds).
        let left = first_look(
            &room,
            matches!(focus, Focus::Thread(_)),
            matches!(focus, Focus::Live),
            |left| {
                delivery.send(snapshot(&items, &mut views, &mut hidden, &sent_order, left));
            },
        )
        .await;
        let unplaced = match (&left, &focus) {
            (None, Focus::Live) if !read_somewhere => Unplaced::among(&items),
            _ => Unplaced::No,
        };
        let left = Left::opened(opened, left, &room, &focus, &self.pausing, unplaced);
        let changes = Arc::new(Mutex::new(VecDeque::with_capacity(REMEMBERED_CHANGES)));
        let former = Arc::new(Former::default());
        let updates = Subscription::spawn({
            let (recipients, shared, left) = (recipients.clone(), shared.clone(), left.clone());
            let (former, resend) = (former.clone(), resend.clone());
            let remember = remembering(changes.clone());
            async move {
                while let Some(diffs) = left.next_change(&mut updates, &resend, &calls).await {
                    apply_changes(diffs, &mut items, &remember, &mut sent_order, &former);
                    // The SDK has handed a timeline the same update twice: when the
                    // timeline was built while that update was being applied (the event
                    // cache announced a change after releasing its lock, and a timeline
                    // that subscribed in between had the change in its first snapshot and
                    // got it again), and when the timeline's task fell more than 32
                    // changes behind the cache and reloaded it, but then went on with the
                    // changes it had fallen behind on. From then on the timeline's
                    // bookkeeping is off: events show twice, and a later change removes
                    // the wrong one. An event that is there twice is the sign. The cache
                    // itself is sound, so a timeline built anew from it is right. Both
                    // causes are mended: #7468 in matrix-sdk 0.20.0, #7570 in 0.21.0
                    // (in vendor/ before that). On 0.20.0 with #7570 the check did
                    // not fire in 240 runs of the core's export and rebuilt-timeline tests
                    // against both lab servers (8 December 2026). It stays for whatever
                    // else might do the same, and costs one pass over the items.
                    let twice = holds_an_event_twice(&items);
                    if (twice || distrust_next) && rebuilds < MAX_REBUILDS {
                        distrust_next = false;
                        rebuilds += 1;
                        let changes = remember("(built again from here)".to_owned());
                        if twice {
                            tracing::warn!(
                                ?changes,
                                "the timeline held an event twice; building it again"
                            );
                        } else {
                            tracing::debug!("building the timeline again because a test asks");
                        }
                        match build(&room, &focus, &ignored).await {
                            Ok((fresh, fresh_items, fresh_updates)) => {
                                former.note(&items);
                                *shared.lock().unwrap_or_else(PoisonError::into_inner) =
                                    fresh.clone();
                                (timeline, items, updates) =
                                    (fresh, fresh_items, Box::pin(fresh_updates));
                                // Any outstanding fetch can only update the old timeline.
                                asked_for.clear();
                                sent_order.note(&items);
                                // (It numbers its items anew: an ID may be another's now.)
                                delivery.whole_next();
                            }
                            Err(e) => tracing::error!("could not build the timeline again: {e}"),
                        }
                    }
                    recipients.note_joins(&items, &mut seen_joins, &own_user);
                    load_answered_messages(&timeline, &items, &mut asked_for);
                    views.learn(&room, &items).await;
                    left.under_own_latest(&items);
                    let shown = snapshot(
                        &items,
                        &mut views,
                        &mut hidden,
                        &sent_order,
                        left.line().as_deref(),
                    );
                    let shown = left.seen(shown, &timeline);
                    left.note_own_read(&shown, &timeline);
                    delivery.send(shown);
                }
            }
        });
        Ok(TimelineHandle {
            timeline: shared,
            recipients,
            changes,
            former,
            left,
            resend,
            pausing: self.pausing.clone(),
            privacy: self.presenting.chosen.clone(),
            turn,
            previews: self.previews.clone(),
            deleted_files: self.deleting_files.files.clone(),
            _updates: updates,
        })
    }
}

/// Asks the server who is in a room, unless that is known, without waiting for the answer.
fn ask_who_is_in(room: &Room) {
    if room.are_members_synced() {
        return;
    }
    let room = room.clone();
    matrix_sdk::executor::spawn(async move {
        if let Err(e) = room.sync_members().await {
            tracing::warn!("could not ask who is in the room: {e}");
        }
    });
}

/// The event up to which the user had read a room when they last left it, as the
/// account keeps it for the room (`m.fully_read`). A thread has no such place.
///
/// What this device noted itself goes first, then what the server says when asked, and
/// only then what sync has brought: sync does not bring a change of it back reliably
/// while nothing else happens in the room (seen against asaroton in November 2026, where
/// the line was missing after coming back to a room more often than not).
async fn left_at(room: &Room, elsewhere: bool) -> Option<OwnedEventId> {
    if elsewhere {
        return None;
    }
    if let Some(noted) = left_at_noted(room) {
        return Some(noted);
    }
    let asked = get_room_account_data::v3::Request::new(
        room.own_user_id().to_owned(),
        room.room_id().to_owned(),
        RoomAccountDataEventType::FullyRead,
    );
    if let Ok(Ok(answer)) =
        matrix_sdk::timeout::timeout(async { room.client().send(asked).await }, LEFT_AT_WAIT).await
        && let Ok(kept) = answer
            .account_data
            .deserialize_as_unchecked::<FullyReadEventContent>()
    {
        return Some(kept.event_id);
    }
    left_at_synced(room).await
}

/// Shows a conversation that is opened with `show`, given where the line above what is
/// new is drawn: at once, where the device has it (`left_at_at_hand`), so that what the
/// device kept is there without waiting for the server; then, with `ask`, once more where
/// the server says the reader left the room, which it knows better (`left_at`), if that is
/// elsewhere. A device just woken may take seconds to hear the server. Gives where the
/// reader left.
async fn first_look(
    room: &Room,
    elsewhere: bool,
    ask: bool,
    mut show: impl FnMut(Option<&EventId>),
) -> Option<OwnedEventId> {
    let at_hand = left_at_at_hand(room, elsewhere).await;
    show(at_hand.as_deref());
    if !ask {
        return at_hand;
    }
    let left = left_at(room, elsewhere).await;
    if left != at_hand {
        show(left.as_deref());
    }
    left
}

/// Where the reader left a room as far as this device knows without asking the server
/// (see `left_at`): what it noted itself, else what sync brought. For the conversation's
/// first look, which shows what the device kept at once, also where the server is slow
/// to answer (a device just woken, after a night away).
async fn left_at_at_hand(room: &Room, elsewhere: bool) -> Option<OwnedEventId> {
    if elsewhere {
        return None;
    }
    match left_at_noted(room) {
        Some(noted) => Some(noted),
        None => left_at_synced(room).await,
    }
}

/// Where this device noted that the reader left a room.
fn left_at_noted(room: &Room) -> Option<OwnedEventId> {
    LEFT_AT
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&(room.own_user_id().to_owned(), room.room_id().to_owned()))
        .cloned()
}

/// Whether the device knows a read receipt of the user's in `room`: one it counts from (the SDK
/// takes their own latest event for one, and one kept from the sync where it holds no event of
/// theirs), or one whose event it waits for.
fn receipt_known(room: &Room) -> bool {
    let seen = room.read_receipts();
    seen.latest_active.is_some() || !seen.pending.is_empty()
}

/// Whether a timeline's line above what is new is still to be placed under the reader's own
/// latest event among what the room held as it was opened (`Left::under_own_latest`).
#[derive(Debug)]
enum Unplaced {
    /// It has its place, or needs none.
    No,
    /// The room was opened before anything of it was there, as right after joining it, when
    /// the sync's answer is still on its way: the first of it that comes is what it held.
    /// (Until December 2026 it then had no place, and what the reader saw come in was told to
    /// the server only once they left.)
    NothingYet,
    /// Among what goes up to this event, the newest it held.
    UpTo(OwnedEventId),
}

impl Unplaced {
    /// For a timeline with `items`, opened where nothing said up to where the user had read the
    /// room (`receipt_known`, and no place where they left it). `No` where the SDK drew its line
    /// above what is new after all: a receipt came just in time.
    fn among(items: &Vector<Arc<SdkItem>>) -> Self {
        let line = |item: &Arc<SdkItem>| {
            matches!(
                item.kind(),
                TimelineItemKind::Virtual(VirtualTimelineItem::ReadMarker)
            )
        };
        if items.iter().any(line) {
            return Self::No;
        }
        items
            .iter()
            .rev()
            .find_map(|item| item.as_event()?.event_id())
            .map_or(Self::NothingYet, |newest| Self::UpTo(newest.to_owned()))
    }
}

/// Where the reader left a room as sync last brought it.
async fn left_at_synced(room: &Room) -> Option<OwnedEventId> {
    let kept = room
        .account_data_static::<FullyReadEventContent>()
        .await
        .ok()??;
    Some(kept.deserialize().ok()?.content.event_id)
}

/// Where the reader left a room, for a timeline of it that is open: the event its line
/// above what is new stands after, and the one the way to what is new leads to
/// (`TimelineHandle::left_at`).
#[derive(Debug)]
struct Left {
    /// When the timeline was opened: a mark "unread" that was set since stays (`marks.rs`).
    opened: Opened,
    place: Mutex<(Option<OwnedEventId>, Option<OwnedEventId>)>,
    /// The messages of the reader's own, sent from here, that were noted as read up to
    /// (`own_read`); and the last event that was, one of those or one they saw come in
    /// (`seen`).
    noted: Mutex<(HashSet<OwnedEventId>, Option<OwnedEventId>)>,
    /// Held while that is told to the server: one at a time, so that the last is told last.
    noting: tokio::sync::Mutex<()>,
    /// Whether the timeline is the room as it goes on, where the reader is: a part of the
    /// room around an older message is not, nor is a thread.
    live: bool,
    /// Whether the app is paused: what is told to the server waits for the resume.
    pausing: Arc<Pausing>,
    /// Told when this device forwarded a message (`forwarded_here`).
    forwarded: tokio::sync::Mutex<tokio::sync::watch::Receiver<()>>,
    /// Told when the place moved, for the line to be drawn anew.
    moved: tokio::sync::Notify,
    /// Where nothing said up to where the reader had read as the timeline opened (no place
    /// where they left it, no read receipt of theirs): what the room held then, until the line
    /// is placed under the reader's own latest event among it (`under_own_latest`).
    unplaced: Mutex<Unplaced>,
    /// Since when the reader has the end of the conversation before them, as the app says
    /// (`TimelineHandle::watching`), with when the latest event of then was sent; None while
    /// they do not.
    watching_since: Mutex<Option<(Dated, Option<u64>)>>,
    /// This device's clock beside the homeserver's, which dates what comes in.
    clock: Arc<Clock>,
}

impl Left {
    /// As a timeline is opened, where the reader had left `room`. For going there, it only
    /// counts where something was unread then: the event may be one that never shows (a
    /// reaction, an edit), and then "not among the items" would mean "unread above" for
    /// ever.
    ///
    /// `unplaced` is what the room held, where nothing said up to where the reader had read.
    fn opened(
        opened: Opened,
        left: Option<OwnedEventId>,
        room: &Room,
        focus: &Focus,
        pausing: &Arc<Pausing>,
        unplaced: Unplaced,
    ) -> Arc<Self> {
        let then = left.clone().filter(|_| room.num_unread_messages() > 0);
        Arc::new(Self {
            opened,
            place: Mutex::new((left, then)),
            noted: Mutex::new((HashSet::new(), None)),
            noting: tokio::sync::Mutex::new(()),
            live: matches!(focus, Focus::Live),
            pausing: pausing.clone(),
            forwarded: tokio::sync::Mutex::new(forwarded_here().subscribe()),
            moved: tokio::sync::Notify::new(),
            unplaced: Mutex::new(unplaced),
            watching_since: Mutex::new(None),
            clock: clock::of(&room.client()),
        })
    }

    /// `shown` without the line above what is new, where all that stands under it came in
    /// before the reader's eyes (`seen_come_in`): nobody needs telling that a message they saw
    /// appear is new. The place moves with it, for what comes once they look away; at the
    /// server too, for an app that ends without a word and for the reader's other devices.
    fn seen(
        self: &Arc<Self>,
        shown: Vec<Arc<TimelineItem>>,
        timeline: &Arc<Timeline>,
    ) -> Vec<Arc<TimelineItem>> {
        let since = *self
            .watching_since
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        // (What was there then did not come in since, whatever the clocks say.)
        let since = since.map(|(then, latest)| {
            self.clock
                .theirs(then)
                .max(latest.map_or(0, |latest| latest.saturating_add(1)))
        });
        let Some(event) = since.and_then(|since| seen_come_in(&shown, since)) else {
            return shown;
        };
        {
            let mut place = self.place();
            if place.1.is_some() {
                place.1 = Some(event.clone());
            }
            place.0 = Some(event.clone());
        }
        if self.live {
            self.noted.lock().unwrap_or_else(PoisonError::into_inner).1 = Some(event.clone());
            self.note_read(event.clone(), timeline);
        }
        with_new_line(shown, Some(&event))
    }

    /// Where the room was opened with nothing to say up to where the reader had read, the
    /// line goes under their own latest event among what the room held then, once that is
    /// among `items`: what one wrote (or one's joining) one has read, as the SDK takes it
    /// too. The SDK draws its line under the reader's latest receipt only as a timeline
    /// opens, and so drew none after a fresh sign-in where the room was opened before it was
    /// paged back to the reader's own message (`unread_gaps.rs`), or where that lay further
    /// back than the filling of gaps goes, however far up the reader went (December 2026).
    /// Not where the reader has left at a place since: that one counts.
    fn under_own_latest(&self, items: &Vector<Arc<SdkItem>>) {
        let mut unplaced = self.unplaced.lock().unwrap_or_else(PoisonError::into_inner);
        if !matches!(*unplaced, Unplaced::No) && self.place().0.is_some() {
            *unplaced = Unplaced::No;
        }
        if matches!(*unplaced, Unplaced::NothingYet) {
            *unplaced = Unplaced::among(items);
        }
        let Unplaced::UpTo(newest) = &*unplaced else {
            return;
        };
        let Some(own) = items
            .iter()
            .rev()
            .filter_map(|item| item.as_event())
            .skip_while(|event| event.event_id() != Some(newest))
            .find(|event| event.is_own())
            .and_then(|event| event.event_id().map(ToOwned::to_owned))
        else {
            return;
        };
        *unplaced = Unplaced::No;
        self.place().0 = Some(own);
    }

    /// What the reader wrote after the place they left at is read: what one writes oneself
    /// is never new to one. Where nothing of anyone else's follows that place among what is
    /// `shown`, and the last of what follows was sent from this device, gives that last one,
    /// once: up to there the room is read, to be noted at the server as where the reader has
    /// read up to (as Element does when a message is sent), so that every app of theirs has
    /// it so. Only what was sent from here: an app of theirs elsewhere notes its own, and
    /// one that has not heard yet of what came after may not move the place back.
    ///
    /// Looked for from the last message noted so, where that is further down than the
    /// place: the SDK lets go of what came before at a sync answer that says "limited"
    /// (`full_rooms.rs`), which the room got as soon as another one was opened, and which
    /// then held a few of one's own messages sent a moment before (asaroton put three in
    /// one answer, December 2026). A room left for another is delivered in full for a while
    /// now, but not for good. The line above what is new stays where it is: it is drawn
    /// under the reader's own messages anyway (`with_new_line`).
    fn own_read(&self, shown: &[Arc<TimelineItem>]) -> Option<OwnedEventId> {
        if !self.live {
            return None;
        }
        let line = self.line()?;
        let mut noted = self.noted.lock().unwrap_or_else(PoisonError::into_inner);
        let at = |event: &EventId| {
            shown.iter().position(|item| {
                matches!(item.as_ref(), TimelineItem::Event { event_id: Some(id), .. } if id == event.as_str())
            })
        };
        let from = at(&line).max(noted.1.as_deref().and_then(at))?;
        let mut last = None;
        for item in &shown[from + 1..] {
            let TimelineItem::Event {
                event_id,
                is_own,
                send_state,
                ..
            } = item.as_ref()
            else {
                continue;
            };
            if !is_own {
                return None;
            }
            // (Only once it is among the room's events, no longer the copy kept while it was
            // sent: the SDK tells where the place stands among those, and takes one that is
            // not there yet for one before it.)
            if send_state.is_none() {
                last = event_id.as_deref();
            }
        }
        let event = <&EventId>::try_from(last?).ok()?.to_owned();
        if !sent_here(&event) || !noted.0.insert(event.clone()) {
            return None;
        }
        noted.1 = Some(event.clone());
        Some(event)
    }

    /// Where the reader has read the room up to one of their own messages that was sent from
    /// here (`own_read`), notes so.
    fn note_own_read(self: &Arc<Self>, shown: &[Arc<TimelineItem>], timeline: &Arc<Timeline>) {
        if let Some(event) = self.own_read(shown) {
            self.note_read(event, timeline);
        }
    }

    /// Notes that the reader has read the room up to `event`, the last in `noted`, at the
    /// server and on this device, without waiting for it. Several at once are told one at a
    /// time, and only the last of those not told yet. A place further down than that, which
    /// an app of theirs elsewhere noted, stays: the SDK does not move it back.
    fn note_read(self: &Arc<Self>, event: OwnedEventId, timeline: &Arc<Timeline>) {
        let (left, timeline) = (self.clone(), timeline.clone());
        matrix_sdk::executor::spawn(async move {
            let _one_at_a_time = left.noting.lock().await;
            let latest = left
                .noted
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .1
                .clone();
            if latest.as_ref() != Some(&event) {
                return;
            }
            left.pausing.over().await;
            match left.tell_read_to(&timeline, event.clone()).await {
                // (Not sent where the server has it there or further down already.)
                Ok(false) => {}
                Ok(true) => {
                    let room = timeline.room();
                    LEFT_AT
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .insert(
                            (room.own_user_id().to_owned(), room.room_id().to_owned()),
                            event,
                        );
                }
                Err(e) => tracing::warn!("could not note up to where the room is read: {e}"),
            }
        });
    }

    /// Tells the server that the room is read up to `event`, and whether that was further down
    /// than it had it. The user's mark "unread" goes with it (`take_mark_away`).
    async fn tell_read_to(&self, timeline: &Timeline, event: OwnedEventId) -> Result<bool> {
        let further = timeline.send_fully_read(event).await?;
        self.take_mark_away(timeline.room()).await?;
        Ok(further)
    }

    /// Takes the user's mark "unread" off `room`, which is read now: one that was there as the
    /// conversation was opened, and none that they set here since (`marks.rs`).
    async fn take_mark_away(&self, room: &Room) -> Result<()> {
        if !self.opened.before_mark_of(room) {
            room.set_unread_flag(false).await?;
        }
        Ok(())
    }

    fn place(&self) -> std::sync::MutexGuard<'_, (Option<OwnedEventId>, Option<OwnedEventId>)> {
        self.place.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn line(&self) -> Option<OwnedEventId> {
        self.place().0.clone()
    }

    /// The reader left at `event` (one the interface shows: the last they saw): the line
    /// stands after it, and the way to what is new leads there.
    fn moved_to(&self, event: OwnedEventId) {
        let mut place = self.place();
        // (Also where the line stands there already: what the reader saw come in moved it, and
        // then nothing leads to it yet.)
        let there = (Some(event.clone()), Some(event));
        if *place != there {
            *place = there;
            drop(place);
            self.moved.notify_one();
        }
    }

    /// The next change to the timeline: what the SDK changed; or nothing, where only the
    /// place moved, for the line to be drawn anew, or where this device forwarded something,
    /// which may have come in already (`own_read`). None once the timeline is gone.
    ///
    /// Nothing too where the interface asked for the whole list again (`resend`), or where how
    /// a call stands changed (`calls`).
    async fn next_change<T>(
        &self,
        updates: &mut (impl futures_util::Stream<Item = Vec<T>> + Unpin),
        resend: &Resend,
        calls: &CallChanges,
    ) -> Option<Vec<T>> {
        let mut forwarded = self.forwarded.lock().await;
        tokio::select! {
            changed = updates.next() => changed,
            () = self.moved.notified() => Some(Vec::new()),
            Ok(()) = forwarded.changed() => Some(Vec::new()),
            () = resend.told.notified() => Some(Vec::new()),
            () = calls.changed() => Some(Vec::new()),
        }
    }
}

/// The latest events this device sent, by their IDs, whichever way they went: through a
/// conversation's queue, or forwarded (`Left::own_read`). A server need not say so of an
/// event when it comes back through sync (Synapse's sliding sync left it out of some,
/// December 2026), and the copy the device kept while sending may be gone by then.
static SENT_HERE: Mutex<VecDeque<OwnedEventId>> = Mutex::new(VecDeque::new());

/// How many of those are kept.
const SENT_HERE_KEPT: usize = 256;

fn note_sent_here(event: &EventId) {
    let mut sent = SENT_HERE.lock().unwrap_or_else(PoisonError::into_inner);
    if sent.iter().any(|known| known == event) {
        return;
    }
    if sent.len() == SENT_HERE_KEPT {
        sent.pop_front();
    }
    sent.push_back(event.to_owned());
}

/// Told whenever this device forwarded a message: an open conversation of the room it went
/// to may have it among its events already, not known yet to be sent from here then.
fn forwarded_here() -> &'static tokio::sync::watch::Sender<()> {
    static FORWARDED: std::sync::OnceLock<tokio::sync::watch::Sender<()>> =
        std::sync::OnceLock::new();
    FORWARDED.get_or_init(|| tokio::sync::watch::channel(()).0)
}

/// Notes that the server took `event` from this device, sent into its room from outside the
/// room's conversation (forwarded, or sent to several rooms at once): an open conversation of
/// that room may have it among its events already, not known yet to be sent from here then.
pub(crate) fn sent_from_outside(event: &EventId) {
    note_sent_here(event);
    // (It may have come back through sync before the server's answer did.)
    forwarded_here().send_replace(());
}

fn sent_here(event: &EventId) -> bool {
    SENT_HERE
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .any(|known| known == event)
}

/// Where each room was left, as this device noted it, by account and room.
static LEFT_AT: Mutex<BTreeMap<(OwnedUserId, OwnedRoomId), OwnedEventId>> =
    Mutex::new(BTreeMap::new());

/// How long the server is waited for when it is asked where a room was left.
const LEFT_AT_WAIT: Duration = Duration::from_secs(3);

/// What a timeline shows of its room.
enum Focus {
    /// The room as it goes on: its latest events, and what comes in.
    Live,
    /// One thread: the message it hangs under, and the answers given there.
    Thread(OwnedEventId),
    /// The part of the room around one event.
    At(OwnedEventId),
}

/// How often, and how far apart, a page of newer events is looked for before it is
/// taken to have brought nothing.
const NOTHING_NEW_CHECKS: u32 = 5;
const NOTHING_NEW_CHECK_INTERVAL: Duration = Duration::from_millis(100);

/// How long a back-pagination may take before it is asked for again
/// ([`TimelineHandle::paginate_backwards`]). A page usually comes in well under a second.
const PAGE_BACK_AGAIN_AFTER: Duration = Duration::from_secs(10);

/// How many events before and after the one a room is opened at are there at once.
const AROUND: u16 = 30;

/// How many of a thread's messages are asked for when it is opened.
const THREAD_AT_FIRST: u16 = 50;

/// How often a thread is opened to get at its start before it is left as it is, and how
/// long is waited in between.
const THREAD_ATTEMPTS: u32 = 3;
const THREAD_AGAIN_AFTER: Duration = Duration::from_millis(200);

/// How often one open room may have its timeline built again before it is left as it is.
const MAX_REBUILDS: u32 = 3;

/// A live timeline of `room`, or of one thread in it, its items as they are now, and the
/// changes from now on. The room's own leaves out what was said in threads: that is read
/// in the thread, and the message it hangs under says that there is one.
async fn build(
    room: &Room,
    focus: &Focus,
    ignored: &Ignored,
) -> Result<(
    Arc<Timeline>,
    Vector<Arc<SdkItem>>,
    impl futures_util::Stream<Item = Vec<VectorDiff<Arc<SdkItem>>>> + use<>,
)> {
    let focus = match focus {
        Focus::Thread(under) => TimelineFocus::Thread {
            thread_id: under.clone(),
        },
        Focus::At(event) => TimelineFocus::Event {
            target: event.clone(),
            num_context_events: AROUND,
            thread_mode: TimelineEventFocusThreadMode::Automatic {
                hide_threaded_events: true,
            },
        },
        Focus::Live => TimelineFocus::Live {
            hide_threaded_events: true,
        },
    };
    // In the browser nothing here is `Send`, and nothing needs to be: there is one
    // thread. `Arc` is kept there too, so that both targets run the same code.
    let ignored = ignored.clone();
    let invitations = crate::rings::sticky_events_kept(&room.client()).await;
    #[allow(clippy::arc_with_non_send_sync)]
    let timeline = Arc::new(
        room.timeline_builder()
            .with_focus(focus)
            // (Not an ignored person's, whatever the server sends: see `ignored`.)
            .event_filter(move |event, rules| {
                (default_event_filter(event, rules)
                    || left_out_message(event)
                    || (invitations && call_invitation(event)))
                    && ignored.shows(event)
                    && !crate::deleted_whole::went_along(event)
            })
            .build()
            .await?,
    );
    let (items, updates) = timeline.subscribe().await;
    Ok((timeline, items, updates))
}

/// How many of the latest changes to a timeline are kept, for the log and for
/// [`TimelineHandle::recent_changes`].
const REMEMBERED_CHANGES: usize = 80;

/// The event of each message that the timeline showed under an ID it no longer gives it.
///
/// A timeline cleared by the SDK (as when its event cache is loaded again from the store,
/// which another tab or the service worker may have written to) gives what comes back new
/// IDs, and one built anew (see `open_timeline`) gives them from the start again, while an
/// app may still hold an old one: of a message being answered or corrected, or a menu open
/// on it. Before, answering went wrong then, with "that message is no longer in this
/// conversation".
#[derive(Debug, Default)]
struct Former(Mutex<HashMap<String, OwnedEventId>>);

/// At most this many former IDs are kept; past it, the oldest go (all at once).
const MOST_FORMER_IDS: usize = 10_000;

impl Former {
    /// Notes the events of `items`, which are about to go.
    fn note(&self, items: &Vector<Arc<SdkItem>>) {
        let mut former = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if former.len() + items.len() > MOST_FORMER_IDS {
            former.clear();
        }
        for item in items {
            if let Some(event_id) = item.as_event().and_then(|event| event.event_id()) {
                former.insert(item.unique_id().0.clone(), event_id.to_owned());
            }
        }
    }

    /// The event of the message that went by this item `id`, if one did.
    fn event_of(&self, id: &str) -> Option<OwnedEventId> {
        let former = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        former.get(id).cloned()
    }
}

/// Applies the SDK's `diffs` to `items`: each remembered (see [`remembering`]) and noted for
/// the order of what was sent, and the events of the items noted before a change that takes
/// them all away (see [`Former`]).
fn apply_changes(
    diffs: Vec<VectorDiff<Arc<SdkItem>>>,
    items: &mut Vector<Arc<SdkItem>>,
    remember: &impl Fn(String) -> VecDeque<String>,
    sent_order: &mut SentOrder,
    former: &Former,
) {
    for diff in diffs {
        remember(describe_change(&diff));
        sent_order.note_change(&diff);
        if matches!(
            diff,
            VectorDiff::Clear | VectorDiff::Reset { .. } | VectorDiff::Truncate { .. }
        ) {
            former.note(items);
        }
        diff.apply(items);
    }
}

/// Keeps the latest changes to a timeline in `changes`: what it returns takes one more,
/// lets go of the oldest when there are too many, and hands back all that are kept.
fn remembering(changes: Arc<Mutex<VecDeque<String>>>) -> impl Fn(String) -> VecDeque<String> {
    move |change| {
        let mut changes = changes.lock().unwrap_or_else(PoisonError::into_inner);
        if changes.len() == REMEMBERED_CHANGES {
            changes.pop_front();
        }
        changes.push_back(change);
        changes.clone()
    }
}

/// One change to a timeline in a few words: what kind, where, and which events.
fn describe_change(diff: &VectorDiff<Arc<SdkItem>>) -> String {
    let name = |item: &Arc<SdkItem>| match item.as_event() {
        Some(event) => event
            .event_id()
            .map_or_else(|| "local echo".to_owned(), ToString::to_string),
        None => "marker".to_owned(),
    };
    let names = |items: &Vector<Arc<SdkItem>>| items.iter().map(name).collect::<Vec<_>>().join(" ");
    match diff {
        VectorDiff::Append { values } => format!("append [{}]", names(values)),
        VectorDiff::Reset { values } => format!("reset [{}]", names(values)),
        VectorDiff::Clear => "clear".to_owned(),
        VectorDiff::PushFront { value } => format!("push front {}", name(value)),
        VectorDiff::PushBack { value } => format!("push back {}", name(value)),
        VectorDiff::PopFront => "pop front".to_owned(),
        VectorDiff::PopBack => "pop back".to_owned(),
        VectorDiff::Insert { index, value } => format!("insert at {index} {}", name(value)),
        VectorDiff::Set { index, value } => format!("set {index} {}", name(value)),
        VectorDiff::Remove { index } => format!("remove {index}"),
        VectorDiff::Truncate { length } => format!("truncate to {length}"),
    }
}

/// Whether two items stand for the same event, which a sound timeline never has.
fn holds_an_event_twice(items: &Vector<Arc<SdkItem>>) -> bool {
    let mut seen = HashSet::new();
    items
        .iter()
        .filter_map(|item| item.as_event()?.event_id())
        .any(|event_id| !seen.insert(event_id))
}

impl TimelineHandle {
    /// The latest changes the SDK made to this timeline, oldest first and in a few words
    /// each ("insert at 7 $event", "remove 3"): what a test or a bug report needs when a
    /// timeline shows something else than the room holds.
    #[doc(hidden)]
    pub fn recent_changes(&self) -> Vec<String> {
        self.changes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .cloned()
            .collect()
    }

    pub(crate) fn timeline(&self) -> Arc<Timeline> {
        self.timeline
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// The turn to send in the room ([`crate::turns::Turn::take`]), for whatever adds to the
    /// conversation: refused where somebody's changed identity holds that back (`held.rs`).
    pub(crate) async fn turn_to_send(&self) -> Result<tokio::sync::OwnedMutexGuard<()>> {
        let turn = self.turn.take(&self.pausing).await;
        crate::held::refuse_where_held(self.timeline().room()).await?;
        Ok(turn)
    }

    /// Queues a text message. A command at its start is done: `/me waves` goes out as
    /// something the sender does, and so on (see `said`); one that is not known is an
    /// error, and nothing is sent. Markdown in it (`**bold**`, `` `code` ``, lists, links, ...)
    /// becomes formatting; text without any is sent as it is. The message shows up at once
    /// as a local echo and is sent, and encrypted if the room is encrypted, in the
    /// background; failures surface as the item's `send_state`.
    ///
    /// While the app is paused ([`App::pause`]), this and whatever else sends through a
    /// conversation waits for the resume, and goes on then.
    ///
    /// What is sent in a room goes out in the order of the calls, whatever kind of thing
    /// it is and through whichever of the room's conversations: a call made while one
    /// before it is still on its way to the queue waits for that one (`turns.rs`). Calls
    /// need not wait for each other to keep their order.
    pub async fn send_text(&self, text: &str) -> Result<()> {
        self.send_message(text, &[]).await
    }

    /// As `send_text`, pointing at people: each mention's text in the message becomes a
    /// link to that person where it stands as a word of its own, outside code and links (so
    /// not in "hello@smaltino.org" for "@smaltino"; see `chosen_html`), and their client is
    /// told that they are meant. So does a name of someone in the room written with an "@"
    /// that was not chosen (see `named_html`).
    pub async fn send_message(&self, text: &str, mentions: &[Mention]) -> Result<()> {
        self.send_naming(text, mentions, true, None).await
    }

    /// As `send_message`, with what the sender chose for the preview of its link: one
    /// sent along, or none wanted (`bundled.rs`). A preview of a link the message does not
    /// hold does not go. Its picture is uploaded first, encrypted in an encrypted room: the
    /// message waits for that, for a while.
    pub async fn send_message_with_preview(
        &self,
        text: &str,
        mentions: &[Mention],
        preview: Option<&crate::OutgoingPreview>,
    ) -> Result<()> {
        self.send_naming(text, mentions, true, preview).await
    }

    /// As `send_message`, pointing at those of `mentions` only: a name in it that was not
    /// handed over stays words. For a program that says whom it means, as the Matrix
    /// channel does, where a mention asks another session to answer.
    pub async fn send_message_naming_only(&self, text: &str, mentions: &[Mention]) -> Result<()> {
        self.send_naming(text, mentions, false, None).await
    }

    async fn send_naming(
        &self,
        text: &str,
        mentions: &[Mention],
        typed_too: bool,
        preview: Option<&crate::OutgoingPreview>,
    ) -> Result<()> {
        let _turn = self.turn_to_send().await?;
        settle(self.timeline().room()).await;
        self.recipients.refresh(self.timeline().room()).await;
        let emoticons = emoticons_for(text, self.timeline().room()).await;
        let people = if typed_too {
            nameable_for(text, self.timeline().room()).await
        } else {
            Vec::new()
        };
        let content = RoomMessageEventContent::from(compose(text, mentions, &emoticons, &people)?);
        let timeline = self.timeline();
        match crate::bundled::sent_along(timeline.room(), content.body(), preview, None, false)
            .await
        {
            Some(extra) => {
                timeline
                    .send_with_extra_content(content.into(), Some(extra))
                    .await?
            }
            None => timeline.send(content.into()).await?,
        };
        Ok(())
    }

    /// Sends a place: `latitude` and `longitude` in degrees, with how far off it may be in
    /// metres (`uncertainty`, as the device's position says), described in words or not,
    /// and either where the user is (`where_i_am`) or a pin they placed on the map.
    pub async fn send_location(
        &self,
        latitude: f64,
        longitude: f64,
        uncertainty: Option<f64>,
        description: Option<String>,
        where_i_am: bool,
    ) -> Result<()> {
        self.send_location_to(
            latitude,
            longitude,
            uncertainty,
            description,
            where_i_am,
            None,
        )
        .await
    }

    /// Sends a static location, optionally replying to a timeline item.
    pub async fn send_location_to(
        &self,
        latitude: f64,
        longitude: f64,
        uncertainty: Option<f64>,
        description: Option<String>,
        where_i_am: bool,
        to: Option<&str>,
    ) -> Result<()> {
        let _turn = self.turn_to_send().await?;
        let place = crate::Place::new(latitude, longitude, uncertainty)?;
        let content = crate::places::message(place, description.as_deref(), where_i_am);
        settle(self.timeline().room()).await;
        self.recipients.refresh(self.timeline().room()).await;
        let timeline = self.timeline();
        if let Some(to) = to {
            timeline
                .send_reply(
                    RoomMessageEventContentWithoutRelation::new(content),
                    self.reply_event_id(to).await?,
                )
                .await?;
        } else {
            timeline
                .send(RoomMessageEventContent::new(content).into())
                .await?;
        }
        Ok(())
    }

    /// The item with this `id` as the SDK has it now. Also by an ID the timeline gave it
    /// before it was built anew or cleared, where it is still loaded (see [`Former`]).
    pub(crate) async fn item(&self, id: &str) -> Result<EventTimelineItem> {
        let items = self.timeline().items().await;
        if let Some(item) = items
            .iter()
            .find(|item| item.unique_id().0 == id)
            .and_then(|item| item.as_event())
        {
            return Ok(item.clone());
        }
        let event_id = self.former.event_of(id).ok_or(Error::UnknownMessage)?;
        items
            .iter()
            .filter_map(|item| item.as_event())
            .find(|item| item.event_id() == Some(&*event_id))
            .cloned()
            .ok_or(Error::UnknownMessage)
    }

    async fn reply_event_id(&self, to: &str) -> Result<OwnedEventId> {
        match self.item(to).await {
            Ok(answered) => answered
                .event_id()
                .map(ToOwned::to_owned)
                .ok_or(Error::NotSentYet),
            // The target may have scrolled out of a rebuilt timeline.
            Err(Error::UnknownMessage) => self.former.event_of(to).ok_or(Error::UnknownMessage),
            Err(error) => Err(error),
        }
    }

    /// Sends an answer to the message with the given item `id`, with Markdown and
    /// mentions as in `send_message`.
    pub async fn send_reply(&self, to: &str, text: &str, mentions: &[Mention]) -> Result<()> {
        self.send_reply_with_preview(to, text, mentions, None).await
    }

    /// As `send_reply`, with a preview chosen as for `send_message_with_preview`.
    pub async fn send_reply_with_preview(
        &self,
        to: &str,
        text: &str,
        mentions: &[Mention],
        preview: Option<&crate::OutgoingPreview>,
    ) -> Result<()> {
        let _turn = self.turn_to_send().await?;
        let emoticons = emoticons_for(text, self.timeline().room()).await;
        let people = nameable_for(text, self.timeline().room()).await;
        let content = compose(text, mentions, &emoticons, &people)?;
        let event_id = self.reply_event_id(to).await?;
        settle(self.timeline().room()).await;
        self.recipients.refresh(self.timeline().room()).await;
        let timeline = self.timeline();
        let room = timeline.room();
        match crate::bundled::sent_along(room, content.msgtype.body(), preview, None, false).await {
            None => {
                timeline.send_reply(content, event_id).await?;
            }
            // As the timeline answers (`Timeline::send_reply`), with the preview beside.
            Some(extra) => {
                use matrix_sdk::{
                    room::reply::{EnforceThread, Reply},
                    ruma::events::room::message::{AddMentions, ReplyWithinThread},
                };
                let reply = Reply {
                    event_id,
                    enforce_thread: if timeline.is_threaded() {
                        EnforceThread::Threaded(ReplyWithinThread::Yes)
                    } else {
                        EnforceThread::MaybeThreaded
                    },
                    add_mentions: AddMentions::Yes,
                };
                let content = room
                    .make_reply_event(content, reply)
                    .await
                    .map_err(matrix_sdk_ui::timeline::Error::from)?;
                timeline
                    .send_with_extra_content(content.into(), Some(extra))
                    .await?;
            }
        }
        Ok(())
    }

    /// Replaces the text of one of the user's own messages, or the caption of an
    /// attachment. Others see the message marked as edited. A preview sent along with the
    /// message stays where its link does (`bundled.rs`).
    pub async fn edit(&self, id: &str, text: &str) -> Result<()> {
        self.edit_with_preview(id, text, None).await
    }

    /// As `edit`, with a preview chosen as for `send_message_with_preview`: the one the
    /// message had (its `link_preview`) stays as it was, picture and all.
    pub async fn edit_with_preview(
        &self,
        id: &str,
        text: &str,
        preview: Option<&crate::OutgoingPreview>,
    ) -> Result<()> {
        let _turn = self.turn_to_send().await?;
        let item = self.item(id).await?;
        if item.content().is_poll() {
            return Err(Error::PollNotEditable);
        }
        let is_attachment = matches!(
            item.content().as_message().map(Message::msgtype),
            Some(
                MessageType::Image(_)
                    | MessageType::Video(_)
                    | MessageType::Audio(_)
                    | MessageType::File(_)
            )
        );
        // A name written with an "@" points at its person, as in a new message: the
        // words of a message come back into the box as plain words, mentions and all.
        let people = nameable_for(text, self.timeline().room()).await;
        let new = if is_attachment {
            let caption = text.trim();
            let (caption, named) = caption_with_names(caption, &people);
            EditedContent::MediaCaption {
                formatted_caption: caption.as_ref().and_then(|c| c.formatted.clone()),
                caption: caption.map(|c| c.body),
                mentions: (!named.is_empty()).then(|| Mentions::with_user_ids(named)),
            }
        } else {
            let emoticons = emoticons_for(text, self.timeline().room()).await;
            // (As `compose` has it: the words as typed, and what Markdown makes of them. The one
            // command that says how a message reads and not what it is can be given here too.)
            let (text, all) = asks_to_hide(text).map_or((text, false), |words| (words, true));
            if all && text.is_empty() {
                return Err(Error::NothingSaid("spoiler".to_owned()));
            }
            let (text, formatted) = with_formatting(text.to_owned(), text, all);
            // Something one does stays that when its words are corrected.
            let msgtype = if matches!(
                item.content().as_message().map(Message::msgtype),
                Some(MessageType::Emote(_))
            ) {
                let mut content = EmoteMessageEventContent::plain(text);
                content.formatted = formatted;
                MessageType::Emote(content)
            } else {
                let mut content = TextMessageEventContent::plain(text);
                content.formatted = formatted;
                MessageType::Text(content)
            };
            let (msgtype, named) = with_names(msgtype, &people);
            let mut content =
                RoomMessageEventContentWithoutRelation::new(with_emoticons(msgtype, &emoticons));
            if !named.is_empty() {
                content = content.add_mentions(Mentions::with_user_ids(named));
            }
            EditedContent::RoomMessage(content)
        };
        let timeline = self.timeline();
        // Previews go with words, not with captions; and with a message that has reached
        // the server (one that has not is replaced as it waits, without them).
        if let (EditedContent::RoomMessage(content), Some(event_id)) = (&new, item.event_id()) {
            let before = item
                .latest_json()
                .and_then(|raw| raw.get_field::<serde_json::Value>("content").ok().flatten());
            let room = timeline.room();
            if let Some(extra) = crate::bundled::sent_along(
                room,
                content.msgtype.body(),
                preview,
                before.as_ref(),
                true,
            )
            .await
            {
                let edit = room.make_edit_event(event_id, new).await.map_err(|e| {
                    matrix_sdk_ui::timeline::Error::from(
                        matrix_sdk_ui::timeline::EditError::RoomError(e),
                    )
                })?;
                timeline.send_with_extra_content(edit, Some(extra)).await?;
                return Ok(());
            }
        }
        timeline.edit(&item.identifier(), new).await?;
        Ok(())
    }

    /// Adds the user's reaction `key` (an emoji) to a message, or takes it back if it is
    /// there already. Taking it back is a deletion, and goes also where somebody's changed
    /// identity holds back what is sent (`held.rs`).
    pub async fn toggle_reaction(&self, id: &str, key: &str) -> Result<()> {
        self.react(id, key, None).await
    }

    /// Reacts with a picture selected from an emoji pack. The key stays the
    /// image URL, so any other reaction with the same key toggles it off.
    pub async fn toggle_custom_reaction(&self, id: &str, key: &str, shortcode: &str) -> Result<()> {
        let extra = crate::stickers::reaction_content(key, shortcode)?;
        self.react(id, key, extra).await
    }

    async fn react(
        &self,
        id: &str,
        key: &str,
        extra: Option<serde_json::Map<String, serde_json::Value>>,
    ) -> Result<()> {
        let _turn = self.turn.take(&self.pausing).await;
        let item = self.item(id).await?;
        let timeline = self.timeline();
        // (The SDK deletes one that was sent at once, not behind what waits in the room's queue,
        // and takes one that still waits there out of it.)
        let own = (item.reactions().get(key))
            .is_some_and(|by| by.contains_key(timeline.room().own_user_id()));
        if !own {
            crate::held::refuse_where_held(timeline.room()).await?;
        }
        // The SDK uses the name only for a new reaction to a remote event.
        // Reactions queued on a pending message keep their usual key alone.
        timeline
            .toggle_reaction_with_extra_content(&item.identifier(), key, extra)
            .await?;
        Ok(())
    }

    /// A link to a message that can be given to others: a `matrix.to` address, which
    /// every Matrix client opens.
    pub async fn permalink(&self, id: &str) -> Result<String> {
        let item = self.item(id).await?;
        let event_id = item.event_id().ok_or(Error::NotSentYet)?.to_owned();
        Ok(self
            .timeline()
            .room()
            .matrix_to_event_permalink(event_id)
            .await?
            .to_string())
    }

    /// Sends a message on to another room the user is in, as a message of their own with
    /// the same words or the same file, which says where it was first written: whose it
    /// was, in which room, which one and when (`forwards.rs`). A file goes as a file of its
    /// own: fetched, where this device does not hold it, and sent there as a new one is, with
    /// all that was said of it (`forwarding.rs`).
    ///
    /// Of several files sent as one message, `id` can name one: with a space and its place in
    /// `files` of [`EventBody::Gallery`] after the message's. That file goes by itself then.
    ///
    /// It is queued there as a message written there is: in its place among what is sent
    /// in that room (`turns.rs`), shown there at once, and sent in the background. Returns
    /// once it is queued: at once, but for a file that has to be fetched first.
    pub async fn forward(&self, id: &str, to_room_id: &str) -> Result<()> {
        let room = self.room_to_forward_to(to_room_id)?;
        let Some(queueing) = self.forwarding(&[id], None, &[room]).await?.pop() else {
            return Ok(());
        };
        let Queued {
            mut updates,
            transactions,
            problem,
        } = queueing
            .await
            .map_err(|_| Error::Outside(crate::words::t("the client has stopped")))?;
        if let Some(problem) = problem {
            return Err(Arc::into_inner(problem).unwrap_or(Error::UnknownMessage));
        }
        let Some(transaction) = transactions.into_iter().next() else {
            return Ok(());
        };
        // Once the server has it, it is a message sent from here (`own_read`).
        matrix_sdk::executor::spawn(async move {
            loop {
                match updates.recv().await {
                    Ok(SendQueueUpdate {
                        update:
                            RoomSendQueueUpdate::SentEvent {
                                transaction_id,
                                event_id,
                            },
                        ..
                    }) if transaction_id == transaction => {
                        sent_from_outside(&event_id);
                        break;
                    }
                    Ok(SendQueueUpdate {
                        update: RoomSendQueueUpdate::CancelledLocalEvent { transaction_id },
                        ..
                    }) if transaction_id == transaction => break,
                    Ok(_) | Err(RecvError::Lagged(_)) => {}
                    Err(RecvError::Closed) => break,
                }
            }
        });
        Ok(())
    }

    /// The room a message is to be forwarded to, by its ID: one this client knows.
    pub(crate) fn room_to_forward_to(&self, to_room_id: &str) -> Result<Room> {
        let to = <&RoomId>::try_from(to_room_id)?;
        self.timeline()
            .room()
            .client()
            .get_room(to)
            .ok_or_else(|| Error::UnknownRoom(to_room_id.to_owned()))
    }

    /// Reports a message to those who run the user's homeserver, with a reason if one is
    /// given. Nobody in the room is told.
    pub async fn report(&self, id: &str, reason: Option<&str>) -> Result<()> {
        let item = self.item(id).await?;
        let event_id = item.event_id().ok_or(Error::NotSentYet)?.to_owned();
        let reason = reason.map(str::trim).filter(|r| !r.is_empty());
        self.timeline()
            .room()
            .report_content(event_id, reason.map(str::to_owned))
            .await?;
        Ok(())
    }

    /// Votes in a poll: for the answers with these IDs, in place of whatever the user
    /// chose there before. With none, the vote is taken back.
    pub async fn vote(&self, id: &str, answers: Vec<String>) -> Result<()> {
        let _turn = self.turn_to_send().await?;
        let item = self.item(id).await?;
        let poll = item.event_id().ok_or(Error::NotSentYet)?.to_owned();
        let vote = UnstablePollResponseEventContent::new(answers, poll);
        self.timeline()
            .send(AnyMessageLikeEventContent::UnstablePollResponse(vote))
            .await?;
        Ok(())
    }

    /// Asks a poll: `question` and two to twenty `answers`; `several` lets each choose as
    /// many as they like, `hidden` keeps who chose what until it has ended. It shows up at
    /// once, as a message does.
    pub async fn send_poll(
        &self,
        question: &str,
        answers: &[String],
        several: bool,
        hidden: bool,
    ) -> Result<()> {
        self.send_poll_to(question, answers, several, hidden, None)
            .await
    }

    /// Sends a poll, optionally as a reply in the room or in a thread.
    pub async fn send_poll_to(
        &self,
        question: &str,
        answers: &[String],
        several: bool,
        hidden: bool,
        to: Option<&str>,
    ) -> Result<()> {
        let _turn = self.turn_to_send().await?;
        let answers: Vec<&str> = answers.iter().map(String::as_str).collect();
        let mut start = crate::commands::poll_start(question, &answers, several, hidden)?;
        let timeline = self.timeline();
        let room = timeline.room();
        settle(room).await;
        self.recipients.refresh(room).await;
        let mut extra = None;
        if let Some(to) = to {
            use matrix_sdk::ruma::events::{
                relation::{Reply, Thread},
                room::message::RelationWithoutReplacement,
            };

            let target = self.reply_event_id(to).await?;
            let event = room.load_or_fetch_event(&target, None).await?;
            let thread = matrix_sdk::serde_helpers::extract_thread_root(event.raw())
                .or_else(|| timeline.is_threaded().then(|| target.clone()));
            start.relates_to = Some(match thread {
                Some(thread_id) => {
                    RelationWithoutReplacement::Thread(Thread::reply(thread_id, target))
                }
                None => RelationWithoutReplacement::Reply(Reply::with_event_id(target)),
            });
            if let Some(sender) = event.raw().get_field::<OwnedUserId>("sender")?
                && sender != room.own_user_id()
            {
                extra = Some(serde_json::Map::from_iter([(
                    "m.mentions".to_owned(),
                    serde_json::to_value(Mentions::with_user_ids([sender]))?,
                )]));
            }
        }
        timeline
            .send_with_extra_content(
                AnyMessageLikeEventContent::UnstablePollStart(UnstablePollStartEventContent::New(
                    start,
                )),
                extra,
            )
            .await?;
        Ok(())
    }

    /// Change the original poll in place, as long as nobody has voted. The SDK counts any
    /// response, even if the votes are hidden or a voter has taken their choice back; and the
    /// server is asked for those that this conversation does not hold (`polls::may_have_votes`).
    /// Without a connection that is an error, and nothing is changed. A vote that still crosses
    /// the change counts for what was chosen, or for nothing (`polls::keep_ids`).
    pub async fn edit_poll(
        &self,
        id: &str,
        question: &str,
        answers: &[String],
        several: bool,
        hidden: bool,
    ) -> Result<()> {
        let _turn = self.turn_to_send().await?;
        let timeline = self.timeline();
        let room = timeline.room();
        let allowed = |item: &EventTimelineItem| {
            room.state() == matrix_sdk::RoomState::Joined
                && item.is_remote_event()
                && item.content().is_poll()
                && item.is_editable()
        };
        let original = self.item(id).await?;
        let event_id = original.event_id().ok_or(Error::NotSentYet)?;
        if !allowed(&original) {
            return Err(Error::PollNotEditable);
        }
        let answers: Vec<&str> = answers.iter().map(String::as_str).collect();
        let mut start = crate::commands::poll_start(question, &answers, several, hidden)?;
        let previous = body_of(&original);
        let EventBody::Poll {
            question: asked,
            answers: offered,
            max_selections,
            ..
        } = &previous
        else {
            return Err(Error::PollNotEditable);
        };
        crate::polls::keep_ids(&mut start.poll_start, asked, offered)?;
        // Preserve a narrower limit set by another client when multiple choices stay on.
        if several && *max_selections > 1 && (*max_selections as usize) < offered.len() {
            start.poll_start.max_selections = start
                .poll_start
                .max_selections
                .min((*max_selections).into());
        }
        let replacement = EditedContent::PollStart {
            fallback_text: start.text.ok_or(Error::PollShape)?,
            new_content: start.poll_start,
        };
        // Looking up the original may take a round trip, and so does asking for its votes.
        // Check again in case a vote, another edit or the end of the poll arrived in the
        // meantime.
        let edit = room
            .make_edit_event(event_id, replacement)
            .await
            .map_err(|e| match e {
                EditError::Fetch(e) => Error::from(*e),
                e => matrix_sdk_ui::timeline::Error::from(
                    matrix_sdk_ui::timeline::EditError::RoomError(e),
                )
                .into(),
            })?;
        if crate::polls::may_have_votes(room, event_id).await? {
            return Err(Error::PollNotEditable);
        }
        let now = self.item(id).await?;
        if !Arc::ptr_eq(&timeline, &self.timeline())
            || !allowed(&now)
            || now.event_id() != Some(event_id)
            || body_of(&now) != previous
        {
            return Err(Error::PollNotEditable);
        }
        timeline.send(edit).await?;
        Ok(())
    }

    /// Ends a poll: no more votes are taken, and everyone sees what was chosen. For the
    /// one who asked, and for those who keep order in the room.
    pub async fn end_poll(&self, id: &str) -> Result<()> {
        let _turn = self.turn_to_send().await?;
        let item = self.item(id).await?;
        let poll = item.event_id().ok_or(Error::NotSentYet)?.to_owned();
        let end = UnstablePollEndEventContent::new("The poll has ended.", poll);
        self.timeline()
            .send(AnyMessageLikeEventContent::UnstablePollEnd(end))
            .await?;
        Ok(())
    }

    /// Tries once more to send a message of the user's own that could not be sent, and
    /// with it whatever was written after it in this room and is waiting behind it.
    pub async fn retry(&self, id: &str) -> Result<()> {
        self.pausing.over().await;
        let item = self.item(id).await?;
        // One that the SDK has given up on for good is taken up again; one that only
        // waits behind a stopped queue goes out when the queue runs.
        if let Some(sending) = item.local_echo_send_handle()
            && matches!(
                item.send_state(),
                Some(EventSendState::SendingFailed {
                    is_recoverable: false,
                    ..
                })
            )
        {
            sending
                .unwedge()
                .await
                .map_err(matrix_sdk_ui::timeline::Error::from)?;
        }
        self.timeline().room().send_queue().set_enabled(true);
        Ok(())
    }

    /// Deletes a message for everyone, with what it was corrected to (`deleted_whole.rs`).
    /// What remains is a note that a message was deleted. The files of one's own go from the
    /// homeserver after it, where that can delete them (`deleted_files.rs`).
    /// One that was not sent yet is only taken away here.
    pub async fn delete(&self, id: &str) -> Result<()> {
        self.delete_with_reason(id, None).await
    }

    /// A reason for deleting a sent message goes to everyone in the room.
    /// Cancelling a local send never supplies a reason, even if the send wins the race.
    pub async fn delete_with_reason(&self, id: &str, reason: Option<&str>) -> Result<()> {
        let _turn = self.turn.take(&self.pausing).await;
        let item = self.item(id).await?;
        let unsent = item.local_echo_send_handle().is_some();
        let reason = reason
            .map(str::trim)
            .filter(|r| !r.is_empty() && item.event_id().is_some());
        if let Some(sent) = item.event_id() {
            self.delete_whole(&item, sent, reason).await?;
        } else {
            self.take_back(&item).await?;
        }
        // The SDK stops a room's sending when the server refuses a message, and starts it
        // again (`resume_sending_after_failures`, app.rs) only where trying again can mend
        // it. A message refused for good, deleted, left it stopped: what was written next
        // waited until the app was started anew. Taken away, it is in nobody's way.
        if unsent {
            self.timeline().room().send_queue().set_enabled(true);
        }
        Ok(())
    }

    /// Sends a picture, a video, sound or any other file. It shows up at once as a local
    /// echo, like a text message, and is uploaded, encrypted if the room is, in the
    /// background.
    pub async fn send_file(&self, file: Attachment) -> Result<()> {
        self.send_file_to(file, None).await
    }

    /// Queues a file with the same explicit reply and thread semantics as a text reply.
    pub async fn send_file_to(&self, file: Attachment, to: Option<&str>) -> Result<()> {
        let _turn = self.turn_to_send().await?;
        let parts = FileParts::of(file, self.timeline().room()).await?;
        let in_reply_to = match to {
            Some(to) => Some(self.reply_event_id(to).await?),
            None => None,
        };
        let config = AttachmentConfig {
            in_reply_to,
            info: Some(parts.info),
            thumbnail: parts.thumbnail,
            caption: parts.caption,
            mentions: parts.mentions,
            ..Default::default()
        };
        settle(self.timeline().room()).await;
        self.recipients.refresh(self.timeline().room()).await;
        let source = AttachmentSource::Data {
            bytes: parts.bytes,
            filename: parts.filename,
        };
        self.timeline()
            .send_attachment(source, parts.mime, config)
            .use_send_queue()
            .await?;
        Ok(())
    }

    /// Has the whole list sent again, as one `TimelineChange::Reset`, to a listener of
    /// changes (`App::open_timeline_changes`): for an interface whose list no longer fits
    /// the changes it is given (an `at` beyond its end), which should never be. A listener of
    /// whole lists is sent the list once more.
    pub fn resend(&self) {
        self.resend.ask();
    }

    /// The event up to which the user had read the room when they last left it, by its
    /// ID, as it was when this timeline was opened with something unread in the room:
    /// the line above what is new stands after it. It need not be among the items yet:
    /// with much that is new, it lies further back than what is loaded, and the way to
    /// it is to open the room at it (`App::open_timeline_at`). None for a thread, where
    /// the room was never left, and where nothing was unread.
    pub fn left_at(&self) -> Option<String> {
        self.left.place().1.as_ref().map(ToString::to_string)
    }

    /// Loads up to `count` newer events, in a room that was opened at one of its events
    /// (`App::open_timeline_at`). Returns true when the latest event is reached, which a
    /// room opened as it goes on, or a thread, always has.
    pub async fn paginate_forwards(&self, count: u16) -> Result<bool> {
        self.pausing
            .through(|| self.paginate_forwards_once(count))
            .await
    }

    async fn paginate_forwards_once(&self, count: u16) -> Result<bool> {
        let timeline = self.timeline();
        let before = timeline.items().await.len();
        if timeline.paginate_forwards(count).await? {
            return Ok(true);
        }
        // A server may never say that the end is reached, and hand out a page with
        // nothing on it for ever instead (asaroton did, in November 2026). A page that
        // brings nothing is the end too. What was loaded shows up a moment after the
        // loading is done, so it is looked for more than once.
        for _ in 0..NOTHING_NEW_CHECKS {
            if timeline.items().await.len() != before {
                return Ok(false);
            }
            matrix_sdk::sleep::sleep(NOTHING_NEW_CHECK_INTERVAL).await;
        }
        Ok(true)
    }

    /// Loads up to `count` older events. Returns true when the start of the room is reached.
    /// Asked while the app is paused, or cut off by a pause, it is done after the resume.
    ///
    /// One that has not come back after [`PAGE_BACK_AGAIN_AFTER`] is asked again. The SDK
    /// can leave a back-pagination unanswered for good (matrix-sdk-ui 0.19.1): seen where
    /// another back-pagination of the same room ran beside it, as the filling of a gap
    /// does (`unread_gaps.rs`). The other ones finished; this one never came back, and
    /// whoever waited for it waited for ever: a conversation that loads no more of its
    /// past, and faults.rs's expired-session test hung, in about one run in twenty with
    /// several at once (2026-11-28). Asked again, it was answered every time. One that was
    /// only slow loses nothing by it: the SDK runs one back-pagination of a room at a time,
    /// and the new call waits for the one under way.
    pub async fn paginate_backwards(&self, count: u16) -> Result<bool> {
        self.pausing
            .through(|| async {
                let timeline = self.timeline();
                loop {
                    let paged = timeline.paginate_backwards(count);
                    if let Ok(paged) = timeout(paged, PAGE_BACK_AGAIN_AFTER).await {
                        return Ok(paged?);
                    }
                    tracing::warn!(
                        "a back-pagination did not come back in {PAGE_BACK_AGAIN_AFTER:?}; \
                         asking again"
                    );
                }
            })
            .await
    }

    /// Sends a read receipt for the newest event: one for everyone, or one for the user
    /// alone, as their privacy says. A room the user marked as unread is read now, and the
    /// mark goes: the SDK takes it away only for a receipt outside every thread, and this
    /// timeline's receipts are for the main thread (threaded events are hidden in it).
    /// Only a mark that was there before the receipt went, and that the user did not set here
    /// while this conversation was open: such a one stays until the room is opened again
    /// (`marks.rs`). (The app sends one as its page is looked at again; a click there on "Mark
    /// as unread" in the room's info, at once, was undone by the receipt it set off.)
    pub async fn mark_as_read(&self) -> Result<()> {
        self.pausing
            .through(|| async {
                let room = self.timeline().room().clone();
                let marked = room.is_marked_unread();
                let receipt = self.privacy.read_receipt(&room.client()).await;
                let timeline = self.timeline();
                // (With nothing in it to send one for, the SDK would only take the mark away.)
                if timeline.latest_event_id().await.is_some() {
                    timeline.mark_as_read(receipt).await?;
                }
                if marked {
                    self.left.take_mark_away(&room).await?;
                }
                Ok(())
            })
            .await
    }

    /// Whether the reader has the end of the conversation before them, the app in front of
    /// everything else: what comes in from now on, they see come, and no line above what is
    /// new is drawn over it, and the room is noted as read up to there. Where they look away
    /// (scroll up, put the app away, leave) the app says so before anything else.
    pub fn watching(&self, watching: bool) {
        let mut since = self
            .left
            .watching_since
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        *since = watching.then(|| {
            since.unwrap_or_else(|| {
                let latest = self.timeline().room().latest_event_timestamp();
                (
                    self.left.clock.moment(),
                    latest.map(|latest| latest.0.into()),
                )
            })
        });
    }

    /// Notes that the user has read the conversation up to the event with this ID and
    /// is leaving it: the line above what is new stands after that event when they come
    /// back. For when a conversation is left, not while it is read: the line would
    /// move down with every message that comes in under the reader's eyes. The event is
    /// named by who left, as the last they saw: by the time this is done, more may have
    /// come in.
    ///
    /// Leaving need not close it: an app that is put away with the conversation open has
    /// left it as far as reading goes, and comes back to it. So this timeline too has its
    /// line after that event from now on, and `left_at` names it: it is where what is new
    /// begins when the reader is back. (Before, the line stayed where it was when the
    /// conversation was opened, the evening before, and the way to what is new led there:
    /// far above what came in the night, 25 November 2026.) At once, whatever the server says:
    /// on a slow connection the reader may be back before it has heard.
    pub async fn mark_left_at(&self, event_id: &str) -> Result<()> {
        self.pausing.over().await;
        let event = <&EventId>::try_from(event_id)?.to_owned();
        let timeline = self.timeline();
        self.left.moved_to(event.clone());
        self.left.tell_read_to(&timeline, event.clone()).await?;
        let room = timeline.room();
        LEFT_AT
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(
                (room.own_user_id().to_owned(), room.room_id().to_owned()),
                event,
            );
        Ok(())
    }
}

#[cfg(all(test, not(target_family = "wasm")))]
pub(crate) mod cache_tests;

/// What `made` gives, on a stack as small as an app's thread may have one.
#[cfg(test)]
fn on_a_small_stack<T: Send + 'static>(made: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(512 * 1024)
        .spawn(made)
        .unwrap()
        .join()
        .unwrap()
}

/// What `made` gives, on a small stack, of "a deep kiln" whose formatting is without end: too
/// deep, and then repeated in every paragraph; each as a message and as a correction of one.
#[cfg(test)]
pub(crate) fn formatted_without_end<T: Send + 'static>(
    made: fn(&matrix_sdk::ruma::events::AnySyncTimelineEvent) -> T,
) -> Vec<T> {
    let deep = "<b>".repeat(15_000);
    let many: Vec<String> = (0..400).map(|n| format!("<i a={n}>")).collect();
    let repeated = format!("<p>{}{}", many.concat(), "<p>x".repeat(5_000));
    on_a_small_stack(move || {
        let mut all = Vec::new();
        for html in [deep, repeated] {
            let said = serde_json::json!({
                "msgtype": "m.text", "body": "a deep kiln",
                "format": "org.matrix.custom.html", "formatted_body": html,
            });
            let correction = serde_json::json!({
                "msgtype": "m.text", "body": "* a deep kiln", "m.new_content": said,
                "m.relates_to": { "rel_type": "m.replace", "event_id": "$first" },
            });
            for content in [said, correction] {
                let event = serde_json::from_value(serde_json::json!({
                    "type": "m.room.message", "sender": "@hana:example.org", "event_id": "$kiln",
                    "origin_server_ts": 1, "content": content,
                }));
                all.push(made(&event.unwrap()));
            }
        }
        all
    })
}

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::{EventId, events::room::message::FormattedBody};

    use super::{
        Effect, Error, EventBody, Kind, Mention, MessageType, Nameable, PackImage, REASON_SHOWN,
        RoomMessageEventContentWithoutRelation, TimelineItem, TimelineItemContent,
        caption_with_names, compose, describe, effect_of, reason_shown, safe_html, said,
        with_new_line,
    };

    /// What `safe_html` makes of `html`, on a stack as small as an app's thread may have one.
    fn safe_on_a_small_stack(html: String) -> Option<String> {
        super::on_a_small_stack(move || safe_html(Some(&FormattedBody::html(html))))
    }

    #[test]
    fn what_people_write_is_read_however_long_it_is() {
        // As much as an event has room for, in the shortest elements there are.
        for (html, piece) in [
            ("<b>x</b>".repeat(8_000), "<b>x</b>"),
            ("<p>x".repeat(16_000), "<p>x</p>"),
            ("&amp;<br>".repeat(7_000), "&amp;<br>"),
            ("é<br>".repeat(9_000), "é<br>"),
            ("<a href=\"https://a.b\">x</a>".repeat(2_300), ">x</a>"),
            (
                format!("<table>{}</table>", "<tr><td>x</td></tr>".repeat(3_400)),
                "<tr><td>x</td></tr>",
            ),
        ] {
            let many = html.matches('x').count().max(html.matches("<br>").count());
            let safe = safe_on_a_small_stack(html).unwrap();
            assert_eq!(safe.matches(piece).count(), many, "{piece}");
        }
        let nested = |deep: usize| {
            let (open, close) = ("<blockquote>".repeat(deep), "</blockquote>".repeat(deep));
            safe_on_a_small_stack(format!("{open}x{close}"))
        };
        assert!(nested(90).unwrap().contains('x'));
        // (The sanitizer takes away what is deeper than a hundred.)
        assert_eq!(nested(450).map(|safe| safe.contains('x')), Some(false));
        assert_eq!(nested(600), None);
    }

    /// Elements inside each other by the thousand ran the app out of stack, for whoever opened
    /// the conversation; whatever is said to end them without doing so.
    #[test]
    fn a_message_too_deep_to_be_read_has_no_formatting() {
        for deep in [
            "<b>",
            "<div>",
            "<b><!--</b>-->",
            "<b></i>",
            "<b a='</b>'>",
            "<table><td>",
            "<b><textarea></b></textarea>",
        ] {
            let html = deep.repeat(60_000 / deep.len());
            assert_eq!(safe_on_a_small_stack(html), None, "{deep}");
        }
        let hidden = format!("<style><!--</style>{}", "<b>".repeat(15_000));
        assert_eq!(safe_on_a_small_stack(hidden), None);
    }

    /// HTML has formatting go on in every paragraph after it: a few kilobytes make millions of
    /// elements, or of attributes.
    #[test]
    fn a_message_that_repeats_itself_without_end_has_no_formatting() {
        let each = |count: usize, one: &dyn Fn(usize) -> String| -> String {
            (0..count).map(one).collect::<Vec<_>>().concat()
        };
        let many = each(400, &|n| format!("<i a={n}>"));
        let html = format!("<p>{many}{}", "<p>x".repeat(5_000));
        assert_eq!(safe_on_a_small_stack(html), None);
        let one = each(8_000, &|n| format!(" a{n}"));
        let html = format!("<p><i{one}>{}", "x<p>".repeat(90));
        assert_eq!(safe_on_a_small_stack(html), None);
    }

    #[test]
    fn updates_before_a_reply_load_starts_do_not_use_up_its_retries() {
        let mut loads = super::ReplyLoads::default();
        for _ in 0..super::ANSWERED_ASKS {
            let scheduled = loads.start().unwrap();
            for _ in 0..20 {
                assert!(loads.start().is_none());
            }
            drop(scheduled);
        }
        assert!(loads.start().is_none());
    }

    /// A message as an interface gets it: `$name` by its event ID, or a local echo where
    /// `name` is empty.
    fn message(name: &str, own: bool) -> TimelineItem {
        TimelineItem::Event {
            id: format!("item-{name}"),
            event_id: (!name.is_empty()).then(|| format!("${name}")),
            sender: if own {
                "@me:example.org"
            } else {
                "@them:example.org"
            }
            .to_owned(),
            sender_name: None,
            sender_name_ambiguous: false,
            sender_avatar: None,
            timestamp: 0,
            is_own: own,
            body: EventBody::Text {
                text: name.to_owned(),
                html: None,
            },
            edited: false,
            send_state: None,
            reactions: Vec::new(),
            reply_to: None,
            forwarded_from: None,
            thread: None,
            editable: own,
            actionable: true,
            read_by: Vec::new(),
            highlighted: false,
            names_room: false,
            effect: None,
            effect_until: None,
            emoji_only: false,
            words: None,
            links: None,
            typed: None,
            shield: None,
            shared_by: None,
            link_preview: crate::BundledPreview::Absent,
            folds: false,
        }
    }

    #[test]
    fn only_a_small_change_of_the_room_folds() {
        let standing = |change: Option<&str>| EventBody::Membership {
            user_id: "@them:example.org".to_owned(),
            display_name: None,
            change: change.map(str::to_owned),
            actor: "@me:example.org".to_owned(),
            actor_name: None,
            reason: None,
        };
        for change in [
            "joined",
            "left",
            "invited",
            "invitation_accepted",
            "knocked",
        ] {
            assert!(standing(Some(change)).folds(), "{change}");
        }
        for change in [
            "kicked",
            "banned",
            "kicked_and_banned",
            "unbanned",
            "knock_denied",
        ] {
            assert!(!standing(Some(change)).folds(), "{change}");
        }
        assert!(!standing(None).folds());
        let state = |event_type: &str| EventBody::State {
            event_type: event_type.to_owned(),
        };
        assert!(state("m.room.topic").folds());
        assert!(!state("m.room.encryption").folds());
        assert!(!state("m.room.power_levels").folds());
        assert!(!EventBody::Redacted.folds());
    }

    /// The names of the messages, and "(new)" for the line, with the reader having left
    /// at `$left`.
    fn lined(items: Vec<TimelineItem>, left: &str) -> Vec<String> {
        let left = <&EventId>::try_from(left).unwrap();
        with_new_line(
            items.into_iter().map(std::sync::Arc::new).collect(),
            Some(left),
        )
        .iter()
        .map(|item| match item.as_ref() {
            TimelineItem::ReadMarker { .. } => "(new)".to_owned(),
            TimelineItem::Event { id, .. } => id.trim_start_matches("item-").to_owned(),
            _ => "(other)".to_owned(),
        })
        .collect()
    }

    /// What the reader wrote after where they left is not new to them: the line goes under
    /// it, and with nothing of anyone else's after it there is no line at all; also while
    /// it is still being sent (2 December 2026).
    #[test]
    fn the_new_line_goes_under_ones_own_messages() {
        let left = "$a";
        assert_eq!(
            lined(vec![message("a", false), message("b", false)], left),
            ["a", "(new)", "b"]
        );
        assert_eq!(
            lined(
                vec![
                    message("a", false),
                    message("mine1", true),
                    message("mine2", true),
                    message("", true),
                ],
                left
            ),
            ["a", "mine1", "mine2", ""]
        );
        assert_eq!(
            lined(
                vec![
                    message("a", false),
                    message("mine", true),
                    message("b", false),
                    message("mine2", true),
                ],
                left
            ),
            ["a", "mine", "(new)", "b", "mine2"]
        );
        // (Left at one's own message, the same.)
        assert_eq!(
            lined(
                vec![message("mine0", true), message("mine", true)],
                "$mine0"
            ),
            ["mine0", "mine"]
        );
    }

    /// Nothing that comes in while the reader looks at the end is marked as new: the line goes,
    /// and what they wrote between changes nothing. Where something was there before they
    /// looked, it stays, also as more comes in.
    #[test]
    fn what_is_seen_to_come_in_is_not_new() {
        let at = |name: &str, own: bool, when: u64| {
            let mut item = message(name, own);
            if let TimelineItem::Event { timestamp, .. } = &mut item {
                *timestamp = when;
            }
            std::sync::Arc::new(item)
        };
        let seen = |items: Vec<std::sync::Arc<TimelineItem>>| {
            let left = <&EventId>::try_from("$a").unwrap();
            super::seen_come_in(&with_new_line(items, Some(left)), 100).map(|id| id.to_string())
        };
        assert_eq!(seen(vec![at("a", false, 10)]), None);
        assert_eq!(
            seen(vec![at("a", false, 10), at("b", false, 100)]).as_deref(),
            Some("$b")
        );
        assert_eq!(
            seen(vec![
                at("a", false, 10),
                at("b", false, 101),
                at("mine", true, 50),
                at("c", false, 102),
                at("", true, 103)
            ])
            .as_deref(),
            Some("$c")
        );
        assert_eq!(
            seen(vec![
                at("a", false, 10),
                at("b", false, 99),
                at("c", false, 102)
            ]),
            None
        );
        // What no app shows does not count among what was there: something pinned, for one.
        let changed = |event_type: &str| {
            let mut item = message("change", false);
            if let TimelineItem::Event {
                timestamp, body, ..
            } = &mut item
            {
                *timestamp = 50;
                *body = EventBody::State {
                    event_type: event_type.to_owned(),
                };
            }
            std::sync::Arc::new(item)
        };
        let after = |event_type: &str| {
            seen(vec![
                at("a", false, 10),
                changed(event_type),
                at("b", false, 100),
            ])
        };
        assert_eq!(after("m.room.pinned_events").as_deref(), Some("$b"));
        assert_eq!(after("m.room.topic"), None);
    }

    /// Several files sent as one message are those files, each as it is alone, and in one line
    /// what was said of them, or the first; one whose files say nothing is not a gallery.
    #[test]
    fn a_gallery_is_its_files() {
        let sent = |content: serde_json::Value| -> EventBody {
            let msgtype: MessageType = serde_json::from_value(content).unwrap();
            super::describe_msgtype(&msgtype, msgtype.body().to_owned())
        };
        let files = serde_json::json!([
            {
                "itemtype": "m.image", "body": "harbour.jpg", "url": "mxc://example.org/a",
                "info": { "w": 800, "h": 600, "mimetype": "image/jpeg" },
            },
            { "itemtype": "m.file", "body": "notes.pdf", "url": "mxc://example.org/b" },
            {
                "itemtype": "m.image", "filename": "cat.jpg", "url": "mxc://example.org/c",
                "body": "it was the cat", "format": "org.matrix.custom.html",
                "formatted_body": "it was <span data-mx-spoiler>the cat</span>",
            },
            {
                "itemtype": "m.image", "filename": "kiln.jpg", "url": "mxc://example.org/d",
                "body": "the **big** one", "format": "org.matrix.custom.html",
                "formatted_body": "the <strong>big</strong> one",
            },
            { "itemtype": "org.example.smell", "body": "roses" },
            { "itemtype": "m.video" },
        ]);
        let gallery = sent(serde_json::json!({
            "msgtype": "dm.filament.gallery", "body": "**Two** things", "itemtypes": files,
            "format": "org.matrix.custom.html",
            "formatted_body": "<strong>Two</strong> things<script>x()</script>",
        }));
        assert_eq!(gallery.preview(), "Two things");
        let picture = super::SmallPicture::of(&gallery, false).unwrap();
        assert!(picture.shown.contains("mxc://example.org/a"));
        let EventBody::Gallery {
            html, files: shown, ..
        } = gallery
        else {
            panic!("not a gallery");
        };
        assert_eq!(html.as_deref(), Some("<strong>Two</strong> things"));
        assert_eq!(
            shown.iter().map(EventBody::preview).collect::<Vec<_>>(),
            [
                "[image] harbour.jpg",
                "[file] notes.pdf",
                "[image] Message with a spoiler",
                "[image] the big one"
            ]
        );
        assert!(!serde_json::to_string(&shown).unwrap().contains("the cat"));
        let unsaid = sent(serde_json::json!({
            "msgtype": "m.gallery", "body": "", "itemtypes": files,
        }));
        assert_eq!(unsaid.preview(), "[image] harbour.jpg");
        let empty = sent(serde_json::json!({
            "msgtype": "m.gallery", "body": "x", "itemtypes": [],
        }));
        assert!(matches!(empty, EventBody::Unsupported { .. }));
    }

    /// A small version of the shape of its picture stands in for it; a square cut out of a very
    /// wide one does not.
    #[test]
    fn a_piece_of_a_picture_is_not_its_small_version() {
        let small = |(w, h): (u32, u32), info: Option<(u32, u32)>| {
            let mut content = serde_json::json!({
                "msgtype": "m.image", "body": "wide.jpg", "url": "mxc://example.org/whole",
                "info": { "w": w, "h": h, "thumbnail_url": "mxc://example.org/small" },
            });
            if let Some((w, h)) = info {
                content["info"]["thumbnail_info"] = serde_json::json!({ "w": w, "h": h });
            }
            let msgtype: MessageType = serde_json::from_value(content).unwrap();
            match super::describe_msgtype(&msgtype, msgtype.body().to_owned()) {
                EventBody::Media { thumbnail, .. } => thumbnail.is_some(),
                _ => panic!("not a picture"),
            }
        };
        for (whole, of_it) in [
            ((4_000, 3_000), (800, 600)),
            // Rounded, cut by a little, or turned since it was measured.
            ((4_000, 350), (800, 70)),
            ((4_000, 3_001), (800, 601)),
            ((1_200, 900), (320, 320)),
            ((4_000, 3_000), (600, 800)),
            ((4_000, 400), (80, 800)),
        ] {
            assert!(small(whole, Some(of_it)), "{of_it:?} of {whole:?}");
        }
        for (whole, piece) in [((4_000, 400), (320, 320)), ((500, 9_000), (320, 320))] {
            assert!(!small(whole, Some(piece)), "{piece:?} of {whole:?}");
        }
        assert!(small((4_000, 400), None), "nothing said of its measures");
    }

    /// The SDK's filter leaves out the messages of types it does not know: a gallery and
    /// Element's effects come into the conversation all the same, and an edit of one does not.
    #[test]
    fn messages_the_sdk_does_not_know_are_let_in() {
        let let_in = |content: serde_json::Value| {
            super::left_out_message(
                &serde_json::from_value(serde_json::json!({
                    "type": "m.room.message", "event_id": "$one", "sender": "@ann:example.org",
                    "origin_server_ts": 1, "content": content,
                }))
                .unwrap(),
            )
        };
        let of = |msgtype: &str| serde_json::json!({ "msgtype": msgtype, "body": "x" });
        for known in ["dm.filament.gallery", "m.gallery", "nic.custom.confetti"] {
            assert!(let_in(of(known)), "{known}");
            let mut edit = of(known);
            edit["m.new_content"] = of(known);
            edit["m.relates_to"] =
                serde_json::json!({ "rel_type": "m.replace", "event_id": "$before" });
            assert!(!let_in(edit), "an edit of {known}");
        }
        assert!(!let_in(of("org.example.smell")));
    }

    fn emoji(name: &str) -> PackImage {
        PackImage {
            name: name.to_owned(),
            url: format!("mxc://example.org/{name}"),
            body: name.to_owned(),
            mime: None,
            width: None,
            height: None,
            size: None,
        }
    }

    /// A `:name:` of the room's emoji goes out as its picture, in the formatting only; one
    /// that is not known, or in code, or in a message sent as written, stays as written.
    #[test]
    fn emoji_of_ones_own_go_out_as_pictures() {
        let known = [emoji("blobcat"), emoji("party-parrot")];
        let MessageType::Text(text) = compose("hi :blobcat: and :nope: at 10:30", &[], &known, &[])
            .unwrap()
            .msgtype
        else {
            panic!("not text");
        };
        assert_eq!(text.body, "hi :blobcat: and :nope: at 10:30");
        assert_eq!(
            text.formatted.unwrap().body,
            r#"hi <img data-mx-emoticon src="mxc://example.org/blobcat" alt=":blobcat:" title=":blobcat:" height="32" /> and :nope: at 10:30"#
        );
        let MessageType::Text(code) =
            compose("**yes** :party-parrot: `:blobcat:`", &[], &known, &[])
                .unwrap()
                .msgtype
        else {
            panic!("not text");
        };
        let html = code.formatted.unwrap().body;
        assert!(
            html.contains(r#"<img data-mx-emoticon src="mxc://example.org/party-parrot""#),
            "{html}"
        );
        assert!(html.contains("<code>:blobcat:</code>"), "{html}");
        let MessageType::Text(plain) = compose("/plain :blobcat:", &[], &known, &[])
            .unwrap()
            .msgtype
        else {
            panic!("not text");
        };
        assert!(plain.formatted.is_none());
        let MessageType::Emote(emote) = compose("/me :blobcat:", &[], &known, &[]).unwrap().msgtype
        else {
            panic!("not an emote");
        };
        assert!(emote.formatted.unwrap().body.contains("data-mx-emoticon"));
    }

    /// What arrives: a picture in the text is kept for the interface as an emoji, with its
    /// address where only the interface fetches it; one from elsewhere is its words.
    #[test]
    fn emoji_pictures_arrive_for_the_interface() {
        let html = safe_html(Some(&FormattedBody::html(
            r#"a <img data-mx-emoticon src="mxc://example.org/cat" alt=":cat:" title=":cat:" height="32" onerror="x()"> b <img src="mxc://example.org/photo" alt="a photo"> c <img src="https://example.org/x.png" alt="far">"#,
        )))
        .unwrap();
        assert_eq!(
            html,
            r#"a <img data-mx-emoticon="" data-mxc="mxc://example.org/cat" alt=":cat:" title=":cat:"> b <img data-mx-emoticon="" data-mxc="mxc://example.org/photo" alt="a photo" title="a photo"> c far"#
        );
    }

    #[test]
    fn a_slash_and_a_word_is_a_command() {
        let me = said("/me waves at *everyone*").unwrap();
        assert_eq!(
            (me.kind, me.body.as_str()),
            (Kind::Emote, "waves at *everyone*")
        );
        let plain = said("/plain **not bold**").unwrap();
        assert_eq!(
            (plain.kind, plain.body.as_str()),
            (Kind::Plain, "**not bold**")
        );
        assert_eq!(said("/shrug").unwrap().body, r"¯\_(ツ)_/¯");
        assert_eq!(
            said("/SHRUG who knows").unwrap().body,
            r"¯\_(ツ)_/¯ who knows"
        );
        assert_eq!(said("/tableflip").unwrap().body, "(╯°□°）╯︵ ┻━┻");
        // Two slashes: an ordinary message that starts with one.
        let escaped = said("//me is how it is done").unwrap();
        assert_eq!(
            (escaped.kind, escaped.body.as_str()),
            (Kind::Text, "/me is how it is done")
        );
        // No command: no slash at the start, or no word after it.
        for ordinary in [
            "hello /me",
            "/etc/hosts is wrong",
            "/ 2",
            "/",
            "/2",
            " /me waves",
        ] {
            let read = said(ordinary).unwrap();
            assert_eq!((read.kind, read.body.as_str()), (Kind::Text, ordinary));
        }
        assert!(matches!(said("/nick Ann"), Err(Error::UnknownCommand(c)) if c == "nick"));
        assert!(matches!(said("/me"), Err(Error::NothingSaid(c)) if c == "me"));
        assert!(matches!(said("/me  "), Err(Error::NothingSaid(_))));
        // The trout, as mIRC had it: something one does, to someone who has to be named.
        let slap = said("/slap Ann").unwrap();
        assert_eq!(
            (slap.kind, slap.body.as_str()),
            (Kind::Emote, "slaps Ann around a bit with a large trout")
        );
        assert!(matches!(said("/slap"), Err(Error::NothingSaid(_))));
    }

    /// The effect a message asks for: by an emoji anywhere in its text (the first, of
    /// several), or by Element's message type for it, which is then shown as text.
    #[test]
    fn a_message_asks_for_an_effect() {
        let of = |text: &str| effect_of(&compose(text, &[], &[], &[]).unwrap().msgtype);
        assert_eq!(of("Congratulations 🎉"), Some(Effect::Confetti));
        assert_eq!(of("🎊"), Some(Effect::Confetti));
        assert_eq!(of("happy new year 🎆🎉"), Some(Effect::Fireworks));
        assert_eq!(of("❄️ outside"), Some(Effect::Snow));
        assert_eq!(of("☃"), Some(Effect::Snow));
        assert_eq!(of("for you 💝"), Some(Effect::Hearts));
        assert_eq!(of("🎈 party"), Some(Effect::Balloons));
        assert_eq!(of("🫧"), Some(Effect::Bubbles));
        assert_eq!(of("/me throws 🎉 around"), Some(Effect::Confetti));
        assert_eq!(of("nothing to see"), None);
        assert_eq!(of("❤️ a plain heart is not enough"), None);
        let element: MessageType = serde_json::from_value(
            serde_json::json!({ "msgtype": "nic.custom.confetti", "body": "well done" }),
        )
        .unwrap();
        assert_eq!(effect_of(&element), Some(Effect::Confetti));
        let rain: MessageType = serde_json::from_value(
            serde_json::json!({ "msgtype": "io.element.effect.rainfall", "body": "drip" }),
        )
        .unwrap();
        assert_eq!(effect_of(&rain), None);
        assert_eq!(
            super::describe_msgtype(&rain, "drip".to_owned()),
            super::EventBody::Text {
                text: "drip".to_owned(),
                html: None
            }
        );
    }

    /// An effect's command puts its emoji after the words, which plays it in smaltino and in
    /// Element alike.
    #[test]
    fn an_effect_is_asked_for_with_a_command() {
        assert_eq!(said("/confetti well done").unwrap().body, "well done 🎉");
        assert_eq!(said("/confetti").unwrap().body, "🎉");
        assert_eq!(said("/fireworks").unwrap().body, "🎆");
        assert_eq!(said("/snowfall at last").unwrap().body, "at last ❄️");
        assert_eq!(said("/snow").unwrap().body, "❄️");
        assert_eq!(said("/hearts").unwrap().body, "💝");
        assert_eq!(
            said("/balloons Happy birthday!").unwrap().body,
            "Happy birthday! 🎈"
        );
        assert_eq!(said("/bubbles").unwrap().body, "🫧");
        assert_eq!(said("/confetti x").unwrap().kind, Kind::Text);
    }

    #[test]
    fn commands_make_the_right_kind_of_message() {
        let MessageType::Emote(emote) = compose("/me waves at *everyone*", &[], &[], &[])
            .unwrap()
            .msgtype
        else {
            panic!("not an emote");
        };
        assert_eq!(emote.body, "waves at *everyone*");
        assert_eq!(emote.formatted.unwrap().body, "waves at <em>everyone</em>");
        let MessageType::Text(plain) = compose("/plain **not bold**", &[], &[], &[])
            .unwrap()
            .msgtype
        else {
            panic!("not a text");
        };
        assert_eq!(
            (plain.body.as_str(), plain.formatted.is_none()),
            ("**not bold**", true)
        );
        // The face comes through Markdown whole.
        let MessageType::Text(shrug) = compose("/shrug **well**", &[], &[], &[]).unwrap().msgtype
        else {
            panic!("not a text");
        };
        assert_eq!(shrug.body, r"¯\_(ツ)_/¯ **well**");
        assert_eq!(
            shrug.formatted.unwrap().body,
            r"¯\_(ツ)_/¯ <strong>well</strong>"
        );
    }

    fn person(id: &str, name: Option<&str>, own: bool) -> Nameable {
        Nameable {
            user_id: id.try_into().unwrap(),
            name: name.map(str::to_owned),
            own,
        }
    }

    /// The room of the tests below: the user, "smaltino", "Ann Lee", two "Bob"s, and
    /// someone whose name is the first part of another's ID.
    fn room() -> Vec<Nameable> {
        vec![
            person("@me:example.org", Some("Me"), true),
            person("@claude:example.org", Some("smaltino"), false),
            person("@ann:example.org", Some("Ann Lee"), false),
            person("@annie:example.org", Some("Ann"), false),
            person("@bob1:example.org", Some("Bob"), false),
            person("@bob2:other.org", Some("Bob"), false),
            person("@carol:example.org", Some("dave"), false),
            person("@dave:example.org", None, false),
            person("@quote:example.org", Some("Q\"uote & co"), false),
        ]
    }

    /// The formatting and the mentions of a message written as `text` in [`room`].
    fn sent(text: &str) -> (String, Option<String>, Vec<String>) {
        parts(compose(text, &[], &[], &room()).unwrap())
    }

    /// The formatting and the mentions of a message written as `text`, with `chosen` (the
    /// words, the ID) chosen from the names offered; no other names are looked for.
    fn sent_choosing(text: &str, chosen: &[(&str, &str)]) -> (String, Option<String>, Vec<String>) {
        let mentions: Vec<Mention> = chosen
            .iter()
            .map(|&(text, id)| Mention {
                user_id: id.to_owned(),
                text: text.to_owned(),
            })
            .collect();
        parts(compose(text, &mentions, &[], &[]).unwrap())
    }

    /// The plain text, the formatting and who is meant of a message.
    fn parts(
        content: RoomMessageEventContentWithoutRelation,
    ) -> (String, Option<String>, Vec<String>) {
        let mentioned = content
            .mentions
            .map_or_default(|m| m.user_ids.iter().map(ToString::to_string).collect());
        let (body, html) = match content.msgtype {
            MessageType::Text(t) => (t.body, t.formatted.map(|f| f.body)),
            MessageType::Emote(e) => (e.body, e.formatted.map(|f| f.body)),
            other => panic!("{other:?}"),
        };
        (body, html, mentioned)
    }

    fn link(id: &str, words: &str) -> String {
        format!(r#"<a href="https://matrix.to/#/{id}">{words}</a>"#)
    }

    /// A name typed with an "@" that stands for one person in the room points at them, as
    /// if it had been chosen from the names offered: by their name, the first part of
    /// their ID, or their whole ID. The words stay as written.
    #[test]
    fn a_name_written_in_full_is_a_mention() {
        let (body, html, who) = sent("@smaltino hello\nhow are you?");
        assert_eq!(body, "@smaltino hello\nhow are you?");
        assert_eq!(
            html.as_deref(),
            Some(
                format!(
                    "{} hello<br />how are you?",
                    link("@claude:example.org", "smaltino")
                )
                .as_str()
            )
        );
        assert_eq!(who, ["@claude:example.org"]);
        // At the end, after a bracket, before a comma or a colon.
        let (_, html, who) = sent("thanks (@smaltino), and @ann: yes");
        let html = html.unwrap();
        assert!(
            html.contains(&format!("({})", link("@claude:example.org", "smaltino"))),
            "{html}"
        );
        assert!(
            html.contains(&format!("{}: yes", link("@ann:example.org", "ann"))),
            "{html}"
        );
        assert_eq!(who, ["@ann:example.org", "@claude:example.org"]);
        // The whole ID; a name with a space, which is not taken for a shorter one.
        let (_, html, who) = sent("@bob2:other.org and @Ann Lee, not @Ann!");
        let html = html.unwrap();
        assert!(
            html.contains(&link("@bob2:other.org", "bob2:other.org")),
            "{html}"
        );
        assert!(
            html.contains(&link("@ann:example.org", "Ann Lee")),
            "{html}"
        );
        assert!(
            html.contains(&format!("not {}!", link("@annie:example.org", "Ann"))),
            "{html}"
        );
        assert_eq!(
            who,
            ["@ann:example.org", "@annie:example.org", "@bob2:other.org"]
        );
        // In formatting, and in something one does.
        let (_, html, who) = sent("**hi** @smaltino");
        assert_eq!(
            html.as_deref(),
            Some(
                format!(
                    "<strong>hi</strong> {}",
                    link("@claude:example.org", "smaltino")
                )
                .as_str()
            )
        );
        assert_eq!(who, ["@claude:example.org"]);
        let (_, html, who) = sent("/me waves at @smaltino");
        assert!(
            html.unwrap()
                .contains(&link("@claude:example.org", "smaltino"))
        );
        assert_eq!(who, ["@claude:example.org"]);
        // A name with a quote and an ampersand in it, in plain words and in formatting.
        let (_, html, who) = sent(r#"to @Q"uote & co now"#);
        let html = html.unwrap();
        assert!(html.contains(r">Q&quot;uote &amp; co</a> now"), "{html}");
        assert_eq!(who, ["@quote:example.org"]);
        let (_, html, who) = sent(r#"**to** @Q"uote & co now"#);
        let html = html.unwrap();
        assert!(html.contains(r#">Q"uote &amp; co</a> now"#), "{html}");
        assert_eq!(who, ["@quote:example.org"]);
    }

    /// A name or the first part of an ID in letters of another case points at whom it
    /// stands for, where that is one other person. The words of the link are as written.
    #[test]
    fn a_name_in_another_case_is_a_mention() {
        let (body, html, who) = sent("@Smaltino hello");
        assert_eq!(body, "@Smaltino hello");
        assert_eq!(
            html.as_deref(),
            Some(format!("{} hello", link("@claude:example.org", "Smaltino")).as_str())
        );
        assert_eq!(who, ["@claude:example.org"]);
        let (_, html, who) = sent("@ann lee, @ANNIE and @Bob2!");
        let html = html.unwrap();
        assert!(
            html.contains(&link("@ann:example.org", "ann lee")),
            "{html}"
        );
        assert!(
            html.contains(&link("@annie:example.org", "ANNIE")),
            "{html}"
        );
        assert!(html.contains(&link("@bob2:other.org", "Bob2")), "{html}");
        assert_eq!(
            who,
            ["@ann:example.org", "@annie:example.org", "@bob2:other.org"]
        );
        // As written goes before any case: "@Ann" is Annie's name, "@ann" Ann's ID.
        let (_, html, who) = sent("@Ann and @ann");
        let html = html.unwrap();
        assert!(html.contains(&link("@annie:example.org", "Ann")), "{html}");
        assert!(html.contains(&link("@ann:example.org", "ann")), "{html}");
        assert_eq!(who, ["@ann:example.org", "@annie:example.org"]);
        // A name with a quote and an ampersand in it.
        let (_, html, who) = sent(r#"to @q"UOTE & CO now"#);
        assert!(
            html.unwrap().contains(r">q&quot;UOTE &amp; CO</a> now"),
            "a quote"
        );
        assert_eq!(who, ["@quote:example.org"]);
        // "@Room" is for everyone, in any case, though someone goes by "room".
        let mut people = room();
        people.push(person("@roomy:example.org", Some("room"), false));
        let content = compose("@Room look", &[], &[], &people).unwrap();
        assert!(content.mentions.is_none_or(|m| m.user_ids.is_empty()));
    }

    /// Only what stands for exactly one other person, as a word of its own, outside code
    /// and links: anything else stays as written, and "@room" is for everyone.
    #[test]
    fn only_a_name_that_says_who_is_a_mention() {
        for text in [
            // Two go by it; one goes by what is the first part of another's ID.
            "@Bob are you there?",
            "@dave look",
            // The user.
            "@Me and @me",
            // In code, in a link, in an address, in a word.
            "`@smaltino` and\n```\n@smaltino\n```",
            "[@smaltino](https://example.org) <https://example.org/@smaltino>",
            "https://matrix.to/#/@smaltino and mail@smaltino and @smaltino.org and @smaltino's",
            "see https://example.org/(@smaltino)",
            // Nobody of that name; not the name.
            "@nobody @smaltinos",
            // In another case: two go by it ("ann", "Ann"), or the user does.
            "@BOB and @ANN, @ME",
            // A whole ID is written as it is.
            "@CLAUDE:example.org",
        ] {
            let (body, html, who) = sent(text);
            assert_eq!(body, text);
            assert!(who.is_empty(), "{text}: {who:?} in {html:?}");
            assert!(
                !html.unwrap_or_default().contains("matrix.to/#/@claude"),
                "{text}"
            );
        }
        let (_, _, who) = sent("@room look");
        assert_eq!(who, Vec::<String>::new());
        // Sent as written: as written.
        let (_, html, who) = sent("/plain @smaltino");
        assert_eq!((html, who.len()), (None, 0));
    }

    /// An underlining goes as formatting alone: the plain text is without its marks, also
    /// beside a mention and after `/me`; a message sent as written keeps them.
    #[test]
    fn an_underlining_is_not_in_the_plain_text() {
        assert_eq!(
            sent("do <u>not</u> **touch** it"),
            (
                "do not **touch** it".to_owned(),
                Some("do <u>not</u> <strong>touch</strong> it".to_owned()),
                Vec::new()
            )
        );
        let (body, html, who) = sent("<u>@ann, look</u>");
        assert_eq!(body, "@ann, look");
        assert_eq!(who, ["@ann:example.org"]);
        let html = html.unwrap();
        assert!(
            html.starts_with("<u><a href=") && html.ends_with("look</u>"),
            "{html}"
        );
        assert_eq!(sent("/me <u>waves</u>").0, "waves");
        assert_eq!(
            sent("/plain <u>as is</u>"),
            ("<u>as is</u>".to_owned(), None, Vec::new())
        );
    }

    /// What is hidden (a spoiler) is in the formatting alone, and its writer gets it back in the
    /// box: as formatted as any words are, with those it mentions.
    #[test]
    fn what_is_hidden_is_not_in_the_plain_text() {
        let to = link("@ann:example.org", "ann");
        for (typed, plain, html) in [
            (
                "it was ||Fin||",
                "it was [Spoiler]",
                "it was <||Fin||>".to_owned(),
            ),
            (
                "/me saw ||*it*||",
                "saw [Spoiler]",
                "saw <||<em>it</em>||>".to_owned(),
            ),
            (
                "/me is ||dead\n\nor not||",
                "is [Spoiler]",
                "<p>is <||dead||></p>\n<p><||or not||></p>\n".to_owned(),
            ),
            ("||@ann, look||", "[Spoiler]", format!("<||{to}, look||>")),
            ("||a|| @ann", "[Spoiler] @ann", format!("<||a||> {to}")),
            (
                "<u>a</u> ||<u>b</u>|| `<u>`",
                "a [Spoiler] `<u>`",
                "<u>a</u> <||<u>b</u>||> <code>&lt;u&gt;</code>".to_owned(),
            ),
            (
                "<u>a ||b|| c</u>",
                "a [Spoiler] c",
                "<u>a <||b||> c</u>".to_owned(),
            ),
            // The command, for all of it.
            (
                "/spoiler it **was**",
                "[Spoiler]",
                "<||it <strong>was</strong>||>".to_owned(),
            ),
            ("/Spoiler a || b", "[Spoiler]", "<||a || b||>".to_owned()),
            (
                "/shrug ||well||",
                r"¯\_(ツ)_/¯ [Spoiler]",
                r"¯\_(ツ)_/¯ <||well||>".to_owned(),
            ),
            // An answer right under a quote (`quotes.rs`).
            (
                "> a\nb ||c|| d",
                "> a\nb [Spoiler] d",
                "<blockquote>\n<p>a</p>\n</blockquote>\n<p>b <||c||> d</p>\n".to_owned(),
            ),
        ] {
            let html = html
                .replace("<||", "<span data-mx-spoiler>")
                .replace("||>", "</span>");
            let (body, formatted, _) = sent(typed);
            assert_eq!((body.as_str(), formatted), (plain, Some(html)), "{typed}");
        }
        assert_eq!(sent("||@ann||").2, ["@ann:example.org"]);
        assert_eq!(
            sent("/plain ||as is||"),
            ("||as is||".to_owned(), None, Vec::new())
        );
        assert!(matches!(
            said("/spoiler"),
            Err(crate::Error::NothingSaid(_))
        ));
        // An emoji of one's own is a picture there too, and everyone can be meant.
        let wave = [emoji("wave")];
        let content = compose("||:wave: @room||", &[], &wave, &[]).unwrap();
        assert!(content.mentions.is_some_and(|m| m.room));
        let MessageType::Text(text) = &content.msgtype else {
            panic!()
        };
        assert!(
            text.formatted
                .as_ref()
                .unwrap()
                .body
                .contains("<span data-mx-spoiler><img ")
        );
        // As it is shown, and what its writer corrects.
        let body = super::describe_msgtype(&content.msgtype, text.body.clone());
        assert_eq!(body.preview(), "Message with a spoiler");
        for editable in [true, false] {
            let typed = body.typed(editable, None);
            assert_eq!(typed.as_deref(), Some("||:wave: @room||"));
        }
        // And what is kept of the conversation elsewhere (`export.rs`).
        let kept = body.saying("||:wave: @room||".to_owned());
        assert!(matches!(kept, EventBody::Text { text, .. } if text == "||:wave: @room||"));
    }

    /// Under a file words go as they are typed; but what somebody hides is hidden there too.
    #[test]
    fn what_is_hidden_under_a_file_is_hidden() {
        let (caption, who) = caption_with_names("||**Fin** wins||, @smaltino", &room());
        let caption = caption.unwrap();
        assert_eq!(caption.body, "[Spoiler], @smaltino");
        let to = link("@claude:example.org", "smaltino");
        assert_eq!(
            caption.formatted.unwrap().body,
            format!("<span data-mx-spoiler><strong>Fin</strong> wins</span>, {to}")
        );
        assert_eq!(who.len(), 1);
        // The command for all of it is one here too, and no other is.
        let caption = |typed: &str| caption_with_names(typed, &room()).0.unwrap();
        let all = caption("/spoiler Fin");
        assert_eq!(all.body, "[Spoiler]");
        assert_eq!(
            all.formatted.unwrap().body,
            "<span data-mx-spoiler>Fin</span>"
        );
        for typed in ["/spoiler", "/spoilers Fin", "/me waves"] {
            assert_eq!(caption(typed).body, typed);
        }
        assert!(
            caption_with_names("**Fin** wins", &room())
                .0
                .unwrap()
                .formatted
                .is_none()
        );
    }

    /// Nobody is asked for the page of a link that will be hidden.
    #[test]
    fn a_hidden_link_is_not_asked_about() {
        let first = super::first_link_written;
        assert_eq!(
            first("see https://a.example/b").as_deref(),
            Some("https://a.example/b")
        );
        assert_eq!(first("||https://a.example/b||"), None);
        assert_eq!(first("/spoiler https://a.example/b"), None);
        assert_eq!(
            first("/me https://a.example/b").as_deref(),
            Some("https://a.example/b")
        );
        assert_eq!(
            first("||https://a.example/b|| https://c.example").as_deref(),
            Some("https://c.example")
        );
    }

    /// A mention that was chosen stays as it was, and a name typed beside it is one too.
    #[test]
    fn a_chosen_mention_and_a_typed_one() {
        let chosen = [Mention {
            user_id: "@bob1:example.org".to_owned(),
            text: "@Bob".to_owned(),
        }];
        let content = compose("@Bob and @smaltino", &chosen, &[], &room()).unwrap();
        let MessageType::Text(text) = content.msgtype else {
            panic!()
        };
        let html = text.formatted.unwrap().body;
        assert_eq!(
            html,
            format!(
                "{} and {}",
                link("@bob1:example.org", "Bob"),
                link("@claude:example.org", "smaltino")
            )
        );
        let who: Vec<_> = content
            .mentions
            .unwrap()
            .user_ids
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(who, ["@bob1:example.org", "@claude:example.org"]);
    }

    /// A mention that was chosen is a link where its words stand as a word of their own:
    /// at the start or the end, before a comma or a stop, in formatting. Not in an e-mail
    /// address or a longer name ("hello@smaltino.org", "@smaltino.org"); the words stay as
    /// they were written.
    #[test]
    fn a_chosen_mention_only_as_a_word_of_its_own() {
        let smaltino = [("@smaltino", "@claude:example.org")];
        let to = |words: &str| link("@claude:example.org", words);
        for (text, html) in [
            ("@smaltino, hi", format!("{}, hi", to("smaltino"))),
            ("hi @smaltino.", format!("hi {}.", to("smaltino"))),
            ("hi @smaltino", format!("hi {}", to("smaltino"))),
            ("(@smaltino): look", format!("({}): look", to("smaltino"))),
            (
                "write to hello@smaltino.org, @smaltino",
                format!("write to hello@smaltino.org, {}", to("smaltino")),
            ),
            (
                "@smaltino.org and @smaltino_bot are not @smaltino!",
                format!(
                    "@smaltino.org and @smaltino_bot are not {}!",
                    to("smaltino")
                ),
            ),
            (
                "**hi** @smaltino",
                format!("<strong>hi</strong> {}", to("smaltino")),
            ),
        ] {
            let (body, formatted, who) = sent_choosing(text, &smaltino);
            assert_eq!(body, text);
            assert_eq!(formatted.as_deref(), Some(html.as_str()), "{text}");
            assert_eq!(who, ["@claude:example.org"], "{text}");
        }
        // Nowhere as a word of its own: no link, though the person is still meant, as they
        // were chosen.
        let text = "mail hello@smaltino.org or see @smaltino.org";
        let (body, formatted, who) = sent_choosing(text, &smaltino);
        assert_eq!((body.as_str(), formatted), (text, None));
        assert_eq!(who, ["@claude:example.org"]);
        // Something one does.
        let (_, formatted, _) =
            sent_choosing("/me mails hello@smaltino.org for @smaltino", &smaltino);
        assert_eq!(
            formatted.as_deref(),
            Some(format!("mails hello@smaltino.org for {}", to("smaltino")).as_str())
        );
        // Words without an "@", as a program may choose them: all of them are the link's.
        let (_, formatted, _) = sent_choosing(
            "smaltino, the kiln is hot; ask smaltino.org",
            &[("smaltino", "@claude:example.org")],
        );
        assert_eq!(
            formatted.as_deref(),
            Some(format!("{}, the kiln is hot; ask smaltino.org", to("smaltino")).as_str())
        );
        // Words with a quote and an ampersand in them, in plain words and in formatting.
        let quote = [(r#"@Q"uote & co"#, "@quote:example.org")];
        let (_, formatted, _) = sent_choosing(r#"to @Q"uote & co now"#, &quote);
        let formatted = formatted.unwrap();
        assert!(
            formatted.contains(r">Q&quot;uote &amp; co</a> now"),
            "{formatted}"
        );
        let (_, formatted, _) = sent_choosing(r#"**to** @Q"uote & co now"#, &quote);
        let formatted = formatted.unwrap();
        assert!(
            formatted.contains(r#">Q"uote &amp; co</a> now"#),
            "{formatted}"
        );
    }

    /// A chosen mention's words in code, in a link or in a web address stay as written.
    #[test]
    fn a_chosen_mention_not_in_code_or_links() {
        let smaltino = [("@smaltino", "@claude:example.org")];
        let to = link("@claude:example.org", "smaltino");
        let text = "`@smaltino` and\n```\n@smaltino\n```\nand\n\n    @smaltino\n\nbye @smaltino";
        let (body, formatted, _) = sent_choosing(text, &smaltino);
        assert_eq!(body, text);
        let formatted = formatted.unwrap();
        assert!(
            formatted.contains("<code>@smaltino</code> and"),
            "{formatted}"
        );
        assert!(
            formatted.contains("<pre><code>@smaltino\n</code></pre>"),
            "{formatted}"
        );
        assert!(formatted.contains(&format!("bye {to}")), "{formatted}");
        assert_eq!(formatted.matches("matrix.to").count(), 1, "{formatted}");
        for text in [
            "[x](https://example.org/@smaltino) and [@smaltino](https://example.org/)",
            "<https://example.org/@smaltino>",
            "see https://example.org/@smaltino",
            "see https://example.org/(@smaltino) and https://matrix.to/#/@smaltino:example.org",
        ] {
            let (body, formatted, _) = sent_choosing(text, &smaltino);
            assert_eq!(body, text);
            let formatted = formatted.unwrap_or_default();
            assert!(
                !formatted.contains("matrix.to/#/@claude"),
                "{text}: {formatted}"
            );
        }
        // The link that was there stays as it was.
        let (_, formatted, _) =
            sent_choosing("[x](https://example.org/@smaltino) @smaltino", &smaltino);
        assert_eq!(
            formatted.as_deref(),
            Some(format!(r#"<a href="https://example.org/@smaltino">x</a> {to}"#).as_str())
        );
    }

    /// Of two chosen mentions where the words of one begin those of the other, the longer
    /// words go first: "@Ann Lee" is not cut up by "@Ann", and a link that was made is not
    /// looked into again.
    #[test]
    fn chosen_mentions_the_longer_first() {
        let chosen = [
            ("@Ann", "@annie:example.org"),
            ("@ann", "@ann:example.org"),
            ("@Ann Lee", "@ann:example.org"),
        ];
        let (body, formatted, who) = sent_choosing("@Ann Lee and @Ann, ask @ann", &chosen);
        assert_eq!(body, "@Ann Lee and @Ann, ask @ann");
        assert_eq!(
            formatted.as_deref(),
            Some(
                format!(
                    "{} and {}, ask {}",
                    link("@ann:example.org", "Ann Lee"),
                    link("@annie:example.org", "Ann"),
                    link("@ann:example.org", "ann")
                )
                .as_str()
            )
        );
        assert_eq!(who, ["@ann:example.org", "@annie:example.org"]);
        // Words that are longer than the name are not it.
        let (_, formatted, _) = sent_choosing("@Ann Leeroy", &chosen);
        assert_eq!(
            formatted.as_deref(),
            Some(format!("{} Leeroy", link("@annie:example.org", "Ann")).as_str())
        );
    }

    /// Under a file, plain words stay plain, a name made a mention.
    #[test]
    fn a_name_under_a_file() {
        let (caption, who) = caption_with_names("look @smaltino <here>", &room());
        let caption = caption.unwrap();
        assert_eq!(caption.body, "look @smaltino <here>");
        assert_eq!(
            caption.formatted.unwrap().body,
            format!(
                "look {} &lt;here&gt;",
                link("@claude:example.org", "smaltino")
            )
        );
        assert_eq!(who.len(), 1);
        let (caption, who) = caption_with_names("no one here", &room());
        assert!(caption.unwrap().formatted.is_none() && who.is_empty());
        assert!(caption_with_names("", &room()).0.is_none());
    }

    fn safe(html: &str) -> String {
        safe_html(Some(&FormattedBody::html(html))).unwrap_or_default()
    }

    #[test]
    fn formatting_is_kept() {
        let kept =
            "<p><strong>bold</strong> <em>and</em> <code>code</code></p><ul><li>one</li></ul>";
        assert_eq!(safe(kept), kept);
        assert_eq!(
            safe(r#"<a href="https://example.org/a?b=c">a link</a>"#),
            r#"<a href="https://example.org/a?b=c">a link</a>"#
        );
        assert_eq!(
            safe("<pre><code class=\"language-rust\">fn main() {}</code></pre>"),
            "<pre><code class=\"language-rust\">fn main() {}</code></pre>"
        );
    }

    /// A table keeps its cells' alignment, however the writer's app put it, as `align`; and
    /// nothing else of their attributes.
    #[test]
    fn a_tables_cells_keep_their_alignment() {
        assert_eq!(
            safe(concat!(
                r#"<table><thead><tr><th style="text-align: center">a</th><th align="RIGHT">b</th>"#,
                r#"<th style="color: red; text-align:left;" align="right">c</th><th>d</th></tr></thead>"#,
                r#"<tbody><tr><td style="text-align: justify">1</td><td align="middle" onclick="x()">2</td>"#,
                r#"<td style="position: fixed">3</td><td colspan="2">4</td></tr></tbody></table>"#,
            )),
            concat!(
                r#"<table><thead><tr><th align="center">a</th><th align="right">b</th>"#,
                r#"<th align="left">c</th><th>d</th></tr></thead>"#,
                "<tbody><tr><td>1</td><td>2</td><td>3</td><td>4</td></tr></tbody></table>",
            )
        );
        // (Elsewhere `align` is not kept.)
        assert_eq!(safe(r#"<p align="center">x</p>"#), "<p>x</p>");
    }

    /// The formatting of a message as it came, from which a table's alignment is read
    /// (the SDK's timeline has cleaned it away): an edit's new formatting.
    #[test]
    fn the_formatting_as_sent_is_the_latest() {
        let raw = |json: serde_json::Value| {
            matrix_sdk::ruma::serde::Raw::<matrix_sdk::ruma::events::AnySyncTimelineEvent>::from_json(
                serde_json::value::to_raw_value(&json).unwrap(),
            )
        };
        let sent = raw(serde_json::json!({ "type": "m.room.message", "content": {
            "msgtype": "m.text", "body": "a", "format": "org.matrix.custom.html",
            "formatted_body": "<table><tr><td align=\"right\">a</td></tr></table>",
        }}));
        assert_eq!(
            super::formatting_as_sent(&sent).as_deref(),
            Some("<table><tr><td align=\"right\">a</td></tr></table>")
        );
        let edit = raw(serde_json::json!({ "type": "m.room.message", "content": {
            "msgtype": "m.text", "body": "* b", "format": "org.matrix.custom.html", "formatted_body": "* <b>b</b>",
            "m.new_content": { "msgtype": "m.text", "body": "b", "format": "org.matrix.custom.html", "formatted_body": "<b>b</b>" },
        }}));
        assert_eq!(
            super::formatting_as_sent(&edit).as_deref(),
            Some("<b>b</b>")
        );
        let plain = raw(
            serde_json::json!({ "type": "m.room.message", "content": { "msgtype": "m.text", "body": "c" }}),
        );
        assert_eq!(super::formatting_as_sent(&plain), None);
    }

    #[test]
    fn anything_that_could_run_or_load_is_gone() {
        for (dirty, clean) in [
            ("ok<script>alert(1)</script>", "ok"),
            ("ok<style>body { display: none }</style>", "ok"),
            (r#"ok<img src="x" onerror="alert(1)">"#, "ok"),
            (
                // A picture in the text: one the interface fetches, never the browser.
                r#"ok<img src="mxc://example.org/abc" alt="a picture" onload="x()">"#,
                r#"ok<img data-mx-emoticon="" data-mxc="mxc://example.org/abc" alt="a picture" title="a picture">"#,
            ),
            (
                r#"ok<img src="https://example.org/x.png" alt="&lt;b&gt;" onerror="x()">"#,
                "ok&lt;b&gt;",
            ),
            (
                r#"<b onclick="alert(1)" style="position:fixed">ok</b>"#,
                "<b>ok</b>",
            ),
            (r#"<a href="javascript:alert(1)">ok</a>"#, "ok"),
            (r#"<a href="data:text/html,x">ok</a>"#, "ok"),
            // An attribute that sorts before `href` stopped ruma-html's check of the link's
            // scheme (see `links_checked`).
            (r#"<a class="x" href="javascript:alert(1)">ok</a>"#, "ok"),
            (r#"<a data-x="1" href="data:text/html,x">ok</a>"#, "ok"),
            (
                r#"<a download="" href="intent://x#Intent;scheme=y;end">ok</a>"#,
                "ok",
            ),
            (
                r#"<a class="x" href="https://example.org">ok</a>"#,
                r#"<a href="https://example.org">ok</a>"#,
            ),
            (
                r#"<a href="https://example.org" target="_top" onmouseover="x()">ok</a>"#,
                r#"<a href="https://example.org">ok</a>"#,
            ),
            (r#"ok<iframe src="https://example.org"></iframe>"#, "ok"),
            // A list numbered from further than an interface counts.
            (
                r#"<ol start="9223372036854775807"><li>a</li></ol>"#,
                "<ol><li>a</li></ol>",
            ),
            (r#"<ol start="x"><li>a</li></ol>"#, "<ol><li>a</li></ol>"),
            (
                r#"<ol start="1000000000"><li>a</li></ol>"#,
                r#"<ol start="1000000000"><li>a</li></ol>"#,
            ),
            (
                r#"<ol start="-3"><li>a</li></ol>"#,
                r#"<ol start="-3"><li>a</li></ol>"#,
            ),
            (r#"ok<svg onload="alert(1)"><text>x</text></svg>"#, "ok"),
            (
                r#"<form action="https://example.org"><input name="q">ok</form>"#,
                "ok",
            ),
            (
                "<mx-reply><blockquote>quoted</blockquote></mx-reply>ok",
                "ok",
            ),
            ("<marquee>ok</marquee>", "ok"),
        ] {
            assert_eq!(safe(dirty), clean, "from {dirty}");
        }
    }

    /// Why something is hidden (a spoiler's reason) stands before it, as the specification
    /// asks: as words, short, on one line, whatever its writer put there.
    #[test]
    fn why_something_is_hidden_stands_before_it() {
        assert_eq!(
            safe("it was <span data-mx-spoiler=\"who\">the cat</span>"),
            "it was (who) <span data-mx-spoiler=\"who\">the cat</span>"
        );
        for none in ["", " \n\t ", "&#x202e;"] {
            assert_eq!(
                safe(&format!("<span data-mx-spoiler=\"{none}\">the cat</span>")),
                "<span data-mx-spoiler=\"\">the cat</span>",
                "{none:?}"
            );
        }
        // What looks like formatting is words, and what is written about one stays that.
        assert_eq!(
            safe("<span data-mx-spoiler=\"<b>A</b>&#10;&amp;  &quot;B&quot;\">c</span>"),
            "(&lt;b&gt;A&lt;/b&gt; &amp; \"B\") <span data-mx-spoiler=\"&lt;b&gt;A&lt;/b&gt; &amp; &quot;B&quot;\">c</span>"
        );
        let about = "write <code>&lt;span data-mx-spoiler=\"x\"&gt;</code>";
        assert_eq!(safe(about), about);
        // Cut where it goes on and on, and nothing it opens turns the words after it.
        let long = safe(&format!(
            "<span data-mx-spoiler=\"{}\">c</span>",
            "é".repeat(5000)
        ));
        assert!(
            long.starts_with(&format!("({}…) <span", "é".repeat(80))),
            "{long}"
        );
        assert!(long.len() < 600, "{long}");
        assert!(safe("<span data-mx-spoiler=\"\u{202e}who\">c</span>").starts_with("(who) <span"));
    }

    #[test]
    fn nothing_left_means_no_formatting() {
        assert_eq!(
            safe_html(Some(&FormattedBody::html("<script>alert(1)</script>"))),
            None
        );
        assert_eq!(safe_html(None), None);
    }

    /// A link to a space taken away, which the SDK cannot read (matrix-org/matrix-rust-sdk
    /// issue 7532), is a change of the room's state like the link itself; other state it
    /// cannot read stays unsupported.
    #[test]
    fn a_space_link_taken_away_is_a_change_of_state() {
        let failed = |event_type: &str| TimelineItemContent::FailedToParseState {
            event_type: event_type.into(),
            state_key: "!studio:example.org".to_owned(),
            error: std::sync::Arc::new(serde_json::from_str::<u8>("{}").unwrap_err()),
        };
        let sender = <&matrix_sdk::ruma::UserId>::try_from("@hana:example.org").unwrap();
        for kind in ["m.space.parent", "m.space.child"] {
            assert_eq!(
                describe(&failed(kind), sender, None),
                EventBody::State {
                    event_type: kind.to_owned()
                }
            );
        }
        assert_eq!(
            describe(&failed("m.room.name"), sender, None),
            EventBody::Unsupported {
                event_type: Some("m.room.name".to_owned())
            }
        );
    }

    /// A file's name that turns its own ending around (an override left open) shows the
    /// ending it really has: `photo<RLO>gnp.apk` read "photokpa.png".
    #[test]
    fn a_files_name_cannot_hide_its_ending() {
        let file: MessageType = serde_json::from_value(serde_json::json!({
            "msgtype": "m.file",
            "body": "photo\u{202E}gnp.apk",
            "url": "mxc://example.org/abc",
        }))
        .unwrap();
        let super::EventBody::Media { filename, .. } =
            super::describe_msgtype(&file, "photo\u{202E}gnp.apk".to_owned())
        else {
            panic!("a file");
        };
        assert_eq!(filename, "photognp.apk");
    }

    /// Why someone was removed or banned is shown after it as one line of plain text: a
    /// reason of several lines in one, one of nothing but white space as none, and a very
    /// long one cut short between two characters as people see them.
    #[test]
    fn a_reason_is_shown_as_one_line_of_its_own_length() {
        assert_eq!(
            reason_shown(" left the kiln on "),
            Some("left the kiln on".to_owned())
        );
        assert_eq!(
            reason_shown("clay\non the\r\n\tceiling\u{0}"),
            Some("clay on the ceiling".to_owned())
        );
        assert_eq!(reason_shown("<b>loud</b>"), Some("<b>loud</b>".to_owned()));
        assert_eq!(reason_shown(" \n "), None);
        let long = "🏳️‍🌈".repeat(REASON_SHOWN + 1);
        let shown = reason_shown(&long).unwrap();
        assert_eq!(shown, format!("{}…", "🏳️‍🌈".repeat(REASON_SHOWN)));
        assert_eq!(
            reason_shown(&"a".repeat(REASON_SHOWN)),
            Some("a".repeat(REASON_SHOWN))
        );
        // (No space before the ellipsis where the cut falls after one.)
        let words = format!("{} more", "a".repeat(REASON_SHOWN - 1));
        assert_eq!(
            reason_shown(&words),
            Some(format!("{}…", "a".repeat(REASON_SHOWN - 1)))
        );
    }
}
