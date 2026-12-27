//! Packs of pictures to send as stickers, or to write as emoji of one's own (custom emoji,
//! `:name:` in a message): those of the room being written in, those of the space it belongs
//! to, and those of other rooms that the user has switched on for everywhere. A pack, or a
//! picture in one, says which of the two it is for (`usage`); one that says nothing is for
//! both.
//!
//! A pack is a state event of a room (`m.room.image_pack`), with any state key; which
//! rooms' packs go with the user everywhere is kept with their account
//! (`m.image_pack.rooms`). Both had other names before they were part of Matrix proper
//! (`im.ponies.room_emotes`, `im.ponies.emote_rooms`); packs made by other clients still carry
//! those, so they are read too. What is written here is written under the names that last.
//!
//! The user's own pack is one of these too, in a room of their own (`stickers/own.rs`).

use std::{collections::BTreeMap, time::Duration};

use futures_util::future::{join_all, join3};
use matrix_sdk::ruma::{
    OwnedMxcUri, OwnedRoomId, OwnedUserId, RoomId, UInt, UserId,
    api::{
        client::state::{get_state_event_for_key, get_state_events},
        error::ErrorKind,
    },
    events::{
        AnyMessageLikeEventContent, AnyStateEvent, GlobalAccountDataEventType, StateEventType,
        room::{
            ImageInfo, MediaSource,
            create::RoomCreateEventContent,
            power_levels::{RoomPowerLevels, RoomPowerLevelsEventContent, RoomPowerLevelsSource},
        },
        sticker::StickerEventContent,
    },
    serde::Raw,
};
use matrix_sdk::{
    Room, deserialized_responses::RawAnySyncOrStrippedState, sleep::sleep, timeout::timeout,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::{App, Error, Result, timeline::TimelineHandle, words::t};

mod brought;
mod by_hand;
mod emoji_zip;
mod linked;
mod manage;
mod mastodon;
mod own;
mod picture;
#[cfg(test)]
mod picture_samples;
mod signal;
mod spaces;
pub use brought::{Bringing, Brought};
pub use by_hand::{NotTaken, PictureForMessage, picture_for_message};
pub(crate) use emoji_zip::Looked;
pub use emoji_zip::{EmojiFile, EmojiZipImage, EmojiZipPreview};
pub use linked::LinkedPacks;
use manage::{CREDIT_CHARS, NAME_CHARS, is_pack, picture_of, shown_line, use_of};
pub use manage::{HeldPacks, PackDetails};
pub use mastodon::{ServerEmoji, ServerEmojiGroup, ServerEmojiList};
pub(crate) use own::hidden;
use picture::Picture;
pub use signal::{SignalPack, SignalSticker};

/// How long the server is given for the packs that are asked of it where a message waits for
/// them, or the picker: after that, what sync has brought does. (Not where it is asked what the
/// user may do, or for an import: those wait for the answer.)
const ASKED_WITHIN: Duration = Duration::from_secs(5);

/// How long it is given there: the whole state of a large room takes a slow server that long.
const WAITED_FOR: Duration = Duration::from_secs(60);

const PACK: &str = "m.room.image_pack";
const PACK_BEFORE: &str = "im.ponies.room_emotes";
const EVERYWHERE: &str = "m.image_pack.rooms";
const EVERYWHERE_BEFORE: &str = "im.ponies.emote_rooms";
const OWN_BEFORE: &str = "im.ponies.user_emotes";

/// How often, and how far apart, a change to what the account keeps is looked for in
/// what sync has brought: ten seconds in all. (Five were too few on lab asaroton with the
/// whole lab program beside it: the change came back 5.7 s after it was kept, and
/// `a_pack_of_stickers_is_filled_used_and_taken_along` found the pack not yet taken along,
/// 2026-12-19.)
const KEPT_CHECKS: u32 = 100;
const KEPT_CHECK_INTERVAL: Duration = Duration::from_millis(100);

/// How long the name of a picture in a pack may be, in bytes.
const NAME_AT_MOST: usize = 100;

/// One picture of a pack.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackImage {
    /// Its name in the pack: letters, digits, `-` and `_`.
    pub name: String,
    /// `mxc://` URI.
    pub url: String,
    /// What it shows, in words, for those who cannot see it; its name if nobody said.
    pub body: String,
    pub mime: Option<String>,
    /// In pixels, if the pack says so.
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// In bytes, if the pack says so.
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub size: Option<u64>,
}

/// A pack of pictures that can be sent as stickers.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ImagePack {
    /// The room that holds the pack; none for a pack kept with the account itself.
    pub room_id: Option<String>,
    /// Which of the room's packs it is. Not a name to show.
    pub key: String,
    /// The name to show: the pack's own, or else its room's.
    pub name: String,
    /// Whether the user has it in every room, not only in the room that holds it.
    pub everywhere: bool,
    /// Whether the user may add pictures to it and take them out.
    pub may_change: bool,
    /// Whom its pictures are owed to, if the pack says.
    pub attribution: Option<String>,
    /// What the pack as a whole says it is for.
    pub usage: PackUse,
    /// The pack's own picture, if it has one: an `mxc://` URI.
    pub picture: Option<String>,
    /// The name of the space it is offered through, where that is why it is here: the room
    /// belongs to that space, and the user does not have the pack in every room.
    pub space: Option<String>,
    pub images: Vec<PackImage>,
}

/// A ZIP creates a new pack. A single picture needs a suitable pack to add to.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct EmojiPermissions {
    pub may_import: bool,
    pub pack_key: Option<String>,
}

/// What a picture of a pack is for, as a pack says it.
pub(crate) const STICKER: &str = "sticker";
pub(crate) const EMOTICON: &str = "emoticon";
/// Asked for with no use in mind: every picture, whatever it is for (`room_packs`).
const ANY: &str = "";

/// What a picture put into a pack is to be: an emoji of one's own, a sticker, or both.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PackUse {
    Both,
    Emoji,
    Sticker,
}

impl PackUse {
    /// What a picture says of it in its pack: nothing for both, as MSC2545 has it.
    fn written(self) -> Option<Value> {
        match self {
            Self::Both => None,
            Self::Emoji => Some(json!([EMOTICON])),
            Self::Sticker => Some(json!([STICKER])),
        }
    }
}

/// Whether a pack, or a picture in one, is meant for `usage`: it is unless it says that it
/// is for something else only.
fn meant_for(said: Option<&Value>, usage: &str) -> bool {
    if usage == ANY {
        return true;
    }
    match said.and_then(Value::as_array) {
        Some(uses) if !uses.is_empty() => uses.iter().any(|u| u.as_str() == Some(usage)),
        _ => true,
    }
}

/// What the content of a pack says of the pack, and its pictures for one use.
struct Read {
    name: Option<String>,
    attribution: Option<String>,
    usage: PackUse,
    picture: Option<String>,
    images: Vec<PackImage>,
    /// Whether the pack holds pictures at all, for this use or another.
    filled: bool,
}

impl Read {
    /// As the apps are given it: under its own name, or else the one `or_named` makes.
    fn into_pack(
        self,
        room: Option<&RoomId>,
        key: &str,
        or_named: impl FnOnce() -> String,
        everywhere: bool,
        may_change: bool,
    ) -> ImagePack {
        ImagePack {
            room_id: room.map(ToString::to_string),
            key: key.to_owned(),
            name: self.name.unwrap_or_else(or_named),
            everywhere,
            may_change,
            attribution: self.attribution,
            usage: self.usage,
            picture: self.picture,
            space: None,
            images: self.images,
        }
    }
}

/// The pictures for `usage` in the content of a pack, by name, and what the pack says of
/// itself; nothing where the content is no pack, or one for another use only.
fn read_pack(content: &Value, usage: &str) -> Option<Read> {
    let pack = content.get("pack");
    if !is_pack(content) || !meant_for(pack.and_then(|p| p.get("usage")), usage) {
        return None;
    }
    let all = content.get("images").and_then(Value::as_object);
    let images = all
        .into_iter()
        .flatten()
        .filter(|(_, image)| meant_for(image.get("usage"), usage))
        .filter_map(|(name, image)| {
            let url = image.get("url")?.as_str()?;
            url.starts_with("mxc://").then_some(())?;
            let info = image.get("info");
            let number = |key: &str| info.and_then(|i| i.get(key)).and_then(Value::as_u64);
            Some(PackImage {
                name: name.clone(),
                url: url.to_owned(),
                body: image
                    .get("body")
                    .and_then(Value::as_str)
                    .filter(|body| !body.trim().is_empty())
                    .unwrap_or(name)
                    .to_owned(),
                mime: info
                    .and_then(|i| i.get("mimetype"))
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                width: number("w").and_then(|w| u32::try_from(w).ok()),
                height: number("h").and_then(|h| u32::try_from(h).ok()),
                size: number("size"),
            })
        })
        .collect();
    let said = |key: &str, chars| {
        let written = pack.and_then(|p| p.get(key)).and_then(Value::as_str)?;
        shown_line(written, chars)
    };
    Some(Read {
        name: said("display_name", NAME_CHARS),
        attribution: said("attribution", CREDIT_CHARS),
        usage: use_of(pack),
        picture: picture_of(pack),
        images,
        filled: all.is_some_and(|all| !all.is_empty()),
    })
}

/// The rooms and packs named in what the account keeps for everywhere.
fn read_everywhere(content: &Value) -> Vec<(String, String)> {
    content
        .get("rooms")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .flat_map(|(room, packs)| {
            packs
                .as_object()
                .into_iter()
                .flatten()
                .map(move |(key, _)| (room.clone(), key.clone()))
        })
        .collect()
}

/// A name for a picture in a pack, made of what the user called it: what a name may not
/// hold becomes `_`.
fn pack_name(wanted: &str) -> Result<String> {
    let mut name: String = wanted
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    name.truncate(NAME_AT_MOST);
    if name.chars().all(|c| c == '_') {
        return Err(Error::StickerNeedsAName);
    }
    Ok(name)
}

/// A newly created room can be opened before sync has delivered its creator and
/// power levels. Use the same state snapshot for the permission and the packs.
/// An unreadable snapshot is distinct from a decision to deny permission.
fn can_edit_packs(state: &[Raw<AnyStateEvent>], user: &UserId) -> Option<bool> {
    let mut created = None;
    let mut levels = RoomPowerLevelsSource::None;
    for event in state {
        match event.get_field::<String>("type").ok().flatten().as_deref() {
            Some("m.room.create") => {
                let sender = event.get_field::<OwnedUserId>("sender").ok()??;
                let content = event
                    .get_field::<RoomCreateEventContent>("content")
                    .ok()??;
                created = Some((sender, content));
            }
            Some("m.room.power_levels") => {
                let content = event
                    .get_field::<RoomPowerLevelsEventContent>("content")
                    .ok()??;
                levels = content.into();
            }
            _ => {}
        }
    }
    let (sender, content) = created?;
    let rules = content.room_version.rules()?;
    let mut creators = vec![sender];
    if rules.authorization.explicitly_privilege_room_creators {
        creators.extend(content.additional_creators);
    }
    Some(
        RoomPowerLevels::new(levels, &rules.authorization, creators)
            .user_can_send_state(user, StateEventType::from(PACK)),
    )
}

/// Whether the server answered, if only to refuse: not where it cannot be reached.
fn is_answer(error: &Error) -> bool {
    matches!(error, Error::Http(e) if e.as_client_api_error().is_some())
}

/// Whether the server refused what was asked, as it does for a room that was left.
fn is_refused(error: &Error) -> bool {
    matches!(error, Error::Http(e)
        if e.as_client_api_error().is_some_and(|api| matches!(api.status_code.as_u16(), 403 | 404)))
}

/// The packs a room holds itself, by key, as sync brought them: under the name that lasts.
async fn from_sync(room: &Room) -> BTreeMap<String, Value> {
    let state: Vec<_> = room
        .get_state_events(StateEventType::from(PACK))
        .await
        .unwrap_or_default()
        .into_iter()
        .filter_map(|event| match event {
            RawAnySyncOrStrippedState::Sync(event) => Some(event),
            RawAnySyncOrStrippedState::Stripped(_) => None,
        })
        .collect();
    packs_among(&state)
}

/// The packs among the state of a room, by key. Under both names the same key is one pack,
/// and the name that lasts wins, also where that says the pack was deleted.
fn packs_among<T>(state: &[Raw<T>]) -> BTreeMap<String, Value> {
    let mut packs: BTreeMap<String, Value> = BTreeMap::new();
    for event in state {
        // In a large room most of the response is membership. Only turn the
        // contents of actual pack events into trees of JSON values.
        let Ok(Some(kind)) = event.get_field::<String>("type") else {
            continue;
        };
        if !matches!(kind.as_str(), PACK | PACK_BEFORE) {
            continue;
        }
        if let (Ok(Some(key)), Ok(Some(content))) = (
            event.get_field::<String>("state_key"),
            event.get_field::<Value>("content"),
        ) {
            if kind == PACK {
                packs.insert(key, content);
            } else {
                packs.entry(key).or_insert(content);
            }
        }
    }
    packs.retain(|_, content| is_pack(content));
    packs
}

/// Reads the packs, with the client of the account.
pub(crate) struct Packs<'a>(pub(crate) &'a matrix_sdk::Client);

impl Packs<'_> {
    /// What the account keeps under a name, as far as this device has it.
    pub(crate) async fn kept(&self, event_type: &str) -> Option<Value> {
        let raw = self
            .0
            .account()
            .account_data_raw(GlobalAccountDataEventType::from(event_type))
            .await
            .ok()??;
        serde_json::from_str(raw.json().get()).ok()
    }

    /// Every pack that this device has from sync, as it is written: those of all the rooms the
    /// user is in, and the one kept with the account.
    pub(crate) async fn all_here(&self) -> Vec<Value> {
        let mut all = Vec::from_iter(self.kept(OWN_BEFORE).await);
        for room in self.0.joined_rooms() {
            all.extend(from_sync(&room).await.into_values());
        }
        all
    }

    /// The packs that the user has switched on for everywhere, as room and key.
    pub(crate) async fn everywhere(&self) -> Vec<(String, String)> {
        let mut all = Vec::new();
        for event_type in [EVERYWHERE, EVERYWHERE_BEFORE] {
            if let Some(content) = self.kept(event_type).await {
                for pack in read_everywhere(&content) {
                    if !all.contains(&pack) {
                        all.push(pack);
                    }
                }
            }
        }
        all
    }

    /// One pack of a room, asked of the server: under the name that lasts, or else
    /// the one from before. With the name it was found under. An error where the server did not
    /// say: a pack that could not be asked for is not taken for none, and written anew.
    pub(crate) async fn pack_of(
        &self,
        room: &RoomId,
        key: &str,
    ) -> Result<Option<(&'static str, Value)>> {
        for event_type in [PACK, PACK_BEFORE] {
            if let Some(content) = self.pack_under(room, event_type, key).await? {
                return Ok(Some((event_type, content)));
            }
        }
        Ok(None)
    }

    /// The pack under one of its two names, none where the room has nothing there.
    async fn pack_under(
        &self,
        room: &RoomId,
        event_type: &str,
        key: &str,
    ) -> Result<Option<Value>> {
        let request = get_state_event_for_key::v3::Request::new(
            room.to_owned(),
            StateEventType::from(event_type),
            key.to_owned(),
        );
        match self.0.send(request).await {
            Ok(found) => Ok(serde_json::from_str(found.event_or_content.get()).ok()),
            Err(e) if e.client_api_error_kind() == Some(&ErrorKind::NotFound) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    /// A pack of another room that the user has in every room, with its pictures for `usage`:
    /// as the server has it, or as sync brought it where the server does not say in time.
    async fn pack_along(&self, room: &RoomId, key: &str, usage: &str) -> Option<ImagePack> {
        let content = match timeout(self.pack_of(room, key), ASKED_WITHIN).await {
            Ok(Ok(found)) => found?.1,
            // The user is no longer in the room.
            Ok(Err(e)) if is_refused(&e) => return None,
            Ok(Err(_)) | Err(_) => from_sync(&self.0.get_room(room)?).await.remove(key)?,
        };
        let read = read_pack(&content, usage).filter(|read| !read.images.is_empty())?;
        let may_change = self.may_change_packs(room).await;
        let named = || self.room_name(room);
        Some(ImagePack {
            attribution: None,
            ..read.into_pack(Some(room), key, named, true, may_change)
        })
    }

    /// Whether the user may change the packs of a room.
    pub(crate) async fn may_change_packs(&self, room: &RoomId) -> bool {
        let Some(room) = self.0.get_room(room) else {
            return false;
        };
        room.power_levels_or_default()
            .await
            .user_can_send_state(room.own_user_id(), StateEventType::from(PACK))
    }

    /// The name a room goes by, for a pack that has none of its own.
    fn room_name(&self, room: &RoomId) -> String {
        self.0
            .get_room(room)
            .and_then(|room| room.cached_display_name())
            .map_or_else(|| "Stickers".to_owned(), |name| name.to_string())
    }

    /// The packs of pictures for `usage` in a room: first the user's own (`own.rs`),
    /// then, in the order Matrix has for them, those that the user has switched on for
    /// everywhere, those of the room itself, and those of the space it belongs to
    /// (`spaces.rs`); each once, where it comes first. Packs without a picture for it are left out, except, for
    /// stickers, those of the room where the user may add to them: any that is still empty,
    /// and its first pack, which is there even before it has been made. Asked of the server each time: packs are not part of
    /// what sync brings.
    pub(crate) async fn of_room(&self, room_id: &str, usage: &str) -> Result<Vec<ImagePack>> {
        let packs = self.with_permissions(room_id, usage, ASKED_WITHIN);
        Ok(packs.await?.0)
    }

    async fn emoji_permissions(&self, room_id: &str) -> Result<EmojiPermissions> {
        // Only the current room determines what can be added. Opening the form
        // must not wait for each pack the user has brought from other rooms.
        let here = <&RoomId>::try_from(room_id)?;
        let (packs, permission) = self.local_packs(here, STICKER, &[], WAITED_FOR).await?;
        let may_import = permission.ok_or(Error::CannotAddEmoji)?;
        // An emoji-only default pack is not a target for stickers. (One that was deleted
        // or redacted is: adding to it makes it again.)
        // Its absence from the picker says nothing about creating a new pack.
        let pack_key = packs
            .into_iter()
            .find(|pack| pack.may_change)
            .map(|pack| pack.key);
        Ok(EmojiPermissions {
            may_import,
            pack_key,
        })
    }

    /// The packs of the room itself, and whether the user may change them: as the server says
    /// `within` this time, and otherwise as sync has it. The whole state of a large room can
    /// take longer than a picker waits; what the user may do does not change by that.
    async fn local_packs(
        &self,
        here: &RoomId,
        usage: &str,
        everywhere: &[(String, String)],
        within: Duration,
    ) -> Result<(Vec<ImagePack>, Option<bool>)> {
        let (own, permission) = match timeout(self.held(here), within).await {
            Ok(Ok(held)) => held,
            Ok(Err(e)) if is_answer(&e) => return Err(e),
            // Without a connection too: one's own pack does not wait for it.
            Ok(Err(_)) | Err(_) => match self.0.get_room(here) {
                Some(room) => (
                    from_sync(&room).await,
                    Some(self.may_change_packs(here).await),
                ),
                None => (BTreeMap::new(), None),
            },
        };
        let may_change = permission.unwrap_or(false);
        let mut packs = Vec::new();
        // Only stickers are added to a pack from here.
        let may_add = may_change && usage == STICKER;
        for (key, content) in &own {
            if let Some(read) = read_pack(content, usage)
                && (!read.images.is_empty() || (may_add && (key.is_empty() || !read.filled)))
            {
                let along = everywhere
                    .iter()
                    .any(|(room, k)| room == here.as_str() && k == key);
                let named = || self.room_name(here);
                packs.push(ImagePack {
                    attribution: None,
                    ..read.into_pack(Some(here), key, named, along, may_change)
                });
            }
        }

        // Where there is no pack yet and the user may make one, an empty one stands for
        // it: adding a picture to it makes it.
        if may_add && !own.contains_key("") {
            packs.insert(
                0,
                ImagePack {
                    room_id: Some(here.to_string()),
                    key: String::new(),
                    name: self.room_name(here),
                    everywhere: false,
                    may_change,
                    attribution: None,
                    usage: PackUse::Both,
                    picture: None,
                    space: None,
                    images: Vec::new(),
                },
            );
        }

        Ok((packs, permission))
    }

    /// The packs offered in a room ([`Packs::of_room`]), and whether the user may change the
    /// room's own; the server has `within` this time for the room's whole state.
    async fn with_permissions(
        &self,
        room_id: &str,
        usage: &str,
        within: Duration,
    ) -> Result<(Vec<ImagePack>, bool)> {
        let here = <&RoomId>::try_from(room_id)?;
        let everywhere = self.everywhere().await;
        // The room of the user's own emoji holds the own pack alone, which comes first.
        let own = |room: &RoomId| self.0.get_room(room).is_some_and(|room| hidden(&room));
        // All that is asked is asked at once: whoever waits, waits for the slowest answer.
        let along = everywhere.iter().map(async |(room, key)| {
            let room = <&RoomId>::try_from(room.as_str()).ok()?;
            if room == here || own(room) {
                return None;
            }
            self.pack_along(room, key, usage).await
        });
        let (local, of_spaces, along) = join3(
            self.local_packs(here, usage, &everywhere, within),
            self.of_spaces(here, usage, &everywhere),
            join_all(along),
        )
        .await;
        let (mut local, permission) = local?;
        if own(here) {
            local.clear();
        }
        let mut packs = Vec::new();
        for ((room, key), along) in everywhere.iter().zip(along) {
            if room == here.as_str()
                && let Some(at) = local.iter().position(|pack| pack.key == *key)
            {
                packs.push(local.remove(at));
            }
            packs.extend(along);
        }

        packs.extend(local);
        packs.extend(of_spaces);

        let mine = self.own_pack(usage).await;
        if usage == STICKER || !mine.images.is_empty() {
            packs.insert(0, mine);
        }
        Ok((packs, permission.unwrap_or(false)))
    }

    /// The packs a room holds itself, by key: its whole state is asked for, since any key
    /// may hold a pack.
    async fn held(&self, room: &RoomId) -> Result<(BTreeMap<String, Value>, Option<bool>)> {
        let state = self
            .0
            .send(get_state_events::v3::Request::new(room.to_owned()))
            .await?;
        let own = packs_among(&state.room_state);
        let may_change = self
            .0
            .user_id()
            .and_then(|user| can_edit_packs(&state.room_state, user));
        Ok((own, may_change))
    }

    /// The packs the room itself holds, each with all its pictures, emoji and stickers
    /// alike: what its info lists, as Element X has the room's packs there. Packs without a
    /// picture are there only for those who may change them. Asked of the server each time,
    /// as `of_room`.
    pub(crate) async fn held_by(&self, room_id: &str) -> Result<HeldPacks> {
        let here = <&RoomId>::try_from(room_id)?.to_owned();
        let everywhere = self.everywhere().await;
        // (Of a room that was left, the server gives the state as it was then.)
        let known = self
            .0
            .get_room(&here)
            .filter(|room| room.state() == matrix_sdk::RoomState::Joined);
        let joined = known.is_some();
        let (own, permission) = match known.filter(|room| room.is_space()) {
            Some(space) => self.held_by_space(space).await?,
            None => self.held(&here).await?,
        };
        let may_change = joined && permission.unwrap_or(false);
        let packs = own
            .iter()
            .filter_map(|(key, content)| {
                let read = read_pack(content, ANY)?;
                if read.images.is_empty() && !may_change {
                    return None;
                }
                let along = everywhere
                    .iter()
                    .any(|(r, k)| r == here.as_str() && k == key);
                let named = || self.room_name(&here);
                Some(read.into_pack(Some(&here), key, named, along, may_change))
            })
            .collect();
        Ok(HeldPacks { may_change, packs })
    }

    /// The user's own pack (`own.rs`): always there, and first among the packs, so that there
    /// is somewhere to put a sticker in any room.
    async fn own_pack(&self, usage: &str) -> ImagePack {
        let read = read_pack(&self.own().await.as_one(), usage);
        let named = || {
            if usage == STICKER {
                t("My stickers")
            } else {
                t("My emoji")
            }
        };
        read.unwrap_or_else(|| Read {
            name: None,
            attribution: None,
            usage: PackUse::Both,
            picture: None,
            images: Vec::new(),
            filled: false,
        })
        .into_pack(None, "", named, true, true)
    }
}

/// Pack state comes from other people. In particular, the SDK resolves its
/// own send-queue URLs to *this device's* outgoing attachments.
fn pack_image_uri(image: &Value) -> Result<OwnedMxcUri> {
    let url = image
        .get("url")
        .and_then(Value::as_str)
        .ok_or(Error::BadMediaSource)?;
    uploaded_image(url)
}

fn uploaded_image(url: &str) -> Result<OwnedMxcUri> {
    let uri = OwnedMxcUri::from(url);
    if !uri.is_valid() || uri.server_name().is_ok_and(|s| s == "send-queue.localhost") {
        return Err(Error::BadMediaSource);
    }
    Ok(uri)
}

/// MSC4027 puts the optional name beside `m.relates_to`. The picker supplies
/// the name it showed, since one image can have different names in different
/// packs. Keep the MXC key even if a foreign name cannot be sent verbatim.
pub(crate) fn reaction_content(url: &str, name: &str) -> Result<Option<Map<String, Value>>> {
    uploaded_image(url)?;
    // The 100-byte limit includes both colons. Don't send a truncated alias.
    if name.len() > 98 || !pack_name(name).is_ok_and(|clean| clean == name) {
        return Ok(None);
    }
    let mut extra = Map::new();
    extra.insert(
        "com.beeper.reaction.shortcode".into(),
        Value::String(format!(":{name}:")),
    );
    Ok(Some(extra))
}

impl App {
    fn packs(&self) -> Packs<'_> {
        Packs(&self.client)
    }

    /// The packs of pictures that can be sent as stickers in a room: see [`Packs::of_room`].
    pub async fn image_packs(&self, room_id: &str) -> Result<Vec<ImagePack>> {
        let packs = self.packs().of_room(room_id, STICKER).await?;
        Ok(self.of_open_spaces(packs))
    }

    /// The packs of emoji of one's own (custom emoji) that can be written in a room, as
    /// `:name:`, or reacted with: see [`Packs::of_room`].
    pub async fn emoticon_packs(&self, room_id: &str) -> Result<Vec<ImagePack>> {
        let packs = self.packs().of_room(room_id, EMOTICON).await?;
        Ok(self.of_open_spaces(packs))
    }

    /// The packs a room holds itself, with all their pictures, for its info, and whether
    /// the user may change them: see [`Packs::held_by`].
    pub async fn room_packs(&self, room_id: &str) -> Result<HeldPacks> {
        let mut held = self.packs().held_by(room_id).await?;
        // (Nothing is changed while parental control holds: `room_to_change_packs`.)
        if self.parental.check().is_err() {
            held.may_change = false;
            held.packs.retain(|pack| !pack.images.is_empty());
        }
        Ok(held)
    }

    fn check_pack_export(&self, room: Option<&matrix_sdk::Room>) -> Result<()> {
        self.parental.check()?;
        if self.session_ended()
            || matches!(self.account_state(), crate::AccountState::Locked { .. })
        {
            return Err(Error::NotSignedIn);
        }
        if let Some(room) = room {
            self.parental.check_room(room)?;
            if room.state() != matrix_sdk::RoomState::Joined {
                return Err(Error::NotInRoom);
            }
        }
        Ok(())
    }

    /// The original pictures of one pack, including stickers, for saving outside the app.
    /// No room and an empty key select the user's own pack, all of it. Room members need no edit
    /// rights.
    pub async fn export_emoji_zip(&self, room_id: Option<&str>, key: &str) -> Result<Vec<u8>> {
        let room = room_id.map(|id| self.room(id)).transpose()?;
        self.check_pack_export(room.as_ref())?;
        let content = if let Some(room) = &room {
            if !self.joined_on_server(room.room_id()).await {
                return Err(Error::NotInRoom);
            }
            self.packs()
                .held(room.room_id())
                .await?
                .0
                .remove(key)
                .ok_or(Error::NoSuchPack)?
        } else {
            if !key.is_empty() {
                return Err(Error::NoSuchPack);
            }
            // It may have changed since the last sync.
            self.packs().own_there().await?.ok_or(Error::NoSuchPack)?
        };

        // Validate every source before downloading the first. A bad picture must
        // fail the whole export instead of silently disappearing from the archive.
        let images = content
            .get("images")
            .and_then(Value::as_object)
            .ok_or(Error::NoSuchPack)?;
        let mut archive = emoji_zip::Export::new(images.len())?;
        let sources = images
            .iter()
            .map(|(name, image)| Ok((name, pack_image_uri(image)?)))
            .collect::<Result<Vec<_>>>()?;
        for (name, uri) in sources {
            self.check_pack_export(room.as_ref())?;
            let bytes = self.media_file(MediaSource::Plain(uri), false).await?;
            archive.push(name, &bytes)?;
        }
        if let Some(room) = &room
            && !self.joined_on_server(room.room_id()).await
        {
            return Err(Error::NotInRoom);
        }
        let bytes = archive.finish()?;
        self.check_pack_export(room.as_ref())?;
        Ok(bytes)
    }

    /// What the user can add for everyone in this room, from the emoji picker.
    pub async fn emoji_permissions(&self, room_id: &str) -> Result<EmojiPermissions> {
        if self.room(room_id)?.state() != matrix_sdk::RoomState::Joined {
            return Ok(EmojiPermissions::default());
        }
        self.packs().emoji_permissions(room_id).await
    }

    /// Puts pictures that are on the server already into the user's own pack, which is with
    /// them in every room (`own.rs`); `attribution` says whom they are owed to, if that is to be
    /// said. One with a name that is there already takes its place. The pack is made if there
    /// is none.
    pub async fn put_in_own_pack(
        &self,
        images: Vec<PackImage>,
        attribution: Option<&str>,
        usage: PackUse,
    ) -> Result<()> {
        self.add_to_own_pack(images, attribution, usage, false)
            .await
    }

    /// The same; with `beside`, a name that is taken gets a number: no picture that is there
    /// makes way, also not one that another device added a moment ago.
    async fn add_to_own_pack(
        &self,
        images: Vec<PackImage>,
        attribution: Option<&str>,
        usage: PackUse,
        beside: bool,
    ) -> Result<()> {
        let mut entries = Vec::with_capacity(images.len());
        for image in images {
            let mut info = Map::new();
            if let Some(mime) = &image.mime {
                info.insert("mimetype".to_owned(), json!(mime));
            }
            if let Some(size) = image.size {
                info.insert("size".to_owned(), json!(size));
            }
            if let (Some(width), Some(height)) = (image.width, image.height) {
                info.insert("w".to_owned(), json!(width));
                info.insert("h".to_owned(), json!(height));
            }
            let entry = Map::from_iter([
                ("url".to_owned(), json!(image.url)),
                ("body".to_owned(), json!(image.body)),
                ("info".to_owned(), Value::Object(info)),
            ]);
            entries.push((pack_name(&image.name)?, entry));
        }
        self.change_own(|whole| whole.put_all(entries, attribution, usage, beside))
            .await
    }

    /// Uploads a picture that the user chose for a pack, called `name`: resolves to what a pack
    /// is to hold of it, for [`App::put_in_own_pack`]. A large one is made smaller here, and what
    /// not every app can show is refused ([`Error::PictureRefused`]), in words that do not name
    /// it unless they are told its file's name ([`Error::of_file`]). Not encrypted, as nothing in
    /// a pack is.
    pub async fn upload_for_pack(&self, name: &str, bytes: Vec<u8>) -> Result<PackImage> {
        let picture = by_hand::for_pack(&bytes)?;
        Ok(PackImage {
            name: name.to_owned(),
            body: name.to_owned(),
            mime: Some(picture.mime.to_owned()),
            width: Some(picture.width),
            height: Some(picture.height),
            size: Some(picture.bytes.len() as u64),
            url: self.put_up(picture).await?,
        })
    }

    /// Uploads a picture for a pack: resolves to its `mxc://` address. (Of a file nothing else
    /// than its picture is in a [`Picture`].)
    async fn put_up(&self, Picture { mime, bytes, .. }: Picture) -> Result<String> {
        let parsed = mime.parse().map_err(|_| Error::BadMime(mime.to_owned()))?;
        let uploaded = self.client.media().upload(&parsed, bytes, None).await?;
        Ok(uploaded.content_uri.to_string())
    }

    /// Takes a picture out of the user's own pack.
    pub async fn remove_from_own_pack(&self, name: &str) -> Result<()> {
        self.change_own(|whole| {
            if whole.remove(name) {
                Ok(())
            } else {
                Err(Error::NoSuchPack)
            }
        })
        .await
    }

    /// Writes a pack of a room back, under the name it was found under.
    async fn write_pack(
        &self,
        room: &RoomId,
        event_type: &str,
        key: &str,
        content: &Value,
    ) -> Result<()> {
        let room = self.room(room.as_str())?;
        let content = Raw::<matrix_sdk::ruma::events::AnyStateEventContent>::from_json_string(
            content.to_string(),
        )
        .map_err(|_| Error::NoSuchPack)?;
        room.send_state_event_raw(event_type, key, content).await?;
        Ok(())
    }

    /// Uploads a picture and adds it to a pack of a room, under a name made of `name`,
    /// for `usage`; a picture that had that name is replaced. The room's first pack (key
    /// `""`) is made if it is not there yet. Returns the name it got. For those who may
    /// change the room; the picture is made smaller or refused as
    /// [`App::upload_for_pack`] does, and is not encrypted, as nothing in a pack is.
    pub async fn add_to_pack(
        &self,
        room_id: &str,
        key: &str,
        name: &str,
        bytes: Vec<u8>,
        usage: PackUse,
    ) -> Result<String> {
        let picture = by_hand::for_pack(&bytes)?;
        self.put_in_pack(room_id, key, name, picture, usage).await
    }

    async fn put_in_pack(
        &self,
        room_id: &str,
        key: &str,
        name: &str,
        picture: Picture,
        usage: PackUse,
    ) -> Result<String> {
        let room = <&RoomId>::try_from(room_id)?.to_owned();
        let name = pack_name(name)?;
        let (event_type, mut content) = match self.packs().pack_of(&room, key).await? {
            // (The first pack is made again where it was deleted; another is not.)
            Some(found) if key.is_empty() || is_pack(&found.1) => found,
            None if key.is_empty() => (PACK, json!({ "images": {} })),
            _ => return Err(Error::NoSuchPack),
        };
        let info = json!({
            "mimetype": picture.mime, "size": picture.bytes.len(),
            "w": picture.width, "h": picture.height,
        });
        let url = self.put_up(picture).await?;
        let whole = content.as_object_mut().ok_or(Error::NoSuchPack)?;
        let images = whole
            .entry("images")
            .or_insert_with(|| json!({}))
            .as_object_mut()
            .ok_or(Error::NoSuchPack)?;
        let mut added = json!({ "url": url, "info": info });
        if let Some(uses) = usage.written() {
            added["usage"] = uses;
        }
        images.insert(name.clone(), added);
        self.write_pack(&room, event_type, key, &content).await?;
        Ok(name)
    }

    /// Takes a picture out of a pack of a room. The picture itself stays where it was
    /// uploaded: stickers sent before still show.
    pub async fn remove_from_pack(&self, room_id: &str, key: &str, name: &str) -> Result<()> {
        let room = <&RoomId>::try_from(room_id)?.to_owned();
        let (event_type, mut content) = self
            .packs()
            .pack_of(&room, key)
            .await?
            .ok_or(Error::NoSuchPack)?;
        content
            .get_mut("images")
            .and_then(Value::as_object_mut)
            .and_then(|images| images.remove(name))
            .ok_or(Error::NoSuchPack)?;
        self.write_pack(&room, event_type, key, &content).await
    }

    /// Has a pack of a room with the user in every room, or only in its own again.
    pub async fn set_pack_everywhere(&self, room_id: &str, key: &str, on: bool) -> Result<()> {
        let room: OwnedRoomId = <&RoomId>::try_from(room_id)?.to_owned();
        let _turn = self.setting.lock().await;
        // Under the name that lasts always; under the one from before only where that
        // is kept already and says otherwise, so that the two do not disagree.
        for event_type in [EVERYWHERE, EVERYWHERE_BEFORE] {
            let kept = self.packs().kept(event_type).await;
            if kept.is_none() && event_type == EVERYWHERE_BEFORE {
                continue;
            }
            let mut content = kept.unwrap_or_else(|| json!({}));
            let Some(whole) = content.as_object_mut() else {
                continue;
            };
            let rooms = whole.entry("rooms").or_insert_with(|| json!({}));
            let Some(rooms) = rooms.as_object_mut() else {
                continue;
            };
            let has = rooms
                .get(room.as_str())
                .and_then(Value::as_object)
                .is_some_and(|packs| packs.contains_key(key));
            if has == on {
                continue;
            }
            if on {
                if let Some(packs) = rooms
                    .entry(room.to_string())
                    .or_insert_with(|| json!({}))
                    .as_object_mut()
                {
                    packs.insert(key.to_owned(), json!({}));
                }
            } else if let Some(packs) = rooms.get_mut(room.as_str()).and_then(Value::as_object_mut)
            {
                packs.remove(key);
                if packs.is_empty() {
                    rooms.remove(room.as_str());
                }
            }
            let content =
                Raw::from_json_string(content.to_string()).map_err(|_| Error::NoSuchPack)?;
            self.client
                .account()
                .set_account_data_raw(GlobalAccountDataEventType::from(event_type), content)
                .await?;
        }
        // What the account keeps comes back with sync, in its own time; until it has,
        // asking for the packs would still tell the old story.
        for _ in 0..KEPT_CHECKS {
            let has = self
                .packs()
                .everywhere()
                .await
                .iter()
                .any(|(r, k)| r == room.as_str() && k == key);
            if has == on {
                break;
            }
            sleep(KEPT_CHECK_INTERVAL).await;
        }
        Ok(())
    }
}

impl TimelineHandle {
    /// Sends a picture of a pack as a sticker.
    pub async fn send_sticker(&self, image: PackImage) -> Result<()> {
        let _turn = self.turn_to_send().await?;
        let mut info = ImageInfo::new();
        info.mimetype = image.mime;
        info.width = image.width.map(UInt::from);
        info.height = image.height.map(UInt::from);
        info.size = image.size.and_then(|size| UInt::try_from(size).ok());
        let url = OwnedMxcUri::from(image.url);
        if !url.is_valid() {
            return Err(Error::BadMediaSource);
        }
        let sticker = StickerEventContent::new(image.body, info, url);
        self.timeline()
            .send(AnyMessageLikeEventContent::Sticker(sticker))
            .await?;
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use matrix_sdk::ruma::{events::AnyStateEvent, serde::Raw, user_id};
    use serde_json::{Map, Value, json};

    use super::{EMOTICON, STICKER, can_edit_packs, pack_name, read_everywhere, read_pack};

    use wiremock::{
        Mock, MockServer, ResponseTemplate,
        matchers::{method, path_regex},
    };

    pub(crate) async fn signed_in() -> (MockServer, matrix_sdk::Client) {
        use matrix_sdk::{
            Client, SessionMeta, SessionTokens,
            authentication::matrix::MatrixSession,
            ruma::{api::MatrixVersion, owned_user_id},
        };
        let server = MockServer::builder().start().await;
        let client = Client::builder()
            .homeserver_url(server.uri())
            .server_versions([MatrixVersion::V1_11])
            .build()
            .await
            .unwrap();
        client
            .restore_session(MatrixSession {
                meta: SessionMeta {
                    user_id: owned_user_id!("@me:example.org"),
                    device_id: "MINE".into(),
                },
                tokens: SessionTokens {
                    access_token: "fixture".into(),
                    refresh_token: None,
                },
            })
            .await
            .unwrap();
        (server, client)
    }

    #[tokio::test]
    async fn permissions_for_an_admin_do_not_wait_for_another_rooms_pack() {
        let (server, client) = signed_in().await;
        let packs = super::Packs(&client);
        let mut changes = matrix_sdk::StateChanges::default();
        changes.account_data.insert(
            super::EVERYWHERE.into(),
            Raw::from_json_string(
                json!({
                    "type": super::EVERYWHERE,
                    "content": {"rooms": {"!other:example.org": {"art": {}}}}
                })
                .to_string(),
            )
            .unwrap(),
        );
        client.state_store().save_changes(&changes).await.unwrap();
        assert_eq!(packs.everywhere().await.len(), 1);
        Mock::given(method("GET"))
            .and(path_regex("/state/"))
            .respond_with(ResponseTemplate::new(404))
            .expect(0)
            .mount(&server)
            .await;
        // An older room, created by someone else, with an emoji-only default
        // and a named sticker pack. Reading the local state must be sufficient.
        let state = json!([
            {"type":"m.room.create","state_key":"","sender":"@other:example.org","content":{"creator":"@other:example.org"}},
            {"type":"m.room.power_levels","state_key":"","content":{"users":{"@me:example.org":"100"}}},
            {"type":"m.room.image_pack","state_key":"","content":{"pack":{"usage":["emoticon"]},"images":{}}},
            {"type":"m.room.image_pack","state_key":"clay","content":{"images":{"wave":{"url":"mxc://example.org/wave"}}}},
            {"type":"im.ponies.room_emotes","state_key":"clay","content":{}}
        ]);
        Mock::given(method("GET"))
            .and(path_regex("/state$"))
            .respond_with(ResponseTemplate::new(200).set_body_json(state))
            .expect(1)
            .mount(&server)
            .await;
        let allowed = packs.emoji_permissions("!kiln:example.org").await.unwrap();
        assert!(allowed.may_import);
        assert_eq!(allowed.pack_key.as_deref(), Some("clay"));
    }

    /// Has the client know these joined rooms, by their state, and this list of packs that are
    /// for every room.
    pub(crate) async fn synced(
        server: &MockServer,
        client: &matrix_sdk::Client,
        rooms: &[(&str, Value)],
        everywhere: &Value,
    ) {
        let joined: Map<String, Value> = rooms
            .iter()
            .map(|(id, state)| {
                let mut state = state.as_array().unwrap().clone();
                for (n, event) in state.iter_mut().enumerate() {
                    event["event_id"] = json!(format!("$e{n}"));
                    event["origin_server_ts"] = json!(7);
                    event["sender"] = json!("@other:example.org");
                }
                ((*id).to_owned(), json!({"state": {"events": state}}))
            })
            .collect();
        let _sync = Mock::given(method("GET"))
            .and(path_regex("/v3/sync$"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "next_batch": "one", "rooms": {"join": joined},
                "account_data": {"events": [{"type": super::EVERYWHERE, "content": {"rooms": everywhere}}]},
            })))
            .mount_as_scoped(server)
            .await;
        client
            .sync_once(matrix_sdk::config::SyncSettings::default())
            .await
            .unwrap();
    }

    fn with_a_pack(key: &str, picture: &str, level: u32) -> Value {
        let images = json!({picture: {"url": format!("mxc://example.org/{picture}")}});
        json!([
            {"type": "m.room.create", "state_key": "", "sender": "@other:example.org", "content": {"room_version": "11"}},
            {"type": "m.room.member", "state_key": "@me:example.org", "content": {"membership": "join"}},
            {"type": "m.room.power_levels", "state_key": "", "content": {"users": {"@me:example.org": level}}},
            {"type": super::PACK, "state_key": key, "content": {"images": images}},
        ])
    }

    /// The whole state of a large room can take longer than the picker waits: what sync brought
    /// is there then, and an admin may still add to it. Who asks what they may do, or imports,
    /// waits for the answer.
    #[tokio::test]
    async fn a_room_whose_state_takes_long_still_lets_its_admin_add() {
        let (server, client) = signed_in().await;
        let packs = super::Packs(&client);
        let known = [
            ("!mine:example.org", with_a_pack("", "cup", 100)),
            ("!theirs:example.org", with_a_pack("", "kiln", 0)),
        ];
        synced(&server, &client, &known, &json!({})).await;
        let slow = super::ASKED_WITHIN + std::time::Duration::from_secs(1);
        let now = with_a_pack("", "wheel", 100);
        Mock::given(method("GET"))
            .and(path_regex("/state$"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(now)
                    .set_delay(slow),
            )
            .mount(&server)
            .await;
        let offered = async |room: &str, within| {
            let asked = packs.with_permissions(room, EMOTICON, within).await;
            let (offered, may_change) = asked.unwrap();
            assert_eq!(offered[0].may_change, may_change);
            (offered[0].images[0].name.clone(), may_change)
        };
        let ((picker, others), (import, allowed)) = tokio::join!(
            async {
                tokio::join!(
                    offered("!mine:example.org", super::ASKED_WITHIN),
                    offered("!theirs:example.org", super::ASKED_WITHIN),
                )
            },
            async {
                tokio::join!(
                    offered("!mine:example.org", super::WAITED_FOR),
                    packs.emoji_permissions("!mine:example.org"),
                )
            }
        );
        assert_eq!(picker, ("cup".to_owned(), true));
        assert_eq!(others, ("kiln".to_owned(), false));
        assert_eq!(import, ("wheel".to_owned(), true));
        assert!(allowed.unwrap().may_import);
    }

    /// Packs taken along from other rooms are asked for at once, and one that does not come in
    /// time is there as sync brought it: neither the picker nor a message waits for each.
    #[tokio::test]
    async fn packs_of_other_rooms_are_asked_for_together_and_not_for_ever() {
        let (server, client) = signed_in().await;
        let packs = super::Packs(&client);
        let ids = ["!a:example.org", "!b:example.org", "!c:example.org"];
        let mut known: Vec<(&str, Value)> = ids
            .iter()
            .zip(["ant", "bee", "cat"])
            .map(|(id, picture)| (*id, with_a_pack("art", picture, 0)))
            .collect();
        known.push(("!here:example.org", with_a_pack("", "cup", 0)));
        let everywhere: Map<String, Value> = ids
            .iter()
            .chain(&["!unknown:example.org", "!left:example.org"])
            .map(|id| ((*id).to_owned(), json!({"art": {}})))
            .collect();
        synced(&server, &client, &known, &json!(everywhere)).await;
        let answer = |path: &'static str, answer: ResponseTemplate| {
            Mock::given(method("GET"))
                .and(path_regex(path))
                .respond_with(answer)
                .mount(&server)
        };
        let new = json!({"images": {"new": {"url": "mxc://example.org/new"}}});
        let short = std::time::Duration::from_secs(1);
        let long = std::time::Duration::from_secs(20);
        let given = |after| {
            ResponseTemplate::new(200)
                .set_body_json(&new)
                .set_delay(after)
        };
        answer(
            "/rooms/!here[^/]*/state$",
            ResponseTemplate::new(200).set_body_json(json!([])),
        )
        .await;
        answer("/rooms/!a[^/]*/state/", given(short)).await;
        answer(
            "/rooms/!left[^/]*/state/",
            ResponseTemplate::new(403)
                .set_body_json(json!({"errcode": "M_FORBIDDEN", "error": "No"})),
        )
        .await;
        answer("/rooms/", given(long)).await;
        let started = std::time::Instant::now();
        let shown = packs.of_room("!here:example.org", EMOTICON).await.unwrap();
        let took = started.elapsed();
        let names: Vec<&str> = shown.iter().map(|pack| &*pack.images[0].name).collect();
        assert_eq!(names, ["new", "bee", "cat"]);
        assert!(took < super::ASKED_WITHIN + short, "{took:?}");
    }

    /// A pack that the server could not be asked for is not one that is not there: what is
    /// added would be written in its place.
    #[tokio::test]
    async fn a_pack_that_cannot_be_asked_for_is_not_none() {
        let (server, client) = signed_in().await;
        let packs = super::Packs(&client);
        let room = matrix_sdk::ruma::room_id!("!kiln:example.org");
        let error = |status, code: &str| {
            ResponseTemplate::new(status).set_body_json(json!({"errcode": code, "error": "No"}))
        };
        let answers = async |answer: ResponseTemplate| {
            let _answer = Mock::given(method("GET"))
                .and(path_regex("/state/"))
                .respond_with(answer)
                .mount_as_scoped(&server)
                .await;
            packs.pack_of(room, "").await
        };
        assert!(matches!(answers(error(404, "M_NOT_FOUND")).await, Ok(None)));
        assert!(answers(error(403, "M_FORBIDDEN")).await.is_err());
        let content = json!({"images": {}});
        let found = answers(ResponseTemplate::new(200).set_body_json(&content)).await;
        assert_eq!(found.unwrap(), Some((super::PACK, content)));
    }

    #[tokio::test]
    async fn unreadable_permissions_are_retryable_and_packs_stay_read_only() {
        let (server, client) = signed_in().await;
        let packs = super::Packs(&client);
        let room = "!kiln:example.org";
        let state = json!([
            {"type":"m.room.create","state_key":"","sender":"@me:example.org","content":{"room_version":"12"}},
            {"type":"m.room.power_levels","state_key":"","content":{"users":"broken"}},
            {"type":"m.room.image_pack","state_key":"","content":{"images":{"wave":{"url":"mxc://example.org/wave"}}}}
        ]);
        Mock::given(method("GET"))
            .and(path_regex("/state$"))
            .respond_with(ResponseTemplate::new(200).set_body_json(state))
            .mount(&server)
            .await;
        assert!(matches!(
            packs.emoji_permissions(room).await,
            Err(super::Error::CannotAddEmoji)
        ));
        let asked = packs
            .with_permissions(room, EMOTICON, super::WAITED_FOR)
            .await;
        let (images, may_import) = asked.unwrap();
        assert!(!may_import);
        assert!(!images[0].may_change);
        assert_eq!(images[0].images[0].name, "wave");
    }

    #[tokio::test]
    async fn importing_a_new_pack_does_not_require_a_writable_sticker_pack() {
        let (server, client) = signed_in().await;
        let packs = super::Packs(&client);
        let room = "!kiln:example.org";
        for (creator, may_import) in [("@me:example.org", true), ("@other:example.org", false)] {
            for (content, emoji_count, target) in [
                // Deleted, or redacted: made again by the first picture added.
                (json!({}), 0, true),
                (
                    json!({"pack": {"usage": ["emoticon"]}, "images": {}}),
                    0,
                    false,
                ),
                (
                    json!({"pack": {"usage": ["emoticon"]}, "images": {"wave": {"url": "mxc://example.org/wave"}}}),
                    1,
                    false,
                ),
                (json!({"images": {}}), 0, true),
            ] {
                let state = json!([
                    {"type":"m.room.create", "state_key":"", "sender":creator, "content":{"room_version":"12"}},
                    {"type":"m.room.image_pack", "state_key":"", "content":content}
                ]);
                let _state = Mock::given(method("GET"))
                    .and(path_regex("/state$"))
                    .respond_with(ResponseTemplate::new(200).set_body_json(state))
                    .mount_as_scoped(&server)
                    .await;
                let allowed = packs.emoji_permissions(room).await.unwrap();
                assert_eq!(allowed.may_import, may_import);
                assert_eq!(
                    allowed.pack_key.as_deref(),
                    (may_import && target).then_some("")
                );
                let emoji = packs.of_room(room, EMOTICON).await.unwrap();
                assert_eq!(emoji.len(), emoji_count);
                if emoji_count == 1 {
                    assert_eq!(emoji[0].images[0].name, "wave");
                }
                let stickers = packs.of_room(room, STICKER).await.unwrap();
                assert_eq!(
                    stickers.iter().any(|pack| pack.room_id.is_some()),
                    may_import && target
                );
            }
        }
    }

    #[tokio::test]
    async fn an_empty_pack_is_offered_to_fill_and_a_deleted_one_is_not() {
        let (server, client) = signed_in().await;
        let packs = super::Packs(&client);
        let room = "!kiln:example.org";
        let content = |key: &str| match key {
            "deleted" => json!({}),
            "empty" => json!({"images": {}, "pack": {"display_name": "Glazes"}}),
            "emoji" => {
                json!({"images": {"wave": {"url": "mxc://example.org/wave", "usage": ["emoticon"]}}})
            }
            _ => json!({"images": {"bowl": {"url": "mxc://example.org/bowl"}},
                "pack": {"display_name": "Bowls".repeat(1000), "attribution": "Ada\nof the kiln",
                         "usage": ["sticker"], "avatar_url": "mxc://example.org/bowl"}}),
        };
        for (creator, mine) in [("@me:example.org", true), ("@other:example.org", false)] {
            let mut state = vec![
                json!({"type":"m.room.create", "state_key":"", "sender":creator, "content":{"room_version":"12"}}),
                // Deleted under the name that lasts: what is left under the old one is not shown.
                json!({"type":"im.ponies.room_emotes", "state_key":"deleted",
                       "content":{"images":{"old":{"url":"mxc://example.org/old"}}}}),
            ];
            state.extend(["deleted", "empty", "emoji", "bowls"].map(
                |key| json!({"type":"m.room.image_pack", "state_key":key, "content":content(key)}),
            ));
            let _state = Mock::given(method("GET"))
                .and(path_regex("/state$"))
                .respond_with(ResponseTemplate::new(200).set_body_json(state))
                .mount_as_scoped(&server)
                .await;
            let stickers = packs.of_room(room, STICKER).await.unwrap();
            let here: Vec<_> = stickers
                .iter()
                .filter(|pack| pack.room_id.is_some())
                .map(|pack| pack.key.as_str())
                .collect();
            let (all, some) = (vec!["", "bowls", "empty"], vec!["bowls"]);
            assert_eq!(here, if mine { all } else { some });
            let held = packs.held_by(room).await.unwrap();
            // (The device does not have the user in this room: no changes from its info.)
            assert!(!held.may_change);
            let keys: Vec<_> = held.packs.iter().map(|pack| pack.key.as_str()).collect();
            assert_eq!(keys, ["bowls", "emoji"]);
            let bowls = &held.packs[0];
            assert_eq!(bowls.name.chars().count(), 80);
            assert_eq!(bowls.attribution.as_deref(), Some("Ada of the kiln"));
            assert_eq!(bowls.usage, super::PackUse::Sticker);
            assert_eq!(bowls.picture.as_deref(), Some("mxc://example.org/bowl"));
        }
    }

    #[test]
    fn a_new_room_uses_the_permissions_in_the_pack_response_even_before_sync() {
        let owner = user_id!("@owner:example.org");
        let member = user_id!("@member:example.org");
        let create = |version: &str| {
            Raw::<AnyStateEvent>::from_json_string(
                json!({
                    "type": "m.room.create", "sender": owner, "state_key": "",
                    "content": { "room_version": version }
                })
                .to_string(),
            )
            .unwrap()
        };
        let levels = Raw::<AnyStateEvent>::from_json_string(json!({
            "type": "m.room.power_levels", "state_key": "",
            "content": {"users": {"@member:example.org": 50}, "events": {"m.room.image_pack": 60}}
        }).to_string()).unwrap();
        assert_eq!(
            can_edit_packs(&[create("12"), levels.clone()], owner),
            Some(true)
        );
        assert_eq!(
            can_edit_packs(&[create("12"), levels.clone()], member),
            Some(false)
        );
        assert_eq!(
            can_edit_packs(&[create("11"), levels.clone()], owner),
            Some(false)
        );
        assert_eq!(can_edit_packs(&[create("11")], owner), Some(true));
        assert_eq!(can_edit_packs(&[levels], member), None);
    }

    #[test]
    fn only_uploaded_pictures_can_go_into_an_export() {
        for image in [
            json!({}),
            json!({"url": "https://example.org/cat"}),
            json!({"url": "mxc://bad host/cat"}),
            json!({"url": "mxc://send-queue.localhost/draft"}),
        ] {
            assert!(matches!(
                super::pack_image_uri(&image),
                Err(crate::Error::BadMediaSource)
            ));
        }
        let remote = "mxc://example.org/cat";
        assert_eq!(
            super::pack_image_uri(&json!({"url": remote}))
                .unwrap()
                .as_str(),
            remote
        );
    }

    #[test]
    fn custom_reactions_name_only_the_chosen_emoji() {
        let url = "mxc://example.org/cat";
        for name in ["Party-cat_2", "wave", &"x".repeat(98)] {
            let extra = super::reaction_content(url, name).unwrap().unwrap();
            assert_eq!(
                serde_json::Value::Object(extra),
                json!({"com.beeper.reaction.shortcode": format!(":{name}:")})
            );
        }
    }

    #[test]
    fn custom_reactions_skip_unsuitable_names_and_reject_local_images() {
        for name in ["", "___", "a\nb", ":cat:", " cat", "a/b", &"x".repeat(99)] {
            assert_eq!(
                super::reaction_content("mxc://example.org/cat", name).unwrap(),
                None
            );
        }
        for key in [
            "👍",
            "https://example.org/cat",
            "mxc://bad host/cat",
            "mxc://send-queue.localhost/draft",
        ] {
            assert!(matches!(
                super::reaction_content(key, "cat"),
                Err(crate::Error::BadMediaSource)
            ));
        }
    }

    #[test]
    fn a_pack_gives_its_pictures_for_stickers() {
        let pack = json!({
            "images": {
                "wave": { "url": "mxc://example.org/wave", "body": "A hand waving",
                          "info": { "w": 256, "h": 128, "mimetype": "image/png", "size": 1234 } },
                "tiny": { "url": "mxc://example.org/tiny", "usage": ["emoticon"] },
                "both": { "url": "mxc://example.org/both", "usage": ["emoticon", "sticker"] },
                "elsewhere": { "url": "https://example.org/picture.png" },
            },
            "pack": { "display_name": "Hands" },
        });
        // As emoji of one's own: those for that, and those that say nothing.
        let emoticons = read_pack(&pack, EMOTICON).unwrap().images;
        let names: Vec<_> = emoticons.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, ["both", "tiny", "wave"]);
        let read = read_pack(&pack, STICKER).unwrap();
        assert_eq!(read.name.as_deref(), Some("Hands"));
        let images = read.images;
        let names: Vec<_> = images.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, ["both", "wave"]);
        let wave = &images[1];
        assert_eq!(wave.body, "A hand waving");
        assert_eq!(
            (wave.width, wave.height, wave.size),
            (Some(256), Some(128), Some(1234))
        );
        assert_eq!(images[0].body, "both");
    }

    #[test]
    fn a_pack_for_emoticons_only_is_none_for_stickers() {
        let pack = json!({
            "images": { "wave": { "url": "mxc://example.org/wave" } },
            "pack": { "usage": ["emoticon"] },
        });
        assert!(read_pack(&pack, STICKER).is_none());
        assert!(read_pack(&pack, EMOTICON).is_some());
        // Nothing said, or said emptily, is for both.
        assert!(read_pack(&json!({ "images": {}, "pack": { "usage": [] } }), STICKER).is_some());
    }

    #[test]
    fn everywhere_names_rooms_and_keys() {
        let all = read_everywhere(&json!({
            "rooms": { "!a:example.org": { "": {}, "cats": {} }, "!b:example.org": {} },
        }));
        assert_eq!(
            all,
            [
                ("!a:example.org".to_owned(), String::new()),
                ("!a:example.org".to_owned(), "cats".to_owned()),
            ]
        );
    }

    #[test]
    fn a_name_is_made_of_what_was_written() {
        assert_eq!(pack_name(" happy cat.png ").unwrap(), "happy_cat_png");
        assert!(pack_name(" … ").is_err());
        assert_eq!(pack_name(&"a".repeat(300)).unwrap().len(), 100);
    }
}
