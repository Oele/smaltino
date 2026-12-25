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
//! - **Older versions** go on writing to the account's data. What is there is shown, and taken
//!   along at the next change.
//! - **Two devices** can each make a room. All of them take the one that the server dated
//!   first ([`Held`]); what is in the others is shown with it, and moved into it by the next
//!   change, which then leaves them.
//! - **No room** can be made where the server refuses it, or while parental control holds. Then
//!   the pack stays in the account's data, as before.

use std::collections::{BTreeMap, HashSet};

use matrix_sdk::{
    Client, Room, RoomState,
    config::RequestConfig,
    deserialized_responses::RawAnySyncOrStrippedState,
    ruma::{
        MilliSecondsSinceUnixEpoch, OwnedRoomId, OwnedUserId, RoomId, RoomVersionId, UserId,
        api::client::{
            membership::leave_room,
            room::create_room::v3::{Request as CreateRoomRequest, RoomPreset},
            state::{get_state_events, send_state_event},
        },
        events::{
            AnyStateEvent, GlobalAccountDataEventType, StateEventType,
            room::power_levels::{RoomPowerLevels, RoomPowerLevelsSource},
        },
        serde::{Base64, Raw},
    },
    sleep::sleep,
};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use super::{
    EVERYWHERE, EVERYWHERE_BEFORE, KEPT_CHECK_INTERVAL, KEPT_CHECKS, OWN_BEFORE, PACK, PACK_BEFORE,
    PackUse, Packs,
    brought::owed_to_both,
    emoji_zip::unique_name,
    from_sync, is_pack,
    manage::{CREDIT_CHARS, NAME_CHARS, picture_of, shown_line, use_of},
    pack_name,
};
use crate::{App, Error, Result, words::t};

/// The type of a room made for one's own emoji and stickers. (Neither the specification nor a
/// proposal had one in December 2026.)
const ROOM_TYPE: &str = "net.oele.smaltino.own_emoji";

/// Where a copy of a pack says what was in it when it was written: see [`seal`].
const SEAL: &str = "net.oele.smaltino.copy";

/// How many pictures one's own pack may have: as many as can be saved as a ZIP, or imported.
pub(super) const PICTURES_AT_MOST: usize = 1000;

/// How large one pack of the room may become, and how many pictures it may hold, so that it
/// fits an event of 64 KiB with what the server adds: as for the packs of an import.
const PACK_BYTES: usize = 56 * 1024;
const PACK_PICTURES: usize = 350;

/// How large the pack may become where it stays in the account's data, in one piece.
const ACCOUNT_BYTES: usize = 56 * 1024;

/// How often a change starts over because something was written in the old place meanwhile.
const ROUNDS: u32 = 5;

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
            let mut used: HashSet<String> = self
                .pictures
                .keys()
                .map(|name| name.to_ascii_lowercase())
                .collect();
            unique_name(clean, &mut used)
        } else {
            clean
        };
        self.pictures.insert(name, picture);
    }

    /// Puts a picture in under this name, in the place of one that has it.
    pub(super) fn put(&mut self, name: String, entry: Map<String, Value>, usage: PackUse) {
        self.pictures.insert(name, Picture { entry, usage });
    }

    /// Says whom pictures that came in are owed to, beside whom the others are.
    pub(super) fn owe(&mut self, credit: Option<&str>) {
        self.credit = owed_to_both(self.credit.as_deref(), credit);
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
    /// The packs that count: under the name that lasts, and one that another app made under
    /// the name of before alone.
    packs: BTreeMap<String, Value>,
    /// Copies that another app changed: they may hold what it added.
    changed: Vec<Value>,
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
        let (lasting, copies) = (under(PACK), under(PACK_BEFORE));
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
            packs,
            changed,
        }
    }

    fn add_to(&self, whole: &mut Whole) {
        for content in self.packs.values().chain(&self.changed) {
            whole.take(content);
        }
    }
}

/// A room of the user's own emoji, as the server has it. Where there are several, the first
/// of them in this order is the one that counts, on every device: one that can go on before one
/// that was replaced by another (an upgraded room) or that the user may not write in, then the one made first, by the time
/// the server gave it, and of two made at the same moment the one with the lowest ID.
#[derive(Debug)]
struct Held {
    closed: bool,
    made: MilliSecondsSinceUnixEpoch,
    room: OwnedRoomId,
    shelf: Shelf,
}

impl Held {
    fn order(&self) -> (bool, MilliSecondsSinceUnixEpoch, &RoomId) {
        (self.closed, self.made, &self.room)
    }

    /// The room with this state, unless the server knows better than this device: that `me` is
    /// no longer in it, or no longer alone.
    fn read(room: &RoomId, state: &[Raw<AnyStateEvent>], me: &UserId) -> Option<Self> {
        let (mut made, mut replaced, mut joined) = (None, false, false);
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
        joined.then_some(())?;
        // (A server that upgrades a room may leave its maker without the right to change it.)
        let may_write = rules.is_none_or(|rules| {
            RoomPowerLevels::new(levels, &rules.authorization, [me.to_owned()])
                .user_can_send_state(me, StateEventType::from(PACK))
        });
        Some(Self {
            closed: replaced || !may_write,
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
struct Places {
    /// The room that counts.
    chosen: Option<Held>,
    others: Vec<Held>,
    /// The account's data, under the old name.
    old: Option<Value>,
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

/// How far a change came once it was kept.
enum Tidied {
    /// All of it is where it belongs.
    Done,
    /// Something was added elsewhere meanwhile, which is to be taken along now: in the old
    /// place, or in a room that has been left (this).
    More(Whole),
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
        Ok(self.0.send(request).await?.room_state)
    }

    /// What the account keeps under a name, as the server has it.
    async fn kept_there(&self, kind: &str) -> Result<Option<Value>> {
        let kept = self
            .0
            .account()
            .fetch_account_data(GlobalAccountDataEventType::from(kind))
            .await?;
        Ok(kept.and_then(|raw| serde_json::from_str(raw.json().get()).ok()))
    }

    async fn keep_there(&self, kind: &str, content: &Value) -> Result<()> {
        let raw = Raw::from_json_string(content.to_string()).map_err(|_| Error::NoSuchPack)?;
        self.0
            .account()
            .set_account_data_raw(GlobalAccountDataEventType::from(kind), raw)
            .await?;
        Ok(())
    }

    /// All there is, asked of the server.
    async fn read(&self) -> Result<Places> {
        let me = self.0.user_id().ok_or(Error::NotSignedIn)?;
        let old = self.kept_there(OWN_BEFORE).await?;
        let mut rooms: Vec<OwnedRoomId> = self
            .rooms()
            .iter()
            .map(|room| room.room_id().to_owned())
            .collect();
        // One that another device made may not have come here by sync yet, as on a device that
        // was signed in a moment ago.
        let on = self.kept_there(EVERYWHERE).await?;
        let on = on.as_ref().and_then(|on| on.get("rooms")?.as_object());
        rooms.extend(
            on.into_iter()
                .flat_map(Map::keys)
                .filter_map(|id| RoomId::parse(id).ok())
                .filter(|id| self.0.get_room(id).is_none()),
        );
        let mut held = Vec::new();
        for room in rooms {
            match self.state(&room).await {
                Ok(state) => held.extend(Held::read(&room, &state, me)),
                // Left on another device a moment ago.
                Err(e) if is_refused(&e) => {}
                Err(e) => return Err(e),
            }
        }
        held.sort_by(|a, b| a.order().cmp(&b.order()));
        let mut held = held.into_iter().peekable();
        let chosen = held.next_if(|first| !first.closed);
        Ok(Places {
            chosen,
            others: held.collect(),
            old,
        })
    }

    /// Makes the room, with everything in it. None where that is not possible: a server may
    /// refuse an account rooms of its own, which is no failure of what the user asked.
    async fn make(&self, laid: &Laid) -> Option<OwnedRoomId> {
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
            request.initial_state.push(state(PACK, key, content).ok()?);
            request
                .initial_state
                .push(state(PACK_BEFORE, key, &copy_of(content)).ok()?);
        }
        // Asked once: an answer that got lost may have made the room all the same, and a second
        // one would only have to be put together with it.
        let once = RequestConfig::new().disable_retry();
        match self.0.send(request).with_request_config(once).await {
            Ok(made) => Some(made.room_id),
            Err(e) => {
                tracing::info!("no room for the user's own emoji, which stay as they are: {e}");
                None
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
        self.0.send(request).await?;
        Ok(())
    }

    /// Writes the packs of the room as they are to be, then their copies.
    async fn write_all(&self, held: &Held, laid: &Laid) -> Result<()> {
        for (key, content) in &laid.writes {
            self.write(&held.room, PACK, key, content).await?;
        }
        // One that another app made under the name of before alone gets the name that lasts.
        for (key, content) in &laid.packs {
            if !held.shelf.lasting.contains_key(key) && !laid.writes.iter().any(|(k, _)| k == key) {
                self.write(&held.room, PACK, key, content).await?;
            }
        }
        // (The user's change is made by now: a copy that is not written comes with the next.)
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
        Ok(())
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
    async fn keep(&self, there: &Places, whole: &Whole, may_make: bool) -> Result<Tidied> {
        let none = BTreeMap::new();
        let laid = whole.lay_out(
            there
                .chosen
                .as_ref()
                .map_or(&none, |held| &held.shelf.packs),
        );
        let room = match &there.chosen {
            Some(held) => {
                self.write_all(held, &laid).await?;
                Some(held.room.clone())
            }
            None if whole.is_empty() || !may_make => None,
            None => self.make(&laid).await,
        };
        if room.is_none() {
            self.keep_with_account(there.old.as_ref(), whole).await?;
        }
        match self.put_away(there, whole, room.as_deref(), &laid).await {
            Ok(tidied) => Ok(tidied),
            Err(e) => {
                tracing::warn!("the user's own emoji are kept, but not yet in one place: {e}");
                Ok(Tidied::Halted(Some(e)))
            }
        }
    }

    /// Has `whole` read back from where it was kept, and then switches the room on, empties
    /// the account's data and leaves the other rooms, in this order.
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

        let filled: Vec<&str> = laid
            .packs
            .iter()
            .filter(|(_, content)| pictures_in(content).next().is_some())
            .map(|(key, _)| key.as_str())
            .collect();
        self.switch_on(room.map(|room| (room, &*filled)), &there.others)
            .await?;

        if let (Some(old), Some(_)) = (old, room) {
            // Written meanwhile, by an older version on another device: once more, with that.
            if self.kept_there(OWN_BEFORE).await?.as_ref() != Some(old) {
                return Ok(Tidied::More(Whole::default()));
            }
            self.keep_there(OWN_BEFORE, &emptied(old)).await?;
        }

        // Once a room is left nothing can be added to it, but its state can still be read: so
        // nothing that another device put in it at the last moment is lost.
        let mut late = Whole::default();
        for held in &there.others {
            let request = leave_room::v3::Request::new(held.room.clone());
            self.0.send(request).await?;
            Shelf::read(&self.state(&held.room).await?).add_to(&mut late);
        }
        if late.pictures.values().all(|picture| {
            let known = |held: &Picture| held.url() == picture.url();
            whole.pictures.values().any(known) || there.whole().pictures.values().any(known)
        }) {
            Ok(Tidied::Done)
        } else {
            Ok(Tidied::More(late))
        }
    }

    /// Has the packs of the room with the user in every room, under both names, and no longer
    /// those of `others`, nor of rooms for one's own emoji that were left.
    async fn switch_on(&self, room: Option<(&RoomId, &[&str])>, others: &[Held]) -> Result<()> {
        let mut gone: Vec<OwnedRoomId> = others.iter().map(|held| held.room.clone()).collect();
        gone.extend(
            self.0
                .rooms()
                .iter()
                .filter(|room| room.state() != RoomState::Joined && hidden(room))
                .map(|room| room.room_id().to_owned()),
        );
        for kind in [EVERYWHERE, EVERYWHERE_BEFORE] {
            // What this device has of it says whether there is anything to change; the change is
            // made to what the server has, which another device may have written since.
            let here = Packs(self.0).kept(kind).await;
            if switched(here, room, &gone).is_none() {
                continue;
            }
            if let Some(content) = switched(self.kept_there(kind).await?, room, &gone) {
                self.keep_there(kind, &content).await?;
            }
        }
        Ok(())
    }
}

/// The list of packs for every room, with these packs of `room` in it and nothing of the
/// rooms that are `gone`; none where it says so already, or is no such list.
fn switched(
    list: Option<Value>,
    room: Option<(&RoomId, &[&str])>,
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
    if let Some((room, keys)) = room
        && !keys.is_empty()
    {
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

/// Whether the server refused what was asked, as it does for a room that was left.
fn is_refused(error: &Error) -> bool {
    matches!(error, Error::Http(e)
        if e.as_client_api_error().is_some_and(|api| matches!(api.status_code.as_u16(), 403 | 404)))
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
        Ok(Own(self.0).read().await?.as_one())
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
        let mut whole = there.whole();
        let before = whole.clone();
        change(&mut whole)?;
        let changed = whole.clone();
        let is_as_changed = |name: &String, picture: &Picture| {
            let after = changed.pictures.get(name);
            after.is_some_and(|after| after.url() == picture.url())
        };
        // What the user took out, or put another in the place of.
        let taken_out: HashSet<String> = before
            .pictures
            .iter()
            .filter(|(name, picture)| !is_as_changed(name, picture))
            .map(|(_, picture)| picture.url().to_owned())
            .collect();
        let mut tidied = own.keep(&there, &whole, may_make).await?;
        // The change is made. What follows takes along what was added elsewhere meanwhile, and
        // where that fails, the next change does it.
        for _ in 1..ROUNDS {
            let Tidied::More(late) = tidied else { break };
            tidied = match own.read().await {
                Ok(now) => {
                    there = now;
                    whole = there.whole();
                    for (name, picture) in late.pictures {
                        whole.add(&name, picture);
                    }
                    // (The other places still have it.)
                    whole.pictures.retain(|name, picture| {
                        !taken_out.contains(picture.url()) || is_as_changed(name, picture)
                    });
                    match own.keep(&there, &whole, may_make).await {
                        Ok(tidied) => tidied,
                        Err(e) => Tidied::Halted(Some(e)),
                    }
                }
                Err(e) => Tidied::Halted(Some(e)),
            };
        }
        // A picture taken out that another place still has is not gone: it would be shown again.
        match tidied {
            Tidied::Halted(reason) if there.elsewhere(&taken_out) => {
                return Err(reason.unwrap_or(Error::NoAnswer));
            }
            Tidied::More(_) if there.elsewhere(&taken_out) => return Err(Error::NoAnswer),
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
    use std::collections::BTreeMap;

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
        Held, PACK_BYTES, PACK_PICTURES, PICTURES_AT_MOST, Places, ROOM_TYPE, SEAL, Shelf, Whole,
        copy_of, emptied, hidden, switched, take_old,
    };
    use crate::stickers::{EMOTICON, PACK, PACK_BEFORE, PackUse, Packs, STICKER, tests::signed_in};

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
            chosen: None,
            others: Vec::new(),
            old: Some(old.clone()),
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
        let on = switched(Some(list), Some((mine, &["emoji", "stickers"])), &gone).unwrap();
        assert_eq!(
            on,
            json!({"rooms": {"!kiln:example.org": {"": {}}, "!mine:example.org": {"emoji": {}, "stickers": {}}}})
        );
        assert_eq!(switched(Some(on), Some((mine, &["emoji"])), &gone), None);
        assert_eq!(switched(None, None, &gone), None);
        assert_eq!(
            switched(None, Some((mine, &["emoji"])), &[]).unwrap(),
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
