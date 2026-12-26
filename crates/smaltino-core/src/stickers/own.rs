//! The user's own emoji and stickers, which are with them in every room.
//!
//! Matrix has no pack that belongs to an account (MSC2545, in Matrix since 1.19): one's own
//! is a pack in a room of one's own, switched on for every room. So they are kept in a room
//! made for them here, with [`ROOM_TYPE`] as its type: private, with nobody else in it, and
//! kept out of sight in this app, which shows it as the user's own pack ([`hidden`]). Until
//! December 2026 they were kept in the account's data (`im.ponies.user_emotes`), under a name
//! from before that other apps no longer read.
//!
//! - **The room** has a pack for each use (emoji, stickers, both), since a pack says what it is
//!   for and a picture in it does not, and another once one is full. Here they are one pack,
//!   as [`Whole`] has it. Each stands there under the name of before as well
//!   (`im.ponies.room_emotes`, and the room in `im.ponies.emote_rooms`), so that an app that
//!   knows only those shows them too. That copy bears a [`seal`]: where the seal no longer
//!   fits, another app has changed the copy, and what it added is taken along.
//! - **The move** comes with the first change, and every change goes the same way
//!   ([`App::change_own`]): all that is there is read from the server and put together, the
//!   change is made, the result is written to the room and read back, the room is switched on,
//!   and only then is the old place emptied. What was interrupted is finished by the next
//!   change, and until then whatever is in both places is shown once.
//! - **At the same moment** two devices can write the same pack, and Matrix keeps what came
//!   last. So whoever wrote looks whether its own change stands, and goes round again where it
//!   does not; and it looks in the room's history whether its writing took the place of
//!   something it had not read ([`overwritten`]), and takes that along. Only then is the copy
//!   written: a pack whose copy is not its own was written by someone who was stopped before
//!   that look, and the next change takes it over from there.
//! - **Older versions** go on writing to the account's data. What is there is shown, and taken
//!   along at the next change.
//! - **Two devices** can each make a room. All of them take the one that the server dated
//!   first ([`Held`]); what is in the others is shown with it, and moved into it by the next
//!   change, which then leaves them ([`Own::put_away`]).
//! - **No room** can be made where the server refuses it, or while parental control holds. Then
//!   the pack stays in the account's data, as before.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use futures_util::future::join_all;
use matrix_sdk::{
    Client, Room, RoomState,
    config::RequestConfig,
    deserialized_responses::RawAnySyncOrStrippedState,
    ruma::{
        EventId, MilliSecondsSinceUnixEpoch, OwnedRoomId, OwnedUserId, RoomId, RoomVersionId,
        UserId,
        api::{
            client::{
                config::{get_global_account_data, set_global_account_data},
                context::get_context,
                membership::leave_room,
                message::get_message_events,
                room::create_room::v3::{Request as CreateRoomRequest, RoomPreset},
                state::{get_state_event_for_key, get_state_events, send_state_event},
            },
            error::ErrorKind,
        },
        events::{
            AnyStateEvent, AnyTimelineEvent, StateEventType,
            room::power_levels::{RoomPowerLevels, RoomPowerLevelsSource},
        },
        serde::{Base64, Raw},
    },
    sleep::sleep,
    timeout::timeout,
};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use super::{
    ASKED_WITHIN, EVERYWHERE, EVERYWHERE_BEFORE, KEPT_CHECK_INTERVAL, KEPT_CHECKS, OWN_BEFORE,
    PACK, PACK_BEFORE, PackUse, Packs,
    brought::owed_to_both,
    emoji_zip::unique_name,
    from_sync, is_pack, is_refused,
    manage::{CREDIT_CHARS, NAME_CHARS, picture_of, shown_line, use_of},
    pack_name, read_everywhere,
};
use crate::{App, Error, Result, words::t};

/// The type of a room made for one's own emoji and stickers. (Neither the specification nor a
/// proposal had one in December 2026.)
const ROOM_TYPE: &str = "net.oele.smaltino.own_emoji";

/// Where a copy of a pack says what was in it when it was written: see [`seal`].
const SEAL: &str = "net.oele.smaltino.copy";

/// Where a pack of the room says after which event it was written: the one its writer had
/// read, with a [`seal`], so that it says nothing once another app has changed the pack.
const AFTER: &str = "net.oele.smaltino.after";

/// What a room says that is about to be left, since all it held is in another (this event's
/// `room`). It tells such a room from one that the user left themselves, whose pictures are
/// gone, as the room's topic has it.
const MOVED: &str = "net.oele.smaltino.moved";

/// How many pictures one's own pack may have: as many as can be saved as a ZIP, or imported.
pub(super) const PICTURES_AT_MOST: usize = 1000;

/// How large one pack of the room may become, and how many pictures it may hold, so that it
/// fits an event of 64 KiB with what the server adds: as for the packs of an import.
const PACK_BYTES: usize = 56 * 1024;
const PACK_PICTURES: usize = 350;

/// How large the pack may become where it stays in the account's data, in one piece.
const ACCOUNT_BYTES: usize = 56 * 1024;

/// How often a change starts over because something was written meanwhile, by another device
/// or in the old place.
const ROUNDS: u32 = 5;

/// How many pages of a room's history are looked through, and how long one is: mostly the last
/// writing of a pack and the one before it say enough.
const PAGES: u32 = 10;
const FIRST_PAGE: u32 = 2;
const PAGE: u32 = 30;

/// Whether the user made this room, for their own emoji. (By the sender of the event that
/// made it, which the server vouches for: a room that someone else gave this type is none.)
fn made_for_own_emoji(room: &Room) -> bool {
    room.room_type().is_some_and(|t| t.as_str() == ROOM_TYPE)
        && room
            .create_content()
            .is_some_and(|made| made.creator == room.own_user_id())
}

/// Whether the user's own emoji are kept in this room: one they made for that, and that
/// nobody else is in, or asked into. With someone else in it, it is a room like any other.
fn holds_own_emoji(room: &Room) -> bool {
    room.state() == RoomState::Joined
        && room.active_members_count() <= 1
        && made_for_own_emoji(room)
}

/// Whether a room is kept out of sight: the one place that decides it, for every list of
/// rooms the core makes. The room of one's own emoji shows as one's own pack instead; one that
/// the user left is no conversation to go back to.
pub(crate) fn hidden(room: &Room) -> bool {
    match room.state() {
        RoomState::Joined => holds_own_emoji(room),
        RoomState::Left | RoomState::Banned => made_for_own_emoji(room),
        RoomState::Invited | RoomState::Knocked => false,
    }
}

/// One picture: what its pack says of it, but for its use, and what it is for.
#[derive(Clone, Debug, PartialEq)]
struct Picture {
    entry: Map<String, Value>,
    usage: PackUse,
}

impl Picture {
    /// The picture in an entry of a pack that is for `of_pack`, if there is one.
    fn read(entry: &Value, of_pack: PackUse) -> Option<Self> {
        let mut entry = entry.as_object()?.clone();
        entry
            .get("url")?
            .as_str()?
            .starts_with("mxc://")
            .then_some(())?;
        // (What is written here says it of the pack. Drafts of MSC2545 had it for each picture,
        // and so have the versions of this app that wrote to the account's data.)
        let own = entry
            .remove("usage")
            .map_or(PackUse::Both, |uses| use_of(Some(&json!({"usage": uses}))));
        let usage = if own == PackUse::Both { of_pack } else { own };
        Some(Self { entry, usage })
    }

    fn url(&self) -> &str {
        self.entry
            .get("url")
            .and_then(Value::as_str)
            .unwrap_or_default()
    }
}

/// The pictures in the content of a pack, by the names it has for them.
fn pictures_in(content: &Value) -> impl Iterator<Item = (&String, Picture)> {
    let of_pack = use_of(content.get("pack"));
    content
        .get("images")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter_map(move |(name, entry)| Some((name, Picture::read(entry, of_pack)?)))
}

/// All of the user's own pictures, wherever they are kept: one pack, each picture once, and
/// each name once.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Whole {
    pictures: BTreeMap<String, Picture>,
    /// Whom they are owed to.
    credit: Option<String>,
    /// The picture that stands for the pack, where another app gave it one.
    face: Option<String>,
    /// What another app called the pack, while it is in the account's data.
    pub(super) name: Option<String>,
    /// Whom the pictures that came in with this change are owed to.
    owes: Option<String>,
}

impl Whole {
    /// Adds what is in the content of a pack. The same always comes of the same packs in the
    /// same order, also when some of it has been moved already: what is shown has the names
    /// that the move gives it.
    fn take(&mut self, content: &Value) {
        for (name, picture) in pictures_in(content) {
            self.add(name, picture);
        }
        let pack = content.get("pack");
        let credit = pack
            .and_then(|pack| pack.get("attribution")?.as_str())
            .and_then(|credit| shown_line(credit, CREDIT_CHARS));
        self.credit = owed_to_both(self.credit.as_deref(), credit.as_deref());
        if self.face.is_none() {
            self.face = picture_of(pack);
        }
    }

    /// Adds a picture that is kept under this name: not where it is there already, and under a
    /// name with a number where another picture has the name.
    fn add(&mut self, name: &str, mut picture: Picture) {
        let clean = pack_name(name).unwrap_or_else(|_| "picture".to_owned());
        if clean != name && !picture.entry.contains_key("body") {
            // (What it was called stays with it, as what it shows.)
            picture.entry.insert("body".to_owned(), json!(name));
        }
        let there = match self.pictures.get(&clean) {
            None => None,
            Some(held) if held.url() == picture.url() => Some(clean.clone()),
            // Another picture has the name. This one may be there with a number, given when
            // it was moved.
            Some(_) => self
                .pictures
                .iter()
                .find(|(_, held)| held.url() == picture.url())
                .map(|(name, _)| name.clone()),
        };
        if let Some(held) = there.and_then(|name| self.pictures.get_mut(&name)) {
            if held.usage != picture.usage {
                held.usage = PackUse::Both;
            }
            return;
        }
        let name = if self.pictures.contains_key(&clean) {
            unique_name(clean, &mut self.names_taken())
        } else {
            clean
        };
        self.pictures.insert(name, picture);
    }

    /// Puts a picture in under this name, in the place of one that has it.
    pub(super) fn put(&mut self, name: String, entry: Map<String, Value>, usage: PackUse) {
        self.pictures.insert(name, Picture { entry, usage });
    }

    /// Puts pictures in, which are owed to `credit`. With `beside`, one whose name is taken by
    /// then gets a number, and none that is there makes way for it.
    pub(super) fn put_all(
        &mut self,
        pictures: Vec<(String, Map<String, Value>)>,
        credit: Option<&str>,
        usage: PackUse,
        beside: bool,
    ) -> Result<()> {
        let before = self.len();
        let mut taken = self.names_taken();
        for (mut name, entry) in pictures {
            if beside {
                name = unique_name(name, &mut taken);
            }
            self.put(name, entry, usage);
        }
        if self.len() > PICTURES_AT_MOST && self.len() > before {
            return Err(Error::OwnPackFull);
        }
        self.owe(credit);
        Ok(())
    }

    /// Says whom pictures that came in are owed to, beside whom the others are.
    pub(super) fn owe(&mut self, credit: Option<&str>) {
        self.credit = owed_to_both(self.credit.as_deref(), credit);
        self.owes = credit.map(str::to_owned);
    }

    /// The names that are taken, as [`unique_name`] has them.
    pub(super) fn names_taken(&self) -> HashSet<String> {
        let names = self.pictures.keys();
        names.map(|name| name.to_ascii_lowercase()).collect()
    }

    /// Takes a picture out; whether it was there.
    pub(super) fn remove(&mut self, name: &str) -> bool {
        self.pictures.remove(name).is_some()
    }

    pub(super) fn len(&self) -> usize {
        self.pictures.len()
    }

    pub(super) fn is_empty(&self) -> bool {
        self.pictures.is_empty()
    }

    /// As the content of one pack, each picture saying what it is for.
    pub(super) fn as_one(&self) -> Value {
        let images: Map<String, Value> = self
            .pictures
            .iter()
            .map(|(name, picture)| {
                let mut entry = picture.entry.clone();
                if let Some(uses) = picture.usage.written() {
                    entry.insert("usage".to_owned(), uses);
                }
                (name.clone(), Value::Object(entry))
            })
            .collect();
        let mut pack = Map::new();
        for (key, said) in [
            ("display_name", &self.name),
            ("attribution", &self.credit),
            ("avatar_url", &self.face),
        ] {
            if let Some(said) = said {
                pack.insert(key.to_owned(), json!(said));
            }
        }
        json!({ "pack": pack, "images": images })
    }

    /// Whether every picture is in these packs, by its name and for its use.
    fn stands_in(&self, packs: &BTreeMap<String, Value>) -> bool {
        let mut there = Self::default();
        for content in packs.values() {
            there.take(content);
        }
        self.agrees_with(&there)
    }

    /// Whether `other` has every picture of this, by its name and for its use.
    fn agrees_with(&self, other: &Self) -> bool {
        self.pictures.iter().all(|(name, picture)| {
            other
                .pictures
                .get(name)
                .is_some_and(|held| held.url() == picture.url() && held.usage == picture.usage)
        })
    }

    /// Spreads the pictures over the packs of a room, which hold `now`: each stays where it
    /// is, a new one goes into the first pack for its use with a place left, or into a new pack.
    fn lay_out(&self, now: &BTreeMap<String, Value>) -> Laid {
        let mut left: BTreeMap<&String, &Picture> = self.pictures.iter().collect();
        let mut packs: Vec<Draft> = now
            .iter()
            .map(|(key, content)| Draft::of(key, content, &mut left, self))
            .collect();
        for (name, picture) in left {
            let bytes = entry_bytes(name, &picture.entry);
            let at = packs
                .iter()
                .position(|pack| pack.usage == picture.usage && pack.has_place_for(bytes))
                .unwrap_or_else(|| {
                    packs.push(Draft::new(picture.usage, &packs, self.name.as_deref()));
                    packs.len() - 1
                });
            packs[at].insert(name, picture);
        }
        let mut writes: Vec<(String, Value)> = Vec::new();
        // What a pack gains is written before another loses it. (One that does both is written
        // twice: first with what is on its way to another still in it.)
        packs.sort_by_key(|pack| !pack.moving.is_empty());
        for pack in packs.iter_mut().filter(|pack| pack.gains) {
            pack.credit(self.credit.as_deref(), self.face.as_deref());
            writes.push((pack.key.clone(), pack.content(true)));
        }
        for pack in &packs {
            let content = pack.content(false);
            let written = writes.iter().find(|(key, _)| *key == pack.key);
            if written.map(|(_, content)| content).or(now.get(&pack.key)) != Some(&content) {
                writes.push((pack.key.clone(), content));
            }
        }
        Laid {
            writes,
            packs: packs
                .iter()
                .map(|pack| (pack.key.clone(), pack.content(false)))
                .collect(),
        }
    }
}

/// What a picture takes in the content of a pack, in bytes.
fn entry_bytes(name: &str, entry: &Map<String, Value>) -> usize {
    name.len() + 4 + serde_json::to_string(entry).map_or(0, |entry| entry.len())
}

/// The packs of a room as they are to be.
struct Laid {
    /// What has to be written for that, in this order: at every step each picture is in one.
    writes: Vec<(String, Value)>,
    packs: BTreeMap<String, Value>,
}

/// A pack of the room while its pictures are given their places.
struct Draft {
    key: String,
    usage: PackUse,
    whole: Map<String, Value>,
    images: Map<String, Value>,
    bytes: usize,
    /// Whether a picture was added.
    gains: bool,
    /// The pictures it had that go to another pack.
    moving: Map<String, Value>,
}

impl Draft {
    /// The pack that is there: with those of its pictures that stay, which `left` then no
    /// longer has. What is no picture in it is another app's to know.
    fn of(key: &str, content: &Value, left: &mut BTreeMap<&String, &Picture>, all: &Whole) -> Self {
        let usage = use_of(content.get("pack"));
        let mut whole = content.as_object().cloned().unwrap_or_default();
        let had = match whole.remove("images") {
            Some(Value::Object(images)) => images,
            _ => Map::new(),
        };
        let (mut images, mut moving) = (Map::new(), Map::new());
        for (name, entry) in had {
            let picture = Picture::read(&entry, usage);
            let Some(picture) = picture else {
                images.insert(name, entry);
                continue;
            };
            if left.get(&name) == Some(&&picture) {
                left.remove(&name);
                images.insert(name, entry);
            } else if all.pictures.values().any(|p| p.url() == picture.url()) {
                moving.insert(name, entry);
            }
        }
        // (Those that go away count too: the pack is written with them once more.)
        let bytes = images
            .iter()
            .chain(&moving)
            .filter_map(|(name, entry)| Some(entry_bytes(name, entry.as_object()?)))
            .sum();
        Self {
            key: key.to_owned(),
            usage,
            whole,
            images,
            bytes,
            gains: false,
            moving,
        }
    }

    /// A pack for `usage`, beside those there are; `name` is what the user's pack was called,
    /// if it had a name.
    fn new(usage: PackUse, others: &[Self], name: Option<&str>) -> Self {
        let (key, called) = match usage {
            PackUse::Emoji => ("emoji", t("My emoji")),
            PackUse::Sticker => ("stickers", t("My stickers")),
            PackUse::Both => ("emoji-and-stickers", t("My emoji and stickers")),
        };
        let mut n = 1;
        let mut free = key.to_owned();
        while others.iter().any(|pack| pack.key == free) {
            n += 1;
            free = format!("{key}-{n}");
        }
        let mut called = name.map_or(called, str::to_owned);
        if n > 1 {
            called = format!("{called} ({n})");
        }
        let mut pack = Map::new();
        pack.insert("display_name".to_owned(), json!(called));
        if let Some(uses) = usage.written() {
            pack.insert("usage".to_owned(), uses);
        }
        Self {
            key: free,
            usage,
            whole: Map::from_iter([("pack".to_owned(), Value::Object(pack))]),
            images: Map::new(),
            bytes: 0,
            gains: false,
            moving: Map::new(),
        }
    }

    fn has_place_for(&self, bytes: usize) -> bool {
        let held = self.images.len() + self.moving.len();
        held == 0 || (held < PACK_PICTURES && self.bytes + bytes <= PACK_BYTES)
    }

    fn insert(&mut self, name: &str, picture: &Picture) {
        self.bytes += entry_bytes(name, &picture.entry);
        self.gains = true;
        self.images
            .insert(name.to_owned(), Value::Object(picture.entry.clone()));
    }

    /// Says whom the pictures are owed to, and which picture stands for the pack.
    fn credit(&mut self, credit: Option<&str>, face: Option<&str>) {
        let pack = self.whole.entry("pack").or_insert_with(|| json!({}));
        let Some(pack) = pack.as_object_mut() else {
            return;
        };
        if let Some(credit) = credit {
            pack.insert("attribution".to_owned(), json!(credit));
        }
        if let Some(face) = face {
            pack.entry("avatar_url").or_insert_with(|| json!(face));
        }
    }

    fn content(&self, with_moving: bool) -> Value {
        let mut images = self.images.clone();
        if with_moving {
            for (name, entry) in &self.moving {
                images.entry(name).or_insert_with(|| entry.clone());
            }
        }
        let mut whole = self.whole.clone();
        whole.insert("images".to_owned(), Value::Object(images));
        Value::Object(whole)
    }
}

/// What tells a copy as it was written here from one that another app changed: made of the
/// names and addresses of its pictures.
fn seal(content: &Value) -> Value {
    let pictures: BTreeMap<&String, Option<&str>> = content
        .get("images")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .map(|(name, entry)| (name, entry.get("url").and_then(Value::as_str)))
        .collect();
    let digest = Sha256::digest(serde_json::to_vec(&pictures).unwrap_or_default());
    json!(<Base64>::new(digest.to_vec()).encode())
}

/// The copy of a pack, for under the name of before: the same, with its seal.
fn copy_of(content: &Value) -> Value {
    let mut copy = content.clone();
    if is_pack(content)
        && let Some(whole) = copy.as_object_mut()
    {
        whole.insert(SEAL.to_owned(), seal(content));
    }
    copy
}

/// The packs that a room of one's own emoji holds, as the server has them.
#[derive(Debug, Default)]
struct Shelf {
    /// Those under the name that lasts, by key, and the copies; a deleted one too.
    lasting: BTreeMap<String, Value>,
    copies: BTreeMap<String, Value>,
    /// The event that each of those under the name that lasts stands in.
    events: BTreeMap<String, String>,
    /// The packs that count: under the name that lasts, and one that another app made under
    /// the name of before alone.
    packs: BTreeMap<String, Value>,
    /// Copies that another app changed: they may hold what it added.
    changed: Vec<Value>,
    /// What someone wrote over without having seen it, and did not get to put right.
    unseen: Unseen,
}

impl Shelf {
    fn read(state: &[Raw<AnyStateEvent>]) -> Self {
        let under = |kind: &str| -> BTreeMap<String, Value> {
            state
                .iter()
                .filter(|event| {
                    event.get_field::<String>("type").ok().flatten().as_deref() == Some(kind)
                })
                .filter_map(|event| {
                    Some((
                        event.get_field("state_key").ok()??,
                        event.get_field("content").ok()??,
                    ))
                })
                .collect()
        };
        let (mut lasting, copies) = (under(PACK), under(PACK_BEFORE));
        for content in lasting.values_mut().filter_map(Value::as_object_mut) {
            content.remove(AFTER);
        }
        let events = state
            .iter()
            .filter(|event| {
                event.get_field::<String>("type").ok().flatten().as_deref() == Some(PACK)
            })
            .filter_map(|event| {
                let key = event.get_field("state_key").ok()??;
                Some((key, event.get_field("event_id").ok()??))
            })
            .collect();
        let mut packs = lasting.clone();
        packs.retain(|_, content| is_pack(content));
        let mut changed = Vec::new();
        for (key, copy) in copies.iter().filter(|(_, copy)| is_pack(copy)) {
            if !lasting.contains_key(key) {
                let mut content = copy.clone();
                if let Some(whole) = content.as_object_mut() {
                    whole.remove(SEAL);
                }
                packs.insert(key.clone(), content);
            } else if copy.get(SEAL) != Some(&seal(copy)) {
                changed.push(copy.clone());
            }
        }
        Self {
            lasting,
            copies,
            events,
            packs,
            changed,
            unseen: Unseen::default(),
        }
    }

    /// The packs whose copy is not theirs: whoever wrote them was stopped, or knows of no copies.
    fn unfinished(&self) -> BTreeSet<String> {
        let nothing = json!({});
        self.lasting
            .iter()
            .filter(|(key, content)| *self.copies.get(*key).unwrap_or(&nothing) != copy_of(content))
            .map(|(key, _)| key.clone())
            .collect()
    }

    fn add_to(&self, whole: &mut Whole) {
        for (key, content) in &self.packs {
            whole.take(&self.unseen.without_removed(key, content));
        }
        for content in &self.changed {
            whole.take(content);
        }
        for (name, picture) in &self.unseen.added {
            whole.add(name, picture.clone());
        }
    }

    /// The packs that count, as one.
    fn as_whole(&self) -> Whole {
        let mut whole = Whole::default();
        for content in self.packs.values() {
            whole.take(content);
        }
        whole
    }
}

/// `content` with a word of the event it is written after, which is what its writer had read:
/// none where there was nothing.
fn written_after(content: &Value, event: Option<&String>) -> Value {
    let mut noted = content.clone();
    if let Some(whole) = noted.as_object_mut() {
        whole.insert(
            AFTER.to_owned(),
            json!({ "event": event, "seal": seal(content) }),
        );
    }
    noted
}

/// A pack as it was once written, in the room's history.
struct Written {
    key: String,
    event: String,
    /// The event it was written after, as its writer says (which may be none); nothing where
    /// the writer does not say.
    #[allow(clippy::option_option)] // (Three answers, as said above.)
    after: Option<Option<String>>,
    content: Value,
}

impl Written {
    fn read(event: &Raw<AnyTimelineEvent>) -> Option<Self> {
        if event.get_field::<String>("type").ok()?? != PACK {
            return None;
        }
        let mut content = event.get_field::<Value>("content").ok()??;
        let said = content.as_object_mut()?.remove(AFTER);
        let after = said
            .filter(|said| said.get("seal") == Some(&seal(&content)))
            .map(|said| Some(said.get("event")?.as_str()?.to_owned()));
        Some(Self {
            key: event.get_field("state_key").ok()??,
            event: event.get_field("event_id").ok()??,
            after,
            content,
        })
    }

    fn has(&self, url: &str) -> bool {
        pictures_in(&self.content).any(|(_, picture)| picture.url() == url)
    }
}

/// What was written over by someone who had not seen it.
#[derive(Debug, Default, PartialEq)]
struct Unseen {
    /// Pictures that came in, by name, and are in none of the packs written since.
    added: Vec<(String, Picture)>,
    /// Those that were taken out, as pack and address, and came back by it.
    removed: BTreeSet<(String, String)>,
}

impl Unseen {
    fn is_empty(&self) -> bool {
        self.added.is_empty() && self.removed.is_empty()
    }

    /// The content of the pack `key` without what was taken out of it. (A picture that was
    /// moved to another pack is still in that one.)
    fn without_removed(&self, key: &str, content: &Value) -> Value {
        let mut content = content.clone();
        if let Some(images) = content.get_mut("images").and_then(Value::as_object_mut) {
            images.retain(|_, entry| {
                let url = entry.get("url").and_then(Value::as_str).unwrap_or_default();
                !self.removed.contains(&(key.to_owned(), url.to_owned()))
            });
        }
        content
    }
}

/// What was written over unseen in one pack, by its `history`, the latest first; none where that
/// does not go back far enough and is not all there is (`whole`). What the room still holds,
/// in whichever pack, is not lost (`held`, by address).
///
/// Each pack says after which event it was written. Where that is not the one it took the
/// place of, others wrote in between, and its writer did not know: what they changed is the
/// difference between the two. That goes back to the first pack whose writer knew what it
/// replaced, since that writer has looked at what was before it.
fn overwritten(history: &[Written], held: &HashSet<&str>, whole: bool) -> Option<Unseen> {
    let mut unseen = Unseen::default();
    for (at, written) in history.iter().enumerate() {
        // (An app that does not say has read what was there, as far as anyone can tell.)
        let Some(after) = &written.after else { break };
        let earlier = &history[at + 1..];
        let Some(replaced) = earlier.first() else {
            return whole.then_some(unseen);
        };
        if after.as_ref() == Some(&replaced.event) {
            break;
        }
        let read = earlier
            .iter()
            .find(|one| Some(&one.event) == after.as_ref());
        if after.is_some() && read.is_none() {
            // (Where the history does not have it any more, there is nothing to compare with.)
            return whole.then_some(unseen);
        }
        for (name, picture) in pictures_in(&replaced.content) {
            let url = picture.url();
            let known = read.is_some_and(|read| read.has(url));
            let since = held.contains(url) || history[..=at].iter().any(|later| later.has(url));
            let told = unseen.added.iter().any(|(_, one)| one.url() == url);
            if !known && !since && !told {
                unseen.added.push((name.clone(), picture));
            }
        }
        for (_, picture) in read.iter().flat_map(|read| pictures_in(&read.content)) {
            let url = picture.url();
            if !replaced.has(url) && written.has(url) {
                unseen.removed.insert((written.key.clone(), url.to_owned()));
            }
        }
    }
    Some(unseen)
}

/// A room of the user's own emoji, as the server has it. Where there are several, the first
/// of them in this order is the one that counts, on every device: one that can go on before one
/// that was replaced by another (an upgraded room) or that the user may not write in, then the one made first, by the time
/// the server gave it, and of two made at the same moment the one with the lowest ID.
#[derive(Debug)]
struct Held {
    closed: bool,
    /// Whether it has been left, by a device that moved what it held ([`MOVED`]): it may hold
    /// what came in at the last moment.
    left: bool,
    made: MilliSecondsSinceUnixEpoch,
    room: OwnedRoomId,
    shelf: Shelf,
}

impl Held {
    fn order(&self) -> (bool, MilliSecondsSinceUnixEpoch, &RoomId) {
        (self.closed, self.made, &self.room)
    }

    /// The room with this state, unless the server knows better than this device: that `me`
    /// left it, but to move what it held, or is no longer alone in it.
    fn read(room: &RoomId, state: &[Raw<AnyStateEvent>], me: &UserId) -> Option<Self> {
        let (mut made, mut replaced, mut joined, mut moved) = (None, false, false, false);
        let (mut rules, mut levels) = (None, RoomPowerLevelsSource::None);
        for event in state {
            let Some(kind) = event.get_field::<String>("type").ok().flatten() else {
                continue;
            };
            let content = || event.get_field::<Value>("content").ok().flatten();
            match kind.as_str() {
                "m.room.create" => {
                    let sender = event.get_field::<OwnedUserId>("sender").ok()??;
                    let content = content()?;
                    if sender != me || content.get("type")?.as_str()? != ROOM_TYPE {
                        return None;
                    }
                    made = Some(made_at(event));
                    let version = content.get("room_version").and_then(Value::as_str);
                    let version = RoomVersionId::try_from(version.unwrap_or("1")).ok();
                    rules = version.and_then(|version| version.rules());
                }
                "m.room.tombstone" => {
                    replaced = content().is_some_and(|c| c.get("replacement_room").is_some());
                }
                MOVED => moved = content().is_some_and(|c| c.get("room").is_some()),
                "m.room.power_levels" => {
                    if let Ok(Some(content)) = event.get_field("content") {
                        levels = RoomPowerLevelsSource::Original(content);
                    }
                }
                "m.room.member" => {
                    let content = content()?;
                    let membership = content.get("membership").and_then(Value::as_str);
                    let of_me = event.get_field::<String>("state_key").ok()??.as_str() == me;
                    match (of_me, membership) {
                        (true, Some("join")) => joined = true,
                        (false, Some("join" | "invite")) => return None,
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        (joined || moved).then_some(())?;
        // (A server that upgrades a room may leave its maker without the right to change it.)
        let may_write = rules.is_none_or(|rules| {
            RoomPowerLevels::new(levels, &rules.authorization, [me.to_owned()])
                .user_can_send_state(me, StateEventType::from(PACK))
        });
        Some(Self {
            closed: replaced || !may_write || !joined,
            left: !joined,
            made: made?,
            room: room.to_owned(),
            shelf: Shelf::read(state),
        })
    }
}

/// When the server says that the event was made; without a time it counts as the latest.
fn made_at<T>(event: &Raw<T>) -> MilliSecondsSinceUnixEpoch {
    event
        .get_field("origin_server_ts")
        .ok()
        .flatten()
        .unwrap_or(MilliSecondsSinceUnixEpoch(matrix_sdk::ruma::UInt::MAX))
}

/// Everything that is kept of the own pack, as the server has it.
#[derive(Default)]
struct Places {
    /// The room that counts.
    chosen: Option<Held>,
    others: Vec<Held>,
    /// The account's data, under the old name.
    old: Option<Value>,
    /// Rooms on the list that the user has left, and that hold nothing to take along.
    gone: Vec<OwnedRoomId>,
    /// Why a room on the list could not be judged, if there is one: it may be one of these.
    unsure: Option<Error>,
}

impl Places {
    fn as_one(&self) -> Option<Value> {
        let whole = self.whole();
        if whole.is_empty() {
            return None;
        }
        let mut one = whole.as_one();
        let images = one.get_mut("images")?.as_object_mut()?;
        let held = self.chosen.iter().chain(&self.others);
        let contents = held.flat_map(|held| held.shelf.packs.values());
        for content in contents.chain(&self.old) {
            for (name, entry) in emptied(content)
                .get("images")
                .and_then(Value::as_object)
                .into_iter()
                .flatten()
            {
                images.entry(name).or_insert_with(|| entry.clone());
            }
        }
        Some(one)
    }

    /// Whether a place that is to be put away has one of these pictures, by address.
    fn elsewhere(&self, urls: &HashSet<String>) -> bool {
        let mut elsewhere = Whole::default();
        for held in &self.others {
            held.shelf.add_to(&mut elsewhere);
        }
        if let Some(old) = &self.old {
            elsewhere.take(old);
        }
        let mut pictures = elsewhere.pictures.values();
        pictures.any(|picture| urls.contains(picture.url()))
    }

    fn whole(&self) -> Whole {
        let mut whole = Whole::default();
        for held in self.chosen.iter().chain(&self.others) {
            held.shelf.add_to(&mut whole);
        }
        if let Some(old) = &self.old {
            take_old(&mut whole, old);
        }
        whole
    }
}

/// Adds what is kept in the account's data.
fn take_old(whole: &mut Whole, old: &Value) {
    whole.take(old);
    whole.name = old
        .get("pack")
        .and_then(|pack| pack.get("display_name")?.as_str())
        .and_then(|name| shown_line(name, NAME_CHARS));
}

/// The account's data without its pictures: nothing, or what is no picture in it, which
/// stays there for the app that wrote it.
fn emptied(old: &Value) -> Value {
    let taken: Vec<String> = pictures_in(old).map(|(name, _)| name.clone()).collect();
    let mut rest = old.clone();
    if let Some(images) = rest.get_mut("images").and_then(Value::as_object_mut) {
        images.retain(|name, _| !taken.contains(name));
        if !images.is_empty() {
            return rest;
        }
    }
    json!({})
}

/// What the user asked, kept apart from what was there: to see whether it stands, and to ask
/// it once more of what is there by then.
struct Wish {
    /// The pictures that came in, or were changed, by name.
    put: BTreeMap<String, Picture>,
    /// The addresses of those taken out, or that another came in the place of.
    out: HashSet<String>,
    /// All of it as the user had it then.
    then: Whole,
}

impl Wish {
    fn of(before: &Whole, then: Whole) -> Self {
        let put = then.pictures.iter();
        let put = put
            .filter(|(name, picture)| before.pictures.get(*name) != Some(picture))
            .map(|(name, picture)| (name.clone(), picture.clone()))
            .collect();
        let as_then = |name: &String, picture: &Picture| {
            let after = then.pictures.get(name);
            after.is_some_and(|after| after.url() == picture.url())
        };
        let out = before.pictures.iter();
        let out = out
            .filter(|(name, picture)| !as_then(name, picture))
            .map(|(_, picture)| picture.url().to_owned())
            .collect();
        Self { put, out, then }
    }

    /// Whether this picture is one that was to go. (One picture can have two names, of which
    /// one was taken out.)
    fn is_out(&self, name: &str, picture: &Picture) -> bool {
        let then = self.then.pictures.get(name);
        self.out.contains(picture.url()) && then.is_none_or(|then| then.url() != picture.url())
    }

    /// Whether `there` is as the user asked, whatever else is in it.
    fn stands_in(&self, there: &Whole) -> bool {
        let same = |held: &Picture, wanted: &Picture| {
            held.url() == wanted.url() && held.usage == wanted.usage
        };
        let mut held = there.pictures.iter();
        !held.any(|(name, picture)| self.is_out(name, picture))
            && self.put.iter().all(|(name, wanted)| {
                there.pictures.get(name).is_some_and(|held| {
                    same(held, wanted)
                        // Under a name with a number, where another device took this one.
                        || (held.url() != wanted.url()
                            && there.pictures.values().any(|held| same(held, wanted)))
                })
            })
    }

    /// Does it once more, to what is there now. A name that another device gave to another
    /// picture meanwhile stays that one's: nobody asked to have that replaced.
    fn again(&self, whole: &mut Whole) {
        whole
            .pictures
            .retain(|name, picture| !self.is_out(name, picture));
        for (name, picture) in &self.put {
            let mut name = name.clone();
            if let Some(held) = whole.pictures.get(&name)
                && held.url() != picture.url()
            {
                let mut held = whole.pictures.iter();
                name = held
                    .find(|(_, held)| held.url() == picture.url())
                    .map_or_else(
                        || unique_name(name, &mut whole.names_taken()),
                        |(name, _)| name.clone(),
                    );
            }
            whole.pictures.insert(name, picture.clone());
        }
        whole.owe(self.then.owes.as_deref());
    }
}

/// How far a change came once it was kept.
enum Tidied {
    /// All of it is where it belongs.
    Done,
    /// The change stands, and there is something to take along that was written meanwhile: in
    /// the old place, in a room that has been left, or in the place of which this was written.
    More,
    /// Another device wrote at the same moment, and what the user asked does not stand.
    Undone,
    /// The other places are still as they were, all or some: the next change goes on. With the
    /// reason, where the server gave one.
    Halted(Option<Error>),
}

/// The rooms that the own emoji are kept in, and the account's data they were in before.
struct Own<'a>(&'a Client);

impl Own<'_> {
    /// The rooms, as far as this device knows them.
    fn rooms(&self) -> Vec<Room> {
        let mut rooms = self.0.joined_rooms();
        rooms.retain(holds_own_emoji);
        rooms
    }

    /// The whole of it as this device has it from sync, without asking the server.
    async fn here(&self) -> Whole {
        let mut rooms = Vec::new();
        for room in self.rooms() {
            let made = room
                .get_state_event(StateEventType::RoomCreate, "")
                .await
                .ok()
                .flatten();
            let made = match &made {
                Some(RawAnySyncOrStrippedState::Sync(event)) => made_at(event),
                _ => MilliSecondsSinceUnixEpoch(matrix_sdk::ruma::UInt::MAX),
            };
            rooms.push((room.is_tombstoned(), made, room.room_id().to_owned(), room));
        }
        rooms.sort_by(|a, b| (a.0, a.1, &a.2).cmp(&(b.0, b.1, &b.2)));
        let mut whole = Whole::default();
        for (.., room) in rooms {
            for content in from_sync(&room).await.values() {
                whole.take(content);
            }
        }
        if let Some(old) = Packs(self.0).kept(OWN_BEFORE).await {
            take_old(&mut whole, &old);
        }
        whole
    }

    async fn state(&self, room: &RoomId) -> Result<Vec<Raw<AnyStateEvent>>> {
        let request = get_state_events::v3::Request::new(room.to_owned());
        let request = self.0.send(request).with_request_config(soon());
        Ok(request.await?.room_state)
    }

    /// What the account keeps under a name, as the server has it.
    async fn kept_there(&self, kind: &str) -> Result<Option<Value>> {
        let me = self.0.user_id().ok_or(Error::NotSignedIn)?.to_owned();
        let request = get_global_account_data::v3::Request::new(me, kind.into());
        match self.0.send(request).with_request_config(soon()).await {
            Ok(kept) => Ok(serde_json::from_str(kept.account_data.json().get()).ok()),
            Err(e) if e.client_api_error_kind() == Some(&ErrorKind::NotFound) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    async fn keep_there(&self, kind: &str, content: &Value) -> Result<()> {
        let me = self.0.user_id().ok_or(Error::NotSignedIn)?.to_owned();
        let raw = Raw::from_json_string(content.to_string()).map_err(|_| Error::NoSuchPack)?;
        let request = set_global_account_data::v3::Request::new_raw(me, kind.into(), raw);
        let request = self.0.send(request).with_request_config(soon());
        request.await?;
        Ok(())
    }

    /// All there is, asked of the server.
    async fn read(&self) -> Result<Places> {
        let me = self.0.user_id().ok_or(Error::NotSignedIn)?;
        let mut there = Places {
            old: self.kept_there(OWN_BEFORE).await?,
            ..Places::default()
        };
        let mut rooms: Vec<OwnedRoomId> = self
            .rooms()
            .iter()
            .map(|room| room.room_id().to_owned())
            .collect();
        // One that another device made may not have come here by sync yet, as on a device that
        // was signed in a moment ago; and one that was left stays on the list until all it held
        // is in another.
        let on = self.kept_there(EVERYWHERE).await?;
        let mut listed: BTreeSet<OwnedRoomId> = on
            .iter()
            .flat_map(read_everywhere)
            .chain(Packs(self.0).everywhere().await)
            .filter_map(|(id, _)| RoomId::parse(id).ok())
            .collect();
        listed.retain(|id| !rooms.contains(id));
        let judged = join_all(listed.iter().map(async |id| match self.0.get_room(id) {
            // (Sync can have brought it since the list above was made.)
            Some(room) => Ok(hidden(&room)),
            None => self.is_for_own_emoji(id).await,
        }));
        for (id, judged) in listed.iter().zip(judged.await) {
            match judged {
                Ok(true) => rooms.push(id.clone()),
                Ok(false) => {}
                // Passed over: one room that does not answer would keep the user from every
                // change. Nothing is lost by it if it is one of these: it is not written to
                // nor taken off the list, and what is made beside it is put together with it
                // once it answers.
                Err(e) => {
                    tracing::warn!("{id}, on the list for every room, does not answer: {e}");
                    there.unsure = Some(e);
                }
            }
        }
        let states = join_all(rooms.iter().map(|room| self.state(room))).await;
        let mut held = Vec::new();
        for (room, state) in rooms.into_iter().zip(states) {
            // (One that this device does not know may be shared with someone, and is on the
            // list because the user wants it there.)
            let left = listed.contains(&room) && self.0.get_room(&room).is_some();
            match state {
                Ok(state) => match Held::read(&room, &state, me) {
                    Some(one) => held.push(one),
                    None if left => there.gone.push(room),
                    None => {}
                },
                // Left, and not to be seen any more: on another device a moment ago, perhaps.
                Err(e) if is_refused(&e) => {
                    if left {
                        there.gone.push(room);
                    }
                }
                // (Never taken for an empty one, nor for none: nothing is changed then.)
                Err(e) => return Err(e),
            }
        }
        for one in &mut held {
            let unfinished = one.shelf.unfinished();
            if !unfinished.is_empty() {
                one.shelf.unseen = self.unseen(&one.room, &one.shelf, &unfinished).await?;
            }
        }
        held.sort_by(|a, b| a.order().cmp(&b.order()));
        let mut held = held.into_iter().peekable();
        there.chosen = held.next_if(|first| !first.closed);
        there.others = held.collect();
        Ok(there)
    }

    /// Whether a room that this device does not know is one for own emoji, by the one event that
    /// says so: the whole state of someone else's room can be large. (Who made it, its state
    /// says: [`Held::read`].)
    async fn is_for_own_emoji(&self, room: &RoomId) -> Result<bool> {
        let request = get_state_event_for_key::v3::Request::new(
            room.to_owned(),
            StateEventType::RoomCreate,
            String::new(),
        );
        let asked = self.0.send(request).with_request_config(soon());
        match timeout(asked.into_future(), ASKED_WITHIN).await {
            Ok(Ok(made)) => {
                let made = serde_json::from_str::<Value>(made.event_or_content.get());
                Ok(made.is_ok_and(|made| made["type"] == ROOM_TYPE))
            }
            Ok(Err(e)) => match Error::from(e) {
                e if is_refused(&e) => Ok(false),
                e => Err(e),
            },
            Err(_) => Err(Error::NoAnswer),
        }
    }

    /// What was written over unseen in these packs of a room ([`overwritten`]).
    async fn unseen(
        &self,
        room: &RoomId,
        there: &Shelf,
        keys: &BTreeSet<String>,
    ) -> Result<Unseen> {
        let lasting = there.lasting.values();
        let pictures: Vec<Picture> = lasting
            .flat_map(|content| pictures_in(content).map(|(_, picture)| picture))
            .collect();
        let held: HashSet<&str> = pictures.iter().map(Picture::url).collect();
        let events = there.events.iter().filter(|(key, _)| keys.contains(*key));
        let each = events.map(|(key, event)| self.unseen_in(room, key, event, &held));
        let mut unseen = Unseen::default();
        for one in join_all(each).await {
            match one {
                Ok(one) => {
                    unseen.added.extend(one.added);
                    unseen.removed.extend(one.removed);
                }
                // A server that does not tell: then there is no knowing.
                Err(e) if is_refused(&e) => {
                    tracing::warn!("the history of {room} is not told: {e}");
                }
                Err(e) => return Err(e),
            }
        }
        Ok(unseen)
    }

    /// The same of one pack, back from the event that it stands in. (Asked by that event: the
    /// end of the room's history may be behind it for seconds, on a Synapse that is busy.)
    async fn unseen_in(
        &self,
        room: &RoomId,
        key: &str,
        event: &str,
        held: &HashSet<&str>,
    ) -> Result<Unseen> {
        let Ok(event) = EventId::parse(event) else {
            return Ok(Unseen::default());
        };
        let types = Some(vec![PACK.to_owned()]);
        let mut request = get_context::v3::Request::new(room.to_owned(), event);
        // (Half of them are after it.)
        request.limit = (FIRST_PAGE * 2).into();
        request.filter.types.clone_from(&types);
        let around = self.0.send(request).with_request_config(soon()).await?;
        let of_it = |events: &[Raw<AnyTimelineEvent>]| -> Vec<Written> {
            let packs = events.iter().filter_map(Written::read);
            packs.filter(|written| written.key == key).collect()
        };
        let mut history = of_it(around.event.as_slice());
        history.extend(of_it(&around.events_before));
        let mut from = around.start;
        for _ in 0..PAGES {
            if let Some(unseen) = overwritten(&history, held, from.is_none()) {
                return Ok(unseen);
            }
            let mut request = get_message_events::v3::Request::backward(room.to_owned());
            request.from.clone_from(&from);
            request.limit = PAGE.into();
            request.filter.types.clone_from(&types);
            let page = self.0.send(request).with_request_config(soon()).await?;
            history.extend(of_it(&page.chunk));
            from = page.end.filter(|end| Some(end) != from.as_ref());
        }
        Ok(overwritten(&history, held, true).unwrap_or_default())
    }

    /// Makes the room, with everything in it. None where the server refuses it, as it may
    /// refuse an account rooms of its own: that is no failure of what the user asked. An error
    /// where it may have been made, or could be another time.
    async fn make(&self, laid: &Laid) -> Result<Option<OwnedRoomId>> {
        let state = |kind: &str, key: &str, content: &Value| {
            Raw::from_json_string(
                json!({"type": kind, "state_key": key, "content": content}).to_string(),
            )
        };
        let mut request = CreateRoomRequest::new();
        request.name = Some(t("My emoji"));
        request.topic = Some(t(
            "Smaltino keeps your own emoji and stickers in this room, so that other apps can show them too. If you leave it, they are gone.",
        ));
        request.preset = Some(RoomPreset::PrivateChat);
        request.creation_content =
            Raw::from_json_string(json!({"type": ROOM_TYPE}).to_string()).ok();
        // Nobody else is to see it, then or later.
        request.initial_state = [
            (
                "m.room.history_visibility",
                json!({"history_visibility": "joined"}),
            ),
            ("m.room.guest_access", json!({"guest_access": "forbidden"})),
        ]
        .iter()
        .filter_map(|(kind, content)| state(kind, "", content).ok())
        .collect();
        for (key, content) in &laid.packs {
            for (kind, content) in [(PACK, content), (PACK_BEFORE, &copy_of(content))] {
                let pack = state(kind, key, content).map_err(|_| Error::NoSuchPack)?;
                request.initial_state.push(pack);
            }
        }
        // Asked once: an answer that got lost may have made the room all the same, and a second
        // one would only have to be put together with it.
        let once = RequestConfig::new().disable_retry();
        match self.0.send(request).with_request_config(once).await {
            Ok(made) => Ok(Some(made.room_id)),
            Err(e) => {
                tracing::info!("no room for the user's own emoji, which stay as they are: {e}");
                let e = Error::from(e);
                if refuses_rooms(&e) { Ok(None) } else { Err(e) }
            }
        }
    }

    async fn write(&self, room: &RoomId, kind: &str, key: &str, content: &Value) -> Result<()> {
        let body = Raw::from_json_string(content.to_string()).map_err(|_| Error::NoSuchPack)?;
        let request = send_state_event::v3::Request::new_raw(
            room.to_owned(),
            StateEventType::from(kind),
            key.to_owned(),
            body,
        );
        let request = self.0.send(request).with_request_config(soon());
        request.await?;
        Ok(())
    }

    /// Writes the packs of the room as they are to be, and says which. Each says what it was
    /// written after; their copies are for later ([`Own::write_copies`]).
    async fn write_all(&self, held: &Held, laid: &Laid) -> Result<BTreeSet<String>> {
        // One that another app made under the name of before alone gets the name that lasts.
        let of_before = laid.packs.iter().filter(|(key, _)| {
            !held.shelf.lasting.contains_key(*key) && !laid.writes.iter().any(|(k, _)| k == *key)
        });
        let writes = laid.writes.iter().map(|(key, content)| (key, content));
        let mut written = BTreeSet::new();
        for (key, content) in writes.chain(of_before) {
            let after = held.shelf.events.get(key);
            if after.is_none() && held.shelf.lasting.contains_key(key) {
                // (A server that does not say which event it is.)
                self.write(&held.room, PACK, key, content).await?;
            } else {
                let content = written_after(content, after);
                self.write(&held.room, PACK, key, &content).await?;
            }
            written.insert(key.clone());
        }
        Ok(written)
    }

    /// Writes the copies of the packs, which says that each was looked at after it was written.
    /// (The user's change is made by now: a copy that is not written comes with the next.)
    async fn write_copies(&self, held: &Held, laid: &Laid) {
        for (key, content) in &laid.packs {
            let copy = copy_of(content);
            if held.shelf.copies.get(key) != Some(&copy)
                && let Err(e) = self.write(&held.room, PACK_BEFORE, key, &copy).await
            {
                tracing::warn!("the copy of a pack of the user's own was not written: {e}");
            }
        }
        for (key, copy) in &held.shelf.copies {
            if is_pack(copy)
                && !laid.packs.contains_key(key)
                && let Err(e) = self.write(&held.room, PACK_BEFORE, key, &json!({})).await
            {
                tracing::warn!("the copy of a deleted pack was not taken away: {e}");
            }
        }
    }

    /// Whether what was just written to the packs `keys` stands, and nothing that another
    /// device wrote at the same moment went by it.
    async fn look_after(
        &self,
        room: &RoomId,
        keys: &BTreeSet<String>,
        wish: &Wish,
    ) -> Result<Tidied> {
        let now = Shelf::read(&self.state(room).await?);
        if !wish.stands_in(&now.as_whole()) {
            return Ok(Tidied::Undone);
        }
        // (What it finds, the next reading finds as well: the copies are not written yet.)
        Ok(if self.unseen(room, &now, keys).await?.is_empty() {
            Tidied::Done
        } else {
            Tidied::More
        })
    }

    /// Keeps the pack in the account's data, in one piece.
    async fn keep_with_account(&self, old: Option<&Value>, whole: &Whole) -> Result<()> {
        let mut content = old.map_or_else(|| json!({}), emptied);
        if !whole.is_empty() {
            let mut one = whole.as_one();
            // What else is kept there stays, but for the use: each picture says its own here.
            let part = |of: Option<&Value>, name: &str| -> Map<String, Value> {
                let part = of.and_then(|of| of.get(name)?.as_object().cloned());
                part.unwrap_or_default()
            };
            for (name, rest) in [
                ("images", part(Some(&content), "images")),
                ("pack", part(old, "pack")),
            ] {
                if let Some(there) = one.get_mut(name).and_then(Value::as_object_mut) {
                    for (key, value) in rest {
                        if name == "images" || key != "usage" {
                            there.entry(key).or_insert(value);
                        }
                    }
                }
            }
            content = one;
        }
        if old == Some(&content) || (old.is_none() && whole.is_empty()) {
            return Ok(());
        }
        let bytes = content.to_string().len();
        if bytes > ACCOUNT_BYTES && bytes > old.map_or(0, |old| old.to_string().len()) {
            return Err(Error::OwnPackFull);
        }
        self.keep_there(OWN_BEFORE, &content).await
    }

    /// Keeps `whole`, in the room that counts or else in the account's data, and only once it
    /// stands there puts away the other places it was read from. An error is one of keeping
    /// it; what could not be put away is left to the next change.
    ///
    /// Wherever this stops, nothing is lost:
    /// - among the packs, each picture is in one after every single write ([`Whole::lay_out`]);
    /// - after the packs, their copies are still those of before, so that the next change looks
    ///   whether something was written over ([`Shelf::unfinished`]);
    /// - after the copies, the other places still hold what they held ([`Own::put_away`]).
    async fn keep(
        &self,
        there: &Places,
        whole: &Whole,
        wish: &Wish,
        may_make: bool,
    ) -> Result<Tidied> {
        let halted = |e: Error| {
            tracing::warn!("the user's own emoji are kept, but not yet in one place: {e}");
            Ok(Tidied::Halted(Some(e)))
        };
        let none = BTreeMap::new();
        let laid = whole.lay_out(
            there
                .chosen
                .as_ref()
                .map_or(&none, |held| &held.shelf.packs),
        );
        let mut not_made = None;
        let room = match &there.chosen {
            Some(held) => {
                let written = self.write_all(held, &laid).await?;
                if !written.is_empty() {
                    match self.look_after(&held.room, &written, wish).await {
                        Ok(Tidied::Done) => {}
                        Ok(other) => return Ok(other),
                        Err(e) => return halted(e),
                    }
                }
                self.write_copies(held, &laid).await;
                Some(held.room.clone())
            }
            None if whole.is_empty() || !may_make => None,
            None => self.make(&laid).await.unwrap_or_else(|e| {
                not_made = Some(e);
                None
            }),
        };
        if room.is_none() {
            match (
                self.keep_with_account(there.old.as_ref(), whole).await,
                not_made,
            ) {
                // It was the room that was wanting, not a place in it.
                (Err(Error::OwnPackFull), Some(e)) => return Err(e),
                (kept, _) => kept?,
            }
            match self.kept_there(OWN_BEFORE).await {
                Ok(kept) => {
                    let mut now = Whole::default();
                    now.take(&kept.unwrap_or_default());
                    if !wish.stands_in(&now) {
                        return Ok(Tidied::Undone);
                    }
                }
                Err(e) => return halted(e),
            }
        }
        match self.put_away(there, whole, room.as_deref(), &laid).await {
            Ok(tidied) => Ok(tidied),
            Err(e) => halted(e),
        }
    }

    /// Has `whole` read back from where it was kept, and then switches the room on, empties
    /// the account's data and leaves the other rooms, in this order.
    ///
    /// A picture that another device puts in one of those rooms at the last moment is not lost,
    /// wherever this stops: the room is on the list before it is left, says that it was moved,
    /// and goes off the list only once all it held when it was left is in the room that counts.
    /// Until then every change reads it ([`Own::read`]).
    async fn put_away(
        &self,
        there: &Places,
        whole: &Whole,
        room: Option<&RoomId>,
        laid: &Laid,
    ) -> Result<Tidied> {
        let old = there
            .old
            .as_ref()
            .filter(|old| pictures_in(old).next().is_some());
        if let Some(room) = room {
            if there.chosen.is_none() || old.is_some() || !there.others.is_empty() {
                let written = Shelf::read(&self.state(room).await?);
                if !whole.stands_in(&written.lasting) {
                    tracing::warn!("the room does not hold the user's own emoji as written");
                    self.keep_with_account(there.old.as_ref(), whole).await?;
                    return Ok(Tidied::Halted(None));
                }
                if !whole.stands_in(&written.copies) {
                    tracing::warn!("the room does not hold the copy of the user's own emoji yet");
                    return Ok(Tidied::Halted(None));
                }
            }
        } else if !there.others.is_empty()
            && !whole.is_empty()
            && !self.kept_there(OWN_BEFORE).await?.is_some_and(|kept| {
                let mut there = Whole::default();
                there.take(&kept);
                whole.agrees_with(&there)
            })
        {
            return Ok(Tidied::Halted(None));
        }

        let mut on: Vec<(&RoomId, Vec<&str>)> = Vec::new();
        on.extend(room.map(|room| (room, filled(&laid.packs))));
        let kept = on.len();
        let to_leave = there.others.iter().filter(|held| !held.left);
        on.extend(to_leave.map(|held| (&*held.room, filled(&held.shelf.packs))));
        // (With nothing in it, it is on the list all the same.)
        for (_, keys) in &mut on[kept..] {
            if keys.is_empty() {
                keys.push("");
            }
        }
        let sure = !there.others.is_empty();
        self.switch_on(&on, &there.gone, sure).await?;

        if let (Some(old), Some(_)) = (old, room) {
            // Written meanwhile, by an older version on another device: once more, with that.
            if self.kept_there(OWN_BEFORE).await?.as_ref() != Some(old) {
                return Ok(Tidied::More);
            }
            self.keep_there(OWN_BEFORE, &emptied(old)).await?;
        }

        // Once a room is left nothing can be added to it, but its state can still be read.
        let mut late = Whole::default();
        for held in there.others.iter().filter(|held| !held.left) {
            let moved = json!({ "room": room });
            match self.write(&held.room, MOVED, "", &moved).await {
                // (Whoever may not write this may not put a picture there either.)
                Err(e) if !is_refused(&e) => return Err(e),
                _ => {}
            }
            let request = leave_room::v3::Request::new(held.room.clone());
            let request = self.0.send(request).with_request_config(soon());
            request.await?;
            Shelf::read(&self.state(&held.room).await?).add_to(&mut late);
        }
        if !late.pictures.values().all(|picture| {
            let known = |held: &Picture| held.url() == picture.url();
            whole.pictures.values().any(known) || there.whole().pictures.values().any(known)
        }) {
            return Ok(Tidied::More);
        }
        if sure {
            let others = there.others.iter().map(|held| held.room.clone());
            on.truncate(kept);
            self.switch_on(&on, &others.collect::<Vec<_>>(), sure)
                .await?;
        }
        Ok(Tidied::Done)
    }

    /// Has these packs of these rooms with the user in every room, under both names, and no
    /// longer those of the rooms that are `gone`. (`sure`: what this device has of the list
    /// does not say whether there is anything to change.)
    async fn switch_on(
        &self,
        on: &[(&RoomId, Vec<&str>)],
        gone: &[OwnedRoomId],
        sure: bool,
    ) -> Result<()> {
        for kind in [EVERYWHERE, EVERYWHERE_BEFORE] {
            // What this device has of it says whether there is anything to change; the change is
            // made to what the server has, which another device may have written since.
            let here = Packs(self.0).kept(kind).await;
            if !sure && switched(here, on, gone).is_none() {
                continue;
            }
            if let Some(content) = switched(self.kept_there(kind).await?, on, gone) {
                self.keep_there(kind, &content).await?;
            }
        }
        Ok(())
    }
}

/// For what is asked while the user waits, and every other setting with them: tried again a
/// few times, not for the quarter of an hour that is the rule.
fn soon() -> RequestConfig {
    RequestConfig::short_retry()
}

/// The packs with a picture in them, by key.
fn filled(packs: &BTreeMap<String, Value>) -> Vec<&str> {
    packs
        .iter()
        .filter(|(_, content)| pictures_in(content).next().is_some())
        .map(|(key, _)| key.as_str())
        .collect()
}

/// Whether the server does not let the user make a room, whenever it is asked: not where it
/// had no answer, was busy, or no longer knows who asks.
fn refuses_rooms(error: &Error) -> bool {
    matches!(error, Error::Http(e)
    if e.as_client_api_error().is_some_and(|api| {
        let status = api.status_code.as_u16();
        (400..500).contains(&status) && !matches!(status, 401 | 408 | 429)
    }))
}

/// The list of packs for every room, with these packs of these rooms in it (`on`) and nothing
/// of the rooms that are `gone`; none where it says so already, or is no such list.
fn switched(
    list: Option<Value>,
    on: &[(&RoomId, Vec<&str>)],
    gone: &[OwnedRoomId],
) -> Option<Value> {
    let before = list.unwrap_or_else(|| json!({}));
    let mut list = before.clone();
    let rooms = list
        .as_object_mut()?
        .entry("rooms")
        .or_insert_with(|| json!({}))
        .as_object_mut()?;
    rooms.retain(|id, _| !gone.iter().any(|room| room.as_str() == id));
    for (room, keys) in on.iter().filter(|(_, keys)| !keys.is_empty()) {
        let packs = rooms
            .entry(room.as_str())
            .or_insert_with(|| json!({}))
            .as_object_mut()?;
        for key in keys {
            packs.entry(*key).or_insert_with(|| json!({}));
        }
    }
    if rooms.is_empty() && before.get("rooms").is_none() {
        return None;
    }
    (list != before).then_some(list)
}

impl Packs<'_> {
    /// The user's own pack, as this device has it: every picture in it, wherever it is kept.
    pub(super) async fn own(&self) -> Whole {
        Own(self.0).here().await
    }

    /// The same, asked of the server and as one pack: none where there is no picture. What is
    /// among them that this app does not know as a picture stands in it too, since who saves
    /// the pack is to have all of it or hear that it cannot be had.
    pub(super) async fn own_there(&self) -> Result<Option<Value>> {
        let there = Own(self.0).read().await?;
        let one = there.as_one();
        match there.unsure {
            // One that did not answer may be where they are.
            Some(e) if there.chosen.is_none() => Err(e),
            _ => Ok(one),
        }
    }
}

impl App {
    /// Changes the user's own pack, and waits until this device has it back from sync as it
    /// should now be. Moves it to its room if it is not there yet (see the top of this file).
    pub(super) async fn change_own(
        &self,
        change: impl FnOnce(&mut Whole) -> Result<()>,
    ) -> Result<()> {
        let _turn = self.setting.lock().await;
        let own = Own(&self.client);
        // Nothing is made while parental control holds, as no other room is.
        let may_make = self.parental.check().is_ok();
        let mut there = own.read().await?;
        let before = there.whole();
        let mut whole = before.clone();
        change(&mut whole)?;
        let wish = Wish::of(&before, whole.clone());
        let mut tidied = own.keep(&there, &whole, &wish, may_make).await?;
        // The change is made, or another device wrote over it. What follows does it again
        // where that is so, and takes along what was added elsewhere meanwhile; where only the
        // latter fails, the next change does it.
        for _ in 1..ROUNDS {
            let undone = match tidied {
                Tidied::More => false,
                Tidied::Undone => true,
                Tidied::Done | Tidied::Halted(_) => break,
            };
            let again = async {
                there = own.read().await?;
                whole = there.whole();
                wish.again(&mut whole);
                own.keep(&there, &whole, &wish, may_make).await
            };
            tidied = match again.await {
                Ok(tidied) => tidied,
                Err(e) if undone => return Err(e),
                Err(e) => Tidied::Halted(Some(e)),
            };
        }
        let taken_out = &wish.out;
        // A picture taken out that another place still has is not gone: it would be shown again.
        match tidied {
            Tidied::Undone => return Err(Error::OwnPackBusy),
            Tidied::Halted(reason) if there.elsewhere(taken_out) => {
                return Err(reason.unwrap_or(Error::NoAnswer));
            }
            Tidied::More if there.elsewhere(taken_out) => return Err(Error::NoAnswer),
            _ => {}
        }
        for _ in 0..KEPT_CHECKS {
            let here = own.here().await;
            let gone = |name: &String| !whole.pictures.contains_key(name);
            let still = |name: &String| here.pictures.contains_key(name);
            if whole.agrees_with(&here)
                && !before.pictures.keys().any(|name| gone(name) && still(name))
            {
                break;
            }
            sleep(KEPT_CHECK_INTERVAL).await;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, HashSet};

    use matrix_sdk::{
        Client,
        config::SyncSettings,
        ruma::{RoomId, events::AnyStateEvent, room_id, serde::Raw, user_id},
    };
    use serde_json::{Map, Value, json};
    use wiremock::{
        Mock, MockServer, ResponseTemplate,
        matchers::{method, path_regex},
    };

    use super::{
        Held, MOVED, Own, PACK_PICTURES, PICTURES_AT_MOST, Picture, Places, ROOM_TYPE, SEAL, Shelf,
        Whole, Wish, Written, copy_of, emptied, hidden, overwritten, pictures_in, refuses_rooms,
        switched, take_old, written_after,
    };
    use crate::{
        Error,
        stickers::{
            EMOTICON, EVERYWHERE, PACK, PACK_BEFORE, PackUse, Packs, STICKER, tests::signed_in,
        },
    };

    fn entry(id: &str) -> Value {
        json!({"url": format!("mxc://example.org/{id}"), "body": id, "info": {}})
    }

    /// The content of a pack for `usage`, with pictures as name and address.
    fn pack(usage: PackUse, pictures: &[(&str, &str)]) -> Value {
        let images: Map<String, Value> = pictures
            .iter()
            .map(|(name, id)| ((*name).to_owned(), entry(id)))
            .collect();
        match usage.written() {
            Some(uses) => json!({"pack": {"usage": uses}, "images": images}),
            None => json!({"pack": {}, "images": images}),
        }
    }

    fn whole(contents: &[&Value]) -> Whole {
        let mut whole = Whole::default();
        for content in contents {
            whole.take(content);
        }
        whole
    }

    /// Its pictures as name, address and use.
    fn told(whole: &Whole) -> Vec<(String, String, PackUse)> {
        whole
            .pictures
            .iter()
            .map(|(name, picture)| {
                let id = picture.url().trim_start_matches("mxc://example.org/");
                (name.clone(), id.to_owned(), picture.usage)
            })
            .collect()
    }

    fn one(name: &str, id: &str, usage: PackUse) -> (String, String, PackUse) {
        (name.to_owned(), id.to_owned(), usage)
    }

    fn state(kind: &str, key: &str, content: &Value) -> Raw<AnyStateEvent> {
        let event = json!({"type": kind, "state_key": key, "sender": "@me:example.org",
                           "event_id": "$one", "origin_server_ts": 7, "content": content});
        Raw::from_json_string(event.to_string()).unwrap()
    }

    /// The shelf of a room with these packs and copies.
    fn shelf(lasting: &BTreeMap<String, Value>, copies: &BTreeMap<String, Value>) -> Shelf {
        let events: Vec<_> = lasting
            .iter()
            .map(|(key, content)| state(PACK, key, content))
            .chain(
                copies
                    .iter()
                    .map(|(key, copy)| state(PACK_BEFORE, key, copy)),
            )
            .collect();
        Shelf::read(&events)
    }

    #[test]
    fn what_was_moved_already_is_shown_once_and_under_one_name() {
        use PackUse::{Both, Emoji, Sticker};
        let old = pack(Both, &[("cup", "blue"), ("kiln", "hot"), ("oven", "hot")]);
        // Interrupted before the old place was emptied: the same pictures in both.
        assert_eq!(
            told(&whole(&[&old, &old])),
            [
                one("cup", "blue", Both),
                one("kiln", "hot", Both),
                one("oven", "hot", Both)
            ],
            "and one picture under two names stays two"
        );
        // Another picture with a name that is taken gets a number, and keeps it once it is moved.
        let room = pack(Both, &[("cup", "red")]);
        let both = whole(&[&room, &old]);
        assert_eq!(
            told(&both)[..2],
            [one("cup", "red", Both), one("cup_2", "blue", Both)]
        );
        let moved = whole(&[&both.as_one(), &old]);
        assert_eq!(told(&moved), told(&both));
        // The same picture kept for one use here and for the other there is for both.
        let emoji = pack(Emoji, &[("cup", "blue")]);
        let sticker = pack(Sticker, &[("cup", "blue")]);
        assert_eq!(
            told(&whole(&[&emoji, &sticker])),
            [one("cup", "blue", Both)]
        );
        // A name that Matrix does not allow becomes one, the same each time; the words it was
        // made of stay with the picture.
        let odd = json!({"images": {"my cat!": {"url": "mxc://example.org/cat"},
                                    "кот": {"url": "mxc://example.org/kot"}}});
        let named = whole(&[&odd]);
        assert_eq!(
            told(&named),
            [one("my_cat_", "cat", Both), one("picture", "kot", Both)]
        );
        assert_eq!(named.pictures["my_cat_"].entry["body"], "my cat!");
        assert_eq!(told(&whole(&[&named.as_one(), &odd])), told(&named));
    }

    #[test]
    fn a_pack_for_each_use_and_every_picture_where_it_was() {
        use PackUse::{Both, Emoji, Sticker};
        let mut own = whole(&[
            &pack(Emoji, &[("a", "a")]),
            &pack(Sticker, &[("b", "b")]),
            &pack(Both, &[("c", "c")]),
        ]);
        let laid = own.lay_out(&BTreeMap::new());
        let names = |packs: &BTreeMap<String, Value>, key: &str| -> Vec<String> {
            let images = packs[key]["images"].as_object().unwrap();
            images.keys().cloned().collect()
        };
        assert_eq!(names(&laid.packs, "emoji"), ["a"]);
        assert_eq!(names(&laid.packs, "stickers"), ["b"]);
        assert_eq!(names(&laid.packs, "emoji-and-stickers"), ["c"]);
        assert_eq!(laid.packs["emoji"]["pack"]["usage"], json!([EMOTICON]));
        assert!(laid.packs["emoji"]["images"]["a"].get("usage").is_none());
        assert_eq!(own.lay_out(&laid.packs).writes, []);

        // A pack that another app made there keeps what is its own; only what changes is
        // written, and what a pack gains before another loses it.
        let mut now = laid.packs.clone();
        now.insert(
            "theirs".to_owned(),
            json!({"pack": {"display_name": "Mine", "x": 1}, "images": {"d": entry("d"), "no": {"x": 2}}}),
        );
        own.take(&now["theirs"]);
        assert_eq!(own.lay_out(&now).writes, []);
        own.remove("d");
        own.pictures.get_mut("a").unwrap().usage = Sticker;
        let laid = own.lay_out(&now);
        let keys: Vec<_> = laid.writes.iter().map(|(key, _)| key.as_str()).collect();
        assert_eq!(keys, ["stickers", "theirs", "emoji"]);
        assert_eq!(
            laid.packs["theirs"],
            json!({"pack": {"display_name": "Mine", "x": 1}, "images": {"no": {"x": 2}}})
        );
        assert_eq!(names(&laid.packs, "stickers"), ["a", "b"]);
    }

    #[test]
    fn a_full_pack_is_followed_by_another_and_each_fits_an_event() {
        let mut own = Whole::default();
        for n in 0..PICTURES_AT_MOST {
            let long = format!("a_rather_long_name_for_a_picture_{n:04}");
            let Value::Object(entry) = json!({
                "url": format!("mxc://matrix.example.org/{}", "x".repeat(32)),
                "body": long, "info": {"mimetype": "image/png", "w": 512, "h": 512, "size": 262_144},
            }) else {
                unreachable!()
            };
            own.put(long, entry, PackUse::Emoji);
        }
        let laid = own.lay_out(&BTreeMap::new());
        assert!(laid.packs.len() > 3, "{}", laid.packs.len());
        let mut held = 0;
        for content in laid.packs.values() {
            // (The copy is the larger one, with its seal.)
            assert!(copy_of(content).to_string().len() < 60 * 1024);
            held += content["images"].as_object().unwrap().len();
        }
        assert_eq!(held, PICTURES_AT_MOST);
        assert_eq!(
            laid.packs["emoji-2"]["pack"]["display_name"],
            "My emoji (2)"
        );
        assert!(own.stands_in(&laid.packs));
        assert_eq!(
            told(&whole(&laid.packs.values().collect::<Vec<_>>())),
            told(&own)
        );
    }

    /// Whatever is written last before the connection goes, every picture is still in the room
    /// or in the old place, none is told twice, and the next change comes to the same end.
    #[test]
    fn nothing_is_lost_or_doubled_wherever_the_writing_stops() {
        use PackUse::{Emoji, Sticker};
        let filled = |usage, letter: &str, n: usize| {
            let names: Vec<String> = (0..n).map(|i| format!("{letter}{i:03}")).collect();
            let pictures: Vec<_> = names.iter().map(|n| (n.as_str(), n.as_str())).collect();
            pack(usage, &pictures)
        };
        // Two packs of which each gives the other something, and an old place with more, one of
        // them under a name that is taken.
        let before = BTreeMap::from([
            ("emoji".to_owned(), filled(Emoji, "e", PACK_PICTURES)),
            ("stickers".to_owned(), filled(Sticker, "s", 5)),
        ]);
        let mut old = filled(Emoji, "o", 20);
        old["images"]["e001"] = entry("another");
        let mut goal = whole(&[&before["emoji"], &before["stickers"], &old]);
        let count = goal.len();
        goal.pictures.get_mut("e007").unwrap().usage = Sticker;
        goal.pictures.get_mut("s001").unwrap().usage = Emoji;
        let laid = goal.lay_out(&before);
        assert!(laid.writes.len() > 2, "{}", laid.writes.len());
        for (_, content) in &laid.writes {
            assert!(content["images"].as_object().unwrap().len() <= PACK_PICTURES);
        }
        for stopped in 0..=laid.writes.len() {
            let mut there = before.clone();
            there.extend(laid.writes[..stopped].iter().cloned());
            let mut shown = Whole::default();
            shelf(&there, &BTreeMap::new()).add_to(&mut shown);
            shown.take(&old);
            assert_eq!(shown.len(), count, "after {stopped} writes");
            let same = |a: &Whole| -> Vec<_> {
                told(a)
                    .into_iter()
                    .map(|(name, id, _)| (name, id))
                    .collect()
            };
            assert_eq!(same(&shown), same(&goal), "after {stopped} writes");
            // The next change finishes it.
            let again = shown.lay_out(&there);
            assert!(shown.stands_in(&again.packs));
        }
    }

    #[test]
    fn a_copy_that_another_app_changed_brings_what_was_added() {
        let content = pack(PackUse::Both, &[("cup", "blue"), ("kiln", "hot")]);
        let lasting = BTreeMap::from([("emoji".to_owned(), content.clone())]);
        let mut copy = copy_of(&content);
        assert!(copy[SEAL].is_string());
        // An older version took one out under the name that lasts: the copy, as it was written,
        // does not bring it back.
        let mut less = lasting.clone();
        less.get_mut("emoji").unwrap()["images"]
            .as_object_mut()
            .unwrap()
            .remove("kiln");
        let read = |lasting: &BTreeMap<String, Value>, copy: &Value| {
            let mut whole = Whole::default();
            shelf(
                lasting,
                &BTreeMap::from([("emoji".to_owned(), copy.clone())]),
            )
            .add_to(&mut whole);
            told(&whole)
                .into_iter()
                .map(|(name, ..)| name)
                .collect::<Vec<_>>()
        };
        assert_eq!(read(&less, &copy), ["cup"]);
        // Another app added one to the copy, whether it kept the seal or not.
        copy["images"]["wheel"] = entry("wheel");
        assert_eq!(read(&lasting, &copy), ["cup", "kiln", "wheel"]);
        copy.as_object_mut().unwrap().remove(SEAL);
        assert_eq!(read(&lasting, &copy), ["cup", "kiln", "wheel"]);
        // Or made a pack under the name of before alone: it counts as a pack of the room.
        let read = shelf(
            &BTreeMap::new(),
            &BTreeMap::from([("own".to_owned(), copy)]),
        );
        assert_eq!(read.packs.len(), 1);
        assert!(read.packs["own"].get(SEAL).is_none());
        // One that was deleted stays so.
        let gone = BTreeMap::from([("emoji".to_owned(), json!({}))]);
        let copies = BTreeMap::from([("emoji".to_owned(), copy_of(&content))]);
        let mut whole = Whole::default();
        shelf(&gone, &copies).add_to(&mut whole);
        assert!(whole.is_empty());
    }

    /// One writing of a pack, `after` the event that its writer had read (`"-"`: it does not
    /// say, `""`: there was none).
    fn written(event: &str, after: &str, pictures: &[&str]) -> Written {
        let pictures: Vec<_> = pictures.iter().map(|id| (*id, *id)).collect();
        let content = pack(PackUse::Both, &pictures);
        let content = match after {
            "-" => content,
            "" => written_after(&content, None),
            after => written_after(&content, Some(&after.to_owned())),
        };
        let event = json!({"type": PACK, "state_key": "e", "event_id": event, "content": content});
        Written::read(&Raw::from_json_string(event.to_string()).unwrap()).unwrap()
    }

    #[test]
    fn what_was_written_over_unseen_is_found_in_the_history() {
        let found = |history: &[Written], whole: bool| {
            let held: Vec<_> = pictures_in(&history[0].content).map(|(_, p)| p).collect();
            let held = held.iter().map(Picture::url).collect();
            overwritten(history, &held, whole).map(|unseen| {
                let added = unseen.added.iter().map(|(name, _)| name.clone());
                let removed = unseen.removed.iter();
                let removed = removed.map(|(_, url)| url.rsplit('/').next().unwrap().to_owned());
                (added.collect::<Vec<_>>(), removed.collect::<Vec<_>>())
            })
        };
        let said = |added: &[&str], removed: &[&str]| {
            let own = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>();
            Some((own(added), own(removed)))
        };
        let nothing = said(&[], &[]);
        // Each had read the one before it, or does not say.
        let first = || written("$1", "", &["cup", "kiln"]);
        assert_eq!(found(&[first()], true), nothing);
        let next = || written("$2", "$1", &["cup", "kiln", "wheel"]);
        assert_eq!(found(&[next(), first()], false), nothing);
        assert_eq!(
            found(&[written("$3", "-", &["cup"]), next(), first()], false),
            nothing
        );
        // Two that had both read the first: what the one that came first did is gone.
        let late = || written("$3", "$1", &["clay", "cup", "kiln"]);
        assert_eq!(
            found(&[late(), next(), first()], false),
            said(&["wheel"], &[])
        );
        let less = || written("$2", "$1", &["cup"]);
        assert_eq!(
            found(&[late(), less(), first()], false),
            said(&[], &["kiln"])
        );
        // Three at once, of which the last had read the first as well; and one after that,
        // whose writer knew what it replaced and so had looked.
        let last = || written("$4", "$1", &["cup", "kiln", "oven"]);
        let four = [last(), late(), next(), first()];
        assert_eq!(found(&four, false), said(&["clay", "wheel"], &[]));
        let after = written("$5", "$4", &["cup", "kiln", "oven"]);
        let [a, b, c, d] = four;
        assert_eq!(found(&[after, a, b, c, d], false), nothing);
        // Both made the first pack at the same moment.
        let other = written("$2", "", &["wheel"]);
        assert_eq!(found(&[other, first()], true), said(&["cup", "kiln"], &[]));
        // Without what its writer had read there is no knowing yet, or never.
        assert_eq!(found(&[late(), next()], false), None);
        assert_eq!(found(&[late(), next()], true), nothing);
        assert_eq!(found(&[late()], false), None);
        // What stands in another pack of the room was moved, and is not lost.
        let held = HashSet::from(["mxc://example.org/wheel"]);
        let unseen = overwritten(&[late(), next(), first()], &held, false).unwrap();
        assert!(unseen.is_empty());
        // Once another app has changed a pack, what it says of its writer says nothing.
        let mut content = written_after(&pack(PackUse::Both, &[("a", "a")]), None);
        content["images"]["b"] = entry("b");
        let event = json!({"type": PACK, "state_key": "e", "event_id": "$1", "content": content});
        let read = Written::read(&Raw::from_json_string(event.to_string()).unwrap()).unwrap();
        assert!(read.after.is_none() && read.has("mxc://example.org/b"));
        // The note is no part of the pack.
        let noted = written_after(&pack(PackUse::Both, &[("a", "a")]), None);
        let shelf = shelf(&BTreeMap::from([("e".to_owned(), noted)]), &BTreeMap::new());
        assert_eq!(shelf.lasting["e"], pack(PackUse::Both, &[("a", "a")]));
        assert_eq!(shelf.unfinished().len(), 1);
    }

    /// What the user asked, done once more to what another device made of the pack meanwhile.
    #[test]
    fn a_change_is_made_again_to_what_is_there_by_then() {
        use PackUse::{Both, Sticker};
        let before = whole(&[&pack(
            Both,
            &[("cup", "blue"), ("kiln", "hot"), ("oven", "hot")],
        )]);
        let mut then = before.clone();
        let Value::Object(red) = entry("red") else {
            unreachable!()
        };
        let Value::Object(clay) = entry("clay") else {
            unreachable!()
        };
        then.put("cup".to_owned(), red, Both);
        then.put("clay".to_owned(), clay, Sticker);
        then.remove("oven");
        let wish = Wish::of(&before, then.clone());
        assert!(wish.stands_in(&then) && !wish.stands_in(&before));
        // Meanwhile: the name was given to another picture, and one more came.
        let mut now = whole(&[&pack(
            Both,
            &[
                ("clay", "grey"),
                ("cup", "blue"),
                ("kiln", "hot"),
                ("oven", "hot"),
                ("wheel", "wheel"),
            ],
        )]);
        assert!(!wish.stands_in(&now));
        wish.again(&mut now);
        assert_eq!(
            told(&now),
            [
                one("clay", "grey", Both),
                one("clay_2", "clay", Sticker),
                one("cup", "red", Both),
                one("kiln", "hot", Both),
                one("wheel", "wheel", Both)
            ]
        );
        assert!(wish.stands_in(&now));
        let once = told(&now);
        wish.again(&mut now);
        assert_eq!(told(&now), once);
    }

    #[test]
    fn only_a_refusal_says_that_there_can_be_no_room() {
        use matrix_sdk::{
            HttpError, RumaApiError,
            ruma::{
                api::error::{Error as Refusal, ErrorBody, FromHttpResponseError},
                exports::http::StatusCode,
            },
        };
        for (status, refused) in [
            (400, true),
            (403, true),
            (401, false),
            (408, false),
            (429, false),
            (500, false),
            (502, false),
        ] {
            let body = ErrorBody::Json(json!({"errcode": "M_UNKNOWN"}));
            let refusal = Refusal::new(StatusCode::from_u16(status).unwrap(), body);
            let error = HttpError::Api(Box::new(FromHttpResponseError::Server(
                RumaApiError::MatrixError(refusal),
            )));
            assert_eq!(refuses_rooms(&Error::Http(error)), refused, "{status}");
        }
        assert!(!refuses_rooms(&Error::NoAnswer));
    }

    #[test]
    fn the_old_place_keeps_only_what_is_no_picture() {
        let old = json!({"pack": {"display_name": "Tools"},
                         "images": {"cup": entry("cup"), "odd": {"file": {"v": "v2"}}}});
        assert_eq!(
            emptied(&old),
            json!({"pack": {"display_name": "Tools"}, "images": {"odd": {"file": {"v": "v2"}}}})
        );
        assert_eq!(
            emptied(&json!({"images": {"cup": entry("cup")}})),
            json!({})
        );
        let mut whole = Whole::default();
        take_old(&mut whole, &old);
        assert_eq!((whole.len(), whole.name.as_deref()), (1, Some("Tools")));
    }

    /// Who saves the pack has all of it, or hears that it cannot be had: what is no picture that
    /// this app knows is not passed over.
    #[test]
    fn a_pack_to_save_has_what_is_no_picture_too() {
        let mut old = pack(PackUse::Both, &[("cup", "cup")]);
        let places = |old: &Value| Places {
            old: Some(old.clone()),
            ..Places::default()
        };
        assert_eq!(
            places(&old).as_one().unwrap()["images"]
                .as_object()
                .unwrap()
                .len(),
            1
        );
        old["images"]["broken"] = json!({"url": "bad"});
        let one = places(&old).as_one().unwrap();
        assert_eq!(one["images"]["broken"], json!({"url": "bad"}));
        assert!(one["images"]["cup"].is_object());
        assert!(places(&json!({})).as_one().is_none());
    }

    #[test]
    fn a_room_is_switched_on_once_and_others_stay_on_the_list() {
        let mine = room_id!("!mine:example.org");
        let gone = [room_id!("!second:example.org").to_owned()];
        let list =
            json!({"rooms": {"!kiln:example.org": {"": {}}, "!second:example.org": {"emoji": {}}}});
        let on = switched(Some(list), &[(mine, vec!["emoji", "stickers"])], &gone).unwrap();
        assert_eq!(
            on,
            json!({"rooms": {"!kiln:example.org": {"": {}}, "!mine:example.org": {"emoji": {}, "stickers": {}}}})
        );
        assert_eq!(switched(Some(on), &[(mine, vec!["emoji"])], &gone), None);
        assert_eq!(switched(None, &[], &gone), None);
        assert_eq!(
            switched(None, &[(mine, vec!["emoji"])], &[]).unwrap(),
            json!({"rooms": {"!mine:example.org": {"emoji": {}}}})
        );
    }

    fn created_by(who: &str, room_type: &str, at: u64) -> Raw<AnyStateEvent> {
        let event = json!({"type": "m.room.create", "state_key": "", "sender": who, "event_id": "$c",
                           "origin_server_ts": at, "content": {"room_version": "11", "type": room_type}});
        Raw::from_json_string(event.to_string()).unwrap()
    }

    #[test]
    fn only_a_room_of_ones_own_with_nobody_else_in_it_counts() {
        let me = user_id!("@me:example.org");
        let read =
            |events: &[Raw<AnyStateEvent>]| Held::read(room_id!("!one:example.org"), events, me);
        let mine = created_by("@me:example.org", ROOM_TYPE, 5);
        let member = |who: &str, is: &str| state("m.room.member", who, &json!({"membership": is}));
        let joined = member("@me:example.org", "join");
        assert!(read(&[mine.clone(), joined.clone()]).is_some_and(|held| !held.closed));
        assert!(
            read(&[
                mine.clone(),
                joined.clone(),
                member("@ada:example.org", "leave")
            ])
            .is_some()
        );
        // Someone else's, whatever its type says; another kind of room; one with company, or
        // with company asked in; one that was left.
        for other in [
            vec![created_by("@ada:example.org", ROOM_TYPE, 5), joined.clone()],
            vec![created_by("@me:example.org", "m.space", 5), joined.clone()],
            vec![
                mine.clone(),
                joined.clone(),
                member("@ada:example.org", "join"),
            ],
            vec![
                mine.clone(),
                joined.clone(),
                member("@ada:example.org", "invite"),
            ],
            vec![mine.clone(), member("@me:example.org", "leave")],
        ] {
            assert!(read(&other).is_none(), "{other:?}");
        }
        // One that was left since all it held was moved: that much may still be in it.
        let moved = state(MOVED, "", &json!({"room": "!two:example.org"}));
        let left = [mine.clone(), member("@me:example.org", "leave"), moved];
        assert!(read(&left).is_some_and(|held| held.left && held.closed));
        // Replaced by an upgrade: it still counts, after every one that was not.
        let replaced = json!({"body": "moved", "replacement_room": "!two:example.org"});
        let upgraded = read(&[
            mine,
            joined.clone(),
            state("m.room.tombstone", "", &replaced),
        ]);
        let later = read(&[created_by("@me:example.org", ROOM_TYPE, 9), joined]);
        let (upgraded, later) = (upgraded.unwrap(), later.unwrap());
        // So does one in which the user may not write.
        let levels = |mine: u32| {
            let users = json!({"users": {"@me:example.org": mine}});
            read(&[
                created_by("@me:example.org", ROOM_TYPE, 5),
                state(
                    "m.room.member",
                    "@me:example.org",
                    &json!({"membership": "join"}),
                ),
                state("m.room.power_levels", "", &users),
            ])
            .unwrap()
        };
        assert!(!levels(100).closed && levels(0).closed);
        assert!(upgraded.closed && later.order() < upgraded.order());
    }

    /// An import was named minutes before, against what this device had then. What another
    /// device added under one of those names since is in the pack that the server has.
    #[test]
    fn an_import_takes_the_place_of_no_picture_that_came_meanwhile() {
        let there = |whole: &Whole| -> Vec<(String, String)> {
            let pictures = whole.pictures.iter();
            let id = |url: &str| url.rsplit('/').next().unwrap().to_owned();
            pictures
                .map(|(name, picture)| (name.clone(), id(picture.url())))
                .collect()
        };
        let named = |pairs: &[(&str, &str)]| -> Vec<(String, String)> {
            let pairs = pairs.iter();
            pairs
                .map(|(name, id)| ((*name).to_owned(), (*id).to_owned()))
                .collect()
        };
        let import = || -> Vec<(String, Map<String, Value>)> {
            [("cup", "mine"), ("wheel", "wheel")]
                .iter()
                .map(|(name, id)| ((*name).to_owned(), entry(id).as_object().unwrap().clone()))
                .collect()
        };
        let mut whole = Whole::default();
        whole.take(&json!({"images": {"Cup": entry("theirs"), "cup_2": entry("second")}}));
        whole.put_all(import(), None, PackUse::Emoji, true).unwrap();
        let both = [
            ("Cup", "theirs"),
            ("cup_2", "second"),
            ("cup_3", "mine"),
            ("wheel", "wheel"),
        ];
        assert_eq!(there(&whole), named(&both));

        // Who puts a picture in under a name themselves means that name.
        let mut whole = Whole::default();
        whole.take(&json!({"images": {"cup": entry("theirs")}}));
        whole
            .put_all(import(), None, PackUse::Emoji, false)
            .unwrap();
        assert_eq!(there(&whole), named(&[("cup", "mine"), ("wheel", "wheel")]));
    }

    /// Has the client know rooms with this state, by what the user is in each.
    async fn sync(server: &MockServer, client: &Client, rooms: &Value, account: &Value) {
        let _sync = Mock::given(method("GET"))
            .and(path_regex("/v3/sync$"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "next_batch": "one", "rooms": rooms, "account_data": {"events": account},
            })))
            .mount_as_scoped(server)
            .await;
        client.sync_once(SyncSettings::default()).await.unwrap();
    }

    fn room(events: &[Raw<AnyStateEvent>], joined: u64, invited: u64) -> Value {
        json!({"state": {"events": events}, "summary": {"m.joined_member_count": joined, "m.invited_member_count": invited}})
    }

    #[tokio::test]
    async fn only_that_room_is_kept_out_of_sight() {
        let (server, client) = signed_in().await;
        let mine = || created_by("@me:example.org", ROOM_TYPE, 5);
        let theirs = || created_by("@ada:example.org", ROOM_TYPE, 5);
        let plain = || created_by("@me:example.org", "org.example.other", 5);
        let rooms = json!({
            "join": {
                "!mine:example.org": room(&[mine()], 1, 0),
                "!theirs:example.org": room(&[theirs()], 1, 0),
                "!plain:example.org": room(&[plain()], 1, 0),
                "!shared:example.org": room(&[mine()], 2, 0),
                "!asked:example.org": room(&[mine()], 1, 1),
            },
            "leave": {
                "!left:example.org": {"state": {"events": [mine()]}},
                "!gone:example.org": {"state": {"events": [theirs()]}},
            },
            "invite": {"!invited:example.org": {"invite_state": {"events": [
                {"type": "m.room.create", "state_key": "", "sender": "@ada:example.org",
                 "content": {"room_version": "11", "type": ROOM_TYPE}},
                {"type": "m.room.member", "state_key": "@me:example.org", "sender": "@ada:example.org",
                 "content": {"membership": "invite"}},
            ]}}},
        });
        sync(&server, &client, &rooms, &json!([])).await;
        let mut out_of_sight: Vec<_> = client
            .rooms()
            .iter()
            .filter(|room| hidden(room))
            .map(|room| room.room_id().to_string())
            .collect();
        out_of_sight.sort();
        assert_eq!(client.rooms().len(), 8);
        assert_eq!(out_of_sight, ["!left:example.org", "!mine:example.org"]);
    }

    /// A room that the user let someone else into stays on the list for every room, also with a
    /// device that was signed in a moment ago and does not know it yet; one that they left goes.
    #[tokio::test]
    async fn only_a_room_that_was_left_goes_off_the_list() {
        let (server, client) = signed_in().await;
        let mine = created_by("@me:example.org", ROOM_TYPE, 5);
        let member = |who: &str, is: &str| state("m.room.member", who, &json!({"membership": is}));
        let rooms = json!({"leave": {"!left:example.org": {"state": {"events": [mine]}}}});
        sync(&server, &client, &rooms, &json!([])).await;
        let list =
            json!({"rooms": {"!left:example.org": {"": {}}, "!shared:example.org": {"": {}}}});
        let left = json!([mine, member("@me:example.org", "leave")]);
        let shared = json!([
            mine,
            member("@me:example.org", "join"),
            member("@ada:example.org", "join"),
        ]);
        for (path, answer) in [
            (format!("/account_data/{EVERYWHERE}$"), list),
            ("/rooms/!left:example.org/state$".to_owned(), left),
            ("/rooms/!shared:example.org/state$".to_owned(), shared),
            (
                "/rooms/!shared:example.org/state/m.room.create/?$".to_owned(),
                json!({"room_version": "11", "type": ROOM_TYPE}),
            ),
        ] {
            Mock::given(method("GET"))
                .and(path_regex(path))
                .respond_with(ResponseTemplate::new(200).set_body_json(answer))
                .mount(&server)
                .await;
        }
        let nothing = json!({"errcode": "M_NOT_FOUND", "error": "Nothing"});
        Mock::given(method("GET"))
            .and(path_regex("/account_data/im.ponies"))
            .respond_with(ResponseTemplate::new(404).set_body_json(nothing))
            .mount(&server)
            .await;
        let there = Own(&client).read().await.unwrap();
        assert!(there.unsure.is_none(), "{:?}", there.unsure);
        assert!(there.chosen.is_none() && there.others.is_empty());
        assert_eq!(there.gone, ["!left:example.org"]);
    }

    /// The picker opens with the own pack first and once, from what sync brought: the server is
    /// asked for the state of the room that is open, and for nothing besides.
    #[tokio::test]
    async fn the_own_pack_is_shown_once_and_costs_no_request() {
        let (server, client) = signed_in().await;
        let packs = BTreeMap::from([
            ("emoji".to_owned(), pack(PackUse::Emoji, &[("cup", "cup")])),
            (
                "stickers".to_owned(),
                pack(PackUse::Sticker, &[("kiln", "kiln")]),
            ),
        ]);
        let mut events = vec![created_by("@me:example.org", ROOM_TYPE, 5)];
        events.extend(packs.iter().map(|(key, content)| state(PACK, key, content)));
        let rooms = json!({"join": {
            "!mine:example.org": room(&events, 1, 0),
            "!here:example.org": room(&[created_by("@ada:example.org", "org.example.other", 5)], 2, 0),
        }});
        // (An older version put one more in the old place, and left what was moved there.)
        let on = json!({"rooms": {"!mine:example.org": {"emoji": {}, "stickers": {}}}});
        let account = json!([
            {"type": "m.image_pack.rooms", "content": on},
            {"type": "im.ponies.emote_rooms", "content": on},
            {"type": "im.ponies.user_emotes", "content": pack(PackUse::Both, &[("wheel", "wheel"), ("cup", "cup")])},
        ]);
        sync(&server, &client, &rooms, &account).await;
        let _state = Mock::given(method("GET"))
            .and(path_regex("/rooms/!here:example.org/state$"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
            .expect(2)
            .mount_as_scoped(&server)
            .await;
        let _nothing_else = Mock::given(method("GET"))
            .and(path_regex("/rooms/!mine|/account_data/"))
            .respond_with(ResponseTemplate::new(500))
            .expect(0)
            .mount_as_scoped(&server)
            .await;
        let shown = async |usage: &str| {
            let packs = Packs(&client)
                .of_room("!here:example.org", usage)
                .await
                .unwrap();
            assert_eq!(packs.len(), 1, "{packs:?}");
            assert!(packs[0].room_id.is_none() && packs[0].everywhere && packs[0].may_change);
            let names: Vec<_> = packs[0].images.iter().map(|i| i.name.clone()).collect();
            (packs[0].name.clone(), names)
        };
        let both = |a: &str, b: &str| vec![a.to_owned(), b.to_owned()];
        assert_eq!(
            shown(EMOTICON).await,
            ("My emoji".to_owned(), both("cup", "wheel"))
        );
        assert_eq!(
            shown(STICKER).await,
            (
                "My stickers".to_owned(),
                ["cup", "kiln", "wheel"].map(str::to_owned).to_vec()
            )
        );
        assert!(hidden(
            &client
                .get_room(<&RoomId>::try_from("!mine:example.org").unwrap())
                .unwrap()
        ));
    }
}
