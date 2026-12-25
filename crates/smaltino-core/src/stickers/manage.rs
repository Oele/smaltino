//! A room's packs, for those who may change them: made before there is a picture to put in,
//! given a name, a credit, a picture and a use, and deleted. Another's pack says of itself
//! what it likes: what is read of it is one line, cut to a length (`shown_line`), and what
//! is written here keeps to the same lengths.

use std::collections::HashSet;

use matrix_sdk::ruma::{RoomId, TransactionId};
use matrix_sdk::{RoomState, ruma::api::error::ErrorKind};
use serde::Serialize;
use serde_json::{Map, Value, json};

use super::{
    EMOTICON, ImagePack, PACK, PACK_BEFORE, PackUse, STICKER, emoji_zip, pack_name, uploaded_image,
};
use crate::{App, Error, Result, bidi};

/// How long a pack's name and its credit may be, in characters.
pub(super) const NAME_CHARS: usize = 80;
pub(super) const CREDIT_CHARS: usize = 200;

/// The packs a room holds itself, for the page behind its info.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct HeldPacks {
    /// Whether the user may make packs here, change them and delete them.
    pub may_change: bool,
    /// Each with all its pictures, emoji and stickers alike. One without a picture is
    /// there only for those who may change it.
    pub packs: Vec<ImagePack>,
}

/// What a pack says of itself, as whoever changes it leaves it.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, serde::Deserialize)]
pub struct PackDetails {
    /// One to eighty characters.
    pub name: String,
    /// Whom its pictures are owed to, in at most two hundred characters.
    pub attribution: Option<String>,
    pub usage: PackUse,
    /// The pack's own picture, `mxc://`, as `upload_pack_picture` gives it.
    pub picture: Option<String>,
}

/// What a pack says, to be shown: on one line, cut to `chars`, and unable to turn the words
/// around it. `None` for nothing.
pub(super) fn shown_line(said: &str, chars: usize) -> Option<String> {
    // (Enough of it to fill the line, however much was sent.)
    let start: String = said.chars().take(chars * 4).collect();
    let line = start.split_whitespace().collect::<Vec<_>>().join(" ");
    let cut = if line.chars().count() > chars || said.chars().nth(chars * 4).is_some() {
        let start: String = line.chars().take(chars - 1).collect();
        format!("{}…", start.trim_end())
    } else {
        line
    };
    Some(bidi::cleaned(cut)).filter(|line| !line.trim().is_empty())
}

/// What a pack says it is for; both where it says nothing, or what this app does not know.
pub(super) fn use_of(pack: Option<&Value>) -> PackUse {
    let said = pack.and_then(|p| p.get("usage")).and_then(Value::as_array);
    let is_for = |usage: &str| {
        said.is_some_and(|uses| uses.iter().any(|written| written.as_str() == Some(usage)))
    };
    match (is_for(EMOTICON), is_for(STICKER)) {
        (true, false) => PackUse::Emoji,
        (false, true) => PackUse::Sticker,
        _ => PackUse::Both,
    }
}

/// A pack's own picture, if it has one that was uploaded.
pub(super) fn picture_of(pack: Option<&Value>) -> Option<String> {
    let url = pack?.get("avatar_url")?.as_str()?;
    uploaded_image(url).ok().map(|uri| uri.to_string())
}

/// Whether there is a pack in this content at all. A pack cannot be taken out of a room's
/// state: one that was deleted, or redacted, is there as nothing.
pub(super) fn is_pack(content: &Value) -> bool {
    ["images", "pack"]
        .iter()
        .any(|part| content.get(part).is_some_and(Value::is_object))
}

/// What a picture named `wanted` can be called in the pack: with a number where another has
/// the name, in capitals or not. A name with nothing in it that can be written is `picture`.
fn free_name(wanted: &str, content: Option<&Value>) -> String {
    let mut used: HashSet<String> = content
        .and_then(|content| content.get("images")?.as_object())
        .into_iter()
        .flat_map(Map::keys)
        .map(|name| name.to_ascii_lowercase())
        .collect();
    let base = pack_name(wanted).unwrap_or_else(|_| "picture".to_owned());
    emoji_zip::unique_name(base, &mut used)
}

/// Writes `details` into the content of a pack. What other clients keep there, and the
/// pictures, stay. The use is the pack's: once it changes, what single pictures said of
/// theirs goes, or some would be offered nowhere.
fn describe(content: &mut Value, details: &PackDetails) -> Result<()> {
    let line = |said: &str| said.split_whitespace().collect::<Vec<_>>().join(" ");
    let name = line(&details.name);
    let credit = details.attribution.as_deref().map(line).unwrap_or_default();
    if name.is_empty() || name.chars().count() > NAME_CHARS || credit.chars().count() > CREDIT_CHARS
    {
        return Err(Error::BadPackDetails);
    }
    let picture = details.picture.as_deref().map(uploaded_image).transpose()?;
    let changed_use = use_of(content.get("pack")) != details.usage;
    let whole = content.as_object_mut().ok_or(Error::NoSuchPack)?;
    let pack = whole.entry("pack").or_insert_with(|| json!({}));
    if !pack.is_object() {
        *pack = json!({});
    }
    let pack = pack.as_object_mut().ok_or(Error::NoSuchPack)?;
    let mut set = |key: &str, value: Option<Value>| match value {
        Some(value) => {
            pack.insert(key.to_owned(), value);
        }
        None => {
            pack.remove(key);
        }
    };
    set("display_name", Some(json!(name)));
    set("attribution", (!credit.is_empty()).then(|| json!(credit)));
    set("avatar_url", picture.map(|uri| json!(uri)));
    if changed_use {
        set("usage", details.usage.written());
        for image in whole
            .get_mut("images")
            .and_then(Value::as_object_mut)
            .into_iter()
            .flat_map(Map::values_mut)
            .filter_map(Value::as_object_mut)
        {
            image.remove("usage");
        }
    }
    Ok(())
}

impl App {
    /// The room, for a change to its packs: refused where the user is not in it, may not
    /// change them, or parental control keeps them out.
    async fn room_to_change_packs(&self, room_id: &str) -> Result<matrix_sdk::Room> {
        self.parental.check()?;
        let room = self.room(room_id)?;
        self.parental.check_room(&room)?;
        if room.state() != RoomState::Joined
            || self.packs().held(room.room_id()).await?.1 != Some(true)
        {
            return Err(Error::CannotChangePacks);
        }
        Ok(room)
    }

    /// Makes a pack in a room, with no pictures yet, and returns its key: always a new one,
    /// beside the packs that are there. For those who may change the room's packs.
    pub async fn make_pack(&self, room_id: &str, details: PackDetails) -> Result<String> {
        let mut content = json!({ "images": {} });
        describe(&mut content, &details)?;
        let room = self.room_to_change_packs(room_id).await?;
        let key = TransactionId::new().to_string();
        self.write_pack(room.room_id(), PACK, &key, &content)
            .await?;
        Ok(key)
    }

    /// Uploads a picture to stand for a pack, and resolves to its `mxc://` address for
    /// [`PackDetails::picture`]. One of the kinds an emoji may be, made smaller here where it
    /// is larger than one; not encrypted, as nothing in a pack is.
    pub async fn upload_pack_picture(&self, room_id: &str, bytes: Vec<u8>) -> Result<String> {
        self.room_to_change_packs(room_id).await?;
        let (mime, bytes) = emoji_zip::pack_face(bytes)?;
        self.upload_for_pack(mime, bytes).await
    }

    /// Uploads a picture into a pack of a room, beside those that are there: a name that is
    /// taken gets a number, where `add_to_pack` puts the picture in the other's place. Meant
    /// for pictures named after their files; resolves to the name it got.
    #[allow(clippy::too_many_arguments)]
    pub async fn fill_pack(
        &self,
        room_id: &str,
        key: &str,
        name: &str,
        mime: &str,
        bytes: Vec<u8>,
        width: Option<u32>,
        height: Option<u32>,
    ) -> Result<String> {
        let room = self.room_to_change_packs(room_id).await?;
        let found = self.packs().pack_of(room.room_id(), key).await;
        let name = free_name(name, found.as_ref().map(|(_, content)| content));
        self.add_to_pack(
            room_id,
            key,
            &name,
            mime,
            bytes,
            width,
            height,
            PackUse::Both,
        )
        .await
    }

    /// Changes what a pack of a room says of itself: its name, credit, picture and use. Its
    /// pictures stay as they are at the server.
    pub async fn change_pack(&self, room_id: &str, key: &str, details: PackDetails) -> Result<()> {
        let room = self.room_to_change_packs(room_id).await?;
        let (event_type, mut content) = self
            .packs()
            .pack_of(room.room_id(), key)
            .await
            .filter(|(_, content)| is_pack(content))
            .ok_or(Error::NoSuchPack)?;
        describe(&mut content, &details)?;
        self.write_pack(room.room_id(), event_type, key, &content)
            .await
    }

    /// Deletes a pack of a room, for everyone: what was sent with its pictures still shows
    /// them. The room's state keeps an empty event in its place, under each name it was
    /// written by. Where the user had it in every room, it is taken off that list too.
    pub async fn delete_pack(&self, room_id: &str, key: &str) -> Result<()> {
        let room = self.room_to_change_packs(room_id).await?;
        let mut deleted = false;
        for event_type in [PACK, PACK_BEFORE] {
            if self
                .pack_under(room.room_id(), event_type, key)
                .await?
                .is_some_and(|content| is_pack(&content))
            {
                self.write_pack(room.room_id(), event_type, key, &json!({}))
                    .await?;
                deleted = true;
            }
        }
        if !deleted {
            return Err(Error::NoSuchPack);
        }
        // The pack is gone either way; the list is only tidied.
        if let Err(e) = self.set_pack_everywhere(room_id, key, false).await {
            tracing::warn!("a deleted pack stays on the list for every room: {e}");
        }
        Ok(())
    }

    /// The pack under one of its two names, none where the room has nothing there.
    async fn pack_under(
        &self,
        room: &RoomId,
        event_type: &str,
        key: &str,
    ) -> Result<Option<Value>> {
        use matrix_sdk::ruma::{
            api::client::state::get_state_event_for_key::v3::Request, events::StateEventType,
        };
        let request = Request::new(
            room.to_owned(),
            StateEventType::from(event_type),
            key.into(),
        );
        match self.client.send(request).await {
            Ok(found) => Ok(serde_json::from_str(found.event_or_content.get()).ok()),
            Err(e) if e.client_api_error_kind() == Some(&ErrorKind::NotFound) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{
        CREDIT_CHARS, NAME_CHARS, PackDetails, PackUse, describe, free_name, is_pack, picture_of,
        shown_line, use_of,
    };
    use crate::Error;

    fn details(name: &str) -> PackDetails {
        PackDetails {
            name: name.to_owned(),
            attribution: None,
            usage: PackUse::Both,
            picture: None,
        }
    }

    #[test]
    fn a_picture_added_after_its_file_never_takes_the_place_of_another() {
        let content = json!({"images": {"Wave": {}, "wave_2": {}}});
        assert_eq!(free_name("ash white", Some(&content)), "ash_white");
        assert_eq!(free_name("wave", Some(&content)), "wave_3");
        assert_eq!(free_name("\u{6ce2}", Some(&content)), "picture");
        assert_eq!(free_name("wave", None), "wave");
    }

    #[test]
    fn a_changed_pack_keeps_its_pictures_and_what_other_apps_keep_in_it() {
        let mut content = json!({
            "org.example.shelf": 3,
            "images": {"wave": {"url": "mxc://example.org/wave", "usage": ["sticker"], "org.example.by": "me"}},
            "pack": {"display_name": "Hands", "attribution": "someone", "org.example.tint": "blue",
                     "avatar_url": "mxc://example.org/old"},
        });
        let wanted = PackDetails {
            name: "  Two \n hands ".to_owned(),
            attribution: Some(" ".to_owned()),
            usage: PackUse::Both,
            picture: Some("mxc://example.org/new".to_owned()),
        };
        describe(&mut content, &wanted).unwrap();
        assert_eq!(
            content,
            json!({
                "org.example.shelf": 3,
                "images": {"wave": {"url": "mxc://example.org/wave", "usage": ["sticker"], "org.example.by": "me"}},
                "pack": {"display_name": "Two hands", "org.example.tint": "blue",
                         "avatar_url": "mxc://example.org/new"},
            })
        );
        // Another use holds for every picture: none is left for what the pack is not for.
        let wanted = PackDetails {
            usage: PackUse::Emoji,
            ..details("Hands")
        };
        describe(&mut content, &wanted).unwrap();
        assert_eq!(content["pack"]["usage"], json!(["emoticon"]));
        assert_eq!(
            content["images"]["wave"],
            json!({"url": "mxc://example.org/wave", "org.example.by": "me"})
        );
        assert!(content["pack"].get("avatar_url").is_none());
        describe(&mut content, &details("Hands")).unwrap();
        assert!(content["pack"].get("usage").is_none());
        // What is no pack information at all is written anew.
        let mut odd = json!({"images": {}, "pack": "Hands"});
        describe(&mut odd, &details("Hands")).unwrap();
        assert_eq!(
            odd,
            json!({"images": {}, "pack": {"display_name": "Hands"}})
        );
    }

    #[test]
    fn a_name_or_credit_that_is_too_long_and_a_picture_not_uploaded_are_refused() {
        let refused = |details: &PackDetails| {
            let mut content = json!({"images": {}});
            let refused = describe(&mut content, details).unwrap_err();
            assert_eq!(content, json!({"images": {}}), "nothing is written");
            refused
        };
        for name in ["", " \n ", &"x".repeat(NAME_CHARS + 1)] {
            assert!(matches!(refused(&details(name)), Error::BadPackDetails));
        }
        let owed = PackDetails {
            attribution: Some("ß".repeat(CREDIT_CHARS + 1)),
            ..details("Hands")
        };
        assert!(matches!(refused(&owed), Error::BadPackDetails));
        for url in [
            "",
            "https://example.org/cat.png",
            "mxc://bad host/cat",
            "mxc://send-queue.localhost/draft",
        ] {
            let pictured = PackDetails {
                picture: Some(url.to_owned()),
                ..details("Hands")
            };
            assert!(matches!(refused(&pictured), Error::BadMediaSource));
        }
        let mut content = json!({"images": {}});
        let longest = PackDetails {
            attribution: Some("ß".repeat(CREDIT_CHARS)),
            ..details(&"ß".repeat(NAME_CHARS))
        };
        describe(&mut content, &longest).unwrap();
    }

    #[test]
    fn what_anothers_pack_says_is_one_short_line() {
        assert_eq!(
            shown_line(" Two\n\n hands ", 80).as_deref(),
            Some("Two hands")
        );
        assert_eq!(shown_line(" \n ", 80), None);
        let long = shown_line(&"wave ".repeat(100_000), 80).unwrap();
        assert_eq!(long.chars().count(), 79 + 1, "{long}");
        assert!(long.ends_with('…'));
        assert_eq!(shown_line(&"x".repeat(80), 80).unwrap(), "x".repeat(80));
        // Padded out of sight, the rest is not shown as if it were all.
        let hidden = format!("Hands{}and more", " ".repeat(1000));
        assert_eq!(shown_line(&hidden, 80).as_deref(), Some("Hands…"));
        // It cannot turn the words after it around.
        assert_eq!(shown_line("Hands\u{202E}", 80).as_deref(), Some("Hands"));
    }

    #[test]
    fn a_packs_use_and_picture_are_read_with_care() {
        let used = |usage: Value| use_of(Some(&json!({ "usage": usage })));
        assert_eq!(used(json!(["emoticon"])), PackUse::Emoji);
        assert_eq!(used(json!(["sticker"])), PackUse::Sticker);
        for both in [
            json!(["sticker", "emoticon"]),
            json!([]),
            json!("sticker"),
            json!(["banner"]),
        ] {
            assert_eq!(used(both), PackUse::Both);
        }
        assert_eq!(use_of(None), PackUse::Both);
        let pictured = |url: &str| picture_of(Some(&json!({ "avatar_url": url })));
        assert_eq!(
            pictured("mxc://example.org/cat").as_deref(),
            Some("mxc://example.org/cat")
        );
        assert_eq!(pictured("https://example.org/cat"), None);
        assert_eq!(pictured("mxc://send-queue.localhost/draft"), None);
    }

    #[test]
    fn a_deleted_pack_is_none() {
        assert!(!is_pack(&json!({})));
        assert!(!is_pack(&json!({"images": "none"})));
        assert!(is_pack(&json!({"images": {}})));
        assert!(is_pack(&json!({"pack": {"display_name": "Hands"}})));
    }
}
