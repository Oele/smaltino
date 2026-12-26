//! Nothing goes to a conversation while somebody in it whom the user had verified has another
//! identity since (`src/held.rs`), until the user has settled it; and it goes on where that is not
//! so.
//!
//! They run like the tests in `lab.rs`, when `SMALTINO_LAB_URL` is set, and need `python3`.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use matrix_sdk::ruma::{
    OwnedUserId, RoomId,
    events::{
        AnyMessageLikeEventContent, AnyToDeviceEvent, room::message::RoomMessageEventContent,
    },
    serde::Raw,
};
use matrix_sdk_crypto::CollectStrategy;
use serde_json::json;
use smaltino_core::{
    App, Attachment, CallHandle, CallStatus, CallUpdate, Error, EventBody, IdentityChange,
    IdentityReset, Membership, NotSent, Outgoing, PackImage, Posting, RoomListHandle, RoomSummary,
    SendState, StoreConfig, Subscription, TimelineHandle, TimelineItem, Verification,
};
use tokio::sync::watch;

mod common;
use common::{
    Proxy, TIMEOUT, api_create_encrypted_room, channel, collecting, emoji_shown, find, has_text,
    is_sent, is_trusted, lab_url, register, security, syncing, text_of, token, verification,
    wait_for, wait_within,
};

const PASSWORD: &str = "held-secret-1";
const PICTURE: &[u8] = include_bytes!("../../../tests/fixtures/picture.png");

fn store_in(dir: &tempfile::TempDir) -> StoreConfig {
    StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    }
}

/// Someone signed in, syncing, on a device that is verified.
struct Someone {
    app: App,
    id: OwnedUserId,
    rooms: watch::Receiver<Vec<RoomSummary>>,
    _list: RoomListHandle,
}

async fn someone(store: &StoreConfig, lab: &str, at: &str, name: &str) -> Someone {
    let name = format!("{name}{}", common::run());
    let id = register(lab, &name, PASSWORD).await;
    let (app, list, rooms) = syncing(store, at, &name, PASSWORD).await;
    let (_sub, mut trust) = security(&app);
    wait_for(&mut trust, "a verified device", is_trusted).await;
    Someone {
        app,
        id,
        rooms,
        _list: list,
    }
}

impl Someone {
    async fn joins(&mut self, room: &str) {
        wait_for(&mut self.rooms, "the invitation", |rooms| {
            find(rooms, room).map(|_| ())
        })
        .await;
        self.app.join_room(room).await.unwrap();
        wait_for(&mut self.rooms, "the room joined", |rooms| {
            find(rooms, room)
                .filter(|r| r.membership == Membership::Joined)
                .map(|_| ())
        })
        .await;
    }

    async fn opens(&self, room: &str) -> (TimelineHandle, watch::Receiver<Vec<TimelineItem>>) {
        let (on_items, items) = channel::<Vec<TimelineItem>>();
        (self.app.open_timeline(room, on_items).await.unwrap(), items)
    }

    /// Verifies `who` for this account, as comparing emoji ends, and waits until this device holds
    /// them as verified.
    async fn verifies(&self, who: &OwnedUserId) {
        let encryption = self.app.client().encryption();
        let identity = async || {
            encryption
                .get_user_identity(who)
                .await
                .unwrap()
                .expect("their identity known")
        };
        identity().await.verify().await.unwrap();
        let started = Instant::now();
        while !identity().await.is_verified() {
            assert!(started.elapsed() < TIMEOUT, "{who} never held as verified");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    /// Makes this account's identity anew, as on a device that has neither another nor the key.
    async fn starts_over(&self) {
        match self.app.reset_identity().await.unwrap() {
            IdentityReset::Done => {}
            IdentityReset::Password => self
                .app
                .confirm_identity_reset(Some(PASSWORD.to_owned()))
                .await
                .unwrap(),
            IdentityReset::Approval { url } => panic!("approval asked at {url}"),
        }
    }

    fn told_of_identities(
        &self,
        room: &str,
    ) -> (Subscription, watch::Receiver<Vec<IdentityChange>>) {
        let (on_changes, changes) = channel::<Vec<IdentityChange>>();
        let sub = self
            .app
            .subscribe_identity_changes(room, on_changes)
            .unwrap();
        (sub, changes)
    }

    fn told_of_posting(&self, room: &str) -> (Subscription, watch::Receiver<Vec<Posting>>) {
        let (on_change, posting) = collecting::<Posting>();
        (
            self.app.subscribe_posting(room, on_change).unwrap(),
            posting,
        )
    }

    fn sdk_room(&self, room: &str) -> matrix_sdk::Room {
        self.app
            .client()
            .get_room(&RoomId::parse(room).unwrap())
            .unwrap()
    }
}

/// Waits until the box is held back, or no longer.
async fn held(posting: &mut watch::Receiver<Vec<Posting>>, held_back: bool) -> Posting {
    let what = if held_back {
        "sending held back"
    } else {
        "sending free again"
    };
    wait_within(TIMEOUT * 2, posting, what, |all| {
        all.last().copied().filter(|p| p.held_back == held_back)
    })
    .await
}

/// The item of a message with these words, once it has reached the server.
fn item_of(items: &[TimelineItem], words: &str) -> Option<String> {
    items.iter().find_map(|item| match item {
        TimelineItem::Event {
            id,
            event_id: Some(_),
            ..
        } if text_of(item) == Some(words) => Some(id.clone()),
        _ => None,
    })
}

/// The reactions to the message with these words.
fn reactions_to(items: &[TimelineItem], words: &str) -> Option<Vec<String>> {
    items.iter().find_map(|item| match item {
        TimelineItem::Event { reactions, .. } if text_of(item) == Some(words) => {
            Some(reactions.iter().map(|r| r.key.clone()).collect())
        }
        _ => None,
    })
}

fn poll_of(items: &[TimelineItem], asked: &str) -> Option<(String, String)> {
    items.iter().find_map(|item| match item {
        TimelineItem::Event {
            id,
            event_id: Some(_),
            body: EventBody::Poll {
                question, answers, ..
            },
            ..
        } if question == asked => Some((id.clone(), answers[0].id.clone())),
        _ => None,
    })
}

/// The events of `sender` in `room` as the server has them, latest first: their types.
async fn on_the_server(lab: &str, reader: &App, room: &str, sender: &OwnedUserId) -> Vec<String> {
    let answer: serde_json::Value = reqwest::Client::new()
        .get(format!(
            "{lab}/_matrix/client/v3/rooms/{room}/messages?dir=b&limit=100"
        ))
        .bearer_auth(token(reader))
        .send()
        .await
        .expect("lab server reachable")
        .json()
        .await
        .expect("a JSON response");
    answer["chunk"]
        .as_array()
        .unwrap_or_else(|| panic!("no messages: {answer}"))
        .iter()
        .filter(|event| event["sender"] == sender.as_str())
        .map(|event| event["type"].as_str().unwrap().to_owned())
        .collect()
}

fn picture(caption: &str) -> Attachment {
    Attachment {
        filename: "pot.png".to_owned(),
        mime: "image/png".to_owned(),
        bytes: PICTURE.to_vec(),
        width: Some(64),
        height: Some(48),
        duration: None,
        caption: Some(caption.to_owned()),
        thumbnail: None,
        voice: None,
    }
}

fn words(text: &str) -> Outgoing {
    Outgoing {
        text: Some(text.to_owned()),
        file: None,
    }
}

/// Fails where something was not refused for the changed identity of Ugo, by his name.
fn refused<T: std::fmt::Debug>(what: &str, answer: Result<T, Error>, by: &str) {
    match answer {
        Err(Error::IdentityChanged(name)) => assert_eq!(name, by, "{what}"),
        other => panic!("{what} was not refused: {other:?}"),
    }
}

/// Everything that goes into a conversation is refused once the identity of somebody verified in
/// it has changed: nothing of it reaches the server, whatever way it is sent, and the core says who
/// it is. A deletion goes. Once the verification is withdrawn, what waited goes out, with the
/// latest place of a share that was going on, and everything can be sent again.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn nothing_goes_to_someone_verified_whose_identity_changed() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let tamsin = someone(&store, &lab, &lab, "heldtamsin").await;
    let mut ugo = someone(&store, &lab, &lab, "heldugo").await;
    ugo.app.set_display_name("Ugo").await.unwrap();
    let room = api_create_encrypted_room(&lab, &token(&tamsin.app), "Kiln", &ugo.id).await;
    ugo.joins(&room).await;
    let elsewhere = tamsin
        .app
        .create_room(Some("Shed"), &[], true, None)
        .await
        .unwrap();

    // While all is well: a message each, a poll each, a thread, a share of where she is.
    let (timeline, mut items) = tamsin.opens(&room).await;
    let (ugos, mut ugo_items) = ugo.opens(&room).await;
    let (shed, mut shed_items) = tamsin.opens(&elsewhere).await;
    timeline.send_text("the kiln is hot").await.unwrap();
    shed.send_text("bring the tongs").await.unwrap();
    wait_for(&mut ugo_items, "tamsin's message at ugo", |items| {
        has_text(items, "the kiln is hot")
    })
    .await;
    ugos.send_text("coming").await.unwrap();
    let answers = ["Now".to_owned(), "Later".to_owned()];
    ugos.send_poll("When?", &answers, false, false)
        .await
        .unwrap();
    timeline
        .send_poll("Which clay?", &answers, false, false)
        .await
        .unwrap();
    let to_forward = wait_for(&mut shed_items, "the message elsewhere", |items| {
        item_of(items, "bring the tongs")
    })
    .await;
    let coming = wait_for(&mut items, "ugo's message", |items| {
        item_of(items, "coming")
    })
    .await;
    let (when, now) = wait_for(&mut items, "ugo's poll", |items| poll_of(items, "When?")).await;
    let (clay, _) = wait_for(&mut items, "her own poll", |items| {
        poll_of(items, "Which clay?")
    })
    .await;
    let hot = wait_for(&mut items, "her message sent", |items| {
        item_of(items, "the kiln is hot")
    })
    .await;
    let hot_event = wait_for(&mut items, "its event", |items| {
        items.iter().find_map(|item| match item {
            TimelineItem::Event { event_id, .. } if text_of(item) == Some("the kiln is hot") => {
                event_id.clone()
            }
            _ => None,
        })
    })
    .await;
    let (on_thread, _thread_items) = channel::<Vec<TimelineItem>>();
    let thread = tamsin
        .app
        .open_thread(&room, &hot_event, on_thread)
        .await
        .unwrap();
    tamsin.app.start_sharing_location(&room, 15).await.unwrap();
    let place_of = |items: &[TimelineItem]| {
        items.iter().rev().find_map(|item| match item {
            TimelineItem::Event {
                body: EventBody::LiveLocation { place, .. },
                ..
            } => place.map(|p| (p.latitude * 1e4).round()),
            _ => None,
        })
    };
    // (Its event comes back by sync before a place can be sent in it.)
    let started = Instant::now();
    while tamsin
        .app
        .share_location_now(&room, 52.37, 4.89, None)
        .await
        .is_err()
    {
        assert!(started.elapsed() < TIMEOUT, "the share never went on");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    wait_for(&mut ugo_items, "the first place at ugo", |items| {
        place_of(items).filter(|at| (at - 523_700.0).abs() < 1.0)
    })
    .await;

    // Corrected, so that a correction is to be deleted with it.
    timeline.edit(&hot, "the kiln is white-hot").await.unwrap();
    wait_for(&mut ugo_items, "the correction at ugo", |items| {
        has_text(items, "the kiln is white-hot")
    })
    .await;
    timeline.toggle_reaction(&coming, "🏺").await.unwrap();
    wait_for(&mut ugo_items, "her reaction at ugo", |items| {
        (reactions_to(items, "coming")? == ["🏺"]).then_some(())
    })
    .await;

    let (_changes_sub, mut changes) = tamsin.told_of_identities(&room);
    let (_posting_sub, mut posting) = tamsin.told_of_posting(&room);
    let free = held(&mut posting, false).await;
    assert!(free.may_post && free.may_react);
    tamsin.verifies(&ugo.id).await;

    // Ugo's identity changes.
    ugo.starts_over().await;
    let change = wait_for(&mut changes, "ugo's identity changed", |changed| {
        changed.first().cloned()
    })
    .await;
    assert!(change.holds_back && change.was_verified, "{change:?}");
    assert!(!change.own_is_new, "{change:?}");
    let stopped = held(&mut posting, true).await;
    assert!(!stopped.may_post && !stopped.may_react, "{stopped:?}");
    assert_eq!(tamsin.app.posting(&room).await.unwrap(), stopped);
    let before = on_the_server(&lab, &tamsin.app, &room, &tamsin.id).await;

    // Every way there is, each refused, with who it is.
    refused("a message", timeline.send_text("no").await, "Ugo");
    refused(
        "an answer",
        timeline.send_reply(&coming, "no", &[]).await,
        "Ugo",
    );
    refused("an edit", timeline.edit(&hot, "no").await, "Ugo");
    refused(
        "a reaction",
        timeline.toggle_reaction(&coming, "👍").await,
        "Ugo",
    );
    refused(
        "a reaction with a picture",
        timeline
            .toggle_custom_reaction(&coming, "mxc://lab/pot", "pot")
            .await,
        "Ugo",
    );
    refused("a file", timeline.send_file(picture("no")).await, "Ugo");
    let sticker = PackImage {
        name: "pot".to_owned(),
        url: "mxc://lab/pot".to_owned(),
        body: "a pot".to_owned(),
        mime: Some("image/png".to_owned()),
        width: Some(64),
        height: Some(48),
        size: None,
    };
    refused("a sticker", timeline.send_sticker(sticker).await, "Ugo");
    refused(
        "a poll",
        timeline.send_poll("Why?", &answers, false, false).await,
        "Ugo",
    );
    refused("a vote", timeline.vote(&when, vec![now]).await, "Ugo");
    refused("the end of a poll", timeline.end_poll(&clay).await, "Ugo");
    refused(
        "a place",
        timeline.send_location(52.0, 4.0, None, None, true).await,
        "Ugo",
    );
    refused("a word in a thread", thread.send_text("no").await, "Ugo");
    refused(
        "a file in a thread",
        thread.send_file(picture("no")).await,
        "Ugo",
    );
    refused(
        "a message forwarded",
        shed.forward(&to_forward, &room).await,
        "Ugo",
    );
    refused(
        "an answer from a notification",
        tamsin.app.answer(&room, "no").await,
        "Ugo",
    );
    refused(
        "a slap",
        tamsin.app.slap(&room, ugo.id.as_str()).await,
        "Ugo",
    );
    refused(
        "a poll by a command",
        tamsin
            .app
            .run_command(&room, "/poll Why? | Now | Later")
            .await,
        "Ugo",
    );
    refused(
        "a share of where she is",
        tamsin.app.start_sharing_location(&room, 15).await,
        "Ugo",
    );
    let (on_call, call_heard) = collecting::<CallUpdate>();
    // (A call says that it was not begun, by itself: nothing ended, and it is no message.)
    let call = tamsin.app.join_call(&room, on_call).await.map(|_| ());
    let not_begun = call.unwrap_err();
    assert!(
        matches!(&not_begun, Error::CallNotBegun(name) if name == "Ugo"),
        "{not_begun:?}"
    );
    assert_eq!(
        not_begun.to_string(),
        "The call was not started, because Ugo's identity has changed since you verified them. \
         Verify them again or withdraw the verification first."
    );
    assert!(call_heard.borrow().is_empty());
    for (what, sent) in [
        (
            "words shared",
            tamsin
                .app
                .send_to_rooms(
                    &[room.clone(), elsewhere.clone()],
                    &words("shared"),
                    Box::new(|_| ()),
                )
                .await,
        ),
        (
            "a file shared",
            tamsin
                .app
                .send_to_rooms(
                    &[room.clone(), elsewhere.clone()],
                    &Outgoing {
                        text: None,
                        file: Some(picture("shared")),
                    },
                    Box::new(|_| ()),
                )
                .await,
        ),
        (
            "a message forwarded to several",
            shed.forward_to_rooms(
                std::slice::from_ref(&to_forward),
                &[room.clone(), elsewhere.clone()],
                Box::new(|_| ()),
            )
            .await,
        ),
    ] {
        let of = |id: &str| sent.iter().find(|s| s.room_id == id).unwrap().clone();
        let there = of(&room);
        assert!(!there.sent, "{what}: {there:?}");
        assert_eq!(
            there.why,
            Some(NotSent::IdentityChanged),
            "{what}: {there:?}"
        );
        assert!(there.waiting.is_empty(), "{what}: {there:?}");
        // The other conversation has nothing to do with it.
        assert!(of(&elsewhere).sent, "{what}: {sent:?}");
    }
    // The words of the refusal say who and what to do, and a notification can tell them again.
    let said = tamsin
        .app
        .answer(&room, "no")
        .await
        .unwrap_err()
        .to_string();
    assert_eq!(
        said,
        "Ugo's identity has changed since you verified them. Until you verify them again or \
         withdraw the verification, nothing is sent here."
    );
    assert_eq!(NotSent::of_message(&said).why, NotSent::IdentityChanged);

    // And what does not come through the calls of this core: not directly, nor by the queue,
    // where it waits.
    let sdk_room = tamsin.sdk_room(&room);
    let content = RoomMessageEventContent::text_plain("straight through the SDK");
    let direct = sdk_room.send(content).await.map(|_| ()).unwrap_err();
    assert!(direct.to_string().contains("identity"), "{direct:?}");
    let content = RoomMessageEventContent::text_plain("waits in the queue");
    sdk_room
        .send_queue()
        .send(AnyMessageLikeEventContent::RoomMessage(content))
        .await
        .unwrap();
    wait_for(&mut items, "what waits, in the conversation", |items| {
        items
            .iter()
            .any(|item| {
                text_of(item) == Some("waits in the queue")
                    && matches!(
                        item,
                        TimelineItem::Event {
                            send_state: Some(SendState::Sending),
                            ..
                        }
                    )
            })
            .then_some(())
    })
    .await;
    // Where she is now is not refused, as the share goes on; it is kept, the latest of it.
    for latitude in [52.38, 52.39] {
        tamsin
            .app
            .share_location_now(&room, latitude, 4.89, None)
            .await
            .unwrap();
    }

    // A reaction of one's own is taken back, which is a deletion; given again, it is refused.
    timeline.toggle_reaction(&coming, "🏺").await.unwrap();
    wait_for(&mut ugo_items, "the reaction gone at ugo", |items| {
        (reactions_to(items, "coming").as_deref() == Some(&[])).then_some(())
    })
    .await;
    wait_for(&mut items, "the reaction gone at tamsin", |items| {
        (reactions_to(items, "coming").as_deref() == Some(&[])).then_some(())
    })
    .await;
    refused(
        "a reaction taken back, given again",
        timeline.toggle_reaction(&coming, "🏺").await,
        "Ugo",
    );
    // A deletion goes, at once, also past what waits; and with the message its correction.
    timeline.delete(&hot).await.unwrap();
    wait_for(&mut ugo_items, "the deletion at ugo", |items| {
        items
            .iter()
            .any(|item| {
                matches!(item, TimelineItem::Event { event_id: Some(id), body: EventBody::Redacted, .. }
                    if *id == hot_event)
            })
            .then_some(())
    })
    .await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    let after = on_the_server(&lab, &tamsin.app, &room, &tamsin.id).await;
    let new = &after[..after.len() - before.len()];
    assert_eq!(new, ["m.room.redaction"; 3], "{after:?}\n{before:?}");
    assert!(
        items
            .borrow()
            .iter()
            .any(|item| text_of(item) == Some("waits in the queue")
                && matches!(
                    item,
                    TimelineItem::Event {
                        send_state: Some(SendState::Sending),
                        ..
                    }
                )),
        "it still waits"
    );

    // Taking note of it is no way out, for somebody who was verified.
    refused(
        "taking note of it",
        tamsin.app.accept_identity(ugo.id.as_str()).await,
        ugo.id.as_str(),
    );
    // The verification withdrawn: what waited goes, and the latest place, once.
    tamsin
        .app
        .withdraw_verification(ugo.id.as_str())
        .await
        .unwrap();
    let free = held(&mut posting, false).await;
    assert!(free.may_post && free.may_react);
    wait_for(&mut ugo_items, "what waited, at ugo", |items| {
        has_text(items, "waits in the queue")
    })
    .await;
    wait_for(&mut ugo_items, "the latest place at ugo", |items| {
        place_of(items).filter(|at| (at - 523_900.0).abs() < 1.0)
    })
    .await;
    timeline.send_text("the kiln is cold").await.unwrap();
    wait_for(&mut ugo_items, "a message after it, at ugo", |items| {
        has_text(items, "the kiln is cold")
    })
    .await;
    timeline.toggle_reaction(&coming, "👍").await.unwrap();
    tamsin.app.answer(&room, "and swept").await.unwrap();
    wait_for(&mut ugo_items, "an answer after it, at ugo", |items| {
        has_text(items, "and swept")
    })
    .await;

    for app in [ugo.app, tamsin.app] {
        app.logout().await.unwrap();
    }
}

/// Whether a message with these words waits to be sent, in the conversation of whoever wrote it:
/// not where it has failed.
fn waits(items: &[TimelineItem], words: &str) -> Option<bool> {
    items.iter().find_map(|item| match item {
        TimelineItem::Event {
            event_id,
            send_state,
            ..
        } if text_of(item) == Some(words) => {
            Some(event_id.is_none() && *send_state == Some(SendState::Sending))
        }
        _ => None,
    })
}

/// A message written while there was no connection, during which the other's identity changed,
/// does not go out when the connection is back: also where nothing told this device of the change
/// but its own question. It waits, also over a new start of the app, and goes once the other is
/// verified again.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn what_waited_without_a_connection_waits_on_and_goes_when_verified_again() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let proxy = Proxy::start(&lab);
    let tamsin = someone(&store, &lab, proxy.url(), "waittamsin").await;
    let mut ugo = someone(&store, &lab, &lab, "waitugo").await;
    let room = api_create_encrypted_room(&lab, &token(&tamsin.app), "Kiln", &ugo.id).await;
    ugo.joins(&room).await;
    let (timeline, items) = tamsin.opens(&room).await;
    let (_ugos, mut ugo_items) = ugo.opens(&room).await;
    timeline.send_text("before").await.unwrap();
    wait_for(&mut ugo_items, "the first at ugo", |items| {
        has_text(items, "before")
    })
    .await;
    tamsin.verifies(&ugo.id).await;

    // Sync never tells her whose devices changed, from here on; and there is no connection.
    let untold = proxy
        .add(&json!({ "action": "strip", "path": "/sync", "member": ["extensions", "e2ee", "device_lists"] }))
        .await;
    let offline = proxy.add(&json!({ "action": "fail" })).await;
    timeline.send_text("written offline").await.unwrap();
    let before = item_of(&items.borrow(), "before").unwrap();
    timeline.toggle_reaction(&before, "🏺").await.unwrap();
    ugo.starts_over().await;
    // (Longer than what a hiccup of the connection takes: `ASK_AGAIN_AFTER_MS`, in the SDK.)
    tokio::time::sleep(Duration::from_secs(31)).await;
    assert!(waits(&items.borrow(), "written offline").is_some());
    let (watching, mut posting) = tamsin.told_of_posting(&room);
    held(&mut posting, false).await;
    proxy.remove(offline).await;
    held(&mut posting, true).await;
    let mut items = items;
    wait_for(&mut items, "what waits, held back", |items| {
        waits(items, "written offline").filter(|waits| *waits)
    })
    .await;
    // A reaction that waits with it is taken back, there where it waits.
    let given = |items: &[TimelineItem]| reactions_to(items, "before").unwrap();
    assert_eq!(given(&items.borrow()), ["🏺"]);
    timeline.toggle_reaction(&before, "🏺").await.unwrap();
    wait_for(&mut items, "the waiting reaction gone", |items| {
        given(items).is_empty().then_some(())
    })
    .await;
    // It is not tried again and again, nor given up.
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!(waits(&items.borrow(), "written offline"), Some(true));
    assert_eq!(has_text(&ugo_items.borrow(), "written offline"), None);
    let sent = json!({ "method": "PUT", "path": "/send/m.room.encrypted" });
    let sent_before = proxy.log(&sent).await.len();

    // Closed and opened again: held as it was, and it waits as it did.
    let session = tamsin.app.session().clone();
    let Someone {
        app,
        id,
        rooms,
        _list: list,
    } = tamsin;
    drop((timeline, watching, rooms, list));
    app.put_away().await.unwrap();
    drop(app);
    let app = App::restore(session, None).await.unwrap();
    let (on_rooms, rooms) = channel::<Vec<RoomSummary>>();
    let list = app.subscribe_rooms(Box::new(move |list| on_rooms(list.rooms)));
    let tamsin = Someone {
        app,
        id,
        rooms,
        _list: list,
    };
    let (_posting_sub, mut posting) = tamsin.told_of_posting(&room);
    let first = wait_for(&mut posting, "the first word of it", |all| {
        all.first().copied()
    })
    .await;
    assert!(first.held_back, "{first:?}");
    let (timeline, mut items) = tamsin.opens(&room).await;
    tamsin.app.start_sync().await;
    wait_for(&mut items, "what waits, after a new start", |items| {
        waits(items, "written offline").filter(|waits| *waits)
    })
    .await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!(waits(&items.borrow(), "written offline"), Some(true));
    assert_eq!(
        proxy.log(&sent).await.len(),
        sent_before,
        "something was sent"
    );
    refused_somehow(&timeline.send_text("no").await);

    // Verified again, it goes. (That this device's own signature holds is told by sync as well.)
    proxy.remove(untold).await;
    tamsin.verifies(&ugo.id).await;
    held(&mut posting, false).await;
    wait_for(&mut ugo_items, "what waited, at ugo", |items| {
        has_text(items, "written offline")
    })
    .await;
    wait_for(&mut items, "sent, at tamsin", |items| {
        is_sent(items, "written offline")
    })
    .await;
    timeline.send_text("after it").await.unwrap();
    wait_for(&mut ugo_items, "what came after, at ugo", |items| {
        has_text(items, "after it")
    })
    .await;
    assert!(given(&ugo_items.borrow()).is_empty(), "what was taken back");
    for app in [ugo.app, tamsin.app] {
        app.logout().await.unwrap();
    }
}

fn refused_somehow<T: std::fmt::Debug>(answer: &Result<T, Error>) {
    assert!(
        matches!(answer, Err(Error::IdentityChanged(_))),
        "{answer:?}"
    );
}

/// Verifying them again goes by messages in that same conversation, which nothing holds back;
/// comparing done, everything goes again.
#[tokio::test(flavor = "multi_thread")]
async fn verifying_them_again_goes_through_the_conversation_that_is_held() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let tamsin = someone(&store, &lab, &lab, "againtamsin").await;
    let mut ugo = someone(&store, &lab, &lab, "againugo").await;
    let room = tamsin.app.start_direct_chat(ugo.id.as_str()).await.unwrap();
    ugo.joins(&room).await;
    let (timeline, _items) = tamsin.opens(&room).await;
    let (_ugos, mut ugo_items) = ugo.opens(&room).await;
    timeline.send_text("before").await.unwrap();
    wait_for(&mut ugo_items, "the first at ugo", |items| {
        has_text(items, "before")
    })
    .await;
    tamsin.verifies(&ugo.id).await;
    let (_posting_sub, mut posting) = tamsin.told_of_posting(&room);
    ugo.starts_over().await;
    held(&mut posting, true).await;
    let content = RoomMessageEventContent::text_plain("waits for it");
    tamsin
        .sdk_room(&room)
        .send_queue()
        .send(AnyMessageLikeEventContent::RoomMessage(content))
        .await
        .unwrap();

    let (_stage_sub, mut asking) = verification(&tamsin.app);
    let (_ugo_stage_sub, mut asked) = verification(&ugo.app);
    tamsin
        .app
        .request_verification_of_person(ugo.id.as_str())
        .await
        .unwrap();
    wait_for(&mut asked, "the request at ugo", |stage| {
        matches!(stage, Verification::Requested { user_id, .. } if user_id == tamsin.id.as_str())
            .then_some(())
    })
    .await;
    ugo.app.accept_verification().await.unwrap();
    let theirs = wait_for(&mut asked, "emoji at ugo", emoji_shown).await;
    let hers = wait_for(&mut asking, "emoji at tamsin", emoji_shown).await;
    assert_eq!(theirs, hers);
    assert!(
        posting.borrow().last().unwrap().held_back,
        "not settled yet"
    );
    assert_eq!(has_text(&ugo_items.borrow(), "waits for it"), None);
    tamsin.app.confirm_verification().await.unwrap();
    ugo.app.confirm_verification().await.unwrap();
    held(&mut posting, false).await;
    wait_for(&mut ugo_items, "what waited, at ugo", |items| {
        has_text(items, "waits for it")
    })
    .await;
    for app in [ugo.app, tamsin.app] {
        app.logout().await.unwrap();
    }
}

/// Nothing is held back for somebody who was never verified, whose changed identity is only told
/// of; nor where it is the user's own identity that is new; nor in a room without encryption.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)]
async fn sending_goes_on_where_nobody_verified_has_changed() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let tamsin = someone(&store, &lab, &lab, "freetamsin").await;
    let mut ugo = someone(&store, &lab, &lab, "freeugo").await;
    let room = api_create_encrypted_room(&lab, &token(&tamsin.app), "Kiln", &ugo.id).await;
    ugo.joins(&room).await;
    let open = tamsin
        .app
        .create_room(Some("Market"), &[ugo.id.to_string()], false, None)
        .await
        .unwrap();
    ugo.joins(&open).await;
    let (timeline, _items) = tamsin.opens(&room).await;
    let (_ugos, mut ugo_items) = ugo.opens(&room).await;
    let says = async |timeline: &TimelineHandle,
                      at: &mut watch::Receiver<Vec<TimelineItem>>,
                      words: &str| {
        timeline.send_text(words).await.unwrap();
        wait_for(at, words, |items| has_text(items, words)).await;
    };
    says(&timeline, &mut ugo_items, "before").await;
    let (_changes_sub, mut changes) = tamsin.told_of_identities(&room);
    let (_posting_sub, posting) = tamsin.told_of_posting(&room);
    let never_held = |all: &watch::Receiver<Vec<Posting>>| {
        assert!(
            all.borrow().iter().all(|p| !p.held_back),
            "{:?}",
            all.borrow()
        );
    };

    // Never verified: told of, and no more.
    ugo.starts_over().await;
    let change = wait_for(&mut changes, "ugo's identity changed", |changed| {
        changed.first().cloned()
    })
    .await;
    assert!(!change.was_verified && !change.holds_back, "{change:?}");
    says(&timeline, &mut ugo_items, "never verified").await;
    never_held(&posting);
    tamsin.app.accept_identity(ugo.id.as_str()).await.unwrap();
    wait_for(&mut changes, "taken note of", |changed| {
        changed.is_empty().then_some(())
    })
    .await;

    // Verified, and Tamsin has a new identity herself: his is the one she verified.
    tamsin.verifies(&ugo.id).await;
    tamsin.starts_over().await;
    let change = wait_for(&mut changes, "ugo no longer verified", |changed| {
        changed.first().cloned()
    })
    .await;
    assert!(change.own_is_new && !change.holds_back, "{change:?}");
    says(&timeline, &mut ugo_items, "her own is new").await;
    never_held(&posting);
    tamsin
        .app
        .withdraw_verification(ugo.id.as_str())
        .await
        .unwrap();

    // Verified by her new identity, and his changes: the room without encryption goes on.
    tamsin.verifies(&ugo.id).await;
    let (_open_changes_sub, mut open_changes) = tamsin.told_of_identities(&open);
    let (_open_posting_sub, mut open_posting) = tamsin.told_of_posting(&open);
    held(&mut open_posting, false).await;
    ugo.starts_over().await;
    let change = wait_for(&mut changes, "his changed after that", |changed| {
        changed.first().filter(|c| c.holds_back).cloned()
    })
    .await;
    assert_eq!(change.person.user_id, ugo.id.as_str());
    let change = wait_for(&mut open_changes, "so in the open room", |changed| {
        changed.first().cloned()
    })
    .await;
    assert!(change.was_verified && !change.holds_back, "{change:?}");
    let (market, _market_items) = tamsin.opens(&open).await;
    let (_ugo_market, mut ugo_market_items) = ugo.opens(&open).await;
    says(&market, &mut ugo_market_items, "not encrypted").await;
    tamsin.app.answer(&open, "nor this").await.unwrap();
    never_held(&open_posting);
    refused_somehow(&timeline.send_text("no").await);
    for app in [ugo.app, tamsin.app] {
        app.logout().await.unwrap();
    }
}

/// In a group with two such people, each is told of and settled by themselves, and nothing goes
/// before both are: one verified again or no longer meant to be, the other so or gone from the
/// room.
#[tokio::test(flavor = "multi_thread")]
async fn in_a_group_everyone_is_to_be_settled() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let tamsin = someone(&store, &lab, &lab, "grouptamsin").await;
    let mut ugo = someone(&store, &lab, &lab, "groupugo").await;
    let mut vera = someone(&store, &lab, &lab, "groupvera").await;
    let room = tamsin
        .app
        .create_room(
            Some("Guild"),
            &[ugo.id.to_string(), vera.id.to_string()],
            true,
            None,
        )
        .await
        .unwrap();
    ugo.joins(&room).await;
    vera.joins(&room).await;
    let (timeline, _items) = tamsin.opens(&room).await;
    let (_ugos, mut ugo_items) = ugo.opens(&room).await;
    timeline.send_text("before").await.unwrap();
    wait_for(&mut ugo_items, "the first at ugo", |items| {
        has_text(items, "before")
    })
    .await;
    tamsin.verifies(&ugo.id).await;
    tamsin.verifies(&vera.id).await;
    let (_changes_sub, mut changes) = tamsin.told_of_identities(&room);
    let (_posting_sub, mut posting) = tamsin.told_of_posting(&room);
    ugo.starts_over().await;
    vera.starts_over().await;
    wait_for(&mut changes, "both told of", |changed| {
        (changed.len() == 2 && changed.iter().all(|c| c.holds_back)).then_some(())
    })
    .await;
    held(&mut posting, true).await;
    let content = RoomMessageEventContent::text_plain("waits for both");
    tamsin
        .sdk_room(&room)
        .send_queue()
        .send(AnyMessageLikeEventContent::RoomMessage(content))
        .await
        .unwrap();
    tamsin
        .app
        .withdraw_verification(ugo.id.as_str())
        .await
        .unwrap();
    wait_for(&mut changes, "vera left to settle", |changed| {
        (changed.len() == 1 && changed[0].person.user_id == vera.id.as_str()).then_some(())
    })
    .await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert!(posting.borrow().last().unwrap().held_back);
    refused_somehow(&timeline.send_text("no").await);
    assert_eq!(has_text(&ugo_items.borrow(), "waits for both"), None);
    vera.app.leave_room(&room).await.unwrap();
    held(&mut posting, false).await;
    wait_within(
        TIMEOUT * 2,
        &mut ugo_items,
        "what waited, at ugo",
        |items| has_text(items, "waits for both"),
    )
    .await;
    for app in [vera.app, ugo.app, tamsin.app] {
        app.logout().await.unwrap();
    }
}

/// A call that is going on when it happens goes on, and can be left, and one that rings declined:
/// that goes to the room too, the word of the declining encrypted as a message is.
#[tokio::test(flavor = "multi_thread")]
async fn a_call_going_on_can_be_left() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let tamsin = someone(&store, &lab, &lab, "calltamsin").await;
    if !common::offers_calls(&tamsin.app).await {
        eprintln!("SKIPPED: this homeserver offers no calls");
        return;
    }
    let mut ugo = someone(&store, &lab, &lab, "callugo").await;
    let room = tamsin
        .app
        .create_room(Some("Wheel"), &[ugo.id.to_string()], true, None)
        .await
        .unwrap();
    ugo.joins(&room).await;
    let (timeline, _items) = tamsin.opens(&room).await;
    let (_ugos, mut ugo_items) = ugo.opens(&room).await;
    timeline.send_text("before").await.unwrap();
    wait_for(&mut ugo_items, "the first at ugo", |items| {
        has_text(items, "before")
    })
    .await;
    tamsin.verifies(&ugo.id).await;
    let (on_call, mut heard) = collecting::<CallUpdate>();
    let call = tamsin.app.join_call(&room, on_call).await.unwrap();
    wait_for(&mut heard, "in the call", |all| {
        all.iter()
            .any(|u| {
                matches!(
                    u,
                    CallUpdate::Status {
                        status: CallStatus::Joined
                    }
                )
            })
            .then_some(())
    })
    .await;
    let in_call = |rooms: &[RoomSummary]| find(rooms, &room).map(|r| r.in_call.len());
    wait_for(&mut ugo.rooms, "tamsin in the call, at ugo", |rooms| {
        in_call(rooms).filter(|n| *n == 1)
    })
    .await;
    let ring = {
        let ugos = ugo.app.client().get_room(&RoomId::parse(&room).unwrap());
        let ring = json!({ "notification_type": "ring", "sender_ts": 0, "lifetime": 0 });
        ugos.unwrap()
            .send_raw("org.matrix.msc4075.rtc.notification", ring)
            .await
            .unwrap()
            .response
            .event_id
    };
    let (_posting_sub, mut posting) = tamsin.told_of_posting(&room);
    ugo.starts_over().await;
    held(&mut posting, true).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    tamsin
        .app
        .decline_ring_event(&room, ring.as_str())
        .await
        .expect("a ring is declined");
    assert!(
        !heard
            .borrow()
            .iter()
            .any(|u| matches!(u, CallUpdate::Ended { .. })),
        "{:?}",
        heard.borrow()
    );
    call.leave();
    wait_for(&mut ugo.rooms, "tamsin out of the call, at ugo", |rooms| {
        in_call(rooms).filter(|n| *n == 0)
    })
    .await;
    for app in [ugo.app, tamsin.app] {
        app.logout().await.unwrap();
    }
}

/// What goes encrypted straight to devices, as the media key of a call does, goes to those of the
/// others and not to those of somebody verified whose identity changed; and whoever sends it is
/// told which did not get it, to try again.
#[tokio::test(flavor = "multi_thread")]
async fn what_goes_to_devices_leaves_out_whoever_changed() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let tamsin = someone(&store, &lab, &lab, "devtamsin").await;
    let mut ugo = someone(&store, &lab, &lab, "devugo").await;
    let mut vera = someone(&store, &lab, &lab, "devvera").await;
    let both = [ugo.id.to_string(), vera.id.to_string()];
    let room = (tamsin.app)
        .create_room(Some("Glaze"), &both, true, None)
        .await
        .unwrap();
    ugo.joins(&room).await;
    vera.joins(&room).await;
    let mut at_ugo = ugo.hears_on_devices();
    let mut at_vera = vera.hears_on_devices();

    let encryption = tamsin.app.client().encryption();
    for who in [&ugo.id, &vera.id] {
        encryption.request_user_identity(who).await.unwrap();
    }
    tamsin.verifies(&ugo.id).await;
    // Sends `word` to a device of each of them; who did not get it.
    let hand_out = async |word: &str| {
        let mut devices = Vec::new();
        for who in [&ugo.id, &vera.id] {
            devices.extend(encryption.get_user_devices(who).await.unwrap().devices());
        }
        assert_eq!(devices.len(), 2, "{devices:?}");
        let content = Raw::new(&json!({ "word": word })).unwrap();
        let missed = encryption
            .encrypt_and_send_raw_to_device(
                devices.iter().collect(),
                WORD,
                content.cast_unchecked(),
                CollectStrategy::AllDevices,
            )
            .await
            .unwrap();
        missed.into_iter().map(|(who, _)| who).collect::<Vec<_>>()
    };
    let nobody: [OwnedUserId; 0] = [];
    assert_eq!(hand_out("first").await, nobody);
    wait_for(&mut at_ugo, "the first at ugo", |all| came(all, "first")).await;

    let (_posting_sub, mut posting) = tamsin.told_of_posting(&room);
    ugo.starts_over().await;
    held(&mut posting, true).await;
    assert_eq!(hand_out("second").await, [ugo.id.clone()]);
    wait_for(&mut at_vera, "the second at vera", |all| {
        came(all, "second")
    })
    .await;

    tamsin
        .app
        .withdraw_verification(ugo.id.as_str())
        .await
        .unwrap();
    assert_eq!(hand_out("third").await, nobody);
    wait_for(&mut at_ugo, "the third at ugo", |all| came(all, "third")).await;
    assert_eq!(*at_ugo.borrow(), ["first", "third"]);
    for app in [vera.app, ugo.app, tamsin.app] {
        app.logout().await.unwrap();
    }
}

const WORD: &str = "org.smaltino.lab.word";

fn came(all: &[String], word: &str) -> Option<()> {
    all.iter().any(|w| w == word).then_some(())
}

impl Someone {
    /// The words that come to this device by [`WORD`].
    fn hears_on_devices(&self) -> watch::Receiver<Vec<String>> {
        let (on_word, words) = collecting::<String>();
        let on_word = Arc::new(on_word);
        (self.app.client()).add_event_handler(move |event: Raw<AnyToDeviceEvent>| {
            let on_word = on_word.clone();
            async move {
                if event.get_field::<String>("type").ok().flatten().as_deref() == Some(WORD) {
                    let content = event.get_field::<serde_json::Value>("content");
                    let content = content.unwrap().unwrap();
                    on_word(content["word"].as_str().unwrap().to_owned());
                }
            }
        });
        words
    }

    /// Joins the call of `room`, and is in it.
    async fn calls(&self, room: &str) -> (CallHandle, watch::Receiver<Vec<CallUpdate>>) {
        let (on_call, mut heard) = collecting::<CallUpdate>();
        let call = self.app.join_call(room, on_call).await.unwrap();
        wait_for(&mut heard, "in the call", |all| {
            all.iter()
                .any(|u| {
                    matches!(
                        u,
                        CallUpdate::Status {
                            status: CallStatus::Joined
                        }
                    )
                })
                .then_some(())
        })
        .await;
        (call, heard)
    }
}

/// How many are in the call, as it was last told.
fn how_many(all: &[CallUpdate]) -> Option<usize> {
    all.iter().rev().find_map(|u| match u {
        CallUpdate::Members { members, .. } => Some(members.len()),
        _ => None,
    })
}

/// How many keys to the media of `whose` have come.
fn keys_of(all: &[CallUpdate], whose: &OwnedUserId) -> usize {
    all.iter()
        .filter(|u| matches!(u, CallUpdate::Key { key } if key.user_id == whose.as_str()))
        .count()
}

/// Who hears nothing of this device, by each list of who is in the call that was told, the last
/// one last.
fn unheard(all: &[CallUpdate]) -> Vec<Vec<String>> {
    all.iter()
        .filter_map(|u| match u {
            CallUpdate::Members { unheard, .. } => Some(
                unheard
                    .iter()
                    .map(|person| person.user_id.clone())
                    .collect(),
            ),
            _ => None,
        })
        .collect()
}

/// Waits until this is who hears nothing of this device.
async fn unheard_are(heard: &mut watch::Receiver<Vec<CallUpdate>>, who: &[&OwnedUserId]) {
    let who: Vec<_> = who.iter().map(ToString::to_string).collect();
    wait_within(AT_ONCE, heard, &format!("{who:?} unheard"), |all| {
        unheard(all).last().filter(|now| **now == who).map(|_| ())
    })
    .await;
}

/// How long what follows at once may take. Vermiculatum tries a key again that did not get to
/// somebody after 3, 6, 12, 24, 48 and 60 seconds, so that it says nothing where that is due.
const AT_ONCE: Duration = Duration::from_secs(10);

/// In a call that is going on, a device of the new identity of somebody verified gets no key to
/// this device's media, and that is told, by who it is; whoever else comes in does get it. Once it
/// is settled, the key follows at once, and it is told no more.
#[tokio::test(flavor = "multi_thread")]
async fn a_call_going_on_gives_a_new_identity_no_key() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let tamsin = someone(&store, &lab, &lab, "keytamsin").await;
    if !common::offers_calls(&tamsin.app).await {
        eprintln!("SKIPPED: this homeserver offers no calls");
        return;
    }
    let mut ugo = someone(&store, &lab, &lab, "keyugo").await;
    let mut vera = someone(&store, &lab, &lab, "keyvera").await;
    let both = [ugo.id.to_string(), vera.id.to_string()];
    let room = (tamsin.app)
        .create_room(Some("Wheel"), &both, true, None)
        .await
        .unwrap();
    ugo.joins(&room).await;
    vera.joins(&room).await;
    tamsin
        .app
        .client()
        .encryption()
        .request_user_identity(&ugo.id)
        .await
        .unwrap();
    tamsin.verifies(&ugo.id).await;

    // While all is well he has her key.
    let (call, mut heard) = tamsin.calls(&room).await;
    let (ugos, mut ugo_heard) = ugo.calls(&room).await;
    wait_for(&mut ugo_heard, "her key at ugo", |all| {
        (keys_of(all, &tamsin.id) > 0).then_some(())
    })
    .await;
    ugos.leave();
    wait_for(&mut heard, "ugo out of the call", |all| {
        how_many(all).filter(|n| *n == 1)
    })
    .await;
    assert_eq!(unheard(&heard.borrow()).concat(), Vec::<String>::new());

    // He comes back with another identity, and Vera after him: she gets the key, he does not.
    let (_posting_sub, mut posting) = tamsin.told_of_posting(&room);
    ugo.starts_over().await;
    held(&mut posting, true).await;
    let (ugos, mut ugo_heard) = ugo.calls(&room).await;
    wait_for(&mut heard, "ugo in the call again", |all| {
        how_many(all).filter(|n| *n == 2)
    })
    .await;
    unheard_are(&mut heard, &[&ugo.id]).await;
    let (veras, mut vera_heard) = vera.calls(&room).await;
    wait_for(&mut vera_heard, "her key at vera", |all| {
        (keys_of(all, &tamsin.id) > 0).then_some(())
    })
    .await;
    wait_for(&mut ugo_heard, "vera's key at ugo", |all| {
        (keys_of(all, &vera.id) > 0).then_some(())
    })
    .await;
    // (Between two tries of vermiculatum's, the next of them twenty seconds away.)
    tokio::time::sleep(Duration::from_secs(24)).await;
    assert_eq!(keys_of(&ugo_heard.borrow(), &tamsin.id), 0);
    unheard_are(&mut heard, &[&ugo.id]).await;
    // The call went on for her, and she has his key: he is heard.
    assert!(
        !(heard.borrow().iter()).any(|u| matches!(u, CallUpdate::Ended { .. })),
        "{:?}",
        heard.borrow()
    );
    assert!(keys_of(&heard.borrow(), &ugo.id) > 0);

    // Settled, it follows by itself, at once.
    tamsin
        .app
        .withdraw_verification(ugo.id.as_str())
        .await
        .unwrap();
    wait_within(AT_ONCE, &mut ugo_heard, "her key at ugo after it", |all| {
        (keys_of(all, &tamsin.id) > 0).then_some(())
    })
    .await;
    unheard_are(&mut heard, &[]).await;
    for call in [veras, ugos, call] {
        call.leave();
    }
    for app in [vera.app, ugo.app, tamsin.app] {
        app.logout().await.unwrap();
    }
}

/// Somebody whose identity changes while they are in the call has this device's key still, and
/// nothing is told of them until it is replaced: as somebody else comes in. Verified again, they
/// have the new one at once, and it is replaced again when they leave.
#[tokio::test(flavor = "multi_thread")]
async fn whoever_changes_in_a_call_is_unheard_from_the_next_key_on() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let tamsin = someone(&store, &lab, &lab, "nexttamsin").await;
    if !common::offers_calls(&tamsin.app).await {
        eprintln!("SKIPPED: this homeserver offers no calls");
        return;
    }
    let mut ugo = someone(&store, &lab, &lab, "nextugo").await;
    let mut vera = someone(&store, &lab, &lab, "nextvera").await;
    let both = [ugo.id.to_string(), vera.id.to_string()];
    let room = (tamsin.app)
        .create_room(Some("Loom"), &both, true, None)
        .await
        .unwrap();
    ugo.joins(&room).await;
    vera.joins(&room).await;
    (tamsin.app.client().encryption())
        .request_user_identity(&ugo.id)
        .await
        .unwrap();
    tamsin.verifies(&ugo.id).await;
    let (call, mut heard) = tamsin.calls(&room).await;
    let (ugos, mut ugo_heard) = ugo.calls(&room).await;
    wait_for(&mut ugo_heard, "her key at ugo", |all| {
        (keys_of(all, &tamsin.id) > 0).then_some(())
    })
    .await;

    // His identity changes there and then: he hears her still.
    let (_posting_sub, mut posting) = tamsin.told_of_posting(&room);
    ugo.starts_over().await;
    held(&mut posting, true).await;
    // (Until her key is old enough to be replaced for whoever comes in: ten seconds.)
    tokio::time::sleep(Duration::from_secs(12)).await;
    assert!(
        unheard(&heard.borrow()).concat().is_empty(),
        "{:?}",
        heard.borrow()
    );
    let had = keys_of(&ugo_heard.borrow(), &tamsin.id);

    let (veras, mut vera_heard) = vera.calls(&room).await;
    wait_for(&mut vera_heard, "her key at vera", |all| {
        (keys_of(all, &tamsin.id) > 0).then_some(())
    })
    .await;
    unheard_are(&mut heard, &[&ugo.id]).await;
    assert_eq!(keys_of(&ugo_heard.borrow(), &tamsin.id), had);

    tamsin.verifies(&ugo.id).await;
    wait_within(AT_ONCE, &mut ugo_heard, "her new key at ugo", |all| {
        (keys_of(all, &tamsin.id) > had).then_some(())
    })
    .await;
    unheard_are(&mut heard, &[]).await;
    // He leaves with that key: she gets another, which Vera has.
    let (hers, veras_of_hers) = (
        keys_of(&heard.borrow(), &tamsin.id),
        keys_of(&vera_heard.borrow(), &tamsin.id),
    );
    ugos.leave();
    wait_within(AT_ONCE, &mut heard, "another key of her own", |all| {
        (keys_of(all, &tamsin.id) > hers).then_some(())
    })
    .await;
    wait_within(AT_ONCE, &mut vera_heard, "that key at vera", |all| {
        (keys_of(all, &tamsin.id) > veras_of_hers).then_some(())
    })
    .await;
    for call in [veras, call] {
        call.leave();
    }
    for app in [vera.app, ugo.app, tamsin.app] {
        app.logout().await.unwrap();
    }
}
