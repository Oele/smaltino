//! A forwarded file is a file of its own (`src/forwarding.rs`): fetched, and sent into each
//! room anew with all that was said of it. End-to-end tests against a lab homeserver, some with
//! a proxy between them that makes chosen requests go wrong (`scripts/lab-proxy.py`).
//!
//! They run like the tests in `lab.rs`, when `SMALTINO_LAB_URL` is set, and need `python3`.

use std::{collections::BTreeSet, io::Cursor, time::Duration};

use matrix_sdk::ruma::{RoomId, events::room::MediaSource};
use serde_json::{Value, json};
use smaltino_core::{
    App, Error, EventBody, MediaKind, NotSent, RoomSummary, SentTo, StoreConfig, TimelineHandle,
    TimelineItem,
};
use tokio::{sync::watch, time::timeout};

mod common;
use common::{
    Proxy, channel, collecting, find, has_text, is_sent, lab_url, register, syncing, text_of,
    token, wait_for, wait_until_known,
};

const PICTURE: &[u8] = include_bytes!("../../../tests/fixtures/picture.png");
/// One second of a tone.
const TONE: &[u8] = include_bytes!("../../../tests/fixtures/tone.ogg");

/// What a message gets that was forwarded: where it was first written (`forwards.rs`).
const MARK: &str = "com.famedly.app.forwarded";

/// Fetching a file from the server, and putting one up, as the `path` of a proxy rule.
const DOWNLOAD: &str = "/media/(v3/)?download/";
const UPLOAD: &str = "/media/v3/upload";

/// Two people with rooms together: `from` forwards, and `to` reads what comes.
struct Two {
    from: App,
    to: App,
    to_rooms: watch::Receiver<Vec<RoomSummary>>,
    _subscriptions: [smaltino_core::RoomListHandle; 2],
    _dir: tempfile::TempDir,
}

impl Two {
    /// Signs in `from` at `url` (the lab server, or a proxy before it), and `to` at the lab
    /// server itself.
    async fn new(lab: &str, url: &str, from: &str, to: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = StoreConfig {
            base: dir.path().to_str().unwrap().to_owned(),
            key: None,
        };
        register(lab, from, "forwarding-secret-1").await;
        register(lab, to, "forwarding-secret-1").await;
        let (from, from_sub, _) = syncing(&store, url, from, "forwarding-secret-1").await;
        let (to, to_sub, to_rooms) = syncing(&store, lab, to, "forwarding-secret-1").await;
        Self {
            from,
            to,
            to_rooms,
            _subscriptions: [from_sub, to_sub],
            _dir: dir,
        }
    }

    /// A new room of `from`'s that `to` is in.
    async fn room(&mut self, name: &str, encrypted: bool) -> String {
        let guests = [self.to.user_id().to_owned()];
        let made = (self.from).create_room(Some(name), &guests, encrypted, None);
        let room = made.await.unwrap();
        wait_for(
            &mut self.to_rooms,
            &format!("the invitation to {name}"),
            |rooms| find(rooms, &room).map(|_| ()),
        )
        .await;
        self.to.join_room(&room).await.unwrap();
        if encrypted {
            wait_until_known(&self.from, &self.to).await;
        }
        room
    }
}

/// A conversation that `app` has open, with what it shows.
async fn open(app: &App, room: &str) -> (TimelineHandle, watch::Receiver<Vec<TimelineItem>>) {
    let (on_items, items) = channel::<Vec<TimelineItem>>();
    (app.open_timeline(room, on_items).await.unwrap(), items)
}

/// Sends a message with this content as another app writes it, and gives its event ID.
async fn send(app: &App, room: &str, content: &Value) -> String {
    let room = app.client().get_room(&RoomId::parse(room).unwrap());
    let sent = room
        .unwrap()
        .send_raw("m.room.message", content.clone())
        .await;
    sent.unwrap().response.event_id.to_string()
}

/// Puts a file up as another app does, encrypted or not, and gives where it is, as a content
/// says it: with `before` in front of the key.
async fn put_up(app: &App, bytes: &[u8], mime: &str, sealed: bool, before: &str) -> Value {
    let client = app.client();
    if sealed {
        let mut bytes = Cursor::new(bytes);
        let file = client.upload_encrypted_file(&mut bytes).await.unwrap();
        json!({ format!("{before}file"): file })
    } else {
        let media = client.media();
        let up = media.upload(&mime.parse().unwrap(), bytes.to_vec(), None);
        json!({ format!("{before}url"): up.await.unwrap().content_uri })
    }
}

/// `into` with the members of `more` as well.
fn with(mut into: Value, more: Value) -> Value {
    let Value::Object(more) = more else {
        panic!("not an object: {more}");
    };
    into.as_object_mut().unwrap().extend(more);
    into
}

/// The content of a message as it can be read in the conversation it is in.
async fn content(timeline: &TimelineHandle, id: &str) -> Value {
    let source = timeline.event_source(id).await.unwrap();
    let event: Value =
        serde_json::from_str(source.decrypted.as_ref().unwrap_or(&source.original)).unwrap();
    event["content"].clone()
}

/// `content` without what says where its files are, and those addresses: each with whether the
/// file there is encrypted.
fn addresses(mut content: Value) -> (Value, Vec<(String, bool)>) {
    let mut found = Vec::new();
    let mut take = |from: &mut Value, before: &str| {
        let Some(from) = from.as_object_mut() else {
            return;
        };
        if let Some(url) = from.remove(&format!("{before}url")) {
            found.push((url.as_str().unwrap().to_owned(), false));
        }
        if let Some(file) = from.remove(&format!("{before}file")) {
            found.push((file["url"].as_str().unwrap().to_owned(), true));
        }
    };
    take(&mut content, "");
    take(&mut content["info"], "thumbnail_");
    if content["info"].is_null() {
        content.as_object_mut().unwrap().remove("info");
    }
    (content, found)
}

/// The messages with a file that are on the server, oldest first: what each goes under in the
/// conversation, what the file is called, and where it and its small version can be had.
fn files(items: &[TimelineItem]) -> Vec<(String, String, String, Option<String>)> {
    items
        .iter()
        .filter_map(|item| match item {
            TimelineItem::Event {
                id,
                event_id: Some(_),
                body:
                    EventBody::Media {
                        filename,
                        source,
                        thumbnail,
                        ..
                    },
                ..
            } => Some((
                id.clone(),
                filename.clone(),
                source.clone(),
                thumbnail.clone(),
            )),
            _ => None,
        })
        .collect()
}

/// Waits until the messages `events` are in the conversation, and gives what they go under in
/// it, to be forwarded by.
async fn shown(items: &mut watch::Receiver<Vec<TimelineItem>>, events: &[String]) -> Vec<String> {
    wait_for(items, "what is to be forwarded", |items| {
        let under = |event: &String| {
            items.iter().find_map(|item| match item {
                TimelineItem::Event {
                    id,
                    event_id: Some(of),
                    ..
                } if of == event => Some(id.clone()),
                _ => None,
            })
        };
        events.iter().map(under).collect()
    })
    .await
}

/// Pictures, a picture sent as a file, a video and a voice message, forwarded to two rooms at
/// once, one encrypted and one not, from one that is and from one that is not: each room has its
/// own file and its own small version of it, encrypted where the room is, and the message says of
/// it all that the original did, also what this app does not know. They open for someone who was
/// never in the room they came from, after whoever forwarded them has left it.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn a_file_goes_on_with_all_that_was_said_of_it() {
    let Some(lab) = lab_url() else { return };
    let run = common::run();
    let (from, to) = (format!("doortje{run}"), format!("ruben{run}"));
    let mut two = Two::new(&lab, &lab, &from, &to).await;
    let sealed = two.room("Sealed", true).await;
    let plain = two.room("Plain", false).await;
    let (sealed_read, mut sealed_items) = open(&two.to, &sealed).await;
    let (plain_read, mut plain_items) = open(&two.to, &plain).await;

    let (picture, tone) = (PICTURE.len(), TONE.len());
    let mut everywhere = BTreeSet::new();
    let mut already = 0;
    for encrypted in [true, false] {
        let first = two.from.create_room(Some("First"), &[], encrypted, None);
        let first = first.await.unwrap();
        let small = json!({ "w": 60, "h": 45, "mimetype": "image/png", "size": picture });
        let said = [
            json!({
                "msgtype": "m.image", "filename": "kiln.png", "body": "the **hot** one",
                "format": "org.matrix.custom.html",
                "formatted_body": "the <strong>hot</strong> one",
                "info": {
                    "w": 64, "h": 48, "mimetype": "image/png", "size": picture,
                    "xyz.amorgan.blurhash": "LEHV6nWB2yk8pyo0adR*.7kCMdnj",
                    "org.matrix.msc4230.is_animated": true,
                    "org.example.focus": { "x": 3, "y": [4] },
                    "thumbnail_info": with(small.clone(), json!({ "org.example.of": "edge" })),
                },
                "page.codeberg.everypizza.msc4193.spoiler": true,
                "page.codeberg.everypizza.msc4193.spoiler.reason": "the glaze",
            }),
            // Sent as a file, though it is a picture.
            json!({
                "msgtype": "m.file", "body": "drawing.png",
                "info": { "mimetype": "image/png", "size": picture, "thumbnail_info": small },
            }),
            // (Not a video that plays; nobody looks at that here.)
            json!({
                "msgtype": "m.video", "body": "turning.mp4",
                "info": {
                    "w": 64, "h": 48, "duration": 2100, "mimetype": "video/mp4", "size": picture,
                },
                "org.interferolog.circle": true,
            }),
            json!({
                "msgtype": "m.audio", "body": "Voice message",
                "info": { "duration": 1000, "mimetype": "application/ogg", "size": tone },
                "org.matrix.msc1767.audio": { "duration": 1000, "waveform": [12, 512, 1024] },
                "org.matrix.msc3245.voice": {},
            }),
        ];
        let mut ids = Vec::new();
        for (at, said) in said.iter().enumerate() {
            let bytes = if at == 3 { TONE } else { PICTURE };
            let mime = said["info"]["mimetype"].as_str().unwrap();
            let file = put_up(&two.from, bytes, mime, encrypted, "").await;
            let mut content = with(said.clone(), file);
            if said["info"]["thumbnail_info"].is_object() {
                let small = put_up(&two.from, PICTURE, "image/png", encrypted, "thumbnail_").await;
                content["info"] = with(content["info"].clone(), small);
            }
            let (_, own) = addresses(content.clone());
            everywhere.extend(own.into_iter().map(|(address, _)| address));
            ids.push(send(&two.from, &first, &content).await);
        }
        let (timeline, mut items) = open(&two.from, &first).await;
        let chosen = shown(&mut items, &ids).await;

        let (on_sent, told) = collecting::<SentTo>();
        let sent = timeline
            .forward_to_rooms(&chosen, &[sealed.clone(), plain.clone()], on_sent)
            .await;
        assert!(sent.iter().all(|sent| sent.sent), "{sent:?}");
        assert_eq!(told.borrow().len(), 2);
        // Nobody of those who read them has this room; now whoever forwarded them neither.
        two.from.leave_room(&first).await.unwrap();

        for (read, items, room_sealed) in [
            (&sealed_read, &mut sealed_items, true),
            (&plain_read, &mut plain_items, false),
        ] {
            let what = format!("the four, sealed there: {encrypted}, here: {room_sealed}");
            let came = wait_for(items, &what, |items| {
                let came = files(items);
                (came.len() == already + 4).then(|| came[already..].to_vec())
            })
            .await;
            for (at, (event, _, source, small)) in came.iter().enumerate() {
                let mut content = content(read, event).await;
                let mark = content.as_object_mut().unwrap().remove(MARK);
                assert_eq!(mark.expect("the mark")["event_id"], ids[at].as_str());
                let (rest, own) = addresses(content);
                assert_eq!(rest, said[at], "{what}");
                assert_eq!(own.len(), if at < 2 { 2 } else { 1 }, "{what}: {own:?}");
                for (address, sealed) in own {
                    assert_eq!(sealed, room_sealed, "{what}: {address}");
                    assert!(everywhere.insert(address.clone()), "{address} once more");
                }
                let bytes = two.to.media(source).await.unwrap();
                assert!(
                    bytes == if at == 3 { TONE } else { PICTURE },
                    "{what}, {at}"
                );
                if let Some(small) = small {
                    assert!(
                        two.to.media(small).await.unwrap() == PICTURE,
                        "{what}, {at}"
                    );
                }
            }
        }
        already += 4;
    }
    // Nine files and small ones were sent as they were, and the twelve of the first two rounds
    // came to two rooms each.
    assert_eq!(everywhere.len(), 2 * 6 + 2 * 2 * 6);

    // What it looks like: a voice message with how loud it is, and a picture as a file.
    let looks = plain_items.borrow().clone();
    let looks = |name: &str| {
        looks.iter().find_map(|item| match item {
            TimelineItem::Event { body, .. } => match body {
                EventBody::Media { filename, .. } if filename == name => Some(body.clone()),
                _ => None,
            },
            _ => None,
        })
    };
    assert!(matches!(
        looks("Voice message"),
        Some(EventBody::Media { media: MediaKind::Audio, voice: true, waveform, duration: Some(1000), .. })
            if waveform == [12, 512, 1024]
    ));
    assert!(matches!(
        looks("drawing.png"),
        Some(EventBody::Media {
            media: MediaKind::File,
            thumbnail: Some(_),
            ..
        })
    ));
}

/// Several files sent as one message are forwarded as one, each file of it a file of its own:
/// encrypted in the room that is, with what was said of each and of them all.
#[tokio::test(flavor = "multi_thread")]
async fn a_gallery_goes_on_with_files_of_its_own() {
    let Some(lab) = lab_url() else { return };
    let run = common::run();
    let (from, to) = (format!("everdien{run}"), format!("floris{run}"));
    let mut two = Two::new(&lab, &lab, &from, &to).await;
    let rooms = [
        two.room("Sealed", true).await,
        two.room("Plain", false).await,
    ];
    let first = two.from.create_room(Some("First"), &[], true, None);
    let first = first.await.unwrap();

    let said = [
        json!({
            "itemtype": "m.image", "body": "morning.png",
            "info": {
                "w": 64, "h": 48, "org.example.focus": 1,
                "thumbnail_info": { "w": 60, "h": 45, "mimetype": "image/png" },
            },
        }),
        json!({
            "itemtype": "m.file", "filename": "tides.pdf", "body": "for *today*",
            "format": "org.matrix.custom.html", "formatted_body": "for <em>today</em>",
        }),
    ];
    let mut items = Vec::new();
    let mut everywhere = BTreeSet::new();
    for (said, bytes) in said.iter().zip([PICTURE, TONE]) {
        let mut item = with(
            said.clone(),
            put_up(&two.from, bytes, "image/png", true, "").await,
        );
        if said["info"].is_object() {
            let small = put_up(&two.from, PICTURE, "image/png", true, "thumbnail_").await;
            item["info"] = with(item["info"].clone(), small);
        }
        everywhere.extend(addresses(item.clone()).1.into_iter().map(|(at, _)| at));
        items.push(item);
    }
    let whole = json!({ "msgtype": "dm.filament.gallery", "body": "the harbour" });
    let id = with(whole.clone(), json!({ "itemtypes": items }));
    let id = send(&two.from, &first, &id).await;
    let (timeline, mut items) = open(&two.from, &first).await;
    let gallery = |items: &Vec<TimelineItem>| {
        items.iter().find_map(|item| match item {
            TimelineItem::Event {
                id,
                event_id: Some(_),
                body: EventBody::Gallery { files, .. },
                ..
            } => Some((id.clone(), files.clone())),
            _ => None,
        })
    };
    let chosen = shown(&mut items, &[id]).await;
    let sent = timeline
        .forward_to_rooms(&chosen, &rooms, Box::new(|_| {}))
        .await;
    assert!(sent.iter().all(|sent| sent.sent), "{sent:?}");

    for (room, sealed) in rooms.iter().zip([true, false]) {
        let (read, mut items) = open(&two.to, room).await;
        let (event, files) = wait_for(&mut items, "the gallery", gallery).await;
        let mut content = content(&read, &event).await;
        let content = content.as_object_mut().unwrap();
        assert!(content.remove(MARK).is_some());
        let own = content.remove("itemtypes").unwrap();
        assert_eq!(Value::Object(content.clone()), whole);
        let mut all = Vec::new();
        for (item, said) in own.as_array().unwrap().iter().zip(&said) {
            let (rest, own) = addresses(item.clone());
            assert_eq!(&rest, said);
            all.extend(own);
        }
        assert_eq!(all.len(), 3, "{all:?}");
        for (address, encrypted) in all {
            assert_eq!(encrypted, sealed);
            assert!(everywhere.insert(address.clone()), "{address} once more");
        }
        for (file, bytes) in files.iter().zip([PICTURE, TONE]) {
            let EventBody::Media { source, .. } = file else {
                panic!("not a file: {file:?}");
            };
            assert!(two.to.media(source).await.unwrap() == bytes);
        }
    }
}

/// A file that the server does not have (any more) goes nowhere, and neither does what was
/// chosen with it: each room says that it could not be fetched. Nothing says where it was. One
/// whose small version alone is gone goes without that.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_that_cannot_be_fetched_goes_nowhere() {
    let Some(lab) = lab_url() else { return };
    let run = common::run();
    let (from, to) = (format!("sjoerd{run}"), format!("tamar{run}"));
    let mut two = Two::new(&lab, &lab, &from, &to).await;
    let sealed = two.room("Sealed", true).await;
    let plain = two.room("Plain", false).await;
    let first = two.from.create_room(Some("First"), &[], false, None);
    let first = first.await.unwrap();

    let server = two.from.user_id().split_once(':').unwrap().1.to_owned();
    let gone = format!("mxc://{server}/nothinghere{run}");
    let words = send(
        &two.from,
        &first,
        &json!({ "msgtype": "m.text", "body": "with a file" }),
    )
    .await;
    let lost = json!({ "msgtype": "m.file", "body": "lost.pdf", "url": gone });
    let lost = send(&two.from, &first, &lost).await;
    let file = put_up(&two.from, PICTURE, "image/png", false, "").await;
    let without = with(
        json!({
            "msgtype": "m.image", "body": "without.png",
            "info": {
                "w": 64, "h": 48, "thumbnail_url": gone,
                "thumbnail_info": { "w": 32, "h": 24, "mimetype": "image/png" },
            },
        }),
        file,
    );
    let without = send(&two.from, &first, &without).await;
    let (timeline, mut items) = open(&two.from, &first).await;
    let chosen = shown(&mut items, &[words, lost, without]).await;

    let rooms = [sealed.clone(), plain.clone()];
    let sent = timeline
        .forward_to_rooms(&chosen[..2], &rooms, Box::new(|_| {}))
        .await;
    for sent in &sent {
        assert_eq!(sent.why, Some(NotSent::NotFetched), "{sent:?}");
        assert!(!sent.sent && sent.waiting.is_empty(), "{sent:?}");
    }
    let alone = timeline.forward(&chosen[1], &plain).await;
    assert!(matches!(alone, Err(Error::FileNotFetched(_))), "{alone:?}");

    let sent = timeline
        .forward_to_rooms(&chosen[2..], &rooms, Box::new(|_| {}))
        .await;
    assert!(sent.iter().all(|sent| sent.sent), "{sent:?}");
    for room in &rooms {
        let (read, mut items) = open(&two.to, room).await;
        let came = wait_for(&mut items, "the picture", |items| {
            let came = files(items);
            (!came.is_empty()).then_some(came)
        })
        .await;
        assert_eq!(came.len(), 1, "{came:?}");
        assert_eq!((came[0].1.as_str(), &came[0].3), ("without.png", &None));
        assert!(has_text(&items.borrow(), "with a file").is_none());
        let info = &content(&read, &came[0].0).await["info"];
        assert_eq!(info["thumbnail_info"], Value::Null, "{info}");
        assert_eq!(
            (&info["w"], &info["size"]),
            (&json!(64), &json!(PICTURE.len()))
        );
    }
}

/// A file that takes long to be fetched holds up nothing that is written in the room it goes to,
/// and it still goes when whoever forwarded it has left the conversation. Without a connection it
/// is said that there is none, and nothing waits anywhere. Where the file is at hand, it is in the
/// room at once, waits there for the connection, and goes when there is one: once.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn a_file_is_forwarded_over_a_slow_connection_and_a_lost_one() {
    let Some(lab) = lab_url() else { return };
    let run = common::run();
    let proxy = Proxy::start(&lab);
    let (from, to) = (format!("willemijn{run}"), format!("youri{run}"));
    let mut two = Two::new(&lab, proxy.url(), &from, &to).await;
    let first = two.room("First", false).await;
    let next = two.room("Next", true).await;
    let mut ids = Vec::new();
    for name in ["slow.png", "never.png", "held.png"] {
        let file = put_up(&two.to, PICTURE, "image/png", false, "").await;
        let said = with(json!({ "msgtype": "m.image", "body": name }), file);
        ids.push(send(&two.to, &first, &said).await);
    }
    let (timeline, mut items) = open(&two.from, &first).await;
    let ids = shown(&mut items, &ids).await;
    let there = files(&items.borrow());
    let (next_open, mut next_items) = open(&two.from, &next).await;
    let (_next_read, mut next_read) = open(&two.to, &next).await;

    // Held up on its way here: what is written in the room meanwhile goes before it.
    let download = json!({ "path": DOWNLOAD, "token": token(&two.from) });
    let slow = with(download.clone(), json!({ "action": "stall" }));
    let slow = proxy.add(&slow).await;
    let to_next = [next.clone()];
    {
        let mut going = Box::pin(timeline.forward_to_rooms(&ids[..1], &to_next, Box::new(|_| {})));
        let soon = timeout(Duration::from_secs(2), going.as_mut()).await;
        assert!(soon.is_err(), "{soon:?} before the file was here");
        next_open.send_text("while it is fetched").await.unwrap();
        wait_for(&mut next_items, "the words sent", |items| {
            is_sent(items, "while it is fetched")
        })
        .await;
        assert_eq!(files(&next_items.borrow()), [], "not in the room yet");
    }
    // (Whoever waited for it does no more; the file is still on its way.)
    proxy.remove(slow).await;
    wait_for(&mut next_read, "the slow one", |items| {
        let words = (items.iter()).position(|item| text_of(item) == Some("while it is fetched"))?;
        (files(&items[words..]).first()?.1 == "slow.png").then_some(())
    })
    .await;

    // No connection for one that is not here: said so, and it is nowhere.
    let offline = with(download, json!({ "action": "fail" }));
    let offline = proxy.add(&offline).await;
    let sent = timeline
        .forward_to_rooms(&ids[1..2], &to_next, Box::new(|_| {}))
        .await;
    assert_eq!(sent[0].why, Some(NotSent::NoConnection), "{sent:?}");
    assert!(sent[0].waiting.is_empty(), "{sent:?}");
    proxy.remove(offline).await;

    // Looked at before, it is at hand: it is in the room though it cannot go up yet.
    two.from.media(&there[2].2).await.unwrap();
    let up = json!({ "path": UPLOAD, "token": token(&two.from), "action": "fail" });
    let up = proxy.add(&up).await;
    let mut going = Box::pin(timeline.forward_to_rooms(&ids[2..], &to_next, Box::new(|_| {})));
    let soon = timeout(Duration::from_secs(1), going.as_mut()).await;
    assert!(soon.is_err(), "{soon:?} without a connection");
    let shown = |items: &Vec<TimelineItem>| {
        items.iter().find_map(|item| match item {
            TimelineItem::Event {
                event_id: None,
                body: EventBody::Media { filename, .. },
                ..
            } => (filename == "held.png").then_some(()),
            _ => None,
        })
    };
    wait_for(&mut next_items, "it waiting in the room", shown).await;
    proxy.remove(up).await;
    let sent = going.await;
    assert!(sent[0].sent, "{sent:?}");
    let came = wait_for(&mut next_read, "it, once", |items| {
        let came = files(items);
        (came.last()?.1 == "held.png").then_some(came)
    })
    .await;
    let names: Vec<_> = came.iter().map(|file| file.1.as_str()).collect();
    assert_eq!(names, ["slow.png", "held.png"]);
}

/// What was forwarded and could not go up yet is in the queue's keeping, not in that of the app
/// that forwarded it: started again it sends it, once to each room, encrypted where the room is,
/// with its small version and all that was said of it.
#[tokio::test(flavor = "multi_thread")]
async fn a_forwarded_file_that_waits_goes_after_a_new_start() {
    let Some(lab) = lab_url() else { return };
    let run = common::run();
    let proxy = Proxy::start(&lab);
    let (from, to) = (format!("wiebe{run}"), format!("yrsa{run}"));
    let mut two = Two::new(&lab, proxy.url(), &from, &to).await;
    let first = two.room("First", false).await;
    let rooms = [
        two.room("Plain", false).await,
        two.room("Sealed", true).await,
    ];
    let said = json!({
        "msgtype": "m.image", "filename": "kiln.png", "body": "the hot one",
        "info": {
            "w": 64, "h": 48, "mimetype": "image/png", "size": PICTURE.len(),
            "org.example.focus": { "x": 3, "y": [4] },
            "thumbnail_info": { "w": 60, "h": 45, "mimetype": "image/png", "size": PICTURE.len() },
        },
        "page.codeberg.everypizza.msc4193.spoiler": true,
    });
    let file = put_up(&two.to, PICTURE, "image/png", false, "").await;
    let small = put_up(&two.to, PICTURE, "image/png", false, "thumbnail_").await;
    let mut content = with(said.clone(), file);
    content["info"] = with(content["info"].clone(), small);
    let written = send(&two.to, &first, &content).await;

    // At hand, and with no way up: it waits in both rooms.
    let (timeline, mut items) = open(&two.from, &first).await;
    let chosen = shown(&mut items, std::slice::from_ref(&written)).await;
    let (_, _, whole, small) = files(&items.borrow())[0].clone();
    two.from.media(&whole).await.unwrap();
    two.from.media(&small.unwrap()).await.unwrap();
    let up = json!({ "path": UPLOAD, "token": token(&two.from), "action": "fail" });
    let up = proxy.add(&up).await;
    let mut going = Box::pin(timeline.forward_to_rooms(&chosen, &rooms, Box::new(|_| {})));
    let soon = timeout(Duration::from_secs(1), going.as_mut()).await;
    assert!(soon.is_err(), "{soon:?} without a connection");
    let waiting = |items: &Vec<TimelineItem>| {
        items.iter().find_map(|item| match item {
            TimelineItem::Event {
                event_id: None,
                body: EventBody::Media { filename, .. },
                ..
            } => (filename == "kiln.png").then_some(()),
            _ => None,
        })
    };
    for room in &rooms {
        let (_open, mut items) = open(&two.from, room).await;
        wait_for(&mut items, "it waiting in the room", waiting).await;
    }

    // The app goes, and is started again with a connection.
    drop(going);
    drop(timeline);
    let Two {
        from,
        to,
        _subscriptions: [from_sub, _to_sub],
        _dir,
        ..
    } = two;
    let session = from.session().clone();
    drop(from_sub);
    from.put_away().await.unwrap();
    drop(from);
    proxy.remove(up).await;
    let from = App::restore(session, None).await.unwrap();
    from.start_sync().await;

    let mut everywhere: BTreeSet<_> = addresses(content).1.into_iter().map(|own| own.0).collect();
    for (room, room_sealed) in rooms.iter().zip([false, true]) {
        let (read, mut items) = open(&to, room).await;
        let (event, _, source, small) = wait_for(&mut items, "it, in the room", |items| {
            files(items).first().cloned()
        })
        .await;
        let mut came = self::content(&read, &event).await;
        let mark = came.as_object_mut().unwrap().remove(MARK);
        assert_eq!(mark.expect("the mark")["event_id"], written.as_str());
        let (rest, own) = addresses(came);
        assert_eq!(rest, said, "sealed: {room_sealed}");
        assert_eq!(own.len(), 2, "{own:?}");
        for (address, sealed) in own {
            assert_eq!(sealed, room_sealed, "{address}");
            assert!(everywhere.insert(address.clone()), "{address} once more");
        }
        for source in [source, small.unwrap()] {
            assert!(to.media(&source).await.unwrap() == PICTURE);
        }
        // (Words after it: had it gone twice, the second would be there before them.)
        let (after, _items) = open(&from, room).await;
        after.send_text("and that was it").await.unwrap();
        wait_for(&mut items, "the words after it", |items| {
            has_text(items, "and that was it")
        })
        .await;
        assert_eq!(files(&items.borrow()).len(), 1, "sealed: {room_sealed}");
    }
}

/// A file that is larger than the server takes, or than is held here at once, is refused by
/// what its message says of it: it is not fetched, and nothing is queued in any room.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_that_is_too_large_is_not_even_fetched() {
    let Some(lab) = lab_url() else { return };
    let run = common::run();
    let proxy = Proxy::start(&lab);
    // The server takes files of up to 5 MB, and then says nothing of it.
    let limit = json!({ "path": "/media/config", "action": "answer", "json": { "m.upload.size": 5_000_000 } });
    let limit = proxy.add(&limit).await;
    let (from, to) = (format!("zeger{run}"), format!("noortje{run}"));
    let mut two = Two::new(&lab, proxy.url(), &from, &to).await;
    let first = two.room("First", false).await;
    let next = two.room("Next", false).await;
    let mut ids = Vec::new();
    for size in [5_000_001_u64, 1 << 40] {
        let file = put_up(&two.to, PICTURE, "image/png", false, "").await;
        let said = json!({ "msgtype": "m.file", "body": "large.bin", "info": { "size": size } });
        ids.push(send(&two.to, &first, &with(said, file)).await);
    }
    let (timeline, mut items) = open(&two.from, &first).await;
    let chosen = shown(&mut items, &ids).await;
    let (_next_open, next_items) = open(&two.from, &next).await;

    let to_next = [next.clone()];
    let sent = timeline
        .forward_to_rooms(&chosen[..1], &to_next, Box::new(|_| {}))
        .await;
    assert_eq!(sent[0].why, Some(NotSent::TooLarge), "{sent:?}");
    // A server that names no limit: what this device holds is one.
    proxy.remove(limit).await;
    let silent = json!({ "path": "/media/config", "action": "answer", "status": 404, "json": { "errcode": "M_UNRECOGNIZED" } });
    proxy.add(&silent).await;
    let (from, _sub, mut rooms) = {
        let dir = tempfile::tempdir().unwrap();
        let store = StoreConfig {
            base: dir.keep().to_str().unwrap().to_owned(),
            key: None,
        };
        syncing(&store, proxy.url(), &from, "forwarding-secret-1").await
    };
    wait_for(&mut rooms, "the rooms on the new device", |rooms| {
        [&first, &next]
            .map(|room| find(rooms, room))
            .iter()
            .all(Option::is_some)
            .then_some(())
    })
    .await;
    let (timeline, mut items) = open(&from, &first).await;
    let chosen = shown(&mut items, &ids).await;
    let sent = timeline
        .forward_to_rooms(&chosen[1..], &to_next, Box::new(|_| {}))
        .await;
    assert_eq!(sent[0].why, Some(NotSent::TooLargeHere), "{sent:?}");

    assert_eq!(files(&next_items.borrow()), []);
    let fetched = proxy.log(&json!({ "path": DOWNLOAD })).await;
    assert!(fetched.is_empty(), "{fetched:?}");
}

/// What is much to hold for all the rooms at once goes to one after another, each with a file
/// of its own, and it was fetched once.
#[tokio::test(flavor = "multi_thread")]
async fn a_large_file_goes_to_one_room_after_another() {
    const ROOMS: usize = 4;
    let Some(lab) = lab_url() else { return };
    let run = common::run();
    let proxy = Proxy::start(&lab);
    let (from, to) = (format!("bartel{run}"), format!("coosje{run}"));
    let mut two = Two::new(&lab, proxy.url(), &from, &to).await;
    let first = two.room("First", false).await;
    let mut rooms = Vec::new();
    for at in 0..ROOMS {
        rooms.push(two.room(&format!("Next {at}"), false).await);
    }
    // 17 MiB for each of four: over what goes side by side.
    let large = vec![7; 17 * 1024 * 1024];
    let file = put_up(&two.to, &large, "application/zip", false, "").await;
    let said = with(json!({ "msgtype": "m.file", "body": "glazes.zip" }), file);
    let id = send(&two.to, &first, &said).await;
    let (timeline, mut items) = open(&two.from, &first).await;
    let ids = shown(&mut items, &[id]).await;

    let mine = token(&two.from);
    let uploads = json!({ "path": UPLOAD, "token": mine });
    let held = proxy
        .add(&with(uploads.clone(), json!({ "action": "stall" })))
        .await;
    let mut going = Box::pin(timeline.forward_to_rooms(&ids, &rooms, Box::new(|_| {})));
    for round in 1..=ROOMS {
        // One is on its way, and stays the only one for as long as it is.
        let up = proxy.wait_for("it going up", &uploads, |up| {
            let held = up.iter().filter(|up| up.state == "held").count();
            (up.len() == round && held == 1).then_some(())
        });
        tokio::select! {
            () = up => {}
            sent = going.as_mut() => panic!("{sent:?} before it went up"),
        }
        let soon = timeout(Duration::from_secs(1), going.as_mut()).await;
        assert!(soon.is_err(), "{soon:?}");
        assert_eq!(proxy.log(&uploads).await.len(), round);
        proxy.release(held).await;
    }
    let sent = going.await;
    assert!(sent.iter().all(|sent| sent.sent), "{sent:?}");
    assert_eq!(proxy.log_settled(&uploads).await.len(), ROOMS);
    let fetched = proxy.log(&json!({ "path": DOWNLOAD, "token": mine })).await;
    assert_eq!(fetched.len(), 1, "{fetched:?}");

    let mut own = BTreeSet::new();
    for room in &rooms {
        let (_read, mut items) = open(&two.to, room).await;
        let came = wait_for(&mut items, "it", |items| files(items).pop()).await;
        assert!(two.to.media(&came.2).await.unwrap() == large);
        let source: MediaSource = serde_json::from_str(&came.2).unwrap();
        own.insert(match source {
            MediaSource::Plain(address) => address,
            MediaSource::Encrypted(file) => file.url,
        });
    }
    assert_eq!(own.len(), ROOMS);
}
