//! The files of a message that was deleted go from the homeserver too, where it can delete them
//! (`src/deleted_files.rs`). End-to-end tests against a lab homeserver, with a proxy before it
//! that says what was asked of it and can keep requests from it (`scripts/lab-proxy.py`).
//!
//! They run like the tests in `lab.rs`, when `SMALTINO_LAB_URL` is set, and need `python3`. On a
//! server that does not offer it (Synapse) each says that nothing is asked of it.

use std::{io::Cursor, time::Duration};

use matrix_sdk::{
    media::{MediaFormat, MediaRequestParameters},
    ruma::{RoomId, events::room::MediaSource},
};
use serde_json::{Value, json};
use smaltino_core::{
    App, Attachment, EventBody, SendState, StoreConfig, Thumbnail, TimelineHandle, TimelineItem,
};
use tokio::sync::watch;

mod common;
use common::{Proxy, advertises, channel, lab_url, register, syncing, wait_for, wait_until_known};

const PICTURE: &[u8] = include_bytes!("../../../tests/fixtures/picture.png");
const TONE: &[u8] = include_bytes!("../../../tests/fixtures/tone.ogg");

const PASSWORD: &str = "deleting-secret-1";

/// Asking the server to delete a file, and deleting a message, as the `path` of a proxy rule.
const DELETE: &str = "/org.matrix.msc2278/media/";
const REDACT: &str = "/redact/";

/// How long nothing is to be asked where nothing should be: well over what the app waits after a
/// deletion went out (a second) and after its sync began (four).
const NOTHING_FOR: Duration = Duration::from_secs(9);

/// Whether the server deletes files, as it says itself.
async fn deletes(lab: &str) -> bool {
    advertises(lab, "org.matrix.msc2278").await
}

fn store() -> (tempfile::TempDir, StoreConfig) {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().to_str().unwrap().to_owned();
    (dir, StoreConfig { base, key: None })
}

type Items = watch::Receiver<Vec<TimelineItem>>;

/// A conversation that `app` has open, with what it shows.
async fn open(app: &App, room: &str) -> (TimelineHandle, Items) {
    let (on_items, items) = channel::<Vec<TimelineItem>>();
    (app.open_timeline(room, on_items).await.unwrap(), items)
}

/// Puts a file up, encrypted or not: where it is, as a message says it with `before` in front of
/// the key, and its address.
async fn put_up(app: &App, bytes: &[u8], sealed: bool, before: &str) -> (Value, String) {
    let client = app.client();
    if sealed {
        let mut bytes = Cursor::new(bytes);
        let file = client.upload_encrypted_file(&mut bytes).await.unwrap();
        let address = file.url.to_string();
        (json!({ format!("{before}file"): file }), address)
    } else {
        let mime = "image/png".parse().unwrap();
        let up = client.media().upload(&mime, bytes.to_vec(), None).await;
        let address = up.unwrap().content_uri.to_string();
        (json!({ format!("{before}url"): address }), address)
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

/// A picture and its small version, both put up now: the content of its message, and where the
/// two are.
async fn picture(app: &App, name: &str, sealed: bool) -> (Value, [String; 2]) {
    let (whole, at) = put_up(app, PICTURE, sealed, "").await;
    let (small, small_at) = put_up(app, PICTURE, sealed, "thumbnail_").await;
    let info = with(json!({ "w": 64, "h": 48, "mimetype": "image/png" }), small);
    let content = with(
        json!({ "msgtype": "m.image", "body": name, "info": info }),
        whole,
    );
    (content, [at, small_at])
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

/// What the message `event` goes under in the conversation, once it is there.
async fn shown(items: &mut Items, event: &str) -> String {
    wait_for(items, "the message", |items| {
        items.iter().find_map(|item| match item {
            TimelineItem::Event {
                id,
                event_id: Some(of),
                ..
            } if of == event => Some(id.clone()),
            _ => None,
        })
    })
    .await
}

/// Whether the server has the file at `address`, asked past the app by the one who put it up.
async fn has(lab: &str, app: &App, address: &str) -> bool {
    let at = address.strip_prefix("mxc://").unwrap();
    let answer = reqwest::Client::new()
        .get(format!("{lab}/_matrix/client/v1/media/download/{at}"))
        .bearer_auth(common::token(app))
        .send()
        .await
        .unwrap();
    match answer.status().as_u16() {
        200 => true,
        404 => false,
        other => panic!("asked for {address}, the server said {other}"),
    }
}

/// Waits until none of `files` is on the server any more.
async fn wait_until_gone(lab: &str, app: &App, files: &[String]) {
    let started = std::time::Instant::now();
    for file in files {
        while has(lab, app, file).await {
            assert!(
                started.elapsed() < common::TIMEOUT,
                "{file} is still on the server"
            );
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }
    let took = started.elapsed().as_millis();
    eprintln!("{took:>6} ms  {} files gone", files.len());
}

/// Whether this device has the file at `address` in its cache. (Of one that is encrypted by its
/// address, which is what it is kept under.)
async fn is_cached(app: &App, source: &Value) -> bool {
    let source: MediaSource = serde_json::from_value(source.clone()).unwrap();
    let request = MediaRequestParameters {
        source,
        format: MediaFormat::File,
    };
    let media = app.client().media();
    let cached = media.get_cached_media_content(&request).await;
    cached.unwrap().is_some()
}

/// The files the server was asked to delete so far.
async fn asked(proxy: &Proxy) -> Vec<String> {
    let query = json!({ "method": "DELETE", "path": DELETE });
    let asked = proxy.log(&query).await.into_iter();
    asked
        .map(|passed| format!("mxc://{}", passed.path.split_once(DELETE).unwrap().1))
        .collect()
}

/// A picture, several files in one message, and a picture with a caption that was corrected to
/// one with another picture, all with their small versions: deleted, each is gone from the
/// server, and from this device. In a room that is encrypted and in one that is not. A server
/// that does not delete files is not asked to.
#[tokio::test(flavor = "multi_thread")]
async fn the_files_of_a_deleted_message_go_from_the_server() {
    let Some(lab) = lab_url() else { return };
    let deletes = deletes(&lab).await;
    let proxy = Proxy::start(&lab);
    let (_dir, store) = store();
    let name = format!("wissa{}", common::run());
    register(&lab, &name, PASSWORD).await;
    let (app, _rooms, _) = syncing(&store, proxy.url(), &name, PASSWORD).await;

    for sealed in [true, false] {
        let room = app.create_room(Some("Kiln"), &[], sealed, None).await;
        let room = room.unwrap();
        let (timeline, mut items) = open(&app, &room).await;

        let (single, single_at) = picture(&app, "one.png", sealed).await;
        let (first, first_at) = picture(&app, "first.png", sealed).await;
        let (tone, tone_at) = put_up(&app, TONE, sealed, "").await;
        let mut first = first;
        first["itemtype"] = first.as_object_mut().unwrap().remove("msgtype").unwrap();
        let second = with(json!({ "itemtype": "m.audio", "body": "tone.ogg" }), tone);
        let several = json!({
            "msgtype": "dm.filament.gallery", "body": "two", "itemtypes": [first, second],
        });
        let (before, before_at) = picture(&app, "before.png", sealed).await;
        let (after, after_at) = picture(&app, "after.png", sealed).await;

        let single_id = send(&app, &room, &single).await;
        let several_id = send(&app, &room, &several).await;
        let corrected_id = send(&app, &room, &before).await;
        let correction = with(
            after.clone(),
            json!({
                "m.new_content": after,
                "m.relates_to": { "rel_type": "m.replace", "event_id": corrected_id },
            }),
        );
        send(&app, &room, &correction).await;

        let source = single.get("file").cloned().map_or_else(
            || json!({ "url": single["url"] }),
            |file| json!({ "file": file }),
        );
        app.media(&source.to_string()).await.unwrap();
        assert!(is_cached(&app, &source).await);

        let files: Vec<String> = [single_at, first_at, before_at, after_at]
            .into_iter()
            .flatten()
            .chain([tone_at])
            .collect();
        for file in &files {
            assert!(has(&lab, &app, file).await, "{file} was not put up");
        }
        for event in [&single_id, &several_id, &corrected_id] {
            let id = shown(&mut items, event).await;
            timeline.delete(&id).await.unwrap();
        }

        if deletes {
            wait_until_gone(&lab, &app, &files).await;
        } else {
            tokio::time::sleep(NOTHING_FOR).await;
            assert_eq!(asked(&proxy).await, Vec::<String>::new());
            for file in &files {
                assert!(has(&lab, &app, file).await, "{file} went");
            }
        }
        assert!(!is_cached(&app, &source).await, "still in the cache");
    }
}

/// What the server is asked: only once it has the deletion of the message, which waits for
/// nothing here.
#[tokio::test(flavor = "multi_thread")]
async fn the_files_go_only_after_the_message() {
    let Some(lab) = lab_url() else { return };
    let deletes = deletes(&lab).await;
    let proxy = Proxy::start(&lab);
    let (_dir, store) = store();
    let name = format!("xandra{}", common::run());
    register(&lab, &name, PASSWORD).await;
    let (app, _rooms, _) = syncing(&store, proxy.url(), &name, PASSWORD).await;
    let room = app.create_room(Some("Kiln"), &[], true, None).await;
    let room = room.unwrap();
    let (timeline, mut items) = open(&app, &room).await;
    let (content, files) = picture(&app, "one.png", true).await;
    let event = send(&app, &room, &content).await;
    let id = shown(&mut items, &event).await;

    // The deletion does not get to the server.
    let stalled = proxy
        .add(&json!({ "action": "stall", "path": REDACT }))
        .await;
    let started = std::time::Instant::now();
    timeline.delete(&id).await.unwrap();
    assert!(started.elapsed() < Duration::from_secs(5));
    proxy
        .wait_for("the deletion", &json!({ "path": REDACT }), |seen| {
            (!seen.is_empty()).then_some(())
        })
        .await;
    tokio::time::sleep(NOTHING_FOR).await;
    assert_eq!(asked(&proxy).await, Vec::<String>::new());
    proxy.remove(stalled).await;

    if deletes {
        wait_until_gone(&lab, &app, &files).await;
        let mut asked = asked(&proxy).await;
        asked.sort();
        let mut files = files.to_vec();
        files.sort();
        assert_eq!(asked, files, "each once");
    } else {
        tokio::time::sleep(NOTHING_FOR).await;
        assert_eq!(asked(&proxy).await, Vec::<String>::new());
    }
}

/// A file that another message names as well, which was not deleted, stays: another one in an
/// encrypted room, where the server cannot tell, or one that waits to be sent. It goes with the
/// last of them.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_that_is_still_in_use_stays() {
    let Some(lab) = lab_url() else { return };
    let deletes = deletes(&lab).await;
    let proxy = Proxy::start(&lab);
    let (_dir, store) = store();
    let name = format!("yorick{}", common::run());
    register(&lab, &name, PASSWORD).await;
    let (app, _rooms, _) = syncing(&store, proxy.url(), &name, PASSWORD).await;
    let mut rooms = Vec::new();
    for name in ["Kiln", "Studio"] {
        let room = app.create_room(Some(name), &[], true, None).await;
        rooms.push(room.unwrap());
    }
    let (kiln, mut kiln_items) = open(&app, &rooms[0]).await;
    let (studio, mut studio_items) = open(&app, &rooms[1]).await;

    // The same file in both rooms, as other apps forward it; the first with a small version.
    let (content, files) = picture(&app, "shared.png", true).await;
    let mut forwarded = content.clone();
    let info = forwarded["info"].as_object_mut().unwrap();
    info.remove("thumbnail_file");
    let first = send(&app, &rooms[0], &content).await;
    let second = send(&app, &rooms[1], &forwarded).await;
    let id = shown(&mut kiln_items, &first).await;
    let other = shown(&mut studio_items, &second).await;
    kiln.delete(&id).await.unwrap();
    if deletes {
        // (The small version, which only this one had, shows that it was looked at.)
        wait_until_gone(&lab, &app, &files[1..]).await;
    }
    tokio::time::sleep(NOTHING_FOR).await;
    let expected = if deletes { &files[1..] } else { &[] };
    assert_eq!(asked(&proxy).await, expected);
    assert!(has(&lab, &app, &files[0]).await, "it is in the other room");

    // The other is deleted while the same file waits to be sent once more.
    let no_way_out = json!({ "action": "fail", "path": "/send/m.room.encrypted/" });
    let no_way_out = proxy.add(&no_way_out).await;
    let client = app.client();
    let room = client.get_room(&RoomId::parse(&rooms[0]).unwrap()).unwrap();
    room.send_queue()
        .send_raw(
            matrix_sdk::ruma::serde::Raw::from_json_string(forwarded.to_string()).unwrap(),
            "m.room.message".to_owned(),
        )
        .await
        .unwrap();
    studio.delete(&other).await.unwrap();
    tokio::time::sleep(NOTHING_FOR).await;
    assert_eq!(asked(&proxy).await, expected);
    assert!(has(&lab, &app, &files[0]).await, "it waits to be sent");

    // The last one is taken back before it is sent.
    let id = wait_for(&mut kiln_items, "what waits", |items| {
        items.iter().find_map(|item| match item {
            TimelineItem::Event {
                id,
                event_id: None,
                body: EventBody::Media { .. },
                ..
            } => Some(id.clone()),
            _ => None,
        })
    })
    .await;
    kiln.delete(&id).await.unwrap();
    if deletes {
        wait_until_gone(&lab, &app, &files).await;
    } else {
        tokio::time::sleep(NOTHING_FOR).await;
        assert_eq!(asked(&proxy).await, Vec::<String>::new());
    }
    proxy.remove(no_way_out).await;
}

/// A picture that is also in a message which this device has not loaded, in a room that is not
/// encrypted: the server sees that, says so, and is not asked again. One that is the user's own
/// picture too is known here, and not asked for.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_that_the_server_keeps_is_asked_for_once() {
    let Some(lab) = lab_url() else { return };
    let deletes = deletes(&lab).await;
    let proxy = Proxy::start(&lab);
    let (_dir, store) = store();
    let name = format!("dirkje{}", common::run());
    register(&lab, &name, PASSWORD).await;
    let (first, _first_rooms, _) = syncing(&store, &lab, &name, PASSWORD).await;
    let archive = first.create_room(Some("Archive"), &[], false, None).await;
    let archive = archive.unwrap();
    let (whole, at) = put_up(&first, PICTURE, false, "").await;
    let content = with(json!({ "msgtype": "m.image", "body": "kiln.png" }), whole);
    send(&first, &archive, &content).await;
    for n in 0..40 {
        let words = json!({ "msgtype": "m.text", "body": format!("after it {n}") });
        send(&first, &archive, &words).await;
    }

    let (app, _rooms, _) = syncing(&store, proxy.url(), &name, PASSWORD).await;
    let room = app.create_room(Some("Kiln"), &[], false, None).await;
    let room = room.unwrap();
    let (timeline, mut items) = open(&app, &room).await;
    let event = send(&app, &room, &content).await;
    let id = shown(&mut items, &event).await;
    timeline.delete(&id).await.unwrap();
    if deletes {
        proxy
            .wait_for("the answer", &json!({ "path": DELETE }), |seen| {
                (seen.iter().any(|one| one.status == Some(409))).then_some(())
            })
            .await;
    }
    app.stop_sync().await;
    app.start_sync().await;

    let (own, own_at) = put_up(&app, PICTURE, false, "").await;
    let account = app.client().account();
    let avatar = account.set_avatar_url(Some(own_at.as_str().into())).await;
    avatar.unwrap();
    wait_for(&mut items, "the new picture in the room", |items| {
        let said = format!("{items:?}");
        said.contains(&own_at).then_some(())
    })
    .await;
    let content = with(json!({ "msgtype": "m.image", "body": "me.png" }), own);
    let event = send(&app, &room, &content).await;
    let id = shown(&mut items, &event).await;
    timeline.delete(&id).await.unwrap();

    tokio::time::sleep(NOTHING_FOR).await;
    let expected = if deletes { vec![at.clone()] } else { vec![] };
    assert_eq!(asked(&proxy).await, expected);
    for file in [&at, &own_at] {
        assert!(has(&lab, &app, file).await, "{file} went");
    }
}

/// Deleted without a connection, and the app ended before there is one: the files go after it
/// has begun again. And so they do where only their own request did not get through, and where
/// the server could not do it the first time.
#[tokio::test(flavor = "multi_thread")]
async fn the_files_go_after_an_outage_and_a_new_start() {
    let Some(lab) = lab_url() else { return };
    let deletes = deletes(&lab).await;
    let proxy = Proxy::start(&lab);
    let (_dir, store) = store();
    let name = format!("zjos{}", common::run());
    register(&lab, &name, PASSWORD).await;
    let (app, rooms_sub, _) = syncing(&store, proxy.url(), &name, PASSWORD).await;
    let room = app.create_room(Some("Kiln"), &[], true, None).await;
    let room = room.unwrap();
    let (timeline, mut items) = open(&app, &room).await;
    let (content, files) = picture(&app, "one.png", true).await;
    let event = send(&app, &room, &content).await;
    let id = shown(&mut items, &event).await;

    let offline = proxy.add(&json!({ "action": "fail" })).await;
    timeline.delete(&id).await.unwrap();
    tokio::time::sleep(Duration::from_secs(3)).await;
    drop((timeline, items, rooms_sub));
    app.put_away().await.unwrap();
    let session = app.session().clone();
    drop(app);
    // The server is there again, but does not get to hear of the files.
    let unheard = proxy
        .add(&json!({ "action": "fail", "path": DELETE }))
        .await;
    proxy.remove(offline).await;
    let app = App::restore(session, None).await.unwrap();
    app.start_sync().await;
    proxy
        .wait_for("the deletion", &json!({ "path": REDACT }), |seen| {
            seen.iter().any(|one| one.status == Some(200)).then_some(())
        })
        .await;
    if deletes {
        proxy
            .wait_for("a request", &json!({ "path": DELETE }), |seen| {
                (!seen.is_empty()).then_some(())
            })
            .await;
    } else {
        tokio::time::sleep(NOTHING_FOR).await;
    }
    app.put_away().await.unwrap();
    let session = app.session().clone();
    drop(app);
    for file in &files {
        assert!(has_by(&lab, &session.matrix.tokens.access_token, file).await);
    }

    // Once more, and the server has no time for the first of them.
    let app = {
        proxy.remove(unheard).await;
        let busy = json!({
            "action": "fail", "path": DELETE, "status": 503, "times": 1,
            "json": { "errcode": "M_UNKNOWN", "error": "later" },
        });
        proxy.add(&busy).await;
        App::restore(session, None).await.unwrap()
    };
    app.start_sync().await;
    if deletes {
        // (The second is asked for at once; the first a minute later.)
        proxy
            .wait_for("both files", &json!({ "path": DELETE }), |seen| {
                // (Nothing, 0, was the answer before.)
                let answered = seen.iter().filter_map(|one| one.status);
                let answered: Vec<_> = answered.filter(|status| *status != 0).collect();
                (answered == [503, 200]).then_some(())
            })
            .await;
        let started = std::time::Instant::now();
        while has(&lab, &app, &files[0]).await || has(&lab, &app, &files[1]).await {
            assert!(started.elapsed() < Duration::from_secs(100), "never again");
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        assert!(started.elapsed() > Duration::from_secs(40), "too soon");
    } else {
        tokio::time::sleep(NOTHING_FOR).await;
        assert_eq!(asked(&proxy).await, Vec::<String>::new());
    }
}

/// As [`has`], with the access token of a device that is not there at the moment.
async fn has_by(lab: &str, token: &str, address: &str) -> bool {
    let at = address.strip_prefix("mxc://").unwrap();
    let url = format!("{lab}/_matrix/client/v1/media/download/{at}");
    let answer = reqwest::Client::new().get(url).bearer_auth(token);
    answer.send().await.unwrap().status().is_success()
}

/// A picture that went up, and whose message the server then refused: taken back, its files go
/// too, as they are of nothing.
#[tokio::test(flavor = "multi_thread")]
async fn the_files_of_a_message_that_was_refused_go_when_it_is_taken_back() {
    let Some(lab) = lab_url() else { return };
    let deletes = deletes(&lab).await;
    let proxy = Proxy::start(&lab);
    let (_dir, store) = store();
    let name = format!("arend{}", common::run());
    register(&lab, &name, PASSWORD).await;
    let (app, _rooms, _) = syncing(&store, proxy.url(), &name, PASSWORD).await;
    let room = app.create_room(Some("Kiln"), &[], true, None).await;
    let room = room.unwrap();
    let (timeline, mut items) = open(&app, &room).await;
    let refused = json!({
        "action": "fail", "path": "/send/m.room.encrypted/", "status": 403,
        "json": { "errcode": "M_FORBIDDEN", "error": "not here" },
    });
    proxy.add(&refused).await;
    let file = Attachment {
        filename: "one.png".to_owned(),
        mime: "image/png".to_owned(),
        bytes: PICTURE.to_vec(),
        width: Some(64),
        height: Some(48),
        duration: None,
        caption: None,
        thumbnail: Some(Thumbnail {
            mime: "image/png".to_owned(),
            bytes: PICTURE.to_vec(),
            width: 64,
            height: 48,
        }),
        voice: None,
    };
    timeline.send_file(file).await.unwrap();
    let (id, files) = wait_for(&mut items, "the refusal", |items| {
        items.iter().find_map(|item| match item {
            TimelineItem::Event {
                id,
                send_state:
                    Some(SendState::Failed {
                        recoverable: false, ..
                    }),
                body: EventBody::Media {
                    source, thumbnail, ..
                },
                ..
            } => Some((id.clone(), [address(source), address(thumbnail.as_ref()?)])),
            _ => None,
        })
    })
    .await;
    for file in &files {
        assert!(has(&lab, &app, file).await, "{file} did not go up");
    }
    timeline.delete(&id).await.unwrap();
    if deletes {
        wait_until_gone(&lab, &app, &files).await;
    } else {
        tokio::time::sleep(NOTHING_FOR).await;
        assert_eq!(asked(&proxy).await, Vec::<String>::new());
    }
}

/// Where the file is that the app gives this handle for.
fn address(source: &str) -> String {
    let source: Value = serde_json::from_str(source).unwrap();
    source["file"]["url"].as_str().unwrap().to_owned()
}

/// Whoever keeps order in a room deletes somebody else's picture: the file is not theirs, and
/// nothing is asked. The one who sent it, whose message was deleted by another, asks nothing
/// either: this device did not delete it.
#[tokio::test(flavor = "multi_thread")]
async fn the_file_of_somebody_elses_message_is_not_asked_for() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let (_dir, store) = store();
    let run = common::run();
    let (keeper, guest) = (format!("bregje{run}"), format!("cas{run}"));
    register(&lab, &keeper, PASSWORD).await;
    register(&lab, &guest, PASSWORD).await;
    let (keeper, _keeper_rooms, _) = syncing(&store, proxy.url(), &keeper, PASSWORD).await;
    let (guest, _guest_rooms, mut rooms) = syncing(&store, proxy.url(), &guest, PASSWORD).await;
    let guests = [guest.user_id().to_owned()];
    let room = keeper.create_room(Some("Kiln"), &guests, true, None).await;
    let room = room.unwrap();
    wait_for(&mut rooms, "the invitation", |rooms| {
        common::find(rooms, &room).map(|_| ())
    })
    .await;
    guest.join_room(&room).await.unwrap();
    wait_until_known(&guest, &keeper).await;
    let (timeline, mut items) = open(&keeper, &room).await;
    let (_theirs, mut their_items) = open(&guest, &room).await;
    let (content, files) = picture(&guest, "one.png", true).await;
    let event = send(&guest, &room, &content).await;
    let id = shown(&mut items, &event).await;
    timeline.delete(&id).await.unwrap();
    wait_for(&mut their_items, "the deletion", |items| {
        items.iter().find_map(|item| match item {
            TimelineItem::Event {
                event_id: Some(of),
                body: EventBody::Redacted,
                ..
            } if *of == event => Some(()),
            _ => None,
        })
    })
    .await;
    tokio::time::sleep(NOTHING_FOR).await;
    assert_eq!(asked(&proxy).await, Vec::<String>::new());
    for file in &files {
        assert!(has(&lab, &guest, file).await, "{file} went");
    }
}
