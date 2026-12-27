//! Previews sent along with a message (MSC4095, "bundled URL previews"). The sender's app
//! gets the preview of a link once, from its own homeserver (`previews.rs`), and sends it in
//! the message: no reader's homeserver need fetch the page then (all of them at once, a
//! stampede some sites refuse), and readers of an encrypted room see it without showing the
//! link to their servers. In an encrypted room the preview's picture is uploaded encrypted,
//! as an attachment is.
//!
//! Sent under two names: `m.url_previews`, the proposal's own since it was accepted
//! (2026-09-28; the specification does not have it yet), and `com.beeper.linkpreviews`, the
//! name from before, which is what Beeper's apps, the mautrix bridges and ruma (and so the
//! apps on the Matrix Rust SDK that read previews) read today. Read under either, the
//! proposal's first.
//!
//! A sender can bundle anything. A reader's app shows a preview only of a link the message
//! really holds (in its words, and where it is formatted, among the links it shows), the
//! card names the host that link leads to whatever the preview says (`LinkPreview::host`),
//! and it opens that link, never an address the preview gives.
//!
//! A message that is sent on takes its card with it ([`sent_on`]): the one its sender sent
//! along, or the one this device had of its link already; no server is asked about a link for
//! that.

use std::{collections::HashMap, io::Cursor, sync::Arc, time::Duration};

use matrix_sdk::{
    Client, Room,
    media::{MediaFormat, MediaRequestParameters, MediaThumbnailSettings},
    ruma::{
        OwnedMxcUri, UInt,
        events::room::{EncryptedFile, MediaSource},
        serde::Raw,
    },
    timeout::timeout,
};
use matrix_sdk::{
    ruma::{OwnedTransactionId, events::AnyMessageLikeEventContent},
    send_queue::LocalEchoContent,
};
use matrix_sdk_ui::{eyeball_im::Vector, timeline::EventTimelineItem};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::{
    EventBody, LinkPreview,
    previews::{first_link, links_in, previewed_link, read_with, said, shown_links},
};

/// The proposal's name for the previews of a message.
const STABLE: &str = "m.url_previews";
/// Their name from before the proposal was accepted.
const BEEPER: &str = "com.beeper.linkpreviews";
/// Of a preview: the link in the message it is of, as written there.
const MATCHED: &str = "matrix:matched_url";
const MATCHED_BEEPER: &str = "matched_url";
/// Of a preview: its picture, encrypted.
const SEALED: &str = "matrix:image:encrypted";
const SEALED_BEEPER: &str = "beeper:image:encryption";
/// As mautrix and ruma write the proposal's name for it, which its text does not.
const SEALED_TOO: &str = "matrix:image:encryption";

/// How large a preview's picture may be to be sent along, in bytes: a small version of the
/// page's picture is asked for (`PICTURE_SIDE`), which is far less.
const PICTURE_BYTES: usize = 2_000_000;
/// The side, in pixels, of the version of a page's picture that is sent along: the apps
/// show it small, others larger.
const PICTURE_SIDE: u32 = 640;
/// How long the picture may take to be fetched and uploaded before the message goes
/// without it.
const PICTURE_TIME: Duration = Duration::from_secs(20);

/// What a message says of the preview of its links, for an interface.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum BundledPreview {
    /// It says nothing of previews: the app asks its homeserver, as for any message before
    /// (`App::link_preview`).
    Absent,
    /// Its sender wants none shown; or every preview it holds is of a link it does not.
    Refused,
    /// Its sender wants a preview of this link, and sent none along: the app asks its
    /// homeserver about this link, as it would about the first (`App::link_preview` with
    /// the link for its words), under the same rules.
    AskFor { url: String },
    /// The preview its sender sent along: shown as it is, without asking any server. Its
    /// `image` waits as other pictures do where the account hides them.
    Given { preview: LinkPreview },
}

/// What the sender chose for the preview of a message they send. Where nothing is chosen
/// (`None` where one is asked for), the message says nothing of previews, and readers' apps
/// ask their homeservers as before.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum OutgoingPreview {
    /// The sender took the card of the link `url` away: readers' apps show none. Only
    /// while that is still the message's first link: a message whose first link is another
    /// says nothing of previews (an edit keeps what it said).
    Removed { url: String },
    /// This preview goes along: as the sender's homeserver gave it (`App::link_preview`),
    /// or as the message had it before an edit. Its `url` must be a link in the message's
    /// words, or nothing goes.
    Bundle { preview: LinkPreview },
}

/// The preview of a message as the timeline holds it, whose words and formatting are
/// `body`: from the event as it came (its latest edit, where it was edited).
/// One of the user's own still on its way (or that could not be sent) has its content from
/// `sending`: what the user sent along is theirs to see at once.
pub(crate) fn of(event: &EventTimelineItem, body: &EventBody, sending: &Sending) -> BundledPreview {
    let (EventBody::Text { text, html }
    | EventBody::Emote { text, html }
    | EventBody::Notice { text, html }) = body
    else {
        return BundledPreview::Absent;
    };
    let content = match event.latest_json() {
        // (Most messages have none: they are not read through for it.)
        Some(raw) if raw.json().get().contains("previews\"") => content_of(raw),
        Some(_) => None,
        None => sending.content(event).cloned(),
    };
    match content {
        Some(content) => of_content(&content, text, html.as_deref()),
        None => BundledPreview::Absent,
    }
}

/// The content of the user's own messages that the timeline shows before the server has
/// them (local echoes, also one that could not be sent), by their transaction: the timeline
/// holds no JSON of those, the send queue does. Only of those with previews.
#[derive(Debug, Default)]
pub(crate) struct Sending(HashMap<OwnedTransactionId, Option<Arc<Value>>>);

impl Sending {
    /// Reads from the room's send queue those among `items` it does not have yet, and
    /// forgets those no longer there.
    pub(crate) async fn learn(
        &mut self,
        room: &Room,
        items: &Vector<Arc<matrix_sdk_ui::timeline::TimelineItem>>,
    ) {
        let waiting: Vec<OwnedTransactionId> = items
            .iter()
            .filter_map(|item| item.as_event())
            .filter(|event| event.is_local_echo())
            .filter_map(|event| event.transaction_id().map(ToOwned::to_owned))
            .collect();
        self.0.retain(|id, _| waiting.contains(id));
        if waiting.iter().all(|id| self.0.contains_key(id)) {
            return;
        }
        let echoes = match room.send_queue().subscribe().await {
            Ok((echoes, _)) => echoes,
            Err(_) => Vec::new(),
        };
        for id in waiting {
            let content = echoes
                .iter()
                .find(|echo| echo.transaction_id == id)
                .and_then(|echo| match &echo.content {
                    LocalEchoContent::Event {
                        serialized_event, ..
                    } => Some(serialized_event.raw().0),
                    _ => None,
                })
                .filter(|raw| raw.json().get().contains("previews\""))
                .and_then(|raw: &Raw<AnyMessageLikeEventContent>| {
                    raw.deserialize_as::<Value>().ok()
                })
                .map(Arc::new);
            self.0.insert(id, content);
        }
    }

    fn content(&self, event: &EventTimelineItem) -> Option<&Value> {
        self.0.get(event.transaction_id()?)?.as_deref()
    }
}

fn content_of<T>(raw: &Raw<T>) -> Option<Value> {
    raw.get_field::<Value>("content").ok().flatten()
}

/// The preview of a message whose content is `content` (an edit's, or the message's), its
/// words `text` and its formatting, as shown, `html`.
pub(crate) fn of_content(content: &Value, text: &str, html: Option<&str>) -> BundledPreview {
    let content = new_content(content);
    let Some(list) = listed(content) else {
        return BundledPreview::Absent;
    };
    let shown = html.map(shown_links);
    for entry in list {
        let Some(url) = matched(entry, text, shown.as_deref()) else {
            continue;
        };
        if entry.as_object().is_some_and(|fields| {
            fields
                .keys()
                .all(|key| key == MATCHED || key == MATCHED_BEEPER)
        }) {
            return BundledPreview::AskFor { url };
        }
        if let Some(preview) = given(&url, entry) {
            return BundledPreview::Given { preview };
        }
    }
    BundledPreview::Refused
}

/// What a message that is sent on to another room says there of the card of its link
/// (`forwarding.rs`): what its sender's app said of it in `content`; and where that says nothing,
/// or only wants a card, the one this device has of that link already (`known`), so that it is
/// seen in an encrypted room too. `text` are the message's words and `html` its formatting, as
/// shown: of a link that is hidden no card is added.
pub(crate) fn sent_on(
    content: &Value,
    text: &str,
    html: Option<&str>,
    known: &dyn Fn(&str) -> Option<LinkPreview>,
) -> BundledPreview {
    let had = |url: &str| known(url).map(|preview| BundledPreview::Given { preview });
    match of_content(content, text, html) {
        // Only cards of links it does not hold, which nobody was shown: nothing is said of any.
        BundledPreview::Refused if listed(content).is_some_and(|list| !list.is_empty()) => {
            BundledPreview::Absent
        }
        BundledPreview::Absent => previewed_link(text, html)
            .and_then(|url| had(&url))
            .unwrap_or(BundledPreview::Absent),
        BundledPreview::AskFor { url } => had(&url).unwrap_or(BundledPreview::AskFor { url }),
        said => said,
    }
}

/// What goes into a message beside its content in `room` for the `card` it takes along
/// ([`sent_on`]), under both names; nothing where it says nothing of one. `text` are its words.
/// The card's picture is put up anew, as it is for a message written there. Of a link that only
/// its formatting has, nothing is said: readers take a card only of a link among the words
/// ([`matched`]), and would show none.
pub(crate) async fn taken_along(
    room: &Room,
    text: &str,
    card: &BundledPreview,
) -> Option<Map<String, Value>> {
    let written =
        |url: &str| links_in(text).find_map(|(as_is, link)| (link == url).then_some(as_is));
    let entries = match card {
        BundledPreview::Absent => return None,
        BundledPreview::Refused => Vec::new(),
        BundledPreview::AskFor { url } => vec![json!({ MATCHED: written(url)? })],
        BundledPreview::Given { preview } => {
            vec![entry(room, written(&preview.url)?, preview).await]
        }
    };
    Some(under_both_names(entries))
}

/// What an edit makes of a message, where `content` is an edit's; else `content` itself.
fn new_content(content: &Value) -> &Value {
    content
        .get("m.new_content")
        .filter(|new| new.is_object())
        .unwrap_or(content)
}

/// The previews a message's content holds, under either name.
fn listed(content: &Value) -> Option<&Vec<Value>> {
    content
        .get(STABLE)
        .and_then(Value::as_array)
        .or_else(|| content.get(BEEPER).and_then(Value::as_array))
}

/// The link a preview is of, as a preview names it (`LinkPreview::url`): only where the
/// message holds it among its words `text`, and where `shown`, the links its formatting
/// shows, among those too.
fn matched(entry: &Value, text: &str, shown: Option<&[String]>) -> Option<String> {
    let written = entry
        .get(MATCHED)
        .or_else(|| entry.get(MATCHED_BEEPER))?
        .as_str()?;
    let (_, link) = links_in(text).find(|(found, _)| *found == written)?;
    if shown.is_some_and(|shown| !shown.contains(&link)) {
        return None;
    }
    Some(link)
}

/// What a preview sent along says, of the link `url`.
fn given(url: &str, entry: &Value) -> Option<LinkPreview> {
    let sealed = [SEALED, SEALED_TOO, SEALED_BEEPER]
        .iter()
        .find_map(|key| entry.get(*key))
        .and_then(|file| serde_json::from_value::<EncryptedFile>(file.clone()).ok());
    let image = match sealed {
        Some(file) => serde_json::to_string(&MediaSource::Encrypted(Box::new(file))).ok(),
        None => said(entry, "og:image").filter(|image| image.starts_with("mxc://")),
    };
    read_with(url, entry, image)
}

/// A preview in the proposal's names, from one under either.
fn stable(entry: &Value) -> Value {
    renamed(
        entry,
        &[
            (MATCHED_BEEPER, MATCHED),
            (SEALED_BEEPER, SEALED),
            (SEALED_TOO, SEALED),
        ],
    )
}

/// A preview under the names from before.
fn beeper(entry: &Value) -> Value {
    renamed(entry, &[(MATCHED, MATCHED_BEEPER), (SEALED, SEALED_BEEPER)])
}

fn renamed(entry: &Value, names: &[(&str, &str)]) -> Value {
    let Some(fields) = entry.as_object() else {
        return entry.clone();
    };
    Value::Object(
        fields
            .iter()
            .map(|(key, value)| {
                let key = names
                    .iter()
                    .find(|(from, _)| from == key)
                    .map_or(key.as_str(), |(_, to)| to);
                (key.to_owned(), value.clone())
            })
            .collect(),
    )
}

/// What goes into a message beside its content for the sender's `choice`: its previews,
/// under both names; nothing where it says nothing of them. `text` is its words as sent.
/// `before` is the content an edit replaces (`edit` is then true): a preview it had stays
/// as it was, picture and all, where the edit keeps its link and nothing else is chosen.
pub(crate) async fn sent_along(
    room: &Room,
    text: &str,
    choice: Option<&OutgoingPreview>,
    before: Option<&Value>,
    edit: bool,
) -> Option<Map<String, Value>> {
    let lists = under_both_names(entries(room, text, choice, before).await?);
    if !edit {
        return Some(lists);
    }
    // What the message is now, and for apps that do not follow edits, the edit itself.
    let mut extra = lists.clone();
    extra.insert("m.new_content".to_owned(), Value::Object(lists));
    Some(extra)
}

/// A message's previews, given in the proposal's names, as they go into its content.
fn under_both_names(entries: Vec<Value>) -> Map<String, Value> {
    let mut lists = Map::new();
    lists.insert(
        BEEPER.to_owned(),
        Value::Array(entries.iter().map(beeper).collect()),
    );
    lists.insert(STABLE.to_owned(), Value::Array(entries));
    lists
}

/// The previews for [`sent_along`], in the proposal's names.
async fn entries(
    room: &Room,
    text: &str,
    choice: Option<&OutgoingPreview>,
    before: Option<&Value>,
) -> Option<Vec<Value>> {
    let had = before.map(new_content).and_then(listed);
    // A card taken away of a link the message no longer begins with is no choice of this one.
    let choice = choice.filter(|choice| match choice {
        OutgoingPreview::Removed { url } => first_link(text).as_deref() == Some(url.as_str()),
        OutgoingPreview::Bundle { .. } => true,
    });
    match choice {
        Some(OutgoingPreview::Removed { .. }) => Some(Vec::new()),
        Some(OutgoingPreview::Bundle { preview }) => {
            let (written, _) = links_in(text).find(|(_, link)| *link == preview.url)?;
            // The preview the message had: as it was.
            if let Some(kept) = had
                .into_iter()
                .flatten()
                .find(|entry| matched(entry, text, None).as_deref() == Some(preview.url.as_str()))
            {
                let mut kept = stable(kept);
                kept[MATCHED] = Value::String(written.to_owned());
                return Some(vec![kept]);
            }
            Some(vec![entry(room, written, preview).await])
        }
        // An edit keeps what still holds of what the message said: none wanted, or the
        // previews of links it still has.
        None => {
            let had = had?;
            if had.is_empty() {
                return Some(Vec::new());
            }
            let kept: Vec<Value> = had
                .iter()
                .filter(|entry| matched(entry, text, None).is_some())
                .map(stable)
                .collect();
            (!kept.is_empty()).then_some(kept)
        }
    }
}

/// A preview to send of the link `written` (as the message has it), with its picture where
/// that could be fetched and uploaded in time: encrypted, where the room is or may be.
async fn entry(room: &Room, written: &str, preview: &LinkPreview) -> Value {
    let mut entry = Map::new();
    entry.insert(MATCHED.to_owned(), Value::String(written.to_owned()));
    entry.insert("og:url".to_owned(), Value::String(preview.url.clone()));
    for (key, value) in [
        ("og:title", &preview.title),
        ("og:description", &preview.description),
        ("og:site_name", &preview.site),
    ] {
        if let Some(value) = value {
            entry.insert(key.to_owned(), Value::String(value.clone()));
        }
    }
    if let Some(image) = &preview.image {
        let sealed = !crate::search::server_can_read(room).await;
        if let Ok(Some(picture)) =
            timeout(picture(&room.client(), image, sealed), PICTURE_TIME).await
        {
            entry.extend(picture);
        }
    }
    Value::Object(entry)
}

/// A preview's picture, uploaded anew for a message (the homeserver keeps the one it
/// fetched with the page only for a while): what the preview says of it. From `image`, an
/// `mxc://` URI or a handle of a picture sent encrypted; uploaded encrypted with `sealed`.
async fn picture(client: &Client, image: &str, sealed: bool) -> Option<Map<String, Value>> {
    let bytes = if image.starts_with("mxc://") {
        let source = MediaSource::Plain(OwnedMxcUri::from(image));
        let side = UInt::from(PICTURE_SIDE);
        let small = MediaRequestParameters {
            source: source.clone(),
            format: MediaFormat::Thumbnail(MediaThumbnailSettings::new(side, side)),
        };
        match client.media().get_media_content(&small, true).await {
            Ok(bytes) => bytes,
            // A server that makes no smaller version gives it whole.
            Err(_) => client
                .media()
                .get_media_content(
                    &MediaRequestParameters {
                        source,
                        format: MediaFormat::File,
                    },
                    true,
                )
                .await
                .ok()?,
        }
    } else {
        let source: MediaSource = serde_json::from_str(image).ok()?;
        client
            .media()
            .get_media_content(
                &MediaRequestParameters {
                    source,
                    format: MediaFormat::File,
                },
                true,
            )
            .await
            .ok()?
    };
    if bytes.len() > PICTURE_BYTES {
        return None;
    }
    // Only a picture goes, of a kind every app draws.
    let mime = sniffed(&bytes)?;
    let size = bytes.len();
    let mut fields = Map::new();
    if sealed {
        let file = client
            .upload_encrypted_file(&mut Cursor::new(bytes))
            .await
            .ok()?;
        fields.insert(SEALED.to_owned(), serde_json::to_value(&file).ok()?);
    } else {
        let uploaded = client.media().upload(&mime, bytes, None).await.ok()?;
        fields.insert(
            "og:image".to_owned(),
            Value::String(uploaded.content_uri.to_string()),
        );
    }
    fields.insert("matrix:image:size".to_owned(), Value::from(size));
    fields.insert(
        "og:image:type".to_owned(),
        Value::String(mime.essence_str().to_owned()),
    );
    Some(fields)
}

/// What kind of picture `bytes` are, by how they begin: PNG, JPEG, GIF or WebP; else none.
pub(crate) fn sniffed(bytes: &[u8]) -> Option<mime::Mime> {
    if bytes.starts_with(b"\x89PNG") {
        Some(mime::IMAGE_PNG)
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(mime::IMAGE_JPEG)
    } else if bytes.starts_with(b"GIF8") {
        Some(mime::IMAGE_GIF)
    } else if bytes.len() > 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
        "image/webp".parse().ok()
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{BundledPreview, beeper, of_content, sent_on, sniffed, stable};
    use crate::LinkPreview;

    fn given(content: &serde_json::Value, text: &str, html: Option<&str>) -> BundledPreview {
        of_content(content, text, html)
    }

    /// A preview sent along is shown as it is, of the link in the message, with the host
    /// that link leads to beside what the preview calls the site.
    #[test]
    fn a_preview_sent_along_is_read_under_either_name() {
        let text = "look: https://glass.example.org/smaltino";
        let entry = json!({
            "matrix:matched_url": "https://glass.example.org/smaltino",
            "og:url": "https://elsewhere.example.net/",
            "og:title": "Smaltino,  the pigment",
            "og:site_name": "Your bank",
            "og:image": "mxc://example.org/abc",
        });
        let BundledPreview::Given { preview } =
            given(&json!({ "m.url_previews": [entry] }), text, None)
        else {
            panic!("a preview");
        };
        assert_eq!(preview.url, "https://glass.example.org/smaltino");
        assert_eq!(preview.host, "glass.example.org");
        assert_eq!(preview.title.as_deref(), Some("Smaltino, the pigment"));
        assert_eq!(preview.site.as_deref(), Some("Your bank"));
        assert_eq!(preview.image.as_deref(), Some("mxc://example.org/abc"));
        // Under the name from before, as Beeper's apps send it.
        let older = json!({ "com.beeper.linkpreviews": [{
            "matched_url": "https://glass.example.org/smaltino",
            "og:title": "Older",
        }]});
        assert!(matches!(
            given(&older, text, None),
            BundledPreview::Given { preview } if preview.title.as_deref() == Some("Older")
        ));
        // Both: the proposal's wins.
        let both = json!({
            "m.url_previews": [{ "matrix:matched_url": "https://glass.example.org/smaltino", "og:title": "New" }],
            "com.beeper.linkpreviews": [{ "matched_url": "https://glass.example.org/smaltino", "og:title": "Old" }],
        });
        assert!(matches!(
            given(&both, text, None),
            BundledPreview::Given { preview } if preview.title.as_deref() == Some("New")
        ));
    }

    /// A preview of a link the message does not hold is not shown: a sender could bundle
    /// any page's look with any words. Not of a link that only begins like one it holds,
    /// nor of one its formatting does not show.
    #[test]
    fn a_preview_of_a_link_not_in_the_message_is_ignored() {
        let preview = |url: &str| json!({ "m.url_previews": [{ "matrix:matched_url": url, "og:title": "Your bank" }] });
        assert_eq!(
            given(&preview("https://bank.example.org"), "no link at all", None),
            BundledPreview::Refused
        );
        assert_eq!(
            given(
                &preview("https://bank.example.org"),
                "https://bank.example.org.evil.example.net/pay",
                None
            ),
            BundledPreview::Refused
        );
        // The words name the bank, the link leads elsewhere: the preview is of words only.
        assert_eq!(
            given(
                &preview("https://bank.example.org/pay"),
                "pay at https://bank.example.org/pay",
                Some(
                    "pay at <a href=\"https://evil.example.net/pay\">https://bank.example.org/pay</a>"
                )
            ),
            BundledPreview::Refused
        );
        // Matrix's own links are no pages.
        assert_eq!(
            given(
                &preview("https://matrix.to/#/@a:b.c"),
                "hi https://matrix.to/#/@a:b.c",
                None
            ),
            BundledPreview::Refused
        );
        // The second of two holds: that one is shown.
        let two = json!({ "m.url_previews": [
            { "matrix:matched_url": "https://evil.example.net", "og:title": "Not here" },
            { "matrix:matched_url": "www.example.org/glass", "og:title": "Here" },
        ]});
        assert!(matches!(
            given(&two, "see www.example.org/glass.", None),
            BundledPreview::Given { preview }
                if preview.title.as_deref() == Some("Here") && preview.url == "https://www.example.org/glass"
        ));
    }

    /// None wanted, a link to ask about, nothing said; and in an edit, what it says now.
    #[test]
    fn none_wanted_or_one_asked_for() {
        let text = "https://glass.example.org";
        assert_eq!(
            given(&json!({ "m.url_previews": [] }), text, None),
            BundledPreview::Refused
        );
        assert_eq!(
            given(
                &json!({ "m.url_previews": [{ "matrix:matched_url": text }] }),
                text,
                None
            ),
            BundledPreview::AskFor { url: text.into() }
        );
        assert_eq!(
            given(&json!({ "body": text }), text, None),
            BundledPreview::Absent
        );
        let edit = json!({
            "m.url_previews": [{ "matrix:matched_url": text, "og:title": "Before" }],
            "m.new_content": { "m.url_previews": [] },
        });
        assert_eq!(given(&edit, text, None), BundledPreview::Refused);
    }

    /// What a message that is sent on says of the card of its link: what its sender said, and
    /// where that is nothing, or only that one is wanted, what this device had of it already.
    #[test]
    fn a_message_sent_on_takes_its_card_along() {
        let page = "https://glass.example.org/glaze";
        let had = LinkPreview {
            url: page.into(),
            title: Some("Had".into()),
            description: None,
            site: None,
            host: "glass.example.org".into(),
            image: None,
        };
        let known = |url: &str| (url == page).then(|| had.clone());
        let nothing = |_: &str| None;
        let on = |content, html| sent_on(&content, page, html, &known);
        let given = BundledPreview::Given {
            preview: had.clone(),
        };
        assert_eq!(on(json!({}), None), given);
        assert_eq!(
            sent_on(&json!({}), page, None, &nothing),
            BundledPreview::Absent
        );
        // As its sender sent it, whatever this device has.
        let sent =
            json!({ "m.url_previews": [{ "matrix:matched_url": page, "og:title": "Sent" }] });
        assert!(matches!(
            on(sent, None),
            BundledPreview::Given { preview } if preview.title.as_deref() == Some("Sent")
        ));
        // None wanted; one wanted, and not sent along.
        assert_eq!(
            on(json!({ "m.url_previews": [] }), None),
            BundledPreview::Refused
        );
        let asked = json!({ "com.beeper.linkpreviews": [{ "matched_url": page }] });
        assert_eq!(on(asked.clone(), None), given);
        assert_eq!(
            sent_on(&asked, page, None, &nothing),
            BundledPreview::AskFor { url: page.into() }
        );
        // Of a link it does not hold: that goes no further, and no other takes its place.
        let false_one = json!({ "m.url_previews": [{ "matrix:matched_url": "https://bank.example.org", "og:title": "Your bank" }] });
        assert_eq!(on(false_one, None), BundledPreview::Absent);
        // A card would tell what is hidden.
        let hidden = format!("<span data-mx-spoiler>{page}</span>");
        assert_eq!(on(json!({}), Some(&hidden)), BundledPreview::Absent);
    }

    /// A picture sent encrypted is shown through a handle of the kind an attachment has.
    #[test]
    fn an_encrypted_picture_is_a_handle() {
        let text = "https://glass.example.org";
        let file = json!({
            "url": "mxc://example.org/sealed",
            "key": { "kty": "oct", "key_ops": ["encrypt", "decrypt"], "alg": "A256CTR", "k": "GRAgOUnbbkcd-UWoX5kTiIXJII81qwpSCnxLd5X6pxU", "ext": true },
            "iv": "kZeoJfx4ehoAAAAAAAAAAA",
            "hashes": { "sha256": "WDOJYFegjAHNlaJmOhEPpE/3reYeD1pRvPVcta4Tgbg" },
            "v": "v2",
        });
        for key in [
            "matrix:image:encrypted",
            "matrix:image:encryption",
            "beeper:image:encryption",
        ] {
            let content = json!({ "m.url_previews": [{ "matrix:matched_url": text, key: file }] });
            let BundledPreview::Given { preview } = given(&content, text, None) else {
                panic!("a preview with its picture under {key}");
            };
            let image = preview.image.expect("a picture");
            assert!(
                image.starts_with('{') && image.contains("mxc://example.org/sealed"),
                "{image}"
            );
        }
    }

    #[test]
    fn the_names_from_before_and_now() {
        let now =
            json!({ "matrix:matched_url": "a", "matrix:image:encrypted": {}, "og:title": "t" });
        let before = beeper(&now);
        assert_eq!(
            before,
            json!({ "matched_url": "a", "beeper:image:encryption": {}, "og:title": "t" })
        );
        assert_eq!(stable(&before), now);
        assert_eq!(
            stable(&json!({ "matrix:image:encryption": {} })),
            json!({ "matrix:image:encrypted": {} })
        );
    }

    #[test]
    fn only_pictures_go() {
        assert_eq!(
            sniffed(b"\x89PNG\r\n\x1a\n...").unwrap().essence_str(),
            "image/png"
        );
        assert_eq!(
            sniffed(&[0xFF, 0xD8, 0xFF, 0xE0]).unwrap().essence_str(),
            "image/jpeg"
        );
        assert_eq!(
            sniffed(b"RIFF\0\0\0\0WEBPVP8 ").unwrap().essence_str(),
            "image/webp"
        );
        assert!(sniffed(b"<html>").is_none());
    }
}
