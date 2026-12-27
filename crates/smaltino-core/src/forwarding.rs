//! Sending a message on to other rooms: what goes, and the files of it.
//!
//! Words and a place go as they are, words with the card of their link: the one that was sent
//! along with them, or that this device had of it already (`bundled.rs`), its picture put up anew
//! for each room. Before what is sent on go the user's own words, where there are any: a message
//! of its own, read as what is written in that room is.
//!
//! A file goes as a file of its own: its bytes, and
//! those of its small version, are fetched here (from the device's cache, where it was looked
//! at before) and go into each room as a new attachment does, through that room's send queue:
//! put up once for each room, encrypted anew where the room is and plain where it is not, and
//! shown there at once. What the message says of the file goes along whole ([`described`]):
//! its name, the words under it with their formatting, its kind, its measures, how long it
//! plays, a voice message's waveform, the blur that stands for a picture until it is there.
//! The address the file had goes nowhere: a file that cannot be fetched is not sent on
//! ([`Error::FileNotFetched`]).
//!
//! Nothing is queued in any room before all the files are here, so that nothing of several
//! messages has gone where one cannot, and "Try again" sends none of them twice. From then on
//! it is in the queue's keeping, as anything written in the room: through a lost connection and
//! a new start of the app. Until then it is in this process alone, but not in the hands of
//! whoever asked: an app that stops waiting (its user left the conversation) stops none of it.
//!
//! The files are held in memory while they are queued, once for all the rooms, and each is
//! there once more for every room it is going up to. So where that would be much
//! ([`SIDE_BY_SIDE`]), the rooms have it one after another, and more than a device can hold
//! ([`HELD_AT_MOST`]) is refused before anything is fetched, as is a file over the size the
//! server takes.

use std::{
    io::Cursor,
    sync::{Arc, PoisonError},
    task::Poll,
    time::Duration,
};

use futures_util::{future::join_all, poll};
use matrix_sdk::{
    Client, Room,
    attachment::{
        AttachmentConfig, AttachmentInfo, BaseAudioInfo, BaseFileInfo, BaseImageInfo,
        BaseVideoInfo, Thumbnail,
    },
    executor::{JoinHandle, spawn},
    media::{MediaError, MediaFormat, MediaRequestParameters},
    ruma::{
        OwnedTransactionId, UInt,
        events::room::{
            MediaSource,
            message::{FormattedBody, MessageType, TextMessageEventContent},
        },
        serde::Raw,
    },
    send_queue::{LocalEcho, LocalEchoContent, RoomSendQueueUpdate, SendQueueUpdate},
    sleep::sleep,
    timeout::timeout,
};
use matrix_sdk_ui::timeline::EventTimelineItem;
use serde_json::{Map, Value};
use tokio::sync::{
    Mutex, OnceCell, OwnedMutexGuard,
    broadcast::{Receiver, error::RecvError},
};

use crate::{
    BundledPreview, Error, EventBody, LinkPreview, NotSent, Result, TimelineHandle,
    bundled::{sent_on, sniffed, taken_along},
    pause::Pausing,
    rooms::settle,
    several::{joined, written_in},
    timeline::{GALLERY_TYPES, describe_msgtype, gallery_files},
    turns::Turn,
};

const MIB: u64 = 1024 * 1024;

/// How much the files of one forwarding may come to together: they are in memory until they
/// are queued, and one of them two or three times over while it is encrypted and goes up. A
/// browser gives a page less than a device gives an app.
const HELD_AT_MOST: u64 = if cfg!(target_family = "wasm") {
    128 * MIB
} else {
    256 * MIB
};

/// How much goes up to all the rooms at once: beyond it, they have it one after another.
const SIDE_BY_SIDE: u64 = if cfg!(target_family = "wasm") {
    32 * MIB
} else {
    64 * MIB
};

/// How long a room's turn is kept for files that are being fetched, and pictures of cards that
/// are put up: what the cache has is there by then, and goes in its place. What takes longer does
/// not hold up what is written in the room meanwhile.
const AT_HAND: Duration = Duration::from_millis(500);

/// A file up to this size goes without asking the server first how large a file it takes: none
/// is known to take less, and one that does refuses it as it goes up.
const ALWAYS_TAKEN: u64 = MIB;

/// How long is waited for the server to say that. A device without a connection may have the
/// file, and can queue it.
const LIMIT_WITHIN: Duration = Duration::from_secs(3);

/// How long the next room waits at most for the files to have gone up to the one before.
const UP_WITHIN: Duration = Duration::from_mins(10);

/// What a message's content says beside the file and its words, and goes along: that the
/// picture is hidden until it is asked for, and why (MSC4193), and that a video is round
/// (MSC4546).
const GOES_ALONG: [&str; 6] = [
    "m.circle",
    "org.interferolog.circle",
    "m.spoiler",
    "m.spoiler.reason",
    "page.codeberg.everypizza.msc4193.spoiler",
    "page.codeberg.everypizza.msc4193.spoiler.reason",
];

/// What goes of one message, to every room alike.
#[derive(Debug)]
enum Passed {
    /// No file: all of it, as the content of the new message, but for what that says of the card
    /// of its link.
    Words(Value, BundledPreview),
    File(PassedFile),
    /// Several files in one message (MSC4274): the message without them, and each.
    Several(Map<String, Value>, Vec<PassedFile>),
}

/// A file to be sent on, with all that its message says of it.
#[derive(Debug)]
struct PassedFile {
    kind: Kind,
    source: MediaSource,
    small: Option<MediaSource>,
    /// The message's content, without a word of where the files are.
    said: Map<String, Value>,
}

/// What a file was sent as, whatever its media type says: a picture sent as a file stays one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Image,
    Video,
    Audio,
    File,
}

/// A file that was fetched, and its small version.
#[derive(Debug)]
struct Held {
    whole: Vec<u8>,
    small: Option<Vec<u8>>,
}

impl Held {
    /// How much is held with it.
    fn len(&self) -> u64 {
        let small = self.small.as_ref().map_or(0, Vec::len);
        (self.whole.len() + small) as u64
    }
}

impl Passed {
    /// What goes of a message that says `msgtype`, whose content was `raw` as its sender's app
    /// wrote it: all of it, or of several files the one at the place `at` among those shown,
    /// by itself and with its own words. None where there is no such file. `known` gives what
    /// this device has of a link already.
    fn of(
        msgtype: &MessageType,
        raw: Option<&Map<String, Value>>,
        at: Option<&str>,
        known: &dyn Fn(&str) -> Option<LinkPreview>,
    ) -> Option<Self> {
        if let Some(at) = at {
            let (raw, file, _) = gallery_files(msgtype).into_iter().nth(at.parse().ok()?)?;
            return PassedFile::of(&file, Some(&raw)).map(Self::File);
        }
        if let Some(file) = PassedFile::of(msgtype, raw) {
            return Some(Self::File(file));
        }
        let mut content = object(msgtype)?;
        if !GALLERY_TYPES.contains(&msgtype.msgtype()) {
            let card = match describe_msgtype(msgtype, msgtype.body().to_owned()) {
                EventBody::Text { text, html }
                | EventBody::Emote { text, html }
                | EventBody::Notice { text, html } => {
                    let raw = Value::Object(raw.cloned().unwrap_or_default());
                    sent_on(&raw, &text, html.as_deref(), known)
                }
                _ => BundledPreview::Absent,
            };
            return Some(Self::Words(Value::Object(content), card));
        }
        content.retain(|key, _| {
            matches!(
                key.as_str(),
                "msgtype" | "body" | "format" | "formatted_body"
            )
        });
        let files = gallery_files(msgtype)
            .into_iter()
            .filter_map(|(raw, file, _)| PassedFile::of(&file, Some(&raw)))
            .collect();
        Some(Self::Several(content, files))
    }

    /// Adds `value` to the new message's content under `key`.
    fn mark(&mut self, key: &str, value: Value) {
        let content = match self {
            Self::Words(content, _) => content.as_object_mut(),
            Self::File(file) => Some(&mut file.said),
            Self::Several(content, _) => Some(content),
        };
        if let Some(content) = content {
            content.insert(key.to_owned(), value);
        }
    }

    fn files(&self) -> &[PassedFile] {
        match self {
            Self::Words(..) => &[],
            Self::File(file) => std::slice::from_ref(file),
            Self::Several(_, files) => files,
        }
    }
}

impl PassedFile {
    /// The file of a message that says `msgtype`, if it is one with a file.
    fn of(msgtype: &MessageType, raw: Option<&Map<String, Value>>) -> Option<Self> {
        let (kind, source, small) = match msgtype {
            MessageType::Image(c) => (
                Kind::Image,
                &c.source,
                c.info
                    .as_ref()
                    .and_then(|info| info.thumbnail_source.as_ref()),
            ),
            MessageType::Video(c) => (
                Kind::Video,
                &c.source,
                c.info
                    .as_ref()
                    .and_then(|info| info.thumbnail_source.as_ref()),
            ),
            MessageType::File(c) => (
                Kind::File,
                &c.source,
                c.info
                    .as_ref()
                    .and_then(|info| info.thumbnail_source.as_ref()),
            ),
            MessageType::Audio(c) => (Kind::Audio, &c.source, None),
            _ => return None,
        };
        Some(Self {
            kind,
            source: source.clone(),
            small: small.cloned(),
            said: described(msgtype, raw)?,
        })
    }

    /// What the message says of the file under `info`.
    fn info(&self, key: &str) -> Option<&Value> {
        self.said.get("info")?.get(key)
    }

    /// How large the message says that the file is; nothing where it does not say.
    fn announced(&self) -> u64 {
        self.info("size").and_then(Value::as_u64).unwrap_or(0)
    }

    /// How wide and high the small version is: as the message says, or else as it is found to
    /// be, or else as the whole is, which has its shape. None where nothing says it.
    fn small_measures(&self, small: &[u8]) -> Option<(UInt, UInt)> {
        let said = |info: Option<&Value>| {
            let side = |key| UInt::try_from(info?.get(key)?.as_u64()?).ok();
            Some((side("w")?, side("h")?))
        };
        said(self.info("thumbnail_info"))
            .or_else(|| {
                let (width, height) = image::ImageReader::new(Cursor::new(small))
                    .with_guessed_format()
                    .ok()?
                    .into_dimensions()
                    .ok()?;
                Some((width.into(), height.into()))
            })
            .or_else(|| said(self.said.get("info")))
    }

    /// The file as a room's send queue takes it: its name, its media type, and the rest.
    fn attachment(&self, held: &Held) -> (String, mime::Mime, AttachmentConfig) {
        let size = UInt::try_from(held.whole.len()).ok();
        let info = match self.kind {
            Kind::Image => AttachmentInfo::Image(BaseImageInfo {
                size,
                ..Default::default()
            }),
            Kind::Video => AttachmentInfo::Video(BaseVideoInfo {
                size,
                ..Default::default()
            }),
            // (What makes it a voice message goes with the rest it says.)
            Kind::Audio => AttachmentInfo::Audio(BaseAudioInfo {
                size,
                ..Default::default()
            }),
            Kind::File => AttachmentInfo::File(BaseFileInfo { size }),
        };
        let thumbnail = held.small.as_ref().and_then(|small| {
            let (width, height) = self.small_measures(small)?;
            let said = self.info("thumbnail_info").and_then(|i| i.get("mimetype"));
            Some(Thumbnail {
                content_type: media_type(said, small),
                size: UInt::try_from(small.len()).unwrap_or(UInt::MAX),
                data: small.clone(),
                height,
                width,
            })
        });

        // The queue writes the content's fixed parts itself, and adds the rest to them.
        let mut rest = self.said.clone();
        rest.remove("msgtype");
        let body = text(rest.remove("body"));
        let named = rest.remove("filename").map(|name| text(Some(name)));
        let (filename, caption) = match named {
            // With a name of its own the file has words under it, or a body that says the name
            // once more: each as it was.
            Some(name) => {
                let mut caption = TextMessageEventContent::plain(body);
                caption.formatted = formatting(&rest);
                rest.remove("format");
                rest.remove("formatted_body");
                (name, Some(caption))
            }
            None => (body, None),
        };
        if let Some(Value::Object(info)) = rest.get_mut("info") {
            info.remove("mimetype");
            info.remove("size");
            if let Some(Value::Object(small)) = info.get_mut("thumbnail_info") {
                for written in ["w", "h", "size", "mimetype"] {
                    small.remove(written);
                }
            }
            if thumbnail.is_none() {
                info.remove("thumbnail_info");
            }
        }
        let config = AttachmentConfig {
            info: Some(info),
            thumbnail,
            caption,
            extra_content: Some(rest),
            ..Default::default()
        };
        let mime = media_type(self.info("mimetype"), &held.whole);
        (filename, mime, config)
    }

    /// The file as one of several in a message, at the addresses it now has.
    fn among(&self, source: &MediaSource, small: Option<&MediaSource>) -> Result<Value> {
        let mut item = self.said.clone();
        if let Some(kind) = item.remove("msgtype") {
            item.insert("itemtype".to_owned(), kind);
        }
        item.extend(address(source, "")?);
        if let Some(small) = small {
            let info = item
                .entry("info")
                .or_insert_with(|| Value::Object(Map::new()));
            if let Some(info) = info.as_object_mut() {
                info.extend(address(small, "thumbnail_")?);
            }
        } else if let Some(Value::Object(info)) = item.get_mut("info") {
            info.remove("thumbnail_info");
        }
        Ok(Value::Object(item))
    }
}

/// What a message with a file says of it, for another message with the same file: all that this
/// app knows of (`msgtype`), what else its sender's app wrote beside that in `raw` (the marks of
/// other apps under `info`, such as that a picture moves), and what is to be shown otherwise
/// than most ([`GOES_ALONG`]).
/// Not where any file is: neither what `msgtype` has, nor an address in the rest. Nor what else
/// there may be in the content, which is about that message and not the file: what it answers,
/// whom it mentions.
fn described(
    msgtype: &MessageType,
    raw: Option<&Map<String, Value>>,
) -> Option<Map<String, Value>> {
    let mut said = object(msgtype)?;
    for address in ["url", "file"] {
        said.remove(address);
    }
    if let Some(Value::Object(info)) = said.get_mut("info") {
        for address in ["thumbnail_url", "thumbnail_file"] {
            info.remove(address);
        }
    }
    for (key, written) in raw.into_iter().flatten() {
        if GOES_ALONG.contains(&key.as_str()) {
            said.insert(key.clone(), written.clone());
        } else if let Some(said) = said.get_mut(key) {
            add_what_is_missing(said, written);
        }
    }
    Some(said)
}

/// Adds to the members of `said` those that only `written` has, at any depth, but for the
/// address of a file.
fn add_what_is_missing(said: &mut Value, written: &Value) {
    let (Some(said), Some(written)) = (said.as_object_mut(), written.as_object()) else {
        return;
    };
    for (key, written) in written {
        if let Some(said) = said.get_mut(key) {
            add_what_is_missing(said, written);
        } else if !has_an_address(written) {
            said.insert(key.clone(), written.clone());
        }
    }
}

/// Whether there is the address of a file anywhere in `value`.
fn has_an_address(value: &Value) -> bool {
    match value {
        Value::String(text) => text.starts_with("mxc://"),
        Value::Array(values) => values.iter().any(has_an_address),
        Value::Object(fields) => fields.values().any(has_an_address),
        _ => false,
    }
}

/// Where a file is, as a content says it: under `url`, or `file` where it is encrypted, with
/// `before` in front.
fn address(source: &MediaSource, before: &str) -> Result<Map<String, Value>> {
    let Value::Object(fields) = serde_json::to_value(source)? else {
        return Ok(Map::new());
    };
    Ok(fields
        .into_iter()
        .map(|(key, value)| (format!("{before}{key}"), value))
        .collect())
}

fn object(msgtype: &MessageType) -> Option<Map<String, Value>> {
    match serde_json::to_value(msgtype) {
        Ok(Value::Object(content)) => Some(content),
        _ => None,
    }
}

fn text(value: Option<Value>) -> String {
    match value {
        Some(Value::String(text)) => text,
        _ => String::new(),
    }
}

fn formatting(content: &Map<String, Value>) -> Option<FormattedBody> {
    serde_json::from_value(Value::Object(content.clone())).ok()
}

/// The media type of a file: as its message `said`, or else as `bytes` begin.
fn media_type(said: Option<&Value>, bytes: &[u8]) -> mime::Mime {
    said.and_then(Value::as_str)
        .and_then(|said| said.parse().ok())
        .or_else(|| sniffed(bytes))
        .unwrap_or(mime::APPLICATION_OCTET_STREAM)
}

/// The content of `event` as its sender's app wrote it, with the latest correction of theirs.
fn as_written(event: &EventTimelineItem) -> Option<Map<String, Value>> {
    let mut content = event
        .latest_json()?
        .get_field::<Map<String, Value>>("content")
        .ok()??;
    match content.remove("m.new_content") {
        Some(Value::Object(corrected)) => Some(corrected),
        _ => Some(content),
    }
}

/// Messages on their way to one room or several.
#[derive(Debug)]
struct Forwarding {
    /// The user's own words, which go before it.
    words: Option<String>,
    what: Vec<Passed>,
    client: Client,
    pausing: Arc<Pausing>,
    /// To have the turn of each of the rooms by.
    turn: Turn,
    /// How many rooms they go to.
    rooms: u64,
    /// The files of all of `what`, in order: fetched once for all the rooms, and gone with the
    /// last that has them queued.
    held: OnceCell<Result<Vec<Held>, Arc<Error>>>,
    /// Held by the room whose turn it is, where they have the files one after another.
    row: Mutex<()>,
}

/// What came of queueing messages in one room.
pub(crate) struct Queued {
    /// The send queue's updates, from before the first of them was queued.
    pub(crate) updates: Receiver<SendQueueUpdate>,
    /// Those that were queued, by the transactions they go under.
    pub(crate) transactions: Vec<OwnedTransactionId>,
    /// Why the rest was not.
    pub(crate) problem: Option<Arc<Error>>,
}

impl TimelineHandle {
    /// Begins to forward the messages with the item IDs `ids`, in that order, to each of
    /// `rooms`, after the user's own `words` where those say something: what each of the tasks
    /// gives, once the messages are queued in its room, or cannot be. Its place among what is
    /// sent in each room is where this is called. The tasks go on when nobody waits for them any
    /// more.
    pub(crate) async fn forwarding(
        &self,
        ids: &[&str],
        words: Option<&str>,
        rooms: &[Room],
    ) -> Result<Vec<JoinHandle<Queued>>> {
        let mut places = Vec::with_capacity(rooms.len());
        for room in rooms {
            let (turn, pausing) = (self.turn.of(room.room_id()), self.pausing.clone());
            let mut place = Box::pin(async move { turn.take(&pausing).await });
            let taken = match poll!(place.as_mut()) {
                Poll::Ready(taken) => Some(taken),
                Poll::Pending => None,
            };
            places.push(async move {
                match taken {
                    Some(taken) => taken,
                    None => place.await,
                }
            });
        }
        let mut what = Vec::with_capacity(ids.len());
        for id in ids {
            what.push(self.passed_on(id).await?);
        }
        #[allow(clippy::arc_with_non_send_sync)] // (in the browser, on its one thread)
        let forwarding = Arc::new(Forwarding {
            words: words
                .map(str::trim)
                .filter(|words| !words.is_empty())
                .map(str::to_owned),
            what,
            client: self.timeline().room().client(),
            pausing: self.pausing.clone(),
            turn: self.turn.clone(),
            rooms: rooms.len() as u64,
            held: OnceCell::new(),
            row: Mutex::new(()),
        });
        Ok(rooms
            .iter()
            .zip(places)
            .map(|(room, place)| spawn(forwarding.clone().queue_in(room.clone(), place)))
            .collect())
    }

    /// What goes to another room of the message with the item ID `id`, or of one of its files:
    /// see [`Self::forward`].
    async fn passed_on(&self, id: &str) -> Result<Passed> {
        let (id, at) = (id.split_once(' ')).map_or((id, None), |(id, at)| (id, Some(at)));
        let item = self.item(id).await?;
        let known = |url: &str| {
            let known = self.previews.lock();
            known.unwrap_or_else(PoisonError::into_inner).given(url)
        };
        let mut passed = (item.content().as_message())
            .and_then(|message| {
                Passed::of(message.msgtype(), as_written(&item).as_ref(), at, &known)
            })
            .ok_or(Error::UnknownMessage)?;
        let from = self.timeline().room().clone();
        if let Some(origin) = crate::forwards::origin_for_forward(&item, &from).await {
            passed.mark(crate::forwards::UNSTABLE, serde_json::to_value(origin)?);
        }
        Ok(passed)
    }
}

impl Forwarding {
    async fn queue_in(
        self: Arc<Self>,
        room: Room,
        place: impl Future<Output = OwnedMutexGuard<()>>,
    ) -> Queued {
        let mut queued = Queued {
            updates: self.client.send_queue().subscribe(),
            transactions: Vec::new(),
            problem: None,
        };
        queued.problem = self.try_queue_in(&room, place, &mut queued).await.err();
        queued
    }

    #[allow(clippy::arc_with_non_send_sync)]
    async fn try_queue_in(
        &self,
        room: &Room,
        place: impl Future<Output = OwnedMutexGuard<()>>,
        queued: &mut Queued,
    ) -> Result<(), Arc<Error>> {
        let mut fetching = std::pin::pin!(async {
            let held = self.held().await?;
            Ok::<_, Arc<Error>>((held, self.cards(room).await))
        });
        let at_hand = tokio::select! {
            biased;
            fetched = &mut fetching => Some(fetched),
            () = sleep(AT_HAND) => None,
        };
        let ((held, cards), mut place) = if let Some(fetched) = at_hand {
            (fetched?, Some(place))
        } else {
            drop(place);
            (fetching.await?, None)
        };

        // One after another, where that is too much at once. And several files in one message go
        // up before it is queued: the queue takes no such message. Neither holds up what is
        // written in the room meanwhile.
        let size = held.iter().map(Held::len).sum::<u64>();
        let in_a_row = self.rooms > 1 && size.saturating_mul(self.rooms) > SIDE_BY_SIDE;
        let several = (self.what.iter()).any(|passed| matches!(passed, Passed::Several(..)));
        if in_a_row || several {
            place = None;
        }
        let _row = if in_a_row {
            Some(self.row.lock().await)
        } else {
            None
        };
        joined(room).map_err(Arc::new)?;
        crate::held::refuse_where_held(room)
            .await
            .map_err(Arc::new)?;
        let mut files = held.iter();
        let mut ready = Vec::with_capacity(self.what.len());
        for (passed, card) in self.what.iter().zip(cards) {
            let own: Vec<&Held> = files.by_ref().take(passed.files().len()).collect();
            let one = self.made_ready(passed, own, card, room).await;
            ready.push(one.map_err(Arc::new)?);
        }

        let turn = match place {
            Some(place) => place.await,
            None => self.turn.of(room.room_id()).take(&self.pausing).await,
        };
        settle(room).await;
        joined(room).map_err(Arc::new)?;
        crate::held::refuse_where_held(room)
            .await
            .map_err(Arc::new)?;
        if let Some(words) = &self.words {
            let words = written_in(room, words).await.map_err(Arc::new)?;
            let words = serde_json::to_value(words).map_err(|e| Arc::new(e.into()))?;
            ready.insert(0, Ready::Words(words));
        }
        let queue = room.send_queue();
        let going_up = if in_a_row {
            queue.subscribe().await.ok()
        } else {
            None
        };
        queued.updates = queued.updates.resubscribe();
        for one in ready {
            let sent = match one {
                Ready::Words(content) => {
                    let content = raw(&content).map_err(Arc::new)?;
                    queue.send_raw(content, "m.room.message".to_owned()).await
                }
                Ready::File(file, held) => {
                    let (filename, mime, config) = file.attachment(held);
                    queue
                        .send_attachment(filename, mime, held.whole.clone(), config)
                        .await
                }
            };
            let sent =
                sent.map_err(|e| Arc::new(Error::from(matrix_sdk_ui::timeline::Error::from(e))))?;
            queued.transactions.push(sent.transaction_id().to_owned());
        }
        drop(turn);
        if let Some((waiting, updates)) = going_up {
            let up = gone_up(&waiting, updates, queued.transactions.clone());
            if timeout(up, UP_WITHIN).await.is_err() {
                tracing::info!(room = %room.room_id(), "forwarded files are long in going up");
            }
        }
        Ok(())
    }

    /// What each of the messages takes along to `room` of the card of its link, in order. (All at
    /// once: the picture of each has its time to go up, and is left out when that is over.)
    async fn cards(&self, room: &Room) -> Vec<Option<Map<String, Value>>> {
        self.pausing.over().await;
        // (Where nothing goes, which is found out below, no picture does either.)
        let goes = joined(room).is_ok() && crate::held::refuse_where_held(room).await.is_ok();
        let cards = self.what.iter().map(|passed| async move {
            let Passed::Words(content, card) = passed else {
                return None;
            };
            let text = content.get("body")?.as_str()?;
            taken_along(room, text, card).await
        });
        if goes {
            join_all(cards).await
        } else {
            vec![None; self.what.len()]
        }
    }

    /// The files of all the messages, in order: fetched by the first room that asks, for all.
    async fn held(&self) -> Result<&[Held], Arc<Error>> {
        self.held
            .get_or_init(|| async { self.fetch().await.map_err(Arc::new) })
            .await
            .as_ref()
            .map(Vec::as_slice)
            .map_err(Arc::clone)
    }

    async fn fetch(&self) -> Result<Vec<Held>> {
        let files: Vec<&PassedFile> = self.what.iter().flat_map(Passed::files).collect();
        let announced: Vec<u64> = files.iter().map(|file| file.announced()).collect();
        self.fits(&announced).await?;
        let mut held = Vec::with_capacity(files.len());
        for file in files {
            let whole = self.fetch_one(&file.source).await?;
            let small = match &file.small {
                Some(small) => match self.fetch_one(small).await {
                    Ok(small) => Some(small),
                    // The file is what was sent: it goes, too, where its small version is gone.
                    Err(e) if NotSent::of(&e, None) == NotSent::NotFetched => {
                        tracing::info!("forwarded without its small version: {e:?}");
                        None
                    }
                    Err(e) => return Err(e),
                },
                None => None,
            };
            held.push(Held { whole, small });
            // (A message can say less than its file is, or nothing.)
            if held.iter().map(Held::len).sum::<u64>() > HELD_AT_MOST {
                return Err(Error::TooLargeToForward);
            }
        }
        let sizes: Vec<u64> = (held.iter()).map(|held| held.whole.len() as u64).collect();
        if sizes != announced {
            self.fits(&sizes).await?;
        }
        Ok(held)
    }

    async fn fetch_one(&self, source: &MediaSource) -> Result<Vec<u8>> {
        let request = MediaRequestParameters {
            source: source.clone(),
            format: MediaFormat::File,
        };
        self.pausing
            .through(|| async {
                let media = self.client.media();
                media
                    .get_media_content(&request, true)
                    .await
                    .map_err(|e| Error::FileNotFetched(Box::new(e)))
            })
            .await
    }

    /// Refuses files of these `sizes` where the server takes none so large, or they are more
    /// than are held here at once.
    async fn fits(&self, sizes: &[u64]) -> Result<()> {
        let largest = sizes.iter().copied().max().unwrap_or(0);
        if largest > ALWAYS_TAKEN {
            let limit = self.client.load_or_fetch_max_upload_size();
            if let Ok(Ok(max)) = timeout(limit, LIMIT_WITHIN).await
                && largest > u64::from(max)
            {
                let current = UInt::try_from(largest).unwrap_or(UInt::MAX);
                let error = MediaError::MediaTooLargeToUpload { max, current };
                return Err(matrix_sdk::Error::from(error).into());
            }
        }
        if sizes
            .iter()
            .fold(0, |sum: u64, size| sum.saturating_add(*size))
            > HELD_AT_MOST
        {
            return Err(Error::TooLargeToForward);
        }
        Ok(())
    }

    /// `passed` as it can be queued in `room`, its files being `held` and what it says of a card
    /// `card`.
    async fn made_ready<'a>(
        &self,
        passed: &'a Passed,
        held: Vec<&'a Held>,
        card: Option<Map<String, Value>>,
        room: &Room,
    ) -> Result<Ready<'a>> {
        match passed {
            Passed::Words(content, _) => {
                let mut content = content.clone();
                if let Some(content) = content.as_object_mut() {
                    content.extend(card.unwrap_or_default());
                }
                Ok(Ready::Words(content))
            }
            Passed::File(file) => match held.first() {
                Some(held) => Ok(Ready::File(file, held)),
                None => Err(Error::UnknownMessage),
            },
            Passed::Several(content, files) => {
                let sealed = !crate::search::server_can_read(room).await;
                let mut items = Vec::with_capacity(files.len());
                for (file, held) in files.iter().zip(held) {
                    let mime = media_type(file.info("mimetype"), &held.whole);
                    let whole = self.put_up(&held.whole, &mime, sealed).await?;
                    let small = match &held.small {
                        Some(small) => {
                            let said = file.info("thumbnail_info").and_then(|i| i.get("mimetype"));
                            Some(self.put_up(small, &media_type(said, small), sealed).await?)
                        }
                        None => None,
                    };
                    items.push(file.among(&whole, small.as_ref())?);
                }
                let mut content = content.clone();
                content.insert("itemtypes".to_owned(), Value::Array(items));
                Ok(Ready::Words(Value::Object(content)))
            }
        }
    }

    /// Puts a file up beside the queue, encrypted where it is to be `sealed`.
    async fn put_up(&self, bytes: &[u8], mime: &mime::Mime, sealed: bool) -> Result<MediaSource> {
        self.pausing
            .through(|| async {
                Ok(if sealed {
                    let mut bytes = bytes;
                    let file = self.client.upload_encrypted_file(&mut bytes).await?;
                    MediaSource::Encrypted(Box::new(file))
                } else {
                    let media = self.client.media();
                    MediaSource::Plain(media.upload(mime, bytes.to_vec(), None).await?.content_uri)
                })
            })
            .await
    }
}

/// What is queued in a room of one message.
enum Ready<'a> {
    Words(Value),
    File(&'a PassedFile, &'a Held),
}

fn raw<T>(content: &Value) -> Result<Raw<T>> {
    Ok(Raw::from_json(serde_json::value::to_raw_value(content)?))
}

/// Waits until the files queued in a room as `pending` have gone up, or were taken back; and no
/// longer where the room sends nothing more until its user does something about a message that
/// was refused for good: one of `waiting`, which were there before, or one refused since.
/// (A lost connection is waited out: no other room has one.)
async fn gone_up(
    waiting: &[LocalEcho],
    mut updates: Receiver<RoomSendQueueUpdate>,
    mut pending: Vec<OwnedTransactionId>,
) {
    let refused = |echo: &LocalEcho| {
        matches!(
            &echo.content,
            LocalEchoContent::Event {
                send_error: Some(_),
                ..
            }
        )
    };
    if waiting.iter().any(refused) {
        return;
    }
    while !pending.is_empty() {
        match updates.recv().await {
            Ok(
                RoomSendQueueUpdate::ReplacedLocalEvent { transaction_id, .. }
                | RoomSendQueueUpdate::SentEvent { transaction_id, .. }
                | RoomSendQueueUpdate::CancelledLocalEvent { transaction_id },
            ) => pending.retain(|t| *t != transaction_id),
            Ok(RoomSendQueueUpdate::SendError {
                is_recoverable: false,
                ..
            })
            | Err(RecvError::Closed) => return,
            Ok(_) | Err(RecvError::Lagged(_)) => {}
        }
    }
}

#[cfg(all(test, not(target_family = "wasm")))]
mod tests {
    use matrix_sdk::ruma::events::room::message::MessageType;
    use serde_json::{Map, Value, json};

    use super::{BundledPreview, Held, Kind, Passed, PassedFile, media_type};

    fn passed(content: &Value, at: Option<&str>) -> Option<Passed> {
        let msgtype: MessageType = serde_json::from_value(content.clone()).unwrap();
        Passed::of(&msgtype, content.as_object(), at, &|_| None)
    }

    fn file(content: &Value, at: Option<&str>) -> PassedFile {
        match passed(content, at) {
            Some(Passed::File(file)) => file,
            other => panic!("not one file: {other:?}"),
        }
    }

    fn sealed(name: &str) -> Value {
        json!({
            "v": "v2", "url": format!("mxc://example.org/{name}"),
            "iv": "w+sE15fzSc0AAAAAAAAAAA",
            "key": {
                "alg": "A256CTR", "ext": true, "key_ops": ["decrypt", "encrypt"], "kty": "oct",
                "k": "aWF6-32KGYaC3A_FEUCk1Bt0JA37zP0wrStgmdCaW-0",
            },
            "hashes": { "sha256": "fdSLu/YkRx3Wyh3KQabP3rd6+SFiKg5lsJZQHtkSAYA" },
        })
    }

    /// All that is said of a file goes along, also what this app does not know, and nowhere an
    /// address: not of the file, not of its small version, not in what this app does not know.
    /// Nor what the message was beside it: an answer, someone mentioned.
    #[test]
    fn what_is_said_of_a_file_goes_and_no_address_does() {
        let said = json!({
            "msgtype": "m.image", "filename": "kiln.jpg", "body": "the **big** one",
            "format": "org.matrix.custom.html", "formatted_body": "the <b>big</b> one",
            "info": {
                "w": 800, "h": 600, "mimetype": "image/jpeg", "size": 9,
                "thumbnail_info": {
                    "w": 80, "h": 60, "mimetype": "image/webp", "size": 5, "org.example.of": 1,
                },
                "xyz.amorgan.blurhash": "LEHV6nWB2yk8", "org.example.moves": true,
            },
            "page.codeberg.everypizza.msc4193.spoiler": true,
        });
        let mut content = said.clone();
        content["file"] = sealed("whole");
        content["info"]["thumbnail_file"] = sealed("small");
        content["info"]["org.example.sizes"] = json!([{ "at": "mxc://example.org/smaller" }]);
        content["m.mentions"] = json!({ "user_ids": ["@ann:example.org"] });
        content["m.relates_to"] = json!({ "m.in_reply_to": { "event_id": "$one" } });
        let file = file(&content, None);
        assert_eq!(Value::Object(file.said.clone()), said);
        assert_eq!((file.kind, file.announced()), (Kind::Image, 9));
        assert!(file.small.is_some());

        // The queue is told what it writes itself, and the rest beside it.
        let held = Held {
            whole: b"wholewhole".to_vec(),
            small: Some(b"small".to_vec()),
        };
        let (filename, mime, config) = file.attachment(&held);
        assert_eq!(
            (filename.as_str(), mime.as_ref()),
            ("kiln.jpg", "image/jpeg")
        );
        let caption = config.caption.unwrap();
        assert_eq!(caption.body, "the **big** one");
        assert_eq!(caption.formatted.unwrap().body, "the <b>big</b> one");
        let small = config.thumbnail.unwrap();
        assert_eq!(small.content_type.as_ref(), "image/webp");
        assert_eq!((small.width, small.height), (80_u32.into(), 60_u32.into()));
        assert_eq!(
            Value::Object(config.extra_content.unwrap()),
            json!({
                "info": {
                    "w": 800, "h": 600, "thumbnail_info": { "org.example.of": 1 },
                    "xyz.amorgan.blurhash": "LEHV6nWB2yk8", "org.example.moves": true,
                },
                "page.codeberg.everypizza.msc4193.spoiler": true,
            })
        );
    }

    /// A file with no name but its body has no words under it, and keeps a formatting that says
    /// nothing. Its media type is what its message says, or what it is.
    #[test]
    fn a_file_without_words_gets_none() {
        let content = json!({
            "msgtype": "m.audio", "body": "Voice message", "url": "mxc://example.org/a",
            "org.matrix.msc1767.audio": { "duration": 1000, "waveform": [1, 1024] },
            "org.matrix.msc3245.voice": {},
        });
        let file = file(&content, None);
        let held = Held {
            whole: b"OggS".to_vec(),
            small: None,
        };
        let (filename, mime, config) = file.attachment(&held);
        assert_eq!(filename, "Voice message");
        assert_eq!(mime, mime::APPLICATION_OCTET_STREAM);
        assert!(config.caption.is_none() && config.thumbnail.is_none());
        assert_eq!(
            Value::Object(config.extra_content.unwrap()),
            json!({
                "org.matrix.msc1767.audio": { "duration": 1000, "waveform": [1, 1024] },
                "org.matrix.msc3245.voice": {},
            })
        );
        let picture = include_bytes!("../../../tests/fixtures/picture.png");
        assert_eq!(media_type(None, picture), mime::IMAGE_PNG);
        assert_eq!(
            media_type(Some(&json!("no type")), picture),
            mime::IMAGE_PNG
        );
        assert_eq!(
            media_type(Some(&json!("text/plain")), picture),
            mime::TEXT_PLAIN
        );
    }

    /// How large a small version is: as its message says, as it is, or in the shape of the whole;
    /// and none goes where nothing says it, as the message then says nothing of one.
    #[test]
    fn a_small_version_has_its_measures() {
        let picture = include_bytes!("../../../tests/fixtures/picture.png");
        let of = |info: Value, small: &[u8]| {
            let content = json!({
                "msgtype": "m.video", "body": "a.mp4", "url": "mxc://example.org/a", "info": info,
            });
            let held = Held {
                whole: b"video".to_vec(),
                small: Some(small.to_vec()),
            };
            let (_, _, config) = file(&content, None).attachment(&held);
            let small = config.thumbnail.map(|small| {
                let side = |side| u64::from(side);
                (side(small.width), side(small.height))
            });
            (small, config.extra_content.unwrap())
        };
        let said =
            json!({ "thumbnail_info": { "w": 8, "h": 6 }, "thumbnail_url": "mxc://a.org/b" });
        assert_eq!(of(said, picture).0, Some((8, 6)));
        let half = json!({ "w": 9, "h": 9, "thumbnail_info": { "w": 8 } });
        let (w, h) = image::load_from_memory(picture)
            .map(|p| (p.width(), p.height()))
            .unwrap();
        assert_eq!(of(half.clone(), picture).0, Some((w.into(), h.into())));
        assert_eq!(of(half, b"no picture").0, Some((9, 9)));
        let (none, rest) = of(json!({ "thumbnail_info": { "w": 8 } }), b"no picture");
        assert_eq!((none, Value::Object(rest)), (None, json!({ "info": {} })));
    }

    /// One of several files sent as one message goes on by itself, by its place among those
    /// shown: with its own words as they were written, and none of the others'. All of them go
    /// as they were, each at the address it has then; those that cannot be read do not.
    #[test]
    fn a_gallery_goes_on_whole_or_one_file_of_it() {
        let gallery = json!({
            "msgtype": "dm.filament.gallery", "body": "Two things", "itemtypes": [
                { "itemtype": "m.video" },
                { "itemtype": "m.file", "body": "notes.pdf", "url": "mxc://example.org/b" },
                {
                    "itemtype": "m.image", "filename": "kiln.jpg", "url": "mxc://example.org/d",
                    "body": "the **big** one", "format": "org.matrix.custom.html",
                    "formatted_body": "the <strong>big</strong> one",
                    "info": { "w": 800, "org.example.moves": true, "thumbnail_url": "mxc://a.org/e" },
                },
            ],
            "m.mentions": {},
        });
        let kiln = json!({
            "msgtype": "m.image", "filename": "kiln.jpg", "body": "the **big** one",
            "format": "org.matrix.custom.html", "formatted_body": "the <strong>big</strong> one",
            "info": { "w": 800, "org.example.moves": true },
        });
        assert_eq!(Value::Object(file(&gallery, Some("1")).said), kiln);
        assert_eq!(file(&gallery, Some("0")).said["body"], "notes.pdf");
        assert!(passed(&gallery, Some("2")).is_none());
        assert!(passed(&gallery, Some("one")).is_none());
        let words = json!({ "msgtype": "m.text", "body": "no file" });
        assert!(passed(&words, Some("0")).is_none());

        let mut whole = passed(&gallery, None).unwrap();
        whole.mark("org.example.mark", json!(1));
        let Passed::Several(content, files) = whole else {
            panic!("not several: {whole:?}");
        };
        assert_eq!(
            Value::Object(content),
            json!({ "msgtype": "dm.filament.gallery", "body": "Two things", "org.example.mark": 1 })
        );
        assert_eq!(files.len(), 2);
        let own = serde_json::from_value(json!({ "url": "mxc://example.org/own" })).unwrap();
        let small = serde_json::from_value(json!({ "file": sealed("own-small") })).unwrap();
        let mut item = kiln;
        item.as_object_mut().unwrap().remove("msgtype");
        item["itemtype"] = json!("m.image");
        item["url"] = json!("mxc://example.org/own");
        assert_eq!(files[1].among(&own, None).unwrap(), item);
        item["info"]["thumbnail_file"] = sealed("own-small");
        assert_eq!(files[1].among(&own, Some(&small)).unwrap(), item);
    }

    /// The card a message has goes along with its words, of whatever kind they are; not with
    /// a place, nor with a file and what is said under it.
    #[test]
    fn a_card_goes_along_with_words() {
        let page = "https://example.org/kiln";
        let entry = json!([{ "matrix:matched_url": page, "og:title": "The kiln" }]);
        let card = |msgtype: &str| {
            let content = json!({
                "msgtype": msgtype, "body": page, "filename": "a", "url": "mxc://example.org/a",
                "geo_uri": "geo:52.3,4.8", "m.url_previews": entry,
            });
            match passed(&content, None).unwrap() {
                Passed::Words(sent, card) => {
                    assert_eq!(sent.get("m.url_previews"), None);
                    card
                }
                Passed::File(file) => {
                    assert_eq!(file.said.get("m.url_previews"), None);
                    BundledPreview::Absent
                }
                other @ Passed::Several(..) => panic!("{other:?}"),
            }
        };
        for words in ["m.text", "m.emote", "m.notice"] {
            assert!(
                matches!(card(words), BundledPreview::Given { .. }),
                "{words}"
            );
        }
        for other in ["m.location", "m.image"] {
            assert_eq!(card(other), BundledPreview::Absent, "{other}");
        }
    }

    /// Words go as they are, and so does a place.
    #[test]
    fn what_has_no_file_goes_as_it_is() {
        for content in [
            json!({ "msgtype": "m.text", "body": "a mxc://example.org/a" }),
            json!({ "msgtype": "m.location", "body": "here", "geo_uri": "geo:52.3,4.8" }),
        ] {
            let mut whole = passed(&content, None).unwrap();
            whole.mark("org.example.mark", json!(1));
            assert!(whole.files().is_empty());
            let Passed::Words(sent, _) = whole else {
                panic!("a file: {whole:?}");
            };
            let mut wanted: Map<String, Value> = serde_json::from_value(content).unwrap();
            wanted.insert("org.example.mark".to_owned(), json!(1));
            assert_eq!(sent, Value::Object(wanted));
        }
    }
}
